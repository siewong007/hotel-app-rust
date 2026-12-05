import type {
  BurstFlash,
  BurstSpark,
  CrackleSpark,
  MeteorStreak,
  Particle,
  PointerState,
  RocketTrail,
  SkyLantern,
} from './types';

export const edgeBiasedX = (width: number, edgeBiasProbability = 0.65): number => {
  if (Math.random() < edgeBiasProbability) {
    const leftSide = Math.random() < 0.5;
    const band = Math.random() * 0.22;
    return width * (leftSide ? band : 1 - band);
  }
  return Math.random() * width;
};

export const applyPointerField = (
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
  p.x += (nx * strength * 0.55 - ny * strength * 0.45 + pointer.vx * 0.16) * falloff * dt;
  p.y += (ny * strength * 0.4 + nx * strength * 0.45 + pointer.vy * 0.16) * falloff * dt;
};

export const drawLensFlareGlint = (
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

export function spawnSkyLantern(width: number, height: number, randomY: boolean): SkyLantern {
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

export function drawVolumetricAurora(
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

export function stepSkyLanterns(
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

export function spawnWillowBurst(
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

export function stepRockets(
  ctx: CanvasRenderingContext2D,
  rockets: RocketTrail[],
  sparks: BurstSpark[],
  flashes: BurstFlash[],
  dt: number,
  isLight: boolean,
  sparkCount = 28,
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
      spawnWillowBurst(sparks, flashes, r.x, r.y, r.palette, sparkCount, 1.0);
      rockets.splice(i, 1);
    }
  }
  ctx.restore();
}

export function stepFlashesAndCrackles(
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

export function stepWillowSparks(
  ctx: CanvasRenderingContext2D,
  pool: BurstSpark[],
  crackles: CrackleSpark[],
  dt: number,
  time: number,
  isLight: boolean,
  allowCrackle = true,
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
    if (
      allowCrackle &&
      progress > 0.62 &&
      !s.crackleSpawned &&
      crackles.length < 90 &&
      Math.random() < 0.25
    ) {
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

export function stepMeteors(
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
