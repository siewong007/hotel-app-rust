import React from 'react';
import { cleanup, render, screen } from '@testing-library/react';
import { ThemeProvider, useTheme } from '@mui/material/styles';
import { afterEach, describe, expect, it } from 'vitest';
import PaperIsland from '../components/common/PaperIsland';
import {
  createAppTheme,
  darkTokens,
  DEFAULT_SEASONAL_INTENSITY,
  DEFAULT_SEASONAL_PROMO_BANNER,
  DEFAULT_SEASONAL_SURFACES,
  DEFAULT_SEASONAL_THEME,
  lightTokens,
  normalizeSeasonalEffectsEnabled,
  normalizeSeasonalIntensity,
  normalizeSeasonalPromoBanner,
  normalizeSeasonalSurfaces,
  normalizeSeasonalTheme,
  resolveGuestBrandAccent,
  resolveGuestTokens,
  resolveStaffTokens,
  SEASONAL_THEME_REGISTRY,
  SEASONAL_THEMES,
} from './index';
import {
  guestDarkTokens,
  guestLightTokens,
} from '../features/guest-portal/theme/guestTokens';
import {
  createGuestPortalTheme,
  GUEST_BRAND,
} from '../features/guest-portal/theme/guestPortalTheme';

function relativeLuminance(hex: string): number {
  const clean = hex.replace('#', '');
  const num = Number.parseInt(clean, 16);
  const channels = [(num >> 16) & 255, (num >> 8) & 255, num & 255].map((value) => {
    const srgb = value / 255;
    return srgb <= 0.03928 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

function contrastRatio(fgHex: string, bgHex: string): number {
  const l1 = relativeLuminance(fgHex);
  const l2 = relativeLuminance(bgHex);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

describe('seasonal theme registry', () => {
  it('normalizes known and unknown seasonal theme keys', () => {
    expect(DEFAULT_SEASONAL_THEME).toBe('normal');
    for (const season of SEASONAL_THEMES) {
      expect(normalizeSeasonalTheme(season)).toBe(season);
      expect(normalizeSeasonalTheme(`  ${season.toUpperCase()} `)).toBe(season);
      expect(SEASONAL_THEME_REGISTRY[season].id).toBe(season);
    }
    expect(normalizeSeasonalTheme(null)).toBe('normal');
    expect(normalizeSeasonalTheme(undefined)).toBe('normal');
    expect(normalizeSeasonalTheme('')).toBe('normal');
    expect(normalizeSeasonalTheme('halloween')).toBe('normal');
  });

  it('normalizes local seasonal effects preference with default enabled', () => {
    expect(normalizeSeasonalEffectsEnabled(undefined)).toBe(true);
    expect(normalizeSeasonalEffectsEnabled(null)).toBe(true);
    expect(normalizeSeasonalEffectsEnabled(true)).toBe(true);
    expect(normalizeSeasonalEffectsEnabled('true')).toBe(true);
    expect(normalizeSeasonalEffectsEnabled(false)).toBe(false);
    expect(normalizeSeasonalEffectsEnabled('false')).toBe(false);
    expect(normalizeSeasonalEffectsEnabled('off')).toBe(false);
    expect(normalizeSeasonalEffectsEnabled('0')).toBe(false);
  });

  it('preserves normal staff and guest tokens by exact identity', () => {
    expect(resolveStaffTokens('dark', 'normal')).toBe(darkTokens);
    expect(resolveStaffTokens('light', 'normal')).toBe(lightTokens);
    expect(resolveGuestTokens('dark', 'normal')).toBe(guestDarkTokens);
    expect(resolveGuestTokens('light', 'normal')).toBe(guestLightTokens);

    const normalBrand = resolveGuestBrandAccent('normal');
    expect(normalBrand.bg).toBe(GUEST_BRAND.bg);
    expect(normalBrand.accent).toBe(GUEST_BRAND.accent);
    expect(normalBrand.accentText).toBe(GUEST_BRAND.accentText);
  });

  it('sets MUI palette.mode correctly for every seasonal light and dark theme', () => {
    for (const season of SEASONAL_THEMES) {
      expect(createAppTheme('light', season).palette.mode).toBe('light');
      expect(createAppTheme('dark', season).palette.mode).toBe('dark');
      expect(createGuestPortalTheme('light', season).palette.mode).toBe('light');
      expect(createGuestPortalTheme('dark', season).palette.mode).toBe('dark');
    }
  });

  it('meets WCAG AA (>= 4.5:1) contrast across every seasonal staff and guest palette', () => {
    for (const season of SEASONAL_THEMES) {
      for (const mode of ['light', 'dark'] as const) {
        const staff = resolveStaffTokens(mode, season);
        const worstStaffSurface = mode === 'dark' ? staff.surfaces.overlay : staff.surfaces.app;
        expect(contrastRatio(staff.text.primary, worstStaffSurface)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(staff.text.secondary, worstStaffSurface)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(staff.text.muted, worstStaffSurface)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(staff.primary.contrastText, staff.primary.main)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(staff.primary.onSurface, staff.surfaces.base)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(staff.primary.onSurface, staff.surfaces.overlay)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(staff.secondary.contrastText, staff.secondary.main)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(staff.text.primary, staff.chart.tooltipBg)).toBeGreaterThanOrEqual(4.5);
        if (mode === 'dark') {
          expect(contrastRatio(staff.status.danger.fg, worstStaffSurface)).toBeGreaterThanOrEqual(4.5);
          expect(contrastRatio(staff.status.violet.fg, worstStaffSurface)).toBeGreaterThanOrEqual(4.5);
          expect(contrastRatio(staff.status.orange.fg, worstStaffSurface)).toBeGreaterThanOrEqual(4.5);
          expect(contrastRatio(staff.status.neutral.fg, worstStaffSurface)).toBeGreaterThanOrEqual(4.5);
        }

        const guest = resolveGuestTokens(mode, season);
        const worstGuestSurface = mode === 'dark' ? guest.surfaces.overlay : guest.surfaces.app;
        expect(contrastRatio(guest.text.primary, worstGuestSurface)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(guest.text.secondary, worstGuestSurface)).toBeGreaterThanOrEqual(4.5);
        if (mode === 'dark' && season !== 'normal') {
          expect(contrastRatio(guest.text.muted, worstGuestSurface)).toBeGreaterThanOrEqual(4.5);
        }
        expect(contrastRatio(guest.text.primary, guest.chart.tooltipBg)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(guest.primary.contrastText, guest.primary.main)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(guest.primary.onSurface, guest.surfaces.base)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(guest.primary.onSurface, guest.surfaces.overlay)).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(guest.secondary.contrastText, guest.secondary.main)).toBeGreaterThanOrEqual(4.5);
      }

      const brand = resolveGuestBrandAccent(season);
      expect(contrastRatio(brand.text, brand.bg)).toBeGreaterThanOrEqual(4.5);
      expect(contrastRatio(brand.accentText, brand.accent)).toBeGreaterThanOrEqual(4.5);
    }
  });

  it('normalizes surface scopes, effect intensity, and promo banner config', () => {
    expect(SEASONAL_THEMES).toContain('new_year');
    expect(SEASONAL_THEMES).toContain('merdeka');
    expect(normalizeSeasonalSurfaces(null)).toEqual(DEFAULT_SEASONAL_SURFACES);
    expect(normalizeSeasonalSurfaces(JSON.stringify({ staff_pms: false }))).toEqual({
      ...DEFAULT_SEASONAL_SURFACES,
      staff_pms: false,
    });
    expect(normalizeSeasonalIntensity(' festive ')).toBe('festive');
    expect(normalizeSeasonalIntensity('ultra')).toBe(DEFAULT_SEASONAL_INTENSITY);
    expect(normalizeSeasonalPromoBanner(null)).toEqual(DEFAULT_SEASONAL_PROMO_BANNER);
    expect(
      normalizeSeasonalPromoBanner(
        JSON.stringify({ enabled: true, promo_code: '  raya26  ', custom_message: '  Selamat ' }),
      ),
    ).toEqual({
      enabled: true,
      promo_code: 'RAYA26',
      custom_message: 'Selamat',
      cta_label: '',
    });
  });

  it('keeps PaperIsland pinned to normal light palette under every seasonal theme', () => {
    function PaperProbe() {
      const theme = useTheme();
      return React.createElement('span', {
        'data-testid': 'paper-probe',
        'data-mode': theme.palette.mode,
        'data-primary': theme.palette.primary.main,
      });
    }

    const normalPrimary = createAppTheme('light', 'normal').palette.primary.main;
    try {
      for (const season of SEASONAL_THEMES) {
        render(
          React.createElement(
            ThemeProvider,
            { theme: createAppTheme('dark', season) },
            React.createElement(
              PaperIsland,
              null,
              React.createElement(PaperProbe),
            ),
          ),
        );
        const probe = screen.getByTestId('paper-probe');
        expect(probe.getAttribute('data-mode')).toBe('light');
        expect(probe.getAttribute('data-primary')).toBe(normalPrimary);
        cleanup();
      }
    } finally {
      cleanup();
    }
  });
});
