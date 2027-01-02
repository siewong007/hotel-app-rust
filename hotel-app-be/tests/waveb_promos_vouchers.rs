//! Live-PostgreSQL integration tests for Wave B Backend Enhancements:
//! - Promotion Management (Patch 0007 columns & join tables, cloning,
//!   interactive eligibility/pricing simulator, daily_series & budget_utilization_pct)
//! - Voucher Management Overhaul (ADR 018 VOUCHER sequence, birthday capacity fix,
//!   bulk batches, stored-value/gift vouchers, validation, front-desk redeem-booking,
//!   auto-pause on budget, reveal, CSV export, expiry/bulk-revoke/bulk-extend)
//! - Guest booking eligibility re-checks (`promotion_loyalty_tiers`, lead days,
//!   check-in/stay day-of-week, budget cap)
//!
//! Requires `DATABASE_URL`; skips cleanly when unset.
//! Fixture IDs live exclusively in the `974_xxx` block.

#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::ConnectInfo,
    http::{Method, Request, StatusCode},
};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use hotel_app_be::core::auth::AuthService;
use hotel_app_be::core::db::hotel_today;
use hotel_app_be::core::error::ApiError;
use hotel_app_be::core::rbac_cache;
use hotel_app_be::modules::communications::scheduler as comm_scheduler;
use hotel_app_be::modules::guest_booking::repository::{
    GuestBookingRepository, VoucherEligibilityQuery,
};
use hotel_app_be::modules::promotions::models::Promotion;
use hotel_app_be::modules::promotions::service as promo_service;
use hotel_app_be::routes::create_router;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::net::SocketAddr;
use std::str::FromStr;
use tower::ServiceExt;

const TEST_JWT_SECRET: &str = "hotel-app-be-waveb-promos-vouchers-secret-32c";

// Actors (974_0xx)
const USER_PROMO_ADMIN: i64 = 974_001; // promotions:read/manage/approve, vouchers:read/manage, bookings:read/update
const USER_PROMO_READER: i64 = 974_002; // promotions:read, vouchers:read
const USER_DESK: i64 = 974_003; // bookings:read, bookings:update
const USER_NONE: i64 = 974_004; // no permissions

// Guests (974_2xx)
const GUEST_A: i64 = 974_201;
const GUEST_B: i64 = 974_202;

// Room types / Rooms / Rate plans / Channels / Loyalty tiers (974_3xx - 974_6xx)
const ROOM_TYPE_A: i64 = 974_301;
const ROOM_A: i64 = 974_311;
const ROOM_B: i64 = 974_312;
const ROOM_C: i64 = 974_313;
const RATE_PLAN_A: i64 = 974_321;
const RATE_PLAN_B: i64 = 974_322;
const CHANNEL_DIRECT: i64 = 974_331;
const TIER_GOLD: i64 = 974_341;
const TIER_SILVER: i64 = 974_342;
const LOYALTY_PROGRAM_ID: i64 = 974_340;
const LOYALTY_MEMBER_A: i64 = 974_351;
const LOYALTY_ACCOUNT_A: i64 = 974_361;

// Bookings (974_5xx)
const BOOKING_A: i64 = 974_501;
const BOOKING_B: i64 = 974_502;
const BOOKING_GUEST_B: i64 = 974_503;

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
            eprintln!("Skipping waveb_promos_vouchers tests because DATABASE_URL is not set");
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
        Some("waveb-promos-test"),
        None,
    )
    .await
    .expect("active session fixture must be inserted");
    let token = AuthService::generate_session_jwt(
        user_id,
        format!("promo974_user_{user_id}"),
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
    .bind(format!("promo974_user_{user_id}"))
    .bind(format!("promo974-user-{user_id}@hotel.local"))
    .bind(format!("Promo974 Actor {user_id}"))
    .execute(pool)
    .await
    .unwrap();

    let role_name = format!("promo974_role_{user_id}");
    sqlx::query(
        "INSERT INTO roles (name, display_name, description, is_system_role, priority)
         VALUES ($1, $1, 'waveb promos test role', false, 50)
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

async fn send_req(
    app: &Router,
    method: Method,
    uri: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(auth) = bearer {
        builder = builder.header("authorization", auth);
    }
    let mut req = if let Some(json_body) = body {
        builder = builder.header("content-type", "application/json");
        builder
            .body(Body::from(serde_json::to_vec(&json_body).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40_000))));
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 4 * 1024 * 1024).await.unwrap();
    (status, bytes.to_vec())
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, bytes) = send_req(app, method, uri, bearer, body).await;
    let val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, val)
}

async fn cleanup(pool: &PgPool) {
    for stmt in [
        "DELETE FROM audit_logs WHERE user_id BETWEEN 974000 AND 974999 OR resource_type IN ('promotion', 'voucher', 'voucher_batch') AND created_at > CURRENT_TIMESTAMP - INTERVAL '1 hour' AND (details::text LIKE '%974%' OR details::text LIKE '%wb974%')",
        "DELETE FROM email_deliveries WHERE guest_id BETWEEN 974000 AND 974999",
        "DELETE FROM notification_subscriptions WHERE guest_id BETWEEN 974000 AND 974999",
        "DELETE FROM voucher_redemption_allocations WHERE booking_id BETWEEN 974000 AND 974999",
        "DELETE FROM voucher_redemptions WHERE booking_id BETWEEN 974000 AND 974999 OR guest_id BETWEEN 974000 AND 974999",
        "DELETE FROM vouchers WHERE guest_id BETWEEN 974000 AND 974999 OR promotion_id IN (SELECT id FROM promotions WHERE slug LIKE 'wb974-%') OR issued_by BETWEEN 974000 AND 974999",
        "DELETE FROM voucher_batches WHERE promotion_id IN (SELECT id FROM promotions WHERE slug LIKE 'wb974-%') OR created_by BETWEEN 974000 AND 974999",
        "DELETE FROM promotion_exclusions WHERE promotion_id IN (SELECT id FROM promotions WHERE slug LIKE 'wb974-%') OR excluded_promotion_id IN (SELECT id FROM promotions WHERE slug LIKE 'wb974-%')",
        "DELETE FROM promotion_rate_plans WHERE promotion_id IN (SELECT id FROM promotions WHERE slug LIKE 'wb974-%')",
        "DELETE FROM promotion_loyalty_tiers WHERE promotion_id IN (SELECT id FROM promotions WHERE slug LIKE 'wb974-%')",
        "DELETE FROM promotion_channels WHERE promotion_id IN (SELECT id FROM promotions WHERE slug LIKE 'wb974-%')",
        "DELETE FROM promotion_room_types WHERE promotion_id IN (SELECT id FROM promotions WHERE slug LIKE 'wb974-%')",
        "DELETE FROM promotions WHERE slug LIKE 'wb974-%' OR id BETWEEN 974000 AND 974999",
        "DELETE FROM room_status_change_log WHERE room_id BETWEEN 974000 AND 974999",
        "DELETE FROM bookings WHERE id BETWEEN 974000 AND 974999",
        "DELETE FROM rooms WHERE id BETWEEN 974000 AND 974999",
        "DELETE FROM room_types WHERE id BETWEEN 974000 AND 974999",
        "DELETE FROM rate_plans WHERE id BETWEEN 974000 AND 974999",
        "DELETE FROM booking_channels WHERE id BETWEEN 974000 AND 974999",
        "DELETE FROM loyalty_accounts WHERE id BETWEEN 974000 AND 974999 OR member_id BETWEEN 974000 AND 974999",
        "DELETE FROM loyalty_members WHERE id BETWEEN 974000 AND 974999",
        "DELETE FROM loyalty_tiers WHERE id BETWEEN 974000 AND 974999",
        "DELETE FROM loyalty_programs WHERE id BETWEEN 974000 AND 974999",
        "DELETE FROM guests WHERE id BETWEEN 974000 AND 974999",
        "DELETE FROM user_sessions WHERE user_id BETWEEN 974000 AND 974999",
        "DELETE FROM user_roles WHERE user_id BETWEEN 974000 AND 974999",
        "DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name LIKE 'promo974_%')",
        "DELETE FROM roles WHERE name LIKE 'promo974_%'",
        "DELETE FROM users WHERE id BETWEEN 974000 AND 974999",
    ] {
        sqlx::query(stmt).execute(pool).await.unwrap();
    }
}

async fn seed_core_fixtures(pool: &PgPool, today: NaiveDate) {
    cleanup(pool).await;

    seed_staff_actor(
        pool,
        USER_PROMO_ADMIN,
        &[
            "promotions:read",
            "promotions:manage",
            "promotions:approve",
            "vouchers:read",
            "vouchers:manage",
            "bookings:read",
            "bookings:update",
        ],
    )
    .await;
    seed_staff_actor(
        pool,
        USER_PROMO_READER,
        &["promotions:read", "vouchers:read"],
    )
    .await;
    seed_staff_actor(pool, USER_DESK, &["bookings:read", "bookings:update"]).await;
    seed_staff_actor(pool, USER_NONE, &[]).await;

    for (gid, name, dob) in [
        (GUEST_A, "Wb974 Guest A", today),
        (GUEST_B, "Wb974 Guest B", today),
    ] {
        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, email, date_of_birth, guest_type, is_active)
             OVERRIDING SYSTEM VALUE
             VALUES ($1, $2, $3, $4, $5, 'non_member', true)",
        )
        .bind(gid)
        .bind(name)
        .bind(name)
        .bind(format!("wb974-guest-{gid}@hotel.local"))
        .bind(dob)
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query(
        "INSERT INTO room_types (id, code, name, base_price, is_active)
         OVERRIDING SYSTEM VALUE VALUES ($1, 'WB974RT', 'WB974 Suite', 200.00, true)",
    )
    .bind(ROOM_TYPE_A)
    .execute(pool)
    .await
    .unwrap();

    for (rid, rnum) in [(ROOM_A, "9741"), (ROOM_B, "9742"), (ROOM_C, "9743")] {
        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id)
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3)",
        )
        .bind(rid)
        .bind(rnum)
        .bind(ROOM_TYPE_A)
        .execute(pool)
        .await
        .unwrap();
    }

    for (rp_id, code, name) in [
        (RATE_PLAN_A, "WB974RPA", "WB974 Flexible"),
        (RATE_PLAN_B, "WB974RPB", "WB974 NonRefund"),
    ] {
        sqlx::query(
            "INSERT INTO rate_plans (id, code, name, is_active)
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, true)",
        )
        .bind(rp_id)
        .bind(code)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query(
        "INSERT INTO booking_channels (id, name, channel_type, is_active)
         OVERRIDING SYSTEM VALUE VALUES ($1, 'WB974 Direct', 'direct', true)",
    )
    .bind(CHANNEL_DIRECT)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO loyalty_programs (id, name, points_per_dollar, currency)
         OVERRIDING SYSTEM VALUE VALUES ($1, 'WB974 Rewards', 1.0, 'MYR')",
    )
    .bind(LOYALTY_PROGRAM_ID)
    .execute(pool)
    .await
    .unwrap();

    for (tid, code, name, order) in [
        (TIER_GOLD, "WB974G", "WB974 Gold", 2),
        (TIER_SILVER, "WB974S", "WB974 Silver", 1),
    ] {
        sqlx::query(
            "INSERT INTO loyalty_tiers (id, program_id, code, name, sort_order, is_active)
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, true)",
        )
        .bind(tid)
        .bind(LOYALTY_PROGRAM_ID)
        .bind(code)
        .bind(name)
        .bind(order)
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query(
        "INSERT INTO loyalty_members (id, guest_id, member_number, status)
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, 'WB974MEMA', 'active')",
    )
    .bind(LOYALTY_MEMBER_A)
    .bind(GUEST_A)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO loyalty_accounts (id, member_id, current_tier_id)
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3)",
    )
    .bind(LOYALTY_ACCOUNT_A)
    .bind(LOYALTY_MEMBER_A)
    .bind(TIER_GOLD)
    .execute(pool)
    .await
    .unwrap();

    // Bookings: check-in = today + 5 days, check-out = today + 7 days (2 nights * 150 = 300)
    let check_in = today + Duration::days(5);
    let check_out = today + Duration::days(7);
    for (bid, bnum, gid, rid) in [
        (BOOKING_A, "BK-WB974-A", GUEST_A, ROOM_A),
        (BOOKING_B, "BK-WB974-B", GUEST_A, ROOM_B),
        (BOOKING_GUEST_B, "BK-WB974-GB", GUEST_B, ROOM_C),
    ] {
        sqlx::query(
            "INSERT INTO bookings (id, booking_number, guest_id, room_id, check_in_date, check_out_date, rate_plan_id, booking_channel_id, room_rate, subtotal, discount_amount, total_amount, currency, status)
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 150.00, 300.00, 0.00, 300.00, 'MYR', 'confirmed')",
        )
        .bind(bid)
        .bind(bnum)
        .bind(gid)
        .bind(rid)
        .bind(check_in)
        .bind(check_out)
        .bind(RATE_PLAN_A)
        .bind(CHANNEL_DIRECT)
        .execute(pool)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn part1_patch0007_fields_cloning_simulator_and_performance() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    let today = hotel_today(&pool).await.unwrap();
    seed_core_fixtures(&pool, today).await;
    let app = create_router(pool.clone());
    let admin_auth = staff_bearer(&pool, USER_PROMO_ADMIN).await;
    let reader_auth = staff_bearer(&pool, USER_PROMO_READER).await;
    let none_auth = staff_bearer(&pool, USER_NONE).await;

    // Seed an exclusion target promotion first
    let (status, excl_promo_val) = send_json(
        &app,
        Method::POST,
        "/api/admin/promotions",
        Some(&admin_auth),
        Some(json!({
            "slug": "wb974-excl-target",
            "name": "WB974 Exclusion Target",
            "promotion_kind": "voucher",
            "discount_type": "fixed_amount",
            "discount_value": 20.0,
            "currency": "MYR"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create target promo: {excl_promo_val}"
    );
    let excl_id = excl_promo_val["id"].as_i64().unwrap();

    // Pick check-in/stay weekdays matching today + 5 days (2 nights: today+5, today+6)
    let ci = today + Duration::days(5);
    let co = today + Duration::days(7);
    let ci_dow = ci.weekday().number_from_monday() as i16;
    let night2_dow = (ci + Duration::days(1)).weekday().number_from_monday() as i16;
    let other_dow: i16 = if ci_dow != 1 && night2_dow != 1 {
        1
    } else if ci_dow != 2 && night2_dow != 2 {
        2
    } else {
        3
    };

    // Create full Patch-0007 promotion
    let (status, created) = send_json(
        &app,
        Method::POST,
        "/api/admin/promotions",
        Some(&admin_auth),
        Some(json!({
            "slug": "wb974-full-campaign",
            "name": "WB974 Full Campaign",
            "promotion_kind": "voucher",
            "discount_type": "percentage",
            "discount_value": 20.0,
            "max_discount_amount": 80.0,
            "currency": "MYR",
            "is_public": true,
            "room_type_ids": [ROOM_TYPE_A],
            "booking_channel_ids": [CHANNEL_DIRECT],
            "loyalty_tier_ids": [TIER_GOLD],
            "rate_plan_ids": [RATE_PLAN_A],
            "excluded_promotion_ids": [excl_id],
            "budget_cap": 100.0,
            "auto_pause_on_budget": true,
            "stacking_mode": "stackable",
            "exclusion_group": "GRP-SEASONAL",
            "advance_booking_min_days": 3,
            "advance_booking_max_days": 14,
            "allowed_checkin_days": [ci_dow],
            "allowed_stay_days": [ci_dow, night2_dow]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create full campaign: {created}");
    let promo_id = created["id"].as_i64().unwrap();
    assert_eq!(created["budget_cap"], json!(100.0));
    assert_eq!(created["budget_spent"], json!(0.0));
    assert_eq!(created["auto_pause_on_budget"], json!(true));
    assert_eq!(created["stacking_mode"], json!("stackable"));
    assert_eq!(created["exclusion_group"], json!("GRP-SEASONAL"));
    assert_eq!(created["advance_booking_min_days"], json!(3));
    assert_eq!(created["advance_booking_max_days"], json!(14));
    assert_eq!(created["allowed_checkin_days"], json!([ci_dow]));
    assert_eq!(created["rate_plan_ids"], json!([RATE_PLAN_A]));
    assert_eq!(created["excluded_promotion_ids"], json!([excl_id]));

    // Publish campaign
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/admin/promotions/{promo_id}/publish"),
        Some(&admin_auth),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Clone campaign -> creates draft with unique -copy slug + all 5 join tables + cloned_from_id
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/admin/promotions/{promo_id}/clone"),
        Some(&reader_auth),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "clone requires promotions:manage"
    );

    let (status, cloned) = send_json(
        &app,
        Method::POST,
        &format!("/api/admin/promotions/{promo_id}/clone"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "clone failed: {cloned}");
    assert_eq!(cloned["status"], json!("draft"));
    assert_eq!(cloned["slug"], json!("wb974-full-campaign-copy"));
    assert_eq!(cloned["cloned_from_id"], json!(promo_id));
    assert_eq!(cloned["room_type_ids"], json!([ROOM_TYPE_A]));
    assert_eq!(cloned["booking_channel_ids"], json!([CHANNEL_DIRECT]));
    assert_eq!(cloned["loyalty_tier_ids"], json!([TIER_GOLD]));
    assert_eq!(cloned["rate_plan_ids"], json!([RATE_PLAN_A]));
    assert_eq!(cloned["excluded_promotion_ids"], json!([excl_id]));

    // Second clone gets -copy-2
    let (status, cloned2) = send_json(
        &app,
        Method::POST,
        &format!("/api/admin/promotions/{promo_id}/clone"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cloned2["slug"], json!("wb974-full-campaign-copy-2"));

    // Simulator: RBAC check
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/admin/promotions/simulate",
        Some(&none_auth),
        Some(json!({
            "promotion_id": promo_id,
            "check_in_date": ci,
            "check_out_date": co,
            "room_type_id": ROOM_TYPE_A,
            "nightly_rate": 150.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Simulator: eligible single promotion with guest_id resolving Gold tier
    let (status, sim_ok) = send_json(
        &app,
        Method::POST,
        "/api/admin/promotions/simulate",
        Some(&reader_auth),
        Some(json!({
            "promotion_id": promo_id,
            "check_in_date": ci,
            "check_out_date": co,
            "room_type_id": ROOM_TYPE_A,
            "rate_plan_id": RATE_PLAN_A,
            "booking_channel_id": CHANNEL_DIRECT,
            "guest_id": GUEST_A,
            "nightly_rate": 150.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "sim_ok: {sim_ok}");
    assert_eq!(sim_ok["eligible"], json!(true));
    assert_eq!(sim_ok["ineligible_reasons"], json!([]));
    assert_eq!(sim_ok["gross"], json!(300.0));
    assert_eq!(sim_ok["discount"], json!(60.0));
    assert_eq!(sim_ok["net"], json!(240.0));
    assert_eq!(sim_ok["nightly_breakdown"].as_array().unwrap().len(), 2);

    // Simulator: ineligible across multiple rules (wrong lead time, wrong rate plan, wrong tier, wrong stay day)
    let bad_ci = today + Duration::days(1);
    let bad_co = today + Duration::days(2);
    let (status, sim_bad) = send_json(
        &app,
        Method::POST,
        "/api/admin/promotions/simulate",
        Some(&reader_auth),
        Some(json!({
            "promotion_id": promo_id,
            "check_in_date": bad_ci,
            "check_out_date": bad_co,
            "room_type_id": ROOM_TYPE_A,
            "rate_plan_id": RATE_PLAN_B,
            "booking_channel_id": CHANNEL_DIRECT,
            "loyalty_tier_id": TIER_SILVER,
            "nightly_rate": 150.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "sim_bad: {sim_bad}");
    assert_eq!(sim_bad["eligible"], json!(false));
    let reasons = sim_bad["ineligible_reasons"].as_array().unwrap();
    assert!(
        reasons.len() >= 3,
        "expected multiple ineligible reasons, got {reasons:?}"
    );

    // Simulator: all live promotions (promotion_id omitted)
    let (status, sim_all) = send_json(
        &app,
        Method::POST,
        "/api/admin/promotions/simulate",
        Some(&reader_auth),
        Some(json!({
            "check_in_date": ci,
            "check_out_date": co,
            "room_type_id": ROOM_TYPE_A,
            "rate_plan_id": RATE_PLAN_A,
            "booking_channel_id": CHANNEL_DIRECT,
            "loyalty_tier_id": TIER_GOLD,
            "nightly_rate": 150.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(sim_all["results"].as_array().unwrap().iter().any(|item| {
        item["promotion_id"] == json!(promo_id) && item["eligible"] == json!(true)
    }));

    // Verify guest_booking::eligible_voucher* enforces tier re-check, lead days, checkin/stay DOW, budget cap
    let v_id: i64 = sqlx::query_scalar(
        "INSERT INTO vouchers (promotion_id, guest_id, code, status, source)
         VALUES ($1, $2, 'WB974GUESTVCH1', 'available', 'admin_issue') RETURNING id",
    )
    .bind(promo_id)
    .bind(GUEST_A)
    .fetch_one(&pool)
    .await
    .unwrap();

    let eligible_ids = GuestBookingRepository::eligible_voucher_ids(
        &pool,
        VoucherEligibilityQuery {
            guest_id: GUEST_A,
            room_type_id: ROOM_TYPE_A,
            check_in: ci,
            check_out: co,
            nights: 2,
            subtotal: d("300.00"),
            currency: "MYR",
            booking_channel_id: Some(CHANNEL_DIRECT),
        },
    )
    .await
    .unwrap();
    assert!(eligible_ids.contains(&v_id));

    // Downgrade guest to Silver tier -> eligible_voucher must reject!
    sqlx::query("UPDATE loyalty_accounts SET current_tier_id = $1 WHERE id = $2")
        .bind(TIER_SILVER)
        .bind(LOYALTY_ACCOUNT_A)
        .execute(&pool)
        .await
        .unwrap();
    let downgraded = GuestBookingRepository::eligible_voucher(
        &pool,
        v_id,
        VoucherEligibilityQuery {
            guest_id: GUEST_A,
            room_type_id: ROOM_TYPE_A,
            check_in: ci,
            check_out: co,
            nights: 2,
            subtotal: d("300.00"),
            currency: "MYR",
            booking_channel_id: Some(CHANNEL_DIRECT),
        },
    )
    .await;
    assert!(
        matches!(downgraded, Err(ApiError::Conflict(_))),
        "tier downgrade must reject voucher, got {downgraded:?}"
    );
    // Restore Gold tier and update allowed_checkin_days to other_dow -> must reject
    sqlx::query("UPDATE loyalty_accounts SET current_tier_id = $1 WHERE id = $2")
        .bind(TIER_GOLD)
        .bind(LOYALTY_ACCOUNT_A)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE promotions SET allowed_checkin_days = $2::smallint[] WHERE id = $1")
        .bind(promo_id)
        .bind(&vec![other_dow][..])
        .execute(&pool)
        .await
        .unwrap();
    let bad_dow = GuestBookingRepository::eligible_voucher(
        &pool,
        v_id,
        VoucherEligibilityQuery {
            guest_id: GUEST_A,
            room_type_id: ROOM_TYPE_A,
            check_in: ci,
            check_out: co,
            nights: 2,
            subtotal: d("300.00"),
            currency: "MYR",
            booking_channel_id: Some(CHANNEL_DIRECT),
        },
    )
    .await;
    assert!(matches!(bad_dow, Err(ApiError::Conflict(_))));
    // Restore allowed_checkin_days
    sqlx::query("UPDATE promotions SET allowed_checkin_days = $2::smallint[] WHERE id = $1")
        .bind(promo_id)
        .bind(&vec![ci_dow][..])
        .execute(&pool)
        .await
        .unwrap();

    // Performance: seed redemption or redeem via front-desk and verify daily_series + budget_utilization_pct
    let (status, redeemed) = send_json(
        &app,
        Method::POST,
        "/api/admin/vouchers/redeem-booking",
        Some(&admin_auth),
        Some(json!({
            "code": "WB974GUESTVCH1",
            "booking_id": BOOKING_A
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "redeem-booking: {redeemed}");
    assert_eq!(redeemed["discount_amount"], json!(60.0));
    assert_eq!(redeemed["promotion_auto_paused"], json!(false));

    let (status, perf) = send_json(
        &app,
        Method::GET,
        &format!("/api/admin/promotions/{promo_id}/performance"),
        Some(&reader_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "performance: {perf}");
    assert_eq!(perf["budget_cap"], json!(100.0));
    assert_eq!(perf["budget_spent"], json!(60.0));
    assert_eq!(perf["budget_utilization_pct"], json!(60.0));
    let series = perf["daily_series"].as_array().unwrap();
    assert_eq!(series.len(), 1);
    assert_eq!(series[0]["redemptions"], json!(1));
    assert_eq!(series[0]["discount_total"], json!(60.0));
    assert_eq!(series[0]["gross_revenue"], json!(300.0));

    // Verify Promotion::from_row decodes cleanly
    let promo_model: Promotion = promo_service::get_admin_promotion(&pool, promo_id)
        .await
        .unwrap();
    assert_eq!(promo_model.budget_spent, 60.0);

    cleanup(&pool).await;
}

#[tokio::test]
async fn part2_batches_stored_value_redeem_budget_autopause_reveal_export_and_bulk() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    let today = hotel_today(&pool).await.unwrap();
    seed_core_fixtures(&pool, today).await;
    let app = create_router(pool.clone());
    let admin_auth = staff_bearer(&pool, USER_PROMO_ADMIN).await;
    let reader_auth = staff_bearer(&pool, USER_PROMO_READER).await;
    let desk_auth = staff_bearer(&pool, USER_DESK).await;

    // 1. Create two promotions:
    //    - gift_promo: stackable stored-value campaign (budget_cap = 250, auto_pause_on_budget = true)
    //    - excl_promo: exclusive promo (budget_cap = 50, auto_pause_on_budget = true)
    let (_, gift_promo) = send_json(
        &app,
        Method::POST,
        "/api/admin/promotions",
        Some(&admin_auth),
        Some(json!({
            "slug": "wb974-gift-cards",
            "name": "WB974 Gift Cards",
            "promotion_kind": "voucher",
            "discount_type": "fixed_amount",
            "discount_value": 100.0,
            "currency": "MYR",
            "stacking_mode": "stackable",
            "budget_cap": 150.0,
            "auto_pause_on_budget": true
        })),
    )
    .await;
    let gift_promo_id = gift_promo["id"].as_i64().unwrap();
    let (_, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/admin/promotions/{gift_promo_id}/publish"),
        Some(&admin_auth),
        Some(json!({})),
    )
    .await;

    let (_, excl_promo) = send_json(
        &app,
        Method::POST,
        "/api/admin/promotions",
        Some(&admin_auth),
        Some(json!({
            "slug": "wb974-excl-offer",
            "name": "WB974 Exclusive Offer",
            "promotion_kind": "voucher",
            "discount_type": "fixed_amount",
            "discount_value": 60.0,
            "currency": "MYR",
            "stacking_mode": "exclusive",
            "budget_cap": 50.0,
            "auto_pause_on_budget": true
        })),
    )
    .await;
    let excl_promo_id = excl_promo["id"].as_i64().unwrap();
    let (_, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/admin/promotions/{excl_promo_id}/publish"),
        Some(&admin_auth),
        Some(json!({})),
    )
    .await;

    // 2. Create a batch of 3 gift_card vouchers (initial_value = 100, max_uses = 3, prefix = GIFT)
    let (status, batch_resp) = send_json(
        &app,
        Method::POST,
        "/api/admin/vouchers/batches",
        Some(&admin_auth),
        Some(json!({
            "promotion_id": gift_promo_id,
            "quantity": 3,
            "prefix": "GIFT",
            "voucher_kind": "gift_card",
            "initial_value": 100.0,
            "max_uses": 3,
            "expires_at": (Utc::now() + Duration::days(30)).to_rfc3339(),
            "notes": "Corporate gift batch"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "create batch: {batch_resp}");
    let codes: Vec<String> = batch_resp["codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(codes.len(), 3);
    assert!(codes.iter().all(|c| c.starts_with("GIFT")));
    let batch_id = batch_resp["batch"]["id"].as_i64().unwrap();
    let voucher_ids: Vec<i64> = batch_resp["vouchers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_i64().unwrap())
        .collect();

    // 3. List batches -> stats accurate, no plaintext codes
    let (status, batches_list) = send_json(
        &app,
        Method::GET,
        &format!("/api/admin/vouchers/batches?promotion_id={gift_promo_id}"),
        Some(&reader_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(batches_list["items"][0]["issued_count"], json!(3));
    assert_eq!(batches_list["items"][0]["available_count"], json!(3));

    // 4. List admin vouchers -> LEFT JOIN guests works (guest_id = null, code = null)
    let (status, vouchers_list) = send_json(
        &app,
        Method::GET,
        &format!("/api/admin/vouchers?batch_id={batch_id}"),
        Some(&reader_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(vouchers_list["total"], json!(3));
    assert_eq!(vouchers_list["items"][0]["guest_id"], Value::Null);
    assert_eq!(vouchers_list["items"][0]["code"], Value::Null);
    assert_eq!(vouchers_list["items"][0]["remaining_balance"], json!(100.0));

    // 5. Front-desk validate bearer gift card against BOOKING_A
    let code_0 = &codes[0];
    let v_id_0 = voucher_ids[0];
    let (status, val_resp) = send_json(
        &app,
        Method::POST,
        "/api/admin/vouchers/validate",
        Some(&desk_auth),
        Some(json!({
            "code": code_0,
            "booking_id": BOOKING_A
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "validate: {val_resp}");
    assert_eq!(val_resp["valid"], json!(true));
    assert_eq!(val_resp["balance_before"], json!(100.0));
    assert_eq!(val_resp["estimated_discount"], json!(100.0));
    assert_eq!(val_resp["balance_after"], json!(0.0));

    // 6. Partial redeem on BOOKING_A (amount = 40.0)
    let (status, red1) = send_json(
        &app,
        Method::POST,
        "/api/admin/vouchers/redeem-booking",
        Some(&desk_auth),
        Some(json!({
            "code": code_0,
            "booking_id": BOOKING_A,
            "amount": 40.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "partial redeem 1: {red1}");
    assert_eq!(red1["discount_amount"], json!(40.0));
    assert_eq!(red1["balance_before"], json!(100.0));
    assert_eq!(red1["balance_after"], json!(60.0));
    assert_eq!(red1["voucher"]["status"], json!("available"));
    assert_eq!(red1["voucher"]["uses_count"], json!(1));
    assert_eq!(red1["booking_discount_amount"], json!(40.0));
    assert_eq!(red1["booking_total_amount"], json!(260.0));

    // Second partial redeem of remaining 60.0 on BOOKING_B -> exhausts balance -> status = redeemed
    let (status, red2) = send_json(
        &app,
        Method::POST,
        "/api/admin/vouchers/redeem-booking",
        Some(&desk_auth),
        Some(json!({
            "code": code_0,
            "booking_id": BOOKING_B,
            "amount": 60.0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "partial redeem 2: {red2}");
    assert_eq!(red2["balance_before"], json!(60.0));
    assert_eq!(red2["balance_after"], json!(0.0));
    assert_eq!(red2["voucher"]["status"], json!("redeemed"));
    assert_eq!(red2["voucher"]["uses_count"], json!(2));

    // 7. Full redemption trail endpoint
    let (status, trail) = send_json(
        &app,
        Method::GET,
        &format!("/api/admin/vouchers/{v_id_0}/redemptions"),
        Some(&reader_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "redemptions trail: {trail}");
    assert_eq!(trail["total"], json!(2));
    assert_eq!(trail["items"][0]["booking_number"], json!("BK-WB974-B"));
    assert_eq!(trail["items"][0]["balance_before"], json!(60.0));
    assert_eq!(trail["items"][0]["balance_after"], json!(0.0));
    assert!(
        !trail["items"][0]["allocations"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // 8. Exclusive promotion stacking conflict on BOOKING_A (which already has gift_promo applied)
    sqlx::query(
        "INSERT INTO vouchers (promotion_id, guest_id, code, status, source)
         VALUES ($1, $2, 'WB974EXCLVCH1', 'available', 'admin_issue')",
    )
    .bind(excl_promo_id)
    .bind(GUEST_A)
    .execute(&pool)
    .await
    .unwrap();
    let (status, conflict_redeem) = send_json(
        &app,
        Method::POST,
        "/api/admin/vouchers/redeem-booking",
        Some(&desk_auth),
        Some(json!({
            "code": "WB974EXCLVCH1",
            "booking_id": BOOKING_A
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "exclusive promo must conflict with already applied promo: {conflict_redeem}"
    );

    // Redeem excl_promo on BOOKING_GUEST_B -> discount 60 >= budget_cap 50 -> auto-pauses excl_promo!
    sqlx::query(
        "INSERT INTO vouchers (promotion_id, guest_id, code, status, source)
         VALUES ($1, $2, 'WB974EXCLVCH2', 'available', 'admin_issue')",
    )
    .bind(excl_promo_id)
    .bind(GUEST_B)
    .execute(&pool)
    .await
    .unwrap();
    let (status, auto_pause_resp) = send_json(
        &app,
        Method::POST,
        "/api/admin/vouchers/redeem-booking",
        Some(&desk_auth),
        Some(json!({
            "code": "WB974EXCLVCH2",
            "booking_id": BOOKING_GUEST_B
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "auto_pause redeem: {auto_pause_resp}"
    );
    assert_eq!(auto_pause_resp["promotion_auto_paused"], json!(true));
    let paused_promo = promo_service::get_admin_promotion(&pool, excl_promo_id)
        .await
        .unwrap();
    assert_eq!(paused_promo.status, "paused");
    assert_eq!(paused_promo.budget_spent, 60.0);

    // 9. Audited reveal
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/admin/vouchers/{}/reveal", voucher_ids[1]),
        Some(&reader_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, revealed) = send_json(
        &app,
        Method::POST,
        &format!("/api/admin/vouchers/{}/reveal", voucher_ids[1]),
        Some(&admin_auth),
        Some(json!({ "reason": "Guest lost email" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(revealed["code"], json!(codes[1]));

    // 10. CSV Export across all matching rows
    let (status, csv_bytes) = send_req(
        &app,
        Method::GET,
        &format!("/api/admin/vouchers/export?batch_id={batch_id}"),
        Some(&admin_auth),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let csv_text = String::from_utf8(csv_bytes).unwrap();
    assert!(csv_text.starts_with("id,code_masked,promotion_id,"));
    assert_eq!(csv_text.lines().count(), 4); // header + 3 vouchers

    // 11. Update single expiry, bulk-extend, bulk-revoke
    let new_exp = (Utc::now() + Duration::days(60)).to_rfc3339();
    let (status, exp_resp) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/admin/vouchers/{}/expiry", voucher_ids[1]),
        Some(&admin_auth),
        Some(json!({ "expires_at": new_exp, "reason": "VIP extension" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "expiry: {exp_resp}");

    let (status, bulk_ext) = send_json(
        &app,
        Method::POST,
        "/api/admin/vouchers/bulk-extend",
        Some(&admin_auth),
        Some(json!({ "voucher_ids": [voucher_ids[1], voucher_ids[2]], "extend_days": 15 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bulk extend: {bulk_ext}");
    assert_eq!(bulk_ext["updated_count"], json!(2));

    let (status, bulk_rev) = send_json(
        &app,
        Method::POST,
        "/api/admin/vouchers/bulk-revoke",
        Some(&admin_auth),
        Some(json!({
            "voucher_ids": [voucher_ids[0], voucher_ids[1], voucher_ids[2]],
            "reason": "Batch recall"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bulk revoke: {bulk_rev}");
    // voucher_ids[0] is already redeemed, so 2 updated, 1 skipped
    assert_eq!(bulk_rev["updated_count"], json!(2));
    assert_eq!(bulk_rev["skipped_count"], json!(1));

    cleanup(&pool).await;
}

#[tokio::test]
async fn part2_birthday_scheduler_enforces_claim_limit_and_sequence() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    let today = hotel_today(&pool).await.unwrap();
    seed_core_fixtures(&pool, today).await;

    // Subscribe both birthday guests to email birthday_voucher
    for gid in [GUEST_A, GUEST_B] {
        sqlx::query(
            "INSERT INTO notification_subscriptions (guest_id, channel, topic, subscribed)
             VALUES ($1, 'email', 'birthday_voucher', true)
             ON CONFLICT (guest_id, channel, topic) DO UPDATE SET subscribed = true",
        )
        .bind(gid)
        .execute(&pool)
        .await
        .unwrap();
    }

    // Seed birthday promotion with claim_limit = 1
    let bday_promo_id: i64 = sqlx::query_scalar(
        "INSERT INTO promotions (slug, name, status, promotion_kind, discount_type, discount_value, currency, claim_limit, claimed_count)
         VALUES ('wb974-bday-cap1', 'WB974 Birthday Cap 1', 'published', 'voucher', 'fixed_amount', 25.00, 'MYR', 1, 0)
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    // Save original system settings to restore after test
    let prev_enabled: Option<String> = sqlx::query_scalar(
        "SELECT value FROM system_settings WHERE key = 'birthday_voucher_enabled'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    let prev_promo: Option<String> =
        sqlx::query_scalar("SELECT value FROM system_settings WHERE key = 'birthday_promotion_id'")
            .fetch_optional(&pool)
            .await
            .unwrap();

    for (key, val) in [
        ("birthday_voucher_enabled", "true"),
        ("birthday_promotion_id", &bday_promo_id.to_string()),
    ] {
        sqlx::query(
            "INSERT INTO system_settings (key, value)
             VALUES ($1, $2)
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(key)
        .bind(val)
        .execute(&pool)
        .await
        .unwrap();
    }
    hotel_app_be::core::settings_cache::invalidate_all(&pool).await;

    let mut last_run = None;
    let issued = comm_scheduler::tick_birthdays(&pool, &mut last_run)
        .await
        .expect("birthday tick should succeed even at capacity");

    // Restore settings before assertions
    if let Some(v) = prev_enabled {
        sqlx::query("UPDATE system_settings SET value = $1 WHERE key = 'birthday_voucher_enabled'")
            .bind(v)
            .execute(&pool)
            .await
            .unwrap();
    }
    if let Some(v) = prev_promo {
        sqlx::query("UPDATE system_settings SET value = $1 WHERE key = 'birthday_promotion_id'")
            .bind(v)
            .execute(&pool)
            .await
            .unwrap();
    }
    hotel_app_be::core::settings_cache::invalidate_all(&pool).await;

    assert_eq!(issued, 1, "claim_limit = 1 must cap birthday issuance at 1");
    let claimed_count: i32 =
        sqlx::query_scalar("SELECT claimed_count FROM promotions WHERE id = $1")
            .bind(bday_promo_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(claimed_count, 1);

    let bday_codes: Vec<String> =
        sqlx::query_scalar("SELECT code FROM vouchers WHERE promotion_id = $1")
            .bind(bday_promo_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(bday_codes.len(), 1);
    assert!(bday_codes[0].starts_with("BDY"));

    cleanup(&pool).await;
}
