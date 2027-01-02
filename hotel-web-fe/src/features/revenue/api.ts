import { api } from '../../api/client';
import type {
  Receivables,
  RevenueForecast,
  RevenueOverview,
  RevenueOverviewParams,
  RevenuePace,
} from './types';

function toSearchParams(params: RevenueOverviewParams): URLSearchParams {
  const searchParams = new URLSearchParams();
  Object.entries(params).forEach(([key, value]) => {
    if (value !== undefined && value !== null && value !== '') {
      searchParams.set(key, String(value));
    }
  });
  return searchParams;
}

export const RevenueApi = {
  overview(params: RevenueOverviewParams): Promise<RevenueOverview> {
    return api
      .get('revenue/overview', { searchParams: toSearchParams(params) })
      .json<RevenueOverview>();
  },

  receivables(): Promise<Receivables> {
    return api.get('revenue/receivables').json<Receivables>();
  },

  forecast(days: number): Promise<RevenueForecast> {
    return api
      .get('revenue/forecast', { searchParams: { days } })
      .json<RevenueForecast>();
  },

  pace(days: number): Promise<RevenuePace> {
    return api
      .get('revenue/pace', { searchParams: { days } })
      .json<RevenuePace>();
  },
};
