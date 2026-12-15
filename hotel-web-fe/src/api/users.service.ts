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
  static async assignRoleToUser(assignData: AssignRoleInput): Promise<void> {
    await api.post('users/roles', { json: assignData });
  }

  static async removeRoleFromUser(userId: string, roleId: string): Promise<void> {
    await api.delete(`users/${userId}/roles/${roleId}`);
  }

  static async replaceUserRoles(userId: string, input: UserRoleIdsInput): Promise<void> {
    await api.put(`users/${userId}/roles`, { json: input });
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
