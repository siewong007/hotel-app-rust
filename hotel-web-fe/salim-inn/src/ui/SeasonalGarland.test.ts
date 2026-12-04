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

    for (const season of ['christmas', 'hari_raya', 'chinese_new_year', 'deepavali'] as const) {
      ctrl.setSeason(season, false);
      expect(garland.hidden).toBe(false);
      expect(garland.dataset.season).toBe(season);
      expect(garland.querySelector('svg')).toBeTruthy();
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
  });
});
