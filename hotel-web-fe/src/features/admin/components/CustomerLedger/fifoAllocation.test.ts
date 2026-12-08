import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import fc from 'fast-check';
import type { CustomerLedger } from '../../../../types';
import { readWasmBinary } from '../../../../test/loadWasm';
import {
  initPricingWasmSync,
  resetPricingWasmForTests,
} from '../../../../wasm/pricingClient';
import {
  previewCompanyFifoAllocation,
  previewCompanyFifoAllocationFallback,
} from './fifoAllocation';

const makeLedger = (id: number, invoice: string, due: number, created: string): CustomerLedger =>
  ({
    id,
    invoice_number: invoice,
    description: `Stay ${invoice}`,
    amount: due,
    balance_due: due,
    created_at: created,
  }) as unknown as CustomerLedger;

describe('company payment FIFO allocation preview', () => {
  beforeAll(() => {
    const bytes = readWasmBinary('src/wasm/core-pkg/hotel_erp_core_wasm_bg.wasm');
    initPricingWasmSync(bytes);
  });

  afterAll(() => {
    resetPricingWasmForTests();
  });

  it('allocates oldest invoices FIFO without cent drift in WASM and matches JS fallback', () => {
    const ledgers = [
      makeLedger(2, 'INV-002', 120.55, '2026-10-05'),
      makeLedger(1, 'INV-001', 100.1, '2026-10-01'),
    ];
    const wasmPreview = previewCompanyFifoAllocation(150.25, ledgers);
    const jsPreview = previewCompanyFifoAllocationFallback(150.25, ledgers);

    expect(wasmPreview).toEqual(jsPreview);
    expect(wasmPreview.totalAllocated).toBe(150.25);
    expect(wasmPreview.unallocatedExcess).toBe(0);
    expect(wasmPreview.rows[0]).toMatchObject({
      ledgerId: 1,
      allocated: 100.1,
      balanceAfter: 0,
      fullySettled: true,
    });
    expect(wasmPreview.rows[1]).toMatchObject({
      ledgerId: 2,
      allocated: 50.15,
      balanceAfter: 70.4,
      fullySettled: false,
    });
  });

  it('reports excess credit when payment exceeds total outstanding balance', () => {
    const ledgers = [makeLedger(10, 'INV-010', 80.0, '2026-10-02')];
    const preview = previewCompanyFifoAllocation(100.0, ledgers);
    expect(preview.totalAllocated).toBe(80);
    expect(preview.unallocatedExcess).toBe(20);
  });

  it('conserves money, avoids negative balances, and follows strict FIFO order under arbitrary inputs', () => {
    fc.assert(
      fc.property(
        fc.integer({ min: 0, max: 5_000_000 }),
        fc.array(
          fc.record({
            id: fc.integer({ min: 1, max: 100_000 }),
            cents: fc.integer({ min: 1, max: 500_000 }),
            dayOffset: fc.integer({ min: 1, max: 28 }),
          }),
          { minLength: 0, maxLength: 20 },
        ),
        (paymentCents, rawSpecs) => {
          const seen = new Set<number>();
          const ledgers = rawSpecs
            .filter((s) => {
              if (seen.has(s.id)) return false;
              seen.add(s.id);
              return true;
            })
            .map((s) =>
              makeLedger(
                s.id,
                `INV-${s.id}`,
                Number((s.cents / 100).toFixed(2)),
                `2026-10-${String(s.dayOffset).padStart(2, '0')}`,
              ),
            );

          const paymentAmount = Number((paymentCents / 100).toFixed(2));
          const preview = previewCompanyFifoAllocationFallback(paymentAmount, ledgers);
          const wasmPreview = previewCompanyFifoAllocation(paymentAmount, ledgers);

          expect(Math.round((preview.totalAllocated + preview.unallocatedExcess) * 100)).toBe(
            paymentCents,
          );
          if (paymentAmount > 0 && ledgers.length > 0) {
            expect(Math.round((wasmPreview.totalAllocated + wasmPreview.unallocatedExcess) * 100)).toBe(
              paymentCents,
            );
          }

          let sawPartial = false;
          for (const row of preview.rows) {
            expect(row.allocated).toBeGreaterThanOrEqual(0);
            expect(row.balanceAfter).toBeGreaterThanOrEqual(0);
            if (sawPartial) {
              expect(row.allocated).toBe(0);
            }
            if (!row.fullySettled) {
              sawPartial = true;
            }
          }
        },
      ),
      { numRuns: 100 },
    );
  });
});
