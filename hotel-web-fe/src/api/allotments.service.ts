import { api, toApiError } from './client';
import { t } from '../i18n';

export type AllotmentStatus = 'active' | 'released' | 'cancelled' | 'completed';

export interface RoomAllotment {
  id: number;
  allotment_code: string;
  name: string;
  company_id: number | null;
  company_name: string | null;
  room_type_id: number;
  room_type_name: string | null;
  room_type_code: string | null;
  start_date: string;
  end_date: string;
  rooms_blocked: number;
  rooms_picked_up: number;
  rooms_remaining: number;
  cutoff_date: string;
  negotiated_rate: string | number | null;
  status: AllotmentStatus | string;
  contact_name: string | null;
  contact_email: string | null;
  notes: string | null;
  created_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface AllotmentSummary {
  total_allotments: number;
  active_allotments: number;
  released_allotments: number;
  total_rooms_blocked: number;
  total_rooms_picked_up: number;
  total_rooms_remaining: number;
  upcoming_cutoffs: number;
}

export interface AllotmentListQuery {
  status?: string;
  company_id?: number;
  room_type_id?: number;
  search?: string;
}

export interface CreateAllotmentRequest {
  allotment_code?: string | null;
  name: string;
  company_id?: number | null;
  room_type_id: number;
  start_date: string;
  end_date: string;
  rooms_blocked: number;
  cutoff_date?: string | null;
  negotiated_rate?: string | number | null;
  contact_name?: string | null;
  contact_email?: string | null;
  notes?: string | null;
}

export interface UpdateAllotmentRequest {
  name?: string;
  company_id?: number | null;
  room_type_id?: number;
  start_date?: string;
  end_date?: string;
  rooms_blocked?: number;
  cutoff_date?: string;
  negotiated_rate?: string | number | null;
  status?: AllotmentStatus | string;
  contact_name?: string | null;
  contact_email?: string | null;
  notes?: string | null;
}

export interface PickupAllotmentRequest {
  delta?: number;
}

function cleanParams(query: AllotmentListQuery): Record<string, string> {
  const params: Record<string, string> = {};
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== '') {
      params[key] = String(value);
    }
  }
  return params;
}

export class AllotmentsService {
  static async listAllotments(query: AllotmentListQuery = {}): Promise<RoomAllotment[]> {
    try {
      return await api
        .get('allotments', { searchParams: cleanParams(query) })
        .json<RoomAllotment[]>();
    } catch (error) {
      throw toApiError(error, t('allotments.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async getSummary(): Promise<AllotmentSummary> {
    try {
      return await api.get('allotments/summary').json<AllotmentSummary>();
    } catch (error) {
      throw toApiError(error, t('allotments.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async getAllotment(id: number): Promise<RoomAllotment> {
    try {
      return await api.get(`allotments/${id}`).json<RoomAllotment>();
    } catch (error) {
      throw toApiError(error, t('allotments.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async createAllotment(input: CreateAllotmentRequest): Promise<RoomAllotment> {
    try {
      return await api.post('allotments', { json: input }).json<RoomAllotment>();
    } catch (error) {
      throw toApiError(error, t('allotments.errors.saveFailed', undefined, 'operations'));
    }
  }

  static async updateAllotment(id: number, input: UpdateAllotmentRequest): Promise<RoomAllotment> {
    try {
      return await api.patch(`allotments/${id}`, { json: input }).json<RoomAllotment>();
    } catch (error) {
      throw toApiError(error, t('allotments.errors.saveFailed', undefined, 'operations'));
    }
  }

  static async pickupAllotment(id: number, input: PickupAllotmentRequest = { delta: 1 }): Promise<RoomAllotment> {
    try {
      return await api.post(`allotments/${id}/pickup`, { json: input }).json<RoomAllotment>();
    } catch (error) {
      throw toApiError(error, t('allotments.errors.actionFailed', undefined, 'operations'));
    }
  }

  static async releaseAllotment(id: number): Promise<RoomAllotment> {
    try {
      return await api.post(`allotments/${id}/release`).json<RoomAllotment>();
    } catch (error) {
      throw toApiError(error, t('allotments.errors.actionFailed', undefined, 'operations'));
    }
  }

  static async deleteAllotment(id: number): Promise<{ deleted: boolean }> {
    try {
      return await api.delete(`allotments/${id}`).json<{ deleted: boolean }>();
    } catch (error) {
      throw toApiError(error, t('allotments.errors.deleteFailed', undefined, 'operations'));
    }
  }
}
