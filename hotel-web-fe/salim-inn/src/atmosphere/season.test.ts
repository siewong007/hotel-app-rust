import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  HOTEL_SETTINGS_KEY,
  normalizeSeason,
  SEASONAL_EFFECTS_KEY,
  SeasonController,
  SEASONS,
} from './season';

describe('salim-inn SeasonController', () => {
  beforeEach(() => {
    window.localStorage.clear();
    delete document.documentElement.dataset.season;
    delete document.documentElement.dataset.seasonEffects;
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('normalizes supported seasonal theme keys and defaults to normal', () => {
    for (const s of SEASONS) {
      expect(normalizeSeason(s)).toBe(s);
    }
    expect(normalizeSeason('  CHRISTMAS ')).toBe('christmas');
    expect(normalizeSeason('invalid')).toBe('normal');
    expect(normalizeSeason(null)).toBe('normal');
  });

  it('reads cached hotelSettings and seasonalEffectsEnabled and updates on storage events', () => {
    window.localStorage.setItem(
      HOTEL_SETTINGS_KEY,
      JSON.stringify({ seasonal_theme: 'hari_raya' }),
    );
    const controller = new SeasonController();
    expect(controller.season).toBe('hari_raya');
    expect(controller.effectsEnabled).toBe(true);

    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue({
        ok: true,
        json: async () => [{ key: 'seasonal_theme', value: 'hari_raya' }],
      }),
    );

    controller.start();
    expect(document.documentElement.dataset.season).toBe('hari_raya');

    window.localStorage.setItem(
      HOTEL_SETTINGS_KEY,
      JSON.stringify({ seasonal_theme: 'christmas' }),
    );
    window.dispatchEvent(new StorageEvent('storage', { key: HOTEL_SETTINGS_KEY }));
    expect(controller.season).toBe('christmas');
    expect(document.documentElement.dataset.season).toBe('christmas');

    controller.setEffectsEnabled(false);
    expect(window.localStorage.getItem(SEASONAL_EFFECTS_KEY)).toBe('false');
    expect(document.documentElement.dataset.seasonEffects).toBe('off');
  });

  it('keeps visit-only ?season= overrides pinned against server refreshes', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue({
        ok: true,
        json: async () => [{ key: 'seasonal_theme', value: 'normal' }],
      }),
    );

    const controller = new SeasonController();
    controller.setSeason('deepavali', false);
    await controller.refreshFromServer();

    expect(controller.season).toBe('deepavali');
  });
});
