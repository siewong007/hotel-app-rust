//! Single-pass SSCN mesh packing and dequantization kernels for Salim Inn
//! WebGPU (`20 B/vertex`, `72 B/instance`) and WebGL2 (`Float32` attributes + `u8` AO/color) renderers.

/// Packs quantized SSCN mesh attributes into an existing byte buffer (zero-copy WASM scratch ready).
#[allow(clippy::too_many_arguments)]
pub fn pack_sscn_webgpu_vertices_into(
    out: &mut Vec<u8>,
    positions: &[u16],
    normals: &[i8],
    uvs: Option<&[u16]>,
    color_ao: Option<&[u8]>,
    sun_vis: Option<&[u8]>,
    car_kind: Option<&[u8]>,
    vertex_count: usize,
) -> Result<usize, String> {
    let pos_len = vertex_count
        .checked_mul(3)
        .ok_or_else(|| "SSCN vertex_count * 3 overflow".to_string())?;
    let uv_len = vertex_count
        .checked_mul(2)
        .ok_or_else(|| "SSCN vertex_count * 2 overflow".to_string())?;
    let ca_len = vertex_count
        .checked_mul(4)
        .ok_or_else(|| "SSCN vertex_count * 4 overflow".to_string())?;
    let byte_len = vertex_count
        .checked_mul(20)
        .ok_or_else(|| "SSCN vertex_count * 20 overflow".to_string())?;

    if positions.len() < pos_len {
        return Err("SSCN positions slice shorter than vertex_count * 3".to_string());
    }
    if normals.len() < pos_len {
        return Err("SSCN normals slice shorter than vertex_count * 3".to_string());
    }
    if let Some(uv) = uvs
        && uv.len() < uv_len
    {
        return Err("SSCN uvs slice shorter than vertex_count * 2".to_string());
    }
    if let Some(ca) = color_ao
        && ca.len() < ca_len
    {
        return Err("SSCN color_ao slice shorter than vertex_count * 4".to_string());
    }
    if let Some(sv) = sun_vis
        && sv.len() < vertex_count
    {
        return Err("SSCN sun_vis slice shorter than vertex_count".to_string());
    }
    if let Some(ck) = car_kind
        && ck.len() < vertex_count
    {
        return Err("SSCN car_kind slice shorter than vertex_count".to_string());
    }

    out.resize(byte_len, 0);
    for i in 0..vertex_count {
        let p_off = i * 3;
        let b = i * 20;

        let px = positions[p_off].to_le_bytes();
        let py = positions[p_off + 1].to_le_bytes();
        let pz = positions[p_off + 2].to_le_bytes();
        out[b..b + 2].copy_from_slice(&px);
        out[b + 2..b + 4].copy_from_slice(&py);
        out[b + 4..b + 6].copy_from_slice(&pz);

        let (r, g, bl, ao) = if let Some(ca) = color_ao {
            let ca_off = i * 4;
            (ca[ca_off], ca[ca_off + 1], ca[ca_off + 2], ca[ca_off + 3])
        } else {
            (255u8, 255u8, 255u8, 255u8)
        };
        let ao_u16 = ((u16::from(ao) << 8) | u16::from(ao)).to_le_bytes();
        out[b + 6..b + 8].copy_from_slice(&ao_u16);

        if let Some(uv) = uvs {
            let uv_off = i * 2;
            out[b + 8..b + 10].copy_from_slice(&uv[uv_off].to_le_bytes());
            out[b + 10..b + 12].copy_from_slice(&uv[uv_off + 1].to_le_bytes());
        } else {
            out[b + 8..b + 12].fill(0);
        }

        out[b + 12] = normals[p_off] as u8;
        out[b + 13] = normals[p_off + 1] as u8;
        out[b + 14] = normals[p_off + 2] as u8;

        let sv = sun_vis.map_or(255u8, |slice| slice[i]);
        let sv_norm = ((f32::from(sv) / 255.0) * 254.0 - 127.0).round() as i8;
        out[b + 15] = sv_norm as u8;

        out[b + 16] = r;
        out[b + 17] = g;
        out[b + 18] = bl;
        out[b + 19] = car_kind.map_or(0u8, |slice| slice[i]);
    }
    Ok(byte_len)
}

/// Packs quantized SSCN mesh attributes into the 20-byte interleaved WebGPU
/// vertex buffer layout matching `WebGpuEngine.packVertexBuffers`:
/// - bytes `0..6`:   pos (`3x u16` LE)
/// - bytes `6..8`:   ao (`u16` LE = `(ao << 8) | ao`)
/// - bytes `8..12`:  uv (`2x u16` LE, `0` when absent)
/// - bytes `12..15`: normal (`3x i8`)
/// - byte `15`:      sun_vis (`i8` = `round((sv / 255) * 254 - 127)`)
/// - bytes `16..19`: color rgb (`3x u8`, `255` when absent)
/// - byte `19`:      car_kind (`u8`, `0` when absent)
pub fn pack_sscn_webgpu_vertices(
    positions: &[u16],
    normals: &[i8],
    uvs: Option<&[u16]>,
    color_ao: Option<&[u8]>,
    sun_vis: Option<&[u8]>,
    car_kind: Option<&[u8]>,
    vertex_count: usize,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    pack_sscn_webgpu_vertices_into(
        &mut out,
        positions,
        normals,
        uvs,
        color_ao,
        sun_vis,
        car_kind,
        vertex_count,
    )?;
    Ok(out)
}

/// Packs instanced matrices + optional colors + AO/sun visibility into an existing byte buffer (`72 B/instance`).
pub fn pack_sscn_webgpu_instances_into(
    out: &mut Vec<u8>,
    matrices: &[f32],
    colors: Option<&[u8]>,
    ao_sun: Option<&[u8]>,
    instance_count: usize,
) -> Result<usize, String> {
    let mat_len = instance_count
        .checked_mul(16)
        .ok_or_else(|| "SSCN instance_count * 16 overflow".to_string())?;
    let col_len = instance_count
        .checked_mul(4)
        .ok_or_else(|| "SSCN instance_count * 4 overflow".to_string())?;
    let ao_len = instance_count
        .checked_mul(2)
        .ok_or_else(|| "SSCN instance_count * 2 overflow".to_string())?;
    let byte_len = instance_count
        .checked_mul(72)
        .ok_or_else(|| "SSCN instance_count * 72 overflow".to_string())?;

    if matrices.len() < mat_len {
        return Err("SSCN instance matrices slice shorter than instance_count * 16".to_string());
    }
    if let Some(col) = colors
        && col.len() < col_len
    {
        return Err("SSCN instance colors slice shorter than instance_count * 4".to_string());
    }
    if let Some(ao) = ao_sun
        && ao.len() < ao_len
    {
        return Err("SSCN instance ao_sun slice shorter than instance_count * 2".to_string());
    }

    out.resize(byte_len, 0);
    for i in 0..instance_count {
        let m_off = i * 16;
        let b = i * 72;
        for j in 0..16 {
            let bytes = matrices[m_off + j].to_le_bytes();
            let dst = b + j * 4;
            out[dst..dst + 4].copy_from_slice(&bytes);
        }
        if let Some(col) = colors {
            let c_off = i * 4;
            out[b + 64] = col[c_off];
            out[b + 65] = col[c_off + 1];
            out[b + 66] = col[c_off + 2];
            out[b + 67] = 255;
        } else {
            out[b + 64] = 255;
            out[b + 65] = 255;
            out[b + 66] = 255;
            out[b + 67] = 0;
        }
        if let Some(ao) = ao_sun {
            let a_off = i * 2;
            out[b + 68] = ao[a_off];
            out[b + 69] = ao[a_off + 1];
        } else {
            out[b + 68] = 255;
            out[b + 69] = 255;
        }
        out[b + 70] = 255;
        out[b + 71] = 255;
    }
    Ok(byte_len)
}

/// Packs instanced matrices + optional colors + AO/sun visibility into `72 B/instance`
/// matching `WebGpuEngine.addMeshBatch`.
pub fn pack_sscn_webgpu_instances(
    matrices: &[f32],
    colors: Option<&[u8]>,
    ao_sun: Option<&[u8]>,
    instance_count: usize,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    pack_sscn_webgpu_instances_into(&mut out, matrices, colors, ao_sun, instance_count)?;
    Ok(out)
}

#[inline]
fn hypot3(x: f32, y: f32, z: f32) -> f32 {
    (x * x + y * y + z * z).sqrt()
}

/// Computes world-space bounding sphere `[wx, wy, wz, radius]` over `instance_count`
/// column-major `4x4` transforms matching `WebGpuEngine.computeWorldSphere`.
pub fn compute_instanced_world_sphere(
    local_sphere: &[f32],
    world_mat: &[f32],
    instance_matrices: &[f32],
    instance_count: usize,
) -> Result<[f32; 4], String> {
    if local_sphere.len() < 4 || world_mat.len() < 16 {
        return Err("Invalid sphere or world matrix length".to_string());
    }
    if instance_count == 0 {
        let wx = world_mat[0] * local_sphere[0]
            + world_mat[4] * local_sphere[1]
            + world_mat[8] * local_sphere[2]
            + world_mat[12];
        let wy = world_mat[1] * local_sphere[0]
            + world_mat[5] * local_sphere[1]
            + world_mat[9] * local_sphere[2]
            + world_mat[13];
        let wz = world_mat[2] * local_sphere[0]
            + world_mat[6] * local_sphere[1]
            + world_mat[10] * local_sphere[2]
            + world_mat[14];
        let sc = hypot3(world_mat[0], world_mat[1], world_mat[2])
            .max(hypot3(world_mat[4], world_mat[5], world_mat[6]))
            .max(hypot3(world_mat[8], world_mat[9], world_mat[10]));
        return Ok([wx, wy, wz, local_sphere[3] * sc]);
    }
    let mat_len = instance_count
        .checked_mul(16)
        .ok_or_else(|| "Instance count * 16 overflow".to_string())?;
    if instance_matrices.len() < mat_len {
        return Err("Instance matrices shorter than instance_count * 16".to_string());
    }

    let bs0 = local_sphere[0];
    let bs1 = local_sphere[1];
    let bs2 = local_sphere[2];
    let bs3 = local_sphere[3];

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    let mut max_r = 0.0f32;

    for i in 0..instance_count {
        let o = i * 16;
        let x = instance_matrices[o] * bs0
            + instance_matrices[o + 4] * bs1
            + instance_matrices[o + 8] * bs2
            + instance_matrices[o + 12];
        let y = instance_matrices[o + 1] * bs0
            + instance_matrices[o + 5] * bs1
            + instance_matrices[o + 9] * bs2
            + instance_matrices[o + 13];
        let z = instance_matrices[o + 2] * bs0
            + instance_matrices[o + 6] * bs1
            + instance_matrices[o + 10] * bs2
            + instance_matrices[o + 14];

        let sc = hypot3(
            instance_matrices[o],
            instance_matrices[o + 1],
            instance_matrices[o + 2],
        )
        .max(hypot3(
            instance_matrices[o + 4],
            instance_matrices[o + 5],
            instance_matrices[o + 6],
        ))
        .max(hypot3(
            instance_matrices[o + 8],
            instance_matrices[o + 9],
            instance_matrices[o + 10],
        ));

        max_r = max_r.max(bs3 * sc);
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
    }

    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let cz = (min_z + max_z) * 0.5;
    let rx = hypot3(max_x - cx, max_y - cy, max_z - cz) + max_r;
    let wx = world_mat[0] * cx + world_mat[4] * cy + world_mat[8] * cz + world_mat[12];
    let wy = world_mat[1] * cx + world_mat[5] * cy + world_mat[9] * cz + world_mat[13];
    let wz = world_mat[2] * cx + world_mat[6] * cy + world_mat[10] * cz + world_mat[14];
    Ok([wx, wy, wz, rx])
}

pub fn dequantize_positions(
    q: &[u16],
    min_xyz: &[f32],
    max_xyz: &[f32],
) -> Result<Vec<f32>, String> {
    if min_xyz.len() < 3 || max_xyz.len() < 3 {
        return Err("min/max xyz must have 3 elements".to_string());
    }
    let n = q.len() / 3;
    let mut out = vec![0.0f32; n * 3];
    let sx = (max_xyz[0] - min_xyz[0]) / 65535.0;
    let sy = (max_xyz[1] - min_xyz[1]) / 65535.0;
    let sz = (max_xyz[2] - min_xyz[2]) / 65535.0;
    for i in 0..n {
        let base = i * 3;
        out[base] = min_xyz[0] + f32::from(q[base]) * sx;
        out[base + 1] = min_xyz[1] + f32::from(q[base + 1]) * sy;
        out[base + 2] = min_xyz[2] + f32::from(q[base + 2]) * sz;
    }
    Ok(out)
}

pub fn dequantize_normals(q: &[i8]) -> Vec<f32> {
    let inv = 1.0f32 / 127.0f32;
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        use core::arch::wasm32::*;
        let mut out = vec![0.0f32; q.len()];
        let inv_v = f32x4_splat(inv);
        let mut i = 0usize;
        let simd_end = q.len() & !3;
        while i < simd_end {
            let v = i32x4(
                i32::from(q[i]),
                i32::from(q[i + 1]),
                i32::from(q[i + 2]),
                i32::from(q[i + 3]),
            );
            let scaled = f32x4_mul(f32x4_convert_i32x4(v), inv_v);
            // SAFETY: `out` has `q.len()` elements and `i + 4 <= simd_end <= q.len()`.
            unsafe {
                v128_store(out.as_mut_ptr().add(i).cast(), scaled);
            }
            i += 4;
        }
        while i < q.len() {
            out[i] = f32::from(q[i]) * inv;
            i += 1;
        }
        return out;
    }
    #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
    {
        q.iter().map(|&v| f32::from(v) * inv).collect()
    }
}

pub fn dequantize_uvs(q: &[u16], min_uv: &[f32], max_uv: &[f32]) -> Result<Vec<f32>, String> {
    if min_uv.len() < 2 || max_uv.len() < 2 {
        return Err("min/max uv must have 2 elements".to_string());
    }
    let n = q.len() / 2;
    let mut out = vec![0.0f32; n * 2];
    let su = (max_uv[0] - min_uv[0]) / 65535.0;
    let sv = (max_uv[1] - min_uv[1]) / 65535.0;
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        use core::arch::wasm32::*;
        let min_v = f32x4(min_uv[0], min_uv[1], min_uv[0], min_uv[1]);
        let scale_v = f32x4(su, sv, su, sv);
        let mut i = 0usize;
        while i + 1 < n {
            let base = i * 2;
            let qv = u32x4(
                u32::from(q[base]),
                u32::from(q[base + 1]),
                u32::from(q[base + 2]),
                u32::from(q[base + 3]),
            );
            let uv = f32x4_add(min_v, f32x4_mul(f32x4_convert_u32x4(qv), scale_v));
            // SAFETY: `out` has `n * 2` elements and `base + 4 <= n * 2`.
            unsafe {
                v128_store(out.as_mut_ptr().add(base).cast(), uv);
            }
            i += 2;
        }
        if i < n {
            let base = i * 2;
            out[base] = min_uv[0] + f32::from(q[base]) * su;
            out[base + 1] = min_uv[1] + f32::from(q[base + 1]) * sv;
        }
        return Ok(out);
    }
    #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
    {
        for i in 0..n {
            let base = i * 2;
            out[base] = min_uv[0] + f32::from(q[base]) * su;
            out[base + 1] = min_uv[1] + f32::from(q[base + 1]) * sv;
        }
        Ok(out)
    }
}

/// Returns tightly packed `[ao_sun (2 * vertex_count bytes), rgb (3 * vertex_count bytes if requested)]`.
pub fn split_color_ao_sun(
    color_ao: Option<&[u8]>,
    sun_vis: Option<&[u8]>,
    vertex_count: usize,
    needs_vertex_colors: bool,
) -> Result<Vec<u8>, String> {
    let ca_len = vertex_count
        .checked_mul(4)
        .ok_or_else(|| "vertex_count * 4 overflow".to_string())?;
    let ao_len = vertex_count
        .checked_mul(2)
        .ok_or_else(|| "vertex_count * 2 overflow".to_string())?;
    if let Some(ca) = color_ao
        && ca.len() < ca_len
    {
        return Err("color_ao slice shorter than vertex_count * 4".to_string());
    }
    if let Some(sv) = sun_vis
        && sv.len() < vertex_count
    {
        return Err("sun_vis slice shorter than vertex_count".to_string());
    }

    let include_rgb = needs_vertex_colors && color_ao.is_some();
    let total_len = if include_rgb {
        let rgb_len = vertex_count
            .checked_mul(3)
            .ok_or_else(|| "vertex_count * 3 overflow".to_string())?;
        ao_len
            .checked_add(rgb_len)
            .ok_or_else(|| "color_ao output length overflow".to_string())?
    } else {
        ao_len
    };
    let mut out = vec![255u8; total_len];

    if let Some(ca) = color_ao {
        if include_rgb {
            for i in 0..vertex_count {
                let ca_off = i * 4;
                let ao_off = i * 2;
                let rgb_off = ao_len + i * 3;
                out[rgb_off] = ca[ca_off];
                out[rgb_off + 1] = ca[ca_off + 1];
                out[rgb_off + 2] = ca[ca_off + 2];
                out[ao_off] = ca[ca_off + 3];
                out[ao_off + 1] = sun_vis.map_or(255, |s| s[i]);
            }
        } else {
            for i in 0..vertex_count {
                let ao_off = i * 2;
                out[ao_off] = ca[i * 4 + 3];
                out[ao_off + 1] = sun_vis.map_or(255, |s| s[i]);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_webgpu_vertex_bytes_matching_reference_layout() {
        let positions = [100u16, 200, 300, 65535, 0, 512];
        let normals = [127i8, 0, -127, -64, 64, 32];
        let uvs = [1024u16, 2048, 4096, 8192];
        let color_ao = [10u8, 20, 30, 180, 200, 210, 220, 40];
        let sun_vis = [0u8, 255];
        let car_kind = [0u8, 3];

        let packed = pack_sscn_webgpu_vertices(
            &positions,
            &normals,
            Some(&uvs),
            Some(&color_ao),
            Some(&sun_vis),
            Some(&car_kind),
            2,
        )
        .expect("pack vertices");
        assert_eq!(packed.len(), 40);

        // Vertex 0 checks
        assert_eq!(u16::from_le_bytes([packed[0], packed[1]]), 100);
        assert_eq!(u16::from_le_bytes([packed[6], packed[7]]), (180 << 8) | 180);
        assert_eq!(u16::from_le_bytes([packed[8], packed[9]]), 1024);
        assert_eq!(packed[12] as i8, 127);
        assert_eq!(packed[15] as i8, -127);
        assert_eq!(&packed[16..20], &[10, 20, 30, 0]);

        // Vertex 1 checks
        assert_eq!(packed[35] as i8, 127);
        assert_eq!(&packed[36..40], &[200, 210, 220, 3]);
    }

    #[test]
    fn packs_instances_and_computes_world_sphere() {
        #[rustfmt::skip]
        let ident = [
            1.0f32, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ];
        let mut mats = Vec::with_capacity(32);
        mats.extend_from_slice(&ident);
        let mut m2 = ident;
        m2[12] = 10.0;
        m2[13] = 4.0;
        m2[14] = -6.0;
        mats.extend_from_slice(&m2);

        let inst = pack_sscn_webgpu_instances(&mats, None, None, 2).expect("pack instances");
        assert_eq!(inst.len(), 144);
        assert_eq!(&inst[64..72], &[255, 255, 255, 0, 255, 255, 255, 255]);

        let sphere = compute_instanced_world_sphere(&[0.0, 0.0, 0.0, 1.5], &ident, &mats, 2)
            .expect("world sphere");
        assert!((sphere[0] - 5.0).abs() < 1e-5);
        assert!((sphere[1] - 2.0).abs() < 1e-5);
        assert!((sphere[2] + 3.0).abs() < 1e-5);
        // half-diag(10, 4, -6) + max_r(1.5) = hypot(5,2,3) + 1.5
        let expected_r = (25.0f32 + 4.0 + 9.0).sqrt() + 1.5;
        assert!((sphere[3] - expected_r).abs() < 1e-4);
    }

    #[test]
    fn dequantizes_positions_normals_uvs_and_splits_color_ao() {
        let pos = dequantize_positions(&[0, 65535, 32767], &[-10.0, 0.0, 5.0], &[10.0, 20.0, 15.0])
            .expect("deq pos");
        assert!((pos[0] + 10.0).abs() < 1e-5);
        assert!((pos[1] - 20.0).abs() < 1e-5);
        let norm = dequantize_normals(&[127, -127, 0]);
        assert!((norm[0] - 1.0).abs() < 1e-5);
        assert!((norm[1] + 1.0).abs() < 1e-5);
        let uv = dequantize_uvs(&[0, 65535], &[0.0, 0.25], &[1.0, 0.75]).expect("deq uv");
        assert!((uv[0] - 0.0).abs() < 1e-5);
        assert!((uv[1] - 0.75).abs() < 1e-5);

        let split =
            split_color_ao_sun(Some(&[11, 22, 33, 44]), Some(&[99]), 1, true).expect("split");
        assert_eq!(split, vec![44, 99, 11, 22, 33]);
    }

    #[test]
    fn scratch_buffer_reuse_matches_owned_packing() {
        let mut scratch = Vec::new();
        let pos = [1u16, 2, 3, 4, 5, 6];
        let norm = [10i8, -20, 30, -40, 50, -60];
        let owned =
            pack_sscn_webgpu_vertices(&pos, &norm, None, None, None, None, 2).expect("owned");
        let n =
            pack_sscn_webgpu_vertices_into(&mut scratch, &pos, &norm, None, None, None, None, 2)
                .expect("into");
        assert_eq!(n, owned.len());
        assert_eq!(&scratch[..n], owned.as_slice());

        let shrink_pos = [7u16, 8, 9];
        let shrink_norm = [1i8, 2, 3];
        let small = pack_sscn_webgpu_vertices(&shrink_pos, &shrink_norm, None, None, None, None, 1)
            .expect("small");
        let n2 = pack_sscn_webgpu_vertices_into(
            &mut scratch,
            &shrink_pos,
            &shrink_norm,
            None,
            None,
            None,
            None,
            1,
        )
        .expect("into smaller");
        assert_eq!(n2, small.len());
        assert_eq!(&scratch[..n2], small.as_slice());
    }

    #[test]
    fn overflow_vertex_and_instance_counts_return_errors_instead_of_wrapping() {
        let mut scratch = Vec::new();
        let huge_vertices = (usize::MAX / 20) + 1;
        assert!(
            pack_sscn_webgpu_vertices_into(
                &mut scratch,
                &[],
                &[],
                None,
                None,
                None,
                None,
                huge_vertices
            )
            .is_err()
        );
        let huge_instances = (usize::MAX / 72) + 1;
        assert!(
            pack_sscn_webgpu_instances_into(&mut scratch, &[], None, None, huge_instances).is_err()
        );
        assert!(
            compute_instanced_world_sphere(&[0.0; 4], &[0.0; 16], &[], (usize::MAX / 16) + 1)
                .is_err()
        );
        assert!(split_color_ao_sun(Some(&[]), None, (usize::MAX / 4) + 1, true).is_err());
    }

    proptest::proptest! {
        #[test]
        fn prop_pack_vertices_and_instances_reject_short_or_overflow_inputs(
            vertex_count in (1000usize..=1_000_000usize),
        ) {
            let mut scratch = Vec::new();
            proptest::prop_assert!(
                pack_sscn_webgpu_vertices_into(
                    &mut scratch,
                    &[0u16; 6],
                    &[0i8; 6],
                    None,
                    None,
                    None,
                    None,
                    vertex_count
                )
                .is_err()
            );
            proptest::prop_assert!(
                pack_sscn_webgpu_instances_into(&mut scratch, &[0.0f32; 16], None, None, vertex_count)
                    .is_err()
            );
        }

        #[test]
        fn prop_dequantize_normals_is_unit_bounded_and_world_sphere_encloses_instances(
            nx in proptest::prelude::any::<i8>(),
            ny in proptest::prelude::any::<i8>(),
            nz in proptest::prelude::any::<i8>(),
            offsets in proptest::collection::vec((-50.0f32..=50.0f32, -50.0f32..=50.0f32, -50.0f32..=50.0f32), 1..=8),
            local_r in 0.1f32..=10.0f32,
        ) {
            let norm = dequantize_normals(&[nx, ny, nz]);
            proptest::prop_assert_eq!(norm.len(), 3);
            for (raw, v) in [nx, ny, nz].into_iter().zip(norm) {
                proptest::prop_assert!(v.is_finite());
                proptest::prop_assert!(v.abs() <= (128.0f32 / 127.0f32) + 1e-5);
                proptest::prop_assert!((v - (f32::from(raw) / 127.0f32)).abs() <= 1e-6);
            }

            #[rustfmt::skip]
            let ident = [
                1.0f32, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ];
            let mut mats = Vec::with_capacity(offsets.len() * 16);
            for &(tx, ty, tz) in &offsets {
                let mut m = ident;
                m[12] = tx;
                m[13] = ty;
                m[14] = tz;
                mats.extend_from_slice(&m);
            }
            let sphere = compute_instanced_world_sphere(&[0.0, 0.0, 0.0, local_r], &ident, &mats, offsets.len())
                .expect("world sphere succeeds");
            for (tx, ty, tz) in offsets {
                let dist = ((sphere[0] - tx).powi(2) + (sphere[1] - ty).powi(2) + (sphere[2] - tz).powi(2)).sqrt();
                proptest::prop_assert!(dist + local_r <= sphere[3] + 1e-3);
            }
        }
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    #[kani::proof]
    fn prove_vertex_and_instance_packers_never_overflow() {
        let count_u32: u32 = kani::any();
        kani::assume(count_u32 > 0);
        let count = count_u32 as usize;
        let mut scratch = Vec::new();
        assert!(
            pack_sscn_webgpu_vertices_into(&mut scratch, &[], &[], None, None, None, None, count,)
                .is_err()
        );
        assert!(pack_sscn_webgpu_instances_into(&mut scratch, &[], None, None, count).is_err());
    }
}
