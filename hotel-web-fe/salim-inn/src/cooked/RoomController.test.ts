import { describe, expect, it } from 'vitest';
import { RoomController } from './RoomController';
import { mat4Identity } from '../math/math';

describe('RoomController (cooked 5-room state machine)', () => {
  it('transitions across all five layouts cleanly and activates only layout items', () => {
    const ctrl = new RoomController(mat4Identity(), [10, 4, 0], 4.2, -0.08, 'DLX');
    expect(ctrl.code).toBe('DLX');
    expect(ctrl.transitioning).toBe(false);
    expect(ctrl.isTagVisible('roomShutter')).toBe(false);
    expect(ctrl.isTagVisible('roomCurtainRail:navy')).toBe(true);
    expect(ctrl.isTagVisible('roomCurtainRail:sage')).toBe(false);
    expect(ctrl.bedCentre()).not.toBeNull();

    // Switch to Family Suite (no window -> shutter closes, sage curtains, different beds)
    ctrl.select('FS', false);
    expect(ctrl.code).toBe('FS');
    expect(ctrl.transitioning).toBe(true);
    for (let i = 0; i < 60; i++) ctrl.update(1 / 60);
    expect(ctrl.transitioning).toBe(false);
    expect(ctrl.isTagVisible('roomShutter')).toBe(true);
    expect(ctrl.isTagVisible('roomCurtainRail:sage')).toBe(true);
    expect(ctrl.currentWidth).toBeCloseTo(ctrl.layouts.FS.width, 4);

    // Cutaway from Family Room corridor position hides corridor wall & ensuite
    ctrl.select('FR', true);
    ctrl.cutawayFor({ x: -6.837, y: 1.95, z: -8.033 });
    expect(ctrl.corridorWallVisible).toBe(false);
    expect(ctrl.isTagVisible('roomBath')).toBe(false);
    ctrl.cutawayFor(null);
    expect(ctrl.corridorWallVisible).toBe(true);
    expect(ctrl.isTagVisible('roomBath')).toBe(true);
  });
});
