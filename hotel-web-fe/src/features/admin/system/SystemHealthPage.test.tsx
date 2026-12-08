import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { IntegrityReport, ReconcileResponse, SystemHealthResponse } from './types';

const sampleIntegrityReport: IntegrityReport = {
  checked_at: '2026-12-07T12:00:00Z',
  overall_status: 'warning',
  total_checks: 2,
  failing_checks: 1,
  total_drift_items: 2,
  checks: [
    {
      id: 'booking_payment_status_drift',
      category: 'payments',
      title: 'Booking payment status vs canonical payments',
      severity: 'warning',
      drift_count: 2,
      auto_healable: true,
      sample_ids: [101, 102],
      summary: 'Bookings with stale payment_status: 2 item(s) detected',
      details: {},
    },
    {
      id: 'stuck_paypal_processing',
      category: 'payments',
      title: 'Stale PayPal capture locks (> 15 min)',
      severity: 'ok',
      drift_count: 0,
      auto_healable: false,
      sample_ids: [],
      summary: 'No PayPal payments are stuck in processing',
      details: {},
    },
  ],
};

const mocks = vi.hoisted(() => ({
  health: {
    data: undefined as SystemHealthResponse | undefined,
    isPending: false,
    isError: false,
    isFetching: false,
    refetch: vi.fn(),
  },
  integrity: {
    data: undefined as IntegrityReport | undefined,
    isPending: false,
    isError: false,
    isFetching: false,
    refetch: vi.fn(),
  },
  reconcile: vi.fn<() => Promise<ReconcileResponse>>(),
  sendTestAlert: vi.fn(),
}));

vi.mock('./hooks', () => ({
  useSystemHealth: () => mocks.health,
  useSendTestAlert: () => ({
    mutateAsync: mocks.sendTestAlert,
    isPending: false,
  }),
  useIntegrityCheck: () => mocks.integrity,
  useReconcileIntegrity: () => ({
    mutateAsync: mocks.reconcile,
    isPending: false,
  }),
}));

import SystemHealthPage from './SystemHealthPage';
import { expectNoCriticalAxeViolations } from '../../../test/axe';

const healthy: SystemHealthResponse = {
  version: '0.3.0',
  commit: 'c009dafb1234',
  built_at: '2026-12-05T10:00:00Z',
  database: 'ok',
  uptime_seconds: 90061,
  metrics: {
    requests_total: 1204,
    responses_4xx: 12,
    responses_5xx: 1,
    requests_slow: 3,
    rate_limit_rejections: 0,
    auth_denied: 2,
    permission_denied: 0,
    audit_write_failures: 0,
  },
  email_queue: { queued: 2, sending: 1, failed: 0, sent_24h: 58 },
  jobs: [
    {
      job_name: 'night_audit',
      last_status: 'ok',
      last_run_at: '2026-09-14T02:00:00Z',
      last_duration_ms: 420,
      last_error: null,
      last_detail: null,
      runs_24h: 1,
      failures_24h: 0,
    },
  ],
  job_runs_enabled: true,
  alert_webhook_configured: true,
};

describe('SystemHealthPage', () => {
  beforeEach(() => {
    mocks.sendTestAlert.mockReset().mockResolvedValue({ sent: true });
    mocks.reconcile.mockReset();
    mocks.health = {
      data: healthy,
      isPending: false,
      isError: false,
      isFetching: false,
      refetch: vi.fn(),
    };
    mocks.integrity = {
      data: sampleIntegrityReport,
      isPending: false,
      isError: false,
      isFetching: false,
      refetch: vi.fn(),
    };
  });

  afterEach(cleanup);

  it('renders process metrics and the email queue summary', () => {
    render(<SystemHealthPage />);
    expect(screen.getByText('System Health')).toBeTruthy();
    expect(screen.getByText('Connected')).toBeTruthy();
    expect(screen.getByText('v0.3.0 (c009daf)')).toBeTruthy();
    expect(screen.getByText('1,204')).toBeTruthy();
    expect(screen.getByText(/58 sent in the last 24h/)).toBeTruthy();
  });

  it('shows a spinner while loading and an alert on error', () => {
    mocks.health.isPending = true;
    mocks.health.data = undefined;
    const { unmount } = render(<SystemHealthPage />);
    expect(screen.getByRole('status')).toBeTruthy();
    unmount();

    mocks.health.isPending = false;
    mocks.health.isError = true;
    render(<SystemHealthPage />);
    expect(screen.getByText(/backend may be unreachable/)).toBeTruthy();
  });

  it('explains when job monitoring is not installed', () => {
    mocks.health.data = { ...healthy, job_runs_enabled: false, jobs: [] };
    render(<SystemHealthPage />);
    expect(screen.getByText(/not installed on this database yet/)).toBeTruthy();
  });

  it('reports no critical axe violations', async () => {
    const { container } = render(<SystemHealthPage />);
    await expectNoCriticalAxeViolations(container);
  });

  it('renders integrity checks, runs dry-run preview, and applies auto-heal reconciliation', async () => {
    mocks.reconcile
      .mockResolvedValueOnce({
        reconciled_at: '2026-12-07T12:01:00Z',
        dry_run: true,
        results: [
          {
            check_id: 'booking_payment_status_drift',
            healed_count: 2,
            skipped_count: 0,
            notes: 'Dry run: 2 booking payment status row(s) would be synced',
          },
        ],
        post_report: sampleIntegrityReport,
      })
      .mockResolvedValueOnce({
        reconciled_at: '2026-12-07T12:01:05Z',
        dry_run: false,
        results: [
          {
            check_id: 'booking_payment_status_drift',
            healed_count: 2,
            skipped_count: 0,
            notes: 'Synced payment_status on 2 booking row(s)',
          },
        ],
        post_report: {
          ...sampleIntegrityReport,
          overall_status: 'healthy',
          failing_checks: 0,
          total_drift_items: 0,
        },
      });

    render(<SystemHealthPage />);
    expect(screen.getByText('Financial & System Integrity Verifier')).toBeTruthy();
    expect(screen.getByText(/Sample IDs: 101, 102/)).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Auto-heal safe issues' }));
    await waitFor(() => {
      expect(screen.getByText('Confirm safe auto-healing reconciliation')).toBeTruthy();
    });
    expect(mocks.reconcile).toHaveBeenCalledWith({ dry_run: true });

    fireEvent.click(screen.getByRole('button', { name: 'Apply auto-heal' }));
    await waitFor(() => {
      expect(
        screen.getByText('Self-healing complete: 2 record(s) synchronized safely.'),
      ).toBeTruthy();
    });
    expect(mocks.reconcile).toHaveBeenCalledWith({ dry_run: false });
  });
});
