import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { readWasmBinary } from '../test/loadWasm';
import { initErpWasmSync, resetErpWasmForTests } from './erpWasmRuntime';
import { buildSafeCsvBytesFallback, exportSafeCsvBytes } from './csvClient';
import { build_safe_csv_bytes } from './core-pkg/hotel_erp_core_wasm';

describe('Wave 2 Phase E formula-safe RFC-4180 CSV WASM kernel', () => {
  beforeAll(() => {
    const wasmBytes = readWasmBinary('src/wasm/core-pkg/hotel_erp_core_wasm_bg.wasm');
    initErpWasmSync(wasmBytes);
  });

  afterAll(() => {
    resetErpWasmForTests();
  });

  it('matches JS fallback byte-for-byte on quotes, commas, newlines, CJK, and formula injection triggers', async () => {
    const rows: string[][] = [
      ['Guest', 'Notes', 'Formula1', 'Formula2', 'WhitespaceTrigger'],
      ['Aiman "Al", Hakim', 'Line 1\nLine 2', '=CMD|"/C calc"!A0', '+1+2', '  =SUM(A1:A2)'],
      ['陈伟明', '-2*3', '@SUM(1,1)', '|id', '\t=1'],
      ['', 'normal-cell', '123.45', 'RM 99.00', 'ok'],
    ];

    const json = JSON.stringify(rows);
    const wasmWithBom = build_safe_csv_bytes(json, true);
    const fallbackWithBom = buildSafeCsvBytesFallback(rows, true);
    expect(Array.from(wasmWithBom)).toEqual(Array.from(fallbackWithBom));

    const wasmNoBom = build_safe_csv_bytes(json, false);
    const fallbackNoBom = buildSafeCsvBytesFallback(rows, false);
    expect(Array.from(wasmNoBom)).toEqual(Array.from(fallbackNoBom));

    // Also verify exportSafeCsvBytes non-worker fallback returns identical bytes
    const exported = await exportSafeCsvBytes(rows, { includeBom: true });
    expect(Array.from(exported)).toEqual(Array.from(fallbackWithBom));
  });
});
