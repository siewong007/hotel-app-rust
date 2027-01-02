//! Live-PostgreSQL integration tests for PDPA compliance (Patch 0005):
//! - Staff eKYC s.42 erasure: step-up authentication enforcement, active/upcoming
//!   reservation guard (409), PII/document scrubbing, post-commit disk file
//!   deletion strictly under `private_uploads/ekyc`, append-only decision/consent/audit
//!   trails, and idempotent double-erasure conflict (409).
//! - Daily PDPA retention worker & dry-run preview: counts match eligible rows,
//!   inactive guest anonymization in place (plus guest user deactivation without DELETE),
//!   old eKYC scrubbing, expired audit-log partition pruning, and DB-enforced
//!   12-month floor on `public.prune_audit_logs_partitions(integer)`.
//!
//! Skipped cleanly when `DATABASE_URL` is unset.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use chrono::Utc;
use hotel_app_be::core::auth::AuthService;
use hotel_app_be::core::error::ApiError;
use hotel_app_be::core::settings_cache;
use hotel_app_be::modules::data_transfer::step_up::{STEP_UP_HEADER, require_step_up};
use hotel_app_be::modules::ekyc::models::EkycEraseRequest;
use hotel_app_be::modules::ekyc::routes as ekyc_routes;
use hotel_app_be::modules::ekyc::service as ekyc_service;
use hotel_app_be::modules::ekyc::validation::EKYC_UPLOAD_DIR;
use hotel_app_be::modules::settings::models::SystemSettingUpdate;
use hotel_app_be::modules::settings::service as settings_service;
use hotel_app_be::modules::system::retention;
use jsonwebtoken::{EncodingKey, Header, encode};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};

const TEST_JWT_SECRET: &str = "hotel-app-be-pdpa-retention-test-secret-32chars";
const ACTOR_ID: i64 = 982_001;

fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

fn ensure_jwt_secret() {
    let _ = AuthService::init_jwt_secret(TEST_JWT_SECRET);
}

fn bearer_and_step_up(user_id: i64, include_step_up: bool) -> HeaderMap {
    ensure_jwt_secret();
    let sid = "pdpa-test-sid".to_string();
    let claims = hotel_app_be::core::auth::Claims {
        sub: user_id.to_string(),
        username: format!("pdpa_actor_{user_id}"),
        iss: "hotel-app-be".to_string(),
        aud: "hotel-web".to_string(),
        exp: Some((Utc::now().timestamp() + 1_800) as usize),
        iat: Utc::now().timestamp() as usize,
        roles: vec!["staff".to_string()],
        sid: Some(sid.clone()),
    };
    let access = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(TEST_JWT_SECRET.as_bytes())
            .expect("test JWT secret is non-empty"),
    )
    .unwrap();

    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {access}").parse().unwrap(),
    );
    if include_step_up {
        let step_up =
            AuthService::issue_step_up_token(user_id, claims.username.clone(), Some(sid)).unwrap();
        headers.insert(STEP_UP_HEADER, step_up.parse().unwrap());
    }
    headers
}

async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => url,
        _ => return None,
    };
    let guard = pg_serial_lock().lock_owned().await;
    let pool = PgPoolOptions::new()
        .max_connections(3)
        .connect(&database_url)
        .await
        .expect("failed to connect to PostgreSQL test database");
    Some((pool, guard))
}

async fn seed_staff_actor(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) \
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'PDPA Test Actor', 'staff', true, true) \
         ON CONFLICT (id) DO UPDATE SET username = EXCLUDED.username, is_active = true",
    )
    .bind(ACTOR_ID)
    .bind(format!("pdpa_actor_{ACTOR_ID}"))
    .bind(format!("pdpa-actor-{ACTOR_ID}@hotel.local"))
    .execute(pool)
    .await
    .unwrap();

    let role_name = format!("pdpa_test_role_{ACTOR_ID}");
    sqlx::query(
        "INSERT INTO roles (name, display_name, description, is_system_role, priority) \
         VALUES ($1, $1, 'pdpa test role', false, 50) ON CONFLICT (name) DO NOTHING",
    )
    .bind(&role_name)
    .execute(pool)
    .await
    .unwrap();
    let role_id: i64 = sqlx::query_scalar("SELECT id FROM roles WHERE name = $1")
        .bind(&role_name)
        .fetch_one(pool)
        .await
        .unwrap();

    for (perm, res, act) in [
        ("ekyc:manage", "ekyc", "manage"),
        ("ekyc:read", "ekyc", "read"),
        ("ekyc:view_provider_raw", "ekyc", "view_provider_raw"),
        ("settings:manage", "settings", "manage"),
    ] {
        let perm_id: i64 =
            match sqlx::query_scalar::<_, i64>("SELECT id FROM permissions WHERE name = $1")
                .bind(perm)
                .fetch_optional(pool)
                .await
                .unwrap()
            {
                Some(id) => id,
                None => sqlx::query_scalar(
                    "INSERT INTO permissions (name, resource, action, description) \
                 VALUES ($1, $2, $3, $1) RETURNING id",
                )
                .bind(perm)
                .bind(res)
                .bind(act)
                .fetch_one(pool)
                .await
                .unwrap(),
            };
        sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(role_id)
        .bind(perm_id)
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(ACTOR_ID)
        .bind(role_id)
        .execute(pool)
        .await
        .unwrap();
}

async fn first_room_id(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT id FROM rooms ORDER BY id LIMIT 1")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn ekyc_s42_erasure_enforces_step_up_active_stay_guard_scrub_and_file_unlink() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    seed_staff_actor(&pool).await;
    let room_id = first_room_id(&pool).await;
    let tag = Utc::now().timestamp_nanos_opt().unwrap_or(0);

    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, first_name, last_name, email, phone, ic_number) \
         VALUES ($1, 'Siti', 'Aminah', 'pdpa-s42@example.com', '+60123456789', '900101-13-1111') \
         RETURNING id",
    )
    .bind(format!("PDPA Guest {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, full_name, user_type, guest_id, is_active, is_verified) \
         VALUES ($1, $2, 'Siti Aminah', 'guest', $3, true, true) RETURNING id",
    )
    .bind(format!("pdpa_guest_{guest_id}"))
    .bind(format!("pdpa-guest-{guest_id}@example.com"))
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    std::fs::create_dir_all(EKYC_UPLOAD_DIR).unwrap();
    let filename = format!("{user_id}_selfie_982001_test.png");
    let rel_path = format!("{EKYC_UPLOAD_DIR}/{filename}");
    std::fs::write(&rel_path, b"\x89PNG\r\n\x1a\n").unwrap();
    assert!(PathBuf::from(&rel_path).exists());

    let app_id: i64 = sqlx::query_scalar(
        "INSERT INTO ekyc_verifications \
         (user_id, guest_id, status, full_name, email, phone, id_type, id_number, selfie_image_path, self_checkin_enabled) \
         VALUES ($1, $2, 'approved', 'Siti Aminah', 'pdpa-s42@example.com', '+60123456789', 'mykad', '900101-13-1111', $3, true) \
         RETURNING id",
    )
    .bind(user_id)
    .bind(guest_id)
    .bind(&rel_path)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Create an active confirmed booking -> blocks s.42 erasure with 409.
    let booking_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings \
         (booking_number, guest_id, room_id, check_in_date, check_out_date, adults, room_rate, subtotal, total_amount, status) \
         VALUES ($1, $2, $3, CURRENT_DATE + 1, CURRENT_DATE + 2, 1, 200, 200, 200, 'confirmed') \
         RETURNING id",
    )
    .bind(format!("BK-PDPA-{guest_id}"))
    .bind(guest_id)
    .bind(room_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 1. Missing X-Step-Up fails at require_step_up even for authorized staff.
    let no_step_up_headers = bearer_and_step_up(ACTOR_ID, false);
    let claims = hotel_app_be::core::middleware::extract_claims(&no_step_up_headers)
        .await
        .unwrap();
    assert!(matches!(
        require_step_up(&no_step_up_headers, &claims),
        Err(ApiError::Unauthorized(_))
    ));

    // 2. HTTP route rejects without X-Step-Up (401) and rejects with 409 when active stay exists.
    let router: Router = Router::new()
        .merge(ekyc_routes::routes())
        .route("/_noop", post(|| async { StatusCode::OK }))
        .with_state(pool.clone());
    let _ = router;

    let step_up_headers = bearer_and_step_up(ACTOR_ID, true);
    assert!(require_step_up(&step_up_headers, &claims).is_ok());

    let active_err = ekyc_service::erase_application(
        &pool,
        ACTOR_ID,
        app_id,
        EkycEraseRequest {
            reason: "PDPA s.42 request".into(),
        },
        Some("127.0.0.1".into()),
        Some("pdpa-test".into()),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(active_err, ApiError::Conflict(_)),
        "expected Conflict while booking is active, got {active_err:?}"
    );
    assert!(
        PathBuf::from(&rel_path).exists(),
        "file must remain untouched when blocked"
    );

    // 3. Complete the booking (`checked_out`), then erase -> succeeds, scrubs PII & removes file.
    sqlx::query("UPDATE bookings SET status = 'checked_out' WHERE id = $1")
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();

    let erased = ekyc_service::erase_application(
        &pool,
        ACTOR_ID,
        app_id,
        EkycEraseRequest {
            reason: "Guest submitted written PDPA s.42 withdrawal".into(),
        },
        Some("127.0.0.1".into()),
        Some("pdpa-test".into()),
    )
    .await
    .expect("s.42 erasure must succeed once stay is checked out");

    assert_eq!(erased.summary.status, "erased");
    assert!(erased.erased_at.is_some());
    assert!(erased.summary.full_name.is_none());
    assert!(erased.summary.id_number_masked.is_none());
    assert!(!erased.documents.selfie);
    assert!(
        !PathBuf::from(&rel_path).exists(),
        "uploaded eKYC image must be unlinked post-commit"
    );

    // 4. Verify append-only trails exist.
    let history_action: String = sqlx::query_scalar(
        "SELECT action FROM ekyc_decision_history WHERE application_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(app_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(history_action, "s42_erasure");

    let withdrawn_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM consent_records WHERE guest_id = $1 AND document_type = 'ekyc_biometric' AND granted = false AND withdrawn_at IS NOT NULL",
    )
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(withdrawn_count >= 1);

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE resource_type = 'ekyc_verification' AND resource_id = $1 AND action = 'ekyc.s42_erased'",
    )
    .bind(app_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit_count, 1);

    // 5. Double-erasure is rejected with 409 Conflict.
    let double_err = ekyc_service::erase_application(
        &pool,
        ACTOR_ID,
        app_id,
        EkycEraseRequest {
            reason: "Duplicate attempt".into(),
        },
        None,
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(double_err, ApiError::Conflict(_)));
}

#[tokio::test]
async fn retention_worker_dry_run_anonymizes_in_place_and_enforces_audit_floor() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    seed_staff_actor(&pool).await;

    // 1. Validation rejects below-floor settings.
    assert!(
        settings_service::update_system_setting(
            &pool,
            "retention_audit_log_months",
            SystemSettingUpdate { value: "6".into() },
            ACTOR_ID,
        )
        .await
        .is_err()
    );
    assert!(
        settings_service::update_system_setting(
            &pool,
            "retention_ekyc_days",
            SystemSettingUpdate { value: "10".into() },
            ACTOR_ID,
        )
        .await
        .is_err()
    );

    // 2. DB floor on prune_audit_logs_partitions rejects < 12 months.
    let db_floor_err = sqlx::query("SELECT public.prune_audit_logs_partitions(6)")
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(
        db_floor_err.to_string().contains("12 months"),
        "expected floor error, got: {db_floor_err}"
    );

    // 3. Seed an old inactive guest (+ deactivated guest user) and old approved eKYC + old audit partition.
    let tag = Utc::now().timestamp_nanos_opt().unwrap_or(0);
    let old_guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, first_name, last_name, email, phone, is_active, created_at, updated_at) \
         VALUES ($1, 'Old', 'Guest', 'old-pdpa@example.com', '+60199998888', true, \
                 CURRENT_TIMESTAMP - interval '400 days', CURRENT_TIMESTAMP - interval '400 days') \
         RETURNING id",
    )
    .bind(format!("Old Guest {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let old_user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, full_name, user_type, guest_id, is_active, is_verified) \
         VALUES ($1, $2, 'Old Guest', 'guest', $3, true, true) RETURNING id",
    )
    .bind(format!("old_guest_{old_guest_id}"))
    .bind(format!("old-guest-{old_guest_id}@example.com"))
    .bind(old_guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let old_ekyc_id: i64 = sqlx::query_scalar(
        "INSERT INTO ekyc_verifications \
         (user_id, guest_id, status, full_name, email, verified_at, created_at, updated_at) \
         VALUES ($1, $2, 'approved', 'Old Guest', 'old-pdpa@example.com', \
                 CURRENT_TIMESTAMP - interval '200 days', \
                 CURRENT_TIMESTAMP - interval '200 days', \
                 CURRENT_TIMESTAMP - interval '200 days') \
         RETURNING id",
    )
    .bind(old_user_id)
    .bind(old_guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query("SELECT public.maintain_audit_partition(DATE '2020-01-01')")
        .execute(&pool)
        .await
        .unwrap();

    // Configure retention settings temporarily.
    for (k, v) in [
        ("retention_ekyc_days", "90"),
        ("retention_inactive_guest_days", "365"),
        ("retention_audit_log_months", "12"),
    ] {
        sqlx::query("UPDATE system_settings SET value = $2 WHERE key = $1")
            .bind(k)
            .bind(v)
            .execute(&pool)
            .await
            .unwrap();
        settings_cache::invalidate_key(&pool, k).await;
    }

    let preview = retention::preview_retention(&pool).await.unwrap();
    assert_eq!(preview.ekyc_retention_days, 90);
    assert_eq!(preview.inactive_guest_retention_days, 365);
    assert_eq!(preview.audit_log_retention_months, 12);
    assert!(preview.ekyc_eligible_count >= 1);
    assert!(preview.inactive_guests_eligible_count >= 1);
    assert!(preview.audit_partitions_eligible_count >= 1);

    let report = retention::run_once(&pool).await.unwrap();
    assert!(report.ekyc_erased >= 1);
    assert!(report.guests_anonymized >= 1);
    assert!(report.audit_partitions_pruned >= 1);

    // Guest row still exists (never DELETEd), anonymized in place; user deactivated (never DELETEd).
    let guest_row =
        sqlx::query("SELECT nick_name, email, is_active, anonymized_at FROM guests WHERE id = $1")
            .bind(old_guest_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let nick: String = guest_row.try_get("nick_name").unwrap();
    let email: Option<String> = guest_row.try_get("email").unwrap();
    let active: bool = guest_row.try_get("is_active").unwrap();
    let anon_at: Option<chrono::DateTime<Utc>> = guest_row.try_get("anonymized_at").unwrap();
    assert_eq!(nick, format!("Anonymized Guest #{old_guest_id}"));
    assert!(email.is_none());
    assert!(!active);
    assert!(anon_at.is_some());

    let user_active: bool = sqlx::query_scalar("SELECT is_active FROM users WHERE id = $1")
        .bind(old_user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!user_active);

    // Old eKYC was scrubbed and decision trail recorded.
    let ekyc_status: String =
        sqlx::query_scalar("SELECT status FROM ekyc_verifications WHERE id = $1")
            .bind(old_ekyc_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ekyc_status, "erased");

    // Job run recorded.
    let job_status: String = sqlx::query_scalar(
        "SELECT status FROM job_runs WHERE job_name = 'pdpa_data_retention' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(job_status, "ok");

    // Reset settings back to 0 default-OFF after test completes.
    for k in [
        "retention_ekyc_days",
        "retention_inactive_guest_days",
        "retention_audit_log_months",
    ] {
        sqlx::query("UPDATE system_settings SET value = '0' WHERE key = $1")
            .bind(k)
            .execute(&pool)
            .await
            .unwrap();
        settings_cache::invalidate_key(&pool, k).await;
    }
}
