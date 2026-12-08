import type { ChargesBreakdown } from '../features/invoices/utils/chargesCalculation';
import {
  aggregate_customer_ledgers_json,
  allocate_company_payment_json,
  calculate_charges_json,
  calculate_effective_tax_json,
  calculate_promotion_pricing_json,
  calculate_stay_quote_json,
  project_bulk_inventory_json,
  project_bulk_rates_json,
  simulate_channel_pricing_json,
  sum_money_json,
} from './core-pkg/hotel_erp_core_wasm';
import {
  initErpWasmSync,
  isErpWasmReady,
  preloadErpWasm,
  resetErpWasmForTests,
} from './erpWasmRuntime';

export interface WasmChargesInput {
  checkInDate: string;
  checkOutDate: string;
  postType?: string | null;
  status?: string | null;
  pricePerNight: number;
  roomPrice: number;
  totalAmount: number;
  serviceTaxRate: number;
  tourismTaxRate: number;
  tourismTaxAmount: number;
  extraBedCharge: number;
  discountAmount: number;
  depositPaid: boolean;
  depositAmount: number;
  isComplimentary: boolean;
  complimentaryNights: number;
  complimentaryStartDate?: string | null;
  complimentaryEndDate?: string | null;
  guestTourismType?: string | null;
  isTourist: boolean;
  dailyRates: Record<string, number>;
  editableDailyRates: Record<string, number>;
  nightlyServiceTaxRates?: number[];
  nightlyTourismTaxRates?: number[];
}

export interface WasmPromotionInput {
  nightlyGross: number[];
  kind: 'percentage' | 'fixed';
  value: number;
  cap?: number | null;
}

export interface WasmNightlyPromotion {
  gross: number;
  discount: number;
  net: number;
}

export interface WasmPromotionPricingOutput {
  gross: number;
  discount: number;
  net: number;
  nights: WasmNightlyPromotion[];
}

export interface WasmStayQuoteInput {
  checkInDate: string;
  checkOutDate: string;
  roomNightlyRates?: number[];
  customRatePerNight?: number | null;
  roomCount?: number | null;
  isHourly: boolean;
  serviceTaxRate: number;
  tourismTaxRate: number;
  isTourist: boolean;
  isComplimentary: boolean;
  extraBedCharge: number;
  discountAmount: number;
  depositPaid: boolean;
  depositAmount: number;
  amountPaid: number;
  nightlyServiceTaxRates?: number[];
  nightlyTourismTaxRates?: number[];
}

export interface WasmStayQuoteOutput {
  nights: number;
  billableNights: number;
  roomCount: number;
  nightlyRoomTotal: number;
  roomSubtotal: number;
  tourismTax: number;
  extraBedCharge: number;
  discountAmount: number;
  totalAmount: number;
  taxExclusive: number;
  serviceTax: number;
  balanceDue: number;
}

export interface WasmBulkInventoryTargetInput {
  key: string;
  stayDate: string;
  onlineBookingEnabled: boolean;
  walkInReservedRooms: number;
  customPrice: string | null;
  standardPrice: string;
}

export type WasmBulkInventoryActionInput =
  | { kind: 'set_enabled'; enabled: boolean }
  | { kind: 'set_hold'; rooms: number }
  | { kind: 'set_price'; price: string }
  | { kind: 'adjust_price_percent'; percent: number }
  | { kind: 'adjust_price_amount'; amount: string }
  | { kind: 'reset' };

export interface WasmBulkInventoryInput {
  targets: WasmBulkInventoryTargetInput[];
  action: WasmBulkInventoryActionInput;
  weekdays: number[] | null;
}

export interface WasmBulkInventoryEditOutput {
  key: string;
  type: 'set' | 'reset';
  onlineBookingEnabled: boolean | null;
  walkInReservedRooms: number | null;
  customPrice: string | null;
}

export interface WasmBulkInventoryOutput {
  edits: WasmBulkInventoryEditOutput[];
  skipped: number;
}

export interface WasmLedgerEntryInput {
  id: number;
  companyName: string;
  amount: number | string;
  paidAmount: number | string;
  balanceDue: number | string;
  status: string;
  dueDate?: string | null;
  voidAt?: string | null;
  transactionType?: string | null;
  isReversal?: boolean;
}

export interface WasmLedgerAggregateInput {
  ledgers: WasmLedgerEntryInput[];
  todayYmd: string;
}

export interface WasmLedgerSummaryOutput {
  totalEntries: number;
  totalAmount: number;
  totalPaid: number;
  totalOutstanding: number;
  pendingCount: number;
  partialCount: number;
  overdueCount: number;
}

export interface WasmCompanyAggregateOutput {
  companyName: string;
  total: number;
  paid: number;
  due: number;
  pending: number;
  overdue: number;
  count: number;
}

export interface WasmLedgerAggregateOutput {
  summary: WasmLedgerSummaryOutput;
  companyAggregates: WasmCompanyAggregateOutput[];
}

export interface WasmOpenInvoiceInput {
  id: number;
  balanceDue: number | string;
  sortDate?: string | null;
  transactionType?: string | null;
  isReversal?: boolean;
}

export interface WasmPaymentAllocationInput {
  paymentAmount: number | string;
  invoices: WasmOpenInvoiceInput[];
}

export interface WasmAllocatedInvoiceOutput {
  id: number;
  allocated: number;
  remainingBalance: number;
  fullySettled: boolean;
}

export interface WasmPaymentAllocationOutput {
  totalAllocated: number;
  unallocatedExcess: number;
  items: WasmAllocatedInvoiceOutput[];
}

export function isPricingWasmReady(): boolean {
  return isErpWasmReady();
}

export function preloadPricingWasm(): Promise<boolean> {
  return preloadErpWasm();
}

export function initPricingWasmSync(bytes: BufferSource): void {
  initErpWasmSync(bytes);
}

export function resetPricingWasmForTests(): void {
  resetErpWasmForTests();
}

export function calculateChargesWasm(input: WasmChargesInput): ChargesBreakdown | null {
  if (!isErpWasmReady()) return null;
  try {
    const outJson = calculate_charges_json(JSON.stringify(input));
    return JSON.parse(outJson) as ChargesBreakdown;
  } catch {
    return null;
  }
}

export function calculatePromotionPricingWasm(
  input: WasmPromotionInput,
): WasmPromotionPricingOutput | null {
  if (!isErpWasmReady()) return null;
  try {
    const outJson = calculate_promotion_pricing_json(JSON.stringify(input));
    return JSON.parse(outJson) as WasmPromotionPricingOutput;
  } catch {
    return null;
  }
}

export function calculateStayQuoteWasm(
  input: WasmStayQuoteInput,
): WasmStayQuoteOutput | null {
  if (!isErpWasmReady()) return null;
  try {
    const outJson = calculate_stay_quote_json(JSON.stringify(input));
    return JSON.parse(outJson) as WasmStayQuoteOutput;
  } catch {
    return null;
  }
}

export function projectBulkInventoryWasm(
  input: WasmBulkInventoryInput,
): WasmBulkInventoryOutput | null {
  if (!isErpWasmReady()) return null;
  try {
    const outJson = project_bulk_inventory_json(JSON.stringify(input));
    return JSON.parse(outJson) as WasmBulkInventoryOutput;
  } catch {
    return null;
  }
}

export function aggregateCustomerLedgersWasm(
  input: WasmLedgerAggregateInput,
): WasmLedgerAggregateOutput | null {
  if (!isErpWasmReady()) return null;
  try {
    const outJson = aggregate_customer_ledgers_json(JSON.stringify(input));
    return JSON.parse(outJson) as WasmLedgerAggregateOutput;
  } catch {
    return null;
  }
}

export function allocateCompanyPaymentWasm(
  input: WasmPaymentAllocationInput,
): WasmPaymentAllocationOutput | null {
  if (!isErpWasmReady()) return null;
  try {
    const outJson = allocate_company_payment_json(JSON.stringify(input));
    return JSON.parse(outJson) as WasmPaymentAllocationOutput;
  } catch {
    return null;
  }
}

export interface WasmMoneySumOutput {
  total: number;
  totalFormatted: string;
}

const toMinorFallback = (value: number | string): number => {
  const n = typeof value === 'string' ? Number.parseFloat(value) : value;
  return Number.isFinite(n) ? Math.round(n * 100) : 0;
};

export function sumMoneyFast(values: ReadonlyArray<number | string>): WasmMoneySumOutput {
  if (isErpWasmReady()) {
    try {
      return JSON.parse(sum_money_json(JSON.stringify({ values }))) as WasmMoneySumOutput;
    } catch {
      // Fall back to minor-unit JS sum
    }
  }
  const cents = values.reduce<number>((sum, v) => sum + toMinorFallback(v), 0);
  const total = cents / 100;
  return { total, totalFormatted: total.toFixed(2) };
}

export interface WasmEffectiveTaxInput {
  amount: number | string;
  serviceTaxRate: number | string;
  tourismTaxRate?: number | string;
  nights?: number;
  roomCount?: number;
  isTourist?: boolean;
  taxInclusive?: boolean;
}

export interface WasmEffectiveTaxOutput {
  subtotal: number;
  serviceTax: number;
  tourismTax: number;
  total: number;
  subtotalFormatted: string;
  serviceTaxFormatted: string;
  tourismTaxFormatted: string;
  totalFormatted: string;
}

export function calculateEffectiveTaxFast(
  input: WasmEffectiveTaxInput,
): WasmEffectiveTaxOutput {
  if (isErpWasmReady()) {
    try {
      return JSON.parse(
        calculate_effective_tax_json(JSON.stringify(input)),
      ) as WasmEffectiveTaxOutput;
    } catch {
      // Fall back below
    }
  }
  const amountCents = Math.max(0, toMinorFallback(input.amount));
  const rate = Math.max(0, Number(input.serviceTaxRate) || 0) / 100;
  const inclusive = input.taxInclusive ?? true;
  const subCents = inclusive
    ? Math.round(amountCents / (1 + rate))
    : amountCents;
  const taxCents = inclusive ? amountCents - subCents : Math.round(amountCents * rate);
  const roomIncl = subCents + taxCents;
  const nights = Math.max(0, input.nights ?? 0);
  const rooms = Math.max(1, input.roomCount ?? 1);
  const ttaxCents =
    input.isTourist && nights > 0
      ? Math.round(Math.max(0, toMinorFallback(input.tourismTaxRate ?? 0)) * nights * rooms)
      : 0;
  const totalCents = roomIncl + ttaxCents;
  return {
    subtotal: subCents / 100,
    serviceTax: taxCents / 100,
    tourismTax: ttaxCents / 100,
    total: totalCents / 100,
    subtotalFormatted: (subCents / 100).toFixed(2),
    serviceTaxFormatted: (taxCents / 100).toFixed(2),
    tourismTaxFormatted: (ttaxCents / 100).toFixed(2),
    totalFormatted: (totalCents / 100).toFixed(2),
  };
}

export interface WasmBulkRateProjectionInput {
  effectiveFrom: string;
  effectiveTo: string;
  rooms: Array<{ roomTypeId: number; currentPrice: number | string }>;
  mode: 'set' | 'adjust_percent' | 'adjust_amount';
  value: number | string;
}

export interface WasmBulkRateProjectionOutput {
  days: number;
  bandCount: number;
  valid: boolean;
  items: Array<{ roomTypeId: number; projectedPrice: number; projectedPriceFormatted: string }>;
  minProjected: number;
  maxProjected: number;
}

export function projectBulkRatesFast(
  input: WasmBulkRateProjectionInput,
): WasmBulkRateProjectionOutput {
  if (isErpWasmReady()) {
    try {
      return JSON.parse(
        project_bulk_rates_json(JSON.stringify(input)),
      ) as WasmBulkRateProjectionOutput;
    } catch {
      // Fall back below
    }
  }
  const start = Date.parse(`${input.effectiveFrom}T00:00:00Z`);
  const end = Date.parse(`${input.effectiveTo}T00:00:00Z`);
  const days =
    Number.isFinite(start) && Number.isFinite(end) && end >= start
      ? Math.round((end - start) / 86_400_000) + 1
      : 0;
  const valCents = toMinorFallback(input.value);
  const valNum = Number(input.value) || 0;
  let minP = Number.POSITIVE_INFINITY;
  let maxP = 0;
  let valid = input.rooms.length > 0 && days > 0;
  const items = input.rooms.map((r) => {
    const baseCents = Math.max(0, toMinorFallback(r.currentPrice));
    const projCents =
      input.mode === 'set'
        ? valCents
        : input.mode === 'adjust_percent'
          ? Math.round(baseCents * (1 + valNum / 100))
          : baseCents + valCents;
    const p = projCents / 100;
    if (p <= 0) valid = false;
    if (p < minP) minP = p;
    if (p > maxP) maxP = p;
    return { roomTypeId: r.roomTypeId, projectedPrice: p, projectedPriceFormatted: p.toFixed(2) };
  });
  return {
    days,
    bandCount: items.length,
    valid,
    items,
    minProjected: items.length ? minP : 0,
    maxProjected: items.length ? maxP : 0,
  };
}

export interface WasmChannelPricingInput {
  nights: Array<{
    date: string;
    sourceRate: number | string;
    sellingPrice?: number | string | null;
    netRate?: number | string | null;
  }>;
  markupPercent?: number | string;
  markupFixed?: number | string;
  commissionPercent?: number | string;
  pricingModel?: 'sell_rate' | 'net_rate';
}

export interface WasmChannelPricingOutput {
  totalSource: number;
  totalSelling: number;
  totalNet: number;
  totalCommission: number;
  nights: Array<{
    date: string;
    sourceRate: number;
    sellingPrice: number;
    netRate: number;
    commissionAmount: number;
  }>;
}

export function simulateChannelPricingFast(
  input: WasmChannelPricingInput,
): WasmChannelPricingOutput {
  if (isErpWasmReady()) {
    try {
      return JSON.parse(
        simulate_channel_pricing_json(JSON.stringify(input)),
      ) as WasmChannelPricingOutput;
    } catch {
      // Fall back below
    }
  }
  const markupPct = Number(input.markupPercent ?? 0) || 0;
  const markupFixCents = toMinorFallback(input.markupFixed ?? 0);
  const commRate = Math.min(1, Math.max(0, (Number(input.commissionPercent ?? 0) || 0) / 100));
  let totalSourceCents = 0;
  let totalSellingCents = 0;
  let totalNetCents = 0;
  let totalCommCents = 0;
  const isNetModel = input.pricingModel === 'net_rate';
  const nights = input.nights.map((n) => {
    const srcCents = Math.max(0, toMinorFallback(n.sourceRate));
    const netFirst = isNetModel || (n.netRate !== undefined && n.netRate !== null && (n.sellingPrice === undefined || n.sellingPrice === null));
    let sellingCents: number;
    let netCents: number;
    if (netFirst) {
      netCents =
        n.netRate !== undefined && n.netRate !== null
          ? Math.max(0, toMinorFallback(n.netRate))
          : Math.max(0, Math.round(srcCents * (1 + markupPct / 100) + markupFixCents));
      sellingCents =
        n.sellingPrice !== undefined && n.sellingPrice !== null
          ? Math.max(0, toMinorFallback(n.sellingPrice))
          : commRate > 0 && commRate < 1
            ? Math.max(0, Math.round(netCents / (1 - commRate)))
            : netCents;
    } else {
      sellingCents =
        n.sellingPrice !== undefined && n.sellingPrice !== null
          ? Math.max(0, toMinorFallback(n.sellingPrice))
          : Math.max(0, Math.round(srcCents * (1 + markupPct / 100) + markupFixCents));
      netCents =
        n.netRate !== undefined && n.netRate !== null
          ? Math.max(0, toMinorFallback(n.netRate))
          : Math.max(0, Math.round(sellingCents * (1 - commRate)));
    }
    const commCents = Math.max(0, sellingCents - netCents);
    totalSourceCents += srcCents;
    totalSellingCents += sellingCents;
    totalNetCents += netCents;
    totalCommCents += commCents;
    return {
      date: n.date,
      sourceRate: srcCents / 100,
      sellingPrice: sellingCents / 100,
      netRate: netCents / 100,
      commissionAmount: commCents / 100,
    };
  });
  return {
    totalSource: totalSourceCents / 100,
    totalSelling: totalSellingCents / 100,
    totalNet: totalNetCents / 100,
    totalCommission: totalCommCents / 100,
    nights,
  };
}
