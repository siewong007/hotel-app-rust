import * as THREE from 'three';
import { MeshBVH } from 'three-mesh-bvh';

/** Subdivide triangles with any edge longer than `maxEdge` up to `maxDepth`
 *  levels so baked vertex AO captures sharp architectural contact gradients. */
export function subdivideLargeTriangles(
  src: THREE.BufferGeometry,
  maxEdge: number,
  maxDepth = 3,
  maxTris = 45000,
): THREE.BufferGeometry {
  const posAttr = src.getAttribute('position');
  const normAttr = src.getAttribute('normal');
  if (!posAttr || !normAttr) return src;
  // Skip geometries with custom vertex attributes that would complicate interpolation.
  if (src.getAttribute('aWin') || src.getAttribute('aKind')) return src;

  const g = src.index ? src.toNonIndexed() : src.clone();
  const p = g.getAttribute('position');
  const n = g.getAttribute('normal');
  const uv = g.getAttribute('uv') as THREE.BufferAttribute | undefined;
  const col = g.getAttribute('color') as THREE.BufferAttribute | undefined;
  if (!p || !n) return src;

  let triCount = (p.count / 3) | 0;
  if (triCount === 0 || triCount >= maxTris) return g;

  const hasUv = Boolean(uv);
  const hasCol = Boolean(col);
  const posArr: number[] = Array.from(p.array as ArrayLike<number>);
  const normArr: number[] = Array.from(n.array as ArrayLike<number>);
  const uvArr: number[] = hasUv ? Array.from(uv!.array as ArrayLike<number>) : [];
  const colArr: number[] = hasCol ? Array.from(col!.array as ArrayLike<number>) : [];

  const maxSq = maxEdge * maxEdge;
  const d2 = (arr: number[], a: number, b: number) => {
    const dx = arr[a * 3] - arr[b * 3];
    const dy = arr[a * 3 + 1] - arr[b * 3 + 1];
    const dz = arr[a * 3 + 2] - arr[b * 3 + 2];
    return dx * dx + dy * dy + dz * dz;
  };

  for (let depth = 0; depth < maxDepth; depth++) {
    const nextPos: number[] = [];
    const nextNorm: number[] = [];
    const nextUv: number[] = [];
    const nextCol: number[] = [];
    let anySplit = false;
    const curTris = (posArr.length / 9) | 0;

    const pushVert = (arrP: number[], arrN: number[], arrU: number[], arrC: number[], idx: number) => {
      arrP.push(posArr[idx * 3], posArr[idx * 3 + 1], posArr[idx * 3 + 2]);
      arrN.push(normArr[idx * 3], normArr[idx * 3 + 1], normArr[idx * 3 + 2]);
      if (hasUv) arrU.push(uvArr[idx * 2], uvArr[idx * 2 + 1]);
      if (hasCol) arrC.push(colArr[idx * 3], colArr[idx * 3 + 1], colArr[idx * 3 + 2]);
    };

    const midVert = (a: number, b: number) => {
      const mx = (posArr[a * 3] + posArr[b * 3]) * 0.5;
      const my = (posArr[a * 3 + 1] + posArr[b * 3 + 1]) * 0.5;
      const mz = (posArr[a * 3 + 2] + posArr[b * 3 + 2]) * 0.5;
      let nx = (normArr[a * 3] + normArr[b * 3]) * 0.5;
      let ny = (normArr[a * 3 + 1] + normArr[b * 3 + 1]) * 0.5;
      let nz = (normArr[a * 3 + 2] + normArr[b * 3 + 2]) * 0.5;
      const nl = Math.hypot(nx, ny, nz) || 1;
      nx /= nl; ny /= nl; nz /= nl;
      const u = hasUv ? (uvArr[a * 2] + uvArr[b * 2]) * 0.5 : 0;
      const v = hasUv ? (uvArr[a * 2 + 1] + uvArr[b * 2 + 1]) * 0.5 : 0;
      const r = hasCol ? (colArr[a * 3] + colArr[b * 3]) * 0.5 : 1;
      const gCol = hasCol ? (colArr[a * 3 + 1] + colArr[b * 3 + 1]) * 0.5 : 1;
      const bCol = hasCol ? (colArr[a * 3 + 2] + colArr[b * 3 + 2]) * 0.5 : 1;
      return { mx, my, mz, nx, ny, nz, u, v, r, gCol, bCol };
    };

    const pushMid = (m: ReturnType<typeof midVert>) => {
      nextPos.push(m.mx, m.my, m.mz);
      nextNorm.push(m.nx, m.ny, m.nz);
      if (hasUv) nextUv.push(m.u, m.v);
      if (hasCol) nextCol.push(m.r, m.gCol, m.bCol);
    };

    for (let t = 0; t < curTris; t++) {
      const i0 = t * 3;
      const i1 = t * 3 + 1;
      const i2 = t * 3 + 2;
      const e0 = d2(posArr, i0, i1);
      const e1 = d2(posArr, i1, i2);
      const e2 = d2(posArr, i2, i0);
      if (Math.max(e0, e1, e2) > maxSq && (nextPos.length / 9 + (curTris - t) + 4) <= maxTris) {
        anySplit = true;
        const m01 = midVert(i0, i1);
        const m12 = midVert(i1, i2);
        const m20 = midVert(i2, i0);
        // 4 sub-triangles
        pushVert(nextPos, nextNorm, nextUv, nextCol, i0); pushMid(m01); pushMid(m20);
        pushMid(m01); pushVert(nextPos, nextNorm, nextUv, nextCol, i1); pushMid(m12);
        pushMid(m20); pushMid(m12); pushVert(nextPos, nextNorm, nextUv, nextCol, i2);
        pushMid(m01); pushMid(m12); pushMid(m20);
      } else {
        pushVert(nextPos, nextNorm, nextUv, nextCol, i0);
        pushVert(nextPos, nextNorm, nextUv, nextCol, i1);
        pushVert(nextPos, nextNorm, nextUv, nextCol, i2);
      }
    }

    posArr.length = 0; posArr.push(...nextPos);
    normArr.length = 0; normArr.push(...nextNorm);
    if (hasUv) { uvArr.length = 0; uvArr.push(...nextUv); }
    if (hasCol) { colArr.length = 0; colArr.push(...nextCol); }
    triCount = (posArr.length / 9) | 0;
    if (!anySplit || triCount >= maxTris) break;
  }

  const out = new THREE.BufferGeometry();
  out.setAttribute('position', new THREE.Float32BufferAttribute(posArr, 3));
  out.setAttribute('normal', new THREE.Float32BufferAttribute(normArr, 3));
  if (hasUv) out.setAttribute('uv', new THREE.Float32BufferAttribute(uvArr, 2));
  if (hasCol) out.setAttribute('color', new THREE.Float32BufferAttribute(colArr, 3));
  return out;
}

/** Build a single world-space MeshBVH from an array of (geometry, worldMatrix) pairs. */
export function buildCombinedBvh(
  sources: Array<{ geometry: THREE.BufferGeometry; matrix: THREE.Matrix4 }>,
): MeshBVH {
  let totalVerts = 0;
  for (const s of sources) {
    const p = s.geometry.getAttribute('position');
    if (!p) continue;
    const n = s.geometry.index ? s.geometry.index.count : p.count;
    totalVerts += n;
  }
  const positions = new Float32Array(Math.max(9, totalVerts * 3));
  const v = new THREE.Vector3();
  let w = 0;
  for (const s of sources) {
    const p = s.geometry.getAttribute('position');
    if (!p) continue;
    const idx = s.geometry.index;
    const count = idx ? idx.count : p.count;
    for (let i = 0; i < count; i++) {
      const k = idx ? idx.getX(i) : i;
      v.fromBufferAttribute(p, k).applyMatrix4(s.matrix);
      positions[w++] = v.x;
      positions[w++] = v.y;
      positions[w++] = v.z;
    }
  }
  const soup = new THREE.BufferGeometry();
  soup.setAttribute('position', new THREE.BufferAttribute(positions.subarray(0, w), 3));
  return new MeshBVH(soup);
}

const HALTON2: [number, number][] = (() => {
  const radInv = (i: number, base: number) => {
    let f = 1;
    let r = 0;
    let n = i;
    while (n > 0) {
      f /= base;
      r += f * (n % base);
      n = Math.floor(n / base);
    }
    return r;
  };
  const arr: [number, number][] = [];
  for (let i = 1; i <= 32; i++) arr.push([radInv(i, 2), radInv(i, 3)]);
  return arr;
})();

function orthoBasis(n: THREE.Vector3, t: THREE.Vector3, b: THREE.Vector3): void {
  if (Math.abs(n.z) < 0.999) t.set(0, 0, 1).cross(n).normalize();
  else t.set(1, 0, 0).cross(n).normalize();
  b.crossVectors(n, t).normalize();
}

export interface BakeVertexOptions {
  bvh: MeshBVH;
  worldMatrix: THREE.Matrix4;
  sunDir: THREE.Vector3 | null;
  aoRays: number;
  aoRadius: number;
  aoStrength: number;
  aoFloor: number;
  sunRays: number;
}

export function bakeVertexAoAndSun(
  geometry: THREE.BufferGeometry,
  opts: BakeVertexOptions,
): { ao: Uint8Array; sunVis: Uint8Array | null } {
  const posAttr = geometry.getAttribute('position');
  const normAttr = geometry.getAttribute('normal');
  const vCount = posAttr.count;
  const ao = new Uint8Array(vCount);
  const sunVis = opts.sunDir ? new Uint8Array(vCount) : null;

  const normalMatrix = new THREE.Matrix3().getNormalMatrix(opts.worldMatrix);
  const wp = new THREE.Vector3();
  const wn = new THREE.Vector3();
  const t = new THREE.Vector3();
  const b = new THREE.Vector3();
  const dir = new THREE.Vector3();
  const ray = new THREE.Ray();

  let st = new THREE.Vector3();
  let sb = new THREE.Vector3();
  if (opts.sunDir) {
    st = new THREE.Vector3();
    sb = new THREE.Vector3();
    orthoBasis(opts.sunDir, st, sb);
  }

  for (let i = 0; i < vCount; i++) {
    wp.fromBufferAttribute(posAttr, i).applyMatrix4(opts.worldMatrix);
    wn.fromBufferAttribute(normAttr, i).applyMatrix3(normalMatrix).normalize();
    if (wn.lengthSq() < 0.1) wn.set(0, 1, 0);

    orthoBasis(wn, t, b);
    const spin = (((i * 2654435761) >>> 0) % 1024) * ((Math.PI * 2) / 1024);
    ray.origin.copy(wp).addScaledVector(wn, 0.025);

    let occ = 0;
    for (let k = 0; k < opts.aoRays; k++) {
      const [u1, u2] = HALTON2[k];
      const phi = u1 * Math.PI * 2 + spin;
      const cosTheta = Math.sqrt(1 - u2);
      const sinTheta = Math.sqrt(u2);
      dir
        .set(0, 0, 0)
        .addScaledVector(t, Math.cos(phi) * sinTheta)
        .addScaledVector(b, Math.sin(phi) * sinTheta)
        .addScaledVector(wn, cosTheta)
        .normalize();
      ray.direction.copy(dir);
      const hit = opts.bvh.raycastFirst(ray, THREE.DoubleSide, 0.015, opts.aoRadius);
      if (hit) {
        const w = 1 - hit.distance / opts.aoRadius;
        occ += w;
      }
    }
    const rawAo = Math.max(opts.aoFloor, Math.min(1, 1 - (occ / opts.aoRays) * opts.aoStrength));
    ao[i] = Math.round(rawAo * 255);

    if (sunVis && opts.sunDir) {
      const nDotL = wn.dot(opts.sunDir);
      if (nDotL <= -0.02) {
        sunVis[i] = 0;
      } else {
        let lit = 0;
        const spread = 0.028; // soft sun angular jitter (~1.6 deg)
        for (let k = 0; k < opts.sunRays; k++) {
          const [u1, u2] = HALTON2[k];
          const ang = u1 * Math.PI * 2 + spin;
          const r = Math.sqrt(u2) * spread;
          dir
            .copy(opts.sunDir)
            .addScaledVector(st, Math.cos(ang) * r)
            .addScaledVector(sb, Math.sin(ang) * r)
            .normalize();
          ray.direction.copy(dir);
          const hit = opts.bvh.raycastFirst(ray, THREE.DoubleSide, 0.04, 1800);
          if (!hit) lit++;
        }
        sunVis[i] = Math.round((lit / opts.sunRays) * 255);
      }
    }
  }

  return { ao, sunVis };
}

/** Bake a 1024x1024 world-space ground shadow & ambient-occlusion RGBA canvas
 *  covering [minX, maxX] x [minZ, maxZ] using the exterior BVH. */
export function bakeGroundShadowCanvas(
  bvh: MeshBVH,
  sunDir: THREE.Vector3,
  bounds: { minX: number; maxX: number; minZ: number; maxZ: number },
  size = 1024,
): HTMLCanvasElement {
  const c = document.createElement('canvas');
  c.width = size;
  c.height = size;
  const ctx = c.getContext('2d')!;
  const img = ctx.createImageData(size, size);
  const d = img.data;

  const st = new THREE.Vector3();
  const sb = new THREE.Vector3();
  orthoBasis(sunDir, st, sb);
  const up = new THREE.Vector3(0, 1, 0);
  const t = new THREE.Vector3(1, 0, 0);
  const b = new THREE.Vector3(0, 0, 1);
  const ray = new THREE.Ray();
  const dir = new THREE.Vector3();

  const spanX = bounds.maxX - bounds.minX;
  const spanZ = bounds.maxZ - bounds.minZ;
  const aoRays = 6;
  const sunRays = 2;

  for (let py = 0; py < size; py++) {
    // WebGL flipY=true maps image row 0 (top) -> v = 1 -> world Z = maxZ, OR row 0 -> minZ.
    // Encode cleanly so world (x, z) -> uv.x = (x - minX)/spanX, uv.y = (z - minZ)/spanZ sampled at row = py
    const vz = (py + 0.5) / size;
    const wz = bounds.minZ + vz * spanZ;
    for (let px = 0; px < size; px++) {
      const ux = (px + 0.5) / size;
      const wx = bounds.minX + ux * spanX;
      const spin = (((px * 73856093) ^ (py * 19349663)) >>> 0) % 256 * ((Math.PI * 2) / 256);

      ray.origin.set(wx, 0.08, wz);

      // Soft sun visibility
      let lit = 0;
      for (let k = 0; k < sunRays; k++) {
        const [u1, u2] = HALTON2[k];
        const ang = u1 * Math.PI * 2 + spin;
        const r = Math.sqrt(u2) * 0.025;
        dir
          .copy(sunDir)
          .addScaledVector(st, Math.cos(ang) * r)
          .addScaledVector(sb, Math.sin(ang) * r)
          .normalize();
        ray.direction.copy(dir);
        const hit = bvh.raycastFirst(ray, THREE.DoubleSide, 0.04, 1500);
        if (!hit) lit++;
      }

      // Hemisphere ground AO
      let occ = 0;
      for (let k = 0; k < aoRays; k++) {
        const [u1, u2] = HALTON2[k];
        const phi = u1 * Math.PI * 2 + spin;
        const cosTheta = Math.sqrt(1 - u2);
        const sinTheta = Math.sqrt(u2);
        dir
          .set(0, 0, 0)
          .addScaledVector(t, Math.cos(phi) * sinTheta)
          .addScaledVector(b, Math.sin(phi) * sinTheta)
          .addScaledVector(up, cosTheta)
          .normalize();
        ray.direction.copy(dir);
        const hit = bvh.raycastFirst(ray, THREE.DoubleSide, 0.05, 5.5);
        if (hit) occ += 1 - hit.distance / 5.5;
      }

      const idx = (py * size + px) * 4;
      d[idx] = Math.round((lit / sunRays) * 255);
      d[idx + 1] = Math.round(Math.max(0.32, 1 - (occ / aoRays) * 0.68) * 255);
      d[idx + 2] = 255;
      d[idx + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);
  return c;
}
