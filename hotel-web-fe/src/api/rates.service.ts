import { api, toApiError } from './client';
import { t } from '../i18n';
import { RateCodesResponse, MarketCodesResponse } from '../types';
import type {
  ListRateRestrictionsParams,
  RatePlanRestriction,
  RateRestrictionUpsertItem,
} from '../features/rates/types';

interface RestrictionsResponse {
  message: string;
  restrictions: RatePlanRestriction[];
}

export class RatesService {
  static async getRateCodes(): Promise<RateCodesResponse> {
    try {
      return await api
        .get('rate-codes')
        .json<RateCodesResponse>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getMarketCodes(): Promise<MarketCodesResponse> {
    try {
      return await api
        .get('market-codes')
        .json<MarketCodesResponse>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getPlanRestrictions(
    planId: number,
    params?: ListRateRestrictionsParams,
  ): Promise<RatePlanRestriction[]> {
    try {
      const searchParams = new URLSearchParams();
      if (params?.from_date) searchParams.set('from_date', params.from_date);
      if (params?.to_date) searchParams.set('to_date', params.to_date);
      return await api
        .get(`rates/plans/${planId}/restrictions`, { searchParams })
        .json<RatePlanRestriction[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async upsertPlanRestrictions(
    planId: number,
    restrictions: RateRestrictionUpsertItem[],
  ): Promise<RatePlanRestriction[]> {
    try {
      const body = await api
        .put(`rates/plans/${planId}/restrictions`, { json: { restrictions } })
        .json<RestrictionsResponse>();
      return body.restrictions;
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async deletePlanRestriction(planId: number, date: string): Promise<void> {
    try {
      await api.delete(`rates/plans/${planId}/restrictions/${date}`);
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }
}
