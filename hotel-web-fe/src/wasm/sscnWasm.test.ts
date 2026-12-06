import { afterAll, describe, expect, it } from 'vitest';
import { readWasmBinary } from '../test/loadWasm';
import { decodeChunk } from '../../salim-inn/src/cooked/decode';
import {
  computeInstancedWorldSphereFast,
  packWebGpuInstancesFast,
  packWebGpuVerticesFast,
  unpackWebGlMeshFast,
} from '../../salim-inn/src/cooked/sscnWasm';
import {
  initSpzWasmSync,
  isSalimWasmReady,
  resetSpzWasmForTests,
} from '../../salim-inn/src/engine/splat/spzWasm';

describe('salim-splat-wasm SSCN geometry parity', () => {
  afterAll(() => {
    resetSpzWasmForTests();
  });

  it('matches pure-JS vertex, instance, world-sphere, and WebGL unpack on real exterior.bin', () => {
    const extBuf = readWasmBinary('public/salim-inn/cooked/exterior.bin').buffer;
    const chunk = decodeChunk(extBuf);
    const mesh = chunk.meshes[0];
    const inst = chunk.instanced[0];
    expect(mesh).toBeDefined();
    expect(inst).toBeDefined();

    resetSpzWasmForTests();
    expect(isSalimWasmReady()).toBe(false);

    const jsVerts = new Uint8Array(packWebGpuVerticesFast(mesh));
    const jsInstances = new Uint8Array(packWebGpuInstancesFast(inst));
    const wm = new Float32Array(inst.worldMatrix);
    const localBs: [number, number, number, number] = inst.boundSphere ?? [0, 0, 0, 1];
    const jsSphere = computeInstancedWorldSphereFast(localBs, wm, inst);
    const jsGl = unpackWebGlMeshFast(mesh, true);

    const wasmBytes = readWasmBinary('salim-inn/src/wasm/pkg/salim_splat_wasm_bg.wasm');
    initSpzWasmSync(wasmBytes);
    expect(isSalimWasmReady()).toBe(true);

    const wasmVerts = new Uint8Array(packWebGpuVerticesFast(mesh));
    const wasmInstances = new Uint8Array(packWebGpuInstancesFast(inst));
    const wasmSphere = computeInstancedWorldSphereFast(localBs, wm, inst);
    const wasmGl = unpackWebGlMeshFast(mesh, true);

    expect(wasmVerts).toEqual(jsVerts);
    expect(wasmInstances).toEqual(jsInstances);
    for (let i = 0; i < 4; i++) {
      expect(Math.abs(wasmSphere[i] - jsSphere[i])).toBeLessThan(1e-4);
    }
    expect(wasmGl.aoSun).toEqual(jsGl.aoSun);
    expect(wasmGl.rgb).toEqual(jsGl.rgb);
    for (let i = 0; i < jsGl.positions.length; i++) {
      expect(Math.abs(wasmGl.positions[i] - jsGl.positions[i])).toBeLessThan(1e-5);
    }
    for (let i = 0; i < jsGl.normals.length; i++) {
      expect(Math.abs(wasmGl.normals[i] - jsGl.normals[i])).toBeLessThan(1e-5);
    }
  });
});
