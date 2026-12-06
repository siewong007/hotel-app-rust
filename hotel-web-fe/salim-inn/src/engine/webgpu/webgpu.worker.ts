/// <reference lib="webworker" />
import { WebGpuEngine, type WebGpuInitOpts } from './WebGpuEngine';
import { TIERS, type Tier } from '../../config/quality';
import type { Look } from '../../atmosphere';
import type { Trading } from '../../atmosphere/hours';
import type { Season, SeasonIntensity } from '../../atmosphere/season';
import type { RoomCode } from '../../config/site';
import type { Vec3Like } from '../../math/math';
import type { EngineCameraState, EngineStats } from '../FilmEngine';

export type WorkerCmd =
  | {
      type: 'init';
      id: number;
      canvas: OffscreenCanvas;
      tier: Tier;
      dpr: number;
      width: number;
      height: number;
      opts: WebGpuInitOpts;
    }
  | { type: 'loadInterior'; id: number }
  | { type: 'warmDeferredInterior'; id: number }
  | { type: 'resize'; tier: Tier; dpr: number; width: number; height: number }
  | { type: 'applyTier'; tier: Tier; dpr: number }
  | { type: 'setAtmosphere'; target: Look; snap: boolean }
  | { type: 'setTrading'; target: Trading; snap: boolean }
  | { type: 'setSeason'; season: Season; effectsEnabled: boolean; intensity: SeasonIntensity }
  | { type: 'setDuskOverride'; v: number | null }
  | { type: 'selectRoom'; code: RoomCode; instant: boolean }
  | { type: 'cutawayRoomFor'; localPos: Vec3Like | null }
  | {
      type: 'frame';
      f: Float32Array;
      settled: boolean;
    }
  | { type: 'bench'; id: number; n: number }
  | { type: 'dispose' };

export type WorkerReply =
  | { type: 'step'; label: string; fraction: number }
  | { type: 'ok'; id: number; data?: unknown }
  | { type: 'err'; id: number; message: string }
  | { type: 'stats'; stats: EngineStats; recycledFrame?: Float32Array }
  | { type: 'deviceLost'; message: string };

const engine = new WebGpuEngine();
let curTier: Tier = TIERS.high;
const workerCam: EngineCameraState = {
  position: { x: 0, y: 0, z: 0 },
  target: { x: 0, y: 0, z: 0 },
  rollRad: 0,
  principalX: 0,
  principalY: 0,
  scaleK: 1,
  near: 0.15,
  far: 2600,
  focusDistance: 10,
};
engine.onDeviceLost = (message) => {
  self.postMessage({ type: 'deviceLost', message } satisfies WorkerReply);
};

self.onmessage = async (ev: MessageEvent<WorkerCmd>) => {
  const msg = ev.data;
  try {
    switch (msg.type) {
      case 'init': {
        curTier = msg.tier;
        await engine.init(
          msg.canvas,
          msg.tier,
          msg.dpr,
          msg.width,
          msg.height,
          async (label, fraction) => {
            self.postMessage({ type: 'step', label, fraction } satisfies WorkerReply);
          },
          msg.opts,
        );
        self.postMessage({ type: 'ok', id: msg.id } satisfies WorkerReply);
        break;
      }
      case 'loadInterior': {
        await engine.loadInterior(() => true);
        self.postMessage({ type: 'ok', id: msg.id } satisfies WorkerReply);
        break;
      }
      case 'warmDeferredInterior': {
        await engine.warmDeferredInterior();
        self.postMessage({ type: 'ok', id: msg.id } satisfies WorkerReply);
        break;
      }
      case 'resize':
        curTier = msg.tier;
        engine.resize(msg.tier, msg.dpr, msg.width, msg.height);
        break;
      case 'applyTier':
        curTier = msg.tier;
        engine.applyTier(msg.tier, msg.dpr);
        break;
      case 'setAtmosphere':
        engine.setAtmosphere(msg.target, msg.snap);
        break;
      case 'setTrading':
        engine.setTrading(msg.target, msg.snap);
        break;
      case 'setSeason':
        engine.setSeason(msg.season, msg.effectsEnabled, msg.intensity);
        break;
      case 'setDuskOverride':
        engine.setDuskOverride(msg.v);
        break;
      case 'selectRoom':
        engine.selectRoom(msg.code, msg.instant);
        break;
      case 'cutawayRoomFor':
        engine.cutawayRoomFor(msg.localPos);
        break;
      case 'frame': {
        const f = msg.f;
        workerCam.position.x = f[2];
        workerCam.position.y = f[3];
        workerCam.position.z = f[4];
        workerCam.target.x = f[5];
        workerCam.target.y = f[6];
        workerCam.target.z = f[7];
        workerCam.rollRad = f[8];
        workerCam.principalX = f[9];
        workerCam.principalY = f[10];
        workerCam.scaleK = f[11];
        workerCam.near = f[12];
        workerCam.far = f[13];
        workerCam.focusDistance = f[14];
        engine.update(f[0], f[1], workerCam, curTier, f[15], f[16], f[17]);
        engine.render(f[1], msg.settled);
        self.postMessage(
          { type: 'stats', stats: engine.getStats(), recycledFrame: f } satisfies WorkerReply,
          [f.buffer],
        );
        break;
      }
      case 'bench': {
        const res = await engine.benchGpuWall(msg.n);
        self.postMessage({ type: 'ok', id: msg.id, data: res } satisfies WorkerReply);
        break;
      }
      case 'dispose':
        engine.dispose();
        self.close();
        break;
    }
  } catch (err) {
    if ('id' in msg && typeof msg.id === 'number') {
      self.postMessage({
        type: 'err',
        id: msg.id,
        message: err instanceof Error ? err.message : String(err),
      } satisfies WorkerReply);
    }
  }
};
