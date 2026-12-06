use std::cell::RefCell;
use std::io::Read;

use ruzstd::decoding::StreamingDecoder;
use wasm_bindgen::prelude::*;

const MAX_ZSTD_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
const KTX2_MAGIC: [u8; 12] = [
    0xab, 0x4b, 0x54, 0x58, 0x20, 0x32, 0x30, 0xbb, 0x0d, 0x0a, 0x1a, 0x0a,
];

thread_local! {
    static KTX2_SCRATCH: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[inline]
fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

#[inline]
fn read_u64_le_usize(bytes: &[u8], off: usize) -> Result<usize, String> {
    let val = u64::from_le_bytes([
        bytes[off],
        bytes[off + 1],
        bytes[off + 2],
        bytes[off + 3],
        bytes[off + 4],
        bytes[off + 5],
        bytes[off + 6],
        bytes[off + 7],
    ]);
    usize::try_from(val).map_err(|_| "KTX2 offset/length overflow".to_string())
}

fn decode_zstd_into(
    out: &mut Vec<u8>,
    compressed: &[u8],
    expected_len: Option<usize>,
) -> Result<usize, String> {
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

    let start = out.len();
    let mut decoder =
        StreamingDecoder::new(compressed).map_err(|e| format!("invalid Zstd frame header: {e}"))?;
    let cap = expected_len.unwrap_or(0).min(MAX_ZSTD_UNCOMPRESSED_BYTES);
    out.reserve(cap);
    let remaining_cap = MAX_ZSTD_UNCOMPRESSED_BYTES.saturating_sub(start);
    let limit = (remaining_cap + 1) as u64;
    let mut bounded = (&mut decoder).take(limit);
    bounded
        .read_to_end(out)
        .map_err(|e| format!("failed to decode Zstd mip payload: {e}"))?;
    let written = out.len() - start;
    if out.len() > MAX_ZSTD_UNCOMPRESSED_BYTES {
        out.truncate(start);
        return Err(format!(
            "decoded Zstd mip exceeds {MAX_ZSTD_UNCOMPRESSED_BYTES} B safety cap"
        ));
    }
    Ok(written)
}

/// Decodes a Zstandard-compressed KTX2 mip level with an explicit safety cap.
pub fn decode_zstd_mip(compressed: &[u8], expected_len: Option<usize>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    decode_zstd_into(&mut out, compressed, expected_len)?;
    Ok(out)
}

/// Decodes all mips of a KTX2 container (`supercompression == 0` or `2`) sequentially into `out`,
/// returning `[offset0, len0, offset1, len1, ...]` relative to `out.as_ptr()`.
pub fn decode_ktx2_mips_into(out: &mut Vec<u8>, ktx2_bytes: &[u8]) -> Result<Vec<u32>, String> {
    if ktx2_bytes.len() < 104 {
        return Err("KTX2 buffer too small".to_string());
    }
    if ktx2_bytes[..12] != KTX2_MAGIC {
        return Err("Invalid KTX2 identifier".to_string());
    }
    let level_count = read_u32_le(ktx2_bytes, 40).max(1) as usize;
    let supercompression = read_u32_le(ktx2_bytes, 44);
    if supercompression != 0 && supercompression != 2 {
        return Err(format!(
            "Unsupported KTX2 supercompressionScheme: {supercompression}"
        ));
    }
    let index_end = 80usize
        .checked_add(
            level_count
                .checked_mul(24)
                .ok_or_else(|| "KTX2 levelCount overflow".to_string())?,
        )
        .ok_or_else(|| "KTX2 header overflow".to_string())?;
    if index_end > ktx2_bytes.len() {
        return Err("Truncated KTX2 level index".to_string());
    }

    let mut total_uncompressed = 0usize;
    let mut entries = Vec::with_capacity(level_count);
    for i in 0..level_count {
        let off = 80 + i * 24;
        let byte_offset = read_u64_le_usize(ktx2_bytes, off)?;
        let byte_length = read_u64_le_usize(ktx2_bytes, off + 8)?;
        let uncompressed_length = read_u64_le_usize(ktx2_bytes, off + 16)?;
        let end = byte_offset
            .checked_add(byte_length)
            .ok_or_else(|| format!("KTX2 mip {i} offset overflow"))?;
        if end > ktx2_bytes.len() {
            return Err(format!("Truncated KTX2 mip {i}"));
        }
        total_uncompressed = total_uncompressed.saturating_add(uncompressed_length);
        if total_uncompressed > MAX_ZSTD_UNCOMPRESSED_BYTES {
            return Err(format!(
                "KTX2 total uncompressed mips ({total_uncompressed} B) exceed {MAX_ZSTD_UNCOMPRESSED_BYTES} B cap"
            ));
        }
        entries.push((byte_offset, end, uncompressed_length));
    }

    out.clear();
    out.reserve(total_uncompressed.max(entries.iter().map(|e| e.1 - e.0).sum()));
    let mut layout = Vec::with_capacity(level_count * 2);
    for (byte_offset, end, uncompressed_length) in entries {
        let start = out.len();
        let slice = &ktx2_bytes[byte_offset..end];
        let written = if supercompression == 0 {
            out.extend_from_slice(slice);
            slice.len()
        } else {
            let hint = (uncompressed_length > 0).then_some(uncompressed_length);
            decode_zstd_into(out, slice, hint)?
        };
        let start_u32 =
            u32::try_from(start).map_err(|_| "KTX2 scratch offset overflow".to_string())?;
        let len_u32 =
            u32::try_from(written).map_err(|_| "KTX2 scratch length overflow".to_string())?;
        layout.push(start_u32);
        layout.push(len_u32);
    }
    Ok(layout)
}

#[wasm_bindgen]
pub fn ktx2_scratch_ptr() -> u32 {
    KTX2_SCRATCH.with(|cell| cell.borrow().as_ptr() as u32)
}

#[wasm_bindgen]
pub fn decompress_zstd_mip(compressed: &[u8], expected_len: u32) -> Result<Vec<u8>, JsValue> {
    let hint = (expected_len > 0).then_some(expected_len as usize);
    decode_zstd_mip(compressed, hint).map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn decompress_zstd_mip_into_scratch(
    compressed: &[u8],
    expected_len: u32,
) -> Result<u32, JsValue> {
    let hint = (expected_len > 0).then_some(expected_len as usize);
    KTX2_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        scratch.clear();
        let written =
            decode_zstd_into(&mut scratch, compressed, hint).map_err(|e| JsValue::from_str(&e))?;
        u32::try_from(written).map_err(|_| JsValue::from_str("scratch length overflow"))
    })
}

#[wasm_bindgen]
pub fn decompress_ktx2_texture_mips_into_scratch(ktx2_bytes: &[u8]) -> Result<Vec<u32>, JsValue> {
    KTX2_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        decode_ktx2_mips_into(&mut scratch, ktx2_bytes).map_err(|e| JsValue::from_str(&e))
    })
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

    #[test]
    fn decodes_ktx2_zstd_mip_table_into_scratch() {
        // Minimal 1-level KTX2 header (80 B) + 1 level entry (24 B) + RAW_ZSTD_HELLO
        let data_offset = 104usize;
        let mut ktx2 = vec![0u8; data_offset + RAW_ZSTD_HELLO.len()];
        ktx2[..12].copy_from_slice(&KTX2_MAGIC);
        ktx2[40..44].copy_from_slice(&1u32.to_le_bytes()); // levelCount = 1
        ktx2[44..48].copy_from_slice(&2u32.to_le_bytes()); // supercompression = Zstd
        ktx2[80..88].copy_from_slice(&(data_offset as u64).to_le_bytes());
        ktx2[88..96].copy_from_slice(&(RAW_ZSTD_HELLO.len() as u64).to_le_bytes());
        ktx2[96..104].copy_from_slice(&5u64.to_le_bytes());
        ktx2[data_offset..].copy_from_slice(RAW_ZSTD_HELLO);

        let mut scratch = Vec::new();
        let layout = decode_ktx2_mips_into(&mut scratch, &ktx2).expect("valid KTX2 Zstd");
        assert_eq!(layout, vec![0, 5]);
        assert_eq!(&scratch[0..5], b"hello");
    }

    #[test]
    fn rejects_truncated_ktx2_level_index() {
        let mut ktx2 = vec![0u8; 104];
        ktx2[..12].copy_from_slice(&KTX2_MAGIC);
        ktx2[40..44].copy_from_slice(&2u32.to_le_bytes());
        assert!(decode_ktx2_mips_into(&mut Vec::new(), &ktx2).is_err());
    }
}
