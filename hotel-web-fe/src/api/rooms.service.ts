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

export class RoomsService {
  static async getAllRooms(): Promise<Room[]> {
    if (grpcEnabled('rooms')) {
      return await grpcRooms.getAllRooms();
    }
    return await withRetry(
      () => api.get('rooms').json<Room[]>(),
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

  static async updateRoom(id: string | number, data: Partial<Room>): Promise<Room> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.updateRoom(id, data);
      }
      return await api.patch(`rooms/${id}`, { json: data }).json<Room>();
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

  static async getRoomDetailedStatus(roomId: string | number): Promise<RoomDetailedStatus> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.getRoomDetailedStatus(roomId);
      }
      return await api.get(`rooms/${roomId}/detailed`).json<RoomDetailedStatus>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getRoomHistory(roomId: string | number): Promise<RoomHistory[]> {
    if (grpcEnabled('rooms')) {
      return await grpcRooms.getRoomHistory(roomId);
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
      }).json<RoomHistory[]>();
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

  static async createRoom(roomData: {
    room_number: string;
    room_type: string;
    room_type_id: number;
    price_per_night: number;
    max_occupancy: number;
    floor: number;
    building?: string;
    custom_price?: number;
    is_accessible?: boolean;
    is_smoking?: boolean;
  }): Promise<Room> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.createRoom(roomData);
      }
      return await api.post('rooms', { json: roomData }).json<Room>();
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

  static async getRoomTypes(): Promise<RoomType[]> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.getRoomTypes();
      }
      return await api.get('room-types').json<RoomType[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getAllRoomTypes(): Promise<RoomType[]> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.getAllRoomTypes();
      }
      return await api.get('room-types/all').json<RoomType[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getRoomType(id: number): Promise<RoomType> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.getRoomType(id);
      }
      return await api.get(`room-types/${id}`).json<RoomType>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async createRoomType(data: RoomTypeCreateInput): Promise<RoomType> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.createRoomType(data);
      }
      return await api.post('room-types', { json: data }).json<RoomType>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async updateRoomType(id: number, data: RoomTypeUpdateInput): Promise<RoomType> {
    try {
      if (grpcEnabled('rooms')) {
        return await grpcRooms.updateRoomType(id, data);
      }
      return await api.patch(`room-types/${id}`, { json: data }).json<RoomType>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  /** Staff photo upload: stores the file and appends its URL to the type's images. */
  static async uploadRoomTypeImage(id: number, file: File): Promise<RoomType> {
    const formData = new FormData();
    formData.append('file', file);
    try {
      return await api.post(`room-types/${id}/images`, { body: formData }).json<RoomType>();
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
}
