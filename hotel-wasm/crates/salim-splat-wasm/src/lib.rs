pub mod sscn;

use std::cell::RefCell;
use std::sync::LazyLock;

use wasm_bindgen::prelude::*;

thread_local! {
    static SCRATCH_U8: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static SCRATCH_F32: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

#[wasm_bindgen]
pub fn salim_scratch_ptr() -> u32 {
    SCRATCH_U8.with(|cell| cell.borrow().as_ptr() as u32)
}

#[wasm_bindgen]
pub fn salim_scratch_f32_ptr() -> u32 {
    SCRATCH_F32.with(|cell| cell.borrow().as_ptr() as u32)
}

#[inline]
fn opt_slice<T>(slice: &[T]) -> Option<&[T]> {
    (!slice.is_empty()).then_some(slice)
}

const SPZ_MAGIC: u32 = 0x5053_474e; // 'NGSP' little-endian
const SPZ_VERSION: u32 = 2;
const SH_C0: f32 = 0.282_094_8;
const SPZ_COLOR_SCALE: f32 = 0.15;

static SPZ_ALPHA_LUT: LazyLock<[f32; 256]> = LazyLock::new(|| {
    let inv_255 = 1.0f32 / 255.0f32;
    let mut lut = [0.0f32; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        *slot = (i as f32) * inv_255;
    }
    lut
});

static SPZ_SH0_LUT: LazyLock<[f32; 256]> = LazyLock::new(|| {
    let inv_255 = 1.0f32 / 255.0f32;
    let inv_color_scale = 1.0f32 / SPZ_COLOR_SCALE;
    let mut lut = [0.0f32; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let dc = ((i as f32) * inv_255 - 0.5) * inv_color_scale;
        *slot = (0.5 + SH_C0 * dc).clamp(0.0, 1.0);
    }
    lut
});

static SPZ_SCALE_LUT: LazyLock<[f32; 256]> = LazyLock::new(|| {
    let mut lut = [0.0f32; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        *slot = ((i as f32) * 0.0625 - 10.0).exp();
    }
    lut
});

#[inline]
fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Decodes an uncompressed SPZ v2 byte slice directly into an existing `Vec<f32>`
/// using the interleaved 16-float (`64 B`) GPU storage splat layout.
pub fn decode_spz_v2_into(out: &mut Vec<f32>, raw: &[u8]) -> Result<u32, String> {
    if raw.len() < 16 {
        return Err("SPZ buffer too small".to_string());
    }
    let magic = read_u32_le(raw, 0);
    if magic != SPZ_MAGIC {
        return Err(format!("Invalid SPZ magic: 0x{magic:x}"));
    }
    let version = read_u32_le(raw, 4);
    if version != SPZ_VERSION {
        return Err(format!("Unsupported SPZ version: {version}"));
    }

    let num_points = read_u32_le(raw, 8) as usize;
    let fractional_bits = raw[13];
    let expected = 16usize
        .checked_add(
            num_points
                .checked_mul(19)
                .ok_or_else(|| "SPZ point count overflow".to_string())?,
        )
        .ok_or_else(|| "SPZ byte size overflow".to_string())?;
    if raw.len() < expected {
        return Err(format!(
            "Truncated SPZ payload: expected >= {expected}, got {}",
            raw.len()
        ));
    }

    let pos_scale = 1.0f32 / ((1u32 << fractional_bits.min(30)) as f32);
    let pos_base = 16usize;
    let alp_base = pos_base + num_points * 9;
    let col_base = alp_base + num_points;
    let scl_base = col_base + num_points * 3;
    let rot_base = scl_base + num_points * 3;

    out.resize(num_points * 16, 0.0);
    let alpha_lut = &*SPZ_ALPHA_LUT;
    let sh0_lut = &*SPZ_SH0_LUT;
    let scale_lut = &*SPZ_SCALE_LUT;
    let inv_127_5 = 1.0f32 / 127.5f32;

    for i in 0..num_points {
        let out_off = i * 16;
        let p_off = pos_base + i * 9;
        let c_off = col_base + i * 3;
        let s_off = scl_base + i * 3;
        let r_off = rot_base + i * 3;

        // 24-bit signed little-endian coordinates
        for c in 0..3 {
            let b0 = raw[p_off + c * 3] as u32;
            let b1 = (raw[p_off + c * 3 + 1] as u32) << 8;
            let b2 = (raw[p_off + c * 3 + 2] as u32) << 16;
            let mut q = (b0 | b1 | b2) as i32;
            if (q & 0x0080_0000) != 0 {
                q -= 0x0100_0000;
            }
            out[out_off + c] = (q as f32) * pos_scale;
        }

        out[out_off + 3] = alpha_lut[raw[alp_base + i] as usize];

        // SH0 DC color decode
        for c in 0..3 {
            out[out_off + 4 + c] = sh0_lut[raw[c_off + c] as usize];
        }
        out[out_off + 7] = 0.0;

        // Log-scale exponentiation
        for c in 0..3 {
            out[out_off + 8 + c] = scale_lut[raw[s_off + c] as usize];
        }
        out[out_off + 11] = 0.0;

        // Reconstruct unit quaternion from quantized xyz
        let qx = (raw[r_off] as f32 - 127.5) * inv_127_5;
        let qy = (raw[r_off + 1] as f32 - 127.5) * inv_127_5;
        let qz = (raw[r_off + 2] as f32 - 127.5) * inv_127_5;
        let w_sq = (1.0 - qx * qx - qy * qy - qz * qz).max(0.0);
        let qw = w_sq.sqrt();
        let norm = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt();
        let inv_len = if norm > 0.0 { 1.0 / norm } else { 1.0 };

        out[out_off + 12] = qx * inv_len;
        out[out_off + 13] = qy * inv_len;
        out[out_off + 14] = qz * inv_len;
        out[out_off + 15] = qw * inv_len;
    }

    Ok(num_points as u32)
}

/// Decodes an uncompressed SPZ v2 byte slice into a newly allocated interleaved `Vec<f32>`.
pub fn decode_spz_v2_to_packed(raw: &[u8]) -> Result<(u32, Vec<f32>), String> {
    let mut out = Vec::new();
    let count = decode_spz_v2_into(&mut out, raw)?;
    Ok((count, out))
}

#[wasm_bindgen]
pub fn spz_v2_point_count(raw: &[u8]) -> Result<u32, JsValue> {
    if raw.len() < 16 {
        return Err(JsValue::from_str("SPZ buffer too small"));
    }
    if read_u32_le(raw, 0) != SPZ_MAGIC {
        return Err(JsValue::from_str("Invalid SPZ magic"));
    }
    if read_u32_le(raw, 4) != SPZ_VERSION {
        return Err(JsValue::from_str("Unsupported SPZ version"));
    }
    Ok(read_u32_le(raw, 8))
}

#[wasm_bindgen]
pub fn decode_and_pack_spz_v2(raw: &[u8]) -> Result<Vec<f32>, JsValue> {
    decode_spz_v2_to_packed(raw)
        .map(|(_, packed)| packed)
        .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn decode_and_pack_spz_v2_into_scratch(raw: &[u8]) -> Result<u32, JsValue> {
    SCRATCH_F32.with(|cell| {
        let mut scratch = cell.borrow_mut();
        decode_spz_v2_into(&mut scratch, raw).map_err(|e| JsValue::from_str(&e))
    })
}

#[wasm_bindgen]
pub fn pack_sscn_webgpu_vertices(
    positions: &[u16],
    normals: &[i8],
    uvs: &[u16],
    color_ao: &[u8],
    sun_vis: &[u8],
    car_kind: &[u8],
    vertex_count: u32,
) -> Result<Vec<u8>, JsValue> {
    sscn::pack_sscn_webgpu_vertices(
        positions,
        normals,
        opt_slice(uvs),
        opt_slice(color_ao),
        opt_slice(sun_vis),
        opt_slice(car_kind),
        vertex_count as usize,
    )
    .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn pack_sscn_webgpu_instances(
    matrices: &[f32],
    colors: &[u8],
    ao_sun: &[u8],
    instance_count: u32,
) -> Result<Vec<u8>, JsValue> {
    sscn::pack_sscn_webgpu_instances(
        matrices,
        opt_slice(colors),
        opt_slice(ao_sun),
        instance_count as usize,
    )
    .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn compute_instanced_world_sphere(
    local_sphere: &[f32],
    world_mat: &[f32],
    instance_matrices: &[f32],
    instance_count: u32,
) -> Result<Vec<f32>, JsValue> {
    sscn::compute_instanced_world_sphere(
        local_sphere,
        world_mat,
        instance_matrices,
        instance_count as usize,
    )
    .map(|arr| arr.to_vec())
    .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn dequantize_sscn_positions(
    q: &[u16],
    min_xyz: &[f32],
    max_xyz: &[f32],
) -> Result<Vec<f32>, JsValue> {
    sscn::dequantize_positions(q, min_xyz, max_xyz).map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn dequantize_sscn_normals(q: &[i8]) -> Vec<f32> {
    sscn::dequantize_normals(q)
}

#[wasm_bindgen]
pub fn dequantize_sscn_uvs(q: &[u16], min_uv: &[f32], max_uv: &[f32]) -> Result<Vec<f32>, JsValue> {
    sscn::dequantize_uvs(q, min_uv, max_uv).map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn pack_sscn_webgpu_vertices_into_scratch(
    positions: &[u16],
    normals: &[i8],
    uvs: &[u16],
    color_ao: &[u8],
    sun_vis: &[u8],
    car_kind: &[u8],
    vertex_count: u32,
) -> Result<u32, JsValue> {
    SCRATCH_U8.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let len = sscn::pack_sscn_webgpu_vertices_into(
            &mut scratch,
            positions,
            normals,
            opt_slice(uvs),
            opt_slice(color_ao),
            opt_slice(sun_vis),
            opt_slice(car_kind),
            vertex_count as usize,
        )
        .map_err(|e| JsValue::from_str(&e))?;
        Ok(len as u32)
    })
}

#[wasm_bindgen]
pub fn pack_sscn_webgpu_instances_into_scratch(
    matrices: &[f32],
    colors: &[u8],
    ao_sun: &[u8],
    instance_count: u32,
) -> Result<u32, JsValue> {
    SCRATCH_U8.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let len = sscn::pack_sscn_webgpu_instances_into(
            &mut scratch,
            matrices,
            opt_slice(colors),
            opt_slice(ao_sun),
            instance_count as usize,
        )
        .map_err(|e| JsValue::from_str(&e))?;
        Ok(len as u32)
    })
}

#[wasm_bindgen]
pub fn split_sscn_color_ao_sun(
    color_ao: &[u8],
    sun_vis: &[u8],
    vertex_count: u32,
    needs_vertex_colors: bool,
) -> Result<Vec<u8>, JsValue> {
    sscn::split_color_ao_sun(
        opt_slice(color_ao),
        opt_slice(sun_vis),
        vertex_count as usize,
        needs_vertex_colors,
    )
    .map_err(|e| JsValue::from_str(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestPoint {
        pos: [f32; 3],
        alpha: u8,
        col: [u8; 3],
        scl: [u8; 3],
        rot: [u8; 3],
    }

    fn make_spz(points: &[TestPoint]) -> Vec<u8> {
        let n = points.len();
        let frac = 12u8;
        let scale = (1u32 << frac) as f32;
        let mut raw = vec![0u8; 16 + n * 19];
        raw[0..4].copy_from_slice(&SPZ_MAGIC.to_le_bytes());
        raw[4..8].copy_from_slice(&SPZ_VERSION.to_le_bytes());
        raw[8..12].copy_from_slice(&(n as u32).to_le_bytes());
        raw[12] = 0;
        raw[13] = frac;

        let mut pos_off = 16;
        let alp_base = pos_off + n * 9;
        let mut col_off = alp_base + n;
        let mut scl_off = col_off + n * 3;
        let mut rot_off = scl_off + n * 3;

        for (idx, pt) in points.iter().enumerate() {
            for v in pt.pos {
                let mut q = (v * scale).round() as i32;
                if q < 0 {
                    q += 0x0100_0000;
                }
                raw[pos_off] = (q & 0xff) as u8;
                raw[pos_off + 1] = ((q >> 8) & 0xff) as u8;
                raw[pos_off + 2] = ((q >> 16) & 0xff) as u8;
                pos_off += 3;
            }
            raw[alp_base + idx] = pt.alpha;
            raw[col_off..col_off + 3].copy_from_slice(&pt.col);
            col_off += 3;
            raw[scl_off..scl_off + 3].copy_from_slice(&pt.scl);
            scl_off += 3;
            raw[rot_off..rot_off + 3].copy_from_slice(&pt.rot);
            rot_off += 3;
        }
        raw
    }

    #[test]
    fn decodes_signed_positions_and_unit_quaternion() {
        let raw = make_spz(&[
            TestPoint {
                pos: [-2.5, 4.25, 0.125],
                alpha: 255,
                col: [128, 200, 64],
                scl: [128, 128, 128],
                rot: [128, 128, 128],
            },
            TestPoint {
                pos: [1.0, -0.5, 3.75],
                alpha: 0,
                col: [0, 255, 128],
                scl: [96, 112, 144],
                rot: [191, 128, 128],
            },
        ]);
        let (count, packed) = decode_spz_v2_to_packed(&raw).expect("valid SPZ");
        assert_eq!(count, 2);
        assert_eq!(packed.len(), 32);

        assert!((packed[0] - (-2.5)).abs() < 1e-3);
        assert!((packed[1] - 4.25).abs() < 1e-3);
        assert!((packed[2] - 0.125).abs() < 1e-3);
        assert!((packed[3] - 1.0).abs() < 1e-5);

        let qlen =
            (packed[12].powi(2) + packed[13].powi(2) + packed[14].powi(2) + packed[15].powi(2))
                .sqrt();
        assert!((qlen - 1.0).abs() < 1e-5);

        assert!((packed[16] - 1.0).abs() < 1e-3);
        assert!((packed[17] - (-0.5)).abs() < 1e-3);
        assert_eq!(packed[19], 0.0);
    }

    #[test]
    fn rejects_bad_magic_and_truncated_payload() {
        let mut raw = make_spz(&[TestPoint {
            pos: [0.0, 0.0, 0.0],
            alpha: 255,
            col: [128; 3],
            scl: [128; 3],
            rot: [128; 3],
        }]);
        raw[0] = 0;
        assert!(decode_spz_v2_to_packed(&raw).is_err());

        let valid = make_spz(&[TestPoint {
            pos: [0.0, 0.0, 0.0],
            alpha: 255,
            col: [128; 3],
            scl: [128; 3],
            rot: [128; 3],
        }]);
        assert!(decode_spz_v2_to_packed(&valid[..valid.len() - 1]).is_err());
    }

    #[test]
    fn reuses_scratch_buffer_across_spz_decodes() {
        let two = make_spz(&[
            TestPoint {
                pos: [1.0, 2.0, 3.0],
                alpha: 255,
                col: [128; 3],
                scl: [128; 3],
                rot: [128; 3],
            },
            TestPoint {
                pos: [-1.0, -2.0, -3.0],
                alpha: 128,
                col: [200, 100, 50],
                scl: [140; 3],
                rot: [128; 3],
            },
        ]);
        let one = make_spz(&[TestPoint {
            pos: [0.5, -0.5, 0.25],
            alpha: 200,
            col: [64, 128, 192],
            scl: [110; 3],
            rot: [128; 3],
        }]);

        let mut scratch = Vec::new();
        let n2 = decode_spz_v2_into(&mut scratch, &two).expect("first decode");
        assert_eq!(n2, 2);
        assert_eq!(scratch.len(), 32);
        let cap_after_two = scratch.capacity();

        let n1 = decode_spz_v2_into(&mut scratch, &one).expect("second decode");
        assert_eq!(n1, 1);
        assert_eq!(scratch.len(), 16);
        assert!(scratch.capacity() >= cap_after_two);
        assert!((scratch[0] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn spz_luts_match_scalar_formulas_bit_exact() {
        let inv_255 = 1.0f32 / 255.0f32;
        let inv_color_scale = 1.0f32 / SPZ_COLOR_SCALE;
        for b in 0..=255u8 {
            let idx = b as usize;
            let expected_alpha = (b as f32) * inv_255;
            assert_eq!(SPZ_ALPHA_LUT[idx].to_bits(), expected_alpha.to_bits());

            let dc = ((b as f32) * inv_255 - 0.5) * inv_color_scale;
            let expected_sh0 = (0.5 + SH_C0 * dc).clamp(0.0, 1.0);
            assert_eq!(SPZ_SH0_LUT[idx].to_bits(), expected_sh0.to_bits());

            let expected_scale = ((b as f32) * 0.0625 - 10.0).exp();
            assert_eq!(SPZ_SCALE_LUT[idx].to_bits(), expected_scale.to_bits());
        }
    }
}
