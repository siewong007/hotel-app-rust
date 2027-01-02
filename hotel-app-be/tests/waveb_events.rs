//! Live-PostgreSQL integration tests for Wave B Event & Banquet Management
//! (`modules/events/`).
//!
//! Exercises full Axum routing, JWT + RBAC permissions (including dual-permission
//! `bookings:update` + `ledgers:create` on ledger posting), input sanitization,
//! advisory-locked `tstzrange` overlap detection, transactional line-item
//! recalculation, run-sheet task `completed_at` lifecycle, BEO aggregation,
//! idempotent `fnb_banquet` ledger posting, `audit_logs`, and the public
//! `/api/guest-portal/events` feed. Skips cleanly when `DATABASE_URL` is unset.

#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use chrono::{Duration, Utc};
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;

const TEST_JWT_SECRET: &str = "hotel-app-be-waveb-events-secret-32chars";
const ACTOR_ADMIN_ID: i64 = 994_001;
const ACTOR_READONLY_ID: i64 = 994_002;
const ACTOR_BOOKING_ONLY_ID: i64 = 994_003;
const ACTOR_NOBODY_ID: i64 = 994_004;
const GUEST_ID: i64 = 994_101;
const COMPANY_ID: i64 = 994_201;
const ROOM_TYPE_ID: i64 = 994_301;
const ALLOTMENT_ID: i64 = 994_401;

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
        username: format!("waveb_events_actor_{user_id}"),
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
        .nest("/api", hotel_app_be::modules::events::routes::routes())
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

async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => url,
        _ => {
            eprintln!("Skipping waveb_events test because DATABASE_URL is not set");
            return None;
        }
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
    .bind(format!("waveb_events_actor_{actor_id}"))
    .bind(format!("waveb-events-{actor_id}@hotel.local"))
    .bind(format!("WaveB Events Actor {actor_id}"))
    .execute(pool)
    .await
    .unwrap();

    let role_name = format!("waveb_events_role_{actor_id}");
    sqlx::query(
        "INSERT INTO roles (name, display_name, description, is_system_role, priority)
         VALUES ($1, $1, 'waveb events test role', false, 50)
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
    let _ = sqlx::query(
        "DELETE FROM hotel_events WHERE created_by IN ($1, $2, $3, $4) OR company_id = $5",
    )
    .bind(ACTOR_ADMIN_ID)
    .bind(ACTOR_READONLY_ID)
    .bind(ACTOR_BOOKING_ONLY_ID)
    .bind(ACTOR_NOBODY_ID)
    .bind(COMPANY_ID)
    .execute(pool)
    .await;
    let _ = sqlx::query("DELETE FROM event_venues WHERE created_by = $1 OR code LIKE 'WBE-%'")
        .bind(ACTOR_ADMIN_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM customer_ledgers WHERE created_by = $1")
        .bind(ACTOR_ADMIN_ID)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_allotments WHERE id = $1 OR room_type_id = $2")
        .bind(ALLOTMENT_ID)
        .bind(ROOM_TYPE_ID)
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
    let _ = sqlx::query("DELETE FROM audit_logs WHERE user_id IN ($1, $2, $3, $4)")
        .bind(ACTOR_ADMIN_ID)
        .bind(ACTOR_READONLY_ID)
        .bind(ACTOR_BOOKING_ONLY_ID)
        .bind(ACTOR_NOBODY_ID)
        .execute(pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

async fn seed_fixtures(pool: &PgPool) {
    cleanup(pool).await;

    seed_actor_with_perms(
        pool,
        ACTOR_ADMIN_ID,
        &[
            "bookings:read",
            "bookings:create",
            "bookings:update",
            "bookings:manage",
            "ledgers:create",
        ],
    )
    .await;
    seed_actor_with_perms(pool, ACTOR_READONLY_ID, &["bookings:read"]).await;
    seed_actor_with_perms(
        pool,
        ACTOR_BOOKING_ONLY_ID,
        &["bookings:read", "bookings:create", "bookings:update"],
    )
    .await;
    seed_actor_with_perms(pool, ACTOR_NOBODY_ID, &[]).await;
    hotel_app_be::core::rbac_cache::clear_all();

    sqlx::query(
        "INSERT INTO guests (id, nick_name, first_name, last_name, email, phone, tourism_type)
         OVERRIDING SYSTEM VALUE VALUES ($1, 'WaveB Event Guest', 'Elena', 'Rostova', 'elena@waveb.local', '+60123334444', 'local')
         ON CONFLICT (id) DO UPDATE SET email = EXCLUDED.email",
    )
    .bind(GUEST_ID)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO companies (id, company_name, registration_number, contact_person, contact_email, contact_phone, payment_terms_days, is_active)
         OVERRIDING SYSTEM VALUE VALUES ($1, 'Apex Conferences Sdn Bhd', 'REG-2026-994', 'Marcus Lim', 'billing@apexconf.local', '+60388887777', 14, true)
         ON CONFLICT (id) DO UPDATE SET company_name = EXCLUDED.company_name",
    )
    .bind(COMPANY_ID)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO room_types (id, code, name, base_price, max_occupancy, keycard_deposit_amount, service_charge_percentage, is_active)
         OVERRIDING SYSTEM VALUE VALUES ($1, 'WBEVNT', 'WaveB Event Suite', 350.00, 2, 0, 0, true)
         ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name",
    )
    .bind(ROOM_TYPE_ID)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO room_allotments (
            id, allotment_code, name, company_id, room_type_id,
            start_date, end_date, rooms_blocked, rooms_picked_up, cutoff_date, status
         ) OVERRIDING SYSTEM VALUE VALUES (
            $1, 'ALLOT-WBE-01', 'Apex Summit Block', $2, $3,
            '2032-09-10', '2032-09-14', 25, 10, '2032-09-01', 'active'
         ) ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name",
    )
    .bind(ALLOTMENT_ID)
    .bind(COMPANY_ID)
    .bind(ROOM_TYPE_ID)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn waveb_events_end_to_end() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    seed_fixtures(&pool).await;
    let app = build_test_router(pool.clone());

    let admin_auth = bearer_for(ACTOR_ADMIN_ID);
    let readonly_auth = bearer_for(ACTOR_READONLY_ID);
    let booking_only_auth = bearer_for(ACTOR_BOOKING_ONLY_ID);
    let nobody_auth = bearer_for(ACTOR_NOBODY_ID);

    // 1. Auth & RBAC checks
    let (status, _) = send_json(&app, "GET", "/api/events/venues", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = send_json(&app, "GET", "/api/events/venues", Some(&nobody_auth), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = send_json(
        &app,
        "POST",
        "/api/events/venues",
        Some(&readonly_auth),
        Some(json!({ "code": "WBE-NO", "name": "Nope", "venue_type": "ballroom" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 2. Venues CRUD + Sanitizer + duplicate + referenced-delete guard
    let (status, venue_a) = send_json(
        &app,
        "POST",
        "/api/events/venues",
        Some(&admin_auth),
        Some(json!({
            "code": "wbe-ballroom-a",
            "name": "  Grand\r\nBallroom A  ",
            "venue_type": "ballroom",
            "floor": "Level 3",
            "location": "East Wing",
            "area_sqm": 650.5,
            "capacities_json": { "theater": 500, "banquet": 320, "classroom": 220 },
            "hourly_rate": 450.00,
            "half_day_rate": 1600.00,
            "full_day_rate": 2800.00,
            "amenities_json": ["stage", "4k_projector", "sound_system"],
            "notes": "<script>alert(1)</script>Main ballroom"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "create venue: {venue_a}");
    let venue_a_id = venue_a["id"].as_i64().unwrap();
    assert_eq!(venue_a["code"], "WBE-BALLROOM-A");
    assert_eq!(venue_a["name"], "GrandBallroom A");
    assert!(!venue_a["notes"].as_str().unwrap().contains("<script>"));

    // Duplicate venue code -> 409
    let (status, _) = send_json(
        &app,
        "POST",
        "/api/events/venues",
        Some(&admin_auth),
        Some(json!({
            "code": "WBE-BALLROOM-A",
            "name": "Duplicate",
            "venue_type": "ballroom"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, venue_b) = send_json(
        &app,
        "POST",
        "/api/events/venues",
        Some(&admin_auth),
        Some(json!({
            "code": "WBE-BOARD-1",
            "name": "Executive Boardroom",
            "venue_type": "boardroom",
            "location": "Level 2",
            "capacities_json": { "boardroom": 24 }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let venue_b_id = venue_b["id"].as_i64().unwrap();

    // Scratch venue that can be deleted
    let (status, venue_temp) = send_json(
        &app,
        "POST",
        "/api/events/venues",
        Some(&admin_auth),
        Some(json!({
            "code": "WBE-TEMP",
            "name": "Temporary Space",
            "venue_type": "other"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let venue_temp_id = venue_temp["id"].as_i64().unwrap();
    let (status, del_res) = send_json(
        &app,
        "DELETE",
        &format!("/api/events/venues/{venue_temp_id}"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "delete unreferenced venue: {del_res}"
    );

    // 3. Create Event + Foreign Key Validation + EVT-YYYYMMDD-XXXX code
    let base_start = Utc::now() + Duration::days(10);
    let base_end = base_start + Duration::hours(2);

    // Invalid allotment_id -> 400
    let (status, _) = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Bad Allotment",
            "event_type": "conference",
            "venue_id": venue_a_id,
            "start_at": base_start,
            "end_at": base_end,
            "allotment_id": 999_999_999
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, event_a) = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Apex Annual Gala",
            "event_type": "banquet",
            "venue_id": venue_a_id,
            "start_at": base_start,
            "end_at": base_end,
            "setup_minutes": 30,
            "teardown_minutes": 30,
            "expected_attendees": 250,
            "guaranteed_attendees": 220,
            "setup_style": "banquet",
            "status": "confirmed",
            "organizer_name": "Marcus Lim",
            "organizer_email": "MARCUS@APEXCONF.LOCAL",
            "organizer_phone": "+60 12-345 6789",
            "company_id": COMPANY_ID,
            "guest_id": GUEST_ID,
            "allotment_id": ALLOTMENT_ID,
            "venue_fee": 2000.00,
            "deposit_amount": 1000.00,
            "is_public_guest_event": true,
            "public_description": "Annual gala dinner in the Grand Ballroom.",
            "av_notes": "Dual wireless mics and stage lighting",
            "dietary_notes": "15 vegetarian, 10 halal"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "create event_a: {event_a}");
    let event_a_id = event_a["id"].as_i64().unwrap();
    let event_a_code = event_a["event_code"].as_str().unwrap().to_string();
    assert!(event_a_code.starts_with("EVT-"));
    assert_eq!(event_a["organizer_email"], "marcus@apexconf.local");
    assert_eq!(event_a["allotment_code"], "ALLOT-WBE-01");
    assert_eq!(event_a["total_amount"], "2000.00");

    // Delete referenced venue must be refused (409)
    let (status, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/events/venues/{venue_a_id}"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // 4. Overlap Engine Tests (setup/teardown buffer + status transitions)
    // Teardown buffer extends to base_end + 30m; starting at base_end + 15m overlaps -> 409
    let (status, _) = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Overlapping Teardown",
            "event_type": "meeting",
            "venue_id": venue_a_id,
            "start_at": base_end + Duration::minutes(15),
            "end_at": base_end + Duration::hours(2),
            "status": "confirmed"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Setup buffer starts at base_start - 30m; ending at base_start - 15m overlaps -> 409
    let (status, _) = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Overlapping Setup",
            "event_type": "meeting",
            "venue_id": venue_a_id,
            "start_at": base_start - Duration::hours(1),
            "end_at": base_start - Duration::minutes(15),
            "status": "tentative"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Inquiry during the same slot succeeds, then promoting to 'confirmed' hits 409
    let (status, inq_ev) = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Inquiry Event",
            "event_type": "seminar",
            "venue_id": venue_a_id,
            "start_at": base_start + Duration::minutes(30),
            "end_at": base_end,
            "status": "inquiry"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let inq_id = inq_ev["id"].as_i64().unwrap();

    let (status, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/events/{inq_id}"),
        Some(&admin_auth),
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Adjacent event starting right at base_end + 30m (half-open '[)') succeeds!
    let (status, event_adj) = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Afternoon Workshop",
            "event_type": "seminar",
            "venue_id": venue_a_id,
            "start_at": base_end + Duration::minutes(30),
            "end_at": base_end + Duration::hours(2),
            "setup_minutes": 0,
            "teardown_minutes": 0,
            "status": "confirmed",
            "venue_fee": 500.00
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "adjacent event: {event_adj}");
    let event_adj_id = event_adj["id"].as_i64().unwrap();

    // Moving adjacent event earlier into event_a's teardown -> 409
    let (status, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/events/{event_adj_id}"),
        Some(&admin_auth),
        Some(json!({ "setup_minutes": 15 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Same time slot on venue_b succeeds
    let (status, event_b) = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Board Briefing",
            "event_type": "meeting",
            "venue_id": venue_b_id,
            "start_at": base_start,
            "end_at": base_end,
            "status": "in_progress",
            "is_public_guest_event": true,
            "public_description": "Should appear in guest portal.",
            "venue_fee": 300.00
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let event_b_id = event_b["id"].as_i64().unwrap();

    // Past public event (must NOT appear in guest portal)
    let (status, _) = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Past Gala",
            "event_type": "banquet",
            "venue_id": venue_b_id,
            "start_at": Utc::now() - Duration::hours(5),
            "end_at": Utc::now() - Duration::hours(1),
            "status": "confirmed",
            "is_public_guest_event": true,
            "public_description": "Already ended"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 5. Line Items & Transactional Recalculation
    let (status, li_1) = send_json(
        &app,
        "POST",
        &format!("/api/events/{event_a_id}/line-items"),
        Some(&admin_auth),
        Some(json!({
            "category": "catering",
            "description": "3-Course Gala Dinner",
            "quantity": 100,
            "unit_price": 80.00,
            "tax_amount": 480.00,
            "sort_order": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "create line item 1: {li_1}");
    assert_eq!(li_1["total_price"], "8000.00");

    let (status, li_2) = send_json(
        &app,
        "POST",
        &format!("/api/events/{event_a_id}/line-items"),
        Some(&admin_auth),
        Some(json!({
            "category": "av_equipment",
            "description": "LED Wall Package",
            "quantity": 1,
            "unit_price": 500.00,
            "tax_amount": 30.00,
            "sort_order": 2
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let li_2_id = li_2["id"].as_i64().unwrap();

    let (status, ev_after_add) = send_json(
        &app,
        "GET",
        &format!("/api/events/{event_a_id}"),
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ev_after_add["venue_fee"], "2000.00");
    assert_eq!(ev_after_add["packages_total"], "8500.00");
    assert_eq!(ev_after_add["tax_amount"], "510.00");
    assert_eq!(ev_after_add["total_amount"], "11010.00");

    // Update line item 2 -> 2 x 500 = 1000, tax 60
    let (status, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/events/{event_a_id}/line-items/{li_2_id}"),
        Some(&admin_auth),
        Some(json!({ "quantity": 2, "tax_amount": 60.00 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, ev_after_upd) = send_json(
        &app,
        "GET",
        &format!("/api/events/{event_a_id}"),
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(ev_after_upd["packages_total"], "9000.00");
    assert_eq!(ev_after_upd["tax_amount"], "540.00");
    assert_eq!(ev_after_upd["total_amount"], "11540.00");

    // Delete line item 2 -> back to 8000 + 480 + 2000 = 10480
    let (status, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/events/{event_a_id}/line-items/{li_2_id}"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, ev_after_del) = send_json(
        &app,
        "GET",
        &format!("/api/events/{event_a_id}"),
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(ev_after_del["packages_total"], "8000.00");
    assert_eq!(ev_after_del["tax_amount"], "480.00");
    assert_eq!(ev_after_del["total_amount"], "10480.00");

    // 6. Run-Sheet Tasks & completed_at lifecycle
    let (status, task_later) = send_json(
        &app,
        "POST",
        &format!("/api/events/{event_a_id}/tasks"),
        Some(&admin_auth),
        Some(json!({
            "title": "Plating & Service Cue",
            "department": "kitchen",
            "due_at": base_start + Duration::minutes(45),
            "assigned_to": ACTOR_ADMIN_ID
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let task_later_id = task_later["id"].as_i64().unwrap();
    assert!(task_later["completed_at"].is_null());

    let (status, task_earlier) = send_json(
        &app,
        "POST",
        &format!("/api/events/{event_a_id}/tasks"),
        Some(&admin_auth),
        Some(json!({
            "title": "Soundcheck Wireless Mics",
            "department": "av",
            "due_at": base_start - Duration::minutes(20)
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let task_earlier_id = task_earlier["id"].as_i64().unwrap();

    // Mark completed -> completed_at auto-set
    let (status, task_done) = send_json(
        &app,
        "PATCH",
        &format!("/api/events/{event_a_id}/tasks/{task_earlier_id}"),
        Some(&admin_auth),
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(task_done["completed_at"].is_string());

    // Reopen -> completed_at cleared
    let (status, task_reopened) = send_json(
        &app,
        "PATCH",
        &format!("/api/events/{event_a_id}/tasks/{task_earlier_id}"),
        Some(&admin_auth),
        Some(json!({ "status": "in_progress" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(task_reopened["completed_at"].is_null());

    // Mark completed again for BEO
    let (status, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/events/{event_a_id}/tasks/{task_earlier_id}"),
        Some(&admin_auth),
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 7. BEO & Summary
    let (status, summary) = send_json(
        &app,
        "GET",
        "/api/events/summary",
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "summary: {summary}");
    assert!(summary["confirmed_events"].as_i64().unwrap() >= 3);
    assert!(summary["active_venues"].as_i64().unwrap() >= 2);

    let (status, beo) = send_json(
        &app,
        "GET",
        &format!("/api/events/{event_a_id}/beo"),
        Some(&readonly_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "beo: {beo}");
    assert_eq!(beo["event"]["event_code"], event_a_code);
    assert_eq!(beo["venue"]["capacities_json"]["banquet"], 320);
    assert_eq!(beo["company"]["company_name"], "Apex Conferences Sdn Bhd");
    assert_eq!(beo["guest"]["nick_name"], "WaveB Event Guest");
    assert_eq!(beo["allotment"]["allotment_code"], "ALLOT-WBE-01");
    assert_eq!(
        beo["notes"]["av_notes"],
        "Dual wireless mics and stage lighting"
    );
    assert_eq!(beo["notes"]["dietary_notes"], "15 vegetarian, 10 halal");
    assert_eq!(beo["totals"]["total_amount"], "10480.00");
    assert_eq!(beo["line_items_by_category"][0]["category"], "catering");
    // Chronological task order: task_earlier (base_start - 20m) before task_later (base_start + 45m)
    assert_eq!(beo["tasks"][0]["id"], task_earlier_id);
    assert_eq!(beo["tasks"][1]["id"], task_later_id);

    // 8. Ledger Posting (Dual permission: bookings:update + ledgers:create) & Idempotency
    let (status, _) = send_json(
        &app,
        "POST",
        &format!("/api/events/{event_a_id}/post-to-ledger"),
        Some(&booking_only_auth),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "bookings:update alone must not post to ledger without ledgers:create"
    );

    let (status, ledger_res1) = send_json(
        &app,
        "POST",
        &format!("/api/events/{event_a_id}/post-to-ledger"),
        Some(&admin_auth),
        Some(json!({ "folio_type": "city_ledger" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "first ledger post: {ledger_res1}");
    let ledger_id = ledger_res1["ledger_id"].as_i64().unwrap();
    assert_eq!(ledger_res1["already_posted"], false);
    assert_eq!(ledger_res1["post_type"], "fnb_banquet");
    assert_eq!(ledger_res1["expense_type"], "conference");
    assert_eq!(ledger_res1["department_code"], "FNB");
    assert_eq!(ledger_res1["folio_type"], "city_ledger");
    assert_eq!(ledger_res1["reference_number"], event_a_code);
    assert_eq!(ledger_res1["amount"], "10480.00");

    // Second post -> idempotent, no duplicate customer_ledgers row!
    let (status, ledger_res2) = send_json(
        &app,
        "POST",
        &format!("/api/events/{event_a_id}/post-to-ledger"),
        Some(&admin_auth),
        Some(json!({ "folio_type": "master_folio" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "repeat ledger post: {ledger_res2}");
    assert_eq!(ledger_res2["already_posted"], true);
    assert_eq!(ledger_res2["ledger_id"], ledger_id);

    let ledger_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM customer_ledgers WHERE reference_number = $1")
            .bind(&event_a_code)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ledger_count, 1);

    // Master folio posting on event_b
    let (status, ledger_b) = send_json(
        &app,
        "POST",
        &format!("/api/events/{event_b_id}/post-to-ledger"),
        Some(&admin_auth),
        Some(json!({ "folio_type": "master_folio" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ledger_b["folio_type"], "master_folio");
    assert_eq!(ledger_b["already_posted"], false);

    // Posted event cannot be deleted -> 409
    let (status, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/events/{event_a_id}"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // 9. Public Guest Portal Events Feed (no auth!)
    let (status, public_feed) =
        send_json(&app, "GET", "/api/guest-portal/events", None, None).await;
    assert_eq!(status, StatusCode::OK, "public feed: {public_feed}");
    let items = public_feed.as_array().unwrap();
    let gala = items
        .iter()
        .find(|e| e["event_code"] == event_a_code)
        .expect("public confirmed future event must appear");
    assert!(items.iter().any(|e| e["title"] == "Board Briefing"));
    assert!(!items.iter().any(|e| e["title"] == "Past Gala"));
    assert!(!items.iter().any(|e| e["title"] == "Inquiry Event"));
    assert!(!items.iter().any(|e| e["title"] == "Afternoon Workshop"));
    // Verify ONLY sanitized public fields exist on public feed objects
    let obj = gala.as_object().unwrap();
    assert_eq!(obj.len(), 8);
    assert!(obj.get("internal_notes").is_none());
    assert!(obj.get("organizer_email").is_none());
    assert!(obj.get("total_amount").is_none());

    // 10. Audit log coverage check
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE user_id = $1 AND action IN ('event_venue.created', 'event.created', 'event_line_item.created', 'event_task.created', 'event.posted_to_ledger')",
    )
    .bind(ACTOR_ADMIN_ID)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        audit_count >= 5,
        "expected >= 5 audit entries, got {audit_count}"
    );

    // 11. Marking venue inactive rejects new events on it
    let (status, venue_inactive) = send_json(
        &app,
        "PATCH",
        &format!("/api/events/venues/{venue_b_id}"),
        Some(&admin_auth),
        Some(json!({ "status": "inactive" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(venue_inactive["status"], "inactive");

    let (status, _) = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Should Reject Inactive Venue",
            "event_type": "meeting",
            "venue_id": venue_b_id,
            "start_at": base_start + Duration::days(30),
            "end_at": base_start + Duration::days(30) + Duration::hours(1)
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    cleanup(&pool).await;
}

#[tokio::test]
async fn waveb_events_concurrent_overlap_is_serialized_by_advisory_lock() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    seed_fixtures(&pool).await;
    let app = build_test_router(pool.clone());
    let admin_auth = bearer_for(ACTOR_ADMIN_ID);

    let (status, venue) = send_json(
        &app,
        "POST",
        "/api/events/venues",
        Some(&admin_auth),
        Some(json!({
            "code": "WBE-RACE-1",
            "name": "Concurrent Test Hall",
            "venue_type": "conference_room"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let venue_id = venue["id"].as_i64().unwrap();

    let start = Utc::now() + Duration::days(20);
    let end = start + Duration::hours(3);

    let req1 = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Concurrent A",
            "event_type": "conference",
            "venue_id": venue_id,
            "start_at": start,
            "end_at": end,
            "status": "confirmed"
        })),
    );
    let req2 = send_json(
        &app,
        "POST",
        "/api/events",
        Some(&admin_auth),
        Some(json!({
            "title": "Concurrent B",
            "event_type": "conference",
            "venue_id": venue_id,
            "start_at": start + Duration::minutes(30),
            "end_at": end + Duration::minutes(30),
            "status": "tentative"
        })),
    );

    let ((s1, b1), (s2, b2)) = tokio::join!(req1, req2);
    let mut statuses = vec![s1, s2];
    statuses.sort_by_key(|s| s.as_u16());
    assert_eq!(
        statuses,
        vec![StatusCode::CREATED, StatusCode::CONFLICT],
        "expected exactly one 201 and one 409, got ({s1}: {b1}, {s2}: {b2})"
    );

    cleanup(&pool).await;
}
