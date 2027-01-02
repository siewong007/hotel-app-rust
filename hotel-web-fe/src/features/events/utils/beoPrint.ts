import type { BanquetEventOrder } from '../../../api/events.service';
import { getActiveLocale, translateOr } from '../../../i18n';
import { formatCurrency } from '../../../utils/currency';
import { formatHotelDate, formatHotelDateTime } from '../../../utils/date';
import { getHotelSettings } from '../../../utils/hotelSettings';
import { toMoneyNumber } from '../../../utils/money';

const escapeHtml = (value: unknown): string =>
  String(value ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');

const tr = (key: string, fallback: string, vars?: Record<string, string | number>): string => {
  const raw = translateOr(getActiveLocale(), `events:${key}`, fallback);
  if (!vars) return raw;
  return Object.entries(vars).reduce(
    (acc, [name, val]) => acc.replaceAll(`{{${name}}}`, String(val)),
    raw,
  );
};

export function beoToPrintHtml(beo: BanquetEventOrder): string {
  const hotelName = String(
    getHotelSettings().hotel_name || translateOr(getActiveLocale(), 'nav:aria.brand', 'Hotel'),
  );
  const { event, venue, organizer, company, guest, allotment, notes, line_items_by_category, totals, tasks } = beo;

  const lineItemRows = line_items_by_category
    .map((group) => {
      const catLabel = tr(`lineItemCategories.${group.category}`, group.category);
      const itemsHtml = group.items
        .map(
          (item) => `
            <tr>
              <td>${escapeHtml(catLabel)}</td>
              <td>${escapeHtml(item.description)}${item.notes ? `<div class="muted">${escapeHtml(item.notes)}</div>` : ''}</td>
              <td class="num">${escapeHtml(item.quantity)}</td>
              <td class="num">${escapeHtml(formatCurrency(toMoneyNumber(item.unit_price)))}</td>
              <td class="num">${escapeHtml(formatCurrency(toMoneyNumber(item.tax_amount)))}</td>
              <td class="num">${escapeHtml(formatCurrency(toMoneyNumber(item.total_price)))}</td>
            </tr>`,
        )
        .join('');
      return itemsHtml;
    })
    .join('');

  const taskRows = tasks
    .map(
      (task) => `
        <tr>
          <td>${escapeHtml(task.title)}</td>
          <td>${escapeHtml(tr(`taskDepartments.${task.department}`, task.department))}</td>
          <td>${escapeHtml(task.due_at ? formatHotelDateTime(task.due_at) : '—')}</td>
          <td>${escapeHtml(task.assigned_to_name || '—')}</td>
          <td>${escapeHtml(tr(`taskStatuses.${task.status}`, task.status))}</td>
        </tr>`,
    )
    .join('');

  return `<!DOCTYPE html>
<html>
<head>
  <meta charset="utf-8" />
  <title>${escapeHtml(tr('beo.title', 'Banquet Event Order'))} — ${escapeHtml(event.event_code)}</title>
  <style>
    body { font-family: system-ui, -apple-system, sans-serif; color: #111827; margin: 24px; font-size: 12px; line-height: 1.45; }
    h1 { font-size: 20px; margin: 0 0 4px 0; }
    h2 { font-size: 13px; text-transform: uppercase; letter-spacing: 0.04em; border-bottom: 1px solid #d1d5db; padding-bottom: 4px; margin: 18px 0 8px 0; }
    .header { display: flex; justify-content: space-between; align-items: flex-start; border-bottom: 2px solid #111827; padding-bottom: 12px; margin-bottom: 14px; }
    .muted { color: #6b7280; font-size: 11px; }
    .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
    .box { border: 1px solid #e5e7eb; border-radius: 6px; padding: 10px; }
    table { width: 100%; border-collapse: collapse; margin-top: 6px; }
    th, td { border-bottom: 1px solid #e5e7eb; padding: 6px 8px; text-align: left; vertical-align: top; }
    th { background: #f9fafb; font-weight: 700; font-size: 11px; text-transform: uppercase; }
    .num { text-align: right; white-space: nowrap; }
    .totals { width: 320px; margin-left: auto; margin-top: 10px; }
    @media print { body { margin: 12mm; } }
  </style>
</head>
<body>
  <div class="header">
    <div>
      <div class="muted">${escapeHtml(hotelName)} · ${escapeHtml(tr('beo.preparedBy', 'Banquet & Events Office'))}</div>
      <h1>${escapeHtml(tr('beo.title', 'Banquet Event Order (BEO)'))}</h1>
      <div><strong>${escapeHtml(event.title)}</strong> (${escapeHtml(event.event_code)})</div>
    </div>
    <div style="text-align:right">
      <div><strong>${escapeHtml(tr(`statuses.${event.status}`, event.status))}</strong></div>
      <div class="muted">${escapeHtml(tr(`eventTypes.${event.event_type}`, event.event_type))}</div>
      <div class="muted">${escapeHtml(tr('beo.printedAt', 'Generated {{date}}', { date: formatHotelDateTime(new Date().toISOString()) }))}</div>
    </div>
  </div>

  <div class="grid">
    <div class="box">
      <strong>${escapeHtml(tr('beo.venueDetails', 'Venue & Room Setup'))}</strong>
      <div>${escapeHtml(venue.name)} (${escapeHtml(venue.code)})</div>
      <div>${escapeHtml(formatHotelDateTime(event.start_at))} → ${escapeHtml(formatHotelDateTime(event.end_at))}</div>
      <div class="muted">${escapeHtml(tr('beo.setupWindow', 'Setup {{setup}} min · Teardown {{teardown}} min', { setup: event.setup_minutes, teardown: event.teardown_minutes }))}</div>
      <div>${escapeHtml(tr(`setupStyles.${event.setup_style}`, event.setup_style))} · ${escapeHtml(tr('beo.expectedCount', 'Expected: {{count}}', { count: event.expected_attendees }))}${event.guaranteed_attendees ? ` · ${escapeHtml(tr('beo.guaranteedCount', 'Guaranteed: {{count}}', { count: event.guaranteed_attendees }))}` : ''}</div>
    </div>
    <div class="box">
      <strong>${escapeHtml(tr('beo.organizerDetails', 'Organizer & Contact'))}</strong>
      <div>${escapeHtml(organizer.name || '—')}</div>
      <div class="muted">${escapeHtml([organizer.email, organizer.phone].filter(Boolean).join(' · ') || '—')}</div>
      ${company ? `<div>${escapeHtml(company.company_name)}</div>` : ''}
      ${guest ? `<div>${escapeHtml(guest.nick_name || [guest.first_name, guest.last_name].filter(Boolean).join(' '))}</div>` : ''}
      ${allotment ? `<div class="muted">${escapeHtml(`${allotment.allotment_code} · ${allotment.name} (${formatHotelDate(allotment.start_date)}–${formatHotelDate(allotment.end_date)})`)}</div>` : ''}
    </div>
  </div>

  <h2>${escapeHtml(tr('beo.lineItemsSummary', 'Charges & Package Breakdown'))}</h2>
  <table>
    <thead>
      <tr>
        <th>${escapeHtml(tr('lineItems.cols.category', 'Category'))}</th>
        <th>${escapeHtml(tr('lineItems.cols.description', 'Description'))}</th>
        <th class="num">${escapeHtml(tr('lineItems.cols.qty', 'Qty'))}</th>
        <th class="num">${escapeHtml(tr('lineItems.cols.unitPrice', 'Unit Price'))}</th>
        <th class="num">${escapeHtml(tr('lineItems.cols.tax', 'Tax'))}</th>
        <th class="num">${escapeHtml(tr('lineItems.cols.total', 'Total'))}</th>
      </tr>
    </thead>
    <tbody>${lineItemRows || `<tr><td colspan="6" class="muted">${escapeHtml(tr('lineItems.empty', 'No package line items yet'))}</td></tr>`}</tbody>
  </table>

  <table class="totals">
    <tbody>
      <tr><td>${escapeHtml(tr('detail.venueFee', 'Venue Fee'))}</td><td class="num">${escapeHtml(formatCurrency(toMoneyNumber(totals.venue_fee)))}</td></tr>
      <tr><td>${escapeHtml(tr('detail.packagesTotal', 'Packages'))}</td><td class="num">${escapeHtml(formatCurrency(toMoneyNumber(totals.packages_total)))}</td></tr>
      <tr><td>${escapeHtml(tr('detail.taxAmount', 'Tax'))}</td><td class="num">${escapeHtml(formatCurrency(toMoneyNumber(totals.tax_amount)))}</td></tr>
      <tr><th>${escapeHtml(tr('detail.totalAmount', 'Total'))}</th><th class="num">${escapeHtml(formatCurrency(toMoneyNumber(totals.total_amount)))}</th></tr>
      <tr><td>${escapeHtml(tr('detail.paidAmount', 'Paid'))}</td><td class="num">${escapeHtml(formatCurrency(toMoneyNumber(totals.paid_amount)))}</td></tr>
      <tr><th>${escapeHtml(tr('detail.balanceDue', 'Balance Due'))}</th><th class="num">${escapeHtml(formatCurrency(toMoneyNumber(totals.balance_due)))}</th></tr>
    </tbody>
  </table>

  <h2>${escapeHtml(tr('beo.runSheet', 'Department Run-Sheet'))}</h2>
  <table>
    <thead>
      <tr>
        <th>${escapeHtml(tr('tasks.cols.title', 'Task'))}</th>
        <th>${escapeHtml(tr('tasks.cols.department', 'Department'))}</th>
        <th>${escapeHtml(tr('tasks.cols.dueAt', 'Due'))}</th>
        <th>${escapeHtml(tr('tasks.cols.assignee', 'Assignee'))}</th>
        <th>${escapeHtml(tr('tasks.cols.status', 'Status'))}</th>
      </tr>
    </thead>
    <tbody>${taskRows || `<tr><td colspan="5" class="muted">${escapeHtml(tr('tasks.empty', 'No run-sheet tasks yet'))}</td></tr>`}</tbody>
  </table>

  <h2>${escapeHtml(tr('beo.operationalNotes', 'Operational Notes'))}</h2>
  <div class="box">
    ${notes.av_notes ? `<div><strong>${escapeHtml(tr('events.fields.avNotes', 'AV Notes'))}:</strong> ${escapeHtml(notes.av_notes)}</div>` : ''}
    ${notes.dietary_notes ? `<div><strong>${escapeHtml(tr('events.fields.dietaryNotes', 'Dietary Notes'))}:</strong> ${escapeHtml(notes.dietary_notes)}</div>` : ''}
    ${notes.internal_notes ? `<div><strong>${escapeHtml(tr('events.fields.internalNotes', 'Internal Notes'))}:</strong> ${escapeHtml(notes.internal_notes)}</div>` : ''}
    ${!notes.av_notes && !notes.dietary_notes && !notes.internal_notes ? `<div class="muted">${escapeHtml(tr('beo.noNotes', 'No special operational notes.'))}</div>` : ''}
  </div>
</body>
</html>`;
}

export function printBeoDocument(beo: BanquetEventOrder): void {
  const html = beoToPrintHtml(beo);
  if (typeof document === 'undefined') return;

  const iframe = document.createElement('iframe');
  iframe.style.position = 'fixed';
  iframe.style.right = '0';
  iframe.style.bottom = '0';
  iframe.style.width = '0';
  iframe.style.height = '0';
  iframe.style.border = '0';
  iframe.setAttribute('aria-hidden', 'true');
  document.body.appendChild(iframe);

  const doc = iframe.contentWindow?.document;
  if (!doc || !iframe.contentWindow) {
    iframe.remove();
    window.print();
    return;
  }

  doc.open();
  doc.write(html);
  doc.close();
  iframe.contentWindow.focus();
  iframe.contentWindow.print();
  setTimeout(() => iframe.remove(), 1000);
}
