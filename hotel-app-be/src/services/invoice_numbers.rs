//! Invoice number generation
//!
//! Generates monotonically-increasing invoice numbers via the atomic,
//! rollback-safe PostgreSQL `public.next_document_number('INVOICE', ...)`
//! allocator (`number_sequences` / `number_sequence_counters`).

use std::collections::BTreeMap;

use chrono::NaiveDate;

use crate::core::db::{DbPool, DbTransaction};
use crate::core::error::ApiError;
use crate::repositories::invoice_numbers as repo;

/// Allocate the next invoice number inside an active transaction via
/// `public.next_document_number('INVOICE', CURRENT_DATE)`. Row locking on
/// `number_sequence_counters` serializes concurrent callers per period and
/// automatically rolls back on transaction abort.
pub async fn next_invoice_number_tx(tx: &mut DbTransaction<'_>) -> Result<String, ApiError> {
    next_invoice_number(&mut **tx).await
}

/// Allocate the next invoice number for the current hotel business date.
pub async fn next_invoice_number<'e, E>(executor: E) -> Result<String, ApiError>
where
    E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
{
    sqlx::query_scalar("SELECT public.next_document_number('INVOICE', CURRENT_DATE)")
        .fetch_one(executor)
        .await
        .map_err(ApiError::from)
}

/// Backfill invoice rows for any eligible booking that doesn't yet have one.
///
/// Each backfilled invoice gets a number in the new `INV-YYYYMM-XXXX` format,
/// where `YYYYMM` is derived from the booking's `created_at`. Sequence numbers
/// continue from whatever already exists for that month, so this is safe to
/// run repeatedly — it only inserts where no invoice row exists. Takes the
/// per-month advisory lock per month to stay race-free against concurrent
/// checkout/city-ledger allocations.
///
/// Returns the number of invoices created.
pub async fn backfill_missing_booking_invoices(pool: &DbPool) -> Result<usize, ApiError> {
    let rows = repo::bookings_missing_invoices(pool).await?;
    if rows.is_empty() {
        return Ok(0);
    }

    // Group ordered booking IDs by YYYYMM so each month executes one locked
    // set-based INSERT instead of opening thousands of serial transactions at boot.
    let mut by_month: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for (booking_id, yyyymm) in rows {
        by_month.entry(yyyymm).or_default().push(booking_id);
    }

    let mut inserted = 0usize;
    for (yyyymm, booking_ids) in by_month {
        let business_date =
            parse_yyyymm_date(&yyyymm).unwrap_or_else(|| chrono::Utc::now().date_naive());

        let result: Result<u64, ApiError> = async {
            let mut tx = pool.begin().await.map_err(ApiError::from)?;
            let res = sqlx::query(
                r#"
                WITH target AS MATERIALIZED (
                    SELECT u.booking_id, u.ord
                    FROM UNNEST($1::bigint[]) WITH ORDINALITY AS u(booking_id, ord)
                    INNER JOIN bookings b ON b.id = u.booking_id
                    WHERE NOT EXISTS (SELECT 1 FROM invoices i WHERE i.booking_id = b.id)
                    ORDER BY u.ord
                ),
                numbered AS (
                    SELECT t.booking_id,
                           public.next_document_number('INVOICE', $2) AS invoice_number
                    FROM target t
                ),
                booking_paid AS (
                    SELECT b.id AS booking_id,
                           b.total_amount + COALESCE(b.tourism_tax_amount, 0) + COALESCE(b.extra_bed_charge, 0) AS invoice_total,
                           COALESCE(
                               bk_charge.paid_amount,
                               GREATEST(
                                   COALESCE(SUM(p.amount - COALESCE(p.refund_amount, 0)) FILTER (
                                       WHERE p.status = 'completed'
                                         AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                                   ), 0)
                                   - GREATEST(
                                       COALESCE(SUM(p.amount) FILTER (
                                           WHERE p.status <> 'void'
                                             AND COALESCE(p.payment_type, 'booking') = 'refund'
                                             AND COALESCE(p.notes, '') LIKE 'Room charge refunded%'
                                       ), 0)
                                       - COALESCE(SUM(GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0)) FILTER (
                                           WHERE p.status = 'refunded'
                                             AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                                       ), 0),
                                       0
                                   ),
                                   0
                               )
                           ) AS completed_paid
                    FROM bookings b
                    INNER JOIN numbered n ON n.booking_id = b.id
                    LEFT JOIN LATERAL (
                        SELECT cl.paid_amount
                        FROM customer_ledgers cl
                        WHERE cl.booking_id = b.id
                          AND cl.post_type = 'room_charge'
                          AND cl.status <> 'void'
                          AND cl.void_at IS NULL
                          AND COALESCE(cl.is_reversal, FALSE) = FALSE
                        ORDER BY cl.created_at DESC
                        LIMIT 1
                    ) bk_charge ON TRUE
                    LEFT JOIN payments p ON p.booking_id = b.id
                    GROUP BY b.id, b.total_amount, b.tourism_tax_amount, b.extra_bed_charge, bk_charge.paid_amount
                )
                INSERT INTO invoices (
                    invoice_number, booking_id, bill_to_guest_id, billing_name, billing_email,
                    subtotal, tax_amount, discount_amount, total_amount, paid_amount,
                    line_items, status, invoice_type
                )
                SELECT n.invoice_number,
                       b.id,
                       b.guest_id,
                       CASE
                           WHEN NULLIF(BTRIM(g.first_name), '') IS NOT NULL
                            AND NULLIF(BTRIM(g.last_name), '') IS NOT NULL
                           THEN BTRIM(g.first_name) || ' ' || BTRIM(g.last_name)
                           ELSE COALESCE(BTRIM(g.nick_name), '')
                       END,
                       g.email,
                       COALESCE(b.subtotal, b.total_amount + COALESCE(b.discount_amount, 0))
                           + COALESCE(b.extra_bed_charge, 0),
                       COALESCE(b.tourism_tax_amount, 0),
                       COALESCE(b.discount_amount, 0),
                       bp.invoice_total,
                       LEAST(GREATEST(bp.completed_paid, 0), GREATEST(bp.invoice_total, 0)),
                       '[]'::jsonb,
                       CASE
                           WHEN bp.invoice_total <= 0 OR bp.completed_paid >= bp.invoice_total
                           THEN 'paid'
                           ELSE 'issued'
                       END,
                       'booking'
                FROM numbered n
                INNER JOIN bookings b ON b.id = n.booking_id
                INNER JOIN guests g ON b.guest_id = g.id
                INNER JOIN booking_paid bp ON bp.booking_id = b.id
                ORDER BY n.invoice_number
                "#,
            )
            .bind(&booking_ids)
            .bind(business_date)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
            tx.commit().await.map_err(ApiError::from)?;
            Ok(res.rows_affected())
        }
        .await;

        match result {
            Ok(count) => inserted += count as usize,
            Err(e) => {
                log::warn!("Failed to backfill invoices for month {}: {}", yyyymm, e);
            }
        }
    }

    Ok(inserted)
}

/// Backfill `customer_ledgers.due_date` for any rows where it's NULL.
///
/// Uses the linked company's `payment_terms_days` (falling back to
/// `default_payment_terms_days`) and adds it to the row's
/// `posting_date`/`invoice_date`/`created_at` (in that order of preference).
/// Idempotent — only touches rows where `due_date IS NULL`.
pub async fn backfill_missing_ledger_due_dates(pool: &DbPool) -> Result<usize, ApiError> {
    repo::backfill_ledger_due_dates(pool).await
}

fn parse_yyyymm_date(yyyymm: &str) -> Option<NaiveDate> {
    if yyyymm.len() != 6 {
        return None;
    }
    let year: i32 = yyyymm[..4].parse().ok()?;
    let month: u32 = yyyymm[4..6].parse().ok()?;
    NaiveDate::from_ymd_opt(year, month, 1)
}
