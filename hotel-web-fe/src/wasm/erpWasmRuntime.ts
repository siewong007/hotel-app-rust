import initWasm, { initSync } from './core-pkg/hotel_erp_core_wasm';
import erpCoreWasmUrl from './core-pkg/hotel_erp_core_wasm_bg.wasm?url';

let wasmReady = false;
let preloadPromise: Promise<boolean> | null = null;

export function isErpWasmReady(): boolean {
  return wasmReady;
}

export function preloadErpWasm(): Promise<boolean> {
  if (wasmReady) return Promise.resolve(true);
  if (!preloadPromise) {
    preloadPromise = initWasm({ module_or_path: erpCoreWasmUrl })
      .then(() => {
        wasmReady = true;
        return true;
      })
      .catch(() => {
        preloadPromise = null;
        return false;
      });
  }
  return preloadPromise;
}

export function initErpWasmSync(bytes: BufferSource): void {
  initSync({ module: bytes });
  wasmReady = true;
}

export function resetErpWasmForTests(): void {
  wasmReady = false;
  preloadPromise = null;
}
