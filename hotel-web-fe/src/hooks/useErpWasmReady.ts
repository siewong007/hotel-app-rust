import { useSyncExternalStore } from 'react';
import { isErpWasmReady, subscribeErpWasmReady } from '../wasm/erpWasmRuntime';

/**
 * Reactive subscription to `hotel-erp-core-wasm` initialization readiness.
 * Triggers a re-render when `preloadErpWasm()` finishes so pure-TS fallback
 * memos automatically recompute with deterministic Rust/WASM results.
 */
export function useErpWasmReady(): boolean {
  return useSyncExternalStore(
    subscribeErpWasmReady,
    isErpWasmReady,
    isErpWasmReady,
  );
}
