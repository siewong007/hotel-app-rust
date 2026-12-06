import { afterEach, describe, expect, it } from 'vitest';
import { SeasonController } from '../atmosphere/season';
import { mountSeasonalGarland } from './SeasonalGarland';

describe('SeasonalGarland', () => {
  afterEach(() => {
    document.body.innerHTML = '';
    delete document.documentElement.dataset.season;
    delete document.documentElement.dataset.seasonEffects;
  });

  it('stays hidden in normal season and mounts festive edge SVG markup when hot-swapped', () => {
    const ctrl = new SeasonController();
    const unmount = mountSeasonalGarland(ctrl);

    const garland = document.querySelector<HTMLElement>('.salim-season-garland')!;
    expect(garland).toBeTruthy();
    expect(garland.getAttribute('aria-hidden')).toBe('true');
    expect(garland.hidden).toBe(true);
    expect(garland.innerHTML).toBe('');

    for (const season of ['christmas', 'hari_raya', 'chinese_new_year', 'deepavali', 'new_year', 'merdeka'] as const) {
      ctrl.setSeason(season, false);
      expect(garland.hidden).toBe(false);
      expect(garland.dataset.season).toBe(season);
      expect(garland.querySelector('svg.salim-garland-top')).toBeTruthy();
      expect(garland.querySelector('.salim-garland-bulb')).toBeNull();
      expect(garland.querySelector('.salim-garland-corner')).toBeNull();
    }

    ctrl.setEffectsEnabled(false);
    expect(garland.hidden).toBe(true);
    expect(garland.innerHTML).toBe('');

    ctrl.setEffectsEnabled(true);
    expect(garland.hidden).toBe(false);

    ctrl.setSeason('normal', false);
    expect(garland.hidden).toBe(true);

    unmount();
    expect(document.querySelector('.salim-season-garland')).toBeNull();
    expect(document.querySelector('.salim-promo-pill')).toBeNull();
  });

  it('mounts a dismissible seasonal promo pill outside .topbar when enabled', () => {
    window.localStorage.setItem(
      'hotelSettings',
      JSON.stringify({
        seasonal_theme: 'new_year',
        seasonal_promo_banner: {
          enabled: true,
          custom_message: 'Countdown 2027',
          promo_code: 'NY2027',
          cta_label: 'Book Now',
        },
      }),
    );
    const ctrl = new SeasonController();
    const unmount = mountSeasonalGarland(ctrl);

    const pill = document.querySelector<HTMLElement>('.salim-promo-pill')!;
    expect(pill).toBeTruthy();
    expect(pill.hidden).toBe(false);
    expect(pill.textContent).toContain('Countdown 2027');
    expect(pill.textContent).toContain('NY2027');
    expect(
      pill.querySelector<HTMLAnchorElement>('.salim-promo-pill__cta')?.getAttribute('href'),
    ).toBe('/guest-portal?view=booking&promo=NY2027');

    pill.querySelector<HTMLButtonElement>('.salim-promo-pill__close')!.click();
    expect(pill.hidden).toBe(true);

    unmount();
    window.localStorage.clear();
  });
});
