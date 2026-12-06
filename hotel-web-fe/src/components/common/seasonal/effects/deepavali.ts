import { applyPointerField, drawCachedOrb, drawStarlightGlint, edgeBiasedX } from './shared';
import type { EffectRenderer } from './types';

function quantizeRadius(size: number): number {
  return Math.max(1.5, Math.round(size * 2) / 2);
}

/**
 * Minimalist Deepavali festival of lights: rising warm saffron-gold diya
 * embers and subtle royal-amethyst starlight sparks.
 */
const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(50, Math.max(22, Math.round((w * h) / 35000))),
  spawn: (w, h, randomY) => {
    const variant = Math.random() > 0.74 ? 1 : 0;
    return {
      x: edgeBiasedX(w, 0.72),
      y: randomY ? Math.random() * h : h + 14,
      vx: (Math.random() - 0.5) * 8,
      vy: -(13 + Math.random() * 16),
      size: variant === 1 ? 2.5 + Math.random() * 1.4 : 2.4 + Math.random() * 2.5,
      alpha: 0.34 + Math.random() * 0.34,
      phase: Math.random() * Math.PI * 2,
      rotation: 0,
      spin: 0,
      variant,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer, dpr) => {
    p.x += (p.vx + Math.sin(time * 0.78 + p.phase) * 6) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 120, 52);
    if (p.y < -18) {
      p.y = h + 14;
      p.x = edgeBiasedX(w, 0.72);
    }

    const twinkle = 0.58 + 0.42 * Math.sin(time * 2.6 + p.phase);
    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 1) {
      drawStarlightGlint(
        ctx,
        p.size * 1.15,
        isLight ? 'rgba(109, 46, 143, 0.62)' : '#e6b8ff',
        p.alpha * twinkle,
        4,
      );
    } else {
      const r = quantizeRadius(p.size);
      const scaleBucket = Math.min(3, Math.max(1, Math.round(dpr)));
      const key = `deep-ember-${isLight ? 'l' : 'd'}-r${r}-s${scaleBucket}`;
      drawCachedOrb(ctx, key, r * 2.1, p.alpha * twinkle, dpr, (target, drawR) => {
        const grad = target.createRadialGradient(0, drawR * 0.12, 0, 0, 0, drawR);
        grad.addColorStop(0, isLight ? 'rgba(217, 119, 6, 0.7)' : 'rgba(255, 240, 178, 0.96)');
        grad.addColorStop(0.45, isLight ? 'rgba(145, 79, 8, 0.28)' : 'rgba(255, 174, 56, 0.44)');
        grad.addColorStop(0.75, isLight ? 'rgba(109, 46, 143, 0.12)' : 'rgba(196, 140, 232, 0.18)');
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
