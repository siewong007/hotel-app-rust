//! Once any money has moved, a group is paid as one booking.
//!
//! A single room cannot take a booking payment. Staff collect one desk payment
//! for every unpaid room. Cancelling a paid group refunds those room charges
//! instead of voiding them, and a fully cancelled group can be brought back
//! together. Cancelling an unpaid group gives its voucher back; a paid cancel
//! keeps the voucher.
//! Opt-in through `DATABASE_URL`; rows are hard-deleted before asserting.

#![allow(clippy::unwrap_used)]

use axum::{
    Extension, Json,
    extract::{Path, State},
};
use hotel_app_be::modules::bookings::{
    group_actions::{GroupAction, reactivate_group, run_group_action},
    handlers::update_booking_handler,
    models::BookingUpdateInput,
};
use hotel_app_be::modules::payments::models::{RecordPaymentRequest, UpdatePaymentRequest};
use hotel_app_be::modules::payments::repository::PaymentRepository;
use hotel_app_be::modules::payments::service as payments;
use sqlx::{PgPool, postgres::PgPoolOptions};

fn empty_booking_update() -> BookingUpdateInput {
    BookingUpdateInput {
        room_id: None,
        check_in_date: None,
        check_out_date: None,
        actual_check_out: None,
        total_amount: None,
        status: None,
        payment_status: None,
        post_type: None,
        rate_code: None,
        is_tourist: None,
        tourism_tax_amount: None,
        extra_bed_count: None,
        extra_bed_charge: None,
        late_checkout_penalty: None,
        payment_method: None,
        market_code: None,
        discount_percentage: None,
        rate_override_weekday: None,
        rate_override_weekend: None,
        check_in_time: None,
        check_out_time: None,
        deposit_paid: None,
        deposit_amount: None,
        deposit_payment_method: None,
        company_id: None,
        company_name: None,
        clear_company: None,
        payment_note: None,
        remarks: None,
        special_requests: None,
        source: None,
        booking_channel_id: None,
        rate_plan_id: None,
        commission_type_override: None,
        commission_value_override: None,
        commission_scope_override: None,
        ota_reference: None,
        room_rate_override: None,
        daily_rates: None,
        cleaning_preference: None,
    }
}

struct Fx {
    guest_id: i64,
    room_type_id: i64,
    group_id: i64,
    bookings: Vec<i64>,
    promotion_id: Option<i64>,
    voucher_id: Option<i64>,
}

async fn pool() -> Option<PgPool> {
    let url = std::env::var("DATABASE_URL").ok()?;
    if std::env::var("JWT_SECRET").is_err() {
        // SAFETY: set before any config read in this binary.
        unsafe { std::env::set_var("JWT_SECRET", "test-secret-test-secret-test-secret") };
    }
    let _ = hotel_app_be::core::config::init_from_env();
    Some(
        PgPoolOptions::new()
            .max_connections(4)
            .after_connect(|conn, _| {
                Box::pin(async move {
                    sqlx::query("SET app.allow_audit_mutation = 'on'")
                        .execute(conn)
                        .await
                        .map(|_| ())
                })
            })
            .connect(&url)
            .await
            .expect("connect"),
    )
}

async fn admin_id(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT id FROM users WHERE username = 'admin'")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn fixture(pool: &PgPool) -> Fx {
    let tag = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, email, tourism_type) VALUES ($1, $2, 'local') RETURNING id",
    )
    .bind(format!("Group Lock {tag}"))
    .bind(format!("group-lock-{tag}@example.com"))
    .fetch_one(pool)
    .await
    .unwrap();
    let room_type_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(format!("GL{tag}"))
    .bind(format!("Lock Type {tag}"))
    .fetch_one(pool)
    .await
    .unwrap();
    let group_id: i64 = sqlx::query_scalar(
        "INSERT INTO booking_groups (group_number, guest_id, check_in_date, check_out_date) \
         VALUES ($1, $2, CURRENT_DATE + 20, CURRENT_DATE + 22) RETURNING id",
    )
    .bind(format!("GGL{tag}"))
    .bind(guest_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let mut bookings = Vec::new();
    for i in 0..2 {
        let room_id: i64 = sqlx::query_scalar(
            "INSERT INTO rooms (room_number, room_type_id, status, is_active) \
             VALUES ($1, $2, 'available', true) RETURNING id",
        )
        .bind(format!("L{i}{tag}"))
        .bind(room_type_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
                 room_rate, subtotal, total_amount, status, payment_status, currency, booking_group_id) \
             VALUES ($1, $2, $3, CURRENT_DATE + 20, CURRENT_DATE + 22, 100.00, 200.00, 200.00, \
                 'pending', 'unpaid', 'MYR', $4) RETURNING id",
        )
        .bind(format!("BGL{i}{tag}"))
        .bind(guest_id)
        .bind(room_id)
        .bind(group_id)
        .fetch_one(pool)
        .await
        .unwrap();
        bookings.push(id);
    }
    Fx {
        guest_id,
        room_type_id,
        group_id,
        bookings,
        promotion_id: None,
        voucher_id: None,
    }
}

/// Two rooms of 200, each carrying a 30 share of one redeemed 60 voucher.
async fn attach_fixed_voucher(pool: &PgPool, f: &mut Fx) {
    let tag = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    let promotion_id: i64 = sqlx::query_scalar(
        "INSERT INTO promotions (slug, name, discount_type, discount_value, currency) \
         VALUES ($1, $2, 'fixed_amount', 60.00, 'MYR') RETURNING id",
    )
    .bind(format!("glock-{tag}"))
    .bind(format!("Lock voucher {tag}"))
    .fetch_one(pool)
    .await
    .unwrap();
    let voucher_id: i64 = sqlx::query_scalar(
        "INSERT INTO vouchers (promotion_id, guest_id, code, source, status, redeemed_at) \
         VALUES ($1, $2, $3, 'admin_issue', 'redeemed', CURRENT_TIMESTAMP) RETURNING id",
    )
    .bind(promotion_id)
    .bind(f.guest_id)
    .bind(format!("GLV{tag}"))
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE booking_groups SET voucher_id = $2 WHERE id = $1")
        .bind(f.group_id)
        .bind(voucher_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE bookings SET discount_amount = 30.00, group_voucher_share = 30.00, \
         total_amount = 170.00 WHERE id = ANY($1)",
    )
    .bind(&f.bookings)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO voucher_redemptions (voucher_id, promotion_id, booking_id, guest_id, \
         gross_subtotal, discount_type, discount_value, discount_amount, net_total) \
         VALUES ($1, $2, $3, $4, 400.00, 'fixed_amount', 60.00, 60.00, 340.00)",
    )
    .bind(voucher_id)
    .bind(promotion_id)
    .bind(f.bookings[0])
    .bind(f.guest_id)
    .execute(pool)
    .await
    .unwrap();
    f.promotion_id = Some(promotion_id);
    f.voucher_id = Some(voucher_id);
}

async fn cleanup(pool: &PgPool, f: &Fx) {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.table_name::text FROM information_schema.columns c \
         JOIN information_schema.tables t ON t.table_name = c.table_name \
            AND t.table_schema = c.table_schema AND t.table_type = 'BASE TABLE' \
         WHERE c.table_schema = 'public' AND c.column_name = 'booking_id' \
            AND c.table_name <> 'bookings'",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    for _ in 0..3 {
        for t in &tables {
            let sql = format!("DELETE FROM {t} WHERE booking_id = ANY($1)");
            let _ = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(&f.bookings)
                .execute(pool)
                .await;
        }
    }
    let _ = sqlx::query(
        "DELETE FROM audit_logs WHERE resource_id = $1 AND resource_type = 'booking_group'",
    )
    .bind(f.group_id)
    .execute(pool)
    .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = ANY($1)")
        .bind(&f.bookings)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM booking_groups WHERE id = $1")
        .bind(f.group_id)
        .execute(pool)
        .await;
    if let Some(voucher_id) = f.voucher_id {
        let _ = sqlx::query("DELETE FROM voucher_redemptions WHERE voucher_id = $1")
            .bind(voucher_id)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM vouchers WHERE id = $1")
            .bind(voucher_id)
            .execute(pool)
            .await;
    }
    if let Some(promotion_id) = f.promotion_id {
        let _ = sqlx::query("DELETE FROM promotions WHERE id = $1")
            .bind(promotion_id)
            .execute(pool)
            .await;
    }
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(f.guest_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE room_type_id = $1")
        .bind(f.room_type_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(f.room_type_id)
        .execute(pool)
        .await;
}

#[tokio::test]
async fn one_room_of_a_group_cannot_be_paid_on_its_own() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let err = payments::record_payment(
        &pool,
        admin_id(&pool).await,
        RecordPaymentRequest {
            booking_id: f.bookings[0],
            amount: 200.0,
            payment_method: "cash".to_string(),
            payment_type: Some("booking".to_string()),
            transaction_reference: None,
            notes: None,
            payment_date: None,
            idempotency_key: format!("lock-{}", f.bookings[0]),
        },
    )
    .await;
    cleanup(&pool, &f).await;
    let err = err.expect_err("a group room is not paid alone");
    assert!(
        err.to_string()
            .contains("Pay the whole group in one payment"),
        "{err}"
    );
}

#[tokio::test]
async fn desk_payment_collects_every_unpaid_room() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let paid = payments::record_group_desk_payment(
        &pool,
        admin_id(&pool).await,
        f.group_id,
        "cash",
        None,
        None,
    )
    .await;
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT payment_status FROM bookings WHERE id = ANY($1) ORDER BY id")
            .bind(&f.bookings)
            .fetch_all(&pool)
            .await
            .unwrap();
    let group_status: String =
        sqlx::query_scalar("SELECT payment_status FROM booking_groups WHERE id = $1")
            .bind(f.group_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let amount: rust_decimal::Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0) FROM payments WHERE booking_id = ANY($1) AND status = 'completed'",
    )
    .bind(&f.bookings)
    .fetch_one(&pool)
    .await
    .unwrap();
    cleanup(&pool, &f).await;
    assert!(paid.is_ok(), "desk payment: {:?}", paid.err());
    assert_eq!(statuses, vec!["paid".to_string(), "paid".to_string()]);
    assert_eq!(group_status, "paid");
    assert_eq!(amount.to_string(), "400.00");
}

/// A paid room whose total later grows (here a one-night extension, as a staff
/// edit writes it) is `partial`. The next group payment collects only its
/// balance; the completed payment it already has must not block it.
#[tokio::test]
async fn desk_payment_collects_the_balance_of_a_part_paid_room() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    payments::record_group_desk_payment(&pool, user_id, f.group_id, "cash", None, None)
        .await
        .expect("pay the group first");
    sqlx::query(
        "UPDATE bookings SET subtotal = 300.00, total_amount = 300.00, \
         check_out_date = check_out_date + 1 WHERE id = $1",
    )
    .bind(f.bookings[0])
    .execute(&pool)
    .await
    .unwrap();
    payments::recompute_payment_status(&pool, f.bookings[0])
        .await
        .unwrap();
    let before: String = sqlx::query_scalar("SELECT payment_status FROM bookings WHERE id = $1")
        .bind(f.bookings[0])
        .fetch_one(&pool)
        .await
        .unwrap();
    let balance =
        payments::record_group_desk_payment(&pool, user_id, f.group_id, "cash", None, None).await;
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT payment_status FROM bookings WHERE id = ANY($1) ORDER BY id")
            .bind(&f.bookings)
            .fetch_all(&pool)
            .await
            .unwrap();
    let group_status: String =
        sqlx::query_scalar("SELECT payment_status FROM booking_groups WHERE id = $1")
            .bind(f.group_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let collected: rust_decimal::Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0) FROM payments WHERE booking_id = ANY($1) AND status = 'completed'",
    )
    .bind(&f.bookings)
    .fetch_one(&pool)
    .await
    .unwrap();
    cleanup(&pool, &f).await;
    assert_eq!(before, "partial");
    let balance = balance.expect("the balance is collectable");
    assert_eq!(balance.amount.to_string(), "100.00");
    assert_eq!(
        balance.payment_ids.len(),
        1,
        "only the part-paid room is charged"
    );
    assert_eq!(statuses, vec!["paid".to_string(), "paid".to_string()]);
    assert_eq!(group_status, "paid");
    assert_eq!(collected.to_string(), "500.00");
}

/// A claim still under review blocks a desk payment, so the same money is
/// never recorded twice.
#[tokio::test]
async fn desk_payment_waits_for_an_unfinished_attempt() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    sqlx::query(
        "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status) \
         VALUES (gen_uuidv7(), $1, 200.00, 'bank_transfer', 'booking', 'pending')",
    )
    .bind(f.bookings[1])
    .execute(&pool)
    .await
    .unwrap();
    let paid =
        payments::record_group_desk_payment(&pool, user_id, f.group_id, "cash", None, None).await;
    let completed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = ANY($1) AND status = 'completed'",
    )
    .bind(&f.bookings)
    .fetch_one(&pool)
    .await
    .unwrap();
    cleanup(&pool, &f).await;
    let err = paid.expect_err("an unfinished attempt blocks the desk payment");
    assert!(err.to_string().contains("already pending"), "{err}");
    assert_eq!(completed, 0, "nothing is recorded");
}

/// A transaction reference identifies one incoming payment. Once it is on one
/// group's payment, another group cannot be credited with it.
#[tokio::test]
async fn desk_payment_refuses_a_reference_already_credited() {
    let Some(pool) = pool().await else { return };
    let a = fixture(&pool).await;
    let b = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    let reference = format!("GROUP-REF-{}", a.group_id);
    let first = payments::record_group_desk_payment(
        &pool,
        user_id,
        a.group_id,
        "bank_transfer",
        Some(&reference),
        None,
    )
    .await;
    let reused = payments::record_group_desk_payment(
        &pool,
        user_id,
        b.group_id,
        "bank_transfer",
        Some(&format!(" {reference} ")),
        None,
    )
    .await;
    let b_completed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = ANY($1) AND status = 'completed'",
    )
    .bind(&b.bookings)
    .fetch_one(&pool)
    .await
    .unwrap();
    let blank =
        payments::record_group_desk_payment(&pool, user_id, b.group_id, "cash", Some("  "), None)
            .await;
    cleanup(&pool, &a).await;
    cleanup(&pool, &b).await;
    assert!(first.is_ok(), "first use: {:?}", first.err());
    let err = reused.expect_err("a reference is credited once");
    assert!(
        err.to_string().contains("already recorded on booking"),
        "{err}"
    );
    assert_eq!(b_completed, 0, "nothing is recorded on the second group");
    assert!(
        blank.is_ok(),
        "a blank reference is no reference: {:?}",
        blank.err()
    );
}

#[tokio::test]
async fn cancelling_a_paid_group_refunds_room_charges_and_the_group_can_return() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    payments::record_group_desk_payment(&pool, user_id, f.group_id, "cash", None, None)
        .await
        .expect("pay the group first");
    run_group_action(
        &pool,
        user_id,
        f.bookings[0],
        GroupAction::Cancel,
        Some("Guest asked to cancel".to_string()),
    )
    .await
    .expect("cancel all");
    let booking_statuses: Vec<String> =
        sqlx::query_scalar("SELECT status FROM bookings WHERE id = ANY($1) ORDER BY id")
            .bind(&f.bookings)
            .fetch_all(&pool)
            .await
            .unwrap();
    let original: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM payments WHERE booking_id = ANY($1) AND payment_type = 'booking' ORDER BY id",
    )
    .bind(&f.bookings)
    .fetch_all(&pool)
    .await
    .unwrap();
    let refunds: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = ANY($1) AND payment_type = 'refund' AND status = 'refunded'",
    )
    .bind(&f.bookings)
    .fetch_one(&pool)
    .await
    .unwrap();
    reactivate_group(&pool, user_id, f.bookings[0])
        .await
        .expect("reactivate the whole group");
    let restored: Vec<String> =
        sqlx::query_scalar("SELECT status FROM bookings WHERE id = ANY($1) ORDER BY id")
            .bind(&f.bookings)
            .fetch_all(&pool)
            .await
            .unwrap();
    cleanup(&pool, &f).await;
    assert_eq!(
        booking_statuses,
        vec!["voided".to_string(), "voided".to_string()]
    );
    assert_eq!(
        original,
        vec!["refunded".to_string(), "refunded".to_string()]
    );
    assert_eq!(refunds, 2);
    // Refunded room charges leave no live completed payment, so reactivation
    // returns the rooms to `pending_payment` rather than confirming unpaid stays.
    assert_eq!(
        restored,
        vec!["pending_payment".to_string(), "pending_payment".to_string()]
    );
}

async fn money_rows(pool: &PgPool, bookings: &[i64]) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT total_amount::text, COALESCE(group_voucher_share, 0)::text, \
         COALESCE(discount_amount, 0)::text \
         FROM bookings WHERE id = ANY($1) ORDER BY id",
    )
    .bind(bookings)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn cancelling_an_unpaid_group_returns_the_voucher() {
    let Some(pool) = pool().await else { return };
    let mut f = fixture(&pool).await;
    attach_fixed_voucher(&pool, &mut f).await;
    let user_id = admin_id(&pool).await;
    let cancelled = run_group_action(
        &pool,
        user_id,
        f.bookings[0],
        GroupAction::Cancel,
        Some("Guest asked to cancel".to_string()),
    )
    .await;
    let voucher_id = f.voucher_id.unwrap();
    let voucher_status: String = sqlx::query_scalar("SELECT status FROM vouchers WHERE id = $1")
        .bind(voucher_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let redemption: (String, Option<String>) = sqlx::query_as(
        "SELECT status, reversal_reason FROM voucher_redemptions WHERE voucher_id = $1",
    )
    .bind(voucher_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let money = money_rows(&pool, &f.bookings).await;
    cleanup(&pool, &f).await;
    assert!(
        cancelled.is_ok(),
        "cancel unpaid group: {:?}",
        cancelled.err()
    );
    assert_eq!(voucher_status, "available");
    assert_eq!(redemption.0, "reversed");
    assert_eq!(
        redemption.1.as_deref(),
        Some("Unpaid group booking cancelled")
    );
    assert_eq!(
        money,
        vec![
            ("200.00".to_string(), "0.00".to_string(), "0.00".to_string()),
            ("200.00".to_string(), "0.00".to_string(), "0.00".to_string()),
        ]
    );
}

#[tokio::test]
async fn cancelling_a_paid_group_keeps_the_voucher() {
    let Some(pool) = pool().await else { return };
    let mut f = fixture(&pool).await;
    attach_fixed_voucher(&pool, &mut f).await;
    let user_id = admin_id(&pool).await;
    payments::record_group_desk_payment(&pool, user_id, f.group_id, "cash", None, None)
        .await
        .expect("pay the group first");
    run_group_action(
        &pool,
        user_id,
        f.bookings[0],
        GroupAction::Cancel,
        Some("Guest asked to cancel".to_string()),
    )
    .await
    .expect("cancel the paid group");
    let voucher_id = f.voucher_id.unwrap();
    let voucher_status: String = sqlx::query_scalar("SELECT status FROM vouchers WHERE id = $1")
        .bind(voucher_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let redemption: String =
        sqlx::query_scalar("SELECT status FROM voucher_redemptions WHERE voucher_id = $1")
            .bind(voucher_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let money = money_rows(&pool, &f.bookings).await;
    cleanup(&pool, &f).await;
    assert_eq!(voucher_status, "redeemed");
    assert_eq!(redemption, "applied");
    assert_eq!(
        money,
        vec![
            (
                "170.00".to_string(),
                "30.00".to_string(),
                "30.00".to_string()
            ),
            (
                "170.00".to_string(),
                "30.00".to_string(),
                "30.00".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn voided_group_payment_can_be_recollected_and_refreshes_invoice() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;

    // Room 1: 1-night stay initially billed RM210 (double room rate); room 2 stays RM200.
    let check_in: chrono::NaiveDate = sqlx::query_scalar(
        "UPDATE bookings \
         SET check_out_date = check_in_date + 1, room_rate = 210.00, subtotal = 210.00, total_amount = 210.00 \
         WHERE id = $1 RETURNING check_in_date",
    )
    .bind(f.bookings[0])
    .fetch_one(&pool)
    .await
    .unwrap();

    let first =
        payments::record_group_desk_payment(&pool, user_id, f.group_id, "Master-Card", None, None)
            .await
            .expect("initial group payment");
    let _generated_initial = payments::generate_invoice(&pool, user_id, f.bookings[0])
        .await
        .expect("materialize initial invoice");
    let first_invoice: (
        String,
        rust_decimal::Decimal,
        rust_decimal::Decimal,
        serde_json::Value,
    ) = sqlx::query_as(
        "SELECT status, total_amount, paid_amount, line_items FROM invoices WHERE booking_id = $1",
    )
    .bind(f.bookings[0])
    .fetch_one(&pool)
    .await
    .unwrap();

    // Void the RM210 room 1 payment (leaving room 2 paid at RM200) and correct room 1 rate to RM105
    // through the real update_booking_handler path.
    let void_payment_id = first.payment_ids[0];
    payments::delete_payment(
        &pool,
        user_id,
        void_payment_id,
        Some("DOUBLE ROOM RATE, ACTUAL RATE RM105"),
    )
    .await
    .expect("void payment");

    let mut daily_rates = serde_json::Map::new();
    daily_rates.insert(check_in.to_string(), serde_json::json!(105.0));
    update_booking_handler(
        State(pool.clone()),
        Extension(user_id),
        Path(f.bookings[0]),
        Json(BookingUpdateInput {
            room_rate_override: Some(105.0),
            daily_rates: Some(serde_json::Value::Object(daily_rates)),
            ..empty_booking_update()
        }),
    )
    .await
    .expect("update_booking_handler rate correction");

    let invoice_after_correction: (
        String,
        rust_decimal::Decimal,
        rust_decimal::Decimal,
        serde_json::Value,
    ) = sqlx::query_as(
        "SELECT status, total_amount, paid_amount, line_items FROM invoices WHERE booking_id = $1",
    )
    .bind(f.bookings[0])
    .fetch_one(&pool)
    .await
    .unwrap();
    let regenerated_after_correction = payments::generate_invoice(&pool, user_id, f.bookings[0])
        .await
        .expect("regenerate invoice after rate edit");
    let regenerated_line_items: serde_json::Value =
        sqlx::query_scalar("SELECT line_items FROM invoices WHERE booking_id = $1")
            .bind(f.bookings[0])
            .fetch_one(&pool)
            .await
            .unwrap();

    let members_after_void =
        hotel_app_be::modules::booking_groups::repository::BookingGroupRepository::members(
            &pool, f.group_id,
        )
        .await
        .expect("group members after void");

    let recollected = payments::record_group_desk_payment_with_expected(
        &pool,
        user_id,
        f.group_id,
        "Master-Card",
        None,
        None,
        Some(rust_decimal::Decimal::new(10_500, 2)),
    )
    .await;

    let final_invoice: (String, rust_decimal::Decimal, rust_decimal::Decimal) = sqlx::query_as(
        "SELECT status, total_amount, paid_amount FROM invoices WHERE booking_id = $1",
    )
    .bind(f.bookings[0])
    .fetch_one(&pool)
    .await
    .unwrap();
    let final_preview = PaymentRepository::preview_invoice(&pool, user_id, f.bookings[0])
        .await
        .expect("final preview invoice");
    let final_statuses: Vec<String> =
        sqlx::query_scalar("SELECT payment_status FROM bookings WHERE id = ANY($1) ORDER BY id")
            .bind(&f.bookings)
            .fetch_all(&pool)
            .await
            .unwrap();
    let final_group_status: String =
        sqlx::query_scalar("SELECT payment_status FROM booking_groups WHERE id = $1")
            .bind(f.group_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let recollected_method: String =
        sqlx::query_scalar("SELECT payment_method FROM payments WHERE id = $1")
            .bind(recollected.as_ref().map(|r| r.payment_ids[0]).unwrap_or(0))
            .fetch_one(&pool)
            .await
            .unwrap();
    let sibling_completed_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = $1 AND status = 'completed'",
    )
    .bind(f.bookings[1])
    .fetch_one(&pool)
    .await
    .unwrap();

    cleanup(&pool, &f).await;

    assert!(!first_invoice.3.as_array().unwrap().is_empty());
    assert_eq!(first_invoice.0, "paid");
    assert_eq!(first_invoice.1.to_string(), "210.00");
    assert_eq!(first_invoice.2.to_string(), "210.00");

    assert_eq!(invoice_after_correction.0, "issued");
    assert_eq!(invoice_after_correction.1.to_string(), "105.00");
    assert_eq!(invoice_after_correction.2, rust_decimal::Decimal::ZERO);
    assert_eq!(invoice_after_correction.3, serde_json::json!([]));
    assert_eq!(regenerated_after_correction.status, "issued");
    assert_eq!(
        regenerated_after_correction.total_amount.to_string(),
        "105.00"
    );
    assert_eq!(
        regenerated_line_items[0]["total"],
        serde_json::json!("105.00")
    );

    assert_eq!(members_after_void.len(), 2);
    assert_eq!(members_after_void[0].payment_status, "unpaid");
    assert_eq!(members_after_void[0].balance_due.to_string(), "105.00");
    assert_eq!(members_after_void[1].payment_status, "paid");
    assert_eq!(
        members_after_void[1].balance_due,
        rust_decimal::Decimal::ZERO
    );

    let recollected = recollected.expect("recollecting voided group payment must succeed");
    assert_eq!(recollected.amount.to_string(), "105.00");
    assert_eq!(recollected.payment_ids.len(), 1);
    assert_eq!(recollected_method, "Master-Card");
    assert_eq!(final_invoice.0, "paid");
    assert_eq!(final_invoice.1.to_string(), "105.00");
    assert_eq!(final_invoice.2.to_string(), "105.00");
    assert_eq!(final_preview.status, "paid");
    assert_eq!(final_preview.total_amount.to_string(), "105.00");
    assert_eq!(final_preview.paid_amount.to_string(), "105.00");
    assert_eq!(final_statuses, vec!["paid".to_string(), "paid".to_string()]);
    assert_eq!(final_group_status, "paid");
    assert_eq!(sibling_completed_count, 1, "paid sibling stays untouched");
}

#[tokio::test]
async fn editing_company_booking_does_not_reopen_paid_company_invoice() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    let tag = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();

    sqlx::query("UPDATE bookings SET company_name = 'Acme Corp' WHERE id = $1")
        .bind(f.bookings[0])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO customer_ledgers (company_name, description, expense_type, amount, paid_amount, booking_id, guest_id, post_type, status) \
         VALUES ('Acme Corp', 'Room charge', 'room_charge', 200.00, 200.00, $1, $2, 'room_charge', 'paid')",
    )
    .bind(f.bookings[0])
    .bind(f.guest_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoices (invoice_number, booking_id, bill_to_guest_id, billing_name, \
         subtotal, tax_amount, discount_amount, total_amount, paid_amount, paid_at, currency, line_items, status, created_by) \
         VALUES ($1, $2, $3, 'Acme Corp', 200.00, 0.00, 0.00, 200.00, 200.00, CURRENT_TIMESTAMP, 'MYR', '[]'::jsonb, 'paid', $4)",
    )
    .bind(format!("INV-CO-{tag}"))
    .bind(f.bookings[0])
    .bind(f.guest_id)
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();

    update_booking_handler(
        State(pool.clone()),
        Extension(user_id),
        Path(f.bookings[0]),
        Json(BookingUpdateInput {
            remarks: Some("Corporate note updated".to_string()),
            ..empty_booking_update()
        }),
    )
    .await
    .expect("company booking update succeeds");

    let invoice: (String, rust_decimal::Decimal, rust_decimal::Decimal) = sqlx::query_as(
        "SELECT status, total_amount, paid_amount FROM invoices WHERE booking_id = $1",
    )
    .bind(f.bookings[0])
    .fetch_one(&pool)
    .await
    .unwrap();

    cleanup(&pool, &f).await;

    assert_eq!(invoice.0, "paid");
    assert_eq!(invoice.1.to_string(), "200.00");
    assert_eq!(invoice.2.to_string(), "200.00");
}

#[tokio::test]
async fn zero_value_paid_invoice_stays_paid_on_refresh() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    let tag = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();

    sqlx::query(
        "UPDATE bookings SET room_rate = 0.00, subtotal = 0.00, total_amount = 0.00 WHERE id = $1",
    )
    .bind(f.bookings[0])
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoices (invoice_number, booking_id, bill_to_guest_id, billing_name, \
         subtotal, tax_amount, discount_amount, total_amount, paid_amount, paid_at, currency, line_items, status, created_by) \
         VALUES ($1, $2, $3, 'Zero Guest', 0.00, 0.00, 0.00, 0.00, 0.00, CURRENT_TIMESTAMP, 'MYR', '[]'::jsonb, 'paid', $4)",
    )
    .bind(format!("INV-Z-{tag}"))
    .bind(f.bookings[0])
    .bind(f.guest_id)
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();

    let mut tx = pool.begin().await.unwrap();
    PaymentRepository::refresh_booking_invoice_settlement_tx(&mut tx, f.bookings[0])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let invoice: (String, Option<chrono::DateTime<chrono::Utc>>) =
        sqlx::query_as("SELECT status, paid_at FROM invoices WHERE booking_id = $1")
            .bind(f.bookings[0])
            .fetch_one(&pool)
            .await
            .unwrap();

    cleanup(&pool, &f).await;

    assert_eq!(invoice.0, "paid");
    assert!(invoice.1.is_some());
}

#[tokio::test]
async fn list_payment_entries_exposes_refund_amount() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;

    sqlx::query(
        "INSERT INTO payments (uuid, booking_id, amount, refund_amount, payment_method, payment_type, status, created_by) \
         VALUES (gen_random_uuid(), $1, 200.00, 50.00, 'Cash', 'booking', 'completed', $2)",
    )
    .bind(f.bookings[0])
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();

    let entries = PaymentRepository::list_payment_entries(&pool, f.bookings[0])
        .await
        .expect("list payment entries");

    cleanup(&pool, &f).await;

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].total_amount, "200.00");
    assert_eq!(entries[0].refund_amount.as_deref(), Some("50.00"));
}

#[tokio::test]
async fn desk_payment_skips_unpaid_no_show_sibling() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;

    sqlx::query("UPDATE bookings SET room_rate = 105.00, subtotal = 105.00, total_amount = 105.00 WHERE id = $1")
        .bind(f.bookings[0])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE bookings SET status = 'no_show' WHERE id = $1")
        .bind(f.bookings[1])
        .execute(&pool)
        .await
        .unwrap();

    let members =
        hotel_app_be::modules::booking_groups::repository::BookingGroupRepository::members(
            &pool, f.group_id,
        )
        .await
        .expect("group members");
    let paid = payments::record_group_desk_payment_with_expected(
        &pool,
        user_id,
        f.group_id,
        "Master-Card",
        None,
        None,
        Some(rust_decimal::Decimal::new(10_500, 2)),
    )
    .await
    .expect("collect non-no_show room only");
    let group_status: String =
        sqlx::query_scalar("SELECT payment_status FROM booking_groups WHERE id = $1")
            .bind(f.group_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let receipt =
        hotel_app_be::modules::payments::group_receipt::group_receipt(&pool, user_id, f.group_id)
            .await
            .expect("group receipt");

    cleanup(&pool, &f).await;

    assert_eq!(members[0].balance_due.to_string(), "105.00");
    assert_eq!(members[1].balance_due, rust_decimal::Decimal::ZERO);
    assert_eq!(paid.amount.to_string(), "105.00");
    assert_eq!(paid.payment_ids.len(), 1);
    assert_eq!(group_status, "paid");
    assert_eq!(receipt.grand_total.to_string(), "105.00");
    assert_eq!(receipt.rooms.len(), 1);
}

#[tokio::test]
async fn voiding_booking_does_not_reopen_paid_invoice_as_issued() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    let tag = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();

    sqlx::query(
        "INSERT INTO invoices (invoice_number, booking_id, bill_to_guest_id, billing_name, \
         subtotal, tax_amount, discount_amount, total_amount, paid_amount, paid_at, currency, line_items, status, created_by) \
         VALUES ($1, $2, $3, 'Void Booking Guest', 200.00, 0.00, 0.00, 200.00, 200.00, CURRENT_TIMESTAMP, 'MYR', '[]'::jsonb, 'paid', $4)",
    )
    .bind(format!("INV-VB-{tag}"))
    .bind(f.bookings[0])
    .bind(f.guest_id)
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();

    update_booking_handler(
        State(pool.clone()),
        Extension(user_id),
        Path(f.bookings[0]),
        Json(BookingUpdateInput {
            status: Some("voided".to_string()),
            remarks: Some("Void room".to_string()),
            ..empty_booking_update()
        }),
    )
    .await
    .expect("voiding booking succeeds");

    let invoice_status: String =
        sqlx::query_scalar("SELECT status FROM invoices WHERE booking_id = $1")
            .bind(f.bookings[0])
            .fetch_one(&pool)
            .await
            .unwrap();

    cleanup(&pool, &f).await;

    assert_ne!(invoice_status, "issued");
}

#[tokio::test]
async fn issued_invoice_corrected_to_zero_becomes_paid() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    let tag = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();

    sqlx::query(
        "UPDATE bookings SET room_rate = 0.00, subtotal = 0.00, total_amount = 0.00 WHERE id = $1",
    )
    .bind(f.bookings[0])
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoices (invoice_number, booking_id, bill_to_guest_id, billing_name, \
         subtotal, tax_amount, discount_amount, total_amount, paid_amount, currency, line_items, status, created_by) \
         VALUES ($1, $2, $3, 'Zero Issued Guest', 100.00, 0.00, 0.00, 100.00, 0.00, 'MYR', '[]'::jsonb, 'issued', $4)",
    )
    .bind(format!("INV-ZI-{tag}"))
    .bind(f.bookings[0])
    .bind(f.guest_id)
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();

    let mut tx = pool.begin().await.unwrap();
    PaymentRepository::refresh_booking_invoice_settlement_tx(&mut tx, f.bookings[0])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let invoice: (
        String,
        rust_decimal::Decimal,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as("SELECT status, total_amount, paid_at FROM invoices WHERE booking_id = $1")
        .bind(f.bookings[0])
        .fetch_one(&pool)
        .await
        .unwrap();

    cleanup(&pool, &f).await;

    assert_eq!(invoice.0, "paid");
    assert_eq!(invoice.1, rust_decimal::Decimal::ZERO);
    assert!(invoice.2.is_some());
}

#[tokio::test]
async fn refresh_invoice_settlement_ignores_refunded_and_non_booking_invoices() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    let tag = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();

    sqlx::query(
        "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status, created_by) \
         VALUES (gen_random_uuid(), $1, 200.00, 'Cash', 'booking', 'completed', $2)",
    )
    .bind(f.bookings[0])
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();

    let refunded_id: i64 = sqlx::query_scalar(
        "INSERT INTO invoices (invoice_number, booking_id, bill_to_guest_id, billing_name, \
         subtotal, tax_amount, discount_amount, total_amount, paid_amount, currency, line_items, status, invoice_type, created_by) \
         VALUES ($1, $2, $3, 'Refunded Inv', 200.00, 0.00, 0.00, 200.00, 0.00, 'MYR', '[]'::jsonb, 'refunded', 'booking', $4) RETURNING id",
    )
    .bind(format!("INV-RF-{tag}"))
    .bind(f.bookings[0])
    .bind(f.guest_id)
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let pos_id: i64 = sqlx::query_scalar(
        "INSERT INTO invoices (invoice_number, booking_id, bill_to_guest_id, billing_name, \
         subtotal, tax_amount, discount_amount, total_amount, paid_amount, currency, line_items, status, invoice_type, created_by) \
         VALUES ($1, $2, $3, 'Service Inv', 75.00, 0.00, 0.00, 75.00, 0.00, 'MYR', '[]'::jsonb, 'issued', 'service', $4) RETURNING id",
    )
    .bind(format!("INV-SV-{tag}"))
    .bind(f.bookings[0])
    .bind(f.guest_id)
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let mut tx = pool.begin().await.unwrap();
    PaymentRepository::refresh_booking_invoice_settlement_tx(&mut tx, f.bookings[0])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let refunded_state: (String, rust_decimal::Decimal) =
        sqlx::query_as("SELECT status, paid_amount FROM invoices WHERE id = $1")
            .bind(refunded_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let pos_state: (String, rust_decimal::Decimal, rust_decimal::Decimal) =
        sqlx::query_as("SELECT status, total_amount, paid_amount FROM invoices WHERE id = $1")
            .bind(pos_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    cleanup(&pool, &f).await;

    assert_eq!(refunded_state.0, "refunded");
    assert_eq!(refunded_state.1, rust_decimal::Decimal::ZERO);
    assert_eq!(pos_state.0, "issued");
    assert_eq!(pos_state.1.to_string(), "75.00");
    assert_eq!(pos_state.2, rust_decimal::Decimal::ZERO);
}

#[tokio::test]
async fn update_payment_preserves_refund_amount() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;

    let payment_id: i64 = sqlx::query_scalar(
        "INSERT INTO payments (uuid, booking_id, amount, refund_amount, payment_method, payment_type, status, created_by) \
         VALUES (gen_random_uuid(), $1, 200.00, 40.00, 'Cash', 'booking', 'completed', $2) RETURNING id",
    )
    .bind(f.bookings[0])
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let updated = payments::update_payment(
        &pool,
        user_id,
        payment_id,
        UpdatePaymentRequest {
            amount: None,
            payment_method: None,
            transaction_reference: None,
            notes: Some("Updated note".to_string()),
            payment_date: None,
            amount_change_reason: None,
            method_change_reason: None,
        },
    )
    .await
    .expect("update payment preserves refund_amount");

    cleanup(&pool, &f).await;

    assert_eq!(updated["refund_amount"], serde_json::json!("40.00"));
}

#[tokio::test]
async fn company_id_without_company_name_stays_payable_at_desk() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    let tag = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();

    let company_id: i64 =
        sqlx::query_scalar("INSERT INTO companies (company_name) VALUES ($1) RETURNING id")
            .bind(format!("Nameless Co {tag}"))
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("UPDATE bookings SET company_id = $2, company_name = NULL WHERE id = $1")
        .bind(f.bookings[1])
        .bind(company_id)
        .execute(&pool)
        .await
        .unwrap();

    let members =
        hotel_app_be::modules::booking_groups::repository::BookingGroupRepository::members(
            &pool, f.group_id,
        )
        .await
        .expect("group members");
    let paid = payments::record_group_desk_payment_with_expected(
        &pool,
        user_id,
        f.group_id,
        "Cash",
        None,
        None,
        Some(rust_decimal::Decimal::new(40_000, 2)),
    )
    .await
    .expect("both rooms payable without resolved company_name");

    cleanup(&pool, &f).await;
    let _ = sqlx::query("DELETE FROM companies WHERE id = $1")
        .bind(company_id)
        .execute(&pool)
        .await;

    assert!(!members[1].is_company_billed);
    assert_eq!(members[1].balance_due.to_string(), "200.00");
    assert_eq!(paid.amount.to_string(), "400.00");
    assert_eq!(paid.payment_ids.len(), 2);
}

#[tokio::test]
async fn desk_payment_rejects_stale_expected_amount() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;

    let err = payments::record_group_desk_payment_with_expected(
        &pool,
        user_id,
        f.group_id,
        "Master-Card",
        None,
        None,
        Some(rust_decimal::Decimal::new(20_000, 2)), // group owes 400.00
    )
    .await;
    let completed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = ANY($1) AND status = 'completed'",
    )
    .bind(&f.bookings)
    .fetch_one(&pool)
    .await
    .unwrap();
    cleanup(&pool, &f).await;

    let err = err.expect_err("stale expected_amount must be rejected");
    assert!(
        err.to_string().contains("remaining balance changed"),
        "{err}"
    );
    assert_eq!(completed, 0);
}

#[tokio::test]
async fn desk_payment_excludes_company_billed_siblings() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;

    sqlx::query("UPDATE bookings SET company_name = 'Acme Corp' WHERE id = $1")
        .bind(f.bookings[1])
        .execute(&pool)
        .await
        .unwrap();

    let members =
        hotel_app_be::modules::booking_groups::repository::BookingGroupRepository::members(
            &pool, f.group_id,
        )
        .await
        .expect("group members");
    let paid = payments::record_group_desk_payment(&pool, user_id, f.group_id, "Cash", None, None)
        .await
        .expect("collect non-company room only");
    let company_payments: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = $1 AND status = 'completed'",
    )
    .bind(f.bookings[1])
    .fetch_one(&pool)
    .await
    .unwrap();

    cleanup(&pool, &f).await;

    assert!(!members[0].is_company_billed);
    assert_eq!(members[0].balance_due.to_string(), "200.00");
    assert!(members[1].is_company_billed);
    assert_eq!(members[1].balance_due, rust_decimal::Decimal::ZERO);
    assert_eq!(paid.amount.to_string(), "200.00");
    assert_eq!(paid.payment_ids.len(), 1);
    assert_eq!(company_payments, 0);
}

#[tokio::test]
async fn desk_payment_allows_desk_remainder_after_channel_payout() {
    let Some(pool) = pool().await else { return };
    let f = fixture(&pool).await;
    let user_id = admin_id(&pool).await;
    let tag = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();
    let channel_name = format!("LockOTA-{tag}");
    let channel_id: i64 = sqlx::query_scalar(
        "INSERT INTO booking_channels (name, channel_type, settlement_payment_methods) \
         VALUES ($1, 'ota', ARRAY[$1]::text[]) RETURNING id",
    )
    .bind(&channel_name)
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query(
        "UPDATE bookings SET source = 'online', booking_channel_id = $2 WHERE id = ANY($1)",
    )
    .bind(&f.bookings)
    .bind(channel_id)
    .execute(&pool)
    .await
    .unwrap();

    let initial_payout =
        payments::record_group_desk_payment(&pool, user_id, f.group_id, &channel_name, None, None)
            .await
            .expect("channel payout settles initial group balance");

    let members_with_payout =
        hotel_app_be::modules::booking_groups::repository::BookingGroupRepository::members(
            &pool, f.group_id,
        )
        .await
        .expect("members with payout");

    // Simulate a front-desk upgrade on room 1 raising its billable total.
    sqlx::query("UPDATE bookings SET total_amount = 250.00 WHERE id = $1")
        .bind(f.bookings[0])
        .execute(&pool)
        .await
        .unwrap();
    payments::recompute_payment_status(&pool, f.bookings[0])
        .await
        .unwrap();

    let remainder =
        payments::record_group_desk_payment(&pool, user_id, f.group_id, "Master-Card", None, None)
            .await;

    let audit_details: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT details FROM audit_logs \
         WHERE resource_type = 'booking_group' AND resource_id = $1 AND action = 'payment_recorded' \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(f.group_id)
    .fetch_optional(&pool)
    .await
    .unwrap();

    // Voiding the channel payout on room 1 must flip channel_payout_recorded back to false.
    payments::delete_payment(
        &pool,
        user_id,
        initial_payout.payment_ids[0],
        Some("Void OTA payout"),
    )
    .await
    .expect("void channel payout");
    let members_after_void =
        hotel_app_be::modules::booking_groups::repository::BookingGroupRepository::members(
            &pool, f.group_id,
        )
        .await
        .expect("members after voiding payout");

    cleanup(&pool, &f).await;
    let _ = sqlx::query("DELETE FROM booking_channels WHERE id = $1")
        .bind(channel_id)
        .execute(&pool)
        .await;

    assert!(members_with_payout[0].channel_payout_recorded);
    let remainder = remainder.expect("desk remainder after channel payout should succeed");
    assert_eq!(remainder.amount.to_string(), "50.00");
    assert_eq!(remainder.payment_ids.len(), 1);
    let details = audit_details.expect("audit details recorded");
    assert_eq!(details["settlement"], "desk_remainder");
    assert_eq!(details["channel"], channel_name);
    assert!(!members_after_void[0].channel_payout_recorded);
}
