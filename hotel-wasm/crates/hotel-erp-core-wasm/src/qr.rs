use std::fmt::Write as _;

use qrcodegen::{QrCode, QrCodeEcc};
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QrSvgOutput {
    pub size: usize,
    pub path: String,
}

pub fn render_qr_svg_path(payload: &str, ecl: &str) -> Result<QrSvgOutput, String> {
    if payload.is_empty() {
        return Err("QR payload cannot be empty".to_string());
    }
    let ecc = match ecl.trim().to_ascii_lowercase().as_str() {
        "l" | "low" => QrCodeEcc::Low,
        "q" | "quartile" => QrCodeEcc::Quartile,
        "h" | "high" => QrCodeEcc::High,
        "m" | "medium" | "" => QrCodeEcc::Medium,
        other => return Err(format!("unsupported QR error correction level: {other}")),
    };
    let qr = QrCode::encode_text(payload, ecc)
        .map_err(|e| format!("QR payload exceeds capacity or failed to encode: {e:?}"))?;
    let size = usize::try_from(qr.size()).map_err(|_| "invalid QR size".to_string())?;
    let mut path = String::with_capacity(size * size * 4);
    for y in 0..size {
        let yi = y as i32;
        let mut x = 0usize;
        while x < size {
            if !qr.get_module(x as i32, yi) {
                x += 1;
                continue;
            }
            let start = x;
            while x < size && qr.get_module(x as i32, yi) {
                x += 1;
            }
            let run = x - start;
            let _ = write!(path, "M{start},{y}h{run}v1h-{run}z");
        }
    }
    Ok(QrSvgOutput { size, path })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_totp_uri_with_run_length_svg_path() {
        let out = render_qr_svg_path(
            "otpauth://totp/SalimInn:admin@hotel.test?secret=JBSWY3DPEHPK3PXP&issuer=SalimInn",
            "M",
        )
        .expect("encode QR");
        assert!(out.size >= 21);
        assert!(out.path.starts_with("M0,0"));
        assert!(out.path.ends_with('z'));
    }

    #[test]
    fn rejects_empty_payload_or_bad_ecl() {
        assert!(render_qr_svg_path("", "M").is_err());
        assert!(render_qr_svg_path("hello", "X").is_err());
    }
}
