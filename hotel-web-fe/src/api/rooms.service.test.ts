import { describe, it, expect, vi, beforeEach } from 'vitest';
import { buildKyHttpError } from './testSupport/httpError';

// Mock the configured ky instance so no real HTTP happens.
const get = vi.fn();
const post = vi.fn();
const put = vi.fn();
const patch = vi.fn();
const del = vi.fn();
vi.mock('./client', async () => {
  const actual = await vi.importActual<typeof import('./client')>('./client');
  return {
    ...actual,
    api: {
      get: (...args: any[]) => get(...args),
      post: (...args: any[]) => post(...args),
      put: (...args: any[]) => put(...args),
      patch: (...args: any[]) => patch(...args),
      delete: (...args: any[]) => del(...args),
    },
  };
});

import { RoomsService } from './rooms.service';
import { APIError } from './client';
import type {
  Room,
  RoomStatusUpdateInput,
  RoomEventInput,
  RoomTypeCreateInput,
  RoomTypeUpdateInput,
} from '../types';

function mockJsonResponse(payload: unknown) {
  return { json: () => Promise.resolve(payload) };
}

/** A ky HTTPError as a real failed request throws it: body parsed onto
 *  `data`, response stream already consumed. See testSupport/httpError.ts. */
function httpErrorWith(status: number, body: unknown) {
  return buildKyHttpError(status, body);
}

function buildRoom(overrides: Partial<Room> = {}): Room {
  return {
    id: 'room-1',
    room_number: '101',
    room_type: 'Deluxe',
    price_per_night: 150,
    available: true,
    max_occupancy: 2,
    ...overrides,
  };
}

function resetMocks() {
  get.mockReset();
  post.mockReset();
  put.mockReset();
  patch.mockReset();
  del.mockReset();
}

describe('RoomsService.getAllRooms', () => {
  beforeEach(resetMocks);

  it('GETs rooms and returns the list', async () => {
    const payload = [buildRoom()];
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getAllRooms();

    expect(get).toHaveBeenCalledWith('rooms');
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.searchRooms', () => {
  beforeEach(resetMocks);

  it('GETs rooms/available with no searchParams when no filters are given', async () => {
    get.mockReturnValue(mockJsonResponse([]));

    await RoomsService.searchRooms();

    expect(get).toHaveBeenCalledWith('rooms/available', { searchParams: {} });
  });

  it('forwards room_type when provided', async () => {
    get.mockReturnValue(mockJsonResponse([]));

    await RoomsService.searchRooms('Deluxe');

    expect(get).toHaveBeenCalledWith('rooms/available', { searchParams: { room_type: 'Deluxe' } });
  });

  it('forwards max_price when provided', async () => {
    get.mockReturnValue(mockJsonResponse([]));

    await RoomsService.searchRooms(undefined, 300);

    expect(get).toHaveBeenCalledWith('rooms/available', { searchParams: { max_price: 300 } });
  });

  it('forwards both room_type and max_price when provided', async () => {
    get.mockReturnValue(mockJsonResponse([]));

    await RoomsService.searchRooms('Suite', 500);

    expect(get).toHaveBeenCalledWith('rooms/available', {
      searchParams: { room_type: 'Suite', max_price: 500 },
    });
  });
});

describe('RoomsService.getAvailableRoomsForDates', () => {
  beforeEach(resetMocks);

  it('always forwards check_in_date and check_out_date', async () => {
    get.mockReturnValue(mockJsonResponse([]));

    await RoomsService.getAvailableRoomsForDates('2026-02-01', '2026-02-05');

    expect(get).toHaveBeenCalledWith('rooms/available', {
      searchParams: { check_in_date: '2026-02-01', check_out_date: '2026-02-05' },
    });
  });

  it('forwards exclude_booking_id when provided', async () => {
    get.mockReturnValue(mockJsonResponse([]));

    await RoomsService.getAvailableRoomsForDates('2026-02-01', '2026-02-05', 99);

    expect(get).toHaveBeenCalledWith('rooms/available', {
      searchParams: {
        check_in_date: '2026-02-01',
        check_out_date: '2026-02-05',
        exclude_booking_id: 99,
      },
    });
  });
});

describe('RoomsService.updateRoom', () => {
  beforeEach(resetMocks);

  it('PATCHes rooms/<id> with the partial data as json', async () => {
    const data = { status: 'dirty' };
    const payload = buildRoom({ status: 'dirty' });
    patch.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.updateRoom('room-1', data);

    expect(patch).toHaveBeenCalledWith('rooms/room-1', { json: data });
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    patch.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(409, { error: 'Room locked' })),
    });

    await expect(RoomsService.updateRoom('room-1', {})).rejects.toMatchObject({
      message: 'Room locked',
      statusCode: 409,
    });
    await expect(RoomsService.updateRoom('room-1', {})).rejects.toBeInstanceOf(APIError);
  });

  it('throws a generic APIError on non-HTTP failures', async () => {
    patch.mockReturnValue({ json: () => Promise.reject(new Error('network down')) });

    await expect(RoomsService.updateRoom('room-1', {})).rejects.toMatchObject({
      message: 'Something went wrong. Please try again.',
    });
  });
});

describe('RoomsService.updateRoomStatus', () => {
  beforeEach(resetMocks);

  it('PUTs rooms/<id>/status with the status data as json', async () => {
    const data: RoomStatusUpdateInput = { status: 'maintenance', notes: 'AC broken' };
    const payload = buildRoom({ status: 'maintenance' });
    put.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.updateRoomStatus('room-1', data);

    expect(put).toHaveBeenCalledWith('rooms/room-1/status', { json: data });
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    put.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(400, { error: 'Invalid status' })),
    });

    await expect(
      RoomsService.updateRoomStatus('room-1', { status: 'occupied' }),
    ).rejects.toMatchObject({ message: 'Invalid status', statusCode: 400 });
  });
});

describe('RoomsService.endMaintenance', () => {
  beforeEach(resetMocks);

  it('POSTs rooms/<id>/end-maintenance', async () => {
    const payload = buildRoom({ status: 'available' });
    post.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.endMaintenance('room-1');

    expect(post).toHaveBeenCalledWith('rooms/room-1/end-maintenance');
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    post.mockReturnValue({ json: () => Promise.reject(httpErrorWith(500, {})) });

    await expect(RoomsService.endMaintenance('room-1')).rejects.toMatchObject({
      message: 'Something went wrong. Please try again.',
    });
  });
});

describe('RoomsService.syncRoomStatuses', () => {
  beforeEach(resetMocks);

  it('POSTs rooms/sync-statuses and returns the sync result', async () => {
    const payload = { success: true, synced_count: 3, changes: [], message: 'Synced' };
    post.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.syncRoomStatuses();

    expect(post).toHaveBeenCalledWith('rooms/sync-statuses');
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(500, { error: 'Sync failed' })),
    });

    await expect(RoomsService.syncRoomStatuses()).rejects.toMatchObject({
      message: 'Sync failed',
    });
  });
});

describe('RoomsService.executeRoomChange', () => {
  beforeEach(resetMocks);

  it('POSTs rooms/<id>/execute-change with the target room id parsed to a number', async () => {
    post.mockReturnValue(mockJsonResponse({ success: true }));

    await RoomsService.executeRoomChange('room-1', '42');

    expect(post).toHaveBeenCalledWith('rooms/room-1/execute-change', {
      json: { target_room_id: 42 },
    });
  });

  it('surfaces backend error messages as an APIError', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(409, { error: 'Target room occupied' })),
    });

    await expect(RoomsService.executeRoomChange('room-1', '42')).rejects.toMatchObject({
      message: 'Target room occupied',
      statusCode: 409,
    });
  });
});

describe('RoomsService.createRoomEvent', () => {
  beforeEach(resetMocks);

  it('POSTs rooms/<id>/events with the event as json', async () => {
    const event: RoomEventInput = {
      event_type: 'maintenance',
      status: 'pending',
      notes: 'AC check',
    };
    const payload = {
      id: 'evt-1',
      room_id: 'room-1',
      ...event,
      created_by: 'staff-1',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    };
    post.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.createRoomEvent('room-1', event);

    expect(post).toHaveBeenCalledWith('rooms/room-1/events', { json: event });
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(400, { error: 'Invalid event' })),
    });

    await expect(
      RoomsService.createRoomEvent('room-1', { event_type: 'maintenance', status: 'pending' }),
    ).rejects.toMatchObject({ message: 'Invalid event' });
  });
});

describe('RoomsService.getRoomDetailedStatus', () => {
  beforeEach(resetMocks);

  it('GETs rooms/<id>/detailed', async () => {
    const payload = {
      id: 'room-1',
      room_number: '101',
      room_type: 'Deluxe',
      status: 'available',
      available: true,
      recent_events: [],
    };
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getRoomDetailedStatus('room-1');

    expect(get).toHaveBeenCalledWith('rooms/room-1/detailed');
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    get.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(404, { error: 'Room not found' })),
    });

    await expect(RoomsService.getRoomDetailedStatus('room-1')).rejects.toMatchObject({
      message: 'Room not found',
      statusCode: 404,
    });
  });
});

describe('RoomsService.getRoomHistory', () => {
  beforeEach(() => {
    resetMocks();
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
  });

  it('GETs rooms/<id>/history with a timeout and retry config, returning the list', async () => {
    const payload = [
      { id: 'h-1', room_id: 'room-1', to_status: 'available', created_at: '2026-01-01T00:00:00Z' },
    ];
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getRoomHistory('room-1');

    expect(get).toHaveBeenCalledWith(
      'rooms/room-1/history',
      expect.objectContaining({
        timeout: 60000,
        retry: expect.objectContaining({ limit: 3, methods: ['get'] }),
      }),
    );
    expect(result).toEqual(payload);
  });

  it('wraps an HTTPError as an APIError using the backend message', async () => {
    get.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(500, { error: 'History fetch failed' })),
    });

    await expect(RoomsService.getRoomHistory('room-1')).rejects.toMatchObject({
      message: 'History fetch failed',
      statusCode: 500,
    });
  });

  it('reports cancellation as a request failure for AbortError', async () => {
    const abortError = new Error('aborted');
    abortError.name = 'AbortError';
    get.mockReturnValue({ json: () => Promise.reject(abortError) });

    await expect(RoomsService.getRoomHistory('room-1')).rejects.toMatchObject({
      message: 'Request failed.',
    });
  });

  it('reports a network-unreachable message when the error mentions "fetch"', async () => {
    get.mockReturnValue({ json: () => Promise.reject(new Error('Failed to fetch')) });

    await expect(RoomsService.getRoomHistory('room-1')).rejects.toMatchObject({
      message: 'We could not reach the server. Check your connection and try again.',
    });
  });

  it('reports a network-unreachable message when the error mentions "Load failed"', async () => {
    get.mockReturnValue({ json: () => Promise.reject(new Error('Load failed')) });

    await expect(RoomsService.getRoomHistory('room-1')).rejects.toMatchObject({
      message: 'We could not reach the server. Check your connection and try again.',
    });
  });

  it('falls back to a generic message for any other error', async () => {
    get.mockReturnValue({ json: () => Promise.reject(new Error('boom')) });

    await expect(RoomsService.getRoomHistory('room-1')).rejects.toMatchObject({
      message: 'Something went wrong. Please try again.',
    });
  });
});

describe('RoomsService.createRoom', () => {
  beforeEach(resetMocks);

  const roomData = {
    room_number: '202',
    room_type: 'Suite',
    room_type_id: 2,
    price_per_night: 250,
    max_occupancy: 4,
    floor: 2,
  };

  it('POSTs rooms with the room data as json', async () => {
    const payload = buildRoom({ room_number: '202' });
    post.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.createRoom(roomData);

    expect(post).toHaveBeenCalledWith('rooms', { json: roomData });
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(400, { error: 'Room number taken' })),
    });

    await expect(RoomsService.createRoom(roomData)).rejects.toMatchObject({
      message: 'Room number taken',
    });
  });
});

describe('RoomsService.deleteRoom', () => {
  beforeEach(resetMocks);

  it('DELETEs rooms/<id>', async () => {
    const payload = { success: true, message: 'Room deleted' };
    del.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.deleteRoom(7);

    expect(del).toHaveBeenCalledWith('rooms/7');
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    del.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(409, { error: 'Room has bookings' })),
    });

    await expect(RoomsService.deleteRoom(7)).rejects.toMatchObject({
      message: 'Room has bookings',
    });
  });
});

describe('RoomsService.getRoomTypes', () => {
  beforeEach(resetMocks);

  it('GETs room-types', async () => {
    const payload = [{ id: 1, name: 'Deluxe' }];
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getRoomTypes();

    expect(get).toHaveBeenCalledWith('room-types');
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    get.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(500, { error: 'Query failed' })),
    });

    await expect(RoomsService.getRoomTypes()).rejects.toMatchObject({
      message: 'Query failed',
    });
  });
});

describe('RoomsService.getAllRoomTypes', () => {
  beforeEach(resetMocks);

  it('GETs room-types/all', async () => {
    const payload = [{ id: 1, name: 'Deluxe' }];
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getAllRoomTypes();

    expect(get).toHaveBeenCalledWith('room-types/all');
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.getRoomType', () => {
  beforeEach(resetMocks);

  it('GETs room-types/<id>', async () => {
    const payload = { id: 3, name: 'Suite' };
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getRoomType(3);

    expect(get).toHaveBeenCalledWith('room-types/3');
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.createRoomType', () => {
  beforeEach(resetMocks);

  it('POSTs room-types with the input as json', async () => {
    const input: RoomTypeCreateInput = { name: 'Penthouse', code: 'PH', base_price: 500 };
    const payload = { id: 9, ...input };
    post.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.createRoomType(input);

    expect(post).toHaveBeenCalledWith('room-types', { json: input });
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.updateRoomType', () => {
  beforeEach(resetMocks);

  it('PATCHes room-types/<id> with the input as json', async () => {
    const input: RoomTypeUpdateInput = { name: 'Updated Suite' };
    const payload = { id: 3, name: 'Updated Suite' };
    patch.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.updateRoomType(3, input);

    expect(patch).toHaveBeenCalledWith('room-types/3', { json: input });
    expect(result).toEqual(payload);
  });

  it('sends the images array when provided', async () => {
    const input: RoomTypeUpdateInput = { images: ['/uploads/room-types/b.jpg'] };
    const payload = { id: 3, images: input.images };
    patch.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.updateRoomType(3, input);

    expect(patch).toHaveBeenCalledWith('room-types/3', { json: input });
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.uploadRoomTypeImage', () => {
  beforeEach(resetMocks);

  it('POSTs the file as multipart FormData to room-types/<id>/images', async () => {
    const payload = { id: 7, images: ['/uploads/room-types/x.jpg'] };
    post.mockReturnValue(mockJsonResponse(payload));
    const file = new File(['bytes'], 'room.jpg', { type: 'image/jpeg' });

    const result = await RoomsService.uploadRoomTypeImage(7, file);

    expect(post).toHaveBeenCalledTimes(1);
    const [url, options] = post.mock.calls[0];
    expect(url).toBe('room-types/7/images');
    expect(options.body).toBeInstanceOf(FormData);
    expect(options.body.get('file')).toBe(file);
    // ky must not send a JSON body; the browser fills the multipart boundary.
    expect(options.json).toBeUndefined();
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.deleteRoomType', () => {
  beforeEach(resetMocks);

  it('DELETEs room-types/<id>', async () => {
    const payload = { success: true, message: 'Room type deleted' };
    del.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.deleteRoomType(3);

    expect(del).toHaveBeenCalledWith('room-types/3');
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.getRoomReviews', () => {
  beforeEach(resetMocks);

  it('GETs rooms/<url-encoded room type>/reviews', async () => {
    const payload = [{ rating: 5, comment: 'Great stay' }];
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getRoomReviews('Deluxe Suite');

    expect(get).toHaveBeenCalledWith('rooms/Deluxe%20Suite/reviews');
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.formatRoomForDisplay', () => {
  it('formats a numeric price to a whole-dollar amount and marks it available', () => {
    const room = buildRoom({ price_per_night: 150, available: true });

    const result = RoomsService.formatRoomForDisplay(room);

    expect(result.displayPrice).toBe('$150/night');
    expect(result.availabilityText).toBe('Available');
  });

  it('passes through a string price unchanged and marks it booked', () => {
    const room = buildRoom({ price_per_night: '199.99', available: false });

    const result = RoomsService.formatRoomForDisplay(room);

    expect(result.displayPrice).toBe('$199.99/night');
    expect(result.availabilityText).toBe('Booked');
  });
});

describe('RoomsService.getAllRoomOccupancy', () => {
  beforeEach(resetMocks);

  it('GETs rooms/occupancy', async () => {
    const payload = [
      {
        room_id: 1,
        room_number: '101',
        current_adults: 2,
        current_children: 0,
        current_infants: 0,
        current_total_guests: 2,
        is_occupied: true,
      },
    ];
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getAllRoomOccupancy();

    expect(get).toHaveBeenCalledWith('rooms/occupancy');
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    get.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(500, { error: 'Occupancy query failed' })),
    });

    await expect(RoomsService.getAllRoomOccupancy()).rejects.toMatchObject({
      message: 'Occupancy query failed',
    });
  });
});

describe('RoomsService.getRoomOccupancy', () => {
  beforeEach(resetMocks);

  it('GETs rooms/<id>/occupancy', async () => {
    const payload = {
      room_id: 1,
      room_number: '101',
      current_adults: 1,
      current_children: 0,
      current_infants: 0,
      current_total_guests: 1,
      is_occupied: true,
    };
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getRoomOccupancy('room-1');

    expect(get).toHaveBeenCalledWith('rooms/room-1/occupancy');
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.getHotelOccupancySummary', () => {
  beforeEach(resetMocks);

  it('GETs rooms/occupancy/summary', async () => {
    const payload = {
      total_rooms: 10,
      occupied_rooms: 4,
      available_rooms: 6,
      total_adults: 8,
      total_children: 0,
      total_infants: 0,
      total_guests: 8,
      total_capacity: 20,
    };
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getHotelOccupancySummary();

    expect(get).toHaveBeenCalledWith('rooms/occupancy/summary');
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.getOccupancyByRoomType', () => {
  beforeEach(resetMocks);

  it('GETs rooms/occupancy/by-type', async () => {
    const payload = [{ total_rooms: 5, occupied_rooms: 2, total_guests: 4, total_capacity: 10 }];
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getOccupancyByRoomType();

    expect(get).toHaveBeenCalledWith('rooms/occupancy/by-type');
    expect(result).toEqual(payload);
  });
});

describe('RoomsService.getRoomsWithOccupancy', () => {
  beforeEach(resetMocks);

  it('GETs rooms/with-occupancy', async () => {
    const payload = [
      {
        ...buildRoom(),
        current_adults: 2,
        current_children: 0,
        current_infants: 0,
        current_total_guests: 2,
        is_occupied: true,
      },
    ];
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RoomsService.getRoomsWithOccupancy();

    expect(get).toHaveBeenCalledWith('rooms/with-occupancy');
    expect(result).toEqual(payload);
  });
});

describe('RoomsService Wave B bulk status, change history & amenities', () => {
  beforeEach(resetMocks);

  it('POSTs rooms/bulk-status and returns succeeded/failed', async () => {
    const resp = { status: 'available', succeeded: [1, 2], failed: [] };
    post.mockReturnValue(mockJsonResponse(resp));

    const result = await RoomsService.bulkRoomStatus({
      room_ids: [1, 2],
      status: 'available',
      notes: 'Cleaned batch',
    });

    expect(post).toHaveBeenCalledWith('rooms/bulk-status', {
      json: { room_ids: [1, 2], status: 'available', notes: 'Cleaned batch' },
    });
    expect(result).toEqual(resp);
  });

  it('GETs rooms/change-history with searchParams', async () => {
    const entries = [{ id: 10, booking_id: 99, booking_number: 'BK-99' }];
    get.mockReturnValue(mockJsonResponse(entries));

    const result = await RoomsService.getRoomChangeHistory({ room_id: 101 });

    expect(get).toHaveBeenCalledWith('rooms/change-history', { searchParams: { room_id: 101 } });
    expect(result).toEqual(entries);
  });

  it('lists, creates, updates, and deletes amenities', async () => {
    const amenity = { id: 3, name: 'Espresso Machine', category: 'in_room', icon: null, description: null, is_paid: false, price: null, is_active: true, created_at: 'x', updated_at: 'x' };
    get.mockReturnValue(mockJsonResponse([amenity]));
    post.mockReturnValue(mockJsonResponse(amenity));
    patch.mockReturnValue(mockJsonResponse(amenity));
    del.mockReturnValue(mockJsonResponse({ success: true }));

    expect(await RoomsService.listAmenities({ include_inactive: true, category: 'in_room' })).toEqual([amenity]);
    expect(get).toHaveBeenCalledWith('amenities', { searchParams: { include_inactive: true, category: 'in_room' } });

    expect(await RoomsService.createAmenity({ name: 'Espresso Machine', category: 'in_room' })).toEqual(amenity);
    expect(post).toHaveBeenCalledWith('amenities', { json: { name: 'Espresso Machine', category: 'in_room' } });

    expect(await RoomsService.updateAmenity(3, { is_paid: true, price: 15 })).toEqual(amenity);
    expect(patch).toHaveBeenCalledWith('amenities/3', { json: { is_paid: true, price: 15 } });

    await RoomsService.deleteAmenity(3);
    expect(del).toHaveBeenCalledWith('amenities/3');
  });

  it('gets and replaces room-type and room amenities', async () => {
    get.mockReturnValue(mockJsonResponse([]));
    put.mockReturnValue(mockJsonResponse([]));

    await RoomsService.getRoomTypeAmenities(2);
    expect(get).toHaveBeenCalledWith('room-types/2/amenities');

    await RoomsService.replaceRoomTypeAmenities(2, [{ amenity_id: 3, is_complimentary: true }]);
    expect(put).toHaveBeenCalledWith('room-types/2/amenities', {
      json: { amenities: [{ amenity_id: 3, is_complimentary: true }] },
    });

    const roomAmenities = { room_id: 101, room_type_id: 2, base_amenities: [], room_overrides: [], effective_amenities: [] };
    get.mockReturnValue(mockJsonResponse(roomAmenities));
    put.mockReturnValue(mockJsonResponse(roomAmenities));

    expect(await RoomsService.getRoomAmenities(101)).toEqual(roomAmenities);
    expect(get).toHaveBeenCalledWith('rooms/101/amenities');

    await RoomsService.replaceRoomAmenities(101, [{ amenity_id: 3, is_complimentary: false, notes: 'VIP only' }]);
    expect(put).toHaveBeenCalledWith('rooms/101/amenities', {
      json: { amenities: [{ amenity_id: 3, is_complimentary: false, notes: 'VIP only' }] },
    });
  });
});
