import { MeshoptSimplifier } from 'meshoptimizer';
import { FLAG_LOD1, FLAG_WIN_ATTRS, type CookedMeshData } from './types';

let readyOnce: Promise<void> | null = null;
export function initMeshopt(): Promise<void> {
  if (!readyOnce) readyOnce = MeshoptSimplifier.ready;
  return readyOnce;
}

/** Simplifies large cooked meshes to a ~30% LOD1 index buffer via meshoptimizer.
 *  Must ONLY be imported in offline cook tools so client runtime stays zero-WASM. */
export function attachMeshoptLod1<T extends CookedMeshData>(
  m: T,
  opts: { minTris?: number; ratio?: number; maxError?: number } = {},
): T {
  const minTris = opts.minTris ?? 1200;
  const ratio = opts.ratio ?? 0.3;
  const maxError = opts.maxError ?? 0.015;
  if (m.flags & FLAG_WIN_ATTRS) return m;
  const tris = (m.indexCount / 3) | 0;
  if (m.indexCount === 0 || tris < minTris) return m;

  const vCount = m.vertexCount;
  const posF = new Float32Array(vCount * 3);
  const dx = m.aabbMax[0] - m.aabbMin[0];
  const dy = m.aabbMax[1] - m.aabbMin[1];
  const dz = m.aabbMax[2] - m.aabbMin[2];
  const maxExtent = Math.max(dx, dy, dz, 1e-4);
  const sx = dx / (65535 * maxExtent);
  const sy = dy / (65535 * maxExtent);
  const sz = dz / (65535 * maxExtent);
  const qp = m.positions;
  for (let i = 0; i < vCount; i++) {
    posF[i * 3] = qp[i * 3] * sx;
    posF[i * 3 + 1] = qp[i * 3 + 1] * sy;
    posF[i * 3 + 2] = qp[i * 3 + 2] * sz;
  }

  const u32Src = m.indices instanceof Uint32Array ? m.indices : Uint32Array.from(m.indices);
  const targetIdx = Math.max(12, Math.floor((m.indexCount * ratio) / 3) * 3);
  const [simplified] = MeshoptSimplifier.simplify(u32Src, posF, 3, targetIdx, maxError, ['LockBorder']);
  if (simplified.length >= 12 && simplified.length < m.indexCount * 0.72) {
    const lod1 = vCount <= 65535 ? Uint16Array.from(simplified) : simplified;
    m.lod1Indices = lod1;
    m.flags |= FLAG_LOD1;
    m.lod1IndexCount = lod1.length;
    m.lod1FlagU32 = lod1 instanceof Uint32Array;
  }
  return m;
}
