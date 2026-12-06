import { api, toApiError } from './client';
import { t } from '../i18n';

export type TaxCode = 'SERVICE_TAX' | 'TOURISM_TAX';
export type TaxRateType = 'percentage' | 'fixed_per_night';

export interface TaxRateSchedule {
  id: number;
  tax_code: TaxCode | string;
  name: string;
  rate: string;
  rate_type: TaxRateType | string;
  effective_from: string;
  effective_to: string | null;
  is_active: boolean;
  notes: string | null;
  created_by: number | null;
  updated_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface CreateTaxScheduleInput {
  tax_code: TaxCode;
  name: string;
  rate: number;
  effective_from: string;
  effective_to?: string | null;
  is_active?: boolean;
  notes?: string | null;
}

export interface UpdateTaxScheduleInput {
  name?: string;
  rate?: number;
  effective_from?: string;
  effective_to?: string | null;
  is_active?: boolean;
  notes?: string | null;
}

export interface TaxPreviewNight {
  date: string;
  service_tax_rate: string;
  tourism_tax: string;
}

export interface TaxStayPreview {
  check_in: string;
  check_out: string;
  nights: number;
  total_tourism_tax: string;
  breakdown: TaxPreviewNight[];
}

export const TaxSchedulesService = {
  list: async (taxCode?: string, activeOnly = false): Promise<TaxRateSchedule[]> => {
    try {
      const searchParams: Record<string, string> = {};
      if (taxCode) searchParams.tax_code = taxCode;
      if (activeOnly) searchParams.active_only = 'true';
      return await api.get('tax-schedules', { searchParams }).json<TaxRateSchedule[]>();
    } catch (err) {
      throw await toApiError(
        err,
        t('admin:settings.taxes.loadFailed', { defaultValue: 'Failed to load tax schedules' }),
      );
    }
  },

  create: async (input: CreateTaxScheduleInput): Promise<TaxRateSchedule> => {
    try {
      return await api.post('tax-schedules', { json: input }).json<TaxRateSchedule>();
    } catch (err) {
      throw await toApiError(
        err,
        t('admin:settings.taxes.saveFailed', { defaultValue: 'Failed to create tax schedule' }),
      );
    }
  },

  update: async (id: number, input: UpdateTaxScheduleInput): Promise<TaxRateSchedule> => {
    try {
      return await api.patch(`tax-schedules/${id}`, { json: input }).json<TaxRateSchedule>();
    } catch (err) {
      throw await toApiError(
        err,
        t('admin:settings.taxes.saveFailed', { defaultValue: 'Failed to update tax schedule' }),
      );
    }
  },

  preview: async (checkIn: string, checkOut: string): Promise<TaxStayPreview> => {
    try {
      return await api
        .get('tax-schedules/preview', {
          searchParams: { check_in: checkIn, check_out: checkOut },
        })
        .json<TaxStayPreview>();
    } catch (err) {
      throw await toApiError(
        err,
        t('admin:settings.taxes.previewFailed', { defaultValue: 'Failed to preview stay taxes' }),
      );
    }
  },
};
