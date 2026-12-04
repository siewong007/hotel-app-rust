import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { SeasonalWorldDecor } from './SeasonalWorldDecor';

describe('SeasonalWorldDecor', () => {
  it('contains zero THREE.Mesh children so PVS signatures stay unchanged', () => {
    const decor = new SeasonalWorldDecor(1);
    let meshCount = 0;
    decor.group.traverse((obj) => {
      if ((obj as THREE.Mesh).isMesh) meshCount++;
    });
    expect(meshCount).toBe(0);
    expect(decor.group.visible).toBe(false);
  });

  it('activates only for non-normal enabled seasons outdoors on non-zero density', () => {
    const decor = new SeasonalWorldDecor(1);

    for (const season of ['christmas', 'hari_raya', 'chinese_new_year', 'deepavali'] as const) {
      decor.setSeason(season, true);
      decor.update(0.016, 1, 0.8);
      expect(decor.group.visible).toBe(true);
      expect(decor.isAnimating()).toBe(true);
    }

    // Muted effects
    decor.setSeason('christmas', false);
    decor.update(0.016, 1, 0.8);
    expect(decor.group.visible).toBe(false);
    expect(decor.isAnimating()).toBe(false);

    // Normal season
    decor.setSeason('normal', true);
    decor.update(0.016, 1, 0.8);
    expect(decor.group.visible).toBe(false);

    // Indoors hides outdoor facade/sky decor
    decor.setSeason('deepavali', true);
    decor.update(0.016, 0, 0.8);
    expect(decor.group.visible).toBe(false);

    // Tier dropped to low disables decor
    decor.enabled = false;
    decor.update(0.016, 1, 0.8);
    expect(decor.group.visible).toBe(false);
  });

  it('stays hidden when constructed with densityScale = 0 (reduced motion / low tier)', () => {
    const decor = new SeasonalWorldDecor(0);
    decor.setSeason('christmas', true);
    decor.update(0.016, 1, 0.8);
    expect(decor.group.visible).toBe(false);
    expect(decor.isAnimating()).toBe(false);
  });
});
