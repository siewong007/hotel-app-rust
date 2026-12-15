import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { RatesApi } from '../api';
import type { ListRateRestrictionsParams, RateRestrictionUpsertItem } from '../types';

export function useRatePlanRestrictions(
  planId: number | null,
  params?: ListRateRestrictionsParams,
) {
  return useQuery({
    queryKey: ['rate-plan-restrictions', planId, params ?? {}],
    queryFn: () => RatesApi.restrictions(planId as number, params),
    enabled: planId !== null,
  });
}

export function useRateRestrictionMutations(planId: number | null) {
  const queryClient = useQueryClient();
  const invalidate = () =>
    Promise.all([
      queryClient.invalidateQueries({ queryKey: ['rate-plan-restrictions', planId] }),
      queryClient.invalidateQueries({ queryKey: ['rate-calendar'] }),
    ]);

  const upsertRestrictions = useMutation({
    mutationFn: (restrictions: RateRestrictionUpsertItem[]) =>
      RatesApi.upsertRestrictions(planId as number, restrictions),
    onSuccess: invalidate,
  });

  const deleteRestriction = useMutation({
    mutationFn: (date: string) => RatesApi.deleteRestriction(planId as number, date),
    onSuccess: invalidate,
  });

  return { upsertRestrictions, deleteRestriction };
}
