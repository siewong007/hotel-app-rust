import { transformPoint, type Vec3Like } from '../math/math';

/** Timeline span over which the showcase room's door swings open (ch. 6). */
export const DOOR_OPEN: readonly [number, number] = [0.7926, 0.803];

/** Visibility chapter spans per zone (measured). */
export const ZONE_SEEN: Record<string, readonly [number, number][]> = {
  ground: [[0, 0.5725], [0.79, 1]],
  roads: [[0, 0.5625], [0.79, 1]],
  'farley-blocks': [[0, 0.5725], [0.895, 1]],
  mart: [[0, 0.5325], [0.9, 1]],
  parking: [[0, 0.6], [0.8875, 1]],
  'far-field': [[0, 0.5525], [0.79, 1]],
  'street-lights': [[0, 0.5525], [0.8, 1]],
  trees: [[0, 0.6], [0.79, 1]],
  lobby: [[0.46, 0.765]],
  corridor: [[0.5125, 0.63], [0.7225, 0.8075]],
  room: [[0.46, 0.56], [0.78, 0.97]],
};

export function seenAt(spans: readonly [number, number][], p: number): boolean {
  for (let i = 0; i < spans.length; i++) {
    const [a, b] = spans[i];
    if (p >= a && p <= b) return true;
  }
  return false;
}

/** Dusk progression keyframes across the film. */
export const DUSK_KEYS: readonly [number, number][] = [
  [0, 0.06],
  [0.35, 0.3],
  [0.48, 0.52],
  [0.58, 0.6],
  [0.9, 0.72],
  [1, 0.84],
];

export function duskAt(p: number): number {
  for (let i = 0; i < DUSK_KEYS.length - 1; i++) {
    const [a, va] = DUSK_KEYS[i];
    const [b, vb] = DUSK_KEYS[i + 1];
    if (p <= b) {
      const t = Math.max(0, Math.min(1, (p - a) / (b - a)));
      const s = t * t * (3 - 2 * t);
      return va + (vb - va) * s;
    }
  }
  return DUSK_KEYS[DUSK_KEYS.length - 1][1];
}

/** Yields back to the browser event loop so loading progress bars stay responsive. */
export const yieldToMain = (): Promise<void> => new Promise((r) => {
  if (typeof MessageChannel !== 'undefined') {
    const ch = new MessageChannel();
    ch.port1.onmessage = () => r();
    ch.port2.postMessage(null);
  } else {
    setTimeout(r, 0);
  }
});

export const OPEN_LIGHT = { shops: 0.8, upper: 0.45, lobby: 0.9, rooms: 0.5 } as const;
export const CLOSED_DUSK = 0.2;
export const ROOM_FAR = 30;
export const CLOUD_ALT = 1100;

export const SEASONAL_MOOD_RGB: Record<
  'christmas' | 'hari_raya' | 'chinese_new_year' | 'deepavali' | 'new_year' | 'merdeka',
  { fog: [number, number, number]; sky: [number, number, number]; ground: [number, number, number]; blend: number }
> = {
  christmas: { fog: hexToRgb(0x162a42), sky: hexToRgb(0x6da6d4), ground: hexToRgb(0x28384a), blend: 0.16 },
  hari_raya: { fog: hexToRgb(0x0f2a20), sky: hexToRgb(0x52a882), ground: hexToRgb(0x3a3220), blend: 0.16 },
  chinese_new_year: { fog: hexToRgb(0x2b1216), sky: hexToRgb(0xd17e58), ground: hexToRgb(0x4a261e), blend: 0.16 },
  deepavali: { fog: hexToRgb(0x211232), sky: hexToRgb(0xa674cc), ground: hexToRgb(0x4a3220), blend: 0.16 },
  new_year: { fog: hexToRgb(0x111521), sky: hexToRgb(0x8fa3cf), ground: hexToRgb(0x3a3220), blend: 0.16 },
  merdeka: { fog: hexToRgb(0x101c3a), sky: hexToRgb(0x6b96e8), ground: hexToRgb(0x2c3248), blend: 0.16 },
};

export const SUN_AZIMUTH_DEG = 262;
export const SKY_SUN_ELEVATION_DEG = 2.2;
export const LIGHT_ELEVATION_DEG = 19;

export const LOOK_CONSTANTS = {
  sunI: [5.0, 2.5],
  sunG: [0.75, 0.53],
  sunB: [0.47, 0.27],
  sunEl: [LIGHT_ELEVATION_DEG, 6.5],
  hemiI: [1.05, 0.58],
  hemiSky: [
    [0.64, 0.71, 0.9],
    [0.43, 0.49, 0.8],
  ],
  hemiGround: [0x6e563c, 0x44383a],
  skyI: [1.0, 0.55],
  envI: [0.8, 0.46],
  fog: [
    [0.36, 0.32, 0.38],
    [0.2, 0.19, 0.27],
  ],
} as const;

export function computeSunDirection(azimuthDeg: number, elevationDeg: number): Vec3Like {
  const az = (azimuthDeg * Math.PI) / 180;
  const el = (elevationDeg * Math.PI) / 180;
  const x = Math.sin(az) * Math.cos(el);
  const y = Math.sin(el);
  const z = -Math.cos(az) * Math.cos(el);
  const len = Math.hypot(x, y, z) || 1;
  return { x: x / len, y: y / len, z: z / len };
}

export function hexToRgb(hex: number): [number, number, number] {
  return [((hex >> 16) & 0xff) / 255, ((hex >> 8) & 0xff) / 255, (hex & 0xff) / 255];
}

export function transformVec3(mat: ArrayLike<number>, x: number, y: number, z: number): Vec3Like {
  return transformPoint(mat, x, y, z);
}
