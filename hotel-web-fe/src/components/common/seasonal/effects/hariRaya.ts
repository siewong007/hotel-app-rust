import { applyPointerField, drawCachedOrb, drawStarlightGlint, edgeBiasedX } from './shared';
import type { EffectRenderer } from './types';

function quantizeRadius(size: number): number {
  return Math.max(1.5, Math.round(size * 2) / 2);
}

/**
 * Minimalist Hari Raya Aidilfitri atmosphere: rising warm pelita light motes
 * with emerald-gold luminescence and sparse 8-point starlight pinpricks.
 */
const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(48, Math.max(20, Math.round((w * h) / 36000))),
  spawn: (w, h, randomY) => {
    const variant = Math.random() > 0.78 ? 1 : 0;
    return {
      x: edgeBiasedX(w, 0.72),
      y: randomY ? Math.random() * h : h + 14,
      vx: (Math.random() - 0.5) * 7,
      vy: -(11 + Math.random() * 14),
      size: variant === 1 ? 2.5 + Math.random() * 1.4 : 2.4 + Math.random() * 2.6,
      alpha: 0.32 + Math.random() * 0.34,
      phase: Math.random() * Math.PI * 2,
      rotation: 0,
      spin: 0,
      variant,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer, dpr) => {
    p.x += (p.vx + Math.sin(time * 0.62 + p.phase) * 5.5) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 120, 50);
    if (p.y < -18) {
      p.y = h + 14;
      p.x = edgeBiasedX(w, 0.72);
    }

    const shimmer = 0.65 + 0.35 * Math.sin(time * 2.2 + p.phase);
    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 1) {
      drawStarlightGlint(
        ctx,
        p.size * 1.15,
        isLight ? 'rgba(20, 107, 72, 0.64)' : '#f4d378',
        p.alpha * shimmer,
        8,
      );
    } else {
      const r = quantizeRadius(p.size);
      const scaleBucket = Math.min(3, Math.max(1, Math.round(dpr)));
      const key = `raya-mote-${isLight ? 'l' : 'd'}-r${r}-s${scaleBucket}`;
      drawCachedOrb(ctx, key, r * 2.1, p.alpha * shimmer, dpr, (target, drawR) => {
        const grad = target.createRadialGradient(0, 0, 0, 0, 0, drawR);
        grad.addColorStop(0, isLight ? 'rgba(20, 107, 72, 0.58)' : 'rgba(255, 242, 198, 0.92)');
        grad.addColorStop(0.45, isLight ? 'rgba(123, 93, 30, 0.22)' : 'rgba(88, 199, 150, 0.34)');
        grad.addColorStop(1, 'rgba(0, 0, 0, 0)');
        target.fillStyle = grad;
        target.beginPath();
        target.arc(0, 0, drawR, 0, Math.PI * 2);
        target.fill();
      });
    }
    ctx.restore();
  },
};

export default renderer;
