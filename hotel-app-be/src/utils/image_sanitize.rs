//! Pure-Rust image metadata stripper for uploaded user/guest images.
//!
//! Strips EXIF, XMP, IPTC, ICC, and arbitrary text/comment metadata from
//! JPEG, PNG, and WebP payloads on the server before writing uploads to disk,
//! closing the bypass surface where an attacker posts directly to multipart or
//! base64 upload endpoints without running the browser WASM sanitizer.

const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Strip EXIF / XMP / comment metadata chunks from a JPEG, PNG, or WebP buffer.
pub fn sanitize_uploaded_image(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return strip_jpeg_metadata(bytes);
    }
    if bytes.starts_with(PNG_SIG) {
        return strip_png_metadata(bytes);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return strip_webp_metadata(bytes);
    }
    Err("Unsupported image format: expected JPEG, PNG, or WebP".to_string())
}

fn strip_jpeg_metadata(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err("Invalid JPEG header".to_string());
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut i = 2usize;

    while i < bytes.len() {
        if bytes[i] != 0xFF {
            return Err("Malformed JPEG marker stream".to_string());
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;

        if marker == 0xD9 {
            out.extend_from_slice(&[0xFF, 0xD9]);
            return Ok(out);
        }
        if marker == 0x00 || (0xD0..=0xD8).contains(&marker) {
            out.extend_from_slice(&[0xFF, marker]);
            continue;
        }

        if i + 2 > bytes.len() {
            return Err("Truncated JPEG marker segment".to_string());
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            return Err("Invalid JPEG marker segment length".to_string());
        }

        // Keep APP0 (JFIF); strip APP1..APP15 (EXIF/XMP/IPTC/ICC) and COM (FE).
        let should_strip = matches!(marker, 0xE1..=0xEF | 0xFE);
        if !should_strip {
            out.extend_from_slice(&[0xFF, marker]);
            out.extend_from_slice(&bytes[i..i + seg_len]);
        }
        i += seg_len;

        if marker == 0xDA {
            // SOS entropy-coded scan continues until an unstuffed non-RST marker.
            let scan_start = i;
            while i < bytes.len() {
                if bytes[i] == 0xFF {
                    if i + 1 >= bytes.len() {
                        i = bytes.len();
                        break;
                    }
                    let next = bytes[i + 1];
                    if next == 0x00 || (0xD0..=0xD7).contains(&next) || next == 0xFF {
                        i += 2;
                        continue;
                    }
                    out.extend_from_slice(&bytes[scan_start..i]);
                    break;
                }
                i += 1;
            }
            if i >= bytes.len() {
                out.extend_from_slice(&bytes[scan_start..]);
            }
        }
    }

    Ok(out)
}

fn strip_png_metadata(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 8 || !bytes.starts_with(PNG_SIG) {
        return Err("Invalid PNG signature".to_string());
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(PNG_SIG);

    let mut i = 8usize;
    let mut saw_ihdr = false;
    let mut saw_iend = false;

    while i + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        let chunk_end = i
            .checked_add(12)
            .and_then(|v| v.checked_add(len))
            .ok_or_else(|| "PNG chunk length overflow".to_string())?;
        if chunk_end > bytes.len() {
            return Err("Truncated PNG chunk".to_string());
        }
        let kind = &bytes[i + 4..i + 8];
        if kind == b"IHDR" {
            saw_ihdr = true;
        }
        let keep = matches!(
            kind,
            b"IHDR" | b"PLTE" | b"IDAT" | b"IEND" | b"tRNS" | b"sRGB" | b"gAMA" | b"cHRM"
        );
        if keep {
            out.extend_from_slice(&bytes[i..chunk_end]);
        }
        i = chunk_end;
        if kind == b"IEND" {
            saw_iend = true;
            break;
        }
    }

    if !saw_ihdr || !saw_iend {
        return Err("Malformed PNG: missing IHDR or IEND".to_string());
    }
    Ok(out)
}

fn strip_webp_metadata(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err("Invalid WebP header".to_string());
    }

    let mut chunks = Vec::with_capacity(bytes.len());
    let mut i = 12usize;
    let mut saw_image = false;

    while i + 8 <= bytes.len() {
        let fourcc = &bytes[i..i + 4];
        let size =
            u32::from_le_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]) as usize;
        let payload_start = i + 8;
        let payload_end = payload_start
            .checked_add(size)
            .ok_or_else(|| "WebP chunk overflow".to_string())?;
        if payload_end > bytes.len() {
            return Err("Truncated WebP chunk".to_string());
        }

        let is_metadata = fourcc == b"EXIF" || fourcc == b"XMP ";
        if !is_metadata {
            if matches!(fourcc, b"VP8 " | b"VP8L" | b"VP8X" | b"ANIM" | b"ANMF") {
                saw_image = true;
            }
            chunks.extend_from_slice(fourcc);
            chunks.extend_from_slice(&(size as u32).to_le_bytes());
            if fourcc == b"VP8X" && size >= 1 {
                // Clear EXIF (0x08) and XMP (0x04) feature flags in VP8X byte 0.
                let pos = chunks.len();
                chunks.extend_from_slice(&bytes[payload_start..payload_end]);
                chunks[pos] &= !(0x08 | 0x04);
            } else {
                chunks.extend_from_slice(&bytes[payload_start..payload_end]);
            }
            if size % 2 == 1 {
                chunks.push(0);
            }
        }

        let padded_size = size + (size % 2);
        i = payload_start.saturating_add(padded_size);
    }

    if !saw_image {
        return Err("Malformed WebP: no image bitstream chunk found".to_string());
    }

    let riff_size = (4 + chunks.len()) as u32;
    let mut out = Vec::with_capacity(12 + chunks.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(&chunks);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::sanitize_uploaded_image;

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + data.len());
        out.extend_from_slice(
            &(data.len() as u32)
                .to_le_bytes()
                .into_iter()
                .rev()
                .collect::<Vec<_>>(),
        );
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    }

    #[test]
    fn jpeg_strips_app1_exif_and_com_keeping_sof_and_scan() {
        let mut jpeg = vec![0xFF, 0xD8];
        // APP0 JFIF (kept)
        jpeg.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x07, b'J', b'F', b'I', b'F', 0x00]);
        // APP1 Exif GPS payload (stripped)
        jpeg.extend_from_slice(&[0xFF, 0xE1, 0x00, 0x08, b'E', b'x', b'i', b'f', 0, 0]);
        // COM comment (stripped)
        jpeg.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x05, b'h', b'i', b'!']);
        // SOS + dummy entropy + EOI
        jpeg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x04, 0x01, 0x02, 0xAA, 0xBB, 0xFF, 0xD9]);

        let sanitized = sanitize_uploaded_image(&jpeg).expect("valid jpeg");
        assert!(!sanitized.windows(4).any(|w| w == b"Exif"));
        assert!(!sanitized.windows(2).any(|w| w == [0xFF, 0xFE]));
        assert!(sanitized.windows(4).any(|w| w == b"JFIF"));
        assert!(sanitized.ends_with(&[0xFF, 0xD9]));
    }

    #[test]
    fn png_strips_exif_and_text_keeping_critical_chunks() {
        let mut png = Vec::from(*b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&png_chunk(b"IHDR", &[0; 13]));
        png.extend_from_slice(&png_chunk(b"eXIf", b"GPS-DATA"));
        png.extend_from_slice(&png_chunk(b"tEXt", b"Software\0Cam"));
        png.extend_from_slice(&png_chunk(b"IDAT", b"pixels"));
        png.extend_from_slice(&png_chunk(b"IEND", &[]));

        let sanitized = sanitize_uploaded_image(&png).expect("valid png");
        assert!(!sanitized.windows(4).any(|w| w == b"eXIf"));
        assert!(!sanitized.windows(4).any(|w| w == b"tEXt"));
        assert!(sanitized.windows(4).any(|w| w == b"IHDR"));
        assert!(sanitized.windows(4).any(|w| w == b"IDAT"));
        assert!(sanitized.windows(4).any(|w| w == b"IEND"));
    }

    #[test]
    fn webp_strips_exif_and_xmp_and_clears_vp8x_flags() {
        let mut body = Vec::new();
        // VP8X with EXIF (0x08) + XMP (0x04) set
        body.extend_from_slice(b"VP8X");
        body.extend_from_slice(&10u32.to_le_bytes());
        body.extend_from_slice(&[0x1C, 0, 0, 0, 1, 0, 0, 1, 0, 0]);
        // VP8 image chunk
        body.extend_from_slice(b"VP8 ");
        body.extend_from_slice(&4u32.to_le_bytes());
        body.extend_from_slice(&[1, 2, 3, 4]);
        // EXIF chunk (5 bytes + 1 padding byte)
        body.extend_from_slice(b"EXIF");
        body.extend_from_slice(&5u32.to_le_bytes());
        body.extend_from_slice(b"12345\0");
        // XMP chunk
        body.extend_from_slice(b"XMP ");
        body.extend_from_slice(&4u32.to_le_bytes());
        body.extend_from_slice(b"<x/>");

        let mut webp = Vec::from(*b"RIFF");
        webp.extend_from_slice(&((4 + body.len()) as u32).to_le_bytes());
        webp.extend_from_slice(b"WEBP");
        webp.extend_from_slice(&body);

        let sanitized = sanitize_uploaded_image(&webp).expect("valid webp");
        assert!(!sanitized.windows(4).any(|w| w == b"EXIF"));
        assert!(!sanitized.windows(4).any(|w| w == b"XMP "));
        let declared_size =
            u32::from_le_bytes([sanitized[4], sanitized[5], sanitized[6], sanitized[7]]) as usize;
        assert_eq!(declared_size + 8, sanitized.len());
        // Check VP8X flag bits 0x0C were cleared while keeping other bits (0x10)
        assert_eq!(sanitized[20] & 0x0C, 0);
        assert_eq!(sanitized[20] & 0x10, 0x10);
    }

    #[test]
    fn rejects_non_image_payloads() {
        assert!(sanitize_uploaded_image(b"%PDF-1.7\n").is_err());
    }
}
