import { applyPointerField, drawLensFlareGlint, edgeBiasedX } from './shared';
import type { EffectRenderer } from './types';

const drawKetupatDiamond = (
  ctx: CanvasRenderingContext2D,
  size: number,
  strokeColor: string,
  accentColor: string,
  alpha: number,
) => {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.strokeStyle = strokeColor;
  ctx.lineWidth = 1.1;
  ctx.beginPath();
  ctx.moveTo(0, -size);
  ctx.lineTo(size * 0.72, 0);
  ctx.lineTo(0, size);
  ctx.lineTo(-size * 0.72, 0);
  ctx.closePath();
  ctx.stroke();

  ctx.strokeStyle = accentColor;
  ctx.lineWidth = 0.75;
  ctx.beginPath();
  ctx.moveTo(-size * 0.36, -size * 0.5);
  ctx.lineTo(size * 0.36, size * 0.5);
  ctx.moveTo(size * 0.36, -size * 0.5);
  ctx.lineTo(-size * 0.36, size * 0.5);
  ctx.stroke();
  ctx.restore();
};

const drawCrescentMoon = (
  ctx: CanvasRenderingContext2D,
  size: number,
  color: string,
  alpha: number,
) => {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.arc(0, 0, size, 0.45, Math.PI * 1.85, false);
  ctx.arc(size * 0.42, -size * 0.16, size * 0.78, Math.PI * 1.78, 0.35, true);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
};

const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(58, Math.max(28, Math.round((w * h) / 34000))),
  burstPalette: (isLight) =>
    isLight
      ? ['#146b48', '#b58927', '#1e9a67', '#d4a63f']
      : ['#fff4cf', '#6ed9aa', '#f4d378', '#b7f5d8'],
  spawn: (w, h, randomY) => {
    const roll = Math.random();
    const variant = roll > 0.84 ? 3 : roll > 0.7 ? 2 : roll > 0.5 ? 1 : 0;
    return {
      x: edgeBiasedX(w, 0.72),
      y: randomY ? Math.random() * h : h + 14,
      vx: (Math.random() - 0.5) * 8,
      vy: -(12 + Math.random() * 17),
      size: variant === 2 ? 4.8 + Math.random() * 2.2 : 2.8 + Math.random() * 4.2,
      alpha: 0.32 + Math.random() * 0.36,
      phase: Math.random() * Math.PI * 2,
      rotation: Math.random() * Math.PI,
      spin: (Math.random() - 0.5) * 0.45,
      variant,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer) => {
    p.x += (p.vx + Math.sin(time * 0.65 + p.phase) * 6) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 140, 145);
    p.rotation += p.spin * dt;
    if (p.y < -18) {
      p.y = h + 14;
      p.x = edgeBiasedX(w, 0.72);
    }
    const shimmer = 0.65 + 0.35 * Math.sin(time * 2.4 + p.phase);
    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 1) {
      ctx.rotate(p.rotation * 0.25);
      drawKetupatDiamond(
        ctx,
        p.size * 1.45,
        isLight ? 'rgba(20, 107, 72, 0.62)' : 'rgba(222, 192, 120, 0.75)',
        isLight ? 'rgba(145, 108, 28, 0.5)' : 'rgba(88, 199, 150, 0.6)',
        p.alpha * shimmer,
      );
    } else if (p.variant === 2) {
      ctx.rotate(Math.sin(time * 0.5 + p.phase) * 0.16);
      drawCrescentMoon(
        ctx,
        p.size * 1.05,
        isLight ? 'rgba(138, 102, 26, 0.6)' : 'rgba(241, 210, 138, 0.78)',
        p.alpha * shimmer,
      );
    } else if (p.variant === 3) {
      drawLensFlareGlint(
        ctx,
        p.size * 1.25,
        isLight ? '#9c721f' : '#f7dc8f',
        p.alpha * shimmer,
      );
    } else {
      ctx.globalAlpha = p.alpha * shimmer;
      const grad = ctx.createRadialGradient(0, 0, 0, 0, 0, p.size * 2.5);
      grad.addColorStop(0, isLight ? 'rgba(20, 107, 72, 0.55)' : 'rgba(255, 240, 186, 0.92)');
      grad.addColorStop(0.5, isLight ? 'rgba(123, 93, 30, 0.22)' : 'rgba(88, 199, 150, 0.34)');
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
