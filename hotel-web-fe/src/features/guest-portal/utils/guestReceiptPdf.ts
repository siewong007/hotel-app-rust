import { getActiveLocale, t } from '../../../i18n';
import type { PdfFolioSpec } from '../../../wasm/pdfClient';

export interface GuestReceiptPdfInput {
  bookingNumber: string;
  receiptId: string;
  guestName?: string | null;
  roomLabel?: string | null;
  checkInDate: string;
  checkOutDate: string;
  paymentMethod?: string | null;
  amountFormatted: string;
  hotelName?: string | null;
  portalVerifyUrl?: string | null;
}

const sanitizeFilenamePart = (raw: string): string =>
  raw.replace(/[^a-zA-Z0-9._-]+/g, '-').replace(/^-+|-+$/g, '') || 'receipt';

export const buildGuestReceiptPdfSpec = (input: GuestReceiptPdfInput): PdfFolioSpec => {
  const hotelName = input.hotelName?.trim() || 'Salim Inn';
  const verifyUrl =
    input.portalVerifyUrl ||
    (typeof window !== 'undefined' && window.location?.origin
      ? `${window.location.origin}/guest/dashboard?booking=${encodeURIComponent(input.bookingNumber)}`
      : `receipt:${input.bookingNumber}:${input.receiptId}`);

  return {
    orientation: 'portrait',
    hotel_name: hotelName,
    document_title: t('guestPortal:dashboard.bookings.details.receiptTitle'),
    document_badge: input.receiptId,
    meta_columns: [
      {
        heading: t('guestPortal:dashboard.bookings.details.receiptTitle'),
        rows: [
          { label: t('guestPortal:dashboard.bookings.colBooking'), value: input.bookingNumber },
          { label: t('guestPortal:dashboard.bookings.details.receiptId'), value: input.receiptId },
        ],
      },
      {
        heading: t('guestPortal:dashboard.bookings.details.stay'),
        rows: [
          ...(input.guestName
            ? [{ label: t('common:field.name'), value: input.guestName }]
            : []),
          ...(input.roomLabel
            ? [{ label: t('bookings:labels.room'), value: input.roomLabel }]
            : []),
          {
            label: t('guestPortal:dashboard.bookings.details.stay'),
            value: `${input.checkInDate} - ${input.checkOutDate}`,
          },
        ],
      },
    ],
    sections: [
      {
        show_head: true,
        head: [
          t('guestPortal:dashboard.bookings.details.receiptId'),
          t('guestPortal:dashboard.bookings.details.paymentMethod'),
          t('guestPortal:dashboard.bookings.details.amount'),
        ],
        body: [
          [
            input.receiptId,
            input.paymentMethod || '-',
            input.amountFormatted,
          ],
        ],
        columns: [
          { align: 'left' },
          { align: 'left' },
          { width_mm: 40, align: 'right', bold: true },
        ],
      },
    ],
    totals: [
      {
        label: t('guestPortal:dashboard.bookings.details.amount'),
        value: input.amountFormatted,
        bold: true,
        accent_color: [22, 163, 74],
      },
    ],
    qr_code: {
      payload: verifyUrl,
      caption: t('guestPortal:dashboard.bookings.details.verifyQrCaption'),
      size_mm: 20,
    },
    footer_template: `${hotelName} · {page} / {total}`,
  };
};

/**
 * Lazily imports the WASM PDF client only on click so the anonymous/portal
 * guest landing shell ships 0 B of krilla PDF WASM upfront.
 */
export const downloadGuestReceiptPdf = async (input: GuestReceiptPdfInput): Promise<Blob> => {
  const { downloadPdfBlob, renderFolioPdf } = await import('../../../wasm/pdfClient');
  const spec = buildGuestReceiptPdfSpec(input);
  const bytes = await renderFolioPdf(spec, getActiveLocale());
  return downloadPdfBlob(bytes, `receipt-${sanitizeFilenamePart(input.bookingNumber)}.pdf`);
};

export const printGuestReceiptPdf = async (input: GuestReceiptPdfInput): Promise<void> => {
  try {
    const { printPdfBytesViaIframe, renderFolioPdf } = await import('../../../wasm/pdfClient');
    const spec = buildGuestReceiptPdfSpec(input);
    const bytes = await renderFolioPdf(spec, getActiveLocale());
    if (await printPdfBytesViaIframe(bytes)) {
      return;
    }
  } catch {
    // Fall back to browser print when WASM/PDF frame printing is unavailable.
  }
  window.print();
};
