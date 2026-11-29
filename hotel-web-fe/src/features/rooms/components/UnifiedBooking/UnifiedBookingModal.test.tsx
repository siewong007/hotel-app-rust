import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Guest, Room } from '../../../../types';

const { post } = vi.hoisted(() => ({ post: vi.fn() }));

vi.mock('../../../../api/client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../../api/client')>();
  return {
    ...actual,
    api: Object.assign(Object.create(actual.api), { post }),
  };
});
vi.mock('../../../../hooks/useCurrency', () => ({
  useCurrency: () => ({ format: (value: number) => String(value), symbol: '$' }),
}));
vi.mock('../../../../hooks/useRoomAvailabilityCheck', () => ({
  useRoomAvailabilityCheck: () => ({ isAvailable: true, isChecking: false }),
}));
vi.mock('../../../../hooks/useDebouncedValue', () => ({ useDebouncedValue: <T,>(value: T) => value }));
vi.mock('../../hooks/useUnifiedBookingData', () => ({
  useUnifiedBookingData: () => ({
    guestsWithCredits: [],
    loadingGuestsWithCredits: false,
    availableRooms: [],
    setAvailableRooms: vi.fn(),
    loadingAvailableRooms: false,
    roomTypeConfig: null,
    setRoomTypeConfig: vi.fn(),
    loadGuestsWithCredits: vi.fn(),
    loadAvailableRooms: vi.fn(),
    loadRoomTypeConfig: vi.fn(),
  }),
}));
vi.mock('../../../guests/hooks/useGuestQueries', () => ({
  useGuestSearch: () => ({
    data: { data: [{ id: 5, nick_name: 'Test Guest', guest_type: 'non_member', tourism_type: 'local' }] },
    isLoading: false,
  }),
}));

import { BookingsService, ReportsService } from '../../../../api';
import UnifiedBookingModal from './UnifiedBookingModal';

const guest: Guest = {
  id: 5,
  first_name: 'Test',
  last_name: 'Guest',
  nick_name: 'Test Guest',
  guest_type: 'non_member',
  tourism_type: 'local',
} as Guest;

const room: Room = {
  id: '12abc',
  room_number: '212',
  room_type: 'Deluxe',
  room_type_code: 'DLX',
  price_per_night: 180,
  available: true,
  max_occupancy: 2,
  status: 'available',
} as Room;

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  post.mockReset();
});

describe('UnifiedBookingModal staff booking submission', () => {
  it('passes the selected room ID through the real booking service and blocks malformed IDs before HTTP', async () => {
    vi.spyOn(ReportsService, 'listBookingChannels').mockResolvedValue([]);
    vi.spyOn(BookingsService, 'getGuestCheckInAdvisory').mockResolvedValue({} as never);
    const onRefreshData = vi.fn().mockResolvedValue(undefined);
    const onClose = vi.fn();
    const createBooking = vi.spyOn(BookingsService, 'createBooking');
    const notification = vi.fn();
    window.addEventListener('api:notification', notification, { once: true });

    render(
      <UnifiedBookingModal
        open
        room={room}
        initialGuest={guest}
        onClose={onClose}
        onSuccess={vi.fn()}
        onError={vi.fn()}
        onRefreshData={onRefreshData}
      />,
    );

    await waitFor(() => {
      expect(screen.getAllByDisplayValue(/^\d{4}-\d{2}-\d{2}$/).length).toBeGreaterThan(0);
    });
    await Promise.resolve();
    await Promise.resolve();
    fireEvent.mouseDown(screen.getByLabelText(/Select guest/i));
    fireEvent.click(await screen.findByRole('option', { name: /Test Guest/i }));
    const submitButton = screen.getByRole('button', { name: /Create reservation/i });
    await waitFor(() => expect(submitButton.hasAttribute('disabled')).toBe(false));
    fireEvent.click(submitButton);

    await waitFor(() => expect(notification).toHaveBeenCalledOnce());
    expect((notification.mock.calls[0][0] as CustomEvent).detail.message)
      .toContain('Room ID must be a positive integer');
    await waitFor(() => {
      expect(createBooking).toHaveBeenCalledOnce();
      expect(post).not.toHaveBeenCalled();
    });
    expect(onClose).not.toHaveBeenCalled();
    expect(onRefreshData).not.toHaveBeenCalled();
  });
});
