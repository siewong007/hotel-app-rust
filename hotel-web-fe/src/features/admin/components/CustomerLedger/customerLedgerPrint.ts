// Print / download helpers extracted from CustomerLedgerPage.
//
// These build standalone HTML documents (or read the already-rendered invoice
// DOM node) and print them via a hidden iframe — the iframe approach is used so
// printing works inside the Tauri desktop shell as well as the browser.
//
// Everything here is intentionally framework-free: callers pass in the data and
// formatting helpers they already hold, keeping the page component thin.

import type { CustomerLedger, Company } from '../../../../types';
import type { HotelSettings } from '../../../../utils/hotelSettings';
import { formatDateForDisplay } from './helpers';
import { formatHotelDate, formatHotelDateTime } from '../../../../utils/date';
import { isPositiveMoney, sumMoney, toMoneyNumber } from '../../../../utils/money';
import { getActiveLocale, statusLabel, t } from '../../../../i18n';
import { paperTokens } from '../../../../theme';
import {
  downloadPdfBlob,
  renderFolioPdf,
  type PdfFolioMetaColumn,
  type PdfFolioSpec,
} from '../../../../wasm/pdfClient';

type FormatCurrency = (value: number) => string;

export function escapeHtml(value: unknown): string {
  return String(value ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function sanitizeStatusClass(status: string): string {
  return status.toLowerCase().replace(/[^a-z0-9_-]/g, '');
}

// Write an HTML string into a throwaway iframe and trigger the print dialog,
// then tear the iframe down once printing has had a chance to start.
function printHtmlViaIframe(htmlContent: string): void {
  const printFrame = document.createElement('iframe');
  printFrame.style.position = 'absolute';
  printFrame.style.top = '-10000px';
  printFrame.style.left = '-10000px';
  printFrame.style.width = '0';
  printFrame.style.height = '0';
  document.body.appendChild(printFrame);

  const frameDoc = printFrame.contentWindow?.document;
  if (frameDoc) {
    frameDoc.open();
    frameDoc.write(htmlContent);
    frameDoc.close();

    setTimeout(() => {
      printFrame.contentWindow?.print();
      setTimeout(() => {
        document.body.removeChild(printFrame);
      }, 1000);
    }, 250);
  }
}

// Print the on-screen company invoice by lifting its rendered markup into a
// print document with print-friendly CSS (including MUI element overrides).
export function printCompanyInvoice(invoiceNumber: string): void {
  const invoiceContent = document.getElementById('company-invoice-content');
  if (!invoiceContent) return;

  const printFrame = document.createElement('iframe');
  printFrame.style.position = 'absolute';
  printFrame.style.top = '-10000px';
  printFrame.style.left = '-10000px';
  printFrame.style.width = '0';
  printFrame.style.height = '0';
  document.body.appendChild(printFrame);

  const printDoc = printFrame.contentDocument || printFrame.contentWindow?.document;
  if (!printDoc) {
    document.body.removeChild(printFrame);
    return;
  }

  printDoc.open();
  printDoc.write(`
    <!DOCTYPE html>
    <html>
      <head>
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:;" />
        <title>${escapeHtml(t('finance:ledger.print.invoiceDocTitle', { number: invoiceNumber }))}</title>
        <style>
          * { margin: 0; padding: 0; box-sizing: border-box; }
          body { font-family: Arial, sans-serif; padding: 20px; color: ${paperTokens.text}; }
          .invoice-header, [class*="header"] { text-align: center; margin-bottom: 30px; border-bottom: 2px solid ${paperTokens.accent} !important; padding-bottom: 20px; }
          .invoice-header h1, [class*="header"] h4, [class*="header"] h5 { color: ${paperTokens.accentText}; font-size: 28px; margin-bottom: 5px; }
          .invoice-header p, [class*="header"] p { color: ${paperTokens.textSecondary}; font-size: 14px; }
          .invoice-meta { display: flex; justify-content: space-between; margin-bottom: 30px; }
          .invoice-meta div { flex: 1; }
          .invoice-meta h3 { font-size: 14px; color: ${paperTokens.accentText}; margin-bottom: 10px; text-transform: uppercase; }
          .invoice-meta p { font-size: 13px; margin: 5px 0; line-height: 1.6; }
          .invoice-meta .label { color: ${paperTokens.textSecondary}; display: inline-block; min-width: 120px; }
          .invoice-meta .value { font-weight: 600; color: ${paperTokens.text}; }
          /* MUI overrides for print */
          .MuiGrid-container { display: flex !important; flex-wrap: wrap !important; width: 100% !important; margin-bottom: 20px !important; }
          .MuiGrid-item { padding: 8px !important; }
          [class*="MuiGrid-grid-xs-6"] { flex: 0 0 50% !important; max-width: 50% !important; }
          [class*="MuiTypography-overline"] { font-size: 11px !important; text-transform: uppercase !important; letter-spacing: 1px !important; color: ${paperTokens.accentText} !important; font-weight: 600 !important; }
          table { width: 100%; border-collapse: collapse; margin: 20px 0; }
          th { background-color: ${paperTokens.accent} !important; color: ${paperTokens.onAccent} !important; padding: 12px; text-align: left; font-size: 13px; text-transform: uppercase; -webkit-print-color-adjust: exact; print-color-adjust: exact; }
          td { padding: 12px; border-bottom: 1px solid ${paperTokens.border}; font-size: 13px; }
          .amount, [class*="amount"] { text-align: right; font-weight: 600; }
          .total-row, tr:last-child { background-color: ${paperTokens.surfaceSunken} !important; -webkit-print-color-adjust: exact; print-color-adjust: exact; }
          .total-row td { border-top: 3px double ${paperTokens.accent}; font-size: 16px; font-weight: 700; padding: 15px 12px; color: ${paperTokens.accentText}; }
          /* MUI Paper/Table overrides */
          .MuiPaper-root, .MuiTableContainer-root { box-shadow: none !important; border: 1px solid ${paperTokens.border} !important; border-radius: 0 !important; }
          .MuiTableHead-root .MuiTableRow-root { background-color: ${paperTokens.accent} !important; -webkit-print-color-adjust: exact; print-color-adjust: exact; }
          .MuiTableHead-root .MuiTableCell-root { background-color: ${paperTokens.accent} !important; color: ${paperTokens.onAccent} !important; font-weight: 700 !important; text-transform: uppercase !important; font-size: 13px !important; -webkit-print-color-adjust: exact; print-color-adjust: exact; }
          .MuiTableBody-root .MuiTableCell-root { padding: 12px !important; border-bottom: 1px solid ${paperTokens.border} !important; font-size: 13px !important; }
          .MuiDivider-root { border-color: ${paperTokens.border} !important; margin: 15px 0 !important; }
          .footer, [class*="footer"] { margin-top: 40px; text-align: center; padding-top: 20px; border-top: 1px solid ${paperTokens.border}; font-size: 12px; color: ${paperTokens.textSecondary}; }
          .footer strong { display: block; font-size: 14px; color: ${paperTokens.accentText}; margin-bottom: 5px; }
          /* Hide MUI visual-only elements */
          .MuiChip-root { display: none !important; }
          hr { border: none; border-top: 1px solid ${paperTokens.border}; margin: 15px 0; }
          @media print { body { padding: 0; } }
        </style>
      </head>
      <body>
        ${invoiceContent.innerHTML}
      </body>
    </html>
  `);
  printDoc.close();

  setTimeout(() => {
    printFrame.contentWindow?.focus();
    printFrame.contentWindow?.print();
    setTimeout(() => {
      document.body.removeChild(printFrame);
    }, 1000);
  }, 250);
}

export interface CompanyInvoiceParams {
  invoiceNumber: string;
  hotelSettings: HotelSettings;
  invoiceCompany: Company | null;
  invoiceDate: string;
  invoiceDueDate: string;
  invoiceNotes: string;
  invoiceLedgerEntries: CustomerLedger[];
  selectedInvoiceLedgers: number[];
  selectedLedgerTotal: number;
  selectedLedgerBalanceDue: number;
  formatCurrency: FormatCurrency;
}

const buildCompanyContactSubtitle = (hotelSettings: HotelSettings): string | undefined => {
  const parts = [
    hotelSettings.hotel_address,
    hotelSettings.hotel_phone || hotelSettings.hotel_email
      ? `${t('common:field.phone')}: ${hotelSettings.hotel_phone} | ${t('common:field.email')}: ${hotelSettings.hotel_email}`
      : '',
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(' · ') : undefined;
};

export function buildCompanyInvoiceFolioSpec(params: CompanyInvoiceParams): PdfFolioSpec {
  const {
    invoiceNumber,
    hotelSettings,
    invoiceCompany,
    invoiceDate,
    invoiceDueDate,
    invoiceNotes,
    invoiceLedgerEntries,
    selectedInvoiceLedgers,
    selectedLedgerTotal,
    selectedLedgerBalanceDue,
    formatCurrency,
  } = params;

  const billToRows = [
    { label: t('finance:ledger.field.company'), value: invoiceCompany?.company_name || '-' },
  ];
  if (invoiceCompany?.registration_number) {
    billToRows.push({
      label: t('finance:ledger.invoice.regNo', { number: invoiceCompany.registration_number }),
      value: invoiceCompany.registration_number,
    });
  }
  const addressParts = [
    invoiceCompany?.billing_address,
    [invoiceCompany?.billing_city, invoiceCompany?.billing_state, invoiceCompany?.billing_postal_code]
      .filter(Boolean)
      .join(', '),
  ].filter(Boolean);
  if (addressParts.length > 0) {
    billToRows.push({ label: t('common:field.address'), value: addressParts.join(', ') });
  }
  if (invoiceCompany?.contact_person) {
    billToRows.push({ label: t('finance:ledger.invoice.attn'), value: invoiceCompany.contact_person });
  }
  if (invoiceCompany?.contact_email) {
    billToRows.push({ label: t('common:field.email'), value: invoiceCompany.contact_email });
  }
  if (invoiceCompany?.contact_phone) {
    billToRows.push({ label: t('common:field.phone'), value: invoiceCompany.contact_phone });
  }

  const metaColumns: PdfFolioMetaColumn[] = [
    { heading: t('finance:ledger.invoice.billTo'), rows: billToRows },
    {
      heading: t('finance:ledger.invoice.docDetails'),
      rows: [
        { label: t('finance:ledger.field.invoiceDate'), value: formatDateForDisplay(invoiceDate) },
        { label: t('finance:ledger.field.dueDate'), value: formatDateForDisplay(invoiceDueDate) },
        {
          label: t('finance:ledger.invoice.terms'),
          value: t('finance:ledger.print.termsDays', { days: invoiceCompany?.payment_terms_days || 30 }),
        },
        {
          label: t('common:field.status'),
          value: statusLabel(t, 'ledger', isPositiveMoney(selectedLedgerBalanceDue) ? 'outstanding' : 'settled'),
        },
      ],
    },
  ];

  const selectedEntries = invoiceLedgerEntries.filter((l) => selectedInvoiceLedgers.includes(l.id));
  const body = selectedEntries.map((ledger) => {
    const amount = toMoneyNumber(ledger.amount);
    const paidAmount = toMoneyNumber(ledger.paid_amount);
    const balanceDue = toMoneyNumber(ledger.balance_due);
    return [
      ledger.description,
      formatDateForDisplay(ledger.created_at),
      ledger.room_number || '-',
      formatCurrency(amount),
      isPositiveMoney(paidAmount) ? formatCurrency(paidAmount) : '-',
      formatCurrency(balanceDue),
    ];
  });

  const notes = invoiceNotes
    ? [
        `${t('common:field.notes')}: ${invoiceNotes}`,
        t('finance:ledger.invoice.thanks'),
        t('finance:ledger.invoice.paymentTermsNote', { days: invoiceCompany?.payment_terms_days || 30 }),
      ]
    : [
        t('finance:ledger.invoice.thanks'),
        t('finance:ledger.invoice.paymentTermsNote', { days: invoiceCompany?.payment_terms_days || 30 }),
      ];

  return {
    orientation: 'portrait',
    hotel_name: hotelSettings.hotel_name,
    hotel_subtitle: buildCompanyContactSubtitle(hotelSettings),
    document_title: t('finance:ledger.invoice.docTitle'),
    document_badge: `#${invoiceNumber}`,
    meta_columns: metaColumns,
    sections: [
      {
        show_head: true,
        head: [
          t('common:field.description'),
          t('common:field.date'),
          t('finance:ledger.field.room'),
          t('common:field.amount'),
          t('finance:ledger.col.paid'),
          t('finance:ledger.col.balance'),
        ],
        body,
        columns: [
          { align: 'left' },
          { width_mm: 24, align: 'left' },
          { width_mm: 18, align: 'left' },
          { width_mm: 26, align: 'right' },
          { width_mm: 24, align: 'right' },
          { width_mm: 26, align: 'right', bold: true },
        ],
      },
    ],
    totals: [
      { label: t('finance:ledger.invoice.subtotal'), value: formatCurrency(selectedLedgerTotal) },
      {
        label: t('finance:ledger.invoice.totalDue'),
        value: formatCurrency(selectedLedgerBalanceDue),
        bold: true,
        accent_color: isPositiveMoney(selectedLedgerBalanceDue) ? [198, 40, 40] : [22, 163, 74],
      },
    ],
    notes,
    footer_template: `${t('finance:ledger.invoice.generated')} | ${hotelSettings.hotel_name} · {page} / {total}`,
  };
}

export async function downloadCompanyInvoicePdf(params: CompanyInvoiceParams): Promise<Blob> {
  const spec = buildCompanyInvoiceFolioSpec(params);
  const bytes = await renderFolioPdf(spec, getActiveLocale());
  return downloadPdfBlob(
    bytes,
    `${t('finance:ledger.print.invoiceFileName', { number: params.invoiceNumber })}.pdf`,
  );
}

function downloadCompanyInvoiceHtmlFallback(params: CompanyInvoiceParams): void {
  const {
    invoiceNumber,
    hotelSettings,
    invoiceCompany,
    invoiceDate,
    invoiceDueDate,
    invoiceNotes,
    invoiceLedgerEntries,
    selectedInvoiceLedgers,
    selectedLedgerTotal,
    selectedLedgerBalanceDue,
    formatCurrency,
  } = params;

  const htmlContent = `
    <!DOCTYPE html>
    <html>
      <head>
        <meta charset="utf-8">
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:;" />
        <title>Invoice - ${escapeHtml(invoiceNumber)}</title>
        <style>
          * { margin: 0; padding: 0; box-sizing: border-box; }
          body { font-family: Arial, sans-serif; padding: 30px; color: ${paperTokens.text}; max-width: 800px; margin: 0 auto; }
          .invoice-header { text-align: center; margin-bottom: 25px; padding-bottom: 15px; border-bottom: 3px solid ${paperTokens.accent}; }
          .invoice-header h1 { color: ${paperTokens.accentText}; font-size: 28px; margin-bottom: 4px; }
          .invoice-header p { color: ${paperTokens.textSecondary}; font-size: 13px; margin: 2px 0; }
          .title-bar { background-color: ${paperTokens.accent}; color: ${paperTokens.onAccent}; padding: 8px 16px; margin-bottom: 25px; display: flex; justify-content: space-between; align-items: center; }
          .title-bar h2 { font-size: 18px; letter-spacing: 2px; text-transform: uppercase; margin: 0; }
          .title-bar span { font-size: 15px; font-weight: 600; }
          .meta { display: flex; justify-content: space-between; margin-bottom: 25px; }
          .meta-left { flex: 1; }
          .meta-right { min-width: 220px; text-align: right; }
          .meta h3 { font-size: 11px; color: ${paperTokens.accentText}; font-weight: 700; letter-spacing: 1.5px; text-transform: uppercase; margin-bottom: 8px; }
          .meta p { font-size: 13px; margin: 4px 0; line-height: 1.5; }
          .meta .label { color: ${paperTokens.textSecondary}; display: inline-block; min-width: 70px; }
          .meta .value { font-weight: 600; }
          .detail-row { display: flex; justify-content: space-between; margin-bottom: 4px; font-size: 13px; }
          .detail-row .dlabel { color: ${paperTokens.textSecondary}; }
          .detail-row .dvalue { font-weight: 600; margin-left: 12px; }
          table { width: 100%; border-collapse: collapse; margin-bottom: 0; border: 1px solid ${paperTokens.border}; }
          th { background-color: ${paperTokens.accent}; color: ${paperTokens.onAccent}; padding: 10px 12px; text-align: left; font-size: 12px; text-transform: uppercase; font-weight: 700; }
          th.right { text-align: right; }
          td { padding: 10px 12px; border-bottom: 1px solid ${paperTokens.borderSubtle}; font-size: 13px; }
          td.right { text-align: right; font-weight: 600; }
          tr.alt { background-color: ${paperTokens.surfaceSunken}; }
          tr.subtotal td { border-top: 2px solid ${paperTokens.border}; padding-top: 14px; font-weight: 600; }
          tr.total { background-color: ${paperTokens.surfaceSunken}; }
          tr.total td { border-top: 3px double ${paperTokens.accent}; font-size: 16px; font-weight: 700; color: ${paperTokens.accentText}; padding: 14px 12px; }
          .notes { margin-top: 25px; padding: 12px 16px; background: ${paperTokens.warningBg}; border-left: 4px solid ${paperTokens.warning}; }
          .notes strong { display: block; color: ${paperTokens.warning}; margin-bottom: 4px; font-size: 13px; }
          .notes p { color: ${paperTokens.warning}; font-size: 13px; white-space: pre-wrap; }
          .footer { margin-top: 40px; padding-top: 15px; border-top: 1px solid ${paperTokens.border}; text-align: center; }
          .footer .thanks { font-weight: 600; color: ${paperTokens.accentText}; font-size: 14px; margin-bottom: 4px; }
          .footer p { color: ${paperTokens.textSecondary}; font-size: 12px; margin: 3px 0; }
          .green { color: ${paperTokens.success}; }
          .red { color: ${paperTokens.danger}; }
          @media print { body { padding: 0; } }
        </style>
      </head>
      <body>
        <div class="invoice-header">
          <h1>${escapeHtml(hotelSettings.hotel_name)}</h1>
          <p>${escapeHtml(hotelSettings.hotel_address)}</p>
          <p>${escapeHtml(t('common:field.phone'))}: ${escapeHtml(hotelSettings.hotel_phone)} | ${escapeHtml(t('common:field.email'))}: ${escapeHtml(hotelSettings.hotel_email)}</p>
        </div>

        <div class="title-bar">
          <h2>${escapeHtml(t('finance:ledger.invoice.docTitle'))}</h2>
          <span>#${escapeHtml(invoiceNumber)}</span>
        </div>

        <div class="meta">
          <div class="meta-left">
            <h3>${escapeHtml(t('finance:ledger.invoice.billTo'))}</h3>
            <p><strong>${escapeHtml(invoiceCompany?.company_name || '')}</strong></p>
            ${invoiceCompany?.registration_number ? `<p>${escapeHtml(t('finance:ledger.invoice.regNo', { number: invoiceCompany.registration_number }))}</p>` : ''}
            ${invoiceCompany?.billing_address ? `<p>${escapeHtml(invoiceCompany.billing_address)}</p>` : ''}
            ${[invoiceCompany?.billing_city, invoiceCompany?.billing_state, invoiceCompany?.billing_postal_code].filter(Boolean).length > 0
              ? `<p>${escapeHtml([invoiceCompany?.billing_city, invoiceCompany?.billing_state, invoiceCompany?.billing_postal_code].filter(Boolean).join(', '))}</p>` : ''}
            ${invoiceCompany?.contact_person ? `<p><span class="label">${escapeHtml(t('finance:ledger.invoice.attn'))}:</span> <span class="value">${escapeHtml(invoiceCompany.contact_person)}</span></p>` : ''}
            ${invoiceCompany?.contact_email ? `<p><span class="label">${escapeHtml(t('common:field.email'))}:</span> ${escapeHtml(invoiceCompany.contact_email)}</p>` : ''}
            ${invoiceCompany?.contact_phone ? `<p><span class="label">${escapeHtml(t('common:field.phone'))}:</span> ${escapeHtml(invoiceCompany.contact_phone)}</p>` : ''}
          </div>
          <div class="meta-right">
            <h3>${escapeHtml(t('finance:ledger.invoice.docDetails'))}</h3>
            <div class="detail-row"><span class="dlabel">${escapeHtml(t('finance:ledger.field.invoiceDate'))}:</span><span class="dvalue">${escapeHtml(formatDateForDisplay(invoiceDate))}</span></div>
            <div class="detail-row"><span class="dlabel">${escapeHtml(t('finance:ledger.field.dueDate'))}:</span><span class="dvalue">${escapeHtml(formatDateForDisplay(invoiceDueDate))}</span></div>
            <div class="detail-row"><span class="dlabel">${escapeHtml(t('finance:ledger.invoice.terms'))}:</span><span class="dvalue">${escapeHtml(t('finance:ledger.print.termsDays', { days: invoiceCompany?.payment_terms_days || 30 }))}</span></div>
            <div class="detail-row"><span class="dlabel">${escapeHtml(t('common:field.status'))}:</span><span class="dvalue ${isPositiveMoney(selectedLedgerBalanceDue) ? 'red' : 'green'}">${escapeHtml(statusLabel(t, 'ledger', isPositiveMoney(selectedLedgerBalanceDue) ? 'outstanding' : 'settled'))}</span></div>
          </div>
        </div>

        <table>
          <thead>
            <tr>
              <th>${escapeHtml(t('common:field.description'))}</th>
              <th>${escapeHtml(t('common:field.date'))}</th>
              <th>${escapeHtml(t('finance:ledger.field.room'))}</th>
              <th class="right">${escapeHtml(t('common:field.amount'))}</th>
              <th class="right">${escapeHtml(t('finance:ledger.col.paid'))}</th>
              <th class="right">${escapeHtml(t('finance:ledger.col.balance'))}</th>
            </tr>
          </thead>
          <tbody>
            ${invoiceLedgerEntries
              .filter(l => selectedInvoiceLedgers.includes(l.id))
              .map((ledger, idx) => {
                const amount = toMoneyNumber(ledger.amount);
                const paidAmount = toMoneyNumber(ledger.paid_amount);
                const balanceDue = toMoneyNumber(ledger.balance_due);
                return `<tr class="${idx % 2 !== 0 ? 'alt' : ''}">
                  <td>${escapeHtml(ledger.description)}</td>
                  <td>${escapeHtml(formatDateForDisplay(ledger.created_at))}</td>
                  <td>${escapeHtml(ledger.room_number || '-')}</td>
                  <td class="right">${escapeHtml(formatCurrency(amount))}</td>
                  <td class="right green">${isPositiveMoney(paidAmount) ? escapeHtml(formatCurrency(paidAmount)) : '-'}</td>
                  <td class="right ${isPositiveMoney(balanceDue) ? 'red' : 'green'}">${escapeHtml(formatCurrency(balanceDue))}</td>
                </tr>`;
              }).join('')}
            <tr class="subtotal">
              <td colspan="3" style="text-align:right">${escapeHtml(t('finance:ledger.invoice.subtotal'))}:</td>
              <td class="right">${escapeHtml(formatCurrency(selectedLedgerTotal))}</td>
              <td colspan="2"></td>
            </tr>
            <tr class="total">
              <td colspan="5" style="text-align:right">${escapeHtml(t('finance:ledger.invoice.totalDue'))}:</td>
              <td class="right">${escapeHtml(formatCurrency(selectedLedgerBalanceDue))}</td>
            </tr>
          </tbody>
        </table>

        ${invoiceNotes ? `<div class="notes"><strong>${escapeHtml(t('common:field.notes'))}:</strong><p>${escapeHtml(invoiceNotes)}</p></div>` : ''}

        <div class="footer">
          <p class="thanks">${escapeHtml(t('finance:ledger.invoice.thanks'))}</p>
          <p>${escapeHtml(t('finance:ledger.invoice.paymentTermsNote', { days: invoiceCompany?.payment_terms_days || 30 }))}</p>
          <p>${escapeHtml(t('finance:ledger.invoice.generated'))} | ${escapeHtml(hotelSettings.hotel_name)}</p>
        </div>
      </body>
    </html>
  `;

  const blob = new Blob([htmlContent], { type: 'text/html' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `${t('finance:ledger.print.invoiceFileName', { number: invoiceNumber })}.html`;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

// Build and download a real vector PDF (via WASM Web Worker) in browser runtimes,
// falling back to standalone HTML download when Web Workers are unavailable.
export function downloadCompanyInvoice(params: CompanyInvoiceParams): void {
  if (typeof Worker !== 'undefined') {
    void downloadCompanyInvoicePdf(params).catch(() => {
      downloadCompanyInvoiceHtmlFallback(params);
    });
    return;
  }
  downloadCompanyInvoiceHtmlFallback(params);
}

// Print a full statement for one company: every ledger row plus summary totals.
export function printCompanyStatement(params: {
  companyName: string;
  ledgers: CustomerLedger[];
  hotelSettings: HotelSettings;
  formatCurrency: FormatCurrency;
  onEmpty: () => void;
}): void {
  const { companyName, ledgers, hotelSettings, formatCurrency, onEmpty } = params;

  const entries = ledgers.filter(l => l.company_name === companyName);
  if (entries.length === 0) {
    onEmpty();
    return;
  }
  const totalAmount = entries.reduce((sum, e) => sumMoney([sum, e.amount]), 0);
  const totalPaid = entries.reduce((sum, e) => sumMoney([sum, e.paid_amount]), 0);
  const totalBalance = entries.reduce((sum, e) => sumMoney([sum, e.balance_due]), 0);

  const htmlContent = `
    <html>
      <head>
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:;" />
        <title>${escapeHtml(t('finance:ledger.print.statementDocTitle', { company: companyName }))}</title>
        <style>
          body { font-family: Arial, sans-serif; padding: 20px; max-width: 800px; margin: 0 auto; }
          .header { text-align: center; margin-bottom: 30px; border-bottom: 2px solid #333; padding-bottom: 20px; }
          .header h1 { margin: 0; color: #333; }
          .header h2 { margin: 10px 0 0; color: #666; font-weight: normal; }
          .company-info { margin-bottom: 20px; }
          .summary { display: flex; justify-content: space-between; margin-bottom: 20px; background: #f5f5f5; padding: 15px; border-radius: 4px; }
          .summary-item { text-align: center; }
          .summary-item .label { font-size: 12px; color: #666; }
          .summary-item .value { font-size: 18px; font-weight: bold; }
          table { border-collapse: collapse; width: 100%; margin-top: 20px; }
          th, td { border: 1px solid #ddd; padding: 10px; text-align: left; }
          th { background-color: #26a69a; color: white; }
          tr:nth-child(even) { background-color: #f9f9f9; }
          .text-right { text-align: right; }
          .status-paid { color: green; }
          .status-pending { color: orange; }
          .status-overdue { color: red; }
          .footer { margin-top: 30px; text-align: center; color: #666; font-size: 12px; }
          @media print { body { padding: 0; } }
        </style>
      </head>
      <body>
        <div class="header">
          <h1>${escapeHtml(hotelSettings.hotel_name)}</h1>
          <h2>${escapeHtml(t('finance:ledger.print.statementTitle'))}</h2>
        </div>
        <div class="company-info">
          <h3>${escapeHtml(companyName)}</h3>
          <p>${escapeHtml(t('finance:ledger.print.statementDate'))} ${escapeHtml(formatHotelDate(new Date()))}</p>
        </div>
        <div class="summary">
          <div class="summary-item">
            <div class="label">${escapeHtml(t('finance:ledger.print.totalEntries'))}</div>
            <div class="value">${entries.length}</div>
          </div>
          <div class="summary-item">
            <div class="label">${escapeHtml(t('finance:ledger.payment.totalAmount'))}</div>
            <div class="value">${escapeHtml(formatCurrency(totalAmount))}</div>
          </div>
          <div class="summary-item">
            <div class="label">${escapeHtml(t('finance:ledger.print.totalPaid'))}</div>
            <div class="value" style="color: green;">${escapeHtml(formatCurrency(totalPaid))}</div>
          </div>
          <div class="summary-item">
            <div class="label">${escapeHtml(t('finance:ledger.payment.balanceDue'))}</div>
            <div class="value" style="color: ${isPositiveMoney(totalBalance) ? 'red' : 'green'};">${escapeHtml(formatCurrency(totalBalance))}</div>
          </div>
        </div>
        <table>
          <thead>
            <tr>
              <th>${escapeHtml(t('finance:ledger.field.invoiceNumber'))}</th>
              <th>${escapeHtml(t('common:field.date'))}</th>
              <th>${escapeHtml(t('bookings:details.checkIn'))}</th>
              <th>${escapeHtml(t('bookings:details.checkOut'))}</th>
              <th>${escapeHtml(t('common:field.description'))}</th>
              <th>${escapeHtml(t('common:field.type'))}</th>
              <th class="text-right">${escapeHtml(t('common:field.amount'))}</th>
              <th class="text-right">${escapeHtml(t('finance:ledger.col.paid'))}</th>
              <th class="text-right">${escapeHtml(t('finance:ledger.col.balance'))}</th>
              <th>${escapeHtml(t('common:field.status'))}</th>
            </tr>
          </thead>
          <tbody>
            ${entries.map(entry => `
              <tr>
                <td>${escapeHtml(entry.invoice_number || '-')}</td>
                <td>${escapeHtml(formatDateForDisplay(entry.created_at))}</td>
                <td>${escapeHtml(formatDateForDisplay(entry.check_in_date))}</td>
                <td>${escapeHtml(formatDateForDisplay(entry.check_out_date))}</td>
                <td>${escapeHtml(entry.description)}</td>
                <td>${escapeHtml(entry.expense_type)}</td>
                <td class="text-right">${escapeHtml(formatCurrency(toMoneyNumber(entry.amount)))}</td>
                <td class="text-right">${escapeHtml(formatCurrency(toMoneyNumber(entry.paid_amount)))}</td>
                <td class="text-right">${escapeHtml(formatCurrency(toMoneyNumber(entry.balance_due)))}</td>
                <td class="status-${sanitizeStatusClass(entry.status)}">${escapeHtml(statusLabel(t, 'ledger', entry.status))}</td>
              </tr>
            `).join('')}
          </tbody>
        </table>
        <div class="footer">
          <p>${escapeHtml(t('finance:ledger.print.generatedOn', { date: formatHotelDateTime(new Date()) }))}</p>
          <p>${escapeHtml(t('finance:ledger.print.appFooter', { hotel: hotelSettings.hotel_name }))}</p>
        </div>
      </body>
    </html>
  `;

  printHtmlViaIframe(htmlContent);
}

// Print a single payment receipt for one ledger entry.
export function printSingleReceipt(params: {
  entry: CustomerLedger;
  hotelSettings: HotelSettings;
  formatCurrency: FormatCurrency;
}): void {
  const { entry, hotelSettings, formatCurrency } = params;

  const htmlContent = `
    <html>
      <head>
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:;" />
        <title>${escapeHtml(t('finance:ledger.print.receiptDocTitle', { number: entry.invoice_number || entry.folio_number || `#${entry.id}` }))}</title>
        <style>
          body { font-family: Arial, sans-serif; padding: 20px; max-width: 600px; margin: 0 auto; }
          .header { text-align: center; margin-bottom: 20px; border-bottom: 2px solid #333; padding-bottom: 15px; }
          .header h1 { margin: 0; color: #333; font-size: 24px; }
          .header h2 { margin: 5px 0 0; color: #666; font-weight: normal; font-size: 16px; }
          .receipt-info { margin-bottom: 20px; }
          .receipt-row { display: flex; justify-content: space-between; padding: 8px 0; border-bottom: 1px solid #eee; }
          .receipt-row .label { color: #666; font-weight: 500; }
          .receipt-row .value { font-weight: 600; }
          .amount-section { background: #f5f5f5; padding: 15px; border-radius: 4px; margin-top: 20px; }
          .amount-row { display: flex; justify-content: space-between; padding: 5px 0; }
          .amount-row.total { font-size: 18px; font-weight: bold; border-top: 2px solid #333; margin-top: 10px; padding-top: 10px; }
          .status { display: inline-block; padding: 4px 12px; border-radius: 12px; font-size: 12px; font-weight: bold; text-transform: uppercase; }
          .status-paid { background: #e8f5e9; color: #2e7d32; }
          .status-pending { background: #e3f2fd; color: #1565c0; }
          .status-partial { background: #fff3e0; color: #e65100; }
          .status-overdue { background: #ffebee; color: #c62828; }
          .footer { margin-top: 30px; text-align: center; color: #666; font-size: 12px; border-top: 1px solid #ddd; padding-top: 15px; }
          @media print { body { padding: 0; } }
        </style>
      </head>
      <body>
        <div class="header">
          <h1>${escapeHtml(hotelSettings.hotel_name)}</h1>
          <h2>${escapeHtml(t('finance:ledger.print.receiptTitle'))}</h2>
        </div>
        <div class="receipt-info">
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('finance:ledger.print.receiptNumber'))}</span>
            <span class="value">${escapeHtml(entry.invoice_number || entry.folio_number || `#${entry.id}`)}</span>
          </div>
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('finance:ledger.field.company'))}</span>
            <span class="value">${escapeHtml(entry.company_name)}</span>
          </div>
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('common:field.description'))}</span>
            <span class="value">${escapeHtml(entry.description)}</span>
          </div>
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('finance:ledger.field.expenseType'))}</span>
            <span class="value">${escapeHtml(entry.expense_type)}</span>
          </div>
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('finance:ledger.print.dateCreated'))}</span>
            <span class="value">${escapeHtml(formatDateForDisplay(entry.created_at))}</span>
          </div>
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('finance:ledger.print.checkInDate'))}</span>
            <span class="value">${escapeHtml(formatDateForDisplay(entry.check_in_date))}</span>
          </div>
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('finance:ledger.print.checkOutDate'))}</span>
            <span class="value">${escapeHtml(formatDateForDisplay(entry.check_out_date))}</span>
          </div>
          ${entry.payment_date ? `
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('finance:ledger.payment.date'))}</span>
            <span class="value">${escapeHtml(formatDateForDisplay(entry.payment_date))}</span>
          </div>` : ''}
          ${entry.payment_method ? `
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('finance:ledger.payment.method'))}</span>
            <span class="value">${escapeHtml(entry.payment_method)}</span>
          </div>` : ''}
          ${entry.payment_reference ? `
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('finance:ledger.payment.reference'))}</span>
            <span class="value">${escapeHtml(entry.payment_reference)}</span>
          </div>` : ''}
          <div class="receipt-row">
            <span class="label">${escapeHtml(t('common:field.status'))}</span>
            <span class="value"><span class="status status-${sanitizeStatusClass(entry.status)}">${escapeHtml(statusLabel(t, 'ledger', entry.status))}</span></span>
          </div>
        </div>
        <div class="amount-section">
          <div class="amount-row">
            <span>${escapeHtml(t('finance:ledger.payment.totalAmount'))}</span>
            <span>${escapeHtml(formatCurrency(toMoneyNumber(entry.amount)))}</span>
          </div>
          <div class="amount-row">
            <span>${escapeHtml(t('finance:ledger.print.paidAmount'))}</span>
            <span style="color: green;">${escapeHtml(formatCurrency(toMoneyNumber(entry.paid_amount)))}</span>
          </div>
          <div class="amount-row total">
            <span>${escapeHtml(t('finance:ledger.payment.balanceDue'))}</span>
            <span style="color: ${isPositiveMoney(entry.balance_due) ? 'red' : 'green'};">${escapeHtml(formatCurrency(toMoneyNumber(entry.balance_due)))}</span>
          </div>
        </div>
        ${entry.notes ? `<div style="margin-top: 15px;"><strong>${escapeHtml(t('common:field.notes'))}:</strong> ${escapeHtml(entry.notes)}</div>` : ''}
        <div class="footer">
          <p>${escapeHtml(t('finance:ledger.print.generatedOn', { date: formatHotelDateTime(new Date()) }))}</p>
          <p>${escapeHtml(t('finance:ledger.print.appFooter', { hotel: hotelSettings.hotel_name }))}</p>
        </div>
      </body>
    </html>
  `;

  printHtmlViaIframe(htmlContent);
}

export function buildCompanyStatementFolioSpec(params: {
  companyName: string;
  ledgers: CustomerLedger[];
  hotelSettings: HotelSettings;
  formatCurrency: FormatCurrency;
}): PdfFolioSpec | null {
  const { companyName, ledgers, hotelSettings, formatCurrency } = params;
  const entries = ledgers.filter((l) => l.company_name === companyName);
  if (entries.length === 0) return null;

  const totalAmount = entries.reduce((sum, e) => sumMoney([sum, e.amount]), 0);
  const totalPaid = entries.reduce((sum, e) => sumMoney([sum, e.paid_amount]), 0);
  const totalBalance = entries.reduce((sum, e) => sumMoney([sum, e.balance_due]), 0);

  return {
    orientation: 'landscape',
    hotel_name: hotelSettings.hotel_name,
    hotel_subtitle: buildCompanyContactSubtitle(hotelSettings),
    document_title: t('finance:ledger.print.statementTitle'),
    document_badge: companyName,
    meta_columns: [
      {
        heading: companyName,
        rows: [
          { label: t('finance:ledger.print.statementDate'), value: formatHotelDate(new Date()) },
          { label: t('finance:ledger.print.totalEntries'), value: String(entries.length) },
        ],
      },
      {
        heading: t('finance:ledger.payment.totalAmount'),
        rows: [
          { label: t('finance:ledger.payment.totalAmount'), value: formatCurrency(totalAmount) },
          { label: t('finance:ledger.print.totalPaid'), value: formatCurrency(totalPaid) },
          { label: t('finance:ledger.payment.balanceDue'), value: formatCurrency(totalBalance) },
        ],
      },
    ],
    sections: [
      {
        show_head: true,
        head: [
          t('finance:ledger.field.invoiceNumber'),
          t('common:field.date'),
          t('bookings:details.checkIn'),
          t('bookings:details.checkOut'),
          t('common:field.description'),
          t('common:field.type'),
          t('common:field.amount'),
          t('finance:ledger.col.paid'),
          t('finance:ledger.col.balance'),
          t('common:field.status'),
        ],
        body: entries.map((entry) => [
          entry.invoice_number || '-',
          formatDateForDisplay(entry.created_at),
          formatDateForDisplay(entry.check_in_date),
          formatDateForDisplay(entry.check_out_date),
          entry.description,
          entry.expense_type,
          formatCurrency(toMoneyNumber(entry.amount)),
          formatCurrency(toMoneyNumber(entry.paid_amount)),
          formatCurrency(toMoneyNumber(entry.balance_due)),
          statusLabel(t, 'ledger', entry.status),
        ]),
        columns: [
          { width_mm: 24, align: 'left' },
          { width_mm: 21, align: 'left' },
          { width_mm: 21, align: 'left' },
          { width_mm: 21, align: 'left' },
          { align: 'left' },
          { width_mm: 20, align: 'left' },
          { width_mm: 24, align: 'right' },
          { width_mm: 24, align: 'right' },
          { width_mm: 24, align: 'right', bold: true },
          { width_mm: 20, align: 'left' },
        ],
      },
    ],
    totals: [
      { label: t('finance:ledger.payment.totalAmount'), value: formatCurrency(totalAmount) },
      { label: t('finance:ledger.print.totalPaid'), value: formatCurrency(totalPaid) },
      {
        label: t('finance:ledger.payment.balanceDue'),
        value: formatCurrency(totalBalance),
        bold: true,
        accent_color: isPositiveMoney(totalBalance) ? [198, 40, 40] : [22, 163, 74],
      },
    ],
    footer_template: `${t('finance:ledger.print.appFooter', { hotel: hotelSettings.hotel_name })} · {page} / {total}`,
  };
}

export async function downloadCompanyStatementPdf(params: {
  companyName: string;
  ledgers: CustomerLedger[];
  hotelSettings: HotelSettings;
  formatCurrency: FormatCurrency;
  onEmpty: () => void;
}): Promise<Blob | null> {
  const spec = buildCompanyStatementFolioSpec(params);
  if (!spec) {
    params.onEmpty();
    return null;
  }
  const bytes = await renderFolioPdf(spec, getActiveLocale());
  const slug = params.companyName.toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, '') || 'company';
  return downloadPdfBlob(bytes, `statement-${slug}.pdf`);
}

export function buildSingleReceiptFolioSpec(params: {
  entry: CustomerLedger;
  hotelSettings: HotelSettings;
  formatCurrency: FormatCurrency;
}): PdfFolioSpec {
  const { entry, hotelSettings, formatCurrency } = params;
  const receiptNo = entry.invoice_number || entry.folio_number || `#${entry.id}`;
  const detailsRows = [
    { label: t('finance:ledger.print.receiptNumber'), value: receiptNo },
    { label: t('finance:ledger.field.company'), value: entry.company_name },
    { label: t('common:field.description'), value: entry.description },
    { label: t('finance:ledger.field.expenseType'), value: entry.expense_type },
    { label: t('finance:ledger.print.dateCreated'), value: formatDateForDisplay(entry.created_at) },
    { label: t('finance:ledger.print.checkInDate'), value: formatDateForDisplay(entry.check_in_date) },
    { label: t('finance:ledger.print.checkOutDate'), value: formatDateForDisplay(entry.check_out_date) },
    { label: t('common:field.status'), value: statusLabel(t, 'ledger', entry.status) },
  ];
  if (entry.payment_date) {
    detailsRows.push({ label: t('finance:ledger.payment.date'), value: formatDateForDisplay(entry.payment_date) });
  }
  if (entry.payment_method) {
    detailsRows.push({ label: t('finance:ledger.payment.method'), value: entry.payment_method });
  }
  if (entry.payment_reference) {
    detailsRows.push({ label: t('finance:ledger.payment.reference'), value: entry.payment_reference });
  }

  return {
    orientation: 'portrait',
    hotel_name: hotelSettings.hotel_name,
    hotel_subtitle: buildCompanyContactSubtitle(hotelSettings),
    document_title: t('finance:ledger.print.receiptTitle'),
    document_badge: receiptNo,
    meta_columns: [{ heading: t('finance:ledger.print.receiptTitle'), rows: detailsRows }],
    sections: [
      {
        show_head: true,
        head: [t('common:field.description'), t('common:field.amount')],
        body: [
          [t('finance:ledger.payment.totalAmount'), formatCurrency(toMoneyNumber(entry.amount))],
          [t('finance:ledger.print.paidAmount'), formatCurrency(toMoneyNumber(entry.paid_amount))],
        ],
        columns: [{ align: 'left' }, { width_mm: 36, align: 'right', bold: true }],
      },
    ],
    totals: [
      {
        label: t('finance:ledger.payment.balanceDue'),
        value: formatCurrency(toMoneyNumber(entry.balance_due)),
        bold: true,
        accent_color: isPositiveMoney(entry.balance_due) ? [198, 40, 40] : [22, 163, 74],
      },
    ],
    notes: entry.notes ? [`${t('common:field.notes')}: ${entry.notes}`] : [],
    footer_template: `${t('finance:ledger.print.appFooter', { hotel: hotelSettings.hotel_name })} · {page} / {total}`,
  };
}

export async function downloadSingleReceiptPdf(params: {
  entry: CustomerLedger;
  hotelSettings: HotelSettings;
  formatCurrency: FormatCurrency;
}): Promise<Blob> {
  const spec = buildSingleReceiptFolioSpec(params);
  const bytes = await renderFolioPdf(spec, getActiveLocale());
  const num = String(params.entry.invoice_number || params.entry.folio_number || params.entry.id).replace(/[^a-zA-Z0-9._-]+/g, '-');
  return downloadPdfBlob(bytes, `receipt-${num}.pdf`);
}
