import { useEffect, useRef, useState } from 'react';
import { Box, Typography, useMediaQuery } from '@mui/material';
import { useTheme } from '@mui/material/styles';
import { useTranslation } from '../../i18n';
import { useOptionalSeasonalTheme } from '../../router/SeasonalThemeContext';
import {
  SEASONAL_THEME_REGISTRY,
  type SeasonalEffectKind,
  type SeasonalTheme,
} from '../../theme/seasons';
import { SeasonalDecorLayer, type FestiveSeason } from './SeasonalDecorLayer';

type ActiveEffect = Exclude<SeasonalEffectKind, 'none'>;

interface Particle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  alpha: number;
  phase: number;
  rotation: number;
  spin: number;
  variant: number;
}

interface SkyLantern {
  x: number;
  y: number;
  vy: number;
  size: number;
  alpha: number;
  phase: number;
}

interface RocketTrail {
  x: number;
  y: number;
  targetY: number;
  vx: number;
  vy: number;
  color: string;
  palette: readonly string[];
}

interface BurstFlash {
  x: number;
  y: number;
  radius: number;
  life: number;
  maxLife: number;
  color: string;
}

interface BurstSpark {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  life: number;
  maxLife: number;
  color: string;
  twinklePhase: number;
  crackleSpawned?: boolean;
}

interface CrackleSpark {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  maxLife: number;
  color: string;
}

interface MeteorStreak {
  x: number;
  y: number;
  vx: number;
  vy: number;
  length: number;
  life: number;
  maxLife: number;
}

interface PointerState {
  active: boolean;
  x: number;
  y: number;
  vx: number;
  vy: number;
  lastMoveAt: number;
}

interface EffectRenderer {
  countForViewport: (width: number, height: number) => number;
  spawn: (width: number, height: number, randomY: boolean) => Particle;
  burstPalette: (isLight: boolean) => readonly string[];
  updateAndDraw: (
    ctx: CanvasRenderingContext2D,
    p: Particle,
    dt: number,
    time: number,
    width: number,
    height: number,
    isLight: boolean,
    pointer: PointerState,
  ) => void;
}

const edgeBiasedX = (width: number, edgeBiasProbability = 0.65): number => {
  if (Math.random() < edgeBiasProbability) {
    const leftSide = Math.random() < 0.5;
    const band = Math.random() * 0.22;
    return width * (leftSide ? band : 1 - band);
  }
  return Math.random() * width;
};

const applyPointerField = (
  p: Particle,
  pointer: PointerState,
  dt: number,
  radius = 150,
  strength = 180,
) => {
  if (!pointer.active) return;
  const dx = p.x - pointer.x;
  const dy = p.y - pointer.y;
  const distSq = dx * dx + dy * dy;
  if (distSq > radius * radius || distSq < 4) return;
  const dist = Math.sqrt(distSq);
  const falloff = 1 - dist / radius;
  const nx = dx / dist;
  const ny = dy / dist;
  // Gentle swirl + cursor velocity wake
  p.x += (nx * strength * 0.55 - ny * strength * 0.45 + pointer.vx * 0.16) * falloff * dt;
  p.y += (ny * strength * 0.4 + nx * strength * 0.45 + pointer.vy * 0.16) * falloff * dt;
};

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

const drawLensFlareGlint = (
  ctx: CanvasRenderingContext2D,
  size: number,
  color: string,
  alpha: number,
) => {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.strokeStyle = color;
  ctx.lineCap = 'round';
  ctx.lineWidth = 1.05;
  ctx.beginPath();
  ctx.moveTo(-size * 1.65, 0);
  ctx.lineTo(size * 1.65, 0);
  ctx.moveTo(0, -size * 1.65);
  ctx.lineTo(0, size * 1.65);
  ctx.stroke();

  ctx.lineWidth = 0.75;
  ctx.rotate(Math.PI / 4);
  ctx.beginPath();
  ctx.moveTo(-size * 0.88, 0);
  ctx.lineTo(size * 0.88, 0);
  ctx.moveTo(0, -size * 0.88);
  ctx.lineTo(0, size * 0.88);
  ctx.stroke();

  ctx.fillStyle = '#ffffff';
  ctx.beginPath();
  ctx.arc(0, 0, Math.max(1, size * 0.22), 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
};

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

const EFFECT_RENDERERS: Record<ActiveEffect, EffectRenderer> = {
  snow: {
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
  },
  raya: {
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
  },
  cny: {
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
  },
  deepavali: {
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
  },
};

function spawnSkyLantern(width: number, height: number, randomY: boolean): SkyLantern {
  const onLeft = Math.random() < 0.5;
  const x = width * (onLeft ? 0.04 + Math.random() * 0.14 : 0.82 + Math.random() * 0.14);
  return {
    x,
    y: randomY ? Math.random() * height : height + 24,
    vy: -(10 + Math.random() * 9),
    size: 8 + Math.random() * 6,
    alpha: 0.28 + Math.random() * 0.22,
    phase: Math.random() * Math.PI * 2,
  };
}

function drawVolumetricAurora(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  time: number,
) {
  const bandH = Math.min(180, height * 0.2);
  ctx.save();
  ctx.globalCompositeOperation = 'lighter';
  const grad = ctx.createLinearGradient(0, 0, width, bandH);
  grad.addColorStop(0, 'rgba(110, 217, 198, 0)');
  grad.addColorStop(0.28, 'rgba(110, 217, 198, 0.065)');
  grad.addColorStop(0.58, 'rgba(147, 211, 244, 0.08)');
  grad.addColorStop(0.84, 'rgba(232, 208, 148, 0.045)');
  grad.addColorStop(1, 'rgba(147, 211, 244, 0)');

  ctx.fillStyle = grad;
  ctx.beginPath();
  ctx.moveTo(0, 0);
  const steps = 12;
  for (let i = 0; i <= steps; i++) {
    const x = (width * i) / steps;
    const wave =
      Math.sin(time * 0.26 + i * 0.65) * 20 +
      Math.cos(time * 0.17 + i * 1.1) * 12;
    ctx.lineTo(x, bandH * 0.62 + wave);
  }
  ctx.lineTo(width, 0);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}

function stepSkyLanterns(
  ctx: CanvasRenderingContext2D,
  lanterns: SkyLantern[],
  dt: number,
  time: number,
  width: number,
  height: number,
  isLight: boolean,
  isRaya: boolean,
) {
  const haloCol = isRaya ? 'rgba(244, 207, 117, 0.32)' : 'rgba(255, 134, 72, 0.34)';
  const domeCol = isRaya ? 'rgba(235, 192, 92, 0.72)' : 'rgba(236, 78, 62, 0.78)';
  ctx.save();
  ctx.globalCompositeOperation = isLight ? 'source-over' : 'lighter';
  for (const l of lanterns) {
    l.x += Math.sin(time * 0.45 + l.phase) * 7 * dt;
    l.y += l.vy * dt;
    if (l.y < -28) {
      Object.assign(l, spawnSkyLantern(width, height, false));
    }
    const flicker = 0.8 + 0.2 * Math.sin(time * 3.1 + l.phase);
    ctx.save();
    ctx.translate(l.x, l.y);
    ctx.globalAlpha = l.alpha * flicker * (isLight ? 0.55 : 0.9);
    const halo = ctx.createRadialGradient(0, 0, 0, 0, 0, l.size * 2.2);
    halo.addColorStop(0, haloCol);
    halo.addColorStop(1, 'rgba(0, 0, 0, 0)');
    ctx.fillStyle = halo;
    ctx.beginPath();
    ctx.arc(0, 0, l.size * 2.2, 0, Math.PI * 2);
    ctx.fill();

    ctx.fillStyle = domeCol;
    ctx.beginPath();
    ctx.ellipse(0, 0, l.size * 0.58, l.size * 0.82, 0, 0, Math.PI * 2);
    ctx.fill();

    ctx.fillStyle = '#fff5cf';
    ctx.beginPath();
    ctx.arc(0, l.size * 0.28, l.size * 0.22, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  }
  ctx.restore();
}

function spawnWillowBurst(
  sparks: BurstSpark[],
  flashes: BurstFlash[],
  originX: number,
  originY: number,
  palette: readonly string[],
  sparkCount: number,
  speedScale = 1,
) {
  if (flashes.length < 4) {
    flashes.push({
      x: originX,
      y: originY,
      radius: 44 * speedScale,
      life: 0,
      maxLife: 0.28,
      color: palette[0],
    });
  }
  for (let i = 0; i < sparkCount; i++) {
    if (sparks.length >= 180) break;
    const angle = (Math.PI * 2 * i) / sparkCount + (Math.random() - 0.5) * 0.22;
    const speed = (68 + Math.random() * 128) * speedScale;
    sparks.push({
      x: originX,
      y: originY,
      vx: Math.cos(angle) * speed,
      vy: Math.sin(angle) * speed - 20,
      size: 1.5 + Math.random() * 1.9,
      life: 0,
      maxLife: 1.15 + Math.random() * 0.65,
      color: palette[i % palette.length],
      twinklePhase: Math.random() * Math.PI * 2,
    });
  }
}

function stepRockets(
  ctx: CanvasRenderingContext2D,
  rockets: RocketTrail[],
  sparks: BurstSpark[],
  flashes: BurstFlash[],
  dt: number,
  isLight: boolean,
) {
  ctx.save();
  ctx.globalCompositeOperation = isLight ? 'source-over' : 'lighter';
  for (let i = rockets.length - 1; i >= 0; i--) {
    const r = rockets[i];
    r.x += r.vx * dt;
    r.y += r.vy * dt;
    ctx.globalAlpha = 0.88;
    const tailY = r.y - r.vy * 0.05;
    const tailX = r.x - r.vx * 0.05;
    const grad = ctx.createLinearGradient(tailX, tailY, r.x, r.y);
    grad.addColorStop(0, 'rgba(255, 255, 255, 0)');
    grad.addColorStop(1, r.color);
    ctx.strokeStyle = grad;
    ctx.lineWidth = 2;
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(tailX, tailY);
    ctx.lineTo(r.x, r.y);
    ctx.stroke();

    if (r.y <= r.targetY) {
      spawnWillowBurst(sparks, flashes, r.x, r.y, r.palette, 28, 1.0);
      rockets.splice(i, 1);
    }
  }
  ctx.restore();
}

function stepFlashesAndCrackles(
  ctx: CanvasRenderingContext2D,
  flashes: BurstFlash[],
  crackles: CrackleSpark[],
  dt: number,
  isLight: boolean,
) {
  ctx.save();
  ctx.globalCompositeOperation = isLight ? 'source-over' : 'lighter';
  for (let i = flashes.length - 1; i >= 0; i--) {
    const f = flashes[i];
    f.life += dt;
    if (f.life >= f.maxLife) {
      flashes.splice(i, 1);
      continue;
    }
    const p = f.life / f.maxLife;
    ctx.globalAlpha = (1 - p) * (isLight ? 0.25 : 0.42);
    const g = ctx.createRadialGradient(f.x, f.y, 0, f.x, f.y, f.radius * (0.6 + p * 0.8));
    g.addColorStop(0, '#ffffff');
    g.addColorStop(0.45, f.color);
    g.addColorStop(1, 'rgba(0, 0, 0, 0)');
    ctx.fillStyle = g;
    ctx.beginPath();
    ctx.arc(f.x, f.y, f.radius * (0.6 + p * 0.8), 0, Math.PI * 2);
    ctx.fill();
  }

  for (let i = crackles.length - 1; i >= 0; i--) {
    const c = crackles[i];
    c.life += dt;
    if (c.life >= c.maxLife) {
      crackles.splice(i, 1);
      continue;
    }
    c.x += c.vx * dt;
    c.y += c.vy * dt;
    c.vy += 45 * dt;
    ctx.globalAlpha = Math.max(0, 1 - c.life / c.maxLife);
    ctx.fillStyle = c.color;
    ctx.beginPath();
    ctx.arc(c.x, c.y, 1.15, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.restore();
}

function stepWillowSparks(
  ctx: CanvasRenderingContext2D,
  pool: BurstSpark[],
  crackles: CrackleSpark[],
  dt: number,
  time: number,
  isLight: boolean,
) {
  ctx.save();
  ctx.globalCompositeOperation = isLight ? 'source-over' : 'lighter';
  for (let i = pool.length - 1; i >= 0; i--) {
    const s = pool[i];
    s.life += dt;
    if (s.life >= s.maxLife) {
      pool.splice(i, 1);
      continue;
    }
    s.vx *= 1 - 1.25 * dt;
    s.vy = s.vy * (1 - 0.95 * dt) + 64 * dt;
    s.x += s.vx * dt;
    s.y += s.vy * dt;

    const progress = s.life / s.maxLife;
    if (progress > 0.62 && !s.crackleSpawned && crackles.length < 90 && Math.random() < 0.25) {
      s.crackleSpawned = true;
      for (let c = 0; c < 3; c++) {
        const a = Math.random() * Math.PI * 2;
        const spd = 18 + Math.random() * 28;
        crackles.push({
          x: s.x,
          y: s.y,
          vx: Math.cos(a) * spd,
          vy: Math.sin(a) * spd,
          life: 0,
          maxLife: 0.28 + Math.random() * 0.2,
          color: '#fff4cf',
        });
      }
    }

    const fade = (1 - progress) * (0.62 + 0.38 * Math.sin(time * 20 + s.twinklePhase));
    const tailX = s.x - s.vx * 0.048;
    const tailY = s.y - s.vy * 0.048;

    ctx.globalAlpha = Math.max(0, fade * 0.85);
    const tailGrad = ctx.createLinearGradient(tailX, tailY, s.x, s.y);
    tailGrad.addColorStop(0, 'rgba(0, 0, 0, 0)');
    tailGrad.addColorStop(1, s.color);
    ctx.strokeStyle = tailGrad;
    ctx.lineWidth = Math.max(1, s.size * (1.2 - progress * 0.5));
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(tailX, tailY);
    ctx.lineTo(s.x, s.y);
    ctx.stroke();

    ctx.globalAlpha = Math.max(0, fade);
    ctx.fillStyle = isLight ? s.color : '#ffffff';
    ctx.beginPath();
    ctx.arc(s.x, s.y, s.size * 0.72 * (1 - progress * 0.4), 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.restore();
}

function stepMeteors(
  ctx: CanvasRenderingContext2D,
  pool: MeteorStreak[],
  dt: number,
  isLight: boolean,
) {
  ctx.save();
  ctx.globalCompositeOperation = isLight ? 'source-over' : 'lighter';
  for (let i = pool.length - 1; i >= 0; i--) {
    const m = pool[i];
    m.life += dt;
    if (m.life >= m.maxLife) {
      pool.splice(i, 1);
      continue;
    }
    m.x += m.vx * dt;
    m.y += m.vy * dt;
    const progress = m.life / m.maxLife;
    const alpha = Math.sin(progress * Math.PI) * 0.9;
    const norm = Math.hypot(m.vx, m.vy) || 1;
    const tailX = m.x - (m.vx / norm) * m.length;
    const tailY = m.y - (m.vy / norm) * m.length;

    ctx.globalAlpha = Math.max(0, alpha);
    const grad = ctx.createLinearGradient(tailX, tailY, m.x, m.y);
    grad.addColorStop(0, 'rgba(255, 255, 255, 0)');
    grad.addColorStop(0.6, isLight ? 'rgba(42, 118, 174, 0.5)' : 'rgba(180, 232, 255, 0.55)');
    grad.addColorStop(1, isLight ? 'rgba(27, 94, 134, 0.9)' : '#ffffff');
    ctx.strokeStyle = grad;
    ctx.lineWidth = 2.2;
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(tailX, tailY);
    ctx.lineTo(m.x, m.y);
    ctx.stroke();

    ctx.fillStyle = isLight ? '#1b5e86' : '#ffffff';
    ctx.beginPath();
    ctx.arc(m.x, m.y, 2.2, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.restore();
}

function useFestiveGreeting(seasonalTheme: SeasonalTheme, activeEffect: ActiveEffect | null) {
  const { t } = useTranslation('nav');
  if (!activeEffect) return null;
  switch (seasonalTheme) {
    case 'christmas':
      return t('seasonalGreeting.christmas');
    case 'hari_raya':
      return t('seasonalGreeting.hari_raya');
    case 'chinese_new_year':
      return t('seasonalGreeting.chinese_new_year');
    case 'deepavali':
      return t('seasonalGreeting.deepavali');
    default:
      return null;
  }
}

/**
 * Luxury multi-layer festive celebration layer:
 * fine-art shaded corner/edge SVG ornaments (`SeasonalDecorLayer`),
 * cursor-reactive optical-bloom Canvas 2D particles, 3-stage rocket → willow
 * → crackle fireworks, aurora ribbons, rising sky lanterns, and frosted ribbon.
 */
export function SeasonalAmbientOverlay() {
  const { seasonalTheme, effectsEnabled } = useOptionalSeasonalTheme();
  const muiTheme = useTheme();
  const reduceMotion = useMediaQuery('(prefers-reduced-motion: reduce)');
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const prevThemeRef = useRef<SeasonalTheme>(seasonalTheme);
  const burstOnThemeRef = useRef<SeasonalTheme>(seasonalTheme);
  const [greetingSeason, setGreetingSeason] = useState<FestiveSeason | null>(null);

  const effect = SEASONAL_THEME_REGISTRY[seasonalTheme].effect;
  const activeEffect: ActiveEffect | null =
    effect !== 'none' && effectsEnabled && !reduceMotion ? effect : null;
  const isLight = muiTheme.palette.mode === 'light';
  const greetingText = useFestiveGreeting(greetingSeason ?? 'normal', activeEffect);

  useEffect(() => {
    const prev = prevThemeRef.current;
    prevThemeRef.current = seasonalTheme;
    if (prev === seasonalTheme) return;

    if (!activeEffect || seasonalTheme === 'normal') {
      const clearId = window.setTimeout(() => setGreetingSeason(null), 0);
      return () => window.clearTimeout(clearId);
    }

    const festive = seasonalTheme as FestiveSeason;
    const showId = window.setTimeout(() => setGreetingSeason(festive), 0);
    const hideId = window.setTimeout(() => setGreetingSeason(null), 3600);
    return () => {
      window.clearTimeout(showId);
      window.clearTimeout(hideId);
    };
  }, [seasonalTheme, activeEffect]);

  useEffect(() => {
    if (!activeEffect) {
      burstOnThemeRef.current = seasonalTheme;
      return;
    }
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const renderer = EFFECT_RENDERERS[activeEffect];
    let width = window.innerWidth;
    let height = window.innerHeight;
    let dpr = Math.min(window.devicePixelRatio || 1, 2);
    let particles: Particle[] = [];
    let lanterns: SkyLantern[] = [];
    const rockets: RocketTrail[] = [];
    const flashes: BurstFlash[] = [];
    const burstSparks: BurstSpark[] = [];
    const crackles: CrackleSpark[] = [];
    const meteors: MeteorStreak[] = [];
    const pointer: PointerState = { active: false, x: 0, y: 0, vx: 0, vy: 0, lastMoveAt: 0 };

    const syncSize = () => {
      width = window.innerWidth;
      height = window.innerHeight;
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.max(1, Math.floor(width * dpr));
      canvas.height = Math.max(1, Math.floor(height * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      const targetCount = renderer.countForViewport(width, height);
      if (particles.length === 0) {
        particles = Array.from({ length: targetCount }, () =>
          renderer.spawn(width, height, true),
        );
      } else if (particles.length < targetCount) {
        while (particles.length < targetCount) {
          particles.push(renderer.spawn(width, height, true));
        }
      } else if (particles.length > targetCount) {
        particles.length = targetCount;
      }

      if (activeEffect === 'raya' || activeEffect === 'cny') {
        if (lanterns.length === 0) {
          lanterns = Array.from({ length: 5 }, () => spawnSkyLantern(width, height, true));
        }
      } else {
        lanterns = [];
      }
    };

    syncSize();
    window.addEventListener('resize', syncSize);

    const handlePointerMove = (e: PointerEvent) => {
      const now = performance.now();
      const elapsedMs = Math.max(16, now - pointer.lastMoveAt);
      if (pointer.active) {
        pointer.vx = Math.max(-450, Math.min(450, ((e.clientX - pointer.x) / elapsedMs) * 1000));
        pointer.vy = Math.max(-450, Math.min(450, ((e.clientY - pointer.y) / elapsedMs) * 1000));
      }
      pointer.x = e.clientX;
      pointer.y = e.clientY;
      pointer.active = true;
      pointer.lastMoveAt = now;
    };
    const handlePointerLeave = () => {
      pointer.active = false;
      pointer.vx = 0;
      pointer.vy = 0;
    };
    window.addEventListener('pointermove', handlePointerMove, { passive: true });
    window.addEventListener('pointerleave', handlePointerLeave);

    const palette = renderer.burstPalette(isLight);
    if (burstOnThemeRef.current !== seasonalTheme) {
      burstOnThemeRef.current = seasonalTheme;
      spawnWillowBurst(burstSparks, flashes, width * 0.2, height * 0.24, palette, 32, 1.18);
      spawnWillowBurst(burstSparks, flashes, width * 0.8, height * 0.24, palette, 32, 1.18);
    }

    let rafId = 0;
    let lastTime = performance.now();
    let elapsed = 0;
    let nextMomentAt = 3.2 + Math.random() * 2.5;

    const frame = (now: number) => {
      if (document.hidden) {
        rafId = 0;
        return;
      }
      const dt = Math.min(0.05, Math.max(0.001, (now - lastTime) / 1000));
      lastTime = now;
      elapsed += dt;
      pointer.vx *= 1 - 4 * dt;
      pointer.vy *= 1 - 4 * dt;

      if (elapsed >= nextMomentAt) {
        if (activeEffect === 'snow') {
          if (meteors.length < 2) {
            const fromLeft = Math.random() < 0.5;
            meteors.push({
              x: fromLeft ? width * 0.1 : width * 0.9,
              y: height * (0.06 + Math.random() * 0.16),
              vx: (fromLeft ? 1 : -1) * (360 + Math.random() * 140),
              vy: 108 + Math.random() * 68,
              length: 84 + Math.random() * 48,
              life: 0,
              maxLife: 0.92,
            });
          }
          nextMomentAt = elapsed + 5.5 + Math.random() * 3.5;
        } else {
          const leftCorner = Math.random() < 0.5;
          const launchX = width * (leftCorner ? 0.14 + Math.random() * 0.12 : 0.74 + Math.random() * 0.12);
          rockets.push({
            x: launchX,
            y: height * 0.58,
            targetY: height * (0.14 + Math.random() * 0.16),
            vx: (Math.random() - 0.5) * 26,
            vy: -(360 + Math.random() * 80),
            color: palette[0],
            palette,
          });
          nextMomentAt = elapsed + 4.4 + Math.random() * 3.2;
        }
      }

      ctx.clearRect(0, 0, width, height);

      if (activeEffect === 'snow' && !isLight) {
        drawVolumetricAurora(ctx, width, height, elapsed);
      }

      if (lanterns.length > 0) {
        stepSkyLanterns(ctx, lanterns, dt, elapsed, width, height, isLight, activeEffect === 'raya');
      }

      ctx.save();
      ctx.globalCompositeOperation = isLight ? 'source-over' : 'lighter';
      for (const particle of particles) {
        renderer.updateAndDraw(ctx, particle, dt, elapsed, width, height, isLight, pointer);
      }
      ctx.restore();

      stepRockets(ctx, rockets, burstSparks, flashes, dt, isLight);
      stepWillowSparks(ctx, burstSparks, crackles, dt, elapsed, isLight);
      stepFlashesAndCrackles(ctx, flashes, crackles, dt, isLight);
      stepMeteors(ctx, meteors, dt, isLight);
      rafId = window.requestAnimationFrame(frame);
    };

    const startLoop = () => {
      if (rafId !== 0 || document.hidden) return;
      lastTime = performance.now();
      rafId = window.requestAnimationFrame(frame);
    };

    const handleVisibility = () => {
      if (document.hidden) {
        if (rafId !== 0) {
          window.cancelAnimationFrame(rafId);
          rafId = 0;
        }
      } else {
        startLoop();
      }
    };

    document.addEventListener('visibilitychange', handleVisibility);
    startLoop();

    return () => {
      if (rafId !== 0) {
        window.cancelAnimationFrame(rafId);
      }
      window.removeEventListener('resize', syncSize);
      window.removeEventListener('pointermove', handlePointerMove);
      window.removeEventListener('pointerleave', handlePointerLeave);
      document.removeEventListener('visibilitychange', handleVisibility);
    };
  }, [activeEffect, isLight, seasonalTheme]);

  if (!activeEffect || seasonalTheme === 'normal') return null;

  return (
    <>
      <SeasonalDecorLayer season={seasonalTheme} isLight={isLight} />
      <Box
        component="canvas"
        ref={canvasRef}
        className="seasonal-ambient-overlay"
        data-testid="seasonal-ambient-overlay"
        data-season={seasonalTheme}
        aria-hidden="true"
        sx={{
          position: 'fixed',
          inset: 0,
          width: '100%',
          height: '100%',
          pointerEvents: 'none',
          zIndex: 1250,
        }}
      />
      {greetingText && (
        <Box
          className="seasonal-greeting-toast"
          data-testid="seasonal-greeting-toast"
          role="status"
          aria-live="polite"
          sx={{
            position: 'fixed',
            top: 68,
            left: '50%',
            transform: 'translateX(-50%)',
            display: 'flex',
            alignItems: 'center',
            gap: 1.25,
            px: 2.5,
            py: 0.9,
            borderRadius: 999,
            bgcolor: 'color-mix(in srgb, var(--hotel-surface-overlay) 82%, transparent)',
            backdropFilter: 'blur(14px)',
            WebkitBackdropFilter: 'blur(14px)',
            color: 'var(--hotel-primary-text)',
            border: '1px solid color-mix(in srgb, var(--hotel-primary) 55%, transparent)',
            boxShadow: 'var(--hotel-shadow-lg)',
            pointerEvents: 'none',
            zIndex: 1260,
            maxWidth: 'calc(100vw - 32px)',
            textAlign: 'center',
          }}
        >
          <Box
            component="span"
            aria-hidden="true"
            sx={{
              width: 7,
              height: 7,
              borderRadius: '50%',
              bgcolor: 'var(--hotel-primary)',
              boxShadow: '0 0 8px var(--hotel-primary)',
              flexShrink: 0,
            }}
          />
          <Typography variant="subtitle2" sx={{ fontWeight: 700, letterSpacing: '0.025em' }}>
            {greetingText}
          </Typography>
        </Box>
      )}
    </>
  );
}

export default SeasonalAmbientOverlay;
