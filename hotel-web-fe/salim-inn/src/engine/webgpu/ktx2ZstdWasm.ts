interface Ktx2ZstdWasmModule {
  decompress_zstd_mip: (compressed: Uint8Array, expectedLen: number) => Uint8Array;
  initSync: (opts: { module: BufferSource }) => unknown;
  default: (opts: { module_or_path: string }) => Promise<unknown>;
}

let ktx2ModulePromise: Promise<Ktx2ZstdWasmModule> | null = null;
let ktx2Ready = false;

async function loadKtx2ZstdWasm(): Promise<Ktx2ZstdWasmModule> {
  if (!ktx2ModulePromise) {
    ktx2ModulePromise = (async () => {
      const [mod, wasmUrlMod] = await Promise.all([
        import('../../wasm/ktx2-pkg/salim_ktx2_zstd_wasm'),
        import('../../wasm/ktx2-pkg/salim_ktx2_zstd_wasm_bg.wasm?url'),
      ]);
      if (!ktx2Ready) {
        await mod.default({ module_or_path: wasmUrlMod.default });
        ktx2Ready = true;
      }
      return mod as Ktx2ZstdWasmModule;
    })().catch((err) => {
      ktx2ModulePromise = null;
      throw err;
    });
  }
  return ktx2ModulePromise;
}

export async function initKtx2ZstdWasmSync(bytes: BufferSource): Promise<void> {
  const mod = (await import('../../wasm/ktx2-pkg/salim_ktx2_zstd_wasm')) as Ktx2ZstdWasmModule;
  mod.initSync({ module: bytes });
  ktx2Ready = true;
  ktx2ModulePromise = Promise.resolve(mod);
}

export function resetKtx2ZstdWasmForTests(): void {
  ktx2Ready = false;
  ktx2ModulePromise = null;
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
