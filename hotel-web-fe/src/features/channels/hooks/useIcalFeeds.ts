import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { IcalApi } from '../api';
import type {
  CreateIcalFeedRequest,
  IcalFeedListQuery,
  UpdateIcalFeedRequest,
} from '../types';

export function useIcalFeeds(query?: IcalFeedListQuery) {
  return useQuery({
    queryKey: ['ical-feeds', query ?? null],
    queryFn: () => IcalApi.listFeeds(query),
  });
}

export function useIcalConflicts() {
  return useQuery({
    queryKey: ['ical-conflicts'],
    queryFn: () => IcalApi.listConflicts(),
  });
}

export function useIcalFeedEvents(feedId: number | null) {
  return useQuery({
    queryKey: ['ical-feed-events', feedId],
    queryFn: () => IcalApi.listFeedEvents(feedId as number),
    enabled: feedId !== null,
  });
}

export function useIcalMutations() {
  const queryClient = useQueryClient();
  const invalidate = () =>
    Promise.all([
      queryClient.invalidateQueries({ queryKey: ['ical-feeds'] }),
      queryClient.invalidateQueries({ queryKey: ['ical-conflicts'] }),
      queryClient.invalidateQueries({ queryKey: ['ical-feed-events'] }),
    ]);

  const createFeed = useMutation({
    mutationFn: (input: CreateIcalFeedRequest) => IcalApi.createFeed(input),
    onSuccess: invalidate,
  });

  const updateFeed = useMutation({
    mutationFn: ({ id, input }: { id: number; input: UpdateIcalFeedRequest }) =>
      IcalApi.updateFeed(id, input),
    onSuccess: invalidate,
  });

  const deleteFeed = useMutation({
    mutationFn: (id: number) => IcalApi.deleteFeed(id),
    onSuccess: invalidate,
  });

  const syncFeed = useMutation({
    mutationFn: (id: number) => IcalApi.syncFeed(id),
    onSuccess: invalidate,
  });

  return { createFeed, updateFeed, deleteFeed, syncFeed };
}
