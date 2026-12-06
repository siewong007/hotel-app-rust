import { CHAPTERS } from '../experience/Timeline';
import type { CookedCameraChapter } from './types';
import {
  CentripetalCatmullRom3,
  clamp,
  damp,
  degToRad,
  lerp,
  v3Dist,
  v3DistSq,
  type Vec3Like,
} from '../math/math';

const SAMPLES_PER_SEG = 96;
const DESIGN_ASPECT = 16 / 9;

interface ChapterMap {
  id: number;
  p0: number;
  p1: number;
  t0: number;
  t1: number;
  ts: Float64Array;
  cum: Float64Array;
  holdIn: number;
  holdOut: number;
}

const HOLDS: Record<number, [number, number]> = {
  1: [0.0, 0.18],
  2: [0.04, 0.06],
  3: [0.03, 0.22],
  4: [0.04, 0.05],
  5: [0.03, 0.3],
  6: [0.02, 0.38],
  7: [0.05, 0.18],
  8: [0.05, 0.5],
};

function trapezoid(u: number, r = 0.3): number {
  if (u <= 0) return 0;
  if (u >= 1) return 1;
  const vmax = 1 / (1 - r);
  if (u < r) return vmax * (u / 2 - (r / (2 * Math.PI)) * Math.sin((Math.PI * u) / r));
  if (u > 1 - r) {
    const w = 1 - u;
    return 1 - vmax * (w / 2 - (r / (2 * Math.PI)) * Math.sin((Math.PI * w) / r));
  }
  return vmax * (r / 2 + (u - r));
}

export interface CameraRigLiteOutput {
  pos: Vec3Like;
  target: Vec3Like;
  rollRad: number;
  principalX: number;
  principalY: number;
  scaleK: number;
  focusDistance: number;
}

export class CameraRigLite {
  readonly posCurve: CentripetalCatmullRom3;
  readonly tgtCurve: CentripetalCatmullRom3;
  private fovs: number[] = [];
  private rolls: number[] = [];
  private maps: ChapterMap[] = [];
  private n: number;

  private look: Vec3Like = { x: 0, y: 0, z: 0 };
  private lookVel: Vec3Like = { x: 0, y: 0, z: 0 };
  private primed = false;
  smoothTime = 0.32;
  private idleTime = 0;

  private aspect = 16 / 9;
  private vw = 1600;
  private vh = 900;

  view: { pos: Vec3Like; target: Vec3Like; rect: { x: number; y: number; w: number; h: number }; vfov: number; roll?: number } | null = null;
  viewWeight = 0;
  subject: Vec3Like | null = null;
  focus = 5;
  private focusPrimed = false;
  shiftX = 0.12;
  override: { pos: Vec3Like; target: Vec3Like; fov: number; noShift?: boolean; roll?: number } | null = null;

  constructor(chapters: readonly CookedCameraChapter[]) {
    const pos: Vec3Like[] = [];
    const tgt: Vec3Like[] = [];
    const ends: number[] = [];
    for (const ch of chapters) {
      for (const p of ch.points) {
        pos.push({ x: p.pos[0], y: p.pos[1], z: p.pos[2] });
        tgt.push({ x: p.target[0], y: p.target[1], z: p.target[2] });
        this.fovs.push(p.fov);
        this.rolls.push(p.roll);
      }
      ends.push(pos.length - 1);
    }
    this.n = pos.length;
    this.posCurve = new CentripetalCatmullRom3(pos);
    this.tgtCurve = new CentripetalCatmullRom3(tgt);

    let prevEnd = 0;
    chapters.forEach((ch, k) => {
      const def = CHAPTERS.find((c) => c.id === ch.id)!;
      const i0 = k === 0 ? 0 : prevEnd;
      const i1 = ends[k];
      prevEnd = i1;
      const t0 = i0 / (this.n - 1);
      const t1 = i1 / (this.n - 1);
      const segs = Math.max(1, i1 - i0);
      const count = segs * SAMPLES_PER_SEG + 1;
      const ts = new Float64Array(count);
      const cum = new Float64Array(count);
      let prev = this.posCurve.getPoint(t0);
      for (let s = 0; s < count; s++) {
        const t = t0 + ((t1 - t0) * s) / (count - 1);
        ts[s] = t;
        if (s === 0) continue;
        const p = this.posCurve.getPoint(t);
        const d = v3Dist(p, prev);
        const y = (p.y + prev.y) / 2;
        const w = ch.weight === 'altitude' ? 1 / Math.pow(Math.max(y, 0) + 8, 0.72) : 1;
        cum[s] = cum[s - 1] + d * w;
        prev = p;
      }
      const total = cum[count - 1] || 1;
      for (let s = 0; s < count; s++) cum[s] /= total;
      const [holdIn, holdOut] = HOLDS[ch.id] ?? [0, 0];
      this.maps.push({ id: ch.id, p0: def.p0, p1: def.p1, t0, t1, ts, cum, holdIn, holdOut });
    });
  }

  setViewport(w: number, h: number): void {
    this.aspect = w / h;
    this.vw = w;
    this.vh = h;
  }

  paramAt(p: number): number {
    const m = this.maps.find((c) => p < c.p1) ?? this.maps[this.maps.length - 1];
    let u = (p - m.p0) / (m.p1 - m.p0);
    u = clamp(u, 0, 1);
    const span = 1 - m.holdIn - m.holdOut;
    u = clamp((u - m.holdIn) / span, 0, 1);
    const s = trapezoid(u, 0.3);
    const { cum, ts } = m;
    let lo = 0, hi = cum.length - 1;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (cum[mid] < s) lo = mid;
      else hi = mid;
    }
    const f = cum[hi] - cum[lo] > 1e-12 ? (s - cum[lo]) / (cum[hi] - cum[lo]) : 0;
    return ts[lo] + (ts[hi] - ts[lo]) * f;
  }

  private scalarAt(values: number[], t: number): number {
    const x = t * (this.n - 1);
    const i = Math.min(this.n - 2, Math.max(0, Math.floor(x)));
    const f = x - i;
    const s = f * f * (3 - 2 * f);
    return values[i] + (values[i + 1] - values[i]) * s;
  }

  private effectiveFov(designFov: number): number {
    const a = this.aspect;
    if (a >= DESIGN_ASPECT) return designFov;
    const k = a >= 1 ? 0.3 : 0.4;
    const f = Math.pow(DESIGN_ASPECT / a, k);
    const fov = (2 * Math.atan(Math.tan((designFov * Math.PI) / 360) * f) * 180) / Math.PI;
    return Math.min(fov, a >= 1 ? 80 : 72);
  }

  private pathPrincipal(fov: number): [number, number, number] {
    const a = this.aspect, W = this.vw, H = this.vh;
    const sy = a < 0.8 ? 0.11 : a < 1.2 ? 0.05 : 0;
    const sx = a >= 1.2 ? this.shiftX : 0;
    return [W / 2 + sx * W, H / 2 - sy * H, H / (2 * Math.tan((fov * Math.PI) / 360))];
  }

  private pullFocus(pos: Vec3Like, aim: Vec3Like, dt: number): void {
    const d = v3Dist(pos, this.subject ?? aim);
    this.focus = this.focusPrimed ? damp(this.focus, d, 5, Math.min(dt, 0.1)) : d;
    if (Math.abs(this.focus - d) < 5e-4) this.focus = d;
    this.focusPrimed = true;
  }

  snap(): void {
    this.primed = false;
    this.focusPrimed = false;
  }

  get lookTarget(): Vec3Like {
    return this.look;
  }

  update(progress: number, dt: number, idleWeight = 0): CameraRigLiteOutput {
    if (this.override) {
      const o = this.override;
      this.look = { ...o.target };
      this.focusPrimed = false;
      this.pullFocus(o.pos, o.target, dt);
      const [cx, cy, k] = o.noShift
        ? [this.vw / 2, this.vh / 2, this.vh / (2 * Math.tan((o.fov * Math.PI) / 360))]
        : this.pathPrincipal(o.fov);
      return {
        pos: { ...o.pos },
        target: { ...o.target },
        rollRad: o.roll ? degToRad(o.roll) : 0,
        principalX: cx,
        principalY: cy,
        scaleK: k,
        focusDistance: this.focus,
      };
    }

    const t = this.paramAt(progress);
    const pos = this.posCurve.getPoint(t);
    const tgt = this.tgtCurve.getPoint(t);
    const fov = this.scalarAt(this.fovs, t);
    const rollDeg = this.scalarAt(this.rolls, t);

    this.idleTime += dt;
    if (idleWeight > 0.001) {
      const ang = Math.sin(this.idleTime * ((2 * Math.PI) / 70)) * degToRad(9) * idleWeight;
      const rx = pos.x - tgt.x;
      const rz = pos.z - tgt.z;
      const c = Math.cos(ang), s = Math.sin(ang);
      pos.x = tgt.x + rx * c - rz * s;
      pos.z = tgt.z + rx * s + rz * c;
    }

    if (!this.primed) {
      this.look = { ...tgt };
      this.lookVel = { x: 0, y: 0, z: 0 };
      this.primed = true;
    } else {
      const omega = 2 / this.smoothTime;
      const x = omega * Math.min(dt, 0.1);
      const exp = 1 / (1 + x + 0.48 * x * x + 0.235 * x * x * x);
      const cx = this.look.x - tgt.x;
      const cy = this.look.y - tgt.y;
      const cz = this.look.z - tgt.z;
      const dtClamped = Math.min(dt, 0.1);
      const tx = (this.lookVel.x + cx * omega) * dtClamped;
      const ty = (this.lookVel.y + cy * omega) * dtClamped;
      const tz = (this.lookVel.z + cz * omega) * dtClamped;
      this.lookVel.x = (this.lookVel.x - tx * omega) * exp;
      this.lookVel.y = (this.lookVel.y - ty * omega) * exp;
      this.lookVel.z = (this.lookVel.z - tz * omega) * exp;
      this.look.x = tgt.x + (cx + tx) * exp;
      this.look.y = tgt.y + (cy + ty) * exp;
      this.look.z = tgt.z + (cz + tz) * exp;
      const vSq = this.lookVel.x * this.lookVel.x + this.lookVel.y * this.lookVel.y + this.lookVel.z * this.lookVel.z;
      if (v3DistSq(this.look, tgt) < 1e-8 && vSq < 1e-8) {
        this.look = { ...tgt };
        this.lookVel = { x: 0, y: 0, z: 0 };
      }
    }

    const w = this.view ? clamp(this.viewWeight, 0, 1) : 0;
    const aim = { ...this.look };
    if (w > 0 && this.view) {
      pos.x = lerp(pos.x, this.view.pos.x, w);
      pos.y = lerp(pos.y, this.view.pos.y, w);
      pos.z = lerp(pos.z, this.view.pos.z, w);
      aim.x = lerp(aim.x, this.view.target.x, w);
      aim.y = lerp(aim.y, this.view.target.y, w);
      aim.z = lerp(aim.z, this.view.target.z, w);
    }

    this.pullFocus(pos, aim, dt);
    const roll = rollDeg * (1 - w) + (this.view?.roll ?? 0) * w;
    let [cx, cy, k] = this.pathPrincipal(this.effectiveFov(fov));
    if (w > 0 && this.view) {
      const r = this.view.rect;
      const kv = r.h / (2 * Math.tan((this.view.vfov * Math.PI) / 360));
      cx = lerp(cx, r.x + r.w / 2, w);
      cy = lerp(cy, r.y + r.h / 2, w);
      k = Math.exp(lerp(Math.log(k), Math.log(kv), w));
    }

    return {
      pos,
      target: aim,
      rollRad: Math.abs(roll) > 1e-3 ? degToRad(roll) : 0,
      principalX: cx,
      principalY: cy,
      scaleK: k,
      focusDistance: this.focus,
    };
  }
}
