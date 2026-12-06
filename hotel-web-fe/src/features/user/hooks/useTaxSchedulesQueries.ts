import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  TaxSchedulesService,
  type CreateTaxScheduleInput,
  type UpdateTaxScheduleInput,
} from '../../../api/taxSchedules.service';
import { queryKeys } from '../../../api/queryKeys';

export function useTaxSchedulesQuery(taxCode?: string, activeOnly = false) {
  return useQuery({
    queryKey: queryKeys.taxSchedules.list(taxCode, activeOnly),
    queryFn: () => TaxSchedulesService.list(taxCode, activeOnly),
  });
}

export function useTaxStayPreviewQuery(checkIn: string, checkOut: string, enabled = true) {
  return useQuery({
    queryKey: queryKeys.taxSchedules.preview(checkIn, checkOut),
    queryFn: () => TaxSchedulesService.preview(checkIn, checkOut),
    enabled: enabled && Boolean(checkIn) && Boolean(checkOut) && checkOut >= checkIn,
  });
}

export function useCreateTaxScheduleMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: CreateTaxScheduleInput) => TaxSchedulesService.create(input),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.taxSchedules.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.settings.all }),
      ]);
    },
  });
}

export function useUpdateTaxScheduleMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: number; input: UpdateTaxScheduleInput }) =>
      TaxSchedulesService.update(id, input),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.taxSchedules.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.settings.all }),
      ]);
    },
  });
}
