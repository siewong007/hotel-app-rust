import {
  calculatePromotionPricingWasm,
  type WasmPromotionPricingOutput,
} from '../../../wasm/pricingClient';

export interface PromotionPreviewInput {
  sampleNightlyRate: number;
  nights: number;
  discountType: 'percentage' | 'fixed_amount';
  discountValue: number;
  maxDiscountAmount?: number | null;
}

const toCents = (val: number): number => Math.round((Number.isFinite(val) ? val : 0) * 100);
const fromCents = (cents: number): number => Number((cents / 100).toFixed(2));

export const simulatePromotionPricingFallback = (
  input: PromotionPreviewInput,
): WasmPromotionPricingOutput => {
  const count = Math.max(1, Math.min(30, Math.round(input.nights)));
  const nightCents = Math.max(0, toCents(input.sampleNightlyRate));
  const nightlyGross = Array.from({ length: count }, () => fromCents(nightCents));
  const grossCents = nightCents * count;

  let discountCents =
    input.discountType === 'percentage'
      ? Math.round((grossCents * Math.max(0, input.discountValue)) / 100)
      : Math.max(0, toCents(input.discountValue));

  if (input.maxDiscountAmount != null && input.maxDiscountAmount > 0) {
    discountCents = Math.min(discountCents, toCents(input.maxDiscountAmount));
  }
  discountCents = Math.min(discountCents, grossCents);

  let remaining = discountCents;
  const nights = nightlyGross.map((gross, idx) => {
    const gCents = toCents(gross);
    const share =
      idx === count - 1 || grossCents === 0
        ? Math.min(remaining, gCents)
        : Math.min(remaining, Math.round((discountCents * gCents) / grossCents));
    remaining -= share;
    return {
      gross,
      discount: fromCents(share),
      net: fromCents(gCents - share),
    };
  });

  return {
    gross: fromCents(grossCents),
    discount: fromCents(discountCents),
    net: fromCents(grossCents - discountCents),
    nights,
  };
};

export const simulatePromotionPricing = (
  input: PromotionPreviewInput,
): WasmPromotionPricingOutput => {
  const count = Math.max(1, Math.min(30, Math.round(input.nights)));
  const nightRate = Math.max(0, Number.isFinite(input.sampleNightlyRate) ? input.sampleNightlyRate : 0);
  const nightlyGross = Array.from({ length: count }, () => Number(nightRate.toFixed(2)));

  const wasmResult = calculatePromotionPricingWasm({
    nightlyGross,
    kind: input.discountType === 'percentage' ? 'percentage' : 'fixed',
    value: Math.max(0, Number.isFinite(input.discountValue) ? input.discountValue : 0),
    cap:
      input.maxDiscountAmount != null && input.maxDiscountAmount > 0
        ? input.maxDiscountAmount
        : null,
  });

  return wasmResult ?? simulatePromotionPricingFallback(input);
};
