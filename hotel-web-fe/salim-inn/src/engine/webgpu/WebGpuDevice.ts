import type {
  GPUAdapter,
  GPUBuffer,
  GPUCanvasContext,
  GPUDevice,
  GPUQuerySet,
  GPURenderPipeline,
  GPUSampler,
  GPUTexture,
  GPUTextureFormat,
  GPUTextureView,
  NavigatorGPU,
} from '../../types/webgpu';
import type { ParsedKtx2 } from './ktx2';
import mipmapWgsl from './shaders/mipmap.wgsl?raw';

export type CanvasLike = HTMLCanvasElement | OffscreenCanvas;

export const GPU_BUFFER_USAGE = {
  MAP_READ: 0x0001,
  COPY_SRC: 0x0004,
  COPY_DST: 0x0008,
  INDEX: 0x0010,
  VERTEX: 0x0020,
  UNIFORM: 0x0040,
  STORAGE: 0x0080,
  INDIRECT: 0x0100,
  QUERY_RESOLVE: 0x0200,
} as const;

export const GPU_TEXTURE_USAGE = {
  COPY_SRC: 0x0001,
  COPY_DST: 0x0002,
  TEXTURE_BINDING: 0x0004,
  STORAGE_BINDING: 0x0008,
  RENDER_ATTACHMENT: 0x0010,
} as const;

export const GPU_SHADER_STAGE = {
  VERTEX: 0x1,
  FRAGMENT: 0x2,
  COMPUTE: 0x4,
} as const;

export const GPU_MAP_MODE = {
  READ: 0x0001,
} as const;

export interface BloomLevel {
  tex: GPUTexture;
  view: GPUTextureView;
  width: number;
  height: number;
}

export class WebGpuDevice {
  readonly canvas: CanvasLike;
  readonly adapter: GPUAdapter;
  readonly device: GPUDevice;
  readonly ctx: GPUCanvasContext;
  readonly format: GPUTextureFormat;
  readonly hdrFormat: GPUTextureFormat;
  readonly hasTimestamps: boolean;
  readonly hasBc7: boolean;
  readonly hasAstc: boolean;

  width = 1;
  height = 1;

  hdrResolveTex!: GPUTexture;
  hdrResolveView!: GPUTextureView;
  depthTex!: GPUTexture;
  depthView!: GPUTextureView;

  bloomDown: BloomLevel[] = [];
  bloomUp: BloomLevel[] = [];
  bloomParamsBufs: GPUBuffer[] = [];

  private mipPipeline: GPURenderPipeline;
  private mipPipelineSrgb: GPURenderPipeline;
  private mipSampler: GPUSampler;

  private tsQuery: GPUQuerySet | null = null;
  private tsResolveBuf: GPUBuffer | null = null;
  private tsReadBuf: GPUBuffer | null = null;
  private tsMapping = false;
  lastGpuMs: number | undefined;
  onDeviceLost: ((msg: string) => void) | null = null;

  private constructor(
    canvas: CanvasLike,
    adapter: GPUAdapter,
    device: GPUDevice,
    ctx: GPUCanvasContext,
    format: GPUTextureFormat,
  ) {
    this.canvas = canvas;
    this.adapter = adapter;
    this.device = device;
    this.ctx = ctx;
    this.format = format;
    this.hasTimestamps = device.features.has('timestamp-query');
    this.hasBc7 = device.features.has('texture-compression-bc');
    this.hasAstc = device.features.has('texture-compression-astc');
    this.hdrFormat = device.features.has('rg11b10ufloat-renderable') ? 'rg11b10ufloat' : 'rgba16float';

    void device.lost.then((info) => {
      if (info.reason !== 'destroyed') {
        this.onDeviceLost?.(info.message || info.reason);
      }
    });

    const mipMod = device.createShaderModule({ code: mipmapWgsl, label: 'mipmap' });
    this.mipPipeline = device.createRenderPipeline({
      label: 'mipmap-blit',
      layout: 'auto',
      vertex: { module: mipMod, entryPoint: 'vs' },
      fragment: { module: mipMod, entryPoint: 'fs', targets: [{ format: 'rgba8unorm' }] },
      primitive: { topology: 'triangle-list' },
    });
    this.mipPipelineSrgb = device.createRenderPipeline({
      label: 'mipmap-blit-srgb',
      layout: 'auto',
      vertex: { module: mipMod, entryPoint: 'vs' },
      fragment: { module: mipMod, entryPoint: 'fs', targets: [{ format: 'rgba8unorm-srgb' }] },
      primitive: { topology: 'triangle-list' },
    });
    this.mipSampler = device.createSampler({
      magFilter: 'linear',
      minFilter: 'linear',
      addressModeU: 'clamp-to-edge',
      addressModeV: 'clamp-to-edge',
    });

    if (this.hasTimestamps) {
      this.tsQuery = device.createQuerySet({ type: 'timestamp', count: 2 });
      this.tsResolveBuf = device.createBuffer({
        size: 16,
        usage: GPU_BUFFER_USAGE.QUERY_RESOLVE | GPU_BUFFER_USAGE.COPY_SRC,
      });
      this.tsReadBuf = device.createBuffer({
        size: 16,
        usage: GPU_BUFFER_USAGE.COPY_DST | GPU_BUFFER_USAGE.MAP_READ,
      });
    }
  }

  static async create(canvas: CanvasLike, pxW: number, pxH: number): Promise<WebGpuDevice> {
    const gpu = (globalThis.navigator as unknown as NavigatorGPU)?.gpu;
    if (!gpu) throw new Error('WebGPU not supported in this context');
    const adapter = await gpu.requestAdapter({ powerPreference: 'high-performance' });
    if (!adapter) throw new Error('No WebGPU adapter available');

    const wantFeatures: string[] = [];
    for (const f of ['timestamp-query', 'texture-compression-bc', 'texture-compression-astc', 'rg11b10ufloat-renderable']) {
      if (adapter.features.has(f)) wantFeatures.push(f);
    }
    const requiredLimits: Record<string, number> = {};
    if ((adapter.limits.maxStorageTexturesPerShaderStage ?? 4) >= 5) {
      requiredLimits.maxStorageTexturesPerShaderStage = Math.min(8, adapter.limits.maxStorageTexturesPerShaderStage);
    }
    const device = await adapter.requestDevice({ requiredFeatures: wantFeatures, requiredLimits });
    const ctx = canvas.getContext('webgpu') as unknown as GPUCanvasContext | null;
    if (!ctx) throw new Error('Failed to obtain WebGPU canvas context');
    const w = Math.max(1, Math.floor(pxW));
    const h = Math.max(1, Math.floor(pxH));
    canvas.width = w;
    canvas.height = h;
    const format = gpu.getPreferredCanvasFormat();
    ctx.configure({
      device,
      format,
      alphaMode: 'opaque',
      usage: GPU_TEXTURE_USAGE.RENDER_ATTACHMENT,
    });
    // Probe swapchain presentation (detects headless SwiftShader / missing SharedImage backing early)
    device.pushErrorScope('validation');
    ctx.getCurrentTexture().createView();
    const swapErr = await device.popErrorScope();
    if (swapErr) {
      device.destroy();
      throw new Error(`WebGPU canvas swapchain unsupported: ${swapErr.message}`);
    }
    const inst = new WebGpuDevice(canvas, adapter, device, ctx, format);
    inst.resizeTargets(w, h);
    return inst;
  }

  resizeTargets(pxW: number, pxH: number): void {
    const w = Math.max(1, Math.floor(pxW));
    const h = Math.max(1, Math.floor(pxH));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
      this.ctx.configure({
        device: this.device,
        format: this.format,
        alphaMode: 'opaque',
        usage: GPU_TEXTURE_USAGE.RENDER_ATTACHMENT,
      });
    }
    if (w === this.width && h === this.height && this.hdrResolveTex) return;
    this.width = w;
    this.height = h;

    this.hdrResolveTex?.destroy();
    this.depthTex?.destroy();
    for (const b of this.bloomDown) b.tex.destroy();
    for (const b of this.bloomUp) b.tex.destroy();

    this.hdrResolveTex = this.device.createTexture({
      label: 'hdr-color',
      size: [w, h, 1],
      sampleCount: 1,
      format: this.hdrFormat,
      usage: GPU_TEXTURE_USAGE.RENDER_ATTACHMENT | GPU_TEXTURE_USAGE.TEXTURE_BINDING,
    });
    this.hdrResolveView = this.hdrResolveTex.createView();

    this.depthTex = this.device.createTexture({
      label: 'depth-z',
      size: [w, h, 1],
      sampleCount: 1,
      format: 'depth32float',
      usage: GPU_TEXTURE_USAGE.RENDER_ATTACHMENT | GPU_TEXTURE_USAGE.TEXTURE_BINDING,
    });
    this.depthView = this.depthTex.createView();

    // 5-level half-resolution bloom mip chain
    this.bloomDown = [];
    this.bloomUp = [];
    let bw = Math.max(2, w >> 1);
    let bh = Math.max(2, h >> 1);
    for (let i = 0; i < 5; i++) {
      const td = this.device.createTexture({
        label: `bloom-down-${i}`,
        size: [bw, bh, 1],
        format: 'rgba16float',
        usage: GPU_TEXTURE_USAGE.TEXTURE_BINDING | GPU_TEXTURE_USAGE.STORAGE_BINDING,
      });
      this.bloomDown.push({ tex: td, view: td.createView(), width: bw, height: bh });

      const tu = this.device.createTexture({
        label: `bloom-up-${i}`,
        size: [bw, bh, 1],
        format: 'rgba16float',
        usage: GPU_TEXTURE_USAGE.TEXTURE_BINDING | GPU_TEXTURE_USAGE.STORAGE_BINDING,
      });
      this.bloomUp.push({ tex: tu, view: tu.createView(), width: bw, height: bh });

      bw = Math.max(2, bw >> 1);
      bh = Math.max(2, bh >> 1);
    }

    if (this.bloomParamsBufs.length === 0) {
      for (let i = 0; i < 10; i++) {
        this.bloomParamsBufs.push(
          this.device.createBuffer({
            size: 32,
            usage: GPU_BUFFER_USAGE.UNIFORM | GPU_BUFFER_USAGE.COPY_DST,
          }),
        );
      }
    }
  }

  createBuffer(data: ArrayBufferView | ArrayBuffer, usage: number, label?: string): GPUBuffer {
    const src = data instanceof ArrayBuffer
      ? new Uint8Array(data)
      : new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    const aligned = Math.max(4, (src.byteLength + 3) & ~3);
    const buf = this.device.createBuffer({
      size: aligned,
      usage,
      mappedAtCreation: true,
      label,
    });
    new Uint8Array(buf.getMappedRange()).set(src);
    buf.unmap();
    return buf;
  }

  uploadKtx2Texture(parsed: ParsedKtx2, label?: string): { tex: GPUTexture; view: GPUTextureView } {
    const tex = this.device.createTexture({
      label,
      size: [parsed.width, parsed.height, 1],
      mipLevelCount: parsed.mips.length,
      format: parsed.gpuFormat,
      usage: GPU_TEXTURE_USAGE.TEXTURE_BINDING | GPU_TEXTURE_USAGE.COPY_DST,
    });
    for (let level = 0; level < parsed.mips.length; level++) {
      const mw = Math.max(1, parsed.width >> level);
      const mh = Math.max(1, parsed.height >> level);
      const bx = Math.ceil(mw / parsed.blockWidth);
      const by = Math.ceil(mh / parsed.blockHeight);
      this.device.queue.writeTexture(
        { texture: tex, mipLevel: level },
        parsed.mips[level],
        { bytesPerRow: bx * parsed.bytesPerBlock, rowsPerImage: by },
        [bx * parsed.blockWidth, by * parsed.blockHeight, 1],
      );
    }
    return { tex, view: tex.createView() };
  }

  uploadBitmapTexture(
    bitmap: ImageBitmap,
    srgb: boolean,
    mipmaps: boolean,
    label?: string,
  ): { tex: GPUTexture; view: GPUTextureView } {
    const w = bitmap.width;
    const h = bitmap.height;
    const mips = mipmaps ? Math.floor(Math.log2(Math.max(w, h))) + 1 : 1;
    const format: GPUTextureFormat = srgb ? 'rgba8unorm-srgb' : 'rgba8unorm';
    const pipeline = srgb ? this.mipPipelineSrgb : this.mipPipeline;
    const tex = this.device.createTexture({
      label,
      size: [w, h, 1],
      mipLevelCount: mips,
      format,
      usage:
        GPU_TEXTURE_USAGE.TEXTURE_BINDING |
        GPU_TEXTURE_USAGE.COPY_DST |
        GPU_TEXTURE_USAGE.RENDER_ATTACHMENT,
    });
    try {
      this.device.queue.copyExternalImageToTexture(
        { source: bitmap, flipY: false },
        { texture: tex, mipLevel: 0 },
        [w, h, 1],
      );
    } finally {
      bitmap.close();
    }
    if (mips > 1) {
      const enc = this.device.createCommandEncoder({ label: `mips-${label ?? ''}` });
      for (let level = 1; level < mips; level++) {
        const srcView = tex.createView({ baseMipLevel: level - 1, mipLevelCount: 1 });
        const dstView = tex.createView({ baseMipLevel: level, mipLevelCount: 1 });
        const bg = this.device.createBindGroup({
          layout: pipeline.getBindGroupLayout(0),
          entries: [
            { binding: 0, resource: srcView },
            { binding: 1, resource: this.mipSampler },
          ],
        });
        const pass = enc.beginRenderPass({
          colorAttachments: [{ view: dstView, loadOp: 'clear', storeOp: 'store', clearValue: [0, 0, 0, 1] }],
        });
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, bg);
        pass.draw(3);
        pass.end();
      }
      this.device.queue.submit([enc.finish()]);
    }
    return { tex, view: tex.createView() };
  }

  getTimestampWrites(): { querySet: GPUQuerySet; beginningOfPassWriteIndex: number; endOfPassWriteIndex: number } | undefined {
    if (!this.tsQuery) return undefined;
    return { querySet: this.tsQuery, beginningOfPassWriteIndex: 0, endOfPassWriteIndex: 1 };
  }

  resolveTimestamps(enc: {
    resolveQuerySet: (qs: GPUQuerySet, first: number, count: number, dst: GPUBuffer, off: number) => void;
    copyBufferToBuffer: (src: GPUBuffer, sOff: number, dst: GPUBuffer, dOff: number, sz: number) => void;
  }): void {
    if (!this.tsQuery || !this.tsResolveBuf || !this.tsReadBuf || this.tsMapping) return;
    enc.resolveQuerySet(this.tsQuery, 0, 2, this.tsResolveBuf, 0);
    enc.copyBufferToBuffer(this.tsResolveBuf, 0, this.tsReadBuf, 0, 16);
  }

  pollTimestampReadback(): void {
    if (!this.tsReadBuf || this.tsMapping) return;
    this.tsMapping = true;
    const buf = this.tsReadBuf;
    void buf.mapAsync(GPU_MAP_MODE.READ).then(
      () => {
        const times = new BigUint64Array(buf.getMappedRange());
        const dtNs = Number(times[1] - times[0]);
        if (dtNs > 0 && dtNs < 250_000_000) {
          this.lastGpuMs = dtNs / 1e6;
        }
        buf.unmap();
        this.tsMapping = false;
      },
      () => {
        this.tsMapping = false;
      },
    );
  }

  dispose(): void {
    this.hdrResolveTex?.destroy();
    this.depthTex?.destroy();
    for (const b of this.bloomDown) b.tex.destroy();
    for (const b of this.bloomUp) b.tex.destroy();
    for (const b of this.bloomParamsBufs) b.destroy();
    this.tsQuery?.destroy();
    this.tsResolveBuf?.destroy();
    this.tsReadBuf?.destroy();
    this.device.destroy();
  }
}
