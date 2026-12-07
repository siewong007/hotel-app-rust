import skyWgsl from './shaders/sky.wgsl?raw';
import sceneWgsl from './shaders/scene.wgsl?raw';
import fxWgsl from './shaders/fx.wgsl?raw';
import bloomWgsl from './shaders/bloom.wgsl?raw';
import compositeWgsl from './shaders/composite.wgsl?raw';
import cullWgsl from './shaders/cull.wgsl?raw';
import {
  GPU_BUFFER_USAGE,
  GPU_SHADER_STAGE,
  GPU_TEXTURE_USAGE,
  WebGpuDevice,
  type CanvasLike,
} from './WebGpuDevice';
import { parseAndUploadKtx2Async, parseKtx2Pack } from './ktx2';
import type {
  GPUBindGroup,
  GPUBindGroupLayout,
  GPUBuffer,
  GPUCommandEncoder,
  GPUComputePipeline,
  GPURenderBundle,
  GPURenderPassEncoder,
  GPURenderPipeline,
  GPUSampler,
  GPUTexture,
  GPUTextureView,
} from '../../types/webgpu';
import { TIERS, type Tier } from '../../config/quality';
import type { RoomCode } from '../../config/site';
import { NO_WEATHER, type Look } from '../../atmosphere';
import {
  intensityScaleFor,
  SEASONS,
  type Season,
  type SeasonIntensity,
} from '../../atmosphere/season';
import type { Trading } from '../../atmosphere/hours';
import { decodeChunk } from '../../cooked/decode';
import {
  computeInstancedWorldSphereFast,
  withWebGpuInstancesScratch,
  withWebGpuVerticesScratch,
} from '../../cooked/sscnWasm';
import { preloadSalimWasm } from '../splat/spzWasm';
import { RoomController } from '../../cooked/RoomController';
import {
  CLOSED_DUSK,
  CLOUD_ALT,
  DOOR_OPEN,
  LOOK_CONSTANTS,
  OPEN_LIGHT,
  ROOM_FAR,
  SEASONAL_MOOD_RGB,
  SUN_AZIMUTH_DEG,
  SKY_SUN_ELEVATION_DEG,
  computeSunDirection,
  duskAt,
  seenAt,
  yieldToMain,
  ZONE_SEEN,
} from '../../cooked/constants';
import { ROOM_HEIGHT, Z_FACADE } from '../../interiors/roomLayouts';
import { RING_MINUTES, ringRadius } from '../../data/neighbourhood';
import {
  clamp,
  lerp,
  mat4CameraWorld,
  mat4ComposeTRSY,
  mat4Invert,
  mat4Multiply,
  mat4PrincipalProjection,
  smootherstep,
  smoothstep,
  v3DistSq,
  type Vec3Like,
} from '../../math/math';
import { sceneEdits, type FrameKey } from '../../experience/FrameKey';
import { fetchArrayBufferWithProgress, KNOWN_ASSET_BYTES } from '../../utils/fetchProgress';
import type { EngineCameraState, EngineStats, FilmEngine } from '../FilmEngine';
import {
  FLAG_SHARED_GEO,
  type CookedCameraChapter,
  type CookedChunkData,
  type CookedInstancedData,
  type CookedManifest,
  type CookedMaterialDesc,
  type CookedMeshData,
  type CookedShaderTag,
  type CookedWindowGroup,
} from '../../cooked/types';

const SHADER_TAG_ID: Record<CookedShaderTag, number> = {
  standard: 0,
  asphalt: 1,
  groundBase: 2,
  plaster: 3,
  grass: 4,
  wornPaint: 5,
  foliage: 6,
  corrugated: 7,
  interiorWindows: 8,
  cityWindows: 9,
  signBoards: 10,
  carBody: 11,
  lampPool: 12,
};

const WINDOW_GROUP_ID: Record<CookedWindowGroup, number> = {
  none: 0,
  blocksShop: 1,
  blocksUpper: 2,
  salimCafe: 3,
  salimLobby: 4,
  salimRoom: 5,
  mart: 6,
};

const srgbCh = (c: number) => (c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4));
const hexLin = (hex: number): [number, number, number] => [
  srgbCh(((hex >> 16) & 0xff) / 255),
  srgbCh(((hex >> 8) & 0xff) / 255),
  srgbCh((hex & 0xff) / 255),
];

const SKY_PALETTE = {
  dusk: {
    zenith: hexLin(0x1d2c55), upper: hexLin(0x4f6699), horizonSun: hexLin(0xf7a86f),
    horizonAnti: hexLin(0xa99bb6), belt: hexLin(0xd9a2a9), shadow: hexLin(0x5b6a92),
    ground: hexLin(0x7d7887), glow: hexLin(0xffb775),
  },
  day: {
    zenith: hexLin(0x2f6cc0), upper: hexLin(0x6a9bd8), horizonSun: hexLin(0xdfe9f0),
    horizonAnti: hexLin(0xc4d6e8), belt: hexLin(0xc4d6e8), shadow: hexLin(0xb7cbe0),
    ground: hexLin(0x9aa4a6), glow: hexLin(0xfff1d6),
  },
  grey: {
    zenith: hexLin(0x4a5160), upper: hexLin(0x646b78), horizonSun: hexLin(0x9a948e),
    horizonAnti: hexLin(0x868891), belt: hexLin(0x868891), shadow: hexLin(0x737985),
    ground: hexLin(0x75777d), glow: hexLin(0x9a948e),
  },
  night: {
    zenith: hexLin(0x0a1716), upper: hexLin(0x13282a), horizonSun: hexLin(0x2c3f3b),
    horizonAnti: hexLin(0x1f3031), belt: hexLin(0x1f3031), shadow: hexLin(0x18292b),
    ground: hexLin(0x1b2625), glow: hexLin(0x2c3f3b),
  },
};

const LOOK_KEYS = Object.keys(NO_WEATHER) as (keyof Look)[];
const TRADE_KEYS: (keyof Trading)[] = ['hotel', 'mart', 'shops'];
const DRAW_STRIDE = 256;
const ramp = (p: number, a: number, b: number) => smoothstep(p, a, b);

const SEASON_STYLE: Record<
  Exclude<Season, 'normal'>,
  { colorA: [number, number, number]; colorB: [number, number, number]; speed: number; sway: number; size: number; opacity: number; twinkle: number; shape: number }
> = {
  christmas: { colorA: [0.97, 0.99, 1], colorB: [0.85, 0.92, 0.99], speed: -1.15, sway: 0.72, size: 7.4, opacity: 0.68, twinkle: 0.2, shape: 0 },
  hari_raya: { colorA: [0.94, 0.85, 0.56], colorB: [0.56, 0.88, 0.7], speed: 0.34, sway: 0.42, size: 7.2, opacity: 0.65, twinkle: 0.9, shape: 1 },
  chinese_new_year: { colorA: [0.99, 0.78, 0.82], colorB: [0.95, 0.78, 0.36], speed: -0.78, sway: 0.85, size: 8.0, opacity: 0.7, twinkle: 0.35, shape: 2 },
  deepavali: { colorA: [1, 0.78, 0.45], colorB: [0.98, 0.48, 0.74], speed: 0.5, sway: 0.45, size: 7.5, opacity: 0.72, twinkle: 0.85, shape: 3 },
  new_year: { colorA: [0.92, 0.96, 1], colorB: [1, 0.84, 0.44], speed: 0.6, sway: 0.6, size: 8.6, opacity: 0.78, twinkle: 1, shape: 4 },
  merdeka: { colorA: [1, 0.86, 0.45], colorB: [0.58, 0.74, 0.98], speed: 0.42, sway: 0.68, size: 8.0, opacity: 0.74, twinkle: 0.75, shape: 5 },
};

export interface WebGpuInitOpts {
  roomOnly?: boolean;
  sharedGpu?: WebGpuDevice;
  reducedMotion?: boolean;
  post?: boolean;
  dof?: boolean;
  sharpen?: boolean;
  grain?: boolean;
}

interface PackedGeoGpu {
  vBuf0: GPUBuffer;
  vBuf1: GPUBuffer | null;
  iBuf: GPUBuffer | null;
  indexFormat: 'uint16' | 'uint32';
  hasWinAttrs: boolean;
  lod0Count: number;
  lod1Count: number;
  lod1First: number;
  shared: boolean;
}

type ScenePipelineKind =
  | 'opaqueCull'
  | 'opaqueNoCull'
  | 'opaqueAlphaTestCull'
  | 'opaqueAlphaTestNoCull'
  | 'alpha'
  | 'add';

interface GpuMeshBatch {
  slotIndex: number;
  drawOffset: number;
  staticIdx: number;
  materialId: number;
  matDesc: CookedMaterialDesc;
  zone: string;
  nodeTag: string;
  pvsIndex: number;
  baseWorldMatrix: Float32Array;
  worldSphere: [number, number, number, number];
  allowFrustumCull: boolean;
  baseEmissive: [number, number, number];
  emissiveScale: number;
  baseColor: [number, number, number];
  colorScalar: number;
  vBuf0: GPUBuffer;
  vBuf1: GPUBuffer | null;
  iBuf: GPUBuffer | null;
  indexFormat: 'uint16' | 'uint32';
  vertexCount: number;
  indexCount: number;
  lod1Count: number;
  lod1First: number;
  hasWinAttrs: boolean;
  isInstanced: boolean;
  instanceBuf: GPUBuffer | null;
  instanceCount: number;
  pipelineKind: ScenePipelineKind;
  texBindGroup: GPUBindGroup;
  visible: boolean;
  isStatic: boolean;
  ownsGeo: boolean;
  twinPoolKey?: string;
}

export class WebGpuEngine implements FilmEngine {
  readonly backend = 'webgpu' as const;

  private gpu!: WebGpuDevice;
  private ownsGpu = true;
  private roomOnly = false;
  private initOpts: WebGpuInitOpts = {};
  private manifest!: CookedManifest;
  private texViews = new Map<number, { tex: GPUTexture; view: GPUTextureView }>();
  private fallbackWhiteTex!: GPUTexture;
  private fallbackWhiteView!: GPUTextureView;
  private fallbackNormTex!: GPUTexture;
  private fallbackNormView!: GPUTextureView;

  private samplerRepeat!: GPUSampler;
  private samplerClamp!: GPUSampler;
  private texBindGroupCache = new Map<string, GPUBindGroup>();

  // Bind group layouts & buffers
  private frameBGL!: GPUBindGroupLayout;
  private drawBGL!: GPUBindGroupLayout;
  private texBGL!: GPUBindGroupLayout;
  private frameBuf!: GPUBuffer;
  private frameData = new Float32Array(336); // 1344 bytes
  private frameBindGroup!: GPUBindGroup;

  private drawBuf!: GPUBuffer;
  private drawRaw!: ArrayBuffer;
  private drawF32!: Float32Array;
  private drawBindGroup!: GPUBindGroup;
  private maxDrawSlots = 600;
  private nextDrawSlot = 0;

  // Sky
  private skyPipeline!: GPURenderPipeline;
  private skyBuf!: GPUBuffer;
  private skyData = new Float32Array(64);
  private skyBindGroup!: GPUBindGroup;

  // Scene pipelines (single, window, & instanced)
  private pSingle = {} as Record<ScenePipelineKind, GPURenderPipeline>;
  private pWindow!: GPURenderPipeline;
  private pInst = {} as Record<ScenePipelineKind, GPURenderPipeline>;

  // FX
  private fxBuf!: GPUBuffer;
  private fxData = new Float32Array(64);
  private fxBindGroup!: GPUBindGroup;
  private rainPipeline!: GPURenderPipeline;
  private rainBuf!: GPUBuffer;
  private rainVertCount = 0;
  private seasonPipeline!: GPURenderPipeline;
  private seasonBuf!: GPUBuffer;
  private seasonCount = 0;
  private walkPipeline!: GPURenderPipeline;
  private pinRingsPipeline!: GPURenderPipeline;
  private pinBeamPipeline!: GPURenderPipeline;

  // Bloom & Composite
  private bloomSpdPipe: GPUComputePipeline | null = null;
  private bloomDownPipe!: GPUComputePipeline;
  private bloomUpPipe!: GPUComputePipeline;
  private bloomSpdBG: GPUBindGroup | null = null;
  private bloomDownBGs: GPUBindGroup[] = [];
  private bloomUpBGs: Array<{ g0: GPUBindGroup; g1: GPUBindGroup }> = [];
  private compPipeline!: GPURenderPipeline;
  private compBuf!: GPUBuffer;
  private compData = new Float32Array(32);
  private compBindGroup!: GPUBindGroup;

  // Texture packs & shader bind caches
  private ktx2PackCache = new Map<string, Promise<Map<number, Uint8Array> | null>>();
  private lastDofWeight = 0;

  // Scene batches & bundles
  private batches: GpuMeshBatch[] = [];
  private staticBatches: GpuMeshBatch[] = [];
  private staticOpaqueBundle: GPURenderBundle | null = null;
  private staticAlphaBundle: GPURenderBundle | null = null;
  private staticBundlesDirty = true;
  private dynamicBatches: GpuMeshBatch[] = [];

  // GPU Compute Frustum/LOD culling
  private cullPipeline!: GPUComputePipeline;
  private cullUniformBuf!: GPUBuffer;
  private cullUniformRaw = new ArrayBuffer(128);
  private cullUniformF32 = new Float32Array(this.cullUniformRaw);
  private cullUniformU32 = new Uint32Array(this.cullUniformRaw);
  private cullMetaBuf: GPUBuffer | null = null;
  private cullMetaRaw: ArrayBuffer | null = null;
  private cullMetaF32: Float32Array | null = null;
  private cullMetaU32: Uint32Array | null = null;
  private cullMetaDirty = false;
  private indirectArgsBuf: GPUBuffer | null = null;
  private cullBindGroup: GPUBindGroup | null = null;

  // Runtime state
  private width = 1;
  private height = 1;
  private dpr = 1;
  private aspect = 16 / 9;
  private tier: Tier = TIERS.high;
  private look: Look = { ...NO_WEATHER };
  private lookTarget: Look = { ...NO_WEATHER };
  private trading: Trading = { hotel: 1, mart: 1, shops: 1 };
  private tradingTarget: Trading = { hotel: 1, mart: 1, shops: 1 };
  private activeSeason: Season = 'normal';
  private seasonEffects = true;
  private seasonIntensity: SeasonIntensity = 'standard';
  private duskOverride: number | null = null;
  private downOn = 0;
  private downlightCount = 18;
  private interiorReady = false;
  private initialRoomCode: RoomCode = 'DLX';
  private roomController!: RoomController;
  private roomCentrePos: Vec3Like = { x: 0, y: 0, z: 0 };
  private salimFrameMat = new Float32Array(16);
  private keyCardParentMat = new Float32Array(16);
  private tmpMatA = new Float32Array(16);
  private tmpMatB = new Float32Array(16);
  private tmpMatC = new Float32Array(16);
  private walkRadii = [0, 0, 0];
  private walkMaxR = ringRadius(RING_MINUTES[RING_MINUTES.length - 1]) + 12;
  private simTime = 0;
  private currentProgress = 0;
  private lastSunDir: Vec3Like = { x: -0.9, y: 0.3, z: -0.1 };
  private lastCalls = 0;
  private lastTriangles = 0;
  private curWeatherFlags = { rainAmount: 0, cloudsVisible: false, seasonalActive: false, pinReveal: 0, walkAlpha: 0 };
  private cachedDofQueryFlag: boolean | null = null;
  private cachedPostQueryFlag = true;
  private cachedSharpenQueryFlag = true;
  private cachedGrainQueryFlag = true;

  onDeviceLost: ((msg: string) => void) | null = null;

  async init(
    canvas: CanvasLike,
    tier: Tier,
    dpr: number,
    width: number,
    height: number,
    onStep: (label: string, fraction: number) => Promise<void>,
    opts: WebGpuInitOpts = {},
  ): Promise<void> {
    this.tier = tier;
    this.dpr = dpr;
    this.width = Math.max(1, width);
    this.height = Math.max(1, height);
    this.aspect = this.width / this.height;
    this.initOpts = opts;
    const searchParams = typeof location !== 'undefined' ? new URLSearchParams(location.search) : null;
    this.cachedDofQueryFlag = searchParams?.has('dof') ? searchParams.get('dof') !== '0' : null;
    this.cachedPostQueryFlag = searchParams?.get('post') !== '0';
    this.cachedSharpenQueryFlag = searchParams?.get('sharpen') !== '0';
    this.cachedGrainQueryFlag = searchParams?.get('grain') !== '0';
    this.roomOnly = Boolean(opts.roomOnly);
    this.ownsGpu = !opts.sharedGpu;

    const pxW = Math.max(1, Math.round(this.width * this.dpr));
    const pxH = Math.max(1, Math.round(this.height * this.dpr));

    this.gpu = opts.sharedGpu ?? (await WebGpuDevice.create(canvas, pxW, pxH));
    if (this.ownsGpu) {
      this.gpu.onDeviceLost = (msg) => this.onDeviceLost?.(msg);
    }

    await onStep('charting', 0.06);
    if (this.roomOnly) {
      const [manRes, roomsBuf] = await Promise.all([
        fetch('/salim-inn/cooked/manifest.json'),
        fetchArrayBufferWithProgress('/salim-inn/cooked/rooms.bin', {
          expectedBytes: KNOWN_ASSET_BYTES.roomsBin,
          onProgress: (_loaded, _total, frac) => {
            void onStep('world', 0.08 + frac * 0.34);
          },
        }),
        preloadSalimWasm(),
      ]);
      if (!manRes.ok) {
        throw new Error(`Cooked room fetch failed (${manRes.status})`);
      }
      this.manifest = (await manRes.json()) as CookedManifest;
      const roomsChunk = decodeChunk(roomsBuf);
      this.downlightCount = this.manifest.downlightWash.positions.length;
      this.salimFrameMat.set(this.manifest.salimFrame.matrix);
      if (this.manifest.keyCardParentMatrix) this.keyCardParentMat.set(this.manifest.keyCardParentMatrix);
      this.roomCentrePos = {
        x: this.salimFrameMat[0] * this.manifest.rooms.roomOrigin[0] + this.salimFrameMat[4] * this.manifest.rooms.roomOrigin[1] + this.salimFrameMat[8] * this.manifest.rooms.roomOrigin[2] + this.salimFrameMat[12],
        y: this.salimFrameMat[1] * this.manifest.rooms.roomOrigin[0] + this.salimFrameMat[5] * this.manifest.rooms.roomOrigin[1] + this.salimFrameMat[9] * this.manifest.rooms.roomOrigin[2] + this.salimFrameMat[13],
        z: this.salimFrameMat[2] * this.manifest.rooms.roomOrigin[0] + this.salimFrameMat[6] * this.manifest.rooms.roomOrigin[1] + this.salimFrameMat[10] * this.manifest.rooms.roomOrigin[2] + this.salimFrameMat[14],
      };

      this.initGpuResources();
      await onStep('textures', 0.45);
      const texIds = new Set<number>();
      for (const m of roomsChunk.meshes) {
        const d = this.manifest.materials[m.materialId];
        if (!d) continue;
        if (d.mapId >= 0) texIds.add(d.mapId);
        if (d.normalMapId >= 0) texIds.add(d.normalMapId);
        if (d.roughnessMapId >= 0) texIds.add(d.roughnessMapId);
      }
      await this.loadTextures([...texIds], 'rooms', (f) => {
        void onStep('textures', 0.45 + f * 0.27);
      });
      this.rebuildFrameBindGroup();
      this.rebuildBloomAndCompBindGroups();
      this.roomController = new RoomController(
        this.manifest.salimFrame.matrix,
        this.manifest.rooms.roomOrigin,
        this.manifest.rooms.railBase,
        this.manifest.rooms.railX1,
        this.initialRoomCode,
      );
      await onStep('geometry', 0.75);
      this.uploadChunk(roomsChunk, true);
      this.flushDrawUniforms();
      this.interiorReady = true;
      await this.gpu.device.queue.onSubmittedWorkDone();
      await onStep('tuning', 0.94);
      return;
    }

    const [manRes, extBuf] = await Promise.all([
      fetch('/salim-inn/cooked/manifest.json'),
      fetchArrayBufferWithProgress('/salim-inn/cooked/exterior.bin', {
        expectedBytes: KNOWN_ASSET_BYTES.exteriorBin,
        onProgress: (_loaded, _total, frac) => {
          void onStep('world', 0.08 + frac * 0.48);
        },
      }),
      preloadSalimWasm(),
    ]);
    if (!manRes.ok) {
      throw new Error(`Cooked asset fetch failed (${manRes.status})`);
    }
    this.manifest = (await manRes.json()) as CookedManifest;
    const extChunk = decodeChunk(extBuf);
    this.downlightCount = this.manifest.downlightWash.positions.length;
    this.salimFrameMat.set(this.manifest.salimFrame.matrix);
    if (this.manifest.keyCardParentMatrix) this.keyCardParentMat.set(this.manifest.keyCardParentMatrix);
    this.roomCentrePos = {
      x: this.salimFrameMat[0] * this.manifest.rooms.roomOrigin[0] + this.salimFrameMat[4] * this.manifest.rooms.roomOrigin[1] + this.salimFrameMat[8] * this.manifest.rooms.roomOrigin[2] + this.salimFrameMat[12],
      y: this.salimFrameMat[1] * this.manifest.rooms.roomOrigin[0] + this.salimFrameMat[5] * this.manifest.rooms.roomOrigin[1] + this.salimFrameMat[9] * this.manifest.rooms.roomOrigin[2] + this.salimFrameMat[13],
      z: this.salimFrameMat[2] * this.manifest.rooms.roomOrigin[0] + this.salimFrameMat[6] * this.manifest.rooms.roomOrigin[1] + this.salimFrameMat[10] * this.manifest.rooms.roomOrigin[2] + this.salimFrameMat[14],
    };

    this.initGpuResources();

    await onStep('textures', 0.56);
    const texIds = new Set<number>([this.manifest.groundShadow.textureId]);
    for (const m of [...extChunk.meshes, ...extChunk.instanced]) {
      const d = this.manifest.materials[m.materialId];
      if (!d) continue;
      if (d.mapId >= 0) texIds.add(d.mapId);
      if (d.normalMapId >= 0) texIds.add(d.normalMapId);
      if (d.roughnessMapId >= 0) texIds.add(d.roughnessMapId);
    }
    await this.loadTextures([...texIds], 'exterior', (f) => {
      void onStep('textures', 0.56 + f * 0.28);
    });

    this.rebuildFrameBindGroup();
    this.rebuildBloomAndCompBindGroups();

    await onStep('geometry', 0.86);
    this.uploadChunk(extChunk);
    this.flushDrawUniforms();
    this.buildFxGeometry(tier);
    await this.gpu.device.queue.onSubmittedWorkDone();
    await onStep('tuning', 0.96);
  }

  private initGpuResources(): void {
    const dev = this.gpu.device;

    this.samplerRepeat = dev.createSampler({
      addressModeU: 'repeat',
      addressModeV: 'repeat',
      magFilter: 'linear',
      minFilter: 'linear',
      mipmapFilter: 'linear',
      maxAnisotropy: 8,
    });
    this.samplerClamp = dev.createSampler({
      addressModeU: 'clamp-to-edge',
      addressModeV: 'clamp-to-edge',
      magFilter: 'linear',
      minFilter: 'linear',
      mipmapFilter: 'nearest',
    });

    const fill1x1 = (rgba: [number, number, number, number]): GPUTexture => {
      const t = dev.createTexture({
        size: [1, 1, 1],
        format: 'rgba8unorm',
        usage: GPU_TEXTURE_USAGE.TEXTURE_BINDING | GPU_TEXTURE_USAGE.COPY_DST,
      });
      dev.queue.writeTexture({ texture: t }, new Uint8Array(rgba), { bytesPerRow: 4, rowsPerImage: 1 }, [1, 1, 1]);
      return t;
    };
    this.fallbackWhiteTex = fill1x1([255, 255, 255, 255]);
    this.fallbackWhiteView = this.fallbackWhiteTex.createView();
    this.fallbackNormTex = fill1x1([128, 128, 255, 255]);
    this.fallbackNormView = this.fallbackNormTex.createView();

    // Group 0: FrameUniforms + groundShadowTex + clampSamp
    this.frameBGL = dev.createBindGroupLayout({
      label: 'frame-bgl',
      entries: [
        { binding: 0, visibility: GPU_SHADER_STAGE.VERTEX | GPU_SHADER_STAGE.FRAGMENT, buffer: { type: 'uniform' } },
        { binding: 1, visibility: GPU_SHADER_STAGE.FRAGMENT, texture: { sampleType: 'float' } },
        { binding: 2, visibility: GPU_SHADER_STAGE.FRAGMENT, sampler: { type: 'filtering' } },
      ],
    });
    // Group 1: DrawUniforms (256-byte dynamic offset)
    this.drawBGL = dev.createBindGroupLayout({
      label: 'draw-bgl',
      entries: [
        { binding: 0, visibility: GPU_SHADER_STAGE.VERTEX | GPU_SHADER_STAGE.FRAGMENT, buffer: { type: 'uniform', hasDynamicOffset: true } },
      ],
    });
    // Group 2: Per-material textures + sampler
    this.texBGL = dev.createBindGroupLayout({
      label: 'tex-bgl',
      entries: [
        { binding: 0, visibility: GPU_SHADER_STAGE.FRAGMENT, texture: { sampleType: 'float' } },
        { binding: 1, visibility: GPU_SHADER_STAGE.FRAGMENT, texture: { sampleType: 'float' } },
        { binding: 2, visibility: GPU_SHADER_STAGE.FRAGMENT, texture: { sampleType: 'float' } },
        { binding: 3, visibility: GPU_SHADER_STAGE.FRAGMENT, sampler: { type: 'filtering' } },
      ],
    });

    this.frameBuf = dev.createBuffer({
      size: 1344,
      usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST,
      label: 'frame-uniforms',
    });

    this.drawRaw = new ArrayBuffer(this.maxDrawSlots * DRAW_STRIDE);
    this.drawF32 = new Float32Array(this.drawRaw);
    this.drawBuf = dev.createBuffer({
      size: this.maxDrawSlots * DRAW_STRIDE,
      usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST,
      label: 'draw-uniforms',
    });
    this.drawBindGroup = dev.createBindGroup({
      layout: this.drawBGL,
      entries: [{ binding: 0, resource: { buffer: this.drawBuf, offset: 0, size: DRAW_STRIDE } }],
    });

    const sceneMod = dev.createShaderModule({ code: sceneWgsl, label: 'scene' });
    const skyMod = dev.createShaderModule({ code: skyWgsl, label: 'sky' });
    const fxMod = dev.createShaderModule({ code: fxWgsl, label: 'fx' });
    const bloomMod = dev.createShaderModule({ code: bloomWgsl, label: 'bloom' });
    const compMod = dev.createShaderModule({ code: compositeWgsl, label: 'composite' });
    const cullMod = dev.createShaderModule({ code: cullWgsl, label: 'cull' });

    this.cullUniformBuf = dev.createBuffer({
      size: 128,
      usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST,
      label: 'cull-uniforms',
    });
    this.cullPipeline = dev.createComputePipeline({
      label: 'gpu-cull',
      layout: 'auto',
      compute: { module: cullMod, entryPoint: 'csCull' },
    });

    const sceneLayout = dev.createPipelineLayout({
      bindGroupLayouts: [this.frameBGL, this.drawBGL, this.texBGL],
    });

    const baseVertLayout = {
      arrayStride: 20,
      stepMode: 'vertex' as const,
      attributes: [
        { shaderLocation: 0, offset: 0, format: 'unorm16x4' },
        { shaderLocation: 1, offset: 8, format: 'unorm16x2' },
        { shaderLocation: 2, offset: 12, format: 'snorm8x4' },
        { shaderLocation: 3, offset: 16, format: 'unorm8x4' },
      ],
    };
    const winVertLayout = {
      arrayStride: 24,
      stepMode: 'vertex' as const,
      attributes: [
        { shaderLocation: 5, offset: 0, format: 'float32x3' },
        { shaderLocation: 6, offset: 12, format: 'float32x3' },
      ],
    };
    const instLayout = {
      arrayStride: 72,
      stepMode: 'instance' as const,
      attributes: [
        { shaderLocation: 7, offset: 0, format: 'float32x4' },
        { shaderLocation: 8, offset: 16, format: 'float32x4' },
        { shaderLocation: 9, offset: 32, format: 'float32x4' },
        { shaderLocation: 10, offset: 48, format: 'float32x4' },
        { shaderLocation: 11, offset: 64, format: 'unorm8x4' },
        { shaderLocation: 12, offset: 68, format: 'unorm8x4' },
      ],
    };

    const hdrFmt = this.gpu.hdrFormat;
    const mkScenePipe = (
      mode: 'single' | 'window' | 'instanced',
      cull: 'back' | 'none',
      depthWrite: boolean,
      fragmentEntry: 'fsSceneOpaque' | 'fsSceneAlphaTest',
      blend?: { color: { srcFactor: string; dstFactor: string; operation?: string }; alpha: { srcFactor: string; dstFactor: string; operation?: string } },
    ) =>
      dev.createRenderPipeline({
        layout: sceneLayout,
        vertex: {
          module: sceneMod,
          entryPoint: mode === 'instanced' ? 'vsInstanced' : mode === 'window' ? 'vsWindow' : 'vsSingle',
          buffers:
            mode === 'instanced'
              ? [baseVertLayout, instLayout]
              : mode === 'window'
                ? [baseVertLayout, winVertLayout]
                : [baseVertLayout],
        },
        fragment: {
          module: sceneMod,
          entryPoint: fragmentEntry,
          targets: [{ format: hdrFmt, blend }],
        },
        primitive: { topology: 'triangle-list', cullMode: cull, frontFace: 'ccw' },
        depthStencil: { format: 'depth32float', depthWriteEnabled: depthWrite, depthCompare: 'less-equal' },
        multisample: { count: 1 },
      });

    const alphaBlend = {
      color: { srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha', operation: 'add' },
      alpha: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha', operation: 'add' },
    };
    const addBlend = {
      color: { srcFactor: 'one', dstFactor: 'one', operation: 'add' },
      alpha: { srcFactor: 'one', dstFactor: 'one', operation: 'add' },
    };

    this.pSingle.opaqueCull = mkScenePipe('single', 'back', true, 'fsSceneOpaque');
    this.pSingle.opaqueNoCull = mkScenePipe('single', 'none', true, 'fsSceneOpaque');
    this.pSingle.opaqueAlphaTestCull = mkScenePipe('single', 'back', true, 'fsSceneAlphaTest');
    this.pSingle.opaqueAlphaTestNoCull = mkScenePipe('single', 'none', true, 'fsSceneAlphaTest');
    this.pSingle.alpha = mkScenePipe('single', 'none', false, 'fsSceneAlphaTest', alphaBlend);
    this.pSingle.add = mkScenePipe('single', 'none', false, 'fsSceneAlphaTest', addBlend);

    this.pWindow = mkScenePipe('window', 'back', true, 'fsSceneOpaque');

    this.pInst.opaqueCull = mkScenePipe('instanced', 'back', true, 'fsSceneOpaque');
    this.pInst.opaqueNoCull = mkScenePipe('instanced', 'none', true, 'fsSceneOpaque');
    this.pInst.opaqueAlphaTestCull = mkScenePipe('instanced', 'back', true, 'fsSceneAlphaTest');
    this.pInst.opaqueAlphaTestNoCull = mkScenePipe('instanced', 'none', true, 'fsSceneAlphaTest');
    this.pInst.alpha = mkScenePipe('instanced', 'none', false, 'fsSceneAlphaTest', alphaBlend);
    this.pInst.add = mkScenePipe('instanced', 'none', false, 'fsSceneAlphaTest', addBlend);

    // Sky pipeline
    this.skyBuf = dev.createBuffer({ size: 256, usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST });
    this.skyPipeline = dev.createRenderPipeline({
      layout: 'auto',
      vertex: { module: skyMod, entryPoint: 'vsSky' },
      fragment: { module: skyMod, entryPoint: 'fsSky', targets: [{ format: hdrFmt }] },
      primitive: { topology: 'triangle-list' },
      depthStencil: { format: 'depth32float', depthWriteEnabled: false, depthCompare: 'less-equal' },
      multisample: { count: 1 },
    });
    this.skyBindGroup = dev.createBindGroup({
      layout: this.skyPipeline.getBindGroupLayout(0),
      entries: [{ binding: 0, resource: { buffer: this.skyBuf } }],
    });

    // FX pipelines
    this.fxBuf = dev.createBuffer({ size: 256, usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST });
    const fxBgl = dev.createBindGroupLayout({
      entries: [{ binding: 0, visibility: GPU_SHADER_STAGE.VERTEX | GPU_SHADER_STAGE.FRAGMENT, buffer: { type: 'uniform' } }],
    });
    const fxLayout = dev.createPipelineLayout({ bindGroupLayouts: [fxBgl] });
    this.fxBindGroup = dev.createBindGroup({
      layout: fxBgl,
      entries: [{ binding: 0, resource: { buffer: this.fxBuf } }],
    });

    this.rainPipeline = dev.createRenderPipeline({
      layout: fxLayout,
      vertex: {
        module: fxMod,
        entryPoint: 'vsRain',
        buffers: [{
          arrayStride: 20,
          attributes: [
            { shaderLocation: 0, offset: 0, format: 'float32x4' },
            { shaderLocation: 1, offset: 16, format: 'float32' },
          ],
        }],
      },
      fragment: { module: fxMod, entryPoint: 'fsRain', targets: [{ format: hdrFmt, blend: alphaBlend }] },
      primitive: { topology: 'line-list' },
      depthStencil: { format: 'depth32float', depthWriteEnabled: false, depthCompare: 'less-equal' },
      multisample: { count: 1 },
    });

    this.seasonPipeline = dev.createRenderPipeline({
      layout: fxLayout,
      vertex: {
        module: fxMod,
        entryPoint: 'vsSeason',
        buffers: [{
          arrayStride: 16,
          stepMode: 'instance',
          attributes: [{ shaderLocation: 0, offset: 0, format: 'float32x4' }],
        }],
      },
      fragment: { module: fxMod, entryPoint: 'fsSeason', targets: [{ format: hdrFmt, blend: alphaBlend }] },
      primitive: { topology: 'triangle-list' },
      depthStencil: { format: 'depth32float', depthWriteEnabled: false, depthCompare: 'less-equal' },
      multisample: { count: 1 },
    });

    const mkOverlayPipe = (vs: string, fs: string, blend: typeof alphaBlend) =>
      dev.createRenderPipeline({
        layout: fxLayout,
        vertex: { module: fxMod, entryPoint: vs },
        fragment: { module: fxMod, entryPoint: fs, targets: [{ format: hdrFmt, blend }] },
        primitive: { topology: 'triangle-list' },
        depthStencil: { format: 'depth32float', depthWriteEnabled: false, depthCompare: 'less-equal' },
        multisample: { count: 1 },
      });
    this.walkPipeline = mkOverlayPipe('vsWalkRings', 'fsWalkRings', addBlend);
    this.pinRingsPipeline = mkOverlayPipe('vsPinRings', 'fsPinRings', alphaBlend);
    this.pinBeamPipeline = mkOverlayPipe('vsPinBeam', 'fsPinBeam', addBlend);

    // Bloom & Composite
    if ((dev.limits.maxStorageTexturesPerShaderStage ?? 4) >= 5) {
      this.bloomSpdPipe = dev.createComputePipeline({ layout: 'auto', compute: { module: bloomMod, entryPoint: 'csBloomSpd' } });
    }
    this.bloomDownPipe = dev.createComputePipeline({ layout: 'auto', compute: { module: bloomMod, entryPoint: 'csDownsample' } });
    this.bloomUpPipe = dev.createComputePipeline({ layout: 'auto', compute: { module: bloomMod, entryPoint: 'csUpsample' } });

    this.compBuf = dev.createBuffer({ size: 128, usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST });
    this.compPipeline = dev.createRenderPipeline({
      layout: 'auto',
      vertex: { module: compMod, entryPoint: 'vsComp' },
      fragment: { module: compMod, entryPoint: 'fsComp', targets: [{ format: this.gpu.format }] },
      primitive: { topology: 'triangle-list' },
    });
  }

  private rebuildFrameBindGroup(): void {
    const gsView = this.texViews.get(this.manifest.groundShadow.textureId)?.view ?? this.fallbackWhiteView;
    this.frameBindGroup = this.gpu.device.createBindGroup({
      layout: this.frameBGL,
      entries: [
        { binding: 0, resource: { buffer: this.frameBuf } },
        { binding: 1, resource: gsView },
        { binding: 2, resource: this.samplerClamp },
      ],
    });
  }

  private rebuildBloomAndCompBindGroups(): void {
    const dev = this.gpu.device;
    this.bloomDownBGs = [];
    for (let i = 0; i < 5; i++) {
      const srcView = i === 0 ? this.gpu.hdrResolveView : this.gpu.bloomDown[i - 1].view;
      const dst = this.gpu.bloomDown[i];
      dev.queue.writeBuffer(
        this.gpu.bloomParamsBufs[i],
        0,
        new Float32Array([1 / dst.width, 1 / dst.height, 1.15, 0.25, 0.9, 0.68, i === 0 ? 1 : 0, 0]),
      );
      this.bloomDownBGs.push(
        dev.createBindGroup({
          layout: this.bloomDownPipe.getBindGroupLayout(0),
          entries: [
            { binding: 0, resource: srcView },
            { binding: 1, resource: this.samplerClamp },
            { binding: 2, resource: dst.view },
            { binding: 3, resource: { buffer: this.gpu.bloomParamsBufs[i] } },
          ],
        }),
      );
    }

    if (this.bloomSpdPipe) {
      this.bloomSpdBG = dev.createBindGroup({
        layout: this.bloomSpdPipe.getBindGroupLayout(0),
        entries: [
          { binding: 0, resource: this.gpu.hdrResolveView },
          { binding: 1, resource: this.samplerClamp },
          { binding: 2, resource: this.gpu.bloomDown[0].view },
          { binding: 3, resource: { buffer: this.gpu.bloomParamsBufs[0] } },
          { binding: 4, resource: this.gpu.bloomDown[1].view },
          { binding: 5, resource: this.gpu.bloomDown[2].view },
          { binding: 6, resource: this.gpu.bloomDown[3].view },
          { binding: 7, resource: this.gpu.bloomDown[4].view },
        ],
      });
    }

    this.bloomUpBGs = [];
    for (let i = 3; i >= 0; i--) {
      const dst = this.gpu.bloomUp[i];
      const lowView = i === 3 ? this.gpu.bloomDown[4].view : this.gpu.bloomUp[i + 1].view;
      const highView = this.gpu.bloomDown[i].view;
      const buf = this.gpu.bloomParamsBufs[5 + i];
      dev.queue.writeBuffer(
        buf,
        0,
        new Float32Array([1 / dst.width, 1 / dst.height, 1.15, 0.25, 0.9, 0.68, 0, 0]),
      );
      this.bloomUpBGs.push({
        g0: dev.createBindGroup({
          layout: this.bloomUpPipe.getBindGroupLayout(0),
          entries: [
            { binding: 1, resource: this.samplerClamp },
            { binding: 2, resource: dst.view },
            { binding: 3, resource: { buffer: buf } },
          ],
        }),
        g1: dev.createBindGroup({
          layout: this.bloomUpPipe.getBindGroupLayout(1),
          entries: [
            { binding: 0, resource: lowView },
            { binding: 1, resource: highView },
          ],
        }),
      });
    }

    this.compBindGroup = dev.createBindGroup({
      layout: this.compPipeline.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: this.gpu.hdrResolveView },
        { binding: 1, resource: this.gpu.bloomUp[0].view },
        { binding: 2, resource: this.gpu.depthView },
        { binding: 3, resource: this.samplerClamp },
        { binding: 4, resource: { buffer: this.compBuf } },
      ],
    });
  }

  private fetchKtx2Pack(
    dir: string,
    expectedBytes?: number,
    onProgress?: (fraction: number) => void,
  ): Promise<Map<number, Uint8Array> | null> {
    const existing = this.ktx2PackCache.get(dir);
    if (existing) return existing;
    const p = (async () => {
      try {
        const buf = await fetchArrayBufferWithProgress(`/salim-inn/cooked/${dir}.pack`, {
          expectedBytes,
          onProgress: onProgress ? (_loaded, _total, frac) => onProgress(frac) : undefined,
        });
        return parseKtx2Pack(buf);
      } catch {
        return null;
      }
    })();
    this.ktx2PackCache.set(dir, p);
    return p;
  }

  private async loadTextures(
    ids: number[],
    packScope?: 'exterior' | 'interior' | 'rooms',
    onProgress?: (fraction: number) => void,
  ): Promise<void> {
    const missing = ids.filter((id) => id >= 0 && !this.texViews.has(id));
    if (!missing.length) {
      onProgress?.(1);
      return;
    }
    const gsId = this.manifest.groundShadow.textureId;
    const useBc7 = Boolean(this.manifest.ktx2?.bc7 && this.gpu.hasBc7);
    const useAstc = !useBc7 && Boolean(this.manifest.ktx2?.astc && this.gpu.hasAstc);
    const fmtName = useBc7 ? 'bc7' : 'astc';
    const dir = `textures-${fmtName}`;
    const packName =
      this.manifest.ktx2?.splitPacks && packScope
        ? `textures-${packScope}-${fmtName}`
        : dir;
    const expectedPackBytes =
      packScope === 'exterior'
        ? KNOWN_ASSET_BYTES.exteriorTexPack
        : packScope === 'rooms'
          ? KNOWN_ASSET_BYTES.roomsTexPack
          : undefined;
    const packMap =
      (useBc7 || useAstc) && this.manifest.ktx2?.pack
        ? await this.fetchKtx2Pack(packName, expectedPackBytes, (f) => onProgress?.(f * 0.85))
        : null;
    let completed = 0;
    const uploadBase = packMap ? 0.85 : 0;
    const uploadSpan = 1 - uploadBase;
    const reportOne = () => {
      completed++;
      onProgress?.(uploadBase + (completed / missing.length) * uploadSpan);
    };
    const uploadPromise = Promise.all(
      missing.map(async (id) => {
        const desc = this.manifest.textures[id];
        if (!desc) {
          reportOne();
          return;
        }
        const packedBytes = packMap?.get(id);
        if (packedBytes) {
          this.texViews.set(
            id,
            await parseAndUploadKtx2Async(packedBytes, (parsed) =>
              this.gpu.uploadKtx2Texture(parsed, desc.label),
            ),
          );
          reportOne();
          return;
        }
        if ((useBc7 || useAstc) && !this.manifest.ktx2?.pack) {
          const url = `/salim-inn/cooked/${dir}/t-${id}.ktx2`;
          const resp = await fetch(url);
          if (resp.ok) {
            this.texViews.set(
              id,
              await parseAndUploadKtx2Async(await resp.arrayBuffer(), (parsed) =>
                this.gpu.uploadKtx2Texture(parsed, desc.label),
              ),
            );
            reportOne();
            return;
          }
        }
        const resp = await fetch(desc.url);
        if (!resp.ok) throw new Error(`Texture fetch failed ${desc.url}: ${resp.status}`);
        const blob = await resp.blob();
        const isGs = id === gsId;
        const bitmap = await createImageBitmap(blob, {
          imageOrientation: isGs ? 'none' : 'flipY',
        });
        const uploaded = this.gpu.uploadBitmapTexture(
          bitmap,
          desc.srgb,
          isGs ? false : desc.mipmaps,
          desc.label,
        );
        this.texViews.set(id, uploaded);
        reportOne();
      }),
    );
    await uploadPromise;
    onProgress?.(1);
    if (packMap) {
      this.ktx2PackCache.delete(packName);
    }
  }

  private getTexBindGroup(desc: CookedMaterialDesc): GPUBindGroup {
    const repeat = desc.mapId >= 0 ? this.manifest.textures[desc.mapId]?.repeat ?? true : false;
    const key = `${desc.mapId}|${desc.normalMapId}|${desc.roughnessMapId}|${repeat ? 1 : 0}`;
    const existing = this.texBindGroupCache.get(key);
    if (existing) return existing;
    const bg = this.gpu.device.createBindGroup({
      layout: this.texBGL,
      entries: [
        { binding: 0, resource: this.texViews.get(desc.mapId)?.view ?? this.fallbackWhiteView },
        { binding: 1, resource: this.texViews.get(desc.normalMapId)?.view ?? this.fallbackNormView },
        { binding: 2, resource: this.texViews.get(desc.roughnessMapId)?.view ?? this.fallbackWhiteView },
        { binding: 3, resource: repeat ? this.samplerRepeat : this.samplerClamp },
      ],
    });
    this.texBindGroupCache.set(key, bg);
    return bg;
  }

  private ensureDrawCapacity(neededSlots: number): void {
    if (neededSlots <= this.maxDrawSlots) return;
    while (this.maxDrawSlots < neededSlots) this.maxDrawSlots *= 2;
    const nextRaw = new ArrayBuffer(this.maxDrawSlots * DRAW_STRIDE);
    new Uint8Array(nextRaw).set(new Uint8Array(this.drawRaw));
    this.drawRaw = nextRaw;
    this.drawF32 = new Float32Array(this.drawRaw);
    this.drawBuf.destroy();
    this.drawBuf = this.gpu.device.createBuffer({
      size: this.maxDrawSlots * DRAW_STRIDE,
      usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST,
    });
    this.drawBindGroup = this.gpu.device.createBindGroup({
      layout: this.drawBGL,
      entries: [{ binding: 0, resource: { buffer: this.drawBuf, offset: 0, size: DRAW_STRIDE } }],
    });
  }

  private writeDrawSlot(slot: number, m: CookedMeshData, desc: CookedMaterialDesc, modelMat: ArrayLike<number>, colorScalar: number, emissiveVec: [number, number, number], isInstancedAo: boolean): void {
    const f = this.drawF32;
    const b = slot * (DRAW_STRIDE / 4);
    for (let i = 0; i < 16; i++) f[b + i] = modelMat[i];
    // color + alpha (16..19)
    f[b + 16] = desc.color[0] * colorScalar;
    f[b + 17] = desc.color[1] * colorScalar;
    f[b + 18] = desc.color[2] * colorScalar;
    f[b + 19] = desc.opacity;
    // emissive + kindId (20..23)
    const kindId = desc.kind === 'standard' ? 0 : desc.kind === 'physical' ? 1 : desc.kind === 'basic' ? 2 : desc.kind === 'additiveGlow' ? 3 : 4;
    f[b + 20] = emissiveVec[0];
    f[b + 21] = emissiveVec[1];
    f[b + 22] = emissiveVec[2];
    f[b + 23] = kindId;
    // pbr (24..27)
    f[b + 24] = desc.roughness;
    f[b + 25] = desc.metalness;
    f[b + 26] = desc.clearcoat;
    f[b + 27] = desc.clearcoatRoughness;
    // flags0 (28..31)
    f[b + 28] = SHADER_TAG_ID[desc.shaderTag] ?? 0;
    f[b + 29] = desc.alphaTest;
    f[b + 30] = desc.envMapIntensity;
    f[b + 31] = desc.downlightWash ? 1 : 0;
    // flags1 (32..35)
    f[b + 32] = desc.mapId >= 0 ? 1 : 0;
    f[b + 33] = desc.normalMapId >= 0 ? 1 : 0;
    f[b + 34] = desc.roughnessMapId >= 0 ? 1 : 0;
    f[b + 35] = desc.vertexColors ? 1 : 0;
    // uvTransform (36..39)
    const rot = desc.mapRotation ?? 0;
    f[b + 36] = desc.mapRepeat[0];
    f[b + 37] = desc.mapRepeat[1];
    f[b + 38] = Math.cos(rot);
    f[b + 39] = Math.sin(rot);
    // sp0 (40..43)
    const sp = desc.shaderParams;
    if (desc.shaderTag === 'cityWindows') {
      f[b + 40] = sp.floor ?? 3.2;
      f[b + 41] = sp.bay ?? 3.0;
      f[b + 42] = sp.share ?? 0.42;
      f[b + 43] = 0;
    } else if (desc.shaderTag === 'interiorWindows') {
      f[b + 40] = sp.depth ?? 3.2;
      f[b + 41] = sp.size?.[0] ?? 2.8;
      f[b + 42] = sp.size?.[1] ?? 1.5;
      f[b + 43] = sp.litShare ?? 0.62;
    } else {
      f[b + 40] = sp.scale ?? sp.amount ?? sp.pitch ?? 1;
      f[b + 41] = 0;
      f[b + 42] = 0;
      f[b + 43] = 0;
    }
    // sp1 (44..47)
    const spCol = sp.warm ?? sp.baseColor ?? [1, 0.79, 0.56];
    f[b + 44] = spCol[0];
    f[b + 45] = spCol[1];
    f[b + 46] = spCol[2];
    f[b + 47] = sp.usesLevels ? 1 : 0;
    // winMeta (48..51)
    f[b + 48] = WINDOW_GROUP_ID[desc.windowGroup] ?? 0;
    f[b + 49] = desc.emissiveGroup === 'downlight'
      ? 2
      : (desc.emissiveGroup === 'salimSign' && desc.name === 'salim-sign' && desc.mapId >= 0 ? 1 : 0);
    f[b + 50] = desc.toneMapped ? 1 : 0;
    f[b + 51] = isInstancedAo ? 1 : 0;
    // posMin (52..55): xyz = aabbMin, w = uvMin.x
    f[b + 52] = m.aabbMin[0];
    f[b + 53] = m.aabbMin[1];
    f[b + 54] = m.aabbMin[2];
    f[b + 55] = m.uvMin[0];
    // posScale (56..59): xyz = aabbMax - aabbMin, w = uvMin.y
    f[b + 56] = m.aabbMax[0] - m.aabbMin[0];
    f[b + 57] = m.aabbMax[1] - m.aabbMin[1];
    f[b + 58] = m.aabbMax[2] - m.aabbMin[2];
    f[b + 59] = m.uvMin[1];
    // uvScale (60..63): xy = uvMax - uvMin, z = hasUv
    f[b + 60] = m.uvMax[0] - m.uvMin[0];
    f[b + 61] = m.uvMax[1] - m.uvMin[1];
    f[b + 62] = m.uvs ? 1 : 0;
    f[b + 63] = 0;
  }

  private packVertexBuffers(m: CookedMeshData): PackedGeoGpu {
    const vBuf0 = withWebGpuVerticesScratch(m, (raw) =>
      this.gpu.createBuffer(raw, GPU_BUFFER_USAGE.VERTEX, m.name),
    );
    let vBuf1: GPUBuffer | null = null;
    const hasWinAttrs = Boolean(m.winAttrs);
    if (m.winAttrs) {
      vBuf1 = this.gpu.createBuffer(m.winAttrs, GPU_BUFFER_USAGE.VERTEX, `${m.name}-win`);
    }

    let iBuf: GPUBuffer | null = null;
    const indexFormat: 'uint16' | 'uint32' = m.indices instanceof Uint32Array ? 'uint32' : 'uint16';
    const lod0Count = m.indexCount > 0 && m.indices.length > 0 ? m.indices.length : 0;
    const lod1Arr = m.lod1Indices && m.lod1Indices.length > 0 ? m.lod1Indices : null;
    const lod1Count = lod1Arr ? lod1Arr.length : 0;
    const lod1First = lod0Count;
    if (lod0Count > 0) {
      if (lod1Arr) {
        const merged = indexFormat === 'uint32' ? new Uint32Array(lod0Count + lod1Count) : new Uint16Array(lod0Count + lod1Count);
        merged.set(m.indices, 0);
        merged.set(lod1Arr, lod0Count);
        iBuf = this.gpu.createBuffer(merged, GPU_BUFFER_USAGE.INDEX, `${m.name}-idx`);
      } else {
        iBuf = this.gpu.createBuffer(m.indices, GPU_BUFFER_USAGE.INDEX, `${m.name}-idx`);
      }
    }
    return { vBuf0, vBuf1, iBuf, indexFormat, hasWinAttrs, lod0Count, lod1Count, lod1First, shared: false };
  }

  private computeWorldSphere(
    m: CookedMeshData,
    wm: Float32Array,
    instData: CookedInstancedData | null,
  ): { sphere: [number, number, number, number]; allowCull: boolean } {
    const bs = m.boundSphere ?? [
      (m.aabbMin[0] + m.aabbMax[0]) * 0.5,
      (m.aabbMin[1] + m.aabbMax[1]) * 0.5,
      (m.aabbMin[2] + m.aabbMax[2]) * 0.5,
      Math.hypot(m.aabbMax[0] - m.aabbMin[0], m.aabbMax[1] - m.aabbMin[1], m.aabbMax[2] - m.aabbMin[2]) * 0.5,
    ];
    return {
      sphere: computeInstancedWorldSphereFast(bs, wm, instData),
      allowCull: true,
    };
  }

  private addMeshBatch(
    m: CookedMeshData,
    instData: CookedInstancedData | null,
    isStatic: boolean,
    overrideWorldMat?: Float32Array,
    twinPoolKey?: string,
    reuseGeo?: PackedGeoGpu,
  ): GpuMeshBatch {
    const desc = this.manifest.materials[m.materialId];
    const slot = this.nextDrawSlot++;
    this.ensureDrawCapacity(this.nextDrawSlot);

    const worldMat = overrideWorldMat ?? new Float32Array(m.worldMatrix);
    const emBase: [number, number, number] =
      desc.emissiveGroup === 'downlight'
        ? [desc.emissive[0], desc.emissive[1], desc.emissive[2]]
        : [
            desc.emissive[0] * desc.emissiveIntensity,
            desc.emissive[1] * desc.emissiveIntensity,
            desc.emissive[2] * desc.emissiveIntensity,
          ];
    this.writeDrawSlot(slot, m, desc, worldMat, 1, emBase, Boolean(instData?.hasInstanceAoSun));

    const geo = reuseGeo ?? this.packVertexBuffers(m);
    const { sphere, allowCull } = this.computeWorldSphere(m, worldMat, instData);
    let instanceBuf: GPUBuffer | null = null;
    if (instData) {
      instanceBuf = withWebGpuInstancesScratch(instData, (iraw) =>
        this.gpu.createBuffer(iraw, GPU_BUFFER_USAGE.VERTEX, `${m.name}-inst`),
      );
    }

    const needsAlphaTestShader = desc.alphaTest > 0 || desc.kind === 'lampPool';
    const pipelineKind: GpuMeshBatch['pipelineKind'] =
      desc.blending === 'additive'
        ? 'add'
        : desc.transparent
          ? 'alpha'
          : needsAlphaTestShader
            ? (desc.side === 2 ? 'opaqueAlphaTestNoCull' : 'opaqueAlphaTestCull')
            : desc.side === 2
              ? 'opaqueNoCull'
              : 'opaqueCull';

    const effectiveStatic = isStatic && Boolean(geo.iBuf);
    const batch: GpuMeshBatch = {
      slotIndex: slot,
      drawOffset: slot * DRAW_STRIDE,
      staticIdx: -1,
      materialId: m.materialId,
      matDesc: desc,
      zone: m.zone,
      nodeTag: m.nodeTag,
      pvsIndex: m.pvsIndex,
      baseWorldMatrix: worldMat,
      worldSphere: sphere,
      allowFrustumCull: allowCull,
      baseEmissive: [desc.emissive[0], desc.emissive[1], desc.emissive[2]],
      emissiveScale: desc.emissiveIntensity,
      baseColor: [desc.color[0], desc.color[1], desc.color[2]],
      colorScalar: 1,
      vBuf0: geo.vBuf0,
      vBuf1: geo.vBuf1,
      iBuf: geo.iBuf,
      indexFormat: geo.indexFormat,
      vertexCount: m.vertexCount,
      indexCount: geo.lod0Count,
      lod1Count: geo.lod1Count,
      lod1First: geo.lod1First,
      hasWinAttrs: geo.hasWinAttrs,
      isInstanced: Boolean(instData),
      instanceBuf,
      instanceCount: instData?.instanceCount ?? 1,
      pipelineKind,
      texBindGroup: this.getTexBindGroup(desc),
      visible: effectiveStatic,
      isStatic: effectiveStatic,
      ownsGeo: !reuseGeo,
      twinPoolKey,
    };
    this.batches.push(batch);
    if (!effectiveStatic) this.dynamicBatches.push(batch);
    return batch;
  }

  private uploadChunk(chunk: CookedChunkData, isRoom = false): void {
    const roomPropBaseGeos = new Map<string, Array<{ m: CookedMeshData; geo: PackedGeoGpu }>>();
    const packedByIndex = new Map<number, PackedGeoGpu>();

    for (let i = 0; i < chunk.meshes.length; i++) {
      const m = chunk.meshes[i];
      if (m.vertexCount === 0) continue;
      const tag = m.nodeTag;
      let sharedGeo: PackedGeoGpu | undefined;
      if ((m.flags & FLAG_SHARED_GEO) && m.geoRef !== undefined) {
        sharedGeo = packedByIndex.get(m.geoRef);
      }

      if (isRoom && tag.startsWith('roomProp:')) {
        const poolKey = tag.slice('roomProp:'.length);
        const geo = sharedGeo ?? this.packVertexBuffers(m);
        if (!sharedGeo) packedByIndex.set(i, geo);
        this.addMeshBatch(m, null, false, undefined, poolKey, sharedGeo ? { ...sharedGeo, shared: true } : geo);
        const arr = roomPropBaseGeos.get(poolKey) ?? [];
        arr.push({ m, geo });
        roomPropBaseGeos.set(poolKey, arr);
        continue;
      }
      const isDyn =
        isRoom ||
        tag === 'entranceDoorL' ||
        tag === 'entranceDoorR' ||
        tag.startsWith('keyCard:') ||
        tag === 'corridorFrontWall';
      const batch = this.addMeshBatch(m, null, !isDyn, undefined, undefined, sharedGeo);
      if (!sharedGeo) {
        packedByIndex.set(i, {
          vBuf0: batch.vBuf0,
          vBuf1: batch.vBuf1,
          iBuf: batch.iBuf,
          indexFormat: batch.indexFormat,
          hasWinAttrs: batch.hasWinAttrs,
          lod0Count: batch.indexCount,
          lod1Count: batch.lod1Count,
          lod1First: batch.lod1First,
          shared: true,
        });
      }
    }

    for (const [poolKey, list] of roomPropBaseGeos) {
      for (const item of list) {
        this.addMeshBatch(item.m, null, false, undefined, `${poolKey}#in`, item.geo);
      }
    }

    for (const im of chunk.instanced) {
      if (im.vertexCount === 0) continue;
      this.addMeshBatch(im, im, true);
    }
    this.staticBundlesDirty = true;
  }

  private flushDrawUniforms(): void {
    const bytes = this.nextDrawSlot * DRAW_STRIDE;
    if (bytes > 0) {
      this.gpu.device.queue.writeBuffer(this.drawBuf, 0, this.drawRaw, 0, bytes);
    }
  }

  private buildFxGeometry(tier: Tier): void {
    const still = this.initOpts.reducedMotion ?? (typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches);
    const drops = still ? 0 : tier.name === 'high' ? 6000 : tier.name === 'medium' ? 3500 : 0;
    this.rainVertCount = Math.max(1, drops) * 2;
    const rData = new ArrayBuffer(this.rainVertCount * 20);
    const rf32 = new Float32Array(rData);
    let s = 7;
    const rnd = () => ((s = (s * 16807) % 2147483647) - 1) / 2147483646;
    for (let i = 0; i < Math.max(1, drops); i++) {
      const a = rnd(), b = rnd(), c = rnd(), d = rnd();
      for (let k = 0; k < 2; k++) {
        const o = (i * 2 + k) * 5;
        rf32[o] = a; rf32[o + 1] = b; rf32[o + 2] = c; rf32[o + 3] = d;
        rf32[o + 4] = k;
      }
    }
    this.rainBuf = this.gpu.createBuffer(rData, GPU_BUFFER_USAGE.VERTEX, 'rain-buf');

    const pCount = still ? 0 : tier.name === 'high' ? 2400 : tier.name === 'medium' ? 1200 : 0;
    this.seasonCount = Math.max(1, pCount);
    const sArr = new Float32Array(this.seasonCount * 4);
    let ss = 31;
    const srnd = () => ((ss = (ss * 16807) % 2147483647) - 1) / 2147483646;
    for (let i = 0; i < this.seasonCount; i++) {
      sArr[i * 4] = srnd(); sArr[i * 4 + 1] = srnd(); sArr[i * 4 + 2] = srnd(); sArr[i * 4 + 3] = srnd();
    }
    this.seasonBuf = this.gpu.createBuffer(sArr, GPU_BUFFER_USAGE.VERTEX, 'season-buf');
  }

  async loadInterior(onUrgent: () => boolean): Promise<void> {
    if (this.interiorReady) return;
    const [intRes, roomsRes] = await Promise.all([
      fetch('/salim-inn/cooked/interior.bin'),
      fetch('/salim-inn/cooked/rooms.bin'),
    ]);
    if (!intRes.ok || !roomsRes.ok) {
      throw new Error(`Interior chunk fetch failed (${intRes.status}, ${roomsRes.status})`);
    }
    const [intBuf, roomsBuf] = await Promise.all([intRes.arrayBuffer(), roomsRes.arrayBuffer()]);
    if (!onUrgent()) await yieldToMain();
    const intChunk = decodeChunk(intBuf);
    const roomsChunk = decodeChunk(roomsBuf);

    if (this.manifest.ktx2?.splitPacks) {
      const intTexIds = new Set<number>();
      for (const m of intChunk.meshes) {
        const d = this.manifest.materials[m.materialId];
        if (!d) continue;
        if (d.mapId >= 0) intTexIds.add(d.mapId);
        if (d.normalMapId >= 0) intTexIds.add(d.normalMapId);
        if (d.roughnessMapId >= 0) intTexIds.add(d.roughnessMapId);
      }
      const roomTexIds = new Set<number>();
      for (const m of roomsChunk.meshes) {
        const d = this.manifest.materials[m.materialId];
        if (!d) continue;
        if (d.mapId >= 0) roomTexIds.add(d.mapId);
        if (d.normalMapId >= 0) roomTexIds.add(d.normalMapId);
        if (d.roughnessMapId >= 0) roomTexIds.add(d.roughnessMapId);
      }
      await Promise.all([
        this.loadTextures([...intTexIds], 'interior'),
        this.loadTextures([...roomTexIds], 'rooms'),
      ]);
    } else {
      const texIds = new Set<number>();
      for (const m of [...intChunk.meshes, ...roomsChunk.meshes]) {
        const d = this.manifest.materials[m.materialId];
        if (!d) continue;
        if (d.mapId >= 0) texIds.add(d.mapId);
        if (d.normalMapId >= 0) texIds.add(d.normalMapId);
        if (d.roughnessMapId >= 0) texIds.add(d.roughnessMapId);
      }
      await this.loadTextures([...texIds]);
    }
    if (!onUrgent()) await yieldToMain();

    this.roomController = new RoomController(
      this.manifest.salimFrame.matrix,
      this.manifest.rooms.roomOrigin,
      this.manifest.rooms.railBase,
      this.manifest.rooms.railX1,
      this.initialRoomCode,
    );

    this.uploadChunk(intChunk, false);
    this.uploadChunk(roomsChunk, true);
    this.flushDrawUniforms();
    await this.gpu.device.queue.onSubmittedWorkDone();
    this.interiorReady = true;
    this.staticBundlesDirty = true;
    sceneEdits.bump();
  }

  async warmDeferredInterior(): Promise<void> {
    // WebGPU bundles and pipelines are pre-warmed synchronously on upload
  }

  resize(tier: Tier, dpr: number, width: number, height: number): void {
    this.tier = tier;
    this.dpr = dpr;
    this.width = Math.max(1, width);
    this.height = Math.max(1, height);
    this.aspect = this.width / this.height;
    const pxW = Math.max(1, Math.round(this.width * this.dpr));
    const pxH = Math.max(1, Math.round(this.height * this.dpr));
    this.gpu.resizeTargets(pxW, pxH);
    this.rebuildBloomAndCompBindGroups();
    sceneEdits.bump();
  }

  applyTier(tier: Tier, dpr: number): void {
    const dprChanged = this.dpr !== dpr;
    this.tier = tier;
    this.dpr = dpr;
    if (dprChanged && this.width > 0 && this.height > 0 && this.gpu) {
      const pxW = Math.max(1, Math.round(this.width * this.dpr));
      const pxH = Math.max(1, Math.round(this.height * this.dpr));
      this.gpu.resizeTargets(pxW, pxH);
      this.rebuildBloomAndCompBindGroups();
    }
    sceneEdits.bump();
  }

  setAtmosphere(target: Look, snap = false): void {
    Object.assign(this.lookTarget, target);
    if (snap) {
      Object.assign(this.look, target);
      sceneEdits.bump();
    }
  }

  setTrading(target: Trading, snap = false): void {
    Object.assign(this.tradingTarget, target);
    if (snap) {
      Object.assign(this.trading, target);
      sceneEdits.bump();
    }
  }

  setSeason(season: Season, effectsEnabled: boolean, intensity: SeasonIntensity): void {
    this.activeSeason = season;
    this.seasonEffects = effectsEnabled;
    this.seasonIntensity = intensity;
    sceneEdits.bump();
  }

  triggerSeasonalBurst(_ndcX: number, _ndcY: number): boolean {
    // WebGPU path renders minimalist ambient particles without click firework bursts.
    return false;
  }

  setDuskOverride(v: number | null): void {
    this.duskOverride = v;
    sceneEdits.bump();
  }

  selectRoom(code: RoomCode, instant = false): void {
    this.initialRoomCode = code;
    this.roomController?.select(code, instant);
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
  }

  private recordStaticBundles(): void {
    const dev = this.gpu.device;
    const staticList: GpuMeshBatch[] = [];
    for (const b of this.batches) {
      if (b.isStatic && b.iBuf) {
        b.staticIdx = staticList.length;
        staticList.push(b);
      }
    }
    this.staticBatches = staticList;

    this.cullMetaBuf?.destroy();
    this.indirectArgsBuf?.destroy();
    const count = Math.max(1, staticList.length);
    this.cullMetaRaw = new ArrayBuffer(count * 48);
    this.cullMetaF32 = new Float32Array(this.cullMetaRaw);
    this.cullMetaU32 = new Uint32Array(this.cullMetaRaw);
    const argsInit = new Uint32Array(count * 5);

    for (let i = 0; i < staticList.length; i++) {
      const b = staticList[i];
      const fBase = i * 12;
      this.cullMetaF32[fBase] = b.worldSphere[0];
      this.cullMetaF32[fBase + 1] = b.worldSphere[1];
      this.cullMetaF32[fBase + 2] = b.worldSphere[2];
      this.cullMetaF32[fBase + 3] = b.worldSphere[3];
      this.cullMetaU32[fBase + 4] = b.indexCount;
      this.cullMetaU32[fBase + 5] = b.lod1Count;
      this.cullMetaU32[fBase + 6] = b.lod1First;
      this.cullMetaU32[fBase + 7] = b.instanceCount;
      this.cullMetaU32[fBase + 8] = b.visible ? 1 : 0;
      this.cullMetaU32[fBase + 9] = b.allowFrustumCull ? 1 : 0;
      this.cullMetaU32[fBase + 10] = 0;
      this.cullMetaU32[fBase + 11] = 0;

      argsInit[i * 5] = b.indexCount;
      argsInit[i * 5 + 1] = b.visible ? b.instanceCount : 0;
      argsInit[i * 5 + 2] = 0;
      argsInit[i * 5 + 3] = 0;
      argsInit[i * 5 + 4] = 0;
    }

    this.cullMetaBuf = this.gpu.createBuffer(this.cullMetaRaw, GPU_BUFFER_USAGE.STORAGE | GPU_BUFFER_USAGE.COPY_DST, 'cull-meta');
    this.indirectArgsBuf = this.gpu.createBuffer(argsInit, GPU_BUFFER_USAGE.STORAGE | GPU_BUFFER_USAGE.INDIRECT | GPU_BUFFER_USAGE.COPY_DST, 'indirect-args');
    this.cullBindGroup = dev.createBindGroup({
      layout: this.cullPipeline.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: this.cullUniformBuf } },
        { binding: 1, resource: { buffer: this.cullMetaBuf } },
        { binding: 2, resource: { buffer: this.indirectArgsBuf } },
      ],
    });
    this.cullMetaDirty = false;

    const desc = {
      colorFormats: [this.gpu.hdrFormat],
      depthStencilFormat: 'depth32float' as const,
      sampleCount: 1,
    };

    const rec = (passes: ScenePipelineKind[]): GPURenderBundle => {
      const enc = dev.createRenderBundleEncoder(desc);
      enc.setBindGroup(0, this.frameBindGroup);
      for (const pKind of passes) {
        for (const mode of ['single', 'window', 'instanced'] as const) {
          if (mode === 'window' && pKind !== 'opaqueCull') continue;
          const group = staticList
            .filter((b) => {
              const bMode = b.isInstanced ? 'instanced' : b.hasWinAttrs ? 'window' : 'single';
              return b.pipelineKind === pKind && bMode === mode;
            })
            .sort((a, b) =>
              (a.matDesc.mapId - b.matDesc.mapId) ||
              (a.matDesc.normalMapId - b.matDesc.normalMapId) ||
              (a.matDesc.roughnessMapId - b.matDesc.roughnessMapId),
            );
          if (!group.length) continue;
          enc.setPipeline(
            mode === 'instanced' ? this.pInst[pKind] : mode === 'window' ? this.pWindow : this.pSingle[pKind],
          );
          let lastTexBG: GPUBindGroup | null = null;
          for (const b of group) {
            enc.setBindGroup(1, this.drawBindGroup, [b.drawOffset]);
            if (b.texBindGroup !== lastTexBG) {
              enc.setBindGroup(2, b.texBindGroup);
              lastTexBG = b.texBindGroup;
            }
            enc.setVertexBuffer(0, b.vBuf0);
            if (mode === 'window' && b.vBuf1) enc.setVertexBuffer(1, b.vBuf1);
            else if (mode === 'instanced' && b.instanceBuf) enc.setVertexBuffer(1, b.instanceBuf);
            enc.setIndexBuffer(b.iBuf!, b.indexFormat);
            enc.drawIndexedIndirect(this.indirectArgsBuf!, b.staticIdx * 20);
          }
        }
      }
      return enc.finish();
    };

    this.staticOpaqueBundle = rec([
      'opaqueCull',
      'opaqueNoCull',
      'opaqueAlphaTestCull',
      'opaqueAlphaTestNoCull',
    ]);
    this.staticAlphaBundle = rec(['alpha', 'add']);
    this.staticBundlesDirty = false;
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
    this.lastDofWeight = dofWeight;
    this.simTime += dt;
    this.currentProgress = p;

    // 1. Ease atmosphere & trading looks
    const ease = 1 - Math.exp(-dt / 0.9);
    for (const k of LOOK_KEYS) {
      this.look[k] += (this.lookTarget[k] - this.look[k]) * ease;
      if (Math.abs(this.lookTarget[k] - this.look[k]) < 1e-3) this.look[k] = this.lookTarget[k];
    }
    for (const k of TRADE_KEYS) {
      this.trading[k] += (this.tradingTarget[k] - this.trading[k]) * ease;
      if (Math.abs(this.tradingTarget[k] - this.trading[k]) < 1e-3) this.trading[k] = this.tradingTarget[k];
    }

    // 2. Camera matrices (WebGPU NDC Z [0, 1])
    const camWorld = mat4CameraWorld(cam.position, cam.target, cam.rollRad);
    const camView = mat4Invert(camWorld);
    const camProj = mat4PrincipalProjection(
      cam.principalX,
      cam.principalY,
      cam.scaleK,
      this.width,
      this.height,
      cam.near,
      cam.far,
      true,
    );
    const viewProj = mat4Multiply(camProj, camView);
    const invViewProj = mat4Invert(viewProj);

    // 3. Dusk & Sky palette calculations (matching Sky.ts + World.ts exact formulas)
    const d = lerp(this.duskOverride ?? duskAt(p), this.look.duskTo, this.look.pin);
    const { day, night, cloud, rain, storm, haze } = this.look;
    const grey = Math.min(1, cloud * 0.85 + rain * 0.1 + storm * 0.1);
    const lightsVal = clamp(0.2 + d * 1.35, 0, 1) * (1 - day);
    const cityVal = Math.max(night, 0.8 * ramp(d, 0.62, 0.84)) * (1 - day);
    const wetVal = Math.min(1, rain * 1.3);
    const indoors = ramp(p, 0.556, 0.582) * (1 - ramp(p, 0.878, 0.9));

    const lK = LOOK_CONSTANTS;
    const sunEl = lerp(lerp(lK.sunEl[0], lK.sunEl[1], d), 58, day);
    const sunDir = computeSunDirection(SUN_AZIMUTH_DEG, sunEl);
    this.lastSunDir = sunDir;
    const skySunDir = day > 0
      ? computeSunDirection(SUN_AZIMUTH_DEG + 3, sunEl)
      : computeSunDirection(SUN_AZIMUTH_DEG + 3, SKY_SUN_ELEVATION_DEG);

    const sunR = lerp(lerp(1, 1, d), 1, day);
    const sunG = lerp(lerp(lK.sunG[0], lK.sunG[1], d), 0.96, day);
    const sunB = lerp(lerp(lK.sunB[0], lK.sunB[1], d), 0.9, day);
    const sCr = lerp(lerp(sunR, 0.92, cloud * 0.6), 0.7, night);
    const sCg = lerp(lerp(sunG, 0.93, cloud * 0.6), 0.84, night);
    const sCb = lerp(lerp(sunB, 0.95, cloud * 0.6), 0.86, night);
    let sunI = lerp(lerp(lK.sunI[0], lK.sunI[1], d), 4.4, day);
    sunI *= (1 - 0.78 * cloud) * (1 - 0.35 * storm) * (1 - 0.7 * night);
    sunI *= 1 - (0.85 + 0.15 * ramp(p, 0.72, 0.75)) * indoors;

    let hSkyR = lerp(lerp(lK.hemiSky[0][0], lK.hemiSky[1][0], d), 0.72, day);
    let hSkyG = lerp(lerp(lK.hemiSky[0][1], lK.hemiSky[1][1], d), 0.8, day);
    let hSkyB = lerp(lerp(lK.hemiSky[0][2], lK.hemiSky[1][2], d), 0.95, day);
    hSkyR = lerp(lerp(hSkyR, 0.38, night), 0.62, grey * 0.7);
    hSkyG = lerp(lerp(hSkyG, 0.52, night), 0.65, grey * 0.7);
    hSkyB = lerp(lerp(hSkyB, 0.52, night), 0.7, grey * 0.7);

    const g0 = hexLin(lK.hemiGround[0]), g1 = hexLin(lK.hemiGround[1]);
    const gDay = hexLin(0x5f5a48), gNight = hexLin(0x22302c);
    let hGndR = lerp(lerp(lerp(g0[0], g1[0], d), gDay[0], day), gNight[0], night);
    let hGndG = lerp(lerp(lerp(g0[1], g1[1], d), gDay[1], day), gNight[1], night);
    let hGndB = lerp(lerp(lerp(g0[2], g1[2], d), gDay[2], day), gNight[2], night);
    const hemiI = lerp(lerp(lK.hemiI[0], lK.hemiI[1], d), 1.25, day) * (1 + 0.3 * cloud) * (1 - 0.15 * rain - 0.25 * storm) * (1 - 0.1 * night);

    let fR = lerp(lerp(lK.fog[0][0], lK.fog[1][0], d), 0.66, day);
    let fG = lerp(lerp(lK.fog[0][1], lK.fog[1][1], d), 0.74, day);
    let fB = lerp(lerp(lK.fog[0][2], lK.fog[1][2], d), 0.84, day);
    fR = lerp(lerp(fR, 0.08, night), 0.42, grey * 0.8 * (1 - 0.6 * night));
    fG = lerp(lerp(fG, 0.12, night), 0.44, grey * 0.8 * (1 - 0.6 * night));
    fB = lerp(lerp(fB, 0.12, night), 0.47, grey * 0.8 * (1 - 0.6 * night));

    if (this.activeSeason !== 'normal' && this.seasonEffects) {
      const mood = SEASONAL_MOOD_RGB[this.activeSeason];
      const w = mood.blend * (1 - indoors);
      if (w > 0.001) {
        fR = lerp(fR, mood.fog[0], w); fG = lerp(fG, mood.fog[1], w); fB = lerp(fB, mood.fog[2], w);
        hSkyR = lerp(hSkyR, mood.sky[0], w); hSkyG = lerp(hSkyG, mood.sky[1], w); hSkyB = lerp(hSkyB, mood.sky[2], w);
        hGndR = lerp(hGndR, mood.ground[0], w); hGndG = lerp(hGndG, mood.ground[1], w); hGndB = lerp(hGndB, mood.ground[2], w);
      }
    }

    const h = cam.position.y;
    const fogMul = (1 - 0.15 * day) * (1 + 1.4 * haze + 0.6 * rain);
    const fogDens = lerp(0.00024, 0.000115, smoothstep(h, 40, 900)) * fogMul;

    const envIn = ramp(p, 0.574, 0.586) * (1 - ramp(p, 0.884, 0.896));
    const envOut = 1 - ramp(p, 0.562, 0.574) + ramp(p, 0.896, 0.908);
    let envI = lerp(lerp(lK.envI[0], lK.envI[1], d), 0.95, day) * (1 - 0.15 * cloud) * (1 - 0.25 * night);
    if (envIn > 0) envI = envIn * lerp(0.46, 0.55, ramp(p, 0.758, 0.79));
    else envI *= Math.min(1, envOut);

    // Populate Sky uniform buffer
    const sd = this.skyData;
    sd.set(invViewProj, 0);
    sd[16] = cam.position.x; sd[17] = cam.position.y; sd[18] = cam.position.z; sd[19] = this.simTime;
    const skyI = lerp(lerp(lK.skyI[0], lK.skyI[1], d), 1, day) * (1 - 0.12 * cloud - 0.15 * rain - 0.25 * storm) * (1 - 0.35 * night);
    sd[20] = skySunDir.x; sd[21] = skySunDir.y; sd[22] = skySunDir.z; sd[23] = skyI;
    const mixSkyCol = (key: keyof typeof SKY_PALETTE['dusk'], off: number, glowFade = 1) => {
      const cd = SKY_PALETTE.dusk[key], cy = SKY_PALETTE.day[key], cn = SKY_PALETTE.night[key], cg = SKY_PALETTE.grey[key];
      const gw = grey * (1 - 0.6 * night);
      sd[off] = lerp(lerp(lerp(cd[0], cy[0], day), cn[0], night), cg[0], gw) * glowFade;
      sd[off + 1] = lerp(lerp(lerp(cd[1], cy[1], day), cn[1], night), cg[1], gw) * glowFade;
      sd[off + 2] = lerp(lerp(lerp(cd[2], cy[2], day), cn[2], night), cg[2], gw) * glowFade;
      sd[off + 3] = 1;
    };
    mixSkyCol('zenith', 24);
    mixSkyCol('upper', 28);
    mixSkyCol('horizonSun', 32);
    mixSkyCol('horizonAnti', 36);
    mixSkyCol('belt', 40);
    mixSkyCol('shadow', 44);
    mixSkyCol('ground', 48);
    mixSkyCol('glow', 52, 1 - 0.92 * grey);
    const gap = Math.abs(h - CLOUD_ALT);
    const cloudOp = h > 250 ? smoothstep(gap, 60, 260) * smoothstep(h, 300, 700) : 0;
    sd[56] = Math.min(1, cloud * 1.1);
    sd[57] = grey;
    sd[58] = Math.min(0.85, 0.45 * storm + 0.15 * rain + 0.72 * night);
    sd[59] = cloudOp;
    this.gpu.device.queue.writeBuffer(this.skyBuf, 0, sd);

    // Downlights & Level
    const levelOn = lerp(-1, 13, Math.max(ramp(p, 0.4, 0.465), night));
    if (p > 0.49) this.downOn = Math.min(this.downlightCount + 1, this.downOn + dt / 0.04);
    else if (p < 0.47) this.downOn = 0;

    // Populate FrameUniforms buffer
    const fd = this.frameData;
    fd.set(viewProj, 0);
    fd[16] = cam.position.x; fd[17] = cam.position.y; fd[18] = cam.position.z; fd[19] = this.simTime;
    fd[20] = sunDir.x; fd[21] = sunDir.y; fd[22] = sunDir.z; fd[23] = sunI;
    fd[24] = sCr; fd[25] = sCg; fd[26] = sCb; fd[27] = 1 - 0.7 * Math.min(1, cloud + 0.2 * rain);
    fd[28] = hSkyR; fd[29] = hSkyG; fd[30] = hSkyB; fd[31] = hemiI;
    fd[32] = hGndR; fd[33] = hGndG; fd[34] = hGndB; fd[35] = envI;
    fd[36] = fR; fd[37] = fG; fd[38] = fB; fd[39] = fogDens;
    fd[40] = d; fd[41] = lightsVal; fd[42] = wetVal; fd[43] = cityVal;
    fd[44] = levelOn; fd[45] = this.downOn; fd[46] = this.manifest.downlightWash.intensity; fd[47] = envIn;
    const gs = this.manifest.groundShadow;
    fd[48] = gs.minX; fd[49] = gs.minZ; fd[50] = 1 / (gs.maxX - gs.minX); fd[51] = 1 / (gs.maxZ - gs.minZ);
    fd.set(this.manifest.downlightWash.toLocal, 52);
    fd.set(this.manifest.downlightWash.box, 68);
    fd[72] = Math.min(32, this.downlightCount); fd[73] = day; fd[74] = night; fd[75] = 0;
    const dlPositions = this.manifest.downlightWash.positions;
    for (let i = 0; i < Math.min(32, dlPositions.length); i++) {
      fd[76 + i * 4] = dlPositions[i][0];
      fd[76 + i * 4 + 1] = dlPositions[i][1];
      fd[76 + i * 4 + 2] = dlPositions[i][2];
      fd[76 + i * 4 + 3] = 1;
    }

    // Indoor lights (6 permanent slots at offset 204 = 76 + 128)
    const inLight = ramp(p, 0.52, 0.56) * (1 - ramp(p, 0.915, 0.945));
    const lobbyV = inLight * (1 - ramp(p, 0.763, 0.7766));
    const corridorV = p < 0.9 ? inLight : 0;
    const roomV = inLight;
    if (this.staticBundlesDirty) {
      this.recordStaticBundles();
    }

    // Update GPU cull uniforms (Gribb/Hartmann frustum planes from column-major viewProj)
    const vp = this.frameData;
    const cf = this.cullUniformF32;
    const cu = this.cullUniformU32;
    const setPlane = (idx: number, a: number, b: number, c: number, d: number) => {
      const l = Math.hypot(a, b, c) || 1;
      cf[idx * 4] = a / l;
      cf[idx * 4 + 1] = b / l;
      cf[idx * 4 + 2] = c / l;
      cf[idx * 4 + 3] = d / l;
    };
    setPlane(0, vp[3] + vp[0], vp[7] + vp[4], vp[11] + vp[8], vp[15] + vp[12]);
    setPlane(1, vp[3] - vp[0], vp[7] - vp[4], vp[11] - vp[8], vp[15] - vp[12]);
    setPlane(2, vp[3] + vp[1], vp[7] + vp[5], vp[11] + vp[9], vp[15] + vp[13]);
    setPlane(3, vp[3] - vp[1], vp[7] - vp[5], vp[11] - vp[9], vp[15] - vp[13]);
    setPlane(4, vp[2], vp[6], vp[10], vp[14]);
    setPlane(5, vp[3] - vp[2], vp[7] - vp[6], vp[11] - vp[10], vp[15] - vp[14]);
    cf[24] = cam.position.x;
    cf[25] = cam.position.y;
    cf[26] = cam.position.z;
    cf[27] = this.tier.name === 'high' ? 0.04 : 0.08;
    cu[28] = this.staticBatches.length;
    cu[29] = this.tier.name === 'high' && cam.position.y < 180 ? 1 : 0;
    this.gpu.device.queue.writeBuffer(this.cullUniformBuf, 0, this.cullUniformRaw);

    this.updateFrameLights(p, lobbyV, corridorV, roomV);
    this.updateVisibilityAndDynamics(p, dt, cam, lightsVal, night, d, lobbyV, corridorV, roomV);
    if (!this.roomOnly) {
      this.updateFxUniforms(p, cam, camWorld, indoors);
    }
    this.updateCompositeUniforms(dofWeight, cam.focusDistance, cam.near, cam.far, exposure, gradeSplit);
  }

  private updateFrameLights(_p: number, lobbyV: number, corridorV: number, roomV: number): void {
    const fd = this.frameData;
    const indoorList = this.manifest.indoorLights;
    for (let li = 0; li < Math.min(6, indoorList.length); li++) {
      const l = indoorList[li];
      const vScale = !this.interiorReady ? 0 : l.group === 'lobby' ? lobbyV : (l.group === 'corridor' || l.group === 'stair') ? corridorV : roomV;
      let lx = l.position[0], ly = l.position[1], lz = l.position[2];
      let dx = 0, dy = -1, dz = 0;
      if (this.interiorReady && (l.group === 'roomSpot' || l.group === 'roomFill')) {
        const rc = this.roomController;
        const wm = rc.roomWorldMatrix;
        const w = rc.currentWidth;
        const lp = l.group === 'roomSpot' ? rc.lightLocalPos : rc.fillLocalPos;
        const tz = l.group === 'roomSpot' ? rc.lightLocalPos[2] : Z_FACADE - 2.2;
        const ty = l.group === 'roomSpot' ? 0 : 0.8;
        lx = wm[0] * lp[0] + wm[4] * lp[1] + wm[8] * lp[2] + wm[12];
        ly = wm[1] * lp[0] + wm[5] * lp[1] + wm[9] * lp[2] + wm[13];
        lz = wm[2] * lp[0] + wm[6] * lp[1] + wm[10] * lp[2] + wm[14];
        const tx = wm[0] * (-w / 2) + wm[4] * ty + wm[8] * tz + wm[12];
        const tyW = wm[1] * (-w / 2) + wm[5] * ty + wm[9] * tz + wm[13];
        const tzW = wm[2] * (-w / 2) + wm[6] * ty + wm[10] * tz + wm[14];
        const vx = tx - lx, vy = tyW - ly, vz = tzW - lz;
        const vl = Math.hypot(vx, vy, vz) || 1;
        dx = vx / vl; dy = vy / vl; dz = vz / vl;
      } else if (l.target) {
        const vx = l.target[0] - lx, vy = l.target[1] - ly, vz = l.target[2] - lz;
        const vl = Math.hypot(vx, vy, vz) || 1;
        dx = vx / vl; dy = vy / vl; dz = vz / vl;
      }
      const pOff = 204 + li * 4;
      const cOff = 228 + li * 4;
      const dOff = 252 + li * 4;
      const coneOff = 276 + li * 4;
      fd[pOff] = lx; fd[pOff + 1] = ly; fd[pOff + 2] = lz; fd[pOff + 3] = l.decay;
      const inten = l.baseIntensity * vScale;
      fd[cOff] = l.color[0] * inten; fd[cOff + 1] = l.color[1] * inten; fd[cOff + 2] = l.color[2] * inten;
      fd[cOff + 3] = l.distance > 0 ? 1 / (l.distance * l.distance) : 0;
      const cosOuter = Math.cos(l.angle ?? 1);
      const cosInner = Math.cos((l.angle ?? 1) * (1 - (l.penumbra ?? 0.5)));
      fd[dOff] = dx; fd[dOff + 1] = dy; fd[dOff + 2] = dz; fd[dOff + 3] = cosOuter;
      fd[coneOff] = cosInner; fd[coneOff + 1] = 1 / Math.max(1e-4, cosInner - cosOuter); fd[coneOff + 2] = l.kind === 'spot' ? 1 : 0; fd[coneOff + 3] = 0;
    }

    const { hotel, mart, shops } = this.trading;
    const setWin = (idx: number, open: number, dusk: number) => {
      const o = 300 + idx * 4;
      fd[o] = open; fd[o + 1] = dusk;
    };
    setWin(1, shops * OPEN_LIGHT.shops, lerp(CLOSED_DUSK, 1, shops));
    setWin(2, shops * OPEN_LIGHT.upper, 1);
    setWin(3, shops * OPEN_LIGHT.shops, lerp(CLOSED_DUSK, 1, shops));
    setWin(4, hotel * OPEN_LIGHT.lobby, lerp(CLOSED_DUSK, 1, hotel));
    setWin(5, hotel * OPEN_LIGHT.rooms, 1);
    setWin(6, mart * OPEN_LIGHT.shops, lerp(CLOSED_DUSK, 1, mart));

    this.gpu.device.queue.writeBuffer(this.frameBuf, 0, fd, 0, 336);
  }

  private updateVisibilityAndDynamics(
    p: number,
    dt: number,
    cam: EngineCameraState,
    lightsVal: number,
    night: number,
    d: number,
    lobbyV: number,
    corridorV: number,
    roomV: number,
  ): void {
    const aloft = this.tier.lodScale < 1 && cam.position.y > 250;
    const intVisible = this.interiorReady && p > 0.47 && p < 0.96;
    const lobbyZoneVisible = intVisible && seenAt(ZONE_SEEN.lobby, p);
    const corridorZoneVisible = intVisible && seenAt(ZONE_SEEN.corridor, p);
    const roomZoneVisible = intVisible && seenAt(ZONE_SEEN.room, p);
    const spansMap = this.aspect >= 1 ? this.manifest.pvs.landscape : this.manifest.pvs.portrait;

    const signMul = Math.max(ramp(p, 0.37, 0.43), night);
    const blocksLight = lightsVal * Math.max(ramp(p, 0.2, 0.45), night);
    const lampOn = ramp(d, 0.18, 0.5);

    if (this.interiorReady) {
      this.roomController.update(dt);
      this.roomController.setDoor(ramp(p, DOOR_OPEN[0], DOOR_OPEN[1]) * (1 - ramp(p, 0.95, 0.96)));
      this.roomController.openCurtainsForExit(ramp(p, 0.874, 0.89));
      const street = p < 0.56 || p > 0.905;
      this.roomController.setStreetView(street);
      this.roomController.setFar(street && v3DistSq(cam.position, this.roomCentrePos) > ROOM_FAR * ROOM_FAR);
    }

    const doorOpen = ramp(p, 0.545, 0.572) * (1 - ramp(p, 0.9, 0.95));
    const doorEase = doorOpen * doorOpen * (3 - 2 * doorOpen);
    const fanE = smootherstep(ramp(p, 0.655, 0.7), 0, 1);

    let dirtyMinSlot = Number.POSITIVE_INFINITY;
    let dirtyMaxSlot = -1;
    const markSlotDirty = (slot: number) => {
      if (slot < dirtyMinSlot) dirtyMinSlot = slot;
      if (slot > dirtyMaxSlot) dirtyMaxSlot = slot;
    };

    for (const b of this.batches) {
      const desc = b.matDesc;
      // Material dynamic updates in uniform buffer
      let matChanged = false;
      if (desc.emissiveGroup === 'salimSign') {
        const s = b.emissiveScale * signMul;
        const bo = b.slotIndex * 64;
        this.drawF32[bo + 20] = b.baseEmissive[0] * s;
        this.drawF32[bo + 21] = b.baseEmissive[1] * s;
        this.drawF32[bo + 22] = b.baseEmissive[2] * s;
        matChanged = true;
      } else if (desc.emissiveGroup === 'lampHead') {
        const s = 6 * lampOn;
        const bo = b.slotIndex * 64;
        this.drawF32[bo + 20] = b.baseEmissive[0] * s;
        this.drawF32[bo + 21] = b.baseEmissive[1] * s;
        this.drawF32[bo + 22] = b.baseEmissive[2] * s;
        matChanged = true;
      } else if (desc.name === 'rows-signs') {
        const s = 1.3 * blocksLight;
        const bo = b.slotIndex * 64;
        this.drawF32[bo + 20] = b.baseEmissive[0] * s;
        this.drawF32[bo + 21] = b.baseEmissive[1] * s;
        this.drawF32[bo + 22] = b.baseEmissive[2] * s;
        matChanged = true;
      } else if (desc.name === 'mart-wings') {
        const s = 0.35 * lightsVal;
        const bo = b.slotIndex * 64;
        this.drawF32[bo + 20] = b.baseEmissive[0] * s;
        this.drawF32[bo + 21] = b.baseEmissive[1] * s;
        this.drawF32[bo + 22] = b.baseEmissive[2] * s;
        matChanged = true;
      } else if (desc.emissiveGroup === 'lobby' || desc.emissiveGroup === 'corridor' || desc.emissiveGroup === 'room') {
        const cs = desc.emissiveGroup === 'lobby' ? lobbyV : desc.emissiveGroup === 'corridor' ? corridorV : roomV;
        const bo = b.slotIndex * 64;
        this.drawF32[bo + 16] = b.baseColor[0] * cs;
        this.drawF32[bo + 17] = b.baseColor[1] * cs;
        this.drawF32[bo + 18] = b.baseColor[2] * cs;
        matChanged = true;
      }

      if (b.isStatic) {
        let vis = true;
        if (b.zone === 'lobby') vis = lobbyZoneVisible;
        else if (b.zone === 'corridor') vis = corridorZoneVisible;
        else if (ZONE_SEEN[b.zone]) vis = seenAt(ZONE_SEEN[b.zone], p);
        if (vis && b.nodeTag === 'aloftHidden' && aloft) vis = false;
        if (vis && b.nodeTag === 'entranceVeil' && lobbyZoneVisible) vis = false;
        if (vis && desc.kind === 'lampPool' && lightsVal <= 0.02) vis = false;
        if (vis && b.pvsIndex >= 0) {
          const spans = spansMap[String(b.pvsIndex)];
          if (spans && !seenAt(spans, p)) vis = false;
        }
        if (vis !== b.visible) {
          b.visible = vis;
          if (b.staticIdx >= 0 && this.cullMetaU32) {
            this.cullMetaU32[b.staticIdx * 12 + 8] = vis ? 1 : 0;
            this.cullMetaDirty = true;
          }
        }
        if (matChanged) {
          markSlotDirty(b.slotIndex);
        }
        continue;
      }

      // Dynamic node visibility & world matrices (scratch buffers avoid per-frame allocations)
      const tag = b.nodeTag;
      let vis = true;
      const bo = b.slotIndex * 64;
      if (tag === 'entranceDoorL' || tag === 'entranceDoorR') {
        const isL = tag === 'entranceDoorL';
        const hinge = isL ? this.manifest.doors.left.hingePos : this.manifest.doors.right.hingePos;
        const swing = (isL ? this.manifest.doors.left.swingRad : this.manifest.doors.right.swingRad) * doorEase;
        const hm = mat4ComposeTRSY(hinge[0], hinge[1], hinge[2], swing, 1, 1, 1, this.tmpMatA);
        const m1 = mat4Multiply(this.salimFrameMat, hm, this.tmpMatB);
        const wm = mat4Multiply(m1, b.baseWorldMatrix, this.tmpMatC);
        this.drawF32.set(wm, bo);
      } else if (tag.startsWith('keyCard:')) {
        vis = lobbyZoneVisible;
        if (vis) {
          const idx = Number(tag.split(':')[1] ?? '0');
          const base = this.manifest.keyCardBasePos?.[idx] ?? [0.004, 0.0045 + idx * 0.0011, 0.062];
          const pm = mat4ComposeTRSY(base[0] + fanE * idx * 0.012, base[1], base[2], fanE * (0.28 - idx * 0.26), 1, 1, 1, this.tmpMatA);
          const m1 = mat4Multiply(this.keyCardParentMat, pm, this.tmpMatB);
          const wm = mat4Multiply(m1, b.baseWorldMatrix, this.tmpMatC);
          this.drawF32.set(wm, bo);
        }
      } else if (tag === 'corridorFrontWall') {
        vis = corridorZoneVisible && this.roomController.corridorWallVisible;
      } else if (b.zone === 'room' && this.interiorReady) {
        const rc = this.roomController;
        vis = roomZoneVisible;
        if (vis && b.twinPoolKey) {
          const t = rc.getActivePropTransform(b.twinPoolKey);
          vis = t.visible;
          if (vis) {
            const m1 = mat4Multiply(rc.roomWorldMatrix, t.matrix, this.tmpMatA);
            const wm = mat4Multiply(m1, b.baseWorldMatrix, this.tmpMatB);
            this.drawF32.set(wm, bo);
          }
        } else if (vis) {
          vis = rc.isTagVisible(tag);
          if (vis) {
            let wm: Float32Array;
            if (tag === 'roomLeftWall' || tag === 'roomLeftWallMesh' || tag === 'roomBath' || tag.startsWith('roomShower')) {
              const m1 = mat4Multiply(rc.roomWorldMatrix, rc.leftWallMatrix, this.tmpMatA);
              wm = mat4Multiply(m1, b.baseWorldMatrix, this.tmpMatB);
            } else if (tag === 'roomDoor') {
              const m1 = mat4Multiply(rc.roomWorldMatrix, rc.doorMatrix, this.tmpMatA);
              wm = mat4Multiply(m1, b.baseWorldMatrix, this.tmpMatB);
            } else if (tag === 'roomShutter') {
              const m1 = mat4Multiply(rc.roomWorldMatrix, rc.shutterMatrix, this.tmpMatA);
              wm = mat4Multiply(m1, b.baseWorldMatrix, this.tmpMatB);
            } else if (tag.startsWith('roomScaled:')) {
              wm = mat4Multiply(rc.roomWorldMatrix, rc.scaledMatrix, this.tmpMatB);
            } else if (tag.startsWith('roomFitting:')) {
              const fIdx = Number(tag.split(':')[1] ?? '0');
              const lp = fIdx === 0 ? rc.lightLocalPos : rc.fillLocalPos;
              const fm = mat4ComposeTRSY(lp[0], ROOM_HEIGHT - 0.02, lp[2], 0, 1, 1, 1, this.tmpMatA);
              wm = mat4Multiply(rc.roomWorldMatrix, fm, this.tmpMatB);
            } else if (tag.startsWith('roomCurtainRail:') || tag.startsWith('roomCurtainPanel:')) {
              const parts = tag.split(':');
              const tone = parts[1] as 'navy' | 'sage';
              const st = rc.getCurtainState(tone);
              vis = st.visible;
              const baseGrp = mat4ComposeTRSY(this.manifest.rooms.railX1, 0, Z_FACADE - 0.015, Math.PI, st.scaleX, st.scaleY, 1, this.tmpMatA);
              let loc = baseGrp;
              if (tag.startsWith('roomCurtainPanel:')) {
                const idx = Number(parts[2] ?? '0');
                const offX = idx === 1 ? st.panel1OffsetX : 0;
                const pm = mat4ComposeTRSY(offX, 0, 0, 0, st.panelScaleX, 1, 1, this.tmpMatB);
                loc = mat4Multiply(baseGrp, pm, this.tmpMatC);
              }
              wm = mat4Multiply(rc.roomWorldMatrix, loc, this.tmpMatB);
            } else {
              wm = mat4Multiply(rc.roomWorldMatrix, b.baseWorldMatrix, this.tmpMatB);
            }
            this.drawF32.set(wm, bo);
          }
        }
      }
      b.visible = vis;
      if (vis || matChanged) {
        markSlotDirty(b.slotIndex);
      }
    }

    if (dirtyMaxSlot >= dirtyMinSlot) {
      const startByte = dirtyMinSlot * DRAW_STRIDE;
      const byteCount = (dirtyMaxSlot - dirtyMinSlot + 1) * DRAW_STRIDE;
      this.gpu.device.queue.writeBuffer(this.drawBuf, startByte, this.drawRaw, startByte, byteCount);
    }

    if (this.cullMetaDirty && this.cullMetaBuf && this.cullMetaRaw) {
      this.gpu.device.queue.writeBuffer(this.cullMetaBuf, 0, this.cullMetaRaw);
      this.cullMetaDirty = false;
    }
    if (this.staticBundlesDirty) {
      this.recordStaticBundles();
    }
  }

  private updateFxUniforms(
    p: number,
    cam: EngineCameraState,
    camWorld: Float32Array,
    indoors: number,
  ): void {
    const viewProj = this.frameData.subarray(0, 16);
    const fx = this.fxData;
    fx.set(viewProj, 0);
    fx[16] = camWorld[0]; fx[17] = camWorld[1]; fx[18] = camWorld[2]; fx[19] = 0;
    fx[20] = camWorld[4]; fx[21] = camWorld[5]; fx[22] = camWorld[6]; fx[23] = 0;
    fx[24] = -camWorld[8]; fx[25] = -camWorld[9]; fx[26] = -camWorld[10]; fx[27] = 0;
    fx[28] = cam.position.x; fx[29] = cam.position.y; fx[30] = cam.position.z; fx[31] = this.simTime;

    const belowCloud = 1 - ramp(cam.position.y, CLOUD_ALT - 300, CLOUD_ALT - 50);
    const rainAmt = this.tier.name !== 'low' ? this.look.rain * (1 - indoors) * belowCloud : 0;
    fx[32] = rainAmt; fx[33] = 0.32; fx[34] = 0.6; fx[35] = -0.35;

    const tierScale = this.tier.name === 'high' ? 1 : this.tier.name === 'medium' ? 0.65 : 0;
    const seasonScale = intensityScaleFor(this.seasonIntensity) * tierScale;
    const st = this.activeSeason !== 'normal' && this.seasonEffects && this.tier.name !== 'low'
      ? SEASON_STYLE[this.activeSeason]
      : null;
    const sAmt = st ? (1 - indoors) * belowCloud * seasonScale : 0;
    fx[36] = sAmt;
    fx[37] = st?.shape ?? 0;
    fx[38] = (st?.opacity ?? 0) * Math.min(1, sAmt);
    fx[39] = st?.twinkle ?? 0;
    fx[40] = st?.size ?? 7.4;
    fx[41] = st?.speed ?? -1;
    fx[42] = st?.sway ?? 0.7;
    fx[43] = 1;
    const cA = st ? [srgbCh(st.colorA[0]), srgbCh(st.colorA[1]), srgbCh(st.colorA[2])] : [1, 1, 1];
    const cB = st ? [srgbCh(st.colorB[0]), srgbCh(st.colorB[1]), srgbCh(st.colorB[2])] : [1, 1, 1];
    fx[44] = cA[0]; fx[45] = cA[1]; fx[46] = cA[2]; fx[47] = 1;
    fx[48] = cB[0]; fx[49] = cB[1]; fx[50] = cB[2]; fx[51] = 1;

    // WalkRings + Pin
    const grow = smoothstep(p, 0.9, 0.938);
    const walkAlpha = smoothstep(p, 0.895, 0.91) * (1 - smoothstep(p, 0.95, 0.958));
    RING_MINUTES.forEach((m, i) => {
      const t = clamp(grow * 1.6 - i * 0.3, 0, 1);
      this.walkRadii[i] = ringRadius(m) * (1 - Math.pow(1 - t, 3));
    });
    const ld = this.manifest.points.lobbyDoor;
    const gb = this.manifest.points.guestBay;
    const pinRev = ramp(p, 0.355, 0.4) * (1 - ramp(p, 0.49, 0.53));
    fx[52] = ld[0]; fx[53] = ld[1]; fx[54] = ld[2]; fx[55] = walkAlpha;
    fx[56] = this.walkRadii[0]; fx[57] = this.walkRadii[1]; fx[58] = this.walkRadii[2]; fx[59] = pinRev;
    fx[60] = gb[0]; fx[61] = gb[1]; fx[62] = gb[2]; fx[63] = this.walkMaxR;

    const cloudGap = Math.abs(cam.position.y - CLOUD_ALT);
    const cloudOp =
      cam.position.y > 300
        ? smoothstep(cloudGap, 60, 260) * smoothstep(cam.position.y, 300, 700)
        : 0;
    this.curWeatherFlags = {
      rainAmount: rainAmt,
      cloudsVisible:
        cloudOp > 0.002 &&
        (this.look.cloud > 0.01 || this.look.rain > 0.01 || this.look.storm > 0.01),
      seasonalActive: sAmt > 0.01,
      pinReveal: pinRev,
      walkAlpha,
    };
    this.gpu.device.queue.writeBuffer(this.fxBuf, 0, this.fxData, 0, 64);
  }

  private updateCompositeUniforms(
    dofWeight: number,
    focusDist: number,
    near: number,
    far: number,
    exposure: number,
    gradeSplit: number,
  ): void {
    const cd = this.compData;
    const pxW = this.gpu.width, pxH = this.gpu.height;
    const toEm = Math.max(this.look.night, 0.6 * Math.min(1, this.look.rain * 1.2));
    const sat = 1.2 * (1 - 0.12 * this.look.cloud - 0.06 * this.look.rain);
    const upscale = clamp(this.tier.dprCap / Math.max(0.5, this.dpr), 1, 2);
    const dofOn = (this.initOpts.dof ?? this.cachedDofQueryFlag ?? this.tier.dof) ? dofWeight : 0;
    const postEnabled = this.initOpts.post ?? this.cachedPostQueryFlag;
    const sharpenEnabled = this.initOpts.sharpen ?? this.cachedSharpenQueryFlag;
    const grainEnabled = this.initOpts.grain ?? this.cachedGrainQueryFlag;
    const bloomOn = !postEnabled ? 0 : (this.tier.bloom > 0 ? 0.9 : 0);

    cd[0] = 1 / pxW; cd[1] = 1 / pxH;
    cd[2] = exposure;
    cd[3] = !sharpenEnabled ? 0 : clamp(0.3 + 0.5 * (upscale - 1), 0.3, 0.8);
    cd[4] = dofOn;
    cd[5] = focusDist;
    cd[6] = near;
    cd[7] = far;
    cd[8] = bloomOn;
    cd[9] = gradeSplit;
    cd[10] = 1.1;
    cd[11] = sat;
    // shadowTint
    cd[12] = lerp(-0.012, -0.003, toEm);
    cd[13] = lerp(0.004, 0.006, toEm);
    cd[14] = lerp(0.022, 0.0025, toEm);
    cd[15] = 0;
    // highTint
    cd[16] = 0.02; cd[17] = 0.008; cd[18] = -0.014; cd[19] = 0;
    cd[20] = !grainEnabled ? 0 : 0.028;
    cd[21] = 0.32;
    cd[22] = 0.42;
    cd[23] = this.simTime;
    cd[24] = this.gpu.format.endsWith('-srgb') ? 1 : 0;
    this.gpu.device.queue.writeBuffer(this.compBuf, 0, cd);
  }

  render(_dt: number, settled: boolean): void {
    if (settled && this.lastCalls > 0) return;
    this.renderInternal(this.gpu.ctx.getCurrentTexture().createView());
  }

  renderIntoHdrPass(scenePass: GPURenderPassEncoder, drawSky = !this.roomOnly, drawFx = !this.roomOnly): { calls: number; triangles: number } {
    if (drawSky) {
      scenePass.setPipeline(this.skyPipeline);
      scenePass.setBindGroup(0, this.skyBindGroup);
      scenePass.draw(3);
    }

    if (this.staticOpaqueBundle && this.staticAlphaBundle) {
      scenePass.executeBundles([this.staticOpaqueBundle, this.staticAlphaBundle]);
    }

    let calls = drawSky ? 1 : 0;
    let triangles = 0;
    for (const b of this.staticBatches) {
      if (b.visible) {
        calls++;
        triangles += Math.round((b.indexCount / 3) * b.instanceCount);
      }
    }

    scenePass.setBindGroup(0, this.frameBindGroup);
    let lastDynPipe: GPURenderPipeline | null = null;
    for (const b of this.dynamicBatches) {
      if (!b.visible) continue;
      const pipe = b.isInstanced
        ? this.pInst[b.pipelineKind]
        : b.hasWinAttrs && b.pipelineKind === 'opaqueCull'
          ? this.pWindow
          : this.pSingle[b.pipelineKind];
      if (pipe !== lastDynPipe) {
        scenePass.setPipeline(pipe);
        lastDynPipe = pipe;
      }
      scenePass.setBindGroup(1, this.drawBindGroup, [b.drawOffset]);
      scenePass.setBindGroup(2, b.texBindGroup);
      scenePass.setVertexBuffer(0, b.vBuf0);
      if (b.hasWinAttrs && b.vBuf1) scenePass.setVertexBuffer(1, b.vBuf1);
      if (b.iBuf) {
        scenePass.setIndexBuffer(b.iBuf, b.indexFormat);
        scenePass.drawIndexed(b.indexCount, b.instanceCount, 0, 0, 0);
        triangles += Math.round((b.indexCount / 3) * b.instanceCount);
      } else {
        scenePass.draw(b.vertexCount, b.instanceCount, 0, 0);
        triangles += Math.round((b.vertexCount / 3) * b.instanceCount);
      }
      calls++;
    }

    if (drawFx) {
      if (this.curWeatherFlags.walkAlpha > 0.002) {
        scenePass.setPipeline(this.walkPipeline);
        scenePass.setBindGroup(0, this.fxBindGroup);
        scenePass.draw(6);
        calls++;
      }
      if (this.curWeatherFlags.pinReveal > 0.002) {
        scenePass.setPipeline(this.pinRingsPipeline);
        scenePass.setBindGroup(0, this.fxBindGroup);
        scenePass.draw(6);
        scenePass.setPipeline(this.pinBeamPipeline);
        scenePass.draw(6);
        calls += 2;
      }
      if (this.curWeatherFlags.rainAmount > 0.005) {
        scenePass.setPipeline(this.rainPipeline);
        scenePass.setBindGroup(0, this.fxBindGroup);
        scenePass.setVertexBuffer(0, this.rainBuf);
        scenePass.draw(this.rainVertCount);
        calls++;
      }
      if (this.curWeatherFlags.seasonalActive) {
        scenePass.setPipeline(this.seasonPipeline);
        scenePass.setBindGroup(0, this.fxBindGroup);
        scenePass.setVertexBuffer(0, this.seasonBuf);
        scenePass.draw(6, this.seasonCount, 0, 0);
        calls++;
      }
    }
    return { calls, triangles };
  }

  private renderInternal(swapView: GPUTextureView): void {
    const dev = this.gpu.device;
    this.gpu.pollTimestampReadback();
    const enc: GPUCommandEncoder = dev.createCommandEncoder({ label: 'frame' });

    if (this.staticBatches.length > 0 && this.cullBindGroup) {
      const cullPass = enc.beginComputePass({ label: 'gpu-cull' });
      cullPass.setPipeline(this.cullPipeline);
      cullPass.setBindGroup(0, this.cullBindGroup);
      cullPass.dispatchWorkgroups(Math.ceil(this.staticBatches.length / 64));
      cullPass.end();
    }

    // 1. HDR Render Pass (Sky -> Indirect Static Bundles -> Dynamic Draws -> FX Overlays)
    const scenePass = enc.beginRenderPass({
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
        depthStoreOp: this.tier.dof && this.lastDofWeight > 0.005 ? 'store' : 'discard',
      },
      timestampWrites: this.gpu.getTimestampWrites(),
    });

    const stats = this.renderIntoHdrPass(scenePass, !this.roomOnly, !this.roomOnly);
    scenePass.end();
    let calls = stats.calls;
    const triangles = stats.triangles;

    // 2. Single-pass Shared-Memory SPD Bloom downsample -> 4 upsample passes
    const postEnabled = this.initOpts.post ?? this.cachedPostQueryFlag;
    if (postEnabled && this.tier.bloom > 0) {
      const bp = enc.beginComputePass();
      if (this.bloomSpdPipe && this.bloomSpdBG) {
        const lvl0 = this.gpu.bloomDown[0];
        bp.setPipeline(this.bloomSpdPipe);
        bp.setBindGroup(0, this.bloomSpdBG);
        bp.dispatchWorkgroups(Math.ceil(lvl0.width / 16), Math.ceil(lvl0.height / 16));
      } else {
        bp.setPipeline(this.bloomDownPipe);
        for (let i = 0; i < 5; i++) {
          const lvl = this.gpu.bloomDown[i];
          bp.setBindGroup(0, this.bloomDownBGs[i]);
          bp.dispatchWorkgroups(Math.ceil(lvl.width / 8), Math.ceil(lvl.height / 8));
        }
      }
      bp.setPipeline(this.bloomUpPipe);
      for (let k = 0; k < this.bloomUpBGs.length; k++) {
        const lvl = this.gpu.bloomUp[3 - k];
        bp.setBindGroup(0, this.bloomUpBGs[k].g0);
        bp.setBindGroup(1, this.bloomUpBGs[k].g1);
        bp.dispatchWorkgroups(Math.ceil(lvl.width / 8), Math.ceil(lvl.height / 8));
      }
      bp.end();
    }

    // 3. Final Composite Render Pass onto Swapchain
    const compPass = enc.beginRenderPass({
      colorAttachments: [{
        view: swapView,
        loadOp: 'clear',
        storeOp: 'store',
        clearValue: [0, 0, 0, 1],
      }],
    });
    compPass.setPipeline(this.compPipeline);
    compPass.setBindGroup(0, this.compBindGroup);
    compPass.draw(3);
    compPass.end();
    calls++;

    this.gpu.resolveTimestamps(enc);
    dev.queue.submit([enc.finish()]);
    this.lastCalls = calls;
    this.lastTriangles = triangles;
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
      this.curWeatherFlags.cloudsVisible ||
      this.curWeatherFlags.rainAmount > 0.005 ||
      this.curWeatherFlags.seasonalActive ||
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
    key.add(this.downOn).add(this.lastSunDir.x).add(this.lastSunDir.y).add(this.lastSunDir.z);
    void this.currentProgress;
  }

  bench(n: number): number {
    const tmpTex = this.gpu.device.createTexture({
      size: [this.gpu.width, this.gpu.height, 1],
      format: this.gpu.format,
      usage: GPU_TEXTURE_USAGE.RENDER_ATTACHMENT,
      label: 'bench-target',
    });
    const tmpView = tmpTex.createView();
    const t0 = performance.now();
    for (let i = 0; i < n; i++) this.renderInternal(tmpView);
    const cpuAvg = (performance.now() - t0) / n;
    tmpTex.destroy();
    return this.gpu.lastGpuMs ?? cpuAvg;
  }

  getStats(): EngineStats {
    return {
      backend: 'webgpu',
      calls: this.lastCalls,
      triangles: this.lastTriangles,
      programs: 12,
      textures: this.texViews.size,
      gpuMs: this.gpu.lastGpuMs,
    };
  }

  benchWall(n = 24): Promise<{ cpuMs: number; gpuWallMs: number }> {
    return this.benchGpuWall(n);
  }

  async benchGpuWall(n = 24): Promise<{ cpuMs: number; gpuWallMs: number }> {
    const q = this.gpu.device.queue;
    await q.onSubmittedWorkDone();
    const tmpTex = this.gpu.device.createTexture({
      size: [this.gpu.width, this.gpu.height, 1],
      format: this.gpu.format,
      usage: GPU_TEXTURE_USAGE.RENDER_ATTACHMENT,
      label: 'bench-target',
    });
    const tmpView = tmpTex.createView();
    const t0 = performance.now();
    for (let i = 0; i < n; i++) this.renderInternal(tmpView);
    const cpuMs = (performance.now() - t0) / n;
    await q.onSubmittedWorkDone();
    const gpuWallMs = (performance.now() - t0) / n;
    tmpTex.destroy();
    return { cpuMs, gpuWallMs };
  }

  getDevice(): WebGpuDevice {
    return this.gpu;
  }

  dispose(): void {
    for (const b of this.batches) {
      if (b.ownsGeo) {
        b.vBuf0.destroy();
        b.vBuf1?.destroy();
        b.iBuf?.destroy();
      }
      b.instanceBuf?.destroy();
    }
    this.cullUniformBuf?.destroy();
    this.cullMetaBuf?.destroy();
    this.indirectArgsBuf?.destroy();
    this.frameBuf?.destroy();
    this.drawBuf?.destroy();
    this.skyBuf?.destroy();
    this.fxBuf?.destroy();
    this.rainBuf?.destroy();
    this.seasonBuf?.destroy();
    this.compBuf?.destroy();
    this.fallbackWhiteTex?.destroy();
    this.fallbackNormTex?.destroy();
    for (const t of this.texViews.values()) t.tex.destroy();
    this.ktx2PackCache.clear();
    if (this.ownsGpu) this.gpu.dispose();
  }
}
