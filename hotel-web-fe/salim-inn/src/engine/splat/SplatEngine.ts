import splatRenderWgsl from './splatRender.wgsl?raw';
import splatSortWgsl from './splatSort.wgsl?raw';
import { decompressGzip } from './spzDecode';
import { withSpzV2Scratch, type SpzDecodeBackend } from './spzWasm';
import { GPU_BUFFER_USAGE, GPU_TEXTURE_USAGE, WebGpuDevice, type CanvasLike } from '../webgpu/WebGpuDevice';
import type { WebGpuEngine } from '../webgpu/WebGpuEngine';
import type {
  GPUBindGroup,
  GPUBuffer,
  GPUComputePipeline,
  GPURenderPipeline,
  GPUTextureView,
} from '../../types/webgpu';
import type { Tier } from '../../config/quality';
import type { RoomCode } from '../../config/site';
import { NO_WEATHER, type Look } from '../../atmosphere';
import type { Trading } from '../../atmosphere/hours';
import { intensityScaleFor, SEASONS, type Season, type SeasonIntensity } from '../../atmosphere/season';
import { DOOR_OPEN } from '../../cooked/constants';
import { RoomController } from '../../cooked/RoomController';
import {
  clamp,
  mat4CameraWorld,
  mat4Invert,
  mat4PrincipalProjection,
  smoothstep,
  type Vec3Like,
} from '../../math/math';
import { RING_MINUTES, ringRadius } from '../../data/neighbourhood';
import { sceneEdits, type FrameKey } from '../../experience/FrameKey';
import { fetchArrayBufferWithProgress, KNOWN_ASSET_BYTES } from '../../utils/fetchProgress';
import type { CookedCameraChapter, CookedManifest } from '../../cooked/types';
import type { EngineCameraState, EngineStats, FilmEngine } from '../FilmEngine';

const LOOK_KEYS = Object.keys(NO_WEATHER) as (keyof Look)[];
const TRADE_KEYS: (keyof Trading)[] = ['hotel', 'mart', 'shops'];

export class SplatEngine implements FilmEngine {
  readonly backend = 'splat' as const;

  private canvas!: CanvasLike;
  private gpu!: WebGpuDevice;
  private manifest!: CookedManifest;
  private numSplats = 0;
  private numGroups = 1;
  private roomEngine: WebGpuEngine | null = null;
  private roomInitPromise: Promise<void> | null = null;
  private roomCtrl: RoomController | null = null;

  private tier!: Tier;
  private dpr = 1;
  private width = 1;
  private height = 1;
  private exposure = 0.86;
  private inRoom = false;
  private initialRoomCode: RoomCode = 'DLX';
  private interiorReady = false;

  private look: Look = { ...NO_WEATHER };
  private lookTarget: Look = { ...NO_WEATHER };
  private trading: Trading = { hotel: 1, mart: 1, shops: 1 };
  private tradingTarget: Trading = { hotel: 1, mart: 1, shops: 1 };
  private activeSeason: Season = 'normal';
  private seasonEffects = true;
  private seasonIntensity: SeasonIntensity = 'standard';
  private duskOverride: number | null = null;

  private salimFrameMat = new Float32Array(16);
  private walkRadii = [0, 0, 0];
  private downlightCount = 18;
  private downOn = 0;

  private splatsBuf!: GPUBuffer;
  private projBuf!: GPUBuffer;
  private keysA!: GPUBuffer;
  private keysB!: GPUBuffer;
  private valsA!: GPUBuffer;
  private valsB!: GPUBuffer;
  private histBuf!: GPUBuffer;
  private dynStateBuf!: GPUBuffer;
  private sortIndirectBuf!: GPUBuffer;
  private drawIndirectBuf!: GPUBuffer;
  private projUniformBuf!: GPUBuffer;
  private sortUniformBuf0!: GPUBuffer;
  private sortUniformBuf1!: GPUBuffer;
  private renUniformBuf!: GPUBuffer;

  private projUniformF32 = new Float32Array(40);
  private projUniformU32 = new Uint32Array(this.projUniformF32.buffer);
  private renUniformF32 = new Float32Array(16);

  private projPipe!: GPUComputePipeline;
  private buildPipe!: GPUComputePipeline;
  private histPipe!: GPUComputePipeline;
  private prefPipe!: GPUComputePipeline;
  private scatPipe!: GPUComputePipeline;
  private skyPipe!: GPURenderPipeline;
  private splatPipe!: GPURenderPipeline;

  private projBG!: GPUBindGroup;
  private buildBG!: GPUBindGroup;
  private histBG0!: GPUBindGroup;
  private prefBG0!: GPUBindGroup;
  private scatBG0!: GPUBindGroup;
  private histBG1!: GPUBindGroup;
  private prefBG1!: GPUBindGroup;
  private scatBG1!: GPUBindGroup;
  private skyBG!: GPUBindGroup;
  private splatBG!: GPUBindGroup;

  private lastSortPos: Vec3Like = { x: 1e9, y: 1e9, z: 1e9 };
  private lastSortDir: Vec3Like = { x: 0, y: 0, z: -1 };
  private curCamPos: Vec3Like = { x: 0, y: 0, z: 0 };
  private curCamDir: Vec3Like = { x: 0, y: 0, z: -1 };
  private lastSortW = 0;
  private lastSortH = 0;
  private sortDirty = true;

  private lastCalls = 0;
  private lastTriangles = 0;
  private hasDrawn = false;
  private spzDecodeBackend: SpzDecodeBackend = 'js';
  private spzDecodeMs = 0;

  onDeviceLost: ((msg: string) => void) | null = null;

  async init(
    canvas: CanvasLike,
    tier: Tier,
    dpr: number,
    width: number,
    height: number,
    onStep: (label: string, fraction: number) => Promise<void>,
  ): Promise<void> {
    this.canvas = canvas;
    this.tier = tier;
    this.dpr = dpr;
    this.width = Math.max(1, width);
    this.height = Math.max(1, height);

    const pxW = Math.max(1, Math.round(this.width * this.dpr));
    const pxH = Math.max(1, Math.round(this.height * this.dpr));

    this.gpu = await WebGpuDevice.create(canvas, pxW, pxH);
    this.gpu.onDeviceLost = (msg) => this.onDeviceLost?.(msg);

    await onStep('charting', 0.08);
    const [manRes, spzBuf] = await Promise.all([
      fetch('/salim-inn/cooked/manifest.json'),
      fetchArrayBufferWithProgress('/salim-inn/splats/salim-world.spz', {
        expectedBytes: KNOWN_ASSET_BYTES.splatSpz,
        onProgress: (_loaded, _total, frac) => {
          void onStep('world', 0.10 + frac * 0.58);
        },
      }),
    ]);
    if (!manRes.ok) {
      throw new Error(`Splat manifest fetch failed (${manRes.status})`);
    }
    this.manifest = (await manRes.json()) as CookedManifest;
    this.downlightCount = this.manifest.downlightWash.positions.length;
    this.salimFrameMat.set(this.manifest.salimFrame.matrix);

    await onStep('geometry', 0.72);
    const rawSpz = await decompressGzip(spzBuf);
    const dev = this.gpu.device;
    this.splatsBuf = await withSpzV2Scratch(rawSpz, ({ numPoints, packed, backend, decodeMs }) => {
      this.numSplats = numPoints;
      this.spzDecodeBackend = backend;
      this.spzDecodeMs = decodeMs;
      this.numGroups = Math.max(1, Math.ceil(this.numSplats / 256));
      return this.gpu.createBuffer(packed, GPU_BUFFER_USAGE.STORAGE, 'splats-in');
    });
    this.projBuf = dev.createBuffer({
      size: Math.max(48, this.numSplats * 48),
      usage: GPU_BUFFER_USAGE.STORAGE,
      label: 'splats-proj',
    });
    const kvBytes = Math.max(4, this.numSplats * 4);
    this.keysA = dev.createBuffer({ size: kvBytes, usage: GPU_BUFFER_USAGE.STORAGE, label: 'splat-keys-a' });
    this.keysB = dev.createBuffer({ size: kvBytes, usage: GPU_BUFFER_USAGE.STORAGE, label: 'splat-keys-b' });
    this.valsA = dev.createBuffer({ size: kvBytes, usage: GPU_BUFFER_USAGE.STORAGE, label: 'splat-vals-a' });
    this.valsB = dev.createBuffer({ size: kvBytes, usage: GPU_BUFFER_USAGE.STORAGE, label: 'splat-vals-b' });
    this.histBuf = dev.createBuffer({
      size: Math.max(1024, 256 * this.numGroups * 4),
      usage: GPU_BUFFER_USAGE.STORAGE,
      label: 'splat-hist',
    });
    this.dynStateBuf = dev.createBuffer({
      size: 16,
      usage: GPU_BUFFER_USAGE.STORAGE | GPU_BUFFER_USAGE.COPY_DST,
      label: 'splat-dyn-state',
    });
    this.sortIndirectBuf = this.gpu.createBuffer(
      new Uint32Array([this.numGroups, 1, 1, 0]),
      GPU_BUFFER_USAGE.STORAGE | GPU_BUFFER_USAGE.INDIRECT,
      'splat-sort-indirect',
    );
    this.drawIndirectBuf = this.gpu.createBuffer(
      new Uint32Array([6, 0, 0, 0]),
      GPU_BUFFER_USAGE.STORAGE | GPU_BUFFER_USAGE.INDIRECT,
      'splat-draw-indirect',
    );

    this.projUniformBuf = dev.createBuffer({
      size: 160,
      usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST,
      label: 'splat-proj-u',
    });
    this.sortUniformBuf0 = this.gpu.createBuffer(
      new Uint32Array([this.numSplats, this.numGroups, 0, 0]),
      GPU_BUFFER_USAGE.UNIFORM,
      'splat-sort-u0',
    );
    this.sortUniformBuf1 = this.gpu.createBuffer(
      new Uint32Array([this.numSplats, this.numGroups, 8, 0]),
      GPU_BUFFER_USAGE.UNIFORM,
      'splat-sort-u1',
    );
    this.renUniformBuf = dev.createBuffer({
      size: 64,
      usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST,
      label: 'splat-ren-u',
    });

    const sortMod = dev.createShaderModule({ code: splatSortWgsl, label: 'splat-sort' });
    const renMod = dev.createShaderModule({ code: splatRenderWgsl, label: 'splat-render' });

    this.projPipe = dev.createComputePipeline({
      label: 'splat-proj-pipe',
      layout: 'auto',
      compute: { module: sortMod, entryPoint: 'csProject' },
    });
    this.buildPipe = dev.createComputePipeline({
      label: 'splat-build-indirect-pipe',
      layout: 'auto',
      compute: { module: sortMod, entryPoint: 'csBuildIndirect' },
    });
    this.histPipe = dev.createComputePipeline({
      label: 'splat-hist-pipe',
      layout: 'auto',
      compute: { module: sortMod, entryPoint: 'csHistogram' },
    });
    this.prefPipe = dev.createComputePipeline({
      label: 'splat-pref-pipe',
      layout: 'auto',
      compute: { module: sortMod, entryPoint: 'csPrefix' },
    });
    this.scatPipe = dev.createComputePipeline({
      label: 'splat-scat-pipe',
      layout: 'auto',
      compute: { module: sortMod, entryPoint: 'csScatter' },
    });

    this.skyPipe = dev.createRenderPipeline({
      label: 'splat-sky-pipe',
      layout: 'auto',
      vertex: { module: renMod, entryPoint: 'vsSkySplat' },
      fragment: { module: renMod, entryPoint: 'fsSkySplat', targets: [{ format: this.gpu.format }] },
      primitive: { topology: 'triangle-list' },
    });
    this.splatPipe = dev.createRenderPipeline({
      label: 'splat-quad-pipe',
      layout: 'auto',
      vertex: { module: renMod, entryPoint: 'vsSplat' },
      fragment: {
        module: renMod,
        entryPoint: 'fsSplat',
        targets: [
          {
            format: this.gpu.format,
            blend: {
              color: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha', operation: 'add' },
              alpha: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha', operation: 'add' },
            },
          },
        ],
      },
      primitive: { topology: 'triangle-list' },
    });

    this.projBG = dev.createBindGroup({
      layout: this.projPipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.projUniformBuf } },
        { binding: 1, resource: { buffer: this.splatsBuf } },
        { binding: 2, resource: { buffer: this.projBuf } },
        { binding: 3, resource: { buffer: this.keysA } },
        { binding: 4, resource: { buffer: this.valsA } },
        { binding: 5, resource: { buffer: this.dynStateBuf } },
      ],
    });
    this.buildBG = dev.createBindGroup({
      layout: this.buildPipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.dynStateBuf } },
        { binding: 1, resource: { buffer: this.sortIndirectBuf } },
        { binding: 2, resource: { buffer: this.drawIndirectBuf } },
      ],
    });

    this.histBG0 = dev.createBindGroup({
      layout: this.histPipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.sortUniformBuf0 } },
        { binding: 1, resource: { buffer: this.keysA } },
        { binding: 2, resource: { buffer: this.histBuf } },
        { binding: 3, resource: { buffer: this.dynStateBuf } },
      ],
    });
    this.prefBG0 = dev.createBindGroup({
      layout: this.prefPipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.histBuf } },
        { binding: 1, resource: { buffer: this.dynStateBuf } },
      ],
    });
    this.scatBG0 = dev.createBindGroup({
      layout: this.scatPipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.sortUniformBuf0 } },
        { binding: 1, resource: { buffer: this.keysA } },
        { binding: 2, resource: { buffer: this.valsA } },
        { binding: 3, resource: { buffer: this.histBuf } },
        { binding: 4, resource: { buffer: this.keysB } },
        { binding: 5, resource: { buffer: this.valsB } },
        { binding: 6, resource: { buffer: this.dynStateBuf } },
      ],
    });

    this.histBG1 = dev.createBindGroup({
      layout: this.histPipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.sortUniformBuf1 } },
        { binding: 1, resource: { buffer: this.keysB } },
        { binding: 2, resource: { buffer: this.histBuf } },
        { binding: 3, resource: { buffer: this.dynStateBuf } },
      ],
    });
    this.prefBG1 = dev.createBindGroup({
      layout: this.prefPipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.histBuf } },
        { binding: 1, resource: { buffer: this.dynStateBuf } },
      ],
    });
    this.scatBG1 = dev.createBindGroup({
      layout: this.scatPipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.sortUniformBuf1 } },
        { binding: 1, resource: { buffer: this.keysB } },
        { binding: 2, resource: { buffer: this.valsB } },
        { binding: 3, resource: { buffer: this.histBuf } },
        { binding: 4, resource: { buffer: this.keysA } },
        { binding: 5, resource: { buffer: this.valsA } },
        { binding: 6, resource: { buffer: this.dynStateBuf } },
      ],
    });

    this.skyBG = dev.createBindGroup({
      layout: this.skyPipe.getBindGroupLayout(0),
      entries: [{ binding: 0, resource: { buffer: this.renUniformBuf } }],
    });
    this.splatBG = dev.createBindGroup({
      layout: this.splatPipe.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.renUniformBuf } },
        { binding: 1, resource: { buffer: this.projBuf } },
        { binding: 2, resource: { buffer: this.valsA } },
        { binding: 3, resource: { buffer: this.dynStateBuf } },
      ],
    });

    this.roomCtrl = new RoomController(
      this.manifest.salimFrame.matrix,
      this.manifest.rooms.roomOrigin,
      this.manifest.rooms.railBase,
      this.manifest.rooms.railX1,
      this.initialRoomCode,
    );
    await dev.queue.onSubmittedWorkDone();
    await onStep('tuning', 0.94);
  }

  private ensureRoomEngine(): Promise<void> {
    if (this.roomInitPromise) return this.roomInitPromise;
    this.roomInitPromise = (async () => {
      const { WebGpuEngine } = await import('../webgpu/WebGpuEngine');
      const room = new WebGpuEngine();
      room.selectRoom(this.initialRoomCode, true);
      if (this.duskOverride !== null) room.setDuskOverride(this.duskOverride);
      room.setAtmosphere(this.lookTarget, true);
      room.setTrading(this.tradingTarget, true);
      room.setSeason(this.activeSeason, this.seasonEffects, this.seasonIntensity);
      await room.init(this.canvas, this.tier, this.dpr, this.width, this.height, async () => {}, {
        roomOnly: true,
        sharedGpu: this.gpu,
      });
      this.roomEngine = room;
      this.interiorReady = true;
      sceneEdits.bump();
    })();
    return this.roomInitPromise;
  }

  async loadInterior(_onUrgent: () => boolean): Promise<void> {
    await this.ensureRoomEngine();
  }

  async warmDeferredInterior(): Promise<void> {
    await this.ensureRoomEngine();
  }

  resize(tier: Tier, dpr: number, width: number, height: number): void {
    this.tier = tier;
    this.dpr = dpr;
    this.width = Math.max(1, width);
    this.height = Math.max(1, height);
    const pxW = Math.max(1, Math.round(this.width * this.dpr));
    const pxH = Math.max(1, Math.round(this.height * this.dpr));
    this.gpu.resizeTargets(pxW, pxH);
    this.roomEngine?.resize(tier, dpr, this.width, this.height);
    this.hasDrawn = false;
    this.sortDirty = true;
    sceneEdits.bump();
  }

  applyTier(tier: Tier, dpr: number): void {
    this.resize(tier, dpr, this.width, this.height);
  }

  setAtmosphere(target: Look, snap = false): void {
    Object.assign(this.lookTarget, target);
    if (snap) Object.assign(this.look, target);
    this.roomEngine?.setAtmosphere(target, snap);
    if (snap) sceneEdits.bump();
  }

  setTrading(target: Trading, snap = false): void {
    Object.assign(this.tradingTarget, target);
    if (snap) Object.assign(this.trading, target);
    this.roomEngine?.setTrading(target, snap);
    if (snap) sceneEdits.bump();
  }

  setSeason(season: Season, effectsEnabled: boolean, intensity: SeasonIntensity): void {
    this.activeSeason = season;
    this.seasonEffects = effectsEnabled;
    this.seasonIntensity = intensity;
    this.roomEngine?.setSeason(season, effectsEnabled, intensity);
    sceneEdits.bump();
  }

  triggerSeasonalBurst(_ndcX: number, _ndcY: number): boolean {
    return false;
  }

  setDuskOverride(v: number | null): void {
    this.duskOverride = v;
    this.roomEngine?.setDuskOverride(v);
    sceneEdits.bump();
  }

  selectRoom(code: RoomCode, instant = false): void {
    this.initialRoomCode = code;
    this.roomCtrl?.select(code, instant);
    this.roomEngine?.selectRoom(code, instant);
    sceneEdits.bump();
  }

  getRoomCode(): RoomCode {
    return this.roomEngine?.getRoomCode() ?? this.roomCtrl?.code ?? this.initialRoomCode;
  }

  isRoomTransitioning(): boolean {
    return this.roomEngine?.isRoomTransitioning() ?? this.roomCtrl?.transitioning ?? false;
  }

  isRoomWindowed(): boolean {
    return this.roomEngine?.isRoomWindowed() ?? this.roomCtrl?.current.window ?? true;
  }

  getRoomCurrentWidth(): number {
    return this.roomEngine?.getRoomCurrentWidth() ?? this.roomCtrl?.currentWidth ?? 3.6;
  }

  getRoomBedCentre(): Vec3Like | null {
    return this.roomEngine?.getRoomBedCentre() ?? this.roomCtrl?.bedCentre() ?? null;
  }

  getRoomWorldMatrix(): Float32Array {
    return this.roomEngine?.getRoomWorldMatrix() ?? this.roomCtrl?.roomWorldMatrix ?? new Float32Array(this.salimFrameMat);
  }

  cutawayRoomFor(localPos: Vec3Like | null): void {
    this.roomCtrl?.cutawayFor(localPos);
    this.roomEngine?.cutawayRoomFor(localPos);
    sceneEdits.bump();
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
    this.tier = tier;
    this.exposure = exposure;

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

    const grow = smoothstep(p, 0.9, 0.938);
    RING_MINUTES.forEach((m, i) => {
      const t = clamp(grow * 1.6 - i * 0.3, 0, 1);
      this.walkRadii[i] = ringRadius(m) * (1 - Math.pow(1 - t, 3));
    });

    this.inRoom = this.interiorReady && p > 0.785 && p < 0.895;
    if (this.roomEngine && (this.inRoom || p > 0.72)) {
      this.roomEngine.update(p, dt, cam, tier, exposure, dofWeight, gradeSplit);
    } else {
      this.roomCtrl?.update(dt);
    }

    this.curCamPos = { x: cam.position.x, y: cam.position.y, z: cam.position.z };
    const dx = cam.target.x - cam.position.x;
    const dy = cam.target.y - cam.position.y;
    const dz = cam.target.z - cam.position.z;
    const dLen = Math.hypot(dx, dy, dz) || 1;
    this.curCamDir = { x: dx / dLen, y: dy / dLen, z: dz / dLen };

    const camWorld = mat4CameraWorld(cam.position, cam.target, cam.rollRad);
    const viewMat = mat4Invert(camWorld);
    const projMat = mat4PrincipalProjection(
      cam.principalX,
      cam.principalY,
      cam.scaleK,
      this.width,
      this.height,
      cam.near,
      cam.far,
      false,
    );

    const f = this.projUniformF32;
    f.set(viewMat, 0);
    f.set(projMat, 16);
    f[32] = this.gpu.width;
    f[33] = this.gpu.height;
    f[34] = cam.near;
    f[35] = cam.far;
    this.projUniformU32[36] = this.numSplats;
    this.projUniformU32[37] = this.numGroups;
    this.projUniformU32[38] = 0;
    this.projUniformU32[39] = 0;
    this.gpu.device.queue.writeBuffer(this.projUniformBuf, 0, f);

    const rf = this.renUniformF32;
    const duskMix = 1 - Math.min(1, this.look.day + this.look.night + this.look.cloud);
    const night = this.look.night;
    const day = this.look.day;
    rf[0] = 0.11 * duskMix + 0.18 * day + 0.04 * night + 0.25 * this.look.cloud;
    rf[1] = 0.17 * duskMix + 0.42 * day + 0.09 * night + 0.28 * this.look.cloud;
    rf[2] = 0.33 * duskMix + 0.75 * day + 0.08 * night + 0.34 * this.look.cloud;
    rf[3] = 1;
    rf[4] = 0.62 * duskMix + 0.78 * day + 0.14 * night + 0.52 * this.look.cloud;
    rf[5] = 0.44 * duskMix + 0.84 * day + 0.21 * night + 0.52 * this.look.cloud;
    rf[6] = 0.41 * duskMix + 0.89 * day + 0.19 * night + 0.54 * this.look.cloud;
    rf[7] = 1;
    rf[8] = 1 - night * 0.62 - this.look.cloud * 0.15;
    rf[9] = 1 - night * 0.45 - this.look.cloud * 0.12;
    rf[10] = 1 - night * 0.48 - this.look.cloud * 0.05 + day * 0.08;
    rf[11] = clamp(this.exposure / 0.86, 0.5, 1.6);
    rf[12] = this.inRoom ? 1 : 0;
    rf[13] = this.gpu.format.endsWith('-srgb') ? 1 : 0;
    rf[14] = 0;
    rf[15] = 0;
    this.gpu.device.queue.writeBuffer(this.renUniformBuf, 0, rf);
  }

  private viewChanged(): boolean {
    if (this.sortDirty || this.lastSortW !== this.gpu.width || this.lastSortH !== this.gpu.height) return true;
    const dx = this.curCamPos.x - this.lastSortPos.x;
    const dy = this.curCamPos.y - this.lastSortPos.y;
    const dz = this.curCamPos.z - this.lastSortPos.z;
    if (dx * dx + dy * dy + dz * dz >= 0.0025) return true;
    const dot = this.curCamDir.x * this.lastSortDir.x + this.curCamDir.y * this.lastSortDir.y + this.curCamDir.z * this.lastSortDir.z;
    return dot <= 0.9999;
  }

  private renderSplats(swapView: GPUTextureView, forceSort = false): { calls: number; triangles: number } {
    const dev = this.gpu.device;
    const enc = dev.createCommandEncoder({ label: 'splat-frame' });

    const needSort = forceSort || this.viewChanged();
    if (needSort) {
      if (typeof enc.clearBuffer === 'function') {
        enc.clearBuffer(this.dynStateBuf, 0, 16);
      } else {
        dev.queue.writeBuffer(this.dynStateBuf, 0, new Uint32Array(4));
      }

      const sortPass = enc.beginComputePass({ label: 'splat-sort' });
      sortPass.setPipeline(this.projPipe);
      sortPass.setBindGroup(0, this.projBG);
      sortPass.dispatchWorkgroups(Math.ceil(this.numSplats / 128));

      sortPass.setPipeline(this.buildPipe);
      sortPass.setBindGroup(0, this.buildBG);
      sortPass.dispatchWorkgroups(1);

      const dispatchHist = (bg: GPUBindGroup) => {
        sortPass.setPipeline(this.histPipe);
        sortPass.setBindGroup(0, bg);
        if (sortPass.dispatchWorkgroupsIndirect) sortPass.dispatchWorkgroupsIndirect(this.sortIndirectBuf, 0);
        else sortPass.dispatchWorkgroups(this.numGroups);
      };
      const dispatchScat = (bg: GPUBindGroup) => {
        sortPass.setPipeline(this.scatPipe);
        sortPass.setBindGroup(0, bg);
        if (sortPass.dispatchWorkgroupsIndirect) sortPass.dispatchWorkgroupsIndirect(this.sortIndirectBuf, 0);
        else sortPass.dispatchWorkgroups(this.numGroups);
      };

      // Pass 0 (bits 0..7)
      dispatchHist(this.histBG0);
      sortPass.setPipeline(this.prefPipe);
      sortPass.setBindGroup(0, this.prefBG0);
      sortPass.dispatchWorkgroups(1);
      dispatchScat(this.scatBG0);

      // Pass 1 (bits 8..15)
      dispatchHist(this.histBG1);
      sortPass.setPipeline(this.prefPipe);
      sortPass.setBindGroup(0, this.prefBG1);
      sortPass.dispatchWorkgroups(1);
      dispatchScat(this.scatBG1);
      sortPass.end();

      this.lastSortPos = { ...this.curCamPos };
      this.lastSortDir = { ...this.curCamDir };
      this.lastSortW = this.gpu.width;
      this.lastSortH = this.gpu.height;
      this.sortDirty = false;
    }

    const rPass = enc.beginRenderPass({
      colorAttachments: [{
        view: swapView,
        loadOp: 'clear',
        storeOp: 'store',
        clearValue: [0.05, 0.08, 0.12, 1],
      }],
      timestampWrites: this.gpu.getTimestampWrites(),
    });
    rPass.setPipeline(this.skyPipe);
    rPass.setBindGroup(0, this.skyBG);
    rPass.draw(3);
    rPass.setPipeline(this.splatPipe);
    rPass.setBindGroup(0, this.splatBG);
    if (rPass.drawIndirect) {
      rPass.drawIndirect(this.drawIndirectBuf, 0);
    } else {
      rPass.draw(6, this.numSplats, 0, 0);
    }
    rPass.end();

    this.gpu.resolveTimestamps(enc);
    dev.queue.submit([enc.finish()]);
    return { calls: 2, triangles: this.numSplats * 2 };
  }

  render(dt: number, settled: boolean): void {
    if (settled && this.hasDrawn) return;
    this.hasDrawn = true;
    if (this.inRoom && this.roomEngine) {
      this.roomEngine.render(dt, false);
      const st = this.roomEngine.getStats();
      this.lastCalls = st.calls;
      this.lastTriangles = st.triangles;
      return;
    }
    this.gpu.pollTimestampReadback();
    const res = this.renderSplats(this.gpu.ctx.getCurrentTexture().createView(), false);
    this.lastCalls = res.calls;
    this.lastTriangles = res.triangles;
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
    return this.roomEngine?.getRoomBedCentre() ?? null;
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
    if (this.inRoom && this.roomEngine) return this.roomEngine.animating();
    return this.roomCtrl?.transitioning === true;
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
    key.add(this.inRoom ? 1 : 0);
  }

  bench(n: number): number {
    const tmpTex = this.gpu.device.createTexture({
      size: [this.gpu.width, this.gpu.height, 1],
      format: this.gpu.format,
      usage: GPU_TEXTURE_USAGE.RENDER_ATTACHMENT,
      label: 'splat-bench-target',
    });
    const view = tmpTex.createView();
    const t0 = performance.now();
    for (let i = 0; i < n; i++) this.renderSplats(view, true);
    const avg = (performance.now() - t0) / n;
    tmpTex.destroy();
    return this.gpu.lastGpuMs ?? avg;
  }

  async benchWall(n = 24): Promise<{ cpuMs: number; gpuWallMs: number }> {
    const q = this.gpu.device.queue;
    await q.onSubmittedWorkDone();
    const tmpTex = this.gpu.device.createTexture({
      size: [this.gpu.width, this.gpu.height, 1],
      format: this.gpu.format,
      usage: GPU_TEXTURE_USAGE.RENDER_ATTACHMENT,
      label: 'splat-bench-target',
    });
    const view = tmpTex.createView();
    const t0 = performance.now();
    for (let i = 0; i < n; i++) this.renderSplats(view, true);
    const cpuMs = (performance.now() - t0) / n;
    await q.onSubmittedWorkDone();
    const gpuWallMs = (performance.now() - t0) / n;
    tmpTex.destroy();
    return { cpuMs, gpuWallMs };
  }

  getStats(): EngineStats {
    if (this.inRoom && this.roomEngine) return this.roomEngine.getStats();
    return {
      backend: 'splat',
      calls: this.lastCalls,
      triangles: this.lastTriangles,
      programs: 7,
      textures: 0,
      gpuMs: this.gpu.lastGpuMs,
      spzBackend: this.spzDecodeBackend,
      spzDecodeMs: this.spzDecodeMs,
    };
  }

  dispose(): void {
    this.roomEngine?.dispose();
    this.splatsBuf?.destroy();
    this.projBuf?.destroy();
    this.keysA?.destroy();
    this.keysB?.destroy();
    this.valsA?.destroy();
    this.valsB?.destroy();
    this.histBuf?.destroy();
    this.dynStateBuf?.destroy();
    this.sortIndirectBuf?.destroy();
    this.drawIndirectBuf?.destroy();
    this.projUniformBuf?.destroy();
    this.sortUniformBuf0?.destroy();
    this.sortUniformBuf1?.destroy();
    this.renUniformBuf?.destroy();
    this.gpu?.dispose();
  }
}
