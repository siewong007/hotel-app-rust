import React from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  SEASONAL_EFFECTS_STORAGE_KEY,
  SEASONAL_INTENSITY_STORAGE_KEY,
} from '../theme';
import { storage } from '../utils/storage';

const mocks = vi.hoisted(() => ({
  updateSystemSetting: vi.fn(),
  applyPublicHotelSettings: vi.fn(),
}));

vi.mock('../api/admin.service', () => ({
  AdminService: {
    updateSystemSetting: (...args: unknown[]) => mocks.updateSystemSetting(...args),
  },
}));

vi.mock('../features/user/hooks/useSettingsQueries', () => ({
  applyPublicHotelSettings: () => mocks.applyPublicHotelSettings(),
}));

import { useSeasonalThemeState } from './useSeasonalThemeState';

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
}

describe('useSeasonalThemeState', () => {
  beforeEach(() => {
    window.localStorage.clear();
    window.sessionStorage.clear();
    storage.clear();
    delete document.documentElement.dataset.season;
    delete document.documentElement.dataset.seasonEffects;
    delete document.documentElement.dataset.seasonIntensity;
    mocks.updateSystemSetting.mockReset();
    mocks.applyPublicHotelSettings.mockReset();
    mocks.applyPublicHotelSettings.mockResolvedValue(null);
  });

  afterEach(() => {
    cleanup();
  });

  it('reads stored season & effects preference and syncs dataset attributes', () => {
    window.localStorage.setItem(
      'hotelSettings',
      JSON.stringify({ seasonal_theme: 'christmas' }),
    );
    window.localStorage.setItem(SEASONAL_EFFECTS_STORAGE_KEY, 'false');

    const { result } = renderHook(() => useSeasonalThemeState(), {
      wrapper: createWrapper(),
    });

    expect(result.current.seasonalTheme).toBe('christmas');
    expect(result.current.effectsEnabled).toBe(false);
    expect(result.current.onSeasonalThemeChange).toBeUndefined();
    expect(document.documentElement.dataset.season).toBe('christmas');
    expect(document.documentElement.dataset.seasonEffects).toBe('off');
  });

  it('optimistically switches season and persists via AdminService when admin mutations enabled', async () => {
    mocks.updateSystemSetting.mockResolvedValue({ key: 'seasonal_theme', value: 'hari_raya' });

    const { result } = renderHook(
      () => useSeasonalThemeState({ enableAdminMutation: true }),
      { wrapper: createWrapper() },
    );

    expect(result.current.seasonalTheme).toBe('normal');

    await act(async () => {
      await result.current.onSeasonalThemeChange?.('hari_raya');
    });

    expect(mocks.updateSystemSetting).toHaveBeenCalledWith('seasonal_theme', 'hari_raya');
    expect(result.current.seasonalTheme).toBe('hari_raya');
    expect(document.documentElement.dataset.season).toBe('hari_raya');
  });

  it('rolls back cleanly if AdminService.updateSystemSetting fails', async () => {
    mocks.updateSystemSetting.mockRejectedValue(new Error('Forbidden'));

    const { result } = renderHook(
      () => useSeasonalThemeState({ enableAdminMutation: true }),
      { wrapper: createWrapper() },
    );

    await act(async () => {
      await result.current.onSeasonalThemeChange?.('deepavali');
    });

    await waitFor(() => {
      expect(result.current.seasonalTheme).toBe('normal');
    });
    expect(document.documentElement.dataset.season).toBe('normal');
  });

  it('reacts to cross-tab storage events and local effects toggle', () => {
    const { result } = renderHook(() => useSeasonalThemeState(), {
      wrapper: createWrapper(),
    });

    act(() => {
      window.localStorage.setItem(
        'hotelSettings',
        JSON.stringify({ seasonal_theme: 'chinese_new_year' }),
      );
      window.dispatchEvent(
        new StorageEvent('storage', { key: 'hotelSettings' }),
      );
    });

    expect(result.current.seasonalTheme).toBe('chinese_new_year');

    act(() => {
      result.current.onEffectsEnabledChange(false);
    });
    expect(result.current.effectsEnabled).toBe(false);
    expect(document.documentElement.dataset.seasonEffects).toBe('off');
  });

  it('supports session preview without publishing until confirmed and respects surface scoping', async () => {
    window.localStorage.setItem(
      'hotelSettings',
      JSON.stringify({
        seasonal_theme: 'deepavali',
        seasonal_theme_surfaces: { staff_pms: false, guest_portal: true },
      }),
    );
    mocks.updateSystemSetting.mockResolvedValue({ key: 'seasonal_theme', value: 'merdeka' });

    const { result } = renderHook(
      () => useSeasonalThemeState({ enableAdminMutation: true, surface: 'staff_pms' }),
      { wrapper: createWrapper() },
    );

    // Scoped off on staff_pms while still tracking liveSeasonalTheme
    expect(result.current.seasonalTheme).toBe('normal');
    expect(result.current.liveSeasonalTheme).toBe('deepavali');

    act(() => {
      result.current.startPreview?.('merdeka');
    });
    expect(result.current.previewSeason).toBe('merdeka');
    expect(result.current.seasonalTheme).toBe('merdeka');
    expect(mocks.updateSystemSetting).not.toHaveBeenCalled();

    act(() => {
      result.current.onEffectsIntensityChange?.('subtle');
    });
    expect(result.current.effectsIntensity).toBe('subtle');
    expect(window.localStorage.getItem(SEASONAL_INTENSITY_STORAGE_KEY)).toBeTruthy();

    await act(async () => {
      await result.current.publishPreview?.();
    });
    expect(mocks.updateSystemSetting).toHaveBeenCalledWith('seasonal_theme', 'merdeka');
    expect(result.current.previewSeason).toBeNull();
  });
});
