import type { Look } from '../atmosphere';
import type { Season, SeasonIntensity } from '../atmosphere/season';
import type { Trading } from '../atmosphere/hours';
import type { RoomCode } from '../config/site';
import type { Tier } from '../config/quality';
import type { Vec3Like } from '../math/math';
import type { FrameKey } from '../experience/FrameKey';
import type { CookedCameraChapter } from '../cooked/types';

export interface EngineCameraState {
  position: Vec3Like;
  target: Vec3Like;
  rollRad: number;
  principalX: number;
  principalY: number;
  scaleK: number;
  near: number;
  far: number;
  focusDistance: number;
}

export interface EngineStats {
  backend: 'webgpu' | 'webgl2' | 'cinema' | 'splat';
  calls: number;
  triangles: number;
  programs: number;
  textures: number;
  gpuMs?: number;
  spzBackend?: 'wasm-simd' | 'js';
  spzDecodeMs?: number;
}

export interface FilmEngine {
  readonly backend: 'webgpu' | 'webgl2' | 'cinema' | 'splat';
  init(
    canvas: HTMLCanvasElement,
    tier: Tier,
    dpr: number,
    width: number,
    height: number,
    onStep: (label: string, fraction: number) => Promise<void>,
  ): Promise<void>;
  loadInterior(onUrgent: () => boolean): Promise<void>;
  warmDeferredInterior(): Promise<void>;
  resize(tier: Tier, dpr: number, width: number, height: number): void;
  applyTier(tier: Tier, dpr: number): void;

  setAtmosphere(target: Look, snap?: boolean): void;
  setTrading(target: Trading, snap?: boolean): void;
  setSeason(season: Season, effectsEnabled: boolean, intensity: SeasonIntensity): void;
  triggerSeasonalBurst(ndcX: number, ndcY: number): boolean;
  setDuskOverride(v: number | null): void;

  selectRoom(code: RoomCode, instant?: boolean): void;
  getRoomCode(): RoomCode;
  isRoomTransitioning(): boolean;
  isRoomWindowed(): boolean;
  getRoomCurrentWidth(): number;
  getRoomBedCentre(): Vec3Like | null;
  getRoomWorldMatrix(): Float32Array;
  cutawayRoomFor(localPos: Vec3Like | null): void;

  update(
    p: number,
    dt: number,
    cam: EngineCameraState,
    tier: Tier,
    exposure: number,
    dofWeight: number,
    gradeSplit: number,
  ): void;
  render(dt: number, settled: boolean): void;

  getPlaceAnchor(name: string): Vec3Like | null;
  getHotspotCentroids(): Record<'hotel' | 'groceries' | 'food' | 'health' | 'services', Vec3Like>;
  getWalkRingRadii(): readonly number[];
  getRoomSubject(p: number): Vec3Like | null;
  getExposureScale(): number;
  getLookState(): Readonly<Look>;
  getDownlightCount(): number;
  getCameraPath(): CookedCameraChapter[];
  getPoints(): { hotelCentre: Vec3Like; lobbyDoor: Vec3Like; pin: Vec3Like; guestBay: Vec3Like };
  getSalimFrameMatrix(): Float32Array;

  animating(): boolean;
  hasPendingEase(p: number): boolean;
  settleKey(key: FrameKey): void;
  bench(n: number): number;
  benchWall?(n: number): Promise<{ cpuMs: number; gpuWallMs: number }>;
  getStats(): EngineStats;
  dispose(): void;
}
