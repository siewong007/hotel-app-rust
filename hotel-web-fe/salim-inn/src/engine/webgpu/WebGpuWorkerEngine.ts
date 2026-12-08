import type { WorkerCmd, WorkerReply } from './webgpu.worker';
import type { Tier } from '../../config/quality';
import type { RoomCode } from '../../config/site';
import { NO_WEATHER, type Look } from '../../atmosphere';
import { intensityScaleFor, SEASONS, type Season, type SeasonIntensity } from '../../atmosphere/season';
import type { Trading } from '../../atmosphere/hours';
import { RoomController } from '../../cooked/RoomController';
import {
  CLOUD_ALT,
  DOOR_OPEN,
  LOOK_CONSTANTS,
  ROOM_FAR,
} from '../../cooked/constants';
import { clamp, smoothstep, v3DistSq, type Vec3Like } from '../../math/math';
import { RING_MINUTES, ringRadius } from '../../data/neighbourhood';
import { sceneEdits, type FrameKey } from '../../experience/FrameKey';
import type { CookedCameraChapter, CookedManifest } from '../../cooked/types';
import type { EngineCameraState, EngineStats, FilmEngine } from '../FilmEngine';

const LOOK_KEYS = Object.keys(NO_WEATHER) as (keyof Look)[];
const TRADE_KEYS: (keyof Trading)[] = ['hotel', 'mart', 'shops'];
const ramp = (p: number, a: number, b: number) => smoothstep(p, a, b);

export class WebGpuWorkerEngine implements FilmEngine {
  readonly backend = 'webgpu' as const;

  private worker!: Worker;
  private nextId = 1;
  private pending = new Map<number, { resolve: (v: unknown) => void; reject: (e: Error) => void }>();
  private onStepCb: ((label: string, fraction: number) => Promise<void>) | null = null;

  private manifest!: CookedManifest;
  private look: Look = { ...NO_WEATHER };
  private lookTarget: Look = { ...NO_WEATHER };
  private trading: Trading = { hotel: 1, mart: 1, shops: 1 };
  private tradingTarget: Trading = { hotel: 1, mart: 1, shops: 1 };
  private activeSeason: Season = 'normal';
  private seasonEffects = true;
  private seasonIntensity: SeasonIntensity = 'standard';
  private downOn = 0;
  private downlightCount = 18;
  private interiorReady = false;
  private initialRoomCode: RoomCode = 'DLX';
  private roomController!: RoomController;
  private roomCentrePos: Vec3Like = { x: 0, y: 0, z: 0 };
  private salimFrameMat = new Float32Array(16);
  private walkRadii = [0, 0, 0];
  private cloudsVisible = false;
  private rainActive = false;
  private seasonalActive = false;
  private lastBenchMs = 0.5;
  private frameInFlight = false;
  private queuedFrame: Extract<WorkerCmd, { type: 'frame' }> | null = null;
  private lastStats: EngineStats = {
    backend: 'webgpu',
    calls: 0,
    triangles: 0,
    programs: 12,
    textures: 0,
  };
  private frameF32 = new Float32Array(18);
  private framePool: Float32Array[] = [new Float32Array(18), new Float32Array(18)];
  private hasPendingFrame = false;

  onDeviceLost: ((msg: string) => void) | null = null;

  private call<T = unknown>(msg: WorkerCmd, transfer?: Transferable[]): Promise<T> {
    return new Promise((resolve, reject) => {
      const id = (msg as { id: number }).id;
      this.pending.set(id, { resolve: resolve as (v: unknown) => void, reject });
      if (transfer) this.worker.postMessage(msg, transfer);
      else this.worker.postMessage(msg);
    });
  }

  async init(
    canvas: HTMLCanvasElement,
    tier: Tier,
    dpr: number,
    width: number,
    height: number,
    onStep: (label: string, fraction: number) => Promise<void>,
  ): Promise<void> {
    if (typeof Worker === 'undefined' || typeof canvas.transferControlToOffscreen !== 'function') {
      throw new Error('OffscreenCanvas Worker unsupported');
    }
    this.onStepCb = onStep;

    const manRes = await fetch('/salim-inn/cooked/manifest.json');
    if (!manRes.ok) throw new Error(`Manifest fetch failed: ${manRes.status}`);
    this.manifest = (await manRes.json()) as CookedManifest;
    this.downlightCount = this.manifest.downlightWash.positions.length;
    this.salimFrameMat.set(this.manifest.salimFrame.matrix);
    this.roomCentrePos = {
      x: this.salimFrameMat[0] * this.manifest.rooms.roomOrigin[0] + this.salimFrameMat[4] * this.manifest.rooms.roomOrigin[1] + this.salimFrameMat[8] * this.manifest.rooms.roomOrigin[2] + this.salimFrameMat[12],
      y: this.salimFrameMat[1] * this.manifest.rooms.roomOrigin[0] + this.salimFrameMat[5] * this.manifest.rooms.roomOrigin[1] + this.salimFrameMat[9] * this.manifest.rooms.roomOrigin[2] + this.salimFrameMat[13],
      z: this.salimFrameMat[2] * this.manifest.rooms.roomOrigin[0] + this.salimFrameMat[6] * this.manifest.rooms.roomOrigin[1] + this.salimFrameMat[10] * this.manifest.rooms.roomOrigin[2] + this.salimFrameMat[14],
    };

    const offscreen = canvas.transferControlToOffscreen();
    this.worker = new Worker(new URL('./webgpu.worker.ts', import.meta.url), { type: 'module' });
    const failWorker = (reason: string) => {
      this.frameInFlight = false;
      this.queuedFrame = null;
      for (const [, p] of this.pending) p.reject(new Error(reason));
      this.pending.clear();
      this.onDeviceLost?.(reason);
    };
    this.worker.onerror = (ev) => {
      failWorker(`WebGPU worker error: ${ev.message || 'unknown error'}`);
    };
    this.worker.onmessageerror = () => {
      failWorker('WebGPU worker message deserialization failed');
    };
    this.worker.onmessage = (ev: MessageEvent<WorkerReply>) => {
      const m = ev.data;
      if (m.type === 'step') {
        void this.onStepCb?.(m.label, m.fraction);
      } else if (m.type === 'stats') {
        this.lastStats = m.stats;
        if (m.recycledFrame && this.framePool.length < 4) {
          this.framePool.push(m.recycledFrame);
        }
        if (this.queuedFrame) {
          const next = this.queuedFrame;
          this.queuedFrame = null;
          this.worker.postMessage(next, [next.f.buffer]);
        } else {
          this.frameInFlight = false;
        }
      } else if (m.type === 'deviceLost') {
        this.onDeviceLost?.(m.message);
      } else if (m.type === 'ok') {
        const p = this.pending.get(m.id);
        this.pending.delete(m.id);
        p?.resolve(m.data);
      } else if (m.type === 'err') {
        const p = this.pending.get(m.id);
        this.pending.delete(m.id);
        p?.reject(new Error(m.message));
      }
    };

    const params = new URLSearchParams(location.search);
    const reducedMotion = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
    const initId = this.nextId++;
    await this.call(
      {
        type: 'init',
        id: initId,
        canvas: offscreen,
        tier,
        dpr,
        width,
        height,
        opts: {
          reducedMotion,
          post: params.get('post') !== '0',
          dof: params.has('dof') ? params.get('dof') !== '0' : tier.dof,
          sharpen: params.get('sharpen') !== '0',
          grain: params.get('grain') !== '0',
        },
      },
      [offscreen],
    );
  }

  async loadInterior(_onUrgent: () => boolean): Promise<void> {
    if (this.interiorReady) return;
    this.roomController = new RoomController(
      this.manifest.salimFrame.matrix,
      this.manifest.rooms.roomOrigin,
      this.manifest.rooms.railBase,
      this.manifest.rooms.railX1,
      this.initialRoomCode,
    );
    await this.call({ type: 'loadInterior', id: this.nextId++ });
    this.interiorReady = true;
    sceneEdits.bump();
  }

  async warmDeferredInterior(): Promise<void> {
    await this.call({ type: 'warmDeferredInterior', id: this.nextId++ });
  }

  resize(tier: Tier, dpr: number, width: number, height: number): void {
    this.worker.postMessage({ type: 'resize', tier, dpr, width, height } satisfies WorkerCmd);
    sceneEdits.bump();
  }

  applyTier(tier: Tier, dpr: number): void {
    this.worker.postMessage({ type: 'applyTier', tier, dpr } satisfies WorkerCmd);
    sceneEdits.bump();
  }

  setAtmosphere(target: Look, snap = false): void {
    Object.assign(this.lookTarget, target);
    if (snap) Object.assign(this.look, target);
    this.worker.postMessage({ type: 'setAtmosphere', target, snap } satisfies WorkerCmd);
    if (snap) sceneEdits.bump();
  }

  setTrading(target: Trading, snap = false): void {
    Object.assign(this.tradingTarget, target);
    if (snap) Object.assign(this.trading, target);
    this.worker.postMessage({ type: 'setTrading', target, snap } satisfies WorkerCmd);
    if (snap) sceneEdits.bump();
  }

  setSeason(season: Season, effectsEnabled: boolean, intensity: SeasonIntensity): void {
    this.activeSeason = season;
    this.seasonEffects = effectsEnabled;
    this.seasonIntensity = intensity;
    this.worker.postMessage({ type: 'setSeason', season, effectsEnabled, intensity } satisfies WorkerCmd);
    sceneEdits.bump();
  }

  triggerSeasonalBurst(_ndcX: number, _ndcY: number): boolean {
    // WebGPU path renders minimalist ambient particles without click firework bursts.
    return false;
  }

  setDuskOverride(v: number | null): void {
    this.worker.postMessage({ type: 'setDuskOverride', v } satisfies WorkerCmd);
    sceneEdits.bump();
  }

  selectRoom(code: RoomCode, instant = false): void {
    this.initialRoomCode = code;
    this.roomController?.select(code, instant);
    this.worker.postMessage({ type: 'selectRoom', code, instant } satisfies WorkerCmd);
  }

  getRoomCode(): RoomCode {
    return this.roomController?.code ?? this.initialRoomCode;
  }

  isRoomTransitioning(): boolean {
    return this.roomController?.transitioning ?? false;
  }

  isRoomWindowed(): boolean {
    return this.roomController?.current.window ?? true;
  }

  getRoomCurrentWidth(): number {
    return this.roomController?.currentWidth ?? 3.6;
  }

  getRoomBedCentre(): Vec3Like | null {
    return this.roomController?.bedCentre() ?? null;
  }

  getRoomWorldMatrix(): Float32Array {
    return this.roomController?.roomWorldMatrix ?? new Float32Array(this.manifest?.salimFrame.matrix ?? 16);
  }

  cutawayRoomFor(localPos: Vec3Like | null): void {
    this.roomController?.cutawayFor(localPos);
    this.worker.postMessage({ type: 'cutawayRoomFor', localPos } satisfies WorkerCmd);
  }

  update(
    p: number,
    dt: number,
    cam: EngineCameraState,
    tier: Tier,
    exposure: number,
    dofWeight: number,
    gradeSplit: number,
  ): void {
    const ease = 1 - Math.exp(-dt / 0.9);
    for (const k of LOOK_KEYS) {
      this.look[k] += (this.lookTarget[k] - this.look[k]) * ease;
      if (Math.abs(this.lookTarget[k] - this.look[k]) < 1e-3) this.look[k] = this.lookTarget[k];
    }
    for (const k of TRADE_KEYS) {
      this.trading[k] += (this.tradingTarget[k] - this.trading[k]) * ease;
      if (Math.abs(this.tradingTarget[k] - this.trading[k]) < 1e-3) this.trading[k] = this.tradingTarget[k];
    }
    if (p > 0.49) this.downOn = Math.min(this.downlightCount + 1, this.downOn + dt / 0.04);
    else if (p < 0.47) this.downOn = 0;

    if (this.interiorReady) {
      this.roomController.update(dt);
      this.roomController.setDoor(ramp(p, DOOR_OPEN[0], DOOR_OPEN[1]) * (1 - ramp(p, 0.95, 0.96)));
      this.roomController.openCurtainsForExit(ramp(p, 0.874, 0.89));
      const street = p < 0.56 || p > 0.905;
      this.roomController.setStreetView(street);
      this.roomController.setFar(street && v3DistSq(cam.position, this.roomCentrePos) > ROOM_FAR * ROOM_FAR);
    }

    const grow = smoothstep(p, 0.9, 0.938);
    RING_MINUTES.forEach((m, i) => {
      const t = clamp(grow * 1.6 - i * 0.3, 0, 1);
      this.walkRadii[i] = ringRadius(m) * (1 - Math.pow(1 - t, 3));
    });

    const indoors = ramp(p, 0.556, 0.582) * (1 - ramp(p, 0.878, 0.9));
    const belowCloud = 1 - ramp(cam.position.y, CLOUD_ALT - 300, CLOUD_ALT - 50);
    const tierScale = tier.name === 'high' ? 1 : tier.name === 'medium' ? 0.65 : 0;
    const seasonAmt = this.activeSeason !== 'normal' && this.seasonEffects && tier.name !== 'low'
      ? (1 - indoors) * belowCloud * intensityScaleFor(this.seasonIntensity) * tierScale
      : 0;
    const cloudGap = Math.abs(cam.position.y - CLOUD_ALT);
    const cloudOp =
      cam.position.y > 300
        ? smoothstep(cloudGap, 60, 260) * smoothstep(cam.position.y, 300, 700)
        : 0;
    this.cloudsVisible =
      cloudOp > 0.002 &&
      (this.look.cloud > 0.01 || this.look.rain > 0.01 || this.look.storm > 0.01);
    this.rainActive = tier.name !== 'low' && this.look.rain * (1 - indoors) * belowCloud > 0.005;
    this.seasonalActive = seasonAmt > 0.01;

    const f = this.frameF32;
    f[0] = p;
    f[1] = dt;
    f[2] = cam.position.x;
    f[3] = cam.position.y;
    f[4] = cam.position.z;
    f[5] = cam.target.x;
    f[6] = cam.target.y;
    f[7] = cam.target.z;
    f[8] = cam.rollRad;
    f[9] = cam.principalX;
    f[10] = cam.principalY;
    f[11] = cam.scaleK;
    f[12] = cam.near;
    f[13] = cam.far;
    f[14] = cam.focusDistance;
    f[15] = exposure;
    f[16] = dofWeight;
    f[17] = gradeSplit;
    this.hasPendingFrame = true;
  }

  render(dt: number, settled: boolean): void {
    if (!this.hasPendingFrame) return;
    if (settled && this.lastStats.calls > 0) return;
    this.frameF32[1] = dt;
    const tx = this.framePool.pop() ?? new Float32Array(18);
    tx.set(this.frameF32);
    const cmd: Extract<WorkerCmd, { type: 'frame' }> = {
      type: 'frame',
      f: tx,
      settled,
    };
    if (this.frameInFlight) {
      if (this.queuedFrame && this.framePool.length < 4) {
        this.framePool.push(this.queuedFrame.f);
      }
      this.queuedFrame = cmd;
    } else {
      this.frameInFlight = true;
      this.worker.postMessage(cmd, [cmd.f.buffer]);
    }
  }

  getPlaceAnchor(name: string): Vec3Like | null {
    const p = this.manifest.placeAnchors[name];
    return p ? { x: p[0], y: p[1], z: p[2] } : null;
  }

  getHotspotCentroids(): Record<'hotel' | 'groceries' | 'food' | 'health' | 'services', Vec3Like> {
    const h = this.manifest.hotspotCentroids;
    return {
      hotel: { x: h.hotel[0], y: h.hotel[1], z: h.hotel[2] },
      groceries: { x: h.groceries[0], y: h.groceries[1], z: h.groceries[2] },
      food: { x: h.food[0], y: h.food[1], z: h.food[2] },
      health: { x: h.health[0], y: h.health[1], z: h.health[2] },
      services: { x: h.services[0], y: h.services[1], z: h.services[2] },
    };
  }

  getWalkRingRadii(): readonly number[] {
    return this.walkRadii;
  }

  getRoomSubject(p: number): Vec3Like | null {
    if (!this.interiorReady || p <= DOOR_OPEN[1] || p >= 0.9) return null;
    return this.roomController.bedCentre();
  }

  getExposureScale(): number {
    return 1 - 0.18 * this.look.day;
  }

  getLookState(): Readonly<Look> {
    return this.look;
  }

  getDownlightCount(): number {
    return this.downlightCount;
  }

  getCameraPath(): CookedCameraChapter[] {
    return this.manifest.cameraPath ?? [];
  }

  getPoints(): { hotelCentre: Vec3Like; lobbyDoor: Vec3Like; pin: Vec3Like; guestBay: Vec3Like } {
    const p = this.manifest.points;
    return {
      hotelCentre: { x: p.hotelCentre[0], y: p.hotelCentre[1], z: p.hotelCentre[2] },
      lobbyDoor: { x: p.lobbyDoor[0], y: p.lobbyDoor[1], z: p.lobbyDoor[2] },
      pin: { x: p.pin[0], y: p.pin[1], z: p.pin[2] },
      guestBay: { x: p.guestBay[0], y: p.guestBay[1], z: p.guestBay[2] },
    };
  }

  getSalimFrameMatrix(): Float32Array {
    return new Float32Array(this.salimFrameMat);
  }

  animating(): boolean {
    return (
      this.cloudsVisible ||
      this.rainActive ||
      this.seasonalActive ||
      this.roomController?.transitioning === true
    );
  }

  hasPendingEase(p: number): boolean {
    for (const k of LOOK_KEYS) if (this.look[k] !== this.lookTarget[k]) return true;
    for (const k of TRADE_KEYS) if (this.trading[k] !== this.tradingTarget[k]) return true;
    if (p > 0.49 && this.downOn < this.downlightCount + 1) return true;
    return false;
  }

  settleKey(key: FrameKey): void {
    for (const k of LOOK_KEYS) key.add(this.look[k]);
    for (const k of TRADE_KEYS) key.add(this.trading[k]);
    key.add(SEASONS.indexOf(this.activeSeason)).add(this.seasonEffects ? 1 : 0).add(intensityScaleFor(this.seasonIntensity));
    key.add(this.downOn);
    void LOOK_CONSTANTS;
  }

  bench(n: number): number {
    void this.call<{ cpuMs: number; gpuWallMs: number }>({ type: 'bench', id: this.nextId++, n }).then((r) => {
      this.lastBenchMs = r.gpuWallMs;
    });
    return this.lastBenchMs;
  }

  async benchWall(n = 24): Promise<{ cpuMs: number; gpuWallMs: number }> {
    const res = await this.call<{ cpuMs: number; gpuWallMs: number }>({ type: 'bench', id: this.nextId++, n });
    this.lastBenchMs = res.gpuWallMs;
    return res;
  }

  getStats(): EngineStats {
    return this.lastStats;
  }

  dispose(): void {
    const w = this.worker;
    this.worker = null!;
    this.frameInFlight = false;
    this.queuedFrame = null;
    for (const [, p] of this.pending) {
      p.reject(new Error('WebGPU worker disposed'));
    }
    this.pending.clear();
    if (w) {
      try {
        w.postMessage({ type: 'dispose' } satisfies WorkerCmd);
      } catch {
        // Ignore postMessage failures during teardown
      }
      w.terminate();
    }
  }
}
