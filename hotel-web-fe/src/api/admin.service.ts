import { HTTPError } from 'ky';
import { api, APIError } from './client';
import {
  Role,
  Permission,
  RoleInput,
  PermissionInput,
  AssignRoleInput,
  AssignPermissionInput,
  RolePermissionIdsInput,
  UserRoleIdsInput,
  RoleWithPermissions,
  RbacSnapshot,
  RouteAccessPolicy,
  RouteAccessPolicyInput,
  User,
  UserWithRolesAndPermissions,
} from '../types';

export interface RoleExtended extends Role {
  display_name?: string;
  is_system_role?: boolean;
  priority?: number;
}

export interface RoleInputExtended extends RoleInput {
  display_name?: string;
  priority?: number;
}

export interface CloneRoleInput {
  name?: string;
  display_name?: string;
  description?: string;
  priority?: number;
}

export interface ClonedRoleResponse extends RoleExtended {
  permissions: Permission[];
}
import { withRetry } from '../utils/retry';

export interface SystemSetting {
  id: number;
  key: string;
  value: string;
  description?: string | null;
  category?: string | null;
  value_type?: string | null;
  is_public?: boolean;
  /** The seeded default the key can be reset to; absent on older databases. */
  default_value?: string | null;
  created_at: string;
  updated_at: string;
}

/** Key/value pair from the unauthenticated `settings/public` endpoint. */
export type PublicSetting = Pick<SystemSetting, 'key' | 'value'>;

export interface SeasonalThemeSchedule {
  id: number;
  season: string;
  label: string;
  starts_at: string;
  ends_at: string;
  priority: number;
  auto_revert_to: string;
  enabled: boolean;
  created_by?: number | null;
  created_at: string;
  updated_at: string;
}

export interface CreateSeasonalScheduleInput {
  season: string;
  label?: string;
  starts_at: string;
  ends_at: string;
  priority?: number;
  auto_revert_to?: string;
  enabled?: boolean;
}

export type UpdateSeasonalScheduleInput = Partial<CreateSeasonalScheduleInput>;

export interface ApplySeasonalPresetsResult {
  created: SeasonalThemeSchedule[];
  skipped: number;
}

const PUBLIC_SETTINGS_TIMEOUT_MS = 3_000;

export class AdminService {
  // RBAC Operations
  static async getRbacSnapshot(): Promise<RbacSnapshot> {
    return await withRetry(
      () => api.get('rbac/snapshot').json<RbacSnapshot>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async getRouteAccessPolicies(): Promise<RouteAccessPolicy[]> {
    return await withRetry(
      () => api.get('rbac/route-policies').json<RouteAccessPolicy[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async updateRouteAccessPolicy(
    routeId: string,
    input: RouteAccessPolicyInput
  ): Promise<RouteAccessPolicy> {
    return await api.put(`rbac/route-policies/${routeId}`, { json: input }).json<RouteAccessPolicy>();
  }

  static async getAllRoles(): Promise<RoleExtended[]> {
    return await withRetry(
      () => api.get('rbac/roles').json<RoleExtended[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async createRole(roleData: RoleInputExtended): Promise<RoleExtended> {
    return await api.post('rbac/roles', { json: roleData }).json<RoleExtended>();
  }

  static async cloneRole(roleId: string | number, input?: CloneRoleInput): Promise<ClonedRoleResponse> {
    return await api.post(`rbac/roles/${roleId}/clone`, { json: input ?? {} }).json<ClonedRoleResponse>();
  }

  static async updateRole(roleId: string, roleData: RoleInputExtended): Promise<RoleExtended> {
    return await api.put(`rbac/roles/${roleId}`, { json: roleData }).json<RoleExtended>();
  }

  static async deleteRole(roleId: string): Promise<void> {
    await api.delete(`rbac/roles/${roleId}`);
  }

  static async getAllPermissions(): Promise<Permission[]> {
    return await withRetry(
      () => api.get('rbac/permissions').json<Permission[]>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async createPermission(permissionData: PermissionInput): Promise<Permission> {
    return await api.post('rbac/permissions', { json: permissionData }).json<Permission>();
  }

  static async updatePermission(permissionId: string, permissionData: PermissionInput): Promise<Permission> {
    return await api.put(`rbac/permissions/${permissionId}`, { json: permissionData }).json<Permission>();
  }

  static async deletePermission(permissionId: string): Promise<void> {
    await api.delete(`rbac/permissions/${permissionId}`);
  }

  static async assignPermissionToRole(assignData: AssignPermissionInput): Promise<void> {
    await api.post('rbac/roles/permissions', { json: assignData });
  }

  static async removePermissionFromRole(roleId: string, permissionId: string): Promise<void> {
    await api.delete(`rbac/roles/${roleId}/permissions/${permissionId}`);
  }

  static async replaceRolePermissions(roleId: string, input: RolePermissionIdsInput): Promise<void> {
    await api.put(`rbac/roles/${roleId}/permissions`, { json: input });
  }

  static async getRolePermissions(roleId: string): Promise<RoleWithPermissions> {
    return await api.get(`rbac/roles/${roleId}/permissions`).json<RoleWithPermissions>();
  }

  // System Settings
  static async getSystemSettings(): Promise<SystemSetting[]> {
    return await api.get('settings').json<SystemSetting[]>();
  }

  /**
   * Settings the backend marks `is_public` (hotel identity, check-in/out times,
   * currency, code lists). No authentication required, so the login screen can
   * read them. Called during boot — a short timeout keeps an unreachable or
   * slow backend from delaying the first paint.
   */
  static async getPublicSettings(): Promise<PublicSetting[]> {
    return await api
      .get('settings/public', { timeout: PUBLIC_SETTINGS_TIMEOUT_MS, retry: 0 })
      .json<PublicSetting[]>();
  }

  static async updateSystemSetting(key: string, value: string): Promise<SystemSetting> {
    return await api.patch(`settings/${key}`, { json: { value } }).json<SystemSetting>();
  }

  /** Restore a setting to its seeded default. 400 when the key has none. */
  static async resetSystemSetting(key: string): Promise<SystemSetting> {
    return await api.post(`settings/${key}/reset`).json<SystemSetting>();
  }

  static async getSeasonalSchedules(): Promise<SeasonalThemeSchedule[]> {
    return await api.get('settings/seasonal-schedules').json<SeasonalThemeSchedule[]>();
  }

  static async createSeasonalSchedule(
    input: CreateSeasonalScheduleInput,
  ): Promise<SeasonalThemeSchedule> {
    return await api
      .post('settings/seasonal-schedules', { json: input })
      .json<SeasonalThemeSchedule>();
  }

  static async updateSeasonalSchedule(
    id: number,
    input: UpdateSeasonalScheduleInput,
  ): Promise<SeasonalThemeSchedule> {
    return await api
      .patch(`settings/seasonal-schedules/${id}`, { json: input })
      .json<SeasonalThemeSchedule>();
  }

  static async deleteSeasonalSchedule(id: number): Promise<void> {
    await api.delete(`settings/seasonal-schedules/${id}`);
  }

  static async applySeasonalPresets(year?: number): Promise<ApplySeasonalPresetsResult> {
    return await api
      .post('settings/seasonal-schedules/apply-presets', { json: { year } })
      .json<ApplySeasonalPresetsResult>();
  }
}
