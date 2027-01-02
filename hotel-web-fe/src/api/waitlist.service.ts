import { api, toApiError } from './client';
import { t } from '../i18n';

export type WaitlistStatus = 'waiting' | 'notified' | 'converted' | 'expired' | 'cancelled';

export interface WaitlistEntry {
  id: number;
  guest_id: number | null;
  guest_name: string;
  guest_email: string | null;
  guest_phone: string | null;
  room_type_id: number;
  room_type_name: string | null;
  room_type_code: string | null;
  check_in_date: string;
  check_out_date: string;
  adults: number;
  children: number;
  max_rate: string | number | null;
  priority: number;
  status: WaitlistStatus | string;
  notes: string | null;
  converted_booking_id: number | null;
  notified_at: string | null;
  created_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface WaitlistMatch extends WaitlistEntry {
  available_rooms: number;
}

export interface WaitlistListQuery {
  status?: string;
  room_type_id?: number;
  check_in_from?: string;
  check_in_to?: string;
  search?: string;
}

export interface CreateWaitlistRequest {
  guest_id?: number | null;
  guest_name: string;
  guest_email?: string | null;
  guest_phone?: string | null;
  room_type_id: number;
  check_in_date: string;
  check_out_date: string;
  adults?: number;
  children?: number;
  max_rate?: string | number | null;
  priority?: number;
  notes?: string | null;
}

export interface UpdateWaitlistRequest {
  guest_name?: string;
  guest_email?: string | null;
  guest_phone?: string | null;
  room_type_id?: number;
  check_in_date?: string;
  check_out_date?: string;
  adults?: number;
  children?: number;
  max_rate?: string | number | null;
  priority?: number;
  status?: WaitlistStatus | string;
  notes?: string | null;
}

export interface NotifyWaitlistRequest {
  notes?: string | null;
}

export interface ConvertWaitlistRequest {
  converted_booking_id?: number | null;
}

function cleanParams(query: WaitlistListQuery): Record<string, string> {
  const params: Record<string, string> = {};
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== '') {
      params[key] = String(value);
    }
  }
  return params;
}

export class WaitlistService {
  static async listEntries(query: WaitlistListQuery = {}): Promise<WaitlistEntry[]> {
    try {
      return await api.get('waitlist', { searchParams: cleanParams(query) }).json<WaitlistEntry[]>();
    } catch (error) {
      throw toApiError(error, t('waitlist.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async getMatches(): Promise<WaitlistMatch[]> {
    try {
      return await api.get('waitlist/matches').json<WaitlistMatch[]>();
    } catch (error) {
      throw toApiError(error, t('waitlist.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async getEntry(id: number): Promise<WaitlistEntry> {
    try {
      return await api.get(`waitlist/${id}`).json<WaitlistEntry>();
    } catch (error) {
      throw toApiError(error, t('waitlist.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async createEntry(input: CreateWaitlistRequest): Promise<WaitlistEntry> {
    try {
      return await api.post('waitlist', { json: input }).json<WaitlistEntry>();
    } catch (error) {
      throw toApiError(error, t('waitlist.errors.saveFailed', undefined, 'operations'));
    }
  }

  static async updateEntry(id: number, input: UpdateWaitlistRequest): Promise<WaitlistEntry> {
    try {
      return await api.patch(`waitlist/${id}`, { json: input }).json<WaitlistEntry>();
    } catch (error) {
      throw toApiError(error, t('waitlist.errors.saveFailed', undefined, 'operations'));
    }
  }

  static async deleteEntry(id: number): Promise<{ deleted: boolean }> {
    try {
      return await api.delete(`waitlist/${id}`).json<{ deleted: boolean }>();
    } catch (error) {
      throw toApiError(error, t('waitlist.errors.deleteFailed', undefined, 'operations'));
    }
  }

  static async notifyEntry(id: number, input: NotifyWaitlistRequest = {}): Promise<WaitlistEntry> {
    try {
      return await api.post(`waitlist/${id}/notify`, { json: input }).json<WaitlistEntry>();
    } catch (error) {
      throw toApiError(error, t('waitlist.errors.actionFailed', undefined, 'operations'));
    }
  }

  static async convertEntry(id: number, input: ConvertWaitlistRequest = {}): Promise<WaitlistEntry> {
    try {
      return await api.post(`waitlist/${id}/convert`, { json: input }).json<WaitlistEntry>();
    } catch (error) {
      throw toApiError(error, t('waitlist.errors.actionFailed', undefined, 'operations'));
    }
  }
}
