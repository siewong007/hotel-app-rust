// Audit log type definitions
import { AUDIT_ACTION_LABELS, AUDIT_RESOURCE_LABELS } from '../constants/audit.constants';
import { formatStatusLabel } from '../utils/formatters';

export interface AuditLogEntry {
  id: number;
  user_id: number | null;
  username: string | null;
  action: string;
  resource_type: string;
  /** Activity stream derived from resource_type: rooms|guests|bookings|system|reports|other */
  category: string;
  resource_id: number | null;
  /** Confirmation / room / folio number when the event payload carried one. */
  display_ref?: string | null;
  /** True when the backend detected field-level change markers in the payload. */
  has_changes?: boolean;
  /** Derived display/export classification: field_change or action_only. */
  change_kind?: string;
  details: Record<string, unknown> | null;
  ip_address: string | null;
  user_agent: string | null;
  created_at: string;
}

export interface AuditLogResponse {
  data: AuditLogEntry[];
  total: number;
  page: number;
  page_size: number;
  total_pages: number;
}

export interface AuditCategoryCounts {
  rooms: number;
  guests: number;
  bookings: number;
  system: number;
  reports: number;
  other: number;
  total: number;
}

export type AuditCategoryId = 'all' | 'rooms' | 'guests' | 'bookings' | 'system' | 'reports' | 'other';

export interface AuditLogQuery {
  user_id?: number;
  action?: string;
  resource_type?: string;
  resource_id?: number;
  category?: string;
  start_date?: string;
  end_date?: string;
  search?: string;
  page?: number;
  page_size?: number;
  sort_by?: string;
  sort_order?: 'asc' | 'desc';
  sort?: string;
}

export interface AuditUser {
  id: number;
  username: string;
}

export interface DbStatementEntry {
  query: string;
  calls: number;
  total_exec_time_ms: number;
  mean_exec_time_ms: number;
  rows: number;
}

export interface DbStatementsResponse {
  available: boolean;
  reason?: string;
  statements: DbStatementEntry[];
}

// Helper function to get action label
export function getActionLabel(action: string): { labelKey: string | null; label: string; color: string } {
  return AUDIT_ACTION_LABELS[action]
    ? { ...AUDIT_ACTION_LABELS[action], label: formatStatusLabel(action) }
    : { labelKey: null, label: formatStatusLabel(action.replace(/\./g, '_')), color: 'var(--hotel-neutral)' };
}

// Helper function to get resource label
export function getResourceLabel(resourceType: string): { labelKey: string | null; label: string; color: string } {
  return AUDIT_RESOURCE_LABELS[resourceType]
    ? { ...AUDIT_RESOURCE_LABELS[resourceType], label: formatStatusLabel(resourceType) }
    : { labelKey: null, label: formatStatusLabel(resourceType), color: 'var(--hotel-neutral)' };
}
