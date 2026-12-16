import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Amenity, RoomExtended, RoomTypeExtended } from '../../../../api/rooms.service';

const mocks = vi.hoisted(() => ({
  amenities: [] as Amenity[],
  typeAmenities: [] as Array<{ amenity_id: number; is_complimentary: boolean }>,
  createAmenity: vi.fn(),
  updateAmenity: vi.fn(),
  deleteAmenity: vi.fn(),
  replaceRoomTypeAmenities: vi.fn(),
  replaceRoomAmenities: vi.fn(),
}));

vi.mock('../../hooks/useRoomQueries', () => ({
  useAmenities: () => ({ data: mocks.amenities, isPending: false, isError: false, error: null }),
  useCreateAmenity: () => ({ mutateAsync: mocks.createAmenity, isPending: false }),
  useUpdateAmenity: () => ({ mutateAsync: mocks.updateAmenity, isPending: false }),
  useDeleteAmenity: () => ({ mutateAsync: mocks.deleteAmenity, isPending: false }),
  useRoomTypeAmenities: () => ({ data: mocks.typeAmenities, isPending: false }),
  useReplaceRoomTypeAmenities: () => ({ mutateAsync: mocks.replaceRoomTypeAmenities, isPending: false }),
  useRoomAmenities: () => ({ data: undefined, isPending: false }),
  useReplaceRoomAmenities: () => ({ mutateAsync: mocks.replaceRoomAmenities, isPending: false }),
}));

vi.mock('../../../../hooks/useCurrency', () => ({
  useCurrency: () => ({ format: (n: number) => `RM${n}`, symbol: 'RM', currency: 'MYR' }),
}));

import { AmenitiesTab } from './AmenitiesTab';

const ROOM_TYPES: RoomTypeExtended[] = [
  { id: 1, name: 'Deluxe', code: 'DLX', base_price: 200, max_occupancy: 2, allows_extra_bed: false, max_extra_beds: 0, extra_bed_charge: 0, sort_order: 1, is_active: true, created_at: 'x', updated_at: 'x' },
];

const ROOMS: RoomExtended[] = [
  { id: '101', room_number: '101', room_type: 'Deluxe', price_per_night: 200, available: true, max_occupancy: 2, status: 'available' },
];

describe('AmenitiesTab', () => {
  beforeEach(() => {
    mocks.amenities = [
      { id: 5, name: 'High-Speed WiFi', category: 'connectivity', icon: 'wifi', description: 'Fiber', is_paid: false, price: null, is_active: true, created_at: 'x' },
    ];
    mocks.typeAmenities = [];
    mocks.createAmenity.mockReset().mockResolvedValue(mocks.amenities[0]);
    mocks.updateAmenity.mockReset().mockResolvedValue(mocks.amenities[0]);
    mocks.deleteAmenity.mockReset().mockResolvedValue(undefined);
    mocks.replaceRoomTypeAmenities.mockReset().mockResolvedValue([]);
    mocks.replaceRoomAmenities.mockReset().mockResolvedValue({});
  });

  afterEach(cleanup);

  it('displays catalog amenities, opens create dialog, and saves room type mapping', async () => {
    render(<AmenitiesTab roomTypes={ROOM_TYPES} rooms={ROOMS} canManage />);

    expect(screen.getAllByText('High-Speed WiFi').length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole('button', { name: 'New Amenity' }));
    const dialog = await screen.findByRole('dialog');
    const nameInput = dialog.querySelector('input')!;
    fireEvent.change(nameInput, { target: { value: 'Mini Bar' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));

    await waitFor(() =>
      expect(mocks.createAmenity).toHaveBeenCalledWith(
        expect.objectContaining({ name: 'Mini Bar' }),
      ),
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

    fireEvent.click(screen.getByRole('button', { name: 'Save Room Type Amenities' }));
    await waitFor(() =>
      expect(mocks.replaceRoomTypeAmenities).toHaveBeenCalledWith({
        roomTypeId: 1,
        amenities: [],
      }),
    );
  });
});
