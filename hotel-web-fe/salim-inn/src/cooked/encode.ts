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
  type CookedInstancedMeta,
  type CookedMeshData,
  type CookedMeshMeta,
} from './types';

function pad4(n: number): number {
  return (n + 3) & ~3;
}

export function quantizePositions(
  src: ArrayLike<number>,
  vertexCount: number,
): { q: Uint16Array; min: [number, number, number]; max: [number, number, number] } {
  const min: [number, number, number] = [Infinity, Infinity, Infinity];
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < vertexCount; i++) {
    const x = src[i * 3];
    const y = src[i * 3 + 1];
    const z = src[i * 3 + 2];
    if (x < min[0]) min[0] = x;
    if (x > max[0]) max[0] = x;
    if (y < min[1]) min[1] = y;
    if (y > max[1]) max[1] = y;
    if (z < min[2]) min[2] = z;
    if (z > max[2]) max[2] = z;
  }
  if (!Number.isFinite(min[0])) {
    min[0] = min[1] = min[2] = 0;
    max[0] = max[1] = max[2] = 0;
  }
  const sx = max[0] - min[0] > 1e-7 ? 65535 / (max[0] - min[0]) : 0;
  const sy = max[1] - min[1] > 1e-7 ? 65535 / (max[1] - min[1]) : 0;
  const sz = max[2] - min[2] > 1e-7 ? 65535 / (max[2] - min[2]) : 0;
  const q = new Uint16Array(vertexCount * 3);
  for (let i = 0; i < vertexCount; i++) {
    q[i * 3] = Math.round((src[i * 3] - min[0]) * sx);
    q[i * 3 + 1] = Math.round((src[i * 3 + 1] - min[1]) * sy);
    q[i * 3 + 2] = Math.round((src[i * 3 + 2] - min[2]) * sz);
  }
  return { q, min, max };
}

export function quantizeNormals(src: ArrayLike<number>, vertexCount: number): Int8Array {
  const out = new Int8Array(vertexCount * 3);
  for (let i = 0; i < vertexCount * 3; i++) {
    const v = Math.max(-1, Math.min(1, src[i] ?? 0));
    out[i] = Math.round(v * 127);
  }
  return out;
}

export function quantizeUvs(
  src: ArrayLike<number>,
  vertexCount: number,
): { q: Uint16Array; min: [number, number]; max: [number, number] } {
  const min: [number, number] = [Infinity, Infinity];
  const max: [number, number] = [-Infinity, -Infinity];
  for (let i = 0; i < vertexCount; i++) {
    const u = src[i * 2];
    const v = src[i * 2 + 1];
    if (u < min[0]) min[0] = u;
    if (u > max[0]) max[0] = u;
    if (v < min[1]) min[1] = v;
    if (v > max[1]) max[1] = v;
  }
  if (!Number.isFinite(min[0])) {
    min[0] = min[1] = 0;
    max[0] = max[1] = 0;
  }
  const su = max[0] - min[0] > 1e-7 ? 65535 / (max[0] - min[0]) : 0;
  const sv = max[1] - min[1] > 1e-7 ? 65535 / (max[1] - min[1]) : 0;
  const q = new Uint16Array(vertexCount * 2);
  for (let i = 0; i < vertexCount; i++) {
    q[i * 2] = Math.round((src[i * 2] - min[0]) * su);
    q[i * 2 + 1] = Math.round((src[i * 2 + 1] - min[1]) * sv);
  }
  return { q, min, max };
}

function stripMeshMeta(m: CookedMeshData): CookedMeshMeta {
  const out: CookedMeshMeta = {
    id: m.id,
    name: m.name,
    materialId: m.materialId,
    zone: m.zone,
    nodeTag: m.nodeTag,
    flags: m.flags,
    aabbMin: m.aabbMin,
    aabbMax: m.aabbMax,
    uvMin: m.uvMin,
    uvMax: m.uvMax,
    worldMatrix: m.worldMatrix,
    pvsIndex: m.pvsIndex,
    vertexCount: m.vertexCount,
    indexCount: m.indexCount,
  };
  if (m.geoRef !== undefined) out.geoRef = m.geoRef;
  if (m.lod1IndexCount !== undefined && m.lod1IndexCount > 0) out.lod1IndexCount = m.lod1IndexCount;
  if (m.lod1FlagU32) out.lod1FlagU32 = true;
  if (m.boundSphere) out.boundSphere = m.boundSphere;
  return out;
}

function stripInstancedMeta(m: CookedInstancedData): CookedInstancedMeta {
  return {
    ...stripMeshMeta(m),
    instanceCount: m.instanceCount,
    hasInstanceColors: m.hasInstanceColors,
    hasInstanceAoSun: m.hasInstanceAoSun,
  };
}

function meshBuffers(m: CookedMeshData): ArrayBufferView[] {
  if (m.flags & FLAG_SHARED_GEO) return [];
  const bufs: ArrayBufferView[] = [m.positions, m.normals];
  if (m.flags & FLAG_UV) bufs.push(m.uvs!);
  if (m.flags & FLAG_COLOR_AO) bufs.push(m.colorAo!);
  if (m.flags & FLAG_SUN_VIS) bufs.push(m.sunVis!);
  if (m.flags & FLAG_WIN_ATTRS) bufs.push(m.winAttrs!);
  if (m.flags & FLAG_CAR_KIND) bufs.push(m.carKind!);
  if (m.indexCount > 0) bufs.push(m.indices);
  if ((m.flags & FLAG_LOD1) && m.lod1Indices && m.lod1Indices.length > 0) {
    bufs.push(m.lod1Indices);
  }
  return bufs;
}

export function encodeChunk(chunk: CookedChunkData): Uint8Array {
  const prep = (m: CookedMeshData) => {
    if (m.indices instanceof Uint32Array) m.flags |= FLAG_INDEX_U32;
    else m.flags &= ~FLAG_INDEX_U32;
    if (m.lod1Indices && m.lod1Indices.length > 0) {
      m.flags |= FLAG_LOD1;
      m.lod1IndexCount = m.lod1Indices.length;
      m.lod1FlagU32 = m.lod1Indices instanceof Uint32Array;
    } else {
      m.flags &= ~FLAG_LOD1;
      m.lod1IndexCount = undefined;
      m.lod1FlagU32 = undefined;
    }
  };
  for (const m of chunk.meshes) prep(m);
  for (const m of chunk.instanced) prep(m);

  const meta: CookedChunkMetaFile = {
    meshes: chunk.meshes.map(stripMeshMeta),
    instanced: chunk.instanced.map(stripInstancedMeta),
  };
  const metaBytes = new TextEncoder().encode(JSON.stringify(meta));
  let totalBytes = 20 + pad4(metaBytes.byteLength);

  const appendViews = (views: ArrayBufferView[]) => {
    for (const v of views) totalBytes += pad4(v.byteLength);
  };
  for (const m of chunk.meshes) appendViews(meshBuffers(m));
  for (const m of chunk.instanced) {
    appendViews(meshBuffers(m));
    totalBytes += pad4(m.instanceMatrices.byteLength);
    if (m.hasInstanceColors && m.instanceColors) totalBytes += pad4(m.instanceColors.byteLength);
    if (m.hasInstanceAoSun && m.instanceAoSun) totalBytes += pad4(m.instanceAoSun.byteLength);
  }

  const out = new Uint8Array(totalBytes);
  const dv = new DataView(out.buffer);
  dv.setUint32(0, SSCN_MAGIC, true);
  dv.setUint32(4, SSCN_VERSION, true);
  dv.setUint32(8, chunk.meshes.length, true);
  dv.setUint32(12, chunk.instanced.length, true);
  dv.setUint32(16, metaBytes.byteLength, true);
  out.set(metaBytes, 20);
  let cursor = 20 + pad4(metaBytes.byteLength);

  const writeView = (v: ArrayBufferView) => {
    out.set(new Uint8Array(v.buffer, v.byteOffset, v.byteLength), cursor);
    cursor += pad4(v.byteLength);
  };
  for (const m of chunk.meshes) {
    for (const v of meshBuffers(m)) writeView(v);
  }
  for (const m of chunk.instanced) {
    for (const v of meshBuffers(m)) writeView(v);
    writeView(m.instanceMatrices);
    if (m.hasInstanceColors && m.instanceColors) writeView(m.instanceColors);
    if (m.hasInstanceAoSun && m.instanceAoSun) writeView(m.instanceAoSun);
  }
  return out;
}
