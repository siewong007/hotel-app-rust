import { useEffect, useRef, useState } from 'react';
import { Box, Typography, useMediaQuery } from '@mui/material';
import { useTheme } from '@mui/material/styles';
import { useTranslation } from '../../i18n';
import { useOptionalSeasonalTheme } from '../../router/SeasonalThemeContext';
import {
  DEFAULT_SEASONAL_INTENSITY,
  SEASONAL_THEME_REGISTRY,
  type SeasonalTheme,
} from '../../theme/seasons';
import { SeasonalDecorLayer, type FestiveSeason } from './SeasonalDecorLayer';
import {
  drawVolumetricAurora,
  spawnSkyLantern,
  spawnWillowBurst,
  stepFlashesAndCrackles,
  stepMeteors,
  stepRockets,
  stepSkyLanterns,
  stepWillowSparks,
} from './seasonal/effects/shared';
import {
  INTENSITY_SCALE,
  type ActiveEffect,
  type BurstFlash,
  type BurstSpark,
  type CrackleSpark,
  type EffectRenderer,
  type MeteorStreak,
  type Particle,
  type PointerState,
  type RocketTrail,
  type SkyLantern,
} from './seasonal/effects/types';

async function loadEffectRenderer(effect: ActiveEffect): Promise<EffectRenderer> {
  switch (effect) {
    case 'snow':
      return (await import('./seasonal/effects/christmas')).default;
    case 'raya':
      return (await import('./seasonal/effects/hariRaya')).default;
    case 'cny':
      return (await import('./seasonal/effects/cny')).default;
    case 'deepavali':
      return (await import('./seasonal/effects/deepavali')).default;
    case 'new_year':
      return (await import('./seasonal/effects/newYear')).default;
    case 'merdeka':
      return (await import('./seasonal/effects/merdeka')).default;
  }
}

function initialQualityFactor(): number {
  if (typeof navigator === 'undefined') return 1;
  const nav = navigator as Navigator & {
    deviceMemory?: number;
    connection?: { saveData?: boolean };
  };
  if (nav.connection?.saveData) return 0.45;
  if (typeof nav.deviceMemory === 'number' && nav.deviceMemory <= 2) return 0.65;
  return 1;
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
    case 'new_year':
      return t('seasonalGreeting.new_year');
    case 'merdeka':
      return t('seasonalGreeting.merdeka');
    default:
      return null;
  }
}

/**
 * Luxury multi-layer festive celebration layer:
 * lazy per-season SVG corner/edge ornaments (`SeasonalDecorLayer`),
 * lazy Canvas 2D particle renderers, 3-stage fireworks, aurora/sky lanterns,
 * intensity tier scaling, and adaptive frame-time degradation.
 */
export function SeasonalAmbientOverlay() {
  const { seasonalTheme, effectsEnabled, effectsIntensity } = useOptionalSeasonalTheme();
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
  const intensity = effectsIntensity ?? DEFAULT_SEASONAL_INTENSITY;
  const intensityMultiplier = INTENSITY_SCALE[intensity];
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

    let cancelled = false;
    let renderer: EffectRenderer | null = null;
    let width = window.innerWidth;
    let height = window.innerHeight;
    let dpr = Math.min(window.devicePixelRatio || 1, 2);
    let adaptiveScale = initialQualityFactor();
    let slowFrameStreak = 0;
    let particles: Particle[] = [];
    let lanterns: SkyLantern[] = [];
    const rockets: RocketTrail[] = [];
    const flashes: BurstFlash[] = [];
    const burstSparks: BurstSpark[] = [];
    const crackles: CrackleSpark[] = [];
    const meteors: MeteorStreak[] = [];
    const pointer: PointerState = { active: false, x: 0, y: 0, vx: 0, vy: 0, lastMoveAt: 0 };

    const effectiveParticleCount = (r: EffectRenderer) =>
      Math.max(
        10,
        Math.round(r.countForViewport(width, height) * intensityMultiplier * adaptiveScale),
      );

    const syncSize = () => {
      width = window.innerWidth;
      height = window.innerHeight;
      dpr = Math.min(window.devicePixelRatio || 1, adaptiveScale < 0.7 ? 1 : 2);
      canvas.width = Math.max(1, Math.floor(width * dpr));
      canvas.height = Math.max(1, Math.floor(height * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      if (renderer) {
        const targetCount = effectiveParticleCount(renderer);
        if (particles.length === 0) {
          particles = Array.from({ length: targetCount }, () =>
            renderer!.spawn(width, height, true),
          );
        } else if (particles.length < targetCount) {
          while (particles.length < targetCount) {
            particles.push(renderer.spawn(width, height, true));
          }
        } else if (particles.length > targetCount) {
          particles.length = targetCount;
        }
      }

      if (activeEffect === 'raya' || activeEffect === 'cny') {
        const lanternTarget = Math.max(2, Math.round(5 * intensityMultiplier));
        if (lanterns.length !== lanternTarget) {
          lanterns = Array.from({ length: lanternTarget }, () =>
            spawnSkyLantern(width, height, true),
          );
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

    let rafId = 0;
    let lastTime = performance.now();
    let elapsed = 0;
    let nextMomentAt = activeEffect === 'new_year' ? 1.8 : 3.2 + Math.random() * 2.5;

    void loadEffectRenderer(activeEffect).then((loaded) => {
      if (cancelled) return;
      renderer = loaded;
      syncSize();
      const palette = loaded.burstPalette(isLight);
      if (burstOnThemeRef.current !== seasonalTheme) {
        burstOnThemeRef.current = seasonalTheme;
        const count = Math.max(16, Math.round(32 * intensityMultiplier * adaptiveScale));
        spawnWillowBurst(burstSparks, flashes, width * 0.2, height * 0.24, palette, count, 1.18);
        spawnWillowBurst(burstSparks, flashes, width * 0.8, height * 0.24, palette, count, 1.18);
      }
    });

    const frame = (now: number) => {
      if (document.hidden) {
        rafId = 0;
        return;
      }
      const rawFrameMs = now - lastTime;
      const dt = Math.min(0.05, Math.max(0.001, rawFrameMs / 1000));
      lastTime = now;
      elapsed += dt;

      if (rawFrameMs > 24) {
        slowFrameStreak += 1;
        if (slowFrameStreak >= 3 && adaptiveScale > 0.35) {
          adaptiveScale = adaptiveScale > 0.7 ? 0.65 : 0.35;
          slowFrameStreak = 0;
          syncSize();
        }
      } else {
        slowFrameStreak = Math.max(0, slowFrameStreak - 1);
      }

      pointer.vx *= 1 - 4 * dt;
      pointer.vy *= 1 - 4 * dt;

      if (renderer && elapsed >= nextMomentAt) {
        const palette = renderer.burstPalette(isLight);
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
          nextMomentAt = elapsed + (5.5 + Math.random() * 3.5) / Math.max(0.6, intensityMultiplier);
        } else {
          const salvoCount = activeEffect === 'new_year' && intensity !== 'subtle' ? 2 : 1;
          for (let s = 0; s < salvoCount; s++) {
            const leftCorner = s === 0 ? Math.random() < 0.5 : true;
            const launchX =
              width *
              (salvoCount === 2
                ? s === 0
                  ? 0.14 + Math.random() * 0.1
                  : 0.76 + Math.random() * 0.1
                : leftCorner
                  ? 0.14 + Math.random() * 0.12
                  : 0.74 + Math.random() * 0.12);
            rockets.push({
              x: launchX,
              y: height * 0.58,
              targetY: height * (0.14 + Math.random() * 0.16),
              vx: (Math.random() - 0.5) * 26,
              vy: -(360 + Math.random() * 80),
              color: palette[0],
              palette,
            });
          }
          const cadenceBase = activeEffect === 'new_year' ? 3.2 : 4.4;
          nextMomentAt =
            elapsed + (cadenceBase + Math.random() * 3.0) / Math.max(0.6, intensityMultiplier);
        }
      }

      ctx.clearRect(0, 0, width, height);

      if ((activeEffect === 'snow' || activeEffect === 'new_year') && !isLight && adaptiveScale > 0.4) {
        drawVolumetricAurora(ctx, width, height, elapsed);
      }

      if (lanterns.length > 0) {
        stepSkyLanterns(ctx, lanterns, dt, elapsed, width, height, isLight, activeEffect === 'raya');
      }

      if (renderer) {
        ctx.save();
        ctx.globalCompositeOperation = isLight ? 'source-over' : 'lighter';
        for (const particle of particles) {
          renderer.updateAndDraw(ctx, particle, dt, elapsed, width, height, isLight, pointer);
        }
        ctx.restore();
      }

      const burstSparkCount = Math.max(14, Math.round(28 * intensityMultiplier * adaptiveScale));
      stepRockets(ctx, rockets, burstSparks, flashes, dt, isLight, burstSparkCount);
      stepWillowSparks(
        ctx,
        burstSparks,
        crackles,
        dt,
        elapsed,
        isLight,
        adaptiveScale > 0.5,
      );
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
      cancelled = true;
      if (rafId !== 0) {
        window.cancelAnimationFrame(rafId);
      }
      window.removeEventListener('resize', syncSize);
      window.removeEventListener('pointermove', handlePointerMove);
      window.removeEventListener('pointerleave', handlePointerLeave);
      document.removeEventListener('visibilitychange', handleVisibility);
    };
  }, [activeEffect, intensity, intensityMultiplier, isLight, seasonalTheme]);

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
        data-intensity={intensity}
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
