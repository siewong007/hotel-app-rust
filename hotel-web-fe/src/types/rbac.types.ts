// RBAC (Role-Based Access Control) type definitions
import type { User } from './auth.types';

export interface Role {
  id: number;
  name: string;
  description?: string;
  created_at: string;
}

export interface Permission {
  id: number;
  name: string;
  resource: string;
  action: string;
  description?: string;
  created_at: string;
  /** Seeded with the app and immutable; only custom permissions can be edited or deleted. */
  is_system_permission?: boolean;
}

export interface RoleInput {
  name: string;
  description?: string;
}

export interface PermissionInput {
  name: string;
  resource: string;
  action: string;
  description?: string;
}

export interface AssignRoleInput {
  user_id: string;
  role_id: number;
}

export interface AssignPermissionInput {
  role_id: number;
  permission_id: number;
}

export interface RolePermissionIdsInput {
  permission_ids: number[];
}

export interface UserRoleIdsInput {
  role_ids: number[];
}

export interface RolePermissionAssignment {
  role_id: number;
  permission_id: number;
}

export interface UserRoleAssignment {
  user_id: number | string;
  role_id: number;
}

export interface RbacSnapshot {
  roles: Role[];
  permissions: Permission[];
  users: User[];
  role_permissions: RolePermissionAssignment[];
  user_roles: UserRoleAssignment[];
  route_policies: RouteAccessPolicy[];
}

export interface RoleWithPermissions {
  role: Role;
  permissions: Permission[];
}

export interface UserWithRolesAndPermissions {
  user: User;
  roles: Role[];
  permissions: Permission[];
}

export interface RouteAccessPolicy {
  route_id: string;
  path: string;
  nav_label?: string;
  nav_group?: string;
  required_permissions: string[];
  required_roles: string[];
  excluded_roles: string[];
  nav_permissions: string[];
  nav_roles: string[];
  nav_excluded_roles: string[];
  is_navigation: boolean;
}

export interface RouteAccessPolicyInput {
  nav_label?: string;
  nav_group?: string;
  required_permissions: string[];
  required_roles: string[];
  excluded_roles: string[];
  nav_permissions: string[];
  nav_roles: string[];
  nav_excluded_roles: string[];
  is_navigation: boolean;
}

export interface Team {
  id: number;
  code: string;
  name: string;
  description: string | null;
  is_active: boolean;
  created_at: string;
  updated_at: string;
}

export interface TeamSummary extends Team {
  member_count: number;
  role_count: number;
}

export interface TeamMember {
  user_id: number;
  username: string;
  full_name: string | null;
  email: string;
  is_lead: boolean;
  joined_at: string;
  expires_at: string | null;
  added_by: number | null;
}

export interface TeamRole {
  role_id: number;
  name: string;
  display_name: string;
  priority: number;
  granted_at: string;
  granted_by: number | null;
}

export interface TeamDetail {
  team: Team;
  members: TeamMember[];
  roles: TeamRole[];
}

export interface TeamCreateInput {
  code: string;
  name: string;
  description?: string | null;
}

export interface TeamUpdateInput {
  name?: string | null;
  description?: string | null;
  is_active?: boolean;
}

export interface TeamMemberInput {
  user_id: number;
  is_lead?: boolean;
  expires_at?: string | null;
}

export interface TeamRoleIdsInput {
  role_ids: number[];
}
