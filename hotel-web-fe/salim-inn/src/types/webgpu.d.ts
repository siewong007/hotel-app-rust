export interface NavigatorGPU {
  readonly gpu?: GPU;
}

export interface GPU {
  requestAdapter(options?: GPURequestAdapterOptions): Promise<GPUAdapter | null>;
  getPreferredCanvasFormat(): GPUTextureFormat;
}

export interface GPURequestAdapterOptions {
  powerPreference?: 'low-power' | 'high-performance';
  forceFallbackAdapter?: boolean;
}

export interface GPUAdapter {
  readonly features: ReadonlySet<string>;
  readonly limits: Record<string, number>;
  requestDevice(descriptor?: GPUDeviceDescriptor): Promise<GPUDevice>;
}

export interface GPUDeviceDescriptor {
  requiredFeatures?: string[];
  requiredLimits?: Record<string, number>;
}

export interface GPUDevice {
  readonly features: ReadonlySet<string>;
  readonly limits: Record<string, number>;
  readonly queue: GPUQueue;
  readonly lost: Promise<{ reason: string; message: string }>;
  createBuffer(descriptor: GPUBufferDescriptor): GPUBuffer;
  createTexture(descriptor: GPUTextureDescriptor): GPUTexture;
  createSampler(descriptor?: GPUSamplerDescriptor): GPUSampler;
  createShaderModule(descriptor: { code: string; label?: string }): GPUShaderModule;
  createBindGroupLayout(descriptor: { entries: GPUBindGroupLayoutEntry[]; label?: string }): GPUBindGroupLayout;
  createPipelineLayout(descriptor: { bindGroupLayouts: GPUBindGroupLayout[]; label?: string }): GPUPipelineLayout;
  createRenderPipeline(descriptor: GPURenderPipelineDescriptor): GPURenderPipeline;
  createComputePipeline(descriptor: GPUComputePipelineDescriptor): GPUComputePipeline;
  createBindGroup(descriptor: GPUBindGroupDescriptor): GPUBindGroup;
  createCommandEncoder(descriptor?: { label?: string }): GPUCommandEncoder;
  createRenderBundleEncoder(descriptor: GPURenderBundleEncoderDescriptor): GPURenderBundleEncoder;
  createQuerySet(descriptor: { type: 'occlusion' | 'timestamp'; count: number }): GPUQuerySet;
  importExternalTexture?(descriptor: { source: VideoFrame | HTMLVideoElement }): GPUExternalTexture;
  pushErrorScope(filter: 'validation' | 'out-of-memory' | 'internal'): void;
  popErrorScope(): Promise<{ message: string } | null>;
  destroy(): void;
}

export interface GPUQueue {
  submit(commandBuffers: GPUCommandBuffer[]): void;
  writeBuffer(
    buffer: GPUBuffer,
    bufferOffset: number,
    data: ArrayBufferView | ArrayBuffer | SharedArrayBuffer,
    dataOffset?: number,
    size?: number,
  ): void;
  writeTexture(
    destination: { texture: GPUTexture; mipLevel?: number; origin?: [number, number, number]; aspect?: 'all' },
    data: ArrayBufferView | ArrayBuffer,
    dataLayout: { offset?: number; bytesPerRow: number; rowsPerImage?: number },
    size: [number, number, number?],
  ): void;
  copyExternalImageToTexture(
    source: { source: ImageBitmap | HTMLCanvasElement | OffscreenCanvas | VideoFrame; origin?: [number, number]; flipY?: boolean },
    destination: { texture: GPUTexture; mipLevel?: number; origin?: [number, number, number]; aspect?: 'all' },
    copySize: [number, number, number?],
  ): void;
  importExternalTexture?(descriptor: { source: unknown }): unknown;
  onSubmittedWorkDone(): Promise<void>;
}

export interface GPUCanvasContext {
  configure(config: {
    device: GPUDevice;
    format: GPUTextureFormat;
    alphaMode?: 'opaque' | 'premultiplied';
    usage?: number;
  }): void;
  unconfigure(): void;
  getCurrentTexture(): GPUTexture;
}

export type GPUTextureFormat =
  | 'r8unorm'
  | 'rg8unorm'
  | 'rgba8unorm'
  | 'rgba8unorm-srgb'
  | 'bgra8unorm'
  | 'bgra8unorm-srgb'
  | 'rg11b10ufloat'
  | 'rgba16float'
  | 'rgba32float'
  | 'bc7-rgba-unorm'
  | 'bc7-rgba-unorm-srgb'
  | 'astc-4x4-unorm'
  | 'astc-4x4-unorm-srgb'
  | 'depth24plus'
  | 'depth32float';

export interface GPUBufferDescriptor {
  size: number;
  usage: number;
  mappedAtCreation?: boolean;
  label?: string;
}

export interface GPUBuffer {
  readonly size: number;
  getMappedRange(offset?: number, size?: number): ArrayBuffer;
  unmap(): void;
  mapAsync(mode: number, offset?: number, size?: number): Promise<void>;
  destroy(): void;
}

export interface GPUTextureDescriptor {
  size: [number, number, number?];
  mipLevelCount?: number;
  sampleCount?: number;
  dimension?: '1d' | '2d' | '3d';
  format: GPUTextureFormat;
  usage: number;
  label?: string;
}

export interface GPUTexture {
  readonly width: number;
  readonly height: number;
  readonly format: GPUTextureFormat;
  createView(descriptor?: {
    format?: GPUTextureFormat;
    dimension?: '2d' | '2d-array' | 'cube';
    baseMipLevel?: number;
    mipLevelCount?: number;
    baseArrayLayer?: number;
    arrayLayerCount?: number;
  }): GPUTextureView;
  destroy(): void;
}

export interface GPUTextureView {}
export interface GPUExternalTexture {}
export interface GPUSampler {}
export interface GPUShaderModule {}
export interface GPUBindGroup {}
export interface GPUBindGroupLayout {}
export interface GPUPipelineLayout {}
export interface GPUCommandBuffer {}
export interface GPUQuerySet {
  destroy(): void;
}

export interface GPUSamplerDescriptor {
  addressModeU?: 'clamp-to-edge' | 'repeat' | 'mirror-repeat';
  addressModeV?: 'clamp-to-edge' | 'repeat' | 'mirror-repeat';
  magFilter?: 'nearest' | 'linear';
  minFilter?: 'nearest' | 'linear';
  mipmapFilter?: 'nearest' | 'linear';
  maxAnisotropy?: number;
}

export interface GPUBindGroupLayoutEntry {
  binding: number;
  visibility: number;
  buffer?: { type?: 'uniform' | 'storage' | 'read-only-storage'; hasDynamicOffset?: boolean };
  sampler?: { type?: 'filtering' | 'non-filtering' | 'comparison' };
  texture?: { sampleType?: 'float' | 'unfilterable-float' | 'depth'; viewDimension?: '2d'; multisampled?: boolean };
  externalTexture?: Record<string, never>;
  storageTexture?: { access?: 'write-only'; format: GPUTextureFormat; viewDimension?: '2d' };
}

export interface GPUBindGroupDescriptor {
  layout: GPUBindGroupLayout;
  entries: Array<{
    binding: number;
    resource: GPUSampler | GPUTextureView | GPUExternalTexture | { buffer: GPUBuffer; offset?: number; size?: number };
  }>;
  label?: string;
}

export interface GPUVertexAttribute {
  format: string;
  offset: number;
  shaderLocation: number;
}

export interface GPUVertexBufferLayout {
  arrayStride: number;
  stepMode?: 'vertex' | 'instance';
  attributes: GPUVertexAttribute[];
}

export interface GPUBlendState {
  color: { srcFactor: string; dstFactor: string; operation?: string };
  alpha: { srcFactor: string; dstFactor: string; operation?: string };
}

export interface GPURenderPipelineDescriptor {
  layout: GPUPipelineLayout | 'auto';
  label?: string;
  vertex: {
    module: GPUShaderModule;
    entryPoint: string;
    buffers?: GPUVertexBufferLayout[];
  };
  fragment?: {
    module: GPUShaderModule;
    entryPoint: string;
    targets: Array<{
      format: GPUTextureFormat;
      blend?: GPUBlendState;
      writeMask?: number;
    }>;
  };
  primitive?: {
    topology?: 'point-list' | 'line-list' | 'triangle-list';
    cullMode?: 'none' | 'front' | 'back';
    frontFace?: 'ccw' | 'cw';
  };
  depthStencil?: {
    format: GPUTextureFormat;
    depthWriteEnabled: boolean;
    depthCompare: 'less' | 'less-equal' | 'always' | 'greater';
  };
  multisample?: { count: number };
}

export interface GPURenderPipeline {
  getBindGroupLayout(index: number): GPUBindGroupLayout;
}

export interface GPUComputePipelineDescriptor {
  layout: GPUPipelineLayout | 'auto';
  compute: { module: GPUShaderModule; entryPoint: string };
  label?: string;
}

export interface GPUComputePipeline {
  getBindGroupLayout(index: number): GPUBindGroupLayout;
}

export interface GPURenderBundle {}

export interface GPURenderBundleEncoderDescriptor {
  colorFormats: GPUTextureFormat[];
  depthStencilFormat?: GPUTextureFormat;
  sampleCount?: number;
}

export interface GPURenderEncoderCommon {
  setPipeline(pipeline: GPURenderPipeline): void;
  setBindGroup(index: number, bindGroup: GPUBindGroup, dynamicOffsets?: number[]): void;
  setVertexBuffer(slot: number, buffer: GPUBuffer, offset?: number, size?: number): void;
  setIndexBuffer(buffer: GPUBuffer, indexFormat: 'uint16' | 'uint32', offset?: number, size?: number): void;
  readonly buffer?: GPUBufferDescriptor;
  draw(vertexCount: number, instanceCount?: number, firstVertex?: number, firstInstance?: number): void;
  drawIndexed(indexCount: number, instanceCount?: number, firstIndex?: number, baseVertex?: number, firstInstance?: number): void;
  drawIndirect?(indirectBuffer: GPUBuffer, indirectOffset: number): void;
  drawIndexedIndirect(indirectBuffer: GPUBuffer, indirectOffset: number): void;
}

export interface GPURenderBundleEncoder extends GPURenderEncoderCommon {
  finish(): GPURenderBundle;
}

export interface GPURenderPassEncoder extends GPURenderEncoderCommon {
  setViewport(x: number, y: number, w: number, h: number, minDepth: number, maxDepth: number): void;
  setScissorRect(x: number, y: number, w: number, h: number): void;
  executeBundles(bundles: GPURenderBundle[]): void;
  end(): void;
}

export interface GPUComputePassEncoder {
  setPipeline(pipeline: GPUComputePipeline): void;
  setBindGroup(index: number, bindGroup: GPUBindGroup): void;
  dispatchWorkgroups(x: number, y?: number, z?: number): void;
  dispatchWorkgroupsIndirect?(indirectBuffer: GPUBuffer, indirectOffset: number): void;
  end(): void;
}

export interface GPUCommandEncoder {
  beginComputePass(descriptor?: { label?: string }): GPUComputePassEncoder;
  beginRenderPass(descriptor: {
    colorAttachments: Array<{
      view: GPUTextureView;
      resolveTarget?: GPUTextureView;
      clearValue?: [number, number, number, number] | { r: number; g: number; b: number; a: number };
      loadOp: 'clear' | 'load';
      storeOp: 'store' | 'discard';
    }>;
    depthStencilAttachment?: {
      view: GPUTextureView;
      depthClearValue?: number;
      depthLoadOp?: 'clear' | 'load';
      depthStoreOp?: 'store' | 'discard';
    };
    timestampWrites?: { querySet: GPUQuerySet; beginningOfPassWriteIndex?: number; endOfPassWriteIndex?: number };
  }): GPURenderPassEncoder;
  beginComputePass(descriptor?: {
    timestampWrites?: { querySet: GPUQuerySet; beginningOfPassWriteIndex?: number; endOfPassWriteIndex?: number };
  }): GPUComputePassEncoder;
  copyBufferToBuffer(src: GPUBuffer, srcOffset: number, dst: GPUBuffer, dstOffset: number, size: number): void;
  clearBuffer?(buffer: GPUBuffer, offset?: number, size?: number): void;
  resolveQuerySet(querySet: GPUQuerySet, firstQuery: number, queryCount: number, dstBuffer: GPUBuffer, dstOffset: number): void;
  finish(): GPUCommandBuffer;
}
