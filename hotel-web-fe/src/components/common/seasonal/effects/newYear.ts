import { applyPointerField, drawLensFlareGlint, edgeBiasedX } from './shared';
import type { EffectRenderer } from './types';

const drawChampagneDiamond = (
  ctx: CanvasRenderingContext2D,
  size: number,
  phase: number,
  color: string,
  alpha: number,
) => {
  const flutter = Math.max(0.24, Math.abs(Math.cos(phase)));
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.scale(flutter, 1);
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.moveTo(0, -size * 1.15);
  ctx.lineTo(size * 0.72, 0);
  ctx.lineTo(0, size * 1.15);
  ctx.lineTo(-size * 0.72, 0);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
};

const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(68, Math.max(32, Math.round((w * h) / 29000))),
  burstPalette: (isLight) =>
    isLight
      ? ['#7f5b12', '#2f4c7a', '#c9932c', '#9b2c4e']
      : ['#fff6d6', '#e2be68', '#9bb2e0', '#ffffff'],
  spawn: (w, h, randomY) => {
    const roll = Math.random();
    const variant = roll > 0.7 ? 2 : roll > 0.42 ? 1 : 0;
    const falling = variant === 2;
    return {
      x: edgeBiasedX(w, 0.65),
      y: randomY ? Math.random() * h : falling ? -14 : h + 14,
      vx: (Math.random() - 0.5) * 14,
      vy: falling ? 24 + Math.random() * 20 : -(18 + Math.random() * 24),
      size: variant === 2 ? 3.8 + Math.random() * 2.4 : 2.6 + Math.random() * 3.0,
      alpha: 0.36 + Math.random() * 0.38,
      phase: Math.random() * Math.PI * 2,
      rotation: Math.random() * Math.PI * 2,
      spin: (Math.random() - 0.5) * 1.5,
      variant,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer) => {
    p.x += (p.vx + Math.sin(time * 0.95 + p.phase) * 9) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 150, 175);
    p.rotation += p.spin * dt;
    if (p.variant === 2 && p.y > h + 18) {
      p.y = -14;
      p.x = edgeBiasedX(w, 0.65);
    } else if (p.variant !== 2 && p.y < -18) {
      p.y = h + 14;
      p.x = edgeBiasedX(w, 0.65);
    }

    const shimmer = 0.6 + 0.4 * Math.sin(time * 3.2 + p.phase);
    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 2) {
      ctx.rotate(p.rotation);
      drawChampagneDiamond(
        ctx,
        p.size,
        time * 3.4 + p.phase,
        isLight ? 'rgba(127, 91, 18, 0.72)' : 'rgba(232, 201, 126, 0.9)',
        p.alpha,
      );
    } else if (p.variant === 1) {
      drawLensFlareGlint(
        ctx,
        p.size * 1.3,
        isLight ? 'rgba(47, 76, 122, 0.62)' : '#e8c97e',
        p.alpha * shimmer,
      );
    } else {
      ctx.globalAlpha = p.alpha * shimmer;
      const grad = ctx.createRadialGradient(0, 0, 0, 0, 0, p.size * 2.2);
      grad.addColorStop(0, isLight ? 'rgba(127, 91, 18, 0.6)' : 'rgba(255, 246, 214, 0.95)');
      grad.addColorStop(0.5, isLight ? 'rgba(47, 76, 122, 0.22)' : 'rgba(155, 178, 224, 0.35)');
      grad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(0, 0, p.size * 2.2, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  },
};

export default renderer;
