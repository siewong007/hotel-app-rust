export interface MetricsSnapshot {
  requests_total: number;
  responses_4xx: number;
  responses_5xx: number;
  requests_slow: number;
  rate_limit_rejections: number;
  auth_denied: number;
  permission_denied: number;
  audit_write_failures: number;
}

export interface JobHealth {
  job_name: string;
  last_status: string;
  last_run_at: string;
  last_duration_ms: number | null;
  last_error: string | null;
  last_detail: Record<string, unknown> | null;
  runs_24h: number;
  failures_24h: number;
}

export interface JobRunRow {
  id: number;
  job_name: string;
  status: string;
  detail: Record<string, unknown> | null;
  error: string | null;
  duration_ms: number | null;
  created_at: string;
}

export interface EmailQueueHealth {
  queued: number;
  sending: number;
  failed: number;
  sent_24h: number;
}

export interface SystemHealthResponse {
  version?: string;
  commit?: string | null;
  built_at?: string | null;
  database: string;
  uptime_seconds: number;
  metrics: MetricsSnapshot;
  email_queue: EmailQueueHealth;
  jobs: JobHealth[];
  job_runs_enabled: boolean;
  alert_webhook_configured?: boolean;
}

export interface RetentionPreviewResponse {
  ekyc_retention_days: number;
  inactive_guest_retention_days: number;
  audit_log_retention_months: number;
  ekyc_eligible_count: number;
  inactive_guests_eligible_count: number;
  audit_partitions_eligible_count: number;
}

export type StaffNotificationPriority = 'urgent' | 'high' | 'normal';

export type StaffNotificationCategory =
  | 'payments'
  | 'support'
  | 'bookings'
  | 'ekyc'
  | 'maintenance'
  | 'housekeeping'
  | 'system';

export interface StaffNotificationItem {
  id: number;
  audience_permission?: string;
  kind: string;
  subject: string | null;
  title: string;
  body: string | null;
  created_at: string;
  read_at: string | null;
  priority?: StaffNotificationPriority;
  category?: StaffNotificationCategory;
  action_url?: string | null;
  action_label_key?: string | null;
  requires_action?: boolean;
  action_pending?: boolean;
}

export interface StaffNotificationsResponse {
  unread: number;
  urgent_unread?: number;
  action_pending_count?: number;
  items: StaffNotificationItem[];
}

export type IntegritySeverity = 'ok' | 'warning' | 'critical';
export type IntegrityOverallStatus = 'healthy' | 'warning' | 'critical';

export interface IntegrityCheckItem {
  id: string;
  category: string;
  title: string;
  severity: IntegritySeverity;
  drift_count: number;
  auto_healable: boolean;
  sample_ids: number[];
  summary: string;
  details: Record<string, unknown>;
}

export interface IntegrityReport {
  checked_at: string;
  overall_status: IntegrityOverallStatus;
  total_checks: number;
  failing_checks: number;
  total_drift_items: number;
  checks: IntegrityCheckItem[];
}

export interface ReconcileRequest {
  check_ids?: string[];
  dry_run?: boolean;
}

export interface ReconcileActionResult {
  check_id: string;
  healed_count: number;
  skipped_count: number;
  notes: string;
}

export interface ReconcileResponse {
  reconciled_at: string;
  dry_run: boolean;
  results: ReconcileActionResult[];
  post_report: IntegrityReport;
}
