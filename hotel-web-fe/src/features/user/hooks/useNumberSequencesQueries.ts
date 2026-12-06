import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  NumberSequencesService,
  type UpdateNumberSequenceInput,
} from '../../../api/numberSequences.service';
import { queryKeys } from '../../../api/queryKeys';

export function useNumberSequencesQuery() {
  return useQuery({
    queryKey: queryKeys.numberSequences.list(),
    queryFn: () => NumberSequencesService.list(),
  });
}

export function useUpdateNumberSequenceMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ seqCode, input }: { seqCode: string; input: UpdateNumberSequenceInput }) =>
      NumberSequencesService.update(seqCode, input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.numberSequences.all });
    },
  });
}
