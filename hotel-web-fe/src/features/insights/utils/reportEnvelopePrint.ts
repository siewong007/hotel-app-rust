import type { KpiFormat, ReportEnvelope } from '../types';
import { getHotelSettings } from '../../../utils/hotelSettings';
import { formatCurrency } from '../../../utils/currency';
import { formatHotelDate } from '../../../utils/date';
import { formatNumber, getActiveLocale, t, translateOr } from '../../../i18n';
import {
  createReportPrintStyles,
  createReportTypography,
} from './reportTypography';
import {
  downloadPdfBlob,
  printPdfBytesViaIframe,
  renderTableReportPdf,
  type PdfColumnSpec,
  type PdfSectionSpec,
  type PdfTableReportSpec,
} from '../../../wasm/pdfClient';
import { downloadCsvBlob, exportSafeCsvBytes } from '../../../wasm/csvClient';

const fieldLabel = (key: string, fallback: string): string =>
  translateOr(getActiveLocale(), `insights:fields.${key}`, fallback);

const escapeHtml = (value: unknown): string =>
  String(value ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');

const formatValue = (value: unknown, format: KpiFormat): string => {
  if (value == null) return '—';
  const num = typeof value === 'number' ? value : Number(value);
  switch (format) {
    case 'currency':
      return Number.isFinite(num) ? formatCurrency(num) : String(value);
    case 'percent':
      return Number.isFinite(num)
        ? `${formatNumber(num, { maximumFractionDigits: 1, minimumFractionDigits: 1 })}%`
        : String(value);
    case 'number':
      return Number.isFinite(num) ? formatNumber(num) : String(value);
    default:
      return String(value);
  }
};

/** Render a report envelope as a self-contained printable HTML document. */
export const envelopeToPrintHtml = (envelope: ReportEnvelope): string => {
  const typography = createReportTypography(getHotelSettings());
  const printStyles = createReportPrintStyles(typography);
  const { meta } = envelope;

  const kpiBlock =
    envelope.kpis.length === 0
      ? ''
      : `<table class="kpi-grid"><tbody><tr>${envelope.kpis
          .map(
            (kpi) =>
              `<td><div class="MuiTypography-caption kpi-label">${escapeHtml(fieldLabel(kpi.key, kpi.label))}</div>` +
              `<div class="kpi-value">${escapeHtml(formatValue(kpi.value, kpi.format))}</div></td>`
          )
          .join('')}</tr></tbody></table>`;

  const sections = envelope.sections
    .map((section) => {
      const head =
        section.columns.length === 0
          ? ''
          : `<thead><tr>${section.columns
              .map((col) => `<th>${escapeHtml(fieldLabel(col.key, col.label))}</th>`)
              .join('')}</tr></thead>`;
      const body = section.rows
        .map(
          (row) =>
            `<tr>${section.columns
              .map((col) => `<td>${escapeHtml(formatValue(row[col.key], col.format))}</td>`)
              .join('')}</tr>`
        )
        .join('');
      const empty =
        section.rows.length === 0
          ? `<tr><td colspan="${Math.max(section.columns.length, 1)}" class="empty">${escapeHtml(t('insights:report.emptySection'))}</td></tr>`
          : '';
      return `<h6>${escapeHtml(fieldLabel(section.key, section.title))}</h6><table>${head}<tbody>${body}${empty}</tbody></table>`;
    })
    .join('');

  const range =
    meta.range_start && meta.range_end
      ? `<div class="MuiTypography-caption">${escapeHtml(formatHotelDate(meta.range_start))} → ${escapeHtml(formatHotelDate(meta.range_end))}</div>`
      : '';
  const title = translateOr(
    getActiveLocale(),
    `insights:reports.${meta.report_id}.title`,
    meta.title,
  );

  return `<!DOCTYPE html>
<html>
  <head>
    <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:;" />
    <title>${escapeHtml(t('insights:report.printTitle', { title }))}</title>
    <style>
      ${printStyles}
      .kpi-grid td { border: none; padding: 4px 16px 4px 0; }
      .kpi-label { color: #555; }
      .kpi-value { font-size: ${typography.px.sectionHeading}; font-weight: 600; }
      .empty { text-align: center; color: #777; padding: 16px; }
    </style>
  </head>
  <body>
    <div class="header">
      <h5>${escapeHtml(title)}</h5>
      ${range}
    </div>
    ${kpiBlock}
    ${sections}
  </body>
</html>`;
};

/** Open the printable document in a new window and trigger the print dialog. */
export const printReportEnvelope = (envelope: ReportEnvelope): void => {
  const printWindow = window.open('', '', 'width=800,height=600');
  if (!printWindow) {
    window.print();
    return;
  }
  printWindow.document.write(envelopeToPrintHtml(envelope));
  printWindow.document.close();
  printWindow.focus();
  printWindow.print();
};

const safeReportFileSlug = (raw: string): string =>
  raw.toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, '') || 'report';

/**
 * Converts any Insights `ReportEnvelope` into a declarative `PdfTableReportSpec`
 * rendered off the main thread by `hotel_erp_wasm`'s krilla PDF engine.
 */
export const buildReportEnvelopePdfSpec = (envelope: ReportEnvelope): PdfTableReportSpec => {
  const { meta } = envelope;
  const hotel = getHotelSettings();
  const locale = getActiveLocale();
  const title = translateOr(
    locale,
    `insights:reports.${meta.report_id}.title`,
    meta.title,
  );
  const subtitleLines = [];
  if (hotel.hotel_name) {
    subtitleLines.push({ text: hotel.hotel_name, size: 10, bold: true });
  }
  if (meta.range_start && meta.range_end) {
    subtitleLines.push({
      text: `${formatHotelDate(meta.range_start)} - ${formatHotelDate(meta.range_end)}`,
      size: 9,
    });
  }

  const sections: PdfSectionSpec[] = [];
  if (envelope.kpis.length > 0) {
    sections.push({
      show_head: true,
      head: [
        t('common:field.description'),
        t('common:field.amount'),
      ],
      body: envelope.kpis.map((kpi) => [
        fieldLabel(kpi.key, kpi.label),
        formatValue(kpi.value, kpi.format),
      ]),
      columns: [
        { align: 'left' },
        { align: 'right', bold: true },
      ],
    });
  }

  for (const section of envelope.sections) {
    const columns: PdfColumnSpec[] = section.columns.map((col) => ({
      align:
        col.format === 'currency' || col.format === 'percent' || col.format === 'number'
          ? 'right'
          : 'left',
    }));
    const body =
      section.rows.length > 0
        ? section.rows.map((row) =>
            section.columns.map((col) => formatValue(row[col.key], col.format)),
          )
        : [[t('insights:report.emptySection')]];

    sections.push({
      heading: fieldLabel(section.key, section.title),
      show_head: section.columns.length > 0,
      head: section.columns.map((col) => fieldLabel(col.key, col.label)),
      body,
      columns: section.rows.length > 0 ? columns : [{ align: 'center' }],
    });
  }

  const maxCols = envelope.sections.reduce(
    (max, sec) => Math.max(max, sec.columns.length),
    2,
  );
  return {
    orientation: maxCols >= 6 ? 'landscape' : 'portrait',
    title,
    subtitle_lines: subtitleLines,
    sections,
    footer_template: hotel.hotel_name ? `${hotel.hotel_name} · {page} / {total}` : '{page} / {total}',
  };
};

/** Generate and download a real vector PDF for an Insights report via WASM Web Worker. */
export const downloadReportEnvelopePdf = async (
  envelope: ReportEnvelope,
): Promise<Blob> => {
  const spec = buildReportEnvelopePdfSpec(envelope);
  const bytes = await renderTableReportPdf(spec);
  return downloadPdfBlob(bytes, `${safeReportFileSlug(envelope.meta.report_id)}.pdf`);
};

/** Render an Insights report via WASM PDF Worker and print it via hidden iframe, falling back to printReportEnvelope. */
export const printReportEnvelopePdf = async (
  envelope: ReportEnvelope,
): Promise<void> => {
  try {
    const spec = buildReportEnvelopePdfSpec(envelope);
    const bytes = await renderTableReportPdf(spec);
    if (await printPdfBytesViaIframe(bytes)) {
      return;
    }
  } catch {
    // Fall back to HTML window print when PDF iframe printing is unavailable.
  }
  printReportEnvelope(envelope);
};

/** Generate and download a formula-safe RFC-4180 CSV for an Insights report via WASM Worker. */
export const downloadReportEnvelopeCsv = async (
  envelope: ReportEnvelope,
): Promise<Blob> => {
  const rows: string[][] = [];
  if (envelope.kpis.length > 0) {
    rows.push([t('common:field.description'), t('common:field.amount')]);
    for (const kpi of envelope.kpis) {
      rows.push([fieldLabel(kpi.key, kpi.label), formatValue(kpi.value, kpi.format)]);
    }
    rows.push([]);
  }
  for (const section of envelope.sections) {
    rows.push([fieldLabel(section.key, section.title)]);
    if (section.columns.length > 0) {
      rows.push(section.columns.map((col) => fieldLabel(col.key, col.label)));
      for (const row of section.rows) {
        rows.push(section.columns.map((col) => formatValue(row[col.key], col.format)));
      }
    }
    rows.push([]);
  }
  const bytes = await exportSafeCsvBytes(rows, { includeBom: true });
  return downloadCsvBlob(bytes, `${safeReportFileSlug(envelope.meta.report_id)}.csv`);
};
