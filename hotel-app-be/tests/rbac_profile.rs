//! Integration tests for RBAC permission enforcement, profile/session
//! management, and two-factor setup -- the same PostgreSQL workflow pattern
//! `tests/auth_session.rs` and `tests/booking_service.rs` use: exercise the
//! `services::*` layer directly against a real database, skipping gracefully
//! when `DATABASE_URL` is unset.
//!
//! Every fixture row in this file uses a fixed id in the `920_xxx` block
//! (users `920_0xx`, roles `920_1xx`) so reruns against a persistent dev
//! database are deterministic. No custom `permissions` rows are created --
//! every scenario below is expressed with the existing seeded
//! `housekeeping:*` permissions (see `database/postgres/seed.sql`), per the
//! task's preference for reusing system permissions over inserting new ones.

#![allow(clippy::unwrap_used)]

use hotel_app_be::AuthService;
use hotel_app_be::core::error::ApiError;
use hotel_app_be::core::middleware;
use hotel_app_be::core::rbac_cache;
use hotel_app_be::models::{
    AssignPermissionInput, AssignRoleInput, InviteUserInput, LoginRequest, PasskeyDeleteRequest,
    PasswordUpdateInput, RegenerateBackupCodesRequest, RoleInput, RolePermissionIdsInput,
    TwoFactorDisableRequest, TwoFactorEnableRequest, TwoFactorSetupRequest, TwoFactorVerifyRequest,
    UserCreateInput, UserProfileUpdate, UserRoleIdsInput,
};
use hotel_app_be::modules::auth::service as auth_service;
use hotel_app_be::modules::passkey::service as passkey_service;
use hotel_app_be::modules::profile::service as profile_service;
use hotel_app_be::modules::rbac::service as rbac_service;
use hotel_app_be::modules::teams::models::{TeamCreateInput, TeamRoleIdsInput};
use hotel_app_be::modules::teams::service as teams_service;
use hotel_app_be::modules::two_factor::service as two_factor_service;
use hotel_app_be::modules::users::service as users_service;
use sqlx::{PgPool, postgres::PgPoolOptions};
use totp_rs::{Algorithm, Builder as TotpBuilder, Secret, Totp};

/// Distinct from the secret `auth_session.rs` seeds into the same JWT-secret
/// `OnceLock` -- both are 32+ chars so `AuthService::init_jwt_secret` accepts
/// whichever test binary claims it first; the two test binaries never share
/// a process, so there is no cross-file interaction.
const TEST_JWT_SECRET: &str = "hotel-app-be-rbac-profile-test-secret-32chars-minimum";

fn ensure_jwt_secret() {
    let _ = AuthService::init_jwt_secret(TEST_JWT_SECRET);
}

/// `services::auth::login` needs `core::config::get()` initialized. Only the
/// tests that call `login` (password-change, session) need this.
fn ensure_test_app_config() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        ensure_jwt_secret();
        if std::env::var("JWT_SECRET").is_err() {
            // SAFETY: runs exactly once, inside `Once::call_once`, before any
            // test in this binary reads config env vars.
            unsafe { std::env::set_var("JWT_SECRET", TEST_JWT_SECRET) };
        }
        let _ = hotel_app_be::core::config::init_from_env();
    });
}

async fn setup_pg_pool() -> Option<PgPool> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("Skipping PostgreSQL rbac/profile test because DATABASE_URL is not set");
            return None;
        }
    };

    let pool = PgPoolOptions::new()
        .max_connections(5)
        // The baseline's append-only trigger on audit_logs forbids the fixture
        // cleanups below; test pools opt out session-locally.
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET app.allow_audit_mutation = 'on'")
                    .execute(conn)
                    .await
                    .map(|_| ())
            })
        })
        .connect(&database_url)
        .await
        .expect("failed to connect to PostgreSQL test database");
    Some(pool)
}

/// Upserts a dedicated, fully-reset test user so reruns against a persistent
/// dev DB are deterministic regardless of prior runs (mirrors
/// `auth_session.rs::upsert_test_user`, plus resetting the 2FA columns since
/// this file also exercises the 2FA lifecycle on fixed ids).
async fn upsert_test_user(
    pool: &PgPool,
    user_id: i64,
    username: &str,
    email: &str,
    password: &str,
) {
    let password_hash = AuthService::hash_password(password)
        .await
        .expect("bcrypt hashing must succeed");

    sqlx::query(
        "INSERT INTO users (
            id, username, email, password_hash, full_name, user_type,
            is_active, is_verified, is_locked, failed_login_attempts,
            locked_until, two_factor_enabled, two_factor_secret, two_factor_recovery_codes,
            last_login_at, deleted_at
         )
         OVERRIDING SYSTEM VALUE
         VALUES ($1, $2, $3, $4, $5, 'staff', true, true, false, 0, NULL, false, NULL, NULL, NULL, NULL)
         ON CONFLICT (id) DO UPDATE SET
            username = EXCLUDED.username,
            email = EXCLUDED.email,
            password_hash = EXCLUDED.password_hash,
            full_name = EXCLUDED.full_name,
            is_active = true,
            is_verified = true,
            is_locked = false,
            failed_login_attempts = 0,
            locked_until = NULL,
            two_factor_enabled = false,
            two_factor_secret = NULL,
            two_factor_recovery_codes = NULL,
            last_login_at = NULL,
            deleted_at = NULL",
    )
    .bind(user_id)
    .bind(username)
    .bind(email)
    .bind(password_hash)
    .bind(format!("Rbac Profile Test User {user_id}"))
    .execute(pool)
    .await
    .unwrap();
}

/// Upserts a dedicated, non-system custom role fixture.
async fn upsert_custom_role(pool: &PgPool, role_id: i64, name: &str, priority: i32) {
    let display_name = name.replace('_', " ");
    sqlx::query(
        "INSERT INTO roles (id, name, display_name, description, is_system_role, priority)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, $2, $3, 'rbac_profile.rs test fixture role', false, $4)
         ON CONFLICT (id) DO UPDATE SET
            name = EXCLUDED.name,
            display_name = EXCLUDED.display_name,
            priority = EXCLUDED.priority,
            is_system_role = false",
    )
    .bind(role_id)
    .bind(name)
    .bind(display_name)
    .bind(priority)
    .execute(pool)
    .await
    .unwrap();
}

/// Directly (re)sets a role's permission set to exactly one permission,
/// bypassing the service layer -- used only for initial fixture setup, never
/// for the assertions themselves.
async fn set_role_permission_fixture(pool: &PgPool, role_id: i64, permission_id: i64) {
    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(role_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO role_permissions (role_id, permission_id) VALUES ($1, $2)")
        .bind(role_id)
        .bind(permission_id)
        .execute(pool)
        .await
        .unwrap();
}

/// Directly assigns a role to a user, bypassing the service layer -- used
/// only for fixture setup (e.g. giving the "actor" user in a test a seeded
/// role so `ensure_actor_can_manage_roles` lets them mutate lower-priority
/// fixture roles).
async fn assign_user_role_fixture(pool: &PgPool, user_id: i64, role_id: i64) {
    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(user_id)
        .bind(role_id)
        .execute(pool)
        .await
        .unwrap();
}

async fn permission_id(pool: &PgPool, name: &str) -> i64 {
    sqlx::query_scalar("SELECT id FROM permissions WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|e| panic!("seeded permission '{name}' must exist in seed.sql: {e}"))
}

async fn role_id_by_name(pool: &PgPool, name: &str) -> i64 {
    sqlx::query_scalar("SELECT id FROM roles WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|e| panic!("seeded role '{name}' must exist in seed.sql: {e}"))
}

/// Cleans up every row this file's fixtures may have touched for the given
/// fixed ids. Children before parents: audit/session rows, then
/// `user_roles`/`role_permissions` (both reference users+roles), then the
/// roles themselves, then the users. Safe to call with empty slices.
async fn cleanup_rbac_fixture(pool: &PgPool, user_ids: &[i64], role_ids: &[i64]) {
    sqlx::query("DELETE FROM refresh_tokens WHERE user_id = ANY($1)")
        .bind(user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM passkeys WHERE user_id = ANY($1)")
        .bind(user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM passkey_challenges WHERE user_id = ANY($1)")
        .bind(user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM two_factor_challenges WHERE user_id = ANY($1)")
        .bind(user_ids)
        .execute(pool)
        .await
        .unwrap();
    for uid in user_ids {
        sqlx::query("DELETE FROM rate_limit_buckets WHERE bucket LIKE $1")
            .bind(format!("totp_used:{uid}:%"))
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "DELETE FROM audit_logs \
         WHERE user_id = ANY($1) \
            OR (resource_type IN ('user', 'user_role') AND resource_id = ANY($1))",
    )
    .bind(user_ids)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM user_roles WHERE user_id = ANY($1) OR role_id = ANY($2)")
        .bind(user_ids)
        .bind(role_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM role_permissions WHERE role_id = ANY($1)")
        .bind(role_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM roles WHERE id = ANY($1)")
        .bind(role_ids)
        .execute(pool)
        .await
        .unwrap();
    // `user_roles.assigned_by` references users with no ON DELETE rule, so a
    // grant a fixture actor made to anyone else would pin the actor's row.
    sqlx::query("UPDATE user_roles SET assigned_by = NULL WHERE assigned_by = ANY($1)")
        .bind(user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind(user_ids)
        .execute(pool)
        .await
        .unwrap();
}

// ---------------------------------------------------------------------------
// Scenarios 1 & 3: exact-match grant, and denial when the role lacks it
// ---------------------------------------------------------------------------

#[tokio::test]
async fn postgres_check_permission_grants_exact_match_and_denies_missing_permission() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let user_id = 920_001;
    let role_id = 920_101;

    cleanup_rbac_fixture(&pool, &[user_id], &[role_id]).await;
    upsert_test_user(
        &pool,
        user_id,
        "rbac920_user_a",
        "rbac920-user-a@hotel.local",
        "S3cure!Passw0rd-RbacA",
    )
    .await;
    upsert_custom_role(&pool, role_id, "rbac920_role_a", 10).await;
    let read_perm = permission_id(&pool, "housekeeping:read").await;
    set_role_permission_fixture(&pool, role_id, read_perm).await;
    assign_user_role_fixture(&pool, user_id, role_id).await;
    rbac_cache::clear_all();

    let granted = middleware::check_permission(&pool, user_id, "housekeeping:read").await;
    assert!(
        granted.is_ok(),
        "an exactly-matching permission via role assignment must be granted, got {granted:?}"
    );

    let denied = middleware::check_permission(&pool, user_id, "housekeeping:create").await;
    assert!(
        matches!(denied, Err(ApiError::Forbidden(_))),
        "a permission the user's roles do not include must be denied, got {denied:?}"
    );

    cleanup_rbac_fixture(&pool, &[user_id], &[role_id]).await;
}

// ---------------------------------------------------------------------------
// Scenario 2: `<resource>:manage` implies every action of that resource
// ---------------------------------------------------------------------------

#[tokio::test]
async fn postgres_manage_permission_implies_resource_actions() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let user_id = 920_002;
    let role_id = 920_102;

    cleanup_rbac_fixture(&pool, &[user_id], &[role_id]).await;
    upsert_test_user(
        &pool,
        user_id,
        "rbac920_user_b",
        "rbac920-user-b@hotel.local",
        "S3cure!Passw0rd-RbacB",
    )
    .await;
    upsert_custom_role(&pool, role_id, "rbac920_role_b", 10).await;
    let manage_perm = permission_id(&pool, "housekeeping:manage").await;
    set_role_permission_fixture(&pool, role_id, manage_perm).await;
    assign_user_role_fixture(&pool, user_id, role_id).await;
    rbac_cache::clear_all();

    let read_via_manage = middleware::check_permission(&pool, user_id, "housekeeping:read").await;
    assert!(
        read_via_manage.is_ok(),
        "housekeeping:manage must imply housekeeping:read, got {read_via_manage:?}"
    );
    let create_via_manage =
        middleware::check_permission(&pool, user_id, "housekeeping:create").await;
    assert!(
        create_via_manage.is_ok(),
        "housekeeping:manage must imply housekeeping:create, got {create_via_manage:?}"
    );

    // Sanity: the implication is scoped to the resource, not global.
    let unrelated = middleware::check_permission(&pool, user_id, "bookings:read").await;
    assert!(
        matches!(unrelated, Err(ApiError::Forbidden(_))),
        "housekeeping:manage must not imply permissions on an unrelated resource, got {unrelated:?}"
    );

    cleanup_rbac_fixture(&pool, &[user_id], &[role_id]).await;
}

// ---------------------------------------------------------------------------
// Scenario 4: role CRUD + attaching/detaching a role's permissions reflects
// immediately in subsequent permission checks (cache invalidation is handled
// internally by the rbac_service functions under test).
// ---------------------------------------------------------------------------

#[tokio::test]
async fn postgres_role_and_permission_management_reflects_in_permission_checks() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let actor_id = 920_010;
    let target_id = 920_004;
    let role_id = 920_103;

    cleanup_rbac_fixture(&pool, &[actor_id, target_id], &[role_id]).await;
    // Leftover ad-hoc CRUD-test role from a prior crashed run (it has no
    // fixed id since `create_role` assigns one; clean it up by name).
    sqlx::query(
        "DELETE FROM roles WHERE name IN ('rbac920_crud_role', 'rbac920_crud_role_renamed')",
    )
    .execute(&pool)
    .await
    .unwrap();

    upsert_test_user(
        &pool,
        actor_id,
        "rbac920_user_actor_c",
        "rbac920-actor-c@hotel.local",
        "S3cure!Passw0rd-RbacC1",
    )
    .await;
    upsert_test_user(
        &pool,
        target_id,
        "rbac920_user_target_c",
        "rbac920-target-c@hotel.local",
        "S3cure!Passw0rd-RbacC2",
    )
    .await;

    // The actor needs a higher-priority role than anything it manages
    // (`ensure_actor_can_manage_roles` in services/rbac.rs).
    let admin_role_id = role_id_by_name(&pool, "admin").await;
    assign_user_role_fixture(&pool, actor_id, admin_role_id).await;

    upsert_custom_role(&pool, role_id, "rbac920_role_c", 10).await;
    assign_user_role_fixture(&pool, target_id, role_id).await;
    rbac_cache::clear_all();

    let hk_create = permission_id(&pool, "housekeeping:create").await;
    let hk_read = permission_id(&pool, "housekeeping:read").await;
    let hk_manage = permission_id(&pool, "housekeeping:manage").await;

    // Role starts with no permissions.
    let before = middleware::check_permission(&pool, target_id, "housekeeping:create").await;
    assert!(
        matches!(before, Err(ApiError::Forbidden(_))),
        "a role with no permissions must deny, got {before:?}"
    );

    // Attach.
    rbac_service::assign_permission_to_role(
        &pool,
        actor_id,
        AssignPermissionInput {
            role_id,
            permission_id: hk_create,
        },
    )
    .await
    .expect("an actor with higher role priority should be able to attach a permission");
    let after_attach = middleware::check_permission(&pool, target_id, "housekeeping:create").await;
    assert!(
        after_attach.is_ok(),
        "attaching a permission to the role must be reflected immediately, got {after_attach:?}"
    );

    // Detach.
    rbac_service::remove_permission_from_role(&pool, actor_id, role_id, hk_create)
        .await
        .expect("the actor should be able to detach the permission");
    let after_detach = middleware::check_permission(&pool, target_id, "housekeeping:create").await;
    assert!(
        matches!(after_detach, Err(ApiError::Forbidden(_))),
        "detaching a permission from the role must be reflected immediately, got {after_detach:?}"
    );

    // Bulk replace.
    let replaced_count = rbac_service::replace_role_permissions(
        &pool,
        actor_id,
        role_id,
        RolePermissionIdsInput {
            permission_ids: vec![hk_read, hk_manage],
        },
    )
    .await
    .expect("bulk replace_role_permissions should succeed");
    assert_eq!(replaced_count, 2);
    assert!(
        middleware::check_permission(&pool, target_id, "housekeeping:read")
            .await
            .is_ok()
    );
    assert!(
        middleware::check_permission(&pool, target_id, "housekeeping:create")
            .await
            .is_ok(),
        "housekeeping:manage from the bulk replace must still imply housekeeping:create"
    );

    // Role CRUD lifecycle: create (service-assigned id, self-contained) ->
    // update -> delete.
    let created = rbac_service::create_role(
        &pool,
        actor_id,
        RoleInput {
            name: "rbac920_crud_role".to_string(),
            description: Some("rbac_profile.rs CRUD fixture".to_string()),
            display_name: None,
            priority: None,
        },
    )
    .await
    .expect("create_role should succeed");
    assert_eq!(created.name, "rbac920_crud_role");

    let updated = rbac_service::update_role(
        &pool,
        actor_id,
        created.id,
        RoleInput {
            name: "rbac920_crud_role_renamed".to_string(),
            description: Some("rbac_profile.rs CRUD fixture renamed".to_string()),
            display_name: None,
            priority: None,
        },
    )
    .await
    .expect("an actor with higher priority should be able to update a non-system role");
    assert_eq!(updated.name, "rbac920_crud_role_renamed");

    rbac_service::delete_role(&pool, actor_id, created.id)
        .await
        .expect("the actor should be able to delete a non-system role with no users assigned");
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roles WHERE id = $1")
        .bind(created.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0, "delete_role must remove the row");

    cleanup_rbac_fixture(&pool, &[actor_id, target_id], &[role_id]).await;
}

// ---------------------------------------------------------------------------
// Scenario 5: assigning/removing a role to/from a user changes their
// effective permissions.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn postgres_user_role_assignment_changes_effective_permissions() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let actor_id = 920_011;
    let target_id = 920_005;
    let role_read_id = 920_104;
    let role_manage_id = 920_105;

    cleanup_rbac_fixture(
        &pool,
        &[actor_id, target_id],
        &[role_read_id, role_manage_id],
    )
    .await;
    upsert_test_user(
        &pool,
        actor_id,
        "rbac920_user_actor_d",
        "rbac920-actor-d@hotel.local",
        "S3cure!Passw0rd-RbacD1",
    )
    .await;
    upsert_test_user(
        &pool,
        target_id,
        "rbac920_user_target_d",
        "rbac920-target-d@hotel.local",
        "S3cure!Passw0rd-RbacD2",
    )
    .await;

    let admin_role_id = role_id_by_name(&pool, "admin").await;
    assign_user_role_fixture(&pool, actor_id, admin_role_id).await;

    upsert_custom_role(&pool, role_read_id, "rbac920_role_d", 10).await;
    upsert_custom_role(&pool, role_manage_id, "rbac920_role_e", 10).await;
    let hk_read = permission_id(&pool, "housekeeping:read").await;
    let hk_manage = permission_id(&pool, "housekeeping:manage").await;
    set_role_permission_fixture(&pool, role_read_id, hk_read).await;
    set_role_permission_fixture(&pool, role_manage_id, hk_manage).await;
    rbac_cache::clear_all();

    // Target begins with no roles at all.
    let before = middleware::check_permission(&pool, target_id, "housekeeping:read").await;
    assert!(
        matches!(before, Err(ApiError::Forbidden(_))),
        "a user with no roles must be denied, got {before:?}"
    );

    rbac_service::assign_role_to_user(
        &pool,
        actor_id,
        AssignRoleInput {
            user_id: target_id,
            role_id: role_read_id,
            expires_at: None,
        },
    )
    .await
    .expect("the actor should be able to assign a lower-priority role");
    let after_assign = middleware::check_permission(&pool, target_id, "housekeeping:read").await;
    assert!(
        after_assign.is_ok(),
        "assigning the role must grant the permission immediately, got {after_assign:?}"
    );

    rbac_service::remove_role_from_user(&pool, actor_id, target_id, role_read_id)
        .await
        .expect("the actor should be able to remove the role");
    let after_remove = middleware::check_permission(&pool, target_id, "housekeeping:read").await;
    assert!(
        matches!(after_remove, Err(ApiError::Forbidden(_))),
        "removing the role must revoke the permission immediately, got {after_remove:?}"
    );

    // Bulk replace with two roles at once.
    let count = rbac_service::replace_user_roles(
        &pool,
        actor_id,
        target_id,
        UserRoleIdsInput {
            role_ids: vec![role_read_id, role_manage_id],
            expires_at: None,
        },
    )
    .await
    .expect("bulk replace_user_roles should succeed");
    assert_eq!(count, 2);
    assert!(
        middleware::check_permission(&pool, target_id, "housekeeping:read")
            .await
            .is_ok()
    );
    assert!(
        middleware::check_permission(&pool, target_id, "housekeeping:create")
            .await
            .is_ok(),
        "the manage role from the bulk replace must imply housekeeping:create"
    );

    cleanup_rbac_fixture(
        &pool,
        &[actor_id, target_id],
        &[role_read_id, role_manage_id],
    )
    .await;
}

// ---------------------------------------------------------------------------
// Scenario 6: password change -- wrong current password rejected, correct
// current password succeeds, the stored hash changes, and login works with
// the new (and only the new) password.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn postgres_password_change_rejects_wrong_current_and_login_works_with_new_password() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    ensure_test_app_config();
    let user_id = 920_006;
    let username = "rbac920_user_pwd".to_string();
    let email = "rbac920-pwd@hotel.local".to_string();
    let old_password = "S3cure!Passw0rd-Old1";
    let new_password = "S3cure!Passw0rd-New2";

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
    upsert_test_user(&pool, user_id, &username, &email, old_password).await;

    let old_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    let wrong = profile_service::update_password(
        &pool,
        user_id,
        PasswordUpdateInput {
            current_password: "totally-wrong-password".to_string(),
            new_password: new_password.to_string(),
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(wrong, Err(ApiError::Unauthorized(_))),
        "an incorrect current password must be rejected, got {wrong:?}"
    );

    let unchanged_hash: String =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        old_hash, unchanged_hash,
        "a rejected password change must not touch the stored hash"
    );

    profile_service::update_password(
        &pool,
        user_id,
        PasswordUpdateInput {
            current_password: old_password.to_string(),
            new_password: new_password.to_string(),
            totp_code: None,
        },
    )
    .await
    .expect("the correct current password should allow the change");

    let new_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_ne!(
        old_hash, new_hash,
        "the stored bcrypt hash must change after a successful password update"
    );

    let login_new = auth_service::login(
        &pool,
        LoginRequest {
            username: username.clone(),
            password: new_password.to_string(),
            totp_code: None,
        },
        None,
        None,
        None,
    )
    .await;
    assert!(
        login_new.is_ok(),
        "login with the new password should succeed, got {login_new:?}"
    );

    let login_old = auth_service::login(
        &pool,
        LoginRequest {
            username,
            password: old_password.to_string(),
            totp_code: None,
        },
        None,
        None,
        None,
    )
    .await;
    assert!(
        login_old.is_err(),
        "login with the old password must fail after the change"
    );

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
}

// ---------------------------------------------------------------------------
// Scenario 7: session listing + revoking a session removes only the target.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn postgres_session_listing_and_revoke_removes_only_target_session() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    ensure_test_app_config();
    let user_id = 920_007;
    let username = "rbac920_user_sess".to_string();
    let email = "rbac920-sess@hotel.local".to_string();
    let password = "S3cure!Passw0rd-Sess1";

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
    upsert_test_user(&pool, user_id, &username, &email, password).await;

    let (auth_a, _refresh_a) = auth_service::login(
        &pool,
        LoginRequest {
            username: username.clone(),
            password: password.to_string(),
            totp_code: None,
        },
        Some("127.0.0.1"),
        Some("rbac-profile-test-agent-a"),
        None,
    )
    .await
    .expect("first login should succeed");
    let (auth_b, _refresh_b) = auth_service::login(
        &pool,
        LoginRequest {
            username: username.clone(),
            password: password.to_string(),
            totp_code: None,
        },
        Some("127.0.0.2"),
        Some("rbac-profile-test-agent-b"),
        None,
    )
    .await
    .expect("second login should succeed");

    let sid_a = AuthService::verify_jwt(&auth_a.access_token)
        .expect("first access token must verify")
        .sid
        .expect("first access token must carry a sid");
    let sid_b = AuthService::verify_jwt(&auth_b.access_token)
        .expect("second access token must verify")
        .sid
        .expect("second access token must carry a sid");

    let sessions = profile_service::list_sessions(&pool, user_id, Some(sid_b.as_str()))
        .await
        .expect("list_sessions should succeed");
    assert_eq!(sessions.len(), 2, "both active sessions should be listed");
    assert!(sessions.iter().any(|s| s.id == sid_a));
    let current = sessions
        .iter()
        .find(|s| s.id == sid_b)
        .expect("session b must be listed");
    assert!(
        current.is_current,
        "the session matching current_session_id must be flagged is_current"
    );
    let other = sessions
        .iter()
        .find(|s| s.id == sid_a)
        .expect("session a must be listed");
    assert!(
        !other.is_current,
        "a session other than the current one must not be flagged is_current"
    );

    profile_service::revoke_session(&pool, user_id, &sid_a)
        .await
        .expect("revoking an owned session should succeed");

    let remaining = profile_service::list_sessions(&pool, user_id, Some(sid_b.as_str()))
        .await
        .expect("list_sessions after revoke should succeed");
    assert_eq!(
        remaining.len(),
        1,
        "only the target session should be removed"
    );
    assert_eq!(
        remaining[0].id, sid_b,
        "the untouched session must remain listed"
    );

    assert!(
        !AuthService::is_session_active(&pool, user_id, &sid_a)
            .await
            .unwrap(),
        "the revoked session must no longer be active"
    );
    assert!(
        AuthService::is_session_active(&pool, user_id, &sid_b)
            .await
            .unwrap(),
        "the untouched session must remain active"
    );

    let re_revoke = profile_service::revoke_session(&pool, user_id, &sid_a).await;
    assert!(
        matches!(re_revoke, Err(ApiError::NotFound(_))),
        "revoking an already-revoked session must report not found, got {re_revoke:?}"
    );

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
}

// ---------------------------------------------------------------------------
// Scenario 8: two-factor status/verify/disable lifecycle with a live TOTP
// code, and confirmation that disable clears the secret + backup codes.
//
// This scenario seeds the "2FA enabled" end state directly (native text[]
// array bind) rather than going through setup/enable, so it stays valid even
// if the setup flow changes; the full setup -> enable -> regenerate ->
// recovery-code disable flow is exercised end-to-end in Scenario 9 below.
// `totp-rs` is already a normal (non-dev) dependency of this crate (used by
// `src/core/auth.rs`), so generating a real, verifiable code here adds no
// new dependency.
// ---------------------------------------------------------------------------

fn build_totp(secret_base32: &str) -> Totp {
    let secret = Secret::try_from_base32(secret_base32)
        .expect("decoding the base32 TOTP secret must succeed");
    TotpBuilder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_skew(1)
        .with_step_duration(30)
        .with_secret(secret)
        .build()
        .expect("constructing a TOTP instance must succeed")
}

#[tokio::test]
async fn postgres_two_factor_status_verify_and_disable_lifecycle_with_live_totp() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let user_id = 920_008;
    let username = "rbac920_user_2fa".to_string();
    let email = "rbac920-2fa@hotel.local".to_string();
    let password = "S3cure!Passw0rd-2fa1";

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
    upsert_test_user(&pool, user_id, &username, &email, password).await;

    // Seed the "2FA enabled" end state directly (see NOTE ON SCOPE above) --
    // a real secret plus real hashed backup codes bound as a native Postgres
    // array, which is what a bug-free `enable_2fa` would have persisted.
    let (secret, _qr_url) = AuthService::generate_totp_secret(&username, "Hotel App Test")
        .expect("generating a TOTP secret must succeed");
    let backup_codes = AuthService::generate_backup_codes();
    let hashed_backup_codes: Vec<String> = backup_codes
        .iter()
        .map(|code| AuthService::hash_recovery_code(code))
        .collect();
    sqlx::query(
        "UPDATE users \
         SET two_factor_enabled = true, two_factor_secret = $2, two_factor_recovery_codes = $3 \
         WHERE id = $1",
    )
    .bind(user_id)
    .bind(&secret)
    .bind(&hashed_backup_codes)
    .execute(&pool)
    .await
    .expect("seeding the enabled 2FA precondition must succeed");

    let totp = build_totp(&secret);

    let status = two_factor_service::get_2fa_status(&pool, user_id)
        .await
        .expect("get_2fa_status should succeed");
    assert!(
        status.enabled,
        "2FA must be reported enabled once the secret + flag are set"
    );
    assert!(status.has_backup_codes);
    assert_eq!(status.backup_codes_remaining, hashed_backup_codes.len());

    let wrong_verify = two_factor_service::verify_2fa_code(
        &pool,
        user_id,
        TwoFactorVerifyRequest {
            code: "000000".to_string(),
        },
    )
    .await;
    assert!(
        matches!(wrong_verify, Err(ApiError::Unauthorized(_))),
        "an incorrect TOTP code must be rejected, got {wrong_verify:?}"
    );

    let verify_code = totp.generate_current().to_string();
    let verify_result = two_factor_service::verify_2fa_code(
        &pool,
        user_id,
        TwoFactorVerifyRequest {
            code: verify_code.clone(),
        },
    )
    .await;
    assert!(
        verify_result.is_ok(),
        "a valid live TOTP code should verify, got {verify_result:?}"
    );

    // Replaying the same TOTP step immediately must be rejected (F-04 single-use).
    let replay_verify = two_factor_service::verify_2fa_code(
        &pool,
        user_id,
        TwoFactorVerifyRequest { code: verify_code },
    )
    .await;
    assert!(
        matches!(replay_verify, Err(ApiError::Unauthorized(_))),
        "replaying a used TOTP code must be rejected, got {replay_verify:?}"
    );

    // Clear used-step buckets to advance past the verify step without sleeping 30s.
    sqlx::query("DELETE FROM rate_limit_buckets WHERE bucket LIKE $1")
        .bind(format!("totp_used:{user_id}:%"))
        .execute(&pool)
        .await
        .unwrap();

    let disable_wrong = two_factor_service::disable_2fa(
        &pool,
        user_id,
        TwoFactorDisableRequest {
            code: "000000".to_string(),
            password: Some(password.to_string()),
        },
    )
    .await;
    assert!(
        matches!(disable_wrong, Err(ApiError::BadRequest(_))),
        "disabling with an invalid code must be rejected, got {disable_wrong:?}"
    );

    let live_code = totp.generate_current().to_string();
    let wrong_password_disable = two_factor_service::disable_2fa(
        &pool,
        user_id,
        TwoFactorDisableRequest {
            code: live_code.clone(),
            password: Some("WrongPassword!123".to_string()),
        },
    )
    .await;
    assert!(
        matches!(wrong_password_disable, Err(ApiError::Forbidden(_))),
        "disabling with a wrong password must be forbidden without spending TOTP, got {wrong_password_disable:?}"
    );

    two_factor_service::disable_2fa(
        &pool,
        user_id,
        TwoFactorDisableRequest {
            code: live_code,
            password: Some(password.to_string()),
        },
    )
    .await
    .expect("disabling with the right password and unspent live TOTP code should succeed");

    let status_after = two_factor_service::get_2fa_status(&pool, user_id)
        .await
        .expect("get_2fa_status after disable should succeed");
    assert!(
        !status_after.enabled,
        "2FA must be reported disabled after disable_2fa"
    );
    assert!(
        !status_after.has_backup_codes,
        "backup codes must be cleared after disable_2fa"
    );

    let (secret_after, codes_after): (Option<String>, Option<Vec<String>>) = sqlx::query_as(
        "SELECT two_factor_secret, two_factor_recovery_codes FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        secret_after.is_none(),
        "disable_2fa must clear the stored secret"
    );
    assert!(
        codes_after.is_none(),
        "disable_2fa must clear the stored recovery codes"
    );

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
}

// ---------------------------------------------------------------------------
// Scenario 9: the FULL two-factor lifecycle through the service layer --
// setup (writes a `two_factor_challenges` row), enable (persists hashed
// backup codes as a native Postgres text[]), regenerate backup codes, and
// finally disable via a RECOVERY code (the consumption branch that removes
// the used code through `update_recovery_codes` before disabling).
//
// This is the regression test for the two 2026-07-26 bugs: a missing
// `two_factor_challenges` table (every `setup_2fa` call 500'd) and
// `array_to_json` binding a JSON string against the `text[]` column
// `users.two_factor_recovery_codes` (every `enable_2fa` /
// `update_recovery_codes` call failed at the database). Both paths must now
// round-trip for real against live PostgreSQL.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn postgres_two_factor_setup_enable_regenerate_and_recovery_code_disable() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let user_id = 920_009;
    let username = "rbac920_user_2fa_full".to_string();
    let email = "rbac920-2fa-full@hotel.local".to_string();
    let password = "S3cure!Passw0rd-2fa2";

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
    upsert_test_user(&pool, user_id, &username, &email, password).await;

    // --- setup_2fa: must create a two_factor_challenges row ------------------
    let setup = two_factor_service::setup_2fa(
        &pool,
        user_id,
        TwoFactorSetupRequest {
            password: Some(password.to_string()),
        },
    )
    .await
    .expect("setup_2fa must succeed now that two_factor_challenges exists");
    let first_challenge = setup["challenge_code"]
        .as_str()
        .expect("setup_2fa must return a challenge_code")
        .to_string();

    // Calling setup again must hit the ON CONFLICT (user_id, purpose) branch:
    // same single row, replaced challenge code, fresh secret.
    let setup_again = two_factor_service::setup_2fa(
        &pool,
        user_id,
        TwoFactorSetupRequest {
            password: Some(password.to_string()),
        },
    )
    .await
    .expect("a second setup_2fa call must upsert, not error");
    let second_challenge = setup_again["challenge_code"]
        .as_str()
        .expect("second setup_2fa must return a challenge_code")
        .to_string();
    assert_ne!(
        first_challenge, second_challenge,
        "re-running setup must mint a fresh challenge code"
    );
    let (challenge_rows,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM two_factor_challenges WHERE user_id = $1 AND purpose = 'setup'",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("counting challenge rows must succeed");
    assert_eq!(
        challenge_rows, 1,
        "ON CONFLICT (user_id, purpose) must keep exactly one setup challenge per user"
    );

    // The table must store the challenge hashed (sha-256 hex), never plaintext.
    let (stored_challenge,): (String,) = sqlx::query_as(
        "SELECT challenge_code FROM two_factor_challenges WHERE user_id = $1 AND purpose = 'setup'",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("reading the stored challenge must succeed");
    assert_ne!(
        stored_challenge, second_challenge,
        "the plaintext challenge must never be stored"
    );
    assert_eq!(
        stored_challenge,
        AuthService::hash_refresh_token(&second_challenge),
        "the stored challenge must be the sha-256 hash of the plaintext returned to the client"
    );

    // The secret from the LATEST setup call is the one persisted on the user.
    let secret = setup_again["secret"]
        .as_str()
        .expect("setup_2fa must return the TOTP secret")
        .to_string();
    let totp = build_totp(&secret);

    // --- enable_2fa: challenge gating ----------------------------------------
    // A stale challenge (the one replaced by the second setup call) must be
    // rejected even alongside a valid live TOTP code, without enabling 2FA.
    let stale_attempt = two_factor_service::enable_2fa(
        &pool,
        user_id,
        TwoFactorEnableRequest {
            password: Some(password.to_string()),
            code: totp.generate_current().to_string(),
            challenge_code: first_challenge.clone(),
        },
    )
    .await;
    match stale_attempt {
        Err(ApiError::BadRequest(message)) => assert!(
            message.contains("challenge"),
            "stale-challenge rejection must come from the challenge check, got {message:?}"
        ),
        other => panic!("a stale challenge must not enable 2FA, got {other:?}"),
    }

    // An expired challenge must be rejected too, and rejection must not delete
    // the row (only a successful match consumes it).
    sqlx::query(
        "UPDATE two_factor_challenges SET expires_at = CURRENT_TIMESTAMP - INTERVAL '1 minute' \
         WHERE user_id = $1 AND purpose = 'setup'",
    )
    .bind(user_id)
    .execute(&pool)
    .await
    .expect("expiring the challenge must succeed");
    let expired_attempt = two_factor_service::enable_2fa(
        &pool,
        user_id,
        TwoFactorEnableRequest {
            password: Some(password.to_string()),
            code: totp.generate_current().to_string(),
            challenge_code: second_challenge.clone(),
        },
    )
    .await;
    match expired_attempt {
        Err(ApiError::BadRequest(message)) => assert!(
            message.contains("challenge"),
            "expired-challenge rejection must come from the challenge check, got {message:?}"
        ),
        other => panic!("an expired challenge must not enable 2FA, got {other:?}"),
    }
    sqlx::query(
        "UPDATE two_factor_challenges SET expires_at = CURRENT_TIMESTAMP + INTERVAL '10 minutes' \
         WHERE user_id = $1 AND purpose = 'setup'",
    )
    .bind(user_id)
    .execute(&pool)
    .await
    .expect("restoring the challenge expiry must succeed");

    // A wrong TOTP code must fail BEFORE the challenge is consumed, so a code
    // typo leaves the single-use challenge intact for a retry.
    let mut wrong_code = totp.generate_current().to_string();
    let last_digit = wrong_code.pop().expect("TOTP codes are non-empty");
    wrong_code.push(if last_digit == '9' {
        '0'
    } else {
        (last_digit as u8 + 1) as char
    });
    let wrong_code_attempt = two_factor_service::enable_2fa(
        &pool,
        user_id,
        TwoFactorEnableRequest {
            password: Some(password.to_string()),
            code: wrong_code,
            challenge_code: second_challenge.clone(),
        },
    )
    .await;
    match wrong_code_attempt {
        Err(ApiError::BadRequest(message)) => assert!(
            !message.contains("challenge"),
            "a wrong TOTP code must be rejected by the TOTP check, before the \
             challenge is even consulted, got {message:?}"
        ),
        other => panic!("a wrong TOTP code must not enable 2FA, got {other:?}"),
    }
    let (rows_after_failures,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM two_factor_challenges WHERE user_id = $1 AND purpose = 'setup'",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("counting challenge rows must succeed");
    assert_eq!(
        rows_after_failures, 1,
        "failed enable attempts must never consume the challenge row"
    );

    // --- enable_2fa: must persist hashed backup codes as native text[] -------
    let enable_code = totp.generate_current().to_string();
    let enable = two_factor_service::enable_2fa(
        &pool,
        user_id,
        TwoFactorEnableRequest {
            password: Some(password.to_string()),
            code: enable_code,
            challenge_code: second_challenge.clone(),
        },
    )
    .await
    .expect("enable_2fa must succeed with a valid live TOTP code and challenge");
    let original_backup_codes: Vec<String> = enable["backup_codes"]
        .as_array()
        .expect("enable_2fa must return backup_codes")
        .iter()
        .map(|v| {
            v.as_str()
                .expect("backup codes must be strings")
                .to_string()
        })
        .collect();
    assert_eq!(original_backup_codes.len(), 10);

    let (enabled_now, stored_hashes): (bool, Option<Vec<String>>) = sqlx::query_as(
        "SELECT two_factor_enabled, two_factor_recovery_codes FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("reading the enabled user row must succeed");
    assert!(enabled_now, "enable_2fa must set two_factor_enabled");
    let stored_hashes = stored_hashes.expect("enable_2fa must persist recovery codes");
    assert_eq!(stored_hashes.len(), 10);
    assert!(
        stored_hashes
            .iter()
            .all(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())),
        "recovery codes must be stored as sha-256 hex hashes, got {stored_hashes:?}"
    );
    assert!(
        stored_hashes.contains(&AuthService::hash_recovery_code(&original_backup_codes[0])),
        "stored hashes must correspond to the plaintext codes returned to the caller"
    );

    // The successful enable must have consumed the challenge: single-use.
    let (rows_after_enable,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM two_factor_challenges WHERE user_id = $1 AND purpose = 'setup'",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("counting challenge rows must succeed");
    assert_eq!(
        rows_after_enable, 0,
        "a successful enable_2fa must delete the consumed challenge row"
    );

    // --- regenerate_backup_codes: exercises update_recovery_codes ------------
    sqlx::query("DELETE FROM rate_limit_buckets WHERE bucket LIKE $1")
        .bind(format!("totp_used:{user_id}:%"))
        .execute(&pool)
        .await
        .unwrap();
    let regen_code = totp.generate_current().to_string();
    let regen = two_factor_service::regenerate_backup_codes(
        &pool,
        user_id,
        RegenerateBackupCodesRequest {
            code: regen_code,
            password: Some(password.to_string()),
        },
    )
    .await
    .expect("regenerate_backup_codes must succeed with a valid live TOTP code");
    let new_backup_codes: Vec<String> = regen["backup_codes"]
        .as_array()
        .expect("regenerate must return backup_codes")
        .iter()
        .map(|v| {
            v.as_str()
                .expect("backup codes must be strings")
                .to_string()
        })
        .collect();
    assert_eq!(new_backup_codes.len(), 10);

    let (rotated_hashes,): (Option<Vec<String>>,) =
        sqlx::query_as("SELECT two_factor_recovery_codes FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("reading rotated codes must succeed");
    let rotated_hashes = rotated_hashes.expect("rotation must leave recovery codes present");
    assert!(
        rotated_hashes.contains(&AuthService::hash_recovery_code(&new_backup_codes[0])),
        "rotated storage must contain the new codes"
    );
    assert!(
        !rotated_hashes.contains(&AuthService::hash_recovery_code(&original_backup_codes[0])),
        "rotation must invalidate every original backup code"
    );

    // --- disable_2fa via recovery code ---------------------------------------
    // A revoked (pre-rotation) code must be rejected...
    let disable_revoked = two_factor_service::disable_2fa(
        &pool,
        user_id,
        TwoFactorDisableRequest {
            code: original_backup_codes[0].clone(),
            password: Some(password.to_string()),
        },
    )
    .await;
    assert!(
        matches!(disable_revoked, Err(ApiError::BadRequest(_))),
        "a rotated-away recovery code must not disable 2FA, got {disable_revoked:?}"
    );

    // A wrong password must fail before consuming the recovery code...
    let disable_wrong_password = two_factor_service::disable_2fa(
        &pool,
        user_id,
        TwoFactorDisableRequest {
            code: new_backup_codes[0].clone(),
            password: Some("WrongPassword!123".to_string()),
        },
    )
    .await;
    assert!(
        matches!(disable_wrong_password, Err(ApiError::Forbidden(_))),
        "disabling with a wrong password must be forbidden without spending the recovery code, got {disable_wrong_password:?}"
    );

    // ...while a current recovery code must consume itself (update_recovery_codes)
    // and then disable 2FA entirely.
    two_factor_service::disable_2fa(
        &pool,
        user_id,
        TwoFactorDisableRequest {
            code: new_backup_codes[0].clone(),
            password: Some(password.to_string()),
        },
    )
    .await
    .expect("a current recovery code must disable 2FA");

    let (enabled_after, secret_after, codes_after): (bool, Option<String>, Option<Vec<String>>) =
        sqlx::query_as(
            "SELECT two_factor_enabled, two_factor_secret, two_factor_recovery_codes \
             FROM users WHERE id = $1",
        )
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .expect("reading the disabled user row must succeed");
    assert!(!enabled_after, "disable_2fa must clear the enabled flag");
    assert!(
        secret_after.is_none(),
        "disable_2fa must clear the stored secret"
    );
    assert!(
        codes_after.is_none(),
        "disable_2fa must clear the stored recovery codes"
    );

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
}

// ---------------------------------------------------------------------------
// Scenario 10: login with a RECOVERY code -- the lost-authenticator path.
//
// `services::auth::login`'s 2FA branch accepts either a live TOTP code or an
// unused recovery code in `totp_code`. A recovery-code login must (a) succeed,
// (b) consume the code (single use -- replay must be rejected), (c) report the
// remaining count on `AuthResponse.recovery_codes_remaining` so the client can
// warn the user, and (d) leave both a `two_factor_recovery_code_used` audit
// row and a `login_success` row with method `password+2fa_recovery`. A normal
// TOTP login must leave `recovery_codes_remaining` unset and consume nothing.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn postgres_login_with_recovery_code_consumes_code_and_audits() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    ensure_test_app_config();

    // 920_012: ids 920_010/920_011 are taken by Scenarios 4/5's actor users,
    // and test fns run concurrently -- sharing an id lets their upsert/cleanup
    // reset this user's 2FA state mid-scenario.
    let user_id = 920_012;
    let username = "rbac920_user_2fa_login".to_string();
    let email = "rbac920-2fa-login@hotel.local".to_string();
    let password = "S3cure!Passw0rd-2fa3";

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
    upsert_test_user(&pool, user_id, &username, &email, password).await;

    // Seed the enabled-2FA end state directly (same pattern as Scenario 8):
    // a real secret plus hashed backup codes bound as a native text[].
    let (secret, _qr_url) = AuthService::generate_totp_secret(&username, "Hotel App Test")
        .expect("generating a TOTP secret must succeed");
    let backup_codes = AuthService::generate_backup_codes();
    let hashed_backup_codes: Vec<String> = backup_codes
        .iter()
        .map(|code| AuthService::hash_recovery_code(code))
        .collect();
    sqlx::query(
        "UPDATE users \
         SET two_factor_enabled = true, two_factor_secret = $2, two_factor_recovery_codes = $3 \
         WHERE id = $1",
    )
    .bind(user_id)
    .bind(&secret)
    .bind(&hashed_backup_codes)
    .execute(&pool)
    .await
    .expect("seeding the enabled 2FA precondition must succeed");

    let login_req = |code: Option<String>| LoginRequest {
        username: username.clone(),
        password: password.to_string(),
        totp_code: code,
    };

    // (a) Correct password but no code: rejected, and the error must now
    // advertise the recovery-code option.
    let missing = auth_service::login(&pool, login_req(None), None, None, None).await;
    match missing {
        Err(
            ref error @ ApiError::TwoFactorRequired {
                ref available_methods,
                ..
            },
        ) => {
            assert!(
                available_methods
                    .iter()
                    .any(|method| method == "backup_code"),
                "the 2FA-required answer must offer backup codes, got {available_methods:?}"
            );
            assert!(
                error.to_string().contains("2FA required"),
                "the 2FA-required error must keep its stable wording, got {error}"
            );
        }
        other => panic!("login without a 2FA code must be TwoFactorRequired, got {other:?}"),
    }

    // (b) A well-formed but unknown recovery code: rejected. 'Z' is outside
    // the hex alphabet backup codes are built from, so this can never collide
    // with a generated code.
    let wrong = auth_service::login(
        &pool,
        login_req(Some("ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ".to_string())),
        None,
        None,
        None,
    )
    .await;
    assert!(
        matches!(wrong, Err(ApiError::TwoFactorInvalid { .. })),
        "an unknown recovery code must be rejected, got {wrong:?}"
    );
    let (stored_after_reject,): (Option<Vec<String>>,) =
        sqlx::query_as("SELECT two_factor_recovery_codes FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("reading codes after a rejected attempt must succeed");
    assert_eq!(
        stored_after_reject.as_deref(),
        Some(hashed_backup_codes.as_slice()),
        "a rejected code must not consume or reorder anything"
    );

    // (c) A live TOTP login still works and does not touch the recovery codes.
    let totp = build_totp(&secret);
    let (totp_response, _refresh) = auth_service::login(
        &pool,
        login_req(Some(totp.generate_current().to_string())),
        None,
        None,
        None,
    )
    .await
    .expect("a live TOTP login must succeed");
    assert!(
        totp_response.recovery_codes_remaining.is_none(),
        "a TOTP login must not report recovery_codes_remaining"
    );

    // (d) A recovery-code login succeeds, consumes exactly that code, and
    // reports the remaining count.
    let used_code = backup_codes[0].clone();
    let (recovery_response, _refresh) =
        auth_service::login(&pool, login_req(Some(used_code.clone())), None, None, None)
            .await
            .expect("an unused recovery code must log the user in");
    assert_eq!(
        recovery_response.recovery_codes_remaining,
        Some(backup_codes.len() - 1),
        "the response must report how many recovery codes remain"
    );

    let (stored_after,): (Option<Vec<String>>,) =
        sqlx::query_as("SELECT two_factor_recovery_codes FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("reading the remaining codes must succeed");
    let stored_after = stored_after.expect("recovery codes must still be present after one use");
    assert_eq!(stored_after.len(), backup_codes.len() - 1);
    assert!(
        !stored_after.contains(&AuthService::hash_recovery_code(&used_code)),
        "the used code's hash must be removed from storage"
    );
    assert!(
        stored_after.contains(&AuthService::hash_recovery_code(&backup_codes[1])),
        "unused codes must survive the consumption"
    );

    let (recovery_audit_rows,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_logs \
         WHERE user_id = $1 AND action = 'two_factor_recovery_code_used'",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("counting recovery-use audit rows must succeed");
    assert_eq!(
        recovery_audit_rows, 1,
        "consuming a recovery code at login must write exactly one audit row"
    );

    let (recovery_method_rows,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_logs \
         WHERE user_id = $1 AND action = 'login_success' \
           AND details->>'method' = 'password+2fa_recovery'",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("counting login_success rows must succeed");
    assert_eq!(
        recovery_method_rows, 1,
        "a recovery-code login must be audited with method password+2fa_recovery"
    );

    // (e) Replaying the SAME recovery code must fail -- it was consumed.
    let replay = auth_service::login(&pool, login_req(Some(used_code)), None, None, None).await;
    assert!(
        matches!(replay, Err(ApiError::TwoFactorInvalid { .. })),
        "a consumed recovery code must be rejected on reuse, got {replay:?}"
    );

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
}

// ---------------------------------------------------------------------------
// Scenario 11: the permission-superset guard on role grants.
//
// Fixture ids use the `921_xxx` block (users `921_0xx`, roles `921_1xx`),
// verified collision-free against every other id in tests/ before use.
//
// This reproduces the escalation that priority-only checking allowed: the
// seeded `manager` role (priority 80) outranks `senior_reviewer` (75) but
// holds none of its `ekyc:*` permissions, so a manager could assign the role
// to *themselves* and acquire powers nobody granted them. The fixture roles
// below mirror that shape with seeded housekeeping/rooms permissions.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn postgres_actor_cannot_grant_a_role_conferring_permissions_they_lack() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 921_001;
    let actor_role = 921_101; // priority 80, holds housekeeping:update
    let foreign_role = 921_102; // priority 75, holds rooms:update (actor lacks it)
    let subset_role = 921_103; // priority 75, holds housekeeping:update only

    let all_roles = [actor_role, foreign_role, subset_role];
    cleanup_rbac_fixture(&pool, &[actor_id], &all_roles).await;

    upsert_test_user(
        &pool,
        actor_id,
        "rbac_esc_actor",
        "rbac_esc_actor@example.com",
        "Password123!",
    )
    .await;

    upsert_custom_role(&pool, actor_role, "rbac_esc_actor_role", 80).await;
    upsert_custom_role(&pool, foreign_role, "rbac_esc_foreign_role", 75).await;
    upsert_custom_role(&pool, subset_role, "rbac_esc_subset_role", 75).await;

    let housekeeping_update = permission_id(&pool, "housekeeping:update").await;
    let rooms_update = permission_id(&pool, "rooms:update").await;

    set_role_permission_fixture(&pool, actor_role, housekeeping_update).await;
    set_role_permission_fixture(&pool, subset_role, housekeeping_update).await;
    set_role_permission_fixture(&pool, foreign_role, rooms_update).await;

    assign_user_role_fixture(&pool, actor_id, actor_role).await;
    rbac_cache::clear_all();

    // (a) The exploit. Priority passes (75 < 80) but the role confers
    // `rooms:update`, which the actor does not hold. Must be refused.
    let escalation = rbac_service::assign_role_to_user(
        &pool,
        actor_id,
        AssignRoleInput {
            user_id: actor_id,
            role_id: foreign_role,
            expires_at: None,
        },
    )
    .await;
    assert!(
        matches!(escalation, Err(ApiError::Forbidden(_))),
        "granting a role that confers an unheld permission must be Forbidden, got {escalation:?}"
    );

    // The refusal must be a refusal, not a partially-applied write.
    let landed: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM user_roles WHERE user_id = $1 AND role_id = $2")
            .bind(actor_id)
            .bind(foreign_role)
            .fetch_one(&pool)
            .await
            .expect("counting user_roles must succeed");
    assert_eq!(landed, 0, "a refused grant must leave no user_roles row");

    // (b) Positive control: identical priority, but every permission it
    // confers is already held. This must still succeed, or the guard has
    // broken legitimate delegation rather than just the escalation.
    let allowed = rbac_service::assign_role_to_user(
        &pool,
        actor_id,
        AssignRoleInput {
            user_id: actor_id,
            role_id: subset_role,
            expires_at: None,
        },
    )
    .await;
    assert!(
        allowed.is_ok(),
        "granting a role whose permissions the actor already holds must succeed, got {allowed:?}"
    );

    cleanup_rbac_fixture(&pool, &[actor_id], &all_roles).await;
}

#[tokio::test]
async fn postgres_non_super_admin_cannot_rewrite_a_system_role_permission_set() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 921_002;
    let actor_role = 921_104; // priority 80: outranks the seeded `guest` role (20)

    cleanup_rbac_fixture(&pool, &[actor_id], &[actor_role]).await;

    upsert_test_user(
        &pool,
        actor_id,
        "rbac_sysrole_actor",
        "rbac_sysrole_actor@example.com",
        "Password123!",
    )
    .await;
    upsert_custom_role(&pool, actor_role, "rbac_sysrole_actor_role", 80).await;
    let housekeeping_update = permission_id(&pool, "housekeeping:update").await;
    set_role_permission_fixture(&pool, actor_role, housekeeping_update).await;
    assign_user_role_fixture(&pool, actor_id, actor_role).await;
    rbac_cache::clear_all();

    let guest_role = role_id_by_name(&pool, "guest").await;
    let before: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM role_permissions WHERE role_id = $1")
            .bind(guest_role)
            .fetch_one(&pool)
            .await
            .expect("counting the guest role's permissions must succeed");

    // Outranking a system role on priority used to be enough to empty its
    // permission set; `update_role`/`delete_role` refused system roles but the
    // permission-membership paths had no equivalent guard.
    let wiped = rbac_service::replace_role_permissions(
        &pool,
        actor_id,
        guest_role,
        RolePermissionIdsInput {
            permission_ids: vec![],
        },
    )
    .await;
    assert!(
        matches!(wiped, Err(ApiError::Forbidden(_))),
        "a non-super-admin must not rewrite a system role's permissions, got {wiped:?}"
    );

    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM role_permissions WHERE role_id = $1")
        .bind(guest_role)
        .fetch_one(&pool)
        .await
        .expect("counting the guest role's permissions must succeed");
    assert_eq!(
        before, after,
        "the seeded guest role's permission set must be untouched"
    );

    cleanup_rbac_fixture(&pool, &[actor_id], &[actor_role]).await;
}

// ---------------------------------------------------------------------------
// Grant provenance: every grant a staff member makes records who made it, and
// replacing a role or permission set re-credits none of the grants it keeps.
// ---------------------------------------------------------------------------

/// `(assigned_by, assigned_at)` of one `user_roles` row, if it exists.
async fn role_grant(pool: &PgPool, user_id: i64, role_id: i64) -> Option<(Option<i64>, String)> {
    sqlx::query_as(
        "SELECT assigned_by, assigned_at::text FROM user_roles WHERE user_id = $1 AND role_id = $2",
    )
    .bind(user_id)
    .bind(role_id)
    .fetch_optional(pool)
    .await
    .expect("reading a user_roles row must succeed")
}

/// `(granted_by, granted_at)` of one `role_permissions` row, if it exists.
async fn permission_grant(
    pool: &PgPool,
    role_id: i64,
    permission_id: i64,
) -> Option<(Option<i64>, String)> {
    sqlx::query_as(
        "SELECT granted_by, granted_at::text FROM role_permissions \
         WHERE role_id = $1 AND permission_id = $2",
    )
    .bind(role_id)
    .bind(permission_id)
    .fetch_optional(pool)
    .await
    .expect("reading a role_permissions row must succeed")
}

async fn user_ids_by_username(pool: &PgPool, usernames: &[&str]) -> Vec<i64> {
    let usernames: Vec<String> = usernames.iter().map(|name| name.to_string()).collect();
    sqlx::query_scalar("SELECT id FROM users WHERE username = ANY($1)")
        .bind(usernames)
        .fetch_all(pool)
        .await
        .expect("looking up fixture users must succeed")
}

#[tokio::test]
async fn postgres_grants_record_the_staff_member_who_made_them() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    ensure_test_app_config();

    let actor_a = 921_003;
    let actor_b = 921_004;
    let target = 921_005;
    let role_one = 921_105;
    let role_two = 921_106;
    let roles = [role_one, role_two];
    // Accounts the users service creates get generated ids; find them by name.
    let created_names = ["rbac_prov_created", "rbac_prov_invited"];

    let leftovers = user_ids_by_username(&pool, &created_names).await;
    let fixed = [actor_a, actor_b, target];
    cleanup_rbac_fixture(&pool, &[&fixed[..], &leftovers].concat(), &roles).await;

    upsert_test_user(
        &pool,
        actor_a,
        "rbac_prov_actor_a",
        "rbac-prov-actor-a@hotel.local",
        "S3cure!Passw0rd-ProvA",
    )
    .await;
    upsert_test_user(
        &pool,
        actor_b,
        "rbac_prov_actor_b",
        "rbac-prov-actor-b@hotel.local",
        "S3cure!Passw0rd-ProvB",
    )
    .await;
    upsert_test_user(
        &pool,
        target,
        "rbac_prov_target",
        "rbac-prov-target@hotel.local",
        "S3cure!Passw0rd-ProvT",
    )
    .await;
    let admin_role_id = role_id_by_name(&pool, "admin").await;
    assign_user_role_fixture(&pool, actor_a, admin_role_id).await;
    assign_user_role_fixture(&pool, actor_b, admin_role_id).await;
    upsert_custom_role(&pool, role_one, "rbac_prov_role_one", 10).await;
    upsert_custom_role(&pool, role_two, "rbac_prov_role_two", 10).await;
    let hk_read = permission_id(&pool, "housekeeping:read").await;
    let hk_update = permission_id(&pool, "housekeeping:update").await;
    let hk_create = permission_id(&pool, "housekeeping:create").await;
    set_role_permission_fixture(&pool, role_one, hk_read).await;
    set_role_permission_fixture(&pool, role_two, hk_read).await;
    rbac_cache::clear_all();

    // Roles: a direct grant records its grantor.
    rbac_service::assign_role_to_user(
        &pool,
        actor_a,
        AssignRoleInput {
            user_id: target,
            role_id: role_one,
            expires_at: None,
        },
    )
    .await
    .expect("actor A should be able to grant a lower-priority role");
    let first_grant = role_grant(&pool, target, role_one)
        .await
        .expect("the grant must exist");
    assert_eq!(
        first_grant.0,
        Some(actor_a),
        "a direct grant records who made it"
    );

    // A replace by someone else credits only what it adds.
    rbac_service::replace_user_roles(
        &pool,
        actor_b,
        target,
        UserRoleIdsInput {
            role_ids: vec![role_one, role_two],
            expires_at: None,
        },
    )
    .await
    .expect("actor B should be able to replace the target's roles");
    assert_eq!(
        role_grant(&pool, target, role_one).await,
        Some(first_grant),
        "a role the replace keeps must still name its original grantor and time"
    );
    assert_eq!(
        role_grant(&pool, target, role_two)
            .await
            .map(|grant| grant.0),
        Some(Some(actor_b)),
        "a role the replace adds is credited to whoever saved it"
    );

    rbac_service::replace_user_roles(
        &pool,
        actor_b,
        target,
        UserRoleIdsInput {
            role_ids: vec![role_two],
            expires_at: None,
        },
    )
    .await
    .expect("actor B should be able to drop a role");
    assert_eq!(
        role_grant(&pool, target, role_one).await,
        None,
        "a dropped role is gone"
    );
    assert_eq!(
        role_grant(&pool, target, role_two)
            .await
            .map(|grant| grant.0),
        Some(Some(actor_b))
    );

    // Permissions: the same rules on a role's permission set. The fixture's
    // `housekeeping:read` row has no grantor and must not acquire one.
    rbac_service::replace_role_permissions(
        &pool,
        actor_a,
        role_two,
        RolePermissionIdsInput {
            permission_ids: vec![hk_read, hk_update],
        },
    )
    .await
    .expect("actor A should be able to extend the role's permissions");
    assert_eq!(
        permission_grant(&pool, role_two, hk_read)
            .await
            .map(|grant| grant.0),
        Some(None),
        "a permission the replace keeps is not re-credited"
    );
    let update_grant = permission_grant(&pool, role_two, hk_update)
        .await
        .expect("the added permission must exist");
    assert_eq!(update_grant.0, Some(actor_a));

    rbac_service::assign_permission_to_role(
        &pool,
        actor_b,
        AssignPermissionInput {
            role_id: role_two,
            permission_id: hk_create,
        },
    )
    .await
    .expect("actor B should be able to add one permission");
    assert_eq!(
        permission_grant(&pool, role_two, hk_create)
            .await
            .map(|grant| grant.0),
        Some(Some(actor_b))
    );

    rbac_service::replace_role_permissions(
        &pool,
        actor_b,
        role_two,
        RolePermissionIdsInput {
            permission_ids: vec![hk_update, hk_create],
        },
    )
    .await
    .expect("actor B should be able to drop a permission");
    assert_eq!(permission_grant(&pool, role_two, hk_read).await, None);
    assert_eq!(
        permission_grant(&pool, role_two, hk_update).await,
        Some(update_grant),
        "actor B's replace must not take credit for actor A's grant"
    );

    // Accounts created or invited with roles record who gave them.
    let created = users_service::create_user(
        &pool,
        actor_a,
        UserCreateInput {
            username: created_names[0].to_string(),
            email: "rbac-prov-created@hotel.local".to_string(),
            password: "S3cure!Passw0rd-ProvC".to_string(),
            full_name: None,
            phone: None,
            role_ids: Some(vec![role_one]),
        },
    )
    .await
    .expect("actor A should be able to create an account with a role");
    let invited = users_service::invite_user(
        &pool,
        actor_b,
        InviteUserInput {
            username: created_names[1].to_string(),
            email: "rbac-prov-invited@hotel.local".to_string(),
            full_name: None,
            phone: None,
            role_ids: Some(vec![role_two]),
        },
    )
    .await
    .expect("actor B should be able to invite an account with a role");
    let created_grant = role_grant(&pool, created.id, role_one)
        .await
        .map(|grant| grant.0);
    let invited_grant = role_grant(&pool, invited.user.id, role_two)
        .await
        .map(|grant| grant.0);

    cleanup_rbac_fixture(
        &pool,
        &[&fixed[..], &[created.id, invited.user.id]].concat(),
        &roles,
    )
    .await;
    assert_eq!(
        created_grant,
        Some(Some(actor_a)),
        "create_user records its grantor"
    );
    assert_eq!(
        invited_grant,
        Some(Some(actor_b)),
        "invite_user records its grantor"
    );
}

#[tokio::test]
async fn postgres_two_factor_enrollment_requires_existing_password() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let user_id = 920_020;
    let password = "S3cure!Enrollment-Password";
    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
    upsert_test_user(
        &pool,
        user_id,
        "rbac920_enrollment",
        "rbac920-enrollment@hotel.local",
        password,
    )
    .await;

    for supplied in [None, Some(""), Some("wrong password")] {
        let request = serde_json::from_value(serde_json::json!({"password": supplied})).unwrap();
        assert!(
            matches!(
                two_factor_service::setup_2fa(&pool, user_id, request).await,
                Err(ApiError::Forbidden(_))
            ),
            "a session alone must not create a factor"
        );
    }
    let secret: Option<String> = sqlx::query_scalar(concat!(
        "SELECT two_factor_secret FROM users WHERE id = ",
        hotel_app_be::param!(1)
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(secret.is_none(), "denied setup must not store a secret");
    let challenges: i64 = sqlx::query_scalar(concat!(
        "SELECT COUNT(*) FROM two_factor_challenges WHERE user_id = ",
        hotel_app_be::param!(1)
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(challenges, 0, "denied setup must not create challenges");

    let request = serde_json::from_value(serde_json::json!({"password": password})).unwrap();
    let setup = two_factor_service::setup_2fa(&pool, user_id, request)
        .await
        .unwrap();
    let totp = build_totp(setup["secret"].as_str().unwrap());
    // A valid pending setup (including one issued before this fix) is not
    // enough to enable a factor without the pre-existing password.
    for supplied in [None, Some(""), Some("wrong password")] {
        let request = serde_json::from_value(serde_json::json!({
            "password": supplied, "code": totp.generate_current().to_string(),
            "challenge_code": setup["challenge_code"],
        }))
        .unwrap();
        assert!(matches!(
            two_factor_service::enable_2fa(&pool, user_id, request).await,
            Err(ApiError::Forbidden(_))
        ));
    }
    let enabled: bool = sqlx::query_scalar(concat!(
        "SELECT two_factor_enabled FROM users WHERE id = ",
        hotel_app_be::param!(1)
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!enabled);
    let challenges: i64 = sqlx::query_scalar(concat!(
        "SELECT COUNT(*) FROM two_factor_challenges WHERE user_id = ",
        hotel_app_be::param!(1)
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        challenges, 1,
        "denied enable must not consume the setup challenge"
    );
    // Even possession of a legacy pending secret/challenge must not allow
    // passwordless enable, nor consume the challenge or issue recovery codes.
    let original_hash: String = sqlx::query_scalar(concat!(
        "SELECT password_hash FROM users WHERE id = ",
        hotel_app_be::param!(1)
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(concat!(
        "UPDATE users SET password_hash = NULL WHERE id = ",
        hotel_app_be::param!(1)
    ))
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();
    let request = serde_json::from_value(serde_json::json!({
        "password": password, "code": totp.generate_current().to_string(),
        "challenge_code": setup["challenge_code"],
    }))
    .unwrap();
    assert!(matches!(
        two_factor_service::enable_2fa(&pool, user_id, request).await,
        Err(ApiError::Forbidden(_))
    ));
    let codes: Option<Vec<String>> = sqlx::query_scalar(concat!(
        "SELECT two_factor_recovery_codes FROM users WHERE id = ",
        hotel_app_be::param!(1)
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(codes.is_none());
    sqlx::query(concat!(
        "UPDATE users SET password_hash = ",
        hotel_app_be::param!(1),
        " WHERE id = ",
        hotel_app_be::param!(2)
    ))
    .bind(original_hash)
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();
    let request = serde_json::from_value(serde_json::json!({
        "password": password, "code": totp.generate_current().to_string(),
        "challenge_code": setup["challenge_code"],
    }))
    .unwrap();
    two_factor_service::enable_2fa(&pool, user_id, request)
        .await
        .unwrap();

    // Passwordless accounts must not bootstrap a credential from a session.
    sqlx::query(concat!(
        "UPDATE users SET password_hash = NULL, two_factor_enabled = false WHERE id = ",
        hotel_app_be::param!(1)
    ))
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();
    let request = serde_json::from_value(serde_json::json!({"password": password})).unwrap();
    assert!(matches!(
        two_factor_service::setup_2fa(&pool, user_id, request).await,
        Err(ApiError::Forbidden(_))
    ));
    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
}

/// Helper to purge any leftover team row (by unique `code`) before/after tests.
async fn cleanup_team_fixture(pool: &PgPool, team_code: &str) {
    if let Some(team_id) = sqlx::query_scalar::<_, i64>("SELECT id FROM teams WHERE code = $1")
        .bind(team_code)
        .fetch_optional(pool)
        .await
        .unwrap()
    {
        sqlx::query("DELETE FROM team_roles WHERE team_id = $1")
            .bind(team_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM team_members WHERE team_id = $1")
            .bind(team_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM audit_logs WHERE resource_type = 'team' AND resource_id = $1")
            .bind(team_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM teams WHERE id = $1")
            .bind(team_id)
            .execute(pool)
            .await
            .unwrap();
    }
}

/// F-01 regression: an actor whose qualifying role expires cannot mint permanent
/// role-permission or team-role grants, and succeeds once the role is non-expiring.
#[tokio::test]
async fn postgres_expiring_role_holder_cannot_grant_permanent_team_or_role_permissions() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let actor_id = 922_001;
    let actor_role = 922_101;
    let target_role = 922_102;
    let team_code = "rbac922_f01_team";

    cleanup_team_fixture(&pool, team_code).await;
    cleanup_rbac_fixture(&pool, &[actor_id], &[actor_role, target_role]).await;

    upsert_test_user(
        &pool,
        actor_id,
        "rbac922_f01_actor",
        "rbac922-f01-actor@hotel.local",
        "S3cure!Passw0rd-F01",
    )
    .await;
    upsert_custom_role(&pool, actor_role, "rbac922_f01_actor_role", 80).await;
    upsert_custom_role(&pool, target_role, "rbac922_f01_target_role", 50).await;

    let hk_read = permission_id(&pool, "housekeeping:read").await;
    let hk_update = permission_id(&pool, "housekeeping:update").await;
    sqlx::query(
        "INSERT INTO role_permissions (role_id, permission_id) VALUES ($1, $2), ($1, $3) \
         ON CONFLICT DO NOTHING",
    )
    .bind(actor_role)
    .bind(hk_read)
    .bind(hk_update)
    .execute(&pool)
    .await
    .unwrap();
    set_role_permission_fixture(&pool, target_role, hk_read).await;

    assign_user_role_fixture(&pool, actor_id, actor_role).await;
    sqlx::query(
        "UPDATE user_roles SET expires_at = CURRENT_TIMESTAMP + INTERVAL '1 hour' \
         WHERE user_id = $1 AND role_id = $2",
    )
    .bind(actor_id)
    .bind(actor_role)
    .execute(&pool)
    .await
    .unwrap();
    rbac_cache::clear_all();

    let team = teams_service::create_team(
        &pool,
        actor_id,
        TeamCreateInput {
            code: team_code.to_string(),
            name: "RBAC 922 F01 Team".to_string(),
            description: None,
        },
    )
    .await
    .expect("team fixture must be created");

    let assign_perm = rbac_service::assign_permission_to_role(
        &pool,
        actor_id,
        AssignPermissionInput {
            role_id: target_role,
            permission_id: hk_update,
        },
    )
    .await;
    assert!(
        matches!(assign_perm, Err(ApiError::Forbidden(_))),
        "expiring role holder must not grant permanent role permissions: {assign_perm:?}"
    );

    let replace_perms = rbac_service::replace_role_permissions(
        &pool,
        actor_id,
        target_role,
        RolePermissionIdsInput {
            permission_ids: vec![hk_read, hk_update],
        },
    )
    .await;
    assert!(
        matches!(replace_perms, Err(ApiError::Forbidden(_))),
        "expiring role holder must not replace permanent role permissions: {replace_perms:?}"
    );

    let replace_team = teams_service::replace_team_roles(
        &pool,
        actor_id,
        team.id,
        TeamRoleIdsInput {
            role_ids: vec![target_role],
        },
    )
    .await;
    assert!(
        matches!(replace_team, Err(ApiError::Forbidden(_))),
        "expiring role holder must not confer permanent team roles: {replace_team:?}"
    );

    // Removing the expiry makes the same grants valid.
    sqlx::query("UPDATE user_roles SET expires_at = NULL WHERE user_id = $1 AND role_id = $2")
        .bind(actor_id)
        .bind(actor_role)
        .execute(&pool)
        .await
        .unwrap();
    rbac_cache::clear_all();

    rbac_service::assign_permission_to_role(
        &pool,
        actor_id,
        AssignPermissionInput {
            role_id: target_role,
            permission_id: hk_update,
        },
    )
    .await
    .expect("permanent role holder must be allowed to assign permission");
    rbac_service::replace_role_permissions(
        &pool,
        actor_id,
        target_role,
        RolePermissionIdsInput {
            permission_ids: vec![hk_read, hk_update],
        },
    )
    .await
    .expect("permanent role holder must be allowed to replace role permissions");
    teams_service::replace_team_roles(
        &pool,
        actor_id,
        team.id,
        TeamRoleIdsInput {
            role_ids: vec![target_role],
        },
    )
    .await
    .expect("permanent role holder must be allowed to set team roles");

    cleanup_team_fixture(&pool, team_code).await;
    cleanup_rbac_fixture(&pool, &[actor_id], &[actor_role, target_role]).await;
}

/// F-04 regression: deleting a passkey requires full step-up (password + live
/// unspent TOTP when 2FA is active), failed password never burns the TOTP step,
/// and success records `passkey_deleted`.
#[tokio::test]
async fn postgres_delete_passkey_requires_step_up_authentication() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let user_id = 922_002;
    let username = "rbac922_passkey".to_string();
    let email = "rbac922-passkey@hotel.local".to_string();
    let password = "S3cure!Passw0rd-Pk1";

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
    upsert_test_user(&pool, user_id, &username, &email, password).await;

    let (secret, _) = AuthService::generate_totp_secret(&username, "Hotel App Test")
        .expect("generating a TOTP secret must succeed");
    sqlx::query("UPDATE users SET two_factor_enabled = true, two_factor_secret = $2 WHERE id = $1")
        .bind(user_id)
        .bind(&secret)
        .execute(&pool)
        .await
        .unwrap();
    hotel_app_be::modules::passkey::repository::PasskeyRepository::insert_passkey(
        &pool,
        user_id,
        b"cred-rbac-922002",
        b"pk-rbac-922002",
        0,
        "F04 Test Key",
    )
    .await
    .unwrap();
    let passkeys = passkey_service::list_passkeys(&pool, user_id)
        .await
        .unwrap();
    let passkey_id = passkeys[0].id;
    let totp = build_totp(&secret);

    // Missing credentials must fail.
    let missing = passkey_service::delete_passkey(
        &pool,
        user_id,
        passkey_id,
        PasskeyDeleteRequest::default(),
    )
    .await;
    assert!(
        matches!(missing, Err(ApiError::Unauthorized(_))),
        "passkey deletion without step-up must fail: {missing:?}"
    );

    // Password alone is insufficient while 2FA is active.
    let password_only = passkey_service::delete_passkey(
        &pool,
        user_id,
        passkey_id,
        PasskeyDeleteRequest {
            password: Some(password.to_string()),
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(password_only, Err(ApiError::Unauthorized(_))),
        "passkey deletion without TOTP must fail when 2FA is enabled: {password_only:?}"
    );

    // Wrong password + live TOTP must fail WITHOUT consuming the TOTP step.
    let live_code = totp.generate_current().to_string();
    let wrong_pw = passkey_service::delete_passkey(
        &pool,
        user_id,
        passkey_id,
        PasskeyDeleteRequest {
            password: Some("WrongPassword!123".to_string()),
            totp_code: Some(live_code.clone()),
        },
    )
    .await;
    assert!(
        matches!(wrong_pw, Err(ApiError::Unauthorized(_))),
        "passkey deletion with wrong password must fail: {wrong_pw:?}"
    );

    // Right password + the exact same unspent TOTP step succeeds once.
    passkey_service::delete_passkey(
        &pool,
        user_id,
        passkey_id,
        PasskeyDeleteRequest {
            password: Some(password.to_string()),
            totp_code: Some(live_code),
        },
    )
    .await
    .expect("passkey deletion with valid password and unspent TOTP must succeed");

    assert!(
        passkey_service::list_passkeys(&pool, user_id)
            .await
            .unwrap()
            .is_empty(),
        "passkey must be deleted"
    );
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE user_id = $1 AND action = 'passkey_deleted'",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit_count, 1);

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
}

/// F-08 regression: `is_guest_only_user` ignores expired direct roles,
/// recognizes active team-conferred staff roles, and reverts when the team is
/// deactivated.
#[tokio::test]
async fn postgres_is_guest_only_user_respects_expiry_and_team_roles() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    let user_id = 922_003;
    let expired_staff_role = 922_103;
    let team_staff_role = 922_104;
    let team_code = "rbac922_f08_team";

    cleanup_team_fixture(&pool, team_code).await;
    cleanup_rbac_fixture(&pool, &[user_id], &[expired_staff_role, team_staff_role]).await;

    upsert_test_user(
        &pool,
        user_id,
        "rbac922_f08_guest",
        "rbac922-f08-guest@hotel.local",
        "S3cure!Passw0rd-F08",
    )
    .await;
    sqlx::query("UPDATE users SET user_type = 'guest' WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
    let guest_role_id = role_id_by_name(&pool, "guest").await;
    assign_user_role_fixture(&pool, user_id, guest_role_id).await;

    upsert_custom_role(&pool, expired_staff_role, "rbac922_f08_exp_role", 50).await;
    upsert_custom_role(&pool, team_staff_role, "rbac922_f08_team_role", 50).await;
    rbac_cache::clear_all();

    assert!(
        middleware::is_guest_only_user(&pool, user_id)
            .await
            .unwrap(),
        "guest user with only guest role must be guest-only"
    );

    // Expired direct staff role must not promote the account out of guest-only.
    assign_user_role_fixture(&pool, user_id, expired_staff_role).await;
    sqlx::query(
        "UPDATE user_roles SET expires_at = CURRENT_TIMESTAMP - INTERVAL '1 minute' \
         WHERE user_id = $1 AND role_id = $2",
    )
    .bind(user_id)
    .bind(expired_staff_role)
    .execute(&pool)
    .await
    .unwrap();
    rbac_cache::clear_all();
    assert!(
        middleware::is_guest_only_user(&pool, user_id)
            .await
            .unwrap(),
        "expired direct staff role must leave user guest-only"
    );

    // An active team conferring a non-guest role clears guest-only.
    let team = teams_service::create_team(
        &pool,
        user_id,
        TeamCreateInput {
            code: team_code.to_string(),
            name: "RBAC 922 F08 Team".to_string(),
            description: None,
        },
    )
    .await
    .unwrap();
    sqlx::query("INSERT INTO team_roles (team_id, role_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(team.id)
        .bind(team_staff_role)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO team_members (team_id, user_id, is_lead) VALUES ($1, $2, false) \
         ON CONFLICT DO NOTHING",
    )
    .bind(team.id)
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();
    rbac_cache::clear_all();
    assert!(
        !middleware::is_guest_only_user(&pool, user_id)
            .await
            .unwrap(),
        "active team staff role must clear guest-only status"
    );

    // Deactivating the team withdraws the effective staff role.
    sqlx::query("UPDATE teams SET is_active = false WHERE id = $1")
        .bind(team.id)
        .execute(&pool)
        .await
        .unwrap();
    rbac_cache::clear_all();
    assert!(
        middleware::is_guest_only_user(&pool, user_id)
            .await
            .unwrap(),
        "deactivating the team must restore guest-only status"
    );

    cleanup_team_fixture(&pool, team_code).await;
    cleanup_rbac_fixture(&pool, &[user_id], &[expired_staff_role, team_staff_role]).await;
}

/// F-09 regression: staff email change requires step-up before email
/// uniqueness (preventing email probing), preserves `is_verified = true`,
/// revokes sibling sessions while keeping the caller's `current_session_id`
/// active, and logs `profile_email_updated`.
#[tokio::test]
async fn postgres_staff_email_change_requires_step_up_preserves_verified_and_revokes_other_sessions()
 {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    ensure_test_app_config();

    let user_id = 922_004;
    let other_user = 922_005;
    let username = "rbac922_email_user".to_string();
    let old_email = "rbac922-email-old@hotel.local";
    let taken_email = "rbac922-email-taken@hotel.local";
    let new_email = "rbac922-email-new@hotel.local";
    let password = "S3cure!Passw0rd-Email1";

    cleanup_rbac_fixture(&pool, &[user_id, other_user], &[]).await;
    upsert_test_user(&pool, user_id, &username, old_email, password).await;
    upsert_test_user(
        &pool,
        other_user,
        "rbac922_email_other",
        taken_email,
        "S3cure!Passw0rd-Email2",
    )
    .await;

    let (auth_other, _) = auth_service::login(
        &pool,
        LoginRequest {
            username: username.clone(),
            password: password.to_string(),
            totp_code: None,
        },
        Some("127.0.0.1"),
        Some("rbac922-agent-other"),
        None,
    )
    .await
    .expect("first session login must succeed");
    let (auth_current, _) = auth_service::login(
        &pool,
        LoginRequest {
            username,
            password: password.to_string(),
            totp_code: None,
        },
        Some("127.0.0.2"),
        Some("rbac922-agent-current"),
        None,
    )
    .await
    .expect("second session login must succeed");

    let sid_other = AuthService::verify_jwt(&auth_other.access_token)
        .unwrap()
        .sid
        .unwrap();
    let sid_current = AuthService::verify_jwt(&auth_current.access_token)
        .unwrap()
        .sid
        .unwrap();

    // Missing step-up fails with Unauthorized even against a taken email.
    let unauthenticated_probe = profile_service::update_user_profile_with_context(
        &pool,
        user_id,
        Some(&sid_current),
        UserProfileUpdate {
            full_name: None,
            email: Some(taken_email.to_string()),
            phone: None,
            avatar_url: None,
            current_password: None,
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(unauthenticated_probe, Err(ApiError::Unauthorized(_))),
        "email change without step-up must fail before uniqueness check: {unauthenticated_probe:?}"
    );
    assert!(
        AuthService::is_session_active(&pool, user_id, &sid_other)
            .await
            .unwrap()
    );

    // Valid step-up updates email, keeps is_verified=true, revokes sibling sessions,
    // keeps current session active, and records audit event.
    let updated = profile_service::update_user_profile_with_context(
        &pool,
        user_id,
        Some(&sid_current),
        UserProfileUpdate {
            full_name: None,
            email: Some(new_email.to_string()),
            phone: None,
            avatar_url: None,
            current_password: Some(password.to_string()),
            totp_code: None,
        },
    )
    .await
    .expect("staff email change with valid step-up must succeed");

    assert_eq!(updated.email, new_email);
    assert!(updated.is_verified, "is_verified must remain true");
    assert!(
        AuthService::is_session_active(&pool, user_id, &sid_current)
            .await
            .unwrap(),
        "caller's current session must stay active"
    );
    assert!(
        !AuthService::is_session_active(&pool, user_id, &sid_other)
            .await
            .unwrap(),
        "sibling sessions must be revoked on email change"
    );

    let revoked_flag: Option<String> = sqlx::query_scalar(
        "SELECT details->>'other_sessions_revoked' FROM audit_logs \
         WHERE user_id = $1 AND action = 'profile_email_updated' \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert_eq!(revoked_flag.as_deref(), Some("true"));

    cleanup_rbac_fixture(&pool, &[user_id, other_user], &[]).await;
}

#[tokio::test]
async fn postgres_update_password_enforces_totp_when_two_factor_enabled() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    ensure_test_app_config();

    let user_id = 920_098;
    let username = "rbac920_user_pw_stepup".to_string();
    let email = "rbac920-pw-stepup@hotel.local".to_string();
    let old_password = "S3cure!Passw0rd-Old";
    let new_password = "S3cure!Passw0rd-New";

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
    upsert_test_user(&pool, user_id, &username, &email, old_password).await;

    let (secret, _) = AuthService::generate_totp_secret(&username, "Hotel App Test")
        .expect("generating TOTP secret must succeed");
    let hashed_codes: Vec<String> = AuthService::generate_backup_codes()
        .iter()
        .map(|code| AuthService::hash_recovery_code(code))
        .collect();
    sqlx::query(
        "UPDATE users \
         SET two_factor_enabled = true, two_factor_secret = $2, two_factor_recovery_codes = $3 \
         WHERE id = $1",
    )
    .bind(user_id)
    .bind(&secret)
    .bind(&hashed_codes)
    .execute(&pool)
    .await
    .expect("seeding 2FA must succeed");

    let initial_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .expect("fetch initial password hash");

    let missing_totp = profile_service::update_password(
        &pool,
        user_id,
        PasswordUpdateInput {
            current_password: old_password.to_string(),
            new_password: new_password.to_string(),
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(missing_totp, Err(ApiError::Unauthorized(_))),
        "2FA-enabled password change without TOTP must be rejected: {missing_totp:?}"
    );

    let live_code = build_totp(&secret).generate_current().to_string();
    let wrong_code = if live_code == "000000" {
        "111111".to_string()
    } else {
        "000000".to_string()
    };
    let bad_totp = profile_service::update_password(
        &pool,
        user_id,
        PasswordUpdateInput {
            current_password: old_password.to_string(),
            new_password: new_password.to_string(),
            totp_code: Some(wrong_code),
        },
    )
    .await;
    assert!(
        matches!(bad_totp, Err(ApiError::Unauthorized(_))),
        "2FA-enabled password change with wrong TOTP must be rejected: {bad_totp:?}"
    );

    let unchanged_hash: String =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("fetch unchanged password hash");
    assert_eq!(unchanged_hash, initial_hash);

    profile_service::update_password(
        &pool,
        user_id,
        PasswordUpdateInput {
            current_password: old_password.to_string(),
            new_password: new_password.to_string(),
            totp_code: Some(live_code),
        },
    )
    .await
    .expect("valid current_password + live TOTP must update password");

    let updated_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&pool)
        .await
        .expect("fetch updated password hash");
    assert_ne!(updated_hash, initial_hash);

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
}

#[tokio::test]
async fn postgres_regenerate_backup_codes_requires_valid_password_before_consuming_totp() {
    let Some(pool) = setup_pg_pool().await else {
        return;
    };
    ensure_test_app_config();

    let user_id = 920_099;
    let username = "rbac920_user_regen_pw".to_string();
    let email = "rbac920-regen-pw@hotel.local".to_string();
    let password = "S3cure!Passw0rd-Regen";

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
    upsert_test_user(&pool, user_id, &username, &email, password).await;

    let (secret, _) = AuthService::generate_totp_secret(&username, "Hotel App Test")
        .expect("generating TOTP secret must succeed");
    let hashed_codes: Vec<String> = AuthService::generate_backup_codes()
        .iter()
        .map(|code| AuthService::hash_recovery_code(code))
        .collect();
    sqlx::query(
        "UPDATE users \
         SET two_factor_enabled = true, two_factor_secret = $2, two_factor_recovery_codes = $3 \
         WHERE id = $1",
    )
    .bind(user_id)
    .bind(&secret)
    .bind(&hashed_codes)
    .execute(&pool)
    .await
    .expect("seeding 2FA must succeed");

    let live_code = build_totp(&secret).generate_current().to_string();

    let missing_pw = two_factor_service::regenerate_backup_codes(
        &pool,
        user_id,
        RegenerateBackupCodesRequest {
            code: live_code.clone(),
            password: None,
        },
    )
    .await;
    assert!(
        matches!(missing_pw, Err(ApiError::Forbidden(_))),
        "regenerate_backup_codes without password must return Forbidden: {missing_pw:?}"
    );

    let wrong_pw = two_factor_service::regenerate_backup_codes(
        &pool,
        user_id,
        RegenerateBackupCodesRequest {
            code: live_code.clone(),
            password: Some("WrongPassword!999".to_string()),
        },
    )
    .await;
    assert!(
        matches!(wrong_pw, Err(ApiError::Forbidden(_))),
        "regenerate_backup_codes with wrong password must return Forbidden: {wrong_pw:?}"
    );

    let totp_bucket_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM rate_limit_buckets WHERE bucket LIKE $1")
            .bind(format!("totp_used:{user_id}:%"))
            .fetch_one(&pool)
            .await
            .expect("count totp replay buckets");
    assert_eq!(
        totp_bucket_count, 0,
        "password check must reject before burning the TOTP replay bucket"
    );

    let regenerated = two_factor_service::regenerate_backup_codes(
        &pool,
        user_id,
        RegenerateBackupCodesRequest {
            code: live_code,
            password: Some(password.to_string()),
        },
    )
    .await
    .expect("valid password + untouched TOTP must regenerate backup codes");
    assert_eq!(
        regenerated["backup_codes"].as_array().map(Vec::len),
        Some(10)
    );

    cleanup_rbac_fixture(&pool, &[user_id], &[]).await;
}
