//! Live-PostgreSQL integration suite for Wave 1 Core Backend Hardening:
//! 1. Rooms: in-stay room change proration + date-bounded `room_blocks` CRUD & availability filtering
//! 2. Housekeeping: aligned task types, `checklist_json`/`items_used`, `DELETE`, supervisor `/inspect`
//! 3. Rates: `blackout_dates` full CRUD round-trip + per-date `rate_plan_restrictions` & quote enforcement
//! 4. Night Audit: sanitized notes & error propagation, `force` guard (`settings:manage` + non-empty reason),
//!    `/preflight`, and configurable auto no-show sweep
//! 5. gRPC & Platform: Postgres-backed multi-replica `IdempotencyCache`, `platform::service` summary/backup probes

#![allow(clippy::unwrap_used)]

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use chrono::{Duration, NaiveDate, Utc};
use hotel_app_be::AuthService;
use hotel_app_be::core::db::hotel_today;
use hotel_app_be::grpc::idempotency::IdempotencyCache;
use hotel_app_be::modules::platform::service::{build_health, build_summary};
use hotel_app_be::routes;
use prost::Message;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use tonic::{Code, Response as TonicResponse};
use tower::ServiceExt;

const TEST_JWT_SECRET: &str = "wave1-core-hardening-jwt-secret-32chars-minimum";
const PEER_ADDR: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 45_100);

fn serial_lock() -> Arc<tokio::sync::Mutex<()>> {
    static LOCK: OnceLock<Arc<tokio::sync::Mutex<()>>> = OnceLock::new();
    LOCK.get_or_init(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

fn ensure_test_config() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let _ = AuthService::init_jwt_secret(TEST_JWT_SECRET);
        // SAFETY: initialized once under OnceLock before tests inspect config.
        unsafe {
            if std::env::var("JWT_SECRET").is_err() {
                std::env::set_var("JWT_SECRET", TEST_JWT_SECRET);
            }
            std::env::set_var("SETTINGS_CACHE_TTL_SECS", "0");
            std::env::set_var("ALLOWED_ORIGINS", "https://app.hotel.test");
            std::env::set_var("SKIP_EMAIL_VERIFICATION", "false");
        }
        let _ = hotel_app_be::core::config::init_from_env();
    });
}

async fn setup_pg() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        eprintln!("Skipping PostgreSQL wave1_core_hardening tests because DATABASE_URL is not set");
        return None;
    };
    ensure_test_config();
    let guard = serial_lock().lock_owned().await;
    let pool = PgPoolOptions::new()
        .max_connections(6)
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

fn uniq_tag() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = Utc::now()
        .timestamp_nanos_opt()
        .unwrap_or_default()
        .unsigned_abs();
    format!("w1ch_{ts:x}_{n}")
}

async fn seed_staff_actor(pool: &PgPool, tag: &str, perms: &[&str]) -> (i64, String, i64) {
    let username = format!("staff_{tag}");
    let email = format!("{username}@hotel.test");
    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'Wave1 Test Staff', 'staff', true, true) RETURNING id",
    )
    .bind(&username)
    .bind(&email)
    .fetch_one(pool)
    .await
    .expect("insert staff user");

    let role_name = format!("w1_role_{tag}");
    let role_id: i64 = sqlx::query_scalar(
        "INSERT INTO roles (name, display_name, description, priority) \
         VALUES ($1, $1, 'Wave 1 test role', 60) RETURNING id",
    )
    .bind(&role_name)
    .fetch_one(pool)
    .await
    .expect("insert role");

    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2)")
        .bind(user_id)
        .bind(role_id)
        .execute(pool)
        .await
        .expect("assign role");

    for perm in perms {
        let updated = sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id) \
             SELECT $1, id FROM permissions WHERE name = $2 \
             ON CONFLICT (role_id, permission_id) DO NOTHING",
        )
        .bind(role_id)
        .bind(*perm)
        .execute(pool)
        .await
        .expect("grant canonical permission");
        assert_eq!(
            updated.rows_affected(),
            1,
            "canonical permission '{perm}' must exist in seed.sql"
        );
    }

    hotel_app_be::core::rbac_cache::clear_all();

    let refresh_token = AuthService::generate_refresh_token();
    let sid = AuthService::store_refresh_token(
        pool,
        user_id,
        &refresh_token,
        1,
        Some("127.0.0.1"),
        Some("wave1-test"),
        None,
    )
    .await
    .expect("store refresh token");
    let jwt = AuthService::generate_session_jwt(user_id, username, vec![role_name], sid)
        .expect("generate session jwt");

    (user_id, jwt, role_id)
}

async fn cleanup_actor(pool: &PgPool, user_id: i64, role_id: i64) {
    let _ = sqlx::query("DELETE FROM audit_logs WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM user_sessions WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(role_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM roles WHERE id = $1")
        .bind(role_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

async fn http_json(
    app: &Router,
    method: &str,
    uri: &str,
    bearer: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {bearer}"));
    let payload = match body {
        Some(v) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            serde_json::to_vec(&v).unwrap()
        }
        None => Vec::new(),
    };
    let mut req = builder.body(Body::from(payload)).unwrap();
    req.extensions_mut().insert(ConnectInfo(PEER_ADDR));
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let val = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes).to_string() }));
    (status, val)
}

async fn seed_room_type_and_room(
    pool: &PgPool,
    tag: &str,
    room_suffix: &str,
    status: &str,
) -> (i64, i64) {
    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (name, code, base_price, max_occupancy, is_active) \
         VALUES ($1, $2, 150.00, 2, true) RETURNING id",
    )
    .bind(format!("Type {tag} {room_suffix}"))
    .bind(format!(
        "T{}{}",
        &tag[tag.len().saturating_sub(6)..],
        room_suffix
    ))
    .fetch_one(pool)
    .await
    .expect("insert room type");

    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) \
         VALUES ($1, $2, $3, true) RETURNING id",
    )
    .bind(format!(
        "W1-{}-{room_suffix}",
        &tag[tag.len().saturating_sub(6)..]
    ))
    .bind(rt_id)
    .bind(status)
    .fetch_one(pool)
    .await
    .expect("insert room");

    (rt_id, room_id)
}

#[tokio::test]
async fn rooms_proration_and_room_blocks_crud_and_availability() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let (user_id, jwt, role_id) = seed_staff_actor(
        &pool,
        &tag,
        &["rooms:read", "rooms:update", "bookings:update"],
    )
    .await;
    let app = routes::create_router(pool.clone());

    let (rt_id, room_a) = seed_room_type_and_room(&pool, &tag, "A", "occupied").await;
    let room_b: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) \
         VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(format!("W1-{}-B", &tag[tag.len().saturating_sub(6)..]))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let room_c: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) \
         VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(format!("W1-{}-C", &tag[tag.len().saturating_sub(6)..]))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, email, first_name, last_name) \
         VALUES ($1, $2, 'Prorate', 'Guest') RETURNING id",
    )
    .bind(format!("Guest_{tag}"))
    .bind(format!("guest_{tag}@hotel.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let today = hotel_today(&pool).await.unwrap();
    let yesterday = today - Duration::days(1);
    let tomorrow = today + Duration::days(1);
    let checkout = today + Duration::days(2);
    let daily = json!({
        yesterday.format("%Y-%m-%d").to_string(): 120.0,
        today.format("%Y-%m-%d").to_string(): 150.0,
        tomorrow.format("%Y-%m-%d").to_string(): 150.0,
    });

    let booking_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
         room_rate, subtotal, total_amount, daily_rates, status, payment_status, created_by) \
         VALUES ($1, $2, $3, $4, $5, 150.00, 420.00, 420.00, $6, 'checked_in', 'unpaid', $7) \
         RETURNING id",
    )
    .bind(format!("BK-{tag}"))
    .bind(guest_id)
    .bind(room_a)
    .bind(yesterday)
    .bind(checkout)
    .bind(daily)
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 1. In-stay room change with rate override must preserve yesterday's 120.00 and reprice today+tomorrow at 220.00
    let (st, _) = http_json(
        &app,
        "POST",
        &format!("/api/rooms/{room_a}/execute-change"),
        &jwt,
        Some(json!({
            "target_room_id": room_b,
            "room_rate_override": 220.0,
            "reason": "Upgrade with prorated rate"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (subtotal, total_amount, updated_daily): (String, String, Value) = sqlx::query_as(
        "SELECT subtotal::text, total_amount::text, daily_rates FROM bookings WHERE id = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(subtotal, "560.00");
    assert_eq!(total_amount, "560.00");
    assert_eq!(
        updated_daily[yesterday.format("%Y-%m-%d").to_string()],
        120.0
    );
    assert_eq!(updated_daily[today.format("%Y-%m-%d").to_string()], 220.0);
    assert_eq!(
        updated_daily[tomorrow.format("%Y-%m-%d").to_string()],
        220.0
    );

    // 2. room_blocks CRUD + overlap conflict + availability enforcement
    // Overlapping an active booking on room_b must return 409 Conflict
    let (st_conflict, _) = http_json(
        &app,
        "POST",
        "/api/rooms/blocks",
        &jwt,
        Some(json!({
            "room_id": room_b,
            "block_type": "out_of_order",
            "start_date": today.format("%Y-%m-%d").to_string(),
            "end_date": tomorrow.format("%Y-%m-%d").to_string(),
            "reason": "Plumbing repair"
        })),
    )
    .await;
    assert_eq!(st_conflict, StatusCode::CONFLICT);

    // Block room_c for [today, tomorrow] with HTML in reason (must sanitize)
    let (st_create, block_val) = http_json(
        &app,
        "POST",
        "/api/rooms/blocks",
        &jwt,
        Some(json!({
            "room_id": room_c,
            "block_type": "out_of_service",
            "start_date": today.format("%Y-%m-%d").to_string(),
            "end_date": tomorrow.format("%Y-%m-%d").to_string(),
            "reason": "<b>AC</b> <script>alert(1)</script>maintenance"
        })),
    )
    .await;
    assert_eq!(st_create, StatusCode::OK);
    let block_id = block_val["id"].as_i64().unwrap();
    assert_eq!(block_val["status"], "active");
    assert!(!block_val["reason"].as_str().unwrap().contains("<script>"));

    // GET /api/rooms/blocks
    let (st_list, list_val) = http_json(
        &app,
        "GET",
        &format!("/api/rooms/blocks?room_id={room_c}&status=active"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_list, StatusCode::OK);
    assert_eq!(list_val.as_array().unwrap().len(), 1);

    // room_c must be excluded from /api/rooms/available during [today, checkout)
    let (st_avail, avail_val) = http_json(
        &app,
        "GET",
        &format!(
            "/api/rooms/available?check_in_date={}&check_out_date={}",
            today.format("%Y-%m-%d"),
            checkout.format("%Y-%m-%d")
        ),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_avail, StatusCode::OK);
    let ids: Vec<i64> = avail_val
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["id"].as_i64())
        .collect();
    assert!(!ids.contains(&room_c), "blocked room_c must be excluded");

    // room_c must be included after block ends [checkout, checkout + 2)
    let future_in = checkout;
    let future_out = checkout + Duration::days(2);
    let (st_avail_future, avail_future) = http_json(
        &app,
        "GET",
        &format!(
            "/api/rooms/available?check_in_date={}&check_out_date={}",
            future_in.format("%Y-%m-%d"),
            future_out.format("%Y-%m-%d")
        ),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_avail_future, StatusCode::OK);
    let future_ids: Vec<i64> = avail_future
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["id"].as_i64())
        .collect();
    assert!(future_ids.contains(&room_c));

    // Release block -> room_c becomes available for [today, checkout)
    let (st_rel, rel_val) = http_json(
        &app,
        "POST",
        &format!("/api/rooms/blocks/{block_id}/release"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_rel, StatusCode::OK);
    assert_eq!(rel_val["status"], "released");

    let (st_avail_after, avail_after) = http_json(
        &app,
        "GET",
        &format!(
            "/api/rooms/available?check_in_date={}&check_out_date={}",
            today.format("%Y-%m-%d"),
            checkout.format("%Y-%m-%d")
        ),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_avail_after, StatusCode::OK);
    let after_ids: Vec<i64> = avail_after
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["id"].as_i64())
        .collect();
    assert!(after_ids.contains(&room_c));

    // Delete block
    let (st_del, _) = http_json(
        &app,
        "DELETE",
        &format!("/api/rooms/blocks/{block_id}"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_del, StatusCode::OK);

    // Cleanup
    let _ = sqlx::query("DELETE FROM room_changes WHERE booking_id = $1")
        .bind(booking_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM booking_modifications WHERE booking_id = $1")
        .bind(booking_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = $1")
        .bind(booking_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_history WHERE room_id IN ($1, $2, $3)")
        .bind(room_a)
        .bind(room_b)
        .bind(room_c)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id IN ($1, $2, $3)")
        .bind(room_a)
        .bind(room_b)
        .bind(room_c)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(rt_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
    cleanup_actor(&pool, user_id, role_id).await;
}

#[tokio::test]
async fn housekeeping_task_types_checklist_inspect_and_delete() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let (upd_user, upd_jwt, upd_role) = seed_staff_actor(
        &pool,
        &format!("{tag}_upd"),
        &[
            "housekeeping:read",
            "housekeeping:create",
            "housekeeping:update",
        ],
    )
    .await;
    let (mgr_user, mgr_jwt, mgr_role) =
        seed_staff_actor(&pool, &format!("{tag}_mgr"), &["housekeeping:manage"]).await;
    let app = routes::create_router(pool.clone());

    let (rt_id, room_id) = seed_room_type_and_room(&pool, &tag, "HK", "cleaning").await;

    // 1. All 6 task types accepted, checklist_json + items_used persisted
    for task_type in [
        "cleaning",
        "turndown",
        "deep_clean",
        "inspection",
        "checkout_clean",
        "maintenance_followup",
    ] {
        let (st, created) = http_json(
            &app,
            "POST",
            "/api/housekeeping/tasks",
            &upd_jwt,
            Some(json!({
                "room_id": room_id,
                "task_type": task_type,
                "priority": "normal",
                "checklist_json": [{"item": "Linens", "done": false}],
                "items_used": [{"sku": "TOWEL", "qty": 2}]
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "task_type {task_type} must succeed");
        assert_eq!(created["task_type"], task_type);
        assert_eq!(created["checklist_json"][0]["item"], "Linens");
        assert_eq!(created["items_used"][0]["sku"], "TOWEL");
    }

    // Create dedicated task for inspect + delete flow
    let (st, task_val) = http_json(
        &app,
        "POST",
        "/api/housekeeping/tasks",
        &upd_jwt,
        Some(json!({
            "room_id": room_id,
            "task_type": "turndown",
            "checklist_json": [{"item": "Towels", "done": false}]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let task_id = task_val["id"].as_i64().unwrap();

    // Update checklist_json + items_used via PATCH
    let (st_patch, patched) = http_json(
        &app,
        "PATCH",
        &format!("/api/housekeeping/tasks/{task_id}"),
        &upd_jwt,
        Some(json!({
            "checklist_json": [{"item": "Towels", "done": true}],
            "items_used": [{"sku": "SOAP", "qty": 1}]
        })),
    )
    .await;
    assert_eq!(st_patch, StatusCode::OK);
    assert_eq!(patched["checklist_json"][0]["done"], true);
    assert_eq!(patched["items_used"][0]["sku"], "SOAP");

    // Failed inspection keeps room in cleaning
    let (st_fail, failed_insp) = http_json(
        &app,
        "POST",
        &format!("/api/housekeeping/tasks/{task_id}/inspect"),
        &upd_jwt,
        Some(json!({
            "passed": false,
            "inspection_notes": "<script>x</script>Mirror streaky"
        })),
    )
    .await;
    assert_eq!(st_fail, StatusCode::OK);
    assert_eq!(failed_insp["inspection_passed"], false);
    assert_eq!(failed_insp["inspected_by"], upd_user);
    assert!(
        !failed_insp["inspection_notes"]
            .as_str()
            .unwrap()
            .contains("<script>")
    );
    let room_status_mid: String = sqlx::query_scalar("SELECT status FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(room_status_mid, "cleaning");

    // Passing inspection marks task completed and transitions cleaning room -> available
    let (st_pass, passed_insp) = http_json(
        &app,
        "POST",
        &format!("/api/housekeeping/tasks/{task_id}/inspect"),
        &mgr_jwt,
        Some(json!({
            "passed": true,
            "inspection_notes": "Spotless",
            "checklist_json": [{"item": "Towels", "done": true}, {"item": "Mirror", "done": true}]
        })),
    )
    .await;
    assert_eq!(st_pass, StatusCode::OK);
    assert_eq!(passed_insp["inspection_passed"], true);
    assert_eq!(passed_insp["inspected_by"], mgr_user);
    assert_eq!(passed_insp["status"], "completed");
    let room_status_after: String = sqlx::query_scalar("SELECT status FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(room_status_after, "available");

    // DELETE requires housekeeping:manage (403 for upd_jwt, 200 for mgr_jwt)
    let (st_forbid, _) = http_json(
        &app,
        "DELETE",
        &format!("/api/housekeeping/tasks/{task_id}"),
        &upd_jwt,
        None,
    )
    .await;
    assert_eq!(st_forbid, StatusCode::FORBIDDEN);

    let (st_del, _) = http_json(
        &app,
        "DELETE",
        &format!("/api/housekeeping/tasks/{task_id}"),
        &mgr_jwt,
        None,
    )
    .await;
    assert_eq!(st_del, StatusCode::OK);

    // Cleanup
    let _ = sqlx::query("DELETE FROM housekeeping_tasks WHERE room_id = $1")
        .bind(room_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_history WHERE room_id = $1")
        .bind(room_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id = $1")
        .bind(room_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(rt_id)
        .execute(&pool)
        .await;
    cleanup_actor(&pool, upd_user, upd_role).await;
    cleanup_actor(&pool, mgr_user, mgr_role).await;
}

#[tokio::test]
async fn rates_blackout_dates_and_restrictions_crud_and_quote_enforcement() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let (user_id, jwt, role_id) =
        seed_staff_actor(&pool, &tag, &["rooms:read", "rooms:write"]).await;
    let app = routes::create_router(pool.clone());

    let (rt_id, room_id) = seed_room_type_and_room(&pool, &tag, "RT", "available").await;

    // 1. Create rate plan with blackout_dates -> verify returned on GET and editable on PATCH
    let (st_create, created_plan) = http_json(
        &app,
        "POST",
        "/api/rate-plans",
        &jwt,
        Some(json!({
            "name": format!("Promo {tag}"),
            "code": format!("PR{}", &tag[tag.len().saturating_sub(8)..]),
            "blackout_dates": ["2028-01-01"],
            "priority": 999
        })),
    )
    .await;
    assert_eq!(st_create, StatusCode::CREATED);
    let plan_id = created_plan["rate_plan"]["id"].as_i64().unwrap();
    assert_eq!(
        created_plan["rate_plan"]["blackout_dates"],
        json!(["2028-01-01"])
    );

    let (st_get, fetched_plan) = http_json(
        &app,
        "GET",
        &format!("/api/rate-plans/{plan_id}"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_get, StatusCode::OK);
    assert_eq!(fetched_plan["blackout_dates"], json!(["2028-01-01"]));

    let (st_patch, patched_plan) = http_json(
        &app,
        "PATCH",
        &format!("/api/rate-plans/{plan_id}"),
        &jwt,
        Some(json!({
            "blackout_dates": ["2028-01-01", "2028-01-02"]
        })),
    )
    .await;
    assert_eq!(st_patch, StatusCode::OK);
    assert_eq!(
        patched_plan["rate_plan"]["blackout_dates"],
        json!(["2028-01-01", "2028-01-02"])
    );

    // Add a room rate band for 2028-02-01..=2028-02-28 at 240.00
    let (st_rr, _) = http_json(
        &app,
        "POST",
        "/api/room-rates",
        &jwt,
        Some(json!({
            "rate_plan_id": plan_id,
            "room_type_id": rt_id,
            "price": 240.0,
            "effective_from": "2028-02-01",
            "effective_to": "2028-02-28"
        })),
    )
    .await;
    assert_eq!(st_rr, StatusCode::CREATED);

    // 2. Bulk upsert rate_plan_restrictions
    let (st_put, put_val) = http_json(
        &app,
        "PUT",
        &format!("/api/rates/plans/{plan_id}/restrictions"),
        &jwt,
        Some(json!({
            "restrictions": [
                {
                    "restriction_date": "2028-02-10",
                    "closed_to_arrival": true,
                    "notes": "Peak arrival block"
                },
                {
                    "restriction_date": "2028-02-12",
                    "stop_sell": true
                },
                {
                    "restriction_date": "2028-02-14",
                    "min_stay_override": 3
                },
                {
                    "restriction_date": "2028-02-16",
                    "closed_to_departure": true
                }
            ]
        })),
    )
    .await;
    assert_eq!(st_put, StatusCode::OK);
    assert_eq!(put_val["restrictions"].as_array().unwrap().len(), 4);

    let (st_list_r, list_r) = http_json(
        &app,
        "GET",
        &format!("/api/rates/plans/{plan_id}/restrictions"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_list_r, StatusCode::OK);
    assert_eq!(list_r.as_array().unwrap().len(), 4);

    // Quote enforcement checks:
    // CTA on 2028-02-10 -> rejected
    let (st_cta, _) = http_json(
        &app,
        "GET",
        &format!("/api/rates/quote?room_type_id={rt_id}&rate_plan_id={plan_id}&check_in_date=2028-02-10&check_out_date=2028-02-11"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_cta, StatusCode::BAD_REQUEST);

    // stop_sell on 2028-02-12 -> rejected for explicit plan & skipped in applicable_rate
    let (st_stop, _) = http_json(
        &app,
        "GET",
        &format!("/api/rates/quote?room_type_id={rt_id}&rate_plan_id={plan_id}&check_in_date=2028-02-11&check_out_date=2028-02-13"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_stop, StatusCode::BAD_REQUEST);

    let (st_app, app_val) = http_json(
        &app,
        "GET",
        &format!("/api/room-rates/applicable?room_type_id={rt_id}&date=2028-02-12"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_app, StatusCode::OK);
    assert_ne!(app_val["rate_plan_id"].as_i64(), Some(plan_id));

    // min_stay_override = 3 on 2028-02-14 -> 1 night fails, 3 nights succeeds (unless CTD on 16th blocks 2-night)
    let (st_min_fail, _) = http_json(
        &app,
        "GET",
        &format!("/api/rates/quote?room_type_id={rt_id}&rate_plan_id={plan_id}&check_in_date=2028-02-14&check_out_date=2028-02-15"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_min_fail, StatusCode::BAD_REQUEST);

    // CTD on 2028-02-16 -> checkout on 2028-02-16 fails
    let (st_ctd, _) = http_json(
        &app,
        "GET",
        &format!("/api/rates/quote?room_type_id={rt_id}&rate_plan_id={plan_id}&check_in_date=2028-02-15&check_out_date=2028-02-16"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_ctd, StatusCode::BAD_REQUEST);

    // Unrestricted stay 2028-02-20..2028-02-22 succeeds with 480.00
    let (st_ok, ok_quote) = http_json(
        &app,
        "GET",
        &format!("/api/rates/quote?room_type_id={rt_id}&rate_plan_id={plan_id}&check_in_date=2028-02-20&check_out_date=2028-02-22"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_ok, StatusCode::OK);
    assert_eq!(ok_quote["total_amount"], "480.00");

    // Delete restriction on 2028-02-10
    let (st_del_r, _) = http_json(
        &app,
        "DELETE",
        &format!("/api/rates/plans/{plan_id}/restrictions/2028-02-10"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(st_del_r, StatusCode::OK);

    // Cleanup
    let _ = sqlx::query("DELETE FROM rate_plans WHERE id = $1")
        .bind(plan_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id = $1")
        .bind(room_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(rt_id)
        .execute(&pool)
        .await;
    cleanup_actor(&pool, user_id, role_id).await;
}

#[tokio::test]
async fn night_audit_preflight_force_guard_and_auto_no_show_sweep() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let (exec_user, exec_jwt, exec_role) = seed_staff_actor(
        &pool,
        &format!("{tag}_exec"),
        &["night_audit:read", "night_audit:execute"],
    )
    .await;
    let (admin_user, admin_jwt, admin_role) = seed_staff_actor(
        &pool,
        &format!("{tag}_adm"),
        &["night_audit:read", "night_audit:execute", "settings:manage"],
    )
    .await;
    let app = routes::create_router(pool.clone());

    let (rt_id, room_arr) = seed_room_type_and_room(&pool, &tag, "NA1", "reserved").await;
    let room_dep: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) \
         VALUES ($1, $2, 'occupied', true) RETURNING id",
    )
    .bind(format!("W1-{}-NA2", &tag[tag.len().saturating_sub(6)..]))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, email, first_name, last_name) \
         VALUES ($1, $2, 'Audit', 'Guest') RETURNING id",
    )
    .bind(format!("Guest_{tag}"))
    .bind(format!("guest_{tag}@hotel.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let audit_date = NaiveDate::from_ymd_opt(2095, 5, 10).unwrap();
    let _ = hotel_app_be::modules::night_audit::service::reset_audit(&pool, audit_date).await;

    let bk_overdue_arr: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
         room_rate, subtotal, total_amount, status, payment_status, created_by) \
         VALUES ($1, $2, $3, $4, $5, 150.00, 300.00, 300.00, 'confirmed', 'unpaid', $6) RETURNING id",
    )
    .bind(format!("NA-ARR-{tag}"))
    .bind(guest_id)
    .bind(room_arr)
    .bind(audit_date)
    .bind(audit_date + Duration::days(2))
    .bind(admin_user)
    .fetch_one(&pool)
    .await
    .unwrap();

    let bk_overdue_dep: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
         room_rate, subtotal, total_amount, status, payment_status, created_by) \
         VALUES ($1, $2, $3, $4, $5, 150.00, 150.00, 150.00, 'checked_in', 'unpaid', $6) RETURNING id",
    )
    .bind(format!("NA-DEP-{tag}"))
    .bind(guest_id)
    .bind(room_dep)
    .bind(audit_date - Duration::days(1))
    .bind(audit_date)
    .bind(admin_user)
    .fetch_one(&pool)
    .await
    .unwrap();

    let shift_id: i64 = sqlx::query_scalar(
        "INSERT INTO cashier_shifts (shift_date, shift_name, drawer_code, cashier_user_id, status, opening_float) \
         VALUES ($1, 'night', $2, $3, 'open', 100.00) RETURNING id",
    )
    .bind(audit_date)
    .bind(format!("DRAWER_{tag}"))
    .bind(exec_user)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 1. GET /api/night-audit/preflight
    let (st_pre, pre) = http_json(
        &app,
        "GET",
        &format!("/api/night-audit/preflight?date={audit_date}"),
        &exec_jwt,
        None,
    )
    .await;
    assert_eq!(st_pre, StatusCode::OK);
    assert!(pre["overdue_arrivals_count"].as_u64().unwrap() >= 1);
    assert!(pre["overdue_departures_count"].as_u64().unwrap() >= 1);
    assert!(pre["open_cashier_shifts_count"].as_u64().unwrap() >= 1);
    assert!(pre["unposted_balance_count"].as_i64().unwrap() >= 1);

    // 2. Run night audit with HTML notes + sweep_no_shows=true
    let (st_run, run_val) = http_json(
        &app,
        "POST",
        "/api/night-audit/run",
        &exec_jwt,
        Some(json!({
            "audit_date": audit_date.to_string(),
            "notes": "<script>alert(1)</script>Closing night shift",
            "force": false,
            "sweep_no_shows": true
        })),
    )
    .await;
    assert_eq!(st_run, StatusCode::OK);
    let saved_notes = run_val["audit_run"]["notes"].as_str().unwrap();
    assert!(!saved_notes.contains("<script>"));
    assert!(saved_notes.contains("Closing night shift"));

    let arr_status: String = sqlx::query_scalar("SELECT status FROM bookings WHERE id = $1")
        .bind(bk_overdue_arr)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(arr_status, "no_show");

    // 3. Force rerun without settings:manage -> 403 Forbidden
    let (st_forbid, _) = http_json(
        &app,
        "POST",
        "/api/night-audit/run",
        &exec_jwt,
        Some(json!({
            "audit_date": audit_date.to_string(),
            "force": true,
            "force_reason": "Need repost"
        })),
    )
    .await;
    assert_eq!(st_forbid, StatusCode::FORBIDDEN);

    // 4. Force rerun with settings:manage but empty reason/notes -> 400 BadRequest
    let (st_bad, _) = http_json(
        &app,
        "POST",
        "/api/night-audit/run",
        &admin_jwt,
        Some(json!({
            "audit_date": audit_date.to_string(),
            "force": true,
            "notes": "   "
        })),
    )
    .await;
    assert_eq!(st_bad, StatusCode::BAD_REQUEST);

    // 5. Force rerun with settings:manage + valid force_reason -> 200 OK
    let (st_force_ok, force_val) = http_json(
        &app,
        "POST",
        "/api/night-audit/run",
        &admin_jwt,
        Some(json!({
            "audit_date": audit_date.to_string(),
            "force": true,
            "force_reason": "Verified adjustment"
        })),
    )
    .await;
    assert_eq!(st_force_ok, StatusCode::OK);
    assert_eq!(force_val["audit_run"]["notes"], "Verified adjustment");

    // Cleanup
    let _ = hotel_app_be::modules::night_audit::service::reset_audit(&pool, audit_date).await;
    let _ = sqlx::query("DELETE FROM cashier_shifts WHERE id = $1")
        .bind(shift_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id IN ($1, $2)")
        .bind(bk_overdue_arr)
        .bind(bk_overdue_dep)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_history WHERE room_id IN ($1, $2)")
        .bind(room_arr)
        .bind(room_dep)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id IN ($1, $2)")
        .bind(room_arr)
        .bind(room_dep)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(rt_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
    cleanup_actor(&pool, exec_user, exec_role).await;
    cleanup_actor(&pool, admin_user, admin_role).await;
}

#[derive(Clone, PartialEq, Message)]
struct IdemReq {
    #[prost(string, tag = "1")]
    value: String,
}

#[derive(Clone, PartialEq, Message)]
struct IdemRes {
    #[prost(int64, tag = "1")]
    seq: i64,
}

#[tokio::test]
async fn grpc_pg_idempotency_replays_across_replicas_and_platform_queries() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let replica_a = IdempotencyCache::with_pool(pool.clone());
    let replica_b = IdempotencyCache::with_pool(pool.clone());

    let req1 = IdemReq {
        value: "payload-1".into(),
    };
    let req2 = IdemReq {
        value: "payload-2".into(),
    };
    let req_id = format!("idem-{tag}");
    let calls = Arc::new(AtomicU64::new(0));

    let c1 = Arc::clone(&calls);
    let r1 = replica_a
        .run(995_001, "CreateRoom", &req_id, &req1, || async {
            let n = c1.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(TonicResponse::new(IdemRes { seq: n as i64 }))
        })
        .await
        .unwrap();
    assert_eq!(r1.into_inner().seq, 1);

    // Second replica (cold in-memory cache) replays from Postgres without executing closure
    let c2 = Arc::clone(&calls);
    let r2 = replica_b
        .run(995_001, "CreateRoom", &req_id, &req1, || async {
            let n = c2.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(TonicResponse::new(IdemRes { seq: n as i64 }))
        })
        .await
        .unwrap();
    assert_eq!(r2.into_inner().seq, 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Different payload on replica_b fails with InvalidArgument
    let conflict = replica_b
        .run(995_001, "CreateRoom", &req_id, &req2, || async {
            Ok(TonicResponse::new(IdemRes { seq: 99 }))
        })
        .await
        .unwrap_err();
    assert_eq!(conflict.code(), Code::InvalidArgument);

    // Expire the DB row and verify a fresh replica re-executes
    let db_key = IdempotencyCache::db_key(995_001, "CreateRoom", &req_id);
    sqlx::query(
        "UPDATE grpc_idempotency_keys SET expires_at = CURRENT_TIMESTAMP - interval '5 minutes' WHERE idempotency_key = $1",
    )
    .bind(&db_key)
    .execute(&pool)
    .await
    .unwrap();
    let replica_c = IdempotencyCache::with_pool(pool.clone());
    let c3 = Arc::clone(&calls);
    let r3 = replica_c
        .run(995_001, "CreateRoom", &req_id, &req1, || async {
            let n = c3.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(TonicResponse::new(IdemRes { seq: n as i64 }))
        })
        .await
        .unwrap();
    assert_eq!(r3.into_inner().seq, 2);

    let _ = sqlx::query("DELETE FROM grpc_idempotency_keys WHERE idempotency_key = $1")
        .bind(&db_key)
        .execute(&pool)
        .await;

    // Platform summary + health check
    let ticket_id: i64 = sqlx::query_scalar(
        "INSERT INTO maintenance_tickets (ticket_number, title, category, priority, status) \
         VALUES ($1, 'Burst pipe', 'plumbing', 'critical', 'open') RETURNING id",
    )
    .bind(format!("MT-{tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let summary = build_summary(&pool).await.unwrap();
    assert!(
        summary
            .pending_actions
            .iter()
            .any(|a| a.id == "urgent_maintenance" && a.count >= 1)
    );
    let health = build_health(&pool).await;
    assert!(health.db_ok);

    let _ = sqlx::query("DELETE FROM maintenance_tickets WHERE id = $1")
        .bind(ticket_id)
        .execute(&pool)
        .await;
}
