import { useMutation, useQueries, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  AdminService,
  type CloneRoleInput,
  type RoleInputExtended,
} from '../../../../../api/admin.service';
import {
  TeamsService,
  type BulkTeamMembersInput,
} from '../../../../../api/teams.service';
import {
  UsersService,
  type AssignRoleWithExpiryInput,
  type BulkUserRolesInput,
  type BulkUserStatusInput,
  type CreateRbacUserInput,
  type InviteUserInput,
  type UpdateRbacUserInput,
  type UserPermissionItemInput,
  type UserRoleIdsWithExpiryInput,
} from '../../../../../api/users.service';
import { queryStaleTime } from '../../../../../api/queryConfig';
import { queryKeys } from '../../../../../api/queryKeys';
import type {
  PermissionInput,
  RolePermissionIdsInput,
  RouteAccessPolicyInput,
  TeamCreateInput,
  TeamDetail,
  TeamMemberInput,
  TeamRoleIdsInput,
  TeamUpdateInput,
} from '../../../../../types';

const RBAC_STALE_TIME_MS = queryStaleTime.long;

export const rbacQueryKeys = queryKeys.rbac;

export const rbacLocalQueryKeys = {
  accessBreakdown: (userId: string | number) => ['rbac', 'access-breakdown', String(userId)] as const,
  userPermissions: (userId: string | number) => ['rbac', 'user-permissions', String(userId)] as const,
};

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
    mutationFn: (input: RoleInputExtended) => AdminService.createRole(input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useCloneRole() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ roleId, input }: { roleId: string | number; input?: CloneRoleInput }) =>
      AdminService.cloneRole(roleId, input),
    onSuccess: () => invalidateRbacQueries(queryClient),
  });
}

export function useUpdateRole() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ roleId, input }: { roleId: string; input: RoleInputExtended }) =>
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
    mutationFn: ({ userId, input }: { userId: string; input: UserRoleIdsWithExpiryInput }) =>
      UsersService.replaceUserRoles(userId, input),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(variables.userId) });
      void queryClient.invalidateQueries({ queryKey: rbacLocalQueryKeys.accessBreakdown(variables.userId) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useAssignRoleToUser() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: AssignRoleWithExpiryInput) => UsersService.assignRoleToUser(input),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(String(variables.user_id)) });
      void queryClient.invalidateQueries({ queryKey: rbacLocalQueryKeys.accessBreakdown(variables.user_id) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useRemoveRoleFromUser() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ userId, roleId }: { userId: string | number; roleId: string | number }) =>
      UsersService.removeRoleFromUser(userId, roleId),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(String(variables.userId)) });
      void queryClient.invalidateQueries({ queryKey: rbacLocalQueryKeys.accessBreakdown(variables.userId) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useUserAccessBreakdown(userId?: string | number | null) {
  return useQuery({
    queryKey: rbacLocalQueryKeys.accessBreakdown(userId ?? 'unknown'),
    queryFn: () => UsersService.getUserAccessBreakdown(userId!),
    enabled: userId != null && userId !== '',
  });
}

export function useUserPermissions(userId?: string | number | null) {
  return useQuery({
    queryKey: rbacLocalQueryKeys.userPermissions(userId ?? 'unknown'),
    queryFn: () => UsersService.getUserPermissions(userId!),
    enabled: userId != null && userId !== '',
  });
}

export function useReplaceUserPermissions() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ userId, permissions }: { userId: string | number; permissions: UserPermissionItemInput[] }) =>
      UsersService.replaceUserPermissions(userId, permissions),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: rbacLocalQueryKeys.userPermissions(variables.userId) });
      void queryClient.invalidateQueries({ queryKey: rbacLocalQueryKeys.accessBreakdown(variables.userId) });
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(String(variables.userId)) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useResetUserMfa() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (userId: string | number) => UsersService.resetMfa(userId),
    onSuccess: (_data, userId) => {
      void queryClient.invalidateQueries({ queryKey: rbacLocalQueryKeys.accessBreakdown(userId) });
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(String(userId)) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useForcePasswordReset() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (userId: string | number) => UsersService.forcePasswordReset(userId),
    onSuccess: (_data, userId) => {
      void queryClient.invalidateQueries({ queryKey: rbacLocalQueryKeys.accessBreakdown(userId) });
      void queryClient.invalidateQueries({ queryKey: rbacQueryKeys.user(String(userId)) });
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useBulkUserRoles() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: BulkUserRolesInput) => UsersService.bulkRoles(input),
    onSuccess: () => {
      invalidateRbacQueries(queryClient);
    },
  });
}

export function useBulkUserStatus() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: BulkUserStatusInput) => UsersService.bulkStatus(input),
    onSuccess: () => {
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

export function useTeamDetailsMap(teamIds: number[]): Record<number, TeamDetail> {
  const queries = useQueries({
    queries: teamIds.map((teamId) => ({
      queryKey: queryKeys.teams.detail(teamId),
      queryFn: () => TeamsService.getTeam(teamId),
      staleTime: RBAC_STALE_TIME_MS,
    })),
  });

  const result: Record<number, TeamDetail> = {};
  teamIds.forEach((teamId, idx) => {
    const data = queries[idx]?.data;
    if (data) {
      result[teamId] = data;
    }
  });
  return result;
}

export function useBulkTeamMembers() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ teamId, input }: { teamId: number; input: BulkTeamMembersInput }) =>
      TeamsService.bulkMembers(teamId, input),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.all });
      void queryClient.invalidateQueries({ queryKey: queryKeys.teams.detail(variables.teamId) });
      invalidateRbacQueries(queryClient);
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
