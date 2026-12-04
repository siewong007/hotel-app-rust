import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { AdminService } from '../api/admin.service';
import { queryKeys } from '../api/queryKeys';
import { applyPublicHotelSettings } from '../features/user/hooks/useSettingsQueries';
import type { SeasonalThemeContextValue } from '../router/SeasonalThemeContext';
import {
  normalizeSeasonalEffectsEnabled,
  normalizeSeasonalTheme,
  SEASONAL_EFFECTS_STORAGE_KEY,
  type SeasonalTheme,
} from '../theme';
import { getHotelSettings, updateHotelSetting } from '../utils/hotelSettings';
import { storage } from '../utils/storage';

const VISIBILITY_REFRESH_COOLDOWN_MS = 30_000;

export interface UseSeasonalThemeStateOptions {
  /** Enable hotel-wide admin mutations (staff workspace only). */
  enableAdminMutation?: boolean;
  /** Refresh public settings when the tab regains focus (guest surface). */
  refreshOnVisible?: boolean;
}

export function useSeasonalThemeState(
  options: UseSeasonalThemeStateOptions = {},
): SeasonalThemeContextValue {
  const { enableAdminMutation = false, refreshOnVisible = false } = options;
  const queryClient = useQueryClient();

  const [seasonalTheme, setSeasonalTheme] = useState<SeasonalTheme>(
    () => getHotelSettings().seasonal_theme,
  );
  const [effectsEnabled, setEffectsEnabled] = useState<boolean>(() =>
    normalizeSeasonalEffectsEnabled(storage.getItem(SEASONAL_EFFECTS_STORAGE_KEY)),
  );
  const [isUpdatingSeason, setIsUpdatingSeason] = useState(false);

  const confirmedSeasonRef = useRef<SeasonalTheme>(seasonalTheme);
  const optimisticInFlightRef = useRef<number>(0);
  const lastRefreshAtRef = useRef<number>(0);

  useEffect(() => {
    if (typeof document === 'undefined') return;
    document.documentElement.dataset.season = seasonalTheme;
    document.documentElement.dataset.seasonEffects = effectsEnabled ? 'on' : 'off';
  }, [seasonalTheme, effectsEnabled]);

  useEffect(() => {
    const syncFromSettings = (next?: SeasonalTheme) => {
      const resolved = normalizeSeasonalTheme(next ?? getHotelSettings().seasonal_theme);
      if (optimisticInFlightRef.current === 0) {
        confirmedSeasonRef.current = resolved;
      }
      setSeasonalTheme(resolved);
    };

    const handleSettingsChange = (event: Event) => {
      const custom = event as CustomEvent<{ seasonal_theme?: SeasonalTheme } | undefined>;
      syncFromSettings(custom.detail?.seasonal_theme);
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
    };

    window.addEventListener('hotelSettingsChange', handleSettingsChange);
    window.addEventListener('storage', handleStorage);
    return () => {
      window.removeEventListener('hotelSettingsChange', handleSettingsChange);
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

  const handleSeasonalThemeChange = useCallback(
    async (nextRaw: SeasonalTheme) => {
      const next = normalizeSeasonalTheme(nextRaw);
      const rollbackTo = confirmedSeasonRef.current;

      optimisticInFlightRef.current += 1;
      setSeasonalTheme(next);
      updateHotelSetting('seasonal_theme', next);
      window.dispatchEvent(
        new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }),
      );

      setIsUpdatingSeason(true);
      try {
        await AdminService.updateSystemSetting('seasonal_theme', next);
        confirmedSeasonRef.current = next;
        await queryClient.invalidateQueries({ queryKey: queryKeys.settings.all });
      } catch {
        setSeasonalTheme(rollbackTo);
        updateHotelSetting('seasonal_theme', rollbackTo);
        window.dispatchEvent(
          new CustomEvent('hotelSettingsChange', { detail: getHotelSettings() }),
        );
      } finally {
        optimisticInFlightRef.current = Math.max(0, optimisticInFlightRef.current - 1);
        setIsUpdatingSeason(false);
      }
    },
    [queryClient],
  );

  return useMemo(
    () => ({
      seasonalTheme,
      onSeasonalThemeChange: enableAdminMutation ? handleSeasonalThemeChange : undefined,
      isUpdatingSeason,
      effectsEnabled,
      onEffectsEnabledChange: handleEffectsEnabledChange,
    }),
    [
      seasonalTheme,
      enableAdminMutation,
      handleSeasonalThemeChange,
      isUpdatingSeason,
      effectsEnabled,
      handleEffectsEnabledChange,
    ],
  );
}
