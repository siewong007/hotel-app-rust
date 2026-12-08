import { decodeSpzV2, packSplatsForGpu } from './spzDecode';
import initWasm, {
  decode_and_pack_spz_v2,
  decode_and_pack_spz_v2_into_scratch,
  initSync,
  salim_scratch_f32_ptr,
  spz_v2_point_count,
} from '../../wasm/pkg/salim_splat_wasm';
import splatWasmUrl from '../../wasm/pkg/salim_splat_wasm_bg.wasm?url';

export type SpzDecodeBackend = 'wasm-simd' | 'js';

export interface DecodedPackedSplats {
  numPoints: number;
  packed: Float32Array;
  backend: SpzDecodeBackend;
  decodeMs: number;
}

// Minimal valid WebAssembly SIMD128 module probe (i32x4.splat(0) -> drop)
const SIMD_PROBE = new Uint8Array([
  0, 97, 115, 109, 1, 0, 0, 0,
  1, 5, 1, 96, 0, 1, 123,
  3, 2, 1, 0,
  10, 10, 1, 8, 0, 65, 0, 253, 15, 253, 98, 11,
]);

let wasmReady = false;
let wasmMemory: WebAssembly.Memory | null = null;
let initPromise: Promise<boolean> | null = null;
let spzScratchBorrowed = false;

export type SyncOnly<T> = T extends PromiseLike<unknown> ? never : T;

function assertSyncResult<T>(value: T): T {
  if (
    value !== null &&
    (typeof value === 'object' || typeof value === 'function') &&
    typeof (value as { then?: unknown }).then === 'function'
  ) {
    throw new Error('Async callback return value is forbidden inside WASM scratch borrow');
  }
  return value;
}

export function supportsWasmSimd128(): boolean {
  try {
    return typeof WebAssembly !== 'undefined' && WebAssembly.validate(SIMD_PROBE);
  } catch {
    return false;
  }
}

export function initSpzWasmSync(bytes: BufferSource): void {
  const exports = initSync({ module: bytes });
  wasmMemory = exports.memory;
  wasmReady = true;
}

export function resetSpzWasmForTests(): void {
  wasmReady = false;
  wasmMemory = null;
  initPromise = null;
  spzScratchBorrowed = false;
}

export function isSalimWasmReady(): boolean {
  return wasmReady;
}

export function getSalimWasmMemory(): WebAssembly.Memory | null {
  return wasmMemory;
}

export function preloadSalimWasm(): Promise<boolean> {
  if (wasmReady) return Promise.resolve(true);
  if (!supportsWasmSimd128()) return Promise.resolve(false);
  if (!initPromise) {
    initPromise = initWasm({ module_or_path: splatWasmUrl })
      .then((exports) => {
        wasmMemory = exports.memory;
        wasmReady = true;
        return true;
      })
      .catch(() => {
        initPromise = null;
        return false;
      });
  }
  return initPromise;
}

export async function decodeAndPackSpzV2(raw: ArrayBuffer | Uint8Array): Promise<DecodedPackedSplats> {
  const t0 = performance.now();
  const rawBytes = raw instanceof Uint8Array ? raw : new Uint8Array(raw);

  if (await preloadSalimWasm()) {
    try {
      const numPoints = spz_v2_point_count(rawBytes);
      const packed = decode_and_pack_spz_v2(rawBytes);
      return {
        numPoints,
        packed,
        backend: 'wasm-simd',
        decodeMs: performance.now() - t0,
      };
    } catch {
      // Fall back to pure JS codec if WASM execution fails
    }
  }

  const rawBuf =
    raw instanceof ArrayBuffer
      ? raw
      : raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.byteLength);
  const decoded = decodeSpzV2(rawBuf as ArrayBuffer);
  const packed = packSplatsForGpu(decoded);
  return {
    numPoints: decoded.numPoints,
    packed,
    backend: 'js',
    decodeMs: performance.now() - t0,
  };
}

export function assertSyncScratchResult<T>(value: T): T {
  return assertSyncResult(value);
}

/**
 * Borrow-scoped zero-copy WASM scratch SPZ v2 decoder returning `onPacked(...)`.
 * The `packed` `Float32Array` points directly into WASM linear memory and MUST NOT
 * escape `onPacked` across any `await` or nested WASM call.
 */
export async function withSpzV2Scratch<T>(
  raw: ArrayBuffer | Uint8Array,
  onPacked: (decoded: DecodedPackedSplats) => SyncOnly<T>,
): Promise<T> {
  const t0 = performance.now();
  const rawBytes = raw instanceof Uint8Array ? raw : new Uint8Array(raw);

  if (await preloadSalimWasm() && wasmMemory) {
    if (spzScratchBorrowed) {
      throw new Error('Nested SPZ WASM scratch borrow is forbidden');
    }
    spzScratchBorrowed = true;
    let decodedView: DecodedPackedSplats | null = null;
    try {
      try {
        const numPoints = decode_and_pack_spz_v2_into_scratch(rawBytes);
        const ptr = salim_scratch_f32_ptr();
        decodedView = {
          numPoints,
          packed: new Float32Array(wasmMemory.buffer, ptr, numPoints * 16),
          backend: 'wasm-simd',
          decodeMs: performance.now() - t0,
        };
      } catch {
        decodedView = null;
      }
      if (decodedView) {
        return assertSyncResult(onPacked(decodedView));
      }
    } finally {
      spzScratchBorrowed = false;
    }
  }

  const fallback = await decodeAndPackSpzV2(rawBytes);
  return assertSyncResult(onPacked(fallback));
}
