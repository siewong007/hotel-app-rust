//! Payment repository for database operations

use crate::constants::PaymentStatus;
use crate::core::db::{DbPool, DbRow, DbTransaction, decimal_to_db, hotel_today};
use crate::core::error::ApiError;
use crate::models::row_mappers;
use crate::models::{
    Invoice, PaidOnlineBookingRoomAssignment, Payment, PaymentBookingStay, PaymentEntryRow,
    PaymentReceiptFile, PaymentRequest, PaymentRoomPricing, PaymentSummary,
    PaymentWorkflowSummaryRow, PendingPaymentEntry, RecordPaymentRequest, UpdatePaymentRequest,
};
use rust_decimal::Decimal;
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::fmt::Write;

pub struct PaymentRepository;

/// Business dates (hotel timezone, the night-audit journal's bucketing)
/// around one payment row.
const PAYMENT_BUSINESS_DAYS_SQL: &str = r#"
    WITH tz AS (
        SELECT COALESCE(
            NULLIF(TRIM((SELECT value FROM system_settings WHERE key = 'timezone')), ''),
            'UTC'
        ) AS zone
    )
    SELECT (p.created_at AT TIME ZONE tz.zone)::date AS payment_day,
           (CURRENT_TIMESTAMP AT TIME ZONE tz.zone)::date AS today,
           (SELECT MAX(n.audit_date) FROM night_audit_runs n WHERE n.status = 'completed') AS last_closed,
           p.void_reversal_date
    FROM payments p CROSS JOIN tz
    WHERE p.id = $1
"#;

#[derive(Debug, Clone, Copy)]
pub(crate) struct PaymentBusinessDays {
    pub payment_day: chrono::NaiveDate,
    pub today: chrono::NaiveDate,
    pub last_closed: Option<chrono::NaiveDate>,
    pub void_reversal_date: Option<chrono::NaiveDate>,
}

impl PaymentBusinessDays {
    fn is_closed(&self, day: chrono::NaiveDate) -> bool {
        self.last_closed.is_some_and(|closed| day <= closed)
    }

    /// See [`PaymentRepository::void_reversal_date_tx`].
    pub fn reversal_date(&self) -> Option<chrono::NaiveDate> {
        let closed = self.last_closed?;
        if self.payment_day > closed {
            return None;
        }
        let first_open = closed.succ_opt().unwrap_or(closed);
        Some(self.today.max(first_open))
    }

    /// The read-only void preview for this payment. Shares
    /// [`Self::reversal_date`] with the real void so the two cannot drift.
    pub fn void_preview(&self, payment_id: i64) -> crate::models::PaymentVoidPreview {
        let reversal_date = self.reversal_date();
        crate::models::PaymentVoidPreview {
            payment_id,
            original_business_date: self.payment_day,
            day_closed: reversal_date.is_some(),
            last_closed_audit_date: self.last_closed,
            reversal_date,
        }
    }

    /// Whether un-voiding this row would change a closed day's journal.
    pub fn restore_touches_closed_day(&self) -> bool {
        match self.void_reversal_date {
            Some(reversal) => self.is_closed(reversal),
            None => self.is_closed(self.payment_day),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PaymentDateAdjustmentMeta {
    pub previous_day: chrono::NaiveDate,
    pub target_day: chrono::NaiveDate,
    pub moved_from_closed_audit_day: bool,
    pub moved_to_closed_audit_day: bool,
    pub last_closed_audit_date: Option<chrono::NaiveDate>,
}

#[derive(sqlx::FromRow)]
struct GeneratedInvoiceBookingDetailsRow {
    booking_id: i64,
    guest_id: i64,
    customer_name: String,
    customer_email: Option<String>,
    customer_phone: Option<String>,
    check_in: chrono::NaiveDate,
    check_out: chrono::NaiveDate,
    room_id: i64,
    room_number: String,
    room_type: String,
    subtotal: Decimal,
    discount_amount: Decimal,
    room_rate: Decimal,
}

/// Column values for a `status='pending'` payment row.
pub struct PendingPaymentValues<'a> {
    pub booking_id: i64,
    pub guest_id: i64,
    pub amount: Decimal,
    pub currency: &'a str,
    pub payment_method: &'a str,
    pub payment_gateway: Option<&'a str>,
    pub gateway_order_id: Option<&'a str>,
    pub description: Option<&'a str>,
    pub created_by: Option<i64>,
}

pub struct RecordedPayment {
    pub row: PaymentEntryRow,
    pub was_inserted: bool,
}

pub struct CompletedPayment {
    pub payment: Payment,
    pub was_inserted: bool,
}

impl PaymentRepository {
    pub fn canonical_payment_fingerprint(
        booking_id: i64,
        amount: Option<Decimal>,
        payment_method: &str,
        payment_type: &str,
        transaction_reference: Option<&str>,
        notes: Option<&str>,
        payment_date: Option<&str>,
    ) -> String {
        fn append_field(payload: &mut String, name: &str, value: Option<&str>) {
            payload.push_str(name);
            payload.push(':');
            match value {
                Some(value) => {
                    payload.push('S');
                    payload.push(':');
                    payload.push_str(&value.len().to_string());
                    payload.push(':');
                    payload.push_str(value);
                }
                None => payload.push('N'),
            }
            payload.push('|');
        }

        let normalized_amount = amount.map(|value| value.normalize().to_string());
        let mut payload = String::new();
        append_field(&mut payload, "booking_id", Some(&booking_id.to_string()));
        append_field(&mut payload, "amount", normalized_amount.as_deref());
        append_field(&mut payload, "payment_method", Some(payment_method));
        append_field(&mut payload, "payment_type", Some(payment_type));
        append_field(&mut payload, "transaction_reference", transaction_reference);
        append_field(&mut payload, "notes", notes);
        append_field(&mut payload, "payment_date", payment_date);

        let digest = Sha256::digest(payload.as_bytes());
        let mut fingerprint = String::with_capacity(64);
        for byte in digest.iter() {
            write!(&mut fingerprint, "{byte:02x}").expect("writing to a String cannot fail");
        }
        fingerprint
    }

    pub async fn lock_booking_for_payment_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<(), ApiError> {
        let booking_id: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT id FROM bookings WHERE id = {} FOR UPDATE",
            crate::param!(1)
        )))
        .bind(booking_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        if booking_id.is_none() {
            return Err(ApiError::NotFound("Booking not found".to_string()));
        }

        Ok(())
    }

    pub(crate) async fn ensure_business_date_open_tx(
        tx: &mut DbTransaction<'_>,
        business_date: chrono::NaiveDate,
    ) -> Result<(), ApiError> {
        let closed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM night_audit_runs WHERE audit_date >= $1 AND status = 'completed')",
        )
        .bind(business_date)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        if closed {
            return Err(ApiError::BadRequest(format!(
                "Night audit has already closed {business_date}; cannot record a payment into a closed business day"
            )));
        }
        Ok(())
    }

    /// Read the current booking status after `lock_booking_for_payment_tx` has
    /// serialized payment work for this booking.
    pub async fn booking_status_for_payment_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<String, ApiError> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT status FROM bookings WHERE id = {}",
            crate::param!(1)
        )))
        .bind(booking_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))
    }

    pub async fn find_idempotent_payment_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        idempotency_key: &str,
    ) -> Result<Option<PaymentEntryRow>, ApiError> {
        let sql = format!(
            r#"
            SELECT id, booking_id, amount::text AS total_amount, payment_method, payment_type,
                   status AS payment_status, transaction_id AS transaction_reference, notes,
                   created_at::date::text AS payment_date, created_at, idempotency_fingerprint
            FROM payments
            WHERE booking_id = {} AND idempotency_key = {}
            LIMIT 1
            "#,
            crate::param!(1),
            crate::param!(2)
        );

        sqlx::query_as::<_, PaymentEntryRow>(sqlx::AssertSqlSafe(&*sql))
            .bind(booking_id)
            .bind(idempotency_key)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn lock_transaction_references_tx(
        tx: &mut DbTransaction<'_>,
        transaction_references: &[&str],
    ) -> Result<(), ApiError> {
        let mut references: Vec<&str> = transaction_references
            .iter()
            .copied()
            .filter(|value| !value.is_empty())
            .collect();
        references.sort_unstable();
        references.dedup();
        let lock_sql = format!(
            "SELECT pg_advisory_xact_lock(hashtextextended({}, 0))",
            crate::param!(1)
        );
        for transaction_reference in references {
            sqlx::query(sqlx::AssertSqlSafe(&*lock_sql))
                .bind(transaction_reference)
                .execute(&mut **tx)
                .await
                .map_err(ApiError::from)?;
        }
        Ok(())
    }

    /// Rows that could plausibly be a replay of an incoming payment carrying
    /// `transaction_reference`.
    ///
    /// Scope stays GLOBAL — a reference is provenance, and the same one must not
    /// be credited to two bookings — but KEYED rows only.
    ///
    /// A row written before idempotency existed has a NULL fingerprint, so
    /// `None == Some(fingerprint)` can never hold: scanning those could only
    /// ever conflict, never replay. `transaction_id` is free-text with just a
    /// plain index, and history reuses receipt-book numbers ("003589") and
    /// standing labels ("Tourism Tax") — 654 rows carry a reference, 62 values
    /// are already duplicated, and all 3591 rows predate the fingerprint. So
    /// including them made a legitimate new payment that happened to reuse any
    /// historical reference unrecordable at any amount, permanently and with no
    /// remedy in the error.
    ///
    /// Skipping them loses no protection that ever functioned: they carry no key
    /// to replay against, so retry-collapsing was never possible for them, and
    /// overpayment remains bounded by the outstanding-balance check.
    pub async fn list_keyed_reference_payments_tx(
        tx: &mut DbTransaction<'_>,
        transaction_reference: &str,
    ) -> Result<Vec<PaymentEntryRow>, ApiError> {
        let sql = format!(
            r#"
            SELECT id, booking_id, amount::text AS total_amount, payment_method, payment_type,
                   status AS payment_status, transaction_id AS transaction_reference, notes,
                   created_at::date::text AS payment_date, created_at, idempotency_fingerprint
            FROM payments
            WHERE transaction_id = {} AND idempotency_fingerprint IS NOT NULL
            ORDER BY id
            "#,
            crate::param!(1)
        );
        sqlx::query_as::<_, PaymentEntryRow>(sqlx::AssertSqlSafe(&*sql))
            .bind(transaction_reference)
            .fetch_all(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    /// The booking that already owns `transaction_reference`, if another KEYED
    /// payment holds it.
    ///
    /// Keyed rows only, mirroring `list_keyed_reference_payments_tx`. Without
    /// the fingerprint filter this rejected every reference any pre-idempotency
    /// row had ever used — reception's free-text labels ("Tourism Tax",
    /// "003589") repeat across hundreds of historical rows, so editing a payment
    /// into one of them was permanently impossible. Those rows carry no key to
    /// replay against, so scanning them protected nothing.
    ///
    /// Scope stays GLOBAL: a reference is provenance, and crediting one inbound
    /// payment to two bookings would book the same money twice.
    pub async fn transaction_reference_owner_booking_tx(
        tx: &mut DbTransaction<'_>,
        transaction_reference: &str,
        payment_id: i64,
    ) -> Result<Option<i64>, ApiError> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT p.booking_id FROM payments p \
             WHERE p.transaction_id = {} AND p.id <> {} \
               AND p.idempotency_fingerprint IS NOT NULL \
               AND NOT EXISTS ( \
                   SELECT 1 \
                   FROM payments target \
                   JOIN bookings tb ON tb.id = target.booking_id \
                   JOIN bookings ob ON ob.id = p.booking_id \
                   WHERE target.id = {} \
                     AND tb.booking_group_id IS NOT NULL \
                     AND tb.booking_group_id = ob.booking_group_id \
                     AND NULLIF(BTRIM(COALESCE(target.metadata->>'group_payment_ref', '')), '') IS NOT NULL \
                     AND (target.metadata->>'group_payment_ref') = (p.metadata->>'group_payment_ref') \
               ) \
             ORDER BY p.id LIMIT 1",
            crate::param!(1),
            crate::param!(2),
            crate::param!(2)
        )))
        .bind(transaction_reference)
        .bind(payment_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    /// Human-readable identity for a booking, for error messages reception has
    /// to act on. Falls back to the id when the booking or room is missing.
    pub async fn booking_label_tx(tx: &mut DbTransaction<'_>, booking_id: i64) -> String {
        let row =
            sqlx::query_as::<_, (Option<String>, Option<String>)>(sqlx::AssertSqlSafe(format!(
                "SELECT b.booking_number, r.room_number \
             FROM bookings b LEFT JOIN rooms r ON r.id = b.room_id \
             WHERE b.id = {}",
                crate::param!(1)
            )))
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .ok()
            .flatten();

        match row {
            Some((Some(booking_number), Some(room_number))) => {
                format!("{booking_number} (room {room_number})")
            }
            Some((Some(booking_number), None)) => booking_number,
            _ => format!("#{booking_id}"),
        }
    }

    /// The 409 body for a reference that another booking already owns. Names the
    /// owner and the way out, so reception is not left guessing.
    pub async fn transaction_reference_conflict_tx(
        tx: &mut DbTransaction<'_>,
        owner_booking_id: i64,
        conflicting_booking_id: i64,
    ) -> ApiError {
        if owner_booking_id == conflicting_booking_id {
            return ApiError::Conflict(
                "This reference is already on another payment for this booking, recorded with \
                 different details. Use a different reference, or leave it blank."
                    .to_string(),
            );
        }
        let label = Self::booking_label_tx(tx, owner_booking_id).await;
        ApiError::Conflict(format!(
            "This reference is already recorded on booking {label}. A reference identifies one \
             incoming payment, so it cannot be credited to two bookings. Use a different \
             reference, or leave it blank."
        ))
    }

    pub async fn payment_booking_id(pool: &DbPool, payment_id: i64) -> Result<i64, ApiError> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT booking_id FROM payments WHERE id = {}",
            crate::param!(1)
        )))
        .bind(payment_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("Payment not found".to_string()))
    }

    pub async fn lock_payment_status_tx(
        tx: &mut DbTransaction<'_>,
        payment_id: i64,
        booking_id: i64,
    ) -> Result<Option<String>, ApiError> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT status FROM payments WHERE id = {} AND booking_id = {} FOR UPDATE",
            crate::param!(1),
            crate::param!(2)
        )))
        .bind(payment_id)
        .bind(booking_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn paid_online_booking_room_assignment(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<Option<PaidOnlineBookingRoomAssignment>, ApiError> {
        sqlx::query_as(
            r#"
                SELECT b.id AS booking_id, b.booking_number, b.guest_id,
                       COALESCE(NULLIF(g.nick_name, ''), 'Guest') AS guest_name,
                       g.email AS guest_email, r.room_number,
                       rt.name AS room_type_name, b.check_in_date, b.check_out_date
                FROM bookings b
                JOIN guests g ON g.id = b.guest_id
                JOIN rooms r ON r.id = b.room_id
                JOIN room_types rt ON rt.id = r.room_type_id
                WHERE b.id = $1
                  AND b.portal_request_id IS NOT NULL
                  AND b.payment_status = 'paid'
                  AND g.email IS NOT NULL AND TRIM(g.email) <> ''
                  AND EXISTS (
                      SELECT 1 FROM payments p
                      WHERE p.booking_id = b.id AND p.status = 'completed'
                        AND p.payment_method IN ('card', 'duitnow', 'online_banking')
                  )
            "#,
        )
        .bind(booking_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)
    }

    const RECOMPUTE_BOOKING_PAYMENT_STATUS_SQL: &str = r#"
    UPDATE bookings AS b
    SET payment_status = CASE
        WHEN b.status IN ('voided', 'comp_void') THEN 'void'
        WHEN (b.total_amount + COALESCE(b.tourism_tax_amount, 0)
                + COALESCE(b.extra_bed_charge, 0)) <= 0 THEN 'paid'
        WHEN pay.net_paid
             >= (b.total_amount + COALESCE(b.tourism_tax_amount, 0)
                + COALESCE(b.extra_bed_charge, 0)) THEN 'paid'
        WHEN pay.net_paid > 0 THEN 'partial'
        ELSE 'unpaid'
    END,
    updated_at = CURRENT_TIMESTAMP
    FROM (
        SELECT GREATEST(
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
        ) AS net_paid
        FROM payments p
        WHERE p.booking_id = $1
    ) AS pay
    WHERE b.id = $1
"#;

    pub async fn recompute_booking_payment_status(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(Self::RECOMPUTE_BOOKING_PAYMENT_STATUS_SQL)
            .bind(booking_id)
            .execute(pool)
            .await
            .map_err(ApiError::from)?;

        Ok(())
    }

    pub async fn recompute_booking_payment_status_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(Self::RECOMPUTE_BOOKING_PAYMENT_STATUS_SQL)
            .bind(booking_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;

        Ok(())
    }

    pub async fn payment_booking_stay<'e, E>(
        executor: E,
        booking_id: i64,
    ) -> Result<PaymentBookingStay, ApiError>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        let room_id: i64 = sqlx::query_scalar("SELECT room_id FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(executor)
            .await
            .map_err(ApiError::from)?;

        Ok(PaymentBookingStay { room_id })
    }

    pub async fn room_pricing<'e, E>(
        executor: E,
        room_id: i64,
    ) -> Result<PaymentRoomPricing, ApiError>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        let row = sqlx::query(
            r#"
            SELECT rt.keycard_deposit_amount, rt.service_charge_percentage
            FROM rooms r
            JOIN room_types rt ON r.room_type_id = rt.id
            WHERE r.id = $1
            "#,
        )
        .bind(room_id)
        .fetch_one(executor)
        .await
        .map_err(ApiError::from)?;

        Ok(PaymentRoomPricing {
            keycard_deposit: row_mappers::get_decimal(&row, "keycard_deposit_amount"),
            service_charge_percentage: row_mappers::get_decimal(&row, "service_charge_percentage"),
        })
    }

    pub async fn create_completed_payment_tx(
        tx: &mut DbTransaction<'_>,
        user_id: i64,
        request: &PaymentRequest,
        summary: &PaymentSummary,
        payment_gateway: Option<&str>,
    ) -> Result<CompletedPayment, ApiError> {
        let payment_method = request.payment_method.to_string();
        let fingerprint = Self::canonical_payment_fingerprint(
            request.booking_id,
            request.amount.and_then(Decimal::from_f64_retain),
            &payment_method,
            "booking",
            request.transaction_reference.as_deref(),
            request.notes.as_deref(),
            None,
        );

        if let Some(transaction_reference) = request
            .transaction_reference
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            Self::lock_transaction_references_tx(tx, &[transaction_reference]).await?;
            let mut matches =
                Self::list_keyed_reference_payments_tx(tx, transaction_reference).await?;
            if matches.len() > 1 {
                return Err(ApiError::Conflict(
                    "Transaction reference has multiple existing payment owners".to_string(),
                ));
            }
            if let Some(existing) = matches.pop() {
                if existing.idempotency_fingerprint.as_deref() != Some(fingerprint.as_str()) {
                    return Err(Self::transaction_reference_conflict_tx(
                        tx,
                        existing.booking_id,
                        request.booking_id,
                    )
                    .await);
                }

                let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "SELECT id, booking_id, processed_by, created_by, payment_method, status, amount, \
                     transaction_id, payment_gateway, card_last_four, card_brand, notes, created_at, \
                     idempotency_key, idempotency_fingerprint \
                     FROM payments WHERE id = {}",
                    crate::param!(1)
                )))
                .bind(existing.id)
                .fetch_one(&mut **tx)
                .await
                .map_err(ApiError::from)?;
                let mut payment = row_mappers::row_to_payment(&row);
                payment.subtotal = summary.subtotal;
                payment.service_charge = summary.service_charge;
                payment.tax_amount = summary.tax_amount;
                payment.keycard_deposit = summary.keycard_deposit;
                return Ok(CompletedPayment {
                    payment,
                    was_inserted: false,
                });
            }
        }

        if let Some(existing) =
            Self::find_idempotent_payment_tx(tx, request.booking_id, &request.idempotency_key)
                .await?
        {
            if existing.idempotency_fingerprint.as_deref() != Some(fingerprint.as_str()) {
                return Err(ApiError::Conflict(
                    "Idempotency key was already used with different payment data".to_string(),
                ));
            }

            let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                "SELECT id, booking_id, processed_by, created_by, payment_method, status, amount, \
                 transaction_id, payment_gateway, card_last_four, card_brand, notes, created_at, \
                 idempotency_key, idempotency_fingerprint \
                 FROM payments WHERE id = {}",
                crate::param!(1)
            )))
            .bind(existing.id)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)?;
            let mut payment = row_mappers::row_to_payment(&row);
            payment.subtotal = summary.subtotal;
            payment.service_charge = summary.service_charge;
            payment.tax_amount = summary.tax_amount;
            payment.keycard_deposit = summary.keycard_deposit;

            return Ok(CompletedPayment {
                payment,
                was_inserted: false,
            });
        }

        // Reject a second completed payment for the booking. The real column is
        // `status` (there is no `payment_status` column); placeholders are
        // cfg-gated for each engine.
        let existing_sql = "SELECT id FROM payments WHERE booking_id = $1 AND status = $2 \
             AND COALESCE(payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage') LIMIT 1";
        let existing_payment: Option<i64> = sqlx::query_scalar(existing_sql)
            .bind(request.booking_id)
            .bind(PaymentStatus::Completed.to_string())
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;

        if existing_payment.is_some() {
            return Err(ApiError::BadRequest(
                "A completed payment already exists for this booking".to_string(),
            ));
        }

        // The `payments` table stores a single `amount`; the summary breakdown
        // (subtotal/service_charge/tax/keycard) has no columns to persist to, so
        // only the total is stored. Column sets diverge per engine (mirroring
        // `insert_payment`/`insert_pending_payment_tx`): postgres carries the
        // card + gateway columns and uses `transaction_id`/`notes`/`created_by`;
        // `reference_number`/`description`/`processed_by`.

        let insert_sql = format!(
            r#"
            INSERT INTO payments (
                uuid, booking_id, amount, payment_method, payment_type, status,
                transaction_id, card_last_four, card_brand, payment_gateway, notes, created_by,
                idempotency_key, idempotency_fingerprint
            )
            VALUES (gen_uuidv7(), {}, {}, {}, 'booking', 'completed', {}, {}, {}, {}, {}, {}, {}, {})
            RETURNING id, created_at
            "#,
            crate::param!(1),
            crate::param!(2),
            crate::param!(3),
            crate::param!(4),
            crate::param!(5),
            crate::param!(6),
            crate::param!(7),
            crate::param!(8),
            crate::param!(9),
            crate::param!(10),
            crate::param!(11),
        );
        let (id, created_at): (i64, chrono::DateTime<chrono::Utc>) =
            sqlx::query_as(sqlx::AssertSqlSafe(&*insert_sql))
                .bind(request.booking_id)
                .bind(decimal_to_db(summary.total_amount))
                .bind(&payment_method)
                .bind(&request.transaction_reference)
                .bind(&request.card_last_four)
                .bind(&request.card_brand)
                .bind(payment_gateway)
                .bind(&request.notes)
                .bind(user_id)
                .bind(&request.idempotency_key)
                .bind(&fingerprint)
                .fetch_one(&mut **tx)
                .await
                .map_err(ApiError::from)?;

        // Build the response directly from known inputs. The breakdown fields
        // (subtotal/service_charge/tax/keycard) and bank_name/account_reference
        // are surfaced from the request/summary even though the DB has nowhere to
        // persist them — they were never actually stored by this path.
        Ok(CompletedPayment {
            was_inserted: true,
            payment: Payment {
                id,
                booking_id: request.booking_id,
                user_id: Some(user_id),
                payment_method,
                payment_status: PaymentStatus::Completed.to_string(),
                subtotal: summary.subtotal,
                service_charge: summary.service_charge,
                tax_amount: summary.tax_amount,
                keycard_deposit: summary.keycard_deposit,
                total_amount: summary.total_amount,
                transaction_reference: request.transaction_reference.clone(),
                payment_gateway: payment_gateway.map(|s| s.to_string()),
                card_last_four: request.card_last_four.clone(),
                card_brand: request.card_brand.clone(),
                bank_name: request.bank_name.clone(),
                account_reference: request.account_reference.clone(),
                notes: request.notes.clone(),
                created_at,
                idempotency_key: Some(request.idempotency_key.clone()),
                idempotency_fingerprint: Some(fingerprint),
            },
        })
    }

    pub async fn record_payment(
        tx: &mut sqlx::Transaction<'_, crate::core::db::DbDatabase>,
        user_id: i64,
        request: &RecordPaymentRequest,
        amount: Decimal,
        payment_type: &str,
        created_at_override: Option<&str>,
    ) -> Result<RecordedPayment, ApiError> {
        let row = Self::insert_payment(
            &mut **tx,
            user_id,
            request,
            amount,
            payment_type,
            created_at_override,
        )
        .await?;

        Ok(RecordedPayment {
            row,
            was_inserted: true,
        })
    }

    pub async fn insert_payment<'e, E>(
        executor: E,
        user_id: i64,
        request: &RecordPaymentRequest,
        amount: Decimal,
        payment_type: &str,
        created_at_override: Option<&str>,
    ) -> Result<PaymentEntryRow, ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        let fingerprint = Self::canonical_payment_fingerprint(
            request.booking_id,
            Some(amount),
            &request.payment_method,
            payment_type,
            request.transaction_reference.as_deref(),
            request.notes.as_deref(),
            request.payment_date.as_deref(),
        );
        let sql = if created_at_override.is_some() {
            format!(
                r#"
            INSERT INTO payments (
                uuid, booking_id, amount, payment_method, payment_type,
                status, transaction_id, notes, created_by, created_at,
                idempotency_key, idempotency_fingerprint
            )
            VALUES (gen_uuidv7(), {}, {}, {}, {}, 'completed', {}, {}, {}, {}::timestamptz, {}, {})
            RETURNING id, booking_id, amount::text AS total_amount, refund_amount::text AS refund_amount, payment_method, payment_type,
                      status AS payment_status, transaction_id AS transaction_reference, notes,
                      created_at::date::text AS payment_date, created_at
            "#,
                crate::param!(1),
                crate::param!(2),
                crate::param!(3),
                crate::param!(4),
                crate::param!(5),
                crate::param!(6),
                crate::param!(7),
                crate::param!(8),
                crate::param!(9),
                crate::param!(10),
            )
        } else {
            format!(
                r#"
            INSERT INTO payments (
                uuid, booking_id, amount, payment_method, payment_type,
                status, transaction_id, notes, created_by, created_at,
                idempotency_key, idempotency_fingerprint
            )
            VALUES (gen_uuidv7(), {}, {}, {}, {}, 'completed', {}, {}, {}, {}, {}, {})
            RETURNING id, booking_id, amount::text AS total_amount, refund_amount::text AS refund_amount, payment_method, payment_type,
                      status AS payment_status, transaction_id AS transaction_reference, notes,
                      created_at::date::text AS payment_date, created_at
            "#,
                crate::param!(1),
                crate::param!(2),
                crate::param!(3),
                crate::param!(4),
                crate::param!(5),
                crate::param!(6),
                crate::param!(7),
                crate::core::sql_compat::current_timestamp(),
                crate::param!(8),
                crate::param!(9),
            )
        };

        let mut query = sqlx::query_as::<_, PaymentEntryRow>(sqlx::AssertSqlSafe(&*sql))
            .bind(request.booking_id)
            .bind(decimal_to_db(amount))
            .bind(&request.payment_method)
            .bind(payment_type)
            .bind(&request.transaction_reference)
            .bind(&request.notes)
            .bind(user_id);

        if let Some(date) = created_at_override {
            query = query.bind(date);
        }

        query = query.bind(&request.idempotency_key).bind(&fingerprint);

        query.fetch_one(executor).await.map_err(ApiError::from)
    }

    pub async fn list_payment_entries(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<Vec<PaymentEntryRow>, ApiError> {
        let list_sql = r#"
            SELECT p.id, p.booking_id, p.amount::text AS total_amount, p.refund_amount::text AS refund_amount, p.payment_method,
                   p.payment_type, p.status AS payment_status,
                   p.transaction_id AS transaction_reference, p.notes,
                   p.created_at::date::text AS payment_date, p.created_at,
                   p.void_reason, p.voided_at,
                   COALESCE(NULLIF(TRIM(u.full_name), ''), u.username) AS voided_by_name,
                   p.void_reversal_date,
                   COALESCE(NULLIF(TRIM(approver.full_name), ''), approver.username) AS approved_by_name,
                   approval.created_at AS approved_at,
                   date_adj.previous_date AS date_adjusted_from,
                   COALESCE(NULLIF(TRIM(date_adjuster.full_name), ''), date_adjuster.username) AS date_adjusted_by_name,
                   date_adj.created_at AS date_adjusted_at,
                   date_adj.notes AS date_adjusted_notes
            FROM payments p
            LEFT JOIN users u ON u.id = p.voided_by
            -- Who approved a guest payment claim: the in-transaction
            -- `payment_approved` audit row (payments.processed_by is reused
            -- by voids, so it can't say "approved" on its own).
            LEFT JOIN LATERAL (
                SELECT al.user_id, al.created_at
                FROM audit_logs al
                WHERE al.resource_type = 'payment'
                  AND al.resource_id = p.id
                  AND al.action = 'payment_approved'
                ORDER BY al.id DESC
                LIMIT 1
            ) approval ON true
            LEFT JOIN users approver ON approver.id = approval.user_id
            LEFT JOIN LATERAL (
                SELECT al.user_id,
                       al.created_at,
                       al.details->>'previous_date' AS previous_date,
                       al.details->>'notes' AS notes
                FROM audit_logs al
                WHERE al.resource_type = 'payment'
                  AND al.resource_id = p.id
                  AND al.action = 'payment_date_adjusted'
                ORDER BY al.id DESC
                LIMIT 1
            ) date_adj ON true
            LEFT JOIN users date_adjuster ON date_adjuster.id = date_adj.user_id
            WHERE p.booking_id = $1
            ORDER BY p.created_at ASC
            "#;

        sqlx::query_as::<_, PaymentEntryRow>(list_sql)
            .bind(booking_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)
    }

    /// Insert a `pending` payment row for a guest-initiated bank-transfer claim
    /// or a pre-capture PayPal record. Returns the new payment id.
    ///
    /// The two schemas diverge: PostgreSQL carries gateway columns
    /// has neither, so it reuses `reference_number` for the gateway order id and
    /// `payment_number` (a generated uuid) for its unique key, and records the
    /// initiating `guest_id`. Both persist `payment_type='booking'` and
    /// `status='pending'`.
    pub async fn insert_pending_payment_tx(
        tx: &mut DbTransaction<'_>,
        values: PendingPaymentValues<'_>,
    ) -> Result<i64, ApiError> {
        let PendingPaymentValues {
            booking_id,
            guest_id,
            amount,
            currency,
            payment_method,
            payment_gateway,
            gateway_order_id,
            description,
            created_by,
        } = values;
        {
            let _ = guest_id;
            sqlx::query_scalar::<_, i64>(
                r#"
                INSERT INTO payments (
                    uuid, booking_id, amount, currency, payment_method, payment_type,
                    payment_gateway, gateway_payment_intent_id, status, notes, created_by
                )
                VALUES (gen_uuidv7(), $1, $2, $3, $4, 'booking', $5, $6, 'pending', $7, $8)
                RETURNING id
                "#,
            )
            .bind(booking_id)
            .bind(decimal_to_db(amount))
            .bind(currency)
            .bind(payment_method)
            .bind(payment_gateway)
            .bind(gateway_order_id)
            .bind(description)
            .bind(created_by)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
        }
    }

    /// Attach a PayPal order id to a previously inserted pending payment.
    /// `reference_number`.
    pub async fn set_payment_gateway_order(
        pool: &DbPool,
        payment_id: i64,
        order_id: &str,
    ) -> Result<(), ApiError> {
        let sql = "UPDATE payments SET gateway_payment_intent_id = $2 WHERE id = $1";
        sqlx::query(sql)
            .bind(payment_id)
            .bind(order_id)
            .execute(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    /// The PayPal order id attached to a payment, if it has one yet.
    ///
    /// A pending PayPal payment has no order id between its insert and the
    /// gateway call, so `None` here means "order not created yet", not
    /// "payment missing".
    pub async fn find_gateway_order_id(
        pool: &DbPool,
        payment_id: i64,
    ) -> Result<Option<String>, ApiError> {
        let sql = "SELECT gateway_payment_intent_id FROM payments WHERE id = $1";
        let order_id: Option<Option<String>> = sqlx::query_scalar(sql)
            .bind(payment_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(order_id.flatten())
    }

    /// Compare-and-swap a payment to `completed`, stamping `processed_at` /
    /// `processed_by`. Guarded by `status IN ('pending','processing')` so a
    /// concurrent approval collapses to `Ok(None)` (no row) instead of
    /// double-completing. If the payment's business day is already closed by a
    /// completed night audit, advance `created_at` to noon on the first open
    /// business day so approved delayed payments never land in a closed day.
    pub async fn mark_payment_completed_tx(
        tx: &mut DbTransaction<'_>,
        payment_id: i64,
        processed_by: Option<i64>,
    ) -> Result<Option<i64>, ApiError> {
        let sql = r#"
                WITH audit_ctx AS (
                    SELECT
                        COALESCE(
                            NULLIF(TRIM((SELECT value FROM system_settings WHERE key = 'timezone')), ''),
                            'UTC'
                        ) AS zone,
                        (SELECT MAX(n.audit_date) FROM night_audit_runs n WHERE n.status = 'completed') AS last_closed
                )
                UPDATE payments p
                SET status = 'completed',
                    processed_at = CURRENT_TIMESTAMP,
                    processed_by = $2,
                    created_at = CASE
                        WHEN audit_ctx.last_closed IS NOT NULL
                             AND (p.created_at AT TIME ZONE audit_ctx.zone)::date <= audit_ctx.last_closed
                        THEN ((GREATEST(audit_ctx.last_closed + 1, (CURRENT_TIMESTAMP AT TIME ZONE audit_ctx.zone)::date) + TIME '12:00:00') AT TIME ZONE audit_ctx.zone)
                        ELSE p.created_at
                    END
                FROM audit_ctx
                WHERE p.id = $1 AND p.status IN ('pending', 'processing')
                RETURNING p.id
            "#;
        sqlx::query_scalar::<_, i64>(sql)
            .bind(payment_id)
            .bind(processed_by)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    /// Compare-and-swap a `pending` payment to `void`, recording the rejection
    /// reason. PostgreSQL stores it in `failure_reason` (+ `processed_by`);
    /// it transitioned.
    pub async fn mark_payment_rejected_tx(
        tx: &mut DbTransaction<'_>,
        payment_id: i64,
        rejected_by: Option<i64>,
        reason: &str,
    ) -> Result<Option<i64>, ApiError> {
        let sql = r#"
                UPDATE payments
                SET status = 'void', failure_reason = $2,
                    processed_at = CURRENT_TIMESTAMP, processed_by = $3
                WHERE id = $1 AND status = 'pending'
                RETURNING id
            "#;
        sqlx::query_scalar::<_, i64>(sql)
            .bind(payment_id)
            .bind(reason)
            .bind(rejected_by)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    /// Compare-and-swap a payment to `failed`, recording the failure reason.
    /// Used when a gateway capture reports figures that do not match the stored
    /// pending payment (amount/currency mismatch). PostgreSQL stores the reason
    /// `status IN ('pending','processing')`. Returns the id when it transitioned.
    pub async fn mark_payment_failed_tx(
        tx: &mut DbTransaction<'_>,
        payment_id: i64,
        reason: &str,
    ) -> Result<Option<i64>, ApiError> {
        let sql = r#"
                UPDATE payments
                SET status = 'failed', failure_reason = $2,
                    processed_at = CURRENT_TIMESTAMP
                WHERE id = $1 AND status IN ('pending', 'processing')
                RETURNING id
            "#;
        sqlx::query_scalar::<_, i64>(sql)
            .bind(payment_id)
            .bind(reason)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    /// The active payment that prevents a guest from starting another booking
    /// payment. Its method and state make the returned conflict actionable.
    pub async fn active_or_completed_booking_payment_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<Option<(String, String)>, ApiError> {
        let sql = format!(
            r#"
                SELECT payment_method, status
                FROM payments
                WHERE booking_id = {}
                  AND payment_type = 'booking'
                  AND status IN ('pending', 'processing', 'completed')
                ORDER BY created_at DESC, id DESC
                LIMIT 1
            "#,
            crate::param!(1)
        );
        sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(&*sql))
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    /// A `booking`-type payment attempt that has not finished (a claim under
    /// review or an open gateway order). Completed payments are not returned:
    /// a room that is part-paid still owes its balance.
    pub async fn in_flight_booking_payment_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<Option<(String, String)>, ApiError> {
        let sql = format!(
            r#"
                SELECT payment_method, status
                FROM payments
                WHERE booking_id = {}
                  AND payment_type = 'booking'
                  AND status IN ('pending', 'processing')
                ORDER BY created_at DESC, id DESC
                LIMIT 1
            "#,
            crate::param!(1)
        );
        sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(&*sql))
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    /// Defense-in-depth for the completion path: true when the booking already
    /// has a `completed` `booking`-type payment OTHER than `exclude_payment_id`.
    /// Checked inside the completion transaction so a race that slipped past the
    /// pre-insert guard cannot double-complete a booking.
    pub async fn has_other_completed_booking_payment_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        exclude_payment_id: i64,
    ) -> Result<bool, ApiError> {
        let sql = r#"
                SELECT EXISTS(
                    SELECT 1 FROM payments
                    WHERE booking_id = $1
                      AND payment_type = 'booking'
                      AND status = 'completed'
                      AND id <> $2
                )
            "#;
        sqlx::query_scalar::<_, bool>(sql)
            .bind(booking_id)
            .bind(exclude_payment_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    /// Fetch a single payment enriched with booking + guest context, for the
    /// staff review action. Returns `None` if the id does not exist.
    pub async fn get_payment_for_review(
        pool: &DbPool,
        payment_id: i64,
    ) -> Result<Option<PendingPaymentEntry>, ApiError> {
        let sql = r#"
                SELECT p.id, p.booking_id, b.booking_number, b.guest_id AS guest_id,
                       g.nick_name AS guest_name, p.amount::text AS amount,
                       p.payment_method, p.status,
                       p.gateway_payment_intent_id AS reference, p.notes AS notes,
                       p.created_at::text AS created_at,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id) AS receipt_requested,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id AND pr.uploaded_at IS NOT NULL) AS receipt_uploaded,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id AND pr.receipt_path IS NOT NULL) AS receipt_file_available,
                       p.processed_at::text AS processed_at, reviewer.full_name AS processed_by_name,
                       p.failure_reason AS decision_reason,
                       b.check_in_date::text AS check_in_date, b.check_out_date::text AS check_out_date,
                       rm.room_number AS room_number, b.status AS booking_status
                FROM payments p
                JOIN bookings b ON b.id = p.booking_id
                LEFT JOIN guests g ON g.id = b.guest_id
                LEFT JOIN rooms rm ON rm.id = b.room_id
                LEFT JOIN users reviewer ON reviewer.id = p.processed_by
                WHERE p.id = $1
            "#;
        sqlx::query_as::<_, PendingPaymentEntry>(sql)
            .bind(payment_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)
    }

    /// Paginated list of pending payments for the staff approval queue, plus the
    /// total count for pagination controls (most-recent first).
    pub async fn list_pending_payments(
        pool: &DbPool,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<PendingPaymentEntry>, i64), ApiError> {
        let list_sql = r#"
                SELECT p.id, p.booking_id, b.booking_number, b.guest_id AS guest_id,
                       g.nick_name AS guest_name, p.amount::text AS amount,
                       p.payment_method, p.status,
                       p.gateway_payment_intent_id AS reference, p.notes AS notes,
                       p.created_at::text AS created_at,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id) AS receipt_requested,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id AND pr.uploaded_at IS NOT NULL) AS receipt_uploaded,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id AND pr.receipt_path IS NOT NULL) AS receipt_file_available,
                       p.processed_at::text AS processed_at, reviewer.full_name AS processed_by_name,
                       p.failure_reason AS decision_reason,
                       b.check_in_date::text AS check_in_date, b.check_out_date::text AS check_out_date,
                       rm.room_number AS room_number, b.status AS booking_status
                FROM payments p
                JOIN bookings b ON b.id = p.booking_id
                LEFT JOIN guests g ON g.id = b.guest_id
                LEFT JOIN rooms rm ON rm.id = b.room_id
                LEFT JOIN users reviewer ON reviewer.id = p.processed_by
                WHERE p.status = 'pending'
                ORDER BY p.created_at DESC
                LIMIT $1 OFFSET $2
            "#;

        let items = sqlx::query_as::<_, PendingPaymentEntry>(list_sql)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        let total =
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM payments WHERE status = 'pending'")
                .fetch_one(pool)
                .await
                .map_err(ApiError::from)?;

        Ok((items, total))
    }

    /// Guest-submitted bank-transfer claims still awaiting a staff decision,
    /// oldest first. Feeds reception's non-dismissable urgent alert: a claim
    /// left unanswered is auto-released as unpaid, so the queue must stay
    /// loud until every claim is approved or rejected. `created_by IS NULL`
    /// is what marks a guest (website / guest portal) submission — staff
    /// never create pending bank-transfer rows.
    pub async fn list_urgent_bank_transfer_claims(
        pool: &DbPool,
        limit: i64,
    ) -> Result<(Vec<PendingPaymentEntry>, i64), ApiError> {
        let list_sql = r#"
                SELECT p.id, p.booking_id, b.booking_number, b.guest_id AS guest_id,
                       g.nick_name AS guest_name, p.amount::text AS amount,
                       p.payment_method, p.status,
                       p.gateway_payment_intent_id AS reference, p.notes AS notes,
                       p.created_at::text AS created_at,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id) AS receipt_requested,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id AND pr.uploaded_at IS NOT NULL) AS receipt_uploaded,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id AND pr.receipt_path IS NOT NULL) AS receipt_file_available,
                       p.processed_at::text AS processed_at, NULL::text AS processed_by_name,
                       p.failure_reason AS decision_reason,
                       b.check_in_date::text AS check_in_date, b.check_out_date::text AS check_out_date,
                       rm.room_number AS room_number, b.status AS booking_status
                FROM payments p
                JOIN bookings b ON b.id = p.booking_id
                LEFT JOIN guests g ON g.id = b.guest_id
                LEFT JOIN rooms rm ON rm.id = b.room_id
                WHERE p.status = 'pending'
                  AND p.payment_method = 'bank_transfer'
                  AND p.created_by IS NULL
                ORDER BY p.created_at ASC, p.id ASC
                LIMIT $1
            "#;

        let items = sqlx::query_as::<_, PendingPaymentEntry>(list_sql)
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        let total = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM payments \
             WHERE status = 'pending' AND payment_method = 'bank_transfer' AND created_by IS NULL",
        )
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        Ok((items, total))
    }

    /// Completed and rejected guest payment claims, newest decision first.
    pub async fn list_payment_approval_history(
        pool: &DbPool,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<PendingPaymentEntry>, i64), ApiError> {
        let list_sql = r#"
                SELECT p.id, p.booking_id, b.booking_number, b.guest_id, g.nick_name AS guest_name,
                       p.amount::text AS amount, p.payment_method, p.status,
                       p.gateway_payment_intent_id AS reference, p.notes, p.created_at::text AS created_at,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id) AS receipt_requested,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id AND pr.uploaded_at IS NOT NULL) AS receipt_uploaded,
                       EXISTS(SELECT 1 FROM payment_receipt_requests pr WHERE pr.payment_id = p.id AND pr.receipt_path IS NOT NULL) AS receipt_file_available,
                       p.processed_at::text AS processed_at, reviewer.full_name AS processed_by_name, p.failure_reason AS decision_reason,
                       b.check_in_date::text AS check_in_date, b.check_out_date::text AS check_out_date,
                       rm.room_number AS room_number, b.status AS booking_status
                FROM payments p JOIN bookings b ON b.id = p.booking_id
                LEFT JOIN guests g ON g.id = b.guest_id LEFT JOIN rooms rm ON rm.id = b.room_id
                LEFT JOIN users reviewer ON reviewer.id = p.processed_by
                WHERE p.payment_method IN ('bank_transfer', 'paypal') AND p.status IN ('completed', 'void')
                ORDER BY p.processed_at DESC NULLS LAST, p.created_at DESC LIMIT $1 OFFSET $2
            "#;
        let items = sqlx::query_as::<_, PendingPaymentEntry>(list_sql)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        let total_sql = "SELECT COUNT(*) FROM payments WHERE payment_method IN ('bank_transfer', 'paypal') AND status IN ('completed', 'void')";
        let total = sqlx::query_scalar::<_, i64>(total_sql)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((items, total))
    }

    pub async fn save_receipt_file_tx(
        tx: &mut DbTransaction<'_>,
        payment_id: i64,
        path: &str,
        content_type: &str,
    ) -> Result<(), ApiError> {
        let sql = "INSERT INTO payment_receipt_requests (payment_id, uploaded_at, receipt_path, receipt_content_type) VALUES ($1, CURRENT_TIMESTAMP, $2, $3) ON CONFLICT (payment_id) DO UPDATE SET uploaded_at = CURRENT_TIMESTAMP, receipt_path = EXCLUDED.receipt_path, receipt_content_type = EXCLUDED.receipt_content_type";
        sqlx::query(sql)
            .bind(payment_id)
            .bind(path)
            .bind(content_type)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn receipt_file(
        pool: &DbPool,
        payment_id: i64,
    ) -> Result<Option<PaymentReceiptFile>, ApiError> {
        let sql = "SELECT receipt_path, receipt_content_type FROM payment_receipt_requests WHERE payment_id = $1 AND receipt_path IS NOT NULL";
        let row = sqlx::query_as::<_, (String, String)>(sql)
            .bind(payment_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.map(|(path, content_type)| PaymentReceiptFile { path, content_type }))
    }

    /// Create or refresh a receipt request for a pending bank-transfer claim.
    pub async fn request_receipt(
        pool: &DbPool,
        payment_id: i64,
        requested_by: i64,
        message: Option<&str>,
    ) -> Result<(), ApiError> {
        let sql = r#"
                INSERT INTO payment_receipt_requests (payment_id, requested_by, request_message)
                VALUES ($1, $2, $3)
                ON CONFLICT (payment_id) DO UPDATE SET
                    requested_by = EXCLUDED.requested_by,
                    request_message = EXCLUDED.request_message,
                    requested_at = CURRENT_TIMESTAMP
            "#;
        sqlx::query(sql)
            .bind(payment_id)
            .bind(requested_by)
            .bind(message)
            .execute(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    /// Pending bank-transfer claims whose requested receipt was not uploaded
    /// within the allowed 24-hour review window.
    pub async fn expired_receipt_request_payment_ids(pool: &DbPool) -> Result<Vec<i64>, ApiError> {
        let sql = "SELECT p.id FROM payments p JOIN payment_receipt_requests pr ON pr.payment_id = p.id WHERE p.status = 'pending' AND p.payment_method = 'bank_transfer' AND pr.uploaded_at IS NULL AND pr.requested_at <= CURRENT_TIMESTAMP - INTERVAL '1 day'";
        sqlx::query_scalar(sql)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)
    }

    /// Pending PayPal orders that were created but never handed to capture.
    /// `processing` is deliberately excluded because its capture result may be
    /// unknown and must never be reopened automatically.
    pub async fn expired_paypal_attempt_ids(pool: &DbPool) -> Result<Vec<i64>, ApiError> {
        let sql = "SELECT id FROM payments WHERE status = 'pending' AND payment_method = 'paypal' AND gateway_payment_intent_id IS NOT NULL AND TRIM(gateway_payment_intent_id) <> '' AND created_at <= CURRENT_TIMESTAMP - INTERVAL '10 minutes'";
        sqlx::query_scalar(sql)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn workflow_summary_row<'e, E>(
        executor: E,
        booking_id: i64,
    ) -> Result<Option<PaymentWorkflowSummaryRow>, ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        let summary_sql = r#"
            SELECT
                b.id AS booking_id,
                b.status AS booking_status,
                COALESCE(b.payment_status, 'unpaid') AS payment_status,
                b.total_amount,
                COALESCE(b.tourism_tax_amount, 0) AS tourism_tax_amount,
                COALESCE(b.extra_bed_charge, 0) AS extra_bed_charge,
                -- Money that settles the booking's charges: completed payments
                -- excluding refunds, held deposits, and forfeited deposits
                -- (a keycard deposit is collateral, not a room payment, and a
                -- forfeited one is income, not a charge payment). Deposit
                -- money is reported separately via
                -- deposit_collected/deposit_refunded.
                COALESCE((SELECT SUM(p.amount - COALESCE(p.refund_amount, 0)) FROM payments p
                    WHERE p.booking_id = b.id AND p.status = 'completed'
                      AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')), 0) AS total_paid,
                (
                    COALESCE((SELECT SUM(p.amount) FROM payments p
                        WHERE p.booking_id = b.id AND p.status <> 'void'
                          AND COALESCE(p.payment_type, 'booking') = 'refund'
                          AND COALESCE(p.notes, '') NOT LIKE 'Room charge refunded%'), 0)
                    + GREATEST(
                        COALESCE((SELECT SUM(p.amount) FROM payments p
                            WHERE p.booking_id = b.id AND p.status <> 'void'
                              AND COALESCE(p.payment_type, 'booking') = 'refund'
                              AND COALESCE(p.notes, '') LIKE 'Room charge refunded%'), 0)
                        - COALESCE((SELECT SUM(GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0)) FROM payments p
                            WHERE p.booking_id = b.id AND p.status = 'refunded'
                              AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')), 0),
                        0
                    )
                ) AS total_refunded,
                COALESCE((SELECT SUM(p.amount) FROM payments p
                    WHERE p.booking_id = b.id AND p.status = 'completed'
                      AND COALESCE(p.payment_type, 'booking') = 'deposit'), 0) AS deposit_collected,
                COALESCE((SELECT SUM(p.amount) FROM payments p
                    WHERE p.booking_id = b.id AND p.status <> 'void'
                      AND COALESCE(p.payment_type, 'booking') = 'refund'
                      AND COALESCE(p.notes, '') NOT LIKE 'Room charge refunded%'), 0) AS deposit_refunded,
                COALESCE((SELECT SUM(p.amount) FROM payments p
                    WHERE p.booking_id = b.id AND p.status = 'completed'
                      AND COALESCE(p.payment_type, 'booking') = 'deposit_forfeited'), 0) AS deposit_forfeited,
                EXISTS(SELECT 1 FROM payments p WHERE p.booking_id = b.id AND p.status = 'failed') AS has_failed_payment
            FROM bookings b
            WHERE b.id = $1
        "#;

        let row = sqlx::query(summary_sql)
            .bind(booking_id)
            .fetch_optional(executor)
            .await
            .map_err(ApiError::from)?;

        Ok(row.map(|row| map_workflow_summary_row(&row)))
    }

    /// `transaction_reference` (stored on `payments.transaction_id`) and
    /// `note` are optional staff-supplied provenance: the reference records
    /// e.g. a receipt-book number and the note is appended to the standard
    /// `Keycard deposit refund` marker as ` — {note}`.
    pub async fn refund_deposit(
        pool: &DbPool,
        user_id: i64,
        booking_id: i64,
        payment_method: &str,
        deposit_amount: Decimal,
        transaction_reference: Option<&str>,
        note: Option<&str>,
    ) -> Result<PaymentEntryRow, ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;

        // Serialize deposit refunds for this booking. The payments ledger is
        // the ONLY authority on collected deposits: `bookings.deposit_paid` /
        // `deposit_amount` are caller-editable metadata columns and must never
        // set the refund ceiling — a forged value would otherwise mint a
        // refundable deposit that was never collected.
        let booking_status: Option<String> = sqlx::query_scalar(
            "SELECT COALESCE(status, '') FROM bookings WHERE id = $1 FOR UPDATE",
        )
        .bind(booking_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        let Some(booking_status) = booking_status else {
            return Err(ApiError::NotFound("Booking not found".to_string()));
        };
        if matches!(booking_status.as_str(), "voided" | "comp_void" | "no_show") {
            return Err(ApiError::BadRequest(format!(
                "Cannot refund a deposit on a booking in '{booking_status}' status"
            )));
        }
        let today = crate::core::db::hotel_today(&mut *tx).await?;
        Self::ensure_business_date_open_tx(&mut tx, today).await?;

        // Only an active refund blocks another one: a reverted refund keeps
        // its row (status = 'void') so the disbursement stays on the books,
        // but must not stop a legitimate re-refund of the deposit. The match
        // is on payment_type + status — not the notes text — so a staff note
        // appended to the marker can never defeat the guard.
        let existing_refund: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM payments WHERE booking_id = $1 AND payment_type = 'refund' AND status = 'refunded' AND COALESCE(notes, '') NOT LIKE 'Room charge refunded%' LIMIT 1"
        )
        .bind(booking_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        if existing_refund.is_some() {
            return Err(ApiError::BadRequest("Deposit already refunded".to_string()));
        }

        // Refundable ceiling := completed deposit payments minus money already
        // refunded (status 'refunded' refund rows; 'void' reversals don't
        // count) minus forfeited deposits (completed 'deposit_forfeited'
        // rows are kept by the hotel and leave the refundable pool). The
        // FOR UPDATE lock above serializes this read against a concurrent
        // refund on the same booking.
        let refundable_deposit = sqlx::query_scalar::<_, Decimal>(
            "SELECT \
                COALESCE((SELECT SUM(amount) FROM payments \
                          WHERE booking_id = $1 AND payment_type = 'deposit' AND status = 'completed'), 0) \
                - COALESCE((SELECT SUM(amount) FROM payments \
                          WHERE booking_id = $1 AND payment_type = 'refund' AND status = 'refunded' AND COALESCE(notes, '') NOT LIKE 'Room charge refunded%'), 0) \
                - COALESCE((SELECT SUM(amount) FROM payments \
                          WHERE booking_id = $1 AND payment_type = 'deposit_forfeited' AND status = 'completed'), 0)",
        )
        .bind(booking_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        if refundable_deposit <= Decimal::ZERO {
            return Err(ApiError::BadRequest(
                "No refundable deposit was collected for this booking".to_string(),
            ));
        }
        if deposit_amount > refundable_deposit {
            return Err(ApiError::BadRequest(format!(
                "Deposit refund amount cannot exceed the refundable deposit of {refundable_deposit}"
            )));
        }

        // Settlement lock: on an online booking the deposit goes back through
        // the tender it was collected with — never into another method.
        if let Some(lock) = super::settlement_lock::load_lock(&mut *tx, booking_id).await?
            && lock.is_locked()
        {
            let deposit_methods: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT payment_method FROM payments \
                 WHERE booking_id = $1 AND payment_type = 'deposit' AND status = 'completed' \
                   AND payment_method IS NOT NULL",
            )
            .bind(booking_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(ApiError::from)?;
            if !deposit_methods
                .iter()
                .any(|m| super::settlement_lock::methods_match(m, payment_method))
            {
                return Err(ApiError::BadRequest(format!(
                    "This online booking's deposit must be refunded to its original payment method ({}).",
                    deposit_methods.join(" or ")
                )));
            }
        }

        let row = sqlx::query_as::<_, PaymentEntryRow>(
            r#"
            INSERT INTO payments (
                uuid, booking_id, amount, payment_method, payment_type,
                status, notes, transaction_id, created_by
            )
            VALUES (gen_uuidv7(), $1, $2, $3, 'refund', 'refunded', $4, $5, $6)
            RETURNING id, booking_id, amount::text AS total_amount, payment_method, payment_type,
                      status AS payment_status, transaction_id AS transaction_reference, notes,
                      created_at::date::text AS payment_date, created_at
            "#,
        )
        .bind(booking_id)
        .bind(decimal_to_db(deposit_amount))
        .bind(payment_method)
        .bind(format!(
            "Keycard deposit refund{}",
            note.map(|n| format!(" — {n}")).unwrap_or_default()
        ))
        .bind(transaction_reference)
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        tx.commit().await.map_err(ApiError::from)?;

        Ok(row)
    }

    /// Record that the hotel keeps part or all of a held deposit (lost
    /// keycard, damage). Inserts a `deposit_forfeited` row that stays
    /// `completed` — the cash really was collected — while shrinking the
    /// refundable ceiling and the booking's deposit mirror. Serialized with
    /// refunds on the same booking FOR UPDATE lock and validated against the
    /// same payments-ledger ceiling, so a forfeit can never exceed the deposit
    /// money actually still held.
    ///
    /// This is the ONLY writer of `deposit_forfeited` rows: the generic
    /// `record_payment` caller-type whitelist deliberately excludes the type,
    /// so a caller cannot mint kept-money rows without these checks.
    ///
    /// `notes` is optional staff free text appended to the row's notes after
    /// the mandatory reason: `Deposit forfeited: {reason} — {notes}`.
    pub async fn forfeit_deposit(
        pool: &DbPool,
        user_id: i64,
        booking_id: i64,
        amount: Decimal,
        reason: &str,
        notes: Option<&str>,
    ) -> Result<PaymentEntryRow, ApiError> {
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(ApiError::BadRequest(
                "A deposit forfeit reason is required".to_string(),
            ));
        }
        if amount <= Decimal::ZERO {
            return Err(ApiError::BadRequest(
                "Forfeit amount must be positive".to_string(),
            ));
        }

        let mut tx = pool.begin().await.map_err(ApiError::from)?;

        // Same serialization as `refund_deposit`: the booking FOR UPDATE lock
        // makes the refundable-ceiling read below race-free against a
        // concurrent refund or forfeit on the same booking.
        let booking_status: Option<String> = sqlx::query_scalar(
            "SELECT COALESCE(status, '') FROM bookings WHERE id = $1 FOR UPDATE",
        )
        .bind(booking_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        let Some(booking_status) = booking_status else {
            return Err(ApiError::NotFound("Booking not found".to_string()));
        };
        if matches!(booking_status.as_str(), "voided" | "comp_void" | "no_show") {
            return Err(ApiError::BadRequest(format!(
                "Cannot forfeit a deposit on a booking in '{booking_status}' status"
            )));
        }
        let today = crate::core::db::hotel_today(&mut *tx).await?;
        Self::ensure_business_date_open_tx(&mut tx, today).await?;

        // Identical ceiling to `refund_deposit`: completed deposit payments
        // minus disbursed refunds minus deposits the hotel already kept.
        let refundable_deposit = sqlx::query_scalar::<_, Decimal>(
            "SELECT \
                COALESCE((SELECT SUM(amount) FROM payments \
                          WHERE booking_id = $1 AND payment_type = 'deposit' AND status = 'completed'), 0) \
                - COALESCE((SELECT SUM(amount) FROM payments \
                          WHERE booking_id = $1 AND payment_type = 'refund' AND status = 'refunded' AND COALESCE(notes, '') NOT LIKE 'Room charge refunded%'), 0) \
                - COALESCE((SELECT SUM(amount) FROM payments \
                          WHERE booking_id = $1 AND payment_type = 'deposit_forfeited' AND status = 'completed'), 0)",
        )
        .bind(booking_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        if refundable_deposit <= Decimal::ZERO {
            return Err(ApiError::BadRequest(
                "No refundable deposit was collected for this booking".to_string(),
            ));
        }
        if amount > refundable_deposit {
            return Err(ApiError::BadRequest(format!(
                "Forfeit amount cannot exceed the refundable deposit of {refundable_deposit}"
            )));
        }

        // Carry the tender the deposit was originally collected in — the row
        // records kept money, not a new payment.
        let deposit_method: String = sqlx::query_scalar(
            "SELECT payment_method FROM payments \
             WHERE booking_id = $1 AND payment_type = 'deposit' AND status = 'completed' \
             ORDER BY id DESC LIMIT 1",
        )
        .bind(booking_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?
        .unwrap_or_else(|| "cash".to_string());

        let row_notes = match notes.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => format!("Deposit forfeited: {reason} — {n}"),
            None => format!("Deposit forfeited: {reason}"),
        };

        let row = sqlx::query_as::<_, PaymentEntryRow>(
            r#"
            INSERT INTO payments (
                uuid, booking_id, amount, payment_method, payment_type,
                status, notes, created_by
            )
            VALUES (gen_uuidv7(), $1, $2, $3, 'deposit_forfeited', 'completed', $4, $5)
            RETURNING id, booking_id, amount::text AS total_amount, payment_method, payment_type,
                      status AS payment_status, NULL::text AS transaction_reference, notes,
                      created_at::date::text AS payment_date, created_at
            "#,
        )
        .bind(booking_id)
        .bind(decimal_to_db(amount))
        .bind(&deposit_method)
        .bind(row_notes)
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        // A completed forfeit nets out of the still-held deposit mirror —
        // resync so the booking columns can't overstate what is returnable.
        Self::sync_booking_deposit_mirror_tx(&mut tx, booking_id).await?;

        tx.commit().await.map_err(ApiError::from)?;

        Ok(row)
    }

    /// Revert a previously-recorded keycard deposit refund for a booking.
    ///
    /// Marks the refund payment row `void` rather than deleting it: the row
    /// stays as a permanent record of the disbursement (and remains
    /// undeletable via `delete_payment_tx`), drops out of every refund
    /// aggregate and the night-audit journal, and no longer blocks
    /// [`refund_deposit`] — whose probe only counts `status = 'refunded'`
    /// marker rows — so a mistakenly-entered refund can be corrected and the
    /// deposit refunded again. Returns the id of the voided refund payment.
    /// Errors if no active refund exists.
    pub async fn revert_deposit_refund_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        user_id: i64,
        reason: &str,
    ) -> Result<(i64, Option<chrono::NaiveDate>), ApiError> {
        // Match on payment_type + status, not the notes text: `refund_deposit`
        // is the sole writer of 'refund' rows and its marker note may now
        // carry appended staff notes, so keying on the literal text would
        // miss them.
        let select_sql = "SELECT id FROM payments WHERE booking_id = $1 AND payment_type = 'refund' AND status = 'refunded' AND COALESCE(notes, '') NOT LIKE 'Room charge refunded%' ORDER BY id DESC LIMIT 1 FOR UPDATE";

        let refund_id: Option<i64> = sqlx::query_scalar(select_sql)
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;

        let Some(refund_id) = refund_id else {
            return Err(ApiError::BadRequest(
                "No deposit refund to revert".to_string(),
            ));
        };

        let reversal_date = Self::void_reversal_date_tx(tx, refund_id).await?;
        Self::mark_void_tx(tx, refund_id, user_id, reason, reversal_date).await?;

        Ok((refund_id, reversal_date))
    }

    /// Revert a voided (cancelled) keycard deposit for a booking.
    ///
    /// Flips the newest `void` deposit row back to `completed` and resyncs the
    /// booking mirror, so a deposit cancelled by mistake becomes held again.
    /// The void's `processed_at`/`processed_by` stamps are left in place as
    /// history of the void. One row per call — when several voided deposits
    /// exist they are restored newest-first, so an older intentionally-voided
    /// row is never resurrected by accident. Works on any booking status
    /// (restoring a deposit on a checked-out stay is a legitimate correction).
    /// Returns the id of the restored payment.
    ///
    /// A restore must not rewrite a day the night audit already closed: a
    /// void that removed the deposit from its own (then open) day leaves that
    /// day's closed journal without it, and a void posted as a reversing line
    /// leaves the reversal on its own day. Restoring either would silently
    /// change a closed day, so it is refused and the desk records a new
    /// deposit instead.
    pub async fn revert_deposit_void_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<i64, ApiError> {
        let deposit_id: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM payments WHERE booking_id = $1 AND payment_type = 'deposit' \
             AND status = 'void' ORDER BY id DESC LIMIT 1 FOR UPDATE",
        )
        .bind(booking_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        let Some(deposit_id) = deposit_id else {
            return Err(ApiError::BadRequest(
                "No voided deposit to revert".to_string(),
            ));
        };

        let days = Self::payment_business_days_tx(tx, deposit_id).await?;
        if days.restore_touches_closed_day() {
            return Err(ApiError::BadRequest(
                "This deposit was voided in a day the night audit has already closed — \
                 record a new deposit instead of restoring it"
                    .to_string(),
            ));
        }

        sqlx::query(
            "UPDATE payments SET status = 'completed', void_reason = NULL, voided_at = NULL, \
             voided_by = NULL, void_reversal_date = NULL WHERE id = $1",
        )
        .bind(deposit_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        Self::sync_booking_deposit_mirror_tx(tx, booking_id).await?;

        Ok(deposit_id)
    }

    /// The business dates a void decision needs, all in the hotel timezone
    /// the night-audit journal buckets payments by.
    pub(crate) async fn payment_business_days_tx(
        tx: &mut DbTransaction<'_>,
        payment_id: i64,
    ) -> Result<PaymentBusinessDays, ApiError> {
        let row = sqlx::query(PAYMENT_BUSINESS_DAYS_SQL)
            .bind(payment_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::NotFound("Payment not found".to_string()))?;
        Ok(PaymentBusinessDays {
            payment_day: row.get("payment_day"),
            today: row.get("today"),
            last_closed: row.get("last_closed"),
            void_reversal_date: row.get("void_reversal_date"),
        })
    }

    /// Read-only preview of [`Self::void_reversal_date_tx`] for one payment.
    pub async fn void_preview(
        pool: &DbPool,
        payment_id: i64,
    ) -> Result<crate::models::PaymentVoidPreview, ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let days = Self::payment_business_days_tx(&mut tx, payment_id).await?;
        tx.rollback().await.map_err(ApiError::from)?;
        Ok(days.void_preview(payment_id))
    }

    /// Where a void of this payment posts. `None` while the payment's own
    /// business day is still open — the void simply drops it from that day.
    /// Once the night audit has closed that day, the original line stays on
    /// it and a reversing line posts on the first open business date: today,
    /// or the day after the last closed audit if that is later.
    pub(crate) async fn void_reversal_date_tx(
        tx: &mut DbTransaction<'_>,
        payment_id: i64,
    ) -> Result<Option<chrono::NaiveDate>, ApiError> {
        Ok(Self::payment_business_days_tx(tx, payment_id)
            .await?
            .reversal_date())
    }

    /// Flip a row to 'void' with its reason, actor, time and reversal date.
    async fn mark_void_tx(
        tx: &mut DbTransaction<'_>,
        payment_id: i64,
        user_id: i64,
        reason: &str,
        reversal_date: Option<chrono::NaiveDate>,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE payments SET status = 'void', processed_at = CURRENT_TIMESTAMP, \
             processed_by = $1, voided_at = CURRENT_TIMESTAMP, voided_by = $1, \
             void_reason = $2, void_reversal_date = $3 WHERE id = $4",
        )
        .bind(user_id)
        .bind(reason)
        .bind(reversal_date)
        .bind(payment_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    /// Find payment by booking ID
    pub async fn find_by_booking_id(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<Option<Payment>, ApiError> {
        let row = sqlx::query(
            "SELECT id, booking_id, processed_by, created_by, payment_method, status, amount, \
             transaction_id, payment_gateway, card_last_four, card_brand, notes, created_at \
             FROM payments WHERE booking_id = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(booking_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;

        Ok(row.as_ref().map(row_mappers::row_to_payment))
    }

    pub async fn create_generated_invoice(
        pool: &DbPool,
        user_id: i64,
        booking_id: i64,
        invoice_number: Option<&str>,
    ) -> Result<Invoice, ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;

        // Lock booking row to serialize concurrent invoice generation/reconciliation.
        let booking_exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM bookings WHERE id = $1 FOR UPDATE")
                .bind(booking_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        if booking_exists.is_none() {
            return Err(ApiError::NotFound("Booking not found".to_string()));
        }

        let stub_state: Option<(i64, String, bool, String)> = sqlx::query_as(
            "SELECT i.id, i.invoice_number, (i.line_items = '[]'::jsonb) AS is_stub, i.status \
             FROM invoices i WHERE i.booking_id = $1 ORDER BY i.created_at LIMIT 1 FOR UPDATE",
        )
        .bind(booking_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        if let Some((_existing_id, ref _existing_number, false, _)) = stub_state
            && let Some(existing) =
                Self::enriched_invoice_by_booking_id(&mut *tx, booking_id).await?
        {
            return Ok(existing);
        }

        let booking_details: GeneratedInvoiceBookingDetailsRow = sqlx::query_as(
            r#"
            SELECT b.id AS booking_id, b.guest_id,
                   CASE
                       WHEN NULLIF(BTRIM(g.first_name), '') IS NOT NULL
                        AND NULLIF(BTRIM(g.last_name), '') IS NOT NULL
                       THEN BTRIM(g.first_name) || ' ' || BTRIM(g.last_name)
                       ELSE COALESCE(BTRIM(g.nick_name), '')
                   END AS customer_name,
                   g.email AS customer_email, g.phone AS customer_phone,
                   b.check_in_date AS check_in, b.check_out_date AS check_out,
                   r.id AS room_id, r.room_number, rt.name AS room_type,
                   COALESCE(b.subtotal, b.total_amount + COALESCE(b.discount_amount, 0)) AS subtotal,
                   COALESCE(b.discount_amount, 0) AS discount_amount,
                   COALESCE(b.room_rate, 0) AS room_rate
            FROM bookings b
            JOIN guests g ON b.guest_id = g.id
            JOIN rooms r ON b.room_id = r.id
            JOIN room_types rt ON r.room_type_id = rt.id
            WHERE b.id = $1
            "#,
        )
        .bind(booking_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        let GeneratedInvoiceBookingDetailsRow {
            booking_id: _booking_id,
            guest_id,
            customer_name,
            customer_email,
            customer_phone: _customer_phone,
            check_in,
            check_out,
            room_id: _room_id,
            room_number,
            room_type,
            subtotal: room_subtotal,
            discount_amount,
            room_rate,
        } = booking_details;

        // The invoice quotes the booking's billable total (room + tourism tax
        // + extra bed) — the same source `record_payment` caps collection at
        // and the checkout guard enforces — not a base_price*nights
        // recomputation that ignores the booking's stored charges/discount.
        let summary = Self::workflow_summary_row(&mut *tx, booking_id)
            .await?
            .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;
        let total = summary.billable_total();
        let net_paid = summary.net_room_paid();
        // Settlement is judged against the billable total: a deposit-only
        // booking is not "paid" just because some completed payment exists.
        let paid_amount = net_paid.min(total);
        let status = if net_paid >= total {
            "paid"
        } else if let Some((_, _, true, ref existing_status)) = stub_state
            && matches!(
                existing_status.as_str(),
                "issued" | "overdue" | "sent" | "partial"
            )
        {
            existing_status.as_str()
        } else {
            "draft"
        };

        let nights = (check_out - check_in).num_days() as i32;
        let tax_amount = summary.tourism_tax_amount;
        // Invoice `subtotal` = gross charges before discount/tax so that
        // subtotal - discount + tax == total.
        let subtotal = room_subtotal + summary.extra_bed_charge;
        let service_charge = Decimal::ZERO;

        let mut items = vec![serde_json::json!({
            "description": format!("Room {} ({}) - {} night(s)", room_number, room_type, nights),
            "quantity": nights,
            "unit_price": room_rate,
            "total": room_subtotal
        })];
        if summary.extra_bed_charge > Decimal::ZERO {
            items.push(serde_json::json!({
                "description": "Extra Bed",
                "quantity": 1,
                "unit_price": summary.extra_bed_charge,
                "total": summary.extra_bed_charge
            }));
        }
        if discount_amount > Decimal::ZERO {
            items.push(serde_json::json!({
                "description": "Discount",
                "quantity": 1,
                "unit_price": -discount_amount,
                "total": -discount_amount
            }));
        }
        if tax_amount > Decimal::ZERO {
            items.push(serde_json::json!({
                "description": "Tourism Tax",
                "quantity": 1,
                "unit_price": tax_amount,
                "total": tax_amount
            }));
        }
        let line_items = serde_json::json!(items);

        let (invoice_number_owned, id, uuid_val, created_at): (
            String,
            i64,
            uuid::Uuid,
            chrono::DateTime<chrono::Utc>,
        ) = if let Some((existing_id, existing_number, true, _)) = stub_state {
            let (uuid_val, created_at): (uuid::Uuid, chrono::DateTime<chrono::Utc>) =
                sqlx::query_as(
                    r#"
                    UPDATE invoices
                    SET billing_name = $1,
                        billing_email = $2,
                        bill_to_guest_id = $3,
                        subtotal = $4,
                        tax_amount = $5,
                        discount_amount = $6,
                        total_amount = $7,
                        paid_amount = $8,
                        currency = $9,
                        line_items = $10,
                        status = $11,
                        paid_at = CASE
                            WHEN $11 = 'paid' THEN COALESCE(paid_at, CURRENT_TIMESTAMP)
                            ELSE NULL
                        END,
                        room_charges = $12,
                        service_charges = $13,
                        updated_at = CURRENT_TIMESTAMP
                    WHERE id = $14
                    RETURNING uuid, created_at
                    "#,
                )
                .bind(&customer_name)
                .bind(&customer_email)
                .bind(guest_id)
                .bind(decimal_to_db(subtotal))
                .bind(decimal_to_db(tax_amount))
                .bind(decimal_to_db(discount_amount))
                .bind(decimal_to_db(total))
                .bind(decimal_to_db(paid_amount))
                .bind("MYR")
                .bind(&line_items)
                .bind(status)
                .bind(decimal_to_db(room_subtotal))
                .bind(decimal_to_db(service_charge))
                .bind(existing_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(ApiError::from)?;
            (existing_number, existing_id, uuid_val, created_at)
        } else {
            let alloc_number = match invoice_number {
                Some(n) => n.to_string(),
                None => crate::services::invoice_numbers::next_invoice_number_tx(&mut tx).await?,
            };
            let (id, uuid_val, created_at): (i64, uuid::Uuid, chrono::DateTime<chrono::Utc>) =
                sqlx::query_as(
                    r#"
                    INSERT INTO invoices (
                        invoice_number, booking_id, bill_to_guest_id, billing_name, billing_email,
                        subtotal, tax_amount, discount_amount, total_amount, paid_amount,
                        currency, line_items, status, invoice_type, room_charges, service_charges,
                        created_by
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, 'booking', $14, $15, $16)
                    RETURNING id, uuid, created_at
                    "#,
                )
                .bind(&alloc_number)
                .bind(booking_id)
                .bind(guest_id)
                .bind(&customer_name)
                .bind(&customer_email)
                .bind(decimal_to_db(subtotal))
                .bind(decimal_to_db(tax_amount))
                .bind(decimal_to_db(discount_amount))
                .bind(decimal_to_db(total))
                .bind(decimal_to_db(paid_amount))
                .bind("MYR")
                .bind(&line_items)
                .bind(status)
                .bind(decimal_to_db(room_subtotal))
                .bind(decimal_to_db(service_charge))
                .bind(user_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(ApiError::from)?;
            (alloc_number, id, uuid_val, created_at)
        };
        let invoice_number = invoice_number_owned.as_str();

        // The displayed invoice date must be the hotel-local business date,
        // not the server's UTC date (they differ 16:00–24:00 UTC+8).
        let issue_date = hotel_today(&mut *tx).await.map_err(ApiError::from)?;

        tx.commit().await.map_err(ApiError::from)?;

        // `balance_due` is a generated column in postgres (can't be inserted);
        // compute it here so the returned struct is internally consistent.
        Ok(Invoice {
            id,
            uuid: uuid_val,
            invoice_number: invoice_number.to_string(),
            booking_id,
            user_id: Some(user_id),
            billing_name: customer_name,
            billing_address: None,
            billing_email: customer_email,
            invoice_date: None,
            issue_date,
            due_date: None,
            check_in_date: Some(check_in),
            check_out_date: Some(check_out),
            number_of_nights: Some(nights),
            room_number: Some(room_number),
            room_type: Some(room_type),
            subtotal,
            tax_amount,
            discount_amount,
            total_amount: total,
            paid_amount,
            balance_due: total - paid_amount,
            currency: "MYR".to_string(),
            status: status.to_string(),
            notes: None,
            created_at,
            updated_at: created_at,
        })
    }

    /// Build a read-only invoice preview without inserting an `invoices` row or
    /// consuming an invoice sequence number. If a materialized invoice already
    /// exists for the booking, returns it as-is.
    pub async fn preview_invoice(
        pool: &DbPool,
        user_id: i64,
        booking_id: i64,
    ) -> Result<Invoice, ApiError> {
        let stub_state: Option<(i64, String, bool, String)> = sqlx::query_as(
            "SELECT i.id, i.invoice_number, (i.line_items = '[]'::jsonb) AS is_stub, i.status \
             FROM invoices i WHERE i.booking_id = $1 ORDER BY i.created_at LIMIT 1",
        )
        .bind(booking_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;

        if let Some((_existing_id, ref _existing_number, false, _)) = stub_state
            && let Some(existing) = Self::enriched_invoice_by_booking_id(pool, booking_id).await?
        {
            return Ok(existing);
        }

        let invoice_number = match stub_state {
            Some((_, ref existing_number, true, _)) => existing_number.clone(),
            _ => String::new(),
        };

        let booking_details: GeneratedInvoiceBookingDetailsRow = sqlx::query_as(
            r#"
            SELECT b.id AS booking_id, b.guest_id,
                   CASE
                       WHEN NULLIF(BTRIM(g.first_name), '') IS NOT NULL
                        AND NULLIF(BTRIM(g.last_name), '') IS NOT NULL
                       THEN BTRIM(g.first_name) || ' ' || BTRIM(g.last_name)
                       ELSE COALESCE(BTRIM(g.nick_name), '')
                   END AS customer_name,
                   g.email AS customer_email, g.phone AS customer_phone,
                   b.check_in_date AS check_in, b.check_out_date AS check_out,
                   r.id AS room_id, r.room_number, rt.name AS room_type,
                   COALESCE(b.subtotal, b.total_amount + COALESCE(b.discount_amount, 0)) AS subtotal,
                   COALESCE(b.discount_amount, 0) AS discount_amount,
                   COALESCE(b.room_rate, 0) AS room_rate
            FROM bookings b
            JOIN guests g ON b.guest_id = g.id
            JOIN rooms r ON b.room_id = r.id
            JOIN room_types rt ON r.room_type_id = rt.id
            WHERE b.id = $1
            "#,
        )
        .bind(booking_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

        let summary = Self::workflow_summary_row(pool, booking_id)
            .await?
            .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;
        let total = summary.billable_total();
        let net_paid = summary.net_room_paid();
        let paid_amount = net_paid.min(total);
        let status = if net_paid >= total {
            "paid"
        } else if let Some((_, _, true, ref existing_status)) = stub_state
            && matches!(
                existing_status.as_str(),
                "issued" | "overdue" | "sent" | "partial"
            )
        {
            existing_status.as_str()
        } else {
            "draft"
        };

        let nights = (booking_details.check_out - booking_details.check_in).num_days() as i32;
        let tax_amount = summary.tourism_tax_amount;
        let subtotal = booking_details.subtotal + summary.extra_bed_charge;
        let issue_date = hotel_today(pool).await.map_err(ApiError::from)?;
        let now = chrono::Utc::now();

        Ok(Invoice {
            id: 0,
            uuid: uuid::Uuid::nil(),
            invoice_number,
            booking_id,
            user_id: Some(user_id),
            billing_name: booking_details.customer_name,
            billing_address: None,
            billing_email: booking_details.customer_email,
            invoice_date: None,
            issue_date,
            due_date: None,
            check_in_date: Some(booking_details.check_in),
            check_out_date: Some(booking_details.check_out),
            number_of_nights: Some(nights),
            room_number: Some(booking_details.room_number),
            room_type: Some(booking_details.room_type),
            subtotal,
            tax_amount,
            discount_amount: booking_details.discount_amount,
            total_amount: total,
            paid_amount,
            balance_due: total - paid_amount,
            currency: "MYR".to_string(),
            status: status.to_string(),
            notes: None,
            created_at: now,
            updated_at: now,
        })
    }

    /// Read an invoice by booking id, enriched with stay/room detail joined from
    /// `bookings`/`rooms`/`room_types` (the `invoices` table itself stores no
    /// check_in/check_out/room_number/room_type). LEFT JOINs so the invoice still
    /// returns when a joined row is absent. Returns the most recent invoice.
    async fn enriched_invoice_by_booking_id<'e, E>(
        executor: E,
        booking_id: i64,
    ) -> Result<Option<Invoice>, ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        let sql = r#"
                SELECT i.*, i.created_by AS user_id,
                       b.check_in_date::date AS check_in_date,
                       b.check_out_date::date AS check_out_date,
                       (b.check_out_date::date - b.check_in_date::date) AS number_of_nights,
                       r.room_number, rt.name AS room_type
                FROM invoices i
                LEFT JOIN bookings b ON b.id = i.booking_id
                LEFT JOIN rooms r ON r.id = b.room_id
                LEFT JOIN room_types rt ON rt.id = r.room_type_id
                WHERE i.booking_id = $1
                ORDER BY i.id DESC
                LIMIT 1
            "#;
        let row = sqlx::query(sql)
            .bind(booking_id)
            .fetch_optional(executor)
            .await
            .map_err(ApiError::from)?;

        Ok(row.as_ref().map(row_mappers::row_to_invoice))
    }

    pub async fn find_user_invoices(pool: &DbPool, user_id: i64) -> Result<Vec<Invoice>, ApiError> {
        // Ownership is tracked via `created_by` (no `user_id` column). Stay/room
        // detail is joined at read time (LEFT JOIN — absent joins degrade to NULL).
        let sql = r#"
                SELECT i.*, i.created_by AS user_id,
                       b.check_in_date::date AS check_in_date,
                       b.check_out_date::date AS check_out_date,
                       (b.check_out_date::date - b.check_in_date::date) AS number_of_nights,
                       r.room_number, rt.name AS room_type
                FROM invoices i
                LEFT JOIN bookings b ON b.id = i.booking_id
                LEFT JOIN rooms r ON r.id = b.room_id
                LEFT JOIN room_types rt ON rt.id = r.room_type_id
                WHERE i.created_by = $1
                ORDER BY i.id DESC
            "#;
        let rows = sqlx::query(sql)
            .bind(user_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        Ok(rows.iter().map(row_mappers::row_to_invoice).collect())
    }

    /// Whether a posted amount must not be rewritten in place: a gateway
    /// capture (the processor's amount is authoritative) or one room's share
    /// of a group collection (the shares are one payment).
    async fn payment_amount_locks_tx(
        tx: &mut DbTransaction<'_>,
        payment_id: i64,
    ) -> Result<(bool, bool), ApiError> {
        let sql = format!(
            "SELECT \
                (NULLIF(BTRIM(COALESCE(gateway_payment_intent_id, '')), '') IS NOT NULL \
                 OR NULLIF(BTRIM(COALESCE(gateway_charge_id, '')), '') IS NOT NULL), \
                (NULLIF(BTRIM(COALESCE(metadata->>'group_payment_ref', '')), '') IS NOT NULL) \
             FROM payments WHERE id = {}",
            crate::param!(1)
        );
        sqlx::query_as::<_, (bool, bool)>(sqlx::AssertSqlSafe(&*sql))
            .bind(payment_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    /// Keep a materialized invoice's settlement in step with the payments
    /// ledger. `balance_due` is generated from `paid_amount`. Void invoices
    /// are left alone; a paid invoice that is no longer covered drops back
    /// to issued, and an underpaid one that becomes covered is marked paid.
    pub async fn refresh_booking_invoice_settlement_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<(), ApiError> {
        let now = crate::core::sql_compat::current_timestamp();
        let booking = crate::param!(1);
        let sql = format!(
            r#"
            UPDATE invoices AS i
            SET subtotal = CASE
                    WHEN calc.ledger_amount IS NULL THEN calc.booking_subtotal
                    WHEN i.total_amount IS DISTINCT FROM calc.effective_booking_total THEN
                        GREATEST(i.subtotal + (calc.effective_booking_total - i.total_amount), 0)
                    ELSE i.subtotal
                END,
                room_charges = CASE
                    WHEN calc.ledger_amount IS NULL THEN calc.booking_room_charges
                    ELSE i.room_charges
                END,
                tax_amount = CASE
                    WHEN calc.ledger_amount IS NULL THEN calc.booking_tax
                    ELSE i.tax_amount
                END,
                discount_amount = CASE
                    WHEN calc.ledger_amount IS NULL THEN calc.booking_discount
                    ELSE i.discount_amount
                END,
                line_items = CASE
                    WHEN (
                        calc.ledger_amount IS NULL
                        AND (
                            i.total_amount IS DISTINCT FROM calc.booking_total
                            OR i.subtotal IS DISTINCT FROM calc.booking_subtotal
                            OR i.tax_amount IS DISTINCT FROM calc.booking_tax
                            OR i.discount_amount IS DISTINCT FROM calc.booking_discount
                        )
                    ) OR (
                        calc.ledger_amount IS NOT NULL
                        AND i.total_amount IS DISTINCT FROM calc.effective_booking_total
                    )
                    THEN '[]'::jsonb
                    ELSE i.line_items
                END,
                total_amount = calc.effective_booking_total,
                paid_amount = LEAST(
                    GREATEST(calc.effective_paid, 0),
                    GREATEST(calc.effective_booking_total, 0)
                ),
                status = CASE
                    WHEN calc.effective_booking_total <= 0
                     AND i.status IN ('issued', 'overdue', 'paid') THEN 'paid'
                    WHEN calc.effective_paid >= calc.effective_booking_total
                     AND calc.effective_booking_total > 0 THEN 'paid'
                    WHEN i.status = 'paid' THEN 'issued'
                    ELSE i.status
                END,
                paid_at = CASE
                    WHEN calc.effective_booking_total <= 0
                     AND i.status IN ('issued', 'overdue', 'paid')
                        THEN COALESCE(i.paid_at, {now})
                    WHEN calc.effective_paid >= calc.effective_booking_total
                     AND calc.effective_booking_total > 0
                        THEN COALESCE(i.paid_at, {now})
                    WHEN i.status = 'paid' THEN NULL
                    ELSE i.paid_at
                END,
                updated_at = {now}
            FROM bookings b
            LEFT JOIN LATERAL (
                SELECT cl.amount, cl.paid_amount
                FROM customer_ledgers cl
                WHERE cl.booking_id = b.id
                  AND cl.post_type = 'room_charge'
                  AND cl.status <> 'void'
                  AND cl.void_at IS NULL
                  AND COALESCE(cl.is_reversal, FALSE) = FALSE
                ORDER BY cl.created_at DESC
                LIMIT 1
            ) AS bk_charge ON TRUE
            CROSS JOIN (
                SELECT GREATEST(
                    COALESCE(SUM(p.amount - COALESCE(p.refund_amount, 0)) FILTER (
                        WHERE p.status = 'completed'
                          AND COALESCE(p.payment_type, 'booking') NOT IN
                              ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                    ), 0)
                    - GREATEST(
                        COALESCE(SUM(p.amount) FILTER (
                            WHERE p.status <> 'void'
                              AND COALESCE(p.payment_type, 'booking') = 'refund'
                              AND COALESCE(p.notes, '') LIKE 'Room charge refunded%'
                        ), 0)
                        - COALESCE(SUM(GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0)) FILTER (
                            WHERE p.status = 'refunded'
                              AND COALESCE(p.payment_type, 'booking') NOT IN
                                  ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                        ), 0),
                        0
                    ),
                    0
                ) AS paid
                FROM payments p
                WHERE p.booking_id = {booking}
            ) AS net
            CROSS JOIN LATERAL (
                SELECT COALESCE(b.subtotal, b.total_amount + COALESCE(b.discount_amount, 0)) AS booking_room_charges,
                       COALESCE(b.subtotal, b.total_amount + COALESCE(b.discount_amount, 0))
                           + COALESCE(b.extra_bed_charge, 0) AS booking_subtotal,
                       COALESCE(b.tourism_billable_amount, 0) AS booking_tax,
                       COALESCE(b.discount_amount, 0) AS booking_discount,
                       b.total_amount + COALESCE(b.tourism_billable_amount, 0)
                           + COALESCE(b.extra_bed_charge, 0) AS booking_total,
                       bk_charge.amount AS ledger_amount,
                       COALESCE(
                           bk_charge.amount,
                           b.total_amount + COALESCE(b.tourism_billable_amount, 0)
                               + COALESCE(b.extra_bed_charge, 0)
                       ) AS effective_booking_total,
                       COALESCE(bk_charge.paid_amount, net.paid) AS effective_paid
            ) AS calc
            WHERE i.booking_id = {booking}
              AND b.id = i.booking_id
              AND COALESCE(b.status, 'pending') NOT IN ('voided', 'comp_void')
              AND COALESCE(i.invoice_type, 'booking') = 'booking'
              AND i.status NOT IN ('void', 'refunded')
            "#,
            now = now,
            booking = booking,
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(booking_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn update_payment_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        payment_id: i64,
        request: &UpdatePaymentRequest,
    ) -> Result<(PaymentEntryRow, PaymentEntryRow), ApiError> {
        let preliminary =
            sqlx::query("SELECT transaction_id FROM payments WHERE id = $1 AND booking_id = $2")
                .bind(payment_id)
                .bind(booking_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(ApiError::from)?;
        let preliminary =
            preliminary.ok_or_else(|| ApiError::NotFound("Payment not found".to_string()))?;
        let old_transaction_reference: Option<String> = preliminary.get("transaction_id");
        let final_transaction_reference = request
            .transaction_reference
            .as_deref()
            .or(old_transaction_reference.as_deref());
        let references = [
            old_transaction_reference.as_deref().unwrap_or_default(),
            final_transaction_reference.unwrap_or_default(),
        ];
        Self::lock_transaction_references_tx(tx, &references).await?;

        let existing = sqlx::query_as::<_, PaymentEntryRow>(
            "SELECT id, booking_id, amount::text AS total_amount, payment_method, payment_type, \
                    status AS payment_status, transaction_id AS transaction_reference, notes, \
                    created_at::date::text AS payment_date, created_at, idempotency_fingerprint \
             FROM payments WHERE id = $1 AND booking_id = $2 FOR UPDATE",
        )
        .bind(payment_id)
        .bind(booking_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("Payment not found".to_string()))?;

        // Posted and terminal rows are financial records. Method and payment
        // date on a completed payment stay immutable — those corrections
        // still go through a void + re-record so a tender or business-day
        // change keeps both sides. The amount of a completed bill payment
        // (booking / service / damage) is the exception: a mis-keyed figure
        // is corrected in place, with a staff reason and an audit row that
        // keeps the old amount. The night-audit journal reads `payments.amount`
        // live, so the corrected figure is what that business day reports.
        // Deposit and deposit_forfeited amounts stay immutable (collateral,
        // not bill settlement); their method remains editable while the
        // business day is open. Refund markers belong to the refund workflow.
        // Notes and transaction_reference stay editable: they carry no money
        // and reference edits keep the idempotency-dedup machinery consistent.
        let existing_status = existing.payment_status.as_deref().unwrap_or_default();
        let existing_type = existing.payment_type.as_deref().unwrap_or("booking");
        if existing_type == "refund" {
            return Err(ApiError::BadRequest(
                "Refund records are immutable — use the refund revert workflow".to_string(),
            ));
        }
        if matches!(existing_status, "refunded" | "void") {
            return Err(ApiError::BadRequest(
                "A refunded or void payment cannot be modified".to_string(),
            ));
        }
        if request
            .payment_method
            .as_deref()
            .is_some_and(|value| value.trim().is_empty())
        {
            return Err(ApiError::BadRequest(
                "payment_method must not be blank".to_string(),
            ));
        }
        // Settlement lock: an online booking's channel payout row can never be
        // re-tendered to a method its channel does not settle with. A desk-
        // remainder row (e.g. tourism tax or upgrade paid at the desk) may be
        // corrected to another desk tender, but never to another channel's tender.
        if existing_type == "booking"
            && let Some(new_method) = request.payment_method.as_deref()
            && !super::settlement_lock::methods_match(new_method, &existing.payment_method)
            && let Some(lock) =
                super::settlement_lock::load_lock(&mut **tx, booking_id).await?
            && lock.is_locked()
        {
            if lock.allows(&existing.payment_method) {
                lock.check_room_charge(new_method)?;
            } else {
                super::settlement_lock::enforce_room_payment(
                    &mut **tx,
                    booking_id,
                    "booking",
                    new_method,
                )
                .await?;
            }
        }

        let mut updates = Vec::new();
        let mut param_index = 1;

        if request.amount.is_some() {
            param_index += 1;
            updates.push(format!("amount = ${}", param_index));
        }
        if request.payment_method.is_some() {
            param_index += 1;
            updates.push(format!("payment_method = ${}", param_index));
        }
        if request.transaction_reference.is_some() {
            param_index += 1;
            updates.push(format!("transaction_id = ${}", param_index));
        }
        if request.notes.is_some() {
            param_index += 1;
            updates.push(format!("notes = ${}", param_index));
        }
        if request.payment_date.is_some() {
            param_index += 1;
            updates.push(format!("created_at = ${}::timestamptz", param_index));
        }

        if updates.is_empty() {
            return Err(ApiError::BadRequest("No fields to update".to_string()));
        }

        let existing_amount = existing
            .total_amount
            .parse::<Decimal>()
            .map_err(|_| ApiError::Database("Stored payment amount is invalid".to_string()))?;
        let final_amount = match request.amount {
            Some(amount) => Decimal::from_f64_retain(amount)
                .ok_or_else(|| ApiError::BadRequest("Invalid amount".to_string()))?,
            None => existing_amount,
        };
        let final_payment_method = request
            .payment_method
            .as_deref()
            .unwrap_or(&existing.payment_method);
        let final_payment_type = existing.payment_type.as_deref().unwrap_or("booking");
        let final_transaction_reference = request
            .transaction_reference
            .as_deref()
            .or(existing.transaction_reference.as_deref());
        let final_notes = request.notes.as_deref().or(existing.notes.as_deref());
        let existing_fingerprint_without_requested_date = Self::canonical_payment_fingerprint(
            booking_id,
            Some(existing_amount),
            &existing.payment_method,
            existing.payment_type.as_deref().unwrap_or("booking"),
            existing.transaction_reference.as_deref(),
            existing.notes.as_deref(),
            None,
        );
        let existing_fingerprint_with_requested_date = Self::canonical_payment_fingerprint(
            booking_id,
            Some(existing_amount),
            &existing.payment_method,
            existing.payment_type.as_deref().unwrap_or("booking"),
            existing.transaction_reference.as_deref(),
            existing.notes.as_deref(),
            existing.payment_date.as_deref(),
        );
        let preserved_requested_date = match existing.idempotency_fingerprint.as_deref() {
            Some(value) if value == existing_fingerprint_without_requested_date.as_str() => None,
            Some(value) if value == existing_fingerprint_with_requested_date.as_str() => {
                existing.payment_date.as_deref()
            }
            _ => None,
        };
        let final_payment_date = request.payment_date.as_deref().or(preserved_requested_date);

        // Resubmitting the same value is a no-op, not a mutation, so it stays
        // permitted — callers like the invoice edit form send the whole
        // record. A posted bill payment's amount may change (mis-key
        // correction). Method and date may not. Deposit amounts may not.
        if existing_status == "completed" {
            let amount_changed = request.amount.is_some() && final_amount != existing_amount;
            let method_changed =
                request.payment_method.is_some() && final_payment_method != existing.payment_method;
            let date_changed = request.payment_date.is_some()
                && final_payment_date != existing.payment_date.as_deref();
            // Deposit rows are collateral, not bill settlement — and with
            // in-house deposit voids guarded, a method edit is the only
            // honest correction path for a wrong tender. Amount and date stay
            // immutable on deposit types. Completed bill payments (booking /
            // service / damage) allow in-place amount and method corrections
            // with a mandatory staff reason and audit trail; date stays
            // immutable here (Manager/Admin use adjust-date).
            let deposit_like = matches!(existing_type, "deposit" | "deposit_forfeited");
            let bill_correctable = matches!(existing_type, "booking" | "service" | "damage");
            if date_changed {
                return Err(ApiError::BadRequest(
                    "Payment date is immutable once a payment is posted — \
                     void the payment and record a new one instead"
                        .to_string(),
                ));
            }
            if method_changed && !deposit_like && !bill_correctable {
                return Err(ApiError::BadRequest(
                    "Payment method is immutable for this payment type once posted — \
                     void the payment and record a new one instead"
                        .to_string(),
                ));
            }
            if amount_changed && !bill_correctable {
                return Err(ApiError::BadRequest(
                    "Deposit amounts cannot be changed — they are collateral, not a bill \
                     payment. Refund, forfeit, or void the deposit instead"
                        .to_string(),
                ));
            }
            if (amount_changed || method_changed) && bill_correctable {
                let status = Self::booking_status_for_payment_tx(tx, booking_id).await?;
                if matches!(status.as_str(), "voided" | "comp_void" | "no_show") {
                    return Err(ApiError::BadRequest(format!(
                        "Cannot modify a payment on a booking in '{status}' status"
                    )));
                }
                let (gateway_captured, group_collection) =
                    Self::payment_amount_locks_tx(tx, payment_id).await?;
                if gateway_captured {
                    return Err(ApiError::BadRequest(
                        "This payment was captured by the payment gateway. Void it and record \
                         a new payment instead of changing a captured payment"
                            .to_string(),
                    ));
                }
                if group_collection {
                    return Err(ApiError::BadRequest(
                        "This payment is part of a group collection. Void it and record the \
                         group payment again instead of changing one room's payment"
                            .to_string(),
                    ));
                }
            }
            if method_changed && deposit_like {
                let days = Self::payment_business_days_tx(tx, payment_id).await?;
                if days.is_closed(days.payment_day) {
                    return Err(ApiError::BadRequest(
                        "Payment method cannot be modified after its business day has been closed by night audit"
                            .to_string(),
                    ));
                }
            }
        }

        let fingerprint = Self::canonical_payment_fingerprint(
            booking_id,
            Some(final_amount),
            final_payment_method,
            final_payment_type,
            final_transaction_reference,
            final_notes,
            final_payment_date,
        );

        let parsed_payment_date = match request.payment_date.as_deref() {
            Some(raw) => {
                let parsed =
                    chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").map_err(|_| {
                        ApiError::BadRequest(format!(
                            "Invalid payment_date '{}'. Expected YYYY-MM-DD",
                            raw.trim()
                        ))
                    })?;
                if existing_status != "completed"
                    || request.payment_date.as_deref() != existing.payment_date.as_deref()
                {
                    let days = Self::payment_business_days_tx(tx, payment_id).await?;
                    if days.is_closed(days.payment_day) {
                        return Err(ApiError::BadRequest(format!(
                            "Night audit has already closed {}; cannot move a payment from a closed business day",
                            days.payment_day
                        )));
                    }
                    Self::ensure_business_date_open_tx(tx, parsed).await?;
                }
                Some(parsed)
            }
            None => None,
        };

        if let Some(transaction_reference) =
            final_transaction_reference.filter(|value| !value.is_empty())
            && let Some(owner_booking_id) =
                Self::transaction_reference_owner_booking_tx(tx, transaction_reference, payment_id)
                    .await?
        {
            return Err(
                Self::transaction_reference_conflict_tx(tx, owner_booking_id, booking_id).await,
            );
        }

        // Amount edits must stay positive. Room-charge payments (booking)
        // must not exceed the live outstanding bill. `net_room_paid` counts
        // completed rows, so a pending/processing/failed row is not in that
        // sum, while a completed row already is and has to be added back —
        // otherwise a downward correction of a settled payment is capped at
        // the balance remaining *after* the wrong amount.
        if request.amount.is_some() {
            if final_amount <= Decimal::ZERO {
                return Err(ApiError::BadRequest(
                    "Payment amount must be positive".to_string(),
                ));
            }
            if final_payment_type == "booking"
                && let Some(summary) = Self::workflow_summary_row(&mut **tx, booking_id).await?
            {
                let already_counted = if existing_status == "completed" {
                    existing_amount
                } else {
                    Decimal::ZERO
                };
                let balance = (summary.billable_total() - summary.net_room_paid()
                    + already_counted)
                    .max(Decimal::ZERO);
                if final_amount > balance + Decimal::new(5, 3) {
                    return Err(ApiError::BadRequest(format!(
                        "Payment amount cannot exceed the outstanding booking total of {balance}"
                    )));
                }
            }
        }

        param_index += 1;
        updates.push(format!("idempotency_fingerprint = ${}", param_index));

        let query = format!(
            "UPDATE payments SET {} WHERE id = $1 RETURNING id, booking_id, amount::text AS total_amount, refund_amount::text AS refund_amount, payment_method, payment_type, status AS payment_status, transaction_id AS transaction_reference, notes, created_at::date::text AS payment_date, created_at, idempotency_fingerprint",
            updates.join(", ")
        );

        let mut query_builder =
            sqlx::query_as::<_, PaymentEntryRow>(sqlx::AssertSqlSafe(&*query)).bind(payment_id);

        if request.amount.is_some() {
            query_builder = query_builder.bind(decimal_to_db(final_amount));
        }
        if let Some(ref method) = request.payment_method {
            query_builder = query_builder.bind(method);
        }
        if let Some(ref reference) = request.transaction_reference {
            query_builder = query_builder.bind(reference);
        }
        if let Some(ref notes) = request.notes {
            query_builder = query_builder.bind(notes);
        }
        if let Some(parsed_date) = parsed_payment_date {
            let ts = format!("{} 12:00:00", parsed_date);
            query_builder = query_builder.bind(ts);
        }
        query_builder = query_builder.bind(&fingerprint);

        let row = query_builder
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)?;

        Ok((existing, row))
    }

    /// Resolve the display name of an acting staff user inside an open tx.
    pub(crate) async fn actor_display_name_tx(
        tx: &mut DbTransaction<'_>,
        user_id: i64,
    ) -> Result<Option<String>, ApiError> {
        sqlx::query_scalar::<_, Option<String>>(
            "SELECT COALESCE(NULLIF(TRIM(full_name), ''), username) FROM users WHERE id = $1",
        )
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await
        .map(|opt| opt.flatten())
        .map_err(ApiError::from)
    }

    /// Adjust the business date (`created_at`) of a completed bill payment,
    /// including on checked-out bookings and into/out of closed Night Audit
    /// days. Callers must have already verified `payments:manage`, credentials,
    /// and mandatory audit notes.
    pub(crate) async fn adjust_payment_date_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        payment_id: i64,
        target_date: chrono::NaiveDate,
    ) -> Result<(PaymentEntryRow, PaymentEntryRow, PaymentDateAdjustmentMeta), ApiError> {
        let existing = sqlx::query_as::<_, PaymentEntryRow>(
            "SELECT id, booking_id, amount::text AS total_amount, refund_amount::text AS refund_amount, \
                    payment_method, payment_type, status AS payment_status, \
                    transaction_id AS transaction_reference, notes, \
                    created_at::date::text AS payment_date, created_at, idempotency_fingerprint \
             FROM payments WHERE id = $1 AND booking_id = $2 FOR UPDATE",
        )
        .bind(payment_id)
        .bind(booking_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("Payment not found".to_string()))?;

        let existing_status = existing.payment_status.as_deref().unwrap_or_default();
        let existing_type = existing.payment_type.as_deref().unwrap_or("booking");
        if existing_status != "completed"
            || !matches!(existing_type, "booking" | "service" | "damage")
        {
            return Err(ApiError::BadRequest(
                "Only completed bill payment dates can be adjusted".to_string(),
            ));
        }

        let booking_status = Self::booking_status_for_payment_tx(tx, booking_id).await?;
        if matches!(booking_status.as_str(), "voided" | "comp_void") {
            return Err(ApiError::BadRequest(format!(
                "Cannot change a payment date on a booking in '{booking_status}' status"
            )));
        }

        let days = Self::payment_business_days_tx(tx, payment_id).await?;
        if target_date > days.today {
            return Err(ApiError::BadRequest(
                "Payment date cannot be in the future".to_string(),
            ));
        }
        if target_date == days.payment_day {
            return Err(ApiError::BadRequest(
                "New payment date must be different from the current payment date".to_string(),
            ));
        }

        let meta = PaymentDateAdjustmentMeta {
            previous_day: days.payment_day,
            target_day: target_date,
            moved_from_closed_audit_day: days.is_closed(days.payment_day),
            moved_to_closed_audit_day: days.is_closed(target_date),
            last_closed_audit_date: days.last_closed,
        };

        let existing_amount = existing
            .total_amount
            .parse::<Decimal>()
            .map_err(|_| ApiError::Database("Stored payment amount is invalid".to_string()))?;
        let target_date_str = target_date.format("%Y-%m-%d").to_string();
        let fingerprint = Self::canonical_payment_fingerprint(
            booking_id,
            Some(existing_amount),
            &existing.payment_method,
            existing_type,
            existing.transaction_reference.as_deref(),
            existing.notes.as_deref(),
            Some(target_date_str.as_str()),
        );

        let updated = sqlx::query_as::<_, PaymentEntryRow>(
            r#"
            WITH tz AS (
                SELECT COALESCE(
                    NULLIF(TRIM((SELECT value FROM system_settings WHERE key = 'timezone')), ''),
                    'UTC'
                ) AS zone
            )
            UPDATE payments p
            SET created_at = (($2::date + TIME '12:00:00') AT TIME ZONE tz.zone),
                idempotency_fingerprint = $3
            FROM tz
            WHERE p.id = $1
            RETURNING p.id, p.booking_id, p.amount::text AS total_amount,
                      p.refund_amount::text AS refund_amount, p.payment_method,
                      p.payment_type, p.status AS payment_status,
                      p.transaction_id AS transaction_reference, p.notes,
                      (p.created_at AT TIME ZONE tz.zone)::date::text AS payment_date,
                      p.created_at, p.idempotency_fingerprint
            "#,
        )
        .bind(payment_id)
        .bind(target_date)
        .bind(&fingerprint)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        Ok((existing, updated, meta))
    }

    /// Void a payment instead of deleting it.
    ///
    /// A payment row is a financial record: hard-deleting a `completed` one
    /// erases the money trail and lets a posted collection disappear from the
    /// books. Voiding flips `status` to 'void' — the row stays as a permanent
    /// record (like the refund-revert path) but drops out of every aggregate
    /// (`status = 'completed'` / `status <> 'void'` sums), and the service
    /// writes a full snapshot to the audit log. `processed_at`/`processed_by`
    /// record who finalized the row.
    ///
    /// Refund markers are managed exclusively by the refund workflow, and
    /// rows already in a terminal state (`refunded`, `void`) cannot be voided
    /// again. A completed `deposit` row on a booking that is in-house or later
    /// is collateral the guest is still owed — voiding it would make held
    /// money disappear, so it must leave through `refund_deposit` /
    /// `forfeit_deposit` instead. `deposit_forfeited` rows stay voidable: that
    /// is the deliberate un-forfeit hatch (the checkout guard re-blocks the
    /// booking afterwards). Voiding any other row — posted (`completed`)
    /// payments included — rides the route's `payments:delete` ("Void
    /// payments") gate: the mandatory reason, the audit row and the closed-day
    /// reversing entry are what keep it safe, not a heavier permission.
    /// `allow_unforfeit` is the service's verdict that the caller holds
    /// `payments:manage`, still required to void a completed
    /// `deposit_forfeited` row (un-forfeiting is a revenue correction).
    ///
    /// Returns the PRE-void row so the caller can audit the original values.
    pub async fn void_payment_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        payment_id: i64,
        user_id: i64,
        allow_unforfeit: bool,
        reason: &str,
    ) -> Result<(PaymentEntryRow, Option<chrono::NaiveDate>), ApiError> {
        let existing = sqlx::query_as::<_, PaymentEntryRow>(
            "SELECT id, booking_id, amount::text AS total_amount, payment_method, payment_type, \
                    status AS payment_status, transaction_id AS transaction_reference, notes, \
                    created_at::date::text AS payment_date, created_at, idempotency_fingerprint \
             FROM payments WHERE id = $1 AND booking_id = $2 FOR UPDATE",
        )
        .bind(payment_id)
        .bind(booking_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("Payment not found".to_string()))?;

        if existing.payment_type.as_deref() == Some("refund") {
            return Err(ApiError::BadRequest(
                "Refund records are managed by the refund revert workflow".to_string(),
            ));
        }
        if matches!(
            existing.payment_status.as_deref(),
            Some("refunded") | Some("void")
        ) {
            return Err(ApiError::BadRequest(
                "Payment is already in a terminal state".to_string(),
            ));
        }
        // Once the stay is closed a deposit is a settled liability — it can
        // only leave through refund or forfeit, never a void. In-house stays
        // allow the void: a deposit recorded but never collected is cancelled
        // through this path (reversible via revert-deposit-void).
        if existing.payment_type.as_deref() == Some("deposit")
            && existing.payment_status.as_deref() == Some("completed")
        {
            if matches!(
                Self::booking_status_for_payment_tx(tx, booking_id)
                    .await?
                    .as_str(),
                "checked_out" | "completed"
            ) {
                return Err(ApiError::BadRequest(
                    "Deposit payments can't be voided after checkout — \
                     refund or forfeit the deposit instead"
                        .to_string(),
                ));
            }
            // Also never allow voiding a deposit if remaining completed deposits
            // would fall below already-refunded + already-forfeited amounts.
            let net_remaining_deposit: Decimal = sqlx::query_scalar(
                "SELECT \
                    COALESCE((SELECT SUM(amount) FROM payments \
                              WHERE booking_id = $1 AND id <> $2 AND payment_type = 'deposit' AND status = 'completed'), 0) \
                    - COALESCE((SELECT SUM(amount) FROM payments \
                              WHERE booking_id = $1 AND payment_type = 'refund' AND status = 'refunded' \
                                AND COALESCE(notes, '') NOT LIKE 'Room charge refunded%'), 0) \
                    - COALESCE((SELECT SUM(amount) FROM payments \
                              WHERE booking_id = $1 AND payment_type = 'deposit_forfeited' AND status = 'completed'), 0)",
            )
            .bind(booking_id)
            .bind(payment_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)?;
            if net_remaining_deposit < Decimal::ZERO {
                return Err(ApiError::BadRequest(
                    "Cannot void a deposit that has already been refunded or forfeited — \
                     revert the refund or forfeit first"
                        .to_string(),
                ));
            }
        }
        // Un-forfeiting kept deposit income stays a manager correction.
        if existing.payment_status.as_deref() == Some("completed")
            && existing.payment_type.as_deref() == Some("deposit_forfeited")
            && !allow_unforfeit
        {
            return Err(ApiError::Forbidden(
                "Voiding a forfeited deposit requires the payments:manage permission".to_string(),
            ));
        }

        let reversal_date = if existing.payment_status.as_deref() == Some("completed") {
            Self::void_reversal_date_tx(tx, payment_id).await?
        } else {
            None
        };
        Self::mark_void_tx(tx, payment_id, user_id, reason, reversal_date).await?;

        // Voiding a deposit or deposit-forfeit row changes the still-held
        // deposit total — resync the booking mirror so it can't overstate
        // (or understate) what the ledger holds.
        if matches!(
            existing.payment_type.as_deref(),
            Some("deposit") | Some("deposit_forfeited")
        ) {
            Self::sync_booking_deposit_mirror_tx(tx, booking_id).await?;
        }

        Ok((existing, reversal_date))
    }

    /// Keep `bookings.deposit_*` in step with the payments ledger. The columns
    /// are a read model for the UI only — every money decision (refund
    /// ceiling, workflow summary) reads `payments` directly. Called whenever a
    /// deposit payment row appears or is voided so the mirror can't drift.
    ///
    /// The mirrored amount is the collected deposit still attributable to the
    /// stay: completed `deposit` rows minus completed `deposit_forfeited`
    /// rows (forfeits are positive amounts the hotel kept, so they must be
    /// subtracted — a single SUM over both types would overstate the held
    /// amount), floored at zero. `refund` rows are deliberately not netted —
    /// refundability is always re-derived from the ledger.
    pub async fn sync_booking_deposit_mirror_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE bookings b SET \
                deposit_paid = COALESCE(s.total, 0) > 0, \
                deposit_amount = NULLIF(s.total, 0), \
                deposit_paid_at = CASE WHEN COALESCE(s.total, 0) > 0 \
                    THEN COALESCE(b.deposit_paid_at, CURRENT_TIMESTAMP) ELSE NULL END, \
                updated_at = CURRENT_TIMESTAMP \
             FROM (SELECT GREATEST( \
                        COALESCE(SUM(amount) FILTER (WHERE payment_type = 'deposit'), 0) \
                        - COALESCE(SUM(amount) FILTER (WHERE payment_type = 'deposit_forfeited'), 0), \
                        0) AS total \
                   FROM payments \
                   WHERE booking_id = $1 AND status = 'completed' \
                     AND payment_type IN ('deposit', 'deposit_forfeited')) s \
             WHERE b.id = $1",
        )
        .bind(booking_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        Ok(())
    }

    pub async fn existing_invoice_number<'e, E>(
        executor: E,
        booking_id: i64,
    ) -> Result<Option<String>, ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        let sql = "SELECT invoice_number FROM invoices WHERE booking_id = $1 LIMIT 1";

        sqlx::query_scalar(sql)
            .bind(booking_id)
            .fetch_optional(executor)
            .await
            .map_err(ApiError::from)
    }

    pub async fn ledger_invoice_number<'e, E>(
        executor: E,
        booking_id: i64,
    ) -> Result<Option<String>, ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        let sql = "SELECT invoice_number FROM customer_ledgers \
             WHERE booking_id = $1 AND invoice_number IS NOT NULL \
               AND status <> 'void' AND void_at IS NULL \
             ORDER BY id LIMIT 1";

        sqlx::query_scalar(sql)
            .bind(booking_id)
            .fetch_optional(executor)
            .await
            .map_err(ApiError::from)
    }

    pub async fn insert_checkout_invoice<'e, E>(
        executor: E,
        booking_id: i64,
        user_id: i64,
        invoice_number: &str,
    ) -> Result<(), ApiError>
    where
        E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
    {
        {
            sqlx::query(
                r#"
                INSERT INTO invoices (
                    invoice_number, booking_id, bill_to_guest_id, billing_name, billing_email,
                    subtotal, tax_amount, discount_amount, total_amount, paid_amount,
                    currency, line_items, status, paid_at, invoice_type, created_by
                )
                SELECT $1,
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
                       COALESCE(b.tourism_billable_amount, 0),
                       COALESCE(b.discount_amount, 0),
                       b.total_amount + COALESCE(b.tourism_billable_amount, 0) + COALESCE(b.extra_bed_charge, 0),
                       LEAST(
                           net.paid,
                           GREATEST(
                               b.total_amount + COALESCE(b.tourism_billable_amount, 0) + COALESCE(b.extra_bed_charge, 0),
                               0
                           )
                       ),
                       COALESCE(NULLIF(BTRIM(b.currency), ''), 'MYR'),
                       '[]'::jsonb,
                       CASE
                           WHEN net.paid >= b.total_amount + COALESCE(b.tourism_billable_amount, 0) + COALESCE(b.extra_bed_charge, 0)
                           THEN 'paid'
                           ELSE 'issued'
                       END,
                       CASE
                           WHEN net.paid >= b.total_amount + COALESCE(b.tourism_billable_amount, 0) + COALESCE(b.extra_bed_charge, 0)
                           THEN CURRENT_TIMESTAMP
                           ELSE NULL
                       END,
                       'booking',
                       $2
                FROM bookings b
                INNER JOIN guests g ON b.guest_id = g.id
                CROSS JOIN LATERAL (
                    SELECT COALESCE(
                        (
                            SELECT cl.paid_amount
                            FROM customer_ledgers cl
                            WHERE cl.booking_id = b.id
                              AND cl.post_type = 'room_charge'
                              AND cl.status <> 'void'
                              AND cl.void_at IS NULL
                              AND COALESCE(cl.is_reversal, FALSE) = FALSE
                            ORDER BY cl.created_at DESC
                            LIMIT 1
                        ),
                        GREATEST(
                            COALESCE((
                                SELECT SUM(p.amount - COALESCE(p.refund_amount, 0))
                                FROM payments p
                                WHERE p.booking_id = b.id
                                  AND p.status = 'completed'
                                  AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                            ), 0)
                            - GREATEST(
                                COALESCE((
                                    SELECT SUM(p.amount)
                                    FROM payments p
                                    WHERE p.booking_id = b.id
                                      AND p.status <> 'void'
                                      AND COALESCE(p.payment_type, 'booking') = 'refund'
                                      AND COALESCE(p.notes, '') LIKE 'Room charge refunded%'
                                ), 0)
                                - COALESCE((
                                    SELECT SUM(GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0))
                                    FROM payments p
                                    WHERE p.booking_id = b.id
                                      AND p.status = 'refunded'
                                      AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                                ), 0),
                                0
                            ),
                            0
                        )
                    ) AS paid
                ) net
                WHERE b.id = $3
                "#,
            )
            .bind(invoice_number)
            .bind(user_id)
            .bind(booking_id)
            .execute(executor)
            .await
            .map_err(ApiError::from)?;
        }

        Ok(())
    }
}

fn map_workflow_summary_row(row: &DbRow) -> PaymentWorkflowSummaryRow {
    PaymentWorkflowSummaryRow {
        booking_status: row.get("booking_status"),
        payment_status: row.get("payment_status"),
        total_amount: row_mappers::get_decimal(row, "total_amount"),
        tourism_tax_amount: row_mappers::get_decimal(row, "tourism_tax_amount"),
        extra_bed_charge: row_mappers::get_decimal(row, "extra_bed_charge"),
        total_paid: row_mappers::get_decimal(row, "total_paid"),
        total_refunded: row_mappers::get_decimal(row, "total_refunded"),
        deposit_collected: row_mappers::get_decimal(row, "deposit_collected"),
        deposit_refunded: row_mappers::get_decimal(row, "deposit_refunded"),
        deposit_forfeited: row_mappers::get_decimal(row, "deposit_forfeited"),
        has_failed_payment: row_mappers::get_bool(row, "has_failed_payment"),
    }
}

/// Module-level re-export for cross-domain callers (e.g. ledger payments).
pub(crate) async fn ensure_business_date_open_tx(
    tx: &mut DbTransaction<'_>,
    business_date: chrono::NaiveDate,
) -> Result<(), ApiError> {
    PaymentRepository::ensure_business_date_open_tx(tx, business_date).await
}

#[cfg(test)]
mod business_day_tests {
    use super::PaymentBusinessDays;
    use chrono::NaiveDate;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn days(payment: &str, today: &str, closed: Option<&str>) -> PaymentBusinessDays {
        PaymentBusinessDays {
            payment_day: day(payment),
            today: day(today),
            last_closed: closed.map(day),
            void_reversal_date: None,
        }
    }

    #[test]
    fn preview_open_day_has_no_reversal() {
        let p = days("2026-10-16", "2026-10-16", Some("2026-10-15")).void_preview(1);
        assert!(!p.day_closed);
        assert_eq!(p.reversal_date, None);
        assert_eq!(p.original_business_date, day("2026-10-16"));
        let none = days("2026-10-16", "2026-10-16", None).void_preview(1);
        assert!(!none.day_closed);
    }

    #[test]
    fn preview_closed_day_posts_on_today() {
        // #6689: taken 16/10, audit closed 16/10, voided 17/10 -> reverses 17/10.
        let p = days("2026-10-16", "2026-10-17", Some("2026-10-16")).void_preview(6689);
        assert!(p.day_closed);
        assert_eq!(p.reversal_date, Some(day("2026-10-17")));
    }

    #[test]
    fn preview_closed_day_posts_after_last_audit_when_later() {
        let b = days("2026-10-16", "2026-10-17", Some("2026-10-18"));
        let p = b.void_preview(2);
        assert!(p.day_closed);
        assert_eq!(p.reversal_date, Some(day("2026-10-19")));
        assert_eq!(p.reversal_date, b.reversal_date(), "same rule as the void");
    }
}

#[cfg(test)]
mod refund_algebra_tests {
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    #[derive(Clone, Debug)]
    struct Row {
        status: &'static str,
        payment_type: &'static str,
        amount: Decimal,
        refund_amount: Option<Decimal>,
        is_room_refund_note: bool,
    }

    fn net_room_charge_paid(rows: &[Row]) -> Decimal {
        let is_room_charge = |r: &&Row| {
            !matches!(
                r.payment_type,
                "refund" | "deposit" | "deposit_forfeited" | "service" | "damage"
            )
        };
        let completed_net: Decimal = rows
            .iter()
            .filter(|r| is_room_charge(r) && r.status == "completed")
            .map(|r| r.amount - r.refund_amount.unwrap_or(Decimal::ZERO))
            .sum();
        let refund_rows: Decimal = rows
            .iter()
            .filter(|r| r.status != "void" && r.payment_type == "refund" && r.is_room_refund_note)
            .map(|r| r.amount)
            .sum();
        let refunded_originals_unrecorded_offset: Decimal = rows
            .iter()
            .filter(|r| is_room_charge(r) && r.status == "refunded")
            .map(|r| (r.amount - r.refund_amount.unwrap_or(Decimal::ZERO)).max(Decimal::ZERO))
            .sum();
        let excess_refund_rows =
            (refund_rows - refunded_originals_unrecorded_offset).max(Decimal::ZERO);
        (completed_net - excess_refund_rows).max(Decimal::ZERO)
    }

    proptest! {
        #[test]
        fn prop_two_row_group_cancel_and_inplace_refund_yield_same_net_paid(
            paid_cents in 1i64..=100_000,
        ) {
            let amt = Decimal::new(paid_cents, 2);
            let two_row = vec![
                Row {
                    status: "refunded",
                    payment_type: "booking",
                    amount: amt,
                    refund_amount: None,
                    is_room_refund_note: false,
                },
                Row {
                    status: "refunded",
                    payment_type: "refund",
                    amount: amt,
                    refund_amount: None,
                    is_room_refund_note: true,
                },
            ];
            let legacy_inplace = vec![Row {
                status: "refunded",
                payment_type: "booking",
                amount: amt,
                refund_amount: Some(amt),
                is_room_refund_note: false,
            }];
            let single_refunded_no_row = vec![Row {
                status: "refunded",
                payment_type: "booking",
                amount: amt,
                refund_amount: None,
                is_room_refund_note: false,
            }];
            prop_assert_eq!(net_room_charge_paid(&two_row), Decimal::ZERO);
            prop_assert_eq!(net_room_charge_paid(&legacy_inplace), Decimal::ZERO);
            prop_assert_eq!(net_room_charge_paid(&single_refunded_no_row), Decimal::ZERO);
        }

        #[test]
        fn prop_two_row_group_cancel_plus_repayment_yields_repayment_only(
            orig_cents in 1i64..=100_000,
            repay_cents in 1i64..=100_000,
        ) {
            let orig = Decimal::new(orig_cents, 2);
            let repay = Decimal::new(repay_cents, 2);
            let rows = vec![
                Row {
                    status: "refunded",
                    payment_type: "booking",
                    amount: orig,
                    refund_amount: None,
                    is_room_refund_note: false,
                },
                Row {
                    status: "refunded",
                    payment_type: "refund",
                    amount: orig,
                    refund_amount: None,
                    is_room_refund_note: true,
                },
                Row {
                    status: "completed",
                    payment_type: "booking",
                    amount: repay,
                    refund_amount: None,
                    is_room_refund_note: false,
                },
            ];
            prop_assert_eq!(net_room_charge_paid(&rows), repay);
        }

        #[test]
        fn prop_partial_refund_reduces_net_monotonically_and_stays_non_negative(
            paid_cents in 1i64..=100_000,
            refund_cents in 0i64..=120_000,
        ) {
            let amt = Decimal::new(paid_cents, 2);
            let ref_amt = Decimal::new(refund_cents, 2);
            let rows = vec![
                Row {
                    status: "completed",
                    payment_type: "booking",
                    amount: amt,
                    refund_amount: None,
                    is_room_refund_note: false,
                },
                Row {
                    status: "refunded",
                    payment_type: "refund",
                    amount: ref_amt,
                    refund_amount: None,
                    is_room_refund_note: true,
                },
            ];
            let net = net_room_charge_paid(&rows);
            prop_assert!(net >= Decimal::ZERO);
            prop_assert!(net <= amt);
            prop_assert_eq!(net, (amt - ref_amt).max(Decimal::ZERO));

            let inplace_only = vec![Row {
                status: "completed",
                payment_type: "booking",
                amount: amt,
                refund_amount: Some(ref_amt),
                is_room_refund_note: false,
            }];
            prop_assert_eq!(
                net_room_charge_paid(&inplace_only),
                (amt - ref_amt).max(Decimal::ZERO)
            );
        }

        #[test]
        fn prop_canonical_fingerprint_is_scale_invariant_and_frame_safe(
            booking_id in 1i64..=1_000_000,
            cents in 0i64..=1_000_000,
            method in "[A-Za-z0-9 _-]{1,20}",
            ptype in "[a-z_]{1,16}",
            part_a in "[A-Za-z0-9|:-]{1,12}",
            part_b in "[A-Za-z0-9|:-]{1,12}",
        ) {
            let d2 = Decimal::new(cents, 2);
            let d3 = Decimal::new(cents * 10, 3);
            let f1 = crate::modules::payments::repository::PaymentRepository::canonical_payment_fingerprint(
                booking_id,
                Some(d2),
                &method,
                &ptype,
                Some(&part_a),
                Some(&part_b),
                Some("2026-12-06"),
            );
            let f2 = crate::modules::payments::repository::PaymentRepository::canonical_payment_fingerprint(
                booking_id,
                Some(d3),
                &method,
                &ptype,
                Some(&part_a),
                Some(&part_b),
                Some("2026-12-06"),
            );
            prop_assert_eq!(f1.len(), 64);
            prop_assert_eq!(&f1, &f2);

            let diff_booking = crate::modules::payments::repository::PaymentRepository::canonical_payment_fingerprint(
                booking_id + 1,
                Some(d2),
                &method,
                &ptype,
                Some(&part_a),
                Some(&part_b),
                Some("2026-12-06"),
            );
            prop_assert_ne!(&f1, &diff_booking);

            let diff_amt = crate::modules::payments::repository::PaymentRepository::canonical_payment_fingerprint(
                booking_id,
                Some(Decimal::new(cents + 1, 2)),
                &method,
                &ptype,
                Some(&part_a),
                Some(&part_b),
                Some("2026-12-06"),
            );
            prop_assert_ne!(&f1, &diff_amt);

            let smuggled_left = format!("{part_a}|x");
            let smuggled_right = format!("x|{part_b}");
            let normal = crate::modules::payments::repository::PaymentRepository::canonical_payment_fingerprint(
                booking_id,
                Some(d2),
                &method,
                &ptype,
                Some(&smuggled_left),
                Some(&part_b),
                None,
            );
            let shifted = crate::modules::payments::repository::PaymentRepository::canonical_payment_fingerprint(
                booking_id,
                Some(d2),
                &method,
                &ptype,
                Some(&part_a),
                Some(&smuggled_right),
                None,
            );
            prop_assert_ne!(normal, shifted);
        }
    }
}
