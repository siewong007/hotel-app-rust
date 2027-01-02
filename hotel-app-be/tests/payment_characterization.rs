//! Characterization tests for the payment domain functions that previously
//! had ZERO test callers: `record_payment`, `approve_payment`,
//! `reject_payment`, `refund_deposit` / `revert_deposit_refund`,
//! `forfeit_deposit`, and the
//! network-free boundary of `capture_paypal_payment`. Business logic lives in
//! `src/services/payments.rs` (thin orchestration: transactions, audit,
//! notifications) over `src/repositories/payment.rs` (the actual SQL).
//!
//! Requires `DATABASE_URL` (PostgreSQL); tests skip gracefully without it,
//! same convention as `tests/invoice_numbering.rs` / `tests/ledger_service.rs`.
//!
//! Fixture IDs live in the assigned 940_2xx block (940_200-940_299). NOTE:
//! `tests/booking_service.rs` already occupies 940_201/940_202/940_203
//! (guest_id and one room_id) inside that same numeric range -- grepped and
//! confirmed before picking IDs below; every ID here starts at 940_210 to
//! stay clear of that collision. No ID is reused across two test fns in this
//! file (grepped before use, per `.claude/rules/lessons.md` 2026-07-27).
//!
//! FORMERLY KNOWN BUGS — both fixed; the `#[ignore]` markers that pinned them
//! were removed by the fixing commits (`5405347fb` for (a), `e905c2b5f` for
//! (b)):
//! (a) `create_payment` (via `calculate_payment_summary`) used to charge a
//!     room-only `base_price * nights` recalculation instead of the booking's
//!     `billable_total()` (`total_amount + tourism_tax_amount +
//!     extra_bed_charge`).
//! (b) `approve_payment` used to complete a pending payment without
//!     re-verifying the gateway capture; PayPal payments now cannot be
//!     approved manually at all (`modules/payments/service.rs`).

#![allow(clippy::unwrap_used)]

use axum::extract::{Extension, Path, State};
use hotel_app_be::constants::PaymentMethod;
use hotel_app_be::core::error::ApiError;
use hotel_app_be::models::{
    AdjustPaymentDateRequest, PaymentRequest, RecordPaymentRequest, UpdatePaymentRequest,
};
use hotel_app_be::modules::bookings::get_booking_timeline_handler;
use hotel_app_be::modules::bookings::repository::BookingRepository;
use hotel_app_be::modules::payments::repository::PaymentRepository;
use hotel_app_be::modules::payments::service as payments;
use hotel_app_be::modules::system::repository as system_repository;
use rust_decimal::Decimal;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::Barrier;
use tokio::time::{Duration, sleep, timeout};

/// Parse a decimal literal for test fixtures/assertions.
fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

// Serializes test fns within THIS binary (same pattern as
// tests/booking_service.rs / tests/invoice_numbering.rs / tests/ledger_service.rs).
fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!(
                "Skipping PostgreSQL payment-characterization test because DATABASE_URL is not set"
            );
            return None;
        }
    };
    let guard = pg_serial_lock().lock_owned().await;
    let pool = PgPoolOptions::new()
        .max_connections(5)
        // The baseline's append-only trigger on audit_logs forbids the fixture
        // cleanups below; test pools opt out session-locally.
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

async fn ensure_admin_actor(pool: &PgPool, actor_id: i64) {
    sqlx::query(
        "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) \
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 'staff', true, true) \
         ON CONFLICT (id) DO UPDATE SET username = EXCLUDED.username",
    )
    .bind(actor_id)
    .bind(format!("pay_test_actor_{actor_id}"))
    .bind(format!("pay-test-actor-{actor_id}@hotel.local"))
    .bind("Payment Test Actor")
    .execute(pool)
    .await
    .unwrap();
}

/// Assign a seeded role to a fixture actor, then flush the RBAC cache so a
/// permission set cached by an earlier check in the same test can't hide the
/// grant.
async fn grant_role(pool: &PgPool, user_id: i64, role_name: &str) {
    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id) \
         SELECT $1, r.id FROM roles r WHERE r.name = $2 \
         ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(role_name)
    .execute(pool)
    .await
    .unwrap();
    hotel_app_be::core::rbac_cache::clear_all();
}

async fn seed_room_type(pool: &PgPool, room_type_id: i64, base_price: Decimal) {
    sqlx::query(
        "INSERT INTO room_types (id, code, name, base_price, max_occupancy, keycard_deposit_amount, service_charge_percentage) \
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 2, 0, 0) \
         ON CONFLICT (id) DO UPDATE SET base_price = EXCLUDED.base_price, keycard_deposit_amount = 0, service_charge_percentage = 0",
    )
    .bind(room_type_id)
    .bind(format!("PAYRT{room_type_id}"))
    .bind(format!("Payment Test Room Type {room_type_id}"))
    .bind(base_price)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_room(pool: &PgPool, room_id: i64, room_type_id: i64) {
    sqlx::query(
        "INSERT INTO rooms (id, room_number, room_type_id, status) \
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'available') \
         ON CONFLICT (id) DO UPDATE SET room_number = EXCLUDED.room_number, room_type_id = EXCLUDED.room_type_id, status = 'available'",
    )
    .bind(room_id)
    .bind(format!("PAY{room_id}"))
    .bind(room_type_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_guest(pool: &PgPool, guest_id: i64) {
    // tourism_type is pinned to 'local' (never left NULL) so
    // `trg_enforce_booking_tourism_tax` always computes tourism_tax_amount = 0
    // for every fixture in this file -- see the invariant assertion at the end
    // of `seed_booking` below.
    sqlx::query(
        "INSERT INTO guests (id, nick_name, first_name, last_name, email, tourism_type) \
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, 'Payment', $3, $4, 'local') \
         ON CONFLICT (id) DO UPDATE SET nick_name = EXCLUDED.nick_name, tourism_type = 'local'",
    )
    .bind(guest_id)
    .bind(format!("Payment Test Guest {guest_id}"))
    .bind(format!("Guest{guest_id}"))
    .bind(format!("pay-test-guest-{guest_id}@hotel.local"))
    .execute(pool)
    .await
    .unwrap();
}

/// Everything needed to seed one booking fixture (plus its room/room_type/guest).
struct BookingFixture {
    room_type_id: i64,
    room_id: i64,
    guest_id: i64,
    booking_id: i64,
    actor_id: i64,
    status: &'static str,
    check_in: &'static str,
    check_out: &'static str,
    base_price: Decimal,
    subtotal: Decimal,
    total_amount: Decimal,
}

/// Seeds a room_type/room/guest/booking fixture set. `tourism_tax_amount` and
/// `extra_bed_charge` are explicitly pinned to 0 on every (re-)seed below --
/// `seed_guest` also pins `tourism_type = 'local'` so
/// `trg_enforce_booking_tourism_tax` (which recomputes `tourism_tax_amount` on
/// every insert/update of this booking) always lands on 0 too. The resulting
/// `billable_total() == total_amount` invariant is ASSERTED once at the end of
/// this function, immediately after seeding, for every fixture in this file --
/// not merely claimed in prose.
async fn seed_booking(pool: &PgPool, f: &BookingFixture) {
    seed_room_type(pool, f.room_type_id, f.base_price).await;
    seed_room(pool, f.room_id, f.room_type_id).await;
    seed_guest(pool, f.guest_id).await;

    // check_in/check_out/status are compile-time-controlled string literals
    // (never user input), inlined the same way tests/invoice_numbering.rs
    // inlines its date literals. tourism_tax_amount/extra_bed_charge are
    // literal 0s (never bind params) for the same reason.
    let sql = format!(
        "INSERT INTO bookings (
            id, booking_number, guest_id, guest_name, guest_email, room_id,
            check_in_date, check_out_date, adults, children,
            room_rate, subtotal, total_amount, status, payment_status, created_by,
            tourism_tax_amount, extra_bed_charge
         )
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6, '{check_in}', '{check_out}', 1, 0,
                 $7, $8, $9, '{status}', 'unpaid', $10, 0, 0)
         ON CONFLICT (id) DO UPDATE SET
            status = EXCLUDED.status,
            payment_status = 'unpaid',
            check_in_date = EXCLUDED.check_in_date,
            check_out_date = EXCLUDED.check_out_date,
            room_rate = EXCLUDED.room_rate,
            subtotal = EXCLUDED.subtotal,
            total_amount = EXCLUDED.total_amount,
            tourism_tax_amount = 0,
            extra_bed_charge = 0",
        check_in = f.check_in,
        check_out = f.check_out,
        status = f.status,
    );

    sqlx::query(sqlx::AssertSqlSafe(&*sql))
        .bind(f.booking_id)
        .bind(format!("BK-PAY-{}", f.booking_id))
        .bind(f.guest_id)
        .bind(format!("Payment Test Guest {}", f.guest_id))
        .bind(format!("pay-test-guest-{}@hotel.local", f.guest_id))
        .bind(f.room_id)
        .bind(f.base_price)
        .bind(f.subtotal)
        .bind(f.total_amount)
        .bind(f.actor_id)
        .execute(pool)
        .await
        .unwrap();

    let summary = PaymentRepository::workflow_summary_row(pool, f.booking_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        summary.billable_total(),
        f.total_amount,
        "fixture invariant violated for booking {}: billable_total() ({}) must equal total_amount ({}) -- tourism_type/tourism_tax_amount/extra_bed_charge pinning regressed",
        f.booking_id,
        summary.billable_total(),
        f.total_amount
    );
}

/// Inserts a `pending` payment row directly (mirrors what
/// `PaymentRepository::insert_pending_payment_tx` produces for a guest bank
/// transfer claim / PayPal pre-capture record), so `approve_payment` /
/// `reject_payment` / `capture_paypal_payment` have something to act on
/// without going through the guest-facing claim endpoints.
async fn insert_pending_payment(
    pool: &PgPool,
    booking_id: i64,
    payment_method: &str,
    payment_type: &str,
    amount: Decimal,
    created_by: i64,
) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status, created_by) \
         VALUES (gen_uuidv7(), $1, $2, $3, $4, 'pending', $5) RETURNING id",
    )
    .bind(booking_id)
    .bind(amount)
    .bind(payment_method)
    .bind(payment_type)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .expect("inserting a fixture pending payment should succeed")
}

/// Inserts a `completed` payment row directly (the same shape
/// `reconcile_booking_deposit_tx` mints), so void-guard tests don't depend on
/// the record-payment path's own guards — the same convention
/// `insert_pending_payment` uses for the approve/reject tests.
async fn insert_completed_payment(
    pool: &PgPool,
    booking_id: i64,
    payment_type: &str,
    amount: Decimal,
    created_by: i64,
) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status, created_by) \
         VALUES (gen_uuidv7(), $1, $2, 'cash', $3, 'completed', $4) RETURNING id",
    )
    .bind(booking_id)
    .bind(amount)
    .bind(payment_type)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .expect("inserting a fixture completed payment should succeed")
}

async fn fetch_payment_status(pool: &PgPool, payment_id: i64) -> String {
    sqlx::query_scalar("SELECT status FROM payments WHERE id = $1")
        .bind(payment_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn fetch_booking_status(pool: &PgPool, booking_id: i64) -> (String, String) {
    sqlx::query_as("SELECT status, payment_status FROM bookings WHERE id = $1")
        .bind(booking_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn latest_booking_history(
    pool: &PgPool,
    booking_id: i64,
) -> Option<(Option<String>, String)> {
    sqlx::query_as(
        "SELECT previous_status, new_status FROM booking_history \
         WHERE booking_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(booking_id)
    .fetch_optional(pool)
    .await
    .unwrap()
}

/// How many guest mails were queued under an exact idempotency key (e.g.
/// `payment-rejected:{payment_id}`), so a test can prove a mail was, or was
/// not, sent.
async fn email_delivery_count(pool: &PgPool, idempotency_key: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM email_deliveries WHERE idempotency_key = $1")
        .bind(idempotency_key)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn audit_log_exists(pool: &PgPool, action: &str, resource_id: i64) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM audit_logs \
         WHERE action = $1 AND resource_type = 'payment' AND resource_id = $2)",
    )
    .bind(action)
    .bind(resource_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn payment_request(booking_id: i64, amount: f64, idempotency_key: &str) -> RecordPaymentRequest {
    RecordPaymentRequest {
        booking_id,
        amount,
        payment_method: "cash".to_string(),
        payment_type: None,
        transaction_reference: None,
        notes: None,
        payment_date: None,
        idempotency_key: idempotency_key.to_string(),
    }
}

async fn seed_idempotency_booking(
    pool: &PgPool,
    actor_id: i64,
    room_type_id: i64,
    room_id: i64,
    guest_id: i64,
    booking_id: i64,
) {
    cleanup(
        pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(pool, actor_id).await;
    seed_booking(
        pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending",
            check_in: "2031-06-20",
            check_out: "2031-06-21",
            base_price: d("300.00"),
            subtotal: d("300.00"),
            total_amount: d("300.00"),
        },
    )
    .await;
}

async fn cleanup_idempotency_booking(
    pool: &PgPool,
    actor_id: i64,
    room_type_id: i64,
    room_id: i64,
    guest_id: i64,
    booking_id: i64,
) {
    cleanup(
        pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

async fn seed_pending_booking_pair(
    pool: &PgPool,
    actor_id: i64,
    first: (i64, i64, i64, i64),
    second: (i64, i64, i64, i64),
) {
    cleanup(
        pool,
        &[first.0, second.0],
        &[first.1, second.1],
        &[first.2, second.2],
        &[first.3, second.3],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(pool, actor_id).await;
    for (room_type_id, room_id, guest_id, booking_id) in [first, second] {
        seed_booking(
            pool,
            &BookingFixture {
                room_type_id,
                room_id,
                guest_id,
                booking_id,
                actor_id,
                status: "pending",
                check_in: "2031-07-10",
                check_out: "2031-07-11",
                base_price: d("300.00"),
                subtotal: d("300.00"),
                total_amount: d("300.00"),
            },
        )
        .await;
    }
}

async fn cleanup_booking_pair(
    pool: &PgPool,
    actor_id: i64,
    first: (i64, i64, i64, i64),
    second: (i64, i64, i64, i64),
) {
    cleanup(
        pool,
        &[first.0, second.0],
        &[first.1, second.1],
        &[first.2, second.2],
        &[first.3, second.3],
        &[actor_id],
    )
    .await;
}

async fn install_payment_insert_delay(pool: &PgPool) {
    remove_payment_insert_delay(pool).await.unwrap();
    sqlx::query(
        r#"
        CREATE FUNCTION payment_characterization_delay_insert()
        RETURNS trigger
        LANGUAGE plpgsql
        AS $$
        BEGIN
            PERFORM pg_sleep(0.25);
            RETURN NEW;
        END;
        $$
        "#,
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER payment_characterization_delay_insert \
         BEFORE INSERT ON payments FOR EACH ROW \
         EXECUTE FUNCTION payment_characterization_delay_insert()",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn remove_payment_insert_delay(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DROP TRIGGER IF EXISTS payment_characterization_delay_insert ON payments")
        .execute(pool)
        .await?;
    sqlx::query("DROP FUNCTION IF EXISTS payment_characterization_delay_insert()")
        .execute(pool)
        .await?;
    Ok(())
}

async fn install_payment_completion_delay(pool: &PgPool) {
    remove_payment_completion_delay(pool).await.unwrap();
    sqlx::query(
        r#"
        CREATE FUNCTION payment_characterization_delay_completion()
        RETURNS trigger
        LANGUAGE plpgsql
        AS $$
        BEGIN
            PERFORM pg_sleep(0.25);
            RETURN NEW;
        END;
        $$
        "#,
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER payment_characterization_delay_completion \
         BEFORE UPDATE OF status ON payments FOR EACH ROW \
         WHEN (OLD.status IN ('pending', 'processing') AND NEW.status = 'completed') \
         EXECUTE FUNCTION payment_characterization_delay_completion()",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn remove_payment_completion_delay(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DROP TRIGGER IF EXISTS payment_characterization_delay_completion ON payments")
        .execute(pool)
        .await?;
    sqlx::query("DROP FUNCTION IF EXISTS payment_characterization_delay_completion()")
        .execute(pool)
        .await?;
    Ok(())
}

async fn wait_for_advisory_waiter(pool: &PgPool) {
    wait_for_advisory_waiters(pool, 1).await;
}

async fn wait_for_advisory_waiters(pool: &PgPool, minimum: i64) {
    timeout(Duration::from_secs(5), async {
        loop {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event = 'advisory'",
            )
            .fetch_one(pool)
            .await
            .unwrap();
            if waiting >= minimum {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the expected payment claimants must reach their advisory gates");
}

async fn install_payment_mutation_gate(pool: &PgPool, operation: &str, advisory_key: i64) {
    remove_payment_mutation_gate(pool).await.unwrap();
    let function_sql = format!(
        r#"
        CREATE FUNCTION payment_characterization_gate_mutation()
        RETURNS trigger
        LANGUAGE plpgsql
        AS $$
        BEGIN
            PERFORM pg_advisory_xact_lock({advisory_key});
            RETURN COALESCE(NEW, OLD);
        END;
        $$
        "#,
    );
    sqlx::query(sqlx::AssertSqlSafe(&*function_sql))
        .execute(pool)
        .await
        .unwrap();
    let trigger_sql = format!(
        "CREATE TRIGGER payment_characterization_gate_mutation \
         BEFORE {operation} ON payments FOR EACH ROW \
         EXECUTE FUNCTION payment_characterization_gate_mutation()"
    );
    sqlx::query(sqlx::AssertSqlSafe(&*trigger_sql))
        .execute(pool)
        .await
        .unwrap();
}

async fn remove_payment_mutation_gate(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DROP TRIGGER IF EXISTS payment_characterization_gate_mutation ON payments")
        .execute(pool)
        .await?;
    sqlx::query("DROP FUNCTION IF EXISTS payment_characterization_gate_mutation()")
        .execute(pool)
        .await?;
    Ok(())
}

async fn install_booking_recompute_failure(pool: &PgPool, booking_id: i64) {
    remove_booking_recompute_failure(pool).await.unwrap();
    let function_sql = format!(
        r#"
        CREATE FUNCTION payment_characterization_fail_recompute()
        RETURNS trigger
        LANGUAGE plpgsql
        AS $$
        BEGIN
            -- The baseline's payment trigger performs the first real status
            -- transition. Fail only the service's redundant unchanged-value
            -- recompute, without disabling production triggers globally.
            IF NEW.id = {booking_id} AND NEW.payment_status = OLD.payment_status THEN
                RAISE EXCEPTION 'forced payment-status recompute failure';
            END IF;
            RETURN NEW;
        END;
        $$
        "#,
    );
    sqlx::query(sqlx::AssertSqlSafe(&*function_sql))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TRIGGER payment_characterization_fail_recompute \
         BEFORE UPDATE OF payment_status ON bookings FOR EACH ROW \
         EXECUTE FUNCTION payment_characterization_fail_recompute()",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn remove_booking_recompute_failure(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DROP TRIGGER IF EXISTS payment_characterization_fail_recompute ON bookings")
        .execute(pool)
        .await?;
    sqlx::query("DROP FUNCTION IF EXISTS payment_characterization_fail_recompute()")
        .execute(pool)
        .await?;
    Ok(())
}

/// Deletes a set of fixtures seeded by `seed_booking`/`ensure_admin_actor`.
/// `payments`/`booking_history`/`payment_receipt_requests` cascade-delete
/// when their booking is deleted; `room_status_change_log` does NOT (FK on
/// room_id, no ON DELETE) -- see `.claude/rules/lessons.md` 2026-07-26e.
/// `audit_logs` has no FK to booking at all, so it is cleaned explicitly.
async fn cleanup(
    pool: &PgPool,
    room_type_ids: &[i64],
    room_ids: &[i64],
    guest_ids: &[i64],
    booking_ids: &[i64],
    actor_ids: &[i64],
) {
    for &booking_id in booking_ids {
        sqlx::query(
            "DELETE FROM audit_logs WHERE resource_type = 'payment' \
             AND (details->>'booking_id')::bigint = $1",
        )
        .bind(booking_id)
        .execute(pool)
        .await
        .ok();
        sqlx::query("DELETE FROM bookings WHERE id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .ok();
    }
    for &guest_id in guest_ids {
        sqlx::query("DELETE FROM guests WHERE id = $1")
            .bind(guest_id)
            .execute(pool)
            .await
            .ok();
    }
    for &room_id in room_ids {
        sqlx::query("DELETE FROM room_status_change_log WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .ok();
        sqlx::query("DELETE FROM rooms WHERE id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .ok();
    }
    for &room_type_id in room_type_ids {
        sqlx::query("DELETE FROM room_types WHERE id = $1")
            .bind(room_type_id)
            .execute(pool)
            .await
            .ok();
    }
    for &actor_id in actor_ids {
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(actor_id)
            .execute(pool)
            .await
            .ok();
    }
}

/// (1) `record_payment`: zero/negative amounts are rejected before any money
/// moves; a partial payment recomputes `unpaid -> partial`; an amount that
/// would exceed the outstanding balance is rejected without moving money; a
/// payment that exactly settles the balance recomputes `partial -> paid` AND
/// auto-confirms a `pending` booking (with a booking_history row); and once
/// fully settled, any further booking payment is rejected. All amount
/// comparisons exercise the real `rust_decimal::Decimal` boundary logic in
/// `services::payments::record_payment` / `recompute_booking_payment_status`.
#[tokio::test]
async fn record_payment_recomputes_status_and_confirms_booking_on_full_settlement() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_210;
    let room_type_id = 940_211;
    let room_id = 940_212;
    let guest_id = 940_213;
    let booking_id = 940_214;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending",
            check_in: "2031-06-01",
            check_out: "2031-06-02",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("300.00"),
        },
    )
    .await;

    let zero = payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 0.0,
            payment_method: "cash".to_string(),
            payment_type: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940214-zero".to_string(),
        },
    )
    .await;
    assert!(
        matches!(zero, Err(ApiError::BadRequest(_))),
        "zero amount must be rejected: {zero:?}"
    );

    let negative = payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: -10.0,
            payment_method: "cash".to_string(),
            payment_type: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940214-negative".to_string(),
        },
    )
    .await;
    assert!(
        matches!(negative, Err(ApiError::BadRequest(_))),
        "negative amount must be rejected: {negative:?}"
    );

    let summary_before = PaymentRepository::workflow_summary_row(&pool, booking_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        summary_before.total_paid,
        Decimal::ZERO,
        "rejected zero/negative attempts must not move money"
    );
    assert_eq!(summary_before.payment_status, "unpaid");

    let partial = payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 100.0,
            payment_method: "cash".to_string(),
            payment_type: None,
            transaction_reference: Some("TXN-PAY-940214-A".to_string()),
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940214-partial".to_string(),
        },
    )
    .await
    .expect("partial payment should succeed");
    assert_eq!(
        partial.get("total_amount").unwrap().as_str().unwrap(),
        "100.00"
    );
    assert_eq!(
        partial.get("payment_method").unwrap().as_str().unwrap(),
        "cash"
    );
    assert_eq!(
        partial.get("payment_status").unwrap().as_str().unwrap(),
        "completed"
    );

    let (status_after_partial, payment_status_after_partial) =
        fetch_booking_status(&pool, booking_id).await;
    assert_eq!(payment_status_after_partial, "partial");
    assert_eq!(
        status_after_partial, "pending",
        "booking must not auto-confirm on a partial payment"
    );

    // Balance due is now 200.00; requesting 250.00 must be rejected and must
    // not move any money.
    let overlimit = payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 250.0,
            payment_method: "cash".to_string(),
            payment_type: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940214-overlimit".to_string(),
        },
    )
    .await;
    assert!(
        matches!(overlimit, Err(ApiError::BadRequest(_))),
        "amount exceeding the outstanding balance must be rejected: {overlimit:?}"
    );

    let summary_mid = PaymentRepository::workflow_summary_row(&pool, booking_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        summary_mid.total_paid,
        d("100.00"),
        "a rejected overlimit attempt must not move money"
    );

    let full = payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 200.0,
            payment_method: "card".to_string(),
            payment_type: None,
            transaction_reference: Some("TXN-PAY-940214-B".to_string()),
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940214-full".to_string(),
        },
    )
    .await
    .expect("full settlement payment should succeed");
    assert_eq!(
        full.get("total_amount").unwrap().as_str().unwrap(),
        "200.00"
    );

    let (status_after_full, payment_status_after_full) =
        fetch_booking_status(&pool, booking_id).await;
    assert_eq!(payment_status_after_full, "paid");
    assert_eq!(
        status_after_full, "confirmed",
        "booking must auto-confirm once fully settled"
    );

    let history = latest_booking_history(&pool, booking_id).await;
    assert_eq!(
        history,
        Some((Some("pending".to_string()), "confirmed".to_string()))
    );

    let after_paid = payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 50.0,
            payment_method: "cash".to_string(),
            payment_type: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940214-after-paid".to_string(),
        },
    )
    .await;
    assert!(
        matches!(after_paid, Err(ApiError::BadRequest(_))),
        "a fully settled booking must reject further booking payments: {after_paid:?}"
    );

    let summary_final = PaymentRepository::workflow_summary_row(&pool, booking_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(summary_final.total_paid, d("300.00"));

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

/// A booking-row lock must serialize full-settlement attempts that arrive
/// together. Removing that lock lets both requests read RM300 as outstanding
/// before the trigger releases either insert, recording RM600 in total.
#[tokio::test]
async fn concurrent_full_booking_payments_record_only_one_row() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_300, 940_301, 940_302, 940_303, 940_304);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    install_payment_insert_delay(&pool).await;

    let barrier = Arc::new(Barrier::new(2));
    let first_pool = pool.clone();
    let first_barrier = barrier.clone();
    let first = async move {
        first_barrier.wait().await;
        payments::record_payment(
            &first_pool,
            actor_id,
            payment_request(booking_id, 300.0, "payment-char-940304-race-a"),
        )
        .await
    };
    let second_pool = pool.clone();
    let second_barrier = barrier.clone();
    let second = async move {
        second_barrier.wait().await;
        payments::record_payment(
            &second_pool,
            actor_id,
            payment_request(booking_id, 300.0, "payment-char-940304-race-b"),
        )
        .await
    };
    let (first, second) = tokio::join!(first, second);
    let (payment_count, payment_total): (i64, Decimal) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(amount), 0) FROM payments WHERE booking_id = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let trigger_cleanup = remove_payment_insert_delay(&pool).await;
    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    trigger_cleanup.expect("the test-only payment insert trigger must be removed");

    let successes = [first.as_ref(), second.as_ref()]
        .into_iter()
        .filter(|result| result.is_ok())
        .count();
    assert_eq!(
        successes, 1,
        "one full-payment request must be rejected after the locked balance is re-read: first={first:?}, second={second:?}"
    );
    assert!(
        [first, second]
            .into_iter()
            .any(|result| matches!(result, Err(ApiError::BadRequest(_)))),
        "the serialized second request must be refused for its now-zero balance"
    );
    assert_eq!(payment_count, 1, "only one payment row may be committed");
    assert_eq!(payment_total, d("300.00"));
}

/// Guest claims must serialize on the booking row. Removing either the lock or
/// the status re-read lets both requests pass their initial reads while the
/// insert trigger holds them, producing two active claims for one booking.
#[tokio::test]
async fn concurrent_bank_transfer_claims_create_at_most_one_active_payment() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_600, 940_601, 940_602, 940_603, 940_604);
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending_payment",
            check_in: "2031-06-22",
            check_out: "2031-06-23",
            base_price: d("300.00"),
            subtotal: d("300.00"),
            total_amount: d("300.00"),
        },
    )
    .await;
    let booking = BookingRepository::find_by_id(&pool, booking_id)
        .await
        .unwrap()
        .expect("the guest-payment booking must exist");
    install_payment_insert_delay(&pool).await;

    let barrier = Arc::new(Barrier::new(2));
    let first_pool = pool.clone();
    let first_barrier = barrier.clone();
    let first_booking = booking.clone();
    let first = async move {
        first_barrier.wait().await;
        payments::create_bank_transfer_claim(&first_pool, &first_booking).await
    };
    let second_pool = pool.clone();
    let second_barrier = barrier.clone();
    let second = async move {
        second_barrier.wait().await;
        payments::create_bank_transfer_claim(&second_pool, &booking).await
    };
    let (first, second) = tokio::join!(first, second);
    let active_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments \
         WHERE booking_id = $1 AND status IN ('pending', 'processing', 'completed')",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let payment_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE booking_id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    let trigger_cleanup = remove_payment_insert_delay(&pool).await;
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    trigger_cleanup.expect("the test-only payment insert trigger must be removed");

    let successes = [first.as_ref(), second.as_ref()]
        .into_iter()
        .filter(|result| result.is_ok())
        .count();
    assert_eq!(
        successes, 1,
        "exactly one claim may succeed: first={first:?}, second={second:?}"
    );
    assert!(
        [first, second]
            .into_iter()
            .any(|result| matches!(result, Err(ApiError::BadRequest(_)))),
        "the request that acquires the booking lock after the winner must reject its stale awaiting-payment state"
    );
    assert_eq!(active_count, 1, "only one active guest claim may remain");
    assert_eq!(
        payment_count, 1,
        "the losing claim transaction must roll back its row"
    );
}

/// Legacy pending rows can exist from before guest initiation was serialized.
/// Removing the booking lock before the completed-payment check lets both
/// approvals observe no sibling completion and commit independently.
#[tokio::test]
async fn concurrent_legacy_payment_approvals_complete_at_most_one_payment() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_610, 940_611, 940_612, 940_613, 940_614);
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending_payment",
            check_in: "2031-06-24",
            check_out: "2031-06-25",
            base_price: d("300.00"),
            subtotal: d("300.00"),
            total_amount: d("300.00"),
        },
    )
    .await;
    let first_payment = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("300.00"),
        actor_id,
    )
    .await;
    let second_payment = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("300.00"),
        actor_id,
    )
    .await;
    install_payment_completion_delay(&pool).await;

    let barrier = Arc::new(Barrier::new(2));
    let first_pool = pool.clone();
    let first_barrier = barrier.clone();
    let first = async move {
        first_barrier.wait().await;
        payments::approve_payment(&first_pool, actor_id, first_payment).await
    };
    let second_pool = pool.clone();
    let second_barrier = barrier.clone();
    let second = async move {
        second_barrier.wait().await;
        payments::approve_payment(&second_pool, actor_id, second_payment).await
    };
    let (first, second) = tokio::join!(first, second);
    let completed_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = $1 AND status = 'completed'",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let pending_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = $1 AND status = 'pending'",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let approval_audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs \
         WHERE action = 'payment_approved' AND resource_type = 'payment' \
           AND (details->>'booking_id')::bigint = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let trigger_cleanup = remove_payment_completion_delay(&pool).await;
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    trigger_cleanup.expect("the test-only payment completion trigger must be removed");

    let successes = [first.as_ref(), second.as_ref()]
        .into_iter()
        .filter(|result| result.is_ok())
        .count();
    assert_eq!(
        successes, 1,
        "exactly one approval may succeed: first={first:?}, second={second:?}"
    );
    assert!(
        [first, second]
            .into_iter()
            .any(|result| matches!(result, Err(ApiError::Conflict(_)))),
        "the approval that sees the completed sibling under the booking lock must conflict"
    );
    assert_eq!(completed_count, 1, "only one legacy payment may complete");
    assert_eq!(
        pending_count, 1,
        "the losing approval must roll back before changing its row"
    );
    assert_eq!(
        approval_audit_count, 1,
        "the losing approval must roll back its audit event"
    );
}

/// Method and payment date on a completed payment stay immutable — those
/// corrections still void the row and record a new one. A posted amount is
/// correctable, but only with a staff reason (covered by the test below);
/// sending a new amount with no reason is rejected and leaves the row
/// untouched. Notes and transaction_reference remain editable.
#[tokio::test]
async fn completed_payment_method_and_date_stay_immutable_amount_needs_a_reason() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_700, 940_701, 940_702, 940_703, 940_704);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    let original = payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 100.0, "payment-char-940704-original"),
    )
    .await
    .unwrap();
    let payment_id = original["id"].as_i64().unwrap();

    let update_amount = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: Some(200.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;
    let update_method = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: Some("card".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;
    let update_date = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: Some("2030-01-01".to_string()),
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;
    let update_notes = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: None,
            transaction_reference: None,
            notes: Some("corrected reference note".to_string()),
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;

    let stored: (Decimal, String, String) =
        sqlx::query_as("SELECT amount, payment_method, status FROM payments WHERE id = $1")
            .bind(payment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let stored_notes: Option<String> =
        sqlx::query_scalar("SELECT notes FROM payments WHERE id = $1")
            .bind(payment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert!(
        matches!(update_amount, Err(ApiError::BadRequest(_))),
        "a posted amount change without a reason must be rejected: {update_amount:?}"
    );
    assert!(
        matches!(update_method, Err(ApiError::BadRequest(_))),
        "method on a posted payment must be immutable: {update_method:?}"
    );
    assert!(
        matches!(update_date, Err(ApiError::BadRequest(_))),
        "payment date on a posted payment must be immutable: {update_date:?}"
    );
    assert!(
        update_notes.is_ok(),
        "notes must stay editable on a posted payment: {update_notes:?}"
    );
    assert_eq!(stored.0, d("100.00"), "the stored amount must be untouched");
    assert_eq!(stored.1, "cash", "the stored method must be untouched");
    assert_eq!(stored.2, "completed", "the stored status must be untouched");
    assert_eq!(stored_notes.as_deref(), Some("corrected reference note"));
}

/// A posted deposit's method is a descriptive attribute (which till the cash
/// went into), not money movement — and with in-house deposit voids guarded
/// it is the only honest correction path. Method edits stay allowed on
/// completed `deposit`/`deposit_forfeited` rows. Deposit amounts stay
/// immutable even when a staff reason is supplied — collateral is not a bill
/// payment. Date stays immutable on every posted type.
#[tokio::test]
async fn completed_deposit_method_is_correctable_amount_is_not() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };
    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_715, 940_716, 940_717, 940_718, 940_719);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    let payment_id =
        insert_completed_payment(&pool, booking_id, "deposit", d("50.00"), actor_id).await;

    // Method correctable
    let update_method = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: Some("Cash".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;
    let stored: String = sqlx::query_scalar("SELECT payment_method FROM payments WHERE id = $1")
        .bind(payment_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    // Amount + date still immutable
    let update_amount = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: Some(75.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: Some("keyed the wrong deposit amount".to_string()),
            method_change_reason: None,
        },
    )
    .await;
    let update_date = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: Some("2030-01-01".to_string()),
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;

    // A blank method is not a correction — the hatch never writes one
    let update_blank_method = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: Some("   ".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;

    // deposit_forfeited rows get the same method hatch
    let forfeit_id =
        insert_completed_payment(&pool, booking_id, "deposit_forfeited", d("10.00"), actor_id)
            .await;
    let update_forfeit_method = payments::update_payment(
        &pool,
        actor_id,
        forfeit_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: Some("Visa Card".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    update_method.expect("method edit on a completed deposit should succeed");
    assert_eq!(stored, "Cash");
    assert!(
        matches!(update_amount, Err(ApiError::BadRequest(_))),
        "a reason must not unlock a deposit amount: {update_amount:?}"
    );
    assert!(matches!(update_date, Err(ApiError::BadRequest(_))));
    assert!(matches!(update_blank_method, Err(ApiError::BadRequest(_))));
    update_forfeit_method.expect("method edit on a completed forfeiture should succeed");
}

/// A mis-keyed folio payment (the desk recorded RM145 for a RM105 collection)
/// is corrected on the existing row. The reason, the old amount and the new
/// amount land on the audit row; the booking balance and the invoice
/// settlement follow the new amount; a closed night-audit day reports the
/// corrected figure because the journal reads `payments.amount` live.
/// Zero, a missing reason, and an amount above the bill are rejected.
#[tokio::test]
async fn completed_bill_payment_amount_can_be_corrected_with_a_reason() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (941_810, 941_811, 941_812, 941_813, 941_814);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    sqlx::query(
        "UPDATE bookings SET total_amount = 145, subtotal = 145, room_rate = 145 WHERE id = $1",
    )
    .bind(booking_id)
    .execute(&pool)
    .await
    .unwrap();
    let payment_id =
        insert_completed_payment(&pool, booking_id, "booking", d("145.00"), actor_id).await;
    sqlx::query(
        "UPDATE payments SET created_at = '2019-12-04 12:00:00+00', notes = 'EXTEND 4/12' \
         WHERE id = $1",
    )
    .bind(payment_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoices (\
            invoice_number, booking_id, billing_name, subtotal, total_amount, paid_amount, \
            currency, line_items, status, paid_at\
         ) VALUES ($1, $2, 'Seman Ak unggong', 145, 145, 145, 'MYR', '[]'::jsonb, 'paid', \
                   CURRENT_TIMESTAMP)",
    )
    .bind(format!("INV-TEST-{booking_id}"))
    .bind(booking_id)
    .execute(&pool)
    .await
    .unwrap();

    let closed_day = chrono::NaiveDate::from_ymd_opt(2019, 12, 4).unwrap();
    let run_id = close_night_audit_day(&pool, "2019-12-04").await;
    let journal_before = booking_journal_lines(&pool, closed_day, booking_id).await;

    let missing_reason = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: Some(105.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;
    let zero = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: Some(0.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: Some("zero is not a collection".to_string()),
            method_change_reason: None,
        },
    )
    .await;
    let over_bill = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: Some(200.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: Some("above the bill".to_string()),
            method_change_reason: None,
        },
    )
    .await;
    let corrected = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: Some(105.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: Some("  keyed 145, collected 105  ".to_string()),
            method_change_reason: None,
        },
    )
    .await;

    let stored: (Decimal, String, Option<String>) =
        sqlx::query_as("SELECT amount, status, notes FROM payments WHERE id = $1")
            .bind(payment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let booking_payment_status: String =
        sqlx::query_scalar("SELECT payment_status FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let invoice: (Decimal, String, Decimal) = sqlx::query_as(
        "SELECT paid_amount, status, balance_due FROM invoices WHERE booking_id = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let audit: Option<(i64, serde_json::Value)> = sqlx::query_as(
        "SELECT user_id, details FROM audit_logs \
         WHERE action = 'payment_updated' AND resource_type = 'payment' AND resource_id = $1 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(payment_id)
    .fetch_optional(&pool)
    .await
    .unwrap();
    let journal_after = booking_journal_lines(&pool, closed_day, booking_id).await;

    let gateway_id =
        insert_completed_payment(&pool, booking_id, "service", d("20.00"), actor_id).await;
    sqlx::query("UPDATE payments SET gateway_payment_intent_id = 'pi_test_941814' WHERE id = $1")
        .bind(gateway_id)
        .execute(&pool)
        .await
        .unwrap();
    let gateway_edit = payments::update_payment(
        &pool,
        actor_id,
        gateway_id,
        UpdatePaymentRequest {
            amount: Some(15.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: Some("gateway amount was wrong".to_string()),
            method_change_reason: None,
        },
    )
    .await;
    sqlx::query("UPDATE payments SET status = 'void' WHERE id = $1")
        .bind(gateway_id)
        .execute(&pool)
        .await
        .unwrap();
    let voided_edit = payments::update_payment(
        &pool,
        actor_id,
        gateway_id,
        UpdatePaymentRequest {
            amount: Some(15.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: Some("voided row".to_string()),
            method_change_reason: None,
        },
    )
    .await;

    reopen_night_audit_day(&pool, run_id).await;
    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    let payment_debit = |lines: Vec<(String, Decimal, Decimal, Option<String>)>| {
        lines
            .into_iter()
            .filter(|(kind, _, _, _)| kind.starts_with("payment_"))
            .fold(Decimal::ZERO, |acc, (_, debit, _, _)| acc + debit)
    };
    assert_eq!(
        payment_debit(journal_before),
        d("145.00"),
        "the closed day reports the amount as keyed"
    );

    match missing_reason {
        Err(ApiError::BadRequest(message)) => assert!(
            message.contains("amount-change reason"),
            "missing reason must say so: {message}"
        ),
        other => panic!("missing reason must be rejected: {other:?}"),
    }
    assert!(
        matches!(zero, Err(ApiError::BadRequest(_))),
        "a zero amount must be rejected: {zero:?}"
    );
    assert!(
        matches!(over_bill, Err(ApiError::BadRequest(_))),
        "an amount above the bill must be rejected: {over_bill:?}"
    );
    corrected.expect("145 corrected to 105 with a reason should succeed");
    assert_eq!(stored.0, d("105.00"));
    assert_eq!(stored.1, "completed");
    assert_eq!(stored.2.as_deref(), Some("EXTEND 4/12"));
    assert_eq!(booking_payment_status, "partial");
    assert_eq!(invoice.0, d("105.00"));
    assert_eq!(invoice.1, "issued");
    assert_eq!(invoice.2, d("40.00"));
    assert_eq!(
        payment_debit(journal_after),
        d("105.00"),
        "the closed day's journal follows the corrected amount"
    );

    let (audit_user, audit_details) = audit.expect("the correction must write an audit row");
    assert_eq!(audit_user, actor_id);
    assert_eq!(
        audit_details["amount_change_reason"].as_str(),
        Some("keyed 145, collected 105")
    );
    assert_eq!(audit_details["previous_amount"].as_str(), Some("145.00"));
    assert_eq!(audit_details["new_amount"].as_str(), Some("105.00"));
    assert_eq!(audit_details["before"]["amount"].as_str(), Some("145.00"));
    assert_eq!(audit_details["after"]["amount"].as_str(), Some("105.00"));

    assert!(
        matches!(gateway_edit, Err(ApiError::BadRequest(_))),
        "a gateway capture amount must stay immutable: {gateway_edit:?}"
    );
    assert!(
        matches!(voided_edit, Err(ApiError::BadRequest(_))),
        "a voided payment must stay immutable: {voided_edit:?}"
    );
}

/// A pending (unposted) payment remains fully editable, but the amount must
/// stay positive and, for room-charge rows, inside the live outstanding
/// balance — the row under edit is not in `total_paid` yet, so the cap is the
/// billable total minus completed payments.
#[tokio::test]
async fn pending_payment_amount_edits_stay_positive_and_within_balance() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_705, 940_706, 940_707, 940_708, 940_709);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("100.00"),
        actor_id,
    )
    .await;

    let over_balance = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: Some(400.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;
    let non_positive = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: Some(0.0),
            payment_method: None,
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;
    let within_balance = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: Some(250.0),
            payment_method: Some("duitnow".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: Some("2031-06-20".to_string()),
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;

    let stored: (Decimal, String) =
        sqlx::query_as("SELECT amount, payment_method FROM payments WHERE id = $1")
            .bind(payment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert!(
        matches!(over_balance, Err(ApiError::BadRequest(_))),
        "a pending edit may not exceed the 300.00 balance: {over_balance:?}"
    );
    assert!(
        matches!(non_positive, Err(ApiError::BadRequest(_))),
        "a pending edit must stay positive: {non_positive:?}"
    );
    assert!(
        within_balance.is_ok(),
        "a pending edit inside the balance must succeed: {within_balance:?}"
    );
    assert_eq!(stored.0, d("250.00"));
    assert_eq!(stored.1, "duitnow");
}

/// Void (the delete endpoint) must lock booking -> payment. While the void is
/// paused after reaching its payment row, a concurrent create must wait until
/// the voided installment is out of the completed sum instead of confirming
/// against money that is about to be struck off. The voiding actor needs
/// `payments:manage` because the row under test is a posted payment.
#[tokio::test]
async fn concurrent_create_and_delete_cannot_confirm_underpaid_booking() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_710, 940_711, 940_712, 940_713, 940_714);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    grant_role(&pool, actor_id, "manager").await;
    let original = payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 100.0, "payment-char-940714-original"),
    )
    .await
    .unwrap();
    let payment_id = original["id"].as_i64().unwrap();

    // The delete path now voids with an UPDATE (never a DELETE), so the gate
    // fires on UPDATE.
    const GATE: i64 = 940_714;
    install_payment_mutation_gate(&pool, "UPDATE", GATE).await;
    let mut gate_connection = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();

    let delete_pool = pool.clone();
    let delete = tokio::spawn(async move {
        payments::delete_payment(&delete_pool, actor_id, payment_id, Some("duplicate entry")).await
    });
    wait_for_advisory_waiter(&pool).await;

    let create_pool = pool.clone();
    let create = tokio::spawn(async move {
        payments::record_payment(
            &create_pool,
            actor_id,
            payment_request(booking_id, 200.0, "payment-char-940714-concurrent"),
        )
        .await
    });
    sleep(Duration::from_millis(100)).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();

    let deleted = timeout(Duration::from_secs(5), delete)
        .await
        .expect("delete must not deadlock")
        .unwrap();
    let created = timeout(Duration::from_secs(5), create)
        .await
        .expect("create must not deadlock")
        .unwrap();
    let payment_total: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0) FROM payments \
         WHERE booking_id = $1 AND status = 'completed'",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let voided_row: String = sqlx::query_scalar("SELECT status FROM payments WHERE id = $1")
        .bind(payment_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let (booking_status, payment_status) = fetch_booking_status(&pool, booking_id).await;

    let trigger_cleanup = remove_payment_mutation_gate(&pool).await;
    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    trigger_cleanup.expect("the delete gate must be removed");

    assert!(deleted.is_ok(), "the delete must succeed: {deleted:?}");
    assert!(
        created.is_ok(),
        "the partial create must succeed: {created:?}"
    );
    assert_eq!(
        voided_row, "void",
        "the row must be kept as void, not deleted"
    );
    assert_eq!(payment_total, d("200.00"));
    assert_eq!(booking_status, "pending");
    assert_eq!(payment_status, "partial");
}

/// Approval and rejection must acquire locks in the same booking -> payment
/// order. Pausing rejection at the payment row used to create a deterministic
/// payment -> booking / booking -> payment deadlock with approval.
#[tokio::test]
async fn concurrent_approval_and_rejection_have_one_terminal_transition_without_deadlock() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_720, 940_721, 940_722, 940_723, 940_724);
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending_confirmation",
            check_in: "2031-07-01",
            check_out: "2031-07-02",
            base_price: d("300.00"),
            subtotal: d("300.00"),
            total_amount: d("300.00"),
        },
    )
    .await;
    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("300.00"),
        actor_id,
    )
    .await;

    const GATE: i64 = 940_724;
    install_payment_mutation_gate(&pool, "UPDATE", GATE).await;
    let mut gate_connection = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();

    let reject_pool = pool.clone();
    let rejection = tokio::spawn(async move {
        payments::reject_payment(&reject_pool, actor_id, payment_id, "Concurrent review").await
    });
    wait_for_advisory_waiter(&pool).await;

    let approve_pool = pool.clone();
    let approval = tokio::spawn(async move {
        payments::approve_payment(&approve_pool, actor_id, payment_id).await
    });
    sleep(Duration::from_millis(100)).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();

    let rejection = timeout(Duration::from_secs(5), rejection)
        .await
        .expect("rejection must finish")
        .unwrap();
    let approval = timeout(Duration::from_secs(5), approval)
        .await
        .expect("approval must finish")
        .unwrap();
    let terminal_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE resource_type = 'payment' \
         AND resource_id = $1 AND action IN ('payment_approved', 'payment_rejected')",
    )
    .bind(payment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let payment_status = fetch_payment_status(&pool, payment_id).await;

    let trigger_cleanup = remove_payment_mutation_gate(&pool).await;
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    trigger_cleanup.expect("the approval/rejection gate must be removed");

    for result in [&rejection, &approval] {
        assert!(
            !matches!(result, Err(ApiError::Database(message)) if message.contains("deadlock")),
            "booking-first lock order must not deadlock: rejection={rejection:?}, approval={approval:?}"
        );
    }
    assert_eq!(
        [rejection.as_ref(), approval.as_ref()]
            .into_iter()
            .filter(|result| result.is_ok())
            .count(),
        1,
        "exactly one terminal transition must win: rejection={rejection:?}, approval={approval:?}"
    );
    assert!(matches!(payment_status.as_str(), "completed" | "void"));
    assert_eq!(terminal_audits, 1);
}

/// Replaying the same normalized key and canonical payload must return the
/// original row, without recording a second status/history/audit workflow.
#[tokio::test]
async fn record_payment_replays_exact_idempotency_key_without_side_effects() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_310, 940_311, 940_312, 940_313, 940_314);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    let mut first_request = payment_request(booking_id, 300.0, "  payment-char-940314-replay  ");
    first_request.payment_method = "card".to_string();
    first_request.transaction_reference = Some("PAY-940314".to_string());
    first_request.notes = Some("Desk payment".to_string());
    first_request.payment_date = Some("2031-06-20".to_string());
    let first = payments::record_payment(&pool, actor_id, first_request)
        .await
        .expect("the first request must record a payment");

    let mut retry_request = payment_request(booking_id, 300.0, "payment-char-940314-replay");
    retry_request.payment_method = "card".to_string();
    retry_request.transaction_reference = Some("PAY-940314".to_string());
    retry_request.notes = Some("Desk payment".to_string());
    retry_request.payment_date = Some("2031-06-20".to_string());
    let retry = payments::record_payment(&pool, actor_id, retry_request)
        .await
        .expect("an exact retry must replay the original payment");
    let payment_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE booking_id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let history_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM booking_history WHERE booking_id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs \
         WHERE action = 'payment_recorded' AND resource_type = 'payment' \
           AND (details->>'booking_id')::bigint = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert_eq!(
        first["id"], retry["id"],
        "an exact retry returns the original id"
    );
    assert_eq!(
        payment_count, 1,
        "an exact retry cannot insert a second payment"
    );
    assert_eq!(
        history_count, 1,
        "an exact retry cannot append booking history"
    );
    assert_eq!(
        audit_count, 1,
        "an exact retry cannot write a second audit event"
    );
}

/// A transaction reference is also a replay identity. A new idempotency key
/// may replay only the exact canonical request; changed material must conflict.
#[tokio::test]
async fn transaction_reference_replay_requires_exact_canonical_payload() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_730, 940_731, 940_732, 940_733, 940_734);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    let mut original = payment_request(booking_id, 300.0, "payment-char-940734-original");
    original.payment_method = "card".to_string();
    original.transaction_reference = Some("PAY-940734".to_string());
    original.notes = Some("Original".to_string());
    original.payment_date = Some("2031-07-03".to_string());
    let first = payments::record_payment(&pool, actor_id, original)
        .await
        .unwrap();

    let mut exact = payment_request(booking_id, 300.0, "payment-char-940734-exact-retry");
    exact.payment_method = "card".to_string();
    exact.transaction_reference = Some("PAY-940734".to_string());
    exact.notes = Some("Original".to_string());
    exact.payment_date = Some("2031-07-03".to_string());
    let replay = payments::record_payment(&pool, actor_id, exact)
        .await
        .expect("an exact transaction-reference retry must replay");

    let mut changed_amount = payment_request(booking_id, 250.0, "payment-char-940734-amount");
    changed_amount.payment_method = "card".to_string();
    changed_amount.transaction_reference = Some("PAY-940734".to_string());
    changed_amount.notes = Some("Original".to_string());
    changed_amount.payment_date = Some("2031-07-03".to_string());
    let changed_amount = payments::record_payment(&pool, actor_id, changed_amount).await;

    let mut changed_method = payment_request(booking_id, 300.0, "payment-char-940734-method");
    changed_method.payment_method = "cash".to_string();
    changed_method.transaction_reference = Some("PAY-940734".to_string());
    changed_method.notes = Some("Original".to_string());
    changed_method.payment_date = Some("2031-07-03".to_string());
    let changed_method = payments::record_payment(&pool, actor_id, changed_method).await;

    let mut changed_type = payment_request(booking_id, 300.0, "payment-char-940734-type");
    changed_type.payment_method = "card".to_string();
    changed_type.payment_type = Some("deposit".to_string());
    changed_type.transaction_reference = Some("PAY-940734".to_string());
    changed_type.notes = Some("Original".to_string());
    changed_type.payment_date = Some("2031-07-03".to_string());
    let changed_type = payments::record_payment(&pool, actor_id, changed_type).await;

    let mut changed_notes = payment_request(booking_id, 300.0, "payment-char-940734-notes");
    changed_notes.payment_method = "card".to_string();
    changed_notes.transaction_reference = Some("PAY-940734".to_string());
    changed_notes.notes = Some("Changed".to_string());
    changed_notes.payment_date = Some("2031-07-03".to_string());
    let changed_notes = payments::record_payment(&pool, actor_id, changed_notes).await;

    let mut changed_date = payment_request(booking_id, 300.0, "payment-char-940734-date");
    changed_date.payment_method = "card".to_string();
    changed_date.transaction_reference = Some("PAY-940734".to_string());
    changed_date.notes = Some("Original".to_string());
    changed_date.payment_date = Some("2031-07-04".to_string());
    let changed_date = payments::record_payment(&pool, actor_id, changed_date).await;
    let payment_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE booking_id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert_eq!(first["id"], replay["id"]);
    for (field, result) in [
        ("amount", changed_amount),
        ("method", changed_method),
        ("type", changed_type),
        ("notes", changed_notes),
        ("date", changed_date),
    ] {
        assert!(
            matches!(result, Err(ApiError::Conflict(_))),
            "a reused transaction reference with changed {field} must conflict: {result:?}"
        );
    }
    assert_eq!(payment_count, 1);
}

/// Transaction references are global provenance: another booking cannot claim
/// one, even if every other canonical field happens to match.
#[tokio::test]
async fn transaction_reference_cannot_be_reused_by_another_booking() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_a, room_a, guest_a, booking_a) =
        (940_740, 940_741, 940_742, 940_743, 940_744);
    let (room_type_b, room_b, guest_b, booking_b) = (940_745, 940_746, 940_747, 940_748);
    cleanup(
        &pool,
        &[room_type_a, room_type_b],
        &[room_a, room_b],
        &[guest_a, guest_b],
        &[booking_a, booking_b],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    for fixture in [
        BookingFixture {
            room_type_id: room_type_a,
            room_id: room_a,
            guest_id: guest_a,
            booking_id: booking_a,
            actor_id,
            status: "pending",
            check_in: "2031-07-04",
            check_out: "2031-07-05",
            base_price: d("300.00"),
            subtotal: d("300.00"),
            total_amount: d("300.00"),
        },
        BookingFixture {
            room_type_id: room_type_b,
            room_id: room_b,
            guest_id: guest_b,
            booking_id: booking_b,
            actor_id,
            status: "pending",
            check_in: "2031-07-04",
            check_out: "2031-07-05",
            base_price: d("300.00"),
            subtotal: d("300.00"),
            total_amount: d("300.00"),
        },
    ] {
        seed_booking(&pool, &fixture).await;
    }

    let mut first = payment_request(booking_a, 100.0, "payment-char-940744");
    first.transaction_reference = Some("PAY-GLOBAL-940744".to_string());
    payments::record_payment(&pool, actor_id, first)
        .await
        .unwrap();
    let mut second = payment_request(booking_b, 100.0, "payment-char-940748");
    second.transaction_reference = Some("PAY-GLOBAL-940744".to_string());
    let result = payments::record_payment(&pool, actor_id, second).await;

    cleanup(
        &pool,
        &[room_type_a, room_type_b],
        &[room_a, room_b],
        &[guest_a, guest_b],
        &[booking_a, booking_b],
        &[actor_id],
    )
    .await;

    assert!(
        matches!(result, Err(ApiError::Conflict(_))),
        "another booking must not replay a global transaction reference: {result:?}"
    );
}

/// The absent-reference case must also serialize globally. The first insert is
/// held at a database gate until the second claimant is observably waiting.
#[tokio::test]
async fn concurrent_bookings_cannot_claim_the_same_transaction_reference() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_770;
    let first = (940_771, 940_772, 940_773, 940_774);
    let second = (940_775, 940_776, 940_777, 940_778);
    seed_pending_booking_pair(&pool, actor_id, first, second).await;
    const GATE: i64 = 940_779;
    install_payment_mutation_gate(&pool, "INSERT", GATE).await;
    let mut gate_connection = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();

    let first_pool = pool.clone();
    let first_claim = tokio::spawn(async move {
        let mut request = payment_request(first.3, 100.0, "payment-char-940774-reference-claim");
        request.transaction_reference = Some("PAY-CONCURRENT-940770".to_string());
        payments::record_payment(&first_pool, actor_id, request).await
    });
    wait_for_advisory_waiters(&pool, 1).await;

    let second_pool = pool.clone();
    let second_claim = tokio::spawn(async move {
        let mut request = payment_request(second.3, 100.0, "payment-char-940778-reference-claim");
        request.transaction_reference = Some("PAY-CONCURRENT-940770".to_string());
        payments::record_payment(&second_pool, actor_id, request).await
    });
    wait_for_advisory_waiters(&pool, 2).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();

    let (first_claim, second_claim) = tokio::join!(first_claim, second_claim);
    let first_claim = first_claim.unwrap();
    let second_claim = second_claim.unwrap();
    let reference_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE transaction_id = $1")
            .bind("PAY-CONCURRENT-940770")
            .fetch_one(&pool)
            .await
            .unwrap();

    let trigger_cleanup = remove_payment_mutation_gate(&pool).await;
    cleanup_booking_pair(&pool, actor_id, first, second).await;
    trigger_cleanup.expect("the insert gate must be removed");

    assert_eq!(
        [first_claim.as_ref(), second_claim.as_ref()]
            .into_iter()
            .filter(|result| result.is_ok())
            .count(),
        1,
        "exactly one booking may claim the reference: first={first_claim:?}, second={second_claim:?}"
    );
    assert!(
        [first_claim, second_claim]
            .into_iter()
            .any(|result| matches!(result, Err(ApiError::Conflict(_))))
    );
    assert_eq!(reference_count, 1);
}

/// Updating a payment to claim a reference and creating another payment with
/// that reference must share the same advisory serialization. The update also
/// refreshes its fingerprint so its new canonical material can replay exactly.
#[tokio::test]
async fn concurrent_update_and_create_cannot_claim_the_same_transaction_reference() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_780;
    let first = (940_781, 940_782, 940_783, 940_784);
    let second = (940_785, 940_786, 940_787, 940_788);
    seed_pending_booking_pair(&pool, actor_id, first, second).await;
    let original = payments::record_payment(
        &pool,
        actor_id,
        payment_request(first.3, 100.0, "payment-char-940784-original"),
    )
    .await
    .unwrap();
    let payment_id = original["id"].as_i64().unwrap();

    const GATE: i64 = 940_789;
    install_payment_mutation_gate(&pool, "UPDATE", GATE).await;
    let mut gate_connection = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();

    let update_pool = pool.clone();
    let update = tokio::spawn(async move {
        payments::update_payment(
            &update_pool,
            actor_id,
            payment_id,
            UpdatePaymentRequest {
                amount: None,
                payment_method: None,
                transaction_reference: Some("PAY-UPDATE-CREATE-940780".to_string()),
                notes: None,
                payment_date: None,
                amount_change_reason: None,
                method_change_reason: None,
            },
        )
        .await
    });
    wait_for_advisory_waiter(&pool).await;

    let create_pool = pool.clone();
    let create = tokio::spawn(async move {
        let mut request = payment_request(second.3, 100.0, "payment-char-940788-concurrent-create");
        request.transaction_reference = Some("PAY-UPDATE-CREATE-940780".to_string());
        payments::record_payment(&create_pool, actor_id, request).await
    });
    wait_for_advisory_waiters(&pool, 2).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();

    let updated = timeout(Duration::from_secs(5), update)
        .await
        .unwrap()
        .unwrap();
    let created = timeout(Duration::from_secs(5), create)
        .await
        .unwrap()
        .unwrap();
    let reference_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE transaction_id = $1")
            .bind("PAY-UPDATE-CREATE-940780")
            .fetch_one(&pool)
            .await
            .unwrap();
    let mut replay = payment_request(first.3, 100.0, "payment-char-940784-new-material");
    replay.transaction_reference = Some("PAY-UPDATE-CREATE-940780".to_string());
    let replay = payments::record_payment(&pool, actor_id, replay).await;
    let stale_replay = payments::record_payment(
        &pool,
        actor_id,
        payment_request(first.3, 100.0, "payment-char-940784-original"),
    )
    .await;

    let trigger_cleanup = remove_payment_mutation_gate(&pool).await;
    cleanup_booking_pair(&pool, actor_id, first, second).await;
    trigger_cleanup.expect("the update gate must be removed");

    assert!(
        updated.is_ok(),
        "the update must claim the reference: {updated:?}"
    );
    assert!(
        matches!(created, Err(ApiError::Conflict(_))),
        "the concurrent create must conflict: {created:?}"
    );
    assert_eq!(reference_count, 1);
    assert!(
        replay.is_ok(),
        "updated canonical material must replay: {replay:?}"
    );
    assert!(
        matches!(stale_replay, Err(ApiError::Conflict(_))),
        "the pre-update canonical payload must no longer replay: {stale_replay:?}"
    );
}

/// Two updates on different bookings must serialize the same proposed
/// reference and leave exactly one owner.
#[tokio::test]
async fn concurrent_updates_cannot_claim_the_same_transaction_reference() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_790;
    let first = (940_791, 940_792, 940_793, 940_794);
    let second = (940_795, 940_796, 940_797, 940_798);
    seed_pending_booking_pair(&pool, actor_id, first, second).await;
    let first_payment = payments::record_payment(
        &pool,
        actor_id,
        payment_request(first.3, 100.0, "payment-char-940794-original"),
    )
    .await
    .unwrap()["id"]
        .as_i64()
        .unwrap();
    let second_payment = payments::record_payment(
        &pool,
        actor_id,
        payment_request(second.3, 100.0, "payment-char-940798-original"),
    )
    .await
    .unwrap()["id"]
        .as_i64()
        .unwrap();

    const GATE: i64 = 940_799;
    install_payment_mutation_gate(&pool, "UPDATE", GATE).await;
    let mut gate_connection = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();
    let barrier = Arc::new(Barrier::new(2));

    let first_pool = pool.clone();
    let first_barrier = barrier.clone();
    let first_update = tokio::spawn(async move {
        first_barrier.wait().await;
        payments::update_payment(
            &first_pool,
            actor_id,
            first_payment,
            UpdatePaymentRequest {
                amount: None,
                payment_method: None,
                transaction_reference: Some("PAY-UPDATE-UPDATE-940790".to_string()),
                notes: None,
                payment_date: None,
                amount_change_reason: None,
                method_change_reason: None,
            },
        )
        .await
    });
    let second_pool = pool.clone();
    let second_barrier = barrier.clone();
    let second_update = tokio::spawn(async move {
        second_barrier.wait().await;
        payments::update_payment(
            &second_pool,
            actor_id,
            second_payment,
            UpdatePaymentRequest {
                amount: None,
                payment_method: None,
                transaction_reference: Some("PAY-UPDATE-UPDATE-940790".to_string()),
                notes: None,
                payment_date: None,
                amount_change_reason: None,
                method_change_reason: None,
            },
        )
        .await
    });
    wait_for_advisory_waiters(&pool, 2).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(GATE)
        .execute(&mut *gate_connection)
        .await
        .unwrap();

    let first_update = timeout(Duration::from_secs(5), first_update)
        .await
        .unwrap()
        .unwrap();
    let second_update = timeout(Duration::from_secs(5), second_update)
        .await
        .unwrap()
        .unwrap();
    let reference_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE transaction_id = $1")
            .bind("PAY-UPDATE-UPDATE-940790")
            .fetch_one(&pool)
            .await
            .unwrap();

    let trigger_cleanup = remove_payment_mutation_gate(&pool).await;
    cleanup_booking_pair(&pool, actor_id, first, second).await;
    trigger_cleanup.expect("the update gate must be removed");

    assert_eq!(
        [first_update.as_ref(), second_update.as_ref()]
            .into_iter()
            .filter(|result| result.is_ok())
            .count(),
        1,
        "exactly one update may claim the reference: first={first_update:?}, second={second_update:?}"
    );
    assert!(
        [first_update, second_update]
            .into_iter()
            .any(|result| matches!(result, Err(ApiError::Conflict(_))))
    );
    assert_eq!(reference_count, 1);
}

/// Rows written before fingerprints existed carry no key to replay against, so
/// they must be IGNORED rather than block. Failing closed on them made every
/// reused historical reference permanently unrecordable (review finding C1).
#[tokio::test]
async fn legacy_transaction_reference_without_fingerprint_does_not_block_a_new_payment() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_750, 940_751, 940_752, 940_753, 940_754);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    sqlx::query(
        "INSERT INTO payments \
         (uuid, booking_id, amount, payment_method, payment_type, status, transaction_id, created_by) \
         VALUES (gen_uuidv7(), $1, 100, 'cash', 'booking', 'completed', $2, $3)",
    )
    .bind(booking_id)
    .bind("PAY-LEGACY-940754")
    .bind(actor_id)
    .execute(&pool)
    .await
    .unwrap();

    let mut retry = payment_request(booking_id, 100.0, "payment-char-940754-retry");
    retry.transaction_reference = Some("PAY-LEGACY-940754".to_string());
    let result = payments::record_payment(&pool, actor_id, retry).await;

    // Counted before cleanup: proves the request INSERTED rather than silently
    // replaying the legacy row (both carry amount 100, so the amount alone
    // cannot tell the two apart).
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM payments WHERE booking_id = $1")
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert!(
        result.is_ok(),
        "a keyless legacy row must not block a new payment reusing its reference: {result:?}"
    );
    assert_eq!(
        rows, 2,
        "the new payment must be inserted alongside the legacy row, not collapsed into it"
    );
}

/// A keyless historical row sharing the reference is unrelated noise: it must
/// not block a legitimate keyed replay, which the idempotency key alone would
/// have replayed anyway.
#[tokio::test]
async fn legacy_duplicate_reference_owner_does_not_block_record_payment_replay() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_800;
    let first = (940_801, 940_802, 940_803, 940_804);
    let second = (940_805, 940_806, 940_807, 940_808);
    seed_pending_booking_pair(&pool, actor_id, first, second).await;
    let mut original = payment_request(first.3, 100.0, "payment-char-940804-duplicate-owner");
    original.transaction_reference = Some("PAY-DUPLICATE-940800".to_string());
    let original = payments::record_payment(&pool, actor_id, original)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payments \
         (uuid, booking_id, amount, payment_method, payment_type, status, transaction_id, created_by) \
         VALUES (gen_uuidv7(), $1, 100, 'cash', 'booking', 'completed', $2, $3)",
    )
    .bind(second.3)
    .bind("PAY-DUPLICATE-940800")
    .bind(actor_id)
    .execute(&pool)
    .await
    .unwrap();

    let mut replay = payment_request(first.3, 100.0, "payment-char-940804-duplicate-owner");
    replay.transaction_reference = Some("PAY-DUPLICATE-940800".to_string());
    let result = payments::record_payment(&pool, actor_id, replay).await;

    cleanup_booking_pair(&pool, actor_id, first, second).await;
    match result {
        Ok(replayed) => assert_eq!(
            replayed["id"], original["id"],
            "the keyed retry must replay its own payment, not be blocked by a keyless row"
        ),
        other => {
            panic!("a keyless duplicate reference owner must not block a keyed replay: {other:?}")
        }
    }
}

/// The older completed-payment path applies the same keyed-only owner scan, so
/// a keyless historical row does not block its idempotency-key replay either.
#[tokio::test]
async fn legacy_duplicate_reference_owner_does_not_block_create_payment_replay() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_810;
    let first = (940_811, 940_812, 940_813, 940_814);
    let second = (940_815, 940_816, 940_817, 940_818);
    seed_pending_booking_pair(&pool, actor_id, first, second).await;
    let make_request = || PaymentRequest {
        booking_id: first.3,
        payment_method: PaymentMethod::Cash,
        amount: Some(300.0),
        transaction_reference: Some("PAY-DUPLICATE-940810".to_string()),
        card_last_four: None,
        card_brand: None,
        bank_name: None,
        account_reference: None,
        notes: None,
        idempotency_key: "payment-char-940814-duplicate-owner".to_string(),
    };
    let original = payments::create_payment(&pool, actor_id, make_request())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payments \
         (uuid, booking_id, amount, payment_method, payment_type, status, transaction_id, created_by) \
         VALUES (gen_uuidv7(), $1, 300, 'cash', 'booking', 'completed', $2, $3)",
    )
    .bind(second.3)
    .bind("PAY-DUPLICATE-940810")
    .bind(actor_id)
    .execute(&pool)
    .await
    .unwrap();

    let result = payments::create_payment(&pool, actor_id, make_request()).await;

    cleanup_booking_pair(&pool, actor_id, first, second).await;
    match result {
        Ok(replayed) => assert_eq!(
            replayed.id, original.id,
            "the keyed retry must replay its own payment, not be blocked by a keyless row"
        ),
        other => panic!(
            "a keyless duplicate reference owner must not block a keyed create replay: {other:?}"
        ),
    }
}

/// A reused key represents one request only: changing an amount must conflict
/// even when the changed amount would otherwise still fit the balance.
#[tokio::test]
async fn record_payment_rejects_changed_payload_for_existing_idempotency_key() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_320, 940_321, 940_322, 940_323, 940_324);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    let mut original = payment_request(booking_id, 100.0, "payment-char-940324-conflict");
    original.transaction_reference = Some("PAY-940324".to_string());
    original.notes = Some("Original desk payment".to_string());
    original.payment_date = Some("2031-06-20".to_string());
    payments::record_payment(&pool, actor_id, original)
        .await
        .expect("the original payment must succeed");
    let mut changed_amount = payment_request(booking_id, 200.0, "payment-char-940324-conflict");
    changed_amount.transaction_reference = Some("PAY-940324".to_string());
    changed_amount.notes = Some("Original desk payment".to_string());
    changed_amount.payment_date = Some("2031-06-20".to_string());
    let changed_amount = payments::record_payment(&pool, actor_id, changed_amount).await;
    let mut changed_method = payment_request(booking_id, 100.0, "payment-char-940324-conflict");
    changed_method.payment_method = "card".to_string();
    changed_method.transaction_reference = Some("PAY-940324".to_string());
    changed_method.notes = Some("Original desk payment".to_string());
    changed_method.payment_date = Some("2031-06-20".to_string());
    let changed_method = payments::record_payment(&pool, actor_id, changed_method).await;
    let mut changed_type = payment_request(booking_id, 100.0, "payment-char-940324-conflict");
    changed_type.payment_type = Some("deposit".to_string());
    changed_type.transaction_reference = Some("PAY-940324".to_string());
    changed_type.notes = Some("Original desk payment".to_string());
    changed_type.payment_date = Some("2031-06-20".to_string());
    let changed_type = payments::record_payment(&pool, actor_id, changed_type).await;
    let mut changed_reference = payment_request(booking_id, 100.0, "payment-char-940324-conflict");
    changed_reference.transaction_reference = Some("PAY-940324-changed".to_string());
    changed_reference.notes = Some("Original desk payment".to_string());
    changed_reference.payment_date = Some("2031-06-20".to_string());
    let changed_reference = payments::record_payment(&pool, actor_id, changed_reference).await;
    let mut changed_notes = payment_request(booking_id, 100.0, "payment-char-940324-conflict");
    changed_notes.transaction_reference = Some("PAY-940324".to_string());
    changed_notes.notes = Some("Changed desk payment".to_string());
    changed_notes.payment_date = Some("2031-06-20".to_string());
    let changed_notes = payments::record_payment(&pool, actor_id, changed_notes).await;
    let mut changed_date = payment_request(booking_id, 100.0, "payment-char-940324-conflict");
    changed_date.transaction_reference = Some("PAY-940324".to_string());
    changed_date.notes = Some("Original desk payment".to_string());
    changed_date.payment_date = Some("2031-06-21".to_string());
    let changed_date = payments::record_payment(&pool, actor_id, changed_date).await;
    let (stored_key, stored_fingerprint): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT idempotency_key, idempotency_fingerprint FROM payments WHERE booking_id = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (payment_count, payment_total): (i64, Decimal) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(amount), 0) FROM payments WHERE booking_id = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    for (field, result) in [
        ("amount", &changed_amount),
        ("method", &changed_method),
        ("type", &changed_type),
        ("reference", &changed_reference),
        ("notes", &changed_notes),
        ("requested date", &changed_date),
    ] {
        assert!(
            matches!(result, Err(ApiError::Conflict(_))),
            "reusing a key with a changed {field} must return Conflict: {result:?}"
        );
    }
    assert_eq!(payment_count, 1);
    assert_eq!(payment_total, d("100.00"));
    assert_eq!(stored_key.as_deref(), Some("payment-char-940324-conflict"));
    assert_eq!(stored_fingerprint.as_deref().map(str::len), Some(64));
}

/// Separate keys remain valid for legitimate installments and may settle the
/// same booking together.
#[tokio::test]
async fn record_payment_allows_installments_with_different_idempotency_keys() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_330, 940_331, 940_332, 940_333, 940_334);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 100.0, "payment-char-940334-installment-a"),
    )
    .await
    .expect("the first installment must succeed");
    payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 200.0, "payment-char-940334-installment-b"),
    )
    .await
    .expect("the second installment must succeed");
    let (payment_count, payment_total): (i64, Decimal) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(amount), 0) FROM payments WHERE booking_id = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (_, payment_status) = fetch_booking_status(&pool, booking_id).await;

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert_eq!(payment_count, 2, "each installment must retain its own row");
    assert_eq!(payment_total, d("300.00"));
    assert_eq!(payment_status, "paid");
}

/// The older completed-payment path must use the same replay rule before its
/// legacy completed-payment guard, and must not emit duplicate side effects.
#[tokio::test]
async fn create_payment_replays_an_exact_idempotency_key() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_340, 940_341, 940_342, 940_343, 940_344);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    let first = payments::create_payment(
        &pool,
        actor_id,
        PaymentRequest {
            booking_id,
            payment_method: PaymentMethod::Cash,
            amount: Some(300.0),
            transaction_reference: Some("PAY-940344".to_string()),
            card_last_four: None,
            card_brand: None,
            bank_name: None,
            account_reference: None,
            notes: Some("Desk payment".to_string()),
            idempotency_key: "  payment-char-940344-completed  ".to_string(),
        },
    )
    .await
    .expect("the original completed payment must succeed");
    let retry = payments::create_payment(
        &pool,
        actor_id,
        PaymentRequest {
            booking_id,
            payment_method: PaymentMethod::Cash,
            amount: Some(300.0),
            transaction_reference: Some("PAY-940344".to_string()),
            card_last_four: None,
            card_brand: None,
            bank_name: None,
            account_reference: None,
            notes: Some("Desk payment".to_string()),
            idempotency_key: "payment-char-940344-completed".to_string(),
        },
    )
    .await;
    let payment_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE booking_id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs \
         WHERE action = 'payment_created' AND resource_type = 'payment' \
           AND (details->>'booking_id')::bigint = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    let retry = retry.expect("an exact completed-payment retry must replay the original");
    assert_eq!(first.id, retry.id);
    assert_eq!(payment_count, 1);
    assert_eq!(
        audit_count, 1,
        "a completed-payment replay cannot repeat its audit event"
    );
}

/// The legacy completed-payment insert and booking recompute are one atomic
/// unit. A forced recompute failure must leave no replay row behind; after the
/// trigger is removed, retrying the same request must perform the full workflow.
#[tokio::test]
async fn create_payment_rolls_back_when_booking_recompute_fails_then_retry_repairs() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_760, 940_761, 940_762, 940_763, 940_764);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    install_booking_recompute_failure(&pool, booking_id).await;

    let make_request = || PaymentRequest {
        booking_id,
        payment_method: PaymentMethod::Cash,
        amount: Some(300.0),
        transaction_reference: Some("PAY-940764".to_string()),
        card_last_four: None,
        card_brand: None,
        bank_name: None,
        account_reference: None,
        notes: Some("Atomic legacy payment".to_string()),
        idempotency_key: "payment-char-940764-atomic".to_string(),
    };

    let failed = payments::create_payment(&pool, actor_id, make_request()).await;
    let rows_after_failure: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE booking_id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    remove_booking_recompute_failure(&pool)
        .await
        .expect("the forced recompute failure trigger must be removed");

    let retried = payments::create_payment(&pool, actor_id, make_request()).await;
    let payment_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE booking_id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let (_, payment_status) = fetch_booking_status(&pool, booking_id).await;

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert!(
        matches!(failed, Err(ApiError::Database(_))),
        "the forced recompute failure must surface: {failed:?}"
    );
    assert_eq!(
        rows_after_failure, 0,
        "the insert must roll back with recompute"
    );
    assert!(
        retried.is_ok(),
        "the same request must succeed after repair: {retried:?}"
    );
    assert_eq!(payment_count, 1);
    assert_eq!(payment_status, "paid");
}

/// A guest bank-transfer claim stays unpaid and pending confirmation. It must
/// not look like collected money (timeline title, audit action) and must not
/// send the guest a payment-confirmed email. Reception is told immediately
/// through the staff bell, addressed to `payments:read`.
#[tokio::test]
async fn bank_transfer_claim_stays_unpaid_and_alerts_reception() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 941_010;
    let room_type_id = 941_011;
    let room_id = 941_012;
    let guest_id = 941_013;
    let booking_id = 941_014;
    let booking_number = format!("BK-PAY-{booking_id}");

    sqlx::query("DELETE FROM staff_notifications WHERE subject = $1")
        .bind(&booking_number)
        .execute(&pool)
        .await
        .ok();
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    grant_role(&pool, actor_id, "receptionist").await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending_payment",
            check_in: "2031-07-01",
            check_out: "2031-07-02",
            base_price: d("180.00"),
            subtotal: d("180.00"),
            total_amount: d("180.00"),
        },
    )
    .await;

    let booking = BookingRepository::find_by_id(&pool, booking_id)
        .await
        .unwrap()
        .expect("booking");
    let claimed = payments::create_bank_transfer_claim(&pool, &booking)
        .await
        .expect("guest bank-transfer claim");
    assert_eq!(claimed.status, "pending");
    assert_eq!(
        claimed.booking_status.as_deref(),
        Some("pending_confirmation")
    );

    let (status, payment_status) = fetch_booking_status(&pool, booking_id).await;
    assert_eq!(status, "pending_confirmation");
    assert_eq!(payment_status, "unpaid", "a claim is not collected money");
    assert_eq!(
        fetch_payment_status(&pool, claimed.payment_id).await,
        "pending"
    );
    assert!(
        audit_log_exists(&pool, "payment_pending_approval", claimed.payment_id).await,
        "the claim is pending approval, not a created/collected payment"
    );
    assert!(
        !audit_log_exists(&pool, "payment_created", claimed.payment_id).await,
        "guest submit must not write the green payment_created audit action"
    );
    assert_eq!(
        email_delivery_count(&pool, &format!("payment-confirmed:{}", claimed.payment_id)).await,
        0,
        "the payment-confirmed email waits for approval"
    );

    let note: Option<String> = sqlx::query_scalar(
        "SELECT title FROM staff_notifications WHERE kind = 'bank_transfer_pending' AND subject = $1",
    )
    .bind(&booking_number)
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert_eq!(note.as_deref(), Some("Payment pending approval"));

    let audience: String = sqlx::query_scalar(
        "SELECT audience_permission FROM staff_notifications WHERE kind = 'bank_transfer_pending' AND subject = $1",
    )
    .bind(&booking_number)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audience, "payments:read");

    let visible =
        system_repository::list_notifications(&pool, actor_id, &["payments:read".to_string()], 20)
            .await
            .unwrap();
    assert!(
        visible
            .iter()
            .any(|n| n.subject.as_deref() == Some(booking_number.as_str()))
    );
    let via_manage = system_repository::list_notifications(
        &pool,
        actor_id,
        &["payments:manage".to_string()],
        20,
    )
    .await
    .unwrap();
    assert!(
        via_manage
            .iter()
            .any(|n| n.subject.as_deref() == Some(booking_number.as_str())),
        "payments:manage implies payments:read for the bell"
    );
    let hidden = system_repository::list_notifications(
        &pool,
        actor_id,
        &["housekeeping:read".to_string()],
        20,
    )
    .await
    .unwrap();
    assert!(
        !hidden
            .iter()
            .any(|n| n.subject.as_deref() == Some(booking_number.as_str()))
    );

    // A completed desk payment on the same booking must keep the collected-money title.
    insert_completed_payment(&pool, booking_id, "booking", d("180.00"), actor_id).await;
    let timeline =
        get_booking_timeline_handler(State(pool.clone()), Extension(actor_id), Path(booking_id))
            .await
            .expect("timeline")
            .0;
    let titles: Vec<&str> = timeline.iter().map(|e| e.title.as_str()).collect();
    assert!(
        titles.contains(&"Payment pending approval"),
        "guest claim title: {titles:?}"
    );
    assert!(
        titles.contains(&"Payment recorded"),
        "staff completed payment title: {titles:?}"
    );

    sqlx::query("DELETE FROM staff_notifications WHERE subject = $1")
        .bind(&booking_number)
        .execute(&pool)
        .await
        .ok();
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

/// (2) `approve_payment`: only transitions a `pending` payment to
/// `completed`, confirms the booking, and recomputes `payment_status`. A
/// second approval attempt on the now-`completed` payment must be refused.
#[tokio::test]
async fn approve_payment_only_transitions_from_pending() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_220;
    let room_type_id = 940_221;
    let room_id = 940_222;
    let guest_id = 940_223;
    let booking_id = 940_224;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending_payment",
            check_in: "2031-06-03",
            check_out: "2031-06-04",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("250.00"),
        },
    )
    .await;

    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("250.00"),
        actor_id,
    )
    .await;

    let approved = payments::approve_payment(&pool, actor_id, payment_id)
        .await
        .expect("approving a pending payment should succeed");
    assert_eq!(approved.payment_id, payment_id);
    assert_eq!(approved.status, "completed");
    assert_eq!(approved.booking_status.as_deref(), Some("confirmed"));

    assert_eq!(fetch_payment_status(&pool, payment_id).await, "completed");
    let (status, payment_status) = fetch_booking_status(&pool, booking_id).await;
    assert_eq!(status, "confirmed");
    assert_eq!(payment_status, "paid");
    assert!(audit_log_exists(&pool, "payment_approved", payment_id).await);
    assert_eq!(
        email_delivery_count(&pool, &format!("payment-confirmed:{payment_id}")).await,
        1,
        "approving a claim is what sends the payment-confirmed email"
    );
    assert_eq!(
        latest_booking_history(&pool, booking_id).await,
        Some((Some("pending_payment".to_string()), "confirmed".to_string())),
        "history records the status the booking actually left"
    );

    let second = payments::approve_payment(&pool, actor_id, payment_id).await;
    assert!(
        matches!(second, Err(ApiError::BadRequest(_))),
        "approving an already-completed payment must be refused: {second:?}"
    );

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

/// (3) `reject_payment`: requires a non-empty reason, transitions a `pending`
/// payment to `void`, returns a `pending_confirmation` booking to
/// `pending_payment`, and never counts the rejected amount as collected
/// money. A second rejection attempt on the now-`void` payment is refused.
#[tokio::test]
async fn reject_payment_requires_reason_and_never_moves_money() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_230;
    let room_type_id = 940_231;
    let room_id = 940_232;
    let guest_id = 940_233;
    let booking_id = 940_234;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending_confirmation",
            check_in: "2031-06-05",
            check_out: "2031-06-06",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("300.00"),
        },
    )
    .await;

    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("180.00"),
        actor_id,
    )
    .await;

    let empty_reason = payments::reject_payment(&pool, actor_id, payment_id, "   ").await;
    assert!(
        matches!(empty_reason, Err(ApiError::BadRequest(_))),
        "an empty rejection reason must be refused: {empty_reason:?}"
    );
    assert_eq!(
        fetch_payment_status(&pool, payment_id).await,
        "pending",
        "a failed rejection attempt must not change payment state"
    );

    let rejected = payments::reject_payment(&pool, actor_id, payment_id, "Illegible receipt")
        .await
        .expect("rejecting a pending payment with a reason should succeed");
    assert_eq!(rejected.payment_id, payment_id);
    assert_eq!(rejected.status, "void");
    assert_eq!(rejected.booking_status.as_deref(), Some("pending_payment"));

    assert_eq!(fetch_payment_status(&pool, payment_id).await, "void");
    let (status, _payment_status) = fetch_booking_status(&pool, booking_id).await;
    assert_eq!(
        status, "pending_payment",
        "a rejected claim returns the booking to pending_payment"
    );

    let history = latest_booking_history(&pool, booking_id).await;
    assert_eq!(
        history,
        Some((
            Some("pending_confirmation".to_string()),
            "pending_payment".to_string()
        ))
    );

    let summary = PaymentRepository::workflow_summary_row(&pool, booking_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        summary.total_paid,
        Decimal::ZERO,
        "a rejected payment must never be counted as collected money"
    );

    assert!(audit_log_exists(&pool, "payment_rejected", payment_id).await);
    assert_eq!(
        email_delivery_count(&pool, &format!("payment-rejected:{payment_id}")).await,
        1,
        "a rejection on a payment-awaiting booking notifies the guest"
    );

    let second = payments::reject_payment(&pool, actor_id, payment_id, "Second attempt").await;
    assert!(
        matches!(second, Err(ApiError::BadRequest(_))),
        "rejecting an already-void payment must be refused: {second:?}"
    );

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

/// (3b) The staff approval queue carries the stay window, room and current
/// booking status of each claim, and approving a `pending_confirmation`
/// bank-transfer claim records `pending_confirmation -> confirmed` in the
/// booking history (it used to hard-code `pending_payment`). The approval
/// history listing keeps the same context.
#[tokio::test]
async fn approval_queue_shows_stay_context_and_approval_history_uses_actual_status() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_980;
    let room_type_id = 940_981;
    let room_id = 940_982;
    let guest_id = 940_983;
    let booking_id = 940_984;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending_confirmation",
            check_in: "2031-07-01",
            check_out: "2031-07-03",
            base_price: d("100.00"),
            subtotal: d("200.00"),
            total_amount: d("200.00"),
        },
    )
    .await;
    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("200.00"),
        actor_id,
    )
    .await;

    let (queue, _total) = PaymentRepository::list_pending_payments(&pool, 500, 0)
        .await
        .expect("listing the approval queue should succeed");
    let entry = queue
        .iter()
        .find(|entry| entry.id == payment_id)
        .expect("the pending claim must be in the approval queue");
    assert_eq!(entry.check_in_date, "2031-07-01");
    assert_eq!(entry.check_out_date, "2031-07-03");
    assert_eq!(
        entry.room_number.as_deref(),
        Some(format!("PAY{room_id}").as_str())
    );
    assert_eq!(entry.booking_status, "pending_confirmation");

    let review = PaymentRepository::get_payment_for_review(&pool, payment_id)
        .await
        .unwrap()
        .expect("the claim must be reviewable");
    assert_eq!(review.booking_status, "pending_confirmation");
    assert_eq!(review.check_in_date, "2031-07-01");

    payments::approve_payment(&pool, actor_id, payment_id)
        .await
        .expect("approving a pending bank-transfer claim should succeed");
    assert_eq!(
        latest_booking_history(&pool, booking_id).await,
        Some((
            Some("pending_confirmation".to_string()),
            "confirmed".to_string()
        )),
        "the approval history row must record the status the booking left"
    );

    let (history, _total) = PaymentRepository::list_payment_approval_history(&pool, 500, 0)
        .await
        .expect("listing the approval history should succeed");
    let decided = history
        .iter()
        .find(|entry| entry.id == payment_id)
        .expect("the approved claim must be in the approval history");
    assert_eq!(decided.status, "completed");
    assert_eq!(decided.booking_status, "confirmed");
    assert_eq!(decided.check_out_date, "2031-07-03");
    assert_eq!(
        decided.room_number.as_deref(),
        Some(format!("PAY{room_id}").as_str())
    );

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

/// (3c) Staff confirmed the booking by hand while the guest's bank-transfer
/// claim was still pending. Rejecting the claim now is refused with a
/// conflict that tells staff what to do instead: nothing changes, no audit
/// row is written, and the guest is NOT mailed "payment not confirmed" for a
/// booking that stays confirmed. Approving the same claim still works:
/// the payment completes, the booking reads `paid`, its status is not
/// touched, and no misleading history transition is recorded.
#[tokio::test]
async fn staff_reject_is_refused_once_booking_confirmed_by_hand_but_approve_still_works() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_985;
    let room_type_id = 940_986;
    let room_id = 940_987;
    let guest_id = 940_988;
    let booking_id = 940_989;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-07-05",
            check_out: "2031-07-06",
            base_price: d("150.00"),
            subtotal: d("150.00"),
            total_amount: d("150.00"),
        },
    )
    .await;
    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("150.00"),
        actor_id,
    )
    .await;
    let history_before = latest_booking_history(&pool, booking_id).await;

    let refused = payments::reject_payment(&pool, actor_id, payment_id, "Transfer not found").await;
    match refused {
        Err(ApiError::Conflict(message)) => assert_eq!(
            message,
            "This booking was already confirmed by staff. Approve the payment, or void/refund the booking instead."
        ),
        other => panic!("rejecting a claim on a hand-confirmed booking must conflict: {other:?}"),
    }
    assert_eq!(
        fetch_payment_status(&pool, payment_id).await,
        "pending",
        "a refused rejection must leave the claim pending for approval"
    );
    assert_eq!(
        fetch_booking_status(&pool, booking_id).await,
        ("confirmed".to_string(), "unpaid".to_string())
    );
    assert!(!audit_log_exists(&pool, "payment_rejected", payment_id).await);
    assert_eq!(
        email_delivery_count(&pool, &format!("payment-rejected:{payment_id}")).await,
        0,
        "the guest must not be told the payment failed"
    );

    let approved = payments::approve_payment(&pool, actor_id, payment_id)
        .await
        .expect("approving a claim on a hand-confirmed booking should succeed");
    assert_eq!(approved.status, "completed");
    assert_eq!(fetch_payment_status(&pool, payment_id).await, "completed");
    assert_eq!(
        fetch_booking_status(&pool, booking_id).await,
        ("confirmed".to_string(), "paid".to_string())
    );
    assert_eq!(
        latest_booking_history(&pool, booking_id).await,
        history_before,
        "an already-confirmed booking has no status transition to record"
    );
    assert!(audit_log_exists(&pool, "payment_approved", payment_id).await);

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

/// (3d) A guest who is already checked in must not be downgraded when staff
/// approve the outstanding claim afterwards; rejecting it is refused.
#[tokio::test]
async fn approving_a_claim_on_a_checked_in_booking_keeps_it_checked_in() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_990;
    let room_type_id = 940_991;
    let room_id = 940_992;
    let guest_id = 940_993;
    let booking_id = 940_994;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "checked_in",
            check_in: "2031-07-08",
            check_out: "2031-07-09",
            base_price: d("120.00"),
            subtotal: d("120.00"),
            total_amount: d("120.00"),
        },
    )
    .await;
    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("120.00"),
        actor_id,
    )
    .await;

    let refused = payments::reject_payment(&pool, actor_id, payment_id, "Not found").await;
    assert!(
        matches!(&refused, Err(ApiError::Conflict(message)) if message.starts_with("This booking is already checked in.")),
        "rejecting a claim on a checked-in booking must conflict: {refused:?}"
    );

    payments::approve_payment(&pool, actor_id, payment_id)
        .await
        .expect("approving a claim on a checked-in booking should succeed");
    assert_eq!(fetch_payment_status(&pool, payment_id).await, "completed");
    assert_eq!(
        fetch_booking_status(&pool, booking_id).await,
        ("checked_in".to_string(), "paid".to_string()),
        "approval must never move a checked-in booking back to confirmed"
    );

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

/// (4) `refund_deposit` / `revert_deposit_refund` round-trip: a zero amount is
/// rejected; a valid refund of an amount <= a REAL, collected deposit inserts
/// a `refund`/`refunded` payment row and is reflected in the live workflow
/// summary; a second refund attempt on the same booking is rejected (one
/// outstanding refund at a time); reverting marks the refund row `void` so the
/// disbursement record is kept but no longer counts; reverting again is
/// rejected; and a fresh refund is allowed again afterwards.
///
/// The room type's `keycard_deposit_amount` is set to 50.00 and a real
/// `completed` deposit payment for 50.00 is recorded via the actual
/// `payments::record_payment` code path (payment_type = "deposit") BEFORE the
/// refund, so the round-trip refunds an amount that was genuinely collected --
/// see the sibling boundary test below for the guard around that amount.
#[tokio::test]
async fn refund_deposit_and_revert_round_trip() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_240;
    let room_type_id = 940_241;
    let room_id = 940_242;
    let guest_id = 940_243;
    let booking_id = 940_244;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-06-07",
            check_out: "2031-06-08",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("300.00"),
        },
    )
    .await;

    // A real held deposit: the room type actually charges a 50.00 keycard
    // deposit, and a genuine completed deposit payment for that amount is
    // recorded through the real `record_payment` code path (payment_type =
    // "deposit" skips the booking-balance guard by design -- see
    // services/payments.rs::record_payment) so the refund below has real
    // money behind it instead of refunding a deposit that was never collected.
    sqlx::query("UPDATE room_types SET keycard_deposit_amount = $1 WHERE id = $2")
        .bind(d("50.00"))
        .bind(room_type_id)
        .execute(&pool)
        .await
        .unwrap();
    payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 50.0,
            payment_method: "cash".to_string(),
            payment_type: Some("deposit".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-deposit-refund".to_string(),
        },
    )
    .await
    .expect("seeding a real collected 50.00 deposit should succeed");

    let zero_amount = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 0, "note": "deposit returned at checkout"}),
    )
    .await;
    assert!(
        matches!(zero_amount, Err(ApiError::BadRequest(_))),
        "a zero deposit amount must be rejected: {zero_amount:?}"
    );

    let refund = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 50.0, "note": "deposit returned at checkout"}),
    )
    .await
    .expect("refunding a deposit should succeed");
    assert_eq!(
        refund.get("total_amount").unwrap().as_str().unwrap(),
        "50.00"
    );
    assert_eq!(
        refund.get("payment_method").unwrap().as_str().unwrap(),
        "cash"
    );
    assert_eq!(
        refund.get("payment_type").unwrap().as_str().unwrap(),
        "refund"
    );
    assert_eq!(
        refund.get("payment_status").unwrap().as_str().unwrap(),
        "refunded"
    );
    assert_eq!(
        refund.get("notes").unwrap().as_str().unwrap(),
        "Keycard deposit refund — deposit returned at checkout",
        "the mandatory refund note is appended to the refund marker"
    );
    let refund_payment_id = refund.get("id").unwrap().as_i64().unwrap();

    let summary_after_refund = PaymentRepository::workflow_summary_row(&pool, booking_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(summary_after_refund.total_refunded, d("50.00"));
    assert_eq!(summary_after_refund.deposit_refunded, d("50.00"));

    assert!(audit_log_exists(&pool, "payment_refunded", refund_payment_id).await);

    let duplicate = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 30.0, "note": "deposit returned at checkout"}),
    )
    .await;
    assert!(
        matches!(duplicate, Err(ApiError::BadRequest(_))),
        "refunding a deposit twice on the same booking must be rejected: {duplicate:?}"
    );

    let revert = payments::revert_deposit_refund(
        &pool,
        actor_id,
        booking_id,
        Some("refund keyed on wrong booking"),
    )
    .await
    .expect("reverting the refund should succeed");
    assert_eq!(
        revert.get("reverted_payment_id").unwrap().as_i64().unwrap(),
        refund_payment_id
    );
    assert!(!revert.get("deposit_refunded").unwrap().as_bool().unwrap());

    // Revert must void, not delete: the refund row stays as a permanent,
    // undeletable record of the disbursement but no longer counts as an
    // outstanding refund.
    let remaining: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = $1 AND payment_type = 'refund' AND status = 'refunded'",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining, 0, "no active refund may remain after a revert");
    let voided: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = $1 AND id = $2 AND status = 'void'",
    )
    .bind(booking_id)
    .bind(refund_payment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(voided, 1, "the reverted refund row must be kept as void");

    assert!(audit_log_exists(&pool, "payment_refund_reverted", refund_payment_id).await);

    let revert_again = payments::revert_deposit_refund(
        &pool,
        actor_id,
        booking_id,
        Some("refund keyed on wrong booking"),
    )
    .await;
    assert!(
        matches!(revert_again, Err(ApiError::BadRequest(_))),
        "reverting when there is no outstanding refund must be rejected: {revert_again:?}"
    );

    // A reverted refund does not block a fresh one (e.g. the entry was a
    // mistake and the deposit still has to be returned).
    let re_refund = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 50.0, "note": "deposit returned at checkout"}),
    )
    .await;
    assert!(
        re_refund.is_ok(),
        "a deposit must be refundable again after its refund was reverted: {re_refund:?}"
    );

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

/// Existing hotel data may carry collected deposits on the booking columns.
/// When both representations exist, only the completed payment row counts —
/// the columns are caller-editable metadata, so the same money cannot be
/// counted twice and a forged column cannot inflate the ceiling.
#[tokio::test]
async fn refund_deposit_uses_ledger_deposit_without_double_counting() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_250;
    let room_type_id = 940_251;
    let room_id = 940_252;
    let guest_id = 940_253;
    let booking_id = 940_254;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-06-12",
            check_out: "2031-06-13",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("300.00"),
        },
    )
    .await;
    sqlx::query("UPDATE bookings SET deposit_paid = true, deposit_amount = $1 WHERE id = $2")
        .bind(d("50.00"))
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();
    payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 50.0,
            payment_method: "cash".to_string(),
            payment_type: Some("deposit".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-legacy-deposit".to_string(),
        },
    )
    .await
    .expect("seeding the matching completed deposit payment should succeed");

    let double_counted = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 75.0, "note": "deposit returned at checkout"}),
    )
    .await;
    let refund = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 50.0, "note": "deposit returned at checkout"}),
    )
    .await;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    assert!(
        matches!(double_counted, Err(ApiError::BadRequest(_))),
        "booking and payment representations must not be added together: {double_counted:?}"
    );
    let refund = refund.expect("the booking's recorded 50.00 deposit should be refundable");
    assert_eq!(refund.get("total_amount").unwrap().as_str(), Some("50.00"));
}

/// `refund_deposit` must refuse to refund a keycard deposit that was never
/// collected, AND must refuse to refund more than the amount actually held.
/// The repository guard must recognize both the legacy booking deposit fields
/// and completed deposit payments without treating a configured room-type
/// deposit as money already collected.
#[tokio::test]
async fn refund_deposit_refuses_when_no_deposit_held_or_amount_exceeds_it() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_290;
    let room_type_id = 940_291;
    let room_id = 940_292;
    let guest_id = 940_293;
    let booking_id = 940_294;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-06-18",
            check_out: "2031-06-19",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("300.00"),
        },
    )
    .await;
    sqlx::query("UPDATE room_types SET keycard_deposit_amount = $1 WHERE id = $2")
        .bind(d("50.00"))
        .bind(room_type_id)
        .execute(&pool)
        .await
        .unwrap();

    // Scenario A: no deposit payment was ever collected for this booking.
    let no_deposit_held = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 50.0, "note": "deposit returned at checkout"}),
    )
    .await;

    // Scenario B: a deposit WAS collected (real, via the real record_payment
    // code path, same as the sibling non-ignored test above), but the refund
    // request exceeds it.
    payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 50.0,
            payment_method: "cash".to_string(),
            payment_type: Some("deposit".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-deposit-over-limit".to_string(),
        },
    )
    .await
    .expect("seeding a real collected 50.00 deposit should succeed");

    let over_the_amount_held = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 999.0, "note": "deposit returned at checkout"}),
    )
    .await;

    // Clean up before asserting so a regression does not leak fixture rows on
    // a persistent, shared database.
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    assert!(
        matches!(no_deposit_held, Err(ApiError::BadRequest(_))),
        "refunding a deposit that was never collected must be refused: {no_deposit_held:?}"
    );
    assert!(
        matches!(over_the_amount_held, Err(ApiError::BadRequest(_))),
        "refunding more than the collected deposit must be refused: {over_the_amount_held:?}"
    );
}

/// `bookings.deposit_paid` / `deposit_amount` are caller-editable metadata —
/// the refund ceiling must come from the payments ledger alone. A forged
/// `deposit_amount` with no recorded deposit payment must mint no refundable
/// money, and a forged column alongside a real deposit must not raise the
/// ceiling past the recorded rows.
#[tokio::test]
async fn refund_deposit_ignores_booking_columns_without_a_payment_row() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_295;
    let room_type_id = 940_296;
    let room_id = 940_297;
    let guest_id = 940_298;
    let booking_id = 940_299;
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-07-01",
            check_out: "2031-07-02",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("300.00"),
        },
    )
    .await;

    // Forged columns — this is exactly what a staff caller could write before
    // the write-through mirror existed.
    sqlx::query("UPDATE bookings SET deposit_paid = true, deposit_amount = $1 WHERE id = $2")
        .bind(d("9999.00"))
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();

    let forged_only = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 9999.0, "note": "deposit returned at checkout"}),
    )
    .await;

    // A real recorded deposit alongside forged columns: the ceiling is the
    // ledger's 50.00, not the forged 9999.00.
    payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 50.0,
            payment_method: "cash".to_string(),
            payment_type: Some("deposit".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940299-deposit".to_string(),
        },
    )
    .await
    .expect("recording the real 50.00 deposit should succeed");

    let inflated = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 9999.0, "note": "deposit returned at checkout"}),
    )
    .await;
    let at_ceiling = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 50.0, "note": "deposit returned at checkout"}),
    )
    .await;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    assert!(
        matches!(forged_only, Err(ApiError::BadRequest(_))),
        "a forged deposit column with no payment row must mint nothing: {forged_only:?}"
    );
    assert!(
        matches!(inflated, Err(ApiError::BadRequest(_))),
        "a forged deposit column must not raise the recorded ceiling: {inflated:?}"
    );
    assert!(
        at_ceiling.is_ok(),
        "the recorded 50.00 deposit must still be refundable: {at_ceiling:?}"
    );
}

/// (5) `PaymentRepository::forfeit_deposit`: the hotel keeps part or all of a
/// held deposit (lost keycard, damage). A full forfeit inserts a
/// `deposit_forfeited` / `completed` row that carries the tender the deposit
/// was originally collected in, nets out of the booking's deposit mirror, and
/// drains the refundable ceiling -- a later `refund_deposit` must find nothing
/// left to return.
#[tokio::test]
async fn forfeit_deposit_full_amount_zeroes_the_refundable_ceiling() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_215;
    let room_type_id = 940_216;
    let room_id = 940_217;
    let guest_id = 940_218;
    let booking_id = 940_219;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-07-10",
            check_out: "2031-07-11",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("300.00"),
        },
    )
    .await;

    // A real held 50.00 deposit, collected by card through the real
    // record_payment code path (same as the refund tests above).
    payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 50.0,
            payment_method: "card".to_string(),
            payment_type: Some("deposit".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940219-deposit".to_string(),
        },
    )
    .await
    .expect("seeding a real collected 50.00 deposit should succeed");

    let forfeit = PaymentRepository::forfeit_deposit(
        &pool,
        actor_id,
        booking_id,
        d("50.00"),
        "Guest lost both keycards",
        None,
    )
    .await
    .expect("forfeiting the held deposit should succeed");

    assert_eq!(forfeit.booking_id, booking_id);
    assert_eq!(forfeit.total_amount, "50.00");
    assert_eq!(
        forfeit.payment_method, "card",
        "the forfeit row must carry the tender the deposit was collected in"
    );
    assert_eq!(forfeit.payment_type.as_deref(), Some("deposit_forfeited"));
    assert_eq!(forfeit.payment_status.as_deref(), Some("completed"));
    assert_eq!(
        forfeit.notes.as_deref(),
        Some("Deposit forfeited: Guest lost both keycards")
    );

    // The booking mirror must net the kept money out: nothing is still held.
    let mirror: (Option<bool>, Option<Decimal>) =
        sqlx::query_as("SELECT deposit_paid, deposit_amount FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(mirror.0, Some(false), "no deposit may show as held");
    assert_eq!(mirror.1, None, "the mirrored held amount must be empty");

    let summary = PaymentRepository::workflow_summary_row(&pool, booking_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(summary.deposit_collected, d("50.00"));
    assert_eq!(summary.deposit_forfeited, d("50.00"));

    // The refundable ceiling is drained — a subsequent refund must be refused.
    let refund = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 50.0, "note": "deposit returned at checkout"}),
    )
    .await;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    match refund {
        Err(ApiError::BadRequest(message)) => assert!(
            message.contains("No refundable deposit"),
            "the refund must fail on the drained ceiling, got: {message}"
        ),
        other => panic!("a deposit fully forfeited must not be refundable: {other:?}"),
    }
}

/// A partial forfeit keeps only part of the held deposit: the mirror drops to
/// the still-held remainder and exactly `collected - forfeited` stays
/// refundable — neither more nor less.
#[tokio::test]
async fn forfeit_deposit_partial_leaves_the_remainder_refundable() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_225;
    let room_type_id = 940_226;
    let room_id = 940_227;
    let guest_id = 940_228;
    let booking_id = 940_229;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-07-15",
            check_out: "2031-07-16",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("300.00"),
        },
    )
    .await;
    payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 50.0,
            payment_method: "cash".to_string(),
            payment_type: Some("deposit".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940229-deposit".to_string(),
        },
    )
    .await
    .expect("seeding a real collected 50.00 deposit should succeed");

    PaymentRepository::forfeit_deposit(
        &pool,
        actor_id,
        booking_id,
        d("20.00"),
        "Minibar damage",
        None,
    )
    .await
    .expect("a partial forfeit within the held deposit should succeed");

    // Held money is now 50 - 20 = 30: the mirror and the summary agree.
    let mirror: (Option<bool>, Option<Decimal>) =
        sqlx::query_as("SELECT deposit_paid, deposit_amount FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(mirror.0, Some(true));
    assert_eq!(mirror.1, Some(d("30.00")));
    let summary = PaymentRepository::workflow_summary_row(&pool, booking_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(summary.deposit_forfeited, d("20.00"));

    // The ceiling shrank: a second forfeit above the remainder is refused…
    let over_remainder = PaymentRepository::forfeit_deposit(
        &pool,
        actor_id,
        booking_id,
        d("30.01"),
        "More damage",
        None,
    )
    .await;
    assert!(
        matches!(over_remainder, Err(ApiError::BadRequest(_))),
        "a forfeit above collected - forfeited must be refused: {over_remainder:?}"
    );

    // …and the remainder is refundable through the normal refund workflow.
    payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 30.0, "note": "deposit returned at checkout"}),
    )
    .await
    .expect("the 30.00 still held after the partial forfeit must be refundable");

    // After the refund, nothing is left to forfeit.
    let nothing_left = PaymentRepository::forfeit_deposit(
        &pool,
        actor_id,
        booking_id,
        d("0.01"),
        "Late charge",
        None,
    )
    .await;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    assert!(
        matches!(nothing_left, Err(ApiError::BadRequest(_))),
        "no forfeitable deposit may remain once the rest was refunded: {nothing_left:?}"
    );
}

/// `forfeit_deposit` input and ceiling guards: no forfeit without a collected
/// deposit, never above the refundable ceiling, never a non-positive amount,
/// and never without a reason — and a refused call must write no rows.
#[tokio::test]
async fn forfeit_deposit_rejects_over_ceiling_amounts_and_bad_input() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_235;
    let room_type_id = 940_236;
    let room_id = 940_237;
    let guest_id = 940_238;
    let booking_id = 940_239;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-07-20",
            check_out: "2031-07-21",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("300.00"),
        },
    )
    .await;

    // No deposit was ever collected for this booking.
    let no_deposit =
        PaymentRepository::forfeit_deposit(&pool, actor_id, booking_id, d("10.00"), "Damage", None)
            .await;
    assert!(
        matches!(no_deposit, Err(ApiError::BadRequest(_))),
        "forfeiting a deposit that was never collected must be refused: {no_deposit:?}"
    );

    payments::record_payment(
        &pool,
        actor_id,
        RecordPaymentRequest {
            booking_id,
            amount: 50.0,
            payment_method: "cash".to_string(),
            payment_type: Some("deposit".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: "payment-char-940239-deposit".to_string(),
        },
    )
    .await
    .expect("seeding a real collected 50.00 deposit should succeed");

    let over_ceiling =
        PaymentRepository::forfeit_deposit(&pool, actor_id, booking_id, d("50.01"), "Damage", None)
            .await;
    let zero =
        PaymentRepository::forfeit_deposit(&pool, actor_id, booking_id, d("0.00"), "Damage", None)
            .await;
    let negative =
        PaymentRepository::forfeit_deposit(&pool, actor_id, booking_id, d("-5.00"), "Damage", None)
            .await;
    let empty_reason =
        PaymentRepository::forfeit_deposit(&pool, actor_id, booking_id, d("10.00"), "", None).await;
    let whitespace_reason =
        PaymentRepository::forfeit_deposit(&pool, actor_id, booking_id, d("10.00"), "   ", None)
            .await;

    // None of the refused calls may have written a row or moved the mirror.
    let forfeit_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = $1 AND payment_type = 'deposit_forfeited'",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mirror: (Option<bool>, Option<Decimal>) =
        sqlx::query_as("SELECT deposit_paid, deposit_amount FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    match over_ceiling {
        Err(ApiError::BadRequest(message)) => assert!(
            message.contains("cannot exceed the refundable deposit"),
            "the over-ceiling error must name the refundable ceiling, got: {message}"
        ),
        other => panic!("a forfeit above the refundable ceiling must be refused: {other:?}"),
    }
    assert!(
        matches!(zero, Err(ApiError::BadRequest(_))),
        "a zero forfeit must be refused: {zero:?}"
    );
    assert!(
        matches!(negative, Err(ApiError::BadRequest(_))),
        "a negative forfeit must be refused: {negative:?}"
    );
    assert!(
        matches!(empty_reason, Err(ApiError::BadRequest(_))),
        "an empty reason must be refused: {empty_reason:?}"
    );
    assert!(
        matches!(whitespace_reason, Err(ApiError::BadRequest(_))),
        "a whitespace-only reason must be refused: {whitespace_reason:?}"
    );
    assert_eq!(forfeit_rows, 0, "refused forfeits must write no rows");
    assert_eq!(mirror.0, Some(true));
    assert_eq!(mirror.1, Some(d("50.00")));
}

/// The generic record-payment endpoint must not mint `refund` rows (those are
/// written exclusively by the deposit-refund workflow) and must reject
/// unknown types and non-positive amounts for every payment type.
#[tokio::test]
async fn record_payment_rejects_refund_type_and_nonpositive_amounts() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_730, 940_731, 940_732, 940_733, 940_734);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    let mut refund_type = payment_request(booking_id, 50.0, "payment-char-940734-refund");
    refund_type.payment_type = Some("refund".to_string());
    let refund_attempt = payments::record_payment(&pool, actor_id, refund_type).await;

    let mut unknown_type = payment_request(booking_id, 50.0, "payment-char-940734-unknown");
    unknown_type.payment_type = Some("voucher".to_string());
    let unknown_attempt = payments::record_payment(&pool, actor_id, unknown_type).await;

    let mut negative_deposit = payment_request(booking_id, -50.0, "payment-char-940734-neg");
    negative_deposit.payment_type = Some("deposit".to_string());
    let negative_attempt = payments::record_payment(&pool, actor_id, negative_deposit).await;

    let mut zero_service = payment_request(booking_id, 0.0, "payment-char-940734-zero");
    zero_service.payment_type = Some("service".to_string());
    let zero_attempt = payments::record_payment(&pool, actor_id, zero_service).await;

    // A deposit payment IS a legitimate collected-money row through this
    // endpoint — the recorded row must then drive the deposit mirror columns.
    let mut deposit = payment_request(booking_id, 50.0, "payment-char-940734-deposit");
    deposit.payment_type = Some("deposit".to_string());
    let deposit_recorded = payments::record_payment(&pool, actor_id, deposit).await;

    let mirror: (Option<bool>, Option<Decimal>) =
        sqlx::query_as("SELECT deposit_paid, deposit_amount FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert!(
        matches!(refund_attempt, Err(ApiError::BadRequest(_))),
        "a caller-selected 'refund' must be rejected: {refund_attempt:?}"
    );
    assert!(
        matches!(unknown_attempt, Err(ApiError::BadRequest(_))),
        "an unknown payment type must be rejected: {unknown_attempt:?}"
    );
    assert!(
        matches!(negative_attempt, Err(ApiError::BadRequest(_))),
        "a negative amount must be rejected on every type: {negative_attempt:?}"
    );
    assert!(
        matches!(zero_attempt, Err(ApiError::BadRequest(_))),
        "a zero amount must be rejected on every type: {zero_attempt:?}"
    );
    assert!(
        deposit_recorded.is_ok(),
        "a positive deposit payment must record: {deposit_recorded:?}"
    );
    assert_eq!(mirror.0, Some(true), "the deposit mirror must flip on");
    assert_eq!(
        mirror.1,
        Some(d("50.00")),
        "the mirror must match the ledger"
    );
}

/// Deleting a payment voids it — the row survives with status 'void' and is
/// excluded from payment totals. Since patch 0020 a posted (`completed`)
/// payment is voidable under the route's `payments:delete` ("Void payments")
/// gate alone — a receptionist, who holds no `payments:manage`, can void it.
/// Refund markers and terminal rows can never be voided through this path.
#[tokio::test]
async fn delete_payment_voids_completed_rows_for_the_front_desk() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_740, 940_741, 940_742, 940_743, 940_744);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    let original = payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 100.0, "payment-char-940744-original"),
    )
    .await
    .unwrap();
    let payment_id = original["id"].as_i64().unwrap();

    grant_role(&pool, actor_id, "receptionist").await;
    let holds_manage =
        hotel_app_be::core::auth::AuthService::check_permission(&pool, actor_id, "payments:manage")
            .await
            .unwrap_or(false);
    let holds_void =
        hotel_app_be::core::auth::AuthService::check_permission(&pool, actor_id, "payments:delete")
            .await
            .unwrap_or(false);
    assert!(
        !holds_manage,
        "the receptionist role must not hold payments:manage"
    );
    assert!(
        holds_void,
        "the receptionist role holds payments:delete (Void payments)"
    );
    let voided =
        payments::delete_payment(&pool, actor_id, payment_id, Some("keyed in error")).await;
    assert!(
        voided.is_ok(),
        "a receptionist must be able to void a posted payment: {voided:?}"
    );

    let (status, processed_by): (String, Option<i64>) =
        sqlx::query_as("SELECT status, processed_by FROM payments WHERE id = $1")
            .bind(payment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let completed_total: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0) FROM payments \
         WHERE booking_id = $1 AND status = 'completed'",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let revoid =
        payments::delete_payment(&pool, actor_id, payment_id, Some("keyed in error")).await;

    // Refund markers are owned by the refund workflow — never voidable here.
    let refund_row_id: i64 = sqlx::query_scalar(
        "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status, notes, created_by) \
         VALUES (gen_uuidv7(), $1, 25.00, 'cash', 'refund', 'refunded', 'Keycard deposit refund', $2) RETURNING id",
    )
    .bind(booking_id)
    .bind(actor_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let refund_void =
        payments::delete_payment(&pool, actor_id, refund_row_id, Some("keyed in error")).await;

    let void_audit = audit_log_exists(&pool, "payment_voided", payment_id).await;
    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert_eq!(status, "void", "the row must be kept as void, not deleted");
    assert_eq!(processed_by, Some(actor_id), "the void must name its actor");
    assert_eq!(
        completed_total,
        d("0.00"),
        "a voided row must drop out of the completed total"
    );
    assert!(
        matches!(revoid, Err(ApiError::BadRequest(_))),
        "a terminal row cannot be voided again: {revoid:?}"
    );
    assert!(
        matches!(refund_void, Err(ApiError::BadRequest(_))),
        "refund markers are managed by the refund workflow: {refund_void:?}"
    );
    assert!(void_audit, "the void must write a payment_voided audit row");
}

/// Cancelling a recorded deposit is desk work on the `payments:delete` route
/// gate — a completed deposit on a pre-checkout or in-house booking voids
/// even without `payments:manage` (collateral, reversible via
/// revert-deposit-void). Once the stay is checked out the void stays refused:
/// post-checkout deposit money only moves through refund/forfeit.
/// `deposit_forfeited` rows keep the manage gate — kept income is a revenue
/// correction, not a desk cancellation.
#[tokio::test]
async fn delete_completed_deposit_voidable_in_house_refused_after_checkout() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_960, 940_961, 940_962, 940_963, 940_964);
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "checked_in",
            check_in: "2031-08-10",
            check_out: "2031-08-12",
            base_price: d("150.00"),
            subtotal: d("300.00"),
            total_amount: d("300.00"),
        },
    )
    .await;

    // In-house stays: the void succeeds without a payments:manage grant and
    // the mirror drops to "no deposit collected".
    for status in ["checked_in", "auto_checked_in"] {
        sqlx::query("UPDATE bookings SET status = $2 WHERE id = $1")
            .bind(booking_id)
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
        let deposit_id =
            insert_completed_payment(&pool, booking_id, "deposit", d("100.00"), actor_id).await;
        let voided =
            payments::delete_payment(&pool, actor_id, deposit_id, Some("keyed in error")).await;
        let row_status = fetch_payment_status(&pool, deposit_id).await;
        let mirror: bool =
            sqlx::query_scalar("SELECT COALESCE(deposit_paid, false) FROM bookings WHERE id = $1")
                .bind(booking_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(
            voided.is_ok(),
            "in-house deposit void must succeed on {status}: {voided:?}"
        );
        assert_eq!(
            row_status, "void",
            "the row must be kept as void on {status}"
        );
        assert!(!mirror, "the mirror must drop after the void on {status}");
    }

    // Closed stays keep the refund/forfeit resolution path.
    for status in ["checked_out", "completed"] {
        sqlx::query("UPDATE bookings SET status = $2 WHERE id = $1")
            .bind(booking_id)
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
        let deposit_id =
            insert_completed_payment(&pool, booking_id, "deposit", d("100.00"), actor_id).await;
        let void =
            payments::delete_payment(&pool, actor_id, deposit_id, Some("keyed in error")).await;
        match void {
            Err(ApiError::BadRequest(message)) => assert!(
                message.contains("refund") && message.contains("forfeit"),
                "the refusal must name the refund/forfeit path, got: {message}"
            ),
            other => panic!(
                "voiding a completed deposit on a {status} booking must be refused, got: {other:?}"
            ),
        }
        assert_eq!(
            fetch_payment_status(&pool, deposit_id).await,
            "completed",
            "a refused void must leave the {status} deposit row completed"
        );
    }

    // Un-forfeit stays a manage-gated void — the front desk is refused.
    sqlx::query("UPDATE bookings SET status = 'checked_in' WHERE id = $1")
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();
    let forfeit_id =
        insert_completed_payment(&pool, booking_id, "deposit_forfeited", d("25.00"), actor_id)
            .await;
    grant_role(&pool, actor_id, "receptionist").await;
    let desk_unforfeit =
        payments::delete_payment(&pool, actor_id, forfeit_id, Some("keyed in error")).await;
    assert!(
        matches!(desk_unforfeit, Err(ApiError::Forbidden(_))),
        "un-forfeiting without payments:manage must be refused: {desk_unforfeit:?}"
    );
    grant_role(&pool, actor_id, "manager").await;
    let unforfeit =
        payments::delete_payment(&pool, actor_id, forfeit_id, Some("keyed in error")).await;
    assert!(
        unforfeit.is_ok(),
        "a deposit_forfeited row must stay voidable by payments:manage: {unforfeit:?}"
    );

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
}

/// Pre-stay the deposit is still just money held against a reservation, so a
/// `payments:manage` caller keeps the existing void path — e.g. a deposit
/// recorded on the wrong booking before the guest arrives.
#[tokio::test]
async fn delete_completed_deposit_stays_voidable_before_check_in() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_945, 940_946, 940_947, 940_948, 940_949);
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-08-15",
            check_out: "2031-08-16",
            base_price: d("150.00"),
            subtotal: d("150.00"),
            total_amount: d("150.00"),
        },
    )
    .await;
    grant_role(&pool, actor_id, "manager").await;

    let deposit_id =
        insert_completed_payment(&pool, booking_id, "deposit", d("50.00"), actor_id).await;

    let voided =
        payments::delete_payment(&pool, actor_id, deposit_id, Some("keyed in error")).await;
    let status = fetch_payment_status(&pool, deposit_id).await;
    let void_audit = audit_log_exists(&pool, "payment_voided", deposit_id).await;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    assert!(
        voided.is_ok(),
        "a pre-stay completed deposit must stay voidable by payments:manage: {voided:?}"
    );
    assert_eq!(status, "void", "the row must be kept as void, not deleted");
    assert!(void_audit, "the void must write a payment_voided audit row");
}

/// A booking deposit assertion is reconciled against the payments ledger:
/// "collect" mints a real completed deposit payment for the delta and mirrors
/// the columns; "waive" is rejected while a deposit payment exists; lowering
/// the asserted amount below the recorded total is rejected — the recorded
/// money can only move through a refund or a payment void.
#[tokio::test]
async fn booking_deposit_assertion_records_payment_and_guards_waive() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_750, 940_751, 940_752, 940_753, 940_754);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    let update_with = |deposit_paid: Option<bool>, deposit_amount: Option<f64>| {
        hotel_app_be::models::BookingUpdateInput {
            rate_plan_id: None,
            commission_type_override: None,
            commission_value_override: None,
            commission_scope_override: None,
            deposit_paid,
            deposit_amount,
            payment_method: Some("cash".to_string()),
            ..Default::default()
        }
    };

    // Scoped tx per assertion, mirroring how the booking-update / check-in
    // callers run reconcile inside their own transaction.
    macro_rules! reconcile {
        ($input:expr) => {{
            let mut tx = pool.begin().await.unwrap();
            let result = hotel_app_be::modules::bookings::reconcile_booking_deposit_tx(
                &mut tx, booking_id, &$input, actor_id,
            )
            .await;
            if result.is_ok() {
                tx.commit().await.unwrap();
            }
            result
        }};
    }

    // Collect 200 → a real deposit payment row + mirrored columns.
    let collect = reconcile!(update_with(Some(true), Some(200.0)));
    let ledger_deposit: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0) FROM payments \
         WHERE booking_id = $1 AND payment_type = 'deposit' AND status = 'completed'",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mirror: (Option<bool>, Option<Decimal>) =
        sqlx::query_as("SELECT deposit_paid, deposit_amount FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    // A second, higher assertion tops the ledger up by the delta only.
    let topup = reconcile!(update_with(Some(true), Some(250.0)));
    let ledger_after_topup: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0) FROM payments \
         WHERE booking_id = $1 AND payment_type = 'deposit' AND status = 'completed'",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Lowering below the recorded total is refused — money can only leave via
    // refund/void.
    let shrink = reconcile!(update_with(Some(true), Some(100.0)));
    // Waive while money is recorded is refused.
    let waive = reconcile!(update_with(Some(false), Some(0.0)));
    // A bare flag echo is not an assertion — no rows, no column change.
    let echo = reconcile!(update_with(Some(true), None));

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert!(
        matches!(collect, Ok(true)),
        "collect must insert a payment row: {collect:?}"
    );
    assert_eq!(ledger_deposit, d("200.00"));
    assert_eq!(mirror.0, Some(true));
    assert_eq!(mirror.1, Some(d("200.00")));
    assert!(
        matches!(topup, Ok(true)),
        "top-up must insert the delta: {topup:?}"
    );
    assert_eq!(
        ledger_after_topup,
        d("250.00"),
        "the second assertion tops up by the delta"
    );
    assert!(
        matches!(shrink, Err(ApiError::BadRequest(_))),
        "shrinking a recorded deposit must be refused: {shrink:?}"
    );
    assert!(
        matches!(waive, Err(ApiError::BadRequest(_))),
        "waiving a recorded deposit must be refused: {waive:?}"
    );
    assert!(
        matches!(echo, Ok(false)),
        "a bare flag echo must change nothing: {echo:?}"
    );
}

/// (5) `capture_paypal_payment` -- covers every boundary reachable WITHOUT a
/// real network call to PayPal (`services::paypal_client::capture_order`):
/// a payment/booking mismatch is rejected before the gateway is ever
/// contacted; an already-`completed` payment returns success as a safe retry
/// (also without contacting the gateway); and a payment that is neither
/// pending/processing nor completed is rejected outright. The actual
/// successful-capture path (status confirmed via a real PayPal API call) is
/// NOT reachable here -- see the reported blocker.
#[tokio::test]
async fn capture_paypal_payment_boundary_checks_without_network() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_260;
    let room_type_id = 940_261;
    let room_a = 940_262;
    let room_b = 940_263;
    let guest_a = 940_264;
    let guest_b = 940_265;
    let booking_a = 940_266;
    let booking_b = 940_267;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_a, room_b],
        &[guest_a, guest_b],
        &[booking_a, booking_b],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id: room_a,
            guest_id: guest_a,
            booking_id: booking_a,
            actor_id,
            status: "pending_payment",
            check_in: "2031-06-09",
            check_out: "2031-06-10",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("100.00"),
        },
    )
    .await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id: room_b,
            guest_id: guest_b,
            booking_id: booking_b,
            actor_id,
            status: "pending_payment",
            check_in: "2031-06-11",
            check_out: "2031-06-12",
            base_price: d("100.00"),
            subtotal: d("150.00"),
            total_amount: d("150.00"),
        },
    )
    .await;

    let payment_id =
        insert_pending_payment(&pool, booking_a, "paypal", "booking", d("100.00"), actor_id).await;

    let booking_a_row = BookingRepository::find_by_id(&pool, booking_a)
        .await
        .unwrap()
        .expect("booking A must exist");
    let booking_b_row = BookingRepository::find_by_id(&pool, booking_b)
        .await
        .unwrap()
        .expect("booking B must exist");

    let mismatch =
        payments::capture_paypal_payment(&pool, &booking_b_row, "ORDER-MISMATCH", payment_id).await;
    assert!(
        matches!(mismatch, Err(ApiError::Forbidden(_))),
        "a payment that does not belong to the given booking must be rejected before contacting PayPal: {mismatch:?}"
    );

    sqlx::query("UPDATE payments SET status = 'completed' WHERE id = $1")
        .bind(payment_id)
        .execute(&pool)
        .await
        .unwrap();
    let retry = payments::capture_paypal_payment(&pool, &booking_a_row, "ORDER-RETRY", payment_id)
        .await
        .expect("re-capturing an already-completed payment must succeed as a safe retry");
    assert_eq!(retry.payment_id, payment_id);
    assert_eq!(retry.status, "completed");

    sqlx::query("UPDATE payments SET status = 'void' WHERE id = $1")
        .bind(payment_id)
        .execute(&pool)
        .await
        .unwrap();
    let unavailable =
        payments::capture_paypal_payment(&pool, &booking_a_row, "ORDER-VOID", payment_id).await;
    assert!(
        matches!(unavailable, Err(ApiError::BadRequest(_))),
        "a void payment must not be available for capture: {unavailable:?}"
    );

    cleanup(
        &pool,
        &[room_type_id],
        &[room_a, room_b],
        &[guest_a, guest_b],
        &[booking_a, booking_b],
        &[actor_id],
    )
    .await;
}

#[tokio::test]
async fn stale_unstarted_paypal_attempt_is_voided_after_ten_minutes() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_350;
    let room_type_id = 940_351;
    let room_id = 940_352;
    let guest_id = 940_353;
    let booking_id = 940_354;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending_payment",
            check_in: "2031-06-20",
            check_out: "2031-06-21",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("100.00"),
        },
    )
    .await;

    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "paypal",
        "booking",
        d("100.00"),
        actor_id,
    )
    .await;
    sqlx::query(
        "UPDATE payments SET gateway_payment_intent_id = 'PAYPAL-STALE-ORDER', \
         created_at = CURRENT_TIMESTAMP - INTERVAL '10 minutes' WHERE id = $1",
    )
    .bind(payment_id)
    .execute(&pool)
    .await
    .unwrap();
    let processing_payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "paypal",
        "booking",
        d("100.00"),
        actor_id,
    )
    .await;
    sqlx::query(
        "UPDATE payments SET gateway_payment_intent_id = 'PAYPAL-CAPTURE-IN-FLIGHT', \
         created_at = CURRENT_TIMESTAMP - INTERVAL '10 minutes', status = 'processing' WHERE id = $1",
    )
    .bind(processing_payment_id)
    .execute(&pool)
    .await
    .unwrap();

    let rejected = payments::reject_expired_paypal_attempts(&pool)
        .await
        .expect("the stale-attempt sweep should succeed");
    let payment_status = fetch_payment_status(&pool, payment_id).await;
    let processing_status = fetch_payment_status(&pool, processing_payment_id).await;
    let (booking_status, _) = fetch_booking_status(&pool, booking_id).await;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    assert_eq!(rejected, 1);
    assert_eq!(payment_status, "void");
    assert_eq!(processing_status, "processing");
    assert_eq!(booking_status, "pending_payment");
}

/// (6) `create_payment` charges the booking's `billable_total()` (decided-
/// correct total per the ledger/payment audit): `calculate_payment_summary`
/// now quotes `workflow_summary_row`'s billable total instead of a room-only
/// `base_price * nights` recalculation. This booking's fixture deliberately
/// makes the two figures disagree (500.00 billable vs. 200.00 room-only) so a
/// regression cannot pass by accident.
#[tokio::test]
async fn create_payment_should_charge_the_billable_total_not_the_room_recalculation() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_270;
    let room_type_id = 940_271;
    let room_id = 940_272;
    let guest_id = 940_273;
    let booking_id = 940_274;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "confirmed",
            check_in: "2031-06-13",
            check_out: "2031-06-15", // 2 nights
            base_price: d("100.00"),
            subtotal: d("200.00"),
            total_amount: d("500.00"),
        },
    )
    .await;

    let request = PaymentRequest {
        booking_id,
        payment_method: PaymentMethod::Card,
        amount: Some(500.0),
        transaction_reference: None,
        card_last_four: None,
        card_brand: None,
        bank_name: None,
        account_reference: None,
        notes: None,
        idempotency_key: "payment-char-completed-payment".to_string(),
    };

    let payment_result = payments::create_payment(&pool, actor_id, request).await;

    // Clean up BEFORE asserting: this test is expected to fail (that is the
    // point of `#[ignore]`ing a known bug), and an assertion panic must not
    // skip teardown and leak fixture rows on a persistent, shared database.
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    let payment =
        payment_result.expect("create_payment should succeed against a live booking fixture");
    assert_eq!(
        payment.total_amount,
        d("500.00"),
        "create_payment must charge the booking's billable_total(), not calculate_payment_summary's room-only recalculation"
    );
}

/// `approve_payment` must refuse a PayPal row because only a verified gateway
/// capture may move money and complete that booking.
#[tokio::test]
async fn approve_payment_refuses_when_capture_is_not_verified() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_280;
    let room_type_id = 940_281;
    let room_id = 940_282;
    let guest_id = 940_283;
    let booking_id = 940_284;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "pending_payment",
            check_in: "2031-06-16",
            check_out: "2031-06-17",
            base_price: d("100.00"),
            subtotal: d("100.00"),
            total_amount: d("200.00"),
        },
    )
    .await;

    // A pending PayPal payment with no evidence the gateway ever captured
    // funds -- exactly what an unverified/forged approval attempt looks like.
    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "paypal",
        "booking",
        d("200.00"),
        actor_id,
    )
    .await;

    let result = payments::approve_payment(&pool, actor_id, payment_id).await;

    // Clean up before asserting so a regression cannot leak fixtures in a
    // persistent development database.
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    // Assert on the error TYPE and MESSAGE content, not bare is_err()/Err(_):
    // a permission failure (ApiError::Forbidden) or a transaction failure
    // (ApiError::Internal/Database) would also satisfy a bare is_err() check
    // without the intended gateway-capture guard ever having fired.
    match result {
        Err(ApiError::BadRequest(msg)) => {
            let lower = msg.to_lowercase();
            assert!(
                lower.contains("captur") && lower.contains("verif"),
                "approve_payment refused approval, but not for the intended reason (expected a message about the capture not being verified): {msg:?}"
            );
        }
        other => panic!(
            "approve_payment must refuse to confirm a payment whose capture was never verified with the gateway via an ApiError::BadRequest naming the defect, got: {other:?}"
        ),
    }
}

// ---------------------------------------------------------------------------
// Whole-change review finding C1 (Critical).
//
// `transaction_id` is free-text business data, not an identity key: it carries
// only a plain index, and real data reuses receipt-book numbers across bookings
// ("Tourism Tax", "003589" -- 62 duplicate groups live today). The reference
// guard scanned `payments` GLOBALLY and compared `idempotency_fingerprint`,
// which is NULL on all 3591 rows written before this feature. `None ==
// Some(fingerprint)` is always false, so against history the guard could only
// conflict, never replay: a legitimate new payment carrying a reused reference
// became unrecordable at any amount.
//
// The guard belongs in the same scope as the identity it protects
// (`uq_payments_booking_idempotency` is per booking) and must ignore keyless
// rows, which can never satisfy the replay comparison.
// ---------------------------------------------------------------------------

/// Write a payment row shaped the way this schema looked before idempotency
/// existed: a real `transaction_id`, NULL key and NULL fingerprint.
async fn seed_legacy_referenced_payment(
    pool: &PgPool,
    booking_id: i64,
    actor_id: i64,
    amount: Decimal,
    transaction_reference: &str,
) {
    sqlx::query(
        "INSERT INTO payments (booking_id, amount, payment_method, payment_type, status, \
         transaction_id, created_by, processed_by, idempotency_key, idempotency_fingerprint) \
         VALUES ($1, $2, 'cash', 'booking', 'completed', $3, $4, $4, NULL, NULL)",
    )
    .bind(booking_id)
    .bind(amount)
    .bind(transaction_reference)
    .bind(actor_id)
    .execute(pool)
    .await
    .expect("legacy payment fixture must insert");
}

#[tokio::test]
async fn record_payment_allows_a_new_payment_reusing_a_legacy_only_reference() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_900, 940_901, 940_902, 940_903, 940_904);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    // Two historical rows sharing one receipt-book reference -- the exact shape
    // the live database carries today.
    seed_legacy_referenced_payment(&pool, booking_id, actor_id, d("10.00"), "003589").await;
    seed_legacy_referenced_payment(&pool, booking_id, actor_id, d("10.00"), "003589").await;

    let mut request = payment_request(booking_id, 120.0, "c1-new-payment-after-legacy-reuse");
    request.transaction_reference = Some("003589".to_string());
    let result = payments::record_payment(&pool, actor_id, request).await;

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    match result {
        Ok(payment) => assert_eq!(
            payment["total_amount"], "120.00",
            "the new payment must record at its own amount, not replay a legacy row"
        ),
        other => panic!(
            "a new payment reusing a reference carried only by legacy (keyless) rows must be \
             recordable -- those rows have a NULL fingerprint and can never be replayed against. \
             Got: {other:?}"
        ),
    }
}

#[tokio::test]
async fn record_payment_still_conflicts_on_same_booking_reference_reuse_with_changed_data() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_920, 940_921, 940_922, 940_923, 940_924);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    // Both keyed, same booking, same reference, DIFFERENT amount: the guard's
    // actual purpose. Narrowing its scope must not lose this.
    let mut first = payment_request(booking_id, 50.0, "c1-guard-retained-first");
    first.transaction_reference = Some("RCPT-9001".to_string());
    let first_result = payments::record_payment(&pool, actor_id, first).await;

    let mut second = payment_request(booking_id, 75.0, "c1-guard-retained-second");
    second.transaction_reference = Some("RCPT-9001".to_string());
    let second_result = payments::record_payment(&pool, actor_id, second).await;

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert!(
        first_result.is_ok(),
        "first payment must record: {first_result:?}"
    );
    match second_result {
        Err(ApiError::Conflict(msg)) => assert!(
            msg.to_lowercase().contains("reference"),
            "the conflict must name the transaction reference, got: {msg:?}"
        ),
        other => panic!(
            "reusing a reference on the SAME booking with different payment data must still \
             conflict, got: {other:?}"
        ),
    }
}

/// Editing a payment onto a reference that only pre-idempotency rows carry must
/// be allowed. The edit-path guard used to scan every row regardless of
/// fingerprint, so the 707 free-text labels reception has typed over the years
/// ("Tourism Tax", "003589") made those references permanently unusable on an
/// edit — while the create path had already carved legacy rows out.
///
/// The second half proves the guard still bites: a reference owned by a KEYED
/// payment on another booking is still refused, because one inbound payment
/// must not be credited to two bookings.
#[tokio::test]
async fn update_payment_reference_ignores_legacy_rows_but_still_guards_keyed_owners() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let actor_id = 940_930;
    let subject = (940_931, 940_932, 940_933, 940_934);
    let owner = (940_935, 940_936, 940_937, 940_938);
    seed_pending_booking_pair(&pool, actor_id, subject, owner).await;

    // A pre-idempotency row holding the reference: NULL fingerprint, so it can
    // never be replayed against and must not block anything.
    seed_legacy_referenced_payment(&pool, owner.3, actor_id, d("10.00"), "003590").await;

    // The payment being edited, and a keyed payment on the other booking that
    // legitimately owns "PAY-KEYED-940930".
    let subject_payment = payments::record_payment(
        &pool,
        actor_id,
        payment_request(subject.3, 100.0, "payment-char-940934-subject"),
    )
    .await
    .expect("the payment under edit must record");
    let subject_payment_id = subject_payment["id"].as_i64().unwrap();

    let mut keyed_owner = payment_request(owner.3, 100.0, "payment-char-940938-keyed-owner");
    keyed_owner.transaction_reference = Some("PAY-KEYED-940930".to_string());
    payments::record_payment(&pool, actor_id, keyed_owner)
        .await
        .expect("the keyed reference owner must record");

    let onto_legacy = payments::update_payment(
        &pool,
        actor_id,
        subject_payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: None,
            transaction_reference: Some("003590".to_string()),
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;

    let onto_keyed = payments::update_payment(
        &pool,
        actor_id,
        subject_payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: None,
            transaction_reference: Some("PAY-KEYED-940930".to_string()),
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;

    cleanup_booking_pair(&pool, actor_id, subject, owner).await;

    assert!(
        onto_legacy.is_ok(),
        "a reference carried only by keyless legacy rows must be editable onto a payment: \
         {onto_legacy:?}"
    );
    assert!(
        matches!(onto_keyed, Err(ApiError::Conflict(_))),
        "a reference already owned by a keyed payment on another booking must still conflict: \
         {onto_keyed:?}"
    );
    if let Err(ApiError::Conflict(message)) = onto_keyed {
        assert!(
            message.contains("already recorded on booking"),
            "the conflict must name the booking that owns the reference so reception can act \
             on it, got: {message}"
        );
    }
}

/// Reverting a voided deposit flips the newest voided row back to completed
/// and re-hangs the mirror — the cancel/revert pair round-trips without
/// touching settled payments. Works on checked-out stays too, and errors
/// when nothing voided exists.
#[tokio::test]
async fn revert_deposit_void_restores_the_newest_voided_row() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_970, 940_971, 940_972, 940_973, 940_974);
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;
    ensure_admin_actor(&pool, actor_id).await;
    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id,
            status: "checked_in",
            check_in: "2031-08-10",
            check_out: "2031-08-12",
            base_price: d("150.00"),
            subtotal: d("300.00"),
            total_amount: d("300.00"),
        },
    )
    .await;

    let older = insert_completed_payment(&pool, booking_id, "deposit", d("50.00"), actor_id).await;
    let newer = insert_completed_payment(&pool, booking_id, "deposit", d("25.00"), actor_id).await;
    for id in [older, newer] {
        sqlx::query("UPDATE payments SET status = 'void' WHERE id = $1")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }

    let first = payments::revert_deposit_void(
        &pool,
        actor_id,
        booking_id,
        Some("guest did pay the deposit"),
    )
    .await;
    let first_id = first
        .as_ref()
        .ok()
        .and_then(|v| v["reverted_payment_id"].as_i64());
    let mirror_first: (bool, Option<Decimal>) = sqlx::query_as(
        "SELECT COALESCE(deposit_paid, false), deposit_amount FROM bookings WHERE id = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let second = payments::revert_deposit_void(
        &pool,
        actor_id,
        booking_id,
        Some("guest did pay the deposit"),
    )
    .await;
    let second_id = second
        .as_ref()
        .ok()
        .and_then(|v| v["reverted_payment_id"].as_i64());
    let mirror_second: Option<Decimal> =
        sqlx::query_scalar("SELECT deposit_amount FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    // A checked-out stay can still be corrected.
    sqlx::query("UPDATE bookings SET status = 'checked_out' WHERE id = $1")
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE payments SET status = 'void' WHERE id = $1")
        .bind(newer)
        .execute(&pool)
        .await
        .unwrap();
    let on_checked_out = payments::revert_deposit_void(
        &pool,
        actor_id,
        booking_id,
        Some("guest did pay the deposit"),
    )
    .await;

    let drained = payments::revert_deposit_void(
        &pool,
        actor_id,
        booking_id,
        Some("guest did pay the deposit"),
    )
    .await;
    let audit = audit_log_exists(&pool, "deposit_void_reverted", newer).await;

    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[actor_id],
    )
    .await;

    assert_eq!(
        first_id,
        Some(newer),
        "the newest voided row restores first: {first:?}"
    );
    assert!(
        mirror_first.0 && mirror_first.1 == Some(d("25.00")),
        "the mirror must re-hang at the restored amount: {mirror_first:?}"
    );
    assert_eq!(
        second_id,
        Some(older),
        "the next call restores the older row: {second:?}"
    );
    assert_eq!(mirror_second, Some(d("75.00")));
    assert!(
        on_checked_out.is_ok(),
        "revert must work on checked-out stays: {on_checked_out:?}"
    );
    assert!(
        matches!(drained, Err(ApiError::BadRequest(_))),
        "reverting with nothing voided must fail: {drained:?}"
    );
    assert!(
        audit,
        "the revert must write a deposit_void_reverted audit row"
    );
}

/// Journal lines for one fixture booking on one business date.
async fn booking_journal_lines(
    pool: &PgPool,
    day: chrono::NaiveDate,
    booking_id: i64,
) -> Vec<(String, Decimal, Decimal, Option<String>)> {
    let booking_number = format!("BK-PAY-{booking_id}");
    hotel_app_be::modules::night_audit::repository::generate_journal_sections(pool, day, false)
        .await
        .into_iter()
        .flat_map(|section| section.entries)
        .filter(|entry| entry.booking_number == booking_number)
        .map(|entry| {
            (
                entry.entry_type,
                entry.debit,
                entry.credit,
                entry.description,
            )
        })
        .collect()
}

/// Mark `day` as closed by the night audit; returns the run id when this test
/// inserted it (so only that row is cleaned up afterwards).
async fn close_night_audit_day(pool: &PgPool, day: &str) -> Option<i64> {
    sqlx::query_scalar(
        "INSERT INTO night_audit_runs (audit_date, status) VALUES ($1::date, 'completed') \
         ON CONFLICT (audit_date) DO NOTHING RETURNING id",
    )
    .bind(day)
    .fetch_optional(pool)
    .await
    .unwrap()
}

async fn reopen_night_audit_day(pool: &PgPool, run_id: Option<i64>) {
    if let Some(run_id) = run_id {
        sqlx::query("DELETE FROM night_audit_runs WHERE id = $1")
            .bind(run_id)
            .execute(pool)
            .await
            .unwrap();
    }
}

/// A void (and a refund revert / deposit restore) must carry a staff reason:
/// missing or too-short reasons are refused and leave the row untouched; a
/// valid one is trimmed, stored on the row with the actor and time, and
/// copied into the `payment_voided` audit row written in the same
/// transaction. A refund needs a note too.
#[tokio::test]
async fn void_requires_a_reason_and_records_it_on_the_row_and_audit() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (941_910, 941_911, 941_912, 941_913, 941_914);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    grant_role(&pool, actor_id, "manager").await;
    let original = payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 100.0, "payment-char-941914-original"),
    )
    .await
    .unwrap();
    let payment_id = original["id"].as_i64().unwrap();

    let missing = payments::delete_payment(&pool, actor_id, payment_id, None).await;
    let blank = payments::delete_payment(&pool, actor_id, payment_id, Some("   ")).await;
    let too_short = payments::delete_payment(&pool, actor_id, payment_id, Some(" ab ")).await;
    let status_after_refusals = fetch_payment_status(&pool, payment_id).await;
    let refusal_audit = audit_log_exists(&pool, "payment_voided", payment_id).await;

    let voided =
        payments::delete_payment(&pool, actor_id, payment_id, Some("  Payment keyed twice  "))
            .await;
    let row: (String, Option<String>, Option<i64>, bool) = sqlx::query_as(
        "SELECT status, void_reason, voided_by, voided_at IS NOT NULL FROM payments WHERE id = $1",
    )
    .bind(payment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let audit_reason: Option<String> = sqlx::query_scalar(
        "SELECT details->>'reason' FROM audit_logs \
         WHERE action = 'payment_voided' AND resource_type = 'payment' AND resource_id = $1 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(payment_id)
    .fetch_optional(&pool)
    .await
    .unwrap()
    .flatten();
    let entries = PaymentRepository::list_payment_entries(&pool, booking_id)
        .await
        .unwrap();
    let listed = entries.iter().find(|entry| entry.id == payment_id).cloned();

    // Refund + revert reasons.
    insert_completed_payment(&pool, booking_id, "deposit", d("50.00"), actor_id).await;
    let refund_without_note = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 50.0}),
    )
    .await;
    let refund = payments::refund_deposit(
        &pool,
        actor_id,
        booking_id,
        serde_json::json!({"payment_method": "cash", "amount": 50.0, "note": "keycard returned"}),
    )
    .await;
    let revert_without_reason =
        payments::revert_deposit_refund(&pool, actor_id, booking_id, None).await;
    let revert = payments::revert_deposit_refund(
        &pool,
        actor_id,
        booking_id,
        Some("Refund keyed on the wrong booking"),
    )
    .await;

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    for (label, result) in [
        ("missing", &missing),
        ("blank", &blank),
        ("too short", &too_short),
    ] {
        assert!(
            matches!(result, Err(ApiError::BadRequest(_))),
            "a {label} void reason must be refused: {result:?}"
        );
    }
    assert_eq!(
        status_after_refusals, "completed",
        "a refused void must not touch the row"
    );
    assert!(!refusal_audit, "a refused void must not write an audit row");
    assert!(
        voided.is_ok(),
        "a manager void with a reason must succeed: {voided:?}"
    );
    assert_eq!(row.0, "void");
    assert_eq!(
        row.1.as_deref(),
        Some("Payment keyed twice"),
        "the reason is stored trimmed"
    );
    assert_eq!(row.2, Some(actor_id), "the void names its actor");
    assert!(row.3, "the void is timestamped");
    assert_eq!(
        audit_reason.as_deref(),
        Some("Payment keyed twice"),
        "the audit row carries the reason"
    );
    let listed = listed.expect("the voided row stays listed on the folio");
    assert_eq!(listed.void_reason.as_deref(), Some("Payment keyed twice"));
    assert!(listed.voided_at.is_some());
    assert_eq!(listed.voided_by_name.as_deref(), Some("Payment Test Actor"));

    assert!(
        matches!(refund_without_note, Err(ApiError::BadRequest(_))),
        "a refund without a note must be refused: {refund_without_note:?}"
    );
    assert!(
        refund.is_ok(),
        "a refund with a note must succeed: {refund:?}"
    );
    assert!(
        matches!(revert_without_reason, Err(ApiError::BadRequest(_))),
        "a refund revert without a reason must be refused: {revert_without_reason:?}"
    );
    assert!(
        revert.is_ok(),
        "a refund revert with a reason must succeed: {revert:?}"
    );
}

/// Voiding a payment whose business day the night audit already closed must
/// not move that day's figures: the original journal line stays on the
/// closed day and a reversing line (same account, opposite side) posts on
/// the first open business date. Restoring a deposit cancelled that way is
/// refused — it would rewrite a closed day.
#[tokio::test]
async fn void_on_a_closed_night_audit_day_posts_a_reversal_instead() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (941_920, 941_921, 941_922, 941_923, 941_924);
    let closed_day = chrono::NaiveDate::from_ymd_opt(2020, 1, 15).unwrap();
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    grant_role(&pool, actor_id, "manager").await;
    let original = payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 100.0, "payment-char-941924-original"),
    )
    .await
    .unwrap();
    let payment_id = original["id"].as_i64().unwrap();
    let deposit_id =
        insert_completed_payment(&pool, booking_id, "deposit", d("40.00"), actor_id).await;
    // Midday UTC is the same calendar date in every hotel timezone we ship.
    sqlx::query("UPDATE payments SET created_at = '2020-01-15 04:00:00+00' WHERE id = ANY($1)")
        .bind(vec![payment_id, deposit_id])
        .execute(&pool)
        .await
        .unwrap();
    let run_id = close_night_audit_day(&pool, "2020-01-15").await;

    let closed_before = booking_journal_lines(&pool, closed_day, booking_id).await;
    let voided =
        payments::delete_payment(&pool, actor_id, payment_id, Some("Payment keyed twice")).await;
    let closed_after = booking_journal_lines(&pool, closed_day, booking_id).await;
    let reversal_date: Option<chrono::NaiveDate> =
        sqlx::query_scalar("SELECT void_reversal_date FROM payments WHERE id = $1")
            .bind(payment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let reversal_lines = match reversal_date {
        Some(day) => booking_journal_lines(&pool, day, booking_id).await,
        None => Vec::new(),
    };

    let deposit_void =
        payments::delete_payment(&pool, actor_id, deposit_id, Some("Deposit never taken")).await;
    // While the reversal's own day is still open, restoring only removes
    // that open-day reversal — the closed day keeps its original line — so
    // it is allowed. Once the night audit closes the reversal day too, a
    // restore would rewrite a closed day and is refused.
    let deposit_reversal_date: Option<chrono::NaiveDate> =
        sqlx::query_scalar("SELECT void_reversal_date FROM payments WHERE id = $1")
            .bind(deposit_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let reversal_run_id = match deposit_reversal_date {
        Some(day) => close_night_audit_day(&pool, &day.to_string()).await,
        None => None,
    };
    let restore = payments::revert_deposit_void(
        &pool,
        actor_id,
        booking_id,
        Some("Guest did pay the deposit"),
    )
    .await;
    let deposit_status = fetch_payment_status(&pool, deposit_id).await;

    reopen_night_audit_day(&pool, reversal_run_id).await;
    let reopen_restore = payments::revert_deposit_void(
        &pool,
        actor_id,
        booking_id,
        Some("Guest did pay the deposit"),
    )
    .await;
    let closed_after_restore = booking_journal_lines(&pool, closed_day, booking_id).await;
    reopen_night_audit_day(&pool, run_id).await;
    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert!(voided.is_ok(), "the void must succeed: {voided:?}");
    assert!(
        reopen_restore.is_ok(),
        "with the reversal day still open the restore is allowed: {reopen_restore:?}"
    );
    assert_eq!(
        closed_after_restore, closed_before,
        "restoring the deposit leaves the closed day as it was"
    );
    assert!(
        closed_before.iter().any(|line| line.1 == d("100.00")),
        "the closed day must carry the payment line: {closed_before:?}"
    );
    assert_eq!(
        closed_before, closed_after,
        "a void must not change a closed day's journal"
    );
    let reversal_date = reversal_date.expect("a closed-day void records its reversal date");
    assert!(
        reversal_date > closed_day,
        "the reversal posts on an open day"
    );
    let original_line = closed_before
        .iter()
        .find(|line| line.1 == d("100.00"))
        .unwrap();
    let reversal = reversal_lines
        .iter()
        .find(|line| {
            line.3
                .as_deref()
                .is_some_and(|desc| desc == "Void of 2020-01-15 entry: Payment keyed twice")
        })
        .unwrap_or_else(|| panic!("a reversal line must post: {reversal_lines:?}"));
    assert_eq!(
        reversal.0, original_line.0,
        "the reversal hits the same account"
    );
    assert_eq!(reversal.1, Decimal::ZERO);
    assert_eq!(
        reversal.2,
        d("100.00"),
        "the reversal credits the original debit"
    );

    assert!(
        deposit_void.is_ok(),
        "the deposit void must succeed: {deposit_void:?}"
    );
    match restore {
        Err(ApiError::BadRequest(message)) => assert!(
            message.contains("night audit"),
            "the refusal must explain the closed day, got: {message}"
        ),
        other => panic!("restoring a closed-day deposit void must be refused, got: {other:?}"),
    }
    assert_eq!(
        deposit_status, "void",
        "a refused restore leaves the row void"
    );
}

/// A receptionist (payments:approve since patch 0020, no payments:manage)
/// approves a guest's bank-transfer claim: the payment is stamped with the
/// approver and time, the payment_approved audit row names them, and the
/// booking folio lists "approved by" with the approver's full name.
#[tokio::test]
async fn receptionist_approval_is_stamped_and_listed_on_the_folio() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (941_930, 941_931, 941_932, 941_933, 941_934);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    grant_role(&pool, actor_id, "receptionist").await;
    let payment_id = insert_pending_payment(
        &pool,
        booking_id,
        "bank_transfer",
        "booking",
        d("300.00"),
        actor_id,
    )
    .await;

    let approved = payments::approve_payment(&pool, actor_id, payment_id).await;
    let stamp: (String, Option<i64>, bool) = sqlx::query_as(
        "SELECT status, processed_by, processed_at IS NOT NULL FROM payments WHERE id = $1",
    )
    .bind(payment_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let audit_actor: Option<i64> = sqlx::query_scalar(
        "SELECT user_id FROM audit_logs WHERE action = 'payment_approved' \
         AND resource_type = 'payment' AND resource_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(payment_id)
    .fetch_optional(&pool)
    .await
    .unwrap()
    .flatten();
    let listed = PaymentRepository::list_payment_entries(&pool, booking_id)
        .await
        .unwrap()
        .into_iter()
        .find(|entry| entry.id == payment_id);

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert!(
        approved.is_ok(),
        "a receptionist approval must succeed: {approved:?}"
    );
    assert_eq!(stamp.0, "completed");
    assert_eq!(stamp.1, Some(actor_id), "processed_by names the approver");
    assert!(stamp.2, "processed_at is stamped");
    assert_eq!(
        audit_actor,
        Some(actor_id),
        "the audit row names the approver"
    );
    let listed = listed.expect("the approved payment is on the folio");
    assert_eq!(
        listed.approved_by_name.as_deref(),
        Some("Payment Test Actor")
    );
    assert!(listed.approved_at.is_some());
}

/// The read-only void preview reports what the void itself will do: an open
/// day needs no reversal; once the night audit closes the payment's day the
/// preview names the closed date and the reversal date, and that is exactly
/// the date the real void then records. The preview itself changes nothing.
#[tokio::test]
async fn void_preview_matches_the_reversal_the_void_posts() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (941_930, 941_931, 941_932, 941_933, 941_934);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    grant_role(&pool, actor_id, "manager").await;
    let original = payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 100.0, "payment-char-941934-original"),
    )
    .await
    .unwrap();
    let payment_id = original["id"].as_i64().unwrap();
    sqlx::query("UPDATE payments SET created_at = '2020-02-15 04:00:00+00' WHERE id = $1")
        .bind(payment_id)
        .execute(&pool)
        .await
        .unwrap();

    let open_preview = payments::void_preview(&pool, payment_id).await;
    let run_id = close_night_audit_day(&pool, "2020-02-15").await;
    let closed_preview = payments::void_preview(&pool, payment_id).await;
    let status_after_preview = fetch_payment_status(&pool, payment_id).await;
    let voided =
        payments::delete_payment(&pool, actor_id, payment_id, Some("Payment keyed twice")).await;
    let stored: Option<chrono::NaiveDate> =
        sqlx::query_scalar("SELECT void_reversal_date FROM payments WHERE id = $1")
            .bind(payment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let missing = payments::void_preview(&pool, -1).await;

    reopen_night_audit_day(&pool, run_id).await;
    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    let day = chrono::NaiveDate::from_ymd_opt(2020, 2, 15).unwrap();
    let open_preview = open_preview.unwrap();
    assert_eq!(open_preview.original_business_date, day);
    // Other tests or real data may have closed later days; only assert the
    // open case when nothing at or after this date is closed.
    if open_preview
        .last_closed_audit_date
        .is_none_or(|closed| closed < day)
    {
        assert!(!open_preview.day_closed);
        assert_eq!(open_preview.reversal_date, None);
    }
    let closed_preview = closed_preview.unwrap();
    assert!(closed_preview.day_closed, "{closed_preview:?}");
    assert_eq!(closed_preview.original_business_date, day);
    let reversal = closed_preview
        .reversal_date
        .expect("closed day has a reversal date");
    assert!(reversal > day);
    assert_eq!(
        status_after_preview, "completed",
        "the preview is read-only"
    );
    assert!(voided.is_ok(), "{voided:?}");
    assert_eq!(stored, Some(reversal), "preview and void agree");
    assert!(matches!(missing, Err(ApiError::NotFound(_))), "{missing:?}");
}

#[tokio::test]
async fn group_desk_ref_edit_and_two_row_refund_repay_invoice_sync() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_a, room_b, guest_id) =
        (941_940, 941_941, 941_942, 941_943, 941_944);
    let (group_id, booking_a, booking_b) = (941_945, 941_946, 941_947);
    let solo_booking = 941_948;

    sqlx::query("DELETE FROM payments WHERE booking_id IN ($1, $2, $3)")
        .bind(booking_a)
        .bind(booking_b)
        .bind(solo_booking)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM invoices WHERE booking_id IN ($1, $2, $3)")
        .bind(booking_a)
        .bind(booking_b)
        .bind(solo_booking)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM bookings WHERE id IN ($1, $2, $3)")
        .bind(booking_a)
        .bind(booking_b)
        .bind(solo_booking)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM booking_groups WHERE id = $1")
        .bind(group_id)
        .execute(&pool)
        .await
        .unwrap();

    seed_room_type(&pool, room_type_id, d("200.00")).await;
    seed_room(&pool, room_a, room_type_id).await;
    seed_room(&pool, room_b, room_type_id).await;
    seed_guest(&pool, guest_id).await;
    sqlx::query(
        "INSERT INTO users (id, username, email, user_type, is_active, is_verified) \
         OVERRIDING SYSTEM VALUE VALUES \
         ($1, 'pay_char_group_actor', 'pay-char-grp@hotel.local', 'staff', true, true) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(actor_id)
    .execute(&pool)
    .await
    .unwrap();
    grant_role(&pool, actor_id, "manager").await;

    sqlx::query(
        "INSERT INTO booking_groups (id, group_number, guest_id, check_in_date, check_out_date, \
         room_count, total_amount, status, payment_status, created_by) \
         OVERRIDING SYSTEM VALUE VALUES \
         ($1, 'GRP-PAY-941945', $2, '2026-10-10', '2026-10-11', 2, 400.00, 'active', 'unpaid', $3)",
    )
    .bind(group_id)
    .bind(guest_id)
    .bind(actor_id)
    .execute(&pool)
    .await
    .unwrap();

    for (bk_id, room_id, num, grp, ci, co) in [
        (
            booking_a,
            room_a,
            "BK-PAY-941946",
            Some(group_id),
            "2026-10-10",
            "2026-10-11",
        ),
        (
            booking_b,
            room_b,
            "BK-PAY-941947",
            Some(group_id),
            "2026-10-10",
            "2026-10-11",
        ),
        (
            solo_booking,
            room_a,
            "BK-PAY-941948",
            None,
            "2026-10-12",
            "2026-10-13",
        ),
    ] {
        sqlx::query(
            "INSERT INTO bookings (id, booking_number, guest_id, guest_name, guest_email, \
             room_id, check_in_date, check_out_date, adults, room_rate, \
             subtotal, total_amount, status, payment_status, created_by, booking_group_id) \
             OVERRIDING SYSTEM VALUE VALUES \
             ($1, $2, $3, 'Payment Group Guest', 'pay-char-grp@hotel.local', \
              $4, $7::date, $8::date, 1, 200.00, \
              200.00, 200.00, 'pending_payment', 'unpaid', $5, $6)",
        )
        .bind(bk_id)
        .bind(num)
        .bind(guest_id)
        .bind(room_id)
        .bind(actor_id)
        .bind(grp)
        .bind(ci)
        .bind(co)
        .execute(&pool)
        .await
        .unwrap();
    }

    // 1. Record a shared-reference group desk payment, then edit room A keeping sibling ref.
    let grp_res = payments::record_group_desk_payment(
        &pool,
        actor_id,
        group_id,
        "cash",
        Some("GRP-DESK-941945"),
        Some("Initial desk collection"),
    )
    .await
    .expect("group desk payment must succeed");
    let first_pid = grp_res.payment_ids[0];

    let updated = payments::update_payment(
        &pool,
        actor_id,
        first_pid,
        UpdatePaymentRequest {
            amount: None,
            payment_method: None,
            transaction_reference: Some("GRP-DESK-941945".to_string()),
            notes: Some("Updated note without hitting sibling 409".to_string()),
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;
    assert!(
        updated.is_ok(),
        "editing one room of a group desk payment keeping shared reference must succeed: {updated:?}"
    );

    // 2. Two-row refund -> reactivate -> invoice settlement sync -> re-pay -> void invoice sync.
    let p1 = payments::record_payment(
        &pool,
        actor_id,
        payment_request(solo_booking, 200.0, "pay-char-941948-first"),
    )
    .await
    .expect("initial solo payment");
    let p1_id = p1["id"].as_i64().unwrap();

    sqlx::query(
        "INSERT INTO invoices (invoice_number, booking_id, bill_to_guest_id, billing_name, subtotal, total_amount, paid_amount, line_items, status) \
         VALUES ('INV-941948', $1, $2, 'Payment Group Guest', 200.00, 200.00, 200.00, '[]'::jsonb, 'paid')",
    )
    .bind(solo_booking)
    .bind(guest_id)
    .execute(&pool)
    .await
    .unwrap();

    // Two-row room charge refund (original marked 'refunded', offsetting refund row inserted).
    sqlx::query("UPDATE payments SET status = 'refunded' WHERE id = $1")
        .bind(p1_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status, notes, created_by, idempotency_key) \
         VALUES (gen_uuidv7(), $1, 200.00, 'cash', 'refund', 'refunded', 'Room charge refunded when the group was cancelled', $2, 'pay-char-941948-refund')",
    )
    .bind(solo_booking)
    .bind(actor_id)
    .execute(&pool)
    .await
    .unwrap();

    let summary_after_two_row_refund = PaymentRepository::workflow_summary_row(&pool, solo_booking)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        summary_after_two_row_refund.net_room_paid(),
        Decimal::ZERO,
        "two-row room refund must net to 0.00 without double-deducting"
    );

    // Re-pay 200.00 -> must succeed, mark paid, and update materialized invoice.
    let p2 = payments::record_payment(
        &pool,
        actor_id,
        payment_request(solo_booking, 200.0, "pay-char-941948-repay"),
    )
    .await
    .expect("re-paying after two-row refund must not fail or double count");
    let p2_id = p2["id"].as_i64().unwrap();

    let summary_after_repay = PaymentRepository::workflow_summary_row(&pool, solo_booking)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(summary_after_repay.net_room_paid(), d("200.00"));
    assert_eq!(summary_after_repay.payment_status, "paid");

    // Over-payment after re-pay must be rejected.
    let overpay = payments::record_payment(
        &pool,
        actor_id,
        payment_request(solo_booking, 10.0, "pay-char-941948-overpay"),
    )
    .await;
    assert!(
        matches!(overpay, Err(ApiError::BadRequest(_))),
        "overpayment after two-row refund repay must be rejected: {overpay:?}"
    );

    // Void p2 -> materialized invoice must immediately drop paid_amount to 0.00.
    payments::delete_payment(
        &pool,
        actor_id,
        p2_id,
        Some("Void repay to verify invoice sync"),
    )
    .await
    .expect("voiding repay must succeed");
    let (inv_paid, inv_status): (Decimal, String) =
        sqlx::query_as("SELECT paid_amount, status FROM invoices WHERE booking_id = $1")
            .bind(solo_booking)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        inv_paid,
        Decimal::ZERO,
        "voiding payment must resync invoice paid_amount"
    );
    assert_ne!(inv_status, "paid");

    sqlx::query("DELETE FROM payments WHERE booking_id IN ($1, $2, $3)")
        .bind(booking_a)
        .bind(booking_b)
        .bind(solo_booking)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM invoices WHERE booking_id IN ($1, $2, $3)")
        .bind(booking_a)
        .bind(booking_b)
        .bind(solo_booking)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM bookings WHERE id IN ($1, $2, $3)")
        .bind(booking_a)
        .bind(booking_b)
        .bind(solo_booking)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM booking_groups WHERE id = $1")
        .bind(group_id)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn adjust_payment_date_validates_credentials_notes_eligibility_and_closed_audit_days() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (941_950, 941_951, 941_952, 941_953, 941_954);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    grant_role(&pool, actor_id, "manager").await;

    let actor_username = format!("pay_test_actor_{actor_id}");
    let password_plain = "MgrAdjust-Passw0rd!";
    let password_hash = hotel_app_be::AuthService::hash_password(password_plain)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET password_hash = $2, is_locked = false WHERE id = $1")
        .bind(actor_id)
        .bind(&password_hash)
        .execute(&pool)
        .await
        .unwrap();

    // Record a bill payment and a deposit, then mark the booking checked_out.
    let bill = payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 300.0, "pay-char-941954-bill"),
    )
    .await
    .unwrap();
    let bill_id = bill["id"].as_i64().unwrap();

    let mut dep_req = payment_request(booking_id, 50.0, "pay-char-941954-deposit");
    dep_req.payment_type = Some("deposit".to_string());
    let deposit = payments::record_payment(&pool, actor_id, dep_req)
        .await
        .unwrap();
    let deposit_id = deposit["id"].as_i64().unwrap();

    sqlx::query("UPDATE bookings SET status = 'checked_out' WHERE id = $1")
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();

    sqlx::query("UPDATE payments SET created_at = '2020-03-16 04:00:00+00' WHERE id = $1")
        .bind(bill_id)
        .execute(&pool)
        .await
        .unwrap();

    // Short notes -> 400 BadRequest (validated before credentials).
    let short_notes = payments::adjust_payment_date(
        &pool,
        actor_id,
        &actor_username,
        bill_id,
        AdjustPaymentDateRequest {
            payment_date: "2020-03-15".to_string(),
            notes: "ab".to_string(),
            password: "wrong".to_string(),
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(short_notes, Err(ApiError::BadRequest(_))),
        "expected BadRequest for short notes: {short_notes:?}"
    );

    // Wrong password -> 401 Unauthorized + payment_date_adjust_denied audit row.
    let wrong_pw = payments::adjust_payment_date(
        &pool,
        actor_id,
        &actor_username,
        bill_id,
        AdjustPaymentDateRequest {
            payment_date: "2020-03-15".to_string(),
            notes: "Wrong password check".to_string(),
            password: "not-the-password".to_string(),
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(wrong_pw, Err(ApiError::Unauthorized(_))),
        "expected Unauthorized for wrong password: {wrong_pw:?}"
    );
    let denied_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs \
         WHERE resource_type = 'payment' AND resource_id = $1 \
           AND action = 'payment_date_adjust_denied'",
    )
    .bind(bill_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(denied_count, 1);

    // Future date -> 400 BadRequest.
    let future_date = (hotel_app_be::core::db::hotel_today(&pool).await.unwrap()
        + chrono::Duration::days(1))
    .format("%Y-%m-%d")
    .to_string();
    let future_res = payments::adjust_payment_date(
        &pool,
        actor_id,
        &actor_username,
        bill_id,
        AdjustPaymentDateRequest {
            payment_date: future_date,
            notes: "Future date check".to_string(),
            password: password_plain.to_string(),
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(future_res, Err(ApiError::BadRequest(_))),
        "expected BadRequest for future date: {future_res:?}"
    );

    // Same-day no-op -> 400 BadRequest.
    let current_day: String = sqlx::query_scalar(
        "WITH tz AS (SELECT COALESCE(NULLIF(TRIM((SELECT value FROM system_settings WHERE key = 'timezone')), ''), 'UTC') AS zone) \
         SELECT (p.created_at AT TIME ZONE tz.zone)::date::text FROM payments p CROSS JOIN tz WHERE p.id = $1",
    )
    .bind(bill_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let noop_res = payments::adjust_payment_date(
        &pool,
        actor_id,
        &actor_username,
        bill_id,
        AdjustPaymentDateRequest {
            payment_date: current_day.clone(),
            notes: "Same day no-op".to_string(),
            password: password_plain.to_string(),
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(noop_res, Err(ApiError::BadRequest(_))),
        "expected BadRequest for same date: {noop_res:?}"
    );

    // Deposit row -> 400 BadRequest.
    let deposit_res = payments::adjust_payment_date(
        &pool,
        actor_id,
        &actor_username,
        deposit_id,
        AdjustPaymentDateRequest {
            payment_date: "2020-03-15".to_string(),
            notes: "Cannot adjust deposit".to_string(),
            password: password_plain.to_string(),
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(deposit_res, Err(ApiError::BadRequest(_))),
        "expected BadRequest for deposit payment: {deposit_res:?}"
    );

    // Close Night Audit for 2020-03-15, then move 2020-03-16 -> 2020-03-15 (into closed day)
    // on the checked-out booking.
    let run_id = close_night_audit_day(&pool, "2020-03-15").await;
    let moved_in = payments::adjust_payment_date(
        &pool,
        actor_id,
        &actor_username,
        bill_id,
        AdjustPaymentDateRequest {
            payment_date: "2020-03-15".to_string(),
            notes: "Card batch settled on Mar 15".to_string(),
            password: password_plain.to_string(),
            totp_code: None,
        },
    )
    .await
    .expect("manager must be able to move checked-out payment into closed audit day");

    assert_eq!(moved_in["payment_date"], "2020-03-15");
    assert_eq!(moved_in["date_adjusted_from"], current_day);
    assert_eq!(moved_in["date_adjusted_by_name"], "Payment Test Actor");
    assert_eq!(
        moved_in["date_adjusted_notes"],
        "Card batch settled on Mar 15"
    );

    let entries = PaymentRepository::list_payment_entries(&pool, booking_id)
        .await
        .unwrap();
    let adjusted_entry = entries.into_iter().find(|e| e.id == bill_id).unwrap();
    assert_eq!(adjusted_entry.payment_date.as_deref(), Some("2020-03-15"));
    assert_eq!(
        adjusted_entry.date_adjusted_from.as_deref(),
        Some(current_day.as_str())
    );
    assert_eq!(
        adjusted_entry.date_adjusted_by_name.as_deref(),
        Some("Payment Test Actor")
    );
    assert_eq!(
        adjusted_entry.date_adjusted_notes.as_deref(),
        Some("Card batch settled on Mar 15")
    );

    let audit_details: serde_json::Value = sqlx::query_scalar(
        "SELECT details FROM audit_logs \
         WHERE resource_type = 'payment' AND resource_id = $1 AND action = 'payment_date_adjusted' \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(bill_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit_details["previous_date"], current_day);
    assert_eq!(audit_details["new_date"], "2020-03-15");
    assert_eq!(audit_details["notes"], "Card batch settled on Mar 15");
    assert_eq!(audit_details["moved_to_closed_audit_day"], true);

    // Move OUT of the closed Night Audit day (2020-03-15 -> 2020-03-16).
    let moved_out = payments::adjust_payment_date(
        &pool,
        actor_id,
        &actor_username,
        bill_id,
        AdjustPaymentDateRequest {
            payment_date: "2020-03-16".to_string(),
            notes: "Moved back out of closed day".to_string(),
            password: password_plain.to_string(),
            totp_code: None,
        },
    )
    .await
    .expect("manager must be able to move payment out of closed audit day");
    assert_eq!(moved_out["payment_date"], "2020-03-16");
    let moved_out_audit: serde_json::Value = sqlx::query_scalar(
        "SELECT details FROM audit_logs \
         WHERE resource_type = 'payment' AND resource_id = $1 AND action = 'payment_date_adjusted' \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(bill_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(moved_out_audit["moved_from_closed_audit_day"], true);

    // Voided payment -> 400 BadRequest.
    payments::delete_payment(&pool, actor_id, bill_id, Some("Void for eligibility test"))
        .await
        .unwrap();
    let voided_res = payments::adjust_payment_date(
        &pool,
        actor_id,
        &actor_username,
        bill_id,
        AdjustPaymentDateRequest {
            payment_date: "2020-03-15".to_string(),
            notes: "Cannot adjust voided".to_string(),
            password: password_plain.to_string(),
            totp_code: None,
        },
    )
    .await;
    assert!(
        matches!(voided_res, Err(ApiError::BadRequest(_))),
        "expected BadRequest for voided payment: {voided_res:?}"
    );

    reopen_night_audit_day(&pool, run_id).await;
    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
}

#[tokio::test]
async fn adjust_payment_date_route_enforces_payments_manage_rbac() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use hotel_app_be::{AuthService, core, routes};
    use tower::ServiceExt;

    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let jwt_secret = "hotel-app-be-pay-adjust-rbac-secret!!";
    unsafe {
        std::env::set_var("JWT_SECRET", jwt_secret);
    }
    core::config::init_from_env().expect("test config must initialize");
    AuthService::init_jwt_secret(jwt_secret).expect("test JWT secret must initialize");

    let (admin_id, receptionist_id, room_type_id, room_id, guest_id, booking_id) =
        (941_960, 941_961, 941_962, 941_963, 941_964, 941_965);
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[admin_id, receptionist_id],
    )
    .await;
    ensure_admin_actor(&pool, admin_id).await;
    ensure_admin_actor(&pool, receptionist_id).await;
    grant_role(&pool, admin_id, "admin").await;
    grant_role(&pool, receptionist_id, "receptionist").await;

    let password_plain = "AdminRbac-Passw0rd!";
    let password_hash = AuthService::hash_password(password_plain).await.unwrap();
    for uid in [admin_id, receptionist_id] {
        sqlx::query("UPDATE users SET password_hash = $2, is_locked = false WHERE id = $1")
            .bind(uid)
            .bind(&password_hash)
            .execute(&pool)
            .await
            .unwrap();
    }

    seed_booking(
        &pool,
        &BookingFixture {
            room_type_id,
            room_id,
            guest_id,
            booking_id,
            actor_id: admin_id,
            status: "checked_out",
            check_in: "2031-06-20",
            check_out: "2031-06-21",
            base_price: d("200.00"),
            subtotal: d("200.00"),
            total_amount: d("200.00"),
        },
    )
    .await;
    let p = payments::record_payment(
        &pool,
        admin_id,
        payment_request(booking_id, 200.0, "pay-char-941965-rbac"),
    )
    .await
    .unwrap();
    let payment_id = p["id"].as_i64().unwrap();
    sqlx::query("UPDATE payments SET created_at = '2020-04-10 04:00:00+00' WHERE id = $1")
        .bind(payment_id)
        .execute(&pool)
        .await
        .unwrap();

    let make_bearer = |uid: i64, role: &str| {
        let pool = pool.clone();
        let role = role.to_string();
        async move {
            let username = format!("pay_test_actor_{uid}");
            let rt = AuthService::generate_refresh_token();
            let sid = AuthService::store_refresh_token(
                &pool,
                uid,
                &rt,
                1,
                Some("127.0.0.1"),
                Some("payment-adjust-rbac-test"),
                None,
            )
            .await
            .unwrap();
            let token = AuthService::generate_session_jwt(uid, username, vec![role], sid).unwrap();
            format!("Bearer {token}")
        }
    };

    let admin_auth = make_bearer(admin_id, "admin").await;
    let receptionist_auth = make_bearer(receptionist_id, "receptionist").await;
    let app = routes::create_router(pool.clone());
    let uri = format!("/api/payments/{payment_id}/adjust-date");
    let body_bytes = serde_json::to_vec(&serde_json::json!({
        "payment_date": "2020-04-09",
        "notes": "Admin RBAC verification",
        "password": password_plain,
    }))
    .unwrap();

    // 1. Unauthenticated -> 401
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body_bytes.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 2. Receptionist (no payments:manage) -> 403
    let recip = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&uri)
                .header(header::AUTHORIZATION, &receptionist_auth)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body_bytes.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(recip.status(), StatusCode::FORBIDDEN);

    // 3. Admin (has payments:manage) -> 200
    let ok = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&uri)
                .header(header::AUTHORIZATION, &admin_auth)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body_bytes))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let ok_body = axum::body::to_bytes(ok.into_body(), usize::MAX)
        .await
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&ok_body).unwrap();
    assert_eq!(parsed["payment_date"], "2020-04-09");
    assert_eq!(parsed["date_adjusted_notes"], "Admin RBAC verification");

    sqlx::query("DELETE FROM refresh_tokens WHERE user_id IN ($1, $2)")
        .bind(admin_id)
        .bind(receptionist_id)
        .execute(&pool)
        .await
        .unwrap();
    cleanup(
        &pool,
        &[room_type_id],
        &[room_id],
        &[guest_id],
        &[booking_id],
        &[admin_id, receptionist_id],
    )
    .await;
}

#[tokio::test]
async fn completed_bill_payment_method_can_be_corrected_with_reason_and_audit() {
    let Some((pool, _serial_guard)) = setup_pg_pool().await else {
        return;
    };

    let (actor_id, room_type_id, room_id, guest_id, booking_id) =
        (940_710, 940_711, 940_712, 940_713, 940_714);
    seed_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;
    let original = payments::record_payment(
        &pool,
        actor_id,
        payment_request(booking_id, 100.0, "payment-char-940714-original"),
    )
    .await
    .unwrap();
    let payment_id = original["id"].as_i64().unwrap();

    // Changing method without a reason must be rejected.
    let without_reason = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: Some("MAE".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await;
    assert!(
        matches!(without_reason, Err(ApiError::BadRequest(_))),
        "method change on posted bill payment without reason must fail: {without_reason:?}"
    );

    // Changing method with a valid reason succeeds and records the audit trail.
    let corrected = payments::update_payment(
        &pool,
        actor_id,
        payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: Some("MAE".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: Some("Guest paid via MAE QR, keyed as Cash".to_string()),
        },
    )
    .await
    .expect("posted bill payment method correction with reason must succeed");

    let stored_method: String =
        sqlx::query_scalar("SELECT payment_method FROM payments WHERE id = $1")
            .bind(payment_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let audit_details: serde_json::Value = sqlx::query_scalar(
        "SELECT details FROM audit_logs          WHERE action = 'payment_updated' AND resource_type = 'payment' AND resource_id = $1          ORDER BY id DESC LIMIT 1",
    )
    .bind(payment_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    cleanup_idempotency_booking(&pool, actor_id, room_type_id, room_id, guest_id, booking_id).await;

    assert_eq!(corrected["payment_method"], serde_json::json!("MAE"));
    assert_eq!(stored_method, "MAE");
    assert_eq!(
        audit_details["previous_payment_method"],
        serde_json::json!("cash")
    );
    assert_eq!(
        audit_details["new_payment_method"],
        serde_json::json!("MAE")
    );
    assert_eq!(
        audit_details["method_change_reason"],
        serde_json::json!("Guest paid via MAE QR, keyed as Cash")
    );
}
