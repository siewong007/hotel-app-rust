import type { Particle, PointerState } from './types';

interface CachedSprite {
  canvas: HTMLCanvasElement;
  logicalSize: number;
}

const MAX_SPRITE_CACHE = 96;
const spriteCache = new Map<string, CachedSprite>();

export const edgeBiasedX = (width: number, edgeBiasProbability = 0.68): number => {
  if (Math.random() < edgeBiasProbability) {
    const leftSide = Math.random() < 0.5;
    const band = Math.random() * 0.22;
    return width * (leftSide ? band : 1 - band);
  }
  return Math.random() * width;
};

/** Ultra-gentle ambient wake so cursor movement parts nearby motes softly. */
export const applyPointerField = (
  p: Particle,
  pointer: PointerState,
  dt: number,
  radius = 120,
  strength = 55,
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
  p.x += (nx * strength * 0.55 - ny * strength * 0.35 + pointer.vx * 0.08) * falloff * dt;
  p.y += (ny * strength * 0.4 + nx * strength * 0.35 + pointer.vy * 0.08) * falloff * dt;
};

/**
 * Caches a pre-rendered offscreen sprite at full `dpr` (up to 3x) so smooth
 * multi-stop radial shaders blit cleanly at 60/120Hz with zero blurriness.
 * Returns `null` in headless environments where Canvas 2D is mocked or absent.
 */
export function getOrCreateSprite(
  key: string,
  cssRadius: number,
  dpr: number,
  draw: (ctx: CanvasRenderingContext2D, radius: number) => void,
): CachedSprite | null {
  const existing = spriteCache.get(key);
  if (existing) return existing;
  if (typeof document === 'undefined') return null;

  const scale = Math.min(3, Math.max(1, dpr));
  const logicalSize = Math.ceil(cssRadius * 2 + 4);
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(logicalSize * scale));
  canvas.height = Math.max(1, Math.round(logicalSize * scale));

  let offCtx: CanvasRenderingContext2D | null = null;
  try {
    offCtx = canvas.getContext('2d');
  } catch {
    return null;
  }
  if (!offCtx) return null;

  offCtx.setTransform(scale, 0, 0, scale, (logicalSize * scale) / 2, (logicalSize * scale) / 2);
  draw(offCtx, cssRadius);

  if (spriteCache.size >= MAX_SPRITE_CACHE) {
    const oldestKey = spriteCache.keys().next().value;
    if (oldestKey !== undefined) spriteCache.delete(oldestKey);
  }
  const entry = { canvas, logicalSize };
  spriteCache.set(key, entry);
  return entry;
}

/** Crisp 4-point starlight pinprick glint used sparingly across festive effects. */
export const drawStarlightGlint = (
  ctx: CanvasRenderingContext2D,
  size: number,
  color: string,
  alpha: number,
  arms = 4,
) => {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.strokeStyle = color;
  ctx.lineCap = 'round';
  ctx.lineWidth = Math.max(0.75, size * 0.16);
  for (let i = 0; i < arms / 2; i++) {
    ctx.save();
    ctx.rotate((Math.PI * i) / (arms / 2));
    const len = i % 2 === 0 ? size * 1.45 : size * 0.9;
    ctx.beginPath();
    ctx.moveTo(-len, 0);
    ctx.lineTo(len, 0);
    ctx.stroke();
    ctx.restore();
  }
  ctx.fillStyle = '#ffffff';
  ctx.beginPath();
  ctx.arc(0, 0, Math.max(0.85, size * 0.22), 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
};

/** Draws a cached HiDPI radial orb or falls back directly on the main canvas. */
export const drawCachedOrb = (
  ctx: CanvasRenderingContext2D,
  key: string,
  radius: number,
  alpha: number,
  dpr: number,
  drawOrb: (targetCtx: CanvasRenderingContext2D, r: number) => void,
) => {
  const sprite = getOrCreateSprite(key, radius, dpr, drawOrb);
  ctx.globalAlpha = alpha;
  if (sprite) {
    const half = sprite.logicalSize / 2;
    ctx.drawImage(sprite.canvas, -half, -half, sprite.logicalSize, sprite.logicalSize);
  } else {
    drawOrb(ctx, radius);
  }
};
