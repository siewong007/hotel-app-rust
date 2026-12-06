import { afterAll, beforeAll, describe, expect, it } from 'vitest';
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
});
