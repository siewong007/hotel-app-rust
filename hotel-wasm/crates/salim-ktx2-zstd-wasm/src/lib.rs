use std::io::Read;

use ruzstd::decoding::StreamingDecoder;
use wasm_bindgen::prelude::*;

const MAX_ZSTD_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;

/// Decodes a Zstandard-compressed KTX2 mip level with an explicit safety cap.
pub fn decode_zstd_mip(compressed: &[u8], expected_len: Option<usize>) -> Result<Vec<u8>, String> {
    if compressed.is_empty() {
        return Err("empty Zstd compressed buffer".to_string());
    }
    if let Some(expected) = expected_len
        && expected > MAX_ZSTD_UNCOMPRESSED_BYTES
    {
        return Err(format!(
            "requested Zstd output size ({expected} B) exceeds {MAX_ZSTD_UNCOMPRESSED_BYTES} B cap"
        ));
    }

    let mut decoder =
        StreamingDecoder::new(compressed).map_err(|e| format!("invalid Zstd frame header: {e}"))?;
    let cap = expected_len.unwrap_or(0).min(MAX_ZSTD_UNCOMPRESSED_BYTES);
    let mut out = Vec::with_capacity(cap);
    let limit = (MAX_ZSTD_UNCOMPRESSED_BYTES + 1) as u64;
    let mut bounded = (&mut decoder).take(limit);
    bounded
        .read_to_end(&mut out)
        .map_err(|e| format!("failed to decode Zstd mip payload: {e}"))?;
    if out.len() > MAX_ZSTD_UNCOMPRESSED_BYTES {
        return Err(format!(
            "decoded Zstd mip exceeds {MAX_ZSTD_UNCOMPRESSED_BYTES} B safety cap"
        ));
    }
    Ok(out)
}

#[wasm_bindgen]
pub fn decompress_zstd_mip(compressed: &[u8], expected_len: u32) -> Result<Vec<u8>, JsValue> {
    let hint = (expected_len > 0).then_some(expected_len as usize);
    decode_zstd_mip(compressed, hint).map_err(|e| JsValue::from_str(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Single-frame uncompressed raw Zstd block (magic 0xFD2FB528, raw block, 5 bytes "hello").
    const RAW_ZSTD_HELLO: &[u8] = &[
        0x28, 0xb5, 0x2f, 0xfd, // Zstd magic
        0x20, 0x05, // FHD: single segment, 1-byte FCS = 5
        0x29, 0x00, 0x00, // Last raw block (last=1, type=0, size=5 -> (5<<3)|1 = 0x29)
        b'h', b'e', b'l', b'l', b'o',
    ];

    #[test]
    fn decodes_raw_zstd_frame() {
        let out = decode_zstd_mip(RAW_ZSTD_HELLO, Some(5)).expect("valid raw Zstd frame");
        assert_eq!(out, b"hello");
    }

    #[test]
    fn rejects_empty_and_corrupt_frames() {
        assert!(decode_zstd_mip(&[], None).is_err());
        assert!(decode_zstd_mip(&[0x00, 0x01, 0x02, 0x03], None).is_err());
    }

    #[test]
    fn rejects_oversized_expected_len() {
        let err = decode_zstd_mip(RAW_ZSTD_HELLO, Some(MAX_ZSTD_UNCOMPRESSED_BYTES + 1))
            .expect_err("must reject excessive length");
        assert!(err.contains("exceeds"));
    }
}
