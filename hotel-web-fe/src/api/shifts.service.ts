import { api, toApiError } from './client';
import { t } from '../i18n';

export type ShiftName = 'morning' | 'afternoon' | 'night';
export type HandoverCategory =
  | 'general'
  | 'vip'
  | 'arrival'
  | 'departure'
  | 'maintenance'
  | 'billing'
  | 'urgent';
export type HandoverPriority = 'low' | 'normal' | 'high' | 'urgent';
export type HandoverStatus = 'open' | 'acknowledged' | 'resolved';
export type CashierShiftStatus = 'open' | 'closed' | 'verified';

export interface ShiftHandover {
  id: number;
  shift_date: string;
  shift_name: ShiftName | string;
  category: HandoverCategory | string;
  priority: HandoverPriority | string;
  title: string;
  body: string;
  room_id: number | null;
  room_number: string | null;
  booking_id: number | null;
  booking_number: string | null;
  is_pinned: boolean;
  status: HandoverStatus | string;
  created_by: number | null;
  created_by_name: string | null;
  acknowledged_by: number | null;
  acknowledged_by_name: string | null;
  acknowledged_at: string | null;
  resolved_by: number | null;
  resolved_by_name: string | null;
  resolved_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface ListHandoversQuery {
  shift_date?: string;
  shift_name?: string;
  status?: string;
  category?: string;
  pinned_only?: boolean;
  page?: number;
  page_size?: number;
}

export interface ShiftHandoverListResponse {
  items: ShiftHandover[];
  total: number;
  page: number;
  page_size: number;
}

export interface CreateHandoverRequest {
  shift_date?: string;
  shift_name: ShiftName | string;
  category?: HandoverCategory | string;
  priority?: HandoverPriority | string;
  title: string;
  body: string;
  room_id?: number | null;
  booking_id?: number | null;
  is_pinned?: boolean;
}

export interface UpdateHandoverRequest {
  shift_date?: string;
  shift_name?: ShiftName | string;
  category?: HandoverCategory | string;
  priority?: HandoverPriority | string;
  title?: string;
  body?: string;
  room_id?: number | null;
  booking_id?: number | null;
  is_pinned?: boolean;
  clear_room?: boolean;
  clear_booking?: boolean;
}

export interface CashierShift {
  id: number;
  shift_date: string;
  shift_name: ShiftName | string;
  drawer_code: string;
  cashier_user_id: number;
  cashier_name: string | null;
  status: CashierShiftStatus | string;
  opening_float: string | number;
  expected_cash: string | number;
  expected_card: string | number;
  expected_bank_transfer: string | number;
  expected_other: string | number;
  counted_cash: string | number | null;
  cash_variance: string | number | null;
  closing_notes: string | null;
  opened_at: string;
  closed_at: string | null;
  verified_by: number | null;
  verified_by_name: string | null;
  verified_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface ListCashierShiftsQuery {
  shift_date?: string;
  shift_name?: string;
  drawer_code?: string;
  status?: string;
  cashier_user_id?: number;
  page?: number;
  page_size?: number;
}

export interface CashierShiftListResponse {
  items: CashierShift[];
  total: number;
  page: number;
  page_size: number;
}

export interface CurrentCashierShiftResponse {
  shift: CashierShift | null;
  open_shifts: CashierShift[];
}

export interface OpenCashierShiftRequest {
  shift_date?: string;
  shift_name: ShiftName | string;
  drawer_code?: string;
  opening_float: string | number;
}

export interface CloseCashierShiftRequest {
  counted_cash: string | number;
  closing_notes?: string | null;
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

export class ShiftsService {
  static async listHandovers(query: ListHandoversQuery = {}): Promise<ShiftHandoverListResponse> {
    try {
      return await api
        .get('shifts/handovers', { searchParams: cleanParams(query as Record<string, string | number | boolean | undefined>) })
        .json<ShiftHandoverListResponse>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.loadHandoversFailed', undefined, 'operations'));
    }
  }

  static async createHandover(input: CreateHandoverRequest): Promise<ShiftHandover> {
    try {
      return await api.post('shifts/handovers', { json: input }).json<ShiftHandover>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.saveHandoverFailed', undefined, 'operations'));
    }
  }

  static async updateHandover(id: number, input: UpdateHandoverRequest): Promise<ShiftHandover> {
    try {
      return await api.patch(`shifts/handovers/${id}`, { json: input }).json<ShiftHandover>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.saveHandoverFailed', undefined, 'operations'));
    }
  }

  static async acknowledgeHandover(id: number): Promise<ShiftHandover> {
    try {
      return await api.post(`shifts/handovers/${id}/acknowledge`).json<ShiftHandover>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.actionHandoverFailed', undefined, 'operations'));
    }
  }

  static async resolveHandover(id: number): Promise<ShiftHandover> {
    try {
      return await api.post(`shifts/handovers/${id}/resolve`).json<ShiftHandover>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.actionHandoverFailed', undefined, 'operations'));
    }
  }

  static async deleteHandover(id: number): Promise<{ success: boolean; message?: string }> {
    try {
      return await api.delete(`shifts/handovers/${id}`).json<{ success: boolean; message?: string }>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.deleteHandoverFailed', undefined, 'operations'));
    }
  }

  static async listCashierShifts(query: ListCashierShiftsQuery = {}): Promise<CashierShiftListResponse> {
    try {
      return await api
        .get('shifts/cashier', { searchParams: cleanParams(query as Record<string, string | number | boolean | undefined>) })
        .json<CashierShiftListResponse>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.loadCashierFailed', undefined, 'operations'));
    }
  }

  static async getCurrentCashierShift(drawerCode?: string): Promise<CurrentCashierShiftResponse> {
    try {
      const searchParams = drawerCode ? { drawer_code: drawerCode } : {};
      return await api.get('shifts/cashier/current', { searchParams }).json<CurrentCashierShiftResponse>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.loadCashierFailed', undefined, 'operations'));
    }
  }

  static async openCashierShift(input: OpenCashierShiftRequest): Promise<CashierShift> {
    try {
      return await api.post('shifts/cashier/open', { json: input }).json<CashierShift>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.openCashierFailed', undefined, 'operations'));
    }
  }

  static async closeCashierShift(id: number, input: CloseCashierShiftRequest): Promise<CashierShift> {
    try {
      return await api.post(`shifts/cashier/${id}/close`, { json: input }).json<CashierShift>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.closeCashierFailed', undefined, 'operations'));
    }
  }

  static async verifyCashierShift(id: number): Promise<CashierShift> {
    try {
      return await api.post(`shifts/cashier/${id}/verify`).json<CashierShift>();
    } catch (error) {
      throw toApiError(error, t('shifts.errors.verifyCashierFailed', undefined, 'operations'));
    }
  }
}
