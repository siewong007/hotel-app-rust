import { api, toApiError } from './client';
import { t } from '../i18n';

export type ConciergeRequestType =
  | 'amenities'
  | 'housekeeping'
  | 'maintenance'
  | 'transport'
  | 'luggage'
  | 'extra_towels'
  | 'late_checkout'
  | 'room_service'
  | 'other';

export type ConciergePriority = 'low' | 'normal' | 'high' | 'urgent';
export type ConciergeRequestStatus =
  | 'pending'
  | 'acknowledged'
  | 'in_progress'
  | 'completed'
  | 'cancelled';

export type WakeupCallStatus =
  | 'scheduled'
  | 'triggered'
  | 'answered'
  | 'snoozed'
  | 'missed'
  | 'cancelled';

export interface GuestServiceRequest {
  id: number;
  booking_id: number;
  booking_number: string | null;
  room_id: number | null;
  room_number: string | null;
  guest_id: number | null;
  guest_name: string | null;
  request_type: ConciergeRequestType | string;
  priority: ConciergePriority | string;
  subject: string;
  details: string | null;
  requested_for: string | null;
  status: ConciergeRequestStatus | string;
  assigned_to: number | null;
  assigned_to_name: string | null;
  sla_due_at: string | null;
  completed_at: string | null;
  staff_notes: string | null;
  source: string;
  created_at: string;
  updated_at: string;
}

export interface ListServiceRequestsQuery {
  status?: string;
  request_type?: string;
  priority?: string;
  booking_id?: number;
  room_id?: number;
  assigned_to?: number;
  source?: string;
  overdue_only?: boolean;
  page?: number;
  page_size?: number;
}

export interface ServiceRequestListResponse {
  items: GuestServiceRequest[];
  total: number;
  page: number;
  page_size: number;
}

export interface CreateServiceRequestInput {
  booking_id: number;
  request_type: ConciergeRequestType | string;
  priority?: ConciergePriority | string;
  subject: string;
  details?: string | null;
  requested_for?: string | null;
  assigned_to?: number | null;
  staff_notes?: string | null;
  source?: string;
}

export interface UpdateServiceRequestInput {
  priority?: ConciergePriority | string;
  status?: ConciergeRequestStatus | string;
  assigned_to?: number | null;
  clear_assignee?: boolean;
  staff_notes?: string | null;
  requested_for?: string | null;
}

export interface WakeupCall {
  id: number;
  booking_id: number;
  booking_number: string | null;
  room_id: number | null;
  room_number: string | null;
  guest_id: number | null;
  guest_name: string | null;
  scheduled_for: string;
  status: WakeupCallStatus | string;
  notes: string | null;
  created_by: number | null;
  completed_by: number | null;
  completed_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface ListWakeupCallsQuery {
  status?: string;
  booking_id?: number;
  room_id?: number;
  date?: string;
  page?: number;
  page_size?: number;
}

export interface WakeupCallListResponse {
  items: WakeupCall[];
  total: number;
  page: number;
  page_size: number;
}

export interface CreateWakeupCallInput {
  booking_id: number;
  scheduled_for: string;
  notes?: string | null;
}

export interface UpdateWakeupCallInput {
  scheduled_for?: string;
  status?: WakeupCallStatus | string;
  notes?: string | null;
}

export interface ConciergeSummary {
  requests_pending: number;
  requests_acknowledged: number;
  requests_in_progress: number;
  requests_completed: number;
  requests_cancelled: number;
  requests_open: number;
  requests_overdue: number;
  wakeup_scheduled: number;
  wakeup_triggered: number;
  wakeup_snoozed: number;
  wakeup_answered: number;
  wakeup_missed: number;
  wakeup_due_next_hour: number;
}

function cleanParams(query: Record<string, string | number | boolean | undefined>): Record<string, string> {
  const params: Record<string, string> = {};
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== '') {
      params[key] = String(value);
    }
  }
  return params;
}

export class ConciergeService {
  static async getSummary(): Promise<ConciergeSummary> {
    try {
      return await api.get('concierge/summary').json<ConciergeSummary>();
    } catch (error) {
      throw toApiError(error, t('concierge.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async listRequests(query: ListServiceRequestsQuery = {}): Promise<ServiceRequestListResponse> {
    try {
      return await api
        .get('concierge/requests', { searchParams: cleanParams(query as Record<string, string | number | boolean | undefined>) })
        .json<ServiceRequestListResponse>();
    } catch (error) {
      throw toApiError(error, t('concierge.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async createRequest(input: CreateServiceRequestInput): Promise<GuestServiceRequest> {
    try {
      return await api.post('concierge/requests', { json: input }).json<GuestServiceRequest>();
    } catch (error) {
      throw toApiError(error, t('concierge.errors.saveRequestFailed', undefined, 'operations'));
    }
  }

  static async updateRequest(id: number, input: UpdateServiceRequestInput): Promise<GuestServiceRequest> {
    try {
      return await api.patch(`concierge/requests/${id}`, { json: input }).json<GuestServiceRequest>();
    } catch (error) {
      throw toApiError(error, t('concierge.errors.saveRequestFailed', undefined, 'operations'));
    }
  }

  static async listWakeupCalls(query: ListWakeupCallsQuery = {}): Promise<WakeupCallListResponse> {
    try {
      return await api
        .get('concierge/wakeup-calls', { searchParams: cleanParams(query as Record<string, string | number | boolean | undefined>) })
        .json<WakeupCallListResponse>();
    } catch (error) {
      throw toApiError(error, t('concierge.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async createWakeupCall(input: CreateWakeupCallInput): Promise<WakeupCall> {
    try {
      return await api.post('concierge/wakeup-calls', { json: input }).json<WakeupCall>();
    } catch (error) {
      throw toApiError(error, t('concierge.errors.saveWakeupFailed', undefined, 'operations'));
    }
  }

  static async updateWakeupCall(id: number, input: UpdateWakeupCallInput): Promise<WakeupCall> {
    try {
      return await api.patch(`concierge/wakeup-calls/${id}`, { json: input }).json<WakeupCall>();
    } catch (error) {
      throw toApiError(error, t('concierge.errors.saveWakeupFailed', undefined, 'operations'));
    }
  }
}
