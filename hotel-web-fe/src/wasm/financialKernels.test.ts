import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { readWasmBinary } from '../test/loadWasm';
import { calculateStayQuote } from '../features/bookings/utils/stayQuote';
import { projectBulkAction } from '../features/online-inventory/utils';
import type { GridCellView } from '../features/online-inventory/types';
import {
  aggregateCustomerLedgersWasm,
  allocateCompanyPaymentWasm,
  initPricingWasmSync,
  isPricingWasmReady,
  resetPricingWasmForTests,
  simulateChannelPricingFast,
} from './pricingClient';

describe('Wave 2 Phase C financial WASM kernels vs JS parity', () => {
  let wasmBytes: Uint8Array<ArrayBuffer>;

  beforeAll(() => {
    wasmBytes = readWasmBinary('src/wasm/core-pkg/hotel_erp_core_wasm_bg.wasm');
  });

  afterEach(() => {
    resetPricingWasmForTests();
  });

  it('matches JS fallback across stay quote variants with fixed-point precision', () => {
    const scenarios = [
      {
        checkInDate: '2026-10-01',
        checkOutDate: '2026-10-04',
        roomNightlyRates: [215.5, 189.9],
        customRatePerNight: null,
        roomCount: 2,
        isHourly: false,
        serviceTaxRate: 8,
        tourismTaxRate: 10,
        isTourist: true,
        isComplimentary: false,
        extraBedCharge: 54,
        discountAmount: 25,
        depositPaid: true,
        depositAmount: 200,
        amountPaid: 300,
      },
      {
        checkInDate: '2026-10-01',
        checkOutDate: '2026-10-01',
        roomNightlyRates: [120],
        customRatePerNight: 110.25,
        roomCount: 1,
        isHourly: true,
        serviceTaxRate: 8,
        tourismTaxRate: 10,
        isTourist: true,
        isComplimentary: false,
        extraBedCharge: 0,
        discountAmount: 0,
        depositPaid: false,
        depositAmount: 0,
        amountPaid: 0,
      },
      {
        checkInDate: '2026-10-01',
        checkOutDate: '2026-10-05',
        roomNightlyRates: [300],
        customRatePerNight: null,
        roomCount: 1,
        isHourly: false,
        serviceTaxRate: 8,
        tourismTaxRate: 10,
        isTourist: true,
        isComplimentary: true,
        extraBedCharge: 40,
        discountAmount: 100,
        depositPaid: false,
        depositAmount: 0,
        amountPaid: 0,
      },
    ];

    resetPricingWasmForTests();
    const jsResults = scenarios.map((s) => calculateStayQuote(s));

    initPricingWasmSync(wasmBytes);
    expect(isPricingWasmReady()).toBe(true);
    const wasmResults = scenarios.map((s) => calculateStayQuote(s));

    expect(wasmResults).toEqual(jsResults);
    expect(wasmResults[0].nights).toBe(3);
    expect(wasmResults[0].tourismTax).toBe(60);
    expect(wasmResults[1].nights).toBe(1);
    expect(wasmResults[2].roomSubtotal).toBe(0);
    expect(wasmResults[2].totalAmount).toBe(40);
  });

  it('matches JS fallback across all 6 online inventory bulk actions + weekday filter', () => {
    const targets: GridCellView[] = [
      {
        key: '1:2026-10-05', // Mon (0)
        room_type_id: 1,
        room_type_code: 'STD',
        room_type_name: 'Standard',
        stay_date: '2026-10-05',
        physical: 10,
        saved: { walk_in_reserved_rooms: 1, online_booking_enabled: true, custom_price: null },
        current: { walk_in_reserved_rooms: 1, online_booking_enabled: true, custom_price: '120.00' },
        standard_price: '100.00',
        effective_price: '120.00',
        online_available: 9,
        changed: true,
        is_reset: false,
        is_override: true,
      },
      {
        key: '1:2026-10-10', // Sat (5)
        room_type_id: 1,
        room_type_code: 'STD',
        room_type_name: 'Standard',
        stay_date: '2026-10-10',
        physical: 10,
        saved: { walk_in_reserved_rooms: 0, online_booking_enabled: true, custom_price: null },
        current: { walk_in_reserved_rooms: 0, online_booking_enabled: true, custom_price: null },
        standard_price: '100.00',
        effective_price: '100.00',
        online_available: 10,
        changed: false,
        is_reset: false,
        is_override: false,
      },
      {
        key: '1:2026-10-11', // Sun (6)
        room_type_id: 1,
        room_type_code: 'STD',
        room_type_name: 'Standard',
        stay_date: '2026-10-11',
        physical: 10,
        saved: { walk_in_reserved_rooms: 2, online_booking_enabled: false, custom_price: '50.00' },
        current: { walk_in_reserved_rooms: 2, online_booking_enabled: false, custom_price: '50.00' },
        standard_price: '100.00',
        effective_price: '50.00',
        online_available: 0,
        changed: false,
        is_reset: false,
        is_override: true,
      },
    ];

    const weekendOnly = new Set([5, 6]);
    const actions = [
      { action: { kind: 'set_enabled' as const, enabled: false }, weekdays: null },
      { action: { kind: 'set_hold' as const, rooms: -3 }, weekdays: null },
      { action: { kind: 'set_price' as const, price: '299.90' }, weekdays: weekendOnly },
      { action: { kind: 'adjust_price_percent' as const, percent: 15 }, weekdays: null },
      { action: { kind: 'adjust_price_amount' as const, amount: '-60' }, weekdays: null },
      { action: { kind: 'reset' as const }, weekdays: weekendOnly },
    ];

    resetPricingWasmForTests();
    const jsOutputs = actions.map(({ action, weekdays }) =>
      projectBulkAction(targets, action, weekdays),
    );

    initPricingWasmSync(wasmBytes);
    const wasmOutputs = actions.map(({ action, weekdays }) =>
      projectBulkAction(targets, action, weekdays),
    );

    expect(wasmOutputs.length).toBe(jsOutputs.length);
    for (let i = 0; i < jsOutputs.length; i++) {
      expect(wasmOutputs[i].skipped).toBe(jsOutputs[i].skipped);
      expect(Array.from(wasmOutputs[i].edits.entries())).toEqual(
        Array.from(jsOutputs[i].edits.entries()),
      );
    }
    // adjust_price_amount: -60 skips the 50.00 cell (-10 <= 0)
    expect(wasmOutputs[4].skipped).toBe(1);
  });

  it('aggregates customer ledgers accurately (void exclusion + due_date overdue)', () => {
    initPricingWasmSync(wasmBytes);
    const result = aggregateCustomerLedgersWasm({
      todayYmd: '2026-10-15',
      ledgers: [
        {
          id: 1,
          companyName: 'Acme Corp',
          amount: 100.1,
          paidAmount: 20.05,
          balanceDue: 80.05,
          status: 'partial',
          dueDate: '2026-10-10', // past todayYmd -> counts toward overdue RM
          voidAt: null,
        },
        {
          id: 2,
          companyName: 'Acme Corp',
          amount: 50,
          paidAmount: 0,
          balanceDue: 50,
          status: 'overdue',
          dueDate: '2026-10-01',
          voidAt: null,
        },
        {
          id: 3,
          companyName: 'Acme Corp',
          amount: 999,
          paidAmount: 0,
          balanceDue: 999,
          status: 'pending',
          dueDate: '2026-09-01',
          voidAt: '2026-10-02T00:00:00Z', // voided -> excluded completely
        },
        {
          id: 4,
          companyName: 'Beta Ltd',
          amount: 200,
          paidAmount: 200,
          balanceDue: 0,
          status: 'paid',
          dueDate: '2026-10-20',
          voidAt: null,
        },
      ],
    });

    expect(result).toEqual({
      summary: {
        totalEntries: 3,
        totalAmount: 350.1,
        totalPaid: 220.05,
        totalOutstanding: 130.05,
        pendingCount: 0,
        partialCount: 1,
        overdueCount: 1,
      },
      companyAggregates: [
        {
          companyName: 'Acme Corp',
          total: 150.1,
          paid: 20.05,
          due: 130.05,
          pending: 2,
          overdue: 130.05,
          count: 2,
        },
        {
          companyName: 'Beta Ltd',
          total: 200,
          paid: 200,
          due: 0,
          pending: 0,
          overdue: 0,
          count: 1,
        },
      ],
    });
  });

  it('allocates company payments FIFO with exact decimal arithmetic', () => {
    initPricingWasmSync(wasmBytes);
    const result = allocateCompanyPaymentWasm({
      paymentAmount: 275.5,
      invoices: [
        { id: 102, balanceDue: 200.0, sortDate: '2026-10-05' },
        { id: 101, balanceDue: 150.25, sortDate: '2026-10-01' },
        { id: 103, balanceDue: 50.0, sortDate: '2026-10-08' },
      ],
    });

    expect(result).toEqual({
      totalAllocated: 275.5,
      unallocatedExcess: 0,
      items: [
        { id: 101, allocated: 150.25, remainingBalance: 0, fullySettled: true },
        { id: 102, allocated: 125.25, remainingBalance: 74.75, fullySettled: false },
        { id: 103, allocated: 0, remainingBalance: 50, fullySettled: false },
      ],
    });
  });

  it('matches JS vs WASM parity for ADR 018 nightly tax arrays and net_rate channels', () => {
    const scenario = {
      checkInDate: '2026-10-01',
      checkOutDate: '2026-10-03',
      roomNightlyRates: [106, 108],
      customRatePerNight: 107,
      roomCount: 1,
      isHourly: false,
      serviceTaxRate: 8,
      tourismTaxRate: 10,
      isTourist: true,
      isComplimentary: false,
      extraBedCharge: 0,
      discountAmount: 0,
      depositPaid: false,
      depositAmount: 0,
      amountPaid: 0,
      nightlyServiceTaxRates: [6, 8],
      nightlyTourismTaxRates: [10, 15],
    };
    resetPricingWasmForTests();
    const jsQuote = calculateStayQuote(scenario);
    initPricingWasmSync(wasmBytes);
    const wasmQuote = calculateStayQuote(scenario);
    expect(wasmQuote).toEqual(jsQuote);
    expect(wasmQuote.tourismTax).toBe(25);

    const chInput = {
      nights: [{ date: '2026-10-01', sourceRate: 100, netRate: 82 }],
      commissionPercent: 18,
      pricingModel: 'net_rate' as const,
    };
    resetPricingWasmForTests();
    const jsCh = simulateChannelPricingFast(chInput);
    initPricingWasmSync(wasmBytes);
    const wasmCh = simulateChannelPricingFast(chInput);
    expect(wasmCh).toEqual(jsCh);
    expect(wasmCh.totalNet).toBe(82);
    expect(wasmCh.totalSelling).toBe(100);
    expect(wasmCh.totalCommission).toBe(18);
  });
});
