import { afterAll, describe, expect, it } from 'vitest';
import { readWasmBinary } from '../test/loadWasm';
import { decodeSpzV2, packSplatsForGpu } from '../../salim-inn/src/engine/splat/spzDecode';
import {
  decodeAndPackSpzV2,
  initSpzWasmSync,
  resetSpzWasmForTests,
  withSpzV2Scratch,
} from '../../salim-inn/src/engine/splat/spzWasm';

const SPZ_MAGIC = 0x5053474e;
const SH_C0 = 0.28209479177387814;

function buildSampleSpz(): ArrayBuffer {
  const pts = [
    {
      pos: [12.345, -4.5, 108.125] as const,
      alpha: 0.9,
      color: [0.82, 0.44, 0.21] as const,
      scale: [1.5, 0.75, 0.08] as const,
      quat: [0.25, -0.35, 0.15, 0.89] as const,
    },
    {
      pos: [-215.25, 19.75, -0.125] as const,
      alpha: 0.65,
      color: [0.15, 0.72, 0.91] as const,
      scale: [3.2, 3.2, 0.25] as const,
      quat: [0, 0, 0, 1] as const,
    },
  ];
  const n = pts.length;
  const fractionalBits = 12;
  const fixedScale = 1 << fractionalBits;
  const raw = new Uint8Array(16 + n * 19);
  const dv = new DataView(raw.buffer);
  dv.setUint32(0, SPZ_MAGIC, true);
  dv.setUint32(4, 2, true);
  dv.setUint32(8, n, true);
  raw[12] = 0;
  raw[13] = fractionalBits;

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
    const norm = Math.hypot(...p.quat);
    const sign = p.quat[3] < 0 ? -1 : 1;
    raw[rotOff++] = clampU8((p.quat[0] / norm) * sign * 127.5 + 127.5);
    raw[rotOff++] = clampU8((p.quat[1] / norm) * sign * 127.5 + 127.5);
    raw[rotOff++] = clampU8((p.quat[2] / norm) * sign * 127.5 + 127.5);
  }
  return raw.slice().buffer;
}

describe('salim-splat-wasm parity', () => {
  afterAll(() => {
    resetSpzWasmForTests();
  });

  it('produces identical GPU buffers from salim-splat-wasm SIMD128 and pure JS', async () => {
    const wasmBytes = readWasmBinary('salim-inn/src/wasm/pkg/salim_splat_wasm_bg.wasm');
    initSpzWasmSync(wasmBytes);

    const rawBuf = buildSampleSpz();
    const jsDecoded = decodeSpzV2(rawBuf);
    const jsPacked = packSplatsForGpu(jsDecoded);
    const wasmResult = await decodeAndPackSpzV2(rawBuf);

    expect(wasmResult.backend).toBe('wasm-simd');
    expect(wasmResult.numPoints).toBe(jsDecoded.numPoints);
    expect(wasmResult.packed.length).toBe(jsPacked.length);
    for (let i = 0; i < jsPacked.length; i++) {
      expect(Math.abs(wasmResult.packed[i] - jsPacked[i])).toBeLessThan(1e-5);
    }

    const viewResult = await withSpzV2Scratch(rawBuf, (decoded) => ({
      backend: decoded.backend,
      numPoints: decoded.numPoints,
      packed: decoded.packed.slice(),
    }));
    expect(viewResult.backend).toBe('wasm-simd');
    expect(viewResult.numPoints).toBe(jsDecoded.numPoints);
    expect(viewResult.packed.length).toBe(jsPacked.length);
    for (let i = 0; i < jsPacked.length; i++) {
      expect(Math.abs(viewResult.packed[i] - jsPacked[i])).toBeLessThan(1e-5);
    }
  });
});
