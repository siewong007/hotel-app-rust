//! Invoice <-> booking sync triggers (patch 0008_invoice_booking_sync).
//!
//! public.sync_booking_invoice and its triggers keep invoices in step with
//! payments, booking charges, booking voids and city-ledger settlement.
//! Requires DATABASE_URL with patches applied; skips cleanly when unset.

use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};

async fn pool() -> Option<PgPool> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(u) => u,
        Err(_) => {
            eprintln!("Skipping invoice_booking_sync tests because DATABASE_URL is not set");
            return None;
        }
    };
    Some(
        PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .expect("connect test database"),
    )
}

struct Fixture {
    booking_id: i64,
    invoice_number: String,
}

/// Remove every row these tests create (tag prefix "InvSync"), so later tests
/// such as cashier shift totals, which sum every completed payment in the shift
/// window, are unaffected. Runs even when an assertion fails.
async fn cleanup_all(pool: &PgPool) {
    let bookings = "SELECT b.id FROM bookings b JOIN guests g ON g.id = b.guest_id WHERE g.nick_name LIKE 'InvSync %'";
    for sql in [
        format!(
            "DELETE FROM customer_ledger_payments WHERE ledger_id IN (SELECT id FROM customer_ledgers WHERE booking_id IN ({bookings}))"
        ),
        format!("DELETE FROM customer_ledgers WHERE booking_id IN ({bookings})"),
        format!("DELETE FROM invoices WHERE booking_id IN ({bookings})"),
        format!("DELETE FROM payments WHERE booking_id IN ({bookings})"),
        format!("DELETE FROM booking_history WHERE booking_id IN ({bookings})"),
        format!("DELETE FROM booking_modifications WHERE booking_id IN ({bookings})"),
        format!("DELETE FROM bookings WHERE id IN ({bookings})"),
        "DELETE FROM guests WHERE nick_name LIKE 'InvSync %'".to_string(),
    ] {
        let _ = sqlx::query(sqlx::AssertSqlSafe(sql)).execute(pool).await;
    }
}

async fn isolated<F, Fut>(body: F)
where
    F: FnOnce(PgPool) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let Some(pool) = pool().await else { return };
    // These tests share one tag prefix, so run them one at a time.
    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = LOCK.lock().await;
    cleanup_all(&pool).await;
    let result = tokio::spawn(body(pool.clone())).await;
    cleanup_all(&pool).await;
    if let Err(e) = result {
        std::panic::resume_unwind(e.into_panic());
    }
}

async fn fixture(pool: &PgPool, tag: &str, total: &str) -> Fixture {
    let tag = &format!("{tag}-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let guest_id: i64 =
        sqlx::query_scalar("INSERT INTO guests (nick_name) VALUES ($1) RETURNING id")
            .bind(format!("InvSync {tag}"))
            .fetch_one(pool)
            .await
            .expect("insert guest");
    let room_id: i64 = sqlx::query_scalar("SELECT id FROM rooms ORDER BY id LIMIT 1")
        .fetch_one(pool)
        .await
        .expect("a room");
    let booking_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
            room_rate, subtotal, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, DATE '2026-12-01', DATE '2026-12-02', $4::numeric, $4::numeric, $4::numeric, \
            'checked_out', 'unpaid') RETURNING id",
    )
    .bind(format!("BK-INVSYNC-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .bind(total)
    .fetch_one(pool)
    .await
    .expect("insert booking");
    let invoice_number = format!("INV-INVSYNC-{tag}");
    sqlx::query(
        "INSERT INTO invoices (invoice_number, booking_id, billing_name, subtotal, total_amount, \
            paid_amount, line_items, status, invoice_type) \
         VALUES ($1, $2, 'InvSync', $3::numeric, $3::numeric, 0, '[]'::jsonb, 'issued', 'booking')",
    )
    .bind(&invoice_number)
    .bind(booking_id)
    .bind(total)
    .execute(pool)
    .await
    .expect("insert invoice");
    Fixture {
        booking_id,
        invoice_number,
    }
}

async fn invoice(pool: &PgPool, f: &Fixture) -> (String, String, String, String) {
    let row = sqlx::query(
        "SELECT status, total_amount::text AS total, paid_amount::text AS paid, balance_due::text AS bal \
         FROM invoices WHERE invoice_number = $1",
    )
    .bind(&f.invoice_number)
    .fetch_one(pool)
    .await
    .expect("invoice row");
    (
        row.get("status"),
        row.get("total"),
        row.get("paid"),
        row.get("bal"),
    )
}

fn t(s: &str) -> String {
    s.to_string()
}

#[tokio::test]
async fn payment_lifecycle_keeps_invoice_in_step() {
    isolated(|pool| async move {
        let f = fixture(&pool, "PAY", "100.00").await;
        assert_eq!(invoice(&pool, &f).await.0, "issued");

        let pay_id: i64 = sqlx::query_scalar(
            "INSERT INTO payments (booking_id, amount, payment_method, status, payment_type) \
         VALUES ($1, 100, 'Cash', 'completed', 'booking') RETURNING id",
        )
        .bind(f.booking_id)
        .fetch_one(&pool)
        .await
        .expect("insert payment");
        assert_eq!(
            invoice(&pool, &f).await,
            (t("paid"), t("100.00"), t("100.00"), t("0.00"))
        );

        // Extension / rate change raises the booking total: invoice follows and reopens.
        sqlx::query("UPDATE bookings SET total_amount = 150, subtotal = 150 WHERE id = $1")
            .bind(f.booking_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            invoice(&pool, &f).await,
            (t("issued"), t("150.00"), t("100.00"), t("50.00"))
        );

        // Manager corrects the posted amount.
        sqlx::query("UPDATE payments SET amount = 150 WHERE id = $1")
            .bind(pay_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(invoice(&pool, &f).await.0, "paid");

        // Method correction leaves settlement unchanged.
        sqlx::query("UPDATE payments SET payment_method = 'Debit Card' WHERE id = $1")
            .bind(pay_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            invoice(&pool, &f).await,
            (t("paid"), t("150.00"), t("150.00"), t("0.00"))
        );

        // Voiding the payment reopens the invoice.
        sqlx::query("UPDATE payments SET status = 'void' WHERE id = $1")
            .bind(pay_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            invoice(&pool, &f).await,
            (t("issued"), t("150.00"), t("0.00"), t("150.00"))
        );

        // Voiding the booking voids its invoice; reactivating restores it.
        sqlx::query("UPDATE bookings SET status = 'voided' WHERE id = $1")
            .bind(f.booking_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(invoice(&pool, &f).await.0, "void");
        sqlx::query("UPDATE bookings SET status = 'checked_out' WHERE id = $1")
            .bind(f.booking_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(invoice(&pool, &f).await.0, "issued");
    })
    .await;
}

#[tokio::test]
async fn extra_bed_and_tourism_tax_changes_update_invoice_total() {
    isolated(|pool| async move {
        let f = fixture(&pool, "EXTRA", "100.00").await;
        // Tourism tax is derived from the guest by a trigger, so mark the guest foreign.
        sqlx::query(
        "UPDATE guests SET tourism_type = 'foreign' WHERE id = (SELECT guest_id FROM bookings WHERE id = $1)",
    )
    .bind(f.booking_id)
    .execute(&pool)
    .await
    .unwrap();
        sqlx::query(
        "UPDATE bookings SET extra_bed_count = 1, extra_bed_charge = 30, is_tourist = true WHERE id = $1",
    )
    .bind(f.booking_id)
    .execute(&pool)
    .await
    .unwrap();
        let tax: String =
            sqlx::query_scalar("SELECT tourism_billable_amount::text FROM bookings WHERE id = $1")
                .bind(f.booking_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_ne!(tax, "0.00", "foreign guest should carry tourism tax");
        let expected = format!("{:.2}", 130.0 + tax.parse::<f64>().unwrap());
        let (_, total, _, _) = invoice(&pool, &f).await;
        assert_eq!(total, expected);
    }).await;
}

#[tokio::test]
async fn city_ledger_invoice_stays_open_until_ledger_payment() {
    isolated(|pool| async move {
        let f = fixture(&pool, "LEDGER", "105.00").await;
        sqlx::query(
        "INSERT INTO customer_ledgers (company_name, description, expense_type, amount, booking_id, \
            post_type, status, invoice_number) \
         VALUES ('InvSync Co', 'room', 'room', 105, $1, 'room_charge', 'pending', $2)",
    )
    .bind(f.booking_id)
    .bind(&f.invoice_number)
    .execute(&pool)
    .await
    .expect("insert ledger");
        assert_eq!(
            invoice(&pool, &f).await,
            (t("issued"), t("105.00"), t("0.00"), t("105.00"))
        );

        sqlx::query(
            "UPDATE customer_ledgers SET paid_amount = 105, status = 'paid' WHERE booking_id = $1",
        )
        .bind(f.booking_id)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            invoice(&pool, &f).await,
            (t("paid"), t("105.00"), t("105.00"), t("0.00"))
        );
    }).await;
}

#[tokio::test]
async fn sync_never_touches_payments_or_bookings() {
    isolated(|pool| async move {
        let f = fixture(&pool, "SAFE", "100.00").await;
        sqlx::query(
            "INSERT INTO payments (booking_id, amount, payment_method, status, payment_type) \
         VALUES ($1, 40, 'Cash', 'completed', 'booking')",
        )
        .bind(f.booking_id)
        .execute(&pool)
        .await
        .unwrap();
        let q = "SELECT b.total_amount::text, b.status::text, COALESCE(b.payment_status, '')::text FROM bookings b WHERE b.id = $1";
        let before: (String, String, String) = sqlx::query_as(q)
            .bind(f.booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        sqlx::query("SELECT public.sync_booking_invoice($1)")
            .bind(f.booking_id)
            .execute(&pool)
            .await
            .unwrap();
        let after: (String, String, String) = sqlx::query_as(q)
            .bind(f.booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(before, after);
        let pays: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payments WHERE booking_id = $1 AND amount = 40 AND status = 'completed'",
    )
    .bind(f.booking_id)
    .fetch_one(&pool)
    .await
    .unwrap();
        assert_eq!(pays, 1);
        assert_eq!(
            invoice(&pool, &f).await,
            (t("issued"), t("100.00"), t("40.00"), t("60.00"))
        );
    }).await;
}
