import { t } from '../../../../i18n';
import { downloadCsvBlob, exportSafeCsvBytes } from '../../../../wasm/csvClient';
import {
  downloadPdfBlob,
  printPdfBytesViaIframe,
  renderTableReportPdf,
  type PdfTableReportSpec,
} from '../../../../wasm/pdfClient';
import type { RangeDays, ReportsModel } from './reportsModel';

const fmtMoney = (currency: string, val: number): string => `${currency} ${val.toFixed(2)}`;
const fmtPct = (val: number): string => `${val.toFixed(1)}%`;

export const buildReportsAnalyticsPdfSpec = (
  model: ReportsModel,
  hotelName: string,
  currency: string,
  rangeDays: RangeDays,
): PdfTableReportSpec => ({
  orientation: 'portrait',
  title: `${hotelName} - ${t('dashboard:reports.title')}`,
  subtitle_lines: [
    {
      text: `${t('dashboard:reports.rangeDays', { count: rangeDays })} · ${model.todayLabel}`,
      size: 9.5,
    },
  ],
  sections: [
    {
      heading: t('insights:fields.summary'),
      show_head: true,
      head: [t('common:field.name'), t('common:field.amount')],
      body: [
        [t('dashboard:reports.kpi.occupancyRate'), fmtPct(model.kpis.occupancy.value)],
        [t('dashboard:reports.titles.adr'), fmtMoney(currency, model.kpis.adr.value)],
        [t('dashboard:reports.titles.revpar'), fmtMoney(currency, model.kpis.revpar.value)],
        [t('dashboard:reports.kpi.roomRevenue'), fmtMoney(currency, model.kpis.roomRev.value)],
        [t('dashboard:reports.kpi.totalRevenue'), fmtMoney(currency, model.kpis.totalRev.value)],
        [t('dashboard:reports.kpi.outstanding'), fmtMoney(currency, model.kpis.outstanding.value)],
      ],
      columns: [{ align: 'left' }, { width_mm: 42, align: 'right', bold: true }],
    },
    ...(model.daily.length > 0
      ? [
          {
            heading: t('dashboard:reports.charts.dailyOccupancy'),
            show_head: true,
            head: [
              t('common:field.date'),
              t('dashboard:reports.kpi.occupancyRate'),
              t('dashboard:reports.titles.adr'),
              t('common:field.total'),
            ],
            body: model.daily.map((d) => [
              d.date,
              fmtPct(d.occ),
              fmtMoney(currency, d.adr),
              fmtMoney(currency, d.total),
            ]),
            columns: [
              { align: 'left' as const },
              { width_mm: 24, align: 'right' as const },
              { width_mm: 34, align: 'right' as const },
              { width_mm: 38, align: 'right' as const, bold: true },
            ],
          },
        ]
      : []),
    ...(model.roomTypes.length > 0
      ? [
          {
            heading: t('dashboard:reports.filters.roomType'),
            show_head: true,
            head: [
              t('insights:fields.room_type'),
              t('insights:fields.total_rooms'),
              t('dashboard:reports.kpi.occupancyRate'),
              t('common:field.total'),
            ],
            body: model.roomTypes.map((rt) => [
              rt.type,
              String(rt.rooms),
              fmtPct(rt.occ),
              fmtMoney(currency, rt.rev),
            ]),
            columns: [
              { align: 'left' as const },
              { width_mm: 22, align: 'right' as const },
              { width_mm: 24, align: 'right' as const },
              { width_mm: 38, align: 'right' as const, bold: true },
            ],
          },
        ]
      : []),
    ...(model.sources.length > 0
      ? [
          {
            heading: t('dashboard:reports.filters.source'),
            show_head: true,
            head: [
              t('dashboard:reports.filters.source'),
              t('insights:fields.total_bookings'),
              t('common:field.total'),
            ],
            body: model.sources.map((s) => [
              s.label,
              String(s.bookings),
              fmtMoney(currency, s.value),
            ]),
            columns: [
              { align: 'left' as const },
              { width_mm: 26, align: 'right' as const },
              { width_mm: 40, align: 'right' as const, bold: true },
            ],
          },
        ]
      : []),
  ],
  footer_template: `${hotelName} · {page} / {total}`,
});

export const downloadReportsAnalyticsPdf = async (
  model: ReportsModel,
  hotelName: string,
  currency: string,
  rangeDays: RangeDays,
): Promise<void> => {
  const spec = buildReportsAnalyticsPdfSpec(model, hotelName, currency, rangeDays);
  const bytes = await renderTableReportPdf(spec);
  downloadPdfBlob(bytes, `reports-analytics-${rangeDays}d.pdf`);
};

export const printReportsAnalyticsPdf = async (
  model: ReportsModel,
  hotelName: string,
  currency: string,
  rangeDays: RangeDays,
): Promise<void> => {
  try {
    const spec = buildReportsAnalyticsPdfSpec(model, hotelName, currency, rangeDays);
    const bytes = await renderTableReportPdf(spec);
    if (await printPdfBytesViaIframe(bytes)) {
      return;
    }
  } catch {
    // Fall back to window.print() if WASM PDF rendering fails.
  }
  window.print();
};

export const downloadReportsAnalyticsCsv = async (
  model: ReportsModel,
  currency: string,
  rangeDays: RangeDays,
): Promise<void> => {
  const rows: string[][] = [
    ['Section', 'Date / Name', 'Metric', `Value (${currency})`],
    ['KPI', 'Occupancy %', 'Value', model.kpis.occupancy.value.toFixed(1)],
    ['KPI', 'ADR', 'Value', model.kpis.adr.value.toFixed(2)],
    ['KPI', 'RevPAR', 'Value', model.kpis.revpar.value.toFixed(2)],
    ['KPI', 'Room Revenue', 'Value', model.kpis.roomRev.value.toFixed(2)],
    ['KPI', 'Total Revenue', 'Value', model.kpis.totalRev.value.toFixed(2)],
    ['KPI', 'Outstanding Balance', 'Value', model.kpis.outstanding.value.toFixed(2)],
  ];
  for (const d of model.daily) {
    rows.push(['Daily', d.date, `Occ ${d.occ.toFixed(1)}% / ADR ${d.adr.toFixed(2)}`, d.total.toFixed(2)]);
  }
  for (const rt of model.roomTypes) {
    rows.push(['Room Type', rt.type, `Rooms ${rt.rooms} / Occ ${rt.occ.toFixed(1)}%`, rt.rev.toFixed(2)]);
  }
  for (const src of model.sources) {
    rows.push(['Channel', src.label, `Bookings ${src.bookings}`, src.value.toFixed(2)]);
  }
  const bytes = await exportSafeCsvBytes(rows, { includeBom: true });
  downloadCsvBlob(bytes, `reports-analytics-${rangeDays}d.csv`);
};
