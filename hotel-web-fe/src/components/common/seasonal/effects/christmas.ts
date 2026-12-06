import { applyPointerField, drawCachedOrb } from './shared';
import type { EffectRenderer } from './types';

function quantizeRadius(size: number): number {
  return Math.max(1.5, Math.round(size * 2) / 2);
}

/**
 * Minimalist Christmas snowfall: 3 parallax planes of soft-shaded spherical
 * snowballs with top-left specular highlights and subtle limb shading, rendered
 * from 3x HiDPI cached sprites for studio sharpness at 60/120Hz.
 */
const renderer: EffectRenderer = {
  countForViewport: (w, h) =>
    Math.min(72, Math.max(28, Math.round((w * h) / 28000))),
  spawn: (w, h, randomY) => {
    const roll = Math.random();
    const layer = roll > 0.74 ? 2 : roll > 0.34 ? 1 : 0;
    return {
      x: Math.random() * w,
      y: randomY ? Math.random() * h : -16,
      vx: (Math.random() - 0.5) * 8,
      vy:
        layer === 2
          ? 42 + Math.random() * 16
          : layer === 1
            ? 26 + Math.random() * 12
            : 14 + Math.random() * 8,
      size:
        layer === 2
          ? 4.8 + Math.random() * 1.8
          : layer === 1
            ? 3.0 + Math.random() * 1.4
            : 1.8 + Math.random() * 0.8,
      alpha:
        layer === 2
          ? 0.68 + Math.random() * 0.22
          : layer === 1
            ? 0.48 + Math.random() * 0.22
            : 0.26 + Math.random() * 0.16,
      phase: Math.random() * Math.PI * 2,
      rotation: 0,
      spin: 0,
      variant: layer,
    };
  },
  updateAndDraw: (ctx, p, dt, time, w, h, isLight, pointer, dpr) => {
    const breeze = Math.sin(time * 0.34) * 14 + Math.sin(time * 0.82 + p.y * 0.003) * 6;
    const depthScale = p.variant === 2 ? 1.15 : p.variant === 1 ? 0.8 : 0.45;
    p.x += (p.vx + breeze * depthScale + Math.sin(time * 0.75 + p.phase) * 6) * dt;
    p.y += p.vy * dt;
    applyPointerField(p, pointer, dt, 120, 55);

    if (p.y > h + 18) {
      p.y = -16;
      p.x = Math.random() * w;
    }
    if (p.x > w + 18) p.x = -18;
    if (p.x < -18) p.x = w + 18;

    const r = quantizeRadius(p.size);
    const scaleBucket = Math.min(3, Math.max(1, Math.round(dpr)));
    const key = `xmas-ball-${isLight ? 'l' : 'd'}-v${p.variant}-r${r}-s${scaleBucket}`;

    ctx.save();
    ctx.translate(p.x, p.y);
    drawCachedOrb(ctx, key, r * (p.variant === 0 ? 1.8 : 1.35), p.alpha, dpr, (target, drawR) => {
      const bodyR = p.variant === 0 ? drawR * 0.62 : drawR * 0.78;
      if (p.variant === 0) {
        const bokeh = target.createRadialGradient(0, 0, 0, 0, 0, drawR);
        bokeh.addColorStop(0, isLight ? 'rgba(72, 134, 178, 0.46)' : 'rgba(226, 244, 255, 0.78)');
        bokeh.addColorStop(0.55, isLight ? 'rgba(92, 152, 194, 0.2)' : 'rgba(182, 224, 248, 0.28)');
        bokeh.addColorStop(1, 'rgba(0, 0, 0, 0)');
        target.fillStyle = bokeh;
        target.beginPath();
        target.arc(0, 0, drawR, 0, Math.PI * 2);
        target.fill();
        return;
      }

      // Soft outer winter halo
      const halo = target.createRadialGradient(0, 0, bodyR * 0.7, 0, 0, drawR);
      halo.addColorStop(0, isLight ? 'rgba(124, 176, 212, 0.22)' : 'rgba(205, 236, 255, 0.24)');
      halo.addColorStop(1, 'rgba(0, 0, 0, 0)');
      target.fillStyle = halo;
      target.beginPath();
      target.arc(0, 0, drawR, 0, Math.PI * 2);
      target.fill();

      // Sculpted spherical snowball with off-center specular highlight & cool limb shade
      const sphere = target.createRadialGradient(
        -bodyR * 0.3,
        -bodyR * 0.3,
        bodyR * 0.1,
        0,
        0,
        bodyR,
      );
      if (isLight) {
        sphere.addColorStop(0, '#ffffff');
        sphere.addColorStop(0.58, '#e3f1fa');
        sphere.addColorStop(0.92, '#a7cde6');
        sphere.addColorStop(1, 'rgba(72, 134, 178, 0.35)');
      } else {
        sphere.addColorStop(0, '#ffffff');
        sphere.addColorStop(0.6, '#eaf6ff');
        sphere.addColorStop(0.94, '#b8dcf2');
        sphere.addColorStop(1, 'rgba(147, 211, 244, 0.25)');
      }
      target.fillStyle = sphere;
      target.beginPath();
      target.arc(0, 0, bodyR, 0, Math.PI * 2);
      target.fill();
    });
    ctx.restore();
  },
};

export default renderer;
