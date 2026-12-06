import { applyPointerField, drawCachedOrb, edgeBiasedX } from './shared';
import type { EffectRenderer } from './types';

function quantizeRadius(size: number): number {
  return Math.max(1.5, Math.round(size * 2) / 2);
}

const drawMinimalistPetal = (
  ctx: CanvasRenderingContext2D,
  size: number,
  petalColor: string,
  alpha: number,
) => {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.fillStyle = petalColor;
  ctx.beginPath();
  ctx.ellipse(0, 0, size * 0.52, size * 0.9, 0, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
};

/**
 * Minimalist Chinese New Year atmosphere: drifting blush plum petals and
 * warm rising gold-leaf motes (no destructive composite modes).
 */
const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(50, Math.max(22, Math.round((w * h) / 35000))),
  spawn: (w, h, randomY) => {
    const variant = Math.random() > 0.58 ? 1 : 0;
    return {
      x: edgeBiasedX(w, 0.72),
      y: randomY ? Math.random() * h : variant === 1 ? h + 14 : -14,
      vx: (Math.random() - 0.5) * 12,
      vy: variant === 1 ? -(14 + Math.random() * 14) : 16 + Math.random() * 14,
      size: variant === 1 ? 2.4 + Math.random() * 2.2 : 3.2 + Math.random() * 2.0,
      alpha: 0.32 + Math.random() * 0.34,
      phase: Math.random() * Math.PI * 2,
      rotation: Math.random() * Math.PI * 2,
      spin: (Math.random() - 0.5) * 0.9,
      variant,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer, dpr) => {
    const breeze = Math.sin(time * 0.45) * 10;
    p.x += (p.vx + breeze * 0.45 + Math.sin(time * 0.8 + p.phase) * 8) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 120, 52);
    p.rotation += p.spin * dt;
    if (p.variant === 1 && p.y < -18) {
      p.y = h + 14;
      p.x = edgeBiasedX(w, 0.72);
    } else if (p.variant === 0 && p.y > h + 18) {
      p.y = -14;
      p.x = edgeBiasedX(w, 0.72);
    }

    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 1) {
      const shimmer = 0.62 + 0.38 * Math.sin(time * 2.2 + p.phase);
      const r = quantizeRadius(p.size);
      const scaleBucket = Math.min(3, Math.max(1, Math.round(dpr)));
      const key = `cny-mote-${isLight ? 'l' : 'd'}-r${r}-s${scaleBucket}`;
      drawCachedOrb(ctx, key, r * 2.1, p.alpha * shimmer, dpr, (target, drawR) => {
        const grad = target.createRadialGradient(0, 0, 0, 0, 0, drawR);
        grad.addColorStop(0, isLight ? 'rgba(184, 34, 42, 0.65)' : 'rgba(255, 232, 166, 0.95)');
        grad.addColorStop(0.5, isLight ? 'rgba(202, 126, 20, 0.24)' : 'rgba(235, 92, 92, 0.34)');
        grad.addColorStop(1, 'rgba(0, 0, 0, 0)');
        target.fillStyle = grad;
        target.beginPath();
        target.arc(0, 0, drawR, 0, Math.PI * 2);
        target.fill();
      });
    } else {
      ctx.rotate(p.rotation);
      drawMinimalistPetal(
        ctx,
        p.size,
        isLight ? 'rgba(182, 42, 52, 0.48)' : 'rgba(242, 124, 134, 0.66)',
        p.alpha,
      );
    }
    ctx.restore();
  },
};

export default renderer;
