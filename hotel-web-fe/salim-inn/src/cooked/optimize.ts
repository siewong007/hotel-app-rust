import {
  FLAG_CAR_KIND,
  FLAG_COLOR_AO,
  FLAG_INDEX_U32,
  FLAG_LOD1,
  FLAG_SHARED_GEO,
  FLAG_SUN_VIS,
  FLAG_UV,
  FLAG_WIN_ATTRS,
  type CookedMeshData,
} from './types';

function fnvMix(h: number, v: number): number {
  let x = h ^ (v & 0xff);
  x = Math.imul(x, 0x01000193);
  x ^= (v >>> 8) & 0xff;
  x = Math.imul(x, 0x01000193);
  return x >>> 0;
}

function fnvBytes(h: number, bytes: Uint8Array, start: number, len: number): number {
  let x = h;
  for (let i = 0; i < len; i++) {
    x ^= bytes[start + i];
    x = Math.imul(x, 0x01000193);
  }
  return x >>> 0;
}

export function computeBoundSphere(m: CookedMeshData): [number, number, number, number] {
  const n = m.vertexCount;
  if (n <= 0) return [0, 0, 0, 0];
  const min = m.aabbMin;
  const max = m.aabbMax;
  const cx = (min[0] + max[0]) * 0.5;
  const cy = (min[1] + max[1]) * 0.5;
  const cz = (min[2] + max[2]) * 0.5;
  const sx = (max[0] - min[0]) / 65535;
  const sy = (max[1] - min[1]) / 65535;
  const sz = (max[2] - min[2]) / 65535;
  let r2 = 0;
  const pos = m.positions;
  for (let i = 0; i < n; i++) {
    const x = min[0] + pos[i * 3] * sx - cx;
    const y = min[1] + pos[i * 3 + 1] * sy - cy;
    const z = min[2] + pos[i * 3 + 2] * sz - cz;
    const d2 = x * x + y * y + z * z;
    if (d2 > r2) r2 = d2;
  }
  return [cx, cy, cz, Math.sqrt(r2)];
}

/** Welds identical quantized vertices into a compact indexed mesh and computes
 *  its tight local bounding sphere. Preserves all attribute flags cleanly. */
export function weldCookedMesh<T extends CookedMeshData>(m: T): T {
  const srcV = m.vertexCount;
  if (srcV === 0) {
    m.boundSphere = [0, 0, 0, 0];
    return m;
  }
  const srcIndexCount = m.indexCount > 0 ? m.indexCount : srcV;
  const srcIndices = m.indexCount > 0 ? m.indices : null;

  const pos = m.positions;
  const norm = m.normals;
  const uv = (m.flags & FLAG_UV) && m.uvs ? m.uvs : null;
  const col = (m.flags & FLAG_COLOR_AO) && m.colorAo ? m.colorAo : null;
  const sun = (m.flags & FLAG_SUN_VIS) && m.sunVis ? m.sunVis : null;
  const win = (m.flags & FLAG_WIN_ATTRS) && m.winAttrs ? new Int32Array(m.winAttrs.buffer, m.winAttrs.byteOffset, m.winAttrs.length) : null;
  const car = (m.flags & FLAG_CAR_KIND) && m.carKind ? m.carKind : null;

  const map = new Map<number, number[]>();
  const oldToNew = new Int32Array(srcV);
  oldToNew.fill(-1);
  const keepVerts: number[] = [];

  const equalVert = (a: number, b: number): boolean => {
    if (
      pos[a * 3] !== pos[b * 3] ||
      pos[a * 3 + 1] !== pos[b * 3 + 1] ||
      pos[a * 3 + 2] !== pos[b * 3 + 2] ||
      norm[a * 3] !== norm[b * 3] ||
      norm[a * 3 + 1] !== norm[b * 3 + 1] ||
      norm[a * 3 + 2] !== norm[b * 3 + 2]
    ) return false;
    if (uv && (uv[a * 2] !== uv[b * 2] || uv[a * 2 + 1] !== uv[b * 2 + 1])) return false;
    if (
      col &&
      (col[a * 4] !== col[b * 4] ||
        col[a * 4 + 1] !== col[b * 4 + 1] ||
        col[a * 4 + 2] !== col[b * 4 + 2] ||
        col[a * 4 + 3] !== col[b * 4 + 3])
    ) return false;
    if (sun && sun[a] !== sun[b]) return false;
    if (car && car[a] !== car[b]) return false;
    if (win) {
      for (let k = 0; k < 6; k++) if (win[a * 6 + k] !== win[b * 6 + k]) return false;
    }
    return true;
  };

  const hashVert = (i: number): number => {
    let h = 0x811c9dc5;
    h = fnvMix(h, pos[i * 3]);
    h = fnvMix(h, pos[i * 3 + 1]);
    h = fnvMix(h, pos[i * 3 + 2]);
    h = fnvMix(h, norm[i * 3]);
    h = fnvMix(h, norm[i * 3 + 1]);
    h = fnvMix(h, norm[i * 3 + 2]);
    if (uv) {
      h = fnvMix(h, uv[i * 2]);
      h = fnvMix(h, uv[i * 2 + 1]);
    }
    if (col) {
      h = fnvMix(h, (col[i * 4] << 8) | col[i * 4 + 1]);
      h = fnvMix(h, (col[i * 4 + 2] << 8) | col[i * 4 + 3]);
    }
    if (sun) h = fnvMix(h, sun[i]);
    if (car) h = fnvMix(h, car[i]);
    if (win) h = fnvMix(h, win[i * 6] ^ win[i * 6 + 2]);
    return h >>> 0;
  };

  const remapIdx = srcV > 65535 ? new Uint32Array(srcIndexCount) : new Uint16Array(srcIndexCount);
  for (let i = 0; i < srcIndexCount; i++) {
    const ov = srcIndices ? srcIndices[i] : i;
    let nv = oldToNew[ov];
    if (nv < 0) {
      const h = hashVert(ov);
      const bucket = map.get(h);
      if (bucket) {
        for (let b = 0; b < bucket.length; b++) {
          const candOld = keepVerts[bucket[b]];
          if (equalVert(ov, candOld)) {
            nv = bucket[b];
            break;
          }
        }
      }
      if (nv < 0) {
        nv = keepVerts.length;
        keepVerts.push(ov);
        if (bucket) bucket.push(nv);
        else map.set(h, [nv]);
      }
      oldToNew[ov] = nv;
    }
    remapIdx[i] = nv;
  }

  const newV = keepVerts.length;
  const newPos = new Uint16Array(newV * 3);
  const newNorm = new Int8Array(newV * 3);
  const newUv = uv ? new Uint16Array(newV * 2) : null;
  const newCol = col ? new Uint8Array(newV * 4) : null;
  const newSun = sun ? new Uint8Array(newV) : null;
  const newCar = car ? new Uint8Array(newV) : null;
  const newWin = (m.flags & FLAG_WIN_ATTRS) && m.winAttrs ? new Float32Array(newV * 6) : null;

  for (let i = 0; i < newV; i++) {
    const ov = keepVerts[i];
    newPos[i * 3] = pos[ov * 3];
    newPos[i * 3 + 1] = pos[ov * 3 + 1];
    newPos[i * 3 + 2] = pos[ov * 3 + 2];
    newNorm[i * 3] = norm[ov * 3];
    newNorm[i * 3 + 1] = norm[ov * 3 + 1];
    newNorm[i * 3 + 2] = norm[ov * 3 + 2];
    if (newUv && uv) {
      newUv[i * 2] = uv[ov * 2];
      newUv[i * 2 + 1] = uv[ov * 2 + 1];
    }
    if (newCol && col) {
      newCol[i * 4] = col[ov * 4];
      newCol[i * 4 + 1] = col[ov * 4 + 1];
      newCol[i * 4 + 2] = col[ov * 4 + 2];
      newCol[i * 4 + 3] = col[ov * 4 + 3];
    }
    if (newSun && sun) newSun[i] = sun[ov];
    if (newCar && car) newCar[i] = car[ov];
    if (newWin && m.winAttrs) {
      for (let k = 0; k < 6; k++) newWin[i * 6 + k] = m.winAttrs[ov * 6 + k];
    }
  }

  const outIdx: Uint16Array | Uint32Array = newV <= 65535
    ? (remapIdx instanceof Uint16Array ? remapIdx : Uint16Array.from(remapIdx))
    : remapIdx;

  m.vertexCount = newV;
  m.indexCount = outIdx.length;
  m.positions = newPos;
  m.normals = newNorm;
  m.uvs = newUv;
  m.colorAo = newCol;
  m.sunVis = newSun;
  m.carKind = newCar;
  m.winAttrs = newWin;
  m.indices = outIdx;
  if (outIdx instanceof Uint32Array) m.flags |= FLAG_INDEX_U32;
  else m.flags &= ~FLAG_INDEX_U32;
  m.boundSphere = computeBoundSphere(m);
  return m;
}

function viewsEqual(a: ArrayBufferView | null | undefined, b: ArrayBufferView | null | undefined): boolean {
  if (!a && !b) return true;
  if (!a || !b || a.byteLength !== b.byteLength) return false;
  const ua = new Uint8Array(a.buffer, a.byteOffset, a.byteLength);
  const ub = new Uint8Array(b.buffer, b.byteOffset, b.byteLength);
  for (let i = 0; i < ua.byteLength; i++) if (ua[i] !== ub[i]) return false;
  return true;
}

function sameGeometry(a: CookedMeshData, b: CookedMeshData): boolean {
  const mask = ~(FLAG_SHARED_GEO);
  if ((a.flags & mask) !== (b.flags & mask)) return false;
  if (a.vertexCount !== b.vertexCount || a.indexCount !== b.indexCount) return false;
  if ((a.lod1IndexCount ?? 0) !== (b.lod1IndexCount ?? 0)) return false;
  for (let k = 0; k < 3; k++) {
    if (a.aabbMin[k] !== b.aabbMin[k] || a.aabbMax[k] !== b.aabbMax[k]) return false;
  }
  for (let k = 0; k < 2; k++) {
    if (a.uvMin[k] !== b.uvMin[k] || a.uvMax[k] !== b.uvMax[k]) return false;
  }
  return (
    viewsEqual(a.positions, b.positions) &&
    viewsEqual(a.normals, b.normals) &&
    viewsEqual(a.uvs, b.uvs) &&
    viewsEqual(a.colorAo, b.colorAo) &&
    viewsEqual(a.sunVis, b.sunVis) &&
    viewsEqual(a.winAttrs, b.winAttrs) &&
    viewsEqual(a.carKind, b.carKind) &&
    viewsEqual(a.indices, b.indices) &&
    viewsEqual(a.lod1Indices, b.lod1Indices)
  );
}

/** Deduplicates identical geometry payloads across meshes in a chunk via FLAG_SHARED_GEO + geoRef. */
export function deduplicateChunkMeshes(meshes: CookedMeshData[]): number {
  const buckets = new Map<number, number[]>();
  let saved = 0;
  for (let i = 0; i < meshes.length; i++) {
    const m = meshes[i];
    m.flags &= ~FLAG_SHARED_GEO;
    m.geoRef = undefined;
    let h = 0x811c9dc5;
    h = fnvMix(h, m.vertexCount);
    h = fnvMix(h, m.indexCount);
    h = fnvMix(h, m.lod1IndexCount ?? 0);
    h = fnvBytes(h, new Uint8Array(m.positions.buffer, m.positions.byteOffset, m.positions.byteLength), 0, Math.min(256, m.positions.byteLength));
    h = fnvBytes(h, new Uint8Array(m.indices.buffer, m.indices.byteOffset, m.indices.byteLength), 0, Math.min(256, m.indices.byteLength));
    const list = buckets.get(h);
    let matchedRef = -1;
    if (list) {
      for (const refIdx of list) {
        if (sameGeometry(m, meshes[refIdx])) {
          matchedRef = refIdx;
          break;
        }
      }
    }
    if (matchedRef >= 0) {
      const ref = meshes[matchedRef];
      m.flags |= FLAG_SHARED_GEO;
      m.geoRef = matchedRef;
      m.positions = ref.positions;
      m.normals = ref.normals;
      m.uvs = ref.uvs;
      m.colorAo = ref.colorAo;
      m.sunVis = ref.sunVis;
      m.winAttrs = ref.winAttrs;
      m.carKind = ref.carKind;
      m.indices = ref.indices;
      m.lod1Indices = ref.lod1Indices;
      if ((ref.flags & FLAG_LOD1) && m.lod1Indices) {
        m.flags |= FLAG_LOD1;
        m.lod1IndexCount = ref.lod1IndexCount;
        m.lod1FlagU32 = ref.lod1FlagU32;
      }
      saved++;
    } else if (list) {
      list.push(i);
    } else {
      buckets.set(h, [i]);
    }
  }
  return saved;
}
