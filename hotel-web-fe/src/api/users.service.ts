import { api, toApiError } from './client';
import { t } from '../i18n';
import { SKIP_API_NOTIFICATION_HEADER } from '../utils/apiNotifications';
import {
  AssignRoleInput,
  PasswordUpdate,
  User,
  UserProfile,
  UserProfileUpdate,
  UserRoleIdsInput,
  UserSessionInfo,
  UserWithRolesAndPermissions,
} from '../types';
import { withRetry } from '../utils/retry';

export interface CreateRbacUserInput {
  username: string;
  email: string;
  password: string;
  full_name?: string;
  phone?: string;
  role_ids?: number[];
}

export interface UpdateRbacUserInput {
  username?: string;
  email?: string;
  full_name?: string;
  phone?: string;
  is_active?: boolean;
  password?: string;
}

export interface InviteUserInput {
  username: string;
  email: string;
  full_name?: string;
  phone?: string;
  role_ids?: number[];
}

export interface InviteUserResponse {
  user: User;
  invite_url: string;
  expires_at: string;
}

export interface StaffDirectoryQuery {
  search?: string;
  status?: 'active' | 'suspended' | 'locked';
  role?: string;
  page?: number;
  page_size?: number;
  sort_by?: string;
  sort_order?: 'asc' | 'desc';
  sort?: string;
}

export interface UserExtended extends User {
  two_factor_enabled?: boolean;
  locked_until?: string | null;
  failed_login_attempts?: number;
  must_change_password?: boolean;
  passkey_count?: number;
}

export interface StaffDirectoryEntry {
  id: number;
  username: string;
  email: string;
  full_name: string | null;
  phone: string | null;
  is_active: boolean;
  is_verified: boolean;
  is_locked: boolean;
  is_super_admin: boolean;
  last_login_at: string | null;
  two_factor_enabled?: boolean;
  locked_until?: string | null;
  failed_login_attempts?: number;
  must_change_password?: boolean;
  passkey_count?: number;
  roles: string[];
  created_at: string;
  updated_at: string;
}

export interface StaffDirectoryResponse {
  data: StaffDirectoryEntry[];
  total: number;
  page: number;
  page_size: number;
  total_pages: number;
}

export interface AssignRoleWithExpiryInput extends AssignRoleInput {
  expires_at?: string | null;
}

export interface UserRoleIdsWithExpiryInput extends UserRoleIdsInput {
  expires_at?: string | null;
}

export type UserPermissionEffect = 'allow' | 'deny';

export interface UserPermissionDetail {
  user_id: number;
  permission_id: number;
  permission_name: string;
  resource: string;
  action: string;
  description: string | null;
  effect: UserPermissionEffect;
  expires_at: string | null;
  assigned_at: string | null;
  assigned_by: number | null;
  is_expired: boolean;
}

export interface UserPermissionItemInput {
  permission_id: number;
  effect: UserPermissionEffect;
  expires_at?: string | null;
}

export interface DirectRoleAssignment {
  role_id: number;
  name: string;
  display_name: string;
  description: string | null;
  is_system_role: boolean;
  priority: number;
  assigned_at: string | null;
  assigned_by: number | null;
  expires_at: string | null;
  is_expired: boolean;
}

export interface TeamConferredRole {
  role_id: number;
  name: string;
  display_name: string;
  is_system_role: boolean;
  priority: number;
}

export interface TeamAccessBreakdown {
  team_id: number;
  code: string;
  name: string;
  is_lead: boolean;
  joined_at: string;
  expires_at: string | null;
  roles: TeamConferredRole[];
}

export interface PermissionSource {
  source_type: 'role' | 'team' | 'direct_allow' | 'manage_wildcard' | string;
  source_id: number | null;
  source_name: string | null;
  role_name: string | null;
  expires_at: string | null;
}

export interface EffectivePermissionWithProvenance {
  permission_id: number;
  name: string;
  resource: string;
  action: string;
  description: string | null;
  sources: PermissionSource[];
}

export interface DeniedPermissionEntry {
  permission_id: number;
  name: string;
  resource: string;
  action: string;
  description: string | null;
  expires_at: string | null;
  assigned_at: string | null;
  assigned_by: number | null;
}

export interface UserSecurityPosture {
  two_factor_enabled: boolean;
  passkey_count: number;
  is_locked: boolean;
  locked_until: string | null;
  failed_login_attempts: number;
  last_login_at: string | null;
  password_changed_at: string | null;
  must_change_password: boolean;
  password_reset_required_at: string | null;
  active_session_count: number;
}

export interface UserAccessBreakdown {
  user_id: number;
  username: string;
  is_super_admin: boolean;
  is_active: boolean;
  direct_roles: DirectRoleAssignment[];
  teams: TeamAccessBreakdown[];
  user_permissions: UserPermissionDetail[];
  effective_permissions: EffectivePermissionWithProvenance[];
  denied_permissions: DeniedPermissionEntry[];
  security_posture: UserSecurityPosture;
}

export interface BulkUserRolesInput {
  user_ids: number[];
  role_ids: number[];
  mode?: 'replace' | 'add' | 'remove';
  expires_at?: string | null;
}

export interface BulkUserStatusInput {
  user_ids: number[];
  action: 'suspend' | 'reactivate' | 'unlock';
}

export interface BulkUserOpFailure {
  user_id: number;
  error: string;
}

export interface BulkUserOpResult {
  succeeded: number[];
  failed: BulkUserOpFailure[];
}

/**
 * The user domain: the signed-in user's own profile, plus administration of
 * other users and their role membership.
 *
 * Passkeys, sessions and 2FA remain in `AuthService` — they are credentials,
 * not user records.
 */
export class UsersService {
  // Current user's profile
  static async getUserProfile(): Promise<UserProfile> {
    return await api.get('profile').json<UserProfile>();
  }

  static async updateUserProfile(data: UserProfileUpdate): Promise<UserProfile> {
    return await api.patch('profile', { json: data }).json<UserProfile>();
  }

  static async updatePassword(data: PasswordUpdate): Promise<void> {
    // The profile page renders its own specific message (wrong current
    // password, policy violations), so suppress the generic global toast.
    await api.post('profile/password', {
      json: data,
      headers: { [SKIP_API_NOTIFICATION_HEADER]: 'true' },
    });
  }

  // User administration
  static async getAllUsers(): Promise<User[]> {
    return await withRetry(
      () => api.get('users').json<User[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async createUser(userData: CreateRbacUserInput): Promise<User> {
    return await api.post('users', { json: userData }).json<User>();
  }

  static async getUserRolesAndPermissions(userId: string): Promise<UserWithRolesAndPermissions> {
    return await withRetry(
      () => api.get(`users/${userId}`).json<UserWithRolesAndPermissions>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async updateUser(userId: string, userData: UpdateRbacUserInput): Promise<User> {
    return await api.patch(`users/${userId}`, { json: userData }).json<User>();
  }

  static async deleteUser(userId: string): Promise<void> {
    await api.delete(`users/${userId}`);
  }

  // Role membership
  static async assignRoleToUser(
    assignData: AssignRoleInput & { expires_at?: string | null },
  ): Promise<void> {
    await api.post('users/roles', { json: assignData });
  }

  static async removeRoleFromUser(userId: string | number, roleId: string | number): Promise<void> {
    await api.delete(`users/${userId}/roles/${roleId}`);
  }

  static async replaceUserRoles(
    userId: string | number,
    input: UserRoleIdsWithExpiryInput,
  ): Promise<void> {
    await api.put(`users/${userId}/roles`, { json: input });
  }

  static async getUserPermissions(userId: string | number): Promise<UserPermissionDetail[]> {
    try {
      return await withRetry(
        () => api.get(`users/${userId}/permissions`).json<UserPermissionDetail[]>(),
        { maxAttempts: 3, initialDelay: 1000 },
      );
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async replaceUserPermissions(
    userId: string | number,
    permissions: UserPermissionItemInput[],
  ): Promise<{ success?: boolean }> {
    try {
      return await api
        .put(`users/${userId}/permissions`, { json: { permissions } })
        .json<{ success?: boolean }>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getUserAccessBreakdown(userId: string | number): Promise<UserAccessBreakdown> {
    try {
      return await withRetry(
        () => api.get(`users/${userId}/access-breakdown`).json<UserAccessBreakdown>(),
        { maxAttempts: 3, initialDelay: 1000 },
      );
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async resetMfa(userId: string | number): Promise<UserExtended> {
    try {
      return await api.post(`users/${userId}/reset-mfa`).json<UserExtended>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async forcePasswordReset(userId: string | number): Promise<UserExtended> {
    try {
      return await api.post(`users/${userId}/force-password-reset`).json<UserExtended>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async bulkRoles(input: BulkUserRolesInput): Promise<BulkUserOpResult> {
    try {
      return await api.post('users/bulk-roles', { json: input }).json<BulkUserOpResult>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async bulkStatus(input: BulkUserStatusInput): Promise<BulkUserOpResult> {
    try {
      return await api.post('users/bulk-status', { json: input }).json<BulkUserOpResult>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getDirectory(params?: StaffDirectoryQuery): Promise<StaffDirectoryResponse> {
    try {
      const searchParams: Record<string, string | number> = {};
      if (params?.search) searchParams.search = params.search;
      if (params?.status) searchParams.status = params.status;
      if (params?.role) searchParams.role = params.role;
      if (params?.page) searchParams.page = params.page;
      if (params?.page_size) searchParams.page_size = params.page_size;
      if (params?.sort_by) searchParams.sort_by = params.sort_by;
      if (params?.sort_order) searchParams.sort_order = params.sort_order;
      if (params?.sort) searchParams.sort = params.sort;
      return await withRetry(
        () => api.get('users/directory', { searchParams }).json<StaffDirectoryResponse>(),
        { maxAttempts: 3, initialDelay: 1000 },
      );
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  // Staff lifecycle & sessions
  static async inviteUser(input: InviteUserInput): Promise<InviteUserResponse> {
    try {
      return await api.post('users/invite', { json: input }).json<InviteUserResponse>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async resendInvite(userId: string | number): Promise<InviteUserResponse> {
    try {
      return await api.post(`users/${userId}/resend-invite`).json<InviteUserResponse>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async suspendUser(userId: string | number): Promise<User> {
    try {
      return await api.post(`users/${userId}/suspend`).json<User>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async reactivateUser(userId: string | number): Promise<User> {
    try {
      return await api.post(`users/${userId}/reactivate`).json<User>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async unlockUser(userId: string | number): Promise<User> {
    try {
      return await api.post(`users/${userId}/unlock`).json<User>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getUserSessions(userId: string | number): Promise<UserSessionInfo[]> {
    try {
      return await api.get(`users/${userId}/sessions`).json<UserSessionInfo[]>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async revokeAllUserSessions(userId: string | number): Promise<void> {
    try {
      await api.delete(`users/${userId}/sessions`);
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async revokeUserSession(userId: string | number, sessionId: string): Promise<void> {
    try {
      await api.delete(`users/${userId}/sessions/${sessionId}`);
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }
}
