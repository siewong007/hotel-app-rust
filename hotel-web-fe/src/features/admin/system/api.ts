import { api } from '../../../api/client';
import type {
  IntegrityReport,
  JobRunRow,
  ReconcileRequest,
  ReconcileResponse,
  RetentionPreviewResponse,
  StaffNotificationsResponse,
  SystemHealthResponse,
} from './types';

export function getSystemHealth(): Promise<SystemHealthResponse> {
  return api.get('system/health').json<SystemHealthResponse>();
}

export function getIntegrityCheck(): Promise<IntegrityReport> {
  return api.get('system/integrity-check').json<IntegrityReport>();
}

export function reconcileIntegrity(payload: ReconcileRequest): Promise<ReconcileResponse> {
  return api.post('system/integrity-check/reconcile', { json: payload }).json<ReconcileResponse>();
}

export function sendTestAlert(): Promise<{ sent: boolean }> {
  return api.post('system/alerts/test').json<{ sent: boolean }>();
}

export function getRetentionPreview(): Promise<RetentionPreviewResponse> {
  return api.get('system/retention/preview').json<RetentionPreviewResponse>();
}

export function getJobFailures(): Promise<JobRunRow[]> {
  return api.get('system/jobs/failures').json<JobRunRow[]>();
}

export function getStaffNotifications(): Promise<StaffNotificationsResponse> {
  return api.get('system/notifications').json<StaffNotificationsResponse>();
}

export function markStaffNotificationRead(id: number): Promise<void> {
  return api.post(`system/notifications/${id}/read`).json<void>();
}

export function markAllStaffNotificationsRead(): Promise<void> {
  return api.post('system/notifications/read-all').json<void>();
}
