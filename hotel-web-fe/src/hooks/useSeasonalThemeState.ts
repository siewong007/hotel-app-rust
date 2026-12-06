import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { queryKeys } from '../api/queryKeys';
import { applyPublicHotelSettings } from '../utils/publicHotelSettings';
import type { SeasonalThemeContextValue } from '../router/SeasonalThemeContext';
import {
  DEFAULT_SEASONAL_PROMO_BANNER,
  DEFAULT_SEASONAL_SURFACES,
  normalizeSeasonalEffectsEnabled,
  normalizeSeasonalIntensity,
  normalizeSeasonalPromoBanner,
  normalizeSeasonalSurfaces,
  normalizeSeasonalTheme,
  SEASONAL_EFFECTS_STORAGE_KEY,
  SEASONAL_INTENSITY_STORAGE_KEY,
  SEASONAL_PREVIEW_STORAGE_KEY,
  SEASONAL_THEMES,
  type SeasonalIntensity,
  type SeasonalPromoBannerConfig,
  type SeasonalSurfaceConfig,
  type SeasonalTheme,
} from '../theme';
import { getHotelSettings, type HotelSettings, updateHotelSetting } from '../utils/hotelSettings';
import { storage } from '../utils/storage';

const VISIBILITY_REFRESH_COOLDOWN_MS = 30_000;
const PREVIEW_EVENT = 'seasonalPreviewChange';

export interface UseSeasonalThemeStateOptions {
  /** Enable hotel-wide admin mutations (staff workspace only). */
  enableAdminMutation?: boolean;
  /** Refresh public settings when the tab regains focus (guest surface). */
  refreshOnVisible?: boolean;
  /** Which UI surface owns this provider (`staff_pms` or `guest_portal`). */
  surface?: 'staff_pms' | 'guest_portal';
}

function readPreviewSeason(): SeasonalTheme | null {
  if (typeof window === 'undefined') return null;
  try {
    const raw = window.sessionStorage.getItem(SEASONAL_PREVIEW_STORAGE_KEY);
    if (!raw) return null;
    const normalized = raw.trim().toLowerCase();
    return (SEASONAL_THEMES as readonly string[]).includes(normalized)
      ? (normalized as SeasonalTheme)
      : null;
  } catch {
    return null;
  }
}

function readLocalIntensity(): SeasonalIntensity | null {
  const raw = storage.getItem<string>(SEASONAL_INTENSITY_STORAGE_KEY);
  if (!raw) return null;
  const trimmed = raw.trim().toLowerCase();
  if (trimmed === 'subtle' || trimmed === 'standard' || trimmed === 'festive') {
    return trimmed;
  }
  return null;
}

export function useSeasonalThemeState(
  options: UseSeasonalThemeStateOptions = {},
): SeasonalThemeContextValue {
  const {
    enableAdminMutation = false,
    refreshOnVisible = false,
    surface = 'staff_pms',
  } = options;
  const queryClient = useQueryClient();

  const [liveSeasonalTheme, setLiveSeasonalTheme] = useState<SeasonalTheme>(
    () => getHotelSettings().seasonal_theme,
  );
  const [surfaces, setSurfaces] = useState<SeasonalSurfaceConfig>(
    () => getHotelSettings().seasonal_theme_surfaces ?? { ...DEFAULT_SEASONAL_SURFACES },
  );
  const [hotelIntensity, setHotelIntensity] = useState<SeasonalIntensity>(
    () => getHotelSettings().seasonal_effects_intensity,
  );
  const [promoBanner, setPromoBanner] = useState<SeasonalPromoBannerConfig>(
    () => getHotelSettings().seasonal_promo_banner ?? { ...DEFAULT_SEASONAL_PROMO_BANNER },
  );
  const [previewSeason, setPreviewSeason] = useState<SeasonalTheme | null>(readPreviewSeason);
  const [effectsEnabled, setEffectsEnabled] = useState<boolean>(() =>
    normalizeSeasonalEffectsEnabled(storage.getItem(SEASONAL_EFFECTS_STORAGE_KEY)),
  );
  const [localIntensity, setLocalIntensity] = useState<SeasonalIntensity | null>(readLocalIntensity);
  const [isUpdatingSeason, setIsUpdatingSeason] = useState(false);

  const confirmedSeasonRef = useRef<SeasonalTheme>(liveSeasonalTheme);
  const optimisticInFlightRef = useRef<number>(0);
  const lastRefreshAtRef = useRef<number>(0);
  const prevEffectiveSeasonRef = useRef<SeasonalTheme | null>(null);

  const effectsIntensity = localIntensity ?? hotelIntensity;
  const seasonalTheme: SeasonalTheme =
    previewSeason ?? (surfaces[surface] === false ? 'normal' : liveSeasonalTheme);

  useEffect(() => {
    if (typeof document === 'undefined') return;
    const root = document.documentElement;
    const prevSeason = prevEffectiveSeasonRef.current;
    prevEffectiveSeasonRef.current = seasonalTheme;
    root.dataset.season = seasonalTheme;
    root.dataset.seasonEffects = effectsEnabled ? 'on' : 'off';
    root.dataset.seasonIntensity = effectsIntensity;

    const reduceMotion =
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (prevSeason !== null && prevSeason !== seasonalTheme && !reduceMotion) {
      root.dataset.seasonTransitioning = 'true';
      const timer = window.setTimeout(() => {
        delete root.dataset.seasonTransitioning;
      }, 260);
      return () => window.clearTimeout(timer);
    }
    return undefined;
  }, [seasonalTheme, effectsEnabled, effectsIntensity]);

  useEffect(() => {
    const syncFromSettings = (detail?: Partial<HotelSettings>) => {
      const current = getHotelSettings();
      const resolved = normalizeSeasonalTheme(detail?.seasonal_theme ?? current.seasonal_theme);
      if (optimisticInFlightRef.current === 0) {
        confirmedSeasonRef.current = resolved;
      }
      setLiveSeasonalTheme(resolved);
      setSurfaces(
        normalizeSeasonalSurfaces(detail?.seasonal_theme_surfaces ?? current.seasonal_theme_surfaces),
      );
      setHotelIntensity(
        normalizeSeasonalIntensity(
          detail?.seasonal_effects_intensity ?? current.seasonal_effects_intensity,
        ),
      );
      setPromoBanner(
        normalizeSeasonalPromoBanner(detail?.seasonal_promo_banner ?? current.seasonal_promo_banner),
      );
    };

    const handleSettingsChange = (event: Event) => {
      const custom = event as CustomEvent<Partial<HotelSettings> | undefined>;
      syncFromSettings(custom.detail);
    };

    const handlePreviewChange = () => {
      setPreviewSeason(readPreviewSeason());
    };

    const handleStorage = (event: StorageEvent) => {
      if (event.key === null || event.key === 'hotelSettings') {
        syncFromSettings();
      }
      if (event.key === null || event.key === SEASONAL_EFFECTS_STORAGE_KEY) {
        storage.invalidateCache();
        setEffectsEnabled(
          normalizeSeasonalEffectsEnabled(storage.getItem(SEASONAL_EFFECTS_STORAGE_KEY)),
        );
      }
      if (event.key === null || event.key === SEASONAL_INTENSITY_STORAGE_KEY) {
        storage.invalidateCache();
        setLocalIntensity(readLocalIntensity());
      }
    };

    window.addEventListener('hotelSettingsChange', handleSettingsChange);
    window.addEventListener(PREVIEW_EVENT, handlePreviewChange);
    window.addEventListener('storage', handleStorage);
    return () => {
      window.removeEventListener('hotelSettingsChange', handleSettingsChange);
      window.removeEventListener(PREVIEW_EVENT, handlePreviewChange);
      window.removeEventListener('storage', handleStorage);
    };
  }, []);

  useEffect(() => {
    if (!refreshOnVisible || typeof document === 'undefined') return;

    const handleVisibilityChange = () => {
      if (document.hidden) return;
      const now = Date.now();
      if (now - lastRefreshAtRef.current < VISIBILITY_REFRESH_COOLDOWN_MS) return;
      lastRefreshAtRef.current = now;
      void applyPublicHotelSettings();
    };

    document.addEventListener('visibilitychange', handleVisibilityChange);
    return () => document.removeEventListener('visibilitychange', handleVisibilityChange);
  }, [refreshOnVisible]);

  const handleEffectsEnabledChange = useCallback((enabled: boolean) => {
    setEffectsEnabled(enabled);
    storage.setItem(SEASONAL_EFFECTS_STORAGE_KEY, enabled);
  }, []);

  const handleEffectsIntensityChange = useCallback((nextRaw: SeasonalIntensity) => {
    const next = normalizeSeasonalIntensity(nextRaw);
    setLocalIntensity(next);
    storage.setItem(SEASONAL_INTENSITY_STORAGE_KEY, next);
  }, []);

  const startPreview = useCallback((season: SeasonalTheme) => {
    const next = normalizeSeasonalTheme(season);
    try {
      window.sessionStorage.setItem(SEASONAL_PREVIEW_STORAGE_KEY, next);
    } catch {
      // sessionStorage unavailable (private iframe)
    }
    setPreviewSeason(next);
    window.dispatchEvent(new CustomEvent(PREVIEW_EVENT));
  }, []);

  const clearPreview = useCallback(() => {
    try {
      window.sessionStorage.removeItem(SEASONAL_PREVIEW_STORAGE_KEY);
    } catch {
      // ignore
    }
    setPreviewSeason(null);
    window.dispatchEvent(new CustomEvent(PREVIEW_EVENT));
  }, []);

  const handleSeasonalThemeChange = useCallback(
    async (nextRaw: SeasonalTheme) => {
      const next = normalizeSeasonalTheme(nextRaw);
      const rollbackTo = confirmedSeasonRef.current;

      clearPreview();
      optimisticInFlightRef.current += 1;
      setLiveSeasonalTheme(next);
      updateHotelSetting('seasonal_theme', next);
      window.dispatchEvent(
        new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }),
      );

      setIsUpdatingSeason(true);
      try {
        const { AdminService } = await import('../api/admin.service');
        await AdminService.updateSystemSetting('seasonal_theme', next);
        confirmedSeasonRef.current = next;
        await queryClient.invalidateQueries({ queryKey: queryKeys.settings.all });
      } catch {
        setLiveSeasonalTheme(rollbackTo);
        updateHotelSetting('seasonal_theme', rollbackTo);
        window.dispatchEvent(
          new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }),
        );
      } finally {
        optimisticInFlightRef.current = Math.max(0, optimisticInFlightRef.current - 1);
        setIsUpdatingSeason(false);
      }
    },
    [clearPreview, queryClient],
  );

  const publishPreview = useCallback(async () => {
    const target = readPreviewSeason();
    if (!target) return;
    await handleSeasonalThemeChange(target);
  }, [handleSeasonalThemeChange]);

  const handleSurfacesChange = useCallback(
    async (nextRaw: SeasonalSurfaceConfig) => {
      const next = normalizeSeasonalSurfaces(nextRaw);
      const prev = surfaces;
      setSurfaces(next);
      updateHotelSetting('seasonal_theme_surfaces', next);
      window.dispatchEvent(new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }));
      setIsUpdatingSeason(true);
      try {
        const { AdminService } = await import('../api/admin.service');
        await AdminService.updateSystemSetting('seasonal_theme_surfaces', JSON.stringify(next));
        await queryClient.invalidateQueries({ queryKey: queryKeys.settings.all });
      } catch {
        setSurfaces(prev);
        updateHotelSetting('seasonal_theme_surfaces', prev);
        window.dispatchEvent(new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }));
      } finally {
        setIsUpdatingSeason(false);
      }
    },
    [queryClient, surfaces],
  );

  const handleHotelIntensityChange = useCallback(
    async (nextRaw: SeasonalIntensity) => {
      const next = normalizeSeasonalIntensity(nextRaw);
      const prev = hotelIntensity;
      setHotelIntensity(next);
      updateHotelSetting('seasonal_effects_intensity', next);
      window.dispatchEvent(new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }));
      setIsUpdatingSeason(true);
      try {
        const { AdminService } = await import('../api/admin.service');
        await AdminService.updateSystemSetting('seasonal_effects_intensity', next);
        await queryClient.invalidateQueries({ queryKey: queryKeys.settings.all });
      } catch {
        setHotelIntensity(prev);
        updateHotelSetting('seasonal_effects_intensity', prev);
        window.dispatchEvent(new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }));
      } finally {
        setIsUpdatingSeason(false);
      }
    },
    [hotelIntensity, queryClient],
  );

  const handlePromoBannerChange = useCallback(
    async (nextRaw: SeasonalPromoBannerConfig) => {
      const next = normalizeSeasonalPromoBanner(nextRaw);
      const prev = promoBanner;
      setPromoBanner(next);
      updateHotelSetting('seasonal_promo_banner', next);
      window.dispatchEvent(new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }));
      setIsUpdatingSeason(true);
      try {
        const { AdminService } = await import('../api/admin.service');
        await AdminService.updateSystemSetting('seasonal_promo_banner', JSON.stringify(next));
        await queryClient.invalidateQueries({ queryKey: queryKeys.settings.all });
      } catch {
        setPromoBanner(prev);
        updateHotelSetting('seasonal_promo_banner', prev);
        window.dispatchEvent(new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }));
      } finally {
        setIsUpdatingSeason(false);
      }
    },
    [promoBanner, queryClient],
  );

  return useMemo(
    () => ({
      seasonalTheme,
      liveSeasonalTheme,
      previewSeason,
      startPreview: enableAdminMutation ? startPreview : undefined,
      clearPreview: previewSeason ? clearPreview : undefined,
      publishPreview: enableAdminMutation ? publishPreview : undefined,
      onSeasonalThemeChange: enableAdminMutation ? handleSeasonalThemeChange : undefined,
      isUpdatingSeason,
      effectsEnabled,
      onEffectsEnabledChange: handleEffectsEnabledChange,
      effectsIntensity,
      hotelIntensity,
      onEffectsIntensityChange: handleEffectsIntensityChange,
      onHotelIntensityChange: enableAdminMutation ? handleHotelIntensityChange : undefined,
      surfaces,
      onSurfacesChange: enableAdminMutation ? handleSurfacesChange : undefined,
      promoBanner,
      onPromoBannerChange: enableAdminMutation ? handlePromoBannerChange : undefined,
    }),
    [
      seasonalTheme,
      liveSeasonalTheme,
      previewSeason,
      enableAdminMutation,
      startPreview,
      clearPreview,
      publishPreview,
      handleSeasonalThemeChange,
      isUpdatingSeason,
      effectsEnabled,
      handleEffectsEnabledChange,
      effectsIntensity,
      hotelIntensity,
      handleEffectsIntensityChange,
      handleHotelIntensityChange,
      surfaces,
      handleSurfacesChange,
      promoBanner,
      handlePromoBannerChange,
    ],
  );
}
