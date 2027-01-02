//! Live-PostgreSQL integration tests for Wave B Utility Management:
//! - Tariffs CRUD + tiered slab pricing + audit logging (`modules/utilities/`)
//! - Meters CRUD + room/tariff joins + RBAC
//! - Meter Readings + transactional `FOR UPDATE` anomaly engine + idempotency
//! - Utility Bills lifecycle + overdue sweep + staff notification `action_pending`
//! - Utility Analytics & CPOR (`GET /api/utilities/analytics?months=6`)
//!
//! Requires `DATABASE_URL`; skips cleanly when unset.
//! Fixture IDs live exclusively in the `975_xxx` block.

#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode},
};
use chrono::{Datelike, Duration, NaiveDate, TimeZone, Utc};
use hotel_app_be::core::auth::AuthService;
use hotel_app_be::core::db::hotel_today;
use hotel_app_be::core::rbac_cache;
use hotel_app_be::modules::utilities::service::sweep_utility_overdue_notifications;
use hotel_app_be::routes::create_router;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::str::FromStr;
use tower::ServiceExt;

const TEST_JWT_SECRET: &str = "hotel-app-be-waveb-utilities-secret-32c";

// Actors (975_0xx)
const USER_READER: i64 = 975_001; // maintenance:read
const USER_WRITER: i64 = 975_002; // maintenance:read, maintenance:write
const USER_MANAGER: i64 = 975_003; // maintenance:manage
const USER_NONE: i64 = 975_004; // no permissions

// Guests (975_2xx)
const GUEST_A: i64 = 975_201;

// Room types / Rooms (975_3xx / 975_4xx)
const ROOM_TYPE_A: i64 = 975_401;
const ROOM_OCCUPIED: i64 = 975_301;
const ROOM_VACANT: i64 = 975_302;

// Bookings (975_5xx)
const BOOKING_OCCUPIED: i64 = 975_501;

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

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
            eprintln!("Skipping waveb_utilities tests because DATABASE_URL is not set");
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

async fn staff_bearer(pool: &PgPool, user_id: i64) -> String {
    init_test_config();
    let refresh = AuthService::generate_refresh_token();
    let session_id = AuthService::store_refresh_token(
        pool,
        user_id,
        &refresh,
        1,
        Some("127.0.0.1"),
        Some("waveb-utilities-test"),
        None,
    )
    .await
    .expect("active session fixture must be inserted");
    let token = AuthService::generate_session_jwt(
        user_id,
        format!("util975_user_{user_id}"),
        vec!["staff".to_string()],
        session_id,
    )
    .expect("session JWT must encode");
    format!("Bearer {token}")
}

async fn seed_staff_actor(pool: &PgPool, user_id: i64, perms: &[&str]) {
    sqlx::query(
        "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, $2, $3, $4, 'staff', true, true)
         ON CONFLICT (id) DO UPDATE SET username = EXCLUDED.username, is_active = true",
    )
    .bind(user_id)
    .bind(format!("util975_user_{user_id}"))
    .bind(format!("util975-user-{user_id}@hotel.local"))
    .bind(format!("Util975 Actor {user_id}"))
    .execute(pool)
    .await
    .unwrap();

    let role_name = format!("util975_role_{user_id}");
    sqlx::query(
        "INSERT INTO roles (name, display_name, description, is_system_role, priority)
         VALUES ($1, $1, 'waveb utilities test role', false, 50)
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

async fn cleanup(pool: &PgPool) {
    sqlx::query(
        "DELETE FROM staff_notifications
         WHERE kind IN ('utility_anomaly', 'utility_bill_overdue')
           AND (subject LIKE 'UTIL-%' OR title LIKE '%975%' OR body LIKE '%975%' OR subject ~ '^[0-9]+$')",
    )
    .execute(pool)
    .await
    .ok();

    sqlx::query(
        "DELETE FROM utility_bill_meters
         WHERE bill_id IN (SELECT id FROM utility_bills WHERE provider_name LIKE 'Util975%')
            OR meter_id IN (SELECT id FROM utility_meters WHERE meter_number LIKE 'MTR-975%')",
    )
    .execute(pool)
    .await
    .ok();

    sqlx::query("DELETE FROM utility_bills WHERE provider_name LIKE 'Util975%'")
        .execute(pool)
        .await
        .ok();

    sqlx::query(
        "DELETE FROM utility_meter_readings
         WHERE meter_id IN (SELECT id FROM utility_meters WHERE meter_number LIKE 'MTR-975%')",
    )
    .execute(pool)
    .await
    .ok();

    sqlx::query("DELETE FROM utility_meters WHERE meter_number LIKE 'MTR-975%'")
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM utility_tariffs WHERE code LIKE 'TRF-975%'")
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM audit_logs WHERE user_id BETWEEN 975001 AND 975010")
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM booking_history WHERE booking_id = $1")
        .bind(BOOKING_OCCUPIED)
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM bookings WHERE id = $1 OR booking_number = 'BK-UTIL975-1'")
        .bind(BOOKING_OCCUPIED)
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM room_status_change_log WHERE room_id IN ($1, $2)")
        .bind(ROOM_OCCUPIED)
        .bind(ROOM_VACANT)
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM room_history WHERE room_id IN ($1, $2)")
        .bind(ROOM_OCCUPIED)
        .bind(ROOM_VACANT)
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM rooms WHERE id IN ($1, $2) OR room_number IN ('975A', '975B')")
        .bind(ROOM_OCCUPIED)
        .bind(ROOM_VACANT)
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM room_types WHERE id = $1 OR code = 'UTIL975'")
        .bind(ROOM_TYPE_A)
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM guests WHERE id = $1 OR email = 'util975-guest@hotel.local'")
        .bind(GUEST_A)
        .execute(pool)
        .await
        .ok();

    sqlx::query("DELETE FROM user_sessions WHERE user_id BETWEEN 975001 AND 975010")
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM user_roles WHERE user_id BETWEEN 975001 AND 975010")
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name LIKE 'util975_role_%')")
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM roles WHERE name LIKE 'util975_role_%'")
        .execute(pool)
        .await
        .ok();
    sqlx::query("DELETE FROM users WHERE id BETWEEN 975001 AND 975010")
        .execute(pool)
        .await
        .ok();
}

async fn seed_fixtures(pool: &PgPool, today: NaiveDate) {
    cleanup(pool).await;

    seed_staff_actor(pool, USER_READER, &["maintenance:read"]).await;
    seed_staff_actor(
        pool,
        USER_WRITER,
        &["maintenance:read", "maintenance:write"],
    )
    .await;
    seed_staff_actor(pool, USER_MANAGER, &["maintenance:manage"]).await;
    seed_staff_actor(pool, USER_NONE, &[]).await;

    sqlx::query(
        "INSERT INTO guests (id, nick_name, first_name, last_name, email, tourism_type)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, 'Util975 Guest', 'Util', 'Guest', 'util975-guest@hotel.local', 'local')",
    )
    .bind(GUEST_A)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO room_types (id, code, name, base_price, max_occupancy, keycard_deposit_amount, service_charge_percentage)
         OVERRIDING SYSTEM VALUE
         VALUES ($1, 'UTIL975', 'Util975 Suite', 250.00, 2, 0, 0)",
    )
    .bind(ROOM_TYPE_A)
    .execute(pool)
    .await
    .unwrap();

    for (rid, num) in [(ROOM_OCCUPIED, "975A"), (ROOM_VACANT, "975B")] {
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

    // Checked-in booking on ROOM_OCCUPIED covering [today - 2, today + 1] -> 3 occupied nights in current month
    sqlx::query(
        "INSERT INTO bookings (
            id, booking_number, guest_id, guest_name, guest_email, room_id,
            check_in_date, check_out_date, adults, children,
            room_rate, subtotal, total_amount, status, payment_status,
            tourism_tax_amount, extra_bed_charge
         ) OVERRIDING SYSTEM VALUE VALUES (
            $1, 'BK-UTIL975-1', $2, 'Util975 Guest', 'util975-guest@hotel.local', $3,
            $4, $5, 1, 0,
            250.00, 750.00, 750.00, 'checked_in', 'paid', 0, 0
         )",
    )
    .bind(BOOKING_OCCUPIED)
    .bind(GUEST_A)
    .bind(ROOM_OCCUPIED)
    .bind(today - Duration::days(2))
    .bind(today + Duration::days(1))
    .execute(pool)
    .await
    .unwrap();
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(auth) = bearer {
        builder = builder.header("authorization", auth);
    }
    let req = if let Some(payload) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(payload.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    (status, val)
}

#[tokio::test]
async fn waveb_utilities_full_workflow_and_rbac() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    let today = hotel_today(&pool).await.unwrap();
    seed_fixtures(&pool, today).await;

    let app = create_router(pool.clone());
    let reader = staff_bearer(&pool, USER_READER).await;
    let writer = staff_bearer(&pool, USER_WRITER).await;
    let manager = staff_bearer(&pool, USER_MANAGER).await;
    let none = staff_bearer(&pool, USER_NONE).await;

    // -----------------------------------------------------------------------
    // 1. RBAC matrix on tariffs, meters, readings, bills, analytics
    // -----------------------------------------------------------------------
    let (status, _) = send_json(&app, Method::GET, "/api/utilities/tariffs", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = send_json(
        &app,
        Method::GET,
        "/api/utilities/tariffs",
        Some(&none),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = send_json(
        &app,
        Method::GET,
        "/api/utilities/analytics?months=6",
        Some(&none),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // maintenance:read can read, cannot write
    let (status, _) = send_json(
        &app,
        Method::GET,
        "/api/utilities/tariffs",
        Some(&reader),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/utilities/meters",
        Some(&reader),
        Some(json!({
            "meter_number": "MTR-975-DENIED",
            "name": "Denied",
            "utility_type": "electricity",
            "unit": "kWh",
            "scope": "property"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // maintenance:write cannot manage tariffs
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/utilities/tariffs",
        Some(&writer),
        Some(json!({
            "code": "TRF-975-DENY",
            "name": "Denied Tariff",
            "utility_type": "electricity",
            "unit": "kWh",
            "rate_per_unit": "0.50",
            "effective_from": today
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // -----------------------------------------------------------------------
    // 2. Tariffs CRUD + tiered slabs
    // -----------------------------------------------------------------------
    let (status, tariff) = send_json(
        &app,
        Method::POST,
        "/api/utilities/tariffs",
        Some(&manager),
        Some(json!({
            "code": "trf-975-elec",
            "name": "975 Tiered Commercial Electric",
            "utility_type": "electricity",
            "unit": "kWh",
            "rate_per_unit": "0.60",
            "fixed_monthly_charge": "25.00",
            "tax_rate": "0.06",
            "effective_from": today - Duration::days(60),
            "tier_config_json": [
                { "up_to": 100, "rate": "0.40" },
                { "up_to": 300, "rate": "0.55" },
                { "up_to": null, "rate": "0.70" }
            ],
            "notes": "<script>alert(1)</script>Peak tariff"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "tariff create: {tariff}");
    let tariff_id = tariff["id"].as_i64().unwrap();
    assert_eq!(tariff["code"], "TRF-975-ELEC");

    // Duplicate tariff code -> 409
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/utilities/tariffs",
        Some(&manager),
        Some(json!({
            "code": "TRF-975-ELEC",
            "name": "Dup",
            "utility_type": "electricity",
            "unit": "kWh",
            "rate_per_unit": "0.50",
            "effective_from": today
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Update tariff
    let (status, updated_tariff) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/utilities/tariffs/{tariff_id}"),
        Some(&manager),
        Some(json!({ "name": "975 Tiered Commercial Electric v2" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated_tariff["name"], "975 Tiered Commercial Electric v2");

    // Temporary water tariff to test delete
    let (status, temp_tariff) = send_json(
        &app,
        Method::POST,
        "/api/utilities/tariffs",
        Some(&manager),
        Some(json!({
            "code": "TRF-975-DEL",
            "name": "Temp Water Tariff",
            "utility_type": "water",
            "unit": "m3",
            "rate_per_unit": "2.00",
            "effective_from": today
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let temp_tariff_id = temp_tariff["id"].as_i64().unwrap();
    let (status, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/utilities/tariffs/{temp_tariff_id}"),
        Some(&manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // -----------------------------------------------------------------------
    // 3. Meters CRUD + Room & Tariff joins
    // -----------------------------------------------------------------------
    // Reject scope="room" without room_id
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/utilities/meters",
        Some(&writer),
        Some(json!({
            "meter_number": "MTR-975-NOROOM",
            "name": "975 Missing Room",
            "utility_type": "electricity",
            "unit": "kWh",
            "scope": "room"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Create property-wide electricity meter (with tariff, max_daily_usage = 500)
    let (status, prop_meter) = send_json(
        &app,
        Method::POST,
        "/api/utilities/meters",
        Some(&writer),
        Some(json!({
            "meter_number": "MTR-975-MAIN",
            "name": "975 Main Power",
            "utility_type": "electricity",
            "unit": "kWh",
            "scope": "property",
            "tariff_id": tariff_id,
            "max_daily_usage": "500.0",
            "provider_name": "Util975 Grid"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "prop meter: {prop_meter}");
    let main_meter_id = prop_meter["id"].as_i64().unwrap();
    assert_eq!(prop_meter["tariff_code"], "TRF-975-ELEC");

    // Create room meter on ROOM_VACANT (vacant_threshold = 2.0)
    let (status, vacant_meter) = send_json(
        &app,
        Method::POST,
        "/api/utilities/meters",
        Some(&writer),
        Some(json!({
            "meter_number": "MTR-975-RM-VAC",
            "name": "975 Room 975B Water",
            "utility_type": "water",
            "unit": "m3",
            "scope": "room",
            "room_id": ROOM_VACANT,
            "vacant_threshold": "2.00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let vacant_meter_id = vacant_meter["id"].as_i64().unwrap();
    assert_eq!(vacant_meter["room_number"], "975B");

    // Create room meter on ROOM_OCCUPIED (vacant_threshold = 2.0)
    let (status, occ_meter) = send_json(
        &app,
        Method::POST,
        "/api/utilities/meters",
        Some(&writer),
        Some(json!({
            "meter_number": "MTR-975-RM-OCC",
            "name": "975 Room 975A Water",
            "utility_type": "water",
            "unit": "m3",
            "scope": "room",
            "room_id": ROOM_OCCUPIED,
            "vacant_threshold": "2.00"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let occ_meter_id = occ_meter["id"].as_i64().unwrap();
    assert_eq!(occ_meter["room_number"], "975A");

    // writer cannot delete meter, manager can
    let (status, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/utilities/meters/{occ_meter_id}"),
        Some(&writer),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // -----------------------------------------------------------------------
    // 4. Meter Readings & Transactional Anomaly Engine + Idempotency
    // -----------------------------------------------------------------------
    let base_ts = Utc
        .with_ymd_and_hms(today.year(), today.month(), today.day(), 8, 0, 0)
        .single()
        .unwrap_or_else(Utc::now)
        - Duration::days(10);

    // 4a. Baseline reading on main_meter (1000 kWh)
    let (status, r0) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{main_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": base_ts,
            "reading_value": "1000.0000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(r0["previous_reading"].is_null());
    assert!(r0["consumption"].is_null());
    assert_eq!(r0["is_anomaly"], false);

    // 4b. Tiered consumption reading (+250 kWh) with idempotency_key -> cost = 129.85
    let (status, r1) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{main_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": base_ts + Duration::days(1),
            "reading_value": "1250.0000",
            "idempotency_key": "offline-sync-975-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "r1: {r1}");
    assert_eq!(d(r1["consumption"].as_str().unwrap()), d("250"));
    // 100*0.40 + 150*0.55 = 122.50 * 1.06 = 129.85
    assert_eq!(d(r1["estimated_cost"].as_str().unwrap()), d("129.85"));
    assert_eq!(r1["is_anomaly"], false);

    // Idempotent replay returns same reading ID with 200 OK
    let (status, r1_replay) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{main_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": base_ts + Duration::days(1),
            "reading_value": "1250.0000",
            "idempotency_key": "offline-sync-975-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(r1_replay["id"], r1["id"]);

    // Two more normal readings (+100, +100) so rolling avg of last 3 positive readings = (250+100+100)/3 = 150
    for (idx, val) in [(2i64, "1350.0000"), (3i64, "1450.0000")] {
        let (status, rx) = send_json(
            &app,
            Method::POST,
            &format!("/api/utilities/meters/{main_meter_id}/readings"),
            Some(&writer),
            Some(json!({
                "reading_at": base_ts + Duration::days(idx),
                "reading_value": val
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(rx["is_anomaly"], false);
    }

    // 4c. Spike vs rolling avg (avg=150, 2*avg=300; consumption=350 <= max_daily=500 -> spike_vs_avg!)
    let (status, r_spike) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{main_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": base_ts + Duration::days(4),
            "reading_value": "1800.0000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(r_spike["is_anomaly"], true);
    assert_eq!(r_spike["anomaly_reason"], "spike_vs_avg");
    let spike_id = r_spike["id"].as_i64().unwrap();

    // 4d. Above daily max (consumption = 600 in 1 day > max_daily_usage 500 -> above_daily_max!)
    let (status, r_daily_max) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{main_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": base_ts + Duration::days(5),
            "reading_value": "2400.0000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(r_daily_max["is_anomaly"], true);
    assert_eq!(r_daily_max["anomaly_reason"], "above_daily_max");

    // 4e. Negative jump (reading_value = 2300 < 2400 -> negative_jump!)
    let (status, r_neg) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{main_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": base_ts + Duration::days(6),
            "reading_value": "2300.0000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(r_neg["is_anomaly"], true);
    assert_eq!(r_neg["anomaly_reason"], "negative_jump");

    // 4f. Vacant room usage vs Occupied room usage
    let now_ts = Utc::now();
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{vacant_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": now_ts - Duration::hours(2),
            "reading_value": "10.0000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, r_vacant) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{vacant_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": now_ts - Duration::hours(1),
            "reading_value": "15.0000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(r_vacant["is_anomaly"], true);
    assert_eq!(r_vacant["anomaly_reason"], "vacant_room_usage");

    // Occupied room with same 5.0 m3 delta should NOT trigger vacant_room_usage
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{occ_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": now_ts - Duration::hours(2),
            "reading_value": "10.0000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, r_occ) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/meters/{occ_meter_id}/readings"),
        Some(&writer),
        Some(json!({
            "reading_at": now_ts - Duration::hours(1),
            "reading_value": "15.0000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(r_occ["is_anomaly"], false);

    // Check staff notifications contain utility_anomaly with action_pending = true
    let (status, notifs) = send_json(
        &app,
        Method::GET,
        "/api/system/notifications",
        Some(&reader),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "notifs: {notifs}");
    let spike_subj = spike_id.to_string();
    let spike_notif = notifs["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["kind"] == "utility_anomaly" && n["subject"] == spike_subj)
        .expect("utility_anomaly notification should exist");
    assert_eq!(spike_notif["action_pending"], true);
    assert_eq!(spike_notif["priority"], "high");

    // Acknowledge the spike anomaly -> action_pending flips to false!
    let (status, acked) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/readings/{spike_id}/acknowledge"),
        Some(&writer),
        Some(json!({ "notes": "Chiller maintenance test" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(acked["anomaly_acknowledged_at"].is_string());

    let (status, notifs_after) = send_json(
        &app,
        Method::GET,
        "/api/system/notifications",
        Some(&reader),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let spike_notif_after = notifs_after["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["kind"] == "utility_anomaly" && n["subject"] == spike_subj)
        .unwrap();
    assert_eq!(spike_notif_after["action_pending"], false);

    // -----------------------------------------------------------------------
    // 5. Utility Bills Lifecycle + Overdue Sweep + Pay
    // -----------------------------------------------------------------------
    let month_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
    let (status, bill_overdue) = send_json(
        &app,
        Method::POST,
        "/api/utilities/bills",
        Some(&writer),
        Some(json!({
            "utility_type": "electricity",
            "provider_name": "Util975 Grid",
            "invoice_number": "INV-975-001",
            "period_start": month_start,
            "period_end": today,
            "billed_consumption": "1400.0",
            "unit": "kWh",
            "subtotal_amount": "800.00",
            "tax_amount": "48.00",
            "due_date": today - Duration::days(3),
            "meter_ids": [main_meter_id]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "bill create: {bill_overdue}");
    let bill_id = bill_overdue["id"].as_i64().unwrap();
    let bill_code = bill_overdue["bill_code"].as_str().unwrap().to_string();
    assert!(bill_code.starts_with("UTIL-"));
    assert_eq!(
        d(bill_overdue["total_amount"].as_str().unwrap()),
        d("848.00")
    );
    assert_eq!(bill_overdue["meter_ids"], json!([main_meter_id]));

    // Run overdue sweep -> transitions bill to 'overdue' & emits utility_bill_overdue notification
    let alerted = sweep_utility_overdue_notifications(&pool).await.unwrap();
    assert!(alerted >= 1, "expected >=1 overdue alert, got {alerted}");
    let (status, bill_after_sweep) = send_json(
        &app,
        Method::GET,
        &format!("/api/utilities/bills/{bill_id}"),
        Some(&reader),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bill_after_sweep["status"], "overdue");

    let (status, notifs_bill) = send_json(
        &app,
        Method::GET,
        "/api/system/notifications",
        Some(&reader),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let bill_notif = notifs_bill["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["kind"] == "utility_bill_overdue" && n["subject"] == bill_code)
        .expect("utility_bill_overdue notification should exist");
    assert_eq!(bill_notif["action_pending"], true);
    assert_eq!(bill_notif["priority"], "urgent");

    // Create a second overdue bill so analytics also sees 1 overdue bill after paying the first
    let (status, bill2) = send_json(
        &app,
        Method::POST,
        "/api/utilities/bills",
        Some(&writer),
        Some(json!({
            "utility_type": "water",
            "provider_name": "Util975 Water Co",
            "period_start": month_start,
            "period_end": today,
            "subtotal_amount": "150.00",
            "tax_amount": "0.00",
            "due_date": today - Duration::days(1),
            "meter_ids": [vacant_meter_id, occ_meter_id]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let bill2_id = bill2["id"].as_i64().unwrap();
    let _ = sweep_utility_overdue_notifications(&pool).await.unwrap();

    // writer cannot approve/pay, manager can
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/bills/{bill_id}/approve"),
        Some(&writer),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, approved_bill) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/bills/{bill_id}/approve"),
        Some(&manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(approved_bill["status"], "approved");

    let (status, paid_bill) = send_json(
        &app,
        Method::POST,
        &format!("/api/utilities/bills/{bill_id}/pay"),
        Some(&manager),
        Some(json!({ "payment_reference": "BANK-TXN-975" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(paid_bill["status"], "paid");
    assert_eq!(paid_bill["payment_reference"], "BANK-TXN-975");
    assert!(paid_bill["paid_at"].is_string());

    // Paid bill cannot be deleted (409)
    let (status, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/utilities/bills/{bill_id}"),
        Some(&manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Overdue notification for paid bill now has action_pending = false
    let (status, notifs_paid) = send_json(
        &app,
        Method::GET,
        "/api/system/notifications",
        Some(&reader),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let bill_notif_after = notifs_paid["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["kind"] == "utility_bill_overdue" && n["subject"] == bill_code)
        .unwrap();
    assert_eq!(bill_notif_after["action_pending"], false);

    // -----------------------------------------------------------------------
    // 6. Analytics & CPOR
    // -----------------------------------------------------------------------
    let (status, analytics) = send_json(
        &app,
        Method::GET,
        "/api/utilities/analytics?months=6",
        Some(&reader),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "analytics: {analytics}");
    assert_eq!(analytics["months"], 6);
    assert_eq!(analytics["monthly_series"].as_array().unwrap().len(), 6);
    assert!(analytics["active_meters"].as_i64().unwrap() >= 3);
    assert!(analytics["unacknowledged_anomalies"].as_i64().unwrap() >= 3);
    assert!(analytics["overdue_bills_count"].as_i64().unwrap() >= 1);
    assert!(d(analytics["overdue_bills_total"].as_str().unwrap()) >= d("150.00"));
    assert!(analytics["total_occupied_nights"].as_i64().unwrap() >= 3);
    assert!(d(analytics["total_cost"].as_str().unwrap()) >= d("998.00"));
    assert!(d(analytics["cpor"].as_str().unwrap()) > Decimal::ZERO);
    assert!(d(analytics["kwh_per_occupied_night"].as_str().unwrap()) > Decimal::ZERO);
    assert!(d(analytics["m3_per_occupied_night"].as_str().unwrap()) > Decimal::ZERO);

    // Verify audit logs were emitted
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs
         WHERE user_id IN ($1, $2)
           AND resource_type IN ('utility_tariff', 'utility_meter', 'utility_meter_reading', 'utility_bill')",
    )
    .bind(USER_WRITER)
    .bind(USER_MANAGER)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        audit_count >= 10,
        "expected >=10 utility audit rows, got {audit_count}"
    );

    // Delete bill2 cleanly (unpaid)
    let (status, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/utilities/bills/{bill2_id}"),
        Some(&manager),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    cleanup(&pool).await;
}
