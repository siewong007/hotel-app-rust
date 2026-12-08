/// Losslessly strips identifying metadata segments (`APP1` EXIF/XMP and `COM`
/// comments) from a JPEG image while preserving `SOI`, `DQT`, `DHT`, `SOF`, `ICC_PROFILE`,
/// `SOS` scan data, and `EOI`. Returns non-JPEG payloads unchanged.
pub fn strip_jpeg_exif(bytes: &[u8]) -> Vec<u8> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return bytes.to_vec();
    }

    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&bytes[0..2]);

    let mut pos = 2usize;
    while pos < bytes.len() {
        if bytes[pos] != 0xFF {
            out.extend_from_slice(&bytes[pos..]);
            break;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;

        // Standalone markers (TEM, RST0..RST7, EOI)
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) || marker == 0xD9 {
            out.push(0xFF);
            out.push(marker);
            if marker == 0xD9 {
                break;
            }
            continue;
        }

        // Start of Scan (SOS) runs to the end of the image
        if marker == 0xDA {
            out.push(0xFF);
            out.push(marker);
            out.extend_from_slice(&bytes[pos..]);
            break;
        }

        if pos + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            out.push(0xFF);
            out.push(marker);
            out.extend_from_slice(&bytes[pos..]);
            break;
        }
        let seg_end = pos + seg_len;
        let payload = &bytes[pos + 2..seg_end];

        // Drop APP1 (EXIF/XMP) and COM comments; keep everything else (including ICC profiles in APP2)
        let should_drop = marker == 0xE1
            || marker == 0xFE
            || (marker == 0xED && payload.starts_with(b"Photoshop"))
            || (marker == 0xE2 && !payload.starts_with(b"ICC_PROFILE"));

        if !should_drop {
            out.push(0xFF);
            out.push(marker);
            out.extend_from_slice(&bytes[pos..seg_end]);
        }
        pos = seg_end;
    }

    out
}

/// Reads the TIFF EXIF Orientation tag (`0x0112`, values `1..=8`) from a JPEG `APP1` segment.
/// Returns `1` when absent or malformed.
pub fn read_jpeg_exif_orientation(bytes: &[u8]) -> u8 {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return 1;
    }
    let mut pos = 2usize;
    while pos + 4 <= bytes.len() {
        if bytes[pos] != 0xFF {
            break;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) || marker == 0xD9 {
            continue;
        }
        if marker == 0xDA || pos + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            break;
        }
        let payload = &bytes[pos + 2..pos + seg_len];
        if marker == 0xE1 && payload.starts_with(b"Exif\0\0") && payload.len() >= 14 {
            let tiff = &payload[6..];
            let le = match &tiff[0..2] {
                b"II" => true,
                b"MM" => false,
                _ => return 1,
            };
            let read_u16 = |b: &[u8]| -> u16 {
                if le {
                    u16::from_le_bytes([b[0], b[1]])
                } else {
                    u16::from_be_bytes([b[0], b[1]])
                }
            };
            let read_u32 = |b: &[u8]| -> u32 {
                if le {
                    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
                } else {
                    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
                }
            };
            if tiff.len() < 8 || read_u16(&tiff[2..4]) != 0x002A {
                return 1;
            }
            let ifd0 = read_u32(&tiff[4..8]) as usize;
            let Some(count_off) = ifd0.checked_add(2) else {
                return 1;
            };
            if count_off > tiff.len() {
                return 1;
            }
            let count = read_u16(&tiff[ifd0..count_off]) as usize;
            for idx in 0..count {
                let Some(entry_off) = idx.checked_mul(12).and_then(|o| count_off.checked_add(o))
                else {
                    break;
                };
                let Some(entry_end) = entry_off.checked_add(12) else {
                    break;
                };
                if entry_end > tiff.len() {
                    break;
                }
                let tag = read_u16(&tiff[entry_off..entry_off + 2]);
                let field_type = read_u16(&tiff[entry_off + 2..entry_off + 4]);
                let val_count = read_u32(&tiff[entry_off + 4..entry_off + 8]);
                if tag == 0x0112 && field_type == 3 && val_count == 1 {
                    let orient = read_u16(&tiff[entry_off + 8..entry_off + 10]);
                    if (1..=8).contains(&orient) {
                        return orient as u8;
                    }
                    return 1;
                }
            }
            return 1;
        }
        pos += seg_len;
    }
    1
}

/// Losslessly strips `eXIf`, `tEXt`, `iTXt`, and `zTXt` metadata chunks from a PNG payload.
pub fn strip_png_metadata(bytes: &[u8]) -> Vec<u8> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 8 || &bytes[..8] != PNG_SIG {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(PNG_SIG);
    let mut pos = 8usize;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let Some(total) = len.checked_add(12) else {
            return bytes.to_vec();
        };
        let Some(chunk_end) = pos.checked_add(total) else {
            return bytes.to_vec();
        };
        if chunk_end > bytes.len() {
            return bytes.to_vec();
        }
        let chunk_type = &bytes[pos + 4..pos + 8];
        let drop_chunk = matches!(chunk_type, b"eXIf" | b"tEXt" | b"iTXt" | b"zTXt");
        if !drop_chunk {
            out.extend_from_slice(&bytes[pos..pos + total]);
        }
        pos += total;
        if chunk_type == b"IEND" {
            break;
        }
    }
    if pos < bytes.len() {
        out.extend_from_slice(&bytes[pos..]);
    }
    out
}

/// Losslessly strips `EXIF` and `XMP ` RIFF chunks from a WebP payload, clearing `VP8X` flags
/// and updating the RIFF container length.
pub fn strip_webp_metadata(bytes: &[u8]) -> Vec<u8> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&bytes[0..12]);
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let fourcc = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let Some(padded) = size.checked_add(size & 1) else {
            return bytes.to_vec();
        };
        let Some(chunk_end) = pos.checked_add(8).and_then(|v| v.checked_add(padded)) else {
            return bytes.to_vec();
        };
        if chunk_end > bytes.len() {
            return bytes.to_vec();
        }
        if fourcc == b"EXIF" || fourcc == b"XMP " {
            pos = chunk_end;
            continue;
        }
        let start = out.len();
        out.extend_from_slice(&bytes[pos..chunk_end]);
        // Clear VP8X EXIF (bit 3 = 0x08) and XMP (bit 2 = 0x04) feature flags if present.
        if fourcc == b"VP8X" && size >= 1 {
            out[start + 8] &= !(0x08 | 0x04);
        }
        pos = chunk_end;
    }
    if out.len() >= 8 {
        let riff_size = (out.len() - 8) as u32;
        out[4..8].copy_from_slice(&riff_size.to_le_bytes());
    }
    out
}

/// Losslessly strips identifying EXIF/XMP/text metadata from JPEG, PNG, or WebP payloads.
/// Unknown formats are returned unchanged.
pub fn strip_image_metadata(bytes: &[u8]) -> Vec<u8> {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        return strip_jpeg_exif(bytes);
    }
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        return strip_png_metadata(bytes);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return strip_webp_metadata(bytes);
    }
    bytes.to_vec()
}

/// Computes the sample variance of the discrete 3x3 Laplacian `[0,1,0; 1,-4,1; 0,1,0]`
/// over grayscale luma bytes `[0..=255]`. Higher scores mean sharper edges.
pub fn assess_luma_sharpness(luma: &[u8], width: u32, height: u32) -> f32 {
    let w = width as usize;
    let h = height as usize;
    let Some(expected) = w.checked_mul(h) else {
        return 0.0;
    };
    if w < 3 || h < 3 || luma.len() < expected {
        return 0.0;
    }

    let count = ((w - 2) * (h - 2)) as f64;
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;

    for y in 1..(h - 1) {
        let row = y * w;
        let prev = (y - 1) * w;
        let next = (y + 1) * w;
        for x in 1..(w - 1) {
            let center = i32::from(luma[row + x]);
            let lap = f64::from(
                i32::from(luma[prev + x])
                    + i32::from(luma[next + x])
                    + i32::from(luma[row + x - 1])
                    + i32::from(luma[row + x + 1])
                    - 4 * center,
            );
            sum += lap;
            sum_sq += lap * lap;
        }
    }

    let mean = sum / count;
    let var = (sum_sq / count - mean * mean).max(0.0);
    var as f32
}

const DEFAULT_BLUR_SHARPNESS_THRESHOLD: f64 = 60.0;
const DEFAULT_GLARE_LUMA_CUTOFF: u8 = 248;
const DEFAULT_GLARE_RATIO_THRESHOLD: f64 = 0.08;
const DEFAULT_TOO_DARK_MEAN_LUMA: f64 = 52.0;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ImageQualityMetrics {
    pub width: u32,
    pub height: u32,
    pub sharpness_score: f64,
    pub mean_luma: f64,
    pub p95_luma: f64,
    pub glare_ratio: f64,
    pub is_blurry: bool,
    pub has_glare: bool,
    pub is_too_dark: bool,
}

/// Computes single-pass BT.601 luma histogram, flash-glare ratio, underexposure mean,
/// and 3x3 Laplacian sharpness variance over tightly packed RGBA pixels.
pub fn analyze_document_image_metrics(
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<ImageQualityMetrics, String> {
    let w = width as usize;
    let h = height as usize;
    let total = w
        .checked_mul(h)
        .filter(|n| *n > 0)
        .ok_or_else(|| "image dimensions must be non-zero".to_string())?;
    let required = total
        .checked_mul(4)
        .ok_or_else(|| "RGBA byte size overflow".to_string())?;
    if rgba.len() < required {
        return Err(format!(
            "RGBA buffer too short: expected {required}, got {}",
            rgba.len()
        ));
    }

    let mut luma = Vec::with_capacity(total);
    let mut hist = [0u32; 256];
    let mut sum_luma = 0u64;
    let mut glare_pixels = 0u64;

    for px in rgba[..required].as_chunks::<4>().0 {
        let y = ((77u32 * u32::from(px[0]) + 150u32 * u32::from(px[1]) + 29u32 * u32::from(px[2]))
            >> 8) as u8;
        luma.push(y);
        hist[usize::from(y)] += 1;
        sum_luma += u64::from(y);
        if y >= DEFAULT_GLARE_LUMA_CUTOFF {
            glare_pixels += 1;
        }
    }

    let sharpness_score = f64::from(assess_luma_sharpness(&luma, width, height));
    let total_f = total as f64;
    let mean_luma = (sum_luma as f64) / total_f;
    let glare_ratio = (glare_pixels as f64) / total_f;

    let p95_target = ((total_f * 0.95).ceil() as u64).max(1);
    let mut running = 0u64;
    let mut p95_luma = 255.0f64;
    for (val, &count) in hist.iter().enumerate() {
        running += u64::from(count);
        if running >= p95_target {
            p95_luma = val as f64;
            break;
        }
    }

    Ok(ImageQualityMetrics {
        width,
        height,
        sharpness_score,
        mean_luma,
        p95_luma,
        glare_ratio,
        is_blurry: sharpness_score < DEFAULT_BLUR_SHARPNESS_THRESHOLD,
        has_glare: glare_ratio > DEFAULT_GLARE_RATIO_THRESHOLD,
        is_too_dark: mean_luma < DEFAULT_TOO_DARK_MEAN_LUMA,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_app1_exif_and_com_while_preserving_sos_and_icc() {
        let mut jpg = Vec::new();
        jpg.extend_from_slice(&[0xFF, 0xD8]); // SOI
        // APP1 EXIF segment (should be removed)
        jpg.extend_from_slice(&[0xFF, 0xE1, 0x00, 0x0C]);
        jpg.extend_from_slice(b"Exif\x00\x00GPS!");
        // APP2 ICC_PROFILE segment (must be kept)
        jpg.extend_from_slice(&[0xFF, 0xE2, 0x00, 0x10]);
        jpg.extend_from_slice(b"ICC_PROFILE\x00\x01\x01");
        // COM comment segment (should be removed)
        jpg.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x06]);
        jpg.extend_from_slice(b"note");
        // SOS + entropy bytes + EOI
        jpg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x04, 0x12, 0x34, 0xAB, 0xCD, 0xFF, 0xD9]);

        let stripped = strip_jpeg_exif(&jpg);
        assert!(stripped.starts_with(&[0xFF, 0xD8]));
        assert!(stripped.ends_with(&[0xFF, 0xD9]));
        assert!(!stripped.windows(4).any(|w| w == b"Exif"));
        assert!(!stripped.windows(4).any(|w| w == b"note"));
        assert!(stripped.windows(11).any(|w| w == b"ICC_PROFILE"));
        assert!(stripped.windows(4).any(|w| w == [0x12, 0x34, 0xAB, 0xCD]));
    }

    #[test]
    fn sharpness_distinguishes_checkerboard_from_flat_region() {
        let mut sharp = vec![0u8; 16 * 16];
        for y in 0..16 {
            for x in 0..16 {
                sharp[y * 16 + x] = if (x + y) % 2 == 0 { 240 } else { 15 };
            }
        }
        let flat = vec![128u8; 16 * 16];
        let sharp_score = assess_luma_sharpness(&sharp, 16, 16);
        let flat_score = assess_luma_sharpness(&flat, 16, 16);
        assert!(sharp_score > 10_000.0, "got {sharp_score}");
        assert_eq!(flat_score, 0.0);
    }

    #[test]
    fn analyzes_dark_and_glare_rgba_metrics() {
        let dark = [12u8, 12, 12, 255].repeat(16 * 16);
        let dark_metrics =
            analyze_document_image_metrics(&dark, 16, 16).expect("dark image metrics");
        assert!(dark_metrics.is_too_dark);
        assert!(!dark_metrics.has_glare);
        assert!(dark_metrics.is_blurry);

        let mut glare = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16 {
            for x in 0..16 {
                let v = if y < 4 && x < 12 {
                    255
                } else if (x + y) % 2 == 0 {
                    160
                } else {
                    40
                };
                glare.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let glare_metrics =
            analyze_document_image_metrics(&glare, 16, 16).expect("glare image metrics");
        assert!(
            glare_metrics.has_glare,
            "ratio={}",
            glare_metrics.glare_ratio
        );
        assert!(!glare_metrics.is_too_dark);
        assert!(!glare_metrics.is_blurry);
    }

    #[test]
    fn reads_jpeg_exif_orientation_tag() {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II"); // little-endian
        tiff.extend_from_slice(&0x002Au16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes()); // 1 IFD entry
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
        tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&6u16.to_le_bytes()); // 90 deg CW
        tiff.extend_from_slice(&0u16.to_le_bytes());

        let mut app1 = Vec::new();
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&tiff);
        let seg_len = (app1.len() + 2) as u16;

        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpg.extend_from_slice(&seg_len.to_be_bytes());
        jpg.extend_from_slice(&app1);
        jpg.extend_from_slice(&[0xFF, 0xD9]);
        assert_eq!(read_jpeg_exif_orientation(&jpg), 6);
    }

    #[test]
    fn strips_png_and_webp_metadata_chunks() {
        let make_png_chunk = |tag: &[u8; 4], data: &[u8]| -> Vec<u8> {
            let mut c = Vec::with_capacity(data.len() + 12);
            c.extend_from_slice(&(data.len() as u32).to_be_bytes());
            c.extend_from_slice(tag);
            c.extend_from_slice(data);
            c.extend_from_slice(&[0u8; 4]); // dummy CRC
            c
        };
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&make_png_chunk(b"IHDR", &[0u8; 13]));
        png.extend_from_slice(&make_png_chunk(b"eXIf", b"GPS-DATA"));
        png.extend_from_slice(&make_png_chunk(b"tEXt", b"Software\0Cam"));
        png.extend_from_slice(&make_png_chunk(b"IDAT", b"PIXELS"));
        png.extend_from_slice(&make_png_chunk(b"IEND", b""));

        let cleaned_png = strip_image_metadata(&png);
        assert!(cleaned_png.windows(4).any(|w| w == b"IHDR"));
        assert!(cleaned_png.windows(4).any(|w| w == b"IDAT"));
        assert!(!cleaned_png.windows(4).any(|w| w == b"eXIf"));
        assert!(!cleaned_png.windows(4).any(|w| w == b"tEXt"));

        let mut webp = Vec::new();
        webp.extend_from_slice(b"RIFF");
        webp.extend_from_slice(&0u32.to_le_bytes());
        webp.extend_from_slice(b"WEBP");
        // VP8X with EXIF (0x08) and XMP (0x04) flags set
        webp.extend_from_slice(b"VP8X");
        webp.extend_from_slice(&10u32.to_le_bytes());
        webp.extend_from_slice(&[0x1C, 0, 0, 0, 1, 0, 0, 1, 0, 0]);
        webp.extend_from_slice(b"VP8 ");
        webp.extend_from_slice(&4u32.to_le_bytes());
        webp.extend_from_slice(b"IMG!");
        webp.extend_from_slice(b"EXIF");
        webp.extend_from_slice(&5u32.to_le_bytes());
        webp.extend_from_slice(b"GPS12\0"); // padded to 6
        let sz = (webp.len() - 8) as u32;
        webp[4..8].copy_from_slice(&sz.to_le_bytes());

        let cleaned_webp = strip_image_metadata(&webp);
        assert!(!cleaned_webp.windows(4).any(|w| w == b"EXIF"));
        assert!(cleaned_webp.windows(4).any(|w| w == b"VP8 "));
        let vp8x_pos = cleaned_webp
            .windows(4)
            .position(|w| w == b"VP8X")
            .expect("vp8x kept");
        assert_eq!(cleaned_webp[vp8x_pos + 8] & (0x08 | 0x04), 0);
        let new_riff_len = u32::from_le_bytes(cleaned_webp[4..8].try_into().expect("len"));
        assert_eq!(new_riff_len as usize, cleaned_webp.len() - 8);
    }

    #[test]
    fn handles_overflow_ifd_and_dimensions_without_panicking() {
        let mut tiff_overflow =
            b"\xFF\xD8\xFF\xE1\x00\x14Exif\0\0II\x2A\x00\xFF\xFF\xFF\xFF".to_vec();
        tiff_overflow.extend_from_slice(&[0u8; 4]);
        assert_eq!(read_jpeg_exif_orientation(&tiff_overflow), 1);

        let webp_overflow = [
            b'R', b'I', b'F', b'F', 12, 0, 0, 0, b'W', b'E', b'B', b'P', b'E', b'X', b'I', b'F',
            0xFF, 0xFF, 0xFF, 0xFF,
        ];
        assert_eq!(strip_webp_metadata(&webp_overflow), webp_overflow.to_vec());

        assert_eq!(assess_luma_sharpness(&[0u8; 16], u32::MAX, u32::MAX), 0.0);
    }
}
