import {
  compute_instanced_world_sphere,
  dequantize_sscn_normals,
  dequantize_sscn_positions,
  dequantize_sscn_uvs,
  pack_sscn_webgpu_instances,
  pack_sscn_webgpu_instances_into_scratch,
  pack_sscn_webgpu_vertices,
  pack_sscn_webgpu_vertices_into_scratch,
  salim_scratch_ptr,
  split_sscn_color_ao_sun,
} from '../wasm/pkg/salim_splat_wasm';
import {
  assertSyncScratchResult,
  getSalimWasmMemory,
  isSalimWasmReady,
  type SyncOnly,
} from '../engine/splat/spzWasm';
import { dequantizeNormals, dequantizePositions, dequantizeUvs } from './decode';
import type { CookedInstancedData, CookedMeshData } from './types';

const EMPTY_U16 = new Uint16Array(0);
const EMPTY_U8 = new Uint8Array(0);

export function packWebGpuVerticesFast(m: CookedMeshData): ArrayBuffer {
  if (isSalimWasmReady()) {
    try {
      const packed = pack_sscn_webgpu_vertices(
        m.positions,
        m.normals,
        m.uvs ?? EMPTY_U16,
        m.colorAo ?? EMPTY_U8,
        m.sunVis ?? EMPTY_U8,
        m.carKind ?? EMPTY_U8,
        m.vertexCount,
      );
      return packed.slice().buffer;
    } catch {
      // Fall back to JS below if WASM call fails
    }
  }

  const vCount = m.vertexCount;
  const raw = new ArrayBuffer(vCount * 20);
  const u16 = new Uint16Array(raw);
  const i8 = new Int8Array(raw);
  const u8 = new Uint8Array(raw);
  const pos = m.positions;
  const norm = m.normals;
  const uvs = m.uvs;
  const col = m.colorAo;
  const sun = m.sunVis;
  const car = m.carKind;

  for (let i = 0; i < vCount; i++) {
    const s = i * 10;
    const b = i * 20;
    u16[s] = pos[i * 3];
    u16[s + 1] = pos[i * 3 + 1];
    u16[s + 2] = pos[i * 3 + 2];
    const ao = col ? col[i * 4 + 3] : 255;
    u16[s + 3] = (ao << 8) | ao;
    u16[s + 4] = uvs ? uvs[i * 2] : 0;
    u16[s + 5] = uvs ? uvs[i * 2 + 1] : 0;

    i8[b + 12] = norm[i * 3];
    i8[b + 13] = norm[i * 3 + 1];
    i8[b + 14] = norm[i * 3 + 2];
    const sv = sun ? sun[i] : 255;
    i8[b + 15] = Math.round((sv / 255) * 254 - 127);

    u8[b + 16] = col ? col[i * 4] : 255;
    u8[b + 17] = col ? col[i * 4 + 1] : 255;
    u8[b + 18] = col ? col[i * 4 + 2] : 255;
    u8[b + 19] = car ? car[i] : 0;
  }
  return raw;
}

export function packWebGpuInstancesFast(instData: CookedInstancedData): ArrayBuffer {
  if (isSalimWasmReady()) {
    try {
      const packed = pack_sscn_webgpu_instances(
        instData.instanceMatrices,
        instData.hasInstanceColors ? (instData.instanceColors ?? EMPTY_U8) : EMPTY_U8,
        instData.instanceAoSun ?? EMPTY_U8,
        instData.instanceCount,
      );
      return packed.slice().buffer;
    } catch {
      // Fall back to JS below
    }
  }

  const n = instData.instanceCount;
  const iraw = new ArrayBuffer(n * 72);
  const if32 = new Float32Array(iraw);
  const iu8 = new Uint8Array(iraw);
  for (let i = 0; i < n; i++) {
    if32.set(instData.instanceMatrices.subarray(i * 16, i * 16 + 16), i * 18);
    const bb = i * 72;
    if (instData.hasInstanceColors && instData.instanceColors) {
      iu8[bb + 64] = instData.instanceColors[i * 4];
      iu8[bb + 65] = instData.instanceColors[i * 4 + 1];
      iu8[bb + 66] = instData.instanceColors[i * 4 + 2];
      iu8[bb + 67] = 255;
    } else {
      iu8[bb + 64] = iu8[bb + 65] = iu8[bb + 66] = 255;
      iu8[bb + 67] = 0;
    }
    iu8[bb + 68] = instData.instanceAoSun ? instData.instanceAoSun[i * 2] : 255;
    iu8[bb + 69] = instData.instanceAoSun ? instData.instanceAoSun[i * 2 + 1] : 255;
    iu8[bb + 70] = 255;
    iu8[bb + 71] = 255;
  }
  return iraw;
}

let sscnScratchBorrowed = false;

/**
 * Borrow-scoped zero-copy WASM scratch packer for synchronous WebGPU staging copies.
 * `raw` views WASM linear memory directly and MUST be consumed synchronously inside `onBytes`.
 */
export function withWebGpuVerticesScratch<T>(
  m: CookedMeshData,
  onBytes: (raw: Uint8Array) => SyncOnly<T>,
): T {
  if (sscnScratchBorrowed) {
    throw new Error('Nested SSCN WASM scratch borrow is forbidden');
  }
  if (isSalimWasmReady()) {
    const memory = getSalimWasmMemory();
    if (memory) {
      sscnScratchBorrowed = true;
      let view: Uint8Array | null = null;
      try {
        try {
          const byteLen = pack_sscn_webgpu_vertices_into_scratch(
            m.positions,
            m.normals,
            m.uvs ?? EMPTY_U16,
            m.colorAo ?? EMPTY_U8,
            m.sunVis ?? EMPTY_U8,
            m.carKind ?? EMPTY_U8,
            m.vertexCount,
          );
          const ptr = salim_scratch_ptr();
          view = new Uint8Array(memory.buffer, ptr, byteLen);
        } catch {
          view = null;
        }
        if (view) {
          return assertSyncScratchResult(onBytes(view));
        }
      } finally {
        sscnScratchBorrowed = false;
      }
    }
  }
  sscnScratchBorrowed = true;
  try {
    return assertSyncScratchResult(onBytes(new Uint8Array(packWebGpuVerticesFast(m))));
  } finally {
    sscnScratchBorrowed = false;
  }
}

/**
 * Borrow-scoped zero-copy WASM scratch packer for instanced transforms (`72 B/instance`).
 * `raw` views WASM linear memory directly and MUST be consumed synchronously inside `onBytes`.
 */
export function withWebGpuInstancesScratch<T>(
  instData: CookedInstancedData,
  onBytes: (raw: Uint8Array) => SyncOnly<T>,
): T {
  if (sscnScratchBorrowed) {
    throw new Error('Nested SSCN WASM scratch borrow is forbidden');
  }
  if (isSalimWasmReady()) {
    const memory = getSalimWasmMemory();
    if (memory) {
      sscnScratchBorrowed = true;
      let view: Uint8Array | null = null;
      try {
        try {
          const byteLen = pack_sscn_webgpu_instances_into_scratch(
            instData.instanceMatrices,
            instData.hasInstanceColors ? (instData.instanceColors ?? EMPTY_U8) : EMPTY_U8,
            instData.instanceAoSun ?? EMPTY_U8,
            instData.instanceCount,
          );
          const ptr = salim_scratch_ptr();
          view = new Uint8Array(memory.buffer, ptr, byteLen);
        } catch {
          view = null;
        }
        if (view) {
          return assertSyncScratchResult(onBytes(view));
        }
      } finally {
        sscnScratchBorrowed = false;
      }
    }
  }
  sscnScratchBorrowed = true;
  try {
    return assertSyncScratchResult(onBytes(new Uint8Array(packWebGpuInstancesFast(instData))));
  } finally {
    sscnScratchBorrowed = false;
  }
}

export function computeInstancedWorldSphereFast(
  localSphere: [number, number, number, number],
  wm: Float32Array,
  instData: CookedInstancedData | null,
): [number, number, number, number] {
  if (instData && instData.instanceCount > 0 && isSalimWasmReady()) {
    try {
      const out = compute_instanced_world_sphere(
        new Float32Array(localSphere),
        wm,
        instData.instanceMatrices,
        instData.instanceCount,
      );
      return [out[0], out[1], out[2], out[3]];
    } catch {
      // Fall back to JS below
    }
  }

  if (instData && instData.instanceCount > 0) {
    let minX = Infinity;
    let minY = Infinity;
    let minZ = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    let maxZ = -Infinity;
    let maxR = 0;
    const mats = instData.instanceMatrices;
    for (let i = 0; i < instData.instanceCount; i++) {
      const o = i * 16;
      const x = mats[o] * localSphere[0] + mats[o + 4] * localSphere[1] + mats[o + 8] * localSphere[2] + mats[o + 12];
      const y = mats[o + 1] * localSphere[0] + mats[o + 5] * localSphere[1] + mats[o + 9] * localSphere[2] + mats[o + 13];
      const z = mats[o + 2] * localSphere[0] + mats[o + 6] * localSphere[1] + mats[o + 10] * localSphere[2] + mats[o + 14];
      const sc = Math.max(
        Math.hypot(mats[o], mats[o + 1], mats[o + 2]),
        Math.hypot(mats[o + 4], mats[o + 5], mats[o + 6]),
        Math.hypot(mats[o + 8], mats[o + 9], mats[o + 10]),
      );
      const ir = localSphere[3] * sc;
      if (ir > maxR) maxR = ir;
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
      if (z < minZ) minZ = z;
      if (z > maxZ) maxZ = z;
    }
    const cx = (minX + maxX) * 0.5;
    const cy = (minY + maxY) * 0.5;
    const cz = (minZ + maxZ) * 0.5;
    const rx = Math.hypot(maxX - cx, maxY - cy, maxZ - cz) + maxR;
    return [
      wm[0] * cx + wm[4] * cy + wm[8] * cz + wm[12],
      wm[1] * cx + wm[5] * cy + wm[9] * cz + wm[13],
      wm[2] * cx + wm[6] * cy + wm[10] * cz + wm[14],
      rx,
    ];
  }

  const sc = Math.max(
    Math.hypot(wm[0], wm[1], wm[2]),
    Math.hypot(wm[4], wm[5], wm[6]),
    Math.hypot(wm[8], wm[9], wm[10]),
  );
  return [
    wm[0] * localSphere[0] + wm[4] * localSphere[1] + wm[8] * localSphere[2] + wm[12],
    wm[1] * localSphere[0] + wm[5] * localSphere[1] + wm[9] * localSphere[2] + wm[13],
    wm[2] * localSphere[0] + wm[6] * localSphere[1] + wm[10] * localSphere[2] + wm[14],
    localSphere[3] * sc,
  ];
}

export interface UnpackedWebGlMesh {
  positions: Float32Array;
  normals: Float32Array;
  uvs: Float32Array | null;
  aoSun: Uint8Array;
  rgb: Uint8Array | null;
}

export function unpackWebGlMeshFast(
  m: CookedMeshData,
  needsVertexColors: boolean,
): UnpackedWebGlMesh {
  const vCount = m.vertexCount;
  if (isSalimWasmReady()) {
    try {
      const positions = dequantize_sscn_positions(
        m.positions,
        new Float32Array(m.aabbMin),
        new Float32Array(m.aabbMax),
      );
      const normals = dequantize_sscn_normals(m.normals);
      const uvs = m.uvs
        ? dequantize_sscn_uvs(m.uvs, new Float32Array(m.uvMin), new Float32Array(m.uvMax))
        : null;
      const split = split_sscn_color_ao_sun(
        m.colorAo ?? EMPTY_U8,
        m.sunVis ?? EMPTY_U8,
        vCount,
        needsVertexColors,
      );
      const aoLen = vCount * 2;
      const aoSun = split.slice(0, aoLen);
      const rgb = needsVertexColors && m.colorAo ? split.slice(aoLen) : null;
      return { positions, normals, uvs, aoSun, rgb };
    } catch {
      // Fall back to JS below
    }
  }

  const positions = dequantizePositions(m.positions, m.aabbMin, m.aabbMax);
  const normals = dequantizeNormals(m.normals);
  const uvs = m.uvs ? dequantizeUvs(m.uvs, m.uvMin, m.uvMax) : null;
  const aoSun = new Uint8Array(vCount * 2);
  let rgb: Uint8Array | null = null;
  if (m.colorAo && needsVertexColors) {
    rgb = new Uint8Array(vCount * 3);
    for (let i = 0; i < vCount; i++) {
      rgb[i * 3] = m.colorAo[i * 4];
      rgb[i * 3 + 1] = m.colorAo[i * 4 + 1];
      rgb[i * 3 + 2] = m.colorAo[i * 4 + 2];
      aoSun[i * 2] = m.colorAo[i * 4 + 3];
      aoSun[i * 2 + 1] = m.sunVis ? m.sunVis[i] : 255;
    }
  } else if (m.colorAo) {
    for (let i = 0; i < vCount; i++) {
      aoSun[i * 2] = m.colorAo[i * 4 + 3];
      aoSun[i * 2 + 1] = m.sunVis ? m.sunVis[i] : 255;
    }
  } else {
    aoSun.fill(255);
  }
  return { positions, normals, uvs, aoSun, rgb };
}
