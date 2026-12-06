import type { SeasonalEffectKind, SeasonalIntensity } from '../../../../theme/seasons';

export type ActiveEffect = Exclude<SeasonalEffectKind, 'none'>;

export const INTENSITY_SCALE: Record<SeasonalIntensity, number> = {
  subtle: 0.42,
  standard: 0.78,
  festive: 1.15,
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
  updateAndDraw: (
    ctx: CanvasRenderingContext2D,
    p: Particle,
    dt: number,
    time: number,
    width: number,
    height: number,
    isLight: boolean,
    pointer: PointerState,
    dpr: number,
  ) => void;
}
