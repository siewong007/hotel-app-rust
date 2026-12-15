import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { HousekeepingService } from '../../../api/housekeeping.service';
import { RoomsService } from '../../../api/rooms.service';
import { queryStaleTime } from '../../../api/queryConfig';
import { queryKeys } from '../../../api/queryKeys';
import type {
  AssignableStaffScope,
  CreateHousekeepingTaskRequest,
  InspectHousekeepingTaskRequest,
  ListHousekeepingTasksQuery,
  UpdateHousekeepingTaskRequest,
} from '../../../types/housekeeping.types';

export function useHousekeepingBoard(enabled = true) {
  return useQuery({
    queryKey: queryKeys.housekeeping.board(),
    queryFn: () => HousekeepingService.getBoard(),
    enabled,
    staleTime: queryStaleTime.short,
  });
}

export function useHousekeepingTasks(params: ListHousekeepingTasksQuery = {}, enabled = true) {
  return useQuery({
    queryKey: queryKeys.housekeeping.tasks(params as unknown as Record<string, unknown>),
    queryFn: () => HousekeepingService.listTasks(params),
    enabled,
    staleTime: queryStaleTime.short,
  });
}

export function useAssignableStaff(scope: AssignableStaffScope = 'housekeeping', enabled = true) {
  return useQuery({
    queryKey: queryKeys.housekeeping.assignableStaff(scope),
    queryFn: () => HousekeepingService.getAssignableStaff(scope),
    enabled,
    staleTime: queryStaleTime.long,
  });
}

export function useCreateHousekeepingTask() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: CreateHousekeepingTaskRequest) => HousekeepingService.createTask(input),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: queryKeys.housekeeping.all });
      queryClient.invalidateQueries({ queryKey: queryKeys.rooms.all });
    },
  });
}

export function useSyncRoomStatuses() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => RoomsService.syncRoomStatuses(),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: queryKeys.housekeeping.all });
      queryClient.invalidateQueries({ queryKey: queryKeys.rooms.all });
    },
  });
}

export function useUpdateHousekeepingTask() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ taskId, input }: { taskId: string | number; input: UpdateHousekeepingTaskRequest }) =>
      HousekeepingService.updateTask(taskId, input),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: queryKeys.housekeeping.all });
      queryClient.invalidateQueries({ queryKey: queryKeys.rooms.all });
    },
  });
}

export function useDeleteHousekeepingTask() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (taskId: string | number) => HousekeepingService.deleteTask(taskId),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: queryKeys.housekeeping.all });
      queryClient.invalidateQueries({ queryKey: queryKeys.rooms.all });
    },
  });
}

export function useInspectHousekeepingTask() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({
      taskId,
      input,
    }: {
      taskId: string | number;
      input: InspectHousekeepingTaskRequest;
    }) => HousekeepingService.inspectTask(taskId, input),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: queryKeys.housekeeping.all });
      queryClient.invalidateQueries({ queryKey: queryKeys.rooms.all });
    },
  });
}
