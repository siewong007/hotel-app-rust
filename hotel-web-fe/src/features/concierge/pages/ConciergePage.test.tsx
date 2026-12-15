// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { expectNoAxeViolations } from '../../../test/axe';
import { renderPage } from '../../../test/renderPage';

const mocks = vi.hoisted(() => ({
  getSummary: vi.fn(),
  listRequests: vi.fn(),
  updateRequest: vi.fn(),
  listWakeupCalls: vi.fn(),
  updateWakeupCall: vi.fn(),
  getAssignableStaff: vi.fn(),
}));

vi.mock('../../../api/concierge.service', () => ({
  ConciergeService: {
    getSummary: mocks.getSummary,
    listRequests: mocks.listRequests,
    createRequest: vi.fn(),
    updateRequest: mocks.updateRequest,
    listWakeupCalls: mocks.listWakeupCalls,
    createWakeupCall: vi.fn(),
    updateWakeupCall: mocks.updateWakeupCall,
  },
}));

vi.mock('../../../api/housekeeping.service', () => ({
  HousekeepingService: {
    getAssignableStaff: mocks.getAssignableStaff,
  },
}));

import ConciergePage from './ConciergePage';

describe('ConciergePage', () => {
  beforeEach(() => {
    mocks.getSummary.mockResolvedValue({
      requests_pending: 1,
      requests_acknowledged: 0,
      requests_in_progress: 0,
      requests_completed: 2,
      requests_cancelled: 0,
      requests_open: 1,
      requests_overdue: 0,
      wakeup_scheduled: 1,
      wakeup_triggered: 0,
      wakeup_snoozed: 0,
      wakeup_answered: 0,
      wakeup_missed: 0,
      wakeup_due_next_hour: 1,
    });
    mocks.getAssignableStaff.mockResolvedValue([{ id: 3, full_name: 'Nadia' }]);
    mocks.listRequests.mockResolvedValue({
      items: [
        {
          id: 10,
          booking_id: 22,
          booking_number: 'BK-22',
          room_id: 201,
          room_number: '201',
          guest_id: 4,
          guest_name: 'Farah Aziz',
          request_type: 'extra_towels',
          priority: 'high',
          subject: 'Need 2 extra bath towels',
          details: null,
          requested_for: null,
          status: 'pending',
          assigned_to: null,
          assigned_to_name: null,
          sla_due_at: '2099-12-16T08:00:00Z',
          completed_at: null,
          staff_notes: null,
          source: 'guest_portal',
          created_at: '2026-12-16T07:00:00Z',
          updated_at: '2026-12-16T07:00:00Z',
        },
      ],
      total: 1,
      page: 1,
      page_size: 100,
    });
    mocks.listWakeupCalls.mockResolvedValue({
      items: [
        {
          id: 5,
          booking_id: 22,
          booking_number: 'BK-22',
          room_id: 201,
          room_number: '201',
          guest_id: 4,
          guest_name: 'Farah Aziz',
          scheduled_for: '2026-12-17T06:30:00Z',
          status: 'scheduled',
          notes: 'Morning flight',
          created_by: 1,
          completed_by: null,
          completed_at: null,
          created_at: '2026-12-16T07:00:00Z',
          updated_at: '2026-12-16T07:00:00Z',
        },
      ],
      total: 1,
      page: 1,
      page_size: 100,
    });
    mocks.updateRequest.mockResolvedValue({ id: 10, status: 'completed' });
    mocks.updateWakeupCall.mockResolvedValue({ id: 5, status: 'answered' });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders service requests queue and passes axe scan', async () => {
    const { container } = renderPage(<ConciergePage />);
    expect(await screen.findByText('Need 2 extra bath towels', {}, { timeout: 5000 })).toBeTruthy();
    await expectNoAxeViolations(container);
  });

  it('switches to Wake-Up Calls tab and marks call answered', async () => {
    renderPage(<ConciergePage />);
    await screen.findByText('Need 2 extra bath towels');

    fireEvent.click(screen.getByRole('tab', { name: /Wake-Up Calls/i }));
    expect(await screen.findByText('Morning flight')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Answered' }));
    await waitFor(() => {
      expect(mocks.updateWakeupCall).toHaveBeenCalledWith(5, { status: 'answered' });
    });
  });
});
