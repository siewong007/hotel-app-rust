import { describe, expect, it } from 'vitest';
import {
  FLAG_CAR_KIND,
  FLAG_COLOR_AO,
  FLAG_LOD1,
  FLAG_SHARED_GEO,
  FLAG_SUN_VIS,
  FLAG_UV,
  FLAG_WIN_ATTRS,
  type CookedMeshData,
} from './types';
import { encodeChunk, quantizeNormals, quantizePositions, quantizeUvs } from './encode';
import { deduplicateChunkMeshes, weldCookedMesh } from './optimize';
import { decodeChunk, dequantizeNormals, dequantizePositions, dequantizeUvs } from './decode';

describe('SSCN v1 cooked scene binary codec', () => {
  it('round-trips meshes, quantization, custom attributes, and instanced batches', () => {
    const rawPos = new Float32Array([
      -50.0, 0.0, -50.0,
      50.0, 12.5, 0.0,
      0.0, 25.0, 50.0,
    ]);
    const rawNorm = new Float32Array([
      0, 1, 0,
      0, 0, 1,
      1, 0, 0,
    ]);
    const rawUv = new Float32Array([
      0.0, 0.0,
      1.0, 0.5,
      0.25, 1.0,
    ]);
    const pq = quantizePositions(rawPos, 3);
    const nq = quantizeNormals(rawNorm, 3);
    const uvq = quantizeUvs(rawUv, 3);

    const encoded = encodeChunk({
      meshes: [
        {
          id: 0,
          name: 'facade-pane',
          materialId: 3,
          zone: 'salim-inn',
          nodeTag: '',
          flags: FLAG_UV | FLAG_COLOR_AO | FLAG_SUN_VIS | FLAG_WIN_ATTRS | FLAG_CAR_KIND,
          aabbMin: pq.min,
          aabbMax: pq.max,
          uvMin: uvq.min,
          uvMax: uvq.max,
          worldMatrix: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 10, 0, -5, 1],
          pvsIndex: 4,
          vertexCount: 3,
          indexCount: 3,
          positions: pq.q,
          normals: nq,
          uvs: uvq.q,
          colorAo: new Uint8Array([255, 240, 220, 198, 255, 255, 255, 255, 200, 180, 160, 128]),
          sunVis: new Uint8Array([255, 128, 0]),
          winAttrs: new Float32Array([
            0.1, 0.2, 0.5, 1, 0, 0,
            0.9, 0.2, 0.5, 1, 0, 0,
            0.5, 0.8, 0.5, 1, 0, 0,
          ]),
          carKind: new Uint8Array([0, 1, 2]),
          indices: new Uint16Array([0, 1, 2]),
        },
      ],
      instanced: [
        {
          id: 1,
          name: 'trees-0',
          materialId: 7,
          zone: 'trees',
          nodeTag: '',
          flags: FLAG_COLOR_AO,
          aabbMin: [0, 0, 0],
          aabbMax: [4, 8, 4],
          uvMin: [0, 0],
          uvMax: [0, 0],
          worldMatrix: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
          pvsIndex: -1,
          vertexCount: 3,
          indexCount: 3,
          positions: quantizePositions(new Float32Array([0, 0, 0, 4, 4, 4, 2, 8, 1]), 3).q,
          normals: nq,
          uvs: null,
          colorAo: new Uint8Array([100, 200, 100, 210, 100, 200, 100, 220, 100, 200, 100, 240]),
          sunVis: null,
          winAttrs: null,
          carKind: null,
          indices: new Uint32Array([0, 1, 2]),
          instanceCount: 2,
          hasInstanceColors: true,
          hasInstanceAoSun: true,
          instanceMatrices: new Float32Array([
            1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5, 0, 6, 1,
            2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, -5, 0, -6, 1,
          ]),
          instanceColors: new Uint8Array([120, 180, 90, 255, 80, 160, 70, 255]),
          instanceAoSun: new Uint8Array([210, 255, 160, 64]),
        },
      ],
    });

    const decoded = decodeChunk(encoded);
    expect(decoded.meshes).toHaveLength(1);
    expect(decoded.instanced).toHaveLength(1);

    const m = decoded.meshes[0];
    expect(m.name).toBe('facade-pane');
    expect(m.pvsIndex).toBe(4);
    const outPos = dequantizePositions(m.positions, m.aabbMin, m.aabbMax);
    for (let i = 0; i < rawPos.length; i++) expect(Math.abs(outPos[i] - rawPos[i])).toBeLessThan(0.002);
    const outNorm = dequantizeNormals(m.normals);
    for (let i = 0; i < rawNorm.length; i++) expect(outNorm[i]).toBeCloseTo(rawNorm[i], 2);
    const outUv = dequantizeUvs(m.uvs!, m.uvMin, m.uvMax);
    for (let i = 0; i < rawUv.length; i++) expect(outUv[i]).toBeCloseTo(rawUv[i], 4);
    expect(Array.from(m.sunVis!)).toEqual([255, 128, 0]);
    expect(Array.from(m.carKind!)).toEqual([0, 1, 2]);
    expect(m.winAttrs![2]).toBeCloseTo(0.5, 5);

    const im = decoded.instanced[0];
    expect(im.indices).toBeInstanceOf(Uint32Array);
    expect(im.instanceCount).toBe(2);
    expect(im.instanceMatrices[12]).toBe(5);
    expect(im.instanceMatrices[28]).toBe(-5);
    expect(Array.from(im.instanceColors!)).toEqual([120, 180, 90, 255, 80, 160, 70, 255]);
    expect(Array.from(im.instanceAoSun!)).toEqual([210, 255, 160, 64]);
  });

  it('rejects malformed SSCN headers', () => {
    expect(() => decodeChunk(new Uint8Array(8))).toThrow();
    expect(() => decodeChunk(new Uint8Array(32))).toThrow(/Invalid SSCN magic/);
  });

  it('welds unindexed duplicate vertices, deduplicates shared geometries, and round-trips LOD1 indices', () => {
    // Unindexed cube-like pair of quads (12 vertices -> should weld down to 6 unique vertices)
    const rawPos = new Float32Array([
      0, 0, 0,  1, 0, 0,  1, 1, 0,  0, 0, 0,  1, 1, 0,  0, 1, 0,
      0, 0, 0,  1, 0, 0,  1, 1, 0,  0, 0, 0,  1, 1, 0,  0, 1, 0,
    ]);
    const rawNorm = new Float32Array(36).fill(0);
    for (let i = 0; i < 12; i++) rawNorm[i * 3 + 2] = 1;
    const pq = quantizePositions(rawPos, 12);
    const nq = quantizeNormals(rawNorm, 12);

    const baseMesh: CookedMeshData = weldCookedMesh<CookedMeshData>({
      id: 0,
      name: 'quad-a',
      materialId: 1,
      zone: 'room',
      nodeTag: '',
      flags: FLAG_COLOR_AO | FLAG_LOD1,
      aabbMin: pq.min,
      aabbMax: pq.max,
      uvMin: [0, 0],
      uvMax: [0, 0],
      worldMatrix: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
      pvsIndex: -1,
      vertexCount: 12,
      indexCount: 0,
      positions: pq.q,
      normals: nq,
      uvs: null,
      colorAo: new Uint8Array(48).fill(255),
      sunVis: null,
      winAttrs: null,
      carKind: null,
      indices: new Uint16Array(0),
    });
    expect(baseMesh.vertexCount).toBe(4);
    expect(baseMesh.indexCount).toBe(12);
    expect(baseMesh.boundSphere?.[3]).toBeGreaterThan(0.6);
    baseMesh.lod1Indices = new Uint16Array([0, 1, 2]);
    baseMesh.flags |= FLAG_LOD1;
    baseMesh.lod1IndexCount = 3;

    const cloneMesh: CookedMeshData = {
      ...baseMesh,
      id: 1,
      name: 'quad-b',
      worldMatrix: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 4, 0, 0, 1],
      positions: new Uint16Array(baseMesh.positions),
      normals: new Int8Array(baseMesh.normals),
      colorAo: new Uint8Array(baseMesh.colorAo!),
      indices: new Uint16Array(baseMesh.indices),
      lod1Indices: new Uint16Array(baseMesh.lod1Indices!),
    };

    const saved = deduplicateChunkMeshes([baseMesh, cloneMesh]);
    expect(saved).toBe(1);
    expect((cloneMesh.flags & FLAG_SHARED_GEO) !== 0).toBe(true);
    expect(cloneMesh.geoRef).toBe(0);

    const encoded = encodeChunk({ meshes: [baseMesh, cloneMesh], instanced: [] });
    const decoded = decodeChunk(encoded);
    expect(decoded.meshes).toHaveLength(2);
    expect(decoded.meshes[0].lod1Indices).toBeTruthy();
    expect(Array.from(decoded.meshes[0].lod1Indices!)).toEqual([0, 1, 2]);
    expect(decoded.meshes[1].geoRef).toBe(0);
    expect(decoded.meshes[1].worldMatrix[12]).toBe(4);
    expect(Array.from(decoded.meshes[1].indices)).toEqual(Array.from(decoded.meshes[0].indices));
  });
});
