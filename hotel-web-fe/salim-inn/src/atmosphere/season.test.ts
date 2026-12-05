import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  HOTEL_SETTINGS_KEY,
  normalizeSeason,
  SEASONAL_EFFECTS_KEY,
  SEASONAL_INTENSITY_KEY,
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

  it('respects seasonal_theme_surfaces.guest_landing gating unless ?season= is pinned', () => {
    window.localStorage.setItem(
      HOTEL_SETTINGS_KEY,
      JSON.stringify({
        seasonal_theme: 'merdeka',
        seasonal_theme_surfaces: { guest_landing: false, staff: true },
        seasonal_effects_intensity: 'festive',
        seasonal_promo_banner: {
          enabled: true,
          custom_message: 'Merdeka Special',
          promo_code: 'MERDEKA68',
          cta_label: 'Book',
        },
      }),
    );

    const controller = new SeasonController();
    expect(SEASONS).toContain('new_year');
    expect(SEASONS).toContain('merdeka');
    expect(controller.season).toBe('normal');
    expect(controller.intensity).toBe('festive');
    expect(controller.promoBanner.promo_code).toBe('MERDEKA68');

    controller.setSeason('new_year', false);
    expect(controller.season).toBe('new_year');
  });

  it('persists local intensity override and keeps audio opt-in muted by default', () => {
    const controller = new SeasonController();
    expect(controller.audioEnabled).toBe(false);
    expect(controller.intensity).toBe('standard');

    controller.setIntensity('subtle');
    expect(controller.intensity).toBe('subtle');
    expect(window.localStorage.getItem(SEASONAL_INTENSITY_KEY)).toBe('subtle');

    controller.setAudioEnabled(true);
    expect(controller.audioEnabled).toBe(true);
  });
});
