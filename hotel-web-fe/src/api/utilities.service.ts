import { api, toApiError } from './client';
import { t } from '../i18n';
import { createIdempotencyKey } from '../utils/idempotency';

export type UtilityType =
  | 'electricity'
  | 'water'
  | 'gas'
  | 'internet'
  | 'chilled_water'
  | 'solar'
  | 'waste';

export type UtilityUnit = 'kWh' | 'm3' | 'L' | 'GB';
export type UtilityScope = 'property' | 'zone' | 'floor' | 'room';
export type UtilityBillStatus = 'pending' | 'approved' | 'paid' | 'overdue' | 'cancelled';
export type UtilityAnomalyReason =
  | 'negative_jump'
  | 'vacant_room_usage'
  | 'above_daily_max'
  | 'spike_vs_avg';

export interface TariffTier {
  up_to: number | null;
  rate_per_unit: number;
}

export interface UtilityTariff {
  id: number;
  code: string;
  name: string;
  utility_type: UtilityType | string;
  unit: UtilityUnit | string;
  rate_per_unit: string | number;
  fixed_monthly_charge: string | number;
  tax_rate: string | number;
  currency: string;
  effective_from: string;
  effective_to: string | null;
  tier_config_json: TariffTier[];
  is_active: boolean;
  notes: string | null;
  created_by: number | null;
  updated_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface TariffListQuery {
  utility_type?: string;
  is_active?: boolean;
}

export interface CreateTariffRequest {
  code: string;
  name: string;
  utility_type: string;
  unit: string;
  rate_per_unit: string | number;
  fixed_monthly_charge?: string | number | null;
  tax_rate?: string | number | null;
  currency?: string | null;
  effective_from: string;
  effective_to?: string | null;
  tier_config_json?: TariffTier[];
  is_active?: boolean;
  notes?: string | null;
}

export interface UpdateTariffRequest {
  code?: string;
  name?: string;
  utility_type?: string;
  unit?: string;
  rate_per_unit?: string | number;
  fixed_monthly_charge?: string | number;
  tax_rate?: string | number;
  currency?: string;
  effective_from?: string;
  effective_to?: string | null;
  tier_config_json?: TariffTier[];
  is_active?: boolean;
  notes?: string | null;
}

export interface UtilityMeter {
  id: number;
  meter_number: string;
  name: string;
  utility_type: UtilityType | string;
  unit: UtilityUnit | string;
  scope: UtilityScope | string;
  room_id: number | null;
  room_number: string | null;
  floor: number | null;
  location: string | null;
  provider_name: string | null;
  provider_account: string | null;
  tariff_id: number | null;
  tariff_name: string | null;
  tariff_code: string | null;
  max_daily_usage: string | number | null;
  vacant_threshold: string | number | null;
  is_active: boolean;
  notes: string | null;
  latest_reading_value: string | number | null;
  latest_reading_at: string | null;
  created_by: number | null;
  updated_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface MeterListQuery {
  utility_type?: string;
  scope?: string;
  room_id?: number;
  is_active?: boolean;
  search?: string;
}

export interface CreateMeterRequest {
  meter_number: string;
  name: string;
  utility_type: string;
  unit: string;
  scope: string;
  room_id?: number | null;
  floor?: number | null;
  location?: string | null;
  provider_name?: string | null;
  provider_account?: string | null;
  tariff_id?: number | null;
  max_daily_usage?: string | number | null;
  vacant_threshold?: string | number | null;
  is_active?: boolean;
  notes?: string | null;
}

export interface UpdateMeterRequest {
  meter_number?: string;
  name?: string;
  utility_type?: string;
  unit?: string;
  scope?: string;
  room_id?: number | null;
  floor?: number | null;
  location?: string | null;
  provider_name?: string | null;
  provider_account?: string | null;
  tariff_id?: number | null;
  max_daily_usage?: string | number | null;
  vacant_threshold?: string | number | null;
  is_active?: boolean;
  notes?: string | null;
}

export interface UtilityMeterReading {
  id: number;
  meter_id: number;
  meter_number: string;
  meter_name: string;
  utility_type: UtilityType | string;
  unit: UtilityUnit | string;
  scope: UtilityScope | string;
  room_id: number | null;
  room_number: string | null;
  reading_at: string;
  reading_value: string | number;
  previous_reading: string | number | null;
  consumption: string | number | null;
  estimated_cost: string | number | null;
  is_anomaly: boolean;
  anomaly_reason: UtilityAnomalyReason | string | null;
  anomaly_acknowledged_by: number | null;
  anomaly_acknowledged_at: string | null;
  photo_url: string | null;
  notes: string | null;
  recorded_by: number | null;
  idempotency_key: string | null;
  created_at: string;
  updated_at: string;
}

export interface ReadingListQuery {
  meter_id?: number;
  utility_type?: string;
  anomalies_only?: boolean;
  unacknowledged_only?: boolean;
  from?: string;
  to?: string;
  limit?: number;
}

export interface RecordReadingRequest {
  reading_at?: string | null;
  reading_value: string | number;
  photo_url?: string | null;
  notes?: string | null;
  idempotency_key?: string;
}

export interface AcknowledgeReadingRequest {
  notes?: string | null;
}

export interface UtilityBill {
  id: number;
  bill_code: string;
  utility_type: UtilityType | string;
  provider_name: string;
  invoice_number: string | null;
  period_start: string;
  period_end: string;
  billed_consumption: string | number | null;
  unit: UtilityUnit | string | null;
  subtotal_amount: string | number;
  tax_amount: string | number;
  total_amount: string | number;
  currency: string;
  due_date: string;
  status: UtilityBillStatus | string;
  paid_at: string | null;
  payment_reference: string | null;
  notes: string | null;
  meter_ids: number[];
  created_by: number | null;
  updated_by: number | null;
  approved_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface BillListQuery {
  utility_type?: string;
  status?: string;
  from?: string;
  to?: string;
  search?: string;
}

export interface CreateBillRequest {
  bill_code?: string | null;
  utility_type: string;
  provider_name: string;
  invoice_number?: string | null;
  period_start: string;
  period_end: string;
  billed_consumption?: string | number | null;
  unit?: string | null;
  subtotal_amount: string | number;
  tax_amount?: string | number | null;
  currency?: string | null;
  due_date: string;
  notes?: string | null;
  meter_ids?: number[];
}

export interface UpdateBillRequest {
  utility_type?: string;
  provider_name?: string;
  invoice_number?: string | null;
  period_start?: string;
  period_end?: string;
  billed_consumption?: string | number | null;
  unit?: string | null;
  subtotal_amount?: string | number;
  tax_amount?: string | number;
  currency?: string;
  due_date?: string;
  status?: string;
  notes?: string | null;
  meter_ids?: number[];
}

export interface PayBillRequest {
  payment_reference?: string | null;
  paid_at?: string | null;
}

export interface UtilityMonthlyTypeMetric {
  utility_type: string;
  unit: string | null;
  consumption: string | number;
  reading_consumption: string | number;
  billed_consumption: string | number;
  estimated_cost: string | number;
  billed_cost: string | number;
  total_cost: string | number;
}

export interface UtilityMonthlyPoint {
  month: string;
  occupied_nights: number;
  total_cost: string | number;
  billed_cost: string | number;
  estimated_cost: string | number;
  cpor: string | number;
  kwh: string | number;
  m3: string | number;
  kwh_per_occupied_night: string | number;
  m3_per_occupied_night: string | number;
  by_utility_type: UtilityMonthlyTypeMetric[];
}

export interface UtilityTypeTotals {
  utility_type: string;
  unit: string | null;
  consumption: string | number;
  billed_cost: string | number;
  estimated_cost: string | number;
  total_cost: string | number;
}

export interface UtilityAnalyticsResponse {
  months: number;
  active_meters: number;
  unacknowledged_anomalies: number;
  overdue_bills_count: number;
  overdue_bills_total: string | number;
  total_cost: string | number;
  total_occupied_nights: number;
  cpor: string | number;
  total_kwh: string | number;
  total_m3: string | number;
  kwh_per_occupied_night: string | number;
  m3_per_occupied_night: string | number;
  monthly_series: UtilityMonthlyPoint[];
  by_utility_type: UtilityTypeTotals[];
}

function cleanParams(query: Record<string, unknown>): Record<string, string> {
  const params: Record<string, string> = {};
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== null && value !== '') {
      params[key] = String(value);
    }
  }
  return params;
}

export class UtilitiesService {
  static async getAnalytics(months = 6): Promise<UtilityAnalyticsResponse> {
    try {
      return await api
        .get('utilities/analytics', { searchParams: { months: String(months) } })
        .json<UtilityAnalyticsResponse>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'utilities'));
    }
  }

  static async listTariffs(query: TariffListQuery = {}): Promise<UtilityTariff[]> {
    try {
      return await api
        .get('utilities/tariffs', { searchParams: cleanParams(query as Record<string, unknown>) })
        .json<UtilityTariff[]>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'utilities'));
    }
  }

  static async createTariff(input: CreateTariffRequest): Promise<UtilityTariff> {
    try {
      return await api.post('utilities/tariffs', { json: input }).json<UtilityTariff>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'utilities'));
    }
  }

  static async updateTariff(id: number, input: UpdateTariffRequest): Promise<UtilityTariff> {
    try {
      return await api.patch(`utilities/tariffs/${id}`, { json: input }).json<UtilityTariff>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'utilities'));
    }
  }

  static async deleteTariff(id: number): Promise<{ deleted: boolean }> {
    try {
      return await api.delete(`utilities/tariffs/${id}`).json<{ deleted: boolean }>();
    } catch (error) {
      throw toApiError(error, t('errors.deleteFailed', undefined, 'utilities'));
    }
  }

  static async listMeters(query: MeterListQuery = {}): Promise<UtilityMeter[]> {
    try {
      return await api
        .get('utilities/meters', { searchParams: cleanParams(query as Record<string, unknown>) })
        .json<UtilityMeter[]>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'utilities'));
    }
  }

  static async getMeter(id: number): Promise<UtilityMeter> {
    try {
      return await api.get(`utilities/meters/${id}`).json<UtilityMeter>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'utilities'));
    }
  }

  static async createMeter(input: CreateMeterRequest): Promise<UtilityMeter> {
    try {
      return await api.post('utilities/meters', { json: input }).json<UtilityMeter>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'utilities'));
    }
  }

  static async updateMeter(id: number, input: UpdateMeterRequest): Promise<UtilityMeter> {
    try {
      return await api.patch(`utilities/meters/${id}`, { json: input }).json<UtilityMeter>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'utilities'));
    }
  }

  static async deleteMeter(id: number): Promise<{ deleted: boolean }> {
    try {
      return await api.delete(`utilities/meters/${id}`).json<{ deleted: boolean }>();
    } catch (error) {
      throw toApiError(error, t('errors.deleteFailed', undefined, 'utilities'));
    }
  }

  static async listReadings(query: ReadingListQuery = {}): Promise<UtilityMeterReading[]> {
    try {
      return await api
        .get('utilities/readings', { searchParams: cleanParams(query as Record<string, unknown>) })
        .json<UtilityMeterReading[]>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'utilities'));
    }
  }

  static async listMeterReadings(
    meterId: number,
    query: ReadingListQuery = {},
  ): Promise<UtilityMeterReading[]> {
    try {
      return await api
        .get(`utilities/meters/${meterId}/readings`, {
          searchParams: cleanParams(query as Record<string, unknown>),
        })
        .json<UtilityMeterReading[]>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'utilities'));
    }
  }

  static async recordReading(
    meterId: number,
    input: RecordReadingRequest,
  ): Promise<UtilityMeterReading> {
    const idempotencyKey = input.idempotency_key?.trim() || createIdempotencyKey();
    try {
      return await api
        .post(`utilities/meters/${meterId}/readings`, {
          json: { ...input, idempotency_key: idempotencyKey },
          headers: { 'Idempotency-Key': idempotencyKey },
        })
        .json<UtilityMeterReading>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'utilities'));
    }
  }

  static async acknowledgeReading(
    id: number,
    input: AcknowledgeReadingRequest = {},
  ): Promise<UtilityMeterReading> {
    try {
      return await api
        .post(`utilities/readings/${id}/acknowledge`, { json: input })
        .json<UtilityMeterReading>();
    } catch (error) {
      throw toApiError(error, t('errors.actionFailed', undefined, 'utilities'));
    }
  }

  static async listBills(query: BillListQuery = {}): Promise<UtilityBill[]> {
    try {
      return await api
        .get('utilities/bills', { searchParams: cleanParams(query as Record<string, unknown>) })
        .json<UtilityBill[]>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'utilities'));
    }
  }

  static async getBill(id: number): Promise<UtilityBill> {
    try {
      return await api.get(`utilities/bills/${id}`).json<UtilityBill>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'utilities'));
    }
  }

  static async createBill(input: CreateBillRequest): Promise<UtilityBill> {
    try {
      return await api.post('utilities/bills', { json: input }).json<UtilityBill>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'utilities'));
    }
  }

  static async updateBill(id: number, input: UpdateBillRequest): Promise<UtilityBill> {
    try {
      return await api.patch(`utilities/bills/${id}`, { json: input }).json<UtilityBill>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'utilities'));
    }
  }

  static async deleteBill(id: number): Promise<{ deleted: boolean }> {
    try {
      return await api.delete(`utilities/bills/${id}`).json<{ deleted: boolean }>();
    } catch (error) {
      throw toApiError(error, t('errors.deleteFailed', undefined, 'utilities'));
    }
  }

  static async approveBill(id: number): Promise<UtilityBill> {
    try {
      return await api.post(`utilities/bills/${id}/approve`).json<UtilityBill>();
    } catch (error) {
      throw toApiError(error, t('errors.actionFailed', undefined, 'utilities'));
    }
  }

  static async payBill(id: number, input: PayBillRequest = {}): Promise<UtilityBill> {
    try {
      return await api.post(`utilities/bills/${id}/pay`, { json: input }).json<UtilityBill>();
    } catch (error) {
      throw toApiError(error, t('errors.actionFailed', undefined, 'utilities'));
    }
  }
}
