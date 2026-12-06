use std::collections::BTreeSet;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

pub const SSCN_MAGIC: u32 = 0x4e43_5353; // 'SSCN'
pub const SSCN_VERSION: u32 = 1;

pub const FLAG_UV: u32 = 1 << 0;
pub const FLAG_COLOR_AO: u32 = 1 << 1;
pub const FLAG_SUN_VIS: u32 = 1 << 2;
pub const FLAG_WIN_ATTRS: u32 = 1 << 3;
pub const FLAG_CAR_KIND: u32 = 1 << 4;
pub const FLAG_INDEX_U32: u32 = 1 << 5;
pub const FLAG_LOD1: u32 = 1 << 7;
pub const FLAG_SHARED_GEO: u32 = 1 << 8;

#[inline]
const fn pad4(n: usize) -> usize {
    (n + 3) & !3
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChunkMeta {
    meshes: Vec<MeshHeaderMeta>,
    instanced: Vec<InstancedHeaderMeta>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshHeaderMeta {
    pub name: String,
    pub material_id: usize,
    pub zone: String,
    pub flags: u32,
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub world_matrix: [f32; 16],
    pub vertex_count: usize,
    pub index_count: usize,
    pub geo_ref: Option<usize>,
    pub lod1_index_count: Option<usize>,
    pub lod1_flag_u32: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstancedHeaderMeta {
    #[serde(flatten)]
    pub base: MeshHeaderMeta,
    pub instance_count: usize,
    #[serde(default)]
    pub has_instance_colors: bool,
    #[serde(default)]
    pub has_instance_ao_sun: bool,
}

#[derive(Debug, Clone)]
pub struct DecodedMesh {
    pub meta: MeshHeaderMeta,
    pub positions: Vec<u16>,
    pub normals: Vec<i8>,
    pub uvs: Option<Vec<u16>>,
    pub color_ao: Option<Vec<u8>>,
    pub sun_vis: Option<Vec<u8>>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct DecodedInstanced {
    pub mesh: DecodedMesh,
    pub instance_count: usize,
    pub instance_matrices: Vec<f32>,
    pub instance_colors: Option<Vec<u8>>,
    pub instance_ao_sun: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct DecodedChunk {
    pub meshes: Vec<DecodedMesh>,
    pub instanced: Vec<DecodedInstanced>,
}

fn read_u32_le(buf: &[u8], off: usize) -> Result<u32> {
    let slice = buf
        .get(off..off + 4)
        .context("unexpected EOF reading SSCN u32")?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_slice<'a>(buf: &'a [u8], off: &mut usize, byte_len: usize) -> Result<&'a [u8]> {
    let end = off
        .checked_add(byte_len)
        .filter(|&e| e <= buf.len())
        .context("unexpected EOF reading SSCN payload")?;
    let out = &buf[*off..end];
    *off = (*off + pad4(byte_len)).min(buf.len());
    Ok(out)
}

fn decode_u16_vec(raw: &[u8]) -> Vec<u16> {
    raw.as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect()
}

fn decode_u32_vec(raw: &[u8]) -> Vec<u32> {
    raw.as_chunks::<4>()
        .0
        .iter()
        .map(|&c| u32::from_le_bytes(c))
        .collect()
}

fn decode_f32_vec(raw: &[u8]) -> Vec<f32> {
    raw.as_chunks::<4>()
        .0
        .iter()
        .map(|&c| f32::from_le_bytes(c))
        .collect()
}

fn decode_geo(
    buf: &[u8],
    off: &mut usize,
    meta: &MeshHeaderMeta,
    prior: &[DecodedMesh],
) -> Result<DecodedMesh> {
    if (meta.flags & FLAG_SHARED_GEO) != 0
        && let Some(geo_ref) = meta.geo_ref
    {
        let src = prior
            .get(geo_ref)
            .with_context(|| format!("invalid shared geo_ref {geo_ref}"))?;
        return Ok(DecodedMesh {
            meta: meta.clone(),
            positions: src.positions.clone(),
            normals: src.normals.clone(),
            uvs: src.uvs.clone(),
            color_ao: src.color_ao.clone(),
            sun_vis: src.sun_vis.clone(),
            indices: src.indices.clone(),
        });
    }

    let positions = decode_u16_vec(read_slice(buf, off, meta.vertex_count * 3 * 2)?);
    let normals: Vec<i8> = read_slice(buf, off, meta.vertex_count * 3)?
        .iter()
        .map(|&b| b as i8)
        .collect();
    let uvs = if (meta.flags & FLAG_UV) != 0 {
        Some(decode_u16_vec(read_slice(
            buf,
            off,
            meta.vertex_count * 2 * 2,
        )?))
    } else {
        None
    };
    let color_ao = if (meta.flags & FLAG_COLOR_AO) != 0 {
        Some(read_slice(buf, off, meta.vertex_count * 4)?.to_vec())
    } else {
        None
    };
    let sun_vis = if (meta.flags & FLAG_SUN_VIS) != 0 {
        Some(read_slice(buf, off, meta.vertex_count)?.to_vec())
    } else {
        None
    };
    if (meta.flags & FLAG_WIN_ATTRS) != 0 {
        let _ = read_slice(buf, off, meta.vertex_count * 6 * 4)?;
    }
    if (meta.flags & FLAG_CAR_KIND) != 0 {
        let _ = read_slice(buf, off, meta.vertex_count)?;
    }
    let indices = if meta.index_count == 0 {
        Vec::new()
    } else if (meta.flags & FLAG_INDEX_U32) != 0 {
        decode_u32_vec(read_slice(buf, off, meta.index_count * 4)?)
    } else {
        decode_u16_vec(read_slice(buf, off, meta.index_count * 2)?)
            .into_iter()
            .map(u32::from)
            .collect()
    };

    let l1 = meta.lod1_index_count.unwrap_or(0);
    if (meta.flags & FLAG_LOD1) != 0 && l1 > 0 {
        let elem = if meta.lod1_flag_u32.unwrap_or(false) {
            4
        } else {
            2
        };
        let _ = read_slice(buf, off, l1 * elem)?;
    }

    Ok(DecodedMesh {
        meta: meta.clone(),
        positions,
        normals,
        uvs,
        color_ao,
        sun_vis,
        indices,
    })
}

pub fn decode_chunk(buf: &[u8]) -> Result<DecodedChunk> {
    if buf.len() < 20 {
        bail!("SSCN chunk too small: {} bytes", buf.len());
    }
    let magic = read_u32_le(buf, 0)?;
    if magic != SSCN_MAGIC {
        bail!("invalid SSCN magic: 0x{magic:08x}");
    }
    let version = read_u32_le(buf, 4)?;
    if version != SSCN_VERSION {
        bail!("unsupported SSCN version: {version}");
    }
    let mesh_count = read_u32_le(buf, 8)? as usize;
    let inst_count = read_u32_le(buf, 12)? as usize;
    let meta_len = read_u32_le(buf, 16)? as usize;
    let meta_slice = buf
        .get(20..20 + meta_len)
        .context("SSCN metadata truncated")?;
    let meta: ChunkMeta =
        serde_json::from_slice(meta_slice).context("failed to parse SSCN metadata JSON")?;

    let mut off = 20 + pad4(meta_len);
    let mut meshes = Vec::with_capacity(mesh_count);
    for i in 0..mesh_count {
        let mh = meta
            .meshes
            .get(i)
            .with_context(|| format!("missing mesh header {i}"))?;
        meshes.push(decode_geo(buf, &mut off, mh, &meshes)?);
    }

    let mut instanced = Vec::with_capacity(inst_count);
    for i in 0..inst_count {
        let im = meta
            .instanced
            .get(i)
            .with_context(|| format!("missing instanced header {i}"))?;
        let base = decode_geo(buf, &mut off, &im.base, &meshes)?;
        let instance_matrices =
            decode_f32_vec(read_slice(buf, &mut off, im.instance_count * 16 * 4)?);
        let instance_colors = if im.has_instance_colors {
            Some(read_slice(buf, &mut off, im.instance_count * 4)?.to_vec())
        } else {
            None
        };
        let instance_ao_sun = if im.has_instance_ao_sun {
            Some(read_slice(buf, &mut off, im.instance_count * 2)?.to_vec())
        } else {
            None
        };
        instanced.push(DecodedInstanced {
            mesh: base,
            instance_count: im.instance_count,
            instance_matrices,
            instance_colors,
            instance_ao_sun,
        });
    }

    Ok(DecodedChunk { meshes, instanced })
}

/// Extracts all referenced `material_id`s from a raw SSCN chunk header without decoding geometry buffers.
pub fn extract_chunk_material_ids(buf: &[u8]) -> Result<BTreeSet<usize>> {
    if buf.len() < 20 {
        bail!("SSCN chunk too small: {} bytes", buf.len());
    }
    if read_u32_le(buf, 0)? != SSCN_MAGIC {
        bail!("invalid SSCN magic");
    }
    let meta_len = read_u32_le(buf, 16)? as usize;
    let meta_slice = buf
        .get(20..20 + meta_len)
        .context("SSCN metadata truncated")?;
    let meta: ChunkMeta = serde_json::from_slice(meta_slice)?;
    let mut ids = BTreeSet::new();
    for m in &meta.meshes {
        ids.insert(m.material_id);
    }
    for im in &meta.instanced {
        ids.insert(im.base.material_id);
    }
    Ok(ids)
}
