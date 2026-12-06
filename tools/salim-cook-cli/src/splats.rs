use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use flate2::Compression;
use flate2::write::GzEncoder;
use image::GenericImageView;
use rayon::prelude::*;
use serde::Deserialize;

use crate::sscn::{DecodedChunk, DecodedMesh, decode_chunk};

const TARGET_SPLATS: usize = 120_000;
const SPZ_MAGIC: u32 = 0x5053_474e;
const SPZ_VERSION: u32 = 2;
const SH_C0: f32 = 0.282_094_8;
const SPZ_COLOR_SCALE: f32 = 0.15;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CookManifest {
    textures: Vec<TexMeta>,
    materials: Vec<MatMeta>,
}

#[derive(Debug, Deserialize)]
struct TexMeta {
    url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MatMeta {
    color: [f32; 3],
    emissive: [f32; 3],
    emissive_intensity: f32,
    opacity: f32,
    transparent: bool,
    blending: String,
    vertex_colors: bool,
    map_id: i64,
    map_repeat: [f32; 2],
}

struct SampledTex {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl SampledTex {
    fn sample(&self, u: f32, v: f32) -> [f32; 3] {
        let uu = u.rem_euclid(1.0);
        let vv = v.rem_euclid(1.0);
        let x = ((uu * self.w as f32).floor() as u32).min(self.w - 1);
        let y = ((vv * self.h as f32).floor() as u32).min(self.h - 1);
        let idx = ((y * self.w + x) * 4) as usize;
        [
            self.rgba[idx] as f32 / 255.0,
            self.rgba[idx + 1] as f32 / 255.0,
            self.rgba[idx + 2] as f32 / 255.0,
        ]
    }
}

struct Candidate<'a> {
    mesh: &'a DecodedMesh,
    mat: &'a MatMeta,
    matrices: Vec<&'a [f32]>,
    cols: Option<&'a [u8]>,
    aos: Option<&'a [u8]>,
}

pub struct SplatRec {
    x: f32,
    y: f32,
    z: f32,
    alpha: f32,
    r: f32,
    g: f32,
    b: f32,
    sx: f32,
    sy: f32,
    sz: f32,
    qx: f32,
    qy: f32,
    qz: f32,
}

fn zone_priority(zone: &str) -> f64 {
    match zone {
        "lobby" => 65.0,
        "salim-inn" => 55.0,
        "corridor" => 28.0,
        "corner-canopy" => 18.0,
        "mart" => 12.0,
        "farley-blocks" => 14.0,
        "parking" => 7.0,
        "roads" => 3.5,
        "far-field" => 0.8,
        "ground" => 0.05,
        _ => 2.0,
    }
}

fn collect_candidates<'a>(chunk: &'a DecodedChunk, materials: &'a [MatMeta]) -> Vec<Candidate<'a>> {
    let mut out = Vec::new();
    for m in &chunk.meshes {
        if m.meta.zone == "room" || m.meta.name == "sky" || m.meta.zone == "room-shell" {
            continue;
        }
        let Some(mat) = materials.get(m.meta.material_id) else {
            continue;
        };
        if mat.blending == "additive" || (mat.transparent && mat.opacity < 0.35) {
            continue;
        }
        out.push(Candidate {
            mesh: m,
            mat,
            matrices: vec![&m.meta.world_matrix],
            cols: None,
            aos: None,
        });
    }
    for im in &chunk.instanced {
        if im.mesh.meta.zone == "room" {
            continue;
        }
        let Some(mat) = materials.get(im.mesh.meta.material_id) else {
            continue;
        };
        if mat.blending == "additive" {
            continue;
        }
        let matrices: Vec<&[f32]> = (0..im.instance_count)
            .map(|k| &im.instance_matrices[k * 16..k * 16 + 16])
            .collect();
        out.push(Candidate {
            mesh: &im.mesh,
            mat,
            matrices,
            cols: im.instance_colors.as_deref(),
            aos: im.instance_ao_sun.as_deref(),
        });
    }
    out
}

#[inline]
fn tf_point(m: &[f32], x: f32, y: f32, z: f32) -> [f32; 3] {
    [
        m[0] * x + m[4] * y + m[8] * z + m[12],
        m[1] * x + m[5] * y + m[9] * z + m[13],
        m[2] * x + m[6] * y + m[10] * z + m[14],
    ]
}

#[inline]
fn tf_normal(m: &[f32], x: f32, y: f32, z: f32) -> [f32; 3] {
    let nx = m[0] * x + m[4] * y + m[8] * z;
    let ny = m[1] * x + m[5] * y + m[9] * z;
    let nz = m[2] * x + m[6] * y + m[10] * z;
    let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-8);
    [nx / len, ny / len, nz / len]
}

fn quat_from_normal_tangent(n: [f32; 3], t: [f32; 3]) -> [f32; 3] {
    let t_len = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt().max(1e-8);
    let mut rx = t[0] / t_len;
    let mut ry = t[1] / t_len;
    let mut rz = t[2] / t_len;
    let ndt = rx * n[0] + ry * n[1] + rz * n[2];
    rx -= n[0] * ndt;
    ry -= n[1] * ndt;
    rz -= n[2] * ndt;
    let rl = (rx * rx + ry * ry + rz * rz).sqrt();
    if rl < 1e-4 {
        let up = if n[1].abs() < 0.9 {
            [0.0f32, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        rx = up[1] * n[2] - up[2] * n[1];
        ry = up[2] * n[0] - up[0] * n[2];
        rz = up[0] * n[1] - up[1] * n[0];
    }
    let rn = (rx * rx + ry * ry + rz * rz).sqrt().max(1e-8);
    rx /= rn;
    ry /= rn;
    rz /= rn;
    let bx = n[1] * rz - n[2] * ry;
    let by = n[2] * rx - n[0] * rz;
    let bz = n[0] * ry - n[1] * rx;

    let (m00, m01, m02) = (rx, bx, n[0]);
    let (m10, m11, m12) = (ry, by, n[1]);
    let (m20, m21, m22) = (rz, bz, n[2]);
    let tr = m00 + m11 + m22;
    let (mut qw, mut qx, mut qy, mut qz) = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        (0.25 * s, (m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s)
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        ((m21 - m12) / s, 0.25 * s, (m01 + m10) / s, (m02 + m20) / s)
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        ((m02 - m20) / s, (m01 + m10) / s, 0.25 * s, (m12 + m21) / s)
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        ((m10 - m01) / s, (m02 + m20) / s, (m12 + m21) / s, 0.25 * s)
    };
    if qw < 0.0 {
        qx = -qx;
        qy = -qy;
        qz = -qz;
        let _ = &mut qw;
    }
    [qx, qy, qz]
}

struct Rng32(u32);
impl Rng32 {
    fn next_f32(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = (self.0 ^ (self.0 >> 15)).wrapping_mul(1 | self.0);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64 / 4_294_967_296.0) as f32
    }
}

pub fn encode_spz_v2_gz(points: &[SplatRec]) -> Result<(Vec<u8>, u8, usize)> {
    let mut max_abs = 1.0f32;
    for s in points {
        max_abs = max_abs.max(s.x.abs()).max(s.y.abs()).max(s.z.abs());
    }
    let mut frac_bits = 12u8;
    while frac_bits > 6 && max_abs >= (((1u32 << 23) - 8) as f32) / ((1u32 << frac_bits) as f32) {
        frac_bits -= 1;
    }
    let fixed_scale = (1u32 << frac_bits) as f32;
    let n = points.len();
    let raw_len = 16 + n * 19;
    let mut raw = vec![0u8; raw_len];
    raw[0..4].copy_from_slice(&SPZ_MAGIC.to_le_bytes());
    raw[4..8].copy_from_slice(&SPZ_VERSION.to_le_bytes());
    raw[8..12].copy_from_slice(&(n as u32).to_le_bytes());
    raw[12] = 0;
    raw[13] = frac_bits;

    let mut pos_off = 16usize;
    let alp_base = pos_off + n * 9;
    let mut col_off = alp_base + n;
    let mut scl_off = col_off + n * 3;
    let mut rot_off = scl_off + n * 3;

    let clamp_u8 = |v: f32| -> u8 { v.round().clamp(0.0, 255.0) as u8 };

    for (idx, s) in points.iter().enumerate() {
        for c in [s.x, s.y, s.z] {
            let mut q = (c * fixed_scale).round() as i32;
            if q < 0 {
                q += 0x0100_0000;
            }
            raw[pos_off] = (q & 0xff) as u8;
            raw[pos_off + 1] = ((q >> 8) & 0xff) as u8;
            raw[pos_off + 2] = ((q >> 16) & 0xff) as u8;
            pos_off += 3;
        }
        raw[alp_base + idx] = clamp_u8(s.alpha * 255.0);

        for c in [s.r, s.g, s.b] {
            let dc = (c - 0.5) / SH_C0;
            raw[col_off] = clamp_u8((dc * SPZ_COLOR_SCALE + 0.5) * 255.0);
            col_off += 1;
        }
        for sv in [s.sx, s.sy, s.sz] {
            raw[scl_off] = clamp_u8((sv.max(1e-4).ln() + 10.0) * 16.0);
            scl_off += 1;
        }
        for qv in [s.qx, s.qy, s.qz] {
            raw[rot_off] = clamp_u8(qv * 127.5 + 127.5);
            rot_off += 1;
        }
    }

    let mut gz = GzEncoder::new(Vec::new(), Compression::best());
    gz.write_all(&raw)?;
    Ok((gz.finish()?, frac_bits, raw_len))
}

pub fn bake_splats(cooked_dir: &Path, out_dir: &Path) -> Result<()> {
    let manifest: CookManifest =
        serde_json::from_slice(&fs::read(cooked_dir.join("manifest.json"))?)?;
    let ext = decode_chunk(&fs::read(cooked_dir.join("exterior.bin"))?)?;
    let intr = decode_chunk(&fs::read(cooked_dir.join("interior.bin"))?)?;

    // Parallel diffuse texture loading using pure-Rust `image` crate (no ffmpeg subprocesses).
    let needed_tex_ids: Vec<usize> = manifest
        .materials
        .iter()
        .filter(|m| m.map_id >= 0)
        .map(|m| m.map_id as usize)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let tex_map: HashMap<usize, SampledTex> = needed_tex_ids
        .par_iter()
        .filter_map(|&tid| {
            let t_meta = manifest.textures.get(tid)?;
            let rel = t_meta.url.trim_start_matches("/salim-inn/cooked/");
            let path = cooked_dir.join(rel);
            let img = image::open(path).ok()?;
            let resized = img
                .resize_exact(192, 192, image::imageops::FilterType::Triangle)
                .flipv();
            let (w, h) = resized.dimensions();
            Some((
                tid,
                SampledTex {
                    w,
                    h,
                    rgba: resized.to_rgba8().into_raw(),
                },
            ))
        })
        .collect();

    let mut candidates = collect_candidates(&ext, &manifest.materials);
    candidates.extend(collect_candidates(&intr, &manifest.materials));

    let mut records = Vec::new();
    let mut total_weight = 0.0f64;
    for item in &candidates {
        let m = item.mesh;
        let tri_count = if !m.indices.is_empty() {
            m.indices.len() / 3
        } else {
            m.meta.vertex_count / 3
        };
        if tri_count == 0 {
            continue;
        }
        let sx = (m.meta.aabb_max[0] - m.meta.aabb_min[0]) / 65535.0;
        let sy = (m.meta.aabb_max[1] - m.meta.aabb_min[1]) / 65535.0;
        let sz = (m.meta.aabb_max[2] - m.meta.aabb_min[2]) / 65535.0;
        let mut base_area = 0.0f64;
        for t in 0..tri_count {
            let (i0, i1, i2) = if !m.indices.is_empty() {
                (
                    m.indices[t * 3] as usize,
                    m.indices[t * 3 + 1] as usize,
                    m.indices[t * 3 + 2] as usize,
                )
            } else {
                (t * 3, t * 3 + 1, t * 3 + 2)
            };
            let ax =
                f64::from(m.positions[i1 * 3] as i32 - m.positions[i0 * 3] as i32) * f64::from(sx);
            let ay = f64::from(m.positions[i1 * 3 + 1] as i32 - m.positions[i0 * 3 + 1] as i32)
                * f64::from(sy);
            let az = f64::from(m.positions[i1 * 3 + 2] as i32 - m.positions[i0 * 3 + 2] as i32)
                * f64::from(sz);
            let bx =
                f64::from(m.positions[i2 * 3] as i32 - m.positions[i0 * 3] as i32) * f64::from(sx);
            let by = f64::from(m.positions[i2 * 3 + 1] as i32 - m.positions[i0 * 3 + 1] as i32)
                * f64::from(sy);
            let bz = f64::from(m.positions[i2 * 3 + 2] as i32 - m.positions[i0 * 3 + 2] as i32)
                * f64::from(sz);
            let cx = ay * bz - az * by;
            let cy = az * bx - ax * bz;
            let cz = ax * by - ay * bx;
            base_area += 0.5 * (cx * cx + cy * cy + cz * cz).sqrt();
        }
        let eff_area =
            base_area.max(0.01).powf(0.52) * (item.matrices.len() as f64).sqrt().min(200.0);
        let weight = (eff_area * zone_priority(&m.meta.zone)).max(0.01);
        total_weight += weight;
        records.push((item, tri_count, sx, sy, sz, base_area, weight));
    }

    let sun_len = (0.94f32 * 0.94 + 0.22 * 0.22 + 0.25 * 0.25).sqrt();
    let sun_dir = [-0.94 / sun_len, 0.22 / sun_len, -0.25 / sun_len];

    // Pre-generate deterministic per-record RNG seeds, then sample in parallel via rayon.
    let splats_per_rec: Vec<Vec<SplatRec>> = records
        .par_iter()
        .enumerate()
        .map(|(idx, (item, tri_count, sx, sy, sz, base_area, weight))| {
            let quota = ((weight / total_weight) * TARGET_SPLATS as f64)
                .round()
                .max(1.0) as usize;
            let m = item.mesh;
            let mat = item.mat;
            let tex = if mat.map_id >= 0 {
                tex_map.get(&(mat.map_id as usize))
            } else {
                None
            };
            let usx = (m.meta.uv_max[0] - m.meta.uv_min[0]) / 65535.0;
            let usy = (m.meta.uv_max[1] - m.meta.uv_min[1]) / 65535.0;
            let avg_tri_area = ((base_area * item.matrices.len() as f64) / quota as f64).max(0.002);
            let max_r = match m.meta.zone.as_str() {
                "lobby" | "corridor" => 0.22,
                "salim-inn" | "corner-canopy" => 0.65,
                "ground" => 140.0,
                "far-field" => 14.0,
                _ => 1.4,
            };
            let min_r = if m.meta.zone == "lobby" || m.meta.zone == "corridor" {
                0.02
            } else {
                0.04
            };
            let patch_r = ((avg_tri_area / std::f64::consts::PI).sqrt() as f32 * 0.58)
                .max(min_r)
                .min(max_r);

            let mut rng =
                Rng32(0x51a7_1337u32.wrapping_add((idx as u32).wrapping_mul(0x9e37_79b9)));
            let mut local = Vec::with_capacity(quota);

            for _ in 0..quota {
                let inst_idx =
                    (rng.next_f32() * item.matrices.len() as f32) as usize % item.matrices.len();
                let wm = item.matrices[inst_idx];
                let t = (rng.next_f32() * (*tri_count as f32)) as usize % *tri_count;
                let (i0, i1, i2) = if !m.indices.is_empty() {
                    (
                        m.indices[t * 3] as usize,
                        m.indices[t * 3 + 1] as usize,
                        m.indices[t * 3 + 2] as usize,
                    )
                } else {
                    (t * 3, t * 3 + 1, t * 3 + 2)
                };
                let mut r1 = rng.next_f32();
                let mut r2 = rng.next_f32();
                if r1 + r2 > 1.0 {
                    r1 = 1.0 - r1;
                    r2 = 1.0 - r2;
                }
                let r0 = 1.0 - r1 - r2;
                let dec_pos = |vi: usize| -> [f32; 3] {
                    [
                        m.meta.aabb_min[0] + m.positions[vi * 3] as f32 * sx,
                        m.meta.aabb_min[1] + m.positions[vi * 3 + 1] as f32 * sy,
                        m.meta.aabb_min[2] + m.positions[vi * 3 + 2] as f32 * sz,
                    ]
                };
                let p0 = dec_pos(i0);
                let p1 = dec_pos(i1);
                let p2 = dec_pos(i2);
                let [wx, wy, wz] = tf_point(
                    wm,
                    p0[0] * r0 + p1[0] * r1 + p2[0] * r2,
                    p0[1] * r0 + p1[1] * r1 + p2[1] * r2,
                    p0[2] * r0 + p1[2] * r1 + p2[2] * r2,
                );
                let n = tf_normal(
                    wm,
                    (m.normals[i0 * 3] as f32 * r0
                        + m.normals[i1 * 3] as f32 * r1
                        + m.normals[i2 * 3] as f32 * r2)
                        / 127.0,
                    (m.normals[i0 * 3 + 1] as f32 * r0
                        + m.normals[i1 * 3 + 1] as f32 * r1
                        + m.normals[i2 * 3 + 1] as f32 * r2)
                        / 127.0,
                    (m.normals[i0 * 3 + 2] as f32 * r0
                        + m.normals[i1 * 3 + 2] as f32 * r1
                        + m.normals[i2 * 3 + 2] as f32 * r2)
                        / 127.0,
                );

                let mut rc = mat.color[0];
                let mut gc = mat.color[1];
                let mut bc = mat.color[2];
                if let Some(ca) = &m.color_ao
                    && mat.vertex_colors
                {
                    rc *=
                        (ca[i0 * 4] as f32 * r0 + ca[i1 * 4] as f32 * r1 + ca[i2 * 4] as f32 * r2)
                            / 255.0;
                    gc *= (ca[i0 * 4 + 1] as f32 * r0
                        + ca[i1 * 4 + 1] as f32 * r1
                        + ca[i2 * 4 + 1] as f32 * r2)
                        / 255.0;
                    bc *= (ca[i0 * 4 + 2] as f32 * r0
                        + ca[i1 * 4 + 2] as f32 * r1
                        + ca[i2 * 4 + 2] as f32 * r2)
                        / 255.0;
                }
                if let Some(cols) = item.cols {
                    rc *= cols[inst_idx * 4] as f32 / 255.0;
                    gc *= cols[inst_idx * 4 + 1] as f32 / 255.0;
                    bc *= cols[inst_idx * 4 + 2] as f32 / 255.0;
                }
                if let (Some(tx), Some(uvs)) = (tex, &m.uvs) {
                    let u = m.meta.uv_min[0]
                        + (uvs[i0 * 2] as f32 * r0
                            + uvs[i1 * 2] as f32 * r1
                            + uvs[i2 * 2] as f32 * r2)
                            * usx;
                    let v = m.meta.uv_min[1]
                        + (uvs[i0 * 2 + 1] as f32 * r0
                            + uvs[i1 * 2 + 1] as f32 * r1
                            + uvs[i2 * 2 + 1] as f32 * r2)
                            * usy;
                    let [tr, tg, tb] = tx.sample(u * mat.map_repeat[0], v * mat.map_repeat[1]);
                    rc *= tr * tr;
                    gc *= tg * tg;
                    bc *= tb * tb;
                }
                let vert_ao = m.color_ao.as_ref().map_or(1.0, |ca| {
                    (ca[i0 * 4 + 3] as f32 * r0
                        + ca[i1 * 4 + 3] as f32 * r1
                        + ca[i2 * 4 + 3] as f32 * r2)
                        / 255.0
                });
                let sun_v = if let Some(sv) = &m.sun_vis {
                    (sv[i0] as f32 * r0 + sv[i1] as f32 * r1 + sv[i2] as f32 * r2) / 255.0
                } else if let Some(aos) = item.aos {
                    aos[inst_idx * 2 + 1] as f32 / 255.0
                } else {
                    1.0
                };
                let inst_ao = item.aos.map_or(1.0, |aos| aos[inst_idx * 2] as f32 / 255.0);
                let ao = vert_ao * inst_ao;
                let ndl = (n[0] * sun_dir[0] + n[1] * sun_dir[1] + n[2] * sun_dir[2]).max(0.0);
                let hemi = 0.48 + 0.52 * (0.5 + 0.5 * n[1]);
                let em = mat.emissive_intensity * 0.38;
                let tm = |c: f32| (c / (1.0 + c * 1.15)).clamp(0.0, 1.0).powf(1.0 / 2.2);
                let q = quat_from_normal_tangent(n, [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]]);
                local.push(SplatRec {
                    x: wx,
                    y: wy,
                    z: wz,
                    alpha: mat.opacity.clamp(0.75, 0.98),
                    r: tm(rc * (ao * (0.34 * hemi + 0.92 * ndl * sun_v) + 0.06)
                        + mat.emissive[0] * em),
                    g: tm(gc * (ao * (0.35 * hemi + 0.72 * ndl * sun_v) + 0.06)
                        + mat.emissive[1] * em),
                    b: tm(bc * (ao * (0.42 * hemi + 0.54 * ndl * sun_v) + 0.07)
                        + mat.emissive[2] * em),
                    sx: patch_r,
                    sy: patch_r,
                    sz: (patch_r * 0.14).max(0.015),
                    qx: q[0],
                    qy: q[1],
                    qz: q[2],
                });
            }
            local
        })
        .collect();

    let packed_pts: Vec<SplatRec> = splats_per_rec.into_iter().flatten().collect();
    let num_points = packed_pts.len();
    let (spz_gz, frac_bits, raw_bytes) = encode_spz_v2_gz(&packed_pts)?;
    fs::create_dir_all(out_dir)?;
    fs::write(out_dir.join("salim-world.spz"), &spz_gz)?;
    let man = serde_json::json!({
        "format": "spz-v2",
        "url": "/salim-inn/splats/salim-world.spz",
        "numPoints": num_points,
        "fractionalBits": frac_bits,
        "rawBytes": raw_bytes,
        "gzBytes": spz_gz.len(),
    });
    fs::write(
        out_dir.join("manifest.json"),
        serde_json::to_vec_pretty(&man).context("serialize splat manifest")?,
    )?;
    println!(
        "[salim-cook-cli] baked {} Gaussians (fractionalBits={}) -> {:.1} KiB (.spz)",
        num_points,
        frac_bits,
        spz_gz.len() as f64 / 1024.0
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::io::Read;

    #[test]
    fn encodes_valid_spz_v2_header() {
        let (gz, frac, raw_len) = encode_spz_v2_gz(&[SplatRec {
            x: 1.0,
            y: 2.0,
            z: -3.0,
            alpha: 0.9,
            r: 0.5,
            g: 0.4,
            b: 0.3,
            sx: 0.2,
            sy: 0.2,
            sz: 0.03,
            qx: 0.0,
            qy: 0.0,
            qz: 0.0,
        }])
        .expect("encode spz");
        assert_eq!(raw_len, 16 + 19);
        assert_eq!(frac, 12);
        let mut raw = Vec::new();
        GzDecoder::new(&gz[..])
            .read_to_end(&mut raw)
            .expect("gunzip");
        assert_eq!(&raw[0..4], &SPZ_MAGIC.to_le_bytes());
        assert_eq!(u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]), 1);
    }
}
