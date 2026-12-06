import { describe, expect, it } from 'vitest';
import { decodeSpzV2, decompressGzip, packSplatsForGpu } from './spzDecode';
import { decodeAndPackSpzV2 } from './spzWasm';

const SH_C0 = 0.28209479177387814;

function encodeTestSpzV2(
  pts: Array<{ pos: [number, number, number]; alpha: number; color: [number, number, number]; scale: [number, number, number]; quat: [number, number, number, number] }>,
  fractionalBits = 12,
): Uint8Array {
  const n = pts.length;
  const raw = new Uint8Array(16 + n * 19);
  const dv = new DataView(raw.buffer);
  dv.setUint32(0, 0x5053474e, true);
  dv.setUint32(4, 2, true);
  dv.setUint32(8, n, true);
  raw[12] = 0;
  raw[13] = fractionalBits;

  const fixedScale = 1 << fractionalBits;
  let posOff = 16;
  let alpOff = posOff + n * 9;
  let colOff = alpOff + n;
  let sclOff = colOff + n * 3;
  let rotOff = sclOff + n * 3;
  const clampU8 = (v: number) => Math.max(0, Math.min(255, Math.round(v)));

  for (const p of pts) {
    for (let c = 0; c < 3; c++) {
      let q = Math.round(p.pos[c] * fixedScale);
      if (q < 0) q += 0x1000000;
      raw[posOff++] = q & 0xff;
      raw[posOff++] = (q >> 8) & 0xff;
      raw[posOff++] = (q >> 16) & 0xff;
    }
    raw[alpOff++] = clampU8(p.alpha * 255);
    for (let c = 0; c < 3; c++) {
      const dc = (p.color[c] - 0.5) / SH_C0;
      raw[colOff++] = clampU8((dc * 0.15 + 0.5) * 255);
    }
    for (let c = 0; c < 3; c++) {
      raw[sclOff++] = clampU8((Math.log(p.scale[c]) + 10.0) * 16.0);
    }
    const sign = p.quat[3] < 0 ? -1 : 1;
    raw[rotOff++] = clampU8(p.quat[0] * sign * 127.5 + 127.5);
    raw[rotOff++] = clampU8(p.quat[1] * sign * 127.5 + 127.5);
    raw[rotOff++] = clampU8(p.quat[2] * sign * 127.5 + 127.5);
  }
  return raw;
}

describe('Niantic SPZ v2 codec', () => {
  it('round-trips gzipped splat positions, opacity, SH0 colors, scales, and unit quaternions', async () => {
    const qNorm = Math.hypot(0.25, -0.35, 0.15, 0.89);
    const raw = encodeTestSpzV2([
      {
        pos: [12.345, -4.5, 108.125],
        alpha: 0.9,
        color: [0.82, 0.44, 0.21],
        scale: [1.5, 0.75, 0.08],
        quat: [0.25 / qNorm, -0.35 / qNorm, 0.15 / qNorm, 0.89 / qNorm],
      },
      {
        pos: [-215.25, 19.75, -0.125],
        alpha: 0.65,
        color: [0.15, 0.72, 0.91],
        scale: [3.2, 3.2, 0.25],
        quat: [0, 0, 0, 1],
      },
    ]);
    const copy = new Uint8Array(raw.byteLength);
    copy.set(raw);
    const readable = new ReadableStream<BufferSource>({
      start(ctrl) {
        ctrl.enqueue(copy);
        ctrl.close();
      },
    });
    const gzBuf = await new Response(
      readable.pipeThrough(new CompressionStream('gzip')),
    ).arrayBuffer();
    const inflated = await decompressGzip(gzBuf);
    const dec = decodeSpzV2(inflated);

    expect(dec.version).toBe(2);
    expect(dec.numPoints).toBe(2);
    expect(dec.positions[0]).toBeCloseTo(12.345, 2);
    expect(dec.positions[1]).toBeCloseTo(-4.5, 3);
    expect(dec.positions[3]).toBeCloseTo(-215.25, 2);
    expect(dec.alphas[0]).toBeCloseTo(0.9, 1);
    expect(dec.colors[0]).toBeCloseTo(0.82, 1);
    expect(dec.colors[1]).toBeCloseTo(0.44, 1);
    expect(dec.scales[0]).toBeCloseTo(1.5, 0);
    expect(Math.hypot(dec.rotations[0], dec.rotations[1], dec.rotations[2], dec.rotations[3])).toBeCloseTo(1.0, 3);

    const packed = packSplatsForGpu(dec);
    expect(packed.length).toBe(32);
    expect(packed[3]).toBeCloseTo(0.9, 1);
    expect(packed[15]).toBeCloseTo(0.89 / qNorm, 1);
  });

  it('falls back cleanly to pure JS decodeAndPackSpzV2 when WASM is not pre-initialized in jsdom', async () => {
    const qNorm = Math.hypot(0.25, -0.35, 0.15, 0.89);
    const raw = encodeTestSpzV2([
      {
        pos: [12.345, -4.5, 108.125],
        alpha: 0.9,
        color: [0.82, 0.44, 0.21],
        scale: [1.5, 0.75, 0.08],
        quat: [0.25 / qNorm, -0.35 / qNorm, 0.15 / qNorm, 0.89 / qNorm],
      },
    ]);
    const rawBuf = raw.slice().buffer;
    const jsPacked = packSplatsForGpu(decodeSpzV2(rawBuf));
    const fallbackResult = await decodeAndPackSpzV2(rawBuf);

    expect(fallbackResult.backend).toBe('js');
    expect(fallbackResult.numPoints).toBe(1);
    expect(fallbackResult.packed).toEqual(jsPacked);
  });
});
