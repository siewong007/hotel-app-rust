import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { AdminService } from '../../../../../api/admin.service';
import { TeamsService } from '../../../../../api/teams.service';
import {
  UsersService,
  type CreateRbacUserInput,
  type InviteUserInput,
  type UpdateRbacUserInput,
} from '../../../../../api/users.service';
import { queryStaleTime } from '../../../../../api/queryConfig';
import { queryKeys } from '../../../../../api/queryKeys';
import type {
  PermissionInput,
  RoleInput,
  RolePermissionIdsInput,
  RouteAccessPolicyInput,
  TeamCreateInput,
  TeamMemberInput,
  TeamRoleIdsInput,
  TeamUpdateInput,
  UserRoleIdsInput,
} from '../../../../../types';

const RBAC_STALE_TIME_MS = queryStaleTime.long;

export const rbacQueryKeys = queryKeys.rbac;

function invalidateRbacQueries(queryClient: ReturnType<typeof useQueryClient>) {
  void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.all });
}

export function useRbacSnapshot() {
  return useQuery({
    queryKey: rbacQueryKeys.snapshot(),
    queryFn: () => AdminService.getRbacSnapshot(),
    staleTime: RBAC_STALE_TIME_MS,
  });
}

export function useRouteAccessPolicies() {
  return useQuery({
    queryKey: rbacQueryKeys.routePolicies(),
    queryFn: () => AdminService.getRouteAccessPolicies(),
    staleTime: RBAC_STALE_TIME_MS,
  });
}

export function useUpdateRouteAccessPolicy() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ routeId, input }: { routeId: string; input: RouteAccessPolicyInput }) =>
      AdminService.updateRouteAccessPolicy(routeId, input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useRoles() {
  return useQuery({
    queryKey: rbacQueryKeys.roles(),
    queryFn: () => AdminService.getAllRoles(),
    staleTime: RBAC_STALE_TIME_MS,
  });
}

export function usePermissions() {
  return useQuery({
    queryKey: rbacQueryKeys.permissions(),
    queryFn: () => AdminService.getAllPermissions(),
    staleTime: RBAC_STALE_TIME_MS,
  });
}

export function useUsers() {
  return useQuery({
    queryKey: rbacQueryKeys.users(),
    queryFn: () => UsersService.getAllUsers(),
    staleTime: RBAC_STALE_TIME_MS,
  });
}

export function useUser(userId?: string) {
  return useQuery({
    queryKey: rbacQueryKeys.user(userId || 'unknown'),
    queryFn: () => UsersService.getUserRolesAndPermissions(userId!),
    enabled: Boolean(userId),
    staleTime: RBAC_STALE_TIME_MS,
  });
}

export function useCreateRole() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: RoleInput) => AdminService.createRole(input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useUpdateRole() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ roleId, input }: { roleId: string; input: RoleInput }) =>
      AdminService.updateRole(roleId, input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useDeleteRole() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (roleId: string) => AdminService.deleteRole(roleId),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useReplaceRolePermissions() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ roleId, input }: { roleId: string; input: RolePermissionIdsInput }) =>
      AdminService.replaceRolePermissions(roleId, input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useCreateUser() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: CreateRbacUserInput) => UsersService.createUser(input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useUpdateUser() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ userId, input }: { userId: string; input: UpdateRbacUserInput }) =>
      UsersService.updateUser(userId, input),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(variables.userId) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useDeleteUser() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (userId: string) => UsersService.deleteUser(userId),
    onSuccess: (_data, userId) => {
      queryClient.removeQueries({ queryKey: rbacQueryKeys.user(userId) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useCreatePermission() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: PermissionInput) => AdminService.createPermission(input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useUpdatePermission() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ permissionId, input }: { permissionId: string; input: PermissionInput }) =>
      AdminService.updatePermission(permissionId, input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useDeletePermission() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (permissionId: string) => AdminService.deletePermission(permissionId),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useReplaceUserRoles() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ userId, input }: { userId: string; input: UserRoleIdsInput }) =>
      UsersService.replaceUserRoles(userId, input),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(variables.userId) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useInviteUser() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: InviteUserInput) => UsersService.inviteUser(input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useResendInvite() {
  return useMutation({
    mutationFn: (userId: string | number) => UsersService.resendInvite(userId),
  });
}

export function useSuspendUser() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (userId: string | number) => UsersService.suspendUser(userId),
    onSuccess: (_data, userId) => {
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(userId) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useReactivateUser() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (userId: string | number) => UsersService.reactivateUser(userId),
    onSuccess: (_data, userId) => {
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(userId) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useUnlockUser() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (userId: string | number) => UsersService.unlockUser(userId),
    onSuccess: (_data, userId) => {
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(userId) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useUserSessions(userId?: string | number) {
  return useQuery({
    queryKey: rbacQueryKeys.userSessions(userId ?? 'unknown'),
    queryFn: () => UsersService.getUserSessions(userId!),
    enabled: Boolean(userId),
  });
}

export function useRevokeUserSession() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ userId, sessionId }: { userId: string | number; sessionId: string }) =>
      UsersService.revokeUserSession(userId, sessionId),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({
        queryKey: rbacQueryKeys.userSessions(variables.userId),
      });
    },
  });
}

export function useRevokeAllUserSessions() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (userId: string | number) => UsersService.revokeAllUserSessions(userId),
    onSuccess: (_data, userId) => {
      void queryClient.invalidateQueries({
        queryKey: rbacQueryKeys.userSessions(userId),
      });
    },
  });
}

export function useTeams(includeInactive = false) {
  return useQuery({
    queryKey: queryKeys.teams.list(includeInactive),
    queryFn: () => TeamsService.listTeams(includeInactive),
    staleTime: RBAC_STALE_TIME_MS,
  });
}

export function useTeamDetail(teamId: number | null) {
  return useQuery({
    queryKey: queryKeys.teams.detail(teamId ?? 0),
    queryFn: () => TeamsService.getTeam(teamId!),
    enabled: teamId != null,
  });
}

export function useCreateTeam() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: TeamCreateInput) => TeamsService.createTeam(input),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.all });
    },
  });
}

export function useUpdateTeam() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ teamId, input }: { teamId: number; input: TeamUpdateInput }) =>
      TeamsService.updateTeam(teamId, input),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.all });
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.detail(variables.teamId) });
    },
  });
}

export function useDeleteTeam() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (teamId: number) => TeamsService.deleteTeam(teamId),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.all });
    },
  });
}

export function useAddTeamMember() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ teamId, input }: { teamId: number; input: TeamMemberInput }) =>
      TeamsService.addMember(teamId, input),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.all });
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.detail(variables.teamId) });
    },
  });
}

export function useRemoveTeamMember() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ teamId, memberUserId }: { teamId: number; memberUserId: number }) =>
      TeamsService.removeMember(teamId, memberUserId),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.all });
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.detail(variables.teamId) });
    },
  });
}

export function useReplaceTeamRoles() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ teamId, input }: { teamId: number; input: TeamRoleIdsInput }) =>
      TeamsService.replaceTeamRoles(teamId, input),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.all });
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.detail(variables.teamId) });
      invalidateRbacQueries(queryClient);
    },
  });
}
