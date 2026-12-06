use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use rayon::prelude::*;
use serde_json::Value;

use crate::sscn::extract_chunk_material_ids;

const KTX2_MAGIC: [u8; 12] = [
    0xab, 0x4b, 0x54, 0x58, 0x20, 0x32, 0x30, 0xbb, 0x0d, 0x0a, 0x1a, 0x0a,
];
const KTXP_MAGIC: u32 = 0x5058_544b; // 'KTXP'

#[inline]
const fn align16(n: usize) -> usize {
    (n + 15) & !15
}

pub fn parse_ktx_pack(raw: &[u8]) -> Result<BTreeMap<u32, Vec<u8>>> {
    if raw.len() < 12 {
        bail!("KTXP buffer too small");
    }
    let magic = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
    if magic != KTXP_MAGIC {
        bail!("invalid KTXP magic: 0x{magic:08x}");
    }
    let version = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
    if version != 1 {
        bail!("unsupported KTXP version: {version}");
    }
    let count = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
    if 12 + count * 12 > raw.len() {
        bail!("truncated KTXP index");
    }
    let mut map = BTreeMap::new();
    for i in 0..count {
        let row = 12 + i * 12;
        let id = u32::from_le_bytes([raw[row], raw[row + 1], raw[row + 2], raw[row + 3]]);
        let off =
            u32::from_le_bytes([raw[row + 4], raw[row + 5], raw[row + 6], raw[row + 7]]) as usize;
        let len =
            u32::from_le_bytes([raw[row + 8], raw[row + 9], raw[row + 10], raw[row + 11]]) as usize;
        let end = off
            .checked_add(len)
            .filter(|&e| e <= raw.len())
            .with_context(|| format!("truncated KTXP entry {id}"))?;
        map.insert(id, raw[off..end].to_vec());
    }
    Ok(map)
}

pub fn build_ktx_pack(entries: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let header_len = 12 + entries.len() * 12;
    let mut total = header_len;
    for (_, bytes) in entries {
        total = align16(total) + bytes.len();
    }
    let mut out = vec![0u8; total];
    out[0..4].copy_from_slice(&KTXP_MAGIC.to_le_bytes());
    out[4..8].copy_from_slice(&1u32.to_le_bytes());
    out[8..12].copy_from_slice(&(entries.len() as u32).to_le_bytes());

    let mut cursor = header_len;
    for (idx, (id, bytes)) in entries.iter().enumerate() {
        cursor = align16(cursor);
        out[cursor..cursor + bytes.len()].copy_from_slice(bytes);
        let row = 12 + idx * 12;
        out[row..row + 4].copy_from_slice(&id.to_le_bytes());
        out[row + 4..row + 8].copy_from_slice(&(cursor as u32).to_le_bytes());
        out[row + 8..row + 12].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        cursor += bytes.len();
    }
    out
}

pub fn recompress_ktx2_zstd19(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() < 104 || bytes[0..12] != KTX2_MAGIC {
        bail!("invalid KTX2 container");
    }
    let level_count =
        u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]).max(1) as usize;
    let supercomp = u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]);
    if supercomp == 2 {
        return Ok(bytes.to_vec());
    }
    if supercomp != 0 {
        bail!("unsupported KTX2 supercompressionScheme {supercomp}");
    }
    if 80 + level_count * 24 > bytes.len() {
        bail!("truncated KTX2 level index");
    }

    let mut raw_mips = Vec::with_capacity(level_count);
    for i in 0..level_count {
        let off = 80 + i * 24;
        let byte_off = u64::from_le_bytes(
            bytes[off..off + 8]
                .try_into()
                .context("ktx2 byteOffset slice")?,
        ) as usize;
        let byte_len = u64::from_le_bytes(
            bytes[off + 8..off + 16]
                .try_into()
                .context("ktx2 byteLength slice")?,
        ) as usize;
        let end = byte_off
            .checked_add(byte_len)
            .filter(|&e| e <= bytes.len())
            .context("truncated KTX2 mip payload")?;
        raw_mips.push(&bytes[byte_off..end]);
    }

    let encoded: Vec<(&[u8], Vec<u8>)> = raw_mips
        .par_iter()
        .map(|&mip| {
            let compressed = zstd::bulk::compress(mip, 19)?;
            Ok((mip, compressed))
        })
        .collect::<Result<Vec<_>>>()?;

    let data_start = 80 + level_count * 24;
    let mut total = data_start;
    for (_, payload) in &encoded {
        total = align16(total) + payload.len();
    }
    let mut out = vec![0u8; total];
    out[0..80].copy_from_slice(&bytes[0..80]);
    out[44..48].copy_from_slice(&2u32.to_le_bytes());

    let mut cursor = data_start;
    for (i, (raw_mip, payload)) in encoded.iter().enumerate() {
        cursor = align16(cursor);
        out[cursor..cursor + payload.len()].copy_from_slice(payload);
        let idx_off = 80 + i * 24;
        out[idx_off..idx_off + 8].copy_from_slice(&(cursor as u64).to_le_bytes());
        out[idx_off + 8..idx_off + 16].copy_from_slice(&(payload.len() as u64).to_le_bytes());
        out[idx_off + 16..idx_off + 24].copy_from_slice(&(raw_mip.len() as u64).to_le_bytes());
        cursor += payload.len();
    }
    Ok(out)
}

fn collect_tex_ids_for_chunk(manifest: &Value, mat_ids: &BTreeSet<usize>) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    let Some(mats) = manifest.get("materials").and_then(Value::as_array) else {
        return out;
    };
    for &mid in mat_ids {
        let Some(mat) = mats.get(mid) else {
            continue;
        };
        for field in ["mapId", "normalMapId", "roughnessMapId"] {
            if let Some(id) = mat.get(field).and_then(Value::as_i64)
                && id >= 0
            {
                out.insert(id as u32);
            }
        }
    }
    out
}

pub fn split_ktx2_packs(cooked_dir: &Path, recompress_zstd: bool) -> Result<()> {
    let manifest_path = cooked_dir.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(
        &fs::read(&manifest_path)
            .with_context(|| format!("reading {}", manifest_path.display()))?,
    )?;

    let ext_mats = extract_chunk_material_ids(&fs::read(cooked_dir.join("exterior.bin"))?)?;
    let int_mats = extract_chunk_material_ids(&fs::read(cooked_dir.join("interior.bin"))?)?;
    let room_mats = extract_chunk_material_ids(&fs::read(cooked_dir.join("rooms.bin"))?)?;

    let mut ext_tex = collect_tex_ids_for_chunk(&manifest, &ext_mats);
    if let Some(gs_id) = manifest
        .get("groundShadow")
        .and_then(|g| g.get("textureId"))
        .and_then(Value::as_i64)
        && gs_id >= 0
    {
        ext_tex.insert(gs_id as u32);
    }
    let int_tex = collect_tex_ids_for_chunk(&manifest, &int_mats);
    let room_tex = collect_tex_ids_for_chunk(&manifest, &room_mats);

    // Keep each scope self-contained for fast single-pack fetches:
    // - exterior gets all exterior textures
    // - rooms gets all room textures (so roomOnly / Cinema / Splat needs ONLY rooms.pack)
    // - interior gets all interior textures not already loaded by exterior
    let int_only_or_needed: BTreeSet<u32> = int_tex.difference(&ext_tex).copied().collect();

    let scopes: [(&str, &BTreeSet<u32>); 3] = [
        ("exterior", &ext_tex),
        ("interior", &int_only_or_needed),
        ("rooms", &room_tex),
    ];

    for fmt in ["bc7", "astc"] {
        let src_path = cooked_dir.join(format!("textures-{fmt}.pack"));
        let mut pack = parse_ktx_pack(
            &fs::read(&src_path).with_context(|| format!("reading {}", src_path.display()))?,
        )?;

        if recompress_zstd {
            let keys: Vec<u32> = pack.keys().copied().collect();
            let updated: Vec<(u32, Vec<u8>)> = keys
                .par_iter()
                .map(|&id| {
                    let bytes = pack.get(&id).context("missing entry")?;
                    Ok((id, recompress_ktx2_zstd19(bytes)?))
                })
                .collect::<Result<Vec<_>>>()?;
            for (id, bytes) in updated {
                pack.insert(id, bytes);
            }
        }

        for (scope, tex_set) in &scopes {
            let entries: Vec<(u32, Vec<u8>)> = tex_set
                .iter()
                .filter_map(|id| pack.get(id).map(|b| (*id, b.clone())))
                .collect();
            let out_bytes = build_ktx_pack(&entries);
            let out_path = cooked_dir.join(format!("textures-{scope}-{fmt}.pack"));
            fs::write(&out_path, &out_bytes)?;
            println!(
                "[salim-cook-cli] wrote {} ({} textures, {:.2} MiB)",
                out_path.display(),
                entries.len(),
                out_bytes.len() as f64 / (1024.0 * 1024.0),
            );
        }
    }

    if let Some(ktx2_obj) = manifest.get_mut("ktx2").and_then(Value::as_object_mut) {
        ktx2_obj.insert("splitPacks".to_string(), Value::Bool(true));
    }
    fs::write(&manifest_path, serde_json::to_vec(&manifest)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_ktxp_pack_and_recompresses_zstd() {
        let mut raw_ktx2 = vec![0u8; 80 + 24 + 32];
        raw_ktx2[0..12].copy_from_slice(&KTX2_MAGIC);
        raw_ktx2[12..16].copy_from_slice(&145u32.to_le_bytes());
        raw_ktx2[20..24].copy_from_slice(&4u32.to_le_bytes());
        raw_ktx2[24..28].copy_from_slice(&4u32.to_le_bytes());
        raw_ktx2[40..44].copy_from_slice(&1u32.to_le_bytes());
        raw_ktx2[44..48].copy_from_slice(&0u32.to_le_bytes());
        raw_ktx2[80..88].copy_from_slice(&104u64.to_le_bytes());
        raw_ktx2[88..96].copy_from_slice(&16u64.to_le_bytes());
        raw_ktx2[96..104].copy_from_slice(&16u64.to_le_bytes());
        raw_ktx2[104..120].fill(0x5A);

        let zstd_ktx2 = recompress_ktx2_zstd19(&raw_ktx2).expect("zstd encode");
        assert_eq!(
            u32::from_le_bytes([zstd_ktx2[44], zstd_ktx2[45], zstd_ktx2[46], zstd_ktx2[47]]),
            2
        );

        let packed = build_ktx_pack(&[(7, zstd_ktx2.clone()), (42, vec![1, 2, 3, 4])]);
        let unpacked = parse_ktx_pack(&packed).expect("parse pack");
        assert_eq!(unpacked.get(&7), Some(&zstd_ktx2));
        assert_eq!(unpacked.get(&42), Some(&vec![1, 2, 3, 4]));
    }
}
