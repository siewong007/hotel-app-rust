import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { readWasmBinary } from '../../../../src/test/loadWasm';
import { parseAndUploadKtx2Async, parseKtx2, parseKtx2Async, parseKtx2Pack } from './ktx2';
import { initKtx2ZstdWasmSync, resetKtx2ZstdWasmForTests } from './ktx2ZstdWasm';

function makeDummyKtx2(
  vkFormat: number,
  width: number,
  height: number,
  mips: Uint8Array[],
  supercompression = 0,
  uncompressedLengths?: number[],
): ArrayBuffer {
  const levelIndexOff = 80;
  const start = levelIndexOff + mips.length * 24;
  let total = start;
  for (const m of mips) total += m.byteLength;
  const out = new Uint8Array(total);
  out.set([0xab, 0x4b, 0x54, 0x58, 0x20, 0x32, 0x30, 0xbb, 0x0d, 0x0a, 0x1a, 0x0a], 0);
  const dv = new DataView(out.buffer);
  dv.setUint32(12, vkFormat, true);
  dv.setUint32(16, 1, true);
  dv.setUint32(20, width, true);
  dv.setUint32(24, height, true);
  dv.setUint32(36, 1, true);
  dv.setUint32(40, mips.length, true);
  dv.setUint32(44, supercompression, true);
  let cursor = start;
  for (let i = 0; i < mips.length; i++) {
    out.set(mips[i], cursor);
    dv.setBigUint64(levelIndexOff + i * 24, BigInt(cursor), true);
    dv.setBigUint64(levelIndexOff + i * 24 + 8, BigInt(mips[i].byteLength), true);
    dv.setBigUint64(
      levelIndexOff + i * 24 + 16,
      BigInt(uncompressedLengths?.[i] ?? mips[i].byteLength),
      true,
    );
    cursor += mips[i].byteLength;
  }
  return out.buffer;
}

describe('Zero-WASM KTX2 container parser', () => {
  it('parses BC7 sRGB and ASTC 4x4 UNORM headers and mip slices', () => {
    const m0 = new Uint8Array(64).fill(0x5a);
    const m1 = new Uint8Array(16).fill(0x3c);
    const bc7 = parseKtx2(makeDummyKtx2(146, 8, 8, [m0, m1]));
    expect(bc7.gpuFormat).toBe('bc7-rgba-unorm-srgb');
    expect(bc7.width).toBe(8);
    expect(bc7.height).toBe(8);
    expect(bc7.mips).toHaveLength(2);
    expect(bc7.mips[0][0]).toBe(0x5a);
    expect(bc7.mips[1][0]).toBe(0x3c);

    const astc = parseKtx2(makeDummyKtx2(157, 4, 4, [m1]));
    expect(astc.gpuFormat).toBe('astc-4x4-unorm');
    expect(astc.bytesPerBlock).toBe(16);
  });

  it('rejects bad magic or unsupported formats', () => {
    expect(() => parseKtx2(new ArrayBuffer(16))).toThrow();
    expect(() => parseKtx2(makeDummyKtx2(999, 4, 4, [new Uint8Array(16)]))).toThrow(/Unsupported KTX2/);
  });

  it('parses multi-entry KTXP pack archive without copying payloads', () => {
    const k0 = new Uint8Array(makeDummyKtx2(146, 8, 8, [new Uint8Array(64).fill(0x22)]));
    const k1 = new Uint8Array(makeDummyKtx2(157, 4, 4, [new Uint8Array(16).fill(0x44)]));
    const header = 12 + 24;
    const off0 = (header + 15) & ~15;
    const off1 = (off0 + k0.byteLength + 15) & ~15;
    const pack = new Uint8Array(off1 + k1.byteLength);
    const dv = new DataView(pack.buffer);
    dv.setUint32(0, 0x5058544b, true);
    dv.setUint32(4, 1, true);
    dv.setUint32(8, 2, true);
    dv.setUint32(12, 3, true);
    dv.setUint32(16, off0, true);
    dv.setUint32(20, k0.byteLength, true);
    dv.setUint32(24, 9, true);
    dv.setUint32(28, off1, true);
    dv.setUint32(32, k1.byteLength, true);
    pack.set(k0, off0);
    pack.set(k1, off1);

    const map = parseKtx2Pack(pack.buffer);
    expect(map.size).toBe(2);
    expect(parseKtx2(map.get(3)!).gpuFormat).toBe('bc7-rgba-unorm-srgb');
    expect(parseKtx2(map.get(9)!).gpuFormat).toBe('astc-4x4-unorm');
  });
});

describe('Lazy Zstd KTX2 supercompression (scheme=2)', () => {
  beforeAll(async () => {
    const bytes = readWasmBinary('salim-inn/src/wasm/ktx2-pkg/salim_ktx2_zstd_wasm_bg.wasm');
    await initKtx2ZstdWasmSync(bytes);
  });

  afterAll(() => {
    resetKtx2ZstdWasmForTests();
  });

  it('decompresses Zstd-supercompressed KTX2 mip levels via parseKtx2Async', async () => {
    // Valid 16-byte raw Zstd block encoding 16 identical 0xA5 bytes (size=16 -> (16<<3)|1 = 0x81)
    const zstdFrame = new Uint8Array([
      0x28, 0xb5, 0x2f, 0xfd,
      0x20, 0x10,
      0x81, 0x00, 0x00,
      ...new Array<number>(16).fill(0xa5),
    ]);
    const buf = makeDummyKtx2(146, 4, 4, [zstdFrame], 2, [16]);
    const parsed = await parseKtx2Async(buf);
    expect(parsed.gpuFormat).toBe('bc7-rgba-unorm-srgb');
    expect(parsed.mips).toHaveLength(1);
    expect(parsed.mips[0]).toEqual(new Uint8Array(16).fill(0xa5));
  });

  it('decodes Zstd mips into scratch memory synchronously via parseAndUploadKtx2Async', async () => {
    const zstdFrame = new Uint8Array([
      0x28, 0xb5, 0x2f, 0xfd,
      0x20, 0x10,
      0x81, 0x00, 0x00,
      ...new Array<number>(16).fill(0x5c),
    ]);
    const buf = makeDummyKtx2(146, 4, 4, [zstdFrame], 2, [16]);
    let uploadedBytes = 0;
    let firstByte = 0;
    const gpuHandle = await parseAndUploadKtx2Async(buf, (parsed) => {
      uploadedBytes = parsed.mips[0].byteLength;
      firstByte = parsed.mips[0][0];
      return { uploaded: true };
    });
    expect(gpuHandle).toEqual({ uploaded: true });
    expect(uploadedBytes).toBe(16);
    expect(firstByte).toBe(0x5c);
  });

  it('decodes every texture across split Zstd BC7 and ASTC packs with exact block byte sizes', async () => {
    for (const fmt of ['bc7', 'astc']) {
      const seenIds = new Set<number>();
      for (const scope of ['exterior', 'interior', 'rooms']) {
        const packBytes = readWasmBinary(`public/salim-inn/cooked/textures-${scope}-${fmt}.pack`);
        const map = parseKtx2Pack(packBytes.buffer);
        expect(map.size).toBeGreaterThan(0);
        for (const [texId, entryBytes] of map) {
          seenIds.add(texId);
          const parsed = await parseKtx2Async(entryBytes);
          expect(parsed.mips.length).toBeGreaterThanOrEqual(1);
          for (let level = 0; level < parsed.mips.length; level++) {
            const mw = Math.max(1, parsed.width >> level);
            const mh = Math.max(1, parsed.height >> level);
            const bx = Math.ceil(mw / parsed.blockWidth);
            const by = Math.ceil(mh / parsed.blockHeight);
            expect(parsed.mips[level].byteLength).toBe(bx * by * parsed.bytesPerBlock);
          }
        }
      }
      expect(seenIds.size).toBe(73);
    }
  });
});
