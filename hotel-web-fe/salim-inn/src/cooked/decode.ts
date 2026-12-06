import {
  FLAG_CAR_KIND,
  FLAG_COLOR_AO,
  FLAG_INDEX_U32,
  FLAG_LOD1,
  FLAG_SHARED_GEO,
  FLAG_SUN_VIS,
  FLAG_UV,
  FLAG_WIN_ATTRS,
  SSCN_MAGIC,
  SSCN_VERSION,
  type CookedChunkData,
  type CookedChunkMetaFile,
  type CookedInstancedData,
  type CookedMeshData,
  type CookedMeshMeta,
} from './types';

function pad4(n: number): number {
  return (n + 3) & ~3;
}

export function dequantizePositions(
  q: Uint16Array,
  min: [number, number, number],
  max: [number, number, number],
): Float32Array {
  const n = (q.length / 3) | 0;
  const out = new Float32Array(n * 3);
  const sx = (max[0] - min[0]) / 65535;
  const sy = (max[1] - min[1]) / 65535;
  const sz = (max[2] - min[2]) / 65535;
  for (let i = 0; i < n; i++) {
    out[i * 3] = min[0] + q[i * 3] * sx;
    out[i * 3 + 1] = min[1] + q[i * 3 + 1] * sy;
    out[i * 3 + 2] = min[2] + q[i * 3 + 2] * sz;
  }
  return out;
}

export function dequantizeNormals(q: Int8Array): Float32Array {
  const out = new Float32Array(q.length);
  const inv = 1 / 127;
  for (let i = 0; i < q.length; i++) out[i] = q[i] * inv;
  return out;
}

export function dequantizeUvs(
  q: Uint16Array,
  min: [number, number],
  max: [number, number],
): Float32Array {
  const n = (q.length / 2) | 0;
  const out = new Float32Array(n * 2);
  const su = (max[0] - min[0]) / 65535;
  const sv = (max[1] - min[1]) / 65535;
  for (let i = 0; i < n; i++) {
    out[i * 2] = min[0] + q[i * 2] * su;
    out[i * 2 + 1] = min[1] + q[i * 2 + 1] * sv;
  }
  return out;
}

function readGeometry(
  buf: ArrayBuffer,
  baseOffset: number,
  cursorRef: { offset: number },
  m: CookedMeshMeta,
  priorMeshes: CookedMeshData[],
): CookedMeshData {
  if ((m.flags & FLAG_SHARED_GEO) && m.geoRef !== undefined) {
    const ref = priorMeshes[m.geoRef];
    if (!ref) throw new Error(`Invalid SSCN geoRef ${m.geoRef}`);
    return {
      ...m,
      positions: ref.positions,
      normals: ref.normals,
      uvs: ref.uvs,
      colorAo: ref.colorAo,
      sunVis: ref.sunVis,
      winAttrs: ref.winAttrs,
      carKind: ref.carKind,
      indices: ref.indices,
      lod1Indices: ref.lod1Indices ?? null,
    };
  }

  const take = <T extends ArrayBufferView>(
    Ctor: { new (buffer: ArrayBuffer, byteOffset: number, length: number): T; BYTES_PER_ELEMENT: number },
    count: number,
  ): T => {
    const view = new Ctor(buf, baseOffset + cursorRef.offset, count);
    cursorRef.offset += pad4(count * Ctor.BYTES_PER_ELEMENT);
    return view;
  };

  const positions = take(Uint16Array, m.vertexCount * 3);
  const normals = take(Int8Array, m.vertexCount * 3);
  const uvs = m.flags & FLAG_UV ? take(Uint16Array, m.vertexCount * 2) : null;
  const colorAo = m.flags & FLAG_COLOR_AO ? take(Uint8Array, m.vertexCount * 4) : null;
  const sunVis = m.flags & FLAG_SUN_VIS ? take(Uint8Array, m.vertexCount) : null;
  const winAttrs = m.flags & FLAG_WIN_ATTRS ? take(Float32Array, m.vertexCount * 6) : null;
  const carKind = m.flags & FLAG_CAR_KIND ? take(Uint8Array, m.vertexCount) : null;
  const indices = m.indexCount === 0
    ? new Uint16Array(0)
    : m.flags & FLAG_INDEX_U32
      ? take(Uint32Array, m.indexCount)
      : take(Uint16Array, m.indexCount);
  const lod1Count = m.lod1IndexCount ?? 0;
  const lod1Indices = (m.flags & FLAG_LOD1) && lod1Count > 0
    ? (m.lod1FlagU32 ? take(Uint32Array, lod1Count) : take(Uint16Array, lod1Count))
    : null;

  return {
    ...m,
    positions,
    normals,
    uvs,
    colorAo,
    sunVis,
    winAttrs,
    carKind,
    indices,
    lod1Indices,
  };
}

export function decodeChunk(input: ArrayBuffer | Uint8Array): CookedChunkData {
  let buf: ArrayBuffer;
  let baseOffset: number;
  let byteLen: number;
  if (input instanceof ArrayBuffer) {
    buf = input;
    baseOffset = 0;
    byteLen = input.byteLength;
  } else {
    byteLen = input.byteLength;
    if ((input.byteOffset & 3) === 0 && input.buffer instanceof ArrayBuffer) {
      buf = input.buffer;
      baseOffset = input.byteOffset;
    } else {
      const copy = new Uint8Array(byteLen);
      copy.set(input);
      buf = copy.buffer;
      baseOffset = 0;
    }
  }

  if (byteLen < 20) throw new Error('SSCN buffer too small');
  const dv = new DataView(buf, baseOffset, byteLen);
  const magic = dv.getUint32(0, true);
  if (magic !== SSCN_MAGIC) throw new Error(`Invalid SSCN magic: 0x${magic.toString(16)}`);
  const version = dv.getUint32(4, true);
  if (version !== SSCN_VERSION) throw new Error(`Unsupported SSCN version: ${version}`);

  const meshCount = dv.getUint32(8, true);
  const instancedCount = dv.getUint32(12, true);
  const metaLen = dv.getUint32(16, true);
  if (20 + metaLen > byteLen) throw new Error('Invalid SSCN metadata length');

  const metaJson = new TextDecoder().decode(new Uint8Array(buf, baseOffset + 20, metaLen));
  const meta = JSON.parse(metaJson) as CookedChunkMetaFile;
  if (meta.meshes.length !== meshCount || meta.instanced.length !== instancedCount) {
    throw new Error('SSCN count mismatch');
  }

  const cursorRef = { offset: 20 + pad4(metaLen) };
  const meshes: CookedMeshData[] = [];
  for (let i = 0; i < meshCount; i++) {
    meshes.push(readGeometry(buf, baseOffset, cursorRef, meta.meshes[i], meshes));
  }

  const instanced: CookedInstancedData[] = [];
  for (let i = 0; i < instancedCount; i++) {
    const im = meta.instanced[i];
    const base = readGeometry(buf, baseOffset, cursorRef, im, meshes);
    const instanceMatrices = new Float32Array(buf, baseOffset + cursorRef.offset, im.instanceCount * 16);
    cursorRef.offset += pad4(instanceMatrices.byteLength);
    let instanceColors: Uint8Array | null = null;
    if (im.hasInstanceColors) {
      instanceColors = new Uint8Array(buf, baseOffset + cursorRef.offset, im.instanceCount * 4);
      cursorRef.offset += pad4(instanceColors.byteLength);
    }
    let instanceAoSun: Uint8Array | null = null;
    if (im.hasInstanceAoSun) {
      instanceAoSun = new Uint8Array(buf, baseOffset + cursorRef.offset, im.instanceCount * 2);
      cursorRef.offset += pad4(instanceAoSun.byteLength);
    }
    instanced.push({
      ...base,
      instanceCount: im.instanceCount,
      hasInstanceColors: im.hasInstanceColors,
      hasInstanceAoSun: im.hasInstanceAoSun,
      instanceMatrices,
      instanceColors,
      instanceAoSun,
    });
  }

  return { meshes, instanced };
}
