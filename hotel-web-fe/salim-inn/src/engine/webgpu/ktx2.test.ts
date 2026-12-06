import { describe, expect, it } from 'vitest';
import { parseKtx2, parseKtx2Pack } from './ktx2';

function makeDummyKtx2(vkFormat: number, width: number, height: number, mips: Uint8Array[]): ArrayBuffer {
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
  let cursor = start;
  for (let i = 0; i < mips.length; i++) {
    out.set(mips[i], cursor);
    dv.setBigUint64(levelIndexOff + i * 24, BigInt(cursor), true);
    dv.setBigUint64(levelIndexOff + i * 24 + 8, BigInt(mips[i].byteLength), true);
    dv.setBigUint64(levelIndexOff + i * 24 + 16, BigInt(mips[i].byteLength), true);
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
