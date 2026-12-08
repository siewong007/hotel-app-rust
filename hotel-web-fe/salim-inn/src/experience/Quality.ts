// Zero-network hardware tier selection (WebGPU adapter info -> WebGL2 renderer
// info) paired with live startup calibration and the runtime FPS governor.
import { GOVERNOR, TIERS, type Tier, type TierName } from '../config/quality';

const ORDER: TierName[] = ['high', 'medium', 'low'];
const SW_RE = /swiftshader|llvmpipe|softpipe|basic render|software adapter/i;
const FAST_GPU_RE = /apple|m[1-9]\b|rtx|radeon\s*rx|radeon\s*pro|\barc\b|adreno \(tm\) [78]|immortalis|mali-g7[1-9]|gtx\s*1[06]|rx\s*[567]/i;

interface NativeGpuAdapter {
  isFallbackAdapter?: boolean;
  info?: { vendor?: string; architecture?: string; description?: string; device?: string };
}

/** `blocked`: adapter is software-only or neither WebGPU nor WebGL2 exists —
 *  the page shows its still version instead (ui/Fallback.ts). */
export async function detectTier(): Promise<{ tier: Tier; gpu: string; reason: string; blocked: boolean }> {
  const forced = new URLSearchParams(location.search).get('quality') as TierName | null;
  if (forced && forced in TIERS) return { tier: TIERS[forced], gpu: 'forced', reason: 'url', blocked: false };

  try {
    const gpuApi = (navigator as unknown as { gpu?: { requestAdapter: (opts?: { powerPreference?: string }) => Promise<NativeGpuAdapter | null> } }).gpu;
    if (gpuApi) {
      const adapter = await gpuApi.requestAdapter({ powerPreference: 'high-performance' });
      if (adapter) {
        const info = adapter.info;
        const label = [info?.vendor, info?.architecture, info?.description || info?.device]
          .filter(Boolean)
          .join(' ')
          .trim() || 'webgpu';
        if (adapter.isFallbackAdapter || SW_RE.test(label)) {
          return { tier: TIERS.low, gpu: label, reason: 'software webgpu', blocked: true };
        }
        return { tier: TIERS.high, gpu: label, reason: 'webgpu native', blocked: false };
      }
    }
  } catch {
    // Fall through to WebGL2 adapter probe cleanly
  }

  let gl: WebGL2RenderingContext | null = null;
  try {
    const c = document.createElement('canvas');
    gl = c.getContext('webgl2');
    if (gl) {
      const dbg = gl.getExtension('WEBGL_debug_renderer_info');
      const raw = dbg ? String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) ?? '') : 'webgl2';
      const gpu = raw || 'webgl2';
      if (SW_RE.test(gpu)) {
        return { tier: TIERS.low, gpu, reason: 'software webgl2', blocked: true };
      }
      const mem = (navigator as unknown as { deviceMemory?: number }).deviceMemory;
      const cores = navigator.hardwareConcurrency;
      if ((typeof mem === 'number' && mem <= 2) || (typeof cores === 'number' && cores <= 2)) {
        return { tier: TIERS.low, gpu, reason: 'low-core webgl2', blocked: false };
      }
      if (FAST_GPU_RE.test(gpu)) {
        return { tier: TIERS.high, gpu, reason: 'webgl2 fast gpu', blocked: false };
      }
      return { tier: TIERS.medium, gpu, reason: 'webgl2 native', blocked: false };
    }
  } catch {
    // Ignore context errors
  } finally {
    gl?.getExtension('WEBGL_lose_context')?.loseContext();
  }

  return { tier: TIERS.low, gpu: 'none', reason: 'no gpu api', blocked: true };
}

/** The next tier up, or null at the top. */
export function higherTier(t: Tier): Tier | null {
  const i = ORDER.indexOf(t.name);
  return i > 0 ? TIERS[ORDER[i - 1]] : null;
}

/** The next tier down, or null at the bottom. */
export function lowerTier(t: Tier): Tier | null {
  const i = ORDER.indexOf(t.name);
  return i < ORDER.length - 1 ? TIERS[ORDER[i + 1]] : null;
}

export interface CalibrationStepInput {
  tier: Tier;
  dpr: number;
  floor: number;
  budget: number;
  estMs: number;
}

export type CalibrationStepResult =
  | { action: 'keep' }
  | { action: 'dpr'; nextDpr: number }
  | { action: 'tier'; nextTier: Tier };

/** Choose the start-up calibration adjustment when a tier exceeds its frame budget. */
export function planCalibrationStep({ tier, dpr, floor, budget, estMs }: CalibrationStepInput): CalibrationStepResult {
  if (estMs <= budget) return { action: 'keep' };
  const fit = dpr * Math.sqrt(budget / estMs);
  const down = lowerTier(tier);
  const tierFloor = tier.name === 'medium' ? Math.min(floor, 1.25) : floor;
  const ceiling = tier.name === 'high' ? budget * 1.4 : budget * 1.5;
  const atFloor = estMs * (tierFloor / dpr) ** 2;
  if (fit >= tierFloor || !down || atFloor <= ceiling) {
    const snapped = Math.floor(fit * 8) / 8;
    const nextDpr = !down && fit < tierFloor ? Math.max(1, snapped) : Math.max(tierFloor, snapped);
    return { action: 'dpr', nextDpr };
  }
  return { action: 'tier', nextTier: down };
}

export class FpsGovernor {
  private samples: number[] = [];
  private sum = 0;
  private elapsed = 0;
  private sinceChange = 0;
  private fastFor = 0;
  private lastRaise = -Infinity;
  private raiseLocked = false;
  private held = false;
  onSlow: ((dire: boolean) => boolean) | null = null;
  onFast: (() => boolean) | null = null;

  tier: Tier;

  constructor(tier: Tier) {
    this.tier = tier;
  }

  hold(on: boolean): void {
    this.held = on;
    if (on) return;
    this.reset();
  }

  private reset(): void {
    this.samples = [];
    this.sum = 0;
    this.sinceChange = 0;
    this.fastFor = 0;
  }

  private capped(fps: number): boolean {
    if (fps < 27 || fps > 33) return false;
    const mean = this.sum / this.samples.length;
    let v = 0;
    for (const x of this.samples) v += (x - mean) ** 2;
    return Math.sqrt(v / this.samples.length) < 0.004;
  }

  frame(dt: number): void {
    this.elapsed += dt;
    this.sinceChange += dt;
    if (this.held || document.hidden || dt > 0.5) return;
    this.samples.push(dt);
    this.sum += dt;
    while (this.sum > GOVERNOR.windowSeconds && this.samples.length > 1) this.sum -= this.samples.shift()!;
    if (this.sinceChange < GOVERNOR.graceSeconds || this.sum < GOVERNOR.windowSeconds * 0.95) return;
    const fps = this.samples.length / this.sum;
    if (fps < GOVERNOR.dropBelowFps && !this.capped(fps)) {
      if (this.elapsed - this.lastRaise < GOVERNOR.raiseSeconds + GOVERNOR.windowSeconds + GOVERNOR.graceSeconds) this.raiseLocked = true;
      this.onSlow?.(fps < GOVERNOR.direFps);
      this.reset();
      return;
    }
    if (fps > GOVERNOR.raiseAboveFps && !this.raiseLocked) {
      this.fastFor += dt;
      if (this.fastFor >= GOVERNOR.raiseSeconds) {
        if (this.onFast?.()) this.lastRaise = this.elapsed;
        this.reset();
      }
    } else this.fastFor = 0;
  }

  get fps(): number {
    return this.sum > 0 ? this.samples.length / this.sum : 0;
  }
}
