import { api, toApiError } from './client';
import { t } from '../i18n';

export type LostAndFoundStatus = 'stored' | 'matched' | 'claimed' | 'shipped' | 'disposed';

export interface LostAndFoundItem {
  id: number;
  item_code: string;
  title: string;
  category: string;
  description: string | null;
  found_location: string;
  room_id: number | null;
  room_number: string | null;
  booking_id: number | null;
  booking_number: string | null;
  guest_id: number | null;
  guest_name: string | null;
  found_date: string;
  found_by_name: string | null;
  storage_location: string | null;
  status: LostAndFoundStatus | string;
  claimed_by_name: string | null;
  claimed_id_number: string | null;
  claimed_at: string | null;
  shipping_tracking: string | null;
  disposal_notes: string | null;
  disposed_at: string | null;
  photo_url: string | null;
  notes: string | null;
  created_by: number | null;
  updated_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface ListLostAndFoundQuery {
  status?: string;
  category?: string;
  room_id?: number;
  booking_id?: number;
  guest_id?: number;
  from_date?: string;
  to_date?: string;
  search?: string;
  page?: number;
  page_size?: number;
}

export interface LostAndFoundListResponse {
  items: LostAndFoundItem[];
  total: number;
  page: number;
  page_size: number;
}

export interface LostAndFoundSummary {
  total: number;
  stored: number;
  matched: number;
  claimed: number;
  shipped: number;
  disposed: number;
  active_unclaimed: number;
  older_than_30_days: number;
}

export interface CreateLostAndFoundRequest {
  title: string;
  category: string;
  description?: string | null;
  found_location: string;
  room_id?: number | null;
  booking_id?: number | null;
  guest_id?: number | null;
  found_date?: string;
  found_by_name?: string | null;
  storage_location?: string | null;
  status?: LostAndFoundStatus | string;
  photo_url?: string | null;
  notes?: string | null;
}

export interface UpdateLostAndFoundRequest {
  title?: string;
  category?: string;
  description?: string | null;
  found_location?: string;
  room_id?: number | null;
  booking_id?: number | null;
  guest_id?: number | null;
  found_date?: string;
  found_by_name?: string | null;
  storage_location?: string | null;
  status?: LostAndFoundStatus | string;
  photo_url?: string | null;
  notes?: string | null;
  clear_room?: boolean;
  clear_booking?: boolean;
  clear_guest?: boolean;
}

export interface ClaimLostAndFoundRequest {
  claimed_by_name: string;
  claimed_id_number?: string | null;
  notes?: string | null;
}

export interface ShipLostAndFoundRequest {
  shipping_tracking: string;
  claimed_by_name?: string | null;
  notes?: string | null;
}

export interface DisposeLostAndFoundRequest {
  disposal_notes?: string | null;
}

function cleanParams(query: ListLostAndFoundQuery): Record<string, string> {
  const params: Record<string, string> = {};
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== '') {
      params[key] = String(value);
    }
  }
  return params;
}

export class LostAndFoundService {
  static async listItems(query: ListLostAndFoundQuery = {}): Promise<LostAndFoundListResponse> {
    try {
      return await api
        .get('lost-and-found', { searchParams: cleanParams(query) })
        .json<LostAndFoundListResponse>();
    } catch (error) {
      throw toApiError(error, t('lostAndFound.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async getSummary(): Promise<LostAndFoundSummary> {
    try {
      return await api.get('lost-and-found/summary').json<LostAndFoundSummary>();
    } catch (error) {
      throw toApiError(error, t('lostAndFound.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async getItem(id: number): Promise<LostAndFoundItem> {
    try {
      return await api.get(`lost-and-found/${id}`).json<LostAndFoundItem>();
    } catch (error) {
      throw toApiError(error, t('lostAndFound.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async createItem(input: CreateLostAndFoundRequest): Promise<LostAndFoundItem> {
    try {
      return await api.post('lost-and-found', { json: input }).json<LostAndFoundItem>();
    } catch (error) {
      throw toApiError(error, t('lostAndFound.errors.saveFailed', undefined, 'operations'));
    }
  }

  static async updateItem(id: number, input: UpdateLostAndFoundRequest): Promise<LostAndFoundItem> {
    try {
      return await api.patch(`lost-and-found/${id}`, { json: input }).json<LostAndFoundItem>();
    } catch (error) {
      throw toApiError(error, t('lostAndFound.errors.saveFailed', undefined, 'operations'));
    }
  }

  static async claimItem(id: number, input: ClaimLostAndFoundRequest): Promise<LostAndFoundItem> {
    try {
      return await api.post(`lost-and-found/${id}/claim`, { json: input }).json<LostAndFoundItem>();
    } catch (error) {
      throw toApiError(error, t('lostAndFound.errors.actionFailed', undefined, 'operations'));
    }
  }

  static async shipItem(id: number, input: ShipLostAndFoundRequest): Promise<LostAndFoundItem> {
    try {
      return await api.post(`lost-and-found/${id}/ship`, { json: input }).json<LostAndFoundItem>();
    } catch (error) {
      throw toApiError(error, t('lostAndFound.errors.actionFailed', undefined, 'operations'));
    }
  }

  static async disposeItem(id: number, input: DisposeLostAndFoundRequest = {}): Promise<LostAndFoundItem> {
    try {
      return await api.post(`lost-and-found/${id}/dispose`, { json: input }).json<LostAndFoundItem>();
    } catch (error) {
      throw toApiError(error, t('lostAndFound.errors.actionFailed', undefined, 'operations'));
    }
  }

  static async deleteItem(id: number): Promise<{ success: boolean; message?: string }> {
    try {
      return await api.delete(`lost-and-found/${id}`).json<{ success: boolean; message?: string }>();
    } catch (error) {
      throw toApiError(error, t('lostAndFound.errors.deleteFailed', undefined, 'operations'));
    }
  }
}
