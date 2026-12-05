import { applyPointerField, edgeBiasedX } from './shared';
import type { EffectRenderer } from './types';

const drawPlumBlossom = (
  ctx: CanvasRenderingContext2D,
  size: number,
  petalColor: string,
  centerColor: string,
  alpha: number,
) => {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.fillStyle = petalColor;
  for (let i = 0; i < 5; i++) {
    ctx.rotate((Math.PI * 2) / 5);
    ctx.beginPath();
    ctx.ellipse(0, -size * 0.62, size * 0.42, size * 0.6, 0, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.fillStyle = centerColor;
  ctx.beginPath();
  ctx.arc(0, 0, size * 0.25, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
};

const drawProsperityCoin = (
  ctx: CanvasRenderingContext2D,
  size: number,
  rotationPhase: number,
  coinColor: string,
  rimColor: string,
  alpha: number,
) => {
  const spinScale = Math.max(0.22, Math.abs(Math.cos(rotationPhase)));
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.scale(spinScale, 1);
  ctx.fillStyle = coinColor;
  ctx.strokeStyle = rimColor;
  ctx.lineWidth = 1.1;
  ctx.beginPath();
  ctx.arc(0, 0, size, 0, Math.PI * 2);
  ctx.fill();
  ctx.stroke();

  const hole = size * 0.34;
  ctx.globalCompositeOperation = 'destination-out';
  ctx.fillRect(-hole, -hole, hole * 2, hole * 2);
  ctx.globalCompositeOperation = 'source-over';
  ctx.strokeRect(-hole, -hole, hole * 2, hole * 2);
  ctx.restore();
};

const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(64, Math.max(30, Math.round((w * h) / 31000))),
  burstPalette: (isLight) =>
    isLight
      ? ['#a6262c', '#c97b18', '#d9484e', '#e0ab38']
      : ['#fff3c4', '#ffd262', '#ff646b', '#ff9e5e'],
  spawn: (w, h, randomY) => {
    const roll = Math.random();
    const variant = roll > 0.78 ? 2 : roll > 0.55 ? 1 : 0;
    return {
      x: edgeBiasedX(w, variant === 1 ? 0.8 : 0.48),
      y: randomY ? Math.random() * h : variant === 1 ? h + 14 : -14,
      vx: (Math.random() - 0.5) * 16,
      vy: variant === 1 ? -(16 + Math.random() * 16) : 19 + Math.random() * 17,
      size: variant === 2 ? 4.8 + Math.random() * 2.2 : variant === 1 ? 2.6 + Math.random() * 2.8 : 4.2 + Math.random() * 3.0,
      alpha: 0.35 + Math.random() * 0.36,
      phase: Math.random() * Math.PI * 2,
      rotation: Math.random() * Math.PI * 2,
      spin: (Math.random() - 0.5) * 1.4,
      variant,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer) => {
    const breeze = Math.sin(time * 0.55) * 14;
    p.x += (p.vx + breeze * 0.5 + Math.sin(time * 0.9 + p.phase) * 12) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 150, 170);
    p.rotation += p.spin * dt;
    if (p.variant === 1 && p.y < -18) {
      p.y = h + 14;
      p.x = edgeBiasedX(w, 0.8);
    } else if (p.variant !== 1 && p.y > h + 18) {
      p.y = -14;
      p.x = edgeBiasedX(w, 0.48);
    }
    ctx.save();
    ctx.translate(p.x, p.y);
    if (p.variant === 2) {
      drawProsperityCoin(
        ctx,
        p.size,
        time * 2.4 + p.phase,
        isLight ? 'rgba(196, 134, 24, 0.72)' : 'rgba(244, 198, 86, 0.88)',
        isLight ? 'rgba(142, 84, 12, 0.7)' : 'rgba(255, 232, 160, 0.85)',
        p.alpha,
      );
    } else if (p.variant === 1) {
      const pulse = 0.6 + 0.4 * Math.sin(time * 2.2 + p.phase);
      ctx.globalAlpha = p.alpha * pulse;
      const grad = ctx.createRadialGradient(0, 0, 0, 0, 0, p.size * 2.4);
      grad.addColorStop(0, isLight ? 'rgba(184, 34, 42, 0.7)' : 'rgba(255, 232, 166, 0.95)');
      grad.addColorStop(0.5, isLight ? 'rgba(202, 126, 20, 0.24)' : 'rgba(235, 92, 92, 0.36)');
      grad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(0, 0, p.size * 2.4, 0, Math.PI * 2);
      ctx.fill();
    } else {
      ctx.rotate(p.rotation);
      drawPlumBlossom(
        ctx,
        p.size,
        isLight ? 'rgba(182, 42, 52, 0.54)' : 'rgba(242, 124, 134, 0.72)',
        isLight ? 'rgba(196, 134, 24, 0.78)' : 'rgba(247, 212, 124, 0.92)',
        p.alpha,
      );
    }
    ctx.restore();
  },
};

export default renderer;
