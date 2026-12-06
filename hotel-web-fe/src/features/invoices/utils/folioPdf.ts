import type { BookingWithDetails } from '../../../types';
import type { HotelSettings } from '../../../utils/hotelSettings';
import type { ChargesBreakdown } from './chargesCalculation';
import { isDepositLikePayment } from './payments';
import type { CheckoutPaymentRecord } from '../types';
import type { GroupReceipt } from '../api/groupReceipt';
import { addLocalDays, formatHotelDate, formatLocalDate, parseLocalDate } from '../../../utils/date';
import { getActiveLocale, t } from '../../../i18n';
import { divideMoney, isLessMoney, isPositiveMoney, subtractMoney, toMoneyNumber } from '../../../utils/money';
import {
  downloadPdfBlob,
  renderFolioPdf,
  type PdfFolioMetaColumn,
  type PdfFolioSpec,
  type PdfFolioTotalsRow,
  type PdfSectionSpec,
} from '../../../wasm/pdfClient';

export interface CheckoutFolioPdfInput {
  booking: BookingWithDetails;
  hotelSettings: HotelSettings;
  guestCompanyName: string;
  guestAddress: string;
  guestPhone: string;
  guestIcNumber: string;
  payments: CheckoutPaymentRecord[];
  charges: ChargesBreakdown;
  editableDailyRates: Record<string, number>;
  depositRefunded: boolean;
  depositWaived: boolean;
  depositWaiveReason: string;
  depositForfeited: boolean;
  balanceDue: number;
  isHourlyBooking: boolean;
  nights: number;
  actualCheckoutDate: Date;
  isEarlyCheckout: boolean;
  isLateCheckout: boolean;
  formatBookingStatus: (status?: string) => string;
  formatCurrency: (value: number) => string;
}

const formatPaymentMethod = (method?: string | null): string =>
  method?.replace('_', ' ').replace(/\b\w/g, (letter) => letter.toUpperCase()) || '-';

const sanitizeFilenamePart = (raw: string): string =>
  raw.replace(/[^a-zA-Z0-9._-]+/g, '-').replace(/^-+|-+$/g, '') || 'folio';

const buildPortalVerificationUrl = (paramKey: 'ref' | 'group', identifier: string): string => {
  const origin =
    typeof window !== 'undefined' && window.location?.origin ? window.location.origin : '';
  return origin
    ? `${origin}/portal?${paramKey}=${encodeURIComponent(identifier)}`
    : `${paramKey}:${identifier}`;
};

export const buildCheckoutFolioPdfSpec = (input: CheckoutFolioPdfInput): PdfFolioSpec => {
  const {
    booking,
    hotelSettings,
    guestCompanyName,
    guestAddress,
    guestPhone,
    guestIcNumber,
    payments,
    charges,
    editableDailyRates,
    depositRefunded,
    depositWaived,
    depositWaiveReason,
    depositForfeited,
    balanceDue,
    isHourlyBooking,
    nights,
    actualCheckoutDate,
    isEarlyCheckout,
    isLateCheckout,
    formatBookingStatus,
    formatCurrency,
  } = input;

  const folioId = String(booking.invoice_number || booking.folio_number || `#${booking.id}`);
  const subtitleParts = [
    hotelSettings.hotel_address,
    hotelSettings.hotel_phone || hotelSettings.hotel_email
      ? t('finance:checkout.phoneEmail', {
          phone: hotelSettings.hotel_phone,
          email: hotelSettings.hotel_email,
        })
      : '',
  ].filter(Boolean);

  const checkoutDisplay = `${formatHotelDate(actualCheckoutDate)}${
    isEarlyCheckout ? ` ${t('finance:checkout.earlyCheckoutTag')}` : ''
  }${isLateCheckout ? ` ${t('finance:checkout.lateCheckoutTag')}` : ''}`;

  const guestRows = [
    { label: t('common:field.name'), value: booking.guest_name || '-' },
    {
      label: t('finance:ledger.field.room'),
      value: `${booking.room_number || '-'}${booking.room_type ? ` - ${booking.room_type}` : ''}`,
    },
  ];
  if (guestCompanyName) {
    guestRows.push({ label: t('finance:ledger.field.company'), value: guestCompanyName });
  }
  if (guestPhone) {
    guestRows.push({ label: t('common:field.phone'), value: guestPhone });
  }
  if (guestIcNumber) {
    guestRows.push({ label: t('finance:checkout.field.idIc'), value: guestIcNumber });
  }
  if (guestAddress) {
    guestRows.push({ label: t('common:field.address'), value: guestAddress });
  }

  const stayRows = [
    { label: t('finance:checkout.checkIn'), value: formatHotelDate(booking.check_in_date) },
    { label: t('finance:checkout.checkOut'), value: checkoutDisplay },
  ];
  if (isEarlyCheckout || isLateCheckout) {
    stayRows.push({
      label: t('finance:checkout.scheduled'),
      value: formatHotelDate(booking.check_out_date),
    });
  }
  stayRows.push({
    label: t('finance:checkout.duration'),
    value: isHourlyBooking
      ? t('finance:checkout.hourlyStay')
      : t('finance:checkout.nights', { count: nights }),
  });

  const metaColumns: PdfFolioMetaColumn[] = [
    {
      heading: t('finance:checkout.invoiceDetails'),
      rows: [
        { label: t('finance:checkout.field.invoiceNumber'), value: folioId },
        { label: t('common:field.date'), value: formatHotelDate(new Date()) },
        { label: t('common:field.status'), value: formatBookingStatus(booking.status) },
      ],
    },
    { heading: t('finance:checkout.guestInfo'), rows: guestRows },
    { heading: t('finance:checkout.stayDetails'), rows: stayRows },
  ];

  const chargeRows: string[][] = [];
  if (isHourlyBooking) {
    chargeRows.push([t('finance:checkout.roomChargesHourly'), formatCurrency(charges.roomCharges)]);
  } else {
    const taxRate = hotelSettings.service_tax_rate / 100;
    const taxMultiplier = 1 + taxRate;
    const checkIn = parseLocalDate(booking.check_in_date);
    for (let i = 0; i < nights; i++) {
      const date = addLocalDays(checkIn, i);
      const dateKey = formatLocalDate(date);
      const taxInclusiveRate = editableDailyRates[dateKey] || 0;
      const dayRate = divideMoney(taxInclusiveRate, taxMultiplier);
      const dayTax = subtractMoney(taxInclusiveRate, dayRate);
      chargeRows.push([
        t('finance:checkout.roomChargeDay', { date: formatHotelDate(date) }),
        formatCurrency(dayRate),
      ]);
      if (isPositiveMoney(dayTax)) {
        chargeRows.push([
          `  ${t('finance:checkout.serviceTaxPct', { rate: hotelSettings.service_tax_rate })}`,
          formatCurrency(dayTax),
        ]);
      }
    }
  }

  if (isPositiveMoney(charges.tourismTax)) {
    if (isHourlyBooking || nights <= 0) {
      chargeRows.push([t('finance:checkout.tourismTax'), formatCurrency(charges.tourismTax)]);
    } else {
      const perNight = divideMoney(charges.tourismTax, nights);
      const checkIn = parseLocalDate(booking.check_in_date);
      for (let i = 0; i < nights; i++) {
        const date = addLocalDays(checkIn, i);
        chargeRows.push([
          t('finance:checkout.tourismTaxDay', { date: formatHotelDate(date) }),
          formatCurrency(perNight),
        ]);
      }
    }
  }

  if (isPositiveMoney(charges.extraBedCharge)) {
    chargeRows.push([
      t('finance:checkout.extraBedCharge'),
      formatCurrency(charges.extraBedCharge),
    ]);
    if (isPositiveMoney(charges.extraBedServiceTax)) {
      chargeRows.push([
        `  ${t('finance:checkout.serviceTaxPct', { rate: hotelSettings.service_tax_rate })}`,
        formatCurrency(charges.extraBedServiceTax),
      ]);
    }
  }

  if (isPositiveMoney(charges.complimentaryDeduction)) {
    chargeRows.push([
      t('finance:checkout.complimentaryDeduction', { defaultValue: 'Complimentary Deduction' }),
      `- ${formatCurrency(charges.complimentaryDeduction)}`,
    ]);
  }
  if (isPositiveMoney(charges.discountAmount)) {
    chargeRows.push([
      t('finance:checkout.discountDeduction', { defaultValue: 'Discount' }),
      `- ${formatCurrency(charges.discountAmount)}`,
    ]);
  }
  if (isPositiveMoney(charges.depositRefund)) {
    const state = depositRefunded
      ? t('finance:deposit.print.refundedTag')
      : depositForfeited
        ? t('finance:deposit.print.forfeitedTag')
        : t('finance:deposit.print.pendingTag');
    chargeRows.push([
      t('finance:checkout.depositLine', { state }),
      formatCurrency(charges.depositRefund),
    ]);
  }

  const sections: PdfSectionSpec[] = [
    {
      heading: t('finance:checkout.invoiceDetails'),
      show_head: true,
      head: [t('common:field.description'), t('common:field.amount')],
      body: chargeRows,
      columns: [{ align: 'left' }, { width_mm: 36, align: 'right', bold: true }],
    },
  ];

  const settledPayments = payments.filter(
    (payment) => payment.payment_status === 'completed' && !isDepositLikePayment(payment),
  );
  if (settledPayments.length > 0) {
    sections.push({
      heading: t('finance:ledger.payment.method'),
      show_head: true,
      head: [t('finance:ledger.payment.method'), t('finance:checkout.print.amountPaid')],
      body: settledPayments.map((payment) => [
        formatPaymentMethod(payment.payment_method),
        formatCurrency(toMoneyNumber(payment.total_amount)),
      ]),
      columns: [{ align: 'left' }, { width_mm: 36, align: 'right', bold: true }],
    });
  }

  const totals: PdfFolioTotalsRow[] = [
    {
      label:
        charges.grandTotal >= 0
          ? t('finance:checkout.print.totalDue')
          : t('finance:checkout.print.totalRefund'),
      value: formatCurrency(Math.abs(charges.grandTotal)),
      bold: true,
    },
  ];
  if (isPositiveMoney(balanceDue)) {
    totals.push({
      label: t('finance:ledger.payment.balanceDue'),
      value: formatCurrency(balanceDue),
      bold: true,
      accent_color: [217, 119, 6],
    });
  } else {
    totals.push({
      label: isLessMoney(balanceDue, 0)
        ? t('finance:checkout.print.overpayment')
        : t('status:ledger.paid'),
      value: isLessMoney(balanceDue, 0) ? formatCurrency(Math.abs(balanceDue)) : '-',
      bold: true,
      accent_color: [22, 163, 74],
    });
  }

  const notes: string[] = [];
  if (depositWaived) {
    notes.push(
      `${t('finance:deposit.print.waivedTitle')}: ${t('finance:deposit.print.reasonLine', { reason: depositWaiveReason })}`,
    );
  } else if (depositForfeited) {
    notes.push(
      `${t('finance:deposit.print.forfeitedTitle')}: ${t('finance:deposit.print.forfeitedBody', { amount: formatCurrency(charges.depositRefund) })}`,
    );
  } else if (isPositiveMoney(charges.depositRefund)) {
    notes.push(
      `${t('finance:deposit.print.title')}: ${t('finance:deposit.print.refundedBody', { amount: formatCurrency(charges.depositRefund) })}`,
    );
  } else {
    notes.push(`${t('finance:deposit.print.title')}: ${t('finance:deposit.print.waivedMember')}`);
  }
  notes.push(t('finance:checkout.print.thanks', { name: hotelSettings.hotel_name }));
  notes.push(t('finance:checkout.print.generatedNote'));

  return {
    orientation: 'portrait',
    hotel_name: hotelSettings.hotel_name,
    hotel_subtitle: subtitleParts.join(' · ') || undefined,
    document_title: t('finance:checkout.invoiceDetails'),
    document_badge: folioId,
    meta_columns: metaColumns,
    sections,
    totals,
    notes,
    footer_template: `${hotelSettings.hotel_name} · {page} / {total}`,
    qr_code: {
      payload: buildPortalVerificationUrl('ref', folioId),
      caption: t('finance:checkout.verifyQrCaption', { folio: folioId }),
      size_mm: 22,
    },
  };
};

export const downloadCheckoutFolioPdf = async (
  input: CheckoutFolioPdfInput,
): Promise<Blob> => {
  const spec = buildCheckoutFolioPdfSpec(input);
  const bytes = await renderFolioPdf(spec, getActiveLocale());
  const rawId = String(input.booking.invoice_number || input.booking.folio_number || input.booking.id);
  return downloadPdfBlob(bytes, `invoice-${sanitizeFilenamePart(rawId)}.pdf`);
};

export interface GroupReceiptPdfInput {
  receipt: GroupReceipt;
  hotelSettings: HotelSettings;
  formatCurrency: (value: number) => string;
}

export const buildGroupReceiptFolioPdfSpec = ({
  receipt,
  hotelSettings,
  formatCurrency,
}: GroupReceiptPdfInput): PdfFolioSpec => {
  const money = (v: string | number) => formatCurrency(toMoneyNumber(v));
  const subtitleParts = [
    hotelSettings.hotel_address,
    hotelSettings.hotel_phone || hotelSettings.hotel_email
      ? t('finance:checkout.phoneEmail', {
          phone: hotelSettings.hotel_phone,
          email: hotelSettings.hotel_email,
        })
      : '',
  ].filter(Boolean);

  const detailsRows = [
    { label: t('finance:groupReceipt.groupNumber'), value: receipt.group_number },
    { label: t('common:field.date'), value: formatHotelDate(new Date()) },
  ];
  if (receipt.group_payment_ref) {
    detailsRows.push({
      label: t('finance:groupReceipt.paymentRef'),
      value: receipt.group_payment_ref,
    });
  }

  return {
    orientation: 'landscape',
    hotel_name: hotelSettings.hotel_name,
    hotel_subtitle: subtitleParts.join(' · ') || undefined,
    document_title: t('finance:groupReceipt.title'),
    document_badge: receipt.group_number,
    meta_columns: [
      { heading: t('finance:groupReceipt.title'), rows: detailsRows },
      {
        heading: t('finance:checkout.guestInfo'),
        rows: [
          { label: t('common:field.name'), value: receipt.guest_name || '-' },
          { label: t('finance:groupReceipt.rooms'), value: String(receipt.rooms.length) },
        ],
      },
    ],
    sections: [
      {
        show_head: true,
        head: [
          t('finance:checkout.field.invoiceNumber'),
          t('finance:ledger.field.room'),
          t('finance:groupReceipt.dates'),
          t('finance:groupReceipt.nights'),
          t('finance:groupReceipt.roomCharges'),
          t('finance:groupReceipt.tourismTax'),
          t('finance:groupReceipt.extraBeds'),
          t('finance:groupReceipt.total'),
        ],
        body: receipt.rooms.map((room) => [
          room.invoice_number,
          `${room.room_number ?? ''}${room.room_type ? ` - ${room.room_type}` : ''}`.trim() || '-',
          `${formatHotelDate(room.check_in_date)} - ${formatHotelDate(room.check_out_date)}`,
          String(room.nights),
          money(room.room_total),
          money(room.tourism_tax_amount),
          money(room.extra_bed_charge),
          money(room.total),
        ]),
        columns: [
          { align: 'left' },
          { align: 'left' },
          { align: 'left' },
          { width_mm: 16, align: 'right' },
          { width_mm: 28, align: 'right' },
          { width_mm: 28, align: 'right' },
          { width_mm: 28, align: 'right' },
          { width_mm: 30, align: 'right', bold: true },
        ],
      },
    ],
    totals: [
      {
        label: t('finance:groupReceipt.grandTotal'),
        value: money(receipt.grand_total),
        bold: true,
      },
    ],
    footer_template: `${hotelSettings.hotel_name} · {page} / {total}`,
    qr_code: {
      payload: buildPortalVerificationUrl('group', receipt.group_number),
      caption: t('finance:checkout.verifyQrCaption', { folio: receipt.group_number }),
      size_mm: 20,
    },
  };
};

export const downloadGroupReceiptPdf = async (input: GroupReceiptPdfInput): Promise<Blob> => {
  const spec = buildGroupReceiptFolioPdfSpec(input);
  const bytes = await renderFolioPdf(spec, getActiveLocale());
  return downloadPdfBlob(
    bytes,
    `group-receipt-${sanitizeFilenamePart(input.receipt.group_number)}.pdf`,
  );
};
