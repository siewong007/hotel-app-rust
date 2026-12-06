import type { CustomerLedger } from '../../../../types';
import { toMoneyNumber } from '../../../../utils/money';
import {
  allocateCompanyPaymentWasm,
  type WasmPaymentAllocationOutput,
} from '../../../../wasm/pricingClient';
import { asMoney } from './helpers';

export interface FifoPreviewRow {
  ledgerId: number;
  label: string;
  balanceBefore: number;
  allocated: number;
  balanceAfter: number;
  fullySettled: boolean;
}

export interface FifoAllocationPreview {
  totalAllocated: number;
  unallocatedExcess: number;
  rows: FifoPreviewRow[];
}

const toCents = (val: number): number => Math.round((Number.isFinite(val) ? val : 0) * 100);
const fromCents = (cents: number): number => Number((cents / 100).toFixed(2));

export const previewCompanyFifoAllocationFallback = (
  paymentAmount: number,
  ledgers: CustomerLedger[],
): FifoAllocationPreview => {
  let remainingCents = Math.max(0, toCents(paymentAmount));
  const sorted = [...ledgers].sort((a, b) => {
    const ad = String(a.created_at ?? '');
    const bd = String(b.created_at ?? '');
    return ad !== bd ? ad.localeCompare(bd) : a.id - b.id;
  });

  const rows: FifoPreviewRow[] = [];
  let totalAllocatedCents = 0;

  for (const ledger of sorted) {
    const due =
      ledger.balance_due === null || ledger.balance_due === undefined
        ? asMoney(ledger.amount)
        : asMoney(ledger.balance_due);
    const dueCents = Math.max(0, toCents(due));
    if (dueCents === 0) continue;

    const allocCents = Math.min(remainingCents, dueCents);
    remainingCents -= allocCents;
    totalAllocatedCents += allocCents;
    rows.push({
      ledgerId: ledger.id,
      label: ledger.invoice_number || ledger.description || `#${ledger.id}`,
      balanceBefore: fromCents(dueCents),
      allocated: fromCents(allocCents),
      balanceAfter: fromCents(dueCents - allocCents),
      fullySettled: dueCents - allocCents === 0,
    });
  }

  return {
    totalAllocated: fromCents(totalAllocatedCents),
    unallocatedExcess: fromCents(remainingCents),
    rows,
  };
};

export const previewCompanyFifoAllocation = (
  paymentAmount: number,
  ledgers: CustomerLedger[],
): FifoAllocationPreview => {
  const amount = toMoneyNumber(paymentAmount);
  if (amount <= 0 || ledgers.length === 0) {
    return { totalAllocated: 0, unallocatedExcess: Math.max(0, amount), rows: [] };
  }

  const labelById = new Map<number, { label: string; before: number }>();
  const wasmInput = {
    paymentAmount: amount,
    invoices: ledgers.map((ledger) => {
      const due =
        ledger.balance_due === null || ledger.balance_due === undefined
          ? asMoney(ledger.amount)
          : asMoney(ledger.balance_due);
      labelById.set(ledger.id, {
        label: ledger.invoice_number || ledger.description || `#${ledger.id}`,
        before: due,
      });
      return {
        id: ledger.id,
        balanceDue: due,
        sortDate: ledger.created_at ?? null,
      };
    }),
  };

  const wasmOut: WasmPaymentAllocationOutput | null = allocateCompanyPaymentWasm(wasmInput);
  if (wasmOut) {
    return {
      totalAllocated: wasmOut.totalAllocated,
      unallocatedExcess: wasmOut.unallocatedExcess,
      rows: wasmOut.items.map((item) => {
        const meta = labelById.get(item.id);
        return {
          ledgerId: item.id,
          label: meta?.label ?? `#${item.id}`,
          balanceBefore: meta?.before ?? Number((item.allocated + item.remainingBalance).toFixed(2)),
          allocated: item.allocated,
          balanceAfter: item.remainingBalance,
          fullySettled: item.fullySettled,
        };
      }),
    };
  }

  return previewCompanyFifoAllocationFallback(amount, ledgers);
};
