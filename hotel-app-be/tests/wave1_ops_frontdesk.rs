//! Live-PostgreSQL integration tests for Wave 1 Front-Desk Operations:
//! - Shift Handover Logbook & Cashier Shift Close (`modules/shifts/`)
//! - Analytics `shift_report` `shift` / `drawer` filtering (`modules/analytics/`)
//! - Lost & Found Management (`modules/lost_and_found/`)
//! - Concierge Staff & Guest Portal Requests / Wake-Up Calls (`modules/concierge/`)
//! - Revenue OTB Forecast & Pace (`modules/revenue/`)
//!
//! Requires `DATABASE_URL`; skips cleanly when unset.
//! Fixture IDs live exclusively in the `973_xxx` block.

#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode},
};
use chrono::{Duration, NaiveDate, Utc};
use hotel_app_be::core::auth::AuthService;
use hotel_app_be::core::db::hotel_today;
use hotel_app_be::core::rbac_cache;
use hotel_app_be::models::ReportQuery;
use hotel_app_be::modules::analytics::repository as analytics_repo;
use hotel_app_be::routes::create_router;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::str::FromStr;
use tower::ServiceExt;

const TEST_JWT_SECRET: &str = "hotel-app-be-wave1-ops-frontdesk-secret-32c";

// Actors (973_0xx)
const USER_READER: i64 = 973_001; // bookings:read, payments:read, revenue:read
const USER_DESK: i64 = 973_002; // bookings:read/update, payments:read/create
const USER_MANAGER: i64 = 973_003; // bookings:manage, payments:manage, revenue:read
const USER_HK_READ: i64 = 973_004; // housekeeping:read
const USER_HK_WRITE: i64 = 973_005; // housekeeping:read, housekeeping:update
const USER_NONE: i64 = 973_006; // no permissions

// Guests (973_2xx)
const GUEST_A: i64 = 973_201;
const GUEST_B: i64 = 973_202;

// Room types / Rooms (973_3xx / 973_4xx)
const ROOM_TYPE_A: i64 = 973_401;
const ROOM_A: i64 = 973_301;
const ROOM_B: i64 = 973_302;

// Bookings (973_5xx)
const BOOKING_A: i64 = 973_501;
const BOOKING_B: i64 = 973_502;
const BOOKING_FUTURE: i64 = 973_503;

// Channel (973_6xx)
const CHANNEL_OTA: i64 = 973_601;

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => url,
        _ => {
            eprintln!("Skipping wave1_ops_frontdesk tests because DATABASE_URL is not set");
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

fn init_test_config() {
    unsafe {
        std::env::set_var("JWT_SECRET", TEST_JWT_SECRET);
    }
    let _ = hotel_app_be::core::config::init_from_env();
    let _ = AuthService::init_jwt_secret(TEST_JWT_SECRET);
}

async fn staff_bearer(pool: &PgPool, user_id: i64) -> String {
    init_test_config();
    let refresh = AuthService::generate_refresh_token();
    let session_id = AuthService::store_refresh_token(
        pool,
        user_id,
        &refresh,
        1,
        Some("127.0.0.1"),
        Some("wave1-ops-frontdesk-test"),
        None,
    )
    .await
    .expect("active session fixture must be inserted");
    let token = AuthService::generate_session_jwt(
        user_id,
        format!("ops973_user_{user_id}"),
        vec!["staff".to_string()],
        session_id,
    )
    .expect("session JWT must encode");
    format!("Bearer {token}")
}

fn hash_token(token: &str) -> String {
    let mut h = Sha256::new();
    h.update(token.as_bytes());
    hex::encode(h.finalize())
}

async fn seed_staff_actor(pool: &PgPool, user_id: i64, perms: &[&str]) {
    sqlx::query(
        "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, $2, $3, $4, 'staff', true, true)
         ON CONFLICT (id) DO UPDATE SET username = EXCLUDED.username, is_active = true",
    )
    .bind(user_id)
    .bind(format!("ops973_user_{user_id}"))
    .bind(format!("ops973-user-{user_id}@hotel.local"))
    .bind(format!("Ops973 Actor {user_id}"))
    .execute(pool)
    .await
    .unwrap();

    let role_name = format!("ops973_role_{user_id}");
    sqlx::query(
        "INSERT INTO roles (name, display_name, description, is_system_role, priority)
         VALUES ($1, $1, 'wave1 ops test role', false, 50)
         ON CONFLICT (name) DO NOTHING",
    )
    .bind(&role_name)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "DELETE FROM role_permissions WHERE role_id = (SELECT id FROM roles WHERE name = $1)",
    )
    .bind(&role_name)
    .execute(pool)
    .await
    .unwrap();

    for perm in perms {
        sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id)
             SELECT r.id, p.id FROM roles r, permissions p
             WHERE r.name = $1 AND p.name = $2
             ON CONFLICT DO NOTHING",
        )
        .bind(&role_name)
        .bind(*perm)
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id)
         SELECT $1, id FROM roles WHERE name = $2
         ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(&role_name)
    .execute(pool)
    .await
    .unwrap();

    rbac_cache::clear_all();
}

async fn seed_guest_session(pool: &PgPool, guest_id: i64, raw_token: &str) {
    let token_hash = hash_token(raw_token);
    sqlx::query(
        "INSERT INTO guest_portal_sessions (guest_id, token_hash, expires_at)
         VALUES ($1, $2, CURRENT_TIMESTAMP + INTERVAL '1 day')",
    )
    .bind(guest_id)
    .bind(token_hash)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_core_fixtures(pool: &PgPool, today: NaiveDate) {
    cleanup(pool).await;

    seed_staff_actor(
        pool,
        USER_READER,
        &["bookings:read", "payments:read", "revenue:read"],
    )
    .await;
    seed_staff_actor(
        pool,
        USER_DESK,
        &[
            "bookings:read",
            "bookings:update",
            "payments:read",
            "payments:create",
        ],
    )
    .await;
    seed_staff_actor(
        pool,
        USER_MANAGER,
        &["bookings:manage", "payments:manage", "revenue:read"],
    )
    .await;
    seed_staff_actor(pool, USER_HK_READ, &["housekeeping:read"]).await;
    seed_staff_actor(
        pool,
        USER_HK_WRITE,
        &["housekeeping:read", "housekeeping:update"],
    )
    .await;
    seed_staff_actor(pool, USER_NONE, &[]).await;

    for (gid, name) in [(GUEST_A, "Ops973 Guest A"), (GUEST_B, "Ops973 Guest B")] {
        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name, email, tourism_type)
             OVERRIDING SYSTEM VALUE
             VALUES ($1, $2, 'Ops', 'Guest', $3, 'local')",
        )
        .bind(gid)
        .bind(name)
        .bind(format!("ops973-guest-{gid}@hotel.local"))
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query(
        "INSERT INTO room_types (id, code, name, base_price, max_occupancy, keycard_deposit_amount, service_charge_percentage)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, 'OPS973', 'Ops973 Deluxe', 200.00, 2, 0, 0)",
    )
    .bind(ROOM_TYPE_A)
    .execute(pool)
    .await
    .unwrap();

    for (rid, num) in [(ROOM_A, "973A"), (ROOM_B, "973B")] {
        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status, is_active)
             OVERRIDING SYSTEM VALUE
             VALUES ($1, $2, $3, 'available', true)",
        )
        .bind(rid)
        .bind(num)
        .bind(ROOM_TYPE_A)
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query(
        "INSERT INTO booking_channels (id, code, name, channel_type, is_active)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, 'OPS973_OTA', 'Ops973 OTA', 'ota', true)",
    )
    .bind(CHANNEL_OTA)
    .execute(pool)
    .await
    .unwrap();

    // Checked-in booking for Guest A (today -> today + 2)
    sqlx::query(
        "INSERT INTO bookings (
            id, booking_number, guest_id, guest_name, guest_email, room_id,
            check_in_date, check_out_date, adults, children,
            room_rate, subtotal, total_amount, status, payment_status,
            tourism_tax_amount, extra_bed_charge
         ) OVERRIDING SYSTEM VALUE VALUES (
            $1, 'BK-OPS973-A', $2, 'Ops973 Guest A', 'ops973-guest-a@hotel.local', $3,
            $4, $5, 1, 0,
            200.00, 400.00, 400.00, 'checked_in', 'paid', 0, 0
         )",
    )
    .bind(BOOKING_A)
    .bind(GUEST_A)
    .bind(ROOM_A)
    .bind(today)
    .bind(today + Duration::days(2))
    .execute(pool)
    .await
    .unwrap();

    // Confirmed booking for Guest B
    sqlx::query(
        "INSERT INTO bookings (
            id, booking_number, guest_id, guest_name, guest_email, room_id,
            check_in_date, check_out_date, adults, children,
            room_rate, subtotal, total_amount, status, payment_status,
            tourism_tax_amount, extra_bed_charge
         ) OVERRIDING SYSTEM VALUE VALUES (
            $1, 'BK-OPS973-B', $2, 'Ops973 Guest B', 'ops973-guest-b@hotel.local', $3,
            $4, $5, 1, 0,
            200.00, 400.00, 400.00, 'confirmed', 'unpaid', 0, 0
         )",
    )
    .bind(BOOKING_B)
    .bind(GUEST_B)
    .bind(ROOM_B)
    .bind(today)
    .bind(today + Duration::days(2))
    .execute(pool)
    .await
    .unwrap();

    // Future OTA booking (today + 3 -> today + 6, 3 nights, subtotal 600 => 200/night)
    sqlx::query(
        "INSERT INTO bookings (
            id, booking_number, guest_id, guest_name, guest_email, room_id,
            check_in_date, check_out_date, adults, children,
            room_rate, subtotal, total_amount, status, payment_status,
            booking_channel_id, tourism_tax_amount, extra_bed_charge
         ) OVERRIDING SYSTEM VALUE VALUES (
            $1, 'BK-OPS973-FUT', $2, 'Ops973 Guest A', 'ops973-guest-a@hotel.local', $3,
            $4, $5, 1, 0,
            200.00, 600.00, 600.00, 'confirmed', 'unpaid',
            $6, 0, 0
         )",
    )
    .bind(BOOKING_FUTURE)
    .bind(GUEST_A)
    .bind(ROOM_A)
    .bind(today + Duration::days(3))
    .bind(today + Duration::days(6))
    .bind(CHANNEL_OTA)
    .execute(pool)
    .await
    .unwrap();
}

async fn cleanup(pool: &PgPool) {
    sqlx::query("DELETE FROM staff_notifications WHERE subject LIKE 'gsr:%'")
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM guest_service_requests WHERE booking_id IN ($1, $2, $3)")
        .bind(BOOKING_A)
        .bind(BOOKING_B)
        .bind(BOOKING_FUTURE)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM wakeup_calls WHERE booking_id IN ($1, $2, $3)")
        .bind(BOOKING_A)
        .bind(BOOKING_B)
        .bind(BOOKING_FUTURE)
        .execute(pool)
        .await
        .ok();
    sqlx::query(
        "DELETE FROM lost_and_found_items
         WHERE room_id IN ($1, $2) OR booking_id IN ($3, $4, $5) OR title LIKE 'Ops973%'",
    )
    .bind(ROOM_A)
    .bind(ROOM_B)
    .bind(BOOKING_A)
    .bind(BOOKING_B)
    .bind(BOOKING_FUTURE)
    .execute(pool)
    .await
    .ok();
    sqlx::query(
        "DELETE FROM shift_handovers
         WHERE created_by BETWEEN 973001 AND 973010 OR title LIKE 'Ops973%'",
    )
    .execute(pool)
    .await
    .ok();
    sqlx::query(
        "DELETE FROM cashier_shifts
         WHERE cashier_user_id BETWEEN 973001 AND 973010 OR drawer_code LIKE 'OPS973_%'",
    )
    .execute(pool)
    .await
    .ok();
    sqlx::query("DELETE FROM room_blocks WHERE room_id IN ($1, $2)")
        .bind(ROOM_A)
        .bind(ROOM_B)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM payments WHERE booking_id IN ($1, $2, $3)")
        .bind(BOOKING_A)
        .bind(BOOKING_B)
        .bind(BOOKING_FUTURE)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM guest_portal_sessions WHERE guest_id IN ($1, $2)")
        .bind(GUEST_A)
        .bind(GUEST_B)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM booking_history WHERE booking_id IN ($1, $2, $3)")
        .bind(BOOKING_A)
        .bind(BOOKING_B)
        .bind(BOOKING_FUTURE)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM bookings WHERE id IN ($1, $2, $3)")
        .bind(BOOKING_A)
        .bind(BOOKING_B)
        .bind(BOOKING_FUTURE)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM booking_channels WHERE id = $1")
        .bind(CHANNEL_OTA)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM room_status_change_log WHERE room_id IN ($1, $2)")
        .bind(ROOM_A)
        .bind(ROOM_B)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM room_history WHERE room_id IN ($1, $2)")
        .bind(ROOM_A)
        .bind(ROOM_B)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM rooms WHERE id IN ($1, $2)")
        .bind(ROOM_A)
        .bind(ROOM_B)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM room_types WHERE id = $1 OR code = 'OPS973'")
        .bind(ROOM_TYPE_A)
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM guests WHERE id IN ($1, $2)")
        .bind(GUEST_A)
        .bind(GUEST_B)
        .execute(pool)
        .await
        .ok();
    sqlx::query(
        "DELETE FROM audit_logs WHERE user_id BETWEEN 973001 AND 973010
         OR resource_type IN ('shift_handover', 'cashier_shift', 'lost_and_found_item', 'guest_service_request', 'wakeup_call')",
    )
    .execute(pool)
    .await
    .ok();
    sqlx::query("DELETE FROM user_sessions WHERE user_id BETWEEN 973001 AND 973010")
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM refresh_tokens WHERE user_id BETWEEN 973001 AND 973010")
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM user_roles WHERE user_id BETWEEN 973001 AND 973010")
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM roles WHERE name LIKE 'ops973_role_%'")
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM users WHERE id BETWEEN 973001 AND 973010")
        .execute(pool)
        .await
        .ok();
}

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    auth: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(auth_val) = auth {
        builder = builder.header("authorization", auth_val);
    }
    let req = if let Some(json_body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(json_body.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let val = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    (status, val)
}

#[tokio::test]
async fn shift_handovers_cashier_close_and_analytics_filter() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    let today = hotel_today(&pool).await.unwrap();
    seed_core_fixtures(&pool, today).await;
    let app = create_router(pool.clone());

    let reader_auth = staff_bearer(&pool, USER_READER).await;
    let desk_auth = staff_bearer(&pool, USER_DESK).await;
    let mgr_auth = staff_bearer(&pool, USER_MANAGER).await;
    let none_auth = staff_bearer(&pool, USER_NONE).await;

    // 1. Handovers RBAC & CRUD
    let (st, _) = send(&app, Method::GET, "/api/shifts/handovers", None, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _) = send(
        &app,
        Method::GET,
        "/api/shifts/handovers",
        Some(&none_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = send(
        &app,
        Method::POST,
        "/api/shifts/handovers",
        Some(&reader_auth),
        Some(json!({
            "shift_name": "morning",
            "title": "Ops973 Denied",
            "body": "Reader cannot write"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, created) = send(
        &app,
        Method::POST,
        "/api/shifts/handovers",
        Some(&desk_auth),
        Some(json!({
            "shift_date": today.to_string(),
            "shift_name": "morning",
            "category": "vip",
            "priority": "high",
            "title": "Ops973 VIP Arrival",
            "body": "Prepare fruit basket <script>alert(1)</script>",
            "room_id": ROOM_A,
            "booking_id": BOOKING_A,
            "is_pinned": true
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "create handover: {created}");
    let handover_id = created["id"].as_i64().unwrap();
    assert_eq!(created["status"], "open");
    assert!(!created["body"].as_str().unwrap().contains("<script>"));
    assert_eq!(created["room_number"], "973A");
    assert_eq!(created["booking_number"], "BK-OPS973-A");

    let (st, list) = send(
        &app,
        Method::GET,
        &format!(
            "/api/shifts/handovers?shift_date={today}&shift_name=morning&category=vip&pinned_only=true&status=open"
        ),
        Some(&reader_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == handover_id)
    );

    let (st, patched) = send(
        &app,
        Method::PATCH,
        &format!("/api/shifts/handovers/{handover_id}"),
        Some(&desk_auth),
        Some(json!({ "priority": "urgent", "is_pinned": false })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(patched["priority"], "urgent");
    assert_eq!(patched["is_pinned"], false);

    let (st, acked) = send(
        &app,
        Method::POST,
        &format!("/api/shifts/handovers/{handover_id}/acknowledge"),
        Some(&desk_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(acked["status"], "acknowledged");
    assert_eq!(acked["acknowledged_by"], USER_DESK);

    let (st, resolved) = send(
        &app,
        Method::POST,
        &format!("/api/shifts/handovers/{handover_id}/resolve"),
        Some(&desk_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(resolved["status"], "resolved");

    // Re-acknowledging resolved handover -> 409
    let (st, _) = send(
        &app,
        Method::POST,
        &format!("/api/shifts/handovers/{handover_id}/acknowledge"),
        Some(&desk_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Desk cannot delete; Manager (`bookings:manage`) can delete
    let (st, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/shifts/handovers/{handover_id}"),
        Some(&desk_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/shifts/handovers/{handover_id}"),
        Some(&mgr_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // 2. Cashier Shift Open -> Close -> Verify + Analytics Shift Filter
    let (st, shift1) = send(
        &app,
        Method::POST,
        "/api/shifts/cashier/open",
        Some(&desk_auth),
        Some(json!({
            "shift_date": today.to_string(),
            "shift_name": "morning",
            "drawer_code": "OPS973_DRAWER_1",
            "opening_float": "200.00"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "open cashier shift: {shift1}");
    let shift1_id = shift1["id"].as_i64().unwrap();
    assert_eq!(shift1["status"], "open");

    // Duplicate open on same drawer -> 409 Conflict
    let (st, _) = send(
        &app,
        Method::POST,
        "/api/shifts/cashier/open",
        Some(&desk_auth),
        Some(json!({
            "shift_date": today.to_string(),
            "shift_name": "morning",
            "drawer_code": "ops973_drawer_1",
            "opening_float": "100.00"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Current shift lookup
    let (st, current) = send(
        &app,
        Method::GET,
        "/api/shifts/cashier/current?drawer_code=OPS973_DRAWER_1",
        Some(&reader_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(current["shift"]["id"], shift1_id);

    // Insert completed + void + refund payments inside shift 1 window
    sqlx::query(
        "INSERT INTO payments (booking_id, amount, payment_method, payment_type, status, created_at)
         VALUES
           ($1, 150.00, 'cash', 'booking', 'completed', CURRENT_TIMESTAMP + INTERVAL '1 second'),
           ($1, 300.00, 'card', 'booking', 'completed', CURRENT_TIMESTAMP + INTERVAL '1 second'),
           ($1, 120.00, 'bank_transfer', 'booking', 'completed', CURRENT_TIMESTAMP + INTERVAL '1 second'),
           ($1,  50.00, 'paypal', 'booking', 'completed', CURRENT_TIMESTAMP + INTERVAL '1 second'),
           ($1, 999.00, 'cash', 'booking', 'void', CURRENT_TIMESTAMP + INTERVAL '1 second'),
           ($1,  40.00, 'cash', 'refund', 'completed', CURRENT_TIMESTAMP + INTERVAL '1 second')",
    )
    .bind(BOOKING_A)
    .execute(&pool)
    .await
    .unwrap();

    // Wait briefly or bump opened_at slightly earlier so `created_at >= opened_at` & `<= CURRENT_TIMESTAMP`
    sqlx::query("UPDATE payments SET created_at = CURRENT_TIMESTAMP WHERE booking_id = $1")
        .bind(BOOKING_A)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE cashier_shifts SET opened_at = CURRENT_TIMESTAMP - INTERVAL '5 minutes' WHERE id = $1",
    )
    .bind(shift1_id)
    .execute(&pool)
    .await
    .unwrap();

    // Verifying an open shift fails -> 409
    let (st, _) = send(
        &app,
        Method::POST,
        &format!("/api/shifts/cashier/{shift1_id}/verify"),
        Some(&mgr_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Close shift 1 with counted_cash = 345.00 => variance = 345 - (200 + 150) = -5.00
    let (st, closed) = send(
        &app,
        Method::POST,
        &format!("/api/shifts/cashier/{shift1_id}/close"),
        Some(&desk_auth),
        Some(json!({
            "counted_cash": "345.00",
            "closing_notes": "Short 5.00 <script>x</script>"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "close shift: {closed}");
    assert_eq!(closed["status"], "closed");
    assert_eq!(d(closed["expected_cash"].as_str().unwrap()), d("150.00"));
    assert_eq!(d(closed["expected_card"].as_str().unwrap()), d("300.00"));
    assert_eq!(
        d(closed["expected_bank_transfer"].as_str().unwrap()),
        d("120.00")
    );
    assert_eq!(d(closed["expected_other"].as_str().unwrap()), d("50.00"));
    assert_eq!(d(closed["counted_cash"].as_str().unwrap()), d("345.00"));
    assert_eq!(d(closed["cash_variance"].as_str().unwrap()), d("-5.00"));
    assert!(
        !closed["closing_notes"]
            .as_str()
            .unwrap()
            .contains("<script>")
    );

    // Desk cannot verify; Manager (`payments:manage`) verifies
    let (st, _) = send(
        &app,
        Method::POST,
        &format!("/api/shifts/cashier/{shift1_id}/verify"),
        Some(&desk_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, verified) = send(
        &app,
        Method::POST,
        &format!("/api/shifts/cashier/{shift1_id}/verify"),
        Some(&mgr_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(verified["status"], "verified");
    assert_eq!(verified["verified_by"], USER_MANAGER);

    // Verify analytics shift_report filters by shift + drawer window
    let matching_report = analytics_repo::generate_report(
        &pool,
        ReportQuery {
            report_type: "shift_report".to_string(),
            start_date: today.to_string(),
            end_date: today.to_string(),
            shift: Some("morning".to_string()),
            drawer: Some("OPS973_DRAWER_1".to_string()),
            company_name: None,
            booking_channel_id: None,
            booking_channel: None,
            platform_name: None,
            booking_status: None,
            posted_status: None,
            room_type: None,
        },
    )
    .await
    .unwrap();
    let total_collections = Decimal::from_str(
        &matching_report["summary"]["total_collections"]
            .to_string()
            .trim_matches('"'),
    )
    .unwrap();
    assert_eq!(total_collections, d("620.00"));

    let other_drawer_report = analytics_repo::generate_report(
        &pool,
        ReportQuery {
            report_type: "shift_report".to_string(),
            start_date: today.to_string(),
            end_date: today.to_string(),
            shift: Some("morning".to_string()),
            drawer: Some("OPS973_DRAWER_NONEXISTENT".to_string()),
            company_name: None,
            booking_channel_id: None,
            booking_channel: None,
            platform_name: None,
            booking_status: None,
            posted_status: None,
            room_type: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        other_drawer_report["collections"].as_array().unwrap().len(),
        0
    );
    assert_eq!(other_drawer_report["payments"].as_array().unwrap().len(), 0);

    // Check audit logs were recorded for shift lifecycle
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM audit_logs WHERE resource_type IN ('shift_handover', 'cashier_shift') AND user_id = $1",
    )
    .bind(USER_DESK)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(audit_count >= 5);

    cleanup(&pool).await;
}

#[tokio::test]
async fn lost_and_found_lifecycle_and_rbac() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    let today = hotel_today(&pool).await.unwrap();
    seed_core_fixtures(&pool, today).await;
    let app = create_router(pool.clone());

    let hk_read = staff_bearer(&pool, USER_HK_READ).await;
    let hk_write = staff_bearer(&pool, USER_HK_WRITE).await;
    let mgr_auth = staff_bearer(&pool, USER_MANAGER).await;
    let none_auth = staff_bearer(&pool, USER_NONE).await;

    let (st, _) = send(
        &app,
        Method::GET,
        "/api/lost-and-found",
        Some(&none_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = send(
        &app,
        Method::POST,
        "/api/lost-and-found",
        Some(&hk_read),
        Some(json!({
            "title": "Ops973 Wallet",
            "category": "valuables",
            "found_location": "Lobby"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Reject javascript: photo_url
    let (st, _) = send(
        &app,
        Method::POST,
        "/api/lost-and-found",
        Some(&hk_write),
        Some(json!({
            "title": "Ops973 Bad Photo",
            "category": "electronics",
            "found_location": "Room 973A",
            "photo_url": "javascript:alert(1)"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Create two items and verify unique LF-YYYYMMDD-XXXX codes
    let (st, item1) = send(
        &app,
        Method::POST,
        "/api/lost-and-found",
        Some(&hk_write),
        Some(json!({
            "title": "Ops973 Passport <script>x</script>",
            "category": "documents",
            "found_location": "Room 973A",
            "room_id": ROOM_A,
            "booking_id": BOOKING_A,
            "guest_id": GUEST_A,
            "found_date": today.to_string(),
            "storage_location": "Safe A1",
            "notes": "Found under pillow"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "create lost item 1: {item1}");
    let id1 = item1["id"].as_i64().unwrap();
    let code1 = item1["item_code"].as_str().unwrap();
    let expected_prefix = format!("LF-{}-", today.format("%Y%m%d"));
    assert!(code1.starts_with(&expected_prefix), "code1={code1}");
    assert_eq!(item1["status"], "matched");
    assert!(!item1["title"].as_str().unwrap().contains("<script>"));

    let (st, item2) = send(
        &app,
        Method::POST,
        "/api/lost-and-found",
        Some(&hk_write),
        Some(json!({
            "title": "Ops973 Umbrella",
            "category": "accessories",
            "found_location": "Reception",
            "found_date": (today - Duration::days(35)).to_string()
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let id2 = item2["id"].as_i64().unwrap();
    assert_ne!(item2["item_code"], item1["item_code"]);
    assert_eq!(item2["status"], "stored");

    // Summary & Get & List
    let (st, summary) = send(
        &app,
        Method::GET,
        "/api/lost-and-found/summary",
        Some(&hk_read),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(summary["matched"].as_i64().unwrap() >= 1);
    assert!(summary["stored"].as_i64().unwrap() >= 1);
    assert!(summary["older_than_30_days"].as_i64().unwrap() >= 1);

    let (st, fetched) = send(
        &app,
        Method::GET,
        &format!("/api/lost-and-found/{id1}"),
        Some(&hk_read),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(fetched["item_code"], code1);

    // Patch
    let (st, patched) = send(
        &app,
        Method::PATCH,
        &format!("/api/lost-and-found/{id1}"),
        Some(&hk_write),
        Some(json!({ "storage_location": "Safe B2" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(patched["storage_location"], "Safe B2");

    // Claim item 1 -> 409 on ship after claim
    let (st, claimed) = send(
        &app,
        Method::POST,
        &format!("/api/lost-and-found/{id1}/claim"),
        Some(&hk_write),
        Some(json!({
            "claimed_by_name": "Ops973 Guest A",
            "claimed_id_number": "A1234567"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(claimed["status"], "claimed");

    let (st, _) = send(
        &app,
        Method::POST,
        &format!("/api/lost-and-found/{id1}/ship"),
        Some(&hk_write),
        Some(json!({ "shipping_tracking": "TRACK-123" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Ship item 2? Actually let's test ship on item 2, and create item 3 to dispose + delete
    let (st, shipped) = send(
        &app,
        Method::POST,
        &format!("/api/lost-and-found/{id2}/ship"),
        Some(&hk_write),
        Some(json!({
            "shipping_tracking": "DHL-973-001",
            "claimed_by_name": "Ops973 Guest B"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(shipped["status"], "shipped");
    assert_eq!(shipped["shipping_tracking"], "DHL-973-001");

    let (st, item3) = send(
        &app,
        Method::POST,
        "/api/lost-and-found",
        Some(&hk_write),
        Some(json!({
            "title": "Ops973 Charger",
            "category": "electronics",
            "found_location": "Gym"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let id3 = item3["id"].as_i64().unwrap();

    // Housekeeping update cannot dispose/delete -> 403; bookings:manage can
    let (st, _) = send(
        &app,
        Method::POST,
        &format!("/api/lost-and-found/{id3}/dispose"),
        Some(&hk_write),
        Some(json!({ "disposal_notes": "Unclaimed" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, disposed) = send(
        &app,
        Method::POST,
        &format!("/api/lost-and-found/{id3}/dispose"),
        Some(&mgr_auth),
        Some(json!({ "disposal_notes": "Donated to charity" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(disposed["status"], "disposed");

    let (st, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/lost-and-found/{id3}"),
        Some(&hk_write),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/lost-and-found/{id3}"),
        Some(&mgr_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = send(
        &app,
        Method::GET,
        &format!("/api/lost-and-found/{id3}"),
        Some(&hk_read),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    cleanup(&pool).await;
}

#[tokio::test]
async fn concierge_staff_and_guest_portal_flows() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    let today = hotel_today(&pool).await.unwrap();
    seed_core_fixtures(&pool, today).await;

    let guest_a_token = "ops973_guest_a_session_token_value";
    let guest_b_token = "ops973_guest_b_session_token_value";
    seed_guest_session(&pool, GUEST_A, guest_a_token).await;
    seed_guest_session(&pool, GUEST_B, guest_b_token).await;

    let guest_a_auth = format!("Bearer {guest_a_token}");
    let guest_b_auth = format!("Bearer {guest_b_token}");
    let hk_read = staff_bearer(&pool, USER_HK_READ).await;
    let hk_write = staff_bearer(&pool, USER_HK_WRITE).await;
    let desk_auth = staff_bearer(&pool, USER_DESK).await;
    let app = create_router(pool.clone());

    // Unauthenticated guest portal calls -> 401
    let (st, _) = send(
        &app,
        Method::GET,
        "/api/guest-portal/me/service-requests",
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Guest A creates a service request for BOOKING_A
    let (st, req_a) = send(
        &app,
        Method::POST,
        "/api/guest-portal/me/service-requests",
        Some(&guest_a_auth),
        Some(json!({
            "booking_id": BOOKING_A,
            "request_type": "extra_towels",
            "priority": "high",
            "subject": "Need 2 extra bath towels",
            "details": "Please send before 8pm <script>evil()</script>"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "guest create request: {req_a}");
    let req_a_id = req_a["id"].as_i64().unwrap();
    assert_eq!(req_a["source"], "guest_portal");
    assert_eq!(req_a["status"], "pending");
    assert!(req_a["sla_due_at"].as_str().is_some());
    assert!(!req_a["details"].as_str().unwrap().contains("<script>"));

    // Verify staff_notifications emitted immediately for front desk
    let notif_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM staff_notifications
         WHERE kind = 'guest_service_request' AND subject = $1 AND audience_permission = 'bookings:read'",
    )
    .bind(format!("gsr:{req_a_id}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(notif_count, 1);

    // Guest B cannot access or create on Guest A's booking -> 403
    let (st, _) = send(
        &app,
        Method::POST,
        "/api/guest-portal/me/service-requests",
        Some(&guest_b_auth),
        Some(json!({
            "booking_id": BOOKING_A,
            "request_type": "amenities",
            "subject": "IDOR probe"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send(
        &app,
        Method::GET,
        &format!("/api/guest-portal/me/service-requests?booking_id={BOOKING_A}"),
        Some(&guest_b_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, guest_a_reqs) = send(
        &app,
        Method::GET,
        "/api/guest-portal/me/service-requests",
        Some(&guest_a_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(guest_a_reqs.as_array().unwrap().len(), 1);

    // Guest A creates a wake-up call, Guest B cannot delete it, Guest A can delete it
    let wakeup_time = (Utc::now() + Duration::hours(8)).to_rfc3339();
    let (st, wc_a) = send(
        &app,
        Method::POST,
        "/api/guest-portal/me/wakeup-calls",
        Some(&guest_a_auth),
        Some(json!({
            "booking_id": BOOKING_A,
            "scheduled_for": wakeup_time,
            "notes": "Morning flight"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "guest create wakeup: {wc_a}");
    let wc_a_id = wc_a["id"].as_i64().unwrap();
    assert_eq!(wc_a["status"], "scheduled");

    let (st, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/guest-portal/me/wakeup-calls/{wc_a_id}"),
        Some(&guest_b_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/guest-portal/me/wakeup-calls/{wc_a_id}"),
        Some(&guest_a_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, guest_wcs) = send(
        &app,
        Method::GET,
        "/api/guest-portal/me/wakeup-calls",
        Some(&guest_a_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(guest_wcs.as_array().unwrap().is_empty());

    // Staff concierge endpoints
    let (st, staff_reqs) = send(
        &app,
        Method::GET,
        "/api/concierge/requests",
        Some(&hk_read),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        staff_reqs["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == req_a_id)
    );

    let (st, completed_req) = send(
        &app,
        Method::PATCH,
        &format!("/api/concierge/requests/{req_a_id}"),
        Some(&hk_write),
        Some(json!({
            "status": "completed",
            "assigned_to": USER_HK_WRITE,
            "staff_notes": "Delivered towels"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(completed_req["status"], "completed");
    assert!(completed_req["completed_at"].as_str().is_some());

    let (st, staff_wc) = send(
        &app,
        Method::POST,
        "/api/concierge/wakeup-calls",
        Some(&desk_auth),
        Some(json!({
            "booking_id": BOOKING_B,
            "scheduled_for": (Utc::now() + Duration::hours(10)).to_rfc3339(),
            "notes": "Front desk scheduled"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let staff_wc_id = staff_wc["id"].as_i64().unwrap();

    let (st, answered_wc) = send(
        &app,
        Method::PATCH,
        &format!("/api/concierge/wakeup-calls/{staff_wc_id}"),
        Some(&desk_auth),
        Some(json!({ "status": "answered" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(answered_wc["status"], "answered");
    assert!(answered_wc["completed_at"].as_str().is_some());

    let (st, summary) = send(
        &app,
        Method::GET,
        "/api/concierge/summary",
        Some(&hk_read),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(summary["requests_completed"].as_i64().unwrap() >= 1);
    assert!(summary["wakeup_answered"].as_i64().unwrap() >= 1);

    cleanup(&pool).await;
}

#[tokio::test]
async fn revenue_forecast_and_pace_endpoints() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    let today = hotel_today(&pool).await.unwrap();
    seed_core_fixtures(&pool, today).await;
    let app = create_router(pool.clone());

    let rev_auth = staff_bearer(&pool, USER_READER).await;
    let none_auth = staff_bearer(&pool, USER_NONE).await;

    let (st, _) = send(
        &app,
        Method::GET,
        "/api/revenue/forecast",
        Some(&none_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = send(
        &app,
        Method::GET,
        "/api/revenue/pace",
        Some(&none_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Block ROOM_B for [today + 1, today + 2]
    sqlx::query(
        "INSERT INTO room_blocks (room_id, block_type, start_date, end_date, reason, status)
         VALUES ($1, 'out_of_order', $2, $3, 'Plumbing', 'active')",
    )
    .bind(ROOM_B)
    .bind(today + Duration::days(1))
    .bind(today + Duration::days(2))
    .execute(&pool)
    .await
    .unwrap();

    // Clamping checks: min 7, max 180, default 30
    let (st, min_fc) = send(
        &app,
        Method::GET,
        "/api/revenue/forecast?days=2",
        Some(&rev_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(min_fc["days"], 7);
    assert_eq!(min_fc["daily"].as_array().unwrap().len(), 7);

    let (st, max_fc) = send(
        &app,
        Method::GET,
        "/api/revenue/forecast?days=500",
        Some(&rev_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(max_fc["days"], 180);

    let (st, fc) = send(
        &app,
        Method::GET,
        "/api/revenue/forecast?days=10",
        Some(&rev_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "forecast: {fc}");
    assert_eq!(fc["days"], 10);
    let daily = fc["daily"].as_array().unwrap();
    assert_eq!(daily.len(), 10);

    // Day 0 (today): BOOKING_A + BOOKING_B => 2 rooms sold, 0 blocked_rooms from our block
    let day0 = &daily[0];
    assert_eq!(day0["date"], today.to_string());
    assert!(day0["rooms_sold"].as_i64().unwrap() >= 2);

    // Day 1 (today + 1): ROOM_B is blocked => blocked_rooms >= 1, sellable_rooms = total_rooms - blocked_rooms
    let day1 = &daily[1];
    assert_eq!(day1["date"], (today + Duration::days(1)).to_string());
    let total_rooms = day1["total_rooms"].as_i64().unwrap();
    let blocked_rooms = day1["blocked_rooms"].as_i64().unwrap();
    let sellable_rooms = day1["sellable_rooms"].as_i64().unwrap();
    assert!(blocked_rooms >= 1);
    assert_eq!(sellable_rooms, total_rooms - blocked_rooms);

    // Day 3 (today + 3): BOOKING_FUTURE covers today+3..today+6 => >= 1 room sold, >= 200 otb_revenue
    let day3 = &daily[3];
    assert!(day3["rooms_sold"].as_i64().unwrap() >= 1);
    assert!(d(day3["otb_revenue"].as_str().unwrap()) >= d("200.00"));
    assert!(fc["total_room_nights"].as_i64().unwrap() >= 7);
    assert!(d(fc["total_otb_revenue"].as_str().unwrap()) >= d("1400.00"));

    // Pace endpoint
    let (st, pace) = send(
        &app,
        Method::GET,
        "/api/revenue/pace?days=30",
        Some(&rev_auth),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "pace: {pace}");
    assert_eq!(pace["days"], 30);
    assert!(pace["otb"]["bookings"].as_i64().unwrap() >= 3);
    assert!(pace["otb"]["room_nights"].as_i64().unwrap() >= 7);
    assert!(pace["pickup_7d"]["bookings"].as_i64().unwrap() >= 3);
    assert!(pace["pickup_30d"]["bookings"].as_i64().unwrap() >= 3);

    let rt_match = pace["by_room_type"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rt| rt["room_type_id"] == ROOM_TYPE_A)
        .expect("Ops973 Deluxe room type in pace breakdown");
    assert_eq!(rt_match["otb_bookings"], 3);
    assert_eq!(rt_match["otb_room_nights"], 7);
    assert_eq!(d(rt_match["otb_revenue"].as_str().unwrap()), d("1400.00"));

    let ota_match = pace["by_channel"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["channel_id"] == CHANNEL_OTA)
        .expect("Ops973 OTA channel in pace breakdown");
    assert_eq!(ota_match["otb_bookings"], 1);
    assert_eq!(ota_match["otb_room_nights"], 3);
    assert_eq!(d(ota_match["otb_revenue"].as_str().unwrap()), d("600.00"));

    cleanup(&pool).await;
}
