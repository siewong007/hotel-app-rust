import { applyPointerField } from './shared';
import type { EffectRenderer } from './types';

const drawDendriticSnowflake = (
  ctx: CanvasRenderingContext2D,
  size: number,
  color: string,
  alpha: number,
) => {
  ctx.save();
  ctx.strokeStyle = color;
  ctx.globalAlpha = alpha;
  ctx.lineWidth = Math.max(0.85, size * 0.11);
  ctx.lineCap = 'round';
  const branchPos = size * 0.52;
  const branchLen = size * 0.34;
  const tipPos = size * 0.78;
  const tipLen = size * 0.18;
  for (let i = 0; i < 6; i++) {
    ctx.rotate(Math.PI / 3);
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(size, 0);
    ctx.moveTo(branchPos, 0);
    ctx.lineTo(branchPos + branchLen * 0.68, branchLen * 0.62);
    ctx.moveTo(branchPos, 0);
    ctx.lineTo(branchPos + branchLen * 0.68, -branchLen * 0.62);
    ctx.moveTo(tipPos, 0);
    ctx.lineTo(tipPos + tipLen * 0.65, tipLen * 0.6);
    ctx.moveTo(tipPos, 0);
    ctx.lineTo(tipPos + tipLen * 0.65, -tipLen * 0.6);
    ctx.stroke();
  }
  ctx.restore();
};

const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(112, Math.max(50, Math.round((w * h) / 18500))),
  burstPalette: (isLight) =>
    isLight
      ? ['#1b5e86', '#5ca4d6', '#b8862d', '#a6323c']
      : ['#ffffff', '#bde5fa', '#f4d58d', '#ffadb5'],
  spawn: (w, h, randomY) => {
    const roll = Math.random();
    const layer = roll > 0.72 ? 2 : roll > 0.32 ? 1 : 0;
    return {
      x: Math.random() * w,
      y: randomY ? Math.random() * h : -14,
      vx: (Math.random() - 0.5) * 14,
      vy: layer === 2 ? 40 + Math.random() * 26 : layer === 1 ? 24 + Math.random() * 18 : 13 + Math.random() * 12,
      size: layer === 2 ? 4.8 + Math.random() * 3.8 : layer === 1 ? 2.2 + Math.random() * 1.8 : 2.6 + Math.random() * 2.4,
      alpha: layer === 2 ? 0.64 + Math.random() * 0.26 : layer === 1 ? 0.45 + Math.random() * 0.3 : 0.22 + Math.random() * 0.2,
      phase: Math.random() * Math.PI * 2,
      rotation: Math.random() * Math.PI * 2,
      spin: (Math.random() - 0.5) * 1.0,
      variant: layer,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer) => {
    const windGust = Math.sin(time * 0.38) * 24 + Math.sin(time * 1.07 + p.y * 0.004) * 10;
    const depthScale = p.variant === 2 ? 1.15 : p.variant === 1 ? 0.8 : 0.45;
    p.x += (p.vx + windGust * depthScale + Math.sin(time * 0.9 + p.phase) * 9) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 150, 175);
    p.rotation += p.spin * dt;
    if (p.y > h + 18) {
      p.y = -14;
      p.x = Math.random() * w;
    }
    if (p.x > w + 18) p.x = -18;
    if (p.x < -18) p.x = w + 18;

    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 2) {
      ctx.rotate(p.rotation);
      drawDendriticSnowflake(
        ctx,
        p.size,
        isLight ? 'rgba(38, 96, 140, 0.78)' : 'rgba(232, 246, 255, 0.9)',
        p.alpha,
      );
    } else if (p.variant === 0) {
      const grad = ctx.createRadialGradient(0, 0, 0, 0, 0, p.size * 2.6);
      grad.addColorStop(0, isLight ? 'rgba(84, 142, 184, 0.34)' : 'rgba(218, 240, 255, 0.48)');
      grad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      ctx.globalAlpha = p.alpha;
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(0, 0, p.size * 2.6, 0, Math.PI * 2);
      ctx.fill();
    } else {
      ctx.globalAlpha = p.alpha;
      ctx.fillStyle = isLight ? 'rgba(62, 122, 166, 0.56)' : 'rgba(236, 248, 255, 0.85)';
      ctx.beginPath();
      ctx.arc(0, 0, p.size, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  },
};

export default renderer;
