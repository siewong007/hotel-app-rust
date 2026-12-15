import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { readWasmBinary } from '../test/loadWasm';
import { initErpWasmSync, resetErpWasmForTests } from './erpWasmRuntime';
import { diffLinesFast, validateMykadFast } from './erpToolsClient';

describe('erpToolsClient MyKad century pivot and LCS diff parity', () => {
  let wasmBytes: Uint8Array<ArrayBuffer>;

  beforeAll(() => {
    wasmBytes = readWasmBinary('src/wasm/core-pkg/hotel_erp_core_wasm_bg.wasm');
  });

  afterEach(() => {
    resetErpWasmForTests();
    vi.useRealTimers();
  });

  it('resolves 1926 vs 2026 and post-2030 MyKad birth years identically in WASM and JS fallback', () => {
    const cases: Array<{ nric: string; referenceYear: number; expectedBirthDate: string }> = [
      { nric: '260101-10-1234', referenceYear: 2025, expectedBirthDate: '1926-01-01' },
      { nric: '260101-10-1234', referenceYear: 2026, expectedBirthDate: '2026-01-01' },
      { nric: '270101-10-1234', referenceYear: 2026, expectedBirthDate: '1927-01-01' },
      { nric: '320101-10-1234', referenceYear: 2035, expectedBirthDate: '2032-01-01' },
      { nric: '360101-10-1234', referenceYear: 2035, expectedBirthDate: '1936-01-01' },
      { nric: '000229-10-1234', referenceYear: 2026, expectedBirthDate: '2000-02-29' },
    ];

    initErpWasmSync(wasmBytes);
    const wasmResults = cases.map((c) => validateMykadFast(c.nric, c.referenceYear));

    resetErpWasmForTests();
    const jsResults = cases.map((c) => validateMykadFast(c.nric, c.referenceYear));

    cases.forEach((c, idx) => {
      expect(wasmResults[idx].valid).toBe(true);
      expect(wasmResults[idx].birthDate).toBe(c.expectedBirthDate);
      expect(jsResults[idx]).toEqual(wasmResults[idx]);
    });
  });

  it('uses dynamic current year by default when no referenceYear is passed', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2035-06-15T00:00:00Z'));

    initErpWasmSync(wasmBytes);
    const wasmResult = validateMykadFast('320501-10-1234');
    resetErpWasmForTests();
    const jsResult = validateMykadFast('320501-10-1234');

    expect(wasmResult.valid).toBe(true);
    expect(wasmResult.birthDate).toBe('2032-05-01');
    expect(jsResult).toEqual(wasmResult);
  });

  it('matches WASM LCS diffLinesFast across repeated, reordered, and newline-edge inputs', () => {
    const pairs: Array<[string, string]> = [
      ['a\nb\nc', 'a\nb2\nc\nd'],
      ['header\nitem\nfooter\nitem', 'header\nitem\nitem\nfooter'],
      ['alpha\nbeta\ngamma\nbeta\ndelta', 'alpha\ngamma\nbeta\nepsilon\ndelta'],
      ['', 'first\nsecond'],
      ['only-before\n', ''],
      ['same\r\nline\r\n', 'same\nline\nchanged\n'],
    ];

    initErpWasmSync(wasmBytes);
    const wasmDiffs = pairs.map(([before, after]) => diffLinesFast(before, after));

    resetErpWasmForTests();
    const jsDiffs = pairs.map(([before, after]) => diffLinesFast(before, after));

    pairs.forEach((_, idx) => {
      expect(jsDiffs[idx]).toEqual(wasmDiffs[idx]);
    });

    // Repeated/reordered lines must not all be collapsed as equal like the old Set fallback.
    expect(jsDiffs[1].added).toBe(1);
    expect(jsDiffs[1].removed).toBe(1);
    expect(jsDiffs[1].unchanged).toBe(3);
  });
});
