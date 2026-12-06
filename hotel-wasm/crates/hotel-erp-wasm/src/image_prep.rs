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

/// Computes the sample variance of the discrete 3x3 Laplacian `[0,1,0; 1,-4,1; 0,1,0]`
/// over grayscale luma bytes `[0..=255]`. Higher scores mean sharper edges.
pub fn assess_luma_sharpness(luma: &[u8], width: u32, height: u32) -> f32 {
    let w = width as usize;
    let h = height as usize;
    if w < 3 || h < 3 || luma.len() < w * h {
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

    for px in rgba[..required].chunks_exact(4) {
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
}
