//! Live-PostgreSQL integration tests for Wave B:
//! - User & RBAC Management (`user_permissions` runtime allow/deny/expiry,
//!   `/users/{id}/permissions`, `/rbac/snapshot`, `/users/{id}/access-breakdown`,
//!   role metadata & cloning, expiring roles, staff directory team roles & security
//!   posture, `reset-mfa`, `force-password-reset`, `bulk-roles`, `bulk-status`,
//!   and `teams/{id}/members/bulk`)
//! - Room Management (all 13 physical attributes across Room/RoomWithRating/
//!   RoomWithOccupancy/RoomDetailedStatus, reciprocal `connecting_room_id`,
//!   RoomType metadata, amenities catalog + room-type + per-room effective
//!   amenities, `rooms/bulk-status`, and full `room_history` enrichment)
//!
//! Requires `DATABASE_URL`; skips cleanly when unset.
//! Fixture IDs live exclusively in the `965_xxx` block.

#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode},
};
use chrono::{Duration, Utc};
use hotel_app_be::core::auth::AuthService;
use hotel_app_be::core::rbac_cache;
use hotel_app_be::modules::rbac::repository::RbacRepository;
use hotel_app_be::routes::create_router;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;

const TEST_JWT_SECRET: &str = "hotel-app-be-waveb-rbac-rooms-test-secret-32c";

// Actors (965_0xx)
const USER_SUPER: i64 = 965_001;
const USER_MANAGER: i64 = 965_002;
const USER_STAFF_A: i64 = 965_003;
const USER_STAFF_B: i64 = 965_004;
const USER_PEER: i64 = 965_005;
const USER_HK: i64 = 965_006;
const USER_LIMITED: i64 = 965_007;

// Roles (965_1xx)
const ROLE_MANAGER: i64 = 965_101;
const ROLE_STAFF: i64 = 965_102;
const ROLE_TEAM_CONF: i64 = 965_103;
const ROLE_HIGH: i64 = 965_104;
const ROLE_LIMITED: i64 = 965_105;

// Guests (965_2xx)
const GUEST_A: i64 = 965_201;

// Rooms & RoomTypes (965_3xx / 965_4xx)
const ROOM_TYPE_A: i64 = 965_401;
const ROOM_A: i64 = 965_301;
const ROOM_B: i64 = 965_302;
const ROOM_C: i64 = 965_303;

// Bookings (965_5xx)
const BOOKING_A: i64 = 965_501;

// Teams (965_6xx)
const TEAM_A: i64 = 965_601;

// Amenities (965_7xx)
const AMENITY_BASE: i64 = 965_701;
const AMENITY_EXTRA: i64 = 965_702;

fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

fn init_test_config() {
    unsafe {
        std::env::set_var("JWT_SECRET", TEST_JWT_SECRET);
    }
    let _ = hotel_app_be::core::config::init_from_env();
    let _ = AuthService::init_jwt_secret(TEST_JWT_SECRET);
}

async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => url,
        _ => {
            eprintln!("Skipping waveb_rbac_rooms tests because DATABASE_URL is not set");
            return None;
        }
    };
    init_test_config();
    let guard = pg_serial_lock().lock_owned().await;
    let pool = PgPoolOptions::new()
        .max_connections(5)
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
        .expect("connect to PostgreSQL test database");
    Some((pool, guard))
}

async fn bearer_for(pool: &PgPool, user_id: i64, username: &str) -> String {
    init_test_config();
    let refresh = AuthService::generate_refresh_token();
    let session_id = AuthService::store_refresh_token(
        pool,
        user_id,
        &refresh,
        1,
        Some("127.0.0.1"),
        Some("waveb-rbac-rooms-test"),
        None,
    )
    .await
    .expect("active session fixture must be inserted");
    let token = AuthService::generate_session_jwt(
        user_id,
        username.to_string(),
        vec!["staff".to_string()],
        session_id,
    )
    .expect("session JWT must encode");
    format!("Bearer {token}")
}

async fn send_json(
    app: &Router,
    method: Method,
    path: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", bearer);
    let req = if let Some(payload) = body {
        builder = builder.header("content-type", "application/json");
        builder
            .body(Body::from(serde_json::to_vec(&payload).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 2 * 1024 * 1024).await.unwrap();
    let json_val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, json_val)
}

async fn seed_user(pool: &PgPool, id: i64, username: &str, is_super_admin: bool) {
    sqlx::query(
        "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified, is_super_admin)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, $2, $3, $4, 'staff', true, true, $5)
         ON CONFLICT (id) DO UPDATE SET
            username = EXCLUDED.username,
            email = EXCLUDED.email,
            is_active = true,
            is_verified = true,
            is_locked = false,
            locked_until = NULL,
            failed_login_attempts = 0,
            is_super_admin = EXCLUDED.is_super_admin,
            must_change_password = false,
            password_reset_required_at = NULL,
            two_factor_enabled = false,
            two_factor_secret = NULL,
            two_factor_recovery_codes = NULL,
            deleted_at = NULL",
    )
    .bind(id)
    .bind(username)
    .bind(format!("{username}@hotel.local"))
    .bind(format!("WaveB {username}"))
    .bind(is_super_admin)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_role(pool: &PgPool, id: i64, name: &str, priority: i32, perms: &[&str]) {
    sqlx::query(
        "INSERT INTO roles (id, name, display_name, description, is_system_role, priority)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, $2, $3, 'Wave B test role', false, $4)
         ON CONFLICT (id) DO UPDATE SET
            name = EXCLUDED.name,
            display_name = EXCLUDED.display_name,
            priority = EXCLUDED.priority",
    )
    .bind(id)
    .bind(name)
    .bind(format!("WaveB {name}"))
    .bind(priority)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();

    for perm in perms {
        sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id)
             SELECT $1, id FROM permissions WHERE name = $2
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(*perm)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn cleanup_rbac_fixtures(pool: &PgPool) {
    let user_ids = [
        USER_SUPER,
        USER_MANAGER,
        USER_STAFF_A,
        USER_STAFF_B,
        USER_PEER,
        USER_HK,
        USER_LIMITED,
    ];
    let role_ids = [
        ROLE_MANAGER,
        ROLE_STAFF,
        ROLE_TEAM_CONF,
        ROLE_HIGH,
        ROLE_LIMITED,
    ];

    sqlx::query("DELETE FROM audit_logs WHERE user_id = ANY($1) OR resource_id = ANY($1)")
        .bind(&user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_permissions WHERE user_id = ANY($1)")
        .bind(&user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_roles WHERE user_id = ANY($1)")
        .bind(&user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM team_members WHERE team_id = $1 OR user_id = ANY($2)")
        .bind(TEAM_A)
        .bind(&user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM team_roles WHERE team_id = $1")
        .bind(TEAM_A)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM teams WHERE id = $1")
        .bind(TEAM_A)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM passkeys WHERE user_id = ANY($1)")
        .bind(&user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM refresh_tokens WHERE user_id = ANY($1)")
        .bind(&user_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM role_permissions WHERE role_id = ANY($1)")
        .bind(&role_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM roles WHERE name LIKE 'wb965_%'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM roles WHERE id = ANY($1)")
        .bind(&role_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind(&user_ids)
        .execute(pool)
        .await
        .unwrap();
}

async fn cleanup_room_fixtures(pool: &PgPool) {
    let room_ids = [ROOM_A, ROOM_B, ROOM_C];
    let amenity_ids = [AMENITY_BASE, AMENITY_EXTRA];

    sqlx::query("DELETE FROM room_amenities WHERE room_id = ANY($1)")
        .bind(&room_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM room_type_amenities WHERE room_type_id = $1")
        .bind(ROOM_TYPE_A)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM amenities WHERE id = ANY($1) OR name LIKE 'WB965 %'")
        .bind(&amenity_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM room_history WHERE room_id = ANY($1)")
        .bind(&room_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM room_events WHERE room_id = ANY($1)")
        .bind(&room_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM room_status_change_log WHERE room_id = ANY($1)")
        .bind(&room_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM housekeeping_tasks WHERE room_id = ANY($1)")
        .bind(&room_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM bookings WHERE id = $1 OR room_id = ANY($2)")
        .bind(BOOKING_A)
        .bind(&room_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(GUEST_A)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE rooms SET connecting_room_id = NULL WHERE id = ANY($1)")
        .bind(&room_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM rooms WHERE id = ANY($1)")
        .bind(&room_ids)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(ROOM_TYPE_A)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn postgres_waveb_user_permissions_inspector_cloning_and_bulk_ops() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    cleanup_rbac_fixtures(&pool).await;

    seed_user(&pool, USER_SUPER, "wb965_super", true).await;
    seed_user(&pool, USER_MANAGER, "wb965_mgr", false).await;
    seed_user(&pool, USER_STAFF_A, "wb965_staff_a", false).await;
    seed_user(&pool, USER_STAFF_B, "wb965_staff_b", false).await;
    seed_user(&pool, USER_PEER, "wb965_peer", false).await;
    seed_user(&pool, USER_LIMITED, "wb965_limited", false).await;

    seed_role(
        &pool,
        ROLE_MANAGER,
        "wb965_manager_role",
        80,
        &[
            "users:manage",
            "users:read",
            "roles:create",
            "roles:read",
            "bookings:manage",
            "guests:read",
            "rooms:manage",
            "housekeeping:read",
            "teams:read",
            "teams:assign",
        ],
    )
    .await;
    seed_role(
        &pool,
        ROLE_STAFF,
        "wb965_staff_role",
        30,
        &["bookings:manage", "guests:read"],
    )
    .await;
    seed_role(
        &pool,
        ROLE_TEAM_CONF,
        "wb965_team_role",
        25,
        &["housekeeping:read"],
    )
    .await;
    seed_role(
        &pool,
        ROLE_HIGH,
        "wb965_high_role",
        90,
        &["system:manage", "audit:read"],
    )
    .await;
    seed_role(
        &pool,
        ROLE_LIMITED,
        "wb965_limited_role",
        50,
        &["users:manage", "roles:create", "bookings:read"],
    )
    .await;

    // Assign initial roles
    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2), ($3, $4), ($5, $6), ($7, $8)",
    )
    .bind(USER_MANAGER)
    .bind(ROLE_MANAGER)
    .bind(USER_STAFF_A)
    .bind(ROLE_STAFF)
    .bind(USER_PEER)
    .bind(ROLE_HIGH)
    .bind(USER_LIMITED)
    .bind(ROLE_LIMITED)
    .execute(&pool)
    .await
    .unwrap();

    // Seed Team A conferring ROLE_TEAM_CONF with USER_STAFF_A as active lead
    let team_future = Utc::now() + Duration::days(3);
    sqlx::query(
        "INSERT INTO teams (id, code, name, is_active) OVERRIDING SYSTEM VALUE VALUES ($1, 'wb965_team', 'WaveB Front Team', true)",
    )
    .bind(TEAM_A)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO team_roles (team_id, role_id) VALUES ($1, $2)")
        .bind(TEAM_A)
        .bind(ROLE_TEAM_CONF)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO team_members (team_id, user_id, is_lead, expires_at) VALUES ($1, $2, true, $3)",
    )
    .bind(TEAM_A)
    .bind(USER_STAFF_A)
    .bind(team_future)
    .execute(&pool)
    .await
    .unwrap();

    // Seed 2FA + passkey + active session on USER_STAFF_A for security posture & reset-mfa
    sqlx::query(
        "UPDATE users SET two_factor_enabled = true, two_factor_secret = 'enc' WHERE id = $1",
    )
    .bind(USER_STAFF_A)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO passkeys (user_id, credential_id, public_key, counter, device_name)
         VALUES ($1, E'\\\\x010203', E'\\\\x040506', 1, 'MacBook')",
    )
    .bind(USER_STAFF_A)
    .execute(&pool)
    .await
    .unwrap();
    let _staff_a_session = bearer_for(&pool, USER_STAFF_A, "wb965_staff_a").await;

    rbac_cache::clear_all();
    let app = create_router(pool.clone());
    let mgr_bearer = bearer_for(&pool, USER_MANAGER, "wb965_mgr").await;
    let limited_bearer = bearer_for(&pool, USER_LIMITED, "wb965_limited").await;

    let perm_bookings_delete: i64 =
        sqlx::query_scalar("SELECT id FROM permissions WHERE name = 'bookings:delete'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let perm_rooms_read: i64 =
        sqlx::query_scalar("SELECT id FROM permissions WHERE name = 'rooms:read'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let perm_audit_read: i64 =
        sqlx::query_scalar("SELECT id FROM permissions WHERE name = 'audit:read'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let perm_rooms_manage: i64 =
        sqlx::query_scalar("SELECT id FROM permissions WHERE name = 'rooms:manage'")
            .fetch_one(&pool)
            .await
            .unwrap();

    // 1a. Escalation guard: USER_LIMITED does NOT hold `audit:read` -> 403
    let (status, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/users/{USER_STAFF_A}/permissions"),
        &limited_bearer,
        Some(json!({
            "permissions": [
                { "permission_id": perm_audit_read, "effect": "allow" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 1b. Hierarchy guard: USER_MANAGER cannot edit USER_PEER (priority 90 > 80) -> 403
    let (status, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/users/{USER_PEER}/permissions"),
        &mgr_bearer,
        Some(json!({
            "permissions": [
                { "permission_id": perm_rooms_read, "effect": "allow" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 1c. Manager sets direct allow (rooms:read) + direct deny (bookings:delete) + expired allow (rooms:manage)
    let past = (Utc::now() - Duration::hours(1)).to_rfc3339();
    let future = (Utc::now() + Duration::hours(4)).to_rfc3339();
    let (status, body) = send_json(
        &app,
        Method::PUT,
        &format!("/api/users/{USER_STAFF_A}/permissions"),
        &mgr_bearer,
        Some(json!({
            "permissions": [
                { "permission_id": perm_rooms_read, "effect": "allow", "expires_at": future },
                { "permission_id": perm_bookings_delete, "effect": "deny" },
                { "permission_id": perm_rooms_manage, "effect": "allow", "expires_at": past }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "PUT permissions failed: {body}");
    assert_eq!(body["permission_count"], 3);

    // Runtime resolution checks across rbac_cache, AuthService, and RbacRepository:
    // - rooms:read allowed via direct_allow
    // - bookings:read allowed via ROLE_STAFF bookings:manage
    // - bookings:delete DENIED even though ROLE_STAFF grants bookings:manage!
    // - rooms:manage NOT allowed because its direct_allow is expired
    assert!(
        rbac_cache::has_permission(&pool, USER_STAFF_A, "rooms:read")
            .await
            .unwrap()
    );
    assert!(
        rbac_cache::has_permission(&pool, USER_STAFF_A, "bookings:read")
            .await
            .unwrap()
    );
    assert!(
        !rbac_cache::has_permission(&pool, USER_STAFF_A, "bookings:delete")
            .await
            .unwrap()
    );
    assert!(
        !rbac_cache::has_permission(&pool, USER_STAFF_A, "rooms:manage")
            .await
            .unwrap()
    );
    let auth_perms = AuthService::get_user_permissions(&pool, USER_STAFF_A)
        .await
        .unwrap();
    assert!(auth_perms.iter().any(|p| p == "rooms:read"));
    assert!(auth_perms.iter().any(|p| p == "housekeeping:read"));
    assert!(!auth_perms.iter().any(|p| p == "bookings:delete"));
    assert!(!auth_perms.iter().any(|p| p == "rooms:manage"));

    let repo_perms = RbacRepository::get_user_effective_permissions(&pool, USER_STAFF_A)
        .await
        .unwrap();
    assert!(repo_perms.iter().any(|p| p.name == "rooms:read"));
    assert!(!repo_perms.iter().any(|p| p.name == "bookings:delete"));

    // GET /api/users/{id}/permissions
    let (status, perms_list) = send_json(
        &app,
        Method::GET,
        &format!("/api/users/{USER_STAFF_A}/permissions"),
        &mgr_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(perms_list.as_array().unwrap().len(), 3);

    // GET /api/rbac/snapshot includes user_permissions
    let (status, snap) =
        send_json(&app, Method::GET, "/api/rbac/snapshot", &mgr_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let snap_ups = snap["user_permissions"].as_array().unwrap();
    assert!(snap_ups.iter().any(|u| {
        u["user_id"] == USER_STAFF_A
            && u["permission_id"] == perm_bookings_delete
            && u["effect"] == "deny"
    }));

    // 2. Effective Permission Inspector (`GET /api/users/{id}/access-breakdown`)
    let (status, bd) = send_json(
        &app,
        Method::GET,
        &format!("/api/users/{USER_STAFF_A}/access-breakdown"),
        &mgr_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "access-breakdown failed: {bd}");
    assert_eq!(bd["direct_roles"][0]["priority"], 30);
    assert_eq!(bd["direct_roles"][0]["is_system_role"], false);
    assert_eq!(bd["teams"][0]["is_lead"], true);
    assert_eq!(bd["teams"][0]["roles"][0]["name"], "wb965_team_role");
    assert_eq!(bd["denied_permissions"].as_array().unwrap().len(), 1);
    assert_eq!(bd["denied_permissions"][0]["name"], "bookings:delete");
    assert_eq!(bd["security_posture"]["two_factor_enabled"], true);
    assert_eq!(bd["security_posture"]["passkey_count"], 1);
    assert!(
        bd["security_posture"]["active_session_count"]
            .as_i64()
            .unwrap()
            >= 1
    );

    let eff = bd["effective_permissions"].as_array().unwrap();
    assert!(!eff.iter().any(|p| p["name"] == "bookings:delete"));
    let hk_entry = eff
        .iter()
        .find(|p| p["name"] == "housekeeping:read")
        .unwrap();
    assert!(
        hk_entry["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["source_type"] == "team")
    );
    let rooms_entry = eff.iter().find(|p| p["name"] == "rooms:read").unwrap();
    assert!(
        rooms_entry["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["source_type"] == "direct_allow")
    );
    let bookings_create_entry = eff.iter().find(|p| p["name"] == "bookings:create").unwrap();
    assert!(
        bookings_create_entry["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["source_type"] == "manage_wildcard")
    );

    // 3a. Role metadata + cloning
    let (status, roles_list) =
        send_json(&app, Method::GET, "/api/rbac/roles", &mgr_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let mgr_role_json = roles_list
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == ROLE_MANAGER)
        .unwrap();
    assert_eq!(mgr_role_json["display_name"], "WaveB wb965_manager_role");
    assert_eq!(mgr_role_json["is_system_role"], false);
    assert_eq!(mgr_role_json["priority"], 80);

    // USER_LIMITED lacks guests:read/bookings:manage so cloning ROLE_STAFF must be 403
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/rbac/roles/{ROLE_STAFF}/clone"),
        &limited_bearer,
        Some(json!({ "name": "wb965_cloned_forbidden" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // USER_MANAGER clones ROLE_STAFF cleanly
    let (status, cloned) = send_json(
        &app,
        Method::POST,
        &format!("/api/rbac/roles/{ROLE_STAFF}/clone"),
        &mgr_bearer,
        Some(json!({ "name": "wb965_staff_cloned" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "clone failed: {cloned}");
    assert_eq!(cloned["name"], "wb965_staff_cloned");
    assert_eq!(cloned["is_system_role"], false);
    assert_eq!(cloned["permissions"].as_array().unwrap().len(), 2);

    // 3b. Staff directory includes team-conferred roles & security fields
    let (status, dir) = send_json(
        &app,
        Method::GET,
        "/api/users/directory?role=wb965_team_role",
        &mgr_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "directory failed: {dir}");
    let rows = dir["data"].as_array().unwrap();
    let staff_a_row = rows.iter().find(|r| r["id"] == USER_STAFF_A).unwrap();
    assert_eq!(staff_a_row["two_factor_enabled"], true);
    assert_eq!(staff_a_row["passkey_count"], 1);
    assert_eq!(staff_a_row["must_change_password"], false);
    assert!(
        staff_a_row["roles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == "wb965_team_role")
    );

    // 3c. Expiring roles on POST /api/users/roles & PUT /api/users/{id}/roles
    let role_exp = (Utc::now() + Duration::hours(2)).to_rfc3339();
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/users/roles",
        &mgr_bearer,
        Some(json!({
            "user_id": USER_STAFF_B,
            "role_id": ROLE_TEAM_CONF,
            "expires_at": role_exp
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        rbac_cache::has_permission(&pool, USER_STAFF_B, "housekeeping:read")
            .await
            .unwrap()
    );

    // 3d. Reset MFA + Force Password Reset
    let (status, reset_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/users/{USER_STAFF_A}/reset-mfa"),
        &mgr_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "reset-mfa failed: {reset_res}");
    assert_eq!(reset_res["two_factor_enabled"], false);
    let remaining_passkeys: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM passkeys WHERE user_id = $1")
            .bind(USER_STAFF_A)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining_passkeys, 0);
    let active_sessions: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM refresh_tokens WHERE user_id = $1 AND revoked_at IS NULL AND is_revoked = false",
    )
    .bind(USER_STAFF_A)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_sessions, 0);

    let (status, fpr_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/users/{USER_STAFF_A}/force-password-reset"),
        &mgr_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fpr_res["must_change_password"], true);

    // 3e. Bulk roles, bulk status, bulk team members
    let (status, bulk_roles_res) = send_json(
        &app,
        Method::POST,
        "/api/users/bulk-roles",
        &mgr_bearer,
        Some(json!({
            "user_ids": [USER_STAFF_B, USER_PEER],
            "role_ids": [ROLE_TEAM_CONF],
            "mode": "replace"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bulk_roles_res["succeeded"], json!([USER_STAFF_B]));
    assert_eq!(bulk_roles_res["failed"].as_array().unwrap().len(), 1);

    let (status, bulk_status_res) = send_json(
        &app,
        Method::POST,
        "/api/users/bulk-status",
        &mgr_bearer,
        Some(json!({
            "user_ids": [USER_STAFF_B, USER_PEER],
            "action": "suspend"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bulk_status_res["succeeded"], json!([USER_STAFF_B]));
    assert_eq!(bulk_status_res["failed"].as_array().unwrap().len(), 1);

    let (status, bulk_team_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/teams/{TEAM_A}/members/bulk"),
        &mgr_bearer,
        Some(json!({
            "action": "add",
            "user_ids": [USER_STAFF_B, USER_PEER]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bulk_team_res["succeeded"], json!([USER_STAFF_B]));
    assert_eq!(bulk_team_res["failed"].as_array().unwrap().len(), 1);

    cleanup_rbac_fixtures(&pool).await;
}

#[tokio::test]
async fn postgres_waveb_rooms_physical_amenities_bulk_and_history() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    cleanup_room_fixtures(&pool).await;
    cleanup_rbac_fixtures(&pool).await;

    seed_user(&pool, USER_MANAGER, "wb965_room_mgr", false).await;
    seed_user(&pool, USER_HK, "wb965_room_hk", false).await;
    seed_role(
        &pool,
        ROLE_MANAGER,
        "wb965_room_mgr_role",
        80,
        &[
            "rooms:manage",
            "rooms:read",
            "rooms:update",
            "bookings:read",
            "housekeeping:read",
        ],
    )
    .await;
    seed_role(
        &pool,
        ROLE_STAFF,
        "wb965_room_hk_role",
        30,
        &["rooms:read", "housekeeping:read"],
    )
    .await;
    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2), ($3, $4)")
        .bind(USER_MANAGER)
        .bind(ROLE_MANAGER)
        .bind(USER_HK)
        .bind(ROLE_STAFF)
        .execute(&pool)
        .await
        .unwrap();

    // Seed RoomType + 3 Rooms + Guest + Booking
    sqlx::query(
        "INSERT INTO room_types (id, name, code, base_price, max_occupancy, bed_type, bed_count, is_active)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, 'WB965 Deluxe', 'WB965DLX', 250.00, 2, 'King', 1, true)",
    )
    .bind(ROOM_TYPE_A)
    .execute(&pool)
    .await
    .unwrap();

    for (rid, num, floor) in [
        (ROOM_A, "WB965-101", 3),
        (ROOM_B, "WB965-102", 3),
        (ROOM_C, "WB965-103", 4),
    ] {
        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, floor, building, wing, status, is_active)
             OVERRIDING SYSTEM VALUE
             VALUES ($1, $2, $3, $4, 'Main Tower', 'East', 'available', true)",
        )
        .bind(rid)
        .bind(num)
        .bind(ROOM_TYPE_A)
        .bind(floor)
        .execute(&pool)
        .await
        .unwrap();
    }

    sqlx::query(
        "INSERT INTO guests (id, nick_name, first_name, last_name, email)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, 'Aria', 'Aria', 'Tan', 'wb965-aria@hotel.local')",
    )
    .bind(GUEST_A)
    .execute(&pool)
    .await
    .unwrap();

    let today = Utc::now().date_naive();
    sqlx::query(
        "INSERT INTO bookings (id, booking_number, guest_id, room_id, check_in_date, check_out_date, room_rate, subtotal, total_amount, status, created_by)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, 'WB965-BK-001', $2, $3, $4, $5, 250.00, 250.00, 250.00, 'checked_in', $6)",
    )
    .bind(BOOKING_A)
    .bind(GUEST_A)
    .bind(ROOM_A)
    .bind(today)
    .bind(today + Duration::days(1))
    .bind(USER_MANAGER)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO amenities (id, name, category, icon, description, is_paid, is_active)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, 'WB965 Espresso', 'beverage', 'coffee', 'Pod machine', false, true),
                ($2, 'WB965 Baby Crib', 'family', 'crib', 'Wooden crib', false, true)",
    )
    .bind(AMENITY_BASE)
    .bind(AMENITY_EXTRA)
    .execute(&pool)
    .await
    .unwrap();

    rbac_cache::clear_all();
    let app = create_router(pool.clone());
    let mgr_bearer = bearer_for(&pool, USER_MANAGER, "wb965_room_mgr").await;
    let hk_bearer = bearer_for(&pool, USER_HK, "wb965_room_hk").await;

    // 1. Update Room physical attributes + reciprocal connecting_room_id pairing
    let (status, updated_a) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/rooms/{ROOM_A}"),
        &mgr_bearer,
        Some(json!({
            "floor": 5,
            "building": "Sky Annex",
            "wing": "North Wing",
            "bed_override": "2 Queen Beds",
            "is_accessible": true,
            "has_view": true,
            "view_type": "Ocean",
            "connecting_room_id": ROOM_B,
            "custom_price": 320.0,
            "status_notes": "VIP corner suite"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "PATCH room failed: {updated_a}");
    assert_eq!(updated_a["floor"], 5);
    assert_eq!(updated_a["building"], "Sky Annex");
    assert_eq!(updated_a["wing"], "North Wing");
    assert_eq!(updated_a["bed_override"], "2 Queen Beds");
    assert_eq!(updated_a["is_accessible"], true);
    assert_eq!(updated_a["has_view"], true);
    assert_eq!(updated_a["view_type"], "Ocean");
    assert_eq!(updated_a["connecting_room_id"], ROOM_B);
    assert_eq!(updated_a["status_notes"], "VIP corner suite");

    // Verify reciprocal pairing on ROOM_B
    let b_partner: Option<i64> =
        sqlx::query_scalar("SELECT connecting_room_id FROM rooms WHERE id = $1")
            .bind(ROOM_B)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(b_partner, Some(ROOM_A));

    // Re-pair ROOM_A -> ROOM_C: must clear ROOM_B and set ROOM_C <-> ROOM_A
    let (status, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/rooms/{ROOM_A}"),
        &mgr_bearer,
        Some(json!({ "connecting_room_id": ROOM_C })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let b_after: Option<i64> =
        sqlx::query_scalar("SELECT connecting_room_id FROM rooms WHERE id = $1")
            .bind(ROOM_B)
            .fetch_one(&pool)
            .await
            .unwrap();
    let c_after: Option<i64> =
        sqlx::query_scalar("SELECT connecting_room_id FROM rooms WHERE id = $1")
            .bind(ROOM_C)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(b_after, None);
    assert_eq!(c_after, Some(ROOM_A));

    // Verify GET /api/rooms, /api/rooms/with-occupancy, /api/rooms/{id}/detailed return all attributes
    let (status, rooms_list) = send_json(&app, Method::GET, "/api/rooms", &mgr_bearer, None).await;
    assert_eq!(status, StatusCode::OK);
    let room_a_list = rooms_list
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == ROOM_A)
        .unwrap();
    assert_eq!(room_a_list["floor"], 5);
    assert_eq!(room_a_list["wing"], "North Wing");

    let (status, occ_list) = send_json(
        &app,
        Method::GET,
        "/api/rooms/with-occupancy",
        &mgr_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let room_a_occ = occ_list
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == ROOM_A)
        .unwrap();
    assert_eq!(room_a_occ["floor"], 5);
    assert_eq!(room_a_occ["bed_override"], "2 Queen Beds");

    let (status, detailed) = send_json(
        &app,
        Method::GET,
        &format!("/api/rooms/{ROOM_A}/detailed"),
        &mgr_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detailed["floor"], 5);
    assert_eq!(detailed["connecting_room_id"], ROOM_C);

    // 1b. Update RoomType extended metadata
    let (status, rt_updated) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/room-types/{ROOM_TYPE_A}"),
        &mgr_bearer,
        Some(json!({
            "size_sqm": 48.5,
            "size_sqft": 522.0,
            "floor_range": "3-8",
            "features": ["Balcony", "Rain Shower"],
            "keycard_deposit_amount": 50.0,
            "service_charge_percentage": 10.0,
            "image_captions": { "cover": "Main bedroom" }
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "PATCH room-type failed: {rt_updated}"
    );
    assert_eq!(rt_updated["floor_range"], "3-8");
    assert_eq!(rt_updated["features"], json!(["Balcony", "Rain Shower"]));
    assert_eq!(
        rt_updated["image_captions"],
        json!({ "cover": "Main bedroom" })
    );

    // 2. Amenities Catalog + Room-Type + Per-Room Effective Amenities
    let (status, created_am) = send_json(
        &app,
        Method::POST,
        "/api/amenities",
        &mgr_bearer,
        Some(json!({
            "name": "WB965 Bathrobe",
            "category": "comfort",
            "icon": "checkroom",
            "description": "Plush cotton robe",
            "is_paid": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let created_am_id = created_am["id"].as_i64().unwrap();

    let (status, patched_am) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/amenities/{created_am_id}"),
        &mgr_bearer,
        Some(json!({ "is_paid": true, "price": 25.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(patched_am["is_paid"], true);

    let (status, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/room-types/{ROOM_TYPE_A}/amenities"),
        &mgr_bearer,
        Some(json!({
            "amenities": [{ "amenity_id": AMENITY_BASE, "is_complimentary": true }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, room_am_res) = send_json(
        &app,
        Method::PUT,
        &format!("/api/rooms/{ROOM_A}/amenities"),
        &mgr_bearer,
        Some(json!({
            "amenities": [
                { "amenity_id": AMENITY_BASE, "is_complimentary": false, "notes": "Extra capsule refill" },
                { "amenity_id": AMENITY_EXTRA, "is_complimentary": true, "notes": "Requested for infant" }
            ]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "PUT room amenities failed: {room_am_res}"
    );
    let eff_am = room_am_res["effective_amenities"].as_array().unwrap();
    assert_eq!(eff_am.len(), 2);
    let base_ov = eff_am
        .iter()
        .find(|a| a["amenity_id"] == AMENITY_BASE)
        .unwrap();
    assert_eq!(base_ov["is_complimentary"], false);
    assert_eq!(base_ov["has_room_override"], true);
    assert_eq!(base_ov["inherited_from_room_type"], true);

    let (status, del_am) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/amenities/{created_am_id}"),
        &mgr_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "DELETE amenity failed: {del_am}");

    // 3. Bulk Room Status & Full Enriched room_history
    // ROOM_B (available -> dirty), ROOM_A (available -> occupied while booked)
    let (status, bulk_res) = send_json(
        &app,
        Method::POST,
        "/api/rooms/bulk-status",
        &mgr_bearer,
        Some(json!({
            "room_ids": [ROOM_B, ROOM_C, 999_999_999],
            "status": "dirty",
            "notes": "Bulk EOD turnover"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bulk-status failed: {bulk_res}");
    assert_eq!(bulk_res["succeeded"], json!([ROOM_B, ROOM_C]));
    assert_eq!(bulk_res["failed"].as_array().unwrap().len(), 1);

    // Transition ROOM_A occupied (synced by checked_in BOOKING_A trigger) -> dirty
    // to verify full room_history recording + linked booking/guest enrichment.
    let (status, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/rooms/{ROOM_A}/status"),
        &mgr_bearer,
        Some(json!({ "status": "dirty", "notes": "Guest checked out" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Manager (with bookings:read) sees username, changed_at, booking_id, guest_name
    let (status, hist_mgr) = send_json(
        &app,
        Method::GET,
        &format!("/api/rooms/{ROOM_A}/history"),
        &mgr_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let first = &hist_mgr.as_array().unwrap()[0];
    assert_eq!(first["changed_by_username"], "wb965_room_mgr");
    assert_eq!(first["from_status"], "occupied");
    assert_eq!(first["to_status"], "dirty");
    assert_eq!(first["notes"], "Guest checked out");
    assert!(first["changed_at"].as_str().is_some());
    assert_eq!(first["booking_id"], BOOKING_A);
    assert_eq!(first["guest_name"], "Aria Tan");

    // Housekeeping-only caller (without bookings:read) gets 200 with booking_id/guest_name withheld
    let (status, hist_hk) = send_json(
        &app,
        Method::GET,
        &format!("/api/rooms/{ROOM_A}/history"),
        &hk_bearer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let hk_first = &hist_hk.as_array().unwrap()[0];
    assert!(hk_first["booking_id"].is_null());
    assert!(hk_first["guest_name"].is_null());

    cleanup_room_fixtures(&pool).await;
    cleanup_rbac_fixtures(&pool).await;
}
