import type { SeasonalEffectKind, SeasonalIntensity } from '../../../../theme/seasons';

export type ActiveEffect = Exclude<SeasonalEffectKind, 'none'>;

export const INTENSITY_SCALE: Record<SeasonalIntensity, number> = {
  subtle: 0.45,
  standard: 1.0,
  festive: 1.45,
};

export interface Particle {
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

export interface SkyLantern {
  x: number;
  y: number;
  vy: number;
  size: number;
  alpha: number;
  phase: number;
}

export interface RocketTrail {
  x: number;
  y: number;
  targetY: number;
  vx: number;
  vy: number;
  color: string;
  palette: readonly string[];
}

export interface BurstFlash {
  x: number;
  y: number;
  radius: number;
  life: number;
  maxLife: number;
  color: string;
}

export interface BurstSpark {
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

export interface CrackleSpark {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  maxLife: number;
  color: string;
}

export interface MeteorStreak {
  x: number;
  y: number;
  vx: number;
  vy: number;
  length: number;
  life: number;
  maxLife: number;
}

export interface PointerState {
  active: boolean;
  x: number;
  y: number;
  vx: number;
  vy: number;
  lastMoveAt: number;
}

export interface EffectRenderer {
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
