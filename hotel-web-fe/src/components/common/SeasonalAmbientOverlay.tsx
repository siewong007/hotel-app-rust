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
import { INTENSITY_SCALE, type ActiveEffect, type EffectRenderer, type Particle, type PointerState } from './seasonal/effects/types';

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
  if (nav.connection?.saveData) return 0.5;
  if (typeof nav.deviceMemory === 'number' && nav.deviceMemory <= 2) return 0.7;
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
 * Minimalist, high-resolution (up to 3x Retina DPR) seasonal background layer:
 * renders strictly behind all UI (`zIndex: -1` inside `#root`'s isolated stack)
 * with lazy per-season vector washes (`SeasonalDecorLayer`) and calm Canvas 2D
 * particles (falling snowballs, champagne effervescence, pelita motes, diya
 * embers), plus a non-blocking bottom-corner toast on live season switches.
 */
export function SeasonalAmbientOverlay() {
  const { seasonalTheme, effectsEnabled, effectsIntensity } = useOptionalSeasonalTheme();
  const muiTheme = useTheme();
  const reduceMotion = useMediaQuery('(prefers-reduced-motion: reduce)');
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const prevThemeRef = useRef<SeasonalTheme>(seasonalTheme);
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
    if (!activeEffect) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let cancelled = false;
    let renderer: EffectRenderer | null = null;
    let width = window.innerWidth;
    let height = window.innerHeight;
    let dpr = Math.min(window.devicePixelRatio || 1, 3);
    let adaptiveScale = initialQualityFactor();
    let slowFrameStreak = 0;
    let particles: Particle[] = [];
    const pointer: PointerState = { active: false, x: 0, y: 0, vx: 0, vy: 0, lastMoveAt: 0 };

    const effectiveParticleCount = (r: EffectRenderer) =>
      Math.max(
        10,
        Math.round(r.countForViewport(width, height) * intensityMultiplier * adaptiveScale),
      );

    const syncSize = () => {
      width = window.innerWidth;
      height = window.innerHeight;
      dpr = Math.min(window.devicePixelRatio || 1, adaptiveScale < 0.7 ? 2 : 3);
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
    };

    syncSize();
    window.addEventListener('resize', syncSize);

    const handlePointerMove = (e: PointerEvent) => {
      const now = performance.now();
      const elapsedMs = Math.max(16, now - pointer.lastMoveAt);
      if (pointer.active) {
        pointer.vx = Math.max(-320, Math.min(320, ((e.clientX - pointer.x) / elapsedMs) * 1000));
        pointer.vy = Math.max(-320, Math.min(320, ((e.clientY - pointer.y) / elapsedMs) * 1000));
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

    void loadEffectRenderer(activeEffect)
      .then((loaded) => {
        if (cancelled) return;
        renderer = loaded;
        syncSize();
      })
      .catch(() => {});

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
        if (slowFrameStreak >= 3 && adaptiveScale > 0.4) {
          adaptiveScale = adaptiveScale > 0.7 ? 0.68 : 0.4;
          slowFrameStreak = 0;
          syncSize();
        }
      } else {
        slowFrameStreak = Math.max(0, slowFrameStreak - 1);
      }

      pointer.vx *= 1 - 4 * dt;
      pointer.vy *= 1 - 4 * dt;

      ctx.clearRect(0, 0, width, height);

      if (renderer) {
        ctx.save();
        ctx.globalCompositeOperation = isLight ? 'source-over' : 'lighter';
        for (const particle of particles) {
          renderer.updateAndDraw(ctx, particle, dt, elapsed, width, height, isLight, pointer, dpr);
        }
        ctx.restore();
      }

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
          zIndex: -1,
        }}
      />
      {greetingText && (
        <Box
          key={greetingSeason}
          className="seasonal-greeting-toast"
          data-testid="seasonal-greeting-toast"
          role="status"
          aria-live="polite"
          sx={{
            position: 'fixed',
            bottom: { xs: 'calc(76px + var(--sab, 0px))', sm: 20 },
            right: { xs: 'auto', sm: 24 },
            left: { xs: '50%', sm: 'auto' },
            transform: { xs: 'translateX(-50%)', sm: 'none' },
            display: 'flex',
            alignItems: 'center',
            gap: 1.25,
            px: 2.25,
            py: 0.85,
            borderRadius: 999,
            bgcolor: 'color-mix(in srgb, var(--hotel-surface-overlay) 88%, transparent)',
            backdropFilter: 'blur(14px)',
            WebkitBackdropFilter: 'blur(14px)',
            color: 'var(--hotel-primary-text)',
            border: '1px solid var(--hotel-primary-border)',
            boxShadow: 'var(--hotel-shadow-lg)',
            pointerEvents: 'none',
            zIndex: 1280,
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
