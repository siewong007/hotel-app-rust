import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { IcalConflictItem, IcalExternalEvent, IcalFeed } from '../types';
import { expectNoCriticalAxeViolations } from '../../../test/axe';

const mocks = vi.hoisted(() => ({
  confirm: vi.fn(),
  feeds: {
    data: [] as IcalFeed[],
    isLoading: false,
    isError: false,
    isFetching: false,
    refetch: vi.fn(),
  },
  conflicts: {
    data: [] as IcalConflictItem[],
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  },
  events: {
    data: [] as IcalExternalEvent[],
    isLoading: false,
    isError: false,
  },
  createFeed: vi.fn(),
  updateFeed: vi.fn(),
  deleteFeed: vi.fn(),
  syncFeed: vi.fn(),
}));

vi.mock('../../../components', async () => {
  const actual = await vi.importActual<typeof import('../../../components')>('../../../components');
  return {
    ...actual,
    useConfirm: () => mocks.confirm,
  };
});

vi.mock('../../../hooks/useIsPhone', () => ({
  useIsPhone: () => false,
}));

vi.mock('../hooks/useChannels', () => ({
  useChannels: () => ({ data: [{ id: 5, name: 'Airbnb' }] }),
}));

vi.mock('../../rates/hooks/useRatePlans', () => ({
  useRateRoomTypes: () => ({ data: [{ id: 1, name: 'Deluxe King' }] }),
}));

vi.mock('../../rooms/hooks/useRoomQueries', () => ({
  useRooms: () => ({ data: [{ id: 10, room_number: '101' }] }),
}));

vi.mock('../hooks/useIcalFeeds', () => ({
  useIcalFeeds: () => mocks.feeds,
  useIcalConflicts: () => mocks.conflicts,
  useIcalFeedEvents: () => mocks.events,
  useIcalMutations: () => ({
    createFeed: { mutateAsync: mocks.createFeed, isPending: false },
    updateFeed: { mutateAsync: mocks.updateFeed, isPending: false },
    deleteFeed: { mutateAsync: mocks.deleteFeed, isPending: false },
    syncFeed: { mutateAsync: mocks.syncFeed, isPending: false, variables: undefined },
  }),
}));

import { IcalSyncTab } from './IcalSyncTab';

const sampleImportFeed: IcalFeed = {
  id: 21,
  room_id: 10,
  room_number: '101',
  room_type_id: 1,
  room_type_name: 'Deluxe King',
  channel_id: 5,
  channel_name: 'Airbnb',
  name: 'Airbnb Room 101',
  direction: 'import',
  external_url: 'https://airbnb.example.com/calendar.ics',
  is_active: true,
  last_synced_at: '2026-12-10T08:00:00Z',
  last_sync_status: 'conflict',
  last_sync_error: null,
  created_by: 1,
  created_at: '2026-12-01T00:00:00Z',
  updated_at: '2026-12-10T08:00:00Z',
};

const sampleConflict: IcalConflictItem = {
  event_id: 88,
  feed_id: 21,
  feed_name: 'Airbnb Room 101',
  room_id: 10,
  room_number: '101',
  room_type_id: 1,
  external_uid: 'uid-88',
  summary: 'Reserved Guest',
  start_date: '2026-12-20',
  end_date: '2026-12-22',
  conflict_booking_id: 501,
  conflict_booking_number: 'BK-501',
  synced_at: '2026-12-10T08:00:00Z',
};

describe('IcalSyncTab', () => {
  beforeEach(() => {
    mocks.confirm.mockResolvedValue(true);
    mocks.feeds.data = [sampleImportFeed];
    mocks.conflicts.data = [sampleConflict];
    mocks.events.data = [
      {
        id: 88,
        feed_id: 21,
        external_uid: 'uid-88',
        summary: 'Reserved Guest',
        start_date: '2026-12-20',
        end_date: '2026-12-22',
        has_conflict: true,
        conflict_booking_id: 501,
        raw_status: 'CONFIRMED',
        synced_at: '2026-12-10T08:00:00Z',
      },
    ];
    mocks.createFeed.mockReset();
    mocks.updateFeed.mockReset();
    mocks.deleteFeed.mockReset();
    mocks.syncFeed.mockReset();
  });

  afterEach(cleanup);

  it('displays conflict alerts, feeds, and triggers sync', async () => {
    mocks.syncFeed.mockResolvedValue({
      feed_id: 21,
      events_parsed: 3,
      events_upserted: 3,
      conflicts_detected: 1,
      synced_at: '2026-12-15T00:00:00Z',
    });

    const { container } = render(<IcalSyncTab canManage />);

    expect(screen.getByText(/1 iCal booking conflict/i)).toBeTruthy();
    expect(screen.getByText(/BK-501/)).toBeTruthy();
    expect(screen.getAllByText('Airbnb Room 101').length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole('button', { name: 'Sync now' }));
    await waitFor(() => expect(mocks.syncFeed).toHaveBeenCalledWith(21));
    expect(screen.getByText(/parsed 3 event\(s\), 1 conflict\(s\)/i)).toBeTruthy();

    await expectNoCriticalAxeViolations(container);
  });

  it('creates an export feed and shows the one-time copyable .ics URL', async () => {
    mocks.createFeed.mockResolvedValue({
      ...sampleImportFeed,
      id: 30,
      name: 'PMS Room 101 Export',
      direction: 'export',
      external_url: null,
      export_url: '/api/ical/export/secret-token-123',
    });

    render(<IcalSyncTab canManage />);

    fireEvent.click(screen.getByRole('button', { name: 'Create export feed' }));
    fireEvent.change(screen.getByLabelText(/Feed name/i), {
      target: { value: 'PMS Room 101 Export' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() =>
      expect(mocks.createFeed).toHaveBeenCalledWith({
        name: 'PMS Room 101 Export',
        direction: 'export',
        channel_id: null,
        room_type_id: null,
        room_id: null,
        is_active: true,
      }),
    );

    expect(screen.getByText(/Export feed created — PMS Room 101 Export/i)).toBeTruthy();
    expect(screen.getByText(/\/api\/ical\/export\/secret-token-123/)).toBeTruthy();
  });

  it('opens imported events dialog for a feed', () => {
    render(<IcalSyncTab canManage />);

    fireEvent.click(screen.getByRole('button', { name: 'View events for Airbnb Room 101' }));
    expect(screen.getByText('Imported events — Airbnb Room 101')).toBeTruthy();
    expect(screen.getByText('Reserved Guest')).toBeTruthy();
    expect(screen.getByText('Booking #501')).toBeTruthy();
  });
});
