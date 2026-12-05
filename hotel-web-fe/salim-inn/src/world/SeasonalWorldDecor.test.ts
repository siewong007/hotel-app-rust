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

    for (const season of ['christmas', 'hari_raya', 'chinese_new_year', 'deepavali', 'new_year', 'merdeka'] as const) {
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

  it('triggers sky firework bursts on outdoor pointer clicks and scales with dusk luminance', () => {
    const decor = new SeasonalWorldDecor(1);
    const cam = new THREE.PerspectiveCamera(50, 1.5, 0.1, 1000);
    cam.position.set(0, 8, 28);
    cam.lookAt(0, 12, 0);
    cam.updateMatrixWorld();

    decor.setSeason('new_year', true);
    decor.update(0.016, 1, 0, 1);
    const dayPoints = decor.group.children[1] as THREE.Points<THREE.BufferGeometry, THREE.ShaderMaterial>;
    const dayIntensity = dayPoints.material.uniforms.uIntensity.value as number;

    decor.update(0.016, 1, 1, 1);
    const duskIntensity = dayPoints.material.uniforms.uIntensity.value as number;
    expect(duskIntensity).toBeGreaterThan(dayIntensity);

    const fw = decor.group.children[2] as THREE.Points<THREE.BufferGeometry, THREE.ShaderMaterial>;
    const beforeX = (fw.material.uniforms.uBurstCenters.value as THREE.Vector3[])[0].x;
    expect(decor.triggerBurstAt(0.25, 0.45, cam)).toBe(true);
    const afterX = (fw.material.uniforms.uBurstCenters.value as THREE.Vector3[])[0].x;
    expect(afterX).not.toBe(beforeX);

    decor.setSeason('normal', true);
    expect(decor.triggerBurstAt(0.25, 0.45, cam)).toBe(false);
  });
});
