//! Role-Based Access Control models

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::models::{User, UserResponse};

/// Role entity
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Role {
    pub id: i64,
    pub name: String,
    pub display_name: String,
    pub description: Option<String>,
    pub is_system_role: bool,
    pub priority: i32,
    pub created_at: DateTime<Utc>,
}

/// Input for creating/updating a role
#[derive(Debug, Serialize, Deserialize)]
pub struct RoleInput {
    pub name: String,
    pub description: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub priority: Option<i32>,
}

/// Optional overrides when cloning an existing role
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct CloneRoleInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<i32>,
}

/// Cloned role response exposing both role fields and copied permissions
#[derive(Debug, Serialize, Deserialize)]
pub struct ClonedRoleResponse {
    #[serde(flatten)]
    pub role: Role,
    pub permissions: Vec<Permission>,
}

/// Permission entity
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Permission {
    pub id: i64,
    pub name: String,
    pub resource: String,
    pub action: String,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Seeded with the app and immutable; only custom permissions can be
    /// edited or deleted.
    pub is_system_permission: bool,
}

/// Input for creating a permission
#[derive(Debug, Serialize, Deserialize)]
pub struct PermissionInput {
    pub name: String,
    pub resource: String,
    pub action: String,
    pub description: Option<String>,
}

/// Input for assigning a role to a user
#[derive(Debug, Serialize, Deserialize)]
pub struct AssignRoleInput {
    pub user_id: i64,
    pub role_id: i64,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
}

/// Input for assigning a permission to a role
#[derive(Debug, Serialize, Deserialize)]
pub struct AssignPermissionInput {
    pub role_id: i64,
    pub permission_id: i64,
}

/// Bulk input for replacing a role's permissions
#[derive(Debug, Serialize, Deserialize)]
pub struct RolePermissionIdsInput {
    pub permission_ids: Vec<i64>,
}

/// Bulk input for replacing a user's roles
#[derive(Debug, Serialize, Deserialize)]
pub struct UserRoleIdsInput {
    pub role_ids: Vec<i64>,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
}

/// Role-permission join row
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct RolePermissionAssignment {
    pub role_id: i64,
    pub permission_id: i64,
}

/// User-role join row
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct UserRoleAssignment {
    pub user_id: i64,
    pub role_id: i64,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
}

/// Direct user-permission override join row (allow or deny, optional expiry)
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct UserPermissionAssignment {
    pub user_id: i64,
    pub permission_id: i64,
    pub effect: String,
    pub expires_at: Option<DateTime<Utc>>,
    pub assigned_at: Option<DateTime<Utc>>,
    pub assigned_by: Option<i64>,
}

/// Enriched direct user-permission override entry
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct UserPermissionDetail {
    pub user_id: i64,
    pub permission_id: i64,
    pub permission_name: String,
    pub resource: String,
    pub action: String,
    pub description: Option<String>,
    pub effect: String,
    pub expires_at: Option<DateTime<Utc>>,
    pub assigned_at: Option<DateTime<Utc>>,
    pub assigned_by: Option<i64>,
    pub is_expired: bool,
}

fn default_user_permission_effect() -> String {
    "allow".to_string()
}

/// One direct permission override item in `PUT /api/users/{user_id}/permissions`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPermissionItemInput {
    pub permission_id: i64,
    #[serde(default = "default_user_permission_effect")]
    pub effect: String,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
}

/// Replacement payload for `PUT /api/users/{user_id}/permissions`
#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ReplaceUserPermissionsInput {
    Wrapped {
        #[serde(alias = "items", alias = "user_permissions")]
        permissions: Vec<UserPermissionItemInput>,
    },
    List(Vec<UserPermissionItemInput>),
}

impl ReplaceUserPermissionsInput {
    pub fn into_items(self) -> Vec<UserPermissionItemInput> {
        match self {
            Self::Wrapped { permissions } => permissions,
            Self::List(items) => items,
        }
    }
}

/// Snapshot used by the RBAC management UI to avoid N+1 loading
#[derive(Debug, Serialize, Deserialize)]
pub struct RbacSnapshot {
    pub roles: Vec<Role>,
    pub permissions: Vec<Permission>,
    pub users: Vec<UserResponse>,
    pub role_permissions: Vec<RolePermissionAssignment>,
    pub user_roles: Vec<UserRoleAssignment>,
    pub user_permissions: Vec<UserPermissionAssignment>,
    pub route_policies: Vec<RouteAccessPolicy>,
}

/// Direct role grant details in the effective permission inspector
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct DirectRoleAssignment {
    pub role_id: i64,
    pub name: String,
    pub display_name: String,
    pub description: Option<String>,
    pub is_system_role: bool,
    pub priority: i32,
    pub assigned_at: Option<DateTime<Utc>>,
    pub assigned_by: Option<i64>,
    pub expires_at: Option<DateTime<Utc>>,
    pub is_expired: bool,
}

/// Role conferred through an active team membership
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct TeamConferredRole {
    pub role_id: i64,
    pub name: String,
    pub display_name: String,
    pub is_system_role: bool,
    pub priority: i32,
}

/// Active team membership and its conferred roles
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamAccessBreakdown {
    pub team_id: i64,
    pub code: String,
    pub name: String,
    pub is_lead: bool,
    pub joined_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub roles: Vec<TeamConferredRole>,
}

/// Source provenance for one effective permission
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionSource {
    /// `"role"`, `"team"`, `"direct_allow"`, or `"manage_wildcard"`
    pub source_type: String,
    pub source_id: Option<i64>,
    pub source_name: Option<String>,
    pub role_name: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
}

/// Effective permission with full provenance
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectivePermissionWithProvenance {
    pub permission_id: i64,
    pub name: String,
    pub resource: String,
    pub action: String,
    pub description: Option<String>,
    pub sources: Vec<PermissionSource>,
}

/// Active direct `deny` permission entry
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct DeniedPermissionEntry {
    pub permission_id: i64,
    pub name: String,
    pub resource: String,
    pub action: String,
    pub description: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub assigned_at: Option<DateTime<Utc>>,
    pub assigned_by: Option<i64>,
}

/// Account security posture summary for a staff member
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSecurityPosture {
    pub two_factor_enabled: bool,
    pub passkey_count: i64,
    pub is_locked: bool,
    pub locked_until: Option<DateTime<Utc>>,
    pub failed_login_attempts: i32,
    pub last_login_at: Option<DateTime<Utc>>,
    pub password_changed_at: Option<DateTime<Utc>>,
    pub must_change_password: bool,
    pub password_reset_required_at: Option<DateTime<Utc>>,
    pub active_session_count: i64,
}

/// Full effective permission inspector payload (`GET /api/users/{user_id}/access-breakdown`)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserAccessBreakdown {
    pub user_id: i64,
    pub username: String,
    pub is_super_admin: bool,
    pub is_active: bool,
    pub direct_roles: Vec<DirectRoleAssignment>,
    pub teams: Vec<TeamAccessBreakdown>,
    pub user_permissions: Vec<UserPermissionDetail>,
    pub effective_permissions: Vec<EffectivePermissionWithProvenance>,
    pub denied_permissions: Vec<DeniedPermissionEntry>,
    pub security_posture: UserSecurityPosture,
}

/// Role with its permissions
#[derive(Debug, Serialize, Deserialize)]
pub struct RoleWithPermissions {
    pub role: Role,
    pub permissions: Vec<Permission>,
}

/// User with roles and permissions
#[derive(Debug, Serialize, Deserialize)]
pub struct UserWithRolesAndPermissions {
    pub user: User,
    pub roles: Vec<Role>,
    pub permissions: Vec<Permission>,
}

/// Dynamic frontend route and navigation access policy.
///
/// React owns the route/component registry; the backend owns the RBAC policy
/// attached to each route id. Permission arrays are OR-semantics: a user needs
/// any listed permission unless a listed role also grants access.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RouteAccessPolicy {
    pub route_id: String,
    pub path: String,
    pub nav_label: Option<String>,
    pub nav_group: Option<String>,
    pub required_permissions: Vec<String>,
    pub required_roles: Vec<String>,
    pub excluded_roles: Vec<String>,
    pub nav_permissions: Vec<String>,
    pub nav_roles: Vec<String>,
    pub nav_excluded_roles: Vec<String>,
    pub is_navigation: bool,
}

/// Full replacement input for a route access policy.
#[derive(Debug, Serialize, Deserialize)]
pub struct RouteAccessPolicyInput {
    pub nav_label: Option<String>,
    pub nav_group: Option<String>,
    pub required_permissions: Vec<String>,
    pub required_roles: Vec<String>,
    pub excluded_roles: Vec<String>,
    pub nav_permissions: Vec<String>,
    pub nav_roles: Vec<String>,
    pub nav_excluded_roles: Vec<String>,
    pub is_navigation: bool,
}
