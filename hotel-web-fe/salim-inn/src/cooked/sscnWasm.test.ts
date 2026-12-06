import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { readWasmBinary } from '../../../src/test/loadWasm';
import { initSpzWasmSync, resetSpzWasmForTests } from '../engine/splat/spzWasm';
import {
  packWebGpuInstancesFast,
  packWebGpuVerticesFast,
  withWebGpuInstancesScratch,
  withWebGpuVerticesScratch,
} from './sscnWasm';
import type { CookedInstancedData, CookedMeshData } from './types';

function makeMesh(vertexCount: number, seed = 1): CookedMeshData {
  const positions = new Uint16Array(vertexCount * 3);
  const normals = new Int8Array(vertexCount * 3);
  const uvs = new Uint16Array(vertexCount * 2);
  const colorAo = new Uint8Array(vertexCount * 4);
  const sunVis = new Uint8Array(vertexCount);
  const carKind = new Uint8Array(vertexCount);
  for (let i = 0; i < vertexCount; i++) {
    positions[i * 3] = (i * 13 + seed) & 0xffff;
    positions[i * 3 + 1] = (i * 29 + seed) & 0xffff;
    positions[i * 3 + 2] = (i * 47 + seed) & 0xffff;
    normals[i * 3] = ((i + seed) % 127) - 60;
    normals[i * 3 + 1] = 80;
    normals[i * 3 + 2] = -30;
    uvs[i * 2] = i * 5;
    uvs[i * 2 + 1] = i * 9;
    colorAo[i * 4] = 200;
    colorAo[i * 4 + 1] = 150;
    colorAo[i * 4 + 2] = 100;
    colorAo[i * 4 + 3] = (i * 17) & 0xff;
    sunVis[i] = (i * 31) & 0xff;
    carKind[i] = i % 4;
  }
  return {
    name: `mesh-${vertexCount}`,
    vertexCount,
    positions,
    normals,
    uvs,
    colorAo,
    sunVis,
    carKind,
  } as unknown as CookedMeshData;
}

describe('Salim zero-copy WASM scratch buffer parity', () => {
  beforeAll(() => {
    const bytes = readWasmBinary('salim-inn/src/wasm/pkg/salim_splat_wasm_bg.wasm');
    initSpzWasmSync(bytes);
  });

  afterAll(() => {
    resetSpzWasmForTests();
  });

  it('matches owned vertex packer byte-for-byte across shrinking and growing meshes', () => {
    for (const [count, seed] of [
      [120, 3],
      [7, 9],
      [350, 17],
    ] as const) {
      const mesh = makeMesh(count, seed);
      const owned = new Uint8Array(packWebGpuVerticesFast(mesh));
      const viewCopy = withWebGpuVerticesScratch(mesh, (raw) => raw.slice());
      expect(viewCopy).toEqual(owned);
    }
  });

  it('matches owned instance packer byte-for-byte via scratch linear memory view', () => {
    const matrices = new Float32Array(3 * 16);
    for (let i = 0; i < 3; i++) {
      matrices[i * 16] = 1;
      matrices[i * 16 + 5] = 1;
      matrices[i * 16 + 10] = 1;
      matrices[i * 16 + 15] = 1;
      matrices[i * 16 + 12] = i * 4.5;
    }
    const inst = {
      instanceCount: 3,
      instanceMatrices: matrices,
      hasInstanceColors: true,
      instanceColors: new Uint8Array([10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255]),
      instanceAoSun: new Uint8Array([200, 180, 150, 140, 255, 255]),
    } as unknown as CookedInstancedData;

    const owned = new Uint8Array(packWebGpuInstancesFast(inst));
    const viewCopy = withWebGpuInstancesScratch(inst, (raw) => raw.slice());
    expect(viewCopy).toEqual(owned);
  });

  it('rejects nested re-entrant scratch borrows and async callbacks at runtime', () => {
    const mesh = makeMesh(8, 5);
    expect(() =>
      withWebGpuVerticesScratch(mesh, () =>
        withWebGpuVerticesScratch(mesh, (inner) => inner.byteLength),
      ),
    ).toThrow(/Nested SSCN WASM scratch borrow/);

    expect(() =>
      withWebGpuVerticesScratch(mesh, ((async () => 1) as unknown) as (raw: Uint8Array) => number),
    ).toThrow(/Async callback return value/);
  });
});
