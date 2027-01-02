import { screen } from '@testing-library/react';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { renderPage } from '../../../test/renderPage';
import { expectNoAxeViolations } from '../../../test/axe';
import { queryData, queryLoading, queryError } from '../../../test/queryMocks';
import { addLocalDays, formatLocalDate } from '../../../utils/date';
import type { BookingWithDetails, Room } from '../../../types';
import type { RoomBlockWithDetails } from '../../../types/room.types';
import { fireEvent } from '@testing-library/react';

const mocks = vi.hoisted(() => ({
  rooms: {
    data: [] as Room[],
    isPending: false,
    error: null as Error | null,
    refetch: vi.fn(),
  },
  bookings: {
    data: [] as BookingWithDetails[],
    isPending: false,
    error: null as Error | null,
    refetch: vi.fn(),
  },
  roomBlocks: {
    data: [] as RoomBlockWithDetails[],
    isPending: false,
    error: null as Error | null,
    refetch: vi.fn(),
  },
  releaseRoomBlock: vi.fn(),
  lastBookingFilters: undefined as unknown,
}));

vi.mock('../../bookings/hooks/useBookingQueries', () => ({
  useBookingsWithDetails: (filters?: unknown) => {
    mocks.lastBookingFilters = filters;
    return mocks.bookings;
  },
}));

vi.mock('../hooks/useRoomQueries', () => ({
  useRooms: () => mocks.rooms,
  useRoomBlocks: () => mocks.roomBlocks,
  useReleaseRoomBlock: () => ({ mutateAsync: mocks.releaseRoomBlock, isPending: false }),
}));

import RoomReservationTimeline from './RoomReservationTimeline';

const rooms: Room[] = [
  { id: 'r-101', room_number: '101', room_type: 'Deluxe King', price_per_night: 320, available: true, max_occupancy: 2, status: 'available' },
  { id: 'r-102', room_number: '102', room_type: 'Deluxe Twin', price_per_night: 300, available: true, max_occupancy: 2, status: 'occupied' },
  { id: 'r-104', room_number: '104', room_type: 'Deluxe King', price_per_night: 320, available: false, max_occupancy: 2, status: 'reserved' },
];

// "Today" is pinned below; derive the in-house stay from the same day so it
// is not computed from the real clock at module load.
const PINNED_TODAY = new Date(2026, 9, 12, 12, 0, 0);

const bookings: BookingWithDetails[] = [
  {
    id: 'bk-1',
    booking_number: 'BK-1001',
    guest_id: 'g-1',
    guest_name: 'Aminah Yusof',
    guest_email: 'aminah@example.com',
    room_id: 'r-101',
    room_number: '101',
    room_type: 'Deluxe King',
    price_per_night: 320,
    check_in_date: formatLocalDate(PINNED_TODAY),
    check_out_date: formatLocalDate(addLocalDays(PINNED_TODAY, 2)),
    total_amount: 640,
    status: 'checked_in',
  },
  {
    id: 'bk-104',
    booking_number: 'BK-104',
    guest_id: 'g-104',
    guest_name: 'Future Guest',
    guest_email: 'future@example.com',
    room_id: 'r-104',
    room_number: '104',
    room_type: 'Deluxe King',
    price_per_night: 320,
    check_in_date: '2026-10-14',
    check_out_date: '2026-10-16',
    total_amount: 640,
    status: 'confirmed',
  },
  {
    id: 'bk-104-later',
    booking_number: 'BK-104b',
    guest_id: 'g-104b',
    guest_name: 'Later Guest',
    guest_email: 'later@example.com',
    room_id: 'r-104',
    room_number: '104',
    room_type: 'Deluxe King',
    price_per_night: 320,
    check_in_date: '2026-11-02',
    check_out_date: '2026-11-04',
    total_amount: 640,
    status: 'confirmed',
  },
  {
    id: 'bk-104-void',
    booking_number: 'BK-104v',
    guest_id: 'g-104v',
    guest_name: 'Void Guest',
    guest_email: 'void@example.com',
    room_id: 'r-104',
    room_number: '104',
    room_type: 'Deluxe King',
    price_per_night: 320,
    check_in_date: '2026-10-01',
    check_out_date: '2026-10-03',
    total_amount: 640,
    status: 'voided',
  },
];

// Fixtures use fixed 2026-10 dates; pin "today" so they never age out.
beforeAll(() => {
  vi.useFakeTimers({ toFake: ['Date'] });
  vi.setSystemTime(PINNED_TODAY);
});
afterAll(() => {
  vi.useRealTimers();
});

function setPopulated() {
  mocks.rooms = { ...queryData(rooms), refetch: vi.fn().mockResolvedValue(undefined) } as never;
  mocks.bookings = { ...queryData(bookings), refetch: vi.fn().mockResolvedValue(undefined) } as never;
  mocks.roomBlocks = { ...queryData([]), refetch: vi.fn().mockResolvedValue(undefined) } as never;
  mocks.releaseRoomBlock.mockReset();
}

describe('RoomReservationTimeline', () => {
  it('renders the timeline with its title and room rows', async () => {
    setPopulated();
    renderPage(<RoomReservationTimeline />, { route: '/timeline' });
    expect(await screen.findByText('101')).toBeTruthy();
    expect(screen.getByText('102')).toBeTruthy();
    expect(screen.getByText(/Reserved Oct 14–16/)).toBeTruthy();
    expect(screen.queryByText('Reserved Oct 1–3')).toBeNull();
    expect(screen.queryByText('Reserved Nov 2–4')).toBeNull();
    expect(mocks.lastBookingFilters).toMatchObject({
      include_in_house: true,
      check_in_from: '2026-10-11',
      check_in_to: '2027-04-10',
    });
  });

  it('shows the loading state while queries are pending', async () => {
    mocks.rooms = { ...queryLoading(), refetch: vi.fn() } as never;
    mocks.bookings = { ...queryLoading(), refetch: vi.fn() } as never;
    renderPage(<RoomReservationTimeline />, { route: '/timeline' });
    expect(await screen.findByRole('status')).toBeTruthy();
  });

  it('shows the error state when a query fails', async () => {
    mocks.rooms = { ...queryError(new Error('rooms down')), refetch: vi.fn() } as never;
    mocks.bookings = { ...queryData([]), refetch: vi.fn() } as never;
    renderPage(<RoomReservationTimeline />, { route: '/timeline' });
    expect(await screen.findByRole('alert')).toBeTruthy();
  });

  it('shows a staff-creator badge on a booking chip that has room', async () => {
    // Fixture ids are non-numeric ('r-101'); the grid matches room ids with
    // Number(), so this test uses numeric ids the way the API does.
    const numericRooms = rooms.map((r) => ({ ...r, id: r.room_number }));
    const numericBookings = bookings.map((b) => ({
      ...b,
      room_id: b.room_number,
      created_by_name: b.id === 'bk-1' ? 'Siti Aminah' : null,
    }));
    mocks.rooms = { ...queryData(numericRooms), refetch: vi.fn().mockResolvedValue(undefined) } as never;
    mocks.bookings = { ...queryData(numericBookings), refetch: vi.fn().mockResolvedValue(undefined) } as never;
    renderPage(<RoomReservationTimeline />, { route: '/timeline' });
    expect(await screen.findByRole('button', { name: 'Created by Siti Aminah' })).toBeTruthy();
    expect(screen.queryAllByRole('button', { name: /Created by/ })).toHaveLength(1);
  });

  it('reports no axe violations in the populated grid state', async () => {
    setPopulated();
    const { container } = renderPage(<RoomReservationTimeline />, { route: '/timeline' });
    await screen.findByText('101');
    await expectNoAxeViolations(container);
  });

  it('overlays active OOO/OOS room_blocks on room rows and lets authorized staff release them', async () => {
    const numericRooms = rooms.map((r) => ({ ...r, id: r.room_number }));
    mocks.rooms = { ...queryData(numericRooms), refetch: vi.fn().mockResolvedValue(undefined) } as never;
    mocks.bookings = { ...queryData([]), refetch: vi.fn().mockResolvedValue(undefined) } as never;
    mocks.roomBlocks = {
      ...queryData([
        {
          id: 77,
          room_id: 102,
          room_number: '102',
          room_type: 'Deluxe Twin',
          block_type: 'out_of_order',
          start_date: '2026-10-12',
          end_date: '2026-10-14',
          reason: 'AC compressor repair',
          status: 'active',
          created_by_name: 'Eng Lee',
          created_at: '2026-10-12T08:00:00Z',
          updated_at: '2026-10-12T08:00:00Z',
        },
      ]),
      refetch: vi.fn().mockResolvedValue(undefined),
    } as never;
    mocks.releaseRoomBlock.mockResolvedValue({});

    renderPage(<RoomReservationTimeline />, { route: '/timeline' });

    const blockBar = await screen.findByRole('button', {
      name: /OOO: AC compressor repair \(2026-10-12 – 2026-10-14\)/,
    });
    fireEvent.click(blockBar);

    expect(await screen.findByText(/Reason: AC compressor repair/)).toBeTruthy();
    const releaseBtn = await screen.findByRole('button', { name: 'Unblock / Release' });
    fireEvent.click(releaseBtn);

    expect(mocks.releaseRoomBlock).toHaveBeenCalledWith(77);
  });
});
