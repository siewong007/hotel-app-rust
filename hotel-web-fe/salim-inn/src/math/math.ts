export type Vec3Tuple = [number, number, number];

export interface Vec3Like {
  x: number;
  y: number;
  z: number;
}

export function clamp(v: number, min: number, max: number): number {
  return v < min ? min : v > max ? max : v;
}

export function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

export function smoothstep(x: number, min: number, max: number): number {
  if (x <= min) return 0;
  if (x >= max) return 1;
  const t = (x - min) / (max - min);
  return t * t * (3 - 2 * t);
}

export function smootherstep(x: number, min: number, max: number): number {
  if (x <= min) return 0;
  if (x >= max) return 1;
  const t = (x - min) / (max - min);
  return t * t * t * (t * (t * 6 - 15) + 10);
}

export function damp(a: number, b: number, lambda: number, dt: number): number {
  return lerp(a, b, 1 - Math.exp(-lambda * dt));
}

export function degToRad(deg: number): number {
  return (deg * Math.PI) / 180;
}

export function lerpAngle(a: number, b: number, t: number): number {
  let d = ((b - a + Math.PI) % (Math.PI * 2)) - Math.PI;
  if (d < -Math.PI) d += Math.PI * 2;
  return a + d * t;
}

export function v3Dist(a: Vec3Like, b: Vec3Like): number {
  return Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z);
}

export function v3DistSq(a: Vec3Like, b: Vec3Like): number {
  const dx = a.x - b.x;
  const dy = a.y - b.y;
  const dz = a.z - b.z;
  return dx * dx + dy * dy + dz * dz;
}

export function mat4Identity(out = new Float32Array(16)): Float32Array {
  out.fill(0);
  out[0] = out[5] = out[10] = out[15] = 1;
  return out;
}

export function mat4Multiply(a: ArrayLike<number>, b: ArrayLike<number>, out = new Float32Array(16)): Float32Array {
  const a00 = a[0], a10 = a[1], a20 = a[2], a30 = a[3];
  const a01 = a[4], a11 = a[5], a21 = a[6], a31 = a[7];
  const a02 = a[8], a12 = a[9], a22 = a[10], a32 = a[11];
  const a03 = a[12], a13 = a[13], a23 = a[14], a33 = a[15];

  for (let col = 0; col < 4; col++) {
    const b0 = b[col * 4];
    const b1 = b[col * 4 + 1];
    const b2 = b[col * 4 + 2];
    const b3 = b[col * 4 + 3];
    out[col * 4] = a00 * b0 + a01 * b1 + a02 * b2 + a03 * b3;
    out[col * 4 + 1] = a10 * b0 + a11 * b1 + a12 * b2 + a13 * b3;
    out[col * 4 + 2] = a20 * b0 + a21 * b1 + a22 * b2 + a23 * b3;
    out[col * 4 + 3] = a30 * b0 + a31 * b1 + a32 * b2 + a33 * b3;
  }
  return out;
}

export function mat4ComposeTRSY(
  tx: number,
  ty: number,
  tz: number,
  rotY: number,
  sx: number,
  sy: number,
  sz: number,
  out = new Float32Array(16),
): Float32Array {
  const c = Math.cos(rotY);
  const s = Math.sin(rotY);
  out[0] = c * sx;
  out[1] = 0;
  out[2] = -s * sx;
  out[3] = 0;
  out[4] = 0;
  out[5] = sy;
  out[6] = 0;
  out[7] = 0;
  out[8] = s * sz;
  out[9] = 0;
  out[10] = c * sz;
  out[11] = 0;
  out[12] = tx;
  out[13] = ty;
  out[14] = tz;
  out[15] = 1;
  return out;
}

export function mat4Invert(m: ArrayLike<number>, out = new Float32Array(16)): Float32Array {
  const n11 = m[0], n21 = m[1], n31 = m[2], n41 = m[3];
  const n12 = m[4], n22 = m[5], n32 = m[6], n42 = m[7];
  const n13 = m[8], n23 = m[9], n33 = m[10], n43 = m[11];
  const n14 = m[12], n24 = m[13], n34 = m[14], n44 = m[15];

  const t11 = n23 * n34 * n42 - n24 * n33 * n42 + n24 * n32 * n43 - n22 * n34 * n43 - n23 * n32 * n44 + n22 * n33 * n44;
  const t12 = n14 * n33 * n42 - n13 * n34 * n42 - n14 * n32 * n43 + n12 * n34 * n43 + n13 * n32 * n44 - n12 * n33 * n44;
  const t13 = n13 * n24 * n42 - n14 * n23 * n42 + n14 * n22 * n43 - n12 * n24 * n43 - n13 * n22 * n44 + n12 * n23 * n44;
  const t14 = n14 * n23 * n32 - n13 * n24 * n32 - n14 * n22 * n33 + n12 * n24 * n33 + n13 * n22 * n34 - n12 * n23 * n34;

  const det = n11 * t11 + n21 * t12 + n31 * t13 + n41 * t14;
  if (Math.abs(det) < 1e-14) return mat4Identity(out);
  const detInv = 1 / det;

  out[0] = t11 * detInv;
  out[1] = (n24 * n33 * n41 - n23 * n34 * n41 - n24 * n31 * n43 + n21 * n34 * n43 + n23 * n31 * n44 - n21 * n33 * n44) * detInv;
  out[2] = (n22 * n34 * n41 - n24 * n32 * n41 + n24 * n31 * n42 - n21 * n34 * n42 - n22 * n31 * n44 + n21 * n32 * n44) * detInv;
  out[3] = (n23 * n32 * n41 - n22 * n33 * n41 - n23 * n31 * n42 + n21 * n33 * n42 + n22 * n31 * n43 - n21 * n32 * n43) * detInv;

  out[4] = t12 * detInv;
  out[5] = (n13 * n34 * n41 - n14 * n33 * n41 + n14 * n31 * n43 - n11 * n34 * n43 - n13 * n31 * n44 + n11 * n33 * n44) * detInv;
  out[6] = (n14 * n32 * n41 - n12 * n34 * n41 - n14 * n31 * n42 + n11 * n34 * n42 + n12 * n31 * n44 - n11 * n32 * n44) * detInv;
  out[7] = (n12 * n33 * n41 - n13 * n32 * n41 + n13 * n31 * n42 - n11 * n33 * n42 - n12 * n31 * n43 + n11 * n32 * n43) * detInv;

  out[8] = t13 * detInv;
  out[9] = (n14 * n23 * n41 - n13 * n24 * n41 - n14 * n21 * n43 + n11 * n24 * n43 + n13 * n21 * n44 - n11 * n23 * n44) * detInv;
  out[10] = (n12 * n24 * n41 - n14 * n22 * n41 + n14 * n21 * n42 - n11 * n24 * n42 - n12 * n21 * n44 + n11 * n22 * n44) * detInv;
  out[11] = (n13 * n22 * n41 - n12 * n23 * n41 - n13 * n21 * n42 + n11 * n23 * n42 + n12 * n21 * n43 - n11 * n22 * n43) * detInv;

  out[12] = t14 * detInv;
  out[13] = (n13 * n24 * n31 - n14 * n23 * n31 + n14 * n21 * n33 - n11 * n24 * n33 - n13 * n21 * n34 + n11 * n23 * n34) * detInv;
  out[14] = (n14 * n22 * n31 - n12 * n24 * n31 - n14 * n21 * n32 + n11 * n24 * n32 + n12 * n21 * n34 - n11 * n22 * n34) * detInv;
  out[15] = (n12 * n23 * n31 - n13 * n22 * n31 + n13 * n21 * n32 - n11 * n23 * n32 - n12 * n21 * n33 + n11 * n22 * n33) * detInv;
  return out;
}

export function transformPoint(m: ArrayLike<number>, x: number, y: number, z: number): Vec3Like {
  return {
    x: m[0] * x + m[4] * y + m[8] * z + m[12],
    y: m[1] * x + m[5] * y + m[9] * z + m[13],
    z: m[2] * x + m[6] * y + m[10] * z + m[14],
  };
}

/** Camera world transform matrix from position, look-target, and roll (rad). */
export function mat4CameraWorld(
  eye: Vec3Like,
  target: Vec3Like,
  rollRad: number,
  out = new Float32Array(16),
): Float32Array {
  let zx = eye.x - target.x;
  let zy = eye.y - target.y;
  let zz = eye.z - target.z;
  let zl = Math.hypot(zx, zy, zz);
  if (zl < 1e-8) { zz = 1; zl = 1; }
  zx /= zl; zy /= zl; zz /= zl;

  // up = (0, 1, 0), x = up x z
  let xx = zz;
  let xy = 0;
  let xz = -zx;
  let xl = Math.hypot(xx, xy, xz);
  if (xl < 1e-8) { xx = 1; xy = 0; xz = 0; xl = 1; }
  xx /= xl; xy /= xl; xz /= xl;

  // y = z x x
  const yx = zy * xz - zz * xy;
  const yy = zz * xx - zx * xz;
  const yz = zx * xy - zy * xx;

  const cr = Math.cos(rollRad);
  const sr = Math.sin(rollRad);
  // rotate local X, Y around local Z by rollRad (matching Three rotateZ)
  out[0] = xx * cr + yx * sr;
  out[1] = xy * cr + yy * sr;
  out[2] = xz * cr + yz * sr;
  out[3] = 0;
  out[4] = yx * cr - xx * sr;
  out[5] = yy * cr - xy * sr;
  out[6] = yz * cr - xz * sr;
  out[7] = 0;
  out[8] = zx;
  out[9] = zy;
  out[10] = zz;
  out[11] = 0;
  out[12] = eye.x;
  out[13] = eye.y;
  out[14] = eye.z;
  out[15] = 1;
  return out;
}

export function mat4PrincipalProjection(
  cx: number,
  cy: number,
  k: number,
  vw: number,
  vh: number,
  near: number,
  far: number,
  webgpuNdc: boolean,
  out = new Float32Array(16),
): Float32Array {
  const scale = near / k;
  const left = -cx * scale;
  const right = (vw - cx) * scale;
  const top = cy * scale;
  const bottom = -(vh - cy) * scale;

  const rw = right - left;
  const rh = top - bottom;
  const rd = far - near;

  out.fill(0);
  out[0] = (2 * near) / rw;
  out[5] = (2 * near) / rh;
  out[8] = (right + left) / rw;
  out[9] = (top + bottom) / rh;
  out[11] = -1;
  if (webgpuNdc) {
    out[10] = -far / rd;
    out[14] = -(far * near) / rd;
  } else {
    out[10] = -(far + near) / rd;
    out[14] = -(2 * far * near) / rd;
  }
  return out;
}

export function projectToNdc(
  worldPos: Vec3Like,
  viewProj: ArrayLike<number>,
): { x: number; y: number; z: number } {
  const w = viewProj[3] * worldPos.x + viewProj[7] * worldPos.y + viewProj[11] * worldPos.z + viewProj[15];
  if (Math.abs(w) < 1e-12) return { x: 0, y: 0, z: 2 };
  const invW = 1 / w;
  return {
    x: (viewProj[0] * worldPos.x + viewProj[4] * worldPos.y + viewProj[8] * worldPos.z + viewProj[12]) * invW,
    y: (viewProj[1] * worldPos.x + viewProj[5] * worldPos.y + viewProj[9] * worldPos.z + viewProj[13]) * invW,
    z: (viewProj[2] * worldPos.x + viewProj[6] * worldPos.y + viewProj[10] * worldPos.z + viewProj[14]) * invW,
  };
}

function cubicPolyEval(x0: number, x1: number, x2: number, x3: number, dt0: number, dt1: number, dt2: number, t: number): number {
  let t1 = (x1 - x0) / dt0 - (x2 - x0) / (dt0 + dt1) + (x2 - x1) / dt1;
  let t2 = (x2 - x1) / dt1 - (x3 - x1) / (dt1 + dt2) + (x3 - x2) / dt2;
  t1 *= dt1;
  t2 *= dt1;
  const c0 = x1;
  const c1 = t1;
  const c2 = -3 * x1 + 3 * x2 - 2 * t1 - t2;
  const c3 = 2 * x1 - 2 * x2 + t1 + t2;
  const tSq = t * t;
  return c0 + c1 * t + c2 * tSq + c3 * t * tSq;
}

/** Centripetal Catmull-Rom spline matching Three.js `CatmullRomCurve3(..., false, 'centripetal')`. */
export class CentripetalCatmullRom3 {
  readonly points: readonly Vec3Like[];

  constructor(points: readonly Vec3Like[]) {
    this.points = points;
  }

  getPoint(t: number, out: Vec3Like = { x: 0, y: 0, z: 0 }): Vec3Like {
    const pts = this.points;
    const l = pts.length;
    const p = (l - 1) * t;
    let intPoint = Math.floor(p);
    let weight = p - intPoint;
    if (weight < 0) weight = 0;
    if (weight === 0 && intPoint === l - 1) {
      intPoint = l - 2;
      weight = 1;
    }

    const p1 = pts[intPoint % l];
    const p2 = pts[(intPoint + 1) % l];
    const p0 = intPoint > 0
      ? pts[(intPoint - 1) % l]
      : { x: 2 * pts[0].x - pts[1].x, y: 2 * pts[0].y - pts[1].y, z: 2 * pts[0].z - pts[1].z };
    const p3 = intPoint + 2 <= l - 1
      ? pts[intPoint + 2]
      : { x: 2 * pts[l - 1].x - pts[l - 2].x, y: 2 * pts[l - 1].y - pts[l - 2].y, z: 2 * pts[l - 1].z - pts[l - 2].z };

    let dt0 = Math.pow(v3DistSq(p0, p1), 0.25);
    let dt1 = Math.pow(v3DistSq(p1, p2), 0.25);
    let dt2 = Math.pow(v3DistSq(p2, p3), 0.25);
    if (dt1 < 1e-4) dt1 = 1.0;
    if (dt0 < 1e-4) dt0 = dt1;
    if (dt2 < 1e-4) dt2 = dt1;

    out.x = cubicPolyEval(p0.x, p1.x, p2.x, p3.x, dt0, dt1, dt2, weight);
    out.y = cubicPolyEval(p0.y, p1.y, p2.y, p3.y, dt0, dt1, dt2, weight);
    out.z = cubicPolyEval(p0.z, p1.z, p2.z, p3.z, dt0, dt1, dt2, weight);
    return out;
  }
}
