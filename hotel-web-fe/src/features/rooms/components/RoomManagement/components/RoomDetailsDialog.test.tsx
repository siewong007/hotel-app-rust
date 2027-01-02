import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RoomExtended } from '../../../../../api/rooms.service';

const mocks = vi.hoisted(() => ({
  updateRoom: vi.fn(),
  replaceRoomAmenities: vi.fn(),
}));

vi.mock('../../../../../hooks/useIsPhone', () => ({
  useIsPhone: () => false,
}));

vi.mock('../../RoomEventDialog', () => ({
  default: () => <div data-testid="room-event-dialog" />,
}));

vi.mock('../../../hooks/useRoomQueries', () => ({
  useUpdateRoom: () => ({ mutateAsync: mocks.updateRoom, isPending: false }),
  useRoomAmenities: () => ({
    data: {
      room_id: 101,
      room_type_id: 1,
      base_amenities: [],
      room_overrides: [{ amenity_id: 5, name: 'Crib', category: 'family', icon: null, description: null, is_paid: false, price: null, is_active: true, is_complimentary: true, notes: 'Ready', created_at: 'x' }],
      effective_amenities: [{ amenity_id: 5, name: 'Crib', category: 'family', icon: null, description: null, is_paid: false, price: null, is_active: true, is_complimentary: true, notes: 'Ready', source: 'room_override', inherited_from_room_type: false, has_room_override: true }],
    },
    isPending: false,
    isError: false,
    error: null,
  }),
  useAmenities: () => ({
    data: [{ id: 5, name: 'Crib', category: 'family', icon: null, description: null, is_paid: false, price: null, is_active: true, created_at: 'x' }],
    isPending: false,
  }),
  useReplaceRoomAmenities: () => ({ mutateAsync: mocks.replaceRoomAmenities, isPending: false }),
  useRoomDetailedStatus: () => ({
    data: {
      id: '101',
      room_number: '101',
      room_type: 'Deluxe',
      status: 'available',
      available: true,
      last_maintenance_date: '2026-10-01',
      next_maintenance_date: '2026-11-01',
      maintenance_notes: 'Filter cleaned',
      recent_events: [
        { id: 'ev-1', room_id: '101', event_type: 'maintenance', status: 'completed', priority: 'high', notes: 'Replaced bulb', created_by: '1', created_at: '2026-10-10T10:00:00Z', updated_at: '2026-10-10T10:00:00Z' },
      ],
    },
    isPending: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useRoomHistory: () => ({
    data: [
      { id: 'h-1', room_id: '101', from_status: 'dirty', to_status: 'available', changed_by_username: 'hana_hk', changed_at: '2026-10-11T09:00:00Z', created_at: '2026-10-11T09:00:00Z', notes: 'Room sanitized' },
    ],
    isPending: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useRoomChangeHistory: () => ({
    data: [
      {
        id: 20,
        booking_id: 88,
        booking_number: 'BK-88',
        from_room: { id: 100, room_number: '100', room_type: 'Standard' },
        to_room: { id: 101, room_number: '101', room_type: 'Deluxe' },
        guest: { id: 4, name: 'Mei Ling' },
        reason: 'Guest requested quiet wing',
        changed_by: { id: 2, name: 'farid_fd' },
        changed_at: '2026-10-12T12:00:00Z',
      },
    ],
    isPending: false,
    isError: false,
  }),
}));

import RoomDetailsDialog from './RoomDetailsDialog';

const ROOMS: RoomExtended[] = [
  {
    id: '101',
    room_number: '101',
    room_type: 'Deluxe',
    price_per_night: 250,
    available: true,
    max_occupancy: 2,
    status: 'available',
    floor: 1,
    building: 'Main',
    wing: 'East',
    bed_override: 'King',
    is_accessible: true,
    has_view: true,
    view_type: 'Ocean',
    connecting_room_id: 102,
  },
  {
    id: '102',
    room_number: '102',
    room_type: 'Deluxe',
    price_per_night: 250,
    available: true,
    max_occupancy: 2,
    status: 'available',
  },
];

describe('RoomDetailsDialog (4-tab drawer)', () => {
  beforeEach(() => {
    mocks.updateRoom.mockReset().mockResolvedValue(ROOMS[0]);
    mocks.replaceRoomAmenities.mockReset().mockResolvedValue({});
  });

  afterEach(cleanup);

  it('renders physical attributes, connecting room, amenities, events, and combined full history', async () => {
    const onSelectRoom = vi.fn();
    render(
      <RoomDetailsDialog
        open
        onClose={vi.fn()}
        room={ROOMS[0]}
        formatCurrency={(n) => `RM${n}`}
        allRooms={ROOMS}
        canUpdateRoom
        canManageAmenities
        onSelectRoom={onSelectRoom}
      />,
    );

    // Tab 0: Overview & Connecting
    expect(screen.getByText('East')).toBeTruthy();
    expect(screen.getByText('King')).toBeTruthy();
    expect(screen.getByText('Connected to Room 102 (Deluxe)')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Open Room' }));
    expect(onSelectRoom).toHaveBeenCalledWith(ROOMS[1]);

    // Tab 1: Amenities
    fireEvent.click(screen.getByRole('tab', { name: 'Amenities' }));
    expect(screen.getByText('Crib (Override)')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Save Room Amenities' }));
    await waitFor(() => expect(mocks.replaceRoomAmenities).toHaveBeenCalled());

    // Tab 2: Events & Maintenance
    fireEvent.click(screen.getByRole('tab', { name: 'Events & Maintenance' }));
    expect(screen.getByText('Replaced bulb')).toBeTruthy();
    expect(screen.getByText('Filter cleaned')).toBeTruthy();

    // Tab 3: Full History
    fireEvent.click(screen.getByRole('tab', { name: 'Full History' }));
    expect(screen.getByText('By hana_hk')).toBeTruthy();
    expect(screen.getByText('Room sanitized')).toBeTruthy();
    expect(screen.getByText('100 → 101')).toBeTruthy();
    expect(screen.getByText('Guest: Mei Ling')).toBeTruthy();
    expect(screen.getByText('Booking #BK-88')).toBeTruthy();
  });
});
