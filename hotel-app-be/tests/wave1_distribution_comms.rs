//! Live-PostgreSQL integration tests for Wave 1 Distribution, Demand &
//! Messaging modules (`ical`, `waitlist`, `allotments`, `communications` SMS +
//! `post_stay_review` 4-locale template).
//!
//! Exercises full Axum routing, JWT + RBAC permissions, SSRF guards, atomic
//! SQL guards, `staff_notifications`, `audit_logs`, and RFC 5545 `.ics` round
//! trips. Skips cleanly when `DATABASE_URL` is unset.

#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use chrono::Utc;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;

const TEST_JWT_SECRET: &str = "hotel-app-be-wave1-distribution-comms-secret-32c";
const ACTOR_ADMIN_ID: i64 = 991_001;
const ACTOR_READONLY_ID: i64 = 991_002;
const ACTOR_NOBODY_ID: i64 = 991_003;
const GUEST_ID: i64 = 991_101;
const ROOM_TYPE_ID: i64 = 991_201;
const ROOM_A_ID: i64 = 991_301;
const ROOM_B_ID: i64 = 991_302;
const BOOKING_ID: i64 = 991_401;
const ROOM_BLOCK_ACTIVE_ID: i64 = 991_501;
const ROOM_BLOCK_WAITLIST_ID: i64 = 991_502;
const COMPANY_ID: i64 = 991_601;

fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

fn ensure_jwt_secret() {
    let _ = hotel_app_be::core::auth::AuthService::init_jwt_secret(TEST_JWT_SECRET);
}

fn bearer_for(user_id: i64) -> String {
    ensure_jwt_secret();
    let claims = hotel_app_be::core::auth::Claims {
        sub: user_id.to_string(),
        username: format!("wave1_actor_{user_id}"),
        iss: "hotel-app-be".to_string(),
        aud: "hotel-web".to_string(),
        exp: Some((Utc::now().timestamp() + 1_800) as usize),
        iat: Utc::now().timestamp() as usize,
        roles: vec!["staff".to_string()],
        sid: None,
    };
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(TEST_JWT_SECRET.as_bytes())
            .expect("test JWT secret is non-empty"),
    )
    .expect("encoding a test JWT must succeed");
    format!("Bearer {token}")
}

fn build_test_router(pool: PgPool) -> Router {
    Router::new()
        .nest(
            "/api",
            Router::new()
                .merge(hotel_app_be::modules::ical::routes::routes())
                .merge(hotel_app_be::modules::waitlist::routes::routes())
                .merge(hotel_app_be::modules::allotments::routes::routes())
                .merge(hotel_app_be::modules::communications::routes::routes()),
        )
        .with_state(pool)
}

async fn send_json(
    app: &Router,
    method: &str,
    uri: &str,
    auth: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(bearer) = auth {
        builder = builder.header(axum::http::header::AUTHORIZATION, bearer);
    }
    let req = match body {
        Some(val) => builder
            .header(axum::http::header::CONTENT_TYPE, "application/json")
            .body(Body::from(val.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 2 * 1024 * 1024).await.unwrap();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, parsed)
}

async fn send_text(
    app: &Router,
    method: &str,
    uri: &str,
    auth: Option<&str>,
) -> (StatusCode, Option<String>, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(bearer) = auth {
        builder = builder.header(axum::http::header::AUTHORIZATION, bearer);
    }
    let req = builder.body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let content_type = resp
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    let bytes = to_bytes(resp.into_body(), 2 * 1024 * 1024).await.unwrap();
    (
        status,
        content_type,
        String::from_utf8_lossy(&bytes).to_string(),
    )
}

async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => url,
        _ => return None,
    };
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
        .expect("failed to connect to PostgreSQL test database");
    Some((pool, guard))
}

async fn seed_actor_with_perms(pool: &PgPool, actor_id: i64, perms: &[&str]) {
    sqlx::query(
        "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified)
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 'staff', true, true)
         ON CONFLICT (id) DO UPDATE SET username = EXCLUDED.username, is_active = true",
    )
    .bind(actor_id)
    .bind(format!("wave1_actor_{actor_id}"))
    .bind(format!("wave1-actor-{actor_id}@hotel.local"))
    .bind(format!("Wave1 Actor {actor_id}"))
    .execute(pool)
    .await
    .unwrap();

    let role_name = format!("wave1_role_{actor_id}");
    sqlx::query(
        "INSERT INTO roles (name, display_name, description, is_system_role, priority)
         VALUES ($1, $1, 'wave1 test role', false, 50)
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
             SELECT r.id, p.id FROM roles r CROSS JOIN permissions p
             WHERE r.name = $1 AND p.name = $2
             ON CONFLICT (role_id, permission_id) DO NOTHING",
        )
        .bind(&role_name)
        .bind(perm)
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id)
         SELECT $1, id FROM roles WHERE name = $2
         ON CONFLICT (user_id, role_id) DO NOTHING",
    )
    .bind(actor_id)
    .bind(&role_name)
    .execute(pool)
    .await
    .unwrap();
}

async fn cleanup(pool: &PgPool) {
    let _ = sqlx::query("DELETE FROM ical_external_events WHERE feed_id IN (SELECT id FROM ical_feeds WHERE created_by = $1 OR room_type_id = $2)")
        .bind(ACTOR_ADMIN_ID)
        .bind(ROOM_TYPE_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM ical_feeds WHERE created_by = $1 OR room_type_id = $2")
        .bind(ACTOR_ADMIN_ID)
        .bind(ROOM_TYPE_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM booking_waitlist WHERE room_type_id = $1")
        .bind(ROOM_TYPE_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_allotments WHERE room_type_id = $1")
        .bind(ROOM_TYPE_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM sms_deliveries WHERE created_by = $1")
        .bind(ACTOR_ADMIN_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM staff_notifications WHERE kind = 'ical_sync_conflict'")
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_blocks WHERE id IN ($1, $2)")
        .bind(ROOM_BLOCK_ACTIVE_ID)
        .bind(ROOM_BLOCK_WAITLIST_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = $1")
        .bind(BOOKING_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id IN ($1, $2)")
        .bind(ROOM_A_ID)
        .bind(ROOM_B_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(ROOM_TYPE_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM companies WHERE id = $1")
        .bind(COMPANY_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(GUEST_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM audit_logs WHERE user_id IN ($1, $2, $3)")
        .bind(ACTOR_ADMIN_ID)
        .bind(ACTOR_READONLY_ID)
        .bind(ACTOR_NOBODY_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("UPDATE system_settings SET value = 'disabled' WHERE key = 'sms_provider'")
        .execute(pool)
        .await;
    let _ = sqlx::query("UPDATE system_settings SET value = '' WHERE key = 'sms_webhook_url'")
        .execute(pool)
        .await;
    hotel_app_be::core::settings_cache::clear_all();
    hotel_app_be::core::rbac_cache::clear_all();
}

async fn seed_fixtures(pool: &PgPool) {
    cleanup(pool).await;

    seed_actor_with_perms(
        pool,
        ACTOR_ADMIN_ID,
        &[
            "channels:read",
            "channels:manage",
            "bookings:read",
            "bookings:create",
            "bookings:update",
            "bookings:manage",
            "communications:read",
            "communications:manage",
        ],
    )
    .await;
    seed_actor_with_perms(
        pool,
        ACTOR_READONLY_ID,
        &["channels:read", "bookings:read", "communications:read"],
    )
    .await;
    seed_actor_with_perms(pool, ACTOR_NOBODY_ID, &[]).await;
    hotel_app_be::core::rbac_cache::clear_all();

    sqlx::query(
        "INSERT INTO guests (id, nick_name, first_name, last_name, email, phone, tourism_type)
         OVERRIDING SYSTEM VALUE VALUES ($1, 'Wave1 Guest', 'Wave1', 'Guest', 'wave1.guest@hotel.local', '+60123456789', 'local')
         ON CONFLICT (id) DO UPDATE SET email = EXCLUDED.email",
    )
    .bind(GUEST_ID)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO companies (id, company_name, contact_person, contact_email, is_active)
         OVERRIDING SYSTEM VALUE VALUES ($1, 'Wave1 Corp', 'Alice Tan', 'corp@wave1.local', true)
         ON CONFLICT (id) DO UPDATE SET company_name = EXCLUDED.company_name",
    )
    .bind(COMPANY_ID)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO room_types (id, code, name, base_price, max_occupancy, keycard_deposit_amount, service_charge_percentage, is_active)
         OVERRIDING SYSTEM VALUE VALUES ($1, 'WV1DLX', 'Wave1 Deluxe', 250.00, 2, 0, 0, true)
         ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name",
    )
    .bind(ROOM_TYPE_ID)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO rooms (id, room_number, room_type_id, status, is_active)
         OVERRIDING SYSTEM VALUE VALUES
            ($1, 'W901', $3, 'available', true),
            ($2, 'W902', $3, 'available', true)
         ON CONFLICT (id) DO UPDATE SET room_type_id = EXCLUDED.room_type_id, is_active = true",
    )
    .bind(ROOM_A_ID)
    .bind(ROOM_B_ID)
    .bind(ROOM_TYPE_ID)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO bookings (
            id, booking_number, guest_id, guest_name, guest_email, room_id,
            check_in_date, check_out_date, adults, children,
            room_rate, subtotal, total_amount, status, payment_status,
            tourism_tax_amount, extra_bed_charge
         ) OVERRIDING SYSTEM VALUE VALUES (
            $1, 'WV1-BK-9001', $2, 'Wave1 Guest', 'wave1.guest@hotel.local', $3,
            '2032-07-10', '2032-07-13', 2, 0,
            250.00, 750.00, 750.00, 'confirmed', 'paid', 0, 0
         )",
    )
    .bind(BOOKING_ID)
    .bind(GUEST_ID)
    .bind(ROOM_A_ID)
    .execute(pool)
    .await
    .unwrap();

    // Active block on ROOM_A for 2032-08-01..2032-08-02 (for iCal export test)
    // and active block on ROOM_B for 2032-07-10..2032-07-12 (for Waitlist match test)
    sqlx::query(
        "INSERT INTO room_blocks (id, room_id, block_type, start_date, end_date, reason, status)
         OVERRIDING SYSTEM VALUE VALUES
            ($1, $3, 'out_of_order', '2032-08-01', '2032-08-02', 'AC servicing', 'active'),
            ($2, $4, 'management_hold', '2032-07-10', '2032-07-12', 'VIP hold', 'active')",
    )
    .bind(ROOM_BLOCK_ACTIVE_ID)
    .bind(ROOM_BLOCK_WAITLIST_ID)
    .bind(ROOM_A_ID)
    .bind(ROOM_B_ID)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn wave1_ical_waitlist_allotments_and_sms_end_to_end() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        eprintln!("Skipping wave1_distribution_comms test: DATABASE_URL is not set");
        return;
    };
    seed_fixtures(&pool).await;
    let app = build_test_router(pool.clone());
    let admin_auth = bearer_for(ACTOR_ADMIN_ID);
    let readonly_auth = bearer_for(ACTOR_READONLY_ID);
    let nobody_auth = bearer_for(ACTOR_NOBODY_ID);

    // ------------------------------------------------------------------
    // 1. iCal Export, Capability Token, SSRF Guard, Sync & Conflict Bell
    // ------------------------------------------------------------------

    // RBAC checks
    let (status, _) = send_json(&app, "GET", "/api/ical/feeds", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send_json(&app, "GET", "/api/ical/feeds", Some(&nobody_auth), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send_json(
        &app,
        "POST",
        "/api/ical/feeds",
        Some(&readonly_auth),
        Some(json!({ "name": "Denied", "direction": "export" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Create export feed -> returns export_url once
    let (status, created_export) = send_json(
        &app,
        "POST",
        "/api/ical/feeds",
        Some(&admin_auth),
        Some(json!({
            "name": "Room W901 Export",
            "direction": "export",
            "room_id": ROOM_A_ID
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "export feed: {created_export}");
    let export_feed_id = created_export["id"].as_i64().unwrap();
    let export_url = created_export["export_url"].as_str().unwrap().to_string();
    assert!(export_url.starts_with("/api/ical/export/"));

    // Listing feeds never exposes export_url or export_token_hash
    let (status, feeds_list) =
        send_json(&app, "GET", "/api/ical/feeds", Some(&readonly_auth), None).await;
    assert_eq!(status, StatusCode::OK);
    let listed = feeds_list
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"].as_i64() == Some(export_feed_id))
        .unwrap();
    assert!(listed.get("export_token_hash").is_none());
    assert!(listed.get("export_url").is_none());

    // Public capability-token export emits RFC 5545 text/calendar with booking + room_block
    let (status, content_type, ics_body) = send_text(&app, "GET", &export_url, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        content_type.as_deref(),
        Some("text/calendar; charset=utf-8")
    );
    assert!(ics_body.contains("BEGIN:VCALENDAR"));
    assert!(ics_body.contains(&format!("UID:booking-{BOOKING_ID}@hotel-pms")));
    assert!(ics_body.contains("DTSTART;VALUE=DATE:20320710"));
    assert!(ics_body.contains("DTEND;VALUE=DATE:20320713"));
    assert!(ics_body.contains(&format!("UID:room-block-{ROOM_BLOCK_ACTIVE_ID}@hotel-pms")));
    assert!(ics_body.contains("DTSTART;VALUE=DATE:20320801"));
    assert!(ics_body.contains("DTEND;VALUE=DATE:20320803"));

    // Unknown token -> 404
    let (status, _, _) = send_text(&app, "GET", "/api/ical/export/nonexistenttoken000", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // SSRF guard on import feed creation
    for bad_url in [
        "http://ota.example.com/cal.ics",
        "https://127.0.0.1/cal.ics",
        "https://10.0.0.1/cal.ics",
        "https://192.168.1.10/cal.ics",
        "https://169.254.169.254/latest/meta-data",
        "https://localhost/cal.ics",
        "https://[::1]/cal.ics",
    ] {
        let (status, err_body) = send_json(
            &app,
            "POST",
            "/api/ical/feeds",
            Some(&admin_auth),
            Some(json!({
                "name": "Bad SSRF Import",
                "direction": "import",
                "room_id": ROOM_A_ID,
                "external_url": bad_url
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "expected SSRF rejection for {bad_url}: {err_body}"
        );
    }

    // Valid import feed creation
    let (status, import_feed_val) = send_json(
        &app,
        "POST",
        "/api/ical/feeds",
        Some(&admin_auth),
        Some(json!({
            "name": "Airbnb Room W901",
            "direction": "import",
            "room_id": ROOM_A_ID,
            "external_url": "https://ota.example.com/calendar/w901.ics"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "import feed: {import_feed_val}"
    );
    let import_feed_id = import_feed_val["id"].as_i64().unwrap();

    // Sync external .ics payload (one overlapping event + one clean event)
    let import_feed = hotel_app_be::modules::ical::repository::IcalRepository::find_feed_by_id(
        &pool,
        import_feed_id,
    )
    .await
    .unwrap()
    .unwrap();
    let sample_ics = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:airbnb-conflict-1\r\n\
DTSTART;VALUE=DATE:20320711\r\n\
DTEND;VALUE=DATE:20320714\r\n\
SUMMARY:Airbnb Overlapping Stay\r\n\
STATUS:CONFIRMED\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:airbnb-clean-2\r\n\
DTSTART;VALUE=DATE:20320901\r\n\
DTEND;VALUE=DATE:20320903\r\n\
SUMMARY:Airbnb Future Stay\r\n\
STATUS:CONFIRMED\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    let sync_res = hotel_app_be::modules::ical::service::sync_ics_payload(
        &pool,
        Some(ACTOR_ADMIN_ID),
        &import_feed,
        sample_ics,
    )
    .await
    .unwrap();
    assert_eq!(sync_res.events_parsed, 2);
    assert_eq!(sync_res.conflicts_detected, 1);

    // Events & conflicts endpoints
    let (status, events_val) = send_json(
        &app,
        "GET",
        &format!("/api/ical/feeds/{import_feed_id}/events"),
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(events_val.as_array().unwrap().len(), 2);

    let (status, conflicts_val) = send_json(
        &app,
        "GET",
        "/api/ical/conflicts",
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let conflict = conflicts_val
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["feed_id"].as_i64() == Some(import_feed_id))
        .unwrap();
    assert_eq!(conflict["external_uid"].as_str(), Some("airbnb-conflict-1"));
    assert_eq!(conflict["conflict_booking_id"].as_i64(), Some(BOOKING_ID));

    // Staff notification was inserted on conflict
    let notif_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM staff_notifications WHERE kind = 'ical_sync_conflict' AND subject = $1",
    )
    .bind(format!("feed:{import_feed_id}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(notif_count, 1);

    // Deactivating export feed revokes public export URL
    let (status, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/ical/feeds/{export_feed_id}"),
        Some(&admin_auth),
        Some(json!({ "is_active": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send_text(&app, "GET", &export_url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // ------------------------------------------------------------------
    // 2. Waitlist CRUD, Availability Match (minus room_blocks), Notify, Convert
    // ------------------------------------------------------------------
    let (status, wl_created) = send_json(
        &app,
        "POST",
        "/api/waitlist",
        Some(&admin_auth),
        Some(json!({
            "guest_id": GUEST_ID,
            "guest_name": "Waitlist VIP",
            "guest_email": "waitlist@hotel.local",
            "guest_phone": "+60 12-345 6789",
            "room_type_id": ROOM_TYPE_ID,
            "check_in_date": "2032-07-10",
            "check_out_date": "2032-07-12",
            "adults": 2,
            "max_rate": "300.00",
            "priority": 10
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "waitlist create: {wl_created}");
    let wl_id = wl_created["id"].as_i64().unwrap();
    assert_eq!(wl_created["status"].as_str(), Some("waiting"));

    // ROOM_A has BOOKING_ID and ROOM_B has active ROOM_BLOCK_WAITLIST_ID -> 0 available rooms -> no match yet
    let (status, matches_before) = send_json(
        &app,
        "GET",
        "/api/waitlist/matches",
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !matches_before
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"].as_i64() == Some(wl_id)),
        "blocked room must prevent waitlist match: {matches_before}"
    );

    // Release ROOM_BLOCK_WAITLIST_ID -> ROOM_B becomes available -> waitlist entry matches!
    sqlx::query("UPDATE room_blocks SET status = 'released' WHERE id = $1")
        .bind(ROOM_BLOCK_WAITLIST_ID)
        .execute(&pool)
        .await
        .unwrap();

    let (status, matches_after) = send_json(
        &app,
        "GET",
        "/api/waitlist/matches",
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let matched = matches_after
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"].as_i64() == Some(wl_id))
        .expect("released room block should surface waitlist match");
    assert_eq!(matched["available_rooms"].as_i64(), Some(1));

    // Notify & convert
    let (status, wl_notified) = send_json(
        &app,
        "POST",
        &format!("/api/waitlist/{wl_id}/notify"),
        Some(&admin_auth),
        Some(json!({ "notes": "Called guest" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(wl_notified["status"].as_str(), Some("notified"));
    assert!(wl_notified["notified_at"].as_str().is_some());

    let (status, wl_converted) = send_json(
        &app,
        "POST",
        &format!("/api/waitlist/{wl_id}/convert"),
        Some(&admin_auth),
        Some(json!({ "converted_booking_id": BOOKING_ID })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(wl_converted["status"].as_str(), Some("converted"));
    assert_eq!(
        wl_converted["converted_booking_id"].as_i64(),
        Some(BOOKING_ID)
    );

    // ------------------------------------------------------------------
    // 3. Allotments CRUD, Auto-Code, Summary, Atomic Pickup, Release
    // ------------------------------------------------------------------
    let (status, allot_created) = send_json(
        &app,
        "POST",
        "/api/allotments",
        Some(&admin_auth),
        Some(json!({
            "name": "Wave1 Tech Summit",
            "company_id": COMPANY_ID,
            "room_type_id": ROOM_TYPE_ID,
            "start_date": "2032-10-01",
            "end_date": "2032-10-05",
            "rooms_blocked": 3,
            "cutoff_date": "2032-09-25",
            "negotiated_rate": "210.00",
            "contact_name": "Alice Tan",
            "contact_email": "alice@wave1.local"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "allotment create: {allot_created}"
    );
    let allot_id = allot_created["id"].as_i64().unwrap();
    let allot_code = allot_created["allotment_code"].as_str().unwrap();
    assert!(
        allot_code.starts_with("ALLOT-"),
        "expected auto-generated ALLOT-YYYYMMDD-XXXX code, got {allot_code}"
    );
    assert_eq!(allot_created["rooms_picked_up"].as_i64(), Some(0));
    assert_eq!(allot_created["rooms_remaining"].as_i64(), Some(3));

    // Atomic pickup: +2 succeeds, +2 overflows -> 409 Conflict, +1 succeeds
    let (status, allot_p1) = send_json(
        &app,
        "POST",
        &format!("/api/allotments/{allot_id}/pickup"),
        Some(&admin_auth),
        Some(json!({ "delta": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(allot_p1["rooms_picked_up"].as_i64(), Some(2));
    assert_eq!(allot_p1["rooms_remaining"].as_i64(), Some(1));

    let (status, _) = send_json(
        &app,
        "POST",
        &format!("/api/allotments/{allot_id}/pickup"),
        Some(&admin_auth),
        Some(json!({ "delta": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, allot_p2) = send_json(
        &app,
        "POST",
        &format!("/api/allotments/{allot_id}/pickup"),
        Some(&admin_auth),
        Some(json!({ "delta": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(allot_p2["rooms_picked_up"].as_i64(), Some(3));
    assert_eq!(allot_p2["rooms_remaining"].as_i64(), Some(0));

    // Summary
    let (status, summary) = send_json(
        &app,
        "GET",
        "/api/allotments/summary",
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(summary["active_allotments"].as_i64().unwrap() >= 1);

    // Release
    let (status, allot_released) = send_json(
        &app,
        "POST",
        &format!("/api/allotments/{allot_id}/release"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(allot_released["status"].as_str(), Some("released"));

    // ------------------------------------------------------------------
    // 4. Communications SMS Config, SSRF Guard, Send/Test, Deliveries & Template
    // ------------------------------------------------------------------
    let (status, sms_cfg) = send_json(
        &app,
        "GET",
        "/api/communications/sms/config",
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sms_cfg["provider"].as_str(), Some("disabled"));

    // SSRF guard on sms_webhook_url
    for bad_hook in [
        "http://127.0.0.1:9999/sms",
        "https://169.254.169.254/latest/meta-data",
        "https://10.0.0.2/sms",
        "http://hooks.example.com/sms",
    ] {
        let (status, _) = send_json(
            &app,
            "PUT",
            "/api/communications/sms/config",
            Some(&admin_auth),
            Some(json!({
                "provider": "webhook",
                "webhook_url": bad_hook
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "expected SMS SSRF rejection for {bad_hook}"
        );
    }

    // Valid webhook URL config update then switch back to disabled to test send/test recording
    let (status, sms_cfg_updated) = send_json(
        &app,
        "PUT",
        "/api/communications/sms/config",
        Some(&admin_auth),
        Some(json!({
            "provider": "webhook",
            "webhook_url": "https://hooks.example.com/sms"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sms_cfg_updated["provider"].as_str(), Some("webhook"));

    let (status, _) = send_json(
        &app,
        "PUT",
        "/api/communications/sms/config",
        Some(&admin_auth),
        Some(json!({ "provider": "disabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, sms_sent) = send_json(
        &app,
        "POST",
        "/api/communications/sms/send",
        Some(&admin_auth),
        Some(json!({
            "recipient_phone": "+60123456789",
            "message_body": "Your room is ready!",
            "template_code": "room_assigned",
            "guest_id": GUEST_ID,
            "booking_id": BOOKING_ID
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "sms send: {sms_sent}");
    assert_eq!(sms_sent["status"].as_str(), Some("skipped"));
    assert_eq!(sms_sent["recipient_masked"].as_str(), Some("+60••••6789"));

    let (status, sms_test) = send_json(
        &app,
        "POST",
        "/api/communications/sms/test",
        Some(&admin_auth),
        Some(json!({ "recipient_phone": "+60123456789" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(sms_test["template_code"].as_str(), Some("sms_test"));

    let (status, deliveries) = send_json(
        &app,
        "GET",
        "/api/communications/sms/deliveries",
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(deliveries["total"].as_i64().unwrap() >= 2);

    // post_stay_review 4-locale template test-send rendering
    for tag in ["en", "ms", "zh", "zh-TW"] {
        let locale = hotel_app_be::core::i18n::Locale::parse(tag).unwrap();
        let (subj, html, text) =
            hotel_app_be::modules::communications::transactional_templates::render_transactional_for_test_send(
                &pool,
                "post_stay_review",
                locale,
            )
            .await
            .unwrap();
        assert!(!subj.is_empty(), "empty subject for {tag}");
        assert!(
            html.contains(&format!("lang=\"{tag}\"")),
            "missing lang={tag}"
        );
        assert!(!text.is_empty(), "empty text for {tag}");
    }

    // Verify audit logs written for mutations
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM audit_logs WHERE user_id = $1 AND action IN (
            'ical_feed.created', 'ical_feed.synced', 'ical_feed.updated',
            'waitlist.created', 'waitlist.notified', 'waitlist.converted',
            'allotment.created', 'allotment.pickup', 'allotment.released',
            'sms_config.updated', 'sms.sent', 'sms.test_sent'
        )",
    )
    .bind(ACTOR_ADMIN_ID)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        audit_count >= 12,
        "expected >= 12 audit rows for Wave 1 mutations, got {audit_count}"
    );

    // Clean delete checks
    let (status, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/waitlist/{wl_id}"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/allotments/{allot_id}"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/ical/feeds/{import_feed_id}"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    cleanup(&pool).await;
}
