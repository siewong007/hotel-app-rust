import { api } from './client';
import { withRetry } from '../utils/retry';
import { formatHotelDateTime, formatLocalDate, getHotelTimeZone } from '../utils/date';
import { formatStatusLabel } from '../utils/formatters';
import { downloadPdfBlob, renderTableReportPdf } from '../wasm/pdfClient';
import { getActiveLocale, translateFor } from '../i18n';
import {
  AuditLogResponse,
  AuditLogQuery,
  AuditUser,
  AuditCategoryCounts,
  DbStatementsResponse,
} from '../types/audit.types';

export class AuditService {
  /**
   * Get paginated audit logs with optional filters
   */
  static async getAuditLogs(params?: AuditLogQuery): Promise<AuditLogResponse> {
    const searchParams = new URLSearchParams();

    if (params) {
      if (params.user_id) searchParams.set('user_id', params.user_id.toString());
      if (params.action) searchParams.set('action', params.action);
      if (params.resource_type) searchParams.set('resource_type', params.resource_type);
      if (params.resource_id) searchParams.set('resource_id', params.resource_id.toString());
      if (params.category && params.category !== 'all') searchParams.set('category', params.category);
      if (params.start_date) searchParams.set('start_date', params.start_date);
      if (params.end_date) searchParams.set('end_date', params.end_date);
      if (params.search) searchParams.set('search', params.search);
      if (params.page) searchParams.set('page', params.page.toString());
      if (params.page_size) searchParams.set('page_size', params.page_size.toString());
      if (params.sort_by) searchParams.set('sort_by', params.sort_by);
      if (params.sort_order) searchParams.set('sort_order', params.sort_order);
      if (params.sort) searchParams.set('sort', params.sort);
    }

    const queryString = searchParams.toString();
    const url = queryString ? `audit-logs?${queryString}` : 'audit-logs';

    return await withRetry(
      () => api.get(url).json<AuditLogResponse>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  /**
   * Get event counts per activity stream (honours date-range + search filters)
   */
  static async getCategoryCounts(params?: AuditLogQuery): Promise<AuditCategoryCounts> {
    const searchParams = new URLSearchParams();
    if (params) {
      if (params.start_date) searchParams.set('start_date', params.start_date);
      if (params.end_date) searchParams.set('end_date', params.end_date);
      if (params.search) searchParams.set('search', params.search);
    }
    const queryString = searchParams.toString();
    const url = queryString
      ? `audit-logs/category-counts?${queryString}`
      : 'audit-logs/category-counts';

    return await withRetry(
      () => api.get(url).json<AuditCategoryCounts>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  /**
   * Get distinct action types for filter dropdown
   */
  static async getAuditActions(): Promise<string[]> {
    return await withRetry(
      () => api.get('audit-logs/actions').json<string[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  /**
   * Get distinct resource types for filter dropdown
   */
  static async getAuditResourceTypes(): Promise<string[]> {
    return await withRetry(
      () => api.get('audit-logs/resource-types').json<string[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  /**
   * Get users who have audit log entries
   */
  static async getAuditUsers(): Promise<AuditUser[]> {
    return await withRetry(
      () => api.get('audit-logs/users').json<AuditUser[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  /**
   * Admin-only pg_stat_statements snapshot (requires audit:read + settings:manage).
   */
  static async getDbStatements(limit = 20): Promise<DbStatementsResponse> {
    return await api
      .get('audit-logs/db-statements', { searchParams: { limit } })
      .json<DbStatementsResponse>();
  }

  /**
   * Export audit logs as CSV
   */
  static async exportCSV(params?: AuditLogQuery): Promise<Blob> {
    const searchParams = new URLSearchParams();

    if (params) {
      if (params.user_id) searchParams.set('user_id', params.user_id.toString());
      if (params.action) searchParams.set('action', params.action);
      if (params.resource_type) searchParams.set('resource_type', params.resource_type);
      if (params.resource_id) searchParams.set('resource_id', params.resource_id.toString());
      if (params.category && params.category !== 'all') searchParams.set('category', params.category);
      if (params.start_date) searchParams.set('start_date', params.start_date);
      if (params.end_date) searchParams.set('end_date', params.end_date);
      if (params.search) searchParams.set('search', params.search);
    }

    const queryString = searchParams.toString();
    const url = queryString ? `audit-logs/export/csv?${queryString}` : 'audit-logs/export/csv';

    return await api.get(url).blob();
  }

  /**
   * Download CSV file
   */
  static async downloadCSV(params?: AuditLogQuery): Promise<void> {
    const blob = await this.exportCSV(params);
    const url = window.URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `audit_logs_${formatLocalDate()}.csv`;
    document.body.appendChild(a);
    a.click();
    window.URL.revokeObjectURL(url);
    document.body.removeChild(a);
  }

  /**
   * Rows for PDF/print — same cap and permission as CSV (`audit:export`).
   */
  static async exportRows(params?: AuditLogQuery): Promise<{
    exported_by: string;
    exported_at: string;
    truncated: boolean;
    row_count: number;
    data: AuditLogResponse['data'];
  }> {
    const searchParams = new URLSearchParams();
    if (params) {
      if (params.user_id) searchParams.set('user_id', params.user_id.toString());
      if (params.action) searchParams.set('action', params.action);
      if (params.resource_type) searchParams.set('resource_type', params.resource_type);
      if (params.resource_id) searchParams.set('resource_id', params.resource_id.toString());
      if (params.category && params.category !== 'all') searchParams.set('category', params.category);
      if (params.start_date) searchParams.set('start_date', params.start_date);
      if (params.end_date) searchParams.set('end_date', params.end_date);
      if (params.search) searchParams.set('search', params.search);
    }
    const queryString = searchParams.toString();
    const url = queryString ? `audit-logs/export/json?${queryString}` : 'audit-logs/export/json';
    return await api.get(url).json();
  }

  /**
   * Generate PDF from current filter (off-thread via krilla WASM worker)
   */
  static async downloadPDF(params?: AuditLogQuery): Promise<void> {
    const exported = await this.exportRows(params);
    const locale = getActiveLocale();
    const exportT = (key: string, vars?: Record<string, string | number>) =>
      translateFor(locale, `admin:audit.pdf.${key}`, vars);

    const subtitleLines = [
      {
        text: exportT('generatedAt', { time: formatHotelDateTime(exported.exported_at, '-', locale) }),
        size: 10,
      },
      {
        text: exportT('exportedBy', { user: exported.exported_by }),
        size: 10,
      },
      {
        // Row times are hotel-local like the screen — the label makes that
        // explicit so the export cannot be read as UTC.
        text: exportT('timezone', { zone: getHotelTimeZone() }),
        size: 10,
      },
    ];
    if (exported.truncated) {
      subtitleLines.push({
        text: exportT('truncated', { count: exported.row_count }),
        size: 10,
      });
    }

    const tableData = exported.data.map((log) => [
      formatHotelDateTime(log.created_at, '-', locale),
      log.username || exportT('systemUser'),
      formatStatusLabel(log.action, ''),
      log.category || '-',
      formatStatusLabel(log.resource_type, ''),
      log.resource_id?.toString() || '-',
      log.has_changes === false || log.change_kind === 'action_only'
        ? exportT('actionOnly')
        : exportT('fieldChanges'),
      log.ip_address || '-',
    ]);

    const pdfBytes = await renderTableReportPdf(
      {
        orientation: 'portrait',
        margin_mm: 14,
        title: exportT('reportTitle'),
        title_size: 16,
        subtitle_lines: subtitleLines,
        sections: [
          {
            show_head: true,
            head: [
              exportT('col.timestamp'),
              exportT('col.user'),
              exportT('col.action'),
              exportT('col.stream'),
              exportT('col.resource'),
              exportT('col.id'),
              exportT('col.changeType'),
              exportT('col.ip'),
            ],
            head_fill: [16, 164, 124],
            head_text_color: [255, 255, 255],
            body: tableData,
            font_size: 8,
            cell_padding_mm: 1.8,
            columns: [
              { width_mm: 28 },
              { width_mm: 22 },
              { width_mm: 24 },
              { width_mm: 20 },
              { width_mm: 22 },
              { width_mm: 14, align: 'right' },
              { width_mm: 24 },
              {},
            ],
          },
        ],
      },
      locale,
    );

    downloadPdfBlob(pdfBytes, `audit_logs_${formatLocalDate()}.pdf`);
  }
}
