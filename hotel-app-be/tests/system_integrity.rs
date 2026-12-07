#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{Request, StatusCode};
use hotel_app_be::modules::system::integrity::{
    ReconcileRequest, reconcile_integrity, run_integrity_check,
};
use hotel_app_be::routes::create_router;
use rust_decimal::Decimal;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::str::FromStr;
use tower::util::ServiceExt;

const ACTOR_ID: i64 = 989_001;
const GUEST_ID: i64 = 989_002;
const ROOM_TYPE_ID: i64 = 989_003;
const ROOM_A_ID: i64 = 989_004;
const ROOM_B_ID: i64 = 989_005;
const BOOKING_DRIFT_ID: i64 = 989_010;
const BOOKING_PAYPAL_ID: i64 = 989_011;
const LEDGER_DRIFT_ID: i64 = 989_020;
const ORPHAN_SESSION_TOKEN_HASH: &str = "testorphan";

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
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        eprintln!("Skipping system_integrity test because DATABASE_URL is not set");
        return None;
    };
    static INIT_ENV: std::sync::Once = std::sync::Once::new();
    INIT_ENV.call_once(|| {
        unsafe {
            std::env::set_var("JWT_SECRET", "hotel-app-be-system-integrity-secret-32c");
        }
        let _ = hotel_app_be::core::config::init_from_env();
        let _ =
            hotel_app_be::AuthService::init_jwt_secret("hotel-app-be-system-integrity-secret-32c");
    });
    let guard = pg_serial_lock().lock_owned().await;
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&database_url)
        .await
        .expect("connect to test postgres");
    Some((pool, guard))
}

async fn cleanup_fixtures(pool: &PgPool) {
    sqlx::query("DELETE FROM payments WHERE booking_id IN ($1, $2)")
        .bind(BOOKING_DRIFT_ID)
        .bind(BOOKING_PAYPAL_ID)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM invoices WHERE booking_id IN ($1, $2)")
        .bind(BOOKING_DRIFT_ID)
        .bind(BOOKING_PAYPAL_ID)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM bookings WHERE id IN ($1, $2)")
        .bind(BOOKING_DRIFT_ID)
        .bind(BOOKING_PAYPAL_ID)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM customer_ledger_payments WHERE ledger_id = $1")
        .bind(LEDGER_DRIFT_ID)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM customer_ledgers WHERE id = $1")
        .bind(LEDGER_DRIFT_ID)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM guest_portal_sessions WHERE guest_id = $1 OR token_hash = $2")
        .bind(GUEST_ID)
        .bind(ORPHAN_SESSION_TOKEN_HASH)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM rooms WHERE id IN ($1, $2)")
        .bind(ROOM_A_ID)
        .bind(ROOM_B_ID)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(ROOM_TYPE_ID)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(GUEST_ID)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn integrity_verifier_detects_dry_runs_and_heals_safe_drifts() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    cleanup_fixtures(&pool).await;

    sqlx::query(
        "INSERT INTO users (id, username, email, user_type, is_active, is_verified) \
         OVERRIDING SYSTEM VALUE VALUES ($1, 'integ_actor_989', 'integ-989@hotel.local', 'staff', true, true) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(ACTOR_ID)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO guests (id, nick_name, first_name, last_name, email, guest_type, tourism_type, created_by) \
         OVERRIDING SYSTEM VALUE VALUES ($1, 'Integrity Guest 989', 'Integrity', 'Guest989', 'integ-guest@hotel.local', 'non_member', 'local', $2) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(GUEST_ID)
    .bind(ACTOR_ID)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO room_types (id, code, name, base_price, max_occupancy) \
         OVERRIDING SYSTEM VALUE VALUES ($1, 'INTEG989', 'Integrity Suite', 200.00, 2) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(ROOM_TYPE_ID)
    .execute(&pool)
    .await
    .unwrap();

    for (rid, num) in [(ROOM_A_ID, "I-989A"), (ROOM_B_ID, "I-989B")] {
        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'available') \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(rid)
        .bind(num)
        .bind(ROOM_TYPE_ID)
        .execute(&pool)
        .await
        .unwrap();
    }

    // 1 + 2. Booking payment status drift & invoice settlement drift
    sqlx::query(
        "INSERT INTO bookings (id, booking_number, guest_id, guest_name, guest_email, \
         room_id, check_in_date, check_out_date, adults, room_rate, subtotal, total_amount, \
         status, payment_status, created_by) \
         OVERRIDING SYSTEM VALUE VALUES \
         ($1, 'BK-INTEG-98910', $2, 'Integrity Guest 989', 'integ-guest@hotel.local', \
          $3, '2026-11-10', '2026-11-11', 1, 200.00, 200.00, 200.00, 'confirmed', 'unpaid', $4)",
    )
    .bind(BOOKING_DRIFT_ID)
    .bind(GUEST_ID)
    .bind(ROOM_A_ID)
    .bind(ACTOR_ID)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status, created_by) \
         VALUES (gen_uuidv7(), $1, 200.00, 'cash', 'booking', 'completed', $2)",
    )
    .bind(BOOKING_DRIFT_ID)
    .bind(ACTOR_ID)
    .execute(&pool)
    .await
    .unwrap();

    // Force payment_status drift after payment trigger fires
    sqlx::query("UPDATE bookings SET payment_status = 'unpaid' WHERE id = $1")
        .bind(BOOKING_DRIFT_ID)
        .execute(&pool)
        .await
        .unwrap();

    let inv_id: i64 = sqlx::query_scalar(
        "INSERT INTO invoices (invoice_number, booking_id, bill_to_guest_id, billing_name, \
         subtotal, total_amount, paid_amount, line_items, status) \
         VALUES ('INV-INTEG-98910', $1, $2, 'Integrity Guest 989', 200.00, 200.00, 0.00, '[]'::jsonb, 'issued') \
         RETURNING id",
    )
    .bind(BOOKING_DRIFT_ID)
    .bind(GUEST_ID)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 3. Customer ledger balance drift
    sqlx::query(
        "INSERT INTO customer_ledgers (id, company_name, description, expense_type, amount, paid_amount, status, created_by) \
         OVERRIDING SYSTEM VALUE VALUES \
         ($1, 'Integrity Corp 989', 'Stale ledger balance test', 'Corporate Room Charge', 150.00, 0.00, 'pending', $2)",
    )
    .bind(LEDGER_DRIFT_ID)
    .bind(ACTOR_ID)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO customer_ledger_payments (ledger_id, payment_amount, payment_method, processed_by) \
         VALUES ($1, 150.00, 'bank_transfer', $2)",
    )
    .bind(LEDGER_DRIFT_ID)
    .bind(ACTOR_ID)
    .execute(&pool)
    .await
    .unwrap();

    // 4. Orphaned expired portal session
    let session_id: i64 = sqlx::query_scalar(
        "INSERT INTO guest_portal_sessions (guest_id, token_hash, expires_at) \
         VALUES ($1, $2, CURRENT_TIMESTAMP - INTERVAL '2 days') \
         RETURNING id",
    )
    .bind(GUEST_ID)
    .bind(ORPHAN_SESSION_TOKEN_HASH)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 5. Stuck PayPal processing lock (> 15m) — manual review only
    sqlx::query(
        "INSERT INTO bookings (id, booking_number, guest_id, guest_name, guest_email, \
         room_id, check_in_date, check_out_date, adults, room_rate, subtotal, total_amount, \
         status, payment_status, created_by) \
         OVERRIDING SYSTEM VALUE VALUES \
         ($1, 'BK-INTEG-98911', $2, 'Integrity Guest 989', 'integ-guest@hotel.local', \
          $3, '2026-11-12', '2026-11-13', 1, 200.00, 200.00, 200.00, 'pending_payment', 'unpaid', $4)",
    )
    .bind(BOOKING_PAYPAL_ID)
    .bind(GUEST_ID)
    .bind(ROOM_B_ID)
    .bind(ACTOR_ID)
    .execute(&pool)
    .await
    .unwrap();

    let stuck_pay_id: i64 = sqlx::query_scalar(
        "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status, processed_at, created_by) \
         VALUES (gen_uuidv7(), $1, 200.00, 'paypal', 'booking', 'processing', CURRENT_TIMESTAMP - INTERVAL '30 minutes', $2) \
         RETURNING id",
    )
    .bind(BOOKING_PAYPAL_ID)
    .bind(ACTOR_ID)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Scan in READ ONLY transaction
    let report = run_integrity_check(&pool)
        .await
        .expect("run_integrity_check");
    assert_eq!(report.total_checks, 10);
    assert_eq!(report.overall_status, "critical");

    let find = |id: &str| report.checks.iter().find(|c| c.id == id).unwrap().clone();
    assert!(
        find("booking_payment_status_drift")
            .sample_ids
            .contains(&BOOKING_DRIFT_ID)
    );
    assert!(
        find("invoice_settlement_drift")
            .sample_ids
            .contains(&inv_id)
    );
    assert!(
        find("ledger_balance_drift")
            .sample_ids
            .contains(&LEDGER_DRIFT_ID)
    );
    assert!(
        find("orphaned_guest_portal_sessions")
            .sample_ids
            .contains(&session_id)
    );
    assert!(
        find("stuck_paypal_processing")
            .sample_ids
            .contains(&stuck_pay_id)
    );
    assert!(!find("stuck_paypal_processing").auto_healable);

    // Dry run must preview without mutating DB
    let dry = reconcile_integrity(
        &pool,
        ACTOR_ID,
        Some("127.0.0.1".to_string()),
        Some("test-suite".to_string()),
        ReconcileRequest {
            check_ids: None,
            dry_run: true,
        },
    )
    .await
    .expect("dry_run reconcile");
    assert!(dry.dry_run);
    assert!(dry.results.iter().all(|r| r.healed_count >= 1));
    let still_unpaid: String =
        sqlx::query_scalar("SELECT payment_status FROM bookings WHERE id = $1")
            .bind(BOOKING_DRIFT_ID)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(still_unpaid, "unpaid");

    // Live heal: repairs all 4 safe invariants and leaves stuck PayPal lock untouched
    let healed = reconcile_integrity(
        &pool,
        ACTOR_ID,
        Some("127.0.0.1".to_string()),
        Some("test-suite".to_string()),
        ReconcileRequest {
            check_ids: None,
            dry_run: false,
        },
    )
    .await
    .expect("live reconcile");
    assert!(!healed.dry_run);

    let bk_status: String = sqlx::query_scalar("SELECT payment_status FROM bookings WHERE id = $1")
        .bind(BOOKING_DRIFT_ID)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(bk_status, "paid");

    let (inv_paid, inv_status): (Decimal, String) =
        sqlx::query_as("SELECT paid_amount, status FROM invoices WHERE id = $1")
            .bind(inv_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(inv_paid, d("200.00"));
    assert_eq!(inv_status, "paid");

    let (ledger_paid, ledger_status): (Decimal, String) =
        sqlx::query_as("SELECT paid_amount, status FROM customer_ledgers WHERE id = $1")
            .bind(LEDGER_DRIFT_ID)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ledger_paid, d("150.00"));
    assert_eq!(ledger_status, "paid");

    let session_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM guest_portal_sessions WHERE id = $1)")
            .bind(session_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!session_exists);

    let post_stuck = healed
        .post_report
        .checks
        .iter()
        .find(|c| c.id == "stuck_paypal_processing")
        .unwrap();
    assert!(post_stuck.sample_ids.contains(&stuck_pay_id));

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE user_id = $1 AND action = 'system.integrity_reconcile'",
    )
    .bind(ACTOR_ID)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(audit_count >= 1);

    cleanup_fixtures(&pool).await;
}

#[tokio::test]
async fn integrity_endpoints_reject_unauthenticated_requests() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    let app = create_router(pool);

    let get_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/integrity-check")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_resp.status(), StatusCode::UNAUTHORIZED);

    let mut post_req = Request::builder()
        .method("POST")
        .uri("/api/system/integrity-check/reconcile")
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    post_req
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            12345,
        ))));
    let post_resp = app.oneshot(post_req).await.unwrap();
    assert_eq!(post_resp.status(), StatusCode::UNAUTHORIZED);
}
