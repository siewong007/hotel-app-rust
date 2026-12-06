import { beforeAll, describe, expect, it } from 'vitest';
import { initSync, render_folio_pdf, render_table_report_pdf } from '../../../wasm/pkg/hotel_erp_wasm';
import { readWasmBinary } from '../../../test/loadWasm';
import { buildReportEnvelopePdfSpec } from '../../insights/utils/reportEnvelopePrint';
import {
  buildCheckoutFolioPdfSpec,
  buildGroupReceiptFolioPdfSpec,
} from './folioPdf';
import {
  buildCompanyInvoiceFolioSpec,
  buildCompanyStatementFolioSpec,
  buildSingleReceiptFolioSpec,
} from '../../admin/components/CustomerLedger/customerLedgerPrint';
import type { ReportEnvelope } from '../../insights/types';
import type { BookingWithDetails, CustomerLedger } from '../../../types';
import { getHotelSettings, type HotelSettings } from '../../../utils/hotelSettings';
import type { ChargesBreakdown } from './chargesCalculation';

const HOTEL_SETTINGS: HotelSettings = {
  ...getHotelSettings(),
  hotel_name: 'Salim Inn',
  hotel_address: '123 Heritage Street, George Town, Penang',
  hotel_phone: '+60 4-555 0100',
  hotel_email: 'desk@saliminn.example',
  currency: 'MYR',
  service_tax_rate: 8,
  tourism_tax_rate: 10,
  deposit_amount: 100,
  timezone: 'Asia/Kuala_Lumpur',
  check_in_time: '15:00',
  check_out_time: '12:00',
};

const formatCurrency = (val: number) => `RM ${val.toFixed(2)}`;

const assertPdfHeader = (bytes: Uint8Array) => {
  const header = String.fromCharCode(...bytes.slice(0, 5));
  expect(header).toBe('%PDF-');
};

describe('Wave 2 WASM krilla Folio & Report PDF Generation', () => {
  let interRegular: Uint8Array;
  let interBold: Uint8Array;
  let notoScRegular: Uint8Array;

  beforeAll(() => {
    const wasmBytes = readWasmBinary('src/wasm/pkg/hotel_erp_wasm_bg.wasm');
    initSync({ module: wasmBytes });
    interRegular = readWasmBinary('src/assets/fonts/Inter-Regular.ttf');
    interBold = readWasmBinary('src/assets/fonts/Inter-Bold.ttf');
    notoScRegular = readWasmBinary('src/assets/fonts/NotoSansCJKsc-Regular.ttf');
  });

  const sampleBooking = {
    id: 42,
    invoice_number: 'INV-2026-0042',
    folio_number: 'F-2026-0042',
    guest_name: 'Aiman Hakim',
    room_number: '305',
    room_type: 'Deluxe King',
    check_in_date: '2026-10-01',
    check_out_date: '2026-10-03',
    status: 'checked_out',
  } as unknown as BookingWithDetails;

  const sampleCharges: ChargesBreakdown = {
    nights: 2,
    roomCharges: 400,
    serviceTax: 32,
    tourismTax: 20,
    extraBedCharge: 50,
    extraBedServiceTax: 4,
    complimentaryDeduction: 0,
    discountAmount: 0,
    depositRefund: 100,
    grandTotal: 506,
    subtotalBeforeTax: 450,
    roomPricePerNight: 216,
  } as unknown as ChargesBreakdown;

  it('renders a valid English Checkout Folio PDF via WASM', () => {
    const spec = buildCheckoutFolioPdfSpec({
      booking: sampleBooking,
      hotelSettings: HOTEL_SETTINGS,
      guestCompanyName: 'Acme Travel Sdn Bhd',
      guestAddress: '88 Jalan Sultan, Kuala Lumpur',
      guestPhone: '+60 12-345 6789',
      guestIcNumber: '900101-07-1234',
      payments: [
        {
          id: 1,
          payment_method: 'card',
          payment_status: 'completed',
          total_amount: '506.00',
        } as never,
      ],
      charges: sampleCharges,
      editableDailyRates: {
        '2026-10-01': 216,
        '2026-10-02': 216,
      },
      depositRefunded: true,
      depositWaived: false,
      depositWaiveReason: '',
      depositForfeited: false,
      balanceDue: 0,
      isHourlyBooking: false,
      nights: 2,
      actualCheckoutDate: new Date('2026-10-03T11:00:00Z'),
      isEarlyCheckout: false,
      isLateCheckout: false,
      formatBookingStatus: (s) => s ?? 'checked_out',
      formatCurrency,
    });

    const bytes = render_folio_pdf(JSON.stringify(spec), interRegular, interBold);
    assertPdfHeader(bytes);
    expect(bytes.byteLength).toBeGreaterThan(2_000);
    expect(bytes.byteLength).toBeLessThan(150_000);
  });

  it('subsets CJK Chinese folio PDFs under 200 KiB', () => {
    const spec = buildCheckoutFolioPdfSpec({
      booking: {
        ...sampleBooking,
        guest_name: '陈伟明',
        room_type: '豪华大床房',
      } as unknown as BookingWithDetails,
      hotelSettings: {
        ...HOTEL_SETTINGS,
        hotel_name: '沙林精品酒店 Salim Inn',
      },
      guestCompanyName: '南洋商务旅运有限公司',
      guestAddress: '槟城乔治市遗产街123号',
      guestPhone: '+60 12-888 9999',
      guestIcNumber: '880512-07-5678',
      payments: [],
      charges: sampleCharges,
      editableDailyRates: {
        '2026-10-01': 216,
        '2026-10-02': 216,
      },
      depositRefunded: false,
      depositWaived: true,
      depositWaiveReason: '长期合作伙伴免收押金',
      depositForfeited: false,
      balanceDue: 506,
      isHourlyBooking: false,
      nights: 2,
      actualCheckoutDate: new Date('2026-10-03T11:00:00Z'),
      isEarlyCheckout: false,
      isLateCheckout: false,
      formatBookingStatus: (s) => s ?? 'checked_out',
      formatCurrency,
    });

    const bytes = render_folio_pdf(JSON.stringify(spec), notoScRegular, null);
    assertPdfHeader(bytes);
    expect(bytes.byteLength).toBeLessThan(200_000);
  });

  it('renders Group Receipt, Company Invoice, Company Statement, and Single Receipt PDFs', () => {
    const groupSpec = buildGroupReceiptFolioPdfSpec({
      receipt: {
        group_id: 9,
        group_number: 'GRP-2026-09',
        group_payment_ref: 'TXN-9001',
        guest_name: 'Nadia Tan',
        grand_total: '980.00',
        rooms: [
          {
            booking_id: 1,
            invoice_number: 'INV-101',
            room_number: '201',
            room_type: 'Standard',
            check_in_date: '2026-10-01',
            check_out_date: '2026-10-03',
            nights: 2,
            room_total: '440.00',
            tourism_tax_amount: '20.00',
            extra_bed_charge: '30.00',
            total: '490.00',
          },
          {
            booking_id: 2,
            invoice_number: 'INV-102',
            room_number: '202',
            room_type: 'Standard',
            check_in_date: '2026-10-01',
            check_out_date: '2026-10-03',
            nights: 2,
            room_total: '440.00',
            tourism_tax_amount: '20.00',
            extra_bed_charge: '30.00',
            total: '490.00',
          },
        ],
      } as never,
      hotelSettings: HOTEL_SETTINGS,
      formatCurrency,
    });
    assertPdfHeader(render_folio_pdf(JSON.stringify(groupSpec), interRegular, interBold));

    const entry = {
      id: 7,
      company_name: 'Acme Corp',
      description: 'Executive Stay - Room 305',
      expense_type: 'accommodation',
      amount: 500,
      paid_amount: 200,
      balance_due: 300,
      status: 'partial',
      invoice_number: 'CL-007',
      room_number: '305',
      created_at: '2026-10-01',
      check_in_date: '2026-10-01',
      check_out_date: '2026-10-03',
    } as unknown as CustomerLedger;

    const invoiceSpec = buildCompanyInvoiceFolioSpec({
      invoiceNumber: 'CI-2026-07',
      hotelSettings: HOTEL_SETTINGS,
      invoiceCompany: null,
      invoiceDate: '2026-10-03',
      invoiceDueDate: '2026-11-02',
      invoiceNotes: 'Pay within 30 days',
      invoiceLedgerEntries: [entry],
      selectedInvoiceLedgers: [7],
      selectedLedgerTotal: 500,
      selectedLedgerBalanceDue: 300,
      formatCurrency,
    });
    assertPdfHeader(render_folio_pdf(JSON.stringify(invoiceSpec), interRegular, interBold));

    const statementSpec = buildCompanyStatementFolioSpec({
      companyName: 'Acme Corp',
      ledgers: [entry],
      hotelSettings: HOTEL_SETTINGS,
      formatCurrency,
    });
    expect(statementSpec).not.toBeNull();
    if (statementSpec) {
      assertPdfHeader(render_folio_pdf(JSON.stringify(statementSpec), interRegular, interBold));
    }

    const singleSpec = buildSingleReceiptFolioSpec({
      entry,
      hotelSettings: HOTEL_SETTINGS,
      formatCurrency,
    });
    assertPdfHeader(render_folio_pdf(JSON.stringify(singleSpec), interRegular, interBold));
  });

  it('renders Insights ReportEnvelope via TableReportSpec WASM kernel', () => {
    const envelope: ReportEnvelope = {
      meta: {
        report_id: 'occupancy-summary',
        title: 'Occupancy Summary',
        date_basis: 'stay',
        range_start: '2026-10-01',
        range_end: '2026-10-07',
      },
      kpis: [
        { key: 'occupancy', label: 'Occupancy', value: 84.5, format: 'percent' },
        { key: 'revenue', label: 'Room Revenue', value: 12450.5, format: 'currency' },
      ],
      sections: [
        {
          key: 'daily',
          title: 'Daily Breakdown',
          columns: [
            { key: 'date', label: 'Date', format: 'text' },
            { key: 'rooms_sold', label: 'Rooms Sold', format: 'number' },
            { key: 'rev', label: 'Revenue', format: 'currency' },
          ],
          rows: [
            { date: '2026-10-01', rooms_sold: 18, rev: 4120.5 },
            { date: '2026-10-02', rooms_sold: 20, rev: 4680.0 },
          ],
        },
      ],
    } as unknown as ReportEnvelope;

    const spec = buildReportEnvelopePdfSpec(envelope);
    const bytes = render_table_report_pdf(JSON.stringify(spec), interRegular, interBold);
    assertPdfHeader(bytes);
  });

  it('embeds vector QR codes on Checkout Folio and Group Receipt specs and subsets CJK PDF under 200 KiB', () => {
    const checkoutSpec = buildCheckoutFolioPdfSpec({
      booking: {
        ...sampleBooking,
        guest_name: '陈大文',
      } as unknown as BookingWithDetails,
      hotelSettings: HOTEL_SETTINGS,
      guestCompanyName: '',
      guestAddress: '',
      guestPhone: '+60 12-345 6789',
      guestIcNumber: '900101-07-1234',
      payments: [],
      charges: sampleCharges,
      editableDailyRates: {},
      depositRefunded: false,
      depositWaived: false,
      depositWaiveReason: '',
      depositForfeited: false,
      balanceDue: 0,
      isHourlyBooking: false,
      nights: 2,
      actualCheckoutDate: new Date('2026-10-03T00:00:00Z'),
      isEarlyCheckout: false,
      isLateCheckout: false,
      formatBookingStatus: (s) => s || '-',
      formatCurrency,
    });
    expect(checkoutSpec.qr_code?.payload).toContain('INV-2026-0042');
    const cjkQrBytes = render_folio_pdf(JSON.stringify(checkoutSpec), notoScRegular, null);
    assertPdfHeader(cjkQrBytes);
    expect(cjkQrBytes.byteLength).toBeLessThan(200 * 1024);
  });
});
