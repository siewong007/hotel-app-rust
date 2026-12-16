//! Live-PostgreSQL regression suite covering the security audit remediations
//! across auth/passkeys/OAuth, loyalty isolation, group voucher resplits, guest
//! cancel races, negative charge constraints, data-transfer hardening, email
//! template sanitization/allowlists, CSRF origin validation, closed business-day
//! guards, ledger immutability, promotion claim windows, anonymous replay
//! bounds, audit LIKE escaping, group receipt GET/POST separation, gRPC guest
//! isolation, and team reactivation authority checks.
//!
//! Opt-in via `DATABASE_URL` (`postgres:19` in local/CI runs). Judge real DB
//! coverage by wall-clock duration (>0.00s) and per-test execution.

#![allow(clippy::unwrap_used)]

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Extension, Path, State};
use axum::http::{Request, StatusCode, header};
use axum::response::Json;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use chrono::{Duration, NaiveDate, Utc};
use hotel_app_be::AuthService;
use hotel_app_be::core::error::ApiError;
use hotel_app_be::core::middleware::validate_request_origin;
use hotel_app_be::grpc::RoomGrpc;
use hotel_app_be::grpc::pb::hotel::rooms::v1 as rmpb;
use hotel_app_be::grpc::pb::hotel::rooms::v1::room_service_server::RoomService;
use hotel_app_be::models::{
    AuditLogQuery, BookingUpdateInput, CustomerLedgerCreateRequest, CustomerLedgerUpdateRequest,
    LoginRequest, PasskeyLoginFinish, PasskeyLoginStart, RecordPaymentRequest,
    ResendVerificationRequest,
};
use hotel_app_be::modules::auth::repository::AuthRepository;
use hotel_app_be::modules::auth::service as auth_service;
use hotel_app_be::modules::booking_groups::models::NewBookingGroup;
use hotel_app_be::modules::booking_groups::repository::BookingGroupRepository;
use hotel_app_be::modules::booking_groups::voucher_resplit::{ShareRelease, release_room_share_tx};
use hotel_app_be::modules::bookings::service as bookings_service;
use hotel_app_be::modules::bookings::update_booking_handler;
use hotel_app_be::modules::communications::models::TemplateInput;
use hotel_app_be::modules::communications::validation::{
    sanitize_email_html, validate_template_input,
};
use hotel_app_be::modules::data_transfer::models::ImportPreview;
use hotel_app_be::modules::guest_booking::repository::GuestBookingRepository;
use hotel_app_be::modules::guest_booking::validation::validate_anonymous_client_request_id;
use hotel_app_be::modules::ledgers::service as ledgers_service;
use hotel_app_be::modules::loyalty::repository::LoyaltyRepository;
use hotel_app_be::modules::passkey::repository::PasskeyRepository;
use hotel_app_be::modules::passkey::service as passkey_service;
use hotel_app_be::modules::payments::service as payments_service;
use hotel_app_be::modules::promotions::repository::PromotionRepository;
use hotel_app_be::modules::teams::models::TeamUpdateInput;
use hotel_app_be::modules::teams::service as teams_service;
use hotel_app_be::repositories::audit::AuditRepository;
use hotel_app_be::routes;
use hotel_app_be::services::google_identity::GoogleIdentity;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use tonic::{Code, Request as TonicRequest};
use tower::ServiceExt;

const TEST_JWT_SECRET: &str = "security-audit-regressions-jwt-secret-32chars-min";
const PEER_ADDR: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 45_000);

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
        eprintln!("Skipping PostgreSQL security audit regressions because DATABASE_URL is not set");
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
    format!("secaudit_{ts:x}_{n}")
}

fn short_code(prefix: &str) -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = Utc::now()
        .timestamp_nanos_opt()
        .unwrap_or_default()
        .unsigned_abs();
    format!("{prefix}{:06x}{n:x}", ts & 0x00ff_ffff)
}

fn d(s: &str) -> Decimal {
    s.parse().expect("valid decimal literal")
}

async fn mint_session(
    pool: &PgPool,
    user_id: i64,
    username: &str,
    roles: Vec<String>,
) -> (String, String) {
    let refresh_token = AuthService::generate_refresh_token();
    let sid = AuthService::store_refresh_token(
        pool,
        user_id,
        &refresh_token,
        1,
        Some("127.0.0.1"),
        Some("security-audit-test"),
        None,
    )
    .await
    .expect("store refresh token");
    let jwt = AuthService::generate_session_jwt(user_id, username.to_string(), roles, sid.clone())
        .expect("generate session jwt");
    (jwt, sid)
}

async fn grant_role_with_permissions(
    pool: &PgPool,
    user_id: i64,
    role_name: &str,
    perms: &[&str],
) -> i64 {
    let role_id: i64 = sqlx::query_scalar(
        "INSERT INTO roles (name, display_name, description, priority) \
         VALUES ($1, $2, 'security audit test role', 50) \
         ON CONFLICT (name) DO UPDATE SET display_name = EXCLUDED.display_name \
         RETURNING id",
    )
    .bind(role_name)
    .bind(role_name)
    .fetch_one(pool)
    .await
    .expect("upsert test role");

    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(user_id)
        .bind(role_id)
        .execute(pool)
        .await
        .expect("assign test role");

    for perm in perms {
        sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id) \
             SELECT $1, id FROM permissions WHERE name = $2 \
             ON CONFLICT (role_id, permission_id) DO NOTHING",
        )
        .bind(role_id)
        .bind(*perm)
        .execute(pool)
        .await
        .expect("grant permission");
    }
    hotel_app_be::core::rbac_cache::clear_all();
    role_id
}

async fn http_call(
    app: &Router,
    method: &str,
    uri: &str,
    bearer: Option<&str>,
    body: Vec<u8>,
    extra_headers: &[(&str, &str)],
) -> (StatusCode, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(tok) = bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
    }
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }
    if method == "POST"
        && !extra_headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
    {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    let mut req = builder.body(Body::from(body)).expect("build request");
    req.extensions_mut().insert(ConnectInfo(PEER_ADDR));
    let resp = app.clone().oneshot(req).await.expect("router oneshot");
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("read body");
    (status, bytes.to_vec())
}

// ---------------------------------------------------------------------------
// H-01: Inactive passkey filtering & unverified passkey login gate
// ---------------------------------------------------------------------------

#[tokio::test]
async fn h01_passkey_filters_inactive_and_blocks_unverified_login() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let username = format!("h01_{tag}");
    let email = format!("h01-{tag}@example.test");

    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, NULL, 'Unverified Passkey Guest', 'guest', true, false) RETURNING id",
    )
    .bind(&username)
    .bind(&email)
    .fetch_one(&pool)
    .await
    .expect("insert user");

    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    let key =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    let active_cred = format!("active-{tag}").into_bytes();
    let inactive_cred = format!("inactive-{tag}").into_bytes();

    sqlx::query(
        "INSERT INTO passkeys (user_id, credential_id, public_key, counter, is_active) VALUES ($1, $2, $3, 0, true)",
    )
    .bind(user_id)
    .bind(&active_cred)
    .bind(key.public_key().as_ref())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO passkeys (user_id, credential_id, public_key, counter, is_active) VALUES ($1, $2, $3, 0, false)",
    )
    .bind(user_id)
    .bind(&inactive_cred)
    .bind(key.public_key().as_ref())
    .execute(&pool)
    .await
    .unwrap();

    let listed = PasskeyRepository::list_passkeys(&pool, user_id)
        .await
        .unwrap();
    let count = PasskeyRepository::passkey_count(&pool, user_id)
        .await
        .unwrap();
    assert_eq!(
        listed.len(),
        1,
        "list_passkeys must exclude inactive passkeys"
    );
    assert_eq!(count, 1, "passkey_count must exclude inactive passkeys");
    assert_eq!(listed[0].credential_id, active_cred);

    let start = passkey_service::login_start(
        &pool,
        PasskeyLoginStart {
            username: username.clone(),
        },
    )
    .await
    .expect("login_start returns challenge");
    let challenge_b64 = start["challenge"].as_str().unwrap().to_string();
    let challenge = STANDARD.decode(&challenge_b64).unwrap();
    let rp_id = hotel_app_be::core::config::get().passkey_rp_id.clone();
    let client_data = json!({
        "type": "webauthn.get",
        "challenge": URL_SAFE_NO_PAD.encode(&challenge),
        "origin": format!("https://{rp_id}"),
        "crossOrigin": false,
    })
    .to_string();
    let mut auth_data = Sha256::digest(rp_id.as_bytes()).to_vec();
    auth_data.push(0x05);
    auth_data.extend_from_slice(&1_u32.to_be_bytes());
    let mut signed = auth_data.clone();
    signed.extend_from_slice(&Sha256::digest(client_data.as_bytes()));
    let signature = key.sign(&rng, &signed).unwrap();

    let res = passkey_service::login_finish(
        &pool,
        PasskeyLoginFinish {
            username: username.clone(),
            credential_id: URL_SAFE_NO_PAD.encode(&active_cred),
            authenticator_data: STANDARD.encode(&auth_data),
            client_data_json: STANDARD.encode(client_data.as_bytes()),
            signature: STANDARD.encode(signature.as_ref()),
            challenge: challenge_b64,
        },
        Some("127.0.0.1"),
        Some("sec-audit"),
        None,
    )
    .await;

    assert!(
        matches!(res, Err(ApiError::Unauthorized(ref msg)) if msg.contains("verify your email")),
        "unverified account passkey login must be rejected, got {res:?}"
    );

    let _ = sqlx::query("DELETE FROM passkey_challenges WHERE user_id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM passkeys WHERE user_id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM audit_logs WHERE details->>'username' = $1")
        .bind(&username)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
}

// ---------------------------------------------------------------------------
// M-01: Google OAuth token anti-replay & unverified account reclaim PII scrub
// ---------------------------------------------------------------------------

#[tokio::test]
async fn m01_oauth_anti_replay_and_reclaim_scrub() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let token_hash = format!("sha256_oauth_replay_{tag}");

    let first =
        AuthRepository::consume_oauth_token(&pool, &token_hash, Utc::now() + Duration::minutes(10))
            .await
            .expect("first consume");
    let second =
        AuthRepository::consume_oauth_token(&pool, &token_hash, Utc::now() + Duration::minutes(10))
            .await
            .expect("second consume");
    assert!(first, "first OAuth token presentation must succeed");
    assert!(
        !second,
        "replayed OAuth token presentation must be rejected"
    );
    let _ = sqlx::query("DELETE FROM consumed_oauth_tokens WHERE token_hash = $1")
        .bind(&token_hash)
        .execute(&pool)
        .await;

    let email = format!("reclaim-{tag}@example.test");
    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (first_name, last_name, nick_name, email, phone) \
         VALUES ('Sq', 'Uatter', $1, $2, '+60123456000') RETURNING id",
    )
    .bind(format!("Squatter {tag}"))
    .bind(&email)
    .fetch_one(&pool)
    .await
    .unwrap();
    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, phone, user_type, guest_id, is_active, is_verified) \
         VALUES ($1, $2, 'stale_hash', 'Squatter Name', '+60123456000', 'guest', $3, true, false) RETURNING id",
    )
    .bind(format!("squatter_{tag}"))
    .bind(&email)
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let squatter_cred = format!("squatter-cred-{tag}").into_bytes();
    let squatter_chal = format!("squatter-challenge-{tag}").into_bytes();
    sqlx::query(
        "INSERT INTO passkeys (user_id, credential_id, public_key, counter, is_active) VALUES ($1, $2, $3, 0, true)",
    )
    .bind(user_id)
    .bind(&squatter_cred)
    .bind(b"squatter-pubkey".as_slice())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO passkey_challenges (user_id, challenge, challenge_type, expires_at) \
         VALUES ($1, $2, 'authentication', CURRENT_TIMESTAMP + interval '5 minutes')",
    )
    .bind(user_id)
    .bind(&squatter_chal)
    .execute(&pool)
    .await
    .unwrap();

    let identity = GoogleIdentity {
        subject: format!("google-sub-{tag}"),
        email: email.clone(),
        email_verified: true,
        given_name: None,
        family_name: None,
        expiry: i64::MAX,
    };
    let resolution = AuthRepository::resolve_google_guest(&pool, &identity, None)
        .await
        .expect("reclaim must succeed");
    assert_eq!(resolution.user.id, user_id);
    assert!(
        resolution.user.is_verified,
        "reclaimed account must become verified"
    );
    assert!(
        resolution.user.phone.is_none(),
        "reclaimed unverified account must scrub squatter phone"
    );
    assert_ne!(
        resolution.user.full_name.as_deref(),
        Some("Squatter Name"),
        "reclaimed unverified account must overwrite squatter full_name"
    );

    let active_passkey_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM passkeys WHERE user_id = $1 AND is_active = true")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let repo_passkey_count = PasskeyRepository::passkey_count(&pool, user_id)
        .await
        .unwrap();
    let remaining_challenges: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM passkey_challenges WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        active_passkey_rows, 0,
        "reclaim must deactivate squatter passkeys"
    );
    assert_eq!(
        repo_passkey_count, 0,
        "reclaim must hide deactivated passkeys"
    );
    assert_eq!(
        remaining_challenges, 0,
        "reclaim must purge squatter passkey challenges"
    );

    let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
}

// ---------------------------------------------------------------------------
// H-02: Loyalty staff/guest isolation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn h02_staff_user_isolated_from_loyalty_guest_routes_and_repo() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let shared_email = format!("h02-{tag}@example.test");

    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (first_name, last_name, nick_name, email) VALUES ('Victim', 'Guest', $1, $2) RETURNING id",
    )
    .bind(format!("Victim {tag}"))
    .bind(&shared_email)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Staff account with matching email & NULL guest_id
    let staff1: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'Staff One', 'staff', true, true) RETURNING id",
    )
    .bind(format!("h02_s1_{tag}"))
    .bind(&shared_email)
    .fetch_one(&pool)
    .await
    .unwrap();
    // Defense-in-depth: staff user_type even with non-null guest_id
    let staff2: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'Staff Two', 'staff', $3, true, true) RETURNING id",
    )
    .bind(format!("h02_s2_{tag}"))
    .bind(format!("h02-s2-{tag}@example.test"))
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert!(
        LoyaltyRepository::find_guest_for_user(&pool, staff1)
            .await
            .unwrap()
            .is_none(),
        "staff user must not resolve guest via email match"
    );
    assert!(
        LoyaltyRepository::find_guest_for_user(&pool, staff2)
            .await
            .unwrap()
            .is_none(),
        "staff user_type must never resolve a loyalty guest profile"
    );

    let (jwt, _) = mint_session(
        &pool,
        staff1,
        &format!("h02_s1_{tag}"),
        vec!["staff".into()],
    )
    .await;
    let app = routes::create_router(pool.clone());

    let (me_status, _) =
        http_call(&app, "GET", "/api/loyalty/me", Some(&jwt), Vec::new(), &[]).await;
    assert_eq!(
        me_status,
        StatusCode::FORBIDDEN,
        "GET /api/loyalty/me must reject staff users"
    );

    let (redeem_status, _) = http_call(
        &app,
        "POST",
        "/api/loyalty/rewards/1/redeem",
        Some(&jwt),
        b"{}".to_vec(),
        &[],
    )
    .await;
    assert_eq!(
        redeem_status,
        StatusCode::FORBIDDEN,
        "POST /api/loyalty/rewards/{{id}}/redeem must reject staff users"
    );

    let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = ANY($1)")
        .bind([staff1, staff2])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind([staff1, staff2])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
}

// ---------------------------------------------------------------------------
// H-03: Group voucher resplit enforces min_subtotal & promotion_room_types
// ---------------------------------------------------------------------------

#[tokio::test]
async fn h03_group_voucher_resplit_enforces_min_subtotal_and_room_types() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let mut tx = pool.begin().await.unwrap();

    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("H03 {tag}"))
            .bind(format!("h03-{tag}@example.test"))
            .fetch_one(&mut *tx)
            .await
            .unwrap();

    let rt_a: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 200.00, 2) RETURNING id",
    )
    .bind(short_code("HA"))
    .bind(format!("Type A {tag}"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let rt_b: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 200.00, 2) RETURNING id",
    )
    .bind(short_code("HB"))
    .bind(format!("Type B {tag}"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();

    let room_a: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("RA"))
    .bind(rt_a)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let room_b: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("RB"))
    .bind(rt_b)
    .fetch_one(&mut *tx)
    .await
    .unwrap();

    // Variant A: min_subtotal = 300 breached when one 200 room cancels.
    let promo_a: i64 = sqlx::query_scalar(
        "INSERT INTO promotions (slug, name, status, promotion_kind, discount_type, discount_value, min_subtotal) \
         VALUES ($1, $2, 'published', 'voucher', 'fixed_amount', 40.00, 300.00) RETURNING id",
    )
    .bind(format!("h03a-{tag}"))
    .bind(format!("H03 MinSubtotal {tag}"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let voucher_a: i64 = sqlx::query_scalar(
        "INSERT INTO vouchers (promotion_id, guest_id, code, status, source, redeemed_at) \
         VALUES ($1, $2, $3, 'redeemed', 'admin_issue', CURRENT_TIMESTAMP) RETURNING id",
    )
    .bind(promo_a)
    .bind(guest_id)
    .bind(format!("VCHA-{tag}"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();

    let group_a = BookingGroupRepository::create_tx(
        &mut tx,
        &NewBookingGroup {
            guest_id,
            check_in_date: NaiveDate::from_ymd_opt(2031, 4, 1).unwrap(),
            check_out_date: NaiveDate::from_ymd_opt(2031, 4, 3).unwrap(),
            source: "website".into(),
            currency: "MYR".into(),
            voucher_id: Some(voucher_a),
            hold_expires_at: None,
            portal_request_id: None,
            created_by: None,
        },
    )
    .await
    .unwrap();

    let bk_a1: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, booking_group_id, check_in_date, check_out_date, \
             room_rate, subtotal, discount_amount, group_voucher_share, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, $4, '2031-04-01', '2031-04-03', 100.00, 200.00, 20.00, 20.00, 180.00, 'pending_payment', 'unpaid') RETURNING id",
    )
    .bind(format!("BKA1-{tag}"))
    .bind(guest_id)
    .bind(room_a)
    .bind(group_a.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let bk_a2: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, booking_group_id, check_in_date, check_out_date, \
             room_rate, subtotal, discount_amount, group_voucher_share, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, $4, '2031-04-01', '2031-04-03', 100.00, 200.00, 20.00, 20.00, 180.00, 'pending_payment', 'unpaid') RETURNING id",
    )
    .bind(format!("BKA2-{tag}"))
    .bind(guest_id)
    .bind(room_b)
    .bind(group_a.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();

    release_room_share_tx(&mut tx, bk_a1, None).await.unwrap();
    sqlx::query("UPDATE bookings SET status = 'voided' WHERE id = $1")
        .bind(bk_a1)
        .execute(&mut *tx)
        .await
        .unwrap();

    let (share_a2, discount_a2, total_a2): (Decimal, Decimal, Decimal) = sqlx::query_as(
        "SELECT group_voucher_share, COALESCE(discount_amount, 0), total_amount FROM bookings WHERE id = $1",
    )
    .bind(bk_a2)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let vch_a_status: String = sqlx::query_scalar("SELECT status FROM vouchers WHERE id = $1")
        .bind(voucher_a)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        share_a2,
        d("0"),
        "min_subtotal breach must clear remaining room share"
    );
    assert_eq!(
        discount_a2,
        d("0"),
        "min_subtotal breach must clear remaining discount"
    );
    assert_eq!(
        total_a2,
        d("200"),
        "remaining room total must restore without discount"
    );
    assert_eq!(
        vch_a_status, "available",
        "unfrozen voucher must be returned when min_subtotal fails"
    );

    // Variant B: promotion_room_types restricted strictly to rt_a; cancelling rt_a must NOT shift share to rt_b.
    let promo_b: i64 = sqlx::query_scalar(
        "INSERT INTO promotions (slug, name, status, promotion_kind, discount_type, discount_value, max_discount_amount, min_subtotal) \
         VALUES ($1, $2, 'published', 'voucher', 'percentage', 50.00, 50.00, 0.00) RETURNING id",
    )
    .bind(format!("h03b-{tag}"))
    .bind(format!("H03 RoomType {tag}"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO promotion_room_types (promotion_id, room_type_id) VALUES ($1, $2)")
        .bind(promo_b)
        .bind(rt_a)
        .execute(&mut *tx)
        .await
        .unwrap();
    let voucher_b: i64 = sqlx::query_scalar(
        "INSERT INTO vouchers (promotion_id, guest_id, code, status, source, redeemed_at) \
         VALUES ($1, $2, $3, 'redeemed', 'admin_issue', CURRENT_TIMESTAMP) RETURNING id",
    )
    .bind(promo_b)
    .bind(guest_id)
    .bind(format!("VCHB-{tag}"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let group_b = BookingGroupRepository::create_tx(
        &mut tx,
        &NewBookingGroup {
            guest_id,
            check_in_date: NaiveDate::from_ymd_opt(2031, 4, 5).unwrap(),
            check_out_date: NaiveDate::from_ymd_opt(2031, 4, 7).unwrap(),
            source: "website".into(),
            currency: "MYR".into(),
            voucher_id: Some(voucher_b),
            hold_expires_at: None,
            portal_request_id: None,
            created_by: None,
        },
    )
    .await
    .unwrap();

    let bk_b1: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, booking_group_id, check_in_date, check_out_date, \
             room_rate, subtotal, discount_amount, group_voucher_share, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, $4, '2031-04-05', '2031-04-07', 100.00, 200.00, 50.00, 50.00, 150.00, 'pending_payment', 'unpaid') RETURNING id",
    )
    .bind(format!("BKB1-{tag}"))
    .bind(guest_id)
    .bind(room_a)
    .bind(group_b.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let bk_b2: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, booking_group_id, check_in_date, check_out_date, \
             room_rate, subtotal, discount_amount, group_voucher_share, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, $4, '2031-04-05', '2031-04-07', 100.00, 200.00, 0.00, 0.00, 200.00, 'pending_payment', 'unpaid') RETURNING id",
    )
    .bind(format!("BKB2-{tag}"))
    .bind(guest_id)
    .bind(room_b)
    .bind(group_b.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();

    let release_b = release_room_share_tx(&mut tx, bk_b1, None).await.unwrap();
    sqlx::query("UPDATE bookings SET status = 'voided' WHERE id = $1")
        .bind(bk_b1)
        .execute(&mut *tx)
        .await
        .unwrap();
    let (share_b2, discount_b2): (Decimal, Decimal) = sqlx::query_as(
        "SELECT group_voucher_share, COALESCE(discount_amount, 0) FROM bookings WHERE id = $1",
    )
    .bind(bk_b2)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        share_b2,
        d("0"),
        "ineligible room type must not receive released voucher share"
    );
    assert_eq!(
        discount_b2,
        d("0"),
        "ineligible room type must remain undiscounted"
    );
    assert!(
        matches!(
            release_b,
            ShareRelease::Dropped { .. } | ShareRelease::Moved { .. } | ShareRelease::Nothing
        ),
        "unexpected release variant: {release_b:?}"
    );

    tx.rollback().await.unwrap();
}

// ---------------------------------------------------------------------------
// H-04: Guest pending-cancel TOCTOU payment guard
// ---------------------------------------------------------------------------

#[tokio::test]
async fn h04_guest_cancel_blocks_completed_payment_on_booking_and_group() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("H04 {tag}"))
            .bind(format!("h04-{tag}@example.test"))
            .fetch_one(&pool)
            .await
            .unwrap();
    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'H04 Guest', 'guest', $3, true, true) RETURNING id",
    )
    .bind(format!("h04_{tag}"))
    .bind(format!("h04-u-{tag}@example.test"))
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(short_code("H4"))
    .bind(format!("H04 Type {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("R4"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let booking_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, '2031-05-01', '2031-05-02', 100.00, 100.00, 100.00, 'pending_payment', 'unpaid') RETURNING id",
    )
    .bind(format!("BK4-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO payments (uuid, booking_id, amount, currency, payment_method, status) \
         VALUES (gen_random_uuid(), $1, 100.00, 'MYR', 'card', 'completed')",
    )
    .bind(booking_id)
    .execute(&pool)
    .await
    .unwrap();

    let err = bookings_service::cancel_pending_booking_by_guest(
        &pool,
        user_id,
        booking_id,
        Some("changed mind".into()),
    )
    .await
    .expect_err("completed payment must block guest pending cancel");
    assert!(
        matches!(err, ApiError::Conflict(_)),
        "expected 409 Conflict, got {err:?}"
    );
    let status_after: String = sqlx::query_scalar("SELECT status FROM bookings WHERE id = $1")
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status_after, "pending_payment");

    let group_id: i64 = sqlx::query_scalar(
        "INSERT INTO booking_groups (group_number, guest_id, check_in_date, check_out_date, status, payment_status) \
         VALUES ($1, $2, '2031-05-10', '2031-05-12', 'active', 'unpaid') RETURNING id",
    )
    .bind(format!("G4-{tag}"))
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let group_bk_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, booking_group_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, $4, '2031-05-10', '2031-05-12', 100.00, 100.00, 100.00, 'pending_payment', 'unpaid') RETURNING id",
    )
    .bind(format!("BKG4-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .bind(group_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payments (uuid, booking_id, amount, currency, payment_method, status) \
         VALUES (gen_random_uuid(), $1, 100.00, 'MYR', 'card', 'completed')",
    )
    .bind(group_bk_id)
    .execute(&pool)
    .await
    .unwrap();

    let group_err = bookings_service::cancel_pending_group_by_guest(&pool, user_id, group_id, None)
        .await
        .expect_err("completed payment on group member must block group pending cancel");
    assert!(
        matches!(group_err, ApiError::Conflict(_)),
        "expected 409 Conflict for group cancel, got {group_err:?}"
    );

    let _ = sqlx::query("DELETE FROM payments WHERE booking_id = ANY($1)")
        .bind([booking_id, group_bk_id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = ANY($1)")
        .bind([booking_id, group_bk_id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM booking_groups WHERE id = $1")
        .bind(group_id)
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
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
}

// ---------------------------------------------------------------------------
// H-05: Negative booking charges rejected in handler and by PostgreSQL CHECK constraints
// ---------------------------------------------------------------------------

#[tokio::test]
async fn h05_negative_booking_charges_rejected_by_handler_and_db_constraints() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let actor_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'H05 Staff', 'staff', true, true) RETURNING id",
    )
    .bind(format!("h05_{tag}"))
    .bind(format!("h05-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let role_name = format!("h05_role_{tag}");
    grant_role_with_permissions(&pool, actor_id, &role_name, &["bookings:update"]).await;

    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("H05 {tag}"))
            .bind(format!("h05-g-{tag}@example.test"))
            .fetch_one(&pool)
            .await
            .unwrap();
    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 120.00, 2) RETURNING id",
    )
    .bind(short_code("H5"))
    .bind(format!("H05 Type {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("R5"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let booking_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, '2031-06-01', '2031-06-03', 120.00, 240.00, 240.00, 'confirmed', 'unpaid') RETURNING id",
    )
    .bind(format!("BK5-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    for bad_input in [
        BookingUpdateInput {
            extra_bed_charge: Some(-10.0),
            ..Default::default()
        },
        BookingUpdateInput {
            room_rate_override: Some(-1.0),
            ..Default::default()
        },
        BookingUpdateInput {
            extra_bed_count: Some(-1),
            ..Default::default()
        },
    ] {
        let res = update_booking_handler(
            State(pool.clone()),
            Extension(actor_id),
            Path(booking_id),
            Json(bad_input),
        )
        .await;
        assert!(
            matches!(res, Err(ApiError::BadRequest(_))),
            "negative charge in update_booking_handler must return 400 BadRequest, got {res:?}"
        );
    }

    for (sql, constraint) in [
        (
            "UPDATE bookings SET room_rate = -1 WHERE id = $1",
            "bookings_room_rate_non_negative",
        ),
        (
            "UPDATE bookings SET subtotal = -1 WHERE id = $1",
            "bookings_subtotal_non_negative",
        ),
        (
            "UPDATE bookings SET total_amount = -1 WHERE id = $1",
            "bookings_total_amount_non_negative",
        ),
        (
            "UPDATE bookings SET extra_bed_charge = -1 WHERE id = $1",
            "bookings_extra_bed_charge_non_negative",
        ),
        (
            "UPDATE bookings SET extra_bed_count = -1 WHERE id = $1",
            "bookings_extra_bed_count_non_negative",
        ),
    ] {
        let err = sqlx::query(sql)
            .bind(booking_id)
            .execute(&pool)
            .await
            .expect_err("DB CHECK constraint must reject negative column");
        let msg = err.to_string();
        assert!(
            msg.contains(constraint),
            "expected constraint '{constraint}' in error: {msg}"
        );
    }

    let _ = sqlx::query("DELETE FROM bookings WHERE id = $1")
        .bind(booking_id)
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
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
        .bind(actor_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query(
        "DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name = $1)",
    )
    .bind(&role_name)
    .execute(&pool)
    .await;
    let _ = sqlx::query("DELETE FROM roles WHERE name = $1")
        .bind(&role_name)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(actor_id)
        .execute(&pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

// ---------------------------------------------------------------------------
// H-06 / M-02 / L-01: data_transfer settings:manage gate, metadata-only preview, & export audit
// ---------------------------------------------------------------------------

#[tokio::test]
async fn h06_m02_l01_data_transfer_system_settings_and_export_audit() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let uploader_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'DT Staff', 'staff', true, true) RETURNING id",
    )
    .bind(format!("dt_{tag}"))
    .bind(format!("dt-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let exporter_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'DT Exporter', 'staff', true, true) RETURNING id",
    )
    .bind(format!("dtexp_{tag}"))
    .bind(format!("dtexp-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let role_import = format!("dt_imp_{tag}");
    grant_role_with_permissions(
        &pool,
        uploader_id,
        &role_import,
        &["data_transfer:import", "data_transfer:import_sensitive"],
    )
    .await;
    let role_exp = format!("dt_exp_{tag}");
    grant_role_with_permissions(&pool, exporter_id, &role_exp, &["data_transfer:export"]).await;

    let (jwt_imp, sid_imp) = mint_session(
        &pool,
        uploader_id,
        &format!("dt_{tag}"),
        vec!["staff".into()],
    )
    .await;
    let (jwt_exp, _) = mint_session(
        &pool,
        exporter_id,
        &format!("dtexp_{tag}"),
        vec!["staff".into()],
    )
    .await;
    let app = routes::create_router(pool.clone());

    let doc = serde_json::to_vec(&json!({
        "format": "hotel-backup",
        "version": 1,
        "kind": "business-data",
        "exportId": "31111111-2222-3333-4444-555555555555",
        "exportedAt": "2026-09-15T12:00:00Z",
        "applicationVersion": env!("CARGO_PKG_VERSION"),
        "source": {"environment": "development", "databaseProvider": "postgresql"},
        "manifest": {
            "entities": [{"name": "public.system_settings", "primaryKey": ["id"], "columns": ["id", "key", "value"]}],
            "exclusions": []
        },
        "tables": {
            "public.system_settings": [{"id": 1, "key": "hotel_name", "value": "Tampered"}]
        },
        "integrity": {
            "entities": 1,
            "rows": 1,
            "entityRows": {"public.system_settings": 1},
            "completedAt": "2026-09-15T12:00:01Z"
        }
    }))
    .unwrap();

    let (up_status, up_body) = http_call(
        &app,
        "POST",
        "/api/data-transfer/import/uploads",
        Some(&jwt_imp),
        doc,
        &[("content-type", "application/octet-stream")],
    )
    .await;
    assert_eq!(up_status, StatusCode::OK, "staging fixture must succeed");
    let up_json: Value = serde_json::from_slice(&up_body).unwrap();
    let upload_id = up_json["uploadId"].as_str().unwrap();

    // Preview without settings:manage -> metadata-only preview (existing == 0, requiresPermissions lists settings:manage)
    let (prev_status, prev_body) = http_call(
        &app,
        "POST",
        "/api/data-transfer/import/preview",
        Some(&jwt_imp),
        json!({"uploadId": upload_id}).to_string().into_bytes(),
        &[],
    )
    .await;
    assert_eq!(prev_status, StatusCode::OK);
    let prev_json: Value = serde_json::from_slice(&prev_body).unwrap();
    assert_eq!(prev_json["sensitive"], json!(true));
    let req_perms = prev_json["requiresPermissions"].as_array().unwrap();
    assert!(
        req_perms.iter().any(|p| p == "settings:manage"),
        "preview must report settings:manage requirement for public.system_settings: {prev_json}"
    );
    let entities = prev_json["entities"].as_array().unwrap();
    assert_eq!(
        entities[0]["existing"],
        json!(0),
        "unauthorized settings:manage preview must return metadata-only zero existing counts (no DB probe)"
    );
    // Keep clippy happy that ImportPreview type matches exported shape expectations.
    let _: fn() -> Option<ImportPreview> = || None;

    // Execute with step-up token but WITHOUT settings:manage -> 403 Forbidden
    let step_up =
        AuthService::issue_step_up_token(uploader_id, format!("dt_{tag}"), Some(sid_imp)).unwrap();
    let (exec_status, _) = http_call(
        &app,
        "POST",
        "/api/data-transfer/import/execute",
        Some(&jwt_imp),
        json!({"uploadId": upload_id, "mode": "merge", "onConflict": "skip", "confirm": true})
            .to_string()
            .into_bytes(),
        &[("x-step-up", &step_up)],
    )
    .await;
    assert_eq!(
        exec_status,
        StatusCode::FORBIDDEN,
        "system_settings import without settings:manage must fail with 403"
    );

    // Export writes data_export_started audit entry
    let (exp_status, _) = http_call(
        &app,
        "GET",
        "/api/data-transfer/export",
        Some(&jwt_exp),
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(exp_status, StatusCode::OK);
    let started_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE user_id = $1 AND action = 'data_export_started'",
    )
    .bind(exporter_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        started_count >= 1,
        "stream_export must persist data_export_started before streaming"
    );

    for uid in [uploader_id, exporter_id] {
        let _ = sqlx::query("DELETE FROM audit_logs WHERE user_id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
    }
    let _ = sqlx::query(
        "DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name = ANY($1))",
    )
    .bind([&role_import, &role_exp])
    .execute(&pool)
    .await;
    let _ = sqlx::query("DELETE FROM roles WHERE name = ANY($1)")
        .bind([&role_import, &role_exp])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind([uploader_id, exporter_id])
        .execute(&pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

// ---------------------------------------------------------------------------
// M-03: Email HTML sanitization & template variable allowlist
// ---------------------------------------------------------------------------

#[tokio::test]
async fn m03_communications_sanitizes_html_and_enforces_variable_allowlist() {
    let dirty = r#"<p>Hello</p><script>alert(1)</script><img src="x" onerror="fetch('https://evil')"><a href="javascript:alert(2)">Click</a>"#;
    let clean = sanitize_email_html(dirty);
    assert!(clean.contains("<p>Hello</p>"), "safe HTML must survive");
    assert!(
        !clean.contains("<script"),
        "script tag must be stripped: {clean}"
    );
    assert!(
        !clean.contains("onerror"),
        "inline handler must be stripped: {clean}"
    );
    assert!(
        !clean.contains("javascript:"),
        "javascript: URI must be stripped: {clean}"
    );

    let bad = validate_template_input(TemplateInput {
        code: "sec_m03_bad".into(),
        name: "Bad Template".into(),
        subject: "Hi {{guest_name}}".into(),
        body_html: "<p>Secret {{internal_admin_token}}</p>".into(),
        body_text: None,
        variables: Some(vec!["internal_admin_token".into()]),
        locale: None,
        category: None,
        is_active: Some(true),
    });
    assert!(
        matches!(bad, Err(ApiError::BadRequest(_))),
        "unknown template variable must be rejected, got {bad:?}"
    );

    let ok = validate_template_input(TemplateInput {
        code: "sec_m03_ok".into(),
        name: "Ok Template".into(),
        subject: "Hi {{guest_name}}".into(),
        body_html: "<p>Booking {{booking_number}} confirmed</p>".into(),
        body_text: None,
        variables: Some(vec!["guest_name".into(), "booking_number".into()]),
        locale: None,
        category: None,
        is_active: Some(true),
    });
    assert!(ok.is_ok(), "allowlisted variables must validate cleanly");
}

// ---------------------------------------------------------------------------
// M-05 / M-06 / M-14: Origin/Sec-Fetch-Site CSRF, passwordless login mask & verification cooldown
// ---------------------------------------------------------------------------

#[tokio::test]
async fn m05_m06_m14_csrf_passwordless_login_mask_and_verification_cooldown() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    // M-05: Sec-Fetch-Site cross-site & Referer checks
    let mut bad_sfs = axum::http::HeaderMap::new();
    bad_sfs.insert("sec-fetch-site", "cross-site".parse().unwrap());
    assert!(matches!(
        validate_request_origin(&bad_sfs),
        Err(ApiError::Forbidden(_))
    ));

    let mut bad_ref = axum::http::HeaderMap::new();
    bad_ref.insert(
        header::REFERER,
        "https://evil.example/form".parse().unwrap(),
    );
    assert!(matches!(
        validate_request_origin(&bad_ref),
        Err(ApiError::Forbidden(_))
    ));

    let mut good_hdrs = axum::http::HeaderMap::new();
    good_hdrs.insert("sec-fetch-site", "same-origin".parse().unwrap());
    good_hdrs.insert(header::ORIGIN, "https://app.hotel.test".parse().unwrap());
    assert!(validate_request_origin(&good_hdrs).is_ok());

    // M-06: Passwordless Google-only account returns uniform "Invalid credentials"
    let pwless_user = format!("m06_{tag}");
    let pwless_email = format!("m06-{tag}@example.test");
    let google_sub = format!("google-sub-m06-{tag}");
    let pwless_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, google_subject) \
         VALUES ($1, $2, NULL, 'Google Only', 'guest', true, true, $3) RETURNING id",
    )
    .bind(&pwless_user)
    .bind(&pwless_email)
    .bind(&google_sub)
    .fetch_one(&pool)
    .await
    .unwrap();

    let login_err = auth_service::login(
        &pool,
        LoginRequest {
            username: pwless_user.clone(),
            password: "WrongPassword123!".into(),
            totp_code: None,
        },
        Some("127.0.0.1"),
        Some("sec-audit"),
        None,
    )
    .await
    .expect_err("passwordless login must fail");
    assert!(
        matches!(login_err, ApiError::Unauthorized(ref m) if m == "Invalid credentials"),
        "passwordless login must return generic Invalid credentials, got {login_err:?}"
    );

    // M-14: Verification resend returns generic message and respects 60s cooldown
    let unv_email = format!("m14-{tag}@example.test");
    let unv_guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("M14 {tag}"))
            .bind(&unv_email)
            .fetch_one(&pool)
            .await
            .unwrap();
    let unv_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'M14 User', 'guest', $3, true, false) RETURNING id",
    )
    .bind(format!("m14_{tag}"))
    .bind(&unv_email)
    .bind(unv_guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let r1 = auth_service::resend_verification(
        &pool,
        ResendVerificationRequest {
            email: unv_email.clone(),
        },
    )
    .await
    .unwrap();
    let sent_at_1: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT email_token_expires_at FROM users WHERE id = $1")
            .bind(unv_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let queued_1: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM email_deliveries WHERE recipient_email = $1")
            .bind(&unv_email)
            .fetch_one(&pool)
            .await
            .unwrap();
    let r2 = auth_service::resend_verification(
        &pool,
        ResendVerificationRequest {
            email: unv_email.clone(),
        },
    )
    .await
    .unwrap();
    let sent_at_2: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT email_token_expires_at FROM users WHERE id = $1")
            .bind(unv_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let queued_2: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM email_deliveries WHERE recipient_email = $1")
            .bind(&unv_email)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        r1, r2,
        "resend_verification must return identical generic payloads"
    );
    assert!(
        sent_at_1.is_some(),
        "first resend must stamp email_token_expires_at"
    );
    assert_eq!(
        sent_at_1, sent_at_2,
        "immediate second resend must respect cooldown"
    );
    assert_eq!(queued_1, 1, "first resend must queue exactly one email");
    assert_eq!(
        queued_2, 1,
        "cooldown must prevent queueing duplicate verification email"
    );

    let _ = sqlx::query("DELETE FROM email_deliveries WHERE recipient_email = $1")
        .bind(&unv_email)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM audit_logs WHERE details->>'username' = ANY($1)")
        .bind([&pwless_user, &format!("m14_{tag}")])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind([pwless_id, unv_id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(unv_guest_id)
        .execute(&pool)
        .await;
}

// ---------------------------------------------------------------------------
// M-07 / M-08 / M-09: Closed business day payment block, ledger immutability & promo window
// ---------------------------------------------------------------------------

#[tokio::test]
async fn m07_m08_m09_business_date_ledger_void_and_promo_claim_window() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let actor_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'M07 Staff', 'staff', true, true) RETURNING id",
    )
    .bind(format!("m07_{tag}"))
    .bind(format!("m07-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("M07 {tag}"))
            .bind(format!("m07-g-{tag}@example.test"))
            .fetch_one(&pool)
            .await
            .unwrap();
    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(short_code("M7"))
    .bind(format!("M07 Type {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("RM7"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let booking_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, '2031-07-01', '2031-07-02', 100.00, 100.00, 100.00, 'confirmed', 'unpaid') RETURNING id",
    )
    .bind(format!("BKM7-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Ensure a closed night-audit date exists (use 2029-12-31 if not already closed, clean up afterwards if we inserted it).
    let closed_date = NaiveDate::from_ymd_opt(2029, 12, 31).unwrap();
    let audit_run_inserted: Option<i64> = {
        let already: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM night_audit_runs WHERE status = 'completed' AND audit_date >= $1)",
        )
        .bind(closed_date)
        .fetch_one(&pool)
        .await
        .unwrap();
        if already {
            None
        } else {
            let run_id: i64 = sqlx::query_scalar(
                "INSERT INTO night_audit_runs (audit_date, run_at, run_by, status) \
                 VALUES ($1, CURRENT_TIMESTAMP, $2, 'completed') RETURNING id",
            )
            .bind(closed_date)
            .bind(actor_id)
            .fetch_one(&pool)
            .await
            .unwrap();
            Some(run_id)
        }
    };

    let pay_err = payments_service::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 50.0,
            payment_method: "cash".into(),
            payment_type: Some("booking".into()),
            transaction_reference: None,
            notes: None,
            payment_date: Some(closed_date.to_string()),
            idempotency_key: format!("idem-{tag}"),
        },
    )
    .await
    .expect_err("backdated payment on closed business day must fail");
    assert!(
        matches!(pay_err, ApiError::BadRequest(ref m) if m.contains("Night audit has already closed")),
        "expected closed business day error, got {pay_err:?}"
    );
    if let Some(run_id) = audit_run_inserted {
        let _ = sqlx::query("DELETE FROM night_audit_runs WHERE id = $1")
            .bind(run_id)
            .execute(&pool)
            .await;
    }

    // M-08: voided ledger update rejected & paid amount recomputes status
    let void_ledger = ledgers_service::create_customer_ledger(
        &pool,
        actor_id,
        CustomerLedgerCreateRequest {
            company_name: format!("M08 Void {tag}"),
            company_registration_number: None,
            contact_person: None,
            contact_email: None,
            contact_phone: None,
            billing_address_line1: None,
            billing_city: None,
            billing_state: None,
            billing_postal_code: None,
            billing_country: None,
            description: "initial".into(),
            expense_type: "corporate_billing".into(),
            amount: 100.0,
            currency: Some("MYR".into()),
            booking_id: None,
            guest_id: Some(guest_id),
            invoice_date: None,
            due_date: None,
            notes: None,
            internal_notes: None,
            folio_type: None,
            transaction_type: None,
            post_type: None,
            department_code: None,
            transaction_code: None,
            room_number: None,
            posting_date: None,
            transaction_date: None,
            reference_number: None,
            tax_amount: None,
            service_charge: None,
        },
    )
    .await
    .unwrap();
    sqlx::query(
        "UPDATE customer_ledgers SET status = 'void', void_at = CURRENT_TIMESTAMP WHERE id = $1",
    )
    .bind(void_ledger.id)
    .execute(&pool)
    .await
    .unwrap();

    let empty_update = || CustomerLedgerUpdateRequest {
        company_name: None,
        company_registration_number: None,
        contact_person: None,
        contact_email: None,
        contact_phone: None,
        billing_address_line1: None,
        billing_city: None,
        billing_state: None,
        billing_postal_code: None,
        billing_country: None,
        description: Some("tamper".into()),
        expense_type: None,
        amount: None,
        currency: None,
        status: None,
        invoice_date: None,
        due_date: None,
        notes: None,
        internal_notes: None,
        post_type: None,
        department_code: None,
        transaction_code: None,
        room_number: None,
        reference_number: None,
        tax_amount: None,
        service_charge: None,
    };
    let void_err =
        ledgers_service::update_customer_ledger(&pool, void_ledger.id, actor_id, empty_update())
            .await
            .expect_err("void ledger must be immutable");
    assert!(matches!(void_err, ApiError::BadRequest(_)));

    let paid_ledger = ledgers_service::create_customer_ledger(
        &pool,
        actor_id,
        CustomerLedgerCreateRequest {
            company_name: format!("M08 Paid {tag}"),
            company_registration_number: None,
            contact_person: None,
            contact_email: None,
            contact_phone: None,
            billing_address_line1: None,
            billing_city: None,
            billing_state: None,
            billing_postal_code: None,
            billing_country: None,
            description: "paid".into(),
            expense_type: "corporate_billing".into(),
            amount: 100.0,
            currency: Some("MYR".into()),
            booking_id: None,
            guest_id: Some(guest_id),
            invoice_date: None,
            due_date: None,
            notes: None,
            internal_notes: None,
            folio_type: None,
            transaction_type: None,
            post_type: None,
            department_code: None,
            transaction_code: None,
            room_number: None,
            posting_date: None,
            transaction_date: None,
            reference_number: None,
            tax_amount: None,
            service_charge: None,
        },
    )
    .await
    .unwrap();
    sqlx::query("UPDATE customer_ledgers SET paid_amount = 100.00, status = 'paid' WHERE id = $1")
        .bind(paid_ledger.id)
        .execute(&pool)
        .await
        .unwrap();
    let mut increase = empty_update();
    increase.amount = Some(150.0);
    let updated_paid =
        ledgers_service::update_customer_ledger(&pool, paid_ledger.id, actor_id, increase)
            .await
            .unwrap();
    assert_eq!(
        updated_paid.status, "partial",
        "increasing amount on paid ledger must recompute status to partial"
    );

    // M-09: reserve_claim_capacity enforces claim_starts_at & claim_ends_at
    let mut tx = pool.begin().await.unwrap();
    let future_promo: i64 = sqlx::query_scalar(
        "INSERT INTO promotions (slug, name, status, promotion_kind, discount_type, discount_value, claim_starts_at) \
         VALUES ($1, $2, 'published', 'voucher', 'fixed_amount', 10.00, CURRENT_TIMESTAMP + interval '2 days') RETURNING id",
    )
    .bind(format!("m09f-{tag}"))
    .bind(format!("Future Promo {tag}"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let expired_promo: i64 = sqlx::query_scalar(
        "INSERT INTO promotions (slug, name, status, promotion_kind, discount_type, discount_value, claim_ends_at) \
         VALUES ($1, $2, 'published', 'voucher', 'fixed_amount', 10.00, CURRENT_TIMESTAMP - interval '2 days') RETURNING id",
    )
    .bind(format!("m09e-{tag}"))
    .bind(format!("Expired Promo {tag}"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(
        !PromotionRepository::reserve_claim_capacity(&mut tx, future_promo)
            .await
            .unwrap()
    );
    assert!(
        !PromotionRepository::reserve_claim_capacity(&mut tx, expired_promo)
            .await
            .unwrap()
    );
    tx.rollback().await.unwrap();

    let _ = sqlx::query("DELETE FROM customer_ledgers WHERE id = ANY($1)")
        .bind([void_ledger.id, paid_ledger.id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = $1")
        .bind(booking_id)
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
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM audit_logs WHERE user_id = $1")
        .bind(actor_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(actor_id)
        .execute(&pool)
        .await;
}

// ---------------------------------------------------------------------------
// M-10: Anonymous booking client_request_id bounds & replay token guards
// ---------------------------------------------------------------------------

#[tokio::test]
async fn m10_anonymous_request_id_bounds_and_replay_guards() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    assert!(validate_anonymous_client_request_id("short-123").is_err());
    assert!(validate_anonymous_client_request_id(&"a".repeat(129)).is_err());
    let valid_req = validate_anonymous_client_request_id(&format!("valid_req_id_{tag}")).unwrap();

    let email = format!("m10-{tag}@example.test");
    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("M10 {tag}"))
            .bind(&email)
            .fetch_one(&pool)
            .await
            .unwrap();
    let staff_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'M10 Staff', 'staff', true, true) RETURNING id",
    )
    .bind(format!("m10_{tag}"))
    .bind(format!("m10-s-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(short_code("M10"))
    .bind(format!("M10 Type {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("R10"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 1. Expired pre-checkin token must not replay
    let bk_expired: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status, portal_request_id, pre_checkin_token_expires_at) \
         VALUES ($1, $2, $3, '2031-08-01', '2031-08-02', 100.00, 100.00, 100.00, 'pending_payment', 'unpaid', $4, CURRENT_TIMESTAMP - interval '1 hour') RETURNING id",
    )
    .bind(format!("BKM10A-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .bind(&valid_req)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert!(
        GuestBookingRepository::find_anonymous_by_request_id(&pool, &valid_req, &email)
            .await
            .unwrap()
            .is_none(),
        "expired hold must not be returned by anonymous replay lookup"
    );

    // 2. Authenticated created_by booking must not replay anonymously
    let valid_req2 = format!("valid_req_id2_{tag}");
    let bk_auth: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status, created_by, portal_request_id, pre_checkin_token_expires_at) \
         VALUES ($1, $2, $3, '2031-08-05', '2031-08-06', 100.00, 100.00, 100.00, 'pending_payment', 'unpaid', $4, $5, CURRENT_TIMESTAMP + interval '1 hour') RETURNING id",
    )
    .bind(format!("BKM10B-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .bind(staff_id)
    .bind(&valid_req2)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert!(
        GuestBookingRepository::find_anonymous_by_request_id(&pool, &valid_req2, &email)
            .await
            .unwrap()
            .is_none(),
        "created_by IS NOT NULL booking must not be returned by anonymous replay lookup"
    );

    let _ = sqlx::query("DELETE FROM bookings WHERE id = ANY($1)")
        .bind([bk_expired, bk_auth])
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
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(staff_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
}

// ---------------------------------------------------------------------------
// L-03 / L-04 / L-05 / L-09b: Audit LIKE escape, Group Receipt GET/POST split, gRPC guest guard, Team reactivation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn l03_l04_l05_l09b_audit_like_group_receipt_grpc_and_team_reactivation() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    // L-03: LIKE metacharacters in AuditLogQuery.search are escaped literally
    let res_literal = format!("l03_lit_{tag}");
    let res_other = format!("l03_oth_{tag}");
    let a1: i64 = sqlx::query_scalar(
        "INSERT INTO audit_logs (action, resource_type) VALUES ($1, $2) RETURNING id",
    )
    .bind(format!("sec_{tag}_100%_exact"))
    .bind(&res_literal)
    .fetch_one(&pool)
    .await
    .unwrap();
    let a2: i64 = sqlx::query_scalar(
        "INSERT INTO audit_logs (action, resource_type) VALUES ($1, $2) RETURNING id",
    )
    .bind(format!("sec_{tag}_100abc_other"))
    .bind(&res_other)
    .fetch_one(&pool)
    .await
    .unwrap();

    let counts = AuditRepository::count_by_resource_type(
        &pool,
        &AuditLogQuery {
            search: Some(format!("sec_{tag}_100%")),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        counts.len(),
        1,
        "escaped LIKE search must match only literal 100%, got {counts:?}"
    );
    assert_eq!(counts[0].resource_type, res_literal);
    assert_eq!(counts[0].count, 1);

    // L-04: Group receipt GET (read-only 404, creates 0 invoices) vs POST (requires payments:create)
    let reader_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'Receipt Reader', 'staff', true, true) RETURNING id",
    )
    .bind(format!("l04_read_{tag}"))
    .bind(format!("l04r-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let reader_role = format!("l04_read_role_{tag}");
    grant_role_with_permissions(&pool, reader_id, &reader_role, &["payments:read"]).await;
    let (jwt_reader, _) = mint_session(
        &pool,
        reader_id,
        &format!("l04_read_{tag}"),
        vec!["staff".into()],
    )
    .await;

    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("L04 {tag}"))
            .bind(format!("l04-g-{tag}@example.test"))
            .fetch_one(&pool)
            .await
            .unwrap();
    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(short_code("L4"))
    .bind(format!("L04 Type {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("RL4"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let group_id: i64 = sqlx::query_scalar(
        "INSERT INTO booking_groups (group_number, guest_id, check_in_date, check_out_date, status, payment_status) \
         VALUES ($1, $2, '2031-09-01', '2031-09-02', 'active', 'paid') RETURNING id",
    )
    .bind(format!("GL4-{tag}"))
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let group_bk_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, booking_group_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, $4, '2031-09-01', '2031-09-02', 100.00, 100.00, 100.00, 'confirmed', 'paid') RETURNING id",
    )
    .bind(format!("BKL4-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .bind(group_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let app = routes::create_router(pool.clone());
    let receipt_uri = format!("/api/booking-groups/{group_id}/receipt");
    let (get_status, _) = http_call(
        &app,
        "GET",
        &receipt_uri,
        Some(&jwt_reader),
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(
        get_status,
        StatusCode::NOT_FOUND,
        "GET group receipt before issuance must return 404"
    );

    let inv_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM invoices WHERE booking_id = $1")
        .bind(group_bk_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(inv_count, 0, "GET group receipt must never create invoices");

    let (post_status, _) = http_call(
        &app,
        "POST",
        &receipt_uri,
        Some(&jwt_reader),
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(
        post_status,
        StatusCode::FORBIDDEN,
        "POST group receipt must require payments:create"
    );

    // L-05: gRPC room history RPCs and reject_guest_only reject guest users
    let guest_user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
         VALUES ($1, $2, 'x', 'L05 GuestUser', 'guest', $3, true, true) RETURNING id",
    )
    .bind(format!("l05_g_{tag}"))
    .bind(format!("l05g-{tag}@example.test"))
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id) \
         SELECT $1, id FROM roles WHERE name = 'guest' ON CONFLICT DO NOTHING",
    )
    .bind(guest_user_id)
    .execute(&pool)
    .await
    .unwrap();
    hotel_app_be::core::rbac_cache::clear_all();
    assert!(
        matches!(
            hotel_app_be::core::middleware::reject_guest_only(&pool, guest_user_id).await,
            Err(ApiError::Forbidden(_))
        ),
        "reject_guest_only must reject guest accounts"
    );
    let (jwt_guest, _) = mint_session(
        &pool,
        guest_user_id,
        &format!("l05_g_{tag}"),
        vec!["guest".into()],
    )
    .await;
    let guest_role = format!("l05_unused_{tag}");

    let grpc = RoomGrpc::new(pool.clone());
    let mut r1 = TonicRequest::new(rmpb::ListRoomStatusHistoryRequest {
        name: format!("rooms/{room_id}"),
        page_size: 10,
        page_token: String::new(),
    });
    r1.metadata_mut().insert(
        "authorization",
        format!("Bearer {jwt_guest}").parse().unwrap(),
    );
    let g1 = grpc
        .list_room_status_history(r1)
        .await
        .expect_err("guest gRPC status history must fail");
    assert_eq!(g1.code(), Code::PermissionDenied);

    let mut r2 = TonicRequest::new(rmpb::ListRoomChangeHistoryRequest {
        booking: String::new(),
        guest: String::new(),
        room: format!("rooms/{room_id}"),
        page_size: 10,
        page_token: String::new(),
    });
    r2.metadata_mut().insert(
        "authorization",
        format!("Bearer {jwt_guest}").parse().unwrap(),
    );
    let g2 = grpc
        .list_room_change_history(r2)
        .await
        .expect_err("guest gRPC change history must fail");
    assert_eq!(g2.code(), Code::PermissionDenied);

    // L-09b: Team reactivation checks actor role authority (high-priority role on team cannot be re-enabled by low-priority actor)
    let high_role = format!("l09_high_{tag}");
    let high_role_id: i64 = sqlx::query_scalar(
        "INSERT INTO roles (name, display_name, priority) VALUES ($1, $1, 900) RETURNING id",
    )
    .bind(&high_role)
    .fetch_one(&pool)
    .await
    .unwrap();
    let team_id: i64 = sqlx::query_scalar(
        "INSERT INTO teams (code, name, is_active) VALUES ($1, $2, false) RETURNING id",
    )
    .bind(format!("l09_{}", tag.chars().take(20).collect::<String>()))
    .bind(format!("L09 Team {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO team_roles (team_id, role_id) VALUES ($1, $2)")
        .bind(team_id)
        .bind(high_role_id)
        .execute(&pool)
        .await
        .unwrap();

    let reactivate_err = teams_service::update_team(
        &pool,
        reader_id,
        team_id,
        TeamUpdateInput {
            name: None,
            description: None,
            is_active: Some(true),
        },
    )
    .await
    .expect_err("low-privilege actor cannot reactivate team holding higher-priority role");
    assert!(
        matches!(reactivate_err, ApiError::Forbidden(_)),
        "expected Forbidden on team reactivation, got {reactivate_err:?}"
    );

    let _ = sqlx::query("DELETE FROM team_roles WHERE team_id = $1")
        .bind(team_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM teams WHERE id = $1")
        .bind(team_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM roles WHERE id = $1")
        .bind(high_role_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = $1")
        .bind(group_bk_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM booking_groups WHERE id = $1")
        .bind(group_id)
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
    for uid in [reader_id, guest_user_id] {
        let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
    }
    let _ = sqlx::query(
        "DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name = ANY($1))",
    )
    .bind([&reader_role, &guest_role])
    .execute(&pool)
    .await;
    let _ = sqlx::query("DELETE FROM roles WHERE name = ANY($1)")
        .bind([&reader_role, &guest_role])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind([reader_id, guest_user_id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM audit_logs WHERE id = ANY($1)")
        .bind([a1, a2])
        .execute(&pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

// ---------------------------------------------------------------------------
// Wave-2 Security Regressions (W2-01, W2-02, W2-05, W2-11, W2-12, W2-14)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn w2_01_guest_portal_verify_requires_email_and_blocks_account_holders() {
    use hotel_app_be::modules::guest_portal::models::GuestPortalVerifyRequest;
    use hotel_app_be::modules::guest_portal::service as guest_portal_service;

    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let today = hotel_app_be::core::db::hotel_today(&pool)
        .await
        .expect("hotel_today");
    let check_in = today + Duration::days(2);
    let check_out = today + Duration::days(4);

    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(short_code("W1"))
    .bind(format!("W201 Type {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("RW1"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let room2_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("RW2"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let guest_email = format!("w2-01-g-{tag}@example.test");
    let guest_name = format!("W201 Guest {tag}");
    let g1: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(&guest_name)
            .bind(&guest_email)
            .fetch_one(&pool)
            .await
            .unwrap();
    let bk1_num = format!("BKW201A-{tag}");
    let bk1_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, $4, $5, 100.00, 200.00, 200.00, 'confirmed', 'unpaid') RETURNING id",
    )
    .bind(&bk1_num)
    .bind(g1)
    .bind(room_id)
    .bind(check_in)
    .bind(check_out)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Missing email must fail generic 401 when guest has an email on file.
    let missing_email_err = guest_portal_service::verify_guest_booking(
        &pool,
        GuestPortalVerifyRequest {
            booking_number: bk1_num.clone(),
            name: guest_name.clone(),
            email: None,
        },
    )
    .await
    .expect_err("missing email must fail when guest email exists");
    assert!(matches!(missing_email_err, ApiError::Unauthorized(_)));

    // Wrong email must fail generic 401.
    let wrong_email_err = guest_portal_service::verify_guest_booking(
        &pool,
        GuestPortalVerifyRequest {
            booking_number: bk1_num.clone(),
            name: guest_name.clone(),
            email: Some("wrong@example.test".to_string()),
        },
    )
    .await
    .expect_err("wrong email must fail");
    assert!(matches!(wrong_email_err, ApiError::Unauthorized(_)));

    // Matching email (trimmed, case-insensitive) succeeds and issues a token.
    let issued = guest_portal_service::verify_guest_booking(
        &pool,
        GuestPortalVerifyRequest {
            booking_number: bk1_num.clone(),
            name: guest_name.clone(),
            email: Some(format!("  {}  ", guest_email.to_ascii_uppercase())),
        },
    )
    .await
    .expect("matching email must verify");

    // Once the guest holds an active account (legacy users.guest_id), both /verify and /auto-checkin fail 403.
    let u1: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
         VALUES ($1, $2, 'hash', 'Registered Guest', 'guest', $3, true, true) RETURNING id",
    )
    .bind(format!("w201_u1_{tag}"))
    .bind(&guest_email)
    .bind(g1)
    .fetch_one(&pool)
    .await
    .unwrap();

    let blocked_verify = guest_portal_service::verify_guest_booking(
        &pool,
        GuestPortalVerifyRequest {
            booking_number: bk1_num.clone(),
            name: guest_name.clone(),
            email: Some(guest_email.clone()),
        },
    )
    .await
    .expect_err("registered guest must be refused by verify_guest_booking");
    assert!(matches!(blocked_verify, ApiError::Forbidden(_)));

    let blocked_auto = guest_portal_service::auto_checkin_by_token(&pool, &issued.token)
        .await
        .expect_err("registered guest must be refused by auto_checkin_by_token");
    assert!(matches!(blocked_auto, ApiError::Forbidden(_)));

    // Multi-guest user_guests link also blocks anonymous portal verification.
    let g2_email = format!("w2-01-g2-{tag}@example.test");
    let g2_name = format!("W201 Guest2 {tag}");
    let g2: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(&g2_name)
            .bind(&g2_email)
            .fetch_one(&pool)
            .await
            .unwrap();
    let u2: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'hash', 'Linked Multi Guest', 'guest', true, true) RETURNING id",
    )
    .bind(format!("w201_u2_{tag}"))
    .bind(format!("w201-u2-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_guests (user_id, guest_id) VALUES ($1, $2)")
        .bind(u2)
        .bind(g2)
        .execute(&pool)
        .await
        .unwrap();
    let bk2_num = format!("BKW201B-{tag}");
    let bk2_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, $4, $5, 100.00, 200.00, 200.00, 'confirmed', 'unpaid') RETURNING id",
    )
    .bind(&bk2_num)
    .bind(g2)
    .bind(room2_id)
    .bind(check_in)
    .bind(check_out)
    .fetch_one(&pool)
    .await
    .unwrap();

    let blocked_multi = guest_portal_service::verify_guest_booking(
        &pool,
        GuestPortalVerifyRequest {
            booking_number: bk2_num,
            name: g2_name,
            email: Some(g2_email),
        },
    )
    .await
    .expect_err("user_guests-linked guest must be refused");
    assert!(matches!(blocked_multi, ApiError::Forbidden(_)));

    let _ = sqlx::query("DELETE FROM user_guests WHERE user_id = $1")
        .bind(u2)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind([u1, u2])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = ANY($1)")
        .bind([bk1_id, bk2_id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id = ANY($1)")
        .bind([room_id, room2_id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(rt_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = ANY($1)")
        .bind([g1, g2])
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn w2_02_update_complimentary_blocks_checked_in_and_cancelled_bookings() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let staff_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'hash', 'W202 Staff', 'staff', true, true) RETURNING id",
    )
    .bind(format!("w202_staff_{tag}"))
    .bind(format!("w202-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let role_name = format!("w202_role_{tag}");
    grant_role_with_permissions(&pool, staff_id, &role_name, &["bookings:update"]).await;
    let (jwt_staff, _) = mint_session(
        &pool,
        staff_id,
        &format!("w202_staff_{tag}"),
        vec!["staff".into()],
    )
    .await;

    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("W202 {tag}"))
            .bind(format!("w202-g-{tag}@example.test"))
            .fetch_one(&pool)
            .await
            .unwrap();
    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(short_code("W2"))
    .bind(format!("W202 Type {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let r1_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'occupied', true) RETURNING id",
    )
    .bind(short_code("W2A"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let r2_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("W2B"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let bk_checked_in: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, is_complimentary, complimentary_reason, \
             complimentary_nights, payment_status) \
         VALUES ($1, $2, $3, '2031-10-01', '2031-10-04', 100.00, 200.00, 200.00, 'checked_in', true, 'Orig', 1, 'unpaid') RETURNING id",
    )
    .bind(format!("BKW202CI-{tag}"))
    .bind(guest_id)
    .bind(r1_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let bk_cancelled: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, is_complimentary, complimentary_reason, \
             complimentary_nights, payment_status) \
         VALUES ($1, $2, $3, '2031-10-01', '2031-10-04', 100.00, 200.00, 200.00, 'voided', true, 'Orig', 1, 'unpaid') RETURNING id",
    )
    .bind(format!("BKW202CA-{tag}"))
    .bind(guest_id)
    .bind(r2_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let app = routes::create_router(pool.clone());

    for (bk_id, payload) in [
        (
            bk_checked_in,
            json!({
                "complimentary_start_date": "2031-10-01",
                "complimentary_end_date": "2031-10-03",
                "complimentary_reason": "Tampered dates"
            }),
        ),
        (
            bk_checked_in,
            json!({ "complimentary_reason": "Tampered reason" }),
        ),
        (
            bk_cancelled,
            json!({ "complimentary_reason": "Cancelled mutation" }),
        ),
    ] {
        let (status, _) = http_call(
            &app,
            "PATCH",
            &format!("/api/bookings/{bk_id}/complimentary"),
            Some(&jwt_staff),
            payload.to_string().into_bytes(),
            &[("content-type", "application/json")],
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "checked_in / cancelled complimentary updates must return 400"
        );
    }

    let persisted_reason: Option<String> =
        sqlx::query_scalar("SELECT complimentary_reason FROM bookings WHERE id = $1")
            .bind(bk_checked_in)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(persisted_reason.as_deref(), Some("Orig"));

    let _ = sqlx::query("DELETE FROM bookings WHERE id = ANY($1)")
        .bind([bk_checked_in, bk_cancelled])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id = ANY($1)")
        .bind([r1_id, r2_id])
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
    let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
        .bind(staff_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
        .bind(staff_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query(
        "DELETE FROM role_permissions WHERE role_id = (SELECT id FROM roles WHERE name = $1)",
    )
    .bind(&role_name)
    .execute(&pool)
    .await;
    let _ = sqlx::query("DELETE FROM roles WHERE name = $1")
        .bind(&role_name)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(staff_id)
        .execute(&pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

#[tokio::test]
async fn w2_05_desktop_local_guard_blocks_rebinding_and_enforces_token() {
    let app = Router::new()
        .route("/health", axum::routing::get(|| async { "ok" }))
        .route("/uploads/test.png", axum::routing::get(|| async { "img" }))
        .route(
            "/api/private",
            axum::routing::get(|| async { "secret" }).options(|| async { "ok" }),
        )
        .route(
            "/api/updates/socket",
            axum::routing::get(|| async { "ws-ok" }).post(|| async { "ws-ok" }),
        )
        .layer(axum::middleware::from_fn(|req, next| {
            routes::enforce_desktop_local_guard_with(true, Some("desktop-secret-123"), req, next)
        }));

    let evil_req = Request::builder()
        .method("GET")
        .uri("/api/private")
        .header(header::HOST, "evil.example:3030")
        .header("x-desktop-client-token", "desktop-secret-123")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(evil_req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let evil_health = Request::builder()
        .method("GET")
        .uri("/health")
        .header(header::HOST, "evil.example:3030")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(evil_health).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let missing_token = Request::builder()
        .method("GET")
        .uri("/api/private")
        .header(header::HOST, "127.0.0.1:3030")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(missing_token).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let wrong_token = Request::builder()
        .method("GET")
        .uri("/api/private")
        .header(header::HOST, "localhost:3030")
        .header("x-desktop-client-token", "wrong-secret")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(wrong_token).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let valid_req = Request::builder()
        .method("GET")
        .uri("/api/private")
        .header(header::HOST, "[::1]:3030")
        .header("x-desktop-client-token", "desktop-secret-123")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(valid_req).await.unwrap().status(),
        StatusCode::OK
    );

    let options_req = Request::builder()
        .method("OPTIONS")
        .uri("/api/private")
        .header(header::HOST, "evil.example")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(options_req).await.unwrap().status(),
        StatusCode::OK
    );

    let ok_health = Request::builder()
        .method("GET")
        .uri("/health")
        .header(header::HOST, "localhost:3030")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(ok_health).await.unwrap().status(),
        StatusCode::OK
    );

    let ok_uploads = Request::builder()
        .method("GET")
        .uri("/uploads/test.png")
        .header(header::HOST, "127.0.0.1:3030")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(ok_uploads).await.unwrap().status(),
        StatusCode::OK
    );

    let private_ws_bypass = Request::builder()
        .method("GET")
        .uri("/api/private")
        .header(header::HOST, "127.0.0.1:3030")
        .header(header::UPGRADE, "WebSocket")
        .header(header::CONNECTION, "Upgrade")
        .header(header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone()
            .oneshot(private_ws_bypass)
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED,
        "arbitrary non-websocket API routes must not bypass desktop client token guard via Upgrade header"
    );

    let ws_missing_key = Request::builder()
        .method("GET")
        .uri("/api/updates/socket")
        .header(header::HOST, "127.0.0.1:3030")
        .header(header::UPGRADE, "websocket")
        .header(header::CONNECTION, "Upgrade")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(ws_missing_key).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let ws_post = Request::builder()
        .method("POST")
        .uri("/api/updates/socket")
        .header(header::HOST, "127.0.0.1:3030")
        .header(header::UPGRADE, "websocket")
        .header(header::CONNECTION, "Upgrade")
        .header(header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(ws_post).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let ok_ws = Request::builder()
        .method("GET")
        .uri("/api/updates/socket")
        .header(header::HOST, "127.0.0.1:3030")
        .header(header::UPGRADE, "WebSocket")
        .header(header::CONNECTION, "keep-alive, Upgrade")
        .header(header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==")
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(ok_ws).await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn w2_11_guest_only_blocked_from_notifications_search_and_realtime() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let guest_user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'hash', 'W211 Guest Only', 'guest', true, true) RETURNING id",
    )
    .bind(format!("w211_guest_{tag}"))
    .bind(format!("w211-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id) \
         SELECT $1, id FROM roles WHERE name = 'guest' \
         ON CONFLICT DO NOTHING",
    )
    .bind(guest_user_id)
    .execute(&pool)
    .await
    .unwrap();
    hotel_app_be::core::rbac_cache::clear_all();
    let (jwt_guest, _) = mint_session(
        &pool,
        guest_user_id,
        &format!("w211_guest_{tag}"),
        vec!["guest".into()],
    )
    .await;

    let app = routes::create_router(pool.clone());

    for (method, path) in [
        ("GET", "/api/system/notifications"),
        ("POST", "/api/system/notifications/1/read"),
        ("POST", "/api/system/notifications/read-all"),
        ("GET", "/api/search?q=room"),
    ] {
        let (status, _) = http_call(&app, method, path, Some(&jwt_guest), Vec::new(), &[]).await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "guest-only user must receive 403 on {method} {path}"
        );
    }

    {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback listener for ws check");
        let addr = listener.local_addr().unwrap();
        let ws_app = app.clone();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                ws_app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        });

        let mut stream = tokio::net::TcpStream::connect(addr)
            .await
            .expect("connect ws test listener");
        let raw_req = format!(
            "GET /api/updates/socket HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Connection: Upgrade\r\n\
             Upgrade: websocket\r\n\
             Sec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\n\
             Sec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Protocol: hotel-updates, {jwt_guest}\r\n\r\n"
        );
        stream.write_all(raw_req.as_bytes()).await.unwrap();
        let mut buf = [0_u8; 512];
        let n = stream.read(&mut buf).await.unwrap();
        let response_head = String::from_utf8_lossy(&buf[..n]);
        let status_line = response_head.lines().next().unwrap_or("");
        assert!(
            status_line.starts_with("HTTP/1.1 403"),
            "guest-only user must receive 403 on /api/updates/socket, got: {status_line}"
        );
        server_task.abort();
    }

    let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
        .bind(guest_user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
        .bind(guest_user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(guest_user_id)
        .execute(&pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

#[tokio::test]
async fn w2_12_data_transfer_owner_isolation_and_export_cache_headers() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let user_a: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, is_super_admin) \
         VALUES ($1, $2, 'hash', 'W212 Staff A', 'staff', true, true, false) RETURNING id",
    )
    .bind(format!("w212_a_{tag}"))
    .bind(format!("w212-a-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let user_b: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, is_super_admin) \
         VALUES ($1, $2, 'hash', 'W212 Staff B', 'staff', true, true, false) RETURNING id",
    )
    .bind(format!("w212_b_{tag}"))
    .bind(format!("w212-b-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let role_name = format!("w212_role_{tag}");
    let perms = [
        "data_transfer:import",
        "data_transfer:export",
        "audit:export",
    ];
    grant_role_with_permissions(&pool, user_a, &role_name, &perms).await;
    grant_role_with_permissions(&pool, user_b, &role_name, &perms).await;
    let (jwt_a, _) = mint_session(
        &pool,
        user_a,
        &format!("w212_a_{tag}"),
        vec!["staff".into()],
    )
    .await;
    let (jwt_b, _) = mint_session(
        &pool,
        user_b,
        &format!("w212_b_{tag}"),
        vec!["staff".into()],
    )
    .await;

    let doc = serde_json::to_vec(&json!({
        "format": "hotel-backup",
        "version": 1,
        "kind": "business-data",
        "exportId": uuid::Uuid::new_v4().to_string(),
        "exportedAt": "2026-10-01T00:00:00Z",
        "applicationVersion": "0.3.0",
        "source": { "environment": "development", "databaseProvider": "postgresql" },
        "manifest": { "entities": [{ "name": "public.amenities", "primaryKey": ["id"], "columns": [] }], "exclusions": [] },
        "tables": { "public.amenities": [] },
        "integrity": { "entities": 1, "rows": 0, "entityRows": { "public.amenities": 0 }, "completedAt": "2026-10-01T00:00:01Z" }
    }))
    .unwrap();

    let app = routes::create_router(pool.clone());
    let (up_status, up_body) = http_call(
        &app,
        "POST",
        "/api/data-transfer/import/uploads",
        Some(&jwt_a),
        doc,
        &[("content-type", "application/octet-stream")],
    )
    .await;
    assert_eq!(up_status, StatusCode::OK);
    let up_json: Value = serde_json::from_slice(&up_body).unwrap();
    let upload_id = up_json["uploadId"].as_str().unwrap();

    let (b_prev, _) = http_call(
        &app,
        "POST",
        "/api/data-transfer/import/preview",
        Some(&jwt_b),
        json!({ "uploadId": upload_id }).to_string().into_bytes(),
        &[],
    )
    .await;
    assert_eq!(
        b_prev,
        StatusCode::FORBIDDEN,
        "staff B must not preview staff A's upload"
    );

    let (b_exec, _) = http_call(
        &app,
        "POST",
        "/api/data-transfer/import/execute",
        Some(&jwt_b),
        json!({ "uploadId": upload_id, "mode": "merge", "onConflict": "skip", "confirm": true })
            .to_string()
            .into_bytes(),
        &[],
    )
    .await;
    assert_eq!(
        b_exec,
        StatusCode::FORBIDDEN,
        "staff B must not execute staff A's upload"
    );

    let (b_del, _) = http_call(
        &app,
        "DELETE",
        &format!("/api/data-transfer/import/uploads/{upload_id}"),
        Some(&jwt_b),
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(
        b_del,
        StatusCode::FORBIDDEN,
        "staff B must not delete staff A's upload"
    );

    let (a_exec, a_exec_body) = http_call(
        &app,
        "POST",
        "/api/data-transfer/import/execute",
        Some(&jwt_a),
        json!({ "uploadId": upload_id, "mode": "merge", "onConflict": "skip", "confirm": true })
            .to_string()
            .into_bytes(),
        &[],
    )
    .await;
    assert_eq!(a_exec, StatusCode::ACCEPTED);
    let job_json: Value = serde_json::from_slice(&a_exec_body).unwrap();
    let job_id = job_json["jobId"].as_str().unwrap();

    let (b_job, _) = http_call(
        &app,
        "GET",
        &format!("/api/data-transfer/import/jobs/{job_id}"),
        Some(&jwt_b),
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(
        b_job,
        StatusCode::FORBIDDEN,
        "staff B must not read staff A's import job"
    );

    // Export endpoints must disable proxy/browser caching.
    for path in [
        "/api/data-transfer/export?scope=standard",
        "/api/audit-logs/export/csv",
        "/api/audit-logs/export/json",
    ] {
        let mut req = Request::builder()
            .method("GET")
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {jwt_a}"))
            .body(Body::empty())
            .unwrap();
        req.extensions_mut().insert(ConnectInfo(PEER_ADDR));
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "export route {path} must succeed"
        );
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("private, no-store"),
            "missing Cache-Control: private, no-store on {path}"
        );
        assert_eq!(
            resp.headers()
                .get(header::PRAGMA)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache"),
            "missing Pragma: no-cache on {path}"
        );
    }

    let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = ANY($1)")
        .bind([user_a, user_b])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = ANY($1)")
        .bind([user_a, user_b])
        .execute(&pool)
        .await;
    let _ = sqlx::query(
        "DELETE FROM role_permissions WHERE role_id = (SELECT id FROM roles WHERE name = $1)",
    )
    .bind(&role_name)
    .execute(&pool)
    .await;
    let _ = sqlx::query("DELETE FROM roles WHERE name = $1")
        .bind(&role_name)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind([user_a, user_b])
        .execute(&pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

#[tokio::test]
async fn w2_14_refresh_token_reuse_revokes_session_and_logs_audit() {
    use hotel_app_be::modules::auth::models::RefreshTokenRequest;

    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'hash', 'W214 User', 'staff', true, true) RETURNING id",
    )
    .bind(format!("w214_{tag}"))
    .bind(format!("w214-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let t0 = AuthService::generate_refresh_token();
    let sid = AuthService::store_refresh_token(
        &pool,
        user_id,
        &t0,
        30,
        Some("127.0.0.1"),
        Some("w2-14-test"),
        None,
    )
    .await
    .expect("store initial refresh token");

    let rotated = auth_service::refresh_token(
        &pool,
        RefreshTokenRequest {
            refresh_token: t0.clone(),
        },
    )
    .await
    .expect("first refresh must rotate token");
    let t1 = rotated.refresh_token;
    assert_ne!(t1, t0);

    // Replaying t0 must fail and immediately revoke the entire session.
    let replay_err = auth_service::refresh_token(&pool, RefreshTokenRequest { refresh_token: t0 })
        .await
        .expect_err("reused prior refresh token must be rejected");
    assert!(matches!(replay_err, ApiError::Unauthorized(_)));

    // Subsequent use of t1 must now also fail because the session is revoked.
    let sibling_err = auth_service::refresh_token(&pool, RefreshTokenRequest { refresh_token: t1 })
        .await
        .expect_err("legitimate sibling refresh token must fail after reuse detection");
    assert!(matches!(sibling_err, ApiError::Unauthorized(_)));

    let is_revoked: bool =
        sqlx::query_scalar("SELECT is_revoked FROM refresh_tokens WHERE id = $1::uuid")
            .bind(&sid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(is_revoked, "session row must be revoked after reuse");

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE user_id = $1 AND action = 'refresh_token_reused'",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        audit_count >= 1,
        "refresh_token_reused audit row must be recorded"
    );

    let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM audit_logs WHERE user_id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
}

fn sha256_hex(input: &str) -> String {
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[tokio::test]
async fn w2_15_logout_verify_email_invite_and_team_guards() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("W215Guest {tag}"))
            .bind(format!("w215g-{tag}@example.test"))
            .fetch_one(&pool)
            .await
            .unwrap();
    let guest_uid: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, guest_id) \
         VALUES ($1, $2, 'hash', 'W215 Guest', 'guest', true, true, $3) RETURNING id",
    )
    .bind(format!("w215_g_{tag}"))
    .bind(format!("w215gu-{tag}@example.test"))
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Logout must preserve guest_portal_sessions while another active refresh session exists,
    // and delete them once the final refresh session for that user logs out.
    let rt1 = AuthService::generate_refresh_token();
    let rt2 = AuthService::generate_refresh_token();
    AuthService::store_refresh_token(&pool, guest_uid, &rt1, 1, None, None, None)
        .await
        .unwrap();
    AuthService::store_refresh_token(&pool, guest_uid, &rt2, 1, None, None, None)
        .await
        .unwrap();
    let portal_hash = sha256_hex(&format!("portal-{tag}"));
    hotel_app_be::modules::guest_portal::session_repository::GuestPortalSessionRepository::create_session(
        &pool,
        guest_id,
        &portal_hash,
        Utc::now() + Duration::hours(2),
    )
    .await
    .unwrap();

    auth_service::logout(
        &pool,
        hotel_app_be::models::RefreshTokenRequest { refresh_token: rt1 },
        None,
        None,
    )
    .await
    .unwrap();
    let remaining_after_first: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM guest_portal_sessions WHERE guest_id = $1 AND token_hash = $2",
    )
    .bind(guest_id)
    .bind(&portal_hash)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        remaining_after_first, 1,
        "portal session should persist while another active refresh session exists"
    );

    auth_service::logout(
        &pool,
        hotel_app_be::models::RefreshTokenRequest { refresh_token: rt2 },
        None,
        None,
    )
    .await
    .unwrap();
    let remaining_after_last: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM guest_portal_sessions WHERE guest_id = $1")
            .bind(guest_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        remaining_after_last, 0,
        "logging out last refresh session must revoke guest_portal_sessions"
    );

    // verify_email_token must reject staff invites, inactive guests, and soft-deleted guests.
    let tok_staff = format!("stafftok-{tag}");
    let tok_inact = format!("inacttok-{tag}");
    let tok_del = format!("deltok-{tag}");
    let tok_ok = format!("oktok-{tag}");
    let tok_susp_inv = format!("suspinv-{tag}");

    let staff_uid: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, \
             email_verification_token, email_token_expires_at) \
         VALUES ($1, $2, 'hash', 'Staff Invite', 'staff', true, false, $3, CURRENT_TIMESTAMP + INTERVAL '1 hour') RETURNING id",
    )
    .bind(format!("w215_s_{tag}"))
    .bind(format!("w215s-{tag}@example.test"))
    .bind(sha256_hex(&tok_staff))
    .fetch_one(&pool)
    .await
    .unwrap();
    let inact_uid: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, \
             email_verification_token, email_token_expires_at) \
         VALUES ($1, $2, 'hash', 'Inactive Guest', 'guest', false, false, $3, CURRENT_TIMESTAMP + INTERVAL '1 hour') RETURNING id",
    )
    .bind(format!("w215_i_{tag}"))
    .bind(format!("w215i-{tag}@example.test"))
    .bind(sha256_hex(&tok_inact))
    .fetch_one(&pool)
    .await
    .unwrap();
    let del_uid: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, deleted_at, \
             email_verification_token, email_token_expires_at) \
         VALUES ($1, $2, 'hash', 'Deleted Guest', 'guest', true, false, CURRENT_TIMESTAMP, $3, CURRENT_TIMESTAMP + INTERVAL '1 hour') RETURNING id",
    )
    .bind(format!("w215_d_{tag}"))
    .bind(format!("w215d-{tag}@example.test"))
    .bind(sha256_hex(&tok_del))
    .fetch_one(&pool)
    .await
    .unwrap();
    let ok_uid: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, \
             email_verification_token, email_token_expires_at) \
         VALUES ($1, $2, 'hash', 'Valid Guest', 'guest', true, false, $3, CURRENT_TIMESTAMP + INTERVAL '1 hour') RETURNING id",
    )
    .bind(format!("w215_ok_{tag}"))
    .bind(format!("w215ok-{tag}@example.test"))
    .bind(sha256_hex(&tok_ok))
    .fetch_one(&pool)
    .await
    .unwrap();
    let susp_inv_uid: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, \
             email_verification_token, email_token_expires_at) \
         VALUES ($1, $2, 'hash', 'Suspended Staff', 'staff', false, false, $3, CURRENT_TIMESTAMP + INTERVAL '1 hour') RETURNING id",
    )
    .bind(format!("w215_si_{tag}"))
    .bind(format!("w215si-{tag}@example.test"))
    .bind(sha256_hex(&tok_susp_inv))
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(
        AuthService::verify_email_token(&pool, &tok_staff)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        AuthService::verify_email_token(&pool, &tok_inact)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        AuthService::verify_email_token(&pool, &tok_del)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        AuthService::verify_email_token(&pool, &tok_ok)
            .await
            .unwrap(),
        Some(ok_uid)
    );
    assert_eq!(
        hotel_app_be::modules::users::repository::UserRepository::accept_invitation(
            &pool,
            &sha256_hex(&tok_susp_inv),
            "new-hash",
        )
        .await
        .unwrap(),
        None,
        "suspended invited staff must not activate password"
    );

    // Teams: is_lead must return false for inactive & deleted teams; remove_member 404s on deleted teams.
    let t_deleted_id: i64 = sqlx::query_scalar(
        "INSERT INTO teams (code, name, is_active, deleted_at) VALUES ($1, $2, true, CURRENT_TIMESTAMP) RETURNING id",
    )
    .bind(format!("w215td_{}", &tag[..tag.len().min(16)]))
    .bind(format!("W215 Deleted Team {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let t_inactive_id: i64 = sqlx::query_scalar(
        "INSERT INTO teams (code, name, is_active) VALUES ($1, $2, false) RETURNING id",
    )
    .bind(format!("w215ti_{}", &tag[..tag.len().min(16)]))
    .bind(format!("W215 Inactive Team {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    for tid in [t_deleted_id, t_inactive_id] {
        sqlx::query("INSERT INTO team_members (team_id, user_id, is_lead) VALUES ($1, $2, true)")
            .bind(tid)
            .bind(staff_uid)
            .execute(&pool)
            .await
            .unwrap();
    }
    assert!(
        !hotel_app_be::modules::teams::repository::TeamRepository::is_lead(
            &pool,
            t_deleted_id,
            staff_uid
        )
        .await
        .unwrap()
    );
    assert!(
        !hotel_app_be::modules::teams::repository::TeamRepository::is_lead(
            &pool,
            t_inactive_id,
            staff_uid
        )
        .await
        .unwrap()
    );
    let remove_err = teams_service::remove_member(&pool, staff_uid, t_deleted_id, staff_uid).await;
    assert!(
        matches!(remove_err, Err(ApiError::NotFound(_))),
        "soft-deleted team remove_member must return 404: {remove_err:?}"
    );

    for tid in [t_deleted_id, t_inactive_id] {
        let _ = sqlx::query("DELETE FROM team_members WHERE team_id = $1")
            .bind(tid)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM teams WHERE id = $1")
            .bind(tid)
            .execute(&pool)
            .await;
    }
    for uid in [
        guest_uid,
        staff_uid,
        inact_uid,
        del_uid,
        ok_uid,
        susp_inv_uid,
    ] {
        let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM audit_logs WHERE user_id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
    }
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn w2_16_complimentary_void_voucher_return_and_booking_state_guards() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let staff_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'hash', 'W216 Staff', 'staff', true, true) RETURNING id",
    )
    .bind(format!("w216_s_{tag}"))
    .bind(format!("w216s-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let role_name = format!("w216_role_{tag}");
    grant_role_with_permissions(&pool, staff_id, &role_name, &["bookings:update"]).await;

    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("W216Guest {tag}"))
            .bind(format!("w216g-{tag}@example.test"))
            .fetch_one(&pool)
            .await
            .unwrap();
    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 150.00, 2) RETURNING id",
    )
    .bind(short_code("W6"))
    .bind(format!("W216 Type {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let room1_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("W6A"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let room2_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("W6B"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 1. Complimentary void atomically sets status = 'comp_void', blocks duplicate credit minting,
    // and blocks reactivation via confirm_reactivated_booking_and_reserve_room.
    let comp_bk_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, is_complimentary, complimentary_nights, payment_status) \
         VALUES ($1, $2, $3, '2032-02-01', '2032-02-03', 150.00, 300.00, 0.00, 'voided', true, 2, 'unpaid') RETURNING id",
    )
    .bind(format!("W216CMP-{tag}"))
    .bind(guest_id)
    .bind(room1_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let comp_bk = hotel_app_be::modules::bookings::helpers::fetch_booking_by_id(&pool, comp_bk_id)
        .await
        .unwrap();

    let mut tx1 = pool.begin().await.unwrap();
    let n1 = hotel_app_be::modules::bookings::restore_complimentary_credits_tx(&mut tx1, &comp_bk)
        .await
        .unwrap();
    tx1.commit().await.unwrap();
    assert_eq!(n1, 2);

    let comp_bk_reloaded =
        hotel_app_be::modules::bookings::helpers::fetch_booking_by_id(&pool, comp_bk_id)
            .await
            .unwrap();
    assert_eq!(comp_bk_reloaded.status.as_str(), "comp_void");

    let mut tx2 = pool.begin().await.unwrap();
    let n2 = hotel_app_be::modules::bookings::restore_complimentary_credits_tx(&mut tx2, &comp_bk)
        .await
        .unwrap();
    tx2.commit().await.unwrap();
    assert_eq!(n2, 0, "repeat restore must not double-mint credits");

    let avail_nights: i32 = sqlx::query_scalar(
        "SELECT nights_available FROM guest_complimentary_credits WHERE guest_id = $1 AND room_type_id = $2",
    )
    .bind(guest_id)
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(avail_nights, 2);

    let reactivate_err =
        hotel_app_be::modules::bookings::confirm_reactivated_booking_and_reserve_room(
            &pool, comp_bk_id, room1_id,
        )
        .await;
    assert!(
        matches!(reactivate_err, Err(ApiError::BadRequest(_))),
        "reactivating a complimentary booking must be rejected: {reactivate_err:?}"
    );

    // 2. return_unpaid_single_room_voucher_tx restores total_amount, clears discount_amount, and shifts allocations.
    let v_bk_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, discount_amount, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, '2032-03-01', '2032-03-03', 150.00, 300.00, 60.00, 240.00, 'confirmed', 'unpaid') RETURNING id",
    )
    .bind(format!("W216VCH-{tag}"))
    .bind(guest_id)
    .bind(room2_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let promo_id: i64 = sqlx::query_scalar(
        "INSERT INTO promotions (slug, name, status, promotion_kind, discount_type, discount_value) \
         VALUES ($1, $2, 'published', 'voucher', 'fixed_amount', 60.00) RETURNING id",
    )
    .bind(format!("w216-promo-{tag}"))
    .bind(format!("W216 Promo {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let voucher_id: i64 = sqlx::query_scalar(
        "INSERT INTO vouchers (promotion_id, guest_id, code, status, source, redeemed_at) \
         VALUES ($1, $2, $3, 'redeemed', 'admin_issue', CURRENT_TIMESTAMP) RETURNING id",
    )
    .bind(promo_id)
    .bind(guest_id)
    .bind(format!("W216V{tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let redemption_id: i64 = sqlx::query_scalar(
        "INSERT INTO voucher_redemptions (voucher_id, promotion_id, booking_id, guest_id, status, \
             gross_subtotal, discount_type, discount_value, discount_amount, net_total) \
         VALUES ($1, $2, $3, $4, 'applied', 300.00, 'fixed_amount', 60.00, 60.00, 240.00) RETURNING id",
    )
    .bind(voucher_id)
    .bind(promo_id)
    .bind(v_bk_id)
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO voucher_redemption_allocations (redemption_id, booking_id, stay_date, gross_amount, discount_amount, net_amount) \
         VALUES ($1, $2, '2032-03-01', 150.00, 30.00, 120.00), ($1, $2, '2032-03-02', 150.00, 30.00, 120.00)",
    )
    .bind(redemption_id)
    .bind(v_bk_id)
    .execute(&pool)
    .await
    .unwrap();

    let mut tx_v = pool.begin().await.unwrap();
    let returned = hotel_app_be::modules::booking_groups::voucher_resplit::return_unpaid_single_room_voucher_tx(
        &mut tx_v,
        v_bk_id,
        "test return",
    )
    .await
    .unwrap();
    tx_v.commit().await.unwrap();
    assert!(returned);

    let (restored_total, restored_disc): (Decimal, Option<Decimal>) =
        sqlx::query_as("SELECT total_amount, discount_amount FROM bookings WHERE id = $1")
            .bind(v_bk_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(restored_total, Decimal::new(30000, 2));
    assert_eq!(restored_disc.unwrap_or(Decimal::ZERO), Decimal::ZERO);
    let alloc_disc: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(discount_amount), 0) FROM voucher_redemption_allocations WHERE booking_id = $1",
    )
    .bind(v_bk_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(alloc_disc, Decimal::ZERO);

    // 3. Booking PATCH immutability & invalid status transitions via update_booking_handler.
    let comp_void_patch = update_booking_handler(
        State(pool.clone()),
        Extension(staff_id),
        Path(comp_bk_id),
        Json(BookingUpdateInput {
            special_requests: Some("tamper comp_void".to_string()),
            ..Default::default()
        }),
    )
    .await;
    assert!(matches!(comp_void_patch, Err(ApiError::BadRequest(_))));

    let direct_checkin = update_booking_handler(
        State(pool.clone()),
        Extension(staff_id),
        Path(v_bk_id),
        Json(BookingUpdateInput {
            status: Some("checked_in".to_string()),
            ..Default::default()
        }),
    )
    .await;
    assert!(matches!(direct_checkin, Err(ApiError::BadRequest(_))));

    sqlx::query("UPDATE bookings SET status = 'checked_out' WHERE id = $1")
        .bind(v_bk_id)
        .execute(&pool)
        .await
        .unwrap();
    let reopen_err = update_booking_handler(
        State(pool.clone()),
        Extension(staff_id),
        Path(v_bk_id),
        Json(BookingUpdateInput {
            status: Some("confirmed".to_string()),
            ..Default::default()
        }),
    )
    .await;
    assert!(matches!(reopen_err, Err(ApiError::BadRequest(_))));

    let _ = sqlx::query("DELETE FROM voucher_redemption_allocations WHERE booking_id = $1")
        .bind(v_bk_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM voucher_redemptions WHERE booking_id = $1")
        .bind(v_bk_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM vouchers WHERE id = $1")
        .bind(voucher_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM promotions WHERE id = $1")
        .bind(promo_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guest_complimentary_credits WHERE guest_id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM booking_history WHERE booking_id = ANY($1)")
        .bind([comp_bk_id, v_bk_id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = ANY($1)")
        .bind([comp_bk_id, v_bk_id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id = ANY($1)")
        .bind([room1_id, room2_id])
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
    let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
        .bind(staff_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query(
        "DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name = $1)",
    )
    .bind(&role_name)
    .execute(&pool)
    .await;
    let _ = sqlx::query("DELETE FROM roles WHERE name = $1")
        .bind(&role_name)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(staff_id)
        .execute(&pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

#[tokio::test]
async fn w2_17_payment_revenue_night_audit_loyalty_rooms_and_pagination_guards() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let mgr_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'hash', 'W217 Mgr', 'staff', true, true) RETURNING id",
    )
    .bind(format!("w217_m_{tag}"))
    .bind(format!("w217m-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let upd_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, 'hash', 'W217 HK', 'staff', true, true) RETURNING id",
    )
    .bind(format!("w217_u_{tag}"))
    .bind(format!("w217u-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id")
            .bind(format!("W217G {tag}"))
            .bind(format!("w217g-{tag}@example.test"))
            .fetch_one(&pool)
            .await
            .unwrap();
    let guest_uid: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, guest_id) \
         VALUES ($1, $2, 'hash', 'W217 Guest', 'guest', true, true, $3) RETURNING id",
    )
    .bind(format!("w217_g_{tag}"))
    .bind(format!("w217gu-{tag}@example.test"))
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let mgr_role = format!("w217_mgr_{tag}");
    let upd_role = format!("w217_upd_{tag}");
    grant_role_with_permissions(&pool, mgr_id, &mgr_role, &["rooms:manage"]).await;
    grant_role_with_permissions(&pool, upd_id, &upd_role, &["rooms:update"]).await;
    let (jwt_mgr, _) = mint_session(
        &pool,
        mgr_id,
        &format!("w217_m_{tag}"),
        vec!["admin".into()],
    )
    .await;
    let (jwt_upd, _) = mint_session(
        &pool,
        upd_id,
        &format!("w217_u_{tag}"),
        vec!["staff".into()],
    )
    .await;

    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 120.00, 2) RETURNING id",
    )
    .bind(short_code("W7"))
    .bind(format!("W217 Type {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(short_code("W7R"))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Terminal booking payment rejections & closed default business-date check.
    let bk_void_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, '2032-04-01', '2032-04-03', 120.00, 240.00, 240.00, 'voided', 'unpaid') RETURNING id",
    )
    .bind(format!("W217V-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let cp_err = payments_service::create_payment(
        &pool,
        mgr_id,
        hotel_app_be::modules::payments::models::PaymentRequest {
            booking_id: bk_void_id,
            payment_method: hotel_app_be::constants::PaymentMethod::Cash,
            amount: Some(50.0),
            transaction_reference: None,
            card_last_four: None,
            card_brand: None,
            bank_name: None,
            account_reference: None,
            notes: None,
            idempotency_key: format!("w217cp-{tag}"),
        },
    )
    .await;
    assert!(matches!(cp_err, Err(ApiError::BadRequest(_))));

    let rp_err = payments_service::record_payment(
        &pool,
        mgr_id,
        RecordPaymentRequest {
            booking_id: bk_void_id,
            amount: 50.0,
            payment_method: "cash".into(),
            payment_type: Some("booking".into()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: format!("w217rp-{tag}"),
        },
    )
    .await;
    assert!(matches!(rp_err, Err(ApiError::BadRequest(_))));

    let ref_err = hotel_app_be::modules::payments::repository::PaymentRepository::refund_deposit(
        &pool,
        mgr_id,
        bk_void_id,
        "cash",
        Decimal::new(1000, 2),
        None,
        None,
    )
    .await;
    assert!(matches!(ref_err, Err(ApiError::BadRequest(_))));

    let forf_err = hotel_app_be::modules::payments::repository::PaymentRepository::forfeit_deposit(
        &pool,
        mgr_id,
        bk_void_id,
        Decimal::new(1000, 2),
        "test",
        None,
    )
    .await;
    assert!(matches!(forf_err, Err(ApiError::BadRequest(_))));

    // Omitting payment_date must fail when hotel_today itself is already closed.
    let bk_open_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, '2032-05-01', '2032-05-03', 120.00, 240.00, 240.00, 'confirmed', 'unpaid') RETURNING id",
    )
    .bind(format!("W217O-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let hotel_today = hotel_app_be::core::db::hotel_today(&pool).await.unwrap();
    let closed_today_id: i64 = sqlx::query_scalar(
        "INSERT INTO night_audit_runs (audit_date, run_at, run_by, status) \
         VALUES ($1, CURRENT_TIMESTAMP, $2, 'completed') RETURNING id",
    )
    .bind(hotel_today)
    .bind(mgr_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let omitted_date_err = payments_service::record_payment(
        &pool,
        mgr_id,
        RecordPaymentRequest {
            booking_id: bk_open_id,
            amount: 50.0,
            payment_method: "cash".into(),
            payment_type: Some("booking".into()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: format!("w217od-{tag}"),
        },
    )
    .await;
    let _ = sqlx::query("DELETE FROM night_audit_runs WHERE id = $1")
        .bind(closed_today_id)
        .execute(&pool)
        .await;
    assert!(
        matches!(omitted_date_err, Err(ApiError::BadRequest(ref m)) if m.contains("Night audit has already closed")),
        "omitting payment_date when today is closed must fail: {omitted_date_err:?}"
    );

    // RevenueRepository::pipeline collected must exclude completed payments on voided bookings.
    let range = hotel_app_be::modules::revenue::validation::RevenueRange {
        from: hotel_today - Duration::days(1),
        to: hotel_today + Duration::days(1),
    };
    let before_sum = hotel_app_be::modules::revenue::repository::RevenueRepository::pipeline(
        &pool,
        &range,
        hotel_today,
    )
    .await
    .unwrap();
    let ghost_pay_id: i64 = sqlx::query_scalar(
        "INSERT INTO payments (booking_id, amount, payment_method, payment_type, status) \
         VALUES ($1, 123.45, 'cash', 'booking', 'completed') RETURNING id",
    )
    .bind(bk_void_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let after_sum = hotel_app_be::modules::revenue::repository::RevenueRepository::pipeline(
        &pool,
        &range,
        hotel_today,
    )
    .await
    .unwrap();
    assert_eq!(after_sum.collected, before_sum.collected);

    // Night audit generate_journal_sections retains closed-day void reversal even on a voided booking.
    let closed_day = NaiveDate::from_ymd_opt(2032, 6, 10).unwrap();
    let reversal_day = NaiveDate::from_ymd_opt(2032, 6, 11).unwrap();
    let rev_pay_id: i64 = sqlx::query_scalar(
        "INSERT INTO payments (booking_id, amount, payment_method, payment_type, status, \
             void_reason, void_reversal_date, created_at) \
         VALUES ($1, 88.00, 'cash', 'booking', 'void', 'Voided on open day', $2, \
             ($3::date::timestamp + INTERVAL '12 hours') AT TIME ZONE 'UTC') RETURNING id",
    )
    .bind(bk_void_id)
    .bind(reversal_day)
    .bind(closed_day)
    .fetch_one(&pool)
    .await
    .unwrap();
    let closed_sections =
        hotel_app_be::modules::night_audit::repository::generate_journal_sections(
            &pool, closed_day, false,
        )
        .await;
    assert!(
        closed_sections
            .iter()
            .flat_map(|s| &s.entries)
            .any(|e| e.debit == Decimal::new(8800, 2)),
        "closed-day journal must keep original voided payment line when void_reversal_date is set"
    );
    let rev_sections = hotel_app_be::modules::night_audit::repository::generate_journal_sections(
        &pool,
        reversal_day,
        false,
    )
    .await;
    assert!(
        rev_sections.iter().flat_map(|s| &s.entries).any(|e| {
            e.entry_type.starts_with("payment_")
                && e.credit == Decimal::new(8800, 2)
                && e.description
                    .as_deref()
                    .is_some_and(|d| d.contains("Voided on open day"))
        }),
        "reversal-day journal must include void reversal even though booking is voided"
    );

    // Loyalty guest_rewards_handler forces include_inactive = Some(false).
    let inactive_reward_name = format!("Hidden Reward {tag}");
    let inactive_reward_id: i64 = sqlx::query_scalar(
        "INSERT INTO loyalty_rewards (name, category, points_cost, is_active) \
         VALUES ($1, 'fixture', 100, false) RETURNING id",
    )
    .bind(&inactive_reward_name)
    .fetch_one(&pool)
    .await
    .unwrap();
    let Json(rewards_list) = hotel_app_be::modules::loyalty::handlers::guest_rewards_handler(
        State(pool.clone()),
        Extension(guest_uid),
        axum::extract::Query(hotel_app_be::modules::loyalty::models::LoyaltyRewardQuery {
            include_inactive: Some(true),
            category: None,
        }),
    )
    .await
    .unwrap();
    assert!(
        !rewards_list.iter().any(|r| r.id == inactive_reward_id),
        "guest rewards handler must never return inactive rewards"
    );

    // Rooms price validation & rooms:manage enforcement.
    let app = routes::create_router(pool.clone());
    let (neg_status, _) = http_call(
        &app,
        "POST",
        "/api/rooms",
        Some(&jwt_mgr),
        json!({
            "room_number": short_code("W7N"),
            "room_type": rt_id.to_string(),
            "room_type_id": rt_id,
            "price_per_night": -10.0,
            "max_occupancy": 2
        })
        .to_string()
        .into_bytes(),
        &[],
    )
    .await;
    assert_eq!(neg_status, StatusCode::BAD_REQUEST);

    let (hk_price_status, _) = http_call(
        &app,
        "PATCH",
        &format!("/api/rooms/{room_id}"),
        Some(&jwt_upd),
        json!({ "price_per_night": 199.0 }).to_string().into_bytes(),
        &[("content-type", "application/json")],
    )
    .await;
    assert_eq!(hk_price_status, StatusCode::FORBIDDEN);

    let (hk_rt_status, _) = http_call(
        &app,
        "PATCH",
        &format!("/api/room-types/{rt_id}"),
        Some(&jwt_upd),
        json!({ "name": "Tampered" }).to_string().into_bytes(),
        &[("content-type", "application/json")],
    )
    .await;
    assert_eq!(hk_rt_status, StatusCode::FORBIDDEN);

    let (hk_bulk_status, _) = http_call(
        &app,
        "POST",
        "/api/room-type-prices/bulk-preview",
        Some(&jwt_upd),
        json!({
            "room_type_ids": [rt_id],
            "fields": ["base_price"],
            "method": "percent",
            "value": 10.0
        })
        .to_string()
        .into_bytes(),
        &[],
    )
    .await;
    assert_eq!(hk_bulk_status, StatusCode::FORBIDDEN);

    // Pagination overflow clamping.
    let (lim, off) = hotel_app_be::modules::guest_portal::models::GuestPortalPageQuery {
        page: Some(i64::MAX),
        per_page: Some(100),
        search: None,
    }
    .limit_offset();
    assert_eq!(lim, 100);
    assert_eq!(off, (100_000 - 1) * 100);

    let _ = sqlx::query("DELETE FROM loyalty_rewards WHERE id = $1")
        .bind(inactive_reward_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM payments WHERE id = ANY($1)")
        .bind([ghost_pay_id, rev_pay_id])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = ANY($1)")
        .bind([bk_void_id, bk_open_id])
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
    for uid in [mgr_id, upd_id, guest_uid] {
        let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(uid)
            .execute(&pool)
            .await;
    }
    for rn in [&mgr_role, &upd_role] {
        let _ = sqlx::query(
            "DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name = $1)",
        )
        .bind(rn)
        .execute(&pool)
        .await;
        let _ = sqlx::query("DELETE FROM roles WHERE name = $1")
            .bind(rn)
            .execute(&pool)
            .await;
    }
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
    hotel_app_be::core::rbac_cache::clear_all();
}

mod round2_regressions {
    use super::*;
    use hotel_app_be::constants::PaymentMethod;
    use hotel_app_be::core::db::hotel_today;
    use hotel_app_be::grpc::pb::hotel::common::v1::Money as PbMoney;
    use hotel_app_be::grpc::pb::hotel::guests::v1 as gpb;
    use hotel_app_be::grpc::pb::hotel::guests::v1::guest_service_server::GuestService;
    use hotel_app_be::grpc::pb::hotel::rooms::v1::room_type_service_server::RoomTypeService;
    use hotel_app_be::grpc::{GuestGrpc, RoomTypeGrpc};
    use hotel_app_be::models::{
        BookingUpdateInput, CustomerLedgerCreateRequest, CustomerLedgerPaymentRequest,
        CustomerLedgerUpdateRequest, LedgerVoidRequest, LoginRequest,
    };
    use hotel_app_be::modules::auth::repository::NewGoogleAccountConsent;
    use hotel_app_be::modules::booking_groups::voucher_resplit::return_unpaid_single_room_voucher_tx;
    use hotel_app_be::modules::bookings::models::{
        CheckInPaymentRecord, UpdateComplimentaryRequest,
    };
    use hotel_app_be::modules::bookings::{
        convert_complimentary_to_credits_handler, group_actions, reconcile_booking_deposit_tx,
        record_checkin_payment_tx, record_online_checkin_payment_tx, remove_complimentary_handler,
        restore_complimentary_credits_tx, update_complimentary_handler,
    };
    use hotel_app_be::modules::communications::models::{
        PreferenceUpdateInput, SubscriptionUpdateInput,
    };
    use hotel_app_be::modules::communications::service as comms_service;
    use hotel_app_be::modules::consent::models::{ConsentAcceptance, ConsentDocument};
    use hotel_app_be::modules::consent::service::ConsentContext;
    use hotel_app_be::modules::ekyc::models::{EkycListQuery, EkycVerification};
    use hotel_app_be::modules::ekyc::repository::EkycRepository;
    use hotel_app_be::modules::ekyc::validation::{differences_for_record, validate_transition};
    use hotel_app_be::modules::guest_booking::group::{
        GroupDiscountRequest, GroupQuoteRequest, GroupRoomRequest, quote_group,
    };
    use hotel_app_be::modules::guest_portal::repository::GuestPortalRepository;
    use hotel_app_be::modules::ledgers::service as ledgers_svc;
    use hotel_app_be::modules::night_audit::repository::generate_journal_sections;
    use hotel_app_be::modules::passkey::repository::PasskeyRepository;
    use hotel_app_be::modules::payments::models::PaymentRequest;
    use hotel_app_be::modules::payments::repository::PaymentRepository;
    use hotel_app_be::modules::payments::service as payments_svc;
    use hotel_app_be::modules::revenue::repository::RevenueRepository;
    use hotel_app_be::modules::revenue::validation::RevenueRange;
    use hotel_app_be::modules::users::models::UserUpdateInput;
    use hotel_app_be::modules::users::service as users_svc;
    use hotel_app_be::services::google_identity::GoogleIdentity;

    fn authed_req<T>(msg: T, jwt: &str) -> TonicRequest<T> {
        let mut req = TonicRequest::new(msg);
        req.metadata_mut()
            .insert("authorization", format!("Bearer {jwt}").parse().unwrap());
        req
    }

    #[tokio::test]
    async fn r2_track_a_grpc_auth_mask_and_price_preservation() {
        let Some((pool, _guard)) = setup_pg().await else {
            return;
        };
        ensure_test_config();
        let tag = uniq_tag();

        let staff_update_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, 'x', 'R2A Updater', 'staff', true, true) RETURNING id",
        )
        .bind(format!("r2a_upd_{tag}"))
        .bind(format!("r2a-upd-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .unwrap();
        let staff_full_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, 'x', 'R2A Full', 'staff', true, true) RETURNING id",
        )
        .bind(format!("r2a_full_{tag}"))
        .bind(format!("r2a-full-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .unwrap();

        let role_upd = format!("r2a_upd_role_{tag}");
        let role_full = format!("r2a_full_role_{tag}");
        grant_role_with_permissions(
            &pool,
            staff_update_id,
            &role_upd,
            &["rooms:update", "guests:update"],
        )
        .await;
        grant_role_with_permissions(
            &pool,
            staff_full_id,
            &role_full,
            &[
                "rooms:update",
                "rooms:manage",
                "guests:update",
                "guests:reveal",
            ],
        )
        .await;

        let (jwt_upd, _) = mint_session(
            &pool,
            staff_update_id,
            &format!("r2a_upd_{tag}"),
            vec![role_upd.clone()],
        )
        .await;
        let (jwt_full, _) = mint_session(
            &pool,
            staff_full_id,
            &format!("r2a_full_{tag}"),
            vec![role_full.clone()],
        )
        .await;

        let rt_id: i64 = sqlx::query_scalar(
            "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 180.00, 2) RETURNING id",
        )
        .bind(short_code("R2A"))
        .bind(format!("R2A Type {tag}"))
        .fetch_one(&pool)
        .await
        .unwrap();
        let room_id: i64 = sqlx::query_scalar(
            "INSERT INTO rooms (room_number, room_type_id, status, is_active, custom_price) \
             VALUES ($1, $2, 'available', true, 240.00) RETURNING id",
        )
        .bind(short_code("RA"))
        .bind(rt_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let guest_id: i64 = sqlx::query_scalar(
            "INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id",
        )
        .bind(format!("R2A Guest {tag}"))
        .bind(format!("r2a-g-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .unwrap();

        let room_grpc = RoomGrpc::new(pool.clone());
        let rt_grpc = RoomTypeGrpc::new(pool.clone());
        let guest_grpc = GuestGrpc::new(pool.clone());

        // 1. `rooms:update` alone cannot change `price_per_night` via UpdateRoom.
        let price_err = room_grpc
            .update_room(authed_req(
                rmpb::UpdateRoomRequest {
                    room: Some(rmpb::Room {
                        name: format!("rooms/{room_id}"),
                        price_per_night: Some(PbMoney {
                            amount_minor: 5000,
                            currency_code: "MYR".into(),
                        }),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["price_per_night".into()],
                    }),
                    request_id: format!("r2a-p-{tag}"),
                },
                &jwt_upd,
            ))
            .await
            .expect_err("price_per_night via UpdateRoom must require rooms:manage");
        assert_eq!(price_err.code(), Code::PermissionDenied);

        // 2. Non-price UpdateRoom with `rooms:update` succeeds and preserves custom_price.
        room_grpc
            .update_room(authed_req(
                rmpb::UpdateRoomRequest {
                    room: Some(rmpb::Room {
                        name: format!("rooms/{room_id}"),
                        notes: "clean".into(),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["notes".into()],
                    }),
                    request_id: format!("r2a-n-{tag}"),
                },
                &jwt_upd,
            ))
            .await
            .expect("non-price UpdateRoom must succeed");
        let saved_custom_price: Option<Decimal> =
            sqlx::query_scalar("SELECT custom_price FROM rooms WHERE id = $1")
                .bind(room_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            saved_custom_price,
            Some(d("240.00")),
            "non-price UpdateRoom must preserve existing custom_price"
        );

        // 3. `UpdateRoomType` requires `rooms:manage`.
        let rt_err = rt_grpc
            .update_room_type(authed_req(
                rmpb::UpdateRoomTypeRequest {
                    room_type: Some(rmpb::RoomType {
                        name: format!("roomTypes/{rt_id}"),
                        description: "updated".into(),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["description".into()],
                    }),
                    request_id: format!("r2a-rt-{tag}"),
                },
                &jwt_upd,
            ))
            .await
            .expect_err("UpdateRoomType must deny rooms:update-only caller");
        assert_eq!(rt_err.code(), Code::PermissionDenied);

        rt_grpc
            .update_room_type(authed_req(
                rmpb::UpdateRoomTypeRequest {
                    room_type: Some(rmpb::RoomType {
                        name: format!("roomTypes/{rt_id}"),
                        description: "updated".into(),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["description".into()],
                    }),
                    request_id: format!("r2a-rt2-{tag}"),
                },
                &jwt_full,
            ))
            .await
            .expect("UpdateRoomType must allow rooms:manage caller");

        // 4. `UpdateGuest` requires `guests:reveal` for PII fields (id_number).
        let guest_err = guest_grpc
            .update_guest(authed_req(
                gpb::UpdateGuestRequest {
                    guest: Some(gpb::Guest {
                        name: format!("guests/{guest_id}"),
                        id_number: Some("A12345678".into()),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["id_number".into()],
                    }),
                    request_id: format!("r2a-g-{tag}"),
                },
                &jwt_upd,
            ))
            .await
            .expect_err("UpdateGuest with id_number must require guests:reveal");
        assert_eq!(guest_err.code(), Code::PermissionDenied);

        guest_grpc
            .update_guest(authed_req(
                gpb::UpdateGuestRequest {
                    guest: Some(gpb::Guest {
                        name: format!("guests/{guest_id}"),
                        id_number: Some("A12345678".into()),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["id_number".into()],
                    }),
                    request_id: format!("r2a-g2-{tag}"),
                },
                &jwt_full,
            ))
            .await
            .expect("UpdateGuest with guests:reveal must succeed");

        let _ = sqlx::query("DELETE FROM rooms WHERE id = $1")
            .bind(room_id)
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
        for uid in [staff_update_id, staff_full_id] {
            let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
                .bind(uid)
                .execute(&pool)
                .await;
            let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
                .bind(uid)
                .execute(&pool)
                .await;
            let _ = sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(uid)
                .execute(&pool)
                .await;
        }
        for rn in [&role_upd, &role_full] {
            let _ = sqlx::query("DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name = $1)").bind(rn).execute(&pool).await;
            let _ = sqlx::query("DELETE FROM roles WHERE name = $1")
                .bind(rn)
                .execute(&pool)
                .await;
        }
        hotel_app_be::core::rbac_cache::clear_all();
    }

    #[tokio::test]
    async fn r2_track_b_auth_rbac_google_and_passkey_invariants() {
        let Some((pool, _guard)) = setup_pg().await else {
            return;
        };
        ensure_test_config();
        let tag = uniq_tag();
        let pw = "R2B!Str0ngPass";
        let pw_hash = AuthService::hash_password(pw).await.unwrap();

        // 1. Lockout predicate: future locked_until with is_locked=false AND is_locked=true with NULL locked_until.
        let lock_user: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, is_locked, locked_until) \
             VALUES ($1, $2, $3, 'R2B Lock', 'staff', true, true, false, CURRENT_TIMESTAMP + INTERVAL '10 minutes') RETURNING id",
        )
        .bind(format!("r2b_lock_{tag}"))
        .bind(format!("r2b-lock-{tag}@example.test"))
        .bind(&pw_hash)
        .fetch_one(&pool)
        .await
        .unwrap();

        let err_until = auth_service::login(
            &pool,
            LoginRequest {
                username: format!("r2b_lock_{tag}"),
                password: pw.into(),
                totp_code: None,
            },
            None,
            None,
            None,
        )
        .await;
        assert!(
            matches!(err_until, Err(ApiError::TooManyRequests(_))),
            "locked_until > NOW() with is_locked=false must block login: {err_until:?}"
        );

        sqlx::query("UPDATE users SET is_locked = true, locked_until = NULL WHERE id = $1")
            .bind(lock_user)
            .execute(&pool)
            .await
            .unwrap();
        let err_flag = auth_service::login(
            &pool,
            LoginRequest {
                username: format!("r2b_lock_{tag}"),
                password: pw.into(),
                totp_code: None,
            },
            None,
            None,
            None,
        )
        .await;
        assert!(
            matches!(err_flag, Err(ApiError::Unauthorized(_))),
            "is_locked=true with NULL locked_until must block login: {err_flag:?}"
        );

        // 2. Refresh rejects unverified user, and revokes+rejects expired-2FA user.
        let refresh_unver_tok = AuthService::generate_refresh_token();
        sqlx::query("UPDATE users SET is_locked = false, locked_until = NULL, is_verified = false WHERE id = $1")
            .bind(lock_user)
            .execute(&pool)
            .await
            .unwrap();
        let _sid_unver = AuthService::store_refresh_token(
            &pool,
            lock_user,
            &refresh_unver_tok,
            7,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        let unver_refresh = auth_service::refresh_token(
            &pool,
            hotel_app_be::models::RefreshTokenRequest {
                refresh_token: refresh_unver_tok.clone(),
            },
        )
        .await;
        assert!(
            matches!(unver_refresh, Err(ApiError::Unauthorized(_))),
            "refresh must reject unverified account: {unver_refresh:?}"
        );

        // Give lock_user an admin role (2FA required) created > 14 days ago -> TwoFactorPolicy::Expired
        sqlx::query(
            "UPDATE users SET is_verified = true, two_factor_enabled = false, \
             created_at = CURRENT_TIMESTAMP - INTERVAL '30 days' WHERE id = $1",
        )
        .bind(lock_user)
        .execute(&pool)
        .await
        .unwrap();
        let role_2fa = format!("admin_{tag}");
        // Use seeded `admin` role for policy check if present, else verify role-based policy:
        sqlx::query(
            "INSERT INTO user_roles (user_id, role_id) \
             SELECT $1, id FROM roles WHERE name = 'admin' ON CONFLICT DO NOTHING",
        )
        .bind(lock_user)
        .execute(&pool)
        .await
        .unwrap();
        let prev_2fa_setting: String = sqlx::query_scalar(
            "SELECT value FROM system_settings WHERE key = 'require_two_factor_roles'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let prev_grace_days: String = sqlx::query_scalar(
            "SELECT value FROM system_settings WHERE key = 'require_two_factor_grace_days'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE system_settings SET value = 'admin' WHERE key = 'require_two_factor_roles'",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE system_settings SET value = '0' WHERE key = 'require_two_factor_grace_days'",
        )
        .execute(&pool)
        .await
        .unwrap();
        hotel_app_be::core::settings_cache::clear_key("require_two_factor_roles");
        hotel_app_be::core::settings_cache::clear_key("require_two_factor_grace_days");
        hotel_app_be::core::rbac_cache::clear_all();

        let exp_refresh = auth_service::refresh_token(
            &pool,
            hotel_app_be::models::RefreshTokenRequest {
                refresh_token: refresh_unver_tok.clone(),
            },
        )
        .await;

        let _ = sqlx::query(
            "UPDATE system_settings SET value = $1 WHERE key = 'require_two_factor_roles'",
        )
        .bind(&prev_2fa_setting)
        .execute(&pool)
        .await;
        let _ = sqlx::query(
            "UPDATE system_settings SET value = $1 WHERE key = 'require_two_factor_grace_days'",
        )
        .bind(&prev_grace_days)
        .execute(&pool)
        .await;
        hotel_app_be::core::settings_cache::clear_key("require_two_factor_roles");
        hotel_app_be::core::settings_cache::clear_key("require_two_factor_grace_days");

        assert!(
            matches!(exp_refresh, Err(ApiError::TwoFactorEnrollmentRequired)),
            "refresh must enforce TwoFactorPolicy::Expired: {exp_refresh:?}"
        );
        let active_after_2fa_exp: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM refresh_tokens WHERE user_id = $1 AND is_revoked = false",
        )
        .bind(lock_user)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            active_after_2fa_exp, 0,
            "expired 2FA grace must revoke the refresh token"
        );

        // 3. `revoke_user_session` cleans last portal session; `revoke_all_user_tokens` clears two_factor_challenges.
        let guest_id: i64 = sqlx::query_scalar(
            "INSERT INTO guests (nick_name, email, state) VALUES ($1, $2, 'OldState') RETURNING id",
        )
        .bind(format!("R2B Guest {tag}"))
        .bind(format!("r2b-g-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .unwrap();
        let guest_user: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
             VALUES ($1, $2, $3, 'R2B GuestUser', 'guest', $4, true, true) RETURNING id",
        )
        .bind(format!("r2b_gu_{tag}"))
        .bind(format!("r2b-g-{tag}@example.test"))
        .bind(&pw_hash)
        .bind(guest_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let g_tok = AuthService::generate_refresh_token();
        let g_sid =
            AuthService::store_refresh_token(&pool, guest_user, &g_tok, 7, None, None, None)
                .await
                .unwrap();
        sqlx::query(
            "INSERT INTO guest_portal_sessions (guest_id, token_hash, expires_at) \
             VALUES ($1, $2, CURRENT_TIMESTAMP + INTERVAL '1 hour')",
        )
        .bind(guest_id)
        .bind(format!("portal-hash-{tag}"))
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            AuthService::revoke_user_session(&pool, guest_user, &g_sid)
                .await
                .unwrap()
        );
        let remaining_portal: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM guest_portal_sessions WHERE guest_id = $1")
                .bind(guest_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            remaining_portal, 0,
            "revoking last refresh session must clear guest_portal_sessions"
        );

        sqlx::query(
            "INSERT INTO two_factor_challenges (user_id, challenge_code, purpose, expires_at) \
             VALUES ($1, $2, 'login', CURRENT_TIMESTAMP + INTERVAL '5 minutes')",
        )
        .bind(lock_user)
        .bind(format!("chal-{tag}"))
        .execute(&pool)
        .await
        .unwrap();
        AuthService::revoke_all_user_tokens(&pool, lock_user)
            .await
            .unwrap();
        let remaining_chal: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM two_factor_challenges WHERE user_id = $1")
                .bind(lock_user)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            remaining_chal, 0,
            "revoke_all_user_tokens must delete pending two_factor_challenges"
        );

        // 4. users::service::update_user: blocks self-edit, non-staff targets, and temporary-role horizon escalation.
        let actor_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, $3, 'R2B Actor', 'staff', true, true) RETURNING id",
        )
        .bind(format!("r2b_act_{tag}"))
        .bind(format!("r2b-act-{tag}@example.test"))
        .bind(&pw_hash)
        .fetch_one(&pool)
        .await
        .unwrap();
        let target_staff: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, $3, 'R2B Target', 'staff', true, true) RETURNING id",
        )
        .bind(format!("r2b_tgt_{tag}"))
        .bind(format!("r2b-tgt-{tag}@example.test"))
        .bind(&pw_hash)
        .fetch_one(&pool)
        .await
        .unwrap();

        let mgr_role = format!("r2b_mgr_{tag}");
        let mgr_role_id =
            grant_role_with_permissions(&pool, actor_id, &mgr_role, &["users:update"]).await;
        // Actor's role expires in 1 day, while target holds the role indefinitely -> outlives actor.
        sqlx::query("UPDATE roles SET priority = 90 WHERE id = $1")
            .bind(mgr_role_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE user_roles SET expires_at = CURRENT_TIMESTAMP + INTERVAL '1 day' WHERE user_id = $1 AND role_id = $2",
        )
        .bind(actor_id)
        .bind(mgr_role_id)
        .execute(&pool)
        .await
        .unwrap();
        let sub_role = format!("r2b_sub_{tag}");
        let sub_role_id = grant_role_with_permissions(&pool, target_staff, &sub_role, &[]).await;
        sqlx::query("UPDATE roles SET priority = 10 WHERE id = $1")
            .bind(sub_role_id)
            .execute(&pool)
            .await
            .unwrap();
        hotel_app_be::core::rbac_cache::clear_all();

        let upd_input = || UserUpdateInput {
            username: None,
            email: Some(format!("r2b-upd-{tag}@example.test")),
            full_name: Some("Edited".into()),
            phone: None,
            is_active: None,
            password: None,
        };
        let self_err = users_svc::update_user(&pool, actor_id, actor_id, upd_input()).await;
        assert!(
            matches!(self_err, Err(ApiError::BadRequest(_))),
            "self-edit must be rejected by users::service::update_user: {self_err:?}"
        );
        let guest_tgt_err = users_svc::update_user(&pool, actor_id, guest_user, upd_input()).await;
        assert!(
            matches!(
                guest_tgt_err,
                Err(ApiError::NotFound(_))
                    | Err(ApiError::BadRequest(_))
                    | Err(ApiError::Forbidden(_))
            ),
            "non-staff user must not be editable via staff update_user: {guest_tgt_err:?}"
        );
        let horizon_err = users_svc::update_user(&pool, actor_id, target_staff, upd_input()).await;
        assert!(
            matches!(horizon_err, Err(ApiError::Forbidden(_))),
            "actor with expiring role must not manage user with longer/indefinite role: {horizon_err:?}"
        );

        // 5. Google squatter quarantine when unverified email belongs to a user with a booking,
        //    plus unbooked guest PII `state` scrub.
        let rt_id: i64 = sqlx::query_scalar(
            "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
        )
        .bind(short_code("R2B"))
        .bind(format!("R2B Type {tag}"))
        .fetch_one(&pool)
        .await
        .unwrap();
        let room_id: i64 = sqlx::query_scalar(
            "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
        )
        .bind(short_code("RB"))
        .bind(rt_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let squat_email = format!("r2b-squat-{tag}@example.test");
        let squat_guest: i64 = sqlx::query_scalar(
            "INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id",
        )
        .bind(format!("Squat Booking Guest {tag}"))
        .bind(&squat_email)
        .fetch_one(&pool)
        .await
        .unwrap();
        let squat_user: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
             VALUES ($1, $2, $3, 'Squatter', 'guest', $4, true, false) RETURNING id",
        )
        .bind(format!("r2b_sq_{tag}"))
        .bind(&squat_email)
        .bind(&pw_hash)
        .bind(squat_guest)
        .fetch_one(&pool)
        .await
        .unwrap();
        let squat_bk: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, room_rate, subtotal, total_amount, status, payment_status) \
             VALUES ($1, $2, $3, '2032-04-01', '2032-04-02', 100.00, 100.00, 100.00, 'confirmed', 'unpaid') RETURNING id",
        )
        .bind(format!("BKR2B-{tag}"))
        .bind(squat_guest)
        .bind(room_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        let google_id = GoogleIdentity {
            subject: format!("sub-r2b-{tag}"),
            email: squat_email.clone(),
            email_verified: true,
            given_name: Some("Real".into()),
            family_name: Some("Owner".into()),
            expiry: (Utc::now() + Duration::hours(1)).timestamp(),
        };
        let quarantine_res = AuthRepository::resolve_google_guest(&pool, &google_id, None).await;
        assert!(
            matches!(quarantine_res, Err(ApiError::BadRequest(_))),
            "missing consent on new verified Google owner must stop at consent gate: {quarantine_res:?}"
        );
        let consents = vec![
            ConsentAcceptance {
                document: ConsentDocument::TermsOfService,
                version: ConsentDocument::TermsOfService
                    .current_version()
                    .to_string(),
                granted: true,
                locale: "en".to_string(),
            },
            ConsentAcceptance {
                document: ConsentDocument::PrivacyNotice,
                version: ConsentDocument::PrivacyNotice.current_version().to_string(),
                granted: true,
                locale: "en".to_string(),
            },
        ];
        let consent_ctx = ConsentContext {
            ip_address: None,
            user_agent: None,
        };
        let quarantine_ok = AuthRepository::resolve_google_guest(
            &pool,
            &google_id,
            Some(&NewGoogleAccountConsent {
                consents: &consents,
                context: &consent_ctx,
                language_preference: "en",
            }),
        )
        .await
        .expect("verified Google login after consent must quarantine booked squatter and succeed");
        assert!(quarantine_ok.created);
        assert_ne!(quarantine_ok.user.id, squat_user);
        let (q_email, q_active): (String, bool) =
            sqlx::query_as("SELECT email, is_active FROM users WHERE id = $1")
                .bind(squat_user)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(q_email, format!("reclaimed-{squat_user}@reclaimed.invalid"));
        assert!(!q_active, "quarantined booked squatter must be deactivated");

        // Unbooked unverified reclaim must scrub guests.state.
        sqlx::query("UPDATE users SET is_verified = false WHERE id = $1")
            .bind(guest_user)
            .execute(&pool)
            .await
            .unwrap();
        let scrub_id = GoogleIdentity {
            subject: format!("sub-scrub-{tag}"),
            email: format!("r2b-g-{tag}@example.test"),
            email_verified: true,
            given_name: Some("Clean".into()),
            family_name: Some("Guest".into()),
            expiry: (Utc::now() + Duration::hours(1)).timestamp(),
        };
        let scrubbed_res = AuthRepository::resolve_google_guest(&pool, &scrub_id, None)
            .await
            .expect("unbooked unverified reclaim must succeed");
        assert_eq!(scrubbed_res.user.id, guest_user);
        let state_after: Option<String> =
            sqlx::query_scalar("SELECT state FROM guests WHERE id = $1")
                .bind(guest_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(
            state_after.is_none(),
            "unbooked squatter reclaim must scrub guests.state"
        );

        // 6. Atomic passkey counter check rejects replayed / non-advancing counter.
        let pk_id = uuid::Uuid::new_v4();
        sqlx::query(
            "INSERT INTO passkeys (id, user_id, credential_id, public_key, counter, device_name, is_active) \
             VALUES ($1, $2, $3, $4, 5, 'Key', true)",
        )
        .bind(pk_id)
        .bind(actor_id)
        .bind(format!("cred-{tag}").as_bytes())
        .bind(b"pub")
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            PasskeyRepository::update_last_used(&pool, pk_id, 6)
                .await
                .unwrap()
        );
        assert!(
            !PasskeyRepository::update_last_used(&pool, pk_id, 6)
                .await
                .unwrap(),
            "replayed passkey counter=6 must be rejected"
        );
        assert!(
            !PasskeyRepository::update_last_used(&pool, pk_id, 4)
                .await
                .unwrap(),
            "regressing passkey counter=4 must be rejected"
        );

        let _ = sqlx::query("DELETE FROM passkeys WHERE id = $1")
            .bind(pk_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM bookings WHERE id = $1")
            .bind(squat_bk)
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
        let _ = sqlx::query("DELETE FROM consent_records WHERE user_id = $1")
            .bind(quarantine_ok.user.id)
            .execute(&pool)
            .await;
        for uid in [
            lock_user,
            guest_user,
            actor_id,
            target_staff,
            squat_user,
            quarantine_ok.user.id,
        ] {
            let _ = sqlx::query("DELETE FROM two_factor_challenges WHERE user_id = $1")
                .bind(uid)
                .execute(&pool)
                .await;
            let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
                .bind(uid)
                .execute(&pool)
                .await;
            let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
                .bind(uid)
                .execute(&pool)
                .await;
            let _ = sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(uid)
                .execute(&pool)
                .await;
        }
        let _ = sqlx::query("DELETE FROM guests WHERE id IN ($1, $2)")
            .bind(guest_id)
            .bind(squat_guest)
            .execute(&pool)
            .await;
        if let Some(new_gid) = quarantine_ok.guest_id {
            let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
                .bind(new_gid)
                .execute(&pool)
                .await;
        }
        for rn in [&mgr_role, &sub_role, &role_2fa] {
            let _ = sqlx::query("DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name = $1)").bind(rn).execute(&pool).await;
            let _ = sqlx::query("DELETE FROM roles WHERE name = $1")
                .bind(rn)
                .execute(&pool)
                .await;
        }
        hotel_app_be::core::rbac_cache::clear_all();
    }

    #[tokio::test]
    async fn r2_track_c_vouchers_audit_revenue_payments_ledgers_and_complimentary() {
        let Some((pool, _guard)) = setup_pg().await else {
            return;
        };
        ensure_test_config();
        let tag = uniq_tag();

        let actor_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, 'x', 'R2C Staff', 'staff', true, true) RETURNING id",
        )
        .bind(format!("r2c_{tag}"))
        .bind(format!("r2c-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .unwrap();
        let guest_id: i64 = sqlx::query_scalar(
            "INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id",
        )
        .bind(format!("R2C Guest {tag}"))
        .bind(format!("r2c-g-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .unwrap();
        let rt_elig: i64 = sqlx::query_scalar(
            "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 120.00, 2) RETURNING id",
        )
        .bind(short_code("C1"))
        .bind(format!("R2C Elig {tag}"))
        .fetch_one(&pool)
        .await
        .unwrap();
        let rt_inelig: i64 = sqlx::query_scalar(
            "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 300.00, 2) RETURNING id",
        )
        .bind(short_code("C2"))
        .bind(format!("R2C Inelig {tag}"))
        .fetch_one(&pool)
        .await
        .unwrap();
        let room1: i64 = sqlx::query_scalar(
            "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
        )
        .bind(short_code("RC1"))
        .bind(rt_elig)
        .fetch_one(&pool)
        .await
        .unwrap();
        let room2: i64 = sqlx::query_scalar(
            "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
        )
        .bind(short_code("RC2"))
        .bind(rt_elig)
        .fetch_one(&pool)
        .await
        .unwrap();
        let room3: i64 = sqlx::query_scalar(
            "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
        )
        .bind(short_code("RC3"))
        .bind(rt_inelig)
        .fetch_one(&pool)
        .await
        .unwrap();

        // 1. Ineligible room padding on min_subtotal + return_unpaid_single_room_voucher_tx on grouped booking + uncapped % resplit.
        let promo_id: i64 = sqlx::query_scalar(
            "INSERT INTO promotions (slug, name, status, promotion_kind, discount_type, discount_value, min_subtotal) \
             VALUES ($1, $2, 'published', 'voucher', 'percentage', 20.00, 200.00) RETURNING id",
        )
        .bind(format!("r2c-p-{tag}"))
        .bind(format!("R2C Uncapped % {tag}"))
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO promotion_room_types (promotion_id, room_type_id) VALUES ($1, $2)",
        )
        .bind(promo_id)
        .bind(rt_elig)
        .execute(&pool)
        .await
        .unwrap();
        let voucher_id: i64 = sqlx::query_scalar(
            "INSERT INTO vouchers (promotion_id, guest_id, code, status, source, redeemed_at) \
             VALUES ($1, $2, $3, 'available', 'admin_issue', NULL) RETURNING id",
        )
        .bind(promo_id)
        .bind(guest_id)
        .bind(format!("R2CV-{tag}"))
        .fetch_one(&pool)
        .await
        .unwrap();

        // Pad cart with ineligible rt_inelig (300) + eligible rt_elig (120) against min_subtotal=200: must fail.
        let padded_err = quote_group(
            &pool,
            Some(guest_id),
            &GroupQuoteRequest {
                check_in_date: "2032-08-01".into(),
                check_out_date: "2032-08-02".into(),
                rooms: vec![
                    GroupRoomRequest {
                        room_type_id: rt_elig,
                        adults: Some(1),
                        children: Some(0),
                        extra_beds: None,
                    },
                    GroupRoomRequest {
                        room_type_id: rt_inelig,
                        adults: Some(1),
                        children: Some(0),
                        extra_beds: None,
                    },
                ],
                tourism_type: Some("local".into()),
                discounts: GroupDiscountRequest {
                    voucher_id: Some(voucher_id),
                    ..Default::default()
                },
            },
        )
        .await;
        assert!(
            matches!(padded_err, Err(ApiError::BadRequest(_))),
            "ineligible room must not satisfy min_subtotal for group voucher: {padded_err:?}"
        );

        // Grouped booking: `return_unpaid_single_room_voucher_tx` must no-op (Ok(false)), and
        // `release_room_share_tx` must claw back uncapped-% voucher when subtotal falls below min_subtotal.
        sqlx::query("UPDATE vouchers SET status = 'redeemed', redeemed_at = CURRENT_TIMESTAMP WHERE id = $1")
            .bind(voucher_id)
            .execute(&pool)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        let group = BookingGroupRepository::create_tx(
            &mut tx,
            &NewBookingGroup {
                guest_id,
                check_in_date: NaiveDate::from_ymd_opt(2032, 9, 1).unwrap(),
                check_out_date: NaiveDate::from_ymd_opt(2032, 9, 2).unwrap(),
                source: "direct".into(),
                currency: "MYR".into(),
                voucher_id: Some(voucher_id),
                hold_expires_at: None,
                portal_request_id: None,
                created_by: Some(actor_id),
            },
        )
        .await
        .unwrap();
        let gb1: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, booking_group_id, check_in_date, check_out_date, \
                 room_rate, subtotal, discount_amount, total_amount, group_voucher_share, status, payment_status) \
             VALUES ($1, $2, $3, $4, '2032-09-01', '2032-09-02', 120.00, 120.00, 24.00, 96.00, 24.00, 'confirmed', 'unpaid') RETURNING id",
        )
        .bind(format!("R2G1-{tag}"))
        .bind(guest_id)
        .bind(room1)
        .bind(group.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let gb2: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, booking_group_id, check_in_date, check_out_date, \
                 room_rate, subtotal, discount_amount, total_amount, group_voucher_share, status, payment_status) \
             VALUES ($1, $2, $3, $4, '2032-09-01', '2032-09-02', 120.00, 120.00, 24.00, 96.00, 24.00, 'confirmed', 'unpaid') RETURNING id",
        )
        .bind(format!("R2G2-{tag}"))
        .bind(guest_id)
        .bind(room2)
        .bind(group.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO voucher_redemptions (voucher_id, promotion_id, booking_id, guest_id, status, \
                 gross_subtotal, discount_type, discount_value, discount_amount, net_total) \
             VALUES ($1, $2, $3, $4, 'applied', 240.00, 'percentage', 20.00, 48.00, 192.00)",
        )
        .bind(voucher_id)
        .bind(promo_id)
        .bind(gb1)
        .bind(guest_id)
        .execute(&mut *tx)
        .await
        .unwrap();

        let single_ret = return_unpaid_single_room_voucher_tx(&mut tx, gb1, "should_noop")
            .await
            .unwrap();
        assert!(
            !single_ret,
            "return_unpaid_single_room_voucher_tx must ignore grouped lead booking"
        );
        let release_res = release_room_share_tx(&mut tx, gb1, Some(actor_id))
            .await
            .unwrap();
        assert!(
            matches!(release_res, ShareRelease::Dropped { .. }),
            "uncapped percentage voucher must claw back when remaining subtotal drops below min_subtotal: {release_res:?}"
        );
        sqlx::query("UPDATE bookings SET status = 'voided' WHERE id = $1")
            .bind(gb1)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let v_status_after: String =
            sqlx::query_scalar("SELECT status FROM vouchers WHERE id = $1")
                .bind(voucher_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            v_status_after, "available",
            "clawed-back uncapped percentage voucher must return to available"
        );

        // 2. Voided group cancellation with refunded original room charge + refund row:
        //    no night audit double-count and nets to 0 in RevenueRepository::pipeline.
        let audit_day = hotel_today(&pool).await.unwrap();
        let cancel_dt = NaiveDate::from_ymd_opt(2032, 10, 1).unwrap();
        let void_bk: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, booking_group_id, check_in_date, check_out_date, \
                 room_rate, subtotal, total_amount, status, payment_status) \
             VALUES ($1, $2, $3, $4, $5, $6, 300.00, 300.00, 300.00, 'voided', 'refunded') RETURNING id",
        )
        .bind(format!("R2AUD-{tag}"))
        .bind(guest_id)
        .bind(room3)
        .bind(group.id)
        .bind(cancel_dt)
        .bind(cancel_dt + Duration::days(1))
        .fetch_one(&pool)
        .await
        .unwrap();
        let rev_before = RevenueRepository::pipeline(
            &pool,
            &RevenueRange {
                from: audit_day,
                to: audit_day,
            },
            audit_day,
        )
        .await
        .unwrap();
        let orig_pay: i64 = sqlx::query_scalar(
            "INSERT INTO payments (uuid, booking_id, amount, currency, payment_method, payment_type, status, \
                 transaction_id, processed_at, refunded_at, created_at, created_by) \
             VALUES (gen_uuidv7(), $1, 300.00, 'MYR', 'card', 'booking', 'refunded', $2, \
                 (($3::date + TIME '12:00:00') AT TIME ZONE COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC')), \
                 (($3::date + TIME '12:00:00') AT TIME ZONE COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC')), \
                 (($3::date + TIME '12:00:00') AT TIME ZONE COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC')), \
                 $4) RETURNING id",
        )
        .bind(void_bk)
        .bind(format!("PAYO-{tag}"))
        .bind(audit_day)
        .bind(actor_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let ref_pay: i64 = sqlx::query_scalar(
            "INSERT INTO payments (uuid, booking_id, amount, currency, payment_method, payment_type, status, \
                 transaction_id, processed_at, created_at, notes, created_by) \
             VALUES (gen_uuidv7(), $1, 300.00, 'MYR', 'card', 'refund', 'refunded', $2, \
                 (($3::date + TIME '12:00:00') AT TIME ZONE COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC')), \
                 (($3::date + TIME '12:00:00') AT TIME ZONE COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC')), \
                 'Room charge refunded when the group was cancelled', $4) RETURNING id",
        )
        .bind(void_bk)
        .bind(format!("PAYR-{tag}"))
        .bind(audit_day)
        .bind(actor_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        let sections = generate_journal_sections(&pool, audit_day, false).await;
        let matching: Vec<_> = sections
            .iter()
            .flat_map(|s| s.entries.iter())
            .filter(|e| e.booking_number == format!("R2AUD-{tag}"))
            .collect();
        let refund_rows = matching
            .iter()
            .filter(|e| e.entry_type == "deposit_refund")
            .count();
        assert_eq!(
            refund_rows, 1,
            "voided group refund must appear exactly once in night audit preview: {matching:?}"
        );
        let rev_pipe = RevenueRepository::pipeline(
            &pool,
            &RevenueRange {
                from: audit_day,
                to: audit_day,
            },
            audit_day,
        )
        .await
        .unwrap();
        assert_eq!(
            rev_pipe.collected, rev_before.collected,
            "refunded room charge minus refund row on voided booking must net to 0"
        );

        // 3. Pending payment void on closed business day produces `void_reversal_date == None`;
        //    terminal booking & closed-day checks reject invalid payment/checkin/deposit writes.
        let pend_bk: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
                 room_rate, subtotal, total_amount, status, payment_status) \
             VALUES ($1, $2, $3, '2032-11-01', '2032-11-02', 200.00, 200.00, 200.00, 'pending', 'unpaid') RETURNING id",
        )
        .bind(format!("R2PND-{tag}"))
        .bind(guest_id)
        .bind(room1)
        .fetch_one(&pool)
        .await
        .unwrap();
        let pend_pay: i64 = sqlx::query_scalar(
            "INSERT INTO payments (uuid, booking_id, amount, currency, payment_method, payment_type, status, transaction_id, created_at, created_by) \
             VALUES (gen_uuidv7(), $1, 100.00, 'MYR', 'cash', 'booking', 'pending', $2, \
                 (($3::date + TIME '12:00:00') AT TIME ZONE COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC')), \
                 $4) RETURNING id",
        )
        .bind(pend_bk)
        .bind(format!("PAYP-{tag}"))
        .bind(audit_day)
        .bind(actor_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let comp_void_bk: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
                 room_rate, subtotal, total_amount, status, payment_status) \
             VALUES ($1, $2, $3, '2032-11-05', '2032-11-06', 200.00, 200.00, 200.00, 'comp_void', 'unpaid') RETURNING id",
        )
        .bind(format!("R2CVB-{tag}"))
        .bind(guest_id)
        .bind(room2)
        .fetch_one(&pool)
        .await
        .unwrap();

        let close_today_id: i64 = sqlx::query_scalar(
            "INSERT INTO night_audit_runs (audit_date, run_at, run_by, status) \
             VALUES ($1, CURRENT_TIMESTAMP, $2, 'completed') RETURNING id",
        )
        .bind(audit_day)
        .bind(actor_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        let mut ptx = pool.begin().await.unwrap();
        let (_row, rev_date) = PaymentRepository::void_payment_tx(
            &mut ptx,
            pend_bk,
            pend_pay,
            actor_id,
            false,
            "drop pending",
        )
        .await
        .unwrap();
        ptx.commit().await.unwrap();
        assert!(
            rev_date.is_none(),
            "voiding a pending payment on a closed day must not set void_reversal_date"
        );

        let dep_closed = {
            let mut dtx = pool.begin().await.unwrap();
            let res = reconcile_booking_deposit_tx(
                &mut dtx,
                pend_bk,
                &BookingUpdateInput {
                    deposit_paid: Some(true),
                    deposit_amount: Some(50.0),
                    ..Default::default()
                },
                actor_id,
            )
            .await;
            let _ = dtx.rollback().await;
            res
        };
        assert!(
            dep_closed.is_err(),
            "deposit collect on closed day must fail: {dep_closed:?}"
        );

        let ci_closed = {
            let mut ctx = pool.begin().await.unwrap();
            let res = record_checkin_payment_tx(
                &mut ctx,
                pend_bk,
                &CheckInPaymentRecord {
                    amount: 50.0,
                    payment_method: "cash".into(),
                    payment_type: Some("booking".into()),
                    notes: None,
                },
                actor_id,
            )
            .await;
            let _ = ctx.rollback().await;
            res
        };
        assert!(
            ci_closed.is_err(),
            "checkin payment on closed day must fail: {ci_closed:?}"
        );

        let online_ci_closed = {
            let mut otx = pool.begin().await.unwrap();
            let bk_model =
                hotel_app_be::modules::bookings::helpers::fetch_booking_by_id(&pool, pend_bk)
                    .await
                    .unwrap();
            let res = record_online_checkin_payment_tx(&mut otx, &bk_model, actor_id).await;
            let _ = otx.rollback().await;
            res
        };
        assert!(
            online_ci_closed.is_err(),
            "online checkin payment on closed day must fail: {online_ci_closed:?}"
        );

        // Clean up the closed-today run before continuing non-closed-day tests!
        let _ = sqlx::query("DELETE FROM night_audit_runs WHERE id = $1")
            .bind(close_today_id)
            .execute(&pool)
            .await;

        let create_on_comp_void = payments_svc::create_payment(
            &pool,
            actor_id,
            PaymentRequest {
                booking_id: comp_void_bk,
                payment_method: PaymentMethod::Cash,
                amount: Some(100.0),
                transaction_reference: None,
                card_last_four: None,
                card_brand: None,
                bank_name: None,
                account_reference: None,
                notes: None,
                idempotency_key: format!("idem-cv-{tag}"),
            },
        )
        .await;
        assert!(
            matches!(create_on_comp_void, Err(ApiError::BadRequest(_))),
            "create_payment on comp_void booking must fail: {create_on_comp_void:?}"
        );

        let pend_pay2: i64 = sqlx::query_scalar(
            "INSERT INTO payments (uuid, booking_id, amount, currency, payment_method, payment_type, status, transaction_id, created_at, created_by) \
             VALUES (gen_uuidv7(), $1, 50.00, 'MYR', 'bank_transfer', 'booking', 'pending', $2, \
                 (($3::date + TIME '12:00:00') AT TIME ZONE COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC')), \
                 $4) RETURNING id",
        )
        .bind(comp_void_bk)
        .bind(format!("PAYCV-{tag}"))
        .bind(audit_day)
        .bind(actor_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let approve_terminal = payments_svc::approve_payment(&pool, actor_id, pend_pay2).await;
        assert!(
            matches!(approve_terminal, Err(ApiError::Conflict(_))),
            "approve_payment (complete_and_confirm_tx) must reject terminal comp_void booking: {approve_terminal:?}"
        );

        // 4. Ledger reversals: reject update/delete/void/pay on original+active-reversal and reversal rows.
        let orig_ledger = ledgers_svc::create_customer_ledger(
            &pool,
            actor_id,
            CustomerLedgerCreateRequest {
                company_name: format!("R2C Co {tag}"),
                company_registration_number: None,
                contact_person: None,
                contact_email: None,
                contact_phone: None,
                billing_address_line1: None,
                billing_city: None,
                billing_state: None,
                billing_postal_code: None,
                billing_country: None,
                description: "charge".into(),
                expense_type: "corporate_billing".into(),
                amount: 100.0,
                currency: Some("MYR".into()),
                booking_id: None,
                guest_id: Some(guest_id),
                invoice_date: None,
                due_date: None,
                notes: None,
                internal_notes: None,
                folio_type: None,
                transaction_type: None,
                post_type: None,
                department_code: None,
                transaction_code: None,
                room_number: None,
                posting_date: None,
                transaction_date: None,
                reference_number: None,
                tax_amount: None,
                service_charge: None,
            },
        )
        .await
        .unwrap();
        let rev_ledger_id: i64 = sqlx::query_scalar(
            "INSERT INTO customer_ledgers (company_name, description, expense_type, amount, transaction_type, currency, status, is_reversal, original_transaction_id, created_by) \
             VALUES ($1, 'reversal', 'corporate_billing', 100.00, 'credit', 'MYR', 'pending', true, $2, $3) RETURNING id",
        )
        .bind(format!("R2C Rev {tag}"))
        .bind(orig_ledger.id)
        .bind(actor_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        let empty_ledger_upd = || CustomerLedgerUpdateRequest {
            company_name: None,
            company_registration_number: None,
            contact_person: None,
            contact_email: None,
            contact_phone: None,
            billing_address_line1: None,
            billing_city: None,
            billing_state: None,
            billing_postal_code: None,
            billing_country: None,
            description: Some("tamper".into()),
            expense_type: None,
            amount: None,
            currency: None,
            status: None,
            invoice_date: None,
            due_date: None,
            notes: None,
            internal_notes: None,
            post_type: None,
            department_code: None,
            transaction_code: None,
            room_number: None,
            reference_number: None,
            tax_amount: None,
            service_charge: None,
        };
        for target_lid in [orig_ledger.id, rev_ledger_id] {
            assert!(
                matches!(
                    ledgers_svc::update_customer_ledger(
                        &pool,
                        target_lid,
                        actor_id,
                        empty_ledger_upd()
                    )
                    .await,
                    Err(ApiError::BadRequest(_))
                ),
                "updating reversed/reversal ledger {target_lid} must fail"
            );
            assert!(
                matches!(
                    ledgers_svc::delete_customer_ledger(&pool, target_lid, actor_id).await,
                    Err(ApiError::BadRequest(_))
                ),
                "deleting reversed/reversal ledger {target_lid} must fail"
            );
            assert!(
                matches!(
                    ledgers_svc::void_ledger(
                        &pool,
                        target_lid,
                        actor_id,
                        LedgerVoidRequest { reason: "x".into() }
                    )
                    .await,
                    Err(ApiError::BadRequest(_))
                ),
                "voiding reversed/reversal ledger {target_lid} must fail"
            );
            assert!(
                matches!(
                    ledgers_svc::create_ledger_payment(
                        &pool,
                        target_lid,
                        actor_id,
                        CustomerLedgerPaymentRequest {
                            payment_amount: 10.0,
                            payment_method: "cash".into(),
                            payment_reference: None,
                            receipt_number: None,
                            receipt_file_url: None,
                            notes: None,
                            payment_date: None,
                            idempotency_key: format!("lpay-{target_lid}-{tag}"),
                        },
                    )
                    .await,
                    Err(ApiError::BadRequest(_))
                ),
                "paying reversed/reversal ledger {target_lid} must fail"
            );
        }

        // 5. Complimentary credit guards, refunded booking reactivation -> pending_payment,
        //    and update_booking daily_rates / max-stay / discount preservation.
        sqlx::query(
            "UPDATE bookings SET is_complimentary = true, complimentary_nights = 1, source = 'front_desk' WHERE id = $1",
        )
        .bind(pend_bk)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO booking_modifications (booking_id, modification_type, modified_by, reason) \
             VALUES ($1, 'mark_complimentary', $2, 'waive')",
        )
        .bind(pend_bk)
        .bind(actor_id)
        .execute(&pool)
        .await
        .unwrap();
        let convert_err = convert_complimentary_to_credits_handler(
            State(pool.clone()),
            Extension(actor_id),
            Path(pend_bk),
        )
        .await;
        assert!(
            matches!(convert_err, Err(ApiError::BadRequest(_))),
            "ad-hoc mark_complimentary waiver must not convert to credits: {convert_err:?}"
        );
        let mut rtx = pool.begin().await.unwrap();
        let pend_bk_model =
            hotel_app_be::modules::bookings::helpers::fetch_booking_by_id(&pool, pend_bk)
                .await
                .unwrap();
        let restored = restore_complimentary_credits_tx(&mut rtx, &pend_bk_model)
            .await
            .unwrap();
        rtx.commit().await.unwrap();
        assert_eq!(
            restored, 0,
            "ad-hoc waiver must restore 0 credits on cancel"
        );

        // source='complimentary_credits' cannot edit/remove comp via admin handler
        let cc_bk: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
                 room_rate, subtotal, total_amount, status, payment_status, source, is_complimentary, complimentary_nights) \
             VALUES ($1, $2, $3, '2032-12-01', '2032-12-02', 0.00, 0.00, 0.00, 'confirmed', 'paid', 'complimentary_credits', true, 1) RETURNING id",
        )
        .bind(format!("R2CC-{tag}"))
        .bind(guest_id)
        .bind(room3)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(
            matches!(
                update_complimentary_handler(
                    State(pool.clone()),
                    Extension(actor_id),
                    Path(cc_bk),
                    Json(UpdateComplimentaryRequest {
                        complimentary_start_date: None,
                        complimentary_end_date: None,
                        complimentary_reason: Some("edit".into()),
                    }),
                )
                .await,
                Err(ApiError::BadRequest(_))
            ),
            "complimentary_credits booking must reject update_complimentary_handler"
        );
        assert!(
            matches!(
                remove_complimentary_handler(State(pool.clone()), Extension(actor_id), Path(cc_bk))
                    .await,
                Err(ApiError::BadRequest(_))
            ),
            "complimentary_credits booking must reject remove_complimentary_handler"
        );

        // Refunded booking reactivates to pending_payment; update_booking rejects >365 nights & empty daily_rates.
        let role_bk = format!("r2c_bk_{tag}");
        grant_role_with_permissions(&pool, actor_id, &role_bk, &["bookings:update"]).await;
        let reactivate_id: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
                 room_rate, subtotal, total_amount, status, payment_status) \
             VALUES ($1, $2, $3, '2033-01-01', '2033-01-02', 120.00, 120.00, 120.00, 'voided', 'refunded') RETURNING id",
        )
        .bind(format!("R2RA-{tag}"))
        .bind(guest_id)
        .bind(room3)
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO payments (uuid, booking_id, amount, currency, payment_method, payment_type, status, transaction_id, created_at, created_by) \
             VALUES (gen_uuidv7(), $1, 120.00, 'MYR', 'card', 'booking', 'refunded', $2, \
                 (($3::date + TIME '12:00:00') AT TIME ZONE COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC')), \
                 $4)",
        )
        .bind(reactivate_id)
        .bind(format!("PAYRA-{tag}"))
        .bind(audit_day)
        .bind(actor_id)
        .execute(&pool)
        .await
        .unwrap();
        let reactivated = bookings_service::reactivate_booking(&pool, actor_id, reactivate_id)
            .await
            .unwrap();
        assert_eq!(
            reactivated.status, "pending_payment",
            "reactivating a refunded booking must restore status pending_payment, not confirmed"
        );

        let empty_rates_err = update_booking_handler(
            State(pool.clone()),
            Extension(actor_id),
            Path(reactivate_id),
            Json(BookingUpdateInput {
                daily_rates: Some(serde_json::json!({})),
                ..Default::default()
            }),
        )
        .await;
        assert!(
            matches!(empty_rates_err, Err(ApiError::BadRequest(_))),
            "empty daily_rates object must be rejected: {empty_rates_err:?}"
        );

        let long_stay_err = update_booking_handler(
            State(pool.clone()),
            Extension(actor_id),
            Path(reactivate_id),
            Json(BookingUpdateInput {
                check_in_date: Some("2033-01-01".into()),
                check_out_date: Some("2034-06-01".into()),
                ..Default::default()
            }),
        )
        .await;
        assert!(
            matches!(long_stay_err, Err(ApiError::BadRequest(_))),
            ">365 night stay update must be rejected: {long_stay_err:?}"
        );

        // Silence unused helper import warning when exercising group_actions symbol directly
        let _ = std::any::type_name_of_val(&group_actions::reactivate_group);

        for bid in [
            gb1,
            gb2,
            void_bk,
            pend_bk,
            comp_void_bk,
            cc_bk,
            reactivate_id,
        ] {
            let _ = sqlx::query("DELETE FROM booking_modifications WHERE booking_id = $1")
                .bind(bid)
                .execute(&pool)
                .await;
            let _ = sqlx::query("DELETE FROM voucher_redemptions WHERE booking_id = $1")
                .bind(bid)
                .execute(&pool)
                .await;
            let _ = sqlx::query("DELETE FROM payments WHERE booking_id = $1")
                .bind(bid)
                .execute(&pool)
                .await;
            let _ = sqlx::query("DELETE FROM booking_status_history WHERE booking_id = $1")
                .bind(bid)
                .execute(&pool)
                .await;
            let _ = sqlx::query("DELETE FROM bookings WHERE id = $1")
                .bind(bid)
                .execute(&pool)
                .await;
        }
        for pid in [orig_pay, ref_pay, pend_pay, pend_pay2] {
            let _ = sqlx::query("DELETE FROM payments WHERE id = $1")
                .bind(pid)
                .execute(&pool)
                .await;
        }
        let _ = sqlx::query("DELETE FROM booking_groups WHERE id = $1")
            .bind(group.id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM vouchers WHERE id = $1")
            .bind(voucher_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM promotion_room_types WHERE promotion_id = $1")
            .bind(promo_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM promotions WHERE id = $1")
            .bind(promo_id)
            .execute(&pool)
            .await;
        for lid in [rev_ledger_id, orig_ledger.id] {
            let _ = sqlx::query("DELETE FROM customer_ledgers WHERE id = $1")
                .bind(lid)
                .execute(&pool)
                .await;
        }
        for rid in [room1, room2, room3] {
            let _ = sqlx::query("DELETE FROM rooms WHERE id = $1")
                .bind(rid)
                .execute(&pool)
                .await;
        }
        for rtid in [rt_elig, rt_inelig] {
            let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
                .bind(rtid)
                .execute(&pool)
                .await;
        }
        let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
            .bind(guest_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
            .bind(actor_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(actor_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query(
            "DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name = $1)",
        )
        .bind(&role_bk)
        .execute(&pool)
        .await;
        let _ = sqlx::query("DELETE FROM roles WHERE name = $1")
            .bind(&role_bk)
            .execute(&pool)
            .await;
        hotel_app_be::core::rbac_cache::clear_all();
    }

    #[tokio::test]
    async fn r2_track_d_ekyc_and_communications() {
        // Pure validation checks for Track D: DOB masking + terminal state self-transition lock.
        let rec = EkycVerification {
            id: 1,
            user_id: 1,
            guest_id: Some(1),
            status: "submitted".into(),
            assigned_reviewer_id: None,
            reviewer_claimed_at: None,
            full_name: Some("Alice Guest".into()),
            date_of_birth: Some(NaiveDate::from_ymd_opt(1992, 5, 14).unwrap()),
            nationality: None,
            phone: None,
            email: None,
            current_address: None,
            id_type: Some("passport".into()),
            id_number: Some("P1234567".into()),
            id_issuing_country: None,
            id_issue_date: None,
            id_expiry_date: None,
            id_front_image_path: None,
            id_back_image_path: None,
            selfie_image_path: None,
            proof_of_address_path: None,
            provider_name: None,
            provider_verification_result: None,
            provider_raw_response: None,
            ocr_data: Some(serde_json::json!({
                "full_name": "Alice Guest",
                "date_of_birth": "1992-05-14"
            })),
            user_entered_data: None,
            document_authenticity_result: None,
            face_match_score: None,
            face_match_passed: None,
            liveness_score: None,
            liveness_passed: None,
            duplicate_check_result: None,
            watchlist_result: None,
            ip_address: None,
            device_fingerprint: None,
            geolocation: None,
            submission_metadata: None,
            auto_verified: None,
            auto_verification_details: None,
            manual_review_required: None,
            risk_level: None,
            risk_score: None,
            risk_flags: None,
            recommended_action: None,
            potential_duplicate: None,
            fraud_suspected: None,
            verification_notes: None,
            customer_message: None,
            decision_reason_code: None,
            decision_reason: None,
            verified_by: None,
            verified_at: None,
            erased_at: None,
            erased_by: None,
            erasure_reason: None,
            self_checkin_enabled: None,
            self_checkin_activated_at: None,
            submitted_at: None,
            version: 1,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let diffs = differences_for_record(&rec);
        let dob_cmp = diffs.iter().find(|c| c.field == "date_of_birth").unwrap();
        assert_eq!(dob_cmp.submitted_value.as_deref(), Some("****-**-**"));
        assert_eq!(dob_cmp.extracted_value.as_deref(), Some("****-**-**"));
        assert!(
            dob_cmp.matches,
            "matching raw DOBs must compare equal even when masked"
        );

        for st in ["approved", "rejected", "expired", "void"] {
            assert!(
                validate_transition(st, st, "manual_review").is_err(),
                "terminal status {st} must reject self-transition"
            );
        }

        let Some((pool, _guard)) = setup_pg().await else {
            return;
        };
        ensure_test_config();
        let tag = uniq_tag();

        let guest_id: i64 = sqlx::query_scalar(
            "INSERT INTO guests (nick_name, email) VALUES ($1, $2) RETURNING id",
        )
        .bind(format!("R2D {tag}"))
        .bind(format!("r2d-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .unwrap();
        let g_user: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
             VALUES ($1, $2, 'x', 'R2D User', 'guest', $3, true, true) RETURNING id",
        )
        .bind(format!("r2d_{tag}"))
        .bind(format!("r2d-{tag}@example.test"))
        .bind(guest_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        let secret_id = format!("ID-R2D-{tag}");
        let ekyc_id: i64 = sqlx::query_scalar(
            "INSERT INTO ekyc_verifications (user_id, guest_id, status, full_name, id_type, id_number) \
             VALUES ($1, $2, 'in_review', 'R2D User', 'passport', $3) RETURNING id",
        )
        .bind(g_user)
        .bind(guest_id)
        .bind(&secret_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert!(
            GuestPortalRepository::guest_has_locked_ekyc_identity(&pool, guest_id)
                .await
                .unwrap(),
            "in_review eKYC must lock guest identity edits"
        );

        let q = EkycListQuery {
            status: None,
            submission_from: None,
            submission_to: None,
            risk_level: None,
            verification_method: None,
            assigned_reviewer_id: None,
            nationality: None,
            country: None,
            document_type: None,
            provider_result: None,
            manual_review_required: None,
            search: Some(secret_id.clone()),
            sort_by: None,
            sort_order: None,
            sort: None,
            page: Some(1),
            page_size: Some(25),
        };
        let (blind_count, _) =
            EkycRepository::list_admin(&pool, &q, "e.submitted_at", "DESC", 25, 0, false)
                .await
                .unwrap();
        assert_eq!(
            blind_count, 0,
            "id_number search must not act as blind oracle without ekyc:reveal_sensitive"
        );
        let (reveal_count, _) =
            EkycRepository::list_admin(&pool, &q, "e.submitted_at", "DESC", 25, 0, true)
                .await
                .unwrap();
        assert_eq!(
            reveal_count, 1,
            "id_number search must work when caller holds ekyc:reveal_sensitive"
        );

        // Communications preference cap (>20 entries) and topic deduplication.
        let too_many: Vec<SubscriptionUpdateInput> = (0..21)
            .map(|_| SubscriptionUpdateInput {
                topic: "announcement".into(),
                subscribed: false,
            })
            .collect();
        let cap_err = comms_service::update_my_preferences(
            &pool,
            guest_id,
            PreferenceUpdateInput {
                subscriptions: too_many,
                policy_version: None,
            },
            None,
            None,
        )
        .await;
        assert!(
            matches!(cap_err, Err(ApiError::BadRequest(_))),
            ">20 subscription changes must be rejected: {cap_err:?}"
        );
        let dedup_ok = comms_service::update_my_preferences(
            &pool,
            guest_id,
            PreferenceUpdateInput {
                subscriptions: vec![
                    SubscriptionUpdateInput {
                        topic: "announcement".into(),
                        subscribed: false,
                    },
                    SubscriptionUpdateInput {
                        topic: "announcement".into(),
                        subscribed: true,
                    },
                ],
                policy_version: Some("v1".into()),
            },
            None,
            None,
        )
        .await
        .expect("deduped small preference update must succeed");
        assert!(
            dedup_ok
                .subscriptions
                .iter()
                .any(|s| s.topic == "announcement" && s.subscribed)
        );

        let _ = sqlx::query("DELETE FROM notification_subscriptions WHERE guest_id = $1")
            .bind(guest_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM ekyc_verifications WHERE id = $1")
            .bind(ekyc_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(g_user)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
            .bind(guest_id)
            .execute(&pool)
            .await;
    }
}

mod round3_regressions {
    use super::*;
    use hotel_app_be::models::{BulkRoomRateInput, ReportQuery};
    use hotel_app_be::modules::analytics::service as analytics_svc;
    use hotel_app_be::modules::communications::models::TestSendInput;
    use hotel_app_be::modules::communications::service as comms_svc;
    use hotel_app_be::modules::guests::models::{
        TransferGuestPortalAccountInput, UpgradeGuestInput,
    };
    use hotel_app_be::modules::guests::service as guests_svc;
    use hotel_app_be::modules::loyalty::models::{
        LoyaltyRewardQuery, ManualAdjustmentInput, RedeemRewardInput,
    };
    use hotel_app_be::modules::loyalty::service as loyalty_svc;
    use hotel_app_be::modules::payments::models::PendingPaymentsQuery;
    use hotel_app_be::modules::rates::service as rates_svc;
    use hotel_app_be::services::google_identity::google_identity_fingerprint;

    #[tokio::test]
    async fn b7_rates_require_rooms_write_and_dedup_cap_bulk_upsert() {
        let Some((pool, _guard)) = setup_pg().await else {
            return;
        };
        let tag = uniq_tag();
        let u_update: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, NULL, 'Rates Update Only', 'staff', true, true) RETURNING id",
        )
        .bind(format!("b7_upd_{tag}"))
        .bind(format!("b7-upd-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert rooms:update staff");

        let u_write: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, NULL, 'Rates Write Staff', 'staff', true, true) RETURNING id",
        )
        .bind(format!("b7_wrt_{tag}"))
        .bind(format!("b7-wrt-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert rooms:write staff");

        let r_upd_name = format!("b7_upd_role_{tag}");
        let r_wrt_name = format!("b7_wrt_role_{tag}");
        let r_upd =
            grant_role_with_permissions(&pool, u_update, &r_upd_name, &["rooms:update"]).await;
        let r_wrt =
            grant_role_with_permissions(&pool, u_write, &r_wrt_name, &["rooms:write"]).await;

        let (tok_upd, _) =
            mint_session(&pool, u_update, &format!("b7_upd_{tag}"), vec![r_upd_name]).await;
        let (tok_wrt, _) =
            mint_session(&pool, u_write, &format!("b7_wrt_{tag}"), vec![r_wrt_name]).await;

        let rp_code = short_code("RP");
        let rate_plan_id: i64 = sqlx::query_scalar(
            "INSERT INTO rate_plans (name, code, is_active) VALUES ($1, $2, true) RETURNING id",
        )
        .bind(format!("B7 Rate Plan {tag}"))
        .bind(&rp_code)
        .fetch_one(&pool)
        .await
        .expect("insert rate plan");

        let room_type_id: i64 = sqlx::query_scalar("SELECT id FROM room_types ORDER BY id LIMIT 1")
            .fetch_one(&pool)
            .await
            .expect("fetch seeded room type");

        let room_rate_id: i64 = sqlx::query_scalar(
            "INSERT INTO room_rates (rate_plan_id, room_type_id, price, effective_from, effective_to) \
             VALUES ($1, $2, 120.00, DATE '2026-12-01', DATE '2026-12-05') RETURNING id",
        )
        .bind(rate_plan_id)
        .bind(room_type_id)
        .fetch_one(&pool)
        .await
        .expect("insert room rate");

        let app = routes::create_router(pool.clone());
        let json_hdr = &[("content-type", "application/json")];

        let (st_plan_upd, _) = http_call(
            &app,
            "PATCH",
            &format!("/api/rate-plans/{rate_plan_id}"),
            Some(&tok_upd),
            br#"{"name":"Blocked Rate Plan"}"#.to_vec(),
            json_hdr,
        )
        .await;
        assert_eq!(st_plan_upd, StatusCode::FORBIDDEN);

        let (st_rate_upd, _) = http_call(
            &app,
            "PATCH",
            &format!("/api/room-rates/{room_rate_id}"),
            Some(&tok_upd),
            br#"{"price":150.0}"#.to_vec(),
            json_hdr,
        )
        .await;
        assert_eq!(st_rate_upd, StatusCode::FORBIDDEN);

        let (st_plan_wrt, _) = http_call(
            &app,
            "PATCH",
            &format!("/api/rate-plans/{rate_plan_id}"),
            Some(&tok_wrt),
            br#"{"name":"Allowed Rate Plan"}"#.to_vec(),
            json_hdr,
        )
        .await;
        assert_eq!(st_plan_wrt, StatusCode::OK);

        let (st_rate_wrt, _) = http_call(
            &app,
            "PATCH",
            &format!("/api/room-rates/{room_rate_id}"),
            Some(&tok_wrt),
            br#"{"price":155.0}"#.to_vec(),
            json_hdr,
        )
        .await;
        assert_eq!(st_rate_wrt, StatusCode::OK);

        let too_many = rates_svc::bulk_upsert_room_rates(
            &pool,
            u_write,
            BulkRoomRateInput {
                rate_plan_id,
                room_type_ids: (1..=201).collect(),
                effective_from: "2026-12-10".into(),
                effective_to: "2026-12-12".into(),
                price: 180.0,
            },
        )
        .await;
        assert!(matches!(too_many, Err(ApiError::BadRequest(_))));

        let deduped = rates_svc::bulk_upsert_room_rates(
            &pool,
            u_write,
            BulkRoomRateInput {
                rate_plan_id,
                room_type_ids: vec![room_type_id, room_type_id],
                effective_from: "2026-12-10".into(),
                effective_to: "2026-12-12".into(),
                price: 180.0,
            },
        )
        .await
        .expect("deduplicated bulk upsert succeeds");
        assert_eq!(deduped.len(), 1);

        let _ = sqlx::query("DELETE FROM room_rates WHERE rate_plan_id = $1")
            .bind(rate_plan_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM rate_plans WHERE id = $1")
            .bind(rate_plan_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id IN ($1, $2)")
            .bind(u_update)
            .bind(u_write)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM user_sessions WHERE user_id IN ($1, $2)")
            .bind(u_update)
            .bind(u_write)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM user_roles WHERE user_id IN ($1, $2)")
            .bind(u_update)
            .bind(u_write)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM role_permissions WHERE role_id IN ($1, $2)")
            .bind(r_upd)
            .bind(r_wrt)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM roles WHERE id IN ($1, $2)")
            .bind(r_upd)
            .bind(r_wrt)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id IN ($1, $2)")
            .bind(u_update)
            .bind(u_write)
            .execute(&pool)
            .await;
    }

    #[tokio::test]
    async fn b7_guests_upgrade_validation_and_portal_transfer_revocation() {
        let Some((pool, _guard)) = setup_pg().await else {
            return;
        };
        let tag = uniq_tag();
        let owner_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, NULL, 'Owner User', 'guest', true, true) RETURNING id",
        )
        .bind(format!("b7_own_{tag}"))
        .bind(format!("b7-own-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert owner user");

        let staff_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, NULL, 'Transfer Staff', 'staff', true, true) RETURNING id",
        )
        .bind(format!("b7_stf_{tag}"))
        .bind(format!("b7-stf-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert staff user");

        let old_guest_id: i64 = sqlx::query_scalar(
            "INSERT INTO guests (nick_name, email, is_active, guest_type) \
             VALUES ($1, $2, true, 'non_member') RETURNING id",
        )
        .bind(format!("Old Guest {tag}"))
        .bind(format!("b7-old-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert old guest");

        let target_guest_id: i64 = sqlx::query_scalar(
            "INSERT INTO guests (nick_name, email, is_active, guest_type) \
             VALUES ($1, $2, true, 'non_member') RETURNING id",
        )
        .bind(format!("Target Guest {tag}"))
        .bind(format!("b7-tgt-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert target guest");

        let portal_username = format!("b7_prt_{tag}");
        let portal_user_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
             VALUES ($1, $2, NULL, 'Portal Guest', 'guest', $3, true, true) RETURNING id",
        )
        .bind(&portal_username)
        .bind(format!("b7-prt-{tag}@example.test"))
        .bind(old_guest_id)
        .fetch_one(&pool)
        .await
        .expect("insert portal user");

        sqlx::query(
            "INSERT INTO user_guests (user_id, guest_id, can_book_for, can_view_bookings, can_modify) \
             VALUES ($1, $2, true, true, true), ($3, $4, true, true, true)",
        )
        .bind(portal_user_id)
        .bind(old_guest_id)
        .bind(owner_id)
        .bind(target_guest_id)
        .execute(&pool)
        .await
        .expect("link guests");

        let bad_username = guests_svc::upgrade_guest_to_user(
            &pool,
            owner_id,
            UpgradeGuestInput {
                guest_id: target_guest_id,
                username: "bad user!".into(),
                password: "StrongPass123!".into(),
            },
        )
        .await;
        assert!(matches!(bad_username, Err(ApiError::BadRequest(_))));

        let weak_pw = guests_svc::upgrade_guest_to_user(
            &pool,
            owner_id,
            UpgradeGuestInput {
                guest_id: target_guest_id,
                username: format!("up_{tag}"),
                password: "short".into(),
            },
        )
        .await;
        assert!(matches!(weak_pw, Err(ApiError::BadRequest(_))));

        let _ = mint_session(
            &pool,
            portal_user_id,
            &portal_username,
            vec!["guest".into()],
        )
        .await;
        sqlx::query(
            "INSERT INTO user_sessions (user_id, expires_at, is_active) \
             VALUES ($1, CURRENT_TIMESTAMP + INTERVAL '1 hour', true)",
        )
        .bind(portal_user_id)
        .execute(&pool)
        .await
        .expect("insert active user_session");

        guests_svc::transfer_guest_portal_account(
            &pool,
            staff_id,
            target_guest_id,
            TransferGuestPortalAccountInput {
                username: portal_username,
            },
        )
        .await
        .expect("transfer portal account");

        let linked_guest: Option<i64> =
            sqlx::query_scalar("SELECT guest_id FROM users WHERE id = $1")
                .bind(portal_user_id)
                .fetch_one(&pool)
                .await
                .expect("fetch user guest_id");
        assert_eq!(linked_guest, Some(target_guest_id));

        let live_refresh: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM refresh_tokens WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(portal_user_id)
        .fetch_one(&pool)
        .await
        .expect("count live refresh tokens");
        assert_eq!(live_refresh, 0);

        let live_sessions: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM user_sessions WHERE user_id = $1 AND is_active = true",
        )
        .bind(portal_user_id)
        .fetch_one(&pool)
        .await
        .expect("count live user_sessions");
        assert_eq!(live_sessions, 0);

        let old_link_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM user_guests WHERE user_id = $1 AND guest_id = $2)",
        )
        .bind(portal_user_id)
        .bind(old_guest_id)
        .fetch_one(&pool)
        .await
        .expect("check old user_guests link removed");
        assert!(!old_link_exists);

        let new_link_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM user_guests WHERE user_id = $1 AND guest_id = $2)",
        )
        .bind(portal_user_id)
        .bind(target_guest_id)
        .fetch_one(&pool)
        .await
        .expect("check target user_guests link inserted");
        assert!(new_link_exists);

        let audit_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs \
             WHERE action = 'guest_portal_account_transferred' AND resource_id = $1",
        )
        .bind(target_guest_id)
        .fetch_one(&pool)
        .await
        .expect("count transfer audit log");
        assert!(audit_count >= 1);

        let _ = sqlx::query("DELETE FROM vouchers WHERE guest_id IN ($1, $2)")
            .bind(old_guest_id)
            .bind(target_guest_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
            .bind(portal_user_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM user_sessions WHERE user_id = $1")
            .bind(portal_user_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM user_guests WHERE guest_id IN ($1, $2)")
            .bind(old_guest_id)
            .bind(target_guest_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id IN ($1, $2, $3)")
            .bind(owner_id)
            .bind(staff_id)
            .bind(portal_user_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM guests WHERE id IN ($1, $2)")
            .bind(old_guest_id)
            .bind(target_guest_id)
            .execute(&pool)
            .await;
    }

    #[tokio::test]
    async fn b7_loyalty_tier_sort_order_gating_and_overflow_audit() {
        let Some((pool, _guard)) = setup_pg().await else {
            return;
        };
        let tag = uniq_tag();
        let program_id: i64 =
            sqlx::query_scalar("SELECT id FROM loyalty_programs ORDER BY id LIMIT 1")
                .fetch_one(&pool)
                .await
                .expect("fetch loyalty program");

        // Insert high-rank tier first (smaller id, higher sort_order) and
        // low-rank tier second (larger id, lower sort_order) to prove tier
        // checks follow sort_order rather than surrogate id.
        let tier_high_id: i64 = sqlx::query_scalar(
            "INSERT INTO loyalty_tiers (program_id, name, code, sort_order, min_points, min_nights, min_spend, is_active) \
             VALUES ($1, $2, $3, 5000, 0, 0, 0, true) RETURNING id",
        )
        .bind(program_id)
        .bind(format!("B7 High Tier {tag}"))
        .bind(short_code("TH"))
        .fetch_one(&pool)
        .await
        .expect("insert high sort_order tier");

        let tier_low_id: i64 = sqlx::query_scalar(
            "INSERT INTO loyalty_tiers (program_id, name, code, sort_order, min_points, min_nights, min_spend, is_active) \
             VALUES ($1, $2, $3, 5, 0, 0, 0, true) RETURNING id",
        )
        .bind(program_id)
        .bind(format!("B7 Low Tier {tag}"))
        .bind(short_code("TL"))
        .fetch_one(&pool)
        .await
        .expect("insert low sort_order tier");
        assert!(tier_low_id > tier_high_id);

        let guest_id: i64 = sqlx::query_scalar(
            "INSERT INTO guests (nick_name, email, is_active, guest_type) \
             VALUES ($1, $2, true, 'member') RETURNING id",
        )
        .bind(format!("Loyalty Guest {tag}"))
        .bind(format!("b7-loy-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert loyalty guest");

        let guest_user_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified) \
             VALUES ($1, $2, NULL, 'Loyalty User', 'guest', $3, true, true) RETURNING id",
        )
        .bind(format!("b7_lu_{tag}"))
        .bind(format!("b7-lu-{tag}@example.test"))
        .bind(guest_id)
        .fetch_one(&pool)
        .await
        .expect("insert loyalty guest user");

        let staff_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, NULL, 'Loyalty Staff', 'staff', true, true) RETURNING id",
        )
        .bind(format!("b7_ls_{tag}"))
        .bind(format!("b7-ls-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert loyalty staff user");

        let member_id: i64 = sqlx::query_scalar(
            "INSERT INTO loyalty_members (guest_id, member_number, status) \
             VALUES ($1, $2, 'active') RETURNING id",
        )
        .bind(guest_id)
        .bind(short_code("LM"))
        .fetch_one(&pool)
        .await
        .expect("insert loyalty member");

        let account_id: i64 = sqlx::query_scalar(
            "INSERT INTO loyalty_accounts (member_id, current_tier_id, lifetime_points, qualifying_points) \
             VALUES ($1, $2, 100, 100) RETURNING id",
        )
        .bind(member_id)
        .bind(tier_low_id)
        .fetch_one(&pool)
        .await
        .expect("insert loyalty account at low tier");

        sqlx::query(
            "INSERT INTO loyalty_transactions (member_id, account_id, transaction_type, points_delta, available_delta, balance_after, description) \
             VALUES ($1, $2, 'earned', 100, 100, 100, 'Seed points')",
        )
        .bind(member_id)
        .bind(account_id)
        .execute(&pool)
        .await
        .expect("insert loyalty seed points");

        let reward_high: i64 = sqlx::query_scalar(
            "INSERT INTO loyalty_rewards (name, category, points_cost, minimum_tier_id, requires_approval, is_active) \
             VALUES ($1, 'perk', 10, $2, false, true) RETURNING id",
        )
        .bind(format!("High Reward {tag}"))
        .bind(tier_high_id)
        .fetch_one(&pool)
        .await
        .expect("insert high-tier reward");

        let reward_low: i64 = sqlx::query_scalar(
            "INSERT INTO loyalty_rewards (name, category, points_cost, minimum_tier_id, requires_approval, is_active) \
             VALUES ($1, 'perk', 10, $2, false, true) RETURNING id",
        )
        .bind(format!("Low Reward {tag}"))
        .bind(tier_low_id)
        .fetch_one(&pool)
        .await
        .expect("insert low-tier reward");

        let visible = loyalty_svc::rewards(
            &pool,
            Some(guest_user_id),
            LoyaltyRewardQuery {
                include_inactive: None,
                category: None,
            },
        )
        .await
        .expect("list rewards");
        assert!(visible.iter().any(|r| r.id == reward_low));
        assert!(!visible.iter().any(|r| r.id == reward_high));

        let blocked = loyalty_svc::redeem_reward_for_guest(
            &pool,
            guest_id,
            Some(guest_user_id),
            reward_high,
            RedeemRewardInput {
                booking_id: None,
                notes: None,
            },
        )
        .await;
        assert!(matches!(blocked, Err(ApiError::BadRequest(_))));

        sqlx::query("UPDATE loyalty_accounts SET current_tier_id = $1 WHERE id = $2")
            .bind(tier_high_id)
            .bind(account_id)
            .execute(&pool)
            .await
            .expect("upgrade member to high tier");

        loyalty_svc::redeem_reward_for_guest(
            &pool,
            guest_id,
            Some(guest_user_id),
            reward_low,
            RedeemRewardInput {
                booking_id: None,
                notes: None,
            },
        )
        .await
        .expect("higher sort_order unlocks lower-tier reward");

        let adj = loyalty_svc::manual_adjustment(
            &pool,
            staff_id,
            member_id,
            ManualAdjustmentInput {
                points_delta: 500,
                reason: "Audit test credit".into(),
                allow_negative_balance: None,
            },
        )
        .await
        .expect("manual adjustment succeeds");
        assert!(adj.id > 0);

        let audit_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs \
             WHERE action = 'loyalty.manual_adjustment' AND resource_id = $1",
        )
        .bind(member_id)
        .fetch_one(&pool)
        .await
        .expect("count manual adjustment audit");
        assert!(audit_count >= 1);

        let overflow = loyalty_svc::manual_adjustment(
            &pool,
            staff_id,
            member_id,
            ManualAdjustmentInput {
                points_delta: i32::MAX,
                reason: "Overflow attempt check".into(),
                allow_negative_balance: None,
            },
        )
        .await;
        assert!(matches!(overflow, Err(ApiError::BadRequest(_))));

        let _ = sqlx::query("DELETE FROM loyalty_redemptions WHERE member_id = $1")
            .bind(member_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM loyalty_transactions WHERE member_id = $1")
            .bind(member_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM loyalty_accounts WHERE id = $1")
            .bind(account_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM loyalty_members WHERE id = $1")
            .bind(member_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM loyalty_rewards WHERE id IN ($1, $2)")
            .bind(reward_high)
            .bind(reward_low)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM loyalty_tiers WHERE id IN ($1, $2)")
            .bind(tier_high_id)
            .bind(tier_low_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id IN ($1, $2)")
            .bind(guest_user_id)
            .bind(staff_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
            .bind(guest_id)
            .execute(&pool)
            .await;
    }

    #[tokio::test]
    async fn b7_analytics_generate_report_rejects_excessive_date_range() {
        let Some((pool, _guard)) = setup_pg().await else {
            return;
        };
        let tag = uniq_tag();
        let staff_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, NULL, 'Analytics Staff', 'staff', true, true) RETURNING id",
        )
        .bind(format!("b7_anl_{tag}"))
        .bind(format!("b7-anl-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert analytics staff");

        let res = analytics_svc::generate_report(
            &pool,
            staff_id,
            ReportQuery {
                report_type: "revenue".into(),
                start_date: "2024-01-01".into(),
                end_date: "2025-06-01".into(),
                shift: None,
                drawer: None,
                company_name: None,
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await;
        assert!(matches!(res, Err(ApiError::BadRequest(_))));

        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(staff_id)
            .execute(&pool)
            .await;
    }

    #[tokio::test]
    async fn b7_communications_test_send_blocks_suppressed_email() {
        let Some((pool, _guard)) = setup_pg().await else {
            return;
        };
        let tag = uniq_tag();
        let staff_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
             VALUES ($1, $2, NULL, 'Comms Staff', 'staff', true, true) RETURNING id",
        )
        .bind(format!("b7_cms_{tag}"))
        .bind(format!("b7-cms-{tag}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("insert comms staff");

        let campaign_id: i64 = sqlx::query_scalar(
            "INSERT INTO email_campaigns (name, campaign_type, topic, status, subject, body_html, created_by) \
             VALUES ($1, 'announcement', 'announcement', 'draft', 'B7 Test Subject', '<p>Hello</p>', $2) RETURNING id",
        )
        .bind(format!("B7 Campaign {tag}"))
        .bind(staff_id)
        .fetch_one(&pool)
        .await
        .expect("insert email campaign");

        let suppressed = format!("b7-suppressed-{tag}@example.test");
        sqlx::query(
            "INSERT INTO email_suppressions (email, reason, source) VALUES ($1, 'manual', 'test')",
        )
        .bind(&suppressed)
        .execute(&pool)
        .await
        .expect("insert email suppression");

        let res = comms_svc::test_send_campaign(
            &pool,
            staff_id,
            campaign_id,
            TestSendInput {
                recipient_email: suppressed.to_uppercase(),
            },
            None,
            None,
        )
        .await;
        assert!(matches!(res, Err(ApiError::Conflict(_))));

        let _ = sqlx::query("DELETE FROM email_suppressions WHERE email = $1")
            .bind(&suppressed)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM email_campaigns WHERE id = $1")
            .bind(campaign_id)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(staff_id)
            .execute(&pool)
            .await;
    }

    #[test]
    fn b7_payments_query_limit_offset_and_google_identity_fingerprint() {
        let clamped_low = PendingPaymentsQuery {
            page: Some(-5),
            per_page: Some(999),
        }
        .limit_offset();
        assert_eq!(clamped_low, (100, 0));

        let clamped_high = PendingPaymentsQuery {
            page: Some(i64::MAX),
            per_page: Some(50),
        }
        .limit_offset();
        assert_eq!(clamped_high, (50, 99_999 * 50));

        let fp_a = google_identity_fingerprint("ab", "cd");
        let fp_b = google_identity_fingerprint("abc", "d");
        assert_eq!(fp_a, google_identity_fingerprint("ab", "cd"));
        assert_ne!(fp_a, fp_b);
        assert_eq!(fp_a.len(), 16);
    }
}
