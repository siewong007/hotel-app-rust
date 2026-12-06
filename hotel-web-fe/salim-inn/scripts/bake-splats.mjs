import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { gzipSync } from 'node:zlib';

const FE_ROOT = resolve(import.meta.dirname, '../..');
const COOKED_DIR = join(FE_ROOT, 'public/salim-inn/cooked');
const OUT_DIR = join(FE_ROOT, 'public/salim-inn/splats');
const FFMPEG = '/opt/anaconda3/bin/ffmpeg';
const TARGET_SPLATS = 120_000;

const FLAG_UV = 1 << 0;
const FLAG_COLOR_AO = 1 << 1;
const FLAG_SUN_VIS = 1 << 2;
const FLAG_WIN_ATTRS = 1 << 3;
const FLAG_CAR_KIND = 1 << 4;
const FLAG_INDEX_U32 = 1 << 5;
const FLAG_LOD1 = 1 << 7;
const FLAG_SHARED_GEO = 1 << 8;

const pad4 = (n) => (n + 3) & ~3;

function decodeSscn(buf) {
  const dv = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  const magic = dv.getUint32(0, true);
  if (magic !== 0x4e435353) throw new Error('Invalid SSCN magic');
  const meshCount = dv.getUint32(8, true);
  const instCount = dv.getUint32(12, true);
  const metaLen = dv.getUint32(16, true);
  const meta = JSON.parse(buf.subarray(20, 20 + metaLen).toString('utf8'));
  let off = 20 + pad4(metaLen);
  const take = (Ctor, count) => {
    const ab = buf.buffer.slice(buf.byteOffset + off, buf.byteOffset + off + count * Ctor.BYTES_PER_ELEMENT);
    off += pad4(count * Ctor.BYTES_PER_ELEMENT);
    return new Ctor(ab);
  };
  const readGeo = (m, prior) => {
    if ((m.flags & FLAG_SHARED_GEO) && m.geoRef !== undefined) {
      const ref = prior[m.geoRef];
      return { ...ref, ...m, positions: ref.positions, normals: ref.normals, uvs: ref.uvs, colorAo: ref.colorAo, sunVis: ref.sunVis, indices: ref.indices };
    }
    const positions = take(Uint16Array, m.vertexCount * 3);
    const normals = take(Int8Array, m.vertexCount * 3);
    const uvs = m.flags & FLAG_UV ? take(Uint16Array, m.vertexCount * 2) : null;
    const colorAo = m.flags & FLAG_COLOR_AO ? take(Uint8Array, m.vertexCount * 4) : null;
    const sunVis = m.flags & FLAG_SUN_VIS ? take(Uint8Array, m.vertexCount) : null;
    if (m.flags & FLAG_WIN_ATTRS) take(Float32Array, m.vertexCount * 6);
    if (m.flags & FLAG_CAR_KIND) take(Uint8Array, m.vertexCount);
    const indices = m.indexCount === 0
      ? new Uint16Array(0)
      : m.flags & FLAG_INDEX_U32
        ? take(Uint32Array, m.indexCount)
        : take(Uint16Array, m.indexCount);
    const l1 = m.lod1IndexCount ?? 0;
    if ((m.flags & FLAG_LOD1) && l1 > 0) {
      take(m.lod1FlagU32 ? Uint32Array : Uint16Array, l1);
    }
    return { ...m, positions, normals, uvs, colorAo, sunVis, indices };
  };

  const meshes = [];
  for (let i = 0; i < meshCount; i++) meshes.push(readGeo(meta.meshes[i], meshes));
  const instanced = [];
  for (let i = 0; i < instCount; i++) {
    const im = meta.instanced[i];
    const base = readGeo(im, meshes);
    const instanceMatrices = take(Float32Array, im.instanceCount * 16);
    const instanceColors = im.hasInstanceColors ? take(Uint8Array, im.instanceCount * 4) : null;
    const instanceAoSun = im.hasInstanceAoSun ? take(Uint8Array, im.instanceCount * 2) : null;
    instanced.push({ ...base, instanceCount: im.instanceCount, instanceMatrices, instanceColors, instanceAoSun });
  }
  return { meshes, instanced };
}

function loadTextureRgba(texPath, size = 192) {
  const raw = execFileSync(
    FFMPEG,
    ['-y', '-loglevel', 'error', '-i', texPath, '-vf', `scale=${size}:${size},vflip`, '-f', 'rawvideo', '-pix_fmt', 'rgba', 'pipe:1'],
    { maxBuffer: size * size * 4 + 4096 },
  );
  return { width: size, height: size, data: new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength) };
}

function sampleTex(tex, u, v) {
  const uu = ((u % 1) + 1) % 1;
  const vv = ((v % 1) + 1) % 1;
  const x = Math.min(tex.width - 1, Math.floor(uu * tex.width));
  const y = Math.min(tex.height - 1, Math.floor(vv * tex.height));
  const idx = (y * tex.width + x) * 4;
  return [tex.data[idx] / 255, tex.data[idx + 1] / 255, tex.data[idx + 2] / 255];
}

function tfPoint(m, x, y, z) {
  return [
    m[0] * x + m[4] * y + m[8] * z + m[12],
    m[1] * x + m[5] * y + m[9] * z + m[13],
    m[2] * x + m[6] * y + m[10] * z + m[14],
  ];
}

function tfNormal(m, x, y, z) {
  const nx = m[0] * x + m[4] * y + m[8] * z;
  const ny = m[1] * x + m[5] * y + m[9] * z;
  const nz = m[2] * x + m[6] * y + m[10] * z;
  const len = Math.hypot(nx, ny, nz) || 1;
  return [nx / len, ny / len, nz / len];
}

// Construct tangent-plane rotation quaternion aligned with surface normal `n`
function quatFromNormalAndTangent(nx, ny, nz, tx, ty, tz) {
  const tLen = Math.hypot(tx, ty, tz) || 1;
  let rx = tx / tLen;
  let ry = ty / tLen;
  let rz = tz / tLen;
  const ndt = rx * nx + ry * ny + rz * nz;
  rx -= nx * ndt;
  ry -= ny * ndt;
  rz -= nz * ndt;
  const rl = Math.hypot(rx, ry, rz);
  if (rl < 1e-4) {
    const up = Math.abs(ny) < 0.9 ? [0, 1, 0] : [1, 0, 0];
    rx = up[1] * nz - up[2] * ny;
    ry = up[2] * nx - up[0] * nz;
    rz = up[0] * ny - up[1] * nx;
  }
  const rNorm = Math.hypot(rx, ry, rz) || 1;
  rx /= rNorm; ry /= rNorm; rz /= rNorm;
  // binormal b = n x r
  const bx = ny * rz - nz * ry;
  const by = nz * rx - nx * rz;
  const bz = nx * ry - ny * rx;

  // Rotation matrix columns = [r, b, n]
  const m00 = rx, m01 = bx, m02 = nx;
  const m10 = ry, m11 = by, m12 = ny;
  const m20 = rz, m21 = bz, m22 = nz;
  const tr = m00 + m11 + m22;
  let qw, qx, qy, qz;
  if (tr > 0) {
    const s = Math.sqrt(tr + 1) * 2;
    qw = 0.25 * s;
    qx = (m21 - m12) / s;
    qy = (m02 - m20) / s;
    qz = (m10 - m01) / s;
  } else if (m00 > m11 && m00 > m22) {
    const s = Math.sqrt(1 + m00 - m11 - m22) * 2;
    qw = (m21 - m12) / s;
    qx = 0.25 * s;
    qy = (m01 + m10) / s;
    qz = (m02 + m20) / s;
  } else if (m11 > m22) {
    const s = Math.sqrt(1 + m11 - m00 - m22) * 2;
    qw = (m02 - m20) / s;
    qx = (m01 + m10) / s;
    qy = 0.25 * s;
    qz = (m12 + m21) / s;
  } else {
    const s = Math.sqrt(1 + m22 - m00 - m11) * 2;
    qw = (m10 - m01) / s;
    qx = (m02 + m20) / s;
    qy = (m12 + m21) / s;
    qz = 0.25 * s;
  }
  if (qw < 0) { qx = -qx; qy = -qy; qz = -qz; qw = -qw; }
  return [qx, qy, qz, qw];
}

// Deterministic PRNG (Mulberry32)
let seed = 0x51a71337;
function rand() {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}

const manifest = JSON.parse(readFileSync(join(COOKED_DIR, 'manifest.json'), 'utf8'));
const ext = decodeSscn(readFileSync(join(COOKED_DIR, 'exterior.bin')));
const intr = decodeSscn(readFileSync(join(COOKED_DIR, 'interior.bin')));

// Preload referenced diffuse textures for chromatic sampling
const texCache = new Map();
for (const mat of manifest.materials) {
  if (mat.mapId >= 0 && !texCache.has(mat.mapId)) {
    const tMeta = manifest.textures[mat.mapId];
    if (tMeta) {
      const p = join(COOKED_DIR, tMeta.url.replace(/^\/salim-inn\/cooked\//, ''));
      try {
        texCache.set(mat.mapId, loadTextureRgba(p, 192));
      } catch { /* fallback to material base color */ }
    }
  }
}

const sunDir = (() => {
  const s = [-0.94, 0.22, -0.25];
  const l = Math.hypot(s[0], s[1], s[2]);
  return [s[0] / l, s[1] / l, s[2] / l];
})();

const splats = [];
const zonePriority = {
  lobby: 65,
  'salim-inn': 55,
  corridor: 28,
  'corner-canopy': 18,
  mart: 12,
  'farley-blocks': 14,
  parking: 7,
  roads: 3.5,
  'far-field': 0.8,
  ground: 0.05,
};

function collectChunk(chunk) {
  const items = [];
  for (const m of chunk.meshes) {
    if (m.zone === 'room' || m.name === 'sky' || m.zone === 'room-shell') continue;
    const mat = manifest.materials[m.materialId];
    if (!mat || mat.blending === 'additive') continue;
    if (mat.transparent && mat.opacity < 0.35) continue;
    items.push({ m, mat, mats: [m.worldMatrix], cols: null, aos: null });
  }
  for (const im of chunk.instanced) {
    if (im.zone === 'room') continue;
    const mat = manifest.materials[im.materialId];
    if (!mat || mat.blending === 'additive') continue;
    const mats = [];
    for (let k = 0; k < im.instanceCount; k++) {
      mats.push(im.instanceMatrices.subarray(k * 16, k * 16 + 16));
    }
    items.push({ m: im, mat, mats, cols: im.instanceColors, aos: im.instanceAoSun });
  }
  return items;
}

const candidates = [...collectChunk(ext), ...collectChunk(intr)];

// Compute weighted surface area for stratified sampling across items
const records = [];
let totalWeight = 0;
for (const item of candidates) {
  const { m, mat, mats } = item;
  const triCount = m.indices.length > 0 ? Math.floor(m.indices.length / 3) : Math.floor(m.vertexCount / 3);
  if (triCount === 0) continue;
  const sx = (m.aabbMax[0] - m.aabbMin[0]) / 65535;
  const sy = (m.aabbMax[1] - m.aabbMin[1]) / 65535;
  const sz = (m.aabbMax[2] - m.aabbMin[2]) / 65535;

  let baseArea = 0;
  for (let t = 0; t < triCount; t++) {
    const i0 = m.indices.length > 0 ? m.indices[t * 3] : t * 3;
    const i1 = m.indices.length > 0 ? m.indices[t * 3 + 1] : t * 3 + 1;
    const i2 = m.indices.length > 0 ? m.indices[t * 3 + 2] : t * 3 + 2;
    const ax = (m.positions[i1 * 3] - m.positions[i0 * 3]) * sx;
    const ay = (m.positions[i1 * 3 + 1] - m.positions[i0 * 3 + 1]) * sy;
    const az = (m.positions[i1 * 3 + 2] - m.positions[i0 * 3 + 2]) * sz;
    const bx = (m.positions[i2 * 3] - m.positions[i0 * 3]) * sx;
    const by = (m.positions[i2 * 3 + 1] - m.positions[i0 * 3 + 1]) * sy;
    const bz = (m.positions[i2 * 3 + 2] - m.positions[i0 * 3 + 2]) * sz;
    const cx = ay * bz - az * by;
    const cy = az * bx - ax * bz;
    const cz = ax * by - ay * bx;
    baseArea += 0.5 * Math.hypot(cx, cy, cz);
  }
  const prio = zonePriority[m.zone] ?? 2;
  const effArea = Math.pow(Math.max(0.01, baseArea), 0.52) * Math.min(200, Math.sqrt(mats.length));
  const w = Math.max(0.01, effArea * prio);
  records.push({ item, triCount, sx, sy, sz, weight: w, baseArea });
  totalWeight += w;
}

const zoneTotals = {};
for (const rec of records) {
  const quota = Math.max(1, Math.round((rec.weight / totalWeight) * TARGET_SPLATS));
  const { item, triCount, sx, sy, sz } = rec;
  const { m, mat, mats, cols, aos } = item;
  zoneTotals[m.zone] = (zoneTotals[m.zone] ?? 0) + quota;
  const tex = mat.mapId >= 0 ? texCache.get(mat.mapId) : null;
  const usx = (m.uvMax[0] - m.uvMin[0]) / 65535;
  const usy = (m.uvMax[1] - m.uvMin[1]) / 65535;

  const avgTriArea = Math.max(0.002, (rec.baseArea * mats.length) / quota);
  const maxPatchR =
    m.zone === 'lobby' || m.zone === 'corridor'
      ? 0.22
      : m.zone === 'salim-inn' || m.zone === 'corner-canopy'
        ? 0.65
        : m.zone === 'ground'
          ? 140
          : m.zone === 'far-field'
            ? 14
            : 1.4;
  const minPatchR = m.zone === 'lobby' || m.zone === 'corridor' ? 0.02 : 0.04;
  const patchRadius = Math.min(maxPatchR, Math.max(minPatchR, Math.sqrt(avgTriArea / Math.PI) * 0.58));

  for (let s = 0; s < quota; s++) {
    const instIdx = Math.floor(rand() * mats.length);
    const wm = mats[instIdx];
    const t = Math.floor(rand() * triCount);
    const i0 = m.indices.length > 0 ? m.indices[t * 3] : t * 3;
    const i1 = m.indices.length > 0 ? m.indices[t * 3 + 1] : t * 3 + 1;
    const i2 = m.indices.length > 0 ? m.indices[t * 3 + 2] : t * 3 + 2;

    let r1 = rand();
    let r2 = rand();
    if (r1 + r2 > 1) { r1 = 1 - r1; r2 = 1 - r2; }
    const r0 = 1 - r1 - r2;

    const decPos = (vi) => [
      m.aabbMin[0] + m.positions[vi * 3] * sx,
      m.aabbMin[1] + m.positions[vi * 3 + 1] * sy,
      m.aabbMin[2] + m.positions[vi * 3 + 2] * sz,
    ];
    const p0 = decPos(i0), p1 = decPos(i1), p2 = decPos(i2);
    const lx = p0[0] * r0 + p1[0] * r1 + p2[0] * r2;
    const ly = p0[1] * r0 + p1[1] * r1 + p2[1] * r2;
    const lz = p0[2] * r0 + p1[2] * r1 + p2[2] * r2;
    const [wx, wy, wz] = tfPoint(wm, lx, ly, lz);

    const n = tfNormal(
      wm,
      (m.normals[i0 * 3] * r0 + m.normals[i1 * 3] * r1 + m.normals[i2 * 3] * r2) / 127,
      (m.normals[i0 * 3 + 1] * r0 + m.normals[i1 * 3 + 1] * r1 + m.normals[i2 * 3 + 1] * r2) / 127,
      (m.normals[i0 * 3 + 2] * r0 + m.normals[i1 * 3 + 2] * r1 + m.normals[i2 * 3 + 2] * r2) / 127,
    );

    let rCol = mat.color[0];
    let gCol = mat.color[1];
    let bCol = mat.color[2];
    if (m.colorAo && mat.vertexColors) {
      rCol *= (m.colorAo[i0 * 4] * r0 + m.colorAo[i1 * 4] * r1 + m.colorAo[i2 * 4] * r2) / 255;
      gCol *= (m.colorAo[i0 * 4 + 1] * r0 + m.colorAo[i1 * 4 + 1] * r1 + m.colorAo[i2 * 4 + 1] * r2) / 255;
      bCol *= (m.colorAo[i0 * 4 + 2] * r0 + m.colorAo[i1 * 4 + 2] * r1 + m.colorAo[i2 * 4 + 2] * r2) / 255;
    }
    if (cols) {
      rCol *= cols[instIdx * 4] / 255;
      gCol *= cols[instIdx * 4 + 1] / 255;
      bCol *= cols[instIdx * 4 + 2] / 255;
    }
    if (tex && m.uvs) {
      const u = m.uvMin[0] + (m.uvs[i0 * 2] * r0 + m.uvs[i1 * 2] * r1 + m.uvs[i2 * 2] * r2) * usx;
      const v = m.uvMin[1] + (m.uvs[i0 * 2 + 1] * r0 + m.uvs[i1 * 2 + 1] * r1 + m.uvs[i2 * 2 + 1] * r2) * usy;
      const [tr, tg, tb] = sampleTex(tex, u * mat.mapRepeat[0], v * mat.mapRepeat[1]);
      rCol *= tr * tr;
      gCol *= tg * tg;
      bCol *= tb * tb;
    }

    const vertAo = m.colorAo
      ? (m.colorAo[i0 * 4 + 3] * r0 + m.colorAo[i1 * 4 + 3] * r1 + m.colorAo[i2 * 4 + 3] * r2) / 255
      : 1;
    const sunV = m.sunVis
      ? (m.sunVis[i0] * r0 + m.sunVis[i1] * r1 + m.sunVis[i2] * r2) / 255
      : aos
        ? aos[instIdx * 2 + 1] / 255
        : 1;
    const instAo = aos ? aos[instIdx * 2] / 255 : 1;
    const ao = vertAo * instAo;

    const ndl = Math.max(0, n[0] * sunDir[0] + n[1] * sunDir[1] + n[2] * sunDir[2]);
    const hemi = 0.48 + 0.52 * (0.5 + 0.5 * n[1]);
    const litR = rCol * (ao * (0.34 * hemi + 0.92 * ndl * sunV) + 0.06) + mat.emissive[0] * mat.emissiveIntensity * 0.38;
    const litG = gCol * (ao * (0.35 * hemi + 0.72 * ndl * sunV) + 0.06) + mat.emissive[1] * mat.emissiveIntensity * 0.38;
    const litB = bCol * (ao * (0.42 * hemi + 0.54 * ndl * sunV) + 0.07) + mat.emissive[2] * mat.emissiveIntensity * 0.38;

    const tm = (c) => {
      const m = c / (1 + c * 1.15);
      return Math.pow(Math.min(1, Math.max(0, m)), 1 / 2.2);
    };

    const q = quatFromNormalAndTangent(n[0], n[1], n[2], p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]);
    splats.push({
      x: wx,
      y: wy,
      z: wz,
      alpha: Math.min(0.98, Math.max(0.75, mat.opacity)),
      r: tm(litR),
      g: tm(litG),
      b: tm(litB),
      sx: patchRadius,
      sy: patchRadius,
      sz: Math.max(0.015, patchRadius * 0.14),
      qx: q[0],
      qy: q[1],
      qz: q[2],
    });
  }
}

// Compute fractionalBits for lossless 24-bit coordinate range
let maxAbs = 1;
for (const s of splats) {
  maxAbs = Math.max(maxAbs, Math.abs(s.x), Math.abs(s.y), Math.abs(s.z));
}
let fractionalBits = 12;
while (fractionalBits > 6 && maxAbs >= ((1 << 23) - 8) / (1 << fractionalBits)) {
  fractionalBits--;
}
const fixedScale = 1 << fractionalBits;
const numPoints = splats.length;

// Pack Niantic .spz v2 binary layout
const headerSize = 16;
const rawLen = headerSize + numPoints * 9 + numPoints + numPoints * 3 + numPoints * 3 + numPoints * 3;
const raw = new Uint8Array(rawLen);
const dv = new DataView(raw.buffer);
dv.setUint32(0, 0x5053474e, true); // NGSP
dv.setUint32(4, 2, true); // version 2
dv.setUint32(8, numPoints, true);
raw[12] = 0; // shDegree = 0
raw[13] = fractionalBits;
raw[14] = 0; // flags
raw[15] = 0; // reserved

let posOff = headerSize;
let alpOff = posOff + numPoints * 9;
let colOff = alpOff + numPoints;
let sclOff = colOff + numPoints * 3;
let rotOff = sclOff + numPoints * 3;

const SH_C0 = 0.28209479177387814;
const SPZ_COLOR_SCALE = 0.15;
const clampU8 = (v) => Math.max(0, Math.min(255, Math.round(v)));

for (let i = 0; i < numPoints; i++) {
  const s = splats[i];
  const coords = [s.x, s.y, s.z];
  for (let c = 0; c < 3; c++) {
    let q = Math.round(coords[c] * fixedScale);
    if (q < 0) q += 0x1000000;
    raw[posOff++] = q & 0xff;
    raw[posOff++] = (q >> 8) & 0xff;
    raw[posOff++] = (q >> 16) & 0xff;
  }

  raw[alpOff++] = clampU8(s.alpha * 255);

  const rgb = [s.r, s.g, s.b];
  for (let c = 0; c < 3; c++) {
    const dc = (rgb[c] - 0.5) / SH_C0;
    raw[colOff++] = clampU8((dc * SPZ_COLOR_SCALE + 0.5) * 255);
  }

  const sc = [s.sx, s.sy, s.sz];
  for (let c = 0; c < 3; c++) {
    raw[sclOff++] = clampU8((Math.log(Math.max(1e-4, sc[c])) + 10.0) * 16.0);
  }

  raw[rotOff++] = clampU8(s.qx * 127.5 + 127.5);
  raw[rotOff++] = clampU8(s.qy * 127.5 + 127.5);
  raw[rotOff++] = clampU8(s.qz * 127.5 + 127.5);
}

const spzGz = gzipSync(raw, { level: 9 });
rmSync(OUT_DIR, { recursive: true, force: true });
mkdirSync(OUT_DIR, { recursive: true });
writeFileSync(join(OUT_DIR, 'salim-world.spz'), spzGz);
writeFileSync(
  join(OUT_DIR, 'manifest.json'),
  JSON.stringify(
    {
      format: 'spz-v2',
      url: '/salim-inn/splats/salim-world.spz',
      numPoints,
      fractionalBits,
      rawBytes: rawLen,
      gzBytes: spzGz.byteLength,
    },
    null,
    2,
  ),
);
console.log('[bake-splats] zone totals:', zoneTotals);
console.log(
  `[bake-splats] ${numPoints} Gaussians (fractionalBits=${fractionalBits}, maxAbs=${maxAbs.toFixed(1)}m) -> ${(spzGz.byteLength / 1024).toFixed(1)} kB (.spz)`,
);
