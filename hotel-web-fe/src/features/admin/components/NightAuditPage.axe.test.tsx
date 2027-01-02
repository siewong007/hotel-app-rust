import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { ConfirmProvider } from '../../../components/common/ConfirmProvider';
import { expectNoCriticalAxeViolations } from '../../../test/axe';
import { NightAuditService, type NightAuditPreview } from '../../../api';

const preview: NightAuditPreview = {
  audit_date: '2026-09-14',
  can_run: true,
  already_run: false,
  unposted_bookings: [],
  total_unposted: 0,
  estimated_revenue: 0,
  room_snapshot: { total: 33, available: 20, occupied: 12, reserved: 0, maintenance: 1, dirty: 0 },
  payment_method_breakdown: [],
  booking_channel_breakdown: [],
  journal_sections: [],
};

vi.mock('../../../auth/AuthContext', () => ({
  useAuth: () => ({ hasPermission: () => true }),
}));

vi.mock('../hooks/useNightAuditQueries', () => ({
  useNightAuditPreview: () => ({ data: preview, isPending: false, isFetching: false, error: null }),
  useNightAuditRuns: () => ({
    data: { data: [], total: 0 },
    isPending: false,
    error: null,
  }),
  useNightAuditDetailsFetcher: () => vi.fn(),
  useRunNightAudit: () => ({ mutateAsync: vi.fn(), isPending: false }),
}));

import NightAuditPage from './NightAuditPage';

describe('NightAuditPage accessibility', () => {
  it('reports no critical axe violations', async () => {
    vi.spyOn(NightAuditService, 'getPreflight').mockResolvedValue({
      audit_date: '2026-09-14',
      already_run: false,
      overdue_arrivals: [],
      overdue_arrivals_count: 0,
      overdue_departures: [],
      overdue_departures_count: 0,
      open_cashier_shifts: [],
      open_cashier_shifts_count: 0,
      unposted_balance_count: 0,
      unposted_nights_count: 0,
    });
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const { container } = render(
      <QueryClientProvider client={queryClient}>
        <ConfirmProvider>
          <NightAuditPage />
        </ConfirmProvider>
      </QueryClientProvider>,
    );
    await screen.findAllByText(/Night Audit/i);
    await expectNoCriticalAxeViolations(container);
  });
});
