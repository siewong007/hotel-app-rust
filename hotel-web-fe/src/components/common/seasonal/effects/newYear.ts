import { applyPointerField, drawCachedOrb, drawStarlightGlint, edgeBiasedX } from './shared';
import type { EffectRenderer } from './types';

function quantizeRadius(size: number): number {
  return Math.max(1.5, Math.round(size * 2) / 2);
}

/**
 * Minimalist New Year champagne effervescence: rising luminous gold-pearl
 * micro-bubbles + crisp 4-point starlight glints.
 */
const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(54, Math.max(22, Math.round((w * h) / 34000))),
  spawn: (w, h, randomY) => {
    const roll = Math.random();
    const variant = roll > 0.78 ? 1 : 0;
    return {
      x: edgeBiasedX(w, 0.7),
      y: randomY ? Math.random() * h : h + 14,
      vx: (Math.random() - 0.5) * 8,
      vy: -(16 + Math.random() * 20),
      size: variant === 1 ? 2.6 + Math.random() * 1.4 : 2.2 + Math.random() * 2.4,
      alpha: 0.34 + Math.random() * 0.34,
      phase: Math.random() * Math.PI * 2,
      rotation: 0,
      spin: 0,
      variant,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer, dpr) => {
    p.x += (p.vx + Math.sin(time * 0.85 + p.phase) * 7) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 120, 55);
    if (p.y < -18) {
      p.y = h + 14;
      p.x = edgeBiasedX(w, 0.7);
    }

    const shimmer = 0.62 + 0.38 * Math.sin(time * 2.8 + p.phase);
    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 1) {
      drawStarlightGlint(
        ctx,
        p.size * 1.15,
        isLight ? 'rgba(127, 91, 18, 0.68)' : '#e8c97e',
        p.alpha * shimmer,
        4,
      );
    } else {
      const r = quantizeRadius(p.size);
      const scaleBucket = Math.min(3, Math.max(1, Math.round(dpr)));
      const key = `nye-bubble-${isLight ? 'l' : 'd'}-r${r}-s${scaleBucket}`;
      drawCachedOrb(ctx, key, r * 1.6, p.alpha * shimmer, dpr, (target, drawR) => {
        const bodyR = drawR * 0.65;
        const grad = target.createRadialGradient(-bodyR * 0.28, -bodyR * 0.28, bodyR * 0.08, 0, 0, drawR);
        grad.addColorStop(0, isLight ? 'rgba(166, 122, 30, 0.68)' : 'rgba(255, 248, 224, 0.92)');
        grad.addColorStop(0.5, isLight ? 'rgba(127, 91, 18, 0.24)' : 'rgba(226, 190, 104, 0.38)');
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
