//! In-memory cache for the per-request RBAC permission/role lookups.
//!
//! `check_permission` runs on nearly every authenticated request, but the
//! underlying `roles` / `permissions` / `user_roles` / `role_permissions` data
//! changes only when an admin edits RBAC. We therefore resolve each user's
//! permission- and role-name sets once, cache them for a short TTL, and answer
//! membership checks from memory — turning a 3-table join per request into an
//! occasional one.
//!
//! Correctness: the RBAC mutation handlers in [`crate::modules::rbac::handlers`] call
//! [`invalidate_all`] after a successful change, so revocations take effect
//! immediately. The TTL (`RBAC_CACHE_TTL_SECS`, default 30s) only bounds drift
//! from out-of-band database edits.
//!
//! The cache itself stays process-global (keeps the
//! `AuthService::check_permission` / `check_role` signatures unchanged at
//! their many call sites); [`invalidate_all`] fans the clear out to every
//! replica over `pg_notify` via [`crate::core::cache_bus`], so a revocation on
//! one replica converges the others without waiting out the TTL.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use super::{config, db::DbPool};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AccountFlags {
    pub exists: bool,
    pub is_super_admin: bool,
    pub is_guest_user_type: bool,
    pub is_active: bool,
}

/// A user's resolved permission-name set, denied-permission-name set,
/// role-name set, and account status flags.
type RbacEntry = (
    Arc<HashSet<String>>,
    Arc<HashSet<String>>,
    Arc<HashSet<String>>,
    AccountFlags,
);

static CACHE: LazyLock<RbacCache> = LazyLock::new(RbacCache::new);

fn configured_ttl() -> Duration {
    let secs = config::try_get()
        .map(|config| config.rbac_cache_ttl_secs)
        .unwrap_or(30);
    Duration::from_secs(secs)
}

/// The set of roles a user effectively holds.
///
/// Two sources, unioned: roles assigned directly, and roles conferred by every
/// active team they are a current member of. Both sides filter `expires_at`,
/// so a lapsed grant confers nothing — the column existed for a long time
/// without any query consulting it, which made every "temporary" role
/// permanent.
///
/// Defined once and shared with [`crate::core::auth::AuthService`]; the two
/// used to carry separate copies of this join, and a copy that drifts is an
/// authorization bug that nothing would catch.
pub(crate) const EFFECTIVE_ROLES_CTE: &str = "\
    WITH effective_roles AS ( \
        SELECT ur.role_id \
        FROM user_roles ur \
        WHERE ur.user_id = $1 \
          AND (ur.expires_at IS NULL OR ur.expires_at > CURRENT_TIMESTAMP) \
        UNION \
        SELECT tr.role_id \
        FROM team_roles tr \
        INNER JOIN team_members tm ON tm.team_id = tr.team_id \
        INNER JOIN teams t ON t.id = tm.team_id \
        WHERE tm.user_id = $1 \
          AND t.is_active \
          AND t.deleted_at IS NULL \
          AND (tm.expires_at IS NULL OR tm.expires_at > CURRENT_TIMESTAMP) \
    ) ";

/// Effective permission names for `$1`.
///
/// Computed as `(role_permissions from active effective_roles) UNION (active
/// non-expired user_permissions WHERE effect = 'allow') EXCEPT (active
/// non-expired user_permissions WHERE effect = 'deny')`.
pub(crate) const EFFECTIVE_PERMISSIONS_SQL: &str = "\
    SELECT name FROM ( \
        SELECT p.name \
        FROM permissions p \
        INNER JOIN role_permissions rp ON p.id = rp.permission_id \
        INNER JOIN effective_roles er ON er.role_id = rp.role_id \
        UNION \
        SELECT p.name \
        FROM permissions p \
        INNER JOIN user_permissions up ON p.id = up.permission_id \
        WHERE up.user_id = $1 \
          AND up.effect = 'allow' \
          AND (up.expires_at IS NULL OR up.expires_at > CURRENT_TIMESTAMP) \
        EXCEPT \
        SELECT p.name \
        FROM permissions p \
        INNER JOIN user_permissions up ON p.id = up.permission_id \
        WHERE up.user_id = $1 \
          AND up.effect = 'deny' \
          AND (up.expires_at IS NULL OR up.expires_at > CURRENT_TIMESTAMP) \
    ) AS effective_permissions";

/// Effective role names for `$1`.
pub(crate) const EFFECTIVE_ROLE_NAMES_SQL: &str = "\
    SELECT DISTINCT r.name \
    FROM roles r \
    INNER JOIN effective_roles er ON er.role_id = r.id";

/// Single roundtrip resolving permissions, effective role names, soonest
/// grant expiry, account status flags, and active direct deny overrides.
const RESOLVE_RBAC_SQL: &str = "\
    WITH effective_roles AS ( \
        SELECT ur.role_id \
        FROM user_roles ur \
        WHERE ur.user_id = $1 \
          AND (ur.expires_at IS NULL OR ur.expires_at > CURRENT_TIMESTAMP) \
        UNION \
        SELECT tr.role_id \
        FROM team_roles tr \
        INNER JOIN team_members tm ON tm.team_id = tr.team_id \
        INNER JOIN teams t ON t.id = tm.team_id \
        WHERE tm.user_id = $1 \
          AND t.is_active \
          AND t.deleted_at IS NULL \
          AND (tm.expires_at IS NULL OR tm.expires_at > CURRENT_TIMESTAMP) \
    ) \
    SELECT \
        COALESCE(ARRAY( \
            SELECT p.name::text \
            FROM permissions p \
            INNER JOIN role_permissions rp ON p.id = rp.permission_id \
            INNER JOIN effective_roles er ON er.role_id = rp.role_id \
            UNION \
            SELECT p.name::text \
            FROM permissions p \
            INNER JOIN user_permissions up ON p.id = up.permission_id \
            WHERE up.user_id = $1 \
              AND up.effect = 'allow' \
              AND (up.expires_at IS NULL OR up.expires_at > CURRENT_TIMESTAMP) \
            EXCEPT \
            SELECT p.name::text \
            FROM permissions p \
            INNER JOIN user_permissions up ON p.id = up.permission_id \
            WHERE up.user_id = $1 \
              AND up.effect = 'deny' \
              AND (up.expires_at IS NULL OR up.expires_at > CURRENT_TIMESTAMP) \
        ), ARRAY[]::text[]), \
        COALESCE(ARRAY( \
            SELECT DISTINCT r.name::text \
            FROM roles r \
            INNER JOIN effective_roles er ON er.role_id = r.id \
        ), ARRAY[]::text[]), \
        LEAST( \
            (SELECT MIN(ur.expires_at) FROM user_roles ur \
              WHERE ur.user_id = $1 AND ur.expires_at > CURRENT_TIMESTAMP), \
            (SELECT MIN(tm.expires_at) FROM team_members tm \
              WHERE tm.user_id = $1 AND tm.expires_at > CURRENT_TIMESTAMP), \
            (SELECT MIN(up.expires_at) FROM user_permissions up \
              WHERE up.user_id = $1 AND up.expires_at > CURRENT_TIMESTAMP) \
        ), \
        EXISTS(SELECT 1 FROM users u WHERE u.id = $1 AND u.deleted_at IS NULL), \
        COALESCE((SELECT u.is_super_admin FROM users u WHERE u.id = $1 AND u.deleted_at IS NULL), false), \
        COALESCE((SELECT (u.user_type::text = 'guest') FROM users u WHERE u.id = $1 AND u.deleted_at IS NULL), false), \
        COALESCE((SELECT u.is_active FROM users u WHERE u.id = $1 AND u.deleted_at IS NULL), false), \
        COALESCE(ARRAY( \
            SELECT DISTINCT p.name::text \
            FROM permissions p \
            INNER JOIN user_permissions up ON p.id = up.permission_id \
            WHERE up.user_id = $1 \
              AND up.effect = 'deny' \
              AND (up.expires_at IS NULL OR up.expires_at > CURRENT_TIMESTAMP) \
        ), ARRAY[]::text[])";

const MAX_CACHE_ENTRIES: usize = 4_096;

/// A user's resolved RBAC sets plus when they were loaded.
struct CachedUser {
    loaded_at: Instant,
    /// Shorter than the configured TTL when a grant lapses sooner, so an
    /// expiry takes effect at the stated time rather than up to a TTL late.
    ttl: Duration,
    permissions: Arc<HashSet<String>>,
    denied_permissions: Arc<HashSet<String>>,
    roles: Arc<HashSet<String>>,
    account: AccountFlags,
}

struct RbacCache {
    entries: Mutex<HashMap<i64, CachedUser>>,
    ttl: Duration,
    epoch: AtomicU64,
}

impl RbacCache {
    fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl: configured_ttl(),
            epoch: AtomicU64::new(0),
        }
    }

    fn current_epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Return the cached `(permissions, roles, account)` for a user if still fresh.
    fn get(&self, user_id: i64) -> Option<RbacEntry> {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.get(&user_id)?;
        if entry.loaded_at.elapsed() < entry.ttl {
            Some((
                entry.permissions.clone(),
                entry.denied_permissions.clone(),
                entry.roles.clone(),
                entry.account,
            ))
        } else {
            None
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn store(
        &self,
        expected_epoch: u64,
        user_id: i64,
        ttl: Duration,
        permissions: Arc<HashSet<String>>,
        denied_permissions: Arc<HashSet<String>>,
        roles: Arc<HashSet<String>>,
        account: AccountFlags,
    ) {
        if self.epoch.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if self.epoch.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        if map.len() >= MAX_CACHE_ENTRIES && !map.contains_key(&user_id) {
            map.retain(|_, entry| entry.loaded_at.elapsed() < entry.ttl);
            if map.len() >= MAX_CACHE_ENTRIES {
                map.clear();
            }
        }
        map.insert(
            user_id,
            CachedUser {
                loaded_at: Instant::now(),
                ttl,
                permissions,
                denied_permissions,
                roles,
                account,
            },
        );
    }
}

/// Resolve `(permissions, roles, account)` for a user, loading from the
/// database on a cache miss and caching all three together. The DB load happens
/// outside the cache lock, so concurrent misses simply each load once.
type RbacResolveRow = (
    Vec<String>,
    Vec<String>,
    Option<chrono::DateTime<chrono::Utc>>,
    bool,
    bool,
    bool,
    bool,
    Vec<String>,
);

async fn resolve(pool: &DbPool, user_id: i64) -> Result<RbacEntry, sqlx::Error> {
    if let Some(hit) = CACHE.get(user_id) {
        return Ok(hit);
    }
    let epoch = CACHE.current_epoch();

    let (
        permissions_vec,
        roles_vec,
        next_expiry,
        exists,
        is_super_admin,
        is_guest_user_type,
        is_active,
        denied_vec,
    ): RbacResolveRow = sqlx::query_as(RESOLVE_RBAC_SQL)
        .bind(user_id)
        .fetch_one(pool)
        .await?;

    let permissions: HashSet<String> = permissions_vec.into_iter().collect();
    let denied_permissions: HashSet<String> = denied_vec.into_iter().collect();
    let roles: HashSet<String> = roles_vec.into_iter().collect();
    let account = AccountFlags {
        exists,
        is_super_admin,
        is_guest_user_type,
        is_active,
    };

    // Cap the entry's lifetime at the next grant expiry. Without this a grant
    // that lapses at 09:00 would keep working until the TTL rolls over, which
    // makes "expires at" merely advisory.
    let ttl = match next_expiry {
        Some(at) => {
            let secs = (at - chrono::Utc::now()).num_seconds().max(0) as u64;
            CACHE.ttl.min(Duration::from_secs(secs))
        }
        None => CACHE.ttl,
    };

    let permissions = Arc::new(permissions);
    let denied_permissions = Arc::new(denied_permissions);
    let roles = Arc::new(roles);
    CACHE.store(
        epoch,
        user_id,
        ttl,
        permissions.clone(),
        denied_permissions.clone(),
        roles.clone(),
        account,
    );
    Ok((permissions, denied_permissions, roles, account))
}

/// True if the user holds `permission` or the implied `<resource>:manage`,
/// unless an active `user_permissions` deny override blocks `permission`.
pub async fn has_permission(
    pool: &DbPool,
    user_id: i64,
    permission: &str,
) -> Result<bool, sqlx::Error> {
    let manage = permission
        .split_once(':')
        .map(|(resource, _)| format!("{resource}:manage"));
    let (permissions, denied, _roles, _account) = resolve(pool, user_id).await?;
    if denied.contains(permission) {
        return Ok(false);
    }
    Ok(permissions.contains(permission) || manage.is_some_and(|m| permissions.contains(&m)))
}

/// True if the user holds `role_name`.
pub async fn has_role(pool: &DbPool, user_id: i64, role_name: &str) -> Result<bool, sqlx::Error> {
    let (_permissions, _denied, roles, _account) = resolve(pool, user_id).await?;
    Ok(roles.contains(role_name))
}

/// Return the cached effective role names for `user_id` (direct grants plus
/// active team grants, excluding expired assignments).
pub async fn effective_roles(
    pool: &DbPool,
    user_id: i64,
) -> Result<Arc<HashSet<String>>, sqlx::Error> {
    let (_permissions, _denied, roles, _account) = resolve(pool, user_id).await?;
    Ok(roles)
}

/// Return the cached effective role names and account status flags together.
pub async fn effective_roles_and_account(
    pool: &DbPool,
    user_id: i64,
) -> Result<(Arc<HashSet<String>>, AccountFlags), sqlx::Error> {
    let (_permissions, _denied, roles, account) = resolve(pool, user_id).await?;
    Ok((roles, account))
}

/// Return the cached effective permission names for `user_id`.
pub async fn effective_permissions(
    pool: &DbPool,
    user_id: i64,
) -> Result<Arc<HashSet<String>>, sqlx::Error> {
    let (permissions, _denied, _roles, _account) = resolve(pool, user_id).await?;
    Ok(permissions)
}

/// Drop all cached entries. Call after any RBAC mutation so changes apply
/// immediately rather than after the TTL — on every replica, via NOTIFY.
pub async fn invalidate_all(pool: &DbPool) {
    clear_all();
    crate::core::cache_bus::publish(pool, "rbac").await;
}

/// Local-process clear. Mutation handlers call [`invalidate_all`] so every
/// replica converges; the cache-bus listener calls this on remote
/// notifications, and tests use it to reset fixtures locally.
pub fn clear_all() {
    let mut map = CACHE.entries.lock().unwrap_or_else(|e| e.into_inner());
    CACHE.epoch.fetch_add(1, Ordering::AcqRel);
    map.clear();
}

#[cfg(test)]
mod tests {
    #[test]
    fn manage_permission_is_derived_from_resource() {
        // Sanity-check the resource:manage derivation used by has_permission.
        let permission = "bookings:read";
        let manage = permission
            .split_once(':')
            .map(|(resource, _)| format!("{resource}:manage"));
        assert_eq!(manage.as_deref(), Some("bookings:manage"));
    }
}
