import type { GPUTextureFormat } from '../../types/webgpu';
import { decompressKtx2TextureMips, withKtx2ScratchMips, type SyncOnly } from './ktx2ZstdWasm';

const KTX2_ID = [0xab, 0x4b, 0x54, 0x58, 0x20, 0x32, 0x30, 0xbb, 0x0d, 0x0a, 0x1a, 0x0a];

const VK_FORMAT_TO_WEBGPU: Record<number, { format: GPUTextureFormat; blockWidth: number; blockHeight: number; bytesPerBlock: number }> = {
  145: { format: 'bc7-rgba-unorm', blockWidth: 4, blockHeight: 4, bytesPerBlock: 16 },
  146: { format: 'bc7-rgba-unorm-srgb', blockWidth: 4, blockHeight: 4, bytesPerBlock: 16 },
  157: { format: 'astc-4x4-unorm', blockWidth: 4, blockHeight: 4, bytesPerBlock: 16 },
  158: { format: 'astc-4x4-unorm-srgb', blockWidth: 4, blockHeight: 4, bytesPerBlock: 16 },
};

export interface ParsedKtx2 {
  width: number;
  height: number;
  gpuFormat: GPUTextureFormat;
  blockWidth: number;
  blockHeight: number;
  bytesPerBlock: number;
  mips: Uint8Array[];
}

export function parseKtx2(input: ArrayBuffer | Uint8Array): ParsedKtx2 {
  const { width, height, fmt, supercompression, rawMips } = parseKtx2Container(input);
  if (supercompression !== 0) {
    throw new Error(`Unsupported KTX2 supercompressionScheme: ${supercompression}`);
  }

  return {
    width,
    height,
    gpuFormat: fmt.format,
    blockWidth: fmt.blockWidth,
    blockHeight: fmt.blockHeight,
    bytesPerBlock: fmt.bytesPerBlock,
    mips: rawMips.map((entry) => entry.payload),
  };
}

/**
 * Async KTX2 parser supporting both uncompressed (`0`) and lazily WASM-decompressed Zstd (`2`) mips.
 */
export async function parseKtx2Async(input: ArrayBuffer | Uint8Array): Promise<ParsedKtx2> {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  const { width, height, fmt, supercompression, rawMips } = parseKtx2Container(bytes);
  if (supercompression !== 0 && supercompression !== 2) {
    throw new Error(`Unsupported KTX2 supercompressionScheme: ${supercompression}`);
  }

  const mips =
    supercompression === 0
      ? rawMips.map((entry) => entry.payload)
      : await decompressKtx2TextureMips(bytes);

  return {
    width,
    height,
    gpuFormat: fmt.format,
    blockWidth: fmt.blockWidth,
    blockHeight: fmt.blockHeight,
    bytesPerBlock: fmt.bytesPerBlock,
    mips,
  };
}

/**
 * Decodes all KTX2 mips into WASM linear scratch memory (zero JS heap copies when `scheme === 2`)
 * and invokes `upload` synchronously before scratch memory is reused.
 */
export async function parseAndUploadKtx2Async<T>(
  input: ArrayBuffer | Uint8Array,
  upload: (parsed: ParsedKtx2) => SyncOnly<T>,
): Promise<SyncOnly<T>> {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  const { width, height, fmt, supercompression, rawMips } = parseKtx2Container(bytes);
  if (supercompression !== 0 && supercompression !== 2) {
    throw new Error(`Unsupported KTX2 supercompressionScheme: ${supercompression}`);
  }

  if (supercompression === 0) {
    return upload({
      width,
      height,
      gpuFormat: fmt.format,
      blockWidth: fmt.blockWidth,
      blockHeight: fmt.blockHeight,
      bytesPerBlock: fmt.bytesPerBlock,
      mips: rawMips.map((entry) => entry.payload),
    });
  }

  return withKtx2ScratchMips<T>(bytes, (mips) =>
    upload({
      width,
      height,
      gpuFormat: fmt.format,
      blockWidth: fmt.blockWidth,
      blockHeight: fmt.blockHeight,
      bytesPerBlock: fmt.bytesPerBlock,
      mips,
    }),
  );
}

function parseKtx2Container(input: ArrayBuffer | Uint8Array) {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  const buf = bytes.buffer;
  const base = bytes.byteOffset;
  if (bytes.byteLength < 104) throw new Error('KTX2 buffer too small');
  for (let i = 0; i < 12; i++) {
    if (bytes[i] !== KTX2_ID[i]) throw new Error('Invalid KTX2 identifier');
  }
  const dv = new DataView(buf, base, bytes.byteLength);
  const vkFormat = dv.getUint32(12, true);
  const fmt = VK_FORMAT_TO_WEBGPU[vkFormat];
  if (!fmt) throw new Error(`Unsupported KTX2 vkFormat: ${vkFormat}`);
  const width = dv.getUint32(20, true);
  const height = dv.getUint32(24, true);
  const levelCount = Math.max(1, dv.getUint32(40, true));
  const supercompression = dv.getUint32(44, true);
  if (80 + levelCount * 24 > bytes.byteLength) throw new Error('Truncated KTX2 level index');

  const rawMips: Array<{ payload: Uint8Array; uncompressedLength: number }> = [];
  for (let i = 0; i < levelCount; i++) {
    const off = 80 + i * 24;
    const byteOffset = Number(dv.getBigUint64(off, true));
    const byteLength = Number(dv.getBigUint64(off + 8, true));
    const uncompressedLength = Number(dv.getBigUint64(off + 16, true));
    if (byteOffset + byteLength > bytes.byteLength) {
      throw new Error(`Truncated KTX2 mip ${i}`);
    }
    rawMips.push({
      payload: new Uint8Array(buf, base + byteOffset, byteLength),
      uncompressedLength,
    });
  }

  return { width, height, fmt, supercompression, rawMips };
}

const KTXP_MAGIC = 0x5058544b; // 'KTXP'

export function parseKtx2Pack(buf: ArrayBuffer): Map<number, Uint8Array> {
  if (buf.byteLength < 12) throw new Error('KTXP pack buffer too small');
  const dv = new DataView(buf);
  if (dv.getUint32(0, true) !== KTXP_MAGIC) throw new Error('Invalid KTXP magic');
  if (dv.getUint32(4, true) !== 1) throw new Error('Unsupported KTXP version');
  const count = dv.getUint32(8, true);
  if (12 + count * 12 > buf.byteLength) throw new Error('Truncated KTXP index');
  const out = new Map<number, Uint8Array>();
  for (let i = 0; i < count; i++) {
    const row = 12 + i * 12;
    const id = dv.getUint32(row, true);
    const offset = dv.getUint32(row + 4, true);
    const length = dv.getUint32(row + 8, true);
    if (offset + length > buf.byteLength) throw new Error(`Truncated KTXP entry ${id}`);
    out.set(id, new Uint8Array(buf, offset, length));
  }
  return out;
}
