import { applyPointerField, drawLensFlareGlint, edgeBiasedX } from './shared';
import type { EffectRenderer } from './types';

const drawTeardropEmber = (
  ctx: CanvasRenderingContext2D,
  size: number,
  outerColor: string,
  innerColor: string,
  alpha: number,
) => {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.fillStyle = outerColor;
  ctx.beginPath();
  ctx.moveTo(0, -size * 1.45);
  ctx.quadraticCurveTo(size * 0.88, size * 0.12, 0, size);
  ctx.quadraticCurveTo(-size * 0.88, size * 0.12, 0, -size * 1.45);
  ctx.fill();

  ctx.fillStyle = innerColor;
  ctx.beginPath();
  ctx.moveTo(0, -size * 0.68);
  ctx.quadraticCurveTo(size * 0.4, size * 0.18, 0, size * 0.6);
  ctx.quadraticCurveTo(-size * 0.4, size * 0.18, 0, -size * 0.68);
  ctx.fill();
  ctx.restore();
};

const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(62, Math.max(30, Math.round((w * h) / 33000))),
  burstPalette: (isLight) =>
    isLight
      ? ['#914f08', '#6d2e8f', '#d97706', '#be185d']
      : ['#fff2b8', '#ffba42', '#d796ff', '#ff7b3b'],
  spawn: (w, h, randomY) => {
    const roll = Math.random();
    const variant = roll > 0.72 ? 2 : roll > 0.46 ? 1 : 0;
    return {
      x: edgeBiasedX(w, 0.7),
      y: randomY ? Math.random() * h : h + 14,
      vx: (Math.random() - 0.5) * 9,
      vy: -(14 + Math.random() * 19),
      size: variant === 2 ? 3.2 + Math.random() * 2.4 : 2.5 + Math.random() * 3.4,
      alpha: 0.34 + Math.random() * 0.36,
      phase: Math.random() * Math.PI * 2,
      rotation: Math.random() * Math.PI,
      spin: (Math.random() - 0.5) * 0.6,
      variant,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer) => {
    p.x += (p.vx + Math.sin(time * 0.8 + p.phase) * 7) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 140, 150);
    p.rotation += p.spin * dt;
    if (p.y < -18) {
      p.y = h + 14;
      p.x = edgeBiasedX(w, 0.7);
    }
    const twinkle = 0.55 + 0.45 * Math.sin(time * 2.6 + p.phase);
    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 1) {
      ctx.rotate(p.rotation);
      drawLensFlareGlint(
        ctx,
        p.size * 1.25,
        isLight ? 'rgba(109, 46, 143, 0.62)' : '#e6b8ff',
        p.alpha * twinkle,
      );
    } else if (p.variant === 2) {
      drawTeardropEmber(
        ctx,
        p.size,
        isLight ? 'rgba(217, 119, 6, 0.72)' : 'rgba(255, 166, 48, 0.9)',
        isLight ? 'rgba(245, 190, 65, 0.84)' : 'rgba(255, 244, 188, 0.96)',
        p.alpha * twinkle,
      );
    } else {
      ctx.globalAlpha = p.alpha * twinkle;
      const grad = ctx.createRadialGradient(0, 0, 0, 0, 0, p.size * 2.5);
      grad.addColorStop(0, isLight ? 'rgba(145, 79, 8, 0.6)' : 'rgba(255, 224, 148, 0.95)');
      grad.addColorStop(0.5, isLight ? 'rgba(109, 46, 143, 0.24)' : 'rgba(210, 142, 245, 0.34)');
      grad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(0, 0, p.size * 2.5, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  },
};

export default renderer;
