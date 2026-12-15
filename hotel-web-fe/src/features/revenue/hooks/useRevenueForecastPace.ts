import { useQuery } from '@tanstack/react-query';

import { RevenueApi } from '../api';
import type { ForecastHorizonDays } from '../types';

export function useRevenueForecast(days: ForecastHorizonDays, enabled = true) {
  return useQuery({
    queryKey: ['revenue-forecast', days],
    queryFn: () => RevenueApi.forecast(days),
    enabled,
  });
}

export function useRevenuePace(days: ForecastHorizonDays, enabled = true) {
  return useQuery({
    queryKey: ['revenue-pace', days],
    queryFn: () => RevenueApi.pace(days),
    enabled,
  });
}
