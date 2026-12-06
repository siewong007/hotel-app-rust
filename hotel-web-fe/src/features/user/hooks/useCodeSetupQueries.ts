import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  CodesService,
  type CreateCodeGroupInput,
  type CreateCodeItemInput,
  type UpdateCodeItemInput,
} from '../../../api/codes.service';
import { queryKeys } from '../../../api/queryKeys';

export function useCodeGroupsQuery() {
  return useQuery({
    queryKey: queryKeys.codes.groups(),
    queryFn: () => CodesService.listGroups(),
  });
}

export function useCodeItemsQuery(groupCode: string | null, includeInactive = true) {
  return useQuery({
    queryKey: queryKeys.codes.items(groupCode ?? '', includeInactive),
    queryFn: () => CodesService.listItems(groupCode!, includeInactive),
    enabled: Boolean(groupCode),
  });
}

export function useCreateCodeGroupMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: CreateCodeGroupInput) => CodesService.createGroup(input),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.codes.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.settings.all }),
      ]);
    },
  });
}

export function useCreateCodeItemMutation(groupCode: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: CreateCodeItemInput) => CodesService.createItem(groupCode, input),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.codes.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.settings.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.rates.all }),
      ]);
    },
  });
}

export function useUpdateCodeItemMutation(groupCode: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: number; input: UpdateCodeItemInput }) =>
      CodesService.updateItem(groupCode, id, input),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.codes.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.settings.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.rates.all }),
      ]);
    },
  });
}

export function useReorderCodeItemsMutation(groupCode: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (itemIds: number[]) => CodesService.reorderItems(groupCode, itemIds),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.codes.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.settings.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.rates.all }),
      ]);
    },
  });
}

export function useDeleteCodeItemMutation(groupCode: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: number) => CodesService.deleteItem(groupCode, id),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.codes.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.settings.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.rates.all }),
      ]);
    },
  });
}
