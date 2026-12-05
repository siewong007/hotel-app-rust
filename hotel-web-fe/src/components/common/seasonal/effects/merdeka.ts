import { applyPointerField, drawLensFlareGlint, edgeBiasedX } from './shared';
import type { EffectRenderer } from './types';

const MERDEKA_RIBBON_LIGHT = ['#143b87', '#a61f31', '#c78c10', '#4f648d'];
const MERDEKA_RIBBON_DARK = ['#f0c24b', '#80aeff', '#ef5a68', '#ffffff'];

const drawFourteenPointStar = (
  ctx: CanvasRenderingContext2D,
  size: number,
  color: string,
  alpha: number,
) => {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.fillStyle = color;
  ctx.beginPath();
  const points = 14;
  for (let i = 0; i < points * 2; i++) {
    const r = i % 2 === 0 ? size * 1.15 : size * 0.45;
    const angle = (Math.PI * i) / points;
    const x = Math.cos(angle) * r;
    const y = Math.sin(angle) * r;
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.closePath();
  ctx.fill();
  ctx.restore();
};

const drawSilkRibbonConfetti = (
  ctx: CanvasRenderingContext2D,
  size: number,
  phase: number,
  color: string,
  alpha: number,
) => {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.fillStyle = color;
  ctx.scale(Math.max(0.28, Math.abs(Math.cos(phase))), 1);
  ctx.fillRect(-size * 0.8, -size * 0.32, size * 1.6, size * 0.64);
  ctx.restore();
};

const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(60, Math.max(28, Math.round((w * h) / 33000))),
  burstPalette: (isLight) =>
    isLight
      ? ['#143b87', '#a61f31', '#c78c10', '#3366cc']
      : ['#f0c24b', '#80aeff', '#ff6473', '#ffffff'],
  spawn: (w, h, randomY) => {
    const roll = Math.random();
    const variant = roll > 0.68 ? 2 : roll > 0.38 ? 1 : 0;
    return {
      x: edgeBiasedX(w, 0.72),
      y: randomY ? Math.random() * h : variant === 2 ? -14 : h + 14,
      vx: (Math.random() - 0.5) * 14,
      vy: variant === 2 ? 20 + Math.random() * 18 : -(14 + Math.random() * 16),
      size: variant === 1 ? 4.2 + Math.random() * 2.2 : 3.2 + Math.random() * 2.6,
      alpha: 0.34 + Math.random() * 0.36,
      phase: Math.random() * Math.PI * 2,
      rotation: Math.random() * Math.PI * 2,
      spin: (Math.random() - 0.5) * 1.1,
      variant,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer) => {
    p.x += (p.vx + Math.sin(time * 0.75 + p.phase) * 10) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 145, 160);
    p.rotation += p.spin * dt;
    if (p.variant === 2 && p.y > h + 18) {
      p.y = -14;
      p.x = edgeBiasedX(w, 0.72);
    } else if (p.variant !== 2 && p.y < -18) {
      p.y = h + 14;
      p.x = edgeBiasedX(w, 0.72);
    }

    const shimmer = 0.62 + 0.38 * Math.sin(time * 2.4 + p.phase);
    const palette = isLight ? MERDEKA_RIBBON_LIGHT : MERDEKA_RIBBON_DARK;
    const color = palette[Math.floor(p.phase * 10) % palette.length];
    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 1) {
      ctx.rotate(p.rotation * 0.35);
      drawFourteenPointStar(
        ctx,
        p.size,
        isLight ? 'rgba(199, 140, 16, 0.8)' : 'rgba(240, 194, 75, 0.9)',
        p.alpha * shimmer,
      );
    } else if (p.variant === 2) {
      ctx.rotate(p.rotation);
      drawSilkRibbonConfetti(ctx, p.size, time * 2.6 + p.phase, color, p.alpha);
    } else {
      drawLensFlareGlint(
        ctx,
        p.size * 1.15,
        isLight ? 'rgba(20, 59, 135, 0.62)' : '#80aeff',
        p.alpha * shimmer,
      );
    }
    ctx.restore();
  },
};

export default renderer;
