// Camera views for the room configurator — one per type, matched to the
// owner's photo of that type so the "See the real room" toggle can lay the
// photo over the render (brief §3 ch. 6: "the owner's photo in a matched
// frame"). Poses are room-local metres (see roomLayouts.ts); vfov is the
// photo's vertical field of view, aspect its width / height, roll the tilt
// it was taken with.
//
// Solved in perf/calib (points-room-*.json) from pixel ↔ model
// correspondences; the fitted furniture positions were fed back into
// roomLayouts.ts:
//   DLX  2.9 px mean — headboard, art frame, wardrobe edges, bedside table, bed edge
//   SUP  0.7 px      — both headboards, art frame, table, wardrobe edge
//   FS   ~6 px       — headboard, mirror, desk, wall corner, divan corners
//   FR   2.8 px — a narrow (≈22° vertical) shot from beyond the modelled
//        room's far corner: the view is used as solved, with the walls between
//        the camera and the room cut away (RoomBuilder.cutawayFor)
//   STDQ no Standard Queen photo exists: guest-room.jpg is framed by eye
import * as THREE from 'three';
import { ROOM_VIEWS, type RoomView } from './roomViewsData';

export { ROOM_VIEWS, type RoomView };

/** Room-local → world, given the room group. */
export function viewToWorld(v: RoomView, room: THREE.Object3D): { pos: THREE.Vector3; target: THREE.Vector3 } {
  room.updateMatrixWorld(true);
  return {
    pos: new THREE.Vector3(...v.pos).applyMatrix4(room.matrixWorld),
    target: new THREE.Vector3(...v.target).applyMatrix4(room.matrixWorld),
  };
}
