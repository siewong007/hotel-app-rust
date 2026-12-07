import cinemaWgsl from './cinema.wgsl?raw';
import cinemaExtWgsl from './cinemaExternal.wgsl?raw';
import { CinemaDecoder, type CinemaManifest } from './CinemaDecoder';
import { GPU_BUFFER_USAGE, GPU_TEXTURE_USAGE, WebGpuDevice, type CanvasLike } from '../webgpu/WebGpuDevice';
import type { WebGpuEngine } from '../webgpu/WebGpuEngine';
import type {
  GPUBindGroup,
  GPUBindGroupLayout,
  GPUBuffer,
  GPURenderPipeline,
  GPUSampler,
  GPUTexture,
  GPUTextureView,
} from '../../types/webgpu';
import type { Tier } from '../../config/quality';
import type { RoomCode } from '../../config/site';
import { NO_WEATHER, type Look } from '../../atmosphere';
import type { Trading } from '../../atmosphere/hours';
import { intensityScaleFor, SEASONS, type Season, type SeasonIntensity } from '../../atmosphere/season';
import { DOOR_OPEN } from '../../cooked/constants';
import { RoomController } from '../../cooked/RoomController';
import { clamp, smoothstep, type Vec3Like } from '../../math/math';
import { RING_MINUTES, ringRadius } from '../../data/neighbourhood';
import { sceneEdits, type FrameKey } from '../../experience/FrameKey';
import type { CookedCameraChapter, CookedManifest } from '../../cooked/types';
import type { EngineCameraState, EngineStats, FilmEngine } from '../FilmEngine';

const LOOK_KEYS = Object.keys(NO_WEATHER) as (keyof Look)[];
const TRADE_KEYS: (keyof Trading)[] = ['hotel', 'mart', 'shops'];

export class CinemaEngine implements FilmEngine {
  readonly backend = 'cinema' as const;

  private canvas!: CanvasLike;
  private gpu!: WebGpuDevice;
  private manifest!: CookedManifest;
  private cinemaManifest!: CinemaManifest;
  private decoder!: CinemaDecoder;
  private roomEngine: WebGpuEngine | null = null;
  private roomInitPromise: Promise<void> | null = null;
  private roomCtrl: RoomController | null = null;

  private tier!: Tier;
  private dpr = 1;
  private width = 1;
  private height = 1;
  private exposure = 0.86;
  private roomBlend = 0;
  private lastRoomBlend = -1;
  private videoVer = 0;
  private uploadedVer = -1;
  private currentP = 0;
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

  private videoTex!: GPUTexture;
  private videoView!: GPUTextureView;
  private placeholderRoomTex!: GPUTexture;
  private placeholderRoomView!: GPUTextureView;
  private sampler!: GPUSampler;
  private uniformBuf!: GPUBuffer;
  private uniformF32 = new Float32Array(12);
  private pipeline!: GPURenderPipeline;
  private bgl!: GPUBindGroupLayout;
  private bindGroup!: GPUBindGroup;
  private extPipeline: GPURenderPipeline | null = null;
  private extBgl: GPUBindGroupLayout | null = null;
  private roomViewForExt!: GPUTextureView;
  private zeroCopyExternal = false;

  private lastCalls = 0;
  private lastTriangles = 2;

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

    await onStep('charting', 0.08);
    const [manRes, cinRes] = await Promise.all([
      fetch('/salim-inn/cooked/manifest.json'),
      fetch('/salim-inn/cinema/manifest.json'),
    ]);
    if (!manRes.ok || !cinRes.ok) {
      throw new Error(`Cinema manifest fetch failed (${manRes.status}, ${cinRes.status})`);
    }
    this.manifest = (await manRes.json()) as CookedManifest;
    this.cinemaManifest = (await cinRes.json()) as CinemaManifest;
    this.downlightCount = this.manifest.downlightWash.positions.length;
    this.salimFrameMat.set(this.manifest.salimFrame.matrix);

    this.decoder = new CinemaDecoder(this.cinemaManifest);
    const supported = await CinemaDecoder.isSupported(this.cinemaManifest);
    if (!supported) {
      throw new Error(`WebCodecs ${this.cinemaManifest.codec} unsupported on this browser`);
    }

    this.gpu = await WebGpuDevice.create(canvas, pxW, pxH);
    this.gpu.onDeviceLost = (msg) => this.onDeviceLost?.(msg);

    const dev = this.gpu.device;
    this.videoTex = dev.createTexture({
      label: 'cinema-video-tex',
      size: [this.cinemaManifest.width, this.cinemaManifest.height, 1],
      format: 'rgba8unorm',
      usage: GPU_TEXTURE_USAGE.TEXTURE_BINDING | GPU_TEXTURE_USAGE.COPY_DST | GPU_TEXTURE_USAGE.RENDER_ATTACHMENT,
    });
    this.videoView = this.videoTex.createView();

    this.placeholderRoomTex = dev.createTexture({
      label: 'cinema-room-placeholder',
      size: [1, 1, 1],
      format: 'rgba16float',
      usage: GPU_TEXTURE_USAGE.TEXTURE_BINDING | GPU_TEXTURE_USAGE.COPY_DST,
    });
    this.placeholderRoomView = this.placeholderRoomTex.createView();

    this.sampler = dev.createSampler({
      magFilter: 'linear',
      minFilter: 'linear',
      addressModeU: 'clamp-to-edge',
      addressModeV: 'clamp-to-edge',
    });

    this.uniformBuf = dev.createBuffer({
      size: 48,
      usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST,
      label: 'cinema-uniforms',
    });

    const mod = dev.createShaderModule({ code: cinemaWgsl, label: 'cinema' });
    this.bgl = dev.createBindGroupLayout({
      entries: [
        { binding: 0, visibility: 2, texture: { sampleType: 'float' } },
        { binding: 1, visibility: 2, texture: { sampleType: 'float' } },
        { binding: 2, visibility: 2, sampler: { type: 'filtering' } },
        { binding: 3, visibility: 2, buffer: { type: 'uniform' } },
      ],
    });
    const layout = dev.createPipelineLayout({ bindGroupLayouts: [this.bgl] });
    this.pipeline = dev.createRenderPipeline({
      label: 'cinema-composite',
      layout,
      vertex: { module: mod, entryPoint: 'vsCinema' },
      fragment: { module: mod, entryPoint: 'fsCinema', targets: [{ format: this.gpu.format }] },
      primitive: { topology: 'triangle-list' },
    });

    if (typeof dev.importExternalTexture === 'function') {
      const extMod = dev.createShaderModule({ code: cinemaExtWgsl, label: 'cinema-ext' });
      this.extBgl = dev.createBindGroupLayout({
        entries: [
          { binding: 0, visibility: 2, externalTexture: {} },
          { binding: 1, visibility: 2, texture: { sampleType: 'float' } },
          { binding: 2, visibility: 2, sampler: { type: 'filtering' } },
          { binding: 3, visibility: 2, buffer: { type: 'uniform' } },
        ],
      });
      this.extPipeline = dev.createRenderPipeline({
        label: 'cinema-composite-ext',
        layout: dev.createPipelineLayout({ bindGroupLayouts: [this.extBgl] }),
        vertex: { module: extMod, entryPoint: 'vsCinemaExt' },
        fragment: { module: extMod, entryPoint: 'fsCinemaExt', targets: [{ format: this.gpu.format }] },
        primitive: { topology: 'triangle-list' },
      });
    }

    this.rebuildBindGroup(this.placeholderRoomView);

    this.decoder.onFrame((frame) => {
      if (!this.extPipeline || typeof this.gpu.device.importExternalTexture !== 'function') {
        this.gpu.device.queue.copyExternalImageToTexture(
          { source: frame, flipY: false },
          { texture: this.videoTex, mipLevel: 0 },
          [this.cinemaManifest.width, this.cinemaManifest.height, 1],
        );
      }
      this.videoVer++;
      sceneEdits.bump();
    });

    await onStep('world', 0.14);
    await this.decoder.init((f) => {
      void onStep('world', 0.14 + f * 0.72);
    });
    this.roomCtrl = new RoomController(
      this.manifest.salimFrame.matrix,
      this.manifest.rooms.roomOrigin,
      this.manifest.rooms.railBase,
      this.manifest.rooms.railX1,
      this.initialRoomCode,
    );
    await this.gpu.device.queue.onSubmittedWorkDone();
    await onStep('tuning', 0.94);
  }

  private rebuildBindGroup(roomView: GPUTextureView): void {
    this.roomViewForExt = roomView;
    this.bindGroup = this.gpu.device.createBindGroup({
      layout: this.bgl,
      entries: [
        { binding: 0, resource: this.videoView },
        { binding: 1, resource: roomView },
        { binding: 2, resource: this.sampler },
        { binding: 3, resource: { buffer: this.uniformBuf } },
      ],
    });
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
      this.rebuildBindGroup(this.gpu.hdrResolveView);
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
    if (this.interiorReady) this.rebuildBindGroup(this.gpu.hdrResolveView);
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
    this.currentP = p;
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

    this.roomBlend = this.interiorReady
      ? smoothstep(p, 0.785, 0.805) * (1 - smoothstep(p, 0.880, 0.895))
      : 0;

    if (this.roomBlend < 0.995) {
      void this.decoder.seekProgress(p);
    }

    if (this.roomEngine && (this.roomBlend > 0.001 || p > 0.72)) {
      this.roomEngine.update(p, dt, cam, tier, exposure, dofWeight, gradeSplit);
    } else {
      this.roomCtrl?.update(dt);
    }

    // Cover-crop scale from 16:9 cinema rail to viewport aspect
    const vidAspect = this.cinemaManifest.width / this.cinemaManifest.height;
    const viewAspect = this.width / this.height;
    const sx = viewAspect < vidAspect ? viewAspect / vidAspect : 1;
    const sy = viewAspect > vidAspect ? vidAspect / viewAspect : 1;
    const f = this.uniformF32;
    f[0] = sx;
    f[1] = sy;
    f[2] = this.exposure;
    f[3] = this.roomBlend;
    f[4] = this.look.night;
    f[5] = this.look.day;
    f[6] = this.look.cloud;
    f[7] = this.look.rain;
    f[8] = this.look.storm;
    f[9] = this.look.haze;
    f[10] = this.gpu.format.endsWith('-srgb') ? 1 : 0;
    f[11] = 0;
    this.gpu.device.queue.writeBuffer(this.uniformBuf, 0, f);
  }

  private renderCinemaComposite(swapView: GPUTextureView): { calls: number; triangles: number } {
    const dev = this.gpu.device;
    const enc = dev.createCommandEncoder({ label: 'cinema-frame' });
    let calls = 0;
    let triangles = 2;

    if (this.roomBlend > 0.001 && this.roomEngine) {
      const roomPass = enc.beginRenderPass({
        colorAttachments: [{
          view: this.gpu.hdrResolveView,
          loadOp: 'clear',
          storeOp: 'store',
          clearValue: [0, 0, 0, 1],
        }],
        depthStencilAttachment: {
          view: this.gpu.depthView,
          depthClearValue: 1,
          depthLoadOp: 'clear',
          depthStoreOp: 'store',
        },
      });
      const rStats = this.roomEngine.renderIntoHdrPass(roomPass, true, false);
      roomPass.end();
      calls += rStats.calls;
      triangles += rStats.triangles;
    }

    const pass = enc.beginRenderPass({
      colorAttachments: [{
        view: swapView,
        loadOp: 'clear',
        storeOp: 'store',
        clearValue: [0, 0, 0, 1],
      }],
      timestampWrites: this.gpu.getTimestampWrites(),
    });
    const frame = this.decoder.getCurrentFrame();
    let usedExt = false;
    if (this.extPipeline && this.extBgl && typeof dev.importExternalTexture === 'function' && frame && frame.codedWidth > 0) {
      try {
        const extTex = dev.importExternalTexture({ source: frame });
        const extBg = dev.createBindGroup({
          layout: this.extBgl,
          entries: [
            { binding: 0, resource: extTex },
            { binding: 1, resource: this.roomViewForExt },
            { binding: 2, resource: this.sampler },
            { binding: 3, resource: { buffer: this.uniformBuf } },
          ],
        });
        pass.setPipeline(this.extPipeline);
        pass.setBindGroup(0, extBg);
        usedExt = true;
      } catch {
        usedExt = false;
        try {
          dev.queue.copyExternalImageToTexture(
            { source: frame, flipY: false },
            { texture: this.videoTex, mipLevel: 0 },
            [this.cinemaManifest.width, this.cinemaManifest.height, 1],
          );
        } catch { /* ignore */ }
      }
    }
    this.zeroCopyExternal = usedExt;
    if (!usedExt) {
      pass.setPipeline(this.pipeline);
      pass.setBindGroup(0, this.bindGroup);
    }
    pass.draw(3);
    pass.end();
    calls++;

    this.gpu.resolveTimestamps(enc);
    dev.queue.submit([enc.finish()]);
    this.uploadedVer = this.videoVer;
    this.lastRoomBlend = this.roomBlend;
    return { calls, triangles };
  }

  render(dt: number, settled: boolean): void {
    if (settled && this.lastCalls > 0 && this.uploadedVer === this.videoVer && this.lastRoomBlend === this.roomBlend) {
      return;
    }
    if (this.roomBlend >= 0.99 && this.roomEngine) {
      this.roomEngine.render(dt, false);
      const st = this.roomEngine.getStats();
      this.lastCalls = st.calls;
      this.lastTriangles = st.triangles;
      this.uploadedVer = this.videoVer;
      this.lastRoomBlend = this.roomBlend;
      return;
    }
    this.gpu.pollTimestampReadback();
    const res = this.renderCinemaComposite(this.gpu.ctx.getCurrentTexture().createView());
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
    if (this.roomBlend >= 0.99 && this.roomEngine) return this.roomEngine.animating();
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
    key.add(this.videoVer).add(this.roomBlend).add(this.currentP);
  }

  bench(n: number): number {
    const tmpTex = this.gpu.device.createTexture({
      size: [this.gpu.width, this.gpu.height, 1],
      format: this.gpu.format,
      usage: GPU_TEXTURE_USAGE.RENDER_ATTACHMENT,
      label: 'cinema-bench-target',
    });
    const view = tmpTex.createView();
    const t0 = performance.now();
    for (let i = 0; i < n; i++) this.renderCinemaComposite(view);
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
      label: 'cinema-bench-target',
    });
    const view = tmpTex.createView();
    const t0 = performance.now();
    for (let i = 0; i < n; i++) this.renderCinemaComposite(view);
    const cpuMs = (performance.now() - t0) / n;
    await q.onSubmittedWorkDone();
    const gpuWallMs = (performance.now() - t0) / n;
    tmpTex.destroy();
    return { cpuMs, gpuWallMs };
  }

  isZeroCopyExternal(): boolean {
    return this.zeroCopyExternal;
  }

  getStats(): EngineStats {
    if (this.roomBlend >= 0.99 && this.roomEngine) return this.roomEngine.getStats();
    return {
      backend: 'cinema',
      calls: this.lastCalls,
      triangles: this.lastTriangles,
      programs: 1,
      textures: 2,
      gpuMs: this.gpu.lastGpuMs,
    };
  }

  dispose(): void {
    this.decoder.dispose();
    this.roomEngine?.dispose();
    this.videoTex?.destroy();
    this.placeholderRoomTex?.destroy();
    this.uniformBuf?.destroy();
    this.gpu?.dispose();
  }
}
