import type { RoomCode } from '../config/site';

export interface RoomView {
  pos: [number, number, number];
  target: [number, number, number];
  vfov: number;
  aspect: number;
  roll: number;
  photo: string | null;
}

export const ROOM_VIEWS: Record<RoomCode, RoomView> = {
  DLX: { pos: [-1.878, 1.259, -3.936], target: [-9.92, -0.579, 1.716], vfov: 78.24, aspect: 0.75, roll: 3.56, photo: '/salim-inn/rooms/deluxe-king.jpg' },
  SUP: { pos: [-0.467, 1.36, -4.097], target: [-8.51, -0.863, 1.415], vfov: 61.55, aspect: 0.75, roll: -0.21, photo: '/salim-inn/rooms/superior-twin.jpg' },
  FR: { pos: [-6.837, 1.95, -8.033], target: [0.319, 0.48, -1.205], vfov: 22.06, aspect: 4 / 3, roll: 5.58, photo: '/salim-inn/rooms/family-room.jpg' },
  FS: { pos: [-2.398, 1.298, -4.208], target: [3.226, -1.986, 3.381], vfov: 79.56, aspect: 0.75, roll: 0.46, photo: '/salim-inn/rooms/family-suite-v2.jpg' },
  STDQ: { pos: [-2.05, 1.5, -4.45], target: [-0.76, 1.62, -0.35], vfov: 60, aspect: 4 / 3, roll: 0, photo: '/salim-inn/rooms/standard-queen-v3.jpg' },
};

import { transformPoint, type Vec3Like } from '../math/math';

export function viewToWorldLite(
  v: RoomView,
  roomWorldMatrix: ArrayLike<number>,
): { pos: Vec3Like; target: Vec3Like } {
  return {
    pos: transformPoint(roomWorldMatrix, v.pos[0], v.pos[1], v.pos[2]),
    target: transformPoint(roomWorldMatrix, v.target[0], v.target[1], v.target[2]),
  };
}
