//! RBAC (Role-Based Access Control) repository for database operations

use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::{
    Permission, Role, RolePermissionAssignment, RouteAccessPolicy, RouteAccessPolicyInput,
    UserRoleAssignment, UserWithRolesAndPermissions,
};
use crate::modules::users::repository::UserRepository;
use sqlx::FromRow;
use std::collections::HashSet;

pub struct RbacRepository;

#[derive(Debug, FromRow)]
struct RouteAccessPolicyRow {
    route_id: String,
    path: String,
    nav_label: Option<String>,
    nav_group: Option<String>,
    required_permissions: String,
    required_roles: String,
    excluded_roles: String,
    nav_permissions: String,
    nav_roles: String,
    nav_excluded_roles: String,
    is_navigation: bool,
}

fn parse_string_array(raw: &str, field_name: &str) -> Result<Vec<String>, ApiError> {
    serde_json::from_str::<Vec<String>>(raw).map_err(|e| {
        ApiError::Database(format!(
            "Invalid route access policy JSON in {field_name}: {e}"
        ))
    })
}

fn route_policy_from_row(row: RouteAccessPolicyRow) -> Result<RouteAccessPolicy, ApiError> {
    Ok(RouteAccessPolicy {
        route_id: row.route_id,
        path: row.path,
        nav_label: row.nav_label,
        nav_group: row.nav_group,
        required_permissions: parse_string_array(
            &row.required_permissions,
            "required_permissions",
        )?,
        required_roles: parse_string_array(&row.required_roles, "required_roles")?,
        excluded_roles: parse_string_array(&row.excluded_roles, "excluded_roles")?,
        nav_permissions: parse_string_array(&row.nav_permissions, "nav_permissions")?,
        nav_roles: parse_string_array(&row.nav_roles, "nav_roles")?,
        nav_excluded_roles: parse_string_array(&row.nav_excluded_roles, "nav_excluded_roles")?,
        is_navigation: row.is_navigation,
    })
}

fn json_array(values: &[String]) -> Result<String, ApiError> {
    serde_json::to_string(values)
        .map_err(|e| ApiError::BadRequest(format!("Invalid route policy array: {e}")))
}

impl RbacRepository {
    /// Find all roles
    pub async fn find_all_roles(pool: &DbPool) -> Result<Vec<Role>, ApiError> {
        sqlx::query_as::<_, Role>(
            r#"
            SELECT id, name, description, created_at
            FROM roles
            ORDER BY name
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Find role by ID
    pub async fn find_role_by_id(pool: &DbPool, id: i64) -> Result<Option<Role>, ApiError> {
        sqlx::query_as::<_, Role>(
            "SELECT id, name, description, created_at FROM roles WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Create a new role
    pub async fn create_role(
        pool: &DbPool,
        name: &str,
        description: Option<&str>,
    ) -> Result<Role, ApiError> {
        let display_name = name.replace('_', " ");
        sqlx::query_as::<_, Role>(
            r#"
            INSERT INTO roles (name, display_name, description)
            VALUES ($1, $2, $3)
            RETURNING id, name, description, created_at
            "#,
        )
        .bind(name)
        .bind(display_name)
        .bind(description)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Find all permissions
    pub async fn find_all_permissions(pool: &DbPool) -> Result<Vec<Permission>, ApiError> {
        sqlx::query_as::<_, Permission>(
            r#"
            SELECT id, name, resource, action, description, created_at,
                   COALESCE(is_system_permission, false) AS is_system_permission
            FROM permissions
            ORDER BY resource, action
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Get permissions for a role
    pub async fn get_role_permissions(
        pool: &DbPool,
        role_id: i64,
    ) -> Result<Vec<Permission>, ApiError> {
        sqlx::query_as::<_, Permission>(
            r#"
            SELECT p.id, p.name, p.resource, p.action, p.description, p.created_at,
                   COALESCE(p.is_system_permission, false) AS is_system_permission
            FROM permissions p
            JOIN role_permissions rp ON p.id = rp.permission_id
            WHERE rp.role_id = $1
            ORDER BY p.resource, p.action
            "#,
        )
        .bind(role_id)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Grant `role_id` to `user_id` on behalf of the staff member
    /// `assigned_by`, the one place a staff-made grant is written. A role the
    /// user already holds is left exactly as it is, so `assigned_by` and
    /// `assigned_at` keep answering who first granted it, and when.
    ///
    /// Roles granted at sign-up (a guest account's `guest` role) are written
    /// by the auth repository with no `assigned_by`: no staff member made them.
    pub async fn grant_user_role<'e, E>(
        executor: E,
        user_id: i64,
        role_id: i64,
        assigned_by: i64,
    ) -> Result<(), ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        let sql = format!(
            "INSERT INTO user_roles (user_id, role_id, assigned_by) VALUES ({}, {}, {}) \
             ON CONFLICT (user_id, role_id) DO NOTHING",
            crate::param!(1),
            crate::param!(2),
            crate::param!(3)
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(user_id)
            .bind(role_id)
            .bind(assigned_by)
            .execute(executor)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(())
    }

    /// Assign role to user
    pub async fn assign_role_to_user(
        pool: &DbPool,
        user_id: i64,
        role_id: i64,
        assigned_by: i64,
    ) -> Result<(), ApiError> {
        Self::grant_user_role(pool, user_id, role_id, assigned_by).await
    }

    /// Remove role from user
    pub async fn remove_role_from_user(
        pool: &DbPool,
        user_id: i64,
        role_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query("DELETE FROM user_roles WHERE user_id = $1 AND role_id = $2")
            .bind(user_id)
            .bind(role_id)
            .execute(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(())
    }

    /// Grant `permission_id` to `role_id` on behalf of the staff member
    /// `granted_by`. As with [`Self::grant_user_role`], a permission the role
    /// already holds keeps its original `granted_by` and `granted_at`.
    async fn grant_role_permission<'e, E>(
        executor: E,
        role_id: i64,
        permission_id: i64,
        granted_by: i64,
    ) -> Result<(), ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        let sql = format!(
            "INSERT INTO role_permissions (role_id, permission_id, granted_by) VALUES ({}, {}, {}) \
             ON CONFLICT (role_id, permission_id) DO NOTHING",
            crate::param!(1),
            crate::param!(2),
            crate::param!(3)
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(role_id)
            .bind(permission_id)
            .bind(granted_by)
            .execute(executor)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(())
    }

    /// Assign permission to role
    pub async fn assign_permission_to_role(
        pool: &DbPool,
        role_id: i64,
        permission_id: i64,
        granted_by: i64,
    ) -> Result<(), ApiError> {
        Self::grant_role_permission(pool, role_id, permission_id, granted_by).await
    }

    /// Remove permission from role
    pub async fn remove_permission_from_role(
        pool: &DbPool,
        role_id: i64,
        permission_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query("DELETE FROM role_permissions WHERE role_id = $1 AND permission_id = $2")
            .bind(role_id)
            .bind(permission_id)
            .execute(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(())
    }

    /// Get roles for a user
    pub async fn get_user_roles(pool: &DbPool, user_id: i64) -> Result<Vec<Role>, ApiError> {
        sqlx::query_as::<_, Role>(
            r#"
            SELECT r.id, r.name, r.description, r.created_at
            FROM roles r
            JOIN user_roles ur ON r.id = ur.role_id
            WHERE ur.user_id = $1
            ORDER BY r.name
            "#,
        )
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn create_permission(
        pool: &DbPool,
        name: &str,
        resource: &str,
        action: &str,
        description: Option<&str>,
    ) -> Result<Permission, ApiError> {
        sqlx::query_as::<_, Permission>(
            r#"
            INSERT INTO permissions (name, resource, action, description)
            VALUES ($1, $2, $3, $4)
            RETURNING id, name, resource, action, description, created_at,
                      COALESCE(is_system_permission, false) AS is_system_permission
            "#,
        )
        .bind(name)
        .bind(resource)
        .bind(action)
        .bind(description)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn role_permission_assignments(
        pool: &DbPool,
    ) -> Result<Vec<RolePermissionAssignment>, ApiError> {
        sqlx::query_as::<_, RolePermissionAssignment>(
            "SELECT role_id, permission_id FROM role_permissions ORDER BY role_id, permission_id",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn find_all_route_access_policies(
        pool: &DbPool,
    ) -> Result<Vec<RouteAccessPolicy>, ApiError> {
        let query = r#"
                SELECT
                    route_id,
                    path,
                    nav_label,
                    nav_group,
                    required_permissions::text AS required_permissions,
                    required_roles::text AS required_roles,
                    excluded_roles::text AS excluded_roles,
                    nav_permissions::text AS nav_permissions,
                    nav_roles::text AS nav_roles,
                    nav_excluded_roles::text AS nav_excluded_roles,
                    is_navigation
                FROM route_access_policies
                ORDER BY route_id
            "#;

        let rows = sqlx::query_as::<_, RouteAccessPolicyRow>(query)
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        rows.into_iter().map(route_policy_from_row).collect()
    }

    /// One route's policy, row-locked until the caller's transaction ends, so
    /// an update can validate against and audit the exact row it replaces.
    pub async fn find_route_access_policy_for_update<'e, E>(
        executor: E,
        route_id: &str,
    ) -> Result<Option<RouteAccessPolicy>, ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        let sql = format!(
            "SELECT \
                route_id, \
                path, \
                nav_label, \
                nav_group, \
                required_permissions::text AS required_permissions, \
                required_roles::text AS required_roles, \
                excluded_roles::text AS excluded_roles, \
                nav_permissions::text AS nav_permissions, \
                nav_roles::text AS nav_roles, \
                nav_excluded_roles::text AS nav_excluded_roles, \
                is_navigation \
             FROM route_access_policies \
             WHERE route_id = {} \
             FOR UPDATE",
            crate::param!(1)
        );

        sqlx::query_as::<_, RouteAccessPolicyRow>(sqlx::AssertSqlSafe(sql))
            .bind(route_id)
            .fetch_optional(executor)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?
            .map(route_policy_from_row)
            .transpose()
    }

    /// The subset of `names` that exist as permissions.
    pub async fn existing_permission_names<'e, E>(
        executor: E,
        names: &[String],
    ) -> Result<HashSet<String>, ApiError>
    where
        E: sqlx::PgExecutor<'e>,
    {
        if names.is_empty() {
            return Ok(HashSet::new());
        }

        let sql = format!(
            "SELECT name FROM permissions WHERE name = ANY({})",
            crate::param!(1)
        );
        let found: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(names)
            .fetch_all(executor)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(found.into_iter().collect())
    }

    /// The subset of `names` that exist as roles.
    pub async fn existing_role_names<'e, E>(
        executor: E,
        names: &[String],
    ) -> Result<HashSet<String>, ApiError>
    where
        E: sqlx::PgExecutor<'e>,
    {
        if names.is_empty() {
            return Ok(HashSet::new());
        }

        let sql = format!(
            "SELECT name FROM roles WHERE name = ANY({})",
            crate::param!(1)
        );
        let found: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(names)
            .fetch_all(executor)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(found.into_iter().collect())
    }

    pub async fn update_route_access_policy<'e, E>(
        executor: E,
        route_id: &str,
        input: &RouteAccessPolicyInput,
    ) -> Result<RouteAccessPolicy, ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        let required_permissions = json_array(&input.required_permissions)?;
        let required_roles = json_array(&input.required_roles)?;
        let excluded_roles = json_array(&input.excluded_roles)?;
        let nav_permissions = json_array(&input.nav_permissions)?;
        let nav_roles = json_array(&input.nav_roles)?;
        let nav_excluded_roles = json_array(&input.nav_excluded_roles)?;

        let query = r#"
                UPDATE route_access_policies
                SET
                    nav_label = $2,
                    nav_group = $3,
                    required_permissions = $4::jsonb,
                    required_roles = $5::jsonb,
                    excluded_roles = $6::jsonb,
                    nav_permissions = $7::jsonb,
                    nav_roles = $8::jsonb,
                    nav_excluded_roles = $9::jsonb,
                    is_navigation = $10,
                    updated_at = CURRENT_TIMESTAMP
                WHERE route_id = $1
                RETURNING
                    route_id,
                    path,
                    nav_label,
                    nav_group,
                    required_permissions::text AS required_permissions,
                    required_roles::text AS required_roles,
                    excluded_roles::text AS excluded_roles,
                    nav_permissions::text AS nav_permissions,
                    nav_roles::text AS nav_roles,
                    nav_excluded_roles::text AS nav_excluded_roles,
                    is_navigation
            "#;

        let row = sqlx::query_as::<_, RouteAccessPolicyRow>(query)
            .bind(route_id)
            .bind(&input.nav_label)
            .bind(&input.nav_group)
            .bind(required_permissions)
            .bind(required_roles)
            .bind(excluded_roles)
            .bind(nav_permissions)
            .bind(nav_roles)
            .bind(nav_excluded_roles)
            .bind(input.is_navigation)
            .fetch_optional(executor)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?
            .ok_or_else(|| ApiError::NotFound("Route access policy not found".to_string()))?;

        route_policy_from_row(row)
    }

    pub async fn user_role_assignments(pool: &DbPool) -> Result<Vec<UserRoleAssignment>, ApiError> {
        sqlx::query_as::<_, UserRoleAssignment>(
            "SELECT user_id, role_id FROM user_roles ORDER BY user_id, role_id",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn role_exists(pool: &DbPool, role_id: i64) -> Result<bool, ApiError> {
        let id: Option<i64> = sqlx::query_scalar("SELECT id FROM roles WHERE id = $1")
            .bind(role_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(id.is_some())
    }

    pub async fn role_priority(pool: &DbPool, role_id: i64) -> Result<Option<i64>, ApiError> {
        let query = "SELECT priority::BIGINT FROM roles WHERE id = $1";

        sqlx::query_scalar(query)
            .bind(role_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn max_role_priority_for_user(pool: &DbPool, user_id: i64) -> Result<i64, ApiError> {
        let query = format!(
            "{} SELECT COALESCE(MAX(r.priority), 0)::BIGINT \
             FROM roles r \
             INNER JOIN effective_roles er ON er.role_id = r.id",
            crate::core::rbac_cache::EFFECTIVE_ROLES_CTE
        );

        sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .bind(user_id)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn max_role_priority_for_user_valid_until(
        pool: &DbPool,
        user_id: i64,
        required_end: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<i64, ApiError> {
        let query = "\
            WITH qualifying_roles AS ( \
                SELECT ur.role_id \
                FROM user_roles ur \
                WHERE ur.user_id = $1 \
                  AND (ur.expires_at IS NULL OR ur.expires_at > CURRENT_TIMESTAMP) \
                  AND (ur.expires_at IS NULL OR ($2::timestamptz IS NOT NULL AND ur.expires_at >= $2::timestamptz)) \
                UNION \
                SELECT tr.role_id \
                FROM team_roles tr \
                INNER JOIN team_members tm ON tm.team_id = tr.team_id \
                INNER JOIN teams t ON t.id = tm.team_id \
                WHERE tm.user_id = $1 \
                  AND t.is_active \
                  AND t.deleted_at IS NULL \
                  AND (tm.expires_at IS NULL OR tm.expires_at > CURRENT_TIMESTAMP) \
                  AND (tm.expires_at IS NULL OR ($2::timestamptz IS NOT NULL AND tm.expires_at >= $2::timestamptz)) \
            ) \
            SELECT COALESCE(MAX(r.priority), 0)::BIGINT \
            FROM roles r \
            INNER JOIN qualifying_roles qr ON qr.role_id = r.id";

        sqlx::query_scalar(query)
            .bind(user_id)
            .bind(required_end)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Direct `user_roles` assignments (used when replacing direct role rows).
    pub async fn user_role_ids(pool: &DbPool, user_id: i64) -> Result<Vec<i64>, ApiError> {
        sqlx::query_scalar("SELECT role_id FROM user_roles WHERE user_id = $1")
            .bind(user_id)
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Effective active non-expired role ids (direct roles UNION active team roles).
    pub async fn effective_role_ids(pool: &DbPool, user_id: i64) -> Result<Vec<i64>, ApiError> {
        let query = format!(
            "{} SELECT er.role_id FROM effective_roles er",
            crate::core::rbac_cache::EFFECTIVE_ROLES_CTE
        );
        sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .bind(user_id)
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Effective active non-expired role ids paired with the target's grant
    /// horizon: `None` if any active direct or team grant is permanent
    /// (`expires_at IS NULL`) or no active roles exist, or `Some(max_expires_at)`
    /// when every active grant carries a finite expiry.
    pub async fn effective_role_horizon(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<(Vec<i64>, Option<chrono::DateTime<chrono::Utc>>), ApiError> {
        let query = "\
            SELECT ur.role_id, ur.expires_at \
            FROM user_roles ur \
            WHERE ur.user_id = $1 \
              AND (ur.expires_at IS NULL OR ur.expires_at > CURRENT_TIMESTAMP) \
            UNION ALL \
            SELECT tr.role_id, tm.expires_at \
            FROM team_roles tr \
            INNER JOIN team_members tm ON tm.team_id = tr.team_id \
            INNER JOIN teams t ON t.id = tm.team_id \
            WHERE tm.user_id = $1 \
              AND t.is_active \
              AND t.deleted_at IS NULL \
              AND (tm.expires_at IS NULL OR tm.expires_at > CURRENT_TIMESTAMP)";

        let rows: Vec<(i64, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(query)
            .bind(user_id)
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        let mut role_ids = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut has_permanent = false;
        let mut max_expires: Option<chrono::DateTime<chrono::Utc>> = None;

        for (role_id, expires_at) in rows {
            if seen.insert(role_id) {
                role_ids.push(role_id);
            }
            match expires_at {
                None => has_permanent = true,
                Some(ts) => {
                    max_expires = Some(match max_expires {
                        Some(current) => current.max(ts),
                        None => ts,
                    });
                }
            }
        }

        let horizon = if has_permanent || role_ids.is_empty() {
            None
        } else {
            max_expires
        };
        Ok((role_ids, horizon))
    }

    /// Make `permission_ids` the role's exact permission set, writing only the
    /// difference: dropped permissions are deleted, new ones are granted by
    /// `granted_by`, and kept ones retain their original grant. (Deleting and
    /// re-inserting the whole set would credit every kept permission to
    /// whoever saved last.)
    pub async fn replace_role_permissions(
        pool: &DbPool,
        role_id: i64,
        permission_ids: &[i64],
        granted_by: i64,
    ) -> Result<(), ApiError> {
        let mut tx = pool
            .begin()
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        let sql = format!(
            "DELETE FROM role_permissions WHERE role_id = {} AND permission_id <> ALL({})",
            crate::param!(1),
            crate::param!(2)
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(role_id)
            .bind(permission_ids)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        for permission_id in permission_ids {
            Self::grant_role_permission(&mut *tx, role_id, *permission_id, granted_by).await?;
        }

        tx.commit()
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Make `role_ids` the user's exact set of direct roles, writing only the
    /// difference: dropped roles are deleted, new ones are granted by
    /// `assigned_by`, and kept ones retain their original grant, `expires_at`
    /// included. (Deleting and re-inserting the whole set would credit every
    /// kept role to whoever saved last, and quietly drop its expiry.)
    pub async fn replace_user_roles(
        pool: &DbPool,
        user_id: i64,
        role_ids: &[i64],
        assigned_by: i64,
    ) -> Result<(), ApiError> {
        let mut tx = pool
            .begin()
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        let sql = format!(
            "DELETE FROM user_roles WHERE user_id = {} AND role_id <> ALL({})",
            crate::param!(1),
            crate::param!(2)
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(user_id)
            .bind(role_ids)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        for role_id in role_ids {
            Self::grant_user_role(&mut *tx, user_id, *role_id, assigned_by).await?;
        }

        tx.commit()
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Effective permissions as full [`Permission`] rows — direct roles UNION
    /// team-conferred roles, expiry-filtered, i.e. the same set
    /// `check_permission` enforces. The admin detail view must show what the
    /// account can actually do, not just what its direct role rows grant.
    pub async fn get_user_effective_permissions(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<Vec<Permission>, ApiError> {
        sqlx::query_as::<_, Permission>(sqlx::AssertSqlSafe(format!(
            "{} \
             SELECT DISTINCT p.id, p.name, p.resource, p.action, p.description, p.created_at, \
                    COALESCE(p.is_system_permission, false) AS is_system_permission \
             FROM permissions p \
             INNER JOIN role_permissions rp ON p.id = rp.permission_id \
             INNER JOIN effective_roles er ON er.role_id = rp.role_id \
             ORDER BY p.resource, p.action",
            crate::core::rbac_cache::EFFECTIVE_ROLES_CTE
        )))
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Permission *names* the user effectively holds, as a set — the same
    /// definition `check_permission` enforces (direct roles UNION
    /// team-conferred roles, expiry-filtered).
    ///
    /// Cheaper than [`Self::get_user_effective_permissions`] (one text column,
    /// no ordering, no row mapping) because the escalation guard only ever asks
    /// membership questions.
    pub async fn permission_names_for_user<'e, E>(
        executor: E,
        user_id: i64,
    ) -> Result<HashSet<String>, ApiError>
    where
        E: sqlx::PgExecutor<'e>,
    {
        let names: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "{}{}",
            crate::core::rbac_cache::EFFECTIVE_ROLES_CTE,
            crate::core::rbac_cache::EFFECTIVE_PERMISSIONS_SQL
        )))
        .bind(user_id)
        .fetch_all(executor)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(names.into_iter().collect())
    }

    pub async fn permission_names_for_user_valid_until(
        pool: &DbPool,
        user_id: i64,
        required_end: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<HashSet<String>, ApiError> {
        let names: Vec<String> = sqlx::query_scalar(
            "\
            WITH qualifying_roles AS ( \
                SELECT ur.role_id \
                FROM user_roles ur \
                WHERE ur.user_id = $1 \
                  AND (ur.expires_at IS NULL OR ur.expires_at > CURRENT_TIMESTAMP) \
                  AND (ur.expires_at IS NULL OR ($2::timestamptz IS NOT NULL AND ur.expires_at >= $2::timestamptz)) \
                UNION \
                SELECT tr.role_id \
                FROM team_roles tr \
                INNER JOIN team_members tm ON tm.team_id = tr.team_id \
                INNER JOIN teams t ON t.id = tm.team_id \
                WHERE tm.user_id = $1 \
                  AND t.is_active \
                  AND t.deleted_at IS NULL \
                  AND (tm.expires_at IS NULL OR tm.expires_at > CURRENT_TIMESTAMP) \
                  AND (tm.expires_at IS NULL OR ($2::timestamptz IS NOT NULL AND tm.expires_at >= $2::timestamptz)) \
            ) \
            SELECT DISTINCT p.name \
            FROM permissions p \
            INNER JOIN role_permissions rp ON p.id = rp.permission_id \
            INNER JOIN qualifying_roles qr ON qr.role_id = rp.role_id",
        )
        .bind(user_id)
        .bind(required_end)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(names.into_iter().collect())
    }

    /// Permission names conferred by any of `role_ids`, as a set.
    pub async fn permission_names_for_roles(
        pool: &DbPool,
        role_ids: &[i64],
    ) -> Result<HashSet<String>, ApiError> {
        if role_ids.is_empty() {
            return Ok(HashSet::new());
        }

        let names: Vec<String> = sqlx::query_scalar(
            r#"
            SELECT DISTINCT p.name
            FROM permissions p
            INNER JOIN role_permissions rp ON p.id = rp.permission_id
            WHERE rp.role_id = ANY($1)
            "#,
        )
        .bind(role_ids)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(names.into_iter().collect())
    }

    /// Role names keyed by id for a set of role ids. Used to snapshot names
    /// into audit events so they stay readable after renames/deletes.
    pub async fn role_names_for_ids(
        pool: &DbPool,
        role_ids: &[i64],
    ) -> Result<std::collections::HashMap<i64, String>, ApiError> {
        if role_ids.is_empty() {
            return Ok(std::collections::HashMap::new());
        }

        let rows: Vec<(i64, String)> =
            sqlx::query_as("SELECT id, name FROM roles WHERE id = ANY($1)")
                .bind(role_ids)
                .fetch_all(pool)
                .await
                .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(rows.into_iter().collect())
    }

    /// Permission names for a set of permission ids, as a set. Used when the
    /// grant names permissions directly rather than through a role.
    pub async fn permission_names_for_ids(
        pool: &DbPool,
        permission_ids: &[i64],
    ) -> Result<HashSet<String>, ApiError> {
        if permission_ids.is_empty() {
            return Ok(HashSet::new());
        }

        let names: Vec<String> =
            sqlx::query_scalar("SELECT name FROM permissions WHERE id = ANY($1)")
                .bind(permission_ids)
                .fetch_all(pool)
                .await
                .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(names.into_iter().collect())
    }

    pub async fn user_with_roles_permissions(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<UserWithRolesAndPermissions, ApiError> {
        let user = UserRepository::find_by_id(pool, user_id)
            .await?
            .filter(|u| {
                u.user_type
                    .as_ref()
                    .is_none_or(|kind| *kind == crate::constants::UserType::Staff)
            })
            .ok_or_else(|| ApiError::NotFound("Staff user not found".to_string()))?;
        let roles = Self::get_user_roles(pool, user_id).await?;
        let permissions = Self::get_user_effective_permissions(pool, user_id).await?;

        Ok(UserWithRolesAndPermissions {
            user,
            roles,
            permissions,
        })
    }

    pub async fn role_system_status(pool: &DbPool, role_id: i64) -> Result<Option<bool>, ApiError> {
        sqlx::query_scalar("SELECT is_system_role FROM roles WHERE id = $1")
            .bind(role_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn update_role(
        pool: &DbPool,
        role_id: i64,
        name: &str,
        description: Option<&str>,
    ) -> Result<Role, ApiError> {
        sqlx::query_as::<_, Role>(
            r#"
            UPDATE roles
            SET name = $1, description = $2, updated_at = CURRENT_TIMESTAMP
            WHERE id = $3
            RETURNING id, name, description, created_at
            "#,
        )
        .bind(name)
        .bind(description)
        .bind(role_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn user_count_for_role(pool: &DbPool, role_id: i64) -> Result<i64, ApiError> {
        sqlx::query_scalar("SELECT COUNT(*) FROM user_roles WHERE role_id = $1")
            .bind(role_id)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn delete_role(pool: &DbPool, role_id: i64) -> Result<(), ApiError> {
        let mut tx = pool
            .begin()
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
            .bind(role_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        sqlx::query("DELETE FROM roles WHERE id = $1")
            .bind(role_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        tx.commit()
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn permission_system_status(
        pool: &DbPool,
        permission_id: i64,
    ) -> Result<Option<bool>, ApiError> {
        sqlx::query_scalar("SELECT is_system_permission FROM permissions WHERE id = $1")
            .bind(permission_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn update_permission(
        pool: &DbPool,
        permission_id: i64,
        name: &str,
        resource: &str,
        action: &str,
        description: Option<&str>,
    ) -> Result<Permission, ApiError> {
        sqlx::query_as::<_, Permission>(
            r#"
            UPDATE permissions
            SET name = $1, resource = $2, action = $3, description = $4
            WHERE id = $5
            RETURNING id, name, resource, action, description, created_at,
                      COALESCE(is_system_permission, false) AS is_system_permission
            "#,
        )
        .bind(name)
        .bind(resource)
        .bind(action)
        .bind(description)
        .bind(permission_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn permission_name(
        pool: &DbPool,
        permission_id: i64,
    ) -> Result<Option<String>, ApiError> {
        let sql = format!(
            "SELECT name FROM permissions WHERE id = {}",
            crate::param!(1)
        );
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(permission_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// How many page access rules name `permission` in either list. Rules
    /// hold permission names, not ids, so a deleted or renamed permission
    /// would leave a name behind that matches nobody.
    pub async fn route_policy_count_for_permission(
        pool: &DbPool,
        permission: &str,
    ) -> Result<i64, ApiError> {
        let sql = format!(
            "SELECT COUNT(*) FROM route_access_policies \
             WHERE required_permissions @> jsonb_build_array({0}::text) \
                OR nav_permissions @> jsonb_build_array({0}::text)",
            crate::param!(1)
        );
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(permission)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn role_count_for_permission(
        pool: &DbPool,
        permission_id: i64,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar("SELECT COUNT(*) FROM role_permissions WHERE permission_id = $1")
            .bind(permission_id)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn delete_permission(pool: &DbPool, permission_id: i64) -> Result<(), ApiError> {
        sqlx::query("DELETE FROM permissions WHERE id = $1")
            .bind(permission_id)
            .execute(pool)
            .await
            .map(|_| ())
            .map_err(|e| ApiError::Database(e.to_string()))
    }
}
