import type { ChargesBreakdown } from '../features/invoices/utils/chargesCalculation';
import {
  aggregate_customer_ledgers_json,
  allocate_company_payment_json,
  calculate_charges_json,
  calculate_promotion_pricing_json,
  calculate_stay_quote_json,
  project_bulk_inventory_json,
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
  amount: number;
  paidAmount: number;
  balanceDue: number;
  status: string;
  dueDate?: string | null;
  voidAt?: string | null;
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
  balanceDue: number;
  sortDate?: string | null;
}

export interface WasmPaymentAllocationInput {
  paymentAmount: number;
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
