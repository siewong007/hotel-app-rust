import { HTTPError } from 'ky';
import { t } from '../i18n';
import { api, APIError, toApiError } from './client';
import type {
  RoomBlockWithDetails,
  CreateRoomBlockInput,
  ListRoomBlocksQuery,
} from '../types/room.types';
export type {
  RoomBlockType,
  RoomBlockStatus,
  RoomBlockWithDetails,
  CreateRoomBlockInput,
  ListRoomBlocksQuery,
} from '../types/room.types';
import {
  Room,
  RoomType,
  RoomTypeCreateInput,
  RoomTypeUpdateInput,
  SearchQuery,
  RoomWithDisplay,
  RoomEvent,
  RoomEventInput,
  RoomStatusSyncResult,
  RoomStatusUpdateInput,
  RoomDetailedStatus,
  RoomHistory,
  RoomCurrentOccupancy,
  HotelOccupancySummary,
  OccupancyByRoomType,
  RoomWithOccupancy,
} from '../types';
import { withRetry } from '../utils/retry';
import { grpcEnabled } from './grpc/flags';
import * as grpcRooms from './grpc/rooms';

export interface RoomExtended extends Omit<Room, 'floor'> {
  floor?: number;
  building?: string | null;
  wing?: string | null;
  bed_override?: string | null;
  is_accessible?: boolean | null;
  has_view?: boolean | null;
  view_type?: string | null;
  connecting_room_id?: number | null;
  last_cleaned_at?: string | null;
  last_inspected_at?: string | null;
  status_notes?: string;
  custom_price?: number | string | null;
  is_active?: boolean | null;
}

export interface RoomWithRating extends RoomExtended {
  average_rating?: number;
  review_count?: number;
  maintenance_start_date?: string;
  maintenance_end_date?: string;
  cleaning_start_date?: string;
  cleaning_end_date?: string;
  reserved_start_date?: string;
  reserved_end_date?: string;
}

export interface RoomCreateInput {
  room_number: string;
  room_type: string;
  room_type_id?: number;
  price_per_night: number;
  custom_price?: number;
  description?: string;
  max_occupancy: number;
  floor?: number;
  building?: string;
  wing?: string;
  bed_override?: string;
  is_accessible?: boolean;
  is_smoking?: boolean;
  has_view?: boolean;
  view_type?: string;
  connecting_room_id?: number;
  notes?: string;
  status?: string;
}

export interface RoomUpdateInput {
  room_number?: string;
  room_type?: string;
  room_type_id?: number;
  price_per_night?: number | string;
  custom_price?: number | null;
  available?: boolean;
  status?: string;
  description?: string;
  max_occupancy?: number;
  notes?: string;
  is_smoking?: boolean;
  floor?: number | null;
  building?: string | null;
  wing?: string | null;
  bed_override?: string | null;
  is_accessible?: boolean;
  has_view?: boolean;
  view_type?: string | null;
  connecting_room_id?: number | null;
  clear_connecting_room?: boolean;
  status_notes?: string;
  is_active?: boolean;
}

export interface RoomDetailedStatusExtended extends RoomDetailedStatus {
  floor?: number | null;
  building?: string | null;
  wing?: string | null;
  bed_override?: string | null;
  is_accessible?: boolean | null;
  has_view?: boolean | null;
  view_type?: string | null;
  connecting_room_id?: number | null;
  last_cleaned_at?: string | null;
  last_inspected_at?: string | null;
  custom_price?: number | string | null;
  is_active?: boolean | null;
  is_smoking?: boolean | null;
}

export interface RoomTypeExtended extends RoomType {
  keycard_deposit_amount?: number | string;
  service_charge_percentage?: number | string;
  size_sqm?: number | string | null;
  size_sqft?: number | string | null;
  floor_range?: string | null;
  features?: string[] | Record<string, unknown> | null;
  image_captions?: Record<string, string>;
}

export interface RoomTypeCreateExtendedInput extends RoomTypeCreateInput {
  keycard_deposit_amount?: number;
  service_charge_percentage?: number;
  size_sqm?: number;
  size_sqft?: number;
  floor_range?: string;
  features?: string[];
  image_captions?: Record<string, string>;
}

export interface RoomTypeUpdateExtendedInput extends RoomTypeUpdateInput {
  keycard_deposit_amount?: number;
  service_charge_percentage?: number;
  size_sqm?: number;
  size_sqft?: number;
  floor_range?: string;
  features?: string[];
  image_captions?: Record<string, string>;
}

export interface Amenity {
  id: number;
  name: string;
  category: string;
  icon: string | null;
  description: string | null;
  is_paid: boolean;
  price: number | string | null;
  is_active: boolean;
  created_at: string;
}

export interface AmenityCreateInput {
  name: string;
  category: string;
  icon?: string;
  description?: string;
  is_paid?: boolean;
  price?: number;
  is_active?: boolean;
}

export interface AmenityUpdateInput {
  name?: string;
  category?: string;
  icon?: string;
  description?: string;
  is_paid?: boolean;
  price?: number;
  is_active?: boolean;
}

export interface RoomTypeAmenity {
  amenity_id: number;
  name: string;
  category: string;
  icon: string | null;
  description: string | null;
  is_paid: boolean;
  price: number | string | null;
  is_active: boolean;
  is_complimentary: boolean;
}

export interface RoomTypeAmenityItemInput {
  amenity_id: number;
  is_complimentary: boolean;
}

export interface RoomAmenityOverride {
  amenity_id: number;
  name: string;
  category: string;
  icon: string | null;
  description: string | null;
  is_paid: boolean;
  price: number | string | null;
  is_active: boolean;
  is_complimentary: boolean;
  notes: string | null;
  created_at: string;
}

export interface EffectiveRoomAmenity {
  amenity_id: number;
  name: string;
  category: string;
  icon: string | null;
  description: string | null;
  is_paid: boolean;
  price: number | string | null;
  is_active: boolean;
  is_complimentary: boolean;
  notes: string | null;
  source: string;
  inherited_from_room_type: boolean;
  has_room_override: boolean;
}

export interface RoomAmenitiesResponse {
  room_id: number;
  room_type_id: number;
  base_amenities: RoomTypeAmenity[];
  room_overrides: RoomAmenityOverride[];
  effective_amenities: EffectiveRoomAmenity[];
}

export interface RoomAmenityItemInput {
  amenity_id: number;
  is_complimentary: boolean;
  notes?: string;
}

export interface BulkRoomStatusInput {
  room_ids: number[];
  status: string;
  notes?: string;
  reason?: string;
}

export interface BulkRoomStatusFailure {
  room_id: number;
  error: string;
}

export interface BulkRoomStatusResult {
  status: string;
  succeeded: number[];
  failed: BulkRoomStatusFailure[];
}

export interface RoomHistoryExtended extends RoomHistory {
  changed_by_username?: string | null;
  changed_at?: string;
}

export interface RoomChangeHistoryEntry {
  id: number;
  booking_id: number;
  booking_number: string | null;
  from_room: { id: number | null; room_number: string | null; room_type: string | null };
  to_room: { id: number | null; room_number: string | null; room_type: string | null };
  guest: { id: number | null; name: string | null };
  reason: string | null;
  changed_by: { id: number | null; name: string | null };
  changed_at: string;
}

export class RoomsService {
  static async getAllRooms(): Promise<RoomWithRating[]> {
    if (grpcEnabled('rooms')) {
      return (await grpcRooms.getAllRooms()) as RoomWithRating[];
    }
    return await withRetry(
      () => api.get('rooms').json<RoomWithRating[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async searchRooms(roomType?: string, maxPrice?: number): Promise<Room[]> {
    if (grpcEnabled('rooms')) {
      return await grpcRooms.searchRooms(roomType, maxPrice);
    }
    const params: SearchQuery = {};
    if (roomType) params.room_type = roomType;
    if (maxPrice) params.max_price = maxPrice;

    return await withRetry(
      () => api.get('rooms/available', { searchParams: params }).json<Room[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async getAvailableRoomsForDates(checkInDate: string, checkOutDate: string, excludeBookingId?: number): Promise<Room[]> {
    if (grpcEnabled('rooms')) {
      return await grpcRooms.getAvailableRoomsForDates(checkInDate, checkOutDate, excludeBookingId);
    }
    const params: SearchQuery = {
      check_in_date: checkInDate,
      check_out_date: checkOutDate,
    };
    if (excludeBookingId) {
      params.exclude_booking_id = excludeBookingId;
    }

    return await withRetry(
      () => api.get('rooms/available', { searchParams: params }).json<Room[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async updateRoom(id: string | number, data: RoomUpdateInput): Promise<RoomExtended> {
    try {
      if (grpcEnabled('rooms')) {
        return (await grpcRooms.updateRoom(id, data as Partial<Room>)) as RoomExtended;
      }
      return await api.patch(`rooms/${id}`, { json: data }).json<RoomExtended>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async updateRoomStatus(id: string | number, data: RoomStatusUpdateInput): Promise<Room> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.updateRoomStatus(id, data);
      }
      return await api.put(`rooms/${id}/status`, { json: data }).json<Room>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async endMaintenance(roomId: string | number): Promise<Room> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.endMaintenance(roomId);
      }
      return await api.post(`rooms/${roomId}/end-maintenance`).json<Room>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async syncRoomStatuses(): Promise<RoomStatusSyncResult> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.syncRoomStatuses();
      }
      return await api.post('rooms/sync-statuses').json<RoomStatusSyncResult>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  // Single transactional call: reassigns the booking, marks the old room
  // dirty and the new room occupied, and writes room_changes/history rows.
  static async executeRoomChange(
    roomId: string | number,
    targetRoomId: string,
    options?: { roomRateOverride?: number; reason?: string },
  ): Promise<any> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.executeRoomChange(roomId, targetRoomId, options);
      }
      return await api.post(`rooms/${roomId}/execute-change`, {
        json: {
          target_room_id: parseInt(targetRoomId, 10),
          ...(options?.roomRateOverride != null ? { room_rate_override: options.roomRateOverride } : {}),
          ...(options?.reason ? { reason: options.reason } : {}),
        }
      }).json();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async createRoomEvent(roomId: string | number, event: RoomEventInput): Promise<RoomEvent> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.createRoomEvent(roomId, event);
      }
      return await api.post(`rooms/${roomId}/events`, { json: event }).json<RoomEvent>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getRoomDetailedStatus(roomId: string | number): Promise<RoomDetailedStatusExtended> {
    try {
      if (grpcEnabled('rooms')) {
        return (await grpcRooms.getRoomDetailedStatus(roomId)) as RoomDetailedStatusExtended;
      }
      return await api.get(`rooms/${roomId}/detailed`).json<RoomDetailedStatusExtended>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getRoomHistory(roomId: string | number): Promise<RoomHistoryExtended[]> {
    if (grpcEnabled('rooms')) {
      return (await grpcRooms.getRoomHistory(roomId)) as RoomHistoryExtended[];
    }
    const url = `rooms/${roomId}/history`;
    try {
      const response = await api.get(url, {
        timeout: 60000,
        retry: {
          limit: 3,
          methods: ['get'],
          statusCodes: [408, 413, 500, 502, 503, 504],
          backoffLimit: 3000
        }
      }).json<RoomHistoryExtended[]>();
      return response;
    } catch (error) {
      console.error('[API] Room history failed:', error);
      if (error instanceof HTTPError) {
        throw toApiError(error, t('generic', undefined, 'errors'));
      }
      if (error instanceof Error && error.name === 'AbortError') {
        throw new APIError(t('status.requestFailed', undefined, 'errors'));
      }
      if (error instanceof Error && (error.message.includes('fetch') || error.message.includes('Load failed'))) {
        throw new APIError(t('network', undefined, 'errors'));
      }
      throw new APIError(t('generic', undefined, 'errors'));
    }
  }

  static async getRoomChangeHistory(params?: {
    room_id?: number | string;
    booking_id?: number | string;
    guest_id?: number | string;
    limit?: number;
  }): Promise<RoomChangeHistoryEntry[]> {
    try {
      const searchParams: Record<string, string | number> = {};
      if (params?.room_id !== undefined) searchParams.room_id = params.room_id;
      if (params?.booking_id !== undefined) searchParams.booking_id = params.booking_id;
      if (params?.guest_id !== undefined) searchParams.guest_id = params.guest_id;
      if (params?.limit !== undefined) searchParams.limit = params.limit;
      return await api
        .get('rooms/change-history', { searchParams })
        .json<RoomChangeHistoryEntry[]>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async createRoom(roomData: RoomCreateInput): Promise<RoomExtended> {
    try {
      if (grpcEnabled('rooms')) {
        return (await grpcRooms.createRoom(roomData as Parameters<typeof grpcRooms.createRoom>[0])) as RoomExtended;
      }
      return await api.post('rooms', { json: roomData }).json<RoomExtended>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async deleteRoom(roomId: number): Promise<{ success: boolean; message: string }> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.deleteRoom(roomId);
      }
      return await api.delete(`rooms/${roomId}`).json<{ success: boolean; message: string }>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getRoomTypes(): Promise<RoomTypeExtended[]> {
    try {
      if (grpcEnabled('rooms')) {
        return (await grpcRooms.getRoomTypes()) as RoomTypeExtended[];
      }
      return await api.get('room-types').json<RoomTypeExtended[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getAllRoomTypes(): Promise<RoomTypeExtended[]> {
    try {
      if (grpcEnabled('rooms')) {
        return (await grpcRooms.getAllRoomTypes()) as RoomTypeExtended[];
      }
      return await api.get('room-types/all').json<RoomTypeExtended[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getRoomType(id: number): Promise<RoomTypeExtended> {
    try {
      if (grpcEnabled('rooms')) {
        return (await grpcRooms.getRoomType(id)) as RoomTypeExtended;
      }
      return await api.get(`room-types/${id}`).json<RoomTypeExtended>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async createRoomType(data: RoomTypeCreateExtendedInput): Promise<RoomTypeExtended> {
    try {
      if (grpcEnabled('rooms')) {
        return (await grpcRooms.createRoomType(data)) as RoomTypeExtended;
      }
      return await api.post('room-types', { json: data }).json<RoomTypeExtended>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async updateRoomType(id: number, data: RoomTypeUpdateExtendedInput): Promise<RoomTypeExtended> {
    try {
      if (grpcEnabled('rooms')) {
        return (await grpcRooms.updateRoomType(id, data)) as RoomTypeExtended;
      }
      return await api.patch(`room-types/${id}`, { json: data }).json<RoomTypeExtended>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  /** Staff photo upload: stores the file and appends its URL to the type's images. */
  static async uploadRoomTypeImage(id: number, file: File): Promise<RoomTypeExtended> {
    const formData = new FormData();
    formData.append('file', file);
    try {
      return await api.post(`room-types/${id}/images`, { body: formData }).json<RoomTypeExtended>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async deleteRoomType(id: number): Promise<{ success: boolean; message: string }> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.deleteRoomType(id);
      }
      return await api.delete(`room-types/${id}`).json<{ success: boolean; message: string }>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getRoomReviews(roomType: string): Promise<any[]> {
    if (grpcEnabled('rooms')) {
      return await grpcRooms.getRoomReviews(roomType);
    }
    return await api.get(`rooms/${encodeURIComponent(roomType)}/reviews`).json<any[]>();
  }

  static formatRoomForDisplay(room: Room): RoomWithDisplay {
    return {
      ...room,
      displayPrice: `$${typeof room.price_per_night === 'number' ? room.price_per_night.toFixed(0) : room.price_per_night}/night`,
      availabilityText: room.available ? t('status:room.available') : t('status:room.booked'),
    };
  }

  // ==================== OCCUPANCY METHODS ====================
  // Automatic occupancy derived from bookings - no manual input required

  /** Get all rooms with their current occupancy status */
  static async getAllRoomOccupancy(): Promise<RoomCurrentOccupancy[]> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.getAllRoomOccupancy();
      }
      return await api.get('rooms/occupancy').json<RoomCurrentOccupancy[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  /** Get occupancy for a specific room */
  static async getRoomOccupancy(roomId: string | number): Promise<RoomCurrentOccupancy> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.getRoomOccupancy(roomId);
      }
      return await api.get(`rooms/${roomId}/occupancy`).json<RoomCurrentOccupancy>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  /** Get hotel-wide occupancy summary */
  static async getHotelOccupancySummary(): Promise<HotelOccupancySummary> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.getHotelOccupancySummary();
      }
      return await api.get('rooms/occupancy/summary').json<HotelOccupancySummary>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  /** Get occupancy breakdown by room type */
  static async getOccupancyByRoomType(): Promise<OccupancyByRoomType[]> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.getOccupancyByRoomType();
      }
      return await api.get('rooms/occupancy/by-type').json<OccupancyByRoomType[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  /** Get rooms with their occupancy combined */
  static async getRoomsWithOccupancy(): Promise<RoomWithOccupancy[]> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.getRoomsWithOccupancy();
      }
      return await api.get('rooms/with-occupancy').json<RoomWithOccupancy[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  // ==================== ROOM BLOCKS (OOO / OOS / HOLDS) ====================

  static async listRoomBlocks(query?: ListRoomBlocksQuery): Promise<RoomBlockWithDetails[]> {
    try {
      const searchParams: Record<string, string | number> = {};
      if (query?.room_id !== undefined) searchParams.room_id = query.room_id;
      if (query?.status) searchParams.status = query.status;
      if (query?.block_type) searchParams.block_type = query.block_type;
      if (query?.from_date) searchParams.from_date = query.from_date;
      if (query?.to_date) searchParams.to_date = query.to_date;
      return await api.get('rooms/blocks', { searchParams }).json<RoomBlockWithDetails[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async createRoomBlock(input: CreateRoomBlockInput): Promise<RoomBlockWithDetails> {
    try {
      return await api.post('rooms/blocks', { json: input }).json<RoomBlockWithDetails>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async releaseRoomBlock(blockId: number): Promise<RoomBlockWithDetails> {
    try {
      return await api.post(`rooms/blocks/${blockId}/release`).json<RoomBlockWithDetails>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async deleteRoomBlock(
    blockId: number,
  ): Promise<{ success: boolean; id: number; message: string }> {
    try {
      return await api
        .delete(`rooms/blocks/${blockId}`)
        .json<{ success: boolean; id: number; message: string }>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  // ==================== BULK STATUS & AMENITIES ====================

  static async bulkRoomStatus(input: BulkRoomStatusInput): Promise<BulkRoomStatusResult> {
    try {
      return await api.post('rooms/bulk-status', { json: input }).json<BulkRoomStatusResult>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async listAmenities(params?: {
    include_inactive?: boolean;
    category?: string;
  }): Promise<Amenity[]> {
    try {
      const searchParams: Record<string, string | boolean> = {};
      if (params?.include_inactive !== undefined) {
        searchParams.include_inactive = params.include_inactive;
      }
      if (params?.category) {
        searchParams.category = params.category;
      }
      return await api.get('amenities', { searchParams }).json<Amenity[]>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async createAmenity(input: AmenityCreateInput): Promise<Amenity> {
    try {
      return await api.post('amenities', { json: input }).json<Amenity>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async updateAmenity(id: number, input: AmenityUpdateInput): Promise<Amenity> {
    try {
      return await api.patch(`amenities/${id}`, { json: input }).json<Amenity>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async deleteAmenity(id: number): Promise<{ success?: boolean; message?: string }> {
    try {
      return await api
        .delete(`amenities/${id}`)
        .json<{ success?: boolean; message?: string }>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getRoomTypeAmenities(roomTypeId: number): Promise<RoomTypeAmenity[]> {
    try {
      return await api.get(`room-types/${roomTypeId}/amenities`).json<RoomTypeAmenity[]>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async replaceRoomTypeAmenities(
    roomTypeId: number,
    amenities: RoomTypeAmenityItemInput[],
  ): Promise<RoomTypeAmenity[]> {
    try {
      return await api
        .put(`room-types/${roomTypeId}/amenities`, { json: { amenities } })
        .json<RoomTypeAmenity[]>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getRoomAmenities(roomId: string | number): Promise<RoomAmenitiesResponse> {
    try {
      return await api.get(`rooms/${roomId}/amenities`).json<RoomAmenitiesResponse>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async replaceRoomAmenities(
    roomId: string | number,
    amenities: RoomAmenityItemInput[],
  ): Promise<RoomAmenitiesResponse> {
    try {
      return await api
        .put(`rooms/${roomId}/amenities`, { json: { amenities } })
        .json<RoomAmenitiesResponse>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }
}
