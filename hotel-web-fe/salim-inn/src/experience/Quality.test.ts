import { afterEach, describe, expect, it, vi } from 'vitest';
import { detectTier } from './Quality';

afterEach(() => {
  vi.restoreAllMocks();
  delete (navigator as unknown as { gpu?: unknown }).gpu;
  window.history.replaceState(null, '', '/');
});

describe('zero-network hardware detectTier', () => {
  it('honors ?quality= URL override immediately', async () => {
    window.history.replaceState(null, '', '/salim-inn/?quality=medium');
    const res = await detectTier();
    expect(res.tier.name).toBe('medium');
    expect(res.reason).toBe('url');
    expect(res.blocked).toBe(false);
  });

  it('selects high tier natively for hardware WebGPU adapters', async () => {
    Object.defineProperty(navigator, 'gpu', {
      configurable: true,
      value: {
        requestAdapter: async () => ({
          isFallbackAdapter: false,
          info: { vendor: 'apple', architecture: 'metal-3', description: '' },
        }),
      },
    });
    const res = await detectTier();
    expect(res.tier.name).toBe('high');
    expect(res.gpu).toBe('apple metal-3');
    expect(res.blocked).toBe(false);
  });

  it('blocks software fallback WebGPU adapters', async () => {
    Object.defineProperty(navigator, 'gpu', {
      configurable: true,
      value: {
        requestAdapter: async () => ({
          isFallbackAdapter: true,
          info: { vendor: 'google', description: 'SwiftShader Device' },
        }),
      },
    });
    const res = await detectTier();
    expect(res.blocked).toBe(true);
    expect(res.reason).toBe('software webgpu');
  });

  it('reports blocked when neither WebGPU nor WebGL2 is available', async () => {
    const res = await detectTier();
    expect(res.blocked).toBe(true);
    expect(res.reason).toBe('no gpu api');
  });
});

describe('FpsGovernor', () => {
  const make = async () => {
    const { FpsGovernor } = await import('./Quality');
    const { TIERS } = await import('../config/quality');
    const g = new FpsGovernor(TIERS.high);
    const slow = vi.fn(() => true);
    const fast = vi.fn(() => true);
    g.onSlow = slow;
    g.onFast = fast;
    return { g, slow, fast };
  };
  const run = (g: { frame: (dt: number) => void }, fps: number, seconds: number, jitter = 0) => {
    for (let t = 0, i = 0; t < seconds; i++) { const dt = 1 / fps + (i % 2 ? jitter : -jitter); g.frame(dt); t += dt; }
  };

  it('ignores a short hitch, steps down on a sustained drop', async () => {
    const { g, slow } = await make();
    run(g, 60, 6);
    run(g, 20, 1);
    run(g, 60, 6);
    expect(slow).not.toHaveBeenCalled();
    run(g, 35, 10, 0.006);
    expect(slow).toHaveBeenCalledWith(false);
  });

  it('flags a dire drop', async () => {
    const { g, slow } = await make();
    run(g, 18, 12, 0.01);
    expect(slow).toHaveBeenCalledWith(true);
  });

  it('leaves a steady 30 fps cap (Low Power Mode) alone', async () => {
    const { g, slow } = await make();
    run(g, 30, 30);
    expect(slow).not.toHaveBeenCalled();
  });

  it('recovers upward when steady and fast', async () => {
    const { g, fast } = await make();
    run(g, 60, 20);
    expect(fast).toHaveBeenCalled();
  });

  it('stops raising once a raise drops straight back', async () => {
    const { g, fast, slow } = await make();
    run(g, 60, 14);
    const raises = fast.mock.calls.length;
    run(g, 35, 10, 0.006);
    expect(slow).toHaveBeenCalled();
    run(g, 60, 40);
    expect(fast.mock.calls.length).toBe(raises);
  });
});

describe('planCalibrationStep', () => {
  it('keeps current tier and dpr when within budget', async () => {
    const { planCalibrationStep } = await import('./Quality');
    const { TIERS } = await import('../config/quality');
    expect(planCalibrationStep({ tier: TIERS.high, dpr: 2, floor: 1.5, budget: 11, estMs: 10.5 })).toEqual({ action: 'keep' });
  });

  it('lowers dpr toward budget down to floor on mild overrun', async () => {
    const { planCalibrationStep } = await import('./Quality');
    const { TIERS } = await import('../config/quality');
    expect(planCalibrationStep({ tier: TIERS.high, dpr: 2, floor: 1.5, budget: 11, estMs: 14 })).toEqual({ action: 'dpr', nextDpr: 1.75 });
    expect(planCalibrationStep({ tier: TIERS.high, dpr: 2, floor: 1.5, budget: 11, estMs: 26 })).toEqual({ action: 'dpr', nextDpr: 1.5 });
  });

  it('drops tier when even the dpr floor would exceed ceiling, trims medium to 1.25 before low, and allows low down to 1.0', async () => {
    const { planCalibrationStep } = await import('./Quality');
    const { TIERS } = await import('../config/quality');
    expect(planCalibrationStep({ tier: TIERS.high, dpr: 2, floor: 1.5, budget: 11, estMs: 32 })).toEqual({ action: 'tier', nextTier: TIERS.medium });
    expect(planCalibrationStep({ tier: TIERS.medium, dpr: 1.5, floor: 1.5, budget: 11, estMs: 18 })).toEqual({ action: 'dpr', nextDpr: 1.25 });
    expect(planCalibrationStep({ tier: TIERS.medium, dpr: 1.5, floor: 1.5, budget: 11, estMs: 26 })).toEqual({ action: 'tier', nextTier: TIERS.low });
    expect(planCalibrationStep({ tier: TIERS.low, dpr: 1.5, floor: 1.5, budget: 11, estMs: 25 })).toEqual({ action: 'dpr', nextDpr: 1 });
  });
});
