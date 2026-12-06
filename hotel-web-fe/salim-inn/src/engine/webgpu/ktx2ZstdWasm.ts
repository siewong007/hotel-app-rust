interface Ktx2ZstdWasmExports {
  memory?: WebAssembly.Memory;
}

interface Ktx2ZstdWasmModule {
  ktx2_scratch_ptr: () => number;
  decompress_zstd_mip: (compressed: Uint8Array, expectedLen: number) => Uint8Array;
  decompress_zstd_mip_into_scratch: (compressed: Uint8Array, expectedLen: number) => number;
  decompress_ktx2_texture_mips_into_scratch: (ktx2Bytes: Uint8Array) => Uint32Array;
  initSync: (opts: { module: BufferSource }) => Ktx2ZstdWasmExports;
  default: (opts: { module_or_path: string }) => Promise<Ktx2ZstdWasmExports>;
}

let ktx2ModulePromise: Promise<Ktx2ZstdWasmModule> | null = null;
let ktx2Ready = false;
let ktx2Memory: WebAssembly.Memory | null = null;
let ktx2ScratchBorrowed = false;

export type SyncOnly<T> = T extends PromiseLike<unknown> ? never : T;

async function loadKtx2ZstdWasm(): Promise<Ktx2ZstdWasmModule> {
  if (!ktx2ModulePromise) {
    ktx2ModulePromise = (async () => {
      const [mod, wasmUrlMod] = await Promise.all([
        import('../../wasm/ktx2-pkg/salim_ktx2_zstd_wasm'),
        import('../../wasm/ktx2-pkg/salim_ktx2_zstd_wasm_bg.wasm?url'),
      ]);
      const typed = mod as Ktx2ZstdWasmModule;
      if (!ktx2Ready) {
        const exports = await typed.default({ module_or_path: wasmUrlMod.default });
        ktx2Memory = exports?.memory ?? null;
        ktx2Ready = true;
      }
      return typed;
    })().catch((err) => {
      ktx2ModulePromise = null;
      throw err;
    });
  }
  return ktx2ModulePromise;
}

export async function initKtx2ZstdWasmSync(bytes: BufferSource): Promise<void> {
  const mod = (await import('../../wasm/ktx2-pkg/salim_ktx2_zstd_wasm')) as Ktx2ZstdWasmModule;
  const exports = mod.initSync({ module: bytes });
  ktx2Memory = exports?.memory ?? null;
  ktx2Ready = true;
  ktx2ModulePromise = Promise.resolve(mod);
}

export function resetKtx2ZstdWasmForTests(): void {
  ktx2Ready = false;
  ktx2Memory = null;
  ktx2ModulePromise = null;
  ktx2ScratchBorrowed = false;
}

/**
 * Lazily loads `salim_ktx2_zstd_wasm` on demand and decodes a Zstd-compressed KTX2 mip level.
 * Kept in its own dynamic chunk so landing loads zero Zstd decoder bytes unless required.
 */
export async function decompressKtx2ZstdMip(
  compressed: Uint8Array,
  expectedLen: number,
): Promise<Uint8Array> {
  const mod = await loadKtx2ZstdWasm();
  return mod.decompress_zstd_mip(compressed, expectedLen);
}

/**
 * Decodes all mips of a KTX2 container in a single WASM call into linear scratch memory and
 * passes direct `Uint8Array` views to `onMips`. Callers MUST consume all mip views synchronously
 * inside `onMips` (e.g., `queue.writeTexture`) because subsequent calls reuse the scratch buffer.
 */
export async function withKtx2ScratchMips<T>(
  ktx2Bytes: Uint8Array,
  onMips: (mips: Uint8Array[]) => SyncOnly<T>,
): Promise<SyncOnly<T>> {
  const mod = await loadKtx2ZstdWasm();
  if (ktx2ScratchBorrowed) {
    throw new Error('Nested KTX2 WASM scratch borrow is forbidden');
  }
  ktx2ScratchBorrowed = true;
  try {
    const layout = mod.decompress_ktx2_texture_mips_into_scratch(ktx2Bytes);
    if (!ktx2Memory) {
      throw new Error('KTX2 Zstd WASM linear memory is unavailable');
    }
    const basePtr = mod.ktx2_scratch_ptr();
    const buf = ktx2Memory.buffer;
    const mips: Uint8Array[] = [];
    for (let i = 0; i + 1 < layout.length; i += 2) {
      mips.push(new Uint8Array(buf, basePtr + layout[i], layout[i + 1]));
    }
    const result = onMips(mips);
    if (
      result !== null &&
      (typeof result === 'object' || typeof result === 'function') &&
      typeof (result as { then?: unknown }).then === 'function'
    ) {
      throw new Error('Async callback return value is forbidden inside KTX2 WASM scratch borrow');
    }
    return result;
  } finally {
    ktx2ScratchBorrowed = false;
  }
}

/**
 * Decodes all Zstd mips of a KTX2 container in a single WASM call and returns persistent
 * slices backed by a single owned JS `Uint8Array`.
 */
export async function decompressKtx2TextureMips(ktx2Bytes: Uint8Array): Promise<Uint8Array[]> {
  return withKtx2ScratchMips(ktx2Bytes, (views) => {
    let total = 0;
    for (const v of views) total += v.byteLength;
    const owned = new Uint8Array(total);
    const out: Uint8Array[] = [];
    let offset = 0;
    for (const v of views) {
      owned.set(v, offset);
      out.push(owned.subarray(offset, offset + v.byteLength));
      offset += v.byteLength;
    }
    return out;
  });
}
