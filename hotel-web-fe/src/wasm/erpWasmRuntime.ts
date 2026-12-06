import initWasm, { initSync } from './pkg/hotel_erp_wasm';
import erpWasmUrl from './pkg/hotel_erp_wasm_bg.wasm?url';

let wasmReady = false;
let preloadPromise: Promise<boolean> | null = null;

export function isErpWasmReady(): boolean {
  return wasmReady;
}

export function preloadErpWasm(): Promise<boolean> {
  if (wasmReady) return Promise.resolve(true);
  if (!preloadPromise) {
    preloadPromise = initWasm({ module_or_path: erpWasmUrl })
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
