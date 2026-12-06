import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { readWasmBinary } from '../../../test/loadWasm';
import {
  initPricingWasmSync,
  resetPricingWasmForTests,
} from '../../../wasm/pricingClient';
import {
  simulatePromotionPricing,
  simulatePromotionPricingFallback,
} from './promotionPreview';

describe('promotion campaign live simulator via WASM pricing kernel', () => {
  beforeAll(() => {
    const bytes = readWasmBinary('src/wasm/core-pkg/hotel_erp_core_wasm_bg.wasm');
    initPricingWasmSync(bytes);
  });

  afterAll(() => {
    resetPricingWasmForTests();
  });

  it('caps percentage discounts and matches cent-exact nightly allocation', () => {
    const res = simulatePromotionPricing({
      sampleNightlyRate: 250,
      nights: 3,
      discountType: 'percentage',
      discountValue: 20,
      maxDiscountAmount: 100,
    });

    expect(res.gross).toBe(750);
    expect(res.discount).toBe(100);
    expect(res.net).toBe(650);
    expect(res.nights.reduce((sum, n) => sum + n.discount, 0)).toBeCloseTo(100, 2);
  });

  it('matches fixed-amount discount fallback when WASM is unavailable', () => {
    const wasmRes = simulatePromotionPricing({
      sampleNightlyRate: 180,
      nights: 2,
      discountType: 'fixed_amount',
      discountValue: 50,
    });
    const jsRes = simulatePromotionPricingFallback({
      sampleNightlyRate: 180,
      nights: 2,
      discountType: 'fixed_amount',
      discountValue: 50,
    });
    expect(wasmRes.gross).toBe(jsRes.gross);
    expect(wasmRes.discount).toBe(jsRes.discount);
    expect(wasmRes.net).toBe(jsRes.net);
  });
});
