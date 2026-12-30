//! Booking lifecycle handlers (CRUD, check-in/out, status
//! transitions) plus their shared private helpers.

use super::helpers as booking_svc;
use super::helpers::ROOM_HOLDING_RESERVATION_STATUSES_SQL;
use super::queries::*;
use super::repository::BookingRepository;
use crate::core::auth::AuthService;
use crate::core::db::{DbPool, DbTransaction, decimal_to_db, hotel_today};
use crate::core::error::ApiError;
use crate::core::settings_cache;
use crate::models::*;
use crate::services::audit::AuditLog;
use crate::utils::date::{parse_date_flexible, parse_datetime_flexible};
use crate::utils::pagination::normalize_pagination;
use crate::utils::sanitization::Sanitizer;
use axum::{
    extract::{Extension, Path, Query, State},
    response::Json,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::Row;

fn sanitize_ota_reference(value: Option<&str>) -> Option<String> {
    value.and_then(|raw| {
        let sanitized = Sanitizer::sanitize_text(raw);
        let trimmed = sanitized.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.chars().take(100).collect())
        }
    })
}

fn validate_non_negative_charge(value: Option<f64>, field: &str) -> Result<(), ApiError> {
    if let Some(amount) = value
        && (!amount.is_finite() || amount < 0.0)
    {
        return Err(ApiError::BadRequest(format!(
            "{field} must be non-negative"
        )));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_non_negative_booking_charges(
    room_rate_override: Option<f64>,
    extra_bed_charge: Option<f64>,
    extra_bed_count: Option<i32>,
    commission_value_override: Option<f64>,
    tourism_tax_amount: Option<f64>,
    late_checkout_penalty: Option<f64>,
    deposit_amount: Option<f64>,
    amount_paid: Option<f64>,
    total_amount: Option<f64>,
    rate_override_weekday: Option<f64>,
    rate_override_weekend: Option<f64>,
) -> Result<(), ApiError> {
    validate_non_negative_charge(room_rate_override, "room_rate_override")?;
    validate_non_negative_charge(extra_bed_charge, "extra_bed_charge")?;
    if let Some(count) = extra_bed_count
        && count < 0
    {
        return Err(ApiError::BadRequest(
            "extra_bed_count must be non-negative".to_string(),
        ));
    }
    validate_non_negative_charge(commission_value_override, "commission_value_override")?;
    validate_non_negative_charge(tourism_tax_amount, "tourism_tax_amount")?;
    validate_non_negative_charge(late_checkout_penalty, "late_checkout_penalty")?;
    validate_non_negative_charge(deposit_amount, "deposit_amount")?;
    validate_non_negative_charge(amount_paid, "amount_paid")?;
    validate_non_negative_charge(total_amount, "total_amount")?;
    validate_non_negative_charge(rate_override_weekday, "rate_override_weekday")?;
    validate_non_negative_charge(rate_override_weekend, "rate_override_weekend")?;
    Ok(())
}

/// Normalize and validate an explicit per-booking commission override —
/// the columns are free text in the schema, so values are checked here.
fn commission_override_config(
    commission_type: Option<&str>,
    commission_value: Option<f64>,
    scope: Option<&str>,
) -> Result<crate::modules::booking_channels::pricing::CommissionConfig, ApiError> {
    let commission_type = commission_type
        .unwrap_or("none")
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_");
    if !matches!(
        commission_type.as_str(),
        "none" | "percentage" | "fixed_amount"
    ) {
        return Err(ApiError::BadRequest(format!(
            "Invalid commission_type_override '{commission_type}'"
        )));
    }
    let value = commission_value
        .and_then(Decimal::from_f64_retain)
        .unwrap_or(Decimal::ZERO);
    if value < Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "commission_value_override must be non-negative".to_string(),
        ));
    }
    if commission_type == "percentage" && value > Decimal::new(100, 0) {
        return Err(ApiError::BadRequest(
            "commission_value_override percentage must be between 0 and 100".to_string(),
        ));
    }
    let scope = scope
        .unwrap_or("per_booking")
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_");
    if !matches!(scope.as_str(), "per_booking" | "per_night") {
        return Err(ApiError::BadRequest(format!(
            "Invalid commission_scope_override '{scope}'"
        )));
    }
    Ok(
        crate::modules::booking_channels::pricing::CommissionConfig {
            commission_type,
            value,
            scope,
        },
    )
}

pub async fn record_booking_history(
    pool: &DbPool,
    booking_id: i64,
    previous_status: Option<&str>,
    new_status: &str,
    changed_by: Option<i64>,
    change_reason: Option<&str>,
    metadata: serde_json::Value,
) {
    let result = sqlx::query(
        r#"
        INSERT INTO booking_history (
            booking_id, previous_status, new_status, changed_by, change_reason, metadata
        )
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(booking_id)
    .bind(previous_status)
    .bind(new_status)
    .bind(changed_by)
    .bind(change_reason)
    .bind(metadata)
    .execute(pool)
    .await;

    if let Err(e) = result {
        log::warn!(
            "Failed to record booking history for booking {}: {}",
            booking_id,
            e
        );
    }
}

pub async fn record_booking_history_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    previous_status: Option<&str>,
    new_status: &str,
    changed_by: Option<i64>,
    change_reason: Option<&str>,
    metadata: serde_json::Value,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"
        INSERT INTO booking_history (
            booking_id, previous_status, new_status, changed_by, change_reason, metadata
        )
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(booking_id)
    .bind(previous_status)
    .bind(new_status)
    .bind(changed_by)
    .bind(change_reason)
    .bind(metadata)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}

/// Details recorded when a guest completes self check-in.
pub struct SelfCheckinEventValues<'a> {
    pub booking_id: i64,
    pub guest_id: i64,
    pub ekyc_verification_id: i64,
    pub user_id: i64,
    pub source: &'a str,
    pub device_type: Option<&'a String>,
    pub checkin_location: Option<&'a String>,
}

pub async fn record_self_checkin_event_tx(
    tx: &mut DbTransaction<'_>,
    values: SelfCheckinEventValues<'_>,
) -> Result<DateTime<Utc>, ApiError> {
    let SelfCheckinEventValues {
        booking_id,
        guest_id,
        ekyc_verification_id,
        user_id,
        source,
        device_type,
        checkin_location,
    } = values;
    let checked_in_at = Utc::now();
    let event_data = serde_json::json!({
        "source": source,
        "guest_id": guest_id,
        "ekyc_verification_id": ekyc_verification_id,
    })
    .to_string();

    let query = r#"
            INSERT INTO self_checkin_events (
                booking_id, guest_id, ekyc_verification_id, user_id, checked_in_at,
                room_key_issued, digital_key_sent, device_type, checkin_location,
                event_type, source, event_data, created_at
            )
            VALUES ($1, $2, $3, $4, $5, true, true, $6, $7, 'auto_checkin', $8, $9, CURRENT_TIMESTAMP)
            RETURNING checked_in_at
        "#;

    sqlx::query_scalar(query)
        .bind(booking_id)
        .bind(guest_id)
        .bind(ekyc_verification_id)
        .bind(user_id)
        .bind(checked_in_at)
        .bind(device_type)
        .bind(checkin_location)
        .bind(source)
        .bind(event_data)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
}

async fn reconcile_room_status_after_booking_release(
    pool: &DbPool,
    room_id: i64,
    released_booking_id: i64,
) -> Result<(), ApiError> {
    let status_query = r#"
        SELECT CASE
            WHEN EXISTS (
                SELECT 1 FROM bookings
                WHERE room_id = $1 AND id != $2
                  AND status IN ('checked_in', 'auto_checked_in', 'late_checkout')
                  AND check_in_date <= CURRENT_DATE
                  AND check_out_date >= CURRENT_DATE
            ) THEN 'occupied'
            WHEN EXISTS (
                SELECT 1 FROM bookings
                WHERE room_id = $1 AND id != $2
                  AND status IN ('reserved', 'confirmed', 'pending', 'pending_payment', 'pending_confirmation')
                  AND check_in_date <= CURRENT_DATE
                  AND check_out_date >= CURRENT_DATE
            ) THEN 'reserved'
            ELSE 'available'
        END
    "#;

    let status: String = sqlx::query_scalar(status_query)
        .bind(room_id)
        .bind(released_booking_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let current_status_query = "SELECT status FROM rooms WHERE id = $1";

    let current_status: Option<String> = sqlx::query_scalar(current_status_query)
        .bind(room_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let status = if current_status.as_deref() == Some("reserved_dirty") {
        match status.as_str() {
            "reserved" => "reserved_dirty".to_string(),
            "available" => "dirty".to_string(),
            _ => status,
        }
    } else {
        status
    };

    let status_notes = match status.as_str() {
        "occupied" => "Room status reconciled: current stay remains",
        "reserved" => "Room status reconciled: upcoming reservation remains",
        "reserved_dirty" => "Room status reconciled: upcoming reservation remains, cleaning needed",
        "dirty" => "Room released; cleaning still needed",
        _ => "Room released after booking update",
    };

    let update_query = r#"
        UPDATE rooms
        SET status = $1, status_notes = $2
        WHERE id = $3
          AND (status = 'reserved_dirty' OR status NOT IN ('maintenance', 'out_of_order', 'dirty', 'cleaning'))
    "#;

    sqlx::query(update_query)
        .bind(&status)
        .bind(status_notes)
        .bind(room_id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}

pub(super) async fn canonical_tourism_tax_for_guest_tx<'e, E>(
    executor: E,
    guest_id: i64,
    check_in: NaiveDate,
    check_out: NaiveDate,
) -> Result<(bool, Decimal), ApiError>
where
    E: sqlx::PgExecutor<'e>,
{
    let row: Option<(Option<String>, Option<Decimal>)> = sqlx::query_as(
        "SELECT g.tourism_type::text, public.calculate_tourism_tax_for_stay($2, $3) \
         FROM guests g WHERE g.id = $1",
    )
    .bind(guest_id)
    .bind(check_in)
    .bind(check_out)
    .fetch_optional(executor)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let (tourism_type, stay_tax) = row.unwrap_or((None, None));
    let is_tourist = tourism_type.as_deref() == Some("foreign");
    let tourism_tax_amount = if is_tourist {
        stay_tax.unwrap_or(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };

    Ok((is_tourist, tourism_tax_amount))
}

pub(super) async fn canonical_tourism_tax_for_guest(
    pool: &DbPool,
    guest_id: i64,
    check_in: NaiveDate,
    check_out: NaiveDate,
) -> Result<(bool, Decimal), ApiError> {
    canonical_tourism_tax_for_guest_tx(pool, guest_id, check_in, check_out).await
}

pub async fn get_booking_timeline_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(booking_id): Path<i64>,
) -> Result<Json<Vec<BookingTimelineEntry>>, ApiError> {
    let booking = booking_svc::fetch_booking_by_id(&pool, booking_id).await?;

    let has_booking_access = AuthService::check_permission(&pool, user_id, "bookings:read")
        .await
        .unwrap_or(false)
        || AuthService::check_permission(&pool, user_id, "bookings:manage")
            .await
            .unwrap_or(false);

    let owns_booking_query = "SELECT EXISTS(SELECT 1 FROM user_guests ug WHERE ug.user_id = $1 AND ug.guest_id = $2 UNION SELECT 1 FROM users u WHERE u.id = $1 AND u.guest_id = $2)";

    let owns_booking: bool = sqlx::query_scalar::<_, bool>(owns_booking_query)
        .bind(user_id)
        .bind(booking.guest_id)
        .fetch_one(&pool)
        .await
        .unwrap_or(false);

    if !has_booking_access && !owns_booking {
        return Err(ApiError::Forbidden(
            "You don't have permission to view this booking timeline".to_string(),
        ));
    }

    let timeline_sql = r#"
        SELECT t.id, t.source, t.event_type, t.title, t.description, t.status_from, t.status_to,
               t.amount, t.actor_id, t.old_metadata, t.metadata, t.created_at,
               u.username AS actor_username
        FROM (
            SELECT id::text AS id, 'booking_history' AS source, 'status_change' AS event_type,
                   'Status changed to ' || new_status AS title,
                   change_reason AS description, previous_status AS status_from, new_status AS status_to,
                   NULL::text AS amount, changed_by AS actor_id, NULL::jsonb AS old_metadata, metadata, created_at
            FROM booking_history
            WHERE booking_id = $1
            UNION ALL
            SELECT id::text AS id, 'booking_modifications' AS source, modification_type AS event_type,
                   CASE modification_type
                       WHEN 'rate_change' THEN 'Rate updated'
                       WHEN 'date_change' THEN 'Dates updated'
                       WHEN 'room_change' THEN 'Room changed'
                       WHEN 'check_in' THEN 'Guest checked in'
                       WHEN 'voided' THEN 'Booking voided'
                       ELSE 'Booking updated'
                   END AS title,
                   reason AS description, NULL::text AS status_from, NULL::text AS status_to,
                   price_adjustment::text AS amount, modified_by AS actor_id, old_value AS old_metadata, new_value AS metadata, modified_at AS created_at
            FROM booking_modifications
            WHERE booking_id = $1
            UNION ALL
            SELECT id::text AS id, 'payments' AS source, COALESCE(payment_type, 'booking') AS event_type,
                   CASE
                       WHEN COALESCE(payment_type, '') = 'refund' THEN 'Refund recorded'
                       WHEN status = 'failed' THEN 'Payment failed'
                       -- A guest bank-transfer claim is not money collected.
                       -- Staff record_payment inserts a completed row, so it
                       -- keeps the "Payment recorded" title.
                       WHEN status = 'pending' AND payment_method = 'bank_transfer'
                           THEN 'Payment pending approval'
                       ELSE 'Payment recorded'
                   END AS title,
                   notes AS description, NULL::text AS status_from, status AS status_to,
                   amount::text AS amount, created_by AS actor_id, NULL::jsonb AS old_metadata, metadata, created_at
            FROM payments
            WHERE booking_id = $1
            UNION ALL
            SELECT id::text AS id, 'invoices' AS source, 'invoice' AS event_type,
                   'Invoice ' || invoice_number AS title,
                   notes AS description, NULL::text AS status_from, status AS status_to,
                   total_amount::text AS amount, created_by AS actor_id, NULL::jsonb AS old_metadata, NULL::jsonb AS metadata, created_at
            FROM invoices
            WHERE booking_id = $1
        ) t
        LEFT JOIN users u ON u.id = t.actor_id
        ORDER BY t.created_at ASC
    "#;

    let rows = sqlx::query(timeline_sql)
        .bind(booking_id)
        .fetch_all(&pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let timeline = rows
        .iter()
        .map(|row| {
            let metadata = row
                .try_get::<Option<serde_json::Value>, _>("metadata")
                .ok()
                .flatten();
            let old_metadata = row
                .try_get::<Option<serde_json::Value>, _>("old_metadata")
                .ok()
                .flatten();

            let source: String = row.try_get("source").unwrap_or_default();
            let event_type: String = row.try_get("event_type").unwrap_or_default();
            let base_title: String = row.try_get("title").unwrap_or_default();
            let base_description: Option<String> = row.try_get("description").ok();
            let (title, description) = describe_booking_modification_event(
                &source,
                &event_type,
                base_title,
                base_description,
                old_metadata.as_ref(),
                metadata.as_ref(),
            );

            BookingTimelineEntry {
                id: row.try_get("id").unwrap_or_default(),
                source,
                event_type,
                title,
                description,
                status_from: row.try_get("status_from").ok(),
                status_to: row.try_get("status_to").ok(),
                amount: row.try_get("amount").ok(),
                actor_id: row.try_get("actor_id").ok(),
                actor_username: row.try_get("actor_username").ok(),
                metadata,
                created_at: row
                    .try_get("created_at")
                    .unwrap_or_else(|_| chrono::Utc::now()),
            }
        })
        .collect();

    Ok(Json(timeline))
}

fn describe_booking_modification_event(
    source: &str,
    event_type: &str,
    base_title: String,
    base_description: Option<String>,
    old_metadata: Option<&serde_json::Value>,
    metadata: Option<&serde_json::Value>,
) -> (String, Option<String>) {
    if source != "booking_modifications" || event_type != "date_change" {
        return (base_title, base_description);
    }

    let Some(old_value) = old_metadata else {
        return (base_title, base_description);
    };
    let Some(new_value) = metadata else {
        return (base_title, base_description);
    };

    let Some(old_check_in) = timeline_json_string(old_value, "check_in_date") else {
        return (base_title, base_description);
    };
    let Some(old_check_out) = timeline_json_string(old_value, "check_out_date") else {
        return (base_title, base_description);
    };
    let Some(new_check_in) = timeline_json_string(new_value, "check_in_date") else {
        return (base_title, base_description);
    };
    let Some(new_check_out) = timeline_json_string(new_value, "check_out_date") else {
        return (base_title, base_description);
    };

    let old_check_out_date = NaiveDate::parse_from_str(&old_check_out, "%Y-%m-%d").ok();
    let new_check_out_date = NaiveDate::parse_from_str(&new_check_out, "%Y-%m-%d").ok();
    let same_arrival = old_check_in == new_check_in;

    let (title, verb) = match (same_arrival, old_check_out_date, new_check_out_date) {
        (true, Some(old_date), Some(new_date)) if new_date > old_date => {
            ("Stay extended".to_string(), "Extended")
        }
        (true, Some(old_date), Some(new_date)) if new_date < old_date => {
            ("Stay shortened".to_string(), "Shortened")
        }
        _ => (base_title, "Changed"),
    };

    let derived_description = format!(
        "{} from {} to {}.",
        verb,
        format_timeline_date_range(&old_check_in, &old_check_out),
        format_timeline_date_range(&new_check_in, &new_check_out)
    );

    let description = match base_description {
        Some(reason) if !reason.trim().is_empty() => {
            Some(format!("{} {}", derived_description, reason.trim()))
        }
        _ => Some(derived_description),
    };

    (title, description)
}

fn timeline_json_string(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .map(|v| v.to_string())
}

fn format_timeline_date_range(check_in: &str, check_out: &str) -> String {
    format!(
        "{} - {}",
        format_timeline_date(check_in),
        format_timeline_date(check_out)
    )
}

fn format_timeline_date(value: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];

    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map(|date| {
            let month = MONTHS[(date.month() - 1) as usize];
            format!("{} {}, {}", month, date.day(), date.year())
        })
        .unwrap_or_else(|_| value.to_string())
}

#[cfg(test)]
mod timeline_description_tests {
    use super::*;

    #[test]
    fn date_change_extension_describes_old_and_new_stay_ranges() {
        let old_value = serde_json::json!({
            "check_in_date": "2026-06-09",
            "check_out_date": "2026-06-12",
        });
        let new_value = serde_json::json!({
            "check_in_date": "2026-06-09",
            "check_out_date": "2026-06-18",
        });

        let (title, description) = describe_booking_modification_event(
            "booking_modifications",
            "date_change",
            "Dates updated".to_string(),
            None,
            Some(&old_value),
            Some(&new_value),
        );

        assert_eq!(title, "Stay extended");
        assert_eq!(
            description.as_deref(),
            Some("Extended from Jun 9, 2026 - Jun 12, 2026 to Jun 9, 2026 - Jun 18, 2026.")
        );
    }

    #[test]
    fn date_change_shortening_describes_old_and_new_stay_ranges() {
        let old_value = serde_json::json!({
            "check_in_date": "2026-06-09",
            "check_out_date": "2026-06-18",
        });
        let new_value = serde_json::json!({
            "check_in_date": "2026-06-09",
            "check_out_date": "2026-06-12",
        });

        let (title, description) = describe_booking_modification_event(
            "booking_modifications",
            "date_change",
            "Dates updated".to_string(),
            None,
            Some(&old_value),
            Some(&new_value),
        );

        assert_eq!(title, "Stay shortened");
        assert_eq!(
            description.as_deref(),
            Some("Shortened from Jun 9, 2026 - Jun 18, 2026 to Jun 9, 2026 - Jun 12, 2026.")
        );
    }
}

/// Auto-create a `customer_ledgers` room-charge row for a company-billing
/// booking on checkout. Idempotent: returns Ok(()) without inserting if a
/// non-reversal `room_charge` row already exists for the booking.
/// Runs entirely on `tx` (money-critical: the same transaction as the
/// booking status change that triggers it) — the caller reads the
/// `default_payment_terms_days` setting via the non-transactional
/// `settings_cache` (which may hit `pool` on a TTL miss) BEFORE opening the
/// transaction and passes the resolved value in, so no second pool
/// connection is ever acquired while `tx` holds the first (see F7 in
/// money-rework review: a TTL-miss lookup from inside `tx` starved the pool
/// under concurrent checkouts and its `.ok().flatten().flatten()` fallback
/// silently produced a wrong due_date on failure).
async fn auto_post_company_ledger(
    tx: &mut DbTransaction<'_>,
    booking: &Booking,
    company_name: &str,
    check_in: NaiveDate,
    check_out: NaiveDate,
    user_id: i64,
    default_terms_days: i64,
) -> Result<(), ApiError> {
    let booking_id = booking.id;

    // All reads below run inside the money-critical `tx`. In Postgres a
    // failed statement aborts the whole transaction regardless of whether
    // Rust looks at the Result, so swallowing these (as `.unwrap_or`/`.ok()`
    // previously did) only delayed the failure to the INSERT below with a
    // misleading "current transaction is aborted" error and, once callers
    // started propagating with `?`, rolled back the entire checkout for no
    // visible reason. Propagate real failures here instead: they are cheap
    // reads and a failure genuinely means this money post cannot proceed.
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM customer_ledgers \
         WHERE booking_id = $1 AND post_type = 'room_charge' \
         AND status <> 'void' AND void_at IS NULL \
         AND COALESCE(is_reversal, false) = false)",
    )
    .bind(booking_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    if exists {
        return Ok(());
    }

    let nights = std::cmp::max((check_out - check_in).num_days(), 1);

    let detail: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT r.room_number, g.nick_name FROM bookings b \
         LEFT JOIN rooms r ON b.room_id = r.id \
         LEFT JOIN guests g ON b.guest_id = g.id WHERE b.id = $1",
    )
    .bind(booking_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let (room_number, guest_name) = detail.unwrap_or((None, None));

    let description = format!(
        "Room {} - {} ({} night{}: {} to {})",
        room_number.as_deref().unwrap_or(""),
        guest_name.as_deref().unwrap_or(""),
        nights,
        if nights > 1 { "s" } else { "" },
        check_in,
        check_out,
    );

    let terms_days: i64 = sqlx::query_scalar::<_, Option<i32>>(
        "SELECT payment_terms_days FROM companies WHERE company_name = $1 LIMIT 1",
    )
    .bind(company_name)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .flatten()
    .map(i64::from)
    .unwrap_or(default_terms_days);

    let today = hotel_today(&mut **tx).await?;
    let due_date = today + chrono::Duration::days(terms_days);

    // Reuse the booking's existing invoice number when one already exists,
    // so a single booking has a single invoice number across `invoices` and
    // `customer_ledgers`. Only generate a new one if neither table has one yet.
    let existing_invoice: Option<String> = sqlx::query_scalar(
        "SELECT invoice_number FROM invoices \
         WHERE booking_id = $1 AND invoice_number IS NOT NULL \
         ORDER BY created_at LIMIT 1",
    )
    .bind(booking_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let invoice_number = match existing_invoice {
        Some(n) => Some(n),
        None => Some(crate::services::invoice_numbers::next_invoice_number_tx(tx).await?),
    };

    let (tourism_tax, extra_bed): (Decimal, Decimal) = sqlx::query_as(
        "SELECT COALESCE(tourism_tax_amount, 0), COALESCE(extra_bed_charge, 0) \
         FROM bookings WHERE id = $1",
    )
    .bind(booking_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let ledger_amount = booking.total_amount + tourism_tax + extra_bed;
    if ledger_amount <= Decimal::ZERO {
        return Ok(());
    }

    sqlx::query(
        r#"
        INSERT INTO customer_ledgers (
            company_name, description, expense_type, amount,
            booking_id, post_type, posting_date, transaction_date,
            invoice_date, due_date, room_number,
            folio_type, transaction_type,
            created_by, updated_by, cashier_id,
            invoice_number
        )
        VALUES ($1, $2, 'accommodation', $3,
                $4, 'room_charge', CURRENT_DATE, CURRENT_DATE,
                CURRENT_DATE, $5, $6,
                'city_ledger', 'debit',
                $7, $7, $7,
                $8)
        "#,
    )
    .bind(company_name)
    .bind(&description)
    .bind(ledger_amount)
    .bind(booking_id)
    .bind(due_date)
    .bind(&room_number)
    .bind(user_id)
    .bind(&invoice_number)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    log::info!(
        "Auto-posted company ledger for booking {} ({}, amount {})",
        booking_id,
        company_name,
        ledger_amount
    );
    Ok(())
}

pub async fn get_bookings_handler(
    State(pool): State<DbPool>,
    Query(params): Query<BookingPaginationParams>,
) -> Result<Json<PaginatedResponse<Vec<BookingWithDetails>>>, ApiError> {
    let pagination = normalize_pagination(params.page, params.page_size, 50, 500);
    let (total, mut bookings) = BookingRepository::find_paginated_with_details(
        &pool,
        &params,
        GET_BOOKINGS_BASE_QUERY,
        pagination,
    )
    .await?;
    super::auto_checkin::attach_booking_ekyc_summaries(&pool, &mut bookings).await?;

    Ok(Json(PaginatedResponse {
        data: bookings,
        total,
        page: pagination.page,
        page_size: pagination.page_size,
    }))
}

fn decimal_to_f64(value: Decimal) -> f64 {
    value.to_string().parse::<f64>().unwrap_or(0.0)
}

fn checkout_balance_due(total_amount: Decimal, total_paid: Decimal) -> Decimal {
    if total_amount > total_paid {
        total_amount - total_paid
    } else {
        Decimal::ZERO
    }
}

fn booking_has_company_billing(effective_company_name: Option<&str>) -> bool {
    effective_company_name
        .map(str::trim)
        .is_some_and(|name| !name.is_empty())
}

/// Online bookings still awaiting payment whose hold has outlived `hold_hours`.
///
/// Front-desk holds are excluded here as well as in the caller's per-booking
/// guard, so a walk-in never even becomes a candidate. `source` is the coarse
/// origin token: the guest web module writes 'website', OTA imports 'online',
/// while the staff form defaults to 'walk_in' and the column to 'direct'.
/// Compared case-insensitively and trimmed, because imported rows carry
/// inconsistent casing and padding.
///
/// Zero collected money is likewise filtered in SQL rather than left to each
/// release attempt, so a partly-paid stay never becomes a candidate either.
///
/// `limit` caps one sweep. Without it, first enabling this on a hotel that has
/// accumulated stale holds for months would void them all in a single tick.
pub async fn stale_unpaid_hold_ids(
    pool: &DbPool,
    hold_hours: i32,
    limit: i64,
) -> Result<Vec<i64>, ApiError> {
    sqlx::query_scalar(
        r#"
        SELECT b.id
        FROM bookings b
        WHERE b.status = 'pending_payment'
          AND LOWER(BTRIM(COALESCE(b.source, ''))) IN ('website', 'online')
          AND b.created_at < CURRENT_TIMESTAMP - make_interval(hours => $1)
          AND COALESCE((
              SELECT SUM(p.amount) FROM payments p
              WHERE p.booking_id = b.id
                AND p.status = 'completed'
                AND COALESCE(p.payment_type, 'booking') != 'refund'
          ), 0) = 0
          AND NOT EXISTS (
              SELECT 1 FROM payments p2
              WHERE p2.booking_id = b.id
                AND p2.status = 'processing'
                AND COALESCE(p2.payment_type, 'booking') != 'refund'
          )
          -- A multi-room group is held and released as one unit: while any
          -- room has money in or a claim under review, no room is released.
          AND (b.booking_group_id IS NULL OR NOT EXISTS (
              SELECT 1 FROM bookings m
              WHERE m.booking_group_id = b.booking_group_id
                AND (m.status = 'pending_confirmation' OR EXISTS (
                    SELECT 1 FROM payments mp
                    WHERE mp.booking_id = m.id
                      AND mp.status IN ('completed', 'pending', 'processing')
                      AND COALESCE(mp.payment_type, 'booking') != 'refund'
                ))
          ))
          -- Never release a group room before the hold deadline the guest was
          -- shown at checkout (`booking_groups.hold_expires_at`), even if the
          -- hold setting has since been shortened.
          AND (b.booking_group_id IS NULL OR NOT EXISTS (
              SELECT 1 FROM booking_groups g
              WHERE g.id = b.booking_group_id
                AND g.hold_expires_at > CURRENT_TIMESTAMP
          ))
        ORDER BY b.booking_group_id NULLS FIRST, b.created_at, b.id
        LIMIT $2
        "#,
    )
    .bind(hold_hours)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))
}

pub(crate) async fn completed_booking_payment_total(
    pool: &DbPool,
    booking_id: i64,
) -> Result<Decimal, ApiError> {
    let row = sqlx::query(
        r#"
        SELECT COALESCE(SUM(amount) FILTER (
            WHERE status = 'completed'
              AND COALESCE(payment_type, 'booking') != 'refund'
        ), 0) AS total_paid
        FROM payments
        WHERE booking_id = $1
        "#,
    )
    .bind(booking_id)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(row_mappers::get_decimal(&row, "total_paid"))
}

/// Gate the `checked_out`/`completed` transition on money housekeeping: the
/// billable balance must be settled (unless company billing will carry it to
/// the city ledger) AND any held deposit must be resolved — refunded,
/// forfeited, or waived. Both checks read pre-update state at the call site,
/// so resolution has to be a prior call: a payment or a waive folded into the
/// checkout request itself does not satisfy either guard.
pub(crate) async fn ensure_checkout_balance_resolved<'e, E>(
    executor: E,
    booking_id: i64,
    existing_booking: &Booking,
    new_status: &str,
    billable_total: Decimal,
    has_company_billing: bool,
) -> Result<(), ApiError>
where
    E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
{
    let is_checkout_transition = matches!(new_status, "checked_out" | "completed")
        && !matches!(
            existing_booking.status.as_str(),
            "checked_out" | "completed"
        );
    if !is_checkout_transition {
        return Ok(());
    }

    // Money that settles the billable charges — the workflow summary's
    // `net_room_paid()` excludes deposits and room-charge refunds, unlike
    // `completed_booking_payment_total` which exists for release checks.
    let summary = crate::modules::payments::repository::PaymentRepository::workflow_summary_row(
        executor, booking_id,
    )
    .await?;
    let total_paid = summary
        .as_ref()
        .map(|summary| summary.net_room_paid())
        .unwrap_or(Decimal::ZERO);
    let balance_due = checkout_balance_due(billable_total, total_paid);

    if balance_due > Decimal::ZERO
        && !booking_has_company_billing(has_company_billing.then_some("company"))
    {
        return Err(ApiError::BadRequest(format!(
            "Collect full payment before checkout. Balance due: {}",
            balance_due.round_dp(2)
        )));
    }

    // A held deposit must also be resolved before checkout. Flag-only legacy
    // deposits carry the assertion on the booking mirror with no payment rows
    // behind it — the held amount is whichever is larger: the ledger's
    // recorded deposits or the mirror's assertion. The mirror can only ADD a
    // block here, never mint refundable money — refund, forfeit and waive all
    // still resolve through the ledger. Unlike the balance check above, this
    // one is NOT exempted by company billing: a corporate booking can still
    // hold a keycard deposit.
    let deposit_held = summary
        .as_ref()
        .map(|summary| summary.deposit_collected)
        .unwrap_or(Decimal::ZERO)
        .max(if existing_booking.deposit_paid.unwrap_or(false) {
            existing_booking.deposit_amount.unwrap_or(Decimal::ZERO)
        } else {
            Decimal::ZERO
        });
    let unresolved_deposit = (deposit_held
        - summary
            .as_ref()
            .map(|summary| summary.deposit_refunded)
            .unwrap_or(Decimal::ZERO)
        - summary
            .as_ref()
            .map(|summary| summary.deposit_forfeited)
            .unwrap_or(Decimal::ZERO))
    .max(Decimal::ZERO);
    if unresolved_deposit > Decimal::ZERO {
        return Err(ApiError::BadRequest(format!(
            "Refund, forfeit, or waive the collected deposit of {} before checkout",
            unresolved_deposit.round_dp(2)
        )));
    }

    Ok(())
}

#[cfg(test)]
mod checkout_payment_guard_tests {
    use super::*;

    #[test]
    fn checkout_balance_due_is_zero_when_paid_or_overpaid() {
        assert_eq!(
            checkout_balance_due(Decimal::new(10000, 2), Decimal::new(10000, 2)),
            Decimal::ZERO
        );
        assert_eq!(
            checkout_balance_due(Decimal::new(10000, 2), Decimal::new(12500, 2)),
            Decimal::ZERO
        );
    }

    #[test]
    fn checkout_balance_due_returns_remaining_unpaid_amount() {
        assert_eq!(
            checkout_balance_due(Decimal::new(10000, 2), Decimal::new(2500, 2)),
            Decimal::new(7500, 2)
        );
    }
}

pub async fn get_booking_stats_handler(
    State(pool): State<DbPool>,
) -> Result<Json<BookingStats>, ApiError> {
    let today = hotel_today(&pool).await?;

    let stats_row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"
        SELECT
            COUNT(*) FILTER (WHERE status NOT IN ('voided', 'comp_void', 'no_show')) AS total,
            COUNT(*) FILTER (WHERE status = 'checked_in') AS checked_in,
            COUNT(*) FILTER (WHERE status = 'confirmed') AS confirmed,
            COUNT(*) FILTER (
                WHERE status IN ({ROOM_HOLDING_RESERVATION_STATUSES_SQL})
                  AND check_in_date::date = $1
            ) AS today_check_ins,
            COUNT(*) FILTER (
                WHERE status IN ('checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed')
                  AND check_out_date::date = $1
            ) AS today_check_outs,
            COUNT(*) FILTER (WHERE status IN ({ROOM_HOLDING_RESERVATION_STATUSES_SQL})) AS pending,
            COUNT(*) FILTER (
                WHERE status IN ({ROOM_HOLDING_RESERVATION_STATUSES_SQL}, 'checked_in', 'auto_checked_in', 'late_checkout')
            ) AS active,
            COALESCE(SUM(total_amount) FILTER (WHERE status NOT IN ('voided', 'comp_void', 'no_show')), 0) AS total_revenue
        FROM bookings
        "#
    )))
    .bind(today)
    .fetch_one(&pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let start_date = today - Duration::days(6);
    let daily_rows = sqlx::query(
        r#"
        WITH bounds AS (
            SELECT
                d::date AS date,
                (d::date::timestamp AT TIME ZONE current_setting('TimeZone')) AS day_start,
                ((d::date + 1)::timestamp AT TIME ZONE current_setting('TimeZone')) AS day_end
            FROM generate_series($1::date, $2::date, interval '1 day') AS d
        ),
        window_bookings AS (
            SELECT created_at, total_amount
            FROM bookings
            WHERE status NOT IN ('voided', 'comp_void', 'no_show')
              AND created_at >= ($1::date::timestamp AT TIME ZONE current_setting('TimeZone'))
              AND created_at < (($2::date + 1)::timestamp AT TIME ZONE current_setting('TimeZone'))
        )
        SELECT
            bounds.date,
            COALESCE(SUM(wb.total_amount), 0) AS revenue
        FROM bounds
        LEFT JOIN window_bookings wb
          ON wb.created_at >= bounds.day_start
         AND wb.created_at < bounds.day_end
        GROUP BY bounds.date
        ORDER BY bounds.date ASC
        "#,
    )
    .bind(start_date)
    .bind(today)
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let revenue_last_7_days = daily_rows
        .iter()
        .map(|row| BookingRevenuePoint {
            date: row.get("date"),
            revenue: decimal_to_f64(row_mappers::get_decimal(row, "revenue")),
        })
        .collect();

    Ok(Json(BookingStats {
        total: stats_row.get("total"),
        checked_in: stats_row.get("checked_in"),
        confirmed: stats_row.get("confirmed"),
        today_check_ins: stats_row.get("today_check_ins"),
        today_check_outs: stats_row.get("today_check_outs"),
        pending: stats_row.get("pending"),
        active: stats_row.get("active"),
        total_revenue: decimal_to_f64(row_mappers::get_decimal(&stats_row, "total_revenue")),
        revenue_last_7_days,
    }))
}

pub async fn create_booking_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Json(input): Json<BookingInput>,
) -> Result<Json<Booking>, ApiError> {
    create_booking_with_dnr_override_handler(pool, user_id, input, None)
        .await
        .map(Json)
}

pub async fn create_booking_with_dnr_override_handler(
    pool: DbPool,
    user_id: i64,
    input: BookingInput,
    dnr_override_reason: Option<String>,
) -> Result<Booking, ApiError> {
    let can_override_dnr = AuthService::check_permission(&pool, user_id, "bookings:manage")
        .await
        .unwrap_or(false);
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let booking = create_booking_with_dnr_tx(
        &mut tx,
        user_id,
        &input,
        can_override_dnr,
        dnr_override_reason.as_deref(),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    after_booking_created(&pool, user_id, &input, &booking).await?;

    // Staff-created bookings are inserted as `confirmed`, so this is the
    // booking-confirmed trigger for the front-desk path. Best-effort and
    // post-commit: a mail failure must not fail the booking creation.
    if booking.status == "confirmed" {
        super::emails::try_queue_booking_confirmation_email(&pool, booking.id).await;
    }

    Ok(booking)
}

/// The staff booking insert and everything that must commit with it, on a
/// caller-owned transaction, so a multi-room group can create every room
/// atomically. Post-commit work lives in `after_booking_created`.
pub(crate) async fn create_booking_tx(
    tx: &mut DbTransaction<'_>,
    user_id: i64,
    input: &BookingInput,
) -> Result<Booking, ApiError> {
    create_booking_with_dnr_tx(tx, user_id, input, false, None).await
}

pub(crate) async fn create_booking_with_dnr_tx(
    tx: &mut DbTransaction<'_>,
    user_id: i64,
    input: &BookingInput,
    can_override_dnr: bool,
    dnr_override_reason: Option<&str>,
) -> Result<Booking, ApiError> {
    let dnr_override = super::helpers::enforce_guest_dnr_tx(
        tx,
        input.guest_id,
        can_override_dnr,
        dnr_override_reason,
    )
    .await?;
    validate_non_negative_booking_charges(
        input.room_rate_override,
        input.extra_bed_charge,
        input.extra_bed_count,
        input.commission_value_override,
        input.tourism_tax_amount,
        input.late_checkout_penalty,
        input.deposit_amount,
        input.amount_paid,
        None,
        None,
        None,
    )?;

    let check_in = parse_date_flexible(&input.check_in_date)
        .map_err(|_| ApiError::BadRequest("Invalid check-in date. Use YYYY-MM-DD".to_string()))?;
    let check_out = parse_date_flexible(&input.check_out_date)
        .map_err(|_| ApiError::BadRequest("Invalid check-out date. Use YYYY-MM-DD".to_string()))?;

    if check_out < check_in {
        return Err(ApiError::BadRequest(
            "Check-out date must be on or after check-in date".to_string(),
        ));
    }
    if (check_out - check_in).num_days() > 365 {
        return Err(ApiError::BadRequest(
            "Booking stay cannot exceed 365 nights".to_string(),
        ));
    }

    let row = sqlx::query(
        r#"
        SELECT r.id, r.room_number, rt.name as room_type,
               COALESCE(r.custom_price, rt.base_price)::text as price_per_night,
               true as available,
               rt.description, rt.max_occupancy, r.status, r.created_at, r.updated_at,
               r.room_type_id
        FROM rooms r
        INNER JOIN room_types rt ON r.room_type_id = rt.id
        WHERE r.id = $1 AND r.is_active = true
        FOR UPDATE OF r
        "#,
    )
    .bind(input.room_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;

    let room = Room {
        id: row.get(0),
        room_number: row.get(1),
        room_type: row.get(2),
        price_per_night: row.get::<String, _>(3).parse().unwrap_or_default(),
        available: row.get(4),
        description: row.get(5),
        max_occupancy: row.get(6),
        status: row.get(7),
        created_at: row.get(8),
        updated_at: row.get(9),
        notes: None,
        is_smoking: None,
        floor: None,
        building: None,
        wing: None,
        bed_override: None,
        is_accessible: None,
        has_view: None,
        view_type: None,
        connecting_room_id: None,
        last_cleaned_at: None,
        last_inspected_at: None,
        status_notes: None,
        custom_price: None,
        is_active: None,
    };
    let room_type_id: i64 = row.get(10);

    let today: NaiveDate = hotel_today(&mut **tx).await?;

    // Only block rooms that are under maintenance or out of order
    let room_status = room.status.as_deref().unwrap_or("available");
    if room_status == "maintenance" || room_status == "out_of_order" {
        return Err(ApiError::BadRequest(format!(
            "Room is not available - currently {}",
            room_status.replace("_", " ")
        )));
    }

    // Only check for ACTIVE bookings that would conflict
    // Active statuses: reserved, confirmed, checked_in, auto_checked_in, pending
    // Inactive statuses (don't block): voided, checked_out, completed

    let conflict_query = r#"
        SELECT EXISTS(
            SELECT 1 FROM bookings
            WHERE room_id = $1 AND status IN ('confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary') AND status != 'voided'
            AND daterange(
                    check_in_date,
                    GREATEST(check_out_date, check_in_date + 1),
                    '[)'
                ) && daterange(
                    $2::date,
                    GREATEST($3::date, $2::date + 1),
                    '[)'
                )
        )
    "#;

    let conflict: bool = sqlx::query_scalar::<_, bool>(conflict_query)
        .bind(input.room_id)
        .bind(check_in)
        .bind(check_out)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if conflict {
        return Err(ApiError::BadRequest(
            "Room is already booked for these dates".to_string(),
        ));
    }

    let (is_tourist, tourism_tax_amount) =
        canonical_tourism_tax_for_guest_tx(&mut **tx, input.guest_id, check_in, check_out).await?;

    let nights = (check_out - check_in).num_days() as i32;
    let is_hourly = nights == 0; // Same-day check-in/check-out = hourly booking
    let billable_nights = if is_hourly { 1 } else { nights }; // Charge 1 night for hourly
    let mut room_rate = input
        .room_rate_override
        .map(|r| Decimal::from_f64_retain(r).unwrap_or(room.price_per_night))
        .unwrap_or(room.price_per_night);
    // The configured room price is tax-inclusive (final price)
    // Store total_amount as the configured price × nights without adding additional tax
    // For hourly bookings (same-day), charge 1 night at the standard rate
    // If daily_rates provided, sum them for subtotal; otherwise use room_rate * nights
    let mut subtotal = if let Some(ref daily_rates) = input.daily_rates {
        let obj = daily_rates.as_object().ok_or_else(|| {
            ApiError::BadRequest(
                "daily_rates must be a JSON object mapping YYYY-MM-DD to price".to_string(),
            )
        })?;
        let mut expected_dates = std::collections::HashSet::new();
        let mut d = check_in;
        while d < check_out {
            expected_dates.insert(d.format("%Y-%m-%d").to_string());
            d = d.succ_opt().unwrap_or(check_out);
        }
        if is_hourly {
            expected_dates.insert(check_in.format("%Y-%m-%d").to_string());
        }
        if obj.len() != expected_dates.len() || !expected_dates.iter().all(|k| obj.contains_key(k))
        {
            return Err(ApiError::BadRequest(
                "daily_rates keys must exactly cover every stay night".to_string(),
            ));
        }
        let mut sum = Decimal::ZERO;
        for (date_key, value) in obj {
            let rate = value
                .as_f64()
                .and_then(Decimal::from_f64_retain)
                .or_else(|| {
                    value
                        .as_str()
                        .and_then(|s| s.trim().parse::<Decimal>().ok())
                })
                .ok_or_else(|| {
                    ApiError::BadRequest(format!(
                        "Invalid nightly rate for {date_key} in daily_rates"
                    ))
                })?;
            if rate < Decimal::ZERO {
                return Err(ApiError::BadRequest(format!(
                    "Nightly rate for {date_key} cannot be negative"
                )));
            }
            sum += rate;
        }
        sum
    } else {
        room_rate * Decimal::from(billable_nights)
    };
    let tax_amount = Decimal::ZERO; // Tax is calculated on frontend using hotel settings rate
    let mut daily_rates_json = input.daily_rates.clone();

    // Channel pricing: when a booking channel is attached, resolve the nightly
    // selling price and snapshot commission + estimated net revenue. Explicit
    // staff-entered prices (daily_rates or room_rate_override) always win —
    // OTA bookings frequently record the channel's actual charged amount —
    // but the commission snapshot is still taken from the booked amount.
    let mut commission_amount: Option<Decimal> = None;
    let mut net_revenue: Option<Decimal> = None;
    let mut channel_pricing_snapshot: Option<serde_json::Value> = None;
    if let Some(channel_id) = input.booking_channel_id {
        let channel =
            crate::modules::booking_channels::repository::find_by_id(&mut **tx, channel_id)
                .await
                .map_err(|_| ApiError::BadRequest("Unknown booking channel".to_string()))?;

        // Explicit commission terms on the booking win over dated rules and
        // channel defaults (e.g. terms copied from an OTA statement).
        let commission = if input.commission_type_override.is_some()
            || input.commission_value_override.is_some()
        {
            commission_override_config(
                input.commission_type_override.as_deref(),
                input.commission_value_override,
                input.commission_scope_override.as_deref(),
            )?
        } else {
            crate::modules::booking_channels::service::commission_config_for_with(
                &mut **tx, &channel, check_in,
            )
            .await?
        };

        let staff_priced = input.daily_rates.is_some() || input.room_rate_override.is_some();
        // Per-night source rates: rate-plan band → weekday/weekend → base.
        let sources: Vec<(NaiveDate, Decimal)> = if is_hourly {
            vec![(check_in, room_rate)]
        } else {
            let mut stay_dates = Vec::new();
            let mut date = check_in;
            while date < check_out {
                stay_dates.push(date);
                date += Duration::days(1);
            }
            crate::modules::booking_channels::service::source_rates_for_stay_conn(
                &mut *tx,
                room_type_id,
                &stay_dates,
                input.rate_plan_id,
            )
            .await?
        };

        let nights = crate::modules::booking_channels::service::resolve_channel_nights_with(
            &mut **tx,
            channel_id,
            room_type_id,
            input.rate_plan_id,
            &sources,
        )
        .await?;

        let quote = crate::modules::booking_channels::pricing::resolve_stay(
            nights,
            commission,
            Decimal::ZERO,
            staff_priced.then_some(subtotal),
        );

        // No explicit staff prices → the resolved channel prices become the
        // booked nightly rates (skipped under net-rate rules: the channel owns
        // its sell price, staff still records what the guest was charged).
        if !staff_priced
            && let Some(selling) = quote.selling_subtotal
            && !sources.is_empty()
        {
            let mut rates_map = serde_json::Map::new();
            for night in &quote.nights {
                if let Some(price) = night.selling_price {
                    rates_map.insert(
                        night.date.format("%Y-%m-%d").to_string(),
                        serde_json::Value::from(price.to_string().parse::<f64>().unwrap_or(0.0)),
                    );
                }
            }
            if rates_map.len() == quote.nights.len() {
                subtotal = selling;
                room_rate = (selling / Decimal::from(billable_nights.max(1))).round_dp(2);
                daily_rates_json = Some(serde_json::Value::Object(rates_map));
            }
        }

        commission_amount = quote.commission_amount;
        net_revenue = quote.net_revenue;
        channel_pricing_snapshot = Some(quote.snapshot(channel_id));
    }

    let total_amount = subtotal; // Configured price is the final price

    // Use provided booking_number for online bookings, or auto-generate for walk-ins
    let booking_number = match &input.booking_number {
        Some(bn) if !bn.trim().is_empty() => bn.trim().to_string(),
        _ => booking_svc::generate_booking_number_for_date(today),
    };

    let source = input
        .source
        .clone()
        .unwrap_or_else(|| "walk_in".to_string());

    // Sanitize user-provided text fields
    let booking_remarks = input
        .booking_remarks
        .as_deref()
        .map(Sanitizer::sanitize_notes);
    let special_requests = input
        .special_requests
        .as_deref()
        .map(Sanitizer::sanitize_notes);
    let ota_reference = sanitize_ota_reference(input.ota_reference.as_deref());

    // The deposit columns mirror the deposit payment row recorded from
    // `amount_paid` below — never the client-supplied `deposit_*` fields,
    // which are only an assertion about money and must exist as a real
    // payment row before the refund flow may touch them.
    let deposit_paid = input.amount_paid.is_some_and(|a| a > 0.0);
    let deposit_amount_f64 = input.amount_paid.filter(|a| *a > 0.0);
    // Ignore caller-supplied payment_status; derive cleanly from billable total.
    let initial_billable = subtotal
        + tourism_tax_amount
        + input
            .extra_bed_charge
            .and_then(Decimal::from_f64_retain)
            .unwrap_or(Decimal::ZERO);
    let payment_status = if initial_billable <= Decimal::ZERO {
        "paid".to_string()
    } else {
        "unpaid".to_string()
    };

    // Get the override rate value if provided (to store in rate_override_weekday)
    let rate_override_value = input.room_rate_override;

    // PostgreSQL version: INSERT with RETURNING
    let booking: Booking = {
        let deposit_amount =
            deposit_amount_f64.map(|d| Decimal::from_f64_retain(d).unwrap_or(Decimal::ZERO));
        let rate_override_decimal = rate_override_value.and_then(Decimal::from_f64_retain);
        sqlx::query_as(
            r#"
            INSERT INTO bookings (
                booking_number, guest_id, room_id, check_in_date, check_out_date,
                room_rate, subtotal, tax_amount, total_amount, status, payment_status, payment_method, remarks, created_by, adults, source,
                deposit_paid, deposit_amount, deposit_paid_at, rate_override_weekday, rate_override_weekend, special_requests,
                is_tourist, tourism_tax_amount, extra_bed_count, extra_bed_charge, post_type, daily_rates, cleaning_preference,
                company_id, company_name, booking_channel_id, ota_reference,
                rate_plan_id, commission_type_override, commission_value_override,
                commission_scope_override, commission_amount, net_revenue,
                channel_pricing_snapshot
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'confirmed', $10, $11, $12, $13, 1, $14, $15, $16, CASE WHEN $15 THEN CURRENT_TIMESTAMP ELSE NULL END, $17, $17, $18,
                $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29, $30, $31, $32, $33, $34, $35, $36)
            RETURNING id, booking_number, guest_id, room_id, check_in_date, check_out_date, room_rate, subtotal, tax_amount, discount_amount, total_amount, status, payment_status, payment_method, adults, children, special_requests, remarks, source, booking_channel_id, ota_reference, market_code, discount_percentage, rate_override_weekday, rate_override_weekend, pre_checkin_completed, pre_checkin_completed_at, pre_checkin_token, pre_checkin_token_expires_at, created_by, is_complimentary, complimentary_reason, complimentary_start_date, complimentary_end_date, original_total_amount, complimentary_nights, deposit_paid, deposit_amount, deposit_paid_at, company_id, company_name, payment_note, daily_rates, created_at, updated_at, post_type, cleaning_preference, rate_plan_id, commission_amount, net_revenue, channel_pricing_snapshot
            "#
        )
        .bind(&booking_number)
        .bind(input.guest_id)
        .bind(input.room_id)
        .bind(check_in)
        .bind(check_out)
        .bind(room_rate)
        .bind(subtotal)
        .bind(tax_amount)
        .bind(total_amount)
        .bind(&payment_status)
        .bind(input.payment_method.as_deref())
        .bind(booking_remarks.as_deref())
        .bind(user_id)
        .bind(&source)
        .bind(deposit_paid)
        .bind(deposit_amount)
        .bind(rate_override_decimal)
        .bind(special_requests.as_deref())
        .bind(is_tourist)
        .bind(tourism_tax_amount)
        .bind(input.extra_bed_count)
        .bind(input.extra_bed_charge.map(|v| Decimal::from_f64_retain(v).unwrap_or(Decimal::ZERO)))
        .bind(if is_hourly { Some("hourly") } else { None::<&str> })
        .bind(&daily_rates_json)
        .bind(input.cleaning_preference)
        .bind(input.company_id)
        .bind(input.company_name.as_deref())
        .bind(input.booking_channel_id)
        .bind(ota_reference.as_deref())
        .bind(input.rate_plan_id)
        .bind(input.commission_type_override.as_deref())
        .bind(
            input
                .commission_value_override
                .and_then(Decimal::from_f64_retain),
        )
        .bind(input.commission_scope_override.as_deref())
        .bind(commission_amount)
        .bind(net_revenue)
        .bind(&channel_pricing_snapshot)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?
    };

    if let Some(ref ovr) = dnr_override {
        sqlx::query(
            "UPDATE bookings SET dnr_override_by = $2, dnr_override_reason = $3 WHERE id = $1",
        )
        .bind(booking.id)
        .bind(user_id)
        .bind(&ovr.reason)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

        AuditLog::log_event_tx(
            tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "booking_dnr_override",
                resource_type: "booking",
                resource_id: Some(booking.id),
                details: Some(serde_json::json!({
                    "guest_id": input.guest_id,
                    "dnr_override_reason": ovr.reason,
                    "context": "create_booking",
                })),
                ..Default::default()
            },
        )
        .await?;
    }

    // A reservation holds its room from its arrival day only. A booking that
    // arrives today marks the room reserved (reserved_dirty while it still
    // needs cleaning); a future stay leaves the room alone — it shows on the
    // timeline and the arrival-day sweep holds the room on the day. An
    // occupied room is never overwritten. The booking trigger already ran
    // this; repeating it inside the transaction keeps the rule explicit.
    crate::modules::rooms::queries::reconcile_room_holds(&mut **tx, Some(input.room_id)).await?;

    // Record a deposit payment as part of the same transaction as the booking.
    // `record_checkin_payment_tx` handles the database schema despite its
    // historical name, so a failed payment cannot leave a successful booking
    // with its deposit silently missing.
    if let Some(amount_paid) = input.amount_paid
        && amount_paid > 0.0
    {
        let deposit_payment = CheckInPaymentRecord {
            amount: amount_paid,
            // The deposit row records the tender actually collected for it
            // (`deposit_payment_method`), falling back to the booking-level
            // `payment_method` — the bill's tender — when absent or blank.
            payment_method: input
                .deposit_payment_method
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(str::to_string)
                .or_else(|| input.payment_method.clone())
                .unwrap_or_else(|| "Cash".to_string()),
            payment_type: Some("deposit".to_string()),
            notes: Some("Deposit paid at booking".to_string()),
        };
        record_checkin_payment_tx(tx, booking.id, &deposit_payment, user_id).await?;
    }

    Ok(booking)
}

/// Post-commit follow-up for a staff-created booking: payment status,
/// audit log and history. Best-effort parts never fail the booking.
pub(crate) async fn after_booking_created(
    pool: &DbPool,
    user_id: i64,
    input: &BookingInput,
    booking: &Booking,
) -> Result<(), ApiError> {
    // If a deposit row was inserted above, recompute payment_status so the
    // stored column reflects the new running total (e.g. partial vs unpaid).
    if matches!(input.amount_paid, Some(a) if a > 0.0) {
        crate::modules::payments::handlers::recompute_payment_status(pool, booking.id).await?;
    }

    // Log booking creation (outside transaction - non-critical)
    let _ = AuditLog::log_booking_created(pool, user_id, booking.id, input.guest_id, input.room_id)
        .await;
    record_booking_history(
        pool,
        booking.id,
        None,
        &booking.status,
        Some(user_id),
        Some("Booking created"),
        serde_json::json!({
            "guest_id": booking.guest_id,
            "room_id": booking.room_id,
            "check_in_date": booking.check_in_date.to_string(),
            "check_out_date": booking.check_out_date.to_string(),
            "total_amount": booking.total_amount.to_string(),
            "source": &booking.source,
            "payment_status": &booking.payment_status,
        }),
    )
    .await;

    Ok(())
}

pub async fn get_booking_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(booking_id): Path<i64>,
) -> Result<Json<BookingWithDetails>, ApiError> {
    let row = sqlx::query(GET_BOOKING_BY_ID_QUERY)
        .bind(booking_id)
        .fetch_optional(&pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?
        .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    let mut booking = row_mappers::row_to_booking_with_details(&row);

    let has_booking_access = AuthService::check_permission(&pool, user_id, "bookings:read")
        .await
        .unwrap_or(false)
        || AuthService::check_permission(&pool, user_id, "bookings:manage")
            .await
            .unwrap_or(false);

    let owns_booking = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM user_guests ug INNER JOIN bookings b ON ug.guest_id = b.guest_id WHERE ug.user_id = $1 AND b.id = $2)"
    )
    .bind(user_id)
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    if !has_booking_access && !owns_booking {
        return Err(ApiError::Unauthorized(
            "You don't have permission to view this booking".to_string(),
        ));
    }

    super::auto_checkin::attach_booking_ekyc_summaries(&pool, std::slice::from_mut(&mut booking))
        .await?;

    Ok(Json(booking))
}

pub async fn update_booking_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(booking_id): Path<i64>,
    Json(input): Json<BookingUpdateInput>,
) -> Result<Json<Booking>, ApiError> {
    let existing_booking = booking_svc::fetch_booking_by_id(&pool, booking_id).await?;

    let has_booking_update = AuthService::check_permission(&pool, user_id, "bookings:update")
        .await
        .unwrap_or(false)
        || AuthService::check_permission(&pool, user_id, "bookings:manage")
            .await
            .unwrap_or(false);

    if !has_booking_update {
        return Err(ApiError::Forbidden(
            "You don't have permission to modify this booking".to_string(),
        ));
    }

    validate_non_negative_booking_charges(
        input.room_rate_override,
        input.extra_bed_charge,
        input.extra_bed_count,
        input.commission_value_override,
        input.tourism_tax_amount,
        input.late_checkout_penalty,
        input.deposit_amount,
        None,
        input.total_amount,
        input.rate_override_weekday,
        input.rate_override_weekend,
    )?;

    let new_room_id = if let Some(ref room_id_str) = input.room_id {
        room_id_str
            .parse::<i64>()
            .map_err(|_| ApiError::BadRequest("Invalid room".to_string()))?
    } else {
        existing_booking.room_id
    };

    let new_status = input
        .status
        .as_ref()
        .unwrap_or(&existing_booking.status)
        .clone();
    if matches!(new_status.as_str(), "cancelled" | "comp_cancelled") {
        return Err(ApiError::BadRequest(
            "Use 'voided' for booking status or 'comp_void' for complimentary voids; 'cancelled' is no longer accepted.".to_string(),
        ));
    }
    if matches!(
        existing_booking.status.as_str(),
        "voided" | "comp_void" | "no_show"
    ) {
        return Err(ApiError::BadRequest(format!(
            "Bookings in status '{}' cannot be modified or transitioned via update; use reactivate instead.",
            existing_booking.status
        )));
    }
    if new_status != existing_booking.status
        && let Err(reason) = validate_patch_status_transition(&existing_booking.status, &new_status)
    {
        return Err(ApiError::BadRequest(reason));
    }
    if input.payment_status.as_deref() == Some("cancelled") {
        return Err(ApiError::BadRequest(
            "Use 'void' for payment status; 'cancelled' is no longer accepted.".to_string(),
        ));
    }

    let check_in = if let Some(ref date_str) = input.check_in_date {
        parse_date_flexible(date_str).map_err(|_| {
            ApiError::BadRequest("Invalid check-in date. Use YYYY-MM-DD".to_string())
        })?
    } else {
        existing_booking.check_in_date
    };

    let check_out = if let Some(ref date_str) = input.check_out_date {
        parse_date_flexible(date_str).map_err(|_| {
            ApiError::BadRequest("Invalid check-out date. Use YYYY-MM-DD".to_string())
        })?
    } else {
        existing_booking.check_out_date
    };

    if (input.check_in_date.is_some() || input.check_out_date.is_some()) && check_out < check_in {
        return Err(ApiError::BadRequest(
            "Check-out date must be on or after check-in date".to_string(),
        ));
    }
    if (check_out - check_in).num_days() > 365 {
        return Err(ApiError::BadRequest(
            "Booking stay cannot exceed 365 nights".to_string(),
        ));
    }

    // Optional explicit actual-checkout override. Empty strings are treated as
    // "not provided" so the automatic checkout-transition stamping is preserved.
    let actual_check_out_override: Option<chrono::NaiveDateTime> = match input
        .actual_check_out
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(value) => Some(parse_datetime_flexible(value).map_err(|_| {
            ApiError::BadRequest(
                "Invalid actual checkout date. Use YYYY-MM-DD or an ISO date-time".to_string(),
            )
        })?),
        None => None,
    };

    // Check for room conflicts when room or dates change (skip for non-active statuses)
    let room_changed = input.room_id.is_some() && new_room_id != existing_booking.room_id;
    let dates_changed = input.check_in_date.is_some() || input.check_out_date.is_some();
    let is_inactive_status = matches!(
        new_status.as_str(),
        "voided" | "checked_out" | "completed" | "no_show" | "comp_void"
    );
    if (room_changed || dates_changed) && !is_inactive_status {
        let conflict_query = r#"
            SELECT EXISTS(
                SELECT 1 FROM bookings
                WHERE room_id = $1 AND id != $4
                AND status IN ('confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary') AND status != 'voided'
                AND daterange(
                    check_in_date,
                    GREATEST(check_out_date, check_in_date + 1),
                    '[)'
                ) && daterange(
                    $2::date,
                    GREATEST($3::date, $2::date + 1),
                    '[)'
                )
            )
        "#;

        let conflict: bool = sqlx::query_scalar::<_, bool>(conflict_query)
            .bind(new_room_id)
            .bind(check_in)
            .bind(check_out)
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

        if conflict {
            return Err(ApiError::BadRequest(
                "Room is already booked for these dates".to_string(),
            ));
        }
    }

    let new_room_status_query = "SELECT status FROM rooms WHERE id = $1 AND is_active = true";

    let new_room_status: Option<String> = sqlx::query_scalar(new_room_status_query)
        .bind(new_room_id)
        .fetch_optional(&pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let new_room_status =
        new_room_status.ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;

    if !is_inactive_status && matches!(new_room_status.as_str(), "maintenance" | "out_of_order") {
        return Err(ApiError::BadRequest(format!(
            "Room is not available - currently {}",
            new_room_status.replace('_', " ")
        )));
    }

    // Determine post_type based on dates: hourly if check_in == check_out
    let post_type = if check_in == check_out {
        Some("hourly".to_string())
    } else {
        None // Normal stay
    };

    // bookings.payment_status is now derived from the payments table — every
    // SELECT in bookings_queries.rs overrides it, and recompute_payment_status
    // is called at the end of this handler to keep the stored copy in sync.
    // Ignore any caller-supplied payment_status (used to be a manual dropdown
    // that drifted from reality). Preserve the existing stored value verbatim
    // so the UPDATE below is a no-op for this column; the recompute at the
    // bottom of the handler will replace it with the canonical value.
    let new_payment_status = existing_booking
        .payment_status
        .clone()
        .unwrap_or_else(|| "unpaid".to_string());

    // `deposit_paid`/`deposit_amount` are NOT bound into the UPDATE below —
    // the columns are a write-through mirror of recorded deposit payments.
    // The caller's assertion is applied by `reconcile_booking_deposit_tx`
    // after the UPDATE (which holds the booking row lock), so a forged value
    // can never inflate the refund ceiling.

    // Handle daily_rates, room rate override, or date change - recalculate totals.
    //
    // When dates change without an explicit daily_rates payload, rebuild
    // daily_rates to match the new [check_in, check_out) range, preserving any
    // existing per-night values and filling new nights with the booking's
    // room_rate. Without this, shrinking a stay leaves orphan keys (over-charge
    // on the invoice) and extending leaves missing keys (under-charge).
    let mut daily_rates_json = input.daily_rates.clone();
    if daily_rates_json.is_none()
        && (input.check_in_date.is_some() || input.check_out_date.is_some())
        && check_in < check_out
        && let Some(existing_dr) = existing_booking
            .daily_rates
            .as_ref()
            .and_then(|v| v.as_object())
        && !existing_dr.is_empty()
    {
        let fallback_rate: f64 = existing_booking
            .room_rate
            .to_string()
            .parse()
            .unwrap_or(0.0);
        let mut new_dr = serde_json::Map::new();
        let mut date = check_in;
        while date < check_out {
            let key = date.format("%Y-%m-%d").to_string();
            let value = existing_dr
                .get(&key)
                .cloned()
                .unwrap_or_else(|| serde_json::json!(fallback_rate));
            new_dr.insert(key, value);
            match date.succ_opt() {
                Some(next) => date = next,
                None => break,
            }
        }
        daily_rates_json = Some(serde_json::Value::Object(new_dr));
    }

    let (mut new_room_rate, mut new_subtotal, mut new_total_amount) = if let Some(ref dr) =
        daily_rates_json
    {
        // Daily rates available (caller-supplied or rebuilt) - sum them for subtotal
        let obj = dr.as_object().ok_or_else(|| {
            ApiError::BadRequest(
                "daily_rates must be a JSON object mapping YYYY-MM-DD to price".to_string(),
            )
        })?;
        let mut expected_dates = std::collections::HashSet::new();
        let mut d = check_in;
        while d < check_out {
            expected_dates.insert(d.format("%Y-%m-%d").to_string());
            d = d.succ_opt().unwrap_or(check_out);
        }
        if check_in == check_out {
            expected_dates.insert(check_in.format("%Y-%m-%d").to_string());
        }
        if obj.len() != expected_dates.len() || !expected_dates.iter().all(|k| obj.contains_key(k))
        {
            return Err(ApiError::BadRequest(
                "daily_rates keys must exactly cover every stay night".to_string(),
            ));
        }
        let mut sum = Decimal::ZERO;
        for (date_key, v) in obj {
            let rate = v
                .as_f64()
                .and_then(Decimal::from_f64_retain)
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<Decimal>().ok()))
                .ok_or_else(|| {
                    ApiError::BadRequest(format!(
                        "Invalid nightly rate for {date_key} in daily_rates"
                    ))
                })?;
            if rate < Decimal::ZERO {
                return Err(ApiError::BadRequest(format!(
                    "Nightly rate for {date_key} cannot be negative"
                )));
            }
            sum += rate;
        }
        let subtotal = sum;
        let existing_discount = existing_booking.discount_amount.unwrap_or(Decimal::ZERO);
        let total_amount = (subtotal - existing_discount).max(Decimal::ZERO);
        let room_rate = if let Some(rate_override) = input.room_rate_override {
            Decimal::from_f64_retain(rate_override).unwrap_or(existing_booking.room_rate)
        } else {
            existing_booking.room_rate
        };
        (Some(room_rate), Some(subtotal), Some(total_amount))
    } else if let Some(rate_override) = input.room_rate_override {
        let nights = std::cmp::max((check_out - check_in).num_days() as i32, 1);
        let room_rate =
            Decimal::from_f64_retain(rate_override).unwrap_or(existing_booking.room_rate);
        let subtotal = room_rate * Decimal::from(nights);
        let existing_discount = existing_booking.discount_amount.unwrap_or(Decimal::ZERO);
        let total_amount = (subtotal - existing_discount).max(Decimal::ZERO);
        (Some(room_rate), Some(subtotal), Some(total_amount))
    } else if input.check_out_date.is_some() || input.check_in_date.is_some() {
        // Dates changed without explicit rate override - recalculate using existing room rate
        let nights = std::cmp::max((check_out - check_in).num_days() as i32, 1);
        let room_rate = existing_booking.room_rate;
        let subtotal = room_rate * Decimal::from(nights);
        let existing_discount = existing_booking.discount_amount.unwrap_or(Decimal::ZERO);
        let total_amount = (subtotal - existing_discount).max(Decimal::ZERO);
        (None, Some(subtotal), Some(total_amount))
    } else {
        (None, None, None)
    };

    // Channel re-resolution: when the amendment changes what was charged or
    // how it was sourced (dates, room, channel, rate plan, explicit prices,
    // commission terms), a fresh snapshot is recorded so booking_history plus
    // the new snapshot together reproduce the economics at each point in time.
    // Updates that don't touch pricing leave the original snapshot intact.
    let pricing_changed = input.booking_channel_id.is_some()
        || input.rate_plan_id.is_some()
        || dates_changed
        || room_changed
        || input.daily_rates.is_some()
        || input.room_rate_override.is_some()
        || input.commission_type_override.is_some()
        || input.commission_value_override.is_some()
        || input.commission_scope_override.is_some();
    let mut new_commission_amount: Option<Decimal> = None;
    let mut new_net_revenue: Option<Decimal> = None;
    let mut new_channel_snapshot: Option<serde_json::Value> = None;
    let effective_channel_id = input
        .booking_channel_id
        .or(existing_booking.booking_channel_id);
    if pricing_changed && let Some(channel_id) = effective_channel_id {
        let channel = crate::modules::booking_channels::repository::find_by_id(&pool, channel_id)
            .await
            .map_err(|_| ApiError::BadRequest("Unknown booking channel".to_string()))?;
        let effective_rate_plan = input.rate_plan_id.or(existing_booking.rate_plan_id);
        let new_room_type_id: i64 =
            sqlx::query_scalar("SELECT room_type_id FROM rooms WHERE id = $1")
                .bind(new_room_id)
                .fetch_one(&pool)
                .await
                .map_err(ApiError::from)?;

        // Effective commission terms: explicit booking override > dated rule >
        // channel default. Overrides supplied on this update replace the
        // stored ones; otherwise the stored override keeps winning.
        let commission = if input.commission_type_override.is_some()
            || input.commission_value_override.is_some()
        {
            commission_override_config(
                input.commission_type_override.as_deref(),
                input.commission_value_override,
                input.commission_scope_override.as_deref(),
            )?
        } else {
            let (stored_type, stored_value, stored_scope): (
                Option<String>,
                Option<Decimal>,
                Option<String>,
            ) = sqlx::query_as(
                "SELECT commission_type_override, commission_value_override, \
                 commission_scope_override FROM bookings WHERE id = $1",
            )
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .map_err(ApiError::from)?;
            if stored_type.is_some() || stored_value.is_some() {
                crate::modules::booking_channels::pricing::CommissionConfig {
                    commission_type: stored_type.unwrap_or_else(|| "none".to_string()),
                    value: stored_value.unwrap_or(Decimal::ZERO),
                    scope: stored_scope.unwrap_or_else(|| "per_booking".to_string()),
                }
            } else {
                crate::modules::booking_channels::service::commission_config_for(
                    &pool, &channel, check_in,
                )
                .await?
            }
        };

        let mut dates: Vec<NaiveDate> = Vec::new();
        let mut date = check_in;
        while date < check_out {
            dates.push(date);
            date += Duration::days(1);
        }
        let mut sources: Vec<(NaiveDate, Decimal)> = if dates.is_empty() {
            Vec::new()
        } else {
            let mut conn = pool.acquire().await.map_err(ApiError::from)?;
            crate::modules::booking_channels::service::source_rates_for_stay_conn(
                &mut conn,
                new_room_type_id,
                &dates,
                effective_rate_plan,
            )
            .await?
        };
        if check_in == check_out {
            sources.push((
                check_in,
                new_room_rate.unwrap_or(existing_booking.room_rate),
            ));
        }

        let nights = crate::modules::booking_channels::service::resolve_channel_nights(
            &pool,
            channel_id,
            new_room_type_id,
            effective_rate_plan,
            &sources,
        )
        .await?;

        // This update's explicit prices are authoritative; without them a
        // fully rule-priced stay rewrites daily_rates to the channel prices.
        let staff_priced = input.daily_rates.is_some() || input.room_rate_override.is_some();
        let effective_subtotal = new_subtotal.unwrap_or(existing_booking.subtotal);
        let quote = crate::modules::booking_channels::pricing::resolve_stay(
            nights,
            commission,
            Decimal::ZERO,
            Some(effective_subtotal),
        );

        if !staff_priced
            && let Some(selling) = quote.selling_subtotal
            && !sources.is_empty()
        {
            let mut rates_map = serde_json::Map::new();
            for night in &quote.nights {
                if let Some(price) = night.selling_price {
                    rates_map.insert(
                        night.date.format("%Y-%m-%d").to_string(),
                        serde_json::Value::from(price.to_string().parse::<f64>().unwrap_or(0.0)),
                    );
                }
            }
            if rates_map.len() == quote.nights.len() {
                let billable = std::cmp::max((check_out - check_in).num_days() as i32, 1);
                let existing_discount = existing_booking.discount_amount.unwrap_or(Decimal::ZERO);
                new_room_rate = Some((selling / Decimal::from(billable)).round_dp(2));
                new_subtotal = Some(selling);
                new_total_amount = Some((selling - existing_discount).max(Decimal::ZERO));
                daily_rates_json = Some(serde_json::Value::Object(rates_map));
            }
        }

        new_commission_amount = quote.commission_amount;
        new_net_revenue = quote.net_revenue;
        new_channel_snapshot = Some(quote.snapshot(channel_id));
    }

    let tourism_tax_inputs_changed = input.is_tourist.is_some()
        || input.tourism_tax_amount.is_some()
        || input.check_in_date.is_some()
        || input.check_out_date.is_some();
    let (canonical_is_tourist, canonical_tourism_tax_amount) = if tourism_tax_inputs_changed {
        let (is_tourist, tax_amount) =
            canonical_tourism_tax_for_guest(&pool, existing_booking.guest_id, check_in, check_out)
                .await?;
        (Some(is_tourist), Some(tax_amount))
    } else {
        (None, None)
    };
    let clear_company = input.clear_company.unwrap_or(false);
    let ota_reference = sanitize_ota_reference(input.ota_reference.as_deref());

    let (stored_tourism_tax, stored_extra_bed): (Decimal, Decimal) = sqlx::query_as(
        "SELECT COALESCE(tourism_tax_amount, 0), COALESCE(extra_bed_charge, 0) FROM bookings WHERE id = $1",
    )
    .bind(booking_id)
    .fetch_one(&pool)
    .await
    .map_err(ApiError::from)?;

    let effective_tourism_tax = canonical_tourism_tax_amount.unwrap_or(stored_tourism_tax);
    let effective_extra_bed = match input.extra_bed_charge.and_then(Decimal::from_f64_retain) {
        Some(charge) => charge,
        None => stored_extra_bed,
    };
    let billable_total = new_total_amount.unwrap_or(existing_booking.total_amount)
        + effective_tourism_tax
        + effective_extra_bed;

    let default_terms_days =
        settings_cache::get_positive_i32(&pool, "default_payment_terms_days", 30).await as i64;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;

    // Acquire group lock BEFORE booking row lock (canonical lock order matching
    // group checkout / guest cancellation) so concurrent updates/cancels cannot deadlock.
    let expected_group_id = booking_group_id(&mut *tx, booking_id).await?;
    if expected_group_id.is_some()
        && (input.check_in_date.is_some() || input.check_out_date.is_some())
        && check_out <= check_in
    {
        return Err(ApiError::BadRequest(
            "Group booking check-out date must be after check-in date".to_string(),
        ));
    }
    if let Some(group_id) = expected_group_id {
        crate::modules::booking_groups::repository::BookingGroupRepository::lock_tx(
            &mut tx, group_id,
        )
        .await?;
    }

    // Acquire row lock inside the transaction before re-running conflict and
    // checkout-balance guards so concurrent edits/payments/voids serialize cleanly.
    let locked_row: Option<(String, Option<i64>)> =
        sqlx::query_as("SELECT status, booking_group_id FROM bookings WHERE id = $1 FOR UPDATE")
            .bind(booking_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;
    let (locked_status, locked_group_id) =
        locked_row.ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;
    if locked_status != existing_booking.status || locked_group_id != expected_group_id {
        return Err(ApiError::Conflict(
            "Booking status changed concurrently; please refresh and retry.".to_string(),
        ));
    }

    if (room_changed || dates_changed) && !is_inactive_status {
        let conflict: bool = sqlx::query_scalar::<_, bool>(
            r#"
            SELECT EXISTS(
                SELECT 1 FROM bookings
                WHERE room_id = $1 AND id != $4
                AND status IN ('confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary') AND status != 'voided'
                AND daterange(
                    check_in_date,
                    GREATEST(check_out_date, check_in_date + 1),
                    '[)'
                ) && daterange(
                    $2::date,
                    GREATEST($3::date, $2::date + 1),
                    '[)'
                )
            )
            "#,
        )
        .bind(new_room_id)
        .bind(check_in)
        .bind(check_out)
        .bind(booking_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
        if conflict {
            return Err(ApiError::BadRequest(
                "Room is already booked for these dates".to_string(),
            ));
        }
    }

    let is_checkout_transition = matches!(new_status.as_str(), "checked_out" | "completed")
        && !matches!(
            existing_booking.status.as_str(),
            "checked_out" | "completed"
        );
    if is_checkout_transition
        && (input.deposit_paid == Some(true) || input.deposit_amount.is_some_and(|a| a > 0.0))
    {
        return Err(ApiError::BadRequest(
            "Cannot collect a keycard deposit while checking out; settle the deposit separately."
                .to_string(),
        ));
    }

    let (effective_company_id, effective_company_name): (Option<i64>, Option<String>) =
        if clear_company {
            (None, None)
        } else {
            let resolved_id = input.company_id.or(existing_booking.company_id);
            let requested_name = input
                .company_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let existing_name = existing_booking
                .company_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let resolved_name = if let Some(cid) = input.company_id {
                if let Some(name) = requested_name {
                    Some(name)
                } else {
                    let db_name: Option<String> =
                        sqlx::query_scalar("SELECT company_name FROM companies WHERE id = $1")
                            .bind(cid)
                            .fetch_optional(&mut *tx)
                            .await
                            .map_err(|e| ApiError::Database(e.to_string()))?;
                    let canonical = db_name
                        .map(|n| n.trim().to_string())
                        .filter(|n| !n.is_empty())
                        .ok_or_else(|| {
                            ApiError::BadRequest(
                                "Selected company account does not exist or has no company name"
                                    .to_string(),
                            )
                        })?;
                    Some(canonical)
                }
            } else {
                requested_name.or(existing_name)
            };
            (resolved_id, resolved_name)
        };
    let effective_has_company_billing =
        booking_has_company_billing(effective_company_name.as_deref());

    ensure_checkout_balance_resolved(
        &mut *tx,
        booking_id,
        &existing_booking,
        &new_status,
        billable_total,
        effective_has_company_billing,
    )
    .await?;

    // Must release voucher shares BEFORE setting status = 'voided' and BEFORE
    // voiding payments (`release_room_share_tx` aborts on `status == "voided"`
    // and inspects live payments to decide whether the share is frozen).
    if existing_booking.status != "voided" && new_status == "voided" {
        if locked_group_id.is_some() {
            crate::modules::booking_groups::voucher_resplit::return_voucher_if_final_room_tx(
                &mut tx, booking_id,
            )
            .await?;
            crate::modules::booking_groups::voucher_resplit::release_room_share_tx(
                &mut tx,
                booking_id,
                Some(user_id),
            )
            .await?;
        } else {
            crate::modules::booking_groups::voucher_resplit::return_unpaid_single_room_voucher_tx(
                &mut tx,
                booking_id,
                input.remarks.as_deref().unwrap_or("Booking voided"),
            )
            .await?;
        }
    }

    let mut booking: Booking = {
        let rate_override_decimal = input.room_rate_override.and_then(Decimal::from_f64_retain);
        sqlx::query_as(
            r#"UPDATE bookings SET
                room_id = $1, status = $2, check_in_date = $3, check_out_date = $4,
                post_type = $5, payment_status = $6,
                deposit_paid = COALESCE($8, deposit_paid),
                deposit_amount = COALESCE($9, deposit_amount),
                deposit_paid_at = CASE WHEN $8 = true AND deposit_paid_at IS NULL THEN CURRENT_TIMESTAMP ELSE deposit_paid_at END,
                company_id = CASE WHEN $27 = true THEN NULL ELSE COALESCE($10, company_id) END,
                company_name = CASE WHEN $27 = true THEN NULL ELSE COALESCE($11, company_name) END,
                payment_note = COALESCE($12, payment_note),
                remarks = COALESCE($13, remarks),
                source = COALESCE($14, source),
                payment_method = COALESCE($15, payment_method),
                room_rate = COALESCE($16, room_rate),
                subtotal = COALESCE($17, subtotal),
                total_amount = COALESCE($18, total_amount),
                rate_override_weekday = COALESCE($19, rate_override_weekday),
                rate_override_weekend = COALESCE($19, rate_override_weekend),
                special_requests = COALESCE($20, special_requests),
                is_tourist = COALESCE($21, is_tourist),
                tourism_tax_amount = COALESCE($22, tourism_tax_amount),
                extra_bed_count = COALESCE($23, extra_bed_count),
                extra_bed_charge = COALESCE($24, extra_bed_charge),
                daily_rates = COALESCE($25, daily_rates),
                cleaning_preference = COALESCE($26, cleaning_preference),
                actual_check_out = COALESCE($28, CASE WHEN $2 = 'checked_out' AND actual_check_out IS NULL THEN CURRENT_TIMESTAMP ELSE actual_check_out END),
                booking_channel_id = COALESCE($29, booking_channel_id),
                ota_reference = COALESCE($30, ota_reference),
                rate_plan_id = COALESCE($31, rate_plan_id),
                commission_type_override = COALESCE($32, commission_type_override),
                commission_value_override = COALESCE($33, commission_value_override),
                commission_scope_override = COALESCE($34, commission_scope_override),
                commission_amount = COALESCE($35, commission_amount),
                net_revenue = COALESCE($36, net_revenue),
                channel_pricing_snapshot = COALESCE($37, channel_pricing_snapshot),
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $7
            RETURNING id, booking_number, guest_id, room_id, check_in_date, check_out_date, room_rate, subtotal, tax_amount, discount_amount, total_amount, status, payment_status, payment_method, adults, children, special_requests, remarks, source, booking_channel_id, ota_reference, market_code, discount_percentage, rate_override_weekday, rate_override_weekend, pre_checkin_completed, pre_checkin_completed_at, pre_checkin_token, pre_checkin_token_expires_at, created_by, is_complimentary, complimentary_reason, complimentary_start_date, complimentary_end_date, original_total_amount, complimentary_nights, deposit_paid, deposit_amount, deposit_paid_at, company_id, company_name, payment_note, daily_rates, created_at, updated_at, post_type, cleaning_preference, rate_plan_id, commission_amount, net_revenue, channel_pricing_snapshot"#
        )
        .bind(new_room_id)
        .bind(&new_status)
        .bind(check_in)
        .bind(check_out)
        .bind(&post_type)
        .bind(&new_payment_status)
        .bind(booking_id)
        // $8/$9 (deposit_paid/deposit_amount): bound NULL so the COALESCE
        // no-ops — deposit columns are reconciled against the payments
        // ledger by `reconcile_booking_deposit_tx` below, never written
        // verbatim from the request.
        .bind(Option::<bool>::None)
        .bind(Option::<Decimal>::None)
        .bind(effective_company_id)
        .bind(&effective_company_name)
        .bind(&input.payment_note)
        .bind(&input.remarks)
        .bind(&input.source)
        .bind(&input.payment_method)
        .bind(new_room_rate)
        .bind(new_subtotal)
        .bind(new_total_amount)
        .bind(rate_override_decimal)
        .bind(&input.special_requests)
        .bind(canonical_is_tourist)
        .bind(canonical_tourism_tax_amount)
        .bind(input.extra_bed_count)
        .bind(input.extra_bed_charge.map(|v| Decimal::from_f64_retain(v).unwrap_or(Decimal::ZERO)))
        .bind(&daily_rates_json)
        .bind(input.cleaning_preference)
        .bind(clear_company)
        .bind(actual_check_out_override
            .map(|dt| chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(dt, chrono::Utc)))
        .bind(input.booking_channel_id)
        .bind(ota_reference.as_deref())
        .bind(input.rate_plan_id)
        .bind(input.commission_type_override.as_deref())
        .bind(
            input
                .commission_value_override
                .and_then(Decimal::from_f64_retain),
        )
        .bind(input.commission_scope_override.as_deref())
        .bind(new_commission_amount)
        .bind(new_net_revenue)
        .bind(&new_channel_snapshot)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| {
            if let sqlx::Error::Database(db_err) = &e
                && db_err.code().as_deref() == Some("23P01")
            {
                ApiError::BadRequest("Room is already booked for these dates".to_string())
            } else {
                ApiError::Database(e.to_string())
            }
        })?
    };

    // Apply any deposit assertion against the payments ledger (collect mints a
    // real deposit payment; waive is rejected while one exists). The UPDATE
    // above already holds the booking row lock, so this serializes with every
    // other payment-path writer on this booking. The end-of-handler
    // recompute_payment_status picks up a newly inserted deposit row.
    reconcile_booking_deposit_tx(&mut tx, booking_id, &input, user_id).await?;

    let old_status = existing_booking.status.as_str();
    let initial_updated_status = booking.status.clone();

    if old_status != initial_updated_status.as_str() {
        let mut nights_credited = 0;
        match initial_updated_status.as_str() {
            "voided" => {
                // Void all linked payments/ledgers, restore credits, and refresh
                // group totals inside the same transaction (voucher resplit
                // already ran above before `status` flipped to `'voided'`).
                void_booking_payments_tx(&mut tx, booking_id).await?;
                void_booking_ledgers_tx(
                    &mut tx,
                    booking_id,
                    Some(user_id),
                    input.remarks.as_deref().unwrap_or("Booking voided"),
                )
                .await?;
                nights_credited =
                    restore_complimentary_credits_tx(&mut tx, &existing_booking).await?;
                if nights_credited > 0 {
                    booking.status = "comp_void".to_string();
                }
                if matches!(
                    old_status,
                    "checked_in" | "auto_checked_in" | "late_checkout"
                ) {
                    let other_in_house: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM bookings WHERE room_id = $1 AND id <> $2 \
                         AND status IN ('checked_in', 'auto_checked_in', 'late_checkout'))",
                    )
                    .bind(booking.room_id)
                    .bind(booking_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| ApiError::Database(e.to_string()))?;
                    if !other_in_house {
                        sqlx::query(
                            "UPDATE rooms SET status = 'available', updated_at = CURRENT_TIMESTAMP \
                             WHERE id = $1 AND status = 'occupied'",
                        )
                        .bind(booking.room_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| ApiError::Database(e.to_string()))?;
                        crate::modules::rooms::queries::reconcile_room_holds(
                            &mut *tx,
                            Some(booking.room_id),
                        )
                        .await?;
                    }
                }
                crate::modules::payments::service::recompute_payment_status_tx(&mut tx, booking_id)
                    .await?;
                if let Some(group_id) = locked_group_id {
                    crate::modules::booking_groups::repository::BookingGroupRepository::refresh_totals_tx(
                        &mut tx, group_id,
                    )
                    .await?;
                }
            }
            "checked_out" | "completed" => {
                // Auto-post company room charges to customer_ledgers on checkout.
                //
                // Idempotent: skip if a non-reversal room_charge row already
                // exists for this booking. Runs on `tx` (money path): if the
                // ledger post fails, the checkout rolls back rather than
                // completing with the receivable silently missing.
                if let Some(co_name) = booking.company_name.as_deref()
                    && !co_name.trim().is_empty()
                {
                    auto_post_company_ledger(
                        &mut tx,
                        &booking,
                        co_name,
                        check_in,
                        check_out,
                        user_id,
                        default_terms_days,
                    )
                    .await?;
                }
            }
            _ => {}
        }

        record_booking_history_tx(
            &mut tx,
            booking_id,
            Some(old_status),
            booking.status.as_str(),
            Some(user_id),
            input.remarks.as_deref().or(input.payment_note.as_deref()),
            serde_json::json!({
                "room_id": booking.room_id,
                "payment_status": &booking.payment_status,
                "balance_affecting_total": booking.total_amount.to_string(),
                "complimentary_nights_restored": nights_credited,
            }),
        )
        .await?;
    }
    let updated_status = booking.status.as_str();

    // Sync customer_ledgers.amount when the booking total changes.
    //
    // Why: company-billing bookings auto-create a room-charge ledger row at
    // checkout (RoomManagementPage.handleCheckOut) using the booking's
    // total_amount at that moment. If the booking is later edited (dates,
    // daily_rates, rate override), the ledger row's amount drifts and the
    // ledger UI shows a balance that no longer matches the receipt. We apply
    // the delta — not the raw new total — so any extras already on the row
    // (e.g. late-checkout penalty) are preserved. Skip rows that are paid,
    // partial-with-too-much-already-paid, or void to respect DB
    // constraints (positive_amount, paid_amount <= amount). Runs on `tx`
    // (money path): a failed sync now rolls back the booking edit instead of
    // leaving the ledger silently out of sync with the new total.
    let old_billable = existing_booking.total_amount + stored_tourism_tax + stored_extra_bed;
    let delta = billable_total - old_billable;
    if !delta.is_zero() {
        let sync_res = sqlx::query(
            r#"UPDATE customer_ledgers
                SET amount = amount + $1,
                    net_amount = CASE WHEN net_amount IS NOT NULL THEN net_amount + $1 ELSE NULL END,
                    status = CASE WHEN amount + $1 <= paid_amount THEN 'paid' ELSE status END
              WHERE booking_id = $2
                AND status IN ('pending', 'partial')
                AND post_type = 'room_charge'
                AND COALESCE(is_reversal, false) = false
                AND amount + $1 > 0
                AND amount + $1 >= paid_amount"#,
        )
        .bind(delta)
        .bind(booking_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

        if sync_res.rows_affected() > 0 {
            log::info!(
                "Synced customer_ledgers.amount by delta {} on {} row(s) for booking {}",
                delta,
                sync_res.rows_affected(),
                booking_id
            );
        }
    }

    // Log booking update. Runs on `tx` so the audit row commits atomically
    // with the mutation it describes (a rejected/rolled-back mutation must
    // not leave an audit row behind).
    let action =
        if old_status != updated_status && matches!(updated_status, "checked_out" | "completed") {
            "booking_checkout"
        } else {
            "booking_updated"
        };
    let changes = serde_json::json!({
        "booking_number": existing_booking.booking_number,
        "before": {
            "room_id": existing_booking.room_id,
            "status": old_status,
            "check_in_date": existing_booking.check_in_date,
            "check_out_date": existing_booking.check_out_date,
            "payment_status": existing_booking.payment_status,
            "room_rate": existing_booking.room_rate.to_string(),
        },
        "after": {
            "room_id": booking.room_id,
            "status": updated_status,
            "check_in_date": booking.check_in_date,
            "check_out_date": booking.check_out_date,
            "payment_status": booking.payment_status,
            "room_rate": booking.room_rate.to_string(),
        },
    });
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action,
            resource_type: "booking",
            resource_id: Some(booking.id),
            details: Some(changes),
            ..Default::default()
        },
    )
    .await?;

    // Record in booking_modifications audit trail
    let modification_type = if old_status != updated_status {
        "status_change"
    } else if new_room_rate.is_some() {
        "rate_change"
    } else if input.check_in_date.is_some() || input.check_out_date.is_some() {
        "date_change"
    } else if new_room_id != existing_booking.room_id {
        "room_change"
    } else {
        "general_update"
    };
    let old_value = serde_json::json!({
        "status": &existing_booking.status,
        "room_id": existing_booking.room_id,
        "room_rate": existing_booking.room_rate.to_string(),
        "check_in_date": existing_booking.check_in_date.to_string(),
        "check_out_date": existing_booking.check_out_date.to_string(),
        "payment_status": &existing_booking.payment_status,
        "total_amount": existing_booking.total_amount.to_string(),
    });
    let new_value = serde_json::json!({
        "status": &booking.status,
        "room_id": booking.room_id,
        "room_rate": booking.room_rate.to_string(),
        "check_in_date": booking.check_in_date.to_string(),
        "check_out_date": booking.check_out_date.to_string(),
        "payment_status": &booking.payment_status,
        "total_amount": booking.total_amount.to_string(),
    });
    let price_adj = new_total_amount
        .map(|t| t - existing_booking.total_amount)
        .unwrap_or(rust_decimal::Decimal::ZERO);
    sqlx::query(
        "INSERT INTO booking_modifications (booking_id, modification_type, old_value, new_value, price_adjustment, modified_by) VALUES ($1, $2, $3, $4, $5, $6)"
    )
    .bind(booking_id)
    .bind(modification_type)
    .bind(&old_value)
    .bind(&new_value)
    .bind(crate::core::db::decimal_to_db(price_adj))
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // A room of a multi-room booking changed (dates, rate, status): keep the
    // group's dates and totals in step with its rooms.
    crate::modules::booking_groups::repository::BookingGroupRepository::refresh_for_booking_tx(
        &mut tx, booking_id,
    )
    .await?;

    if !matches!(booking.status.as_str(), "voided" | "comp_void") {
        crate::modules::payments::repository::PaymentRepository::refresh_booking_invoice_settlement_tx(
            &mut tx, booking_id,
        )
        .await?;
    }

    tx.commit().await.map_err(ApiError::from)?;

    // ------------------------------------------------------------------
    // Best-effort side effects, on their own connection AFTER commit. See
    // the comment above `let mut tx = pool.begin()...` for why these are not
    // part of the transaction.
    // ------------------------------------------------------------------

    if new_room_id != existing_booking.room_id {
        if let Err(e) =
            reconcile_room_status_after_booking_release(&pool, existing_booking.room_id, booking_id)
                .await
        {
            log::warn!(
                "Failed to reconcile old room {} after moving booking {}: {}",
                existing_booking.room_id,
                booking_id,
                e
            );
        }

        // The new room is held only from the stay's arrival day, and an
        // occupied room is never overwritten.
        if let Err(e) =
            crate::modules::rooms::queries::reconcile_room_holds(&pool, Some(new_room_id)).await
        {
            log::warn!(
                "Failed to reconcile new room {} after moving booking {}: {}",
                new_room_id,
                booking_id,
                e
            );
        }
    }

    if old_status != updated_status {
        match updated_status {
            "voided" | "comp_void" => {
                if let Err(e) =
                    reconcile_room_status_after_booking_release(&pool, new_room_id, booking_id)
                        .await
                {
                    log::warn!(
                        "Failed to reconcile room {} after voiding booking {}: {}",
                        new_room_id,
                        booking_id,
                        e
                    );
                }

                if let Err(e) = crate::modules::loyalty::service::reverse_booking_points(
                    &pool,
                    booking_id,
                    Some(user_id),
                    "Booking voided",
                )
                .await
                {
                    log::warn!(
                        "Failed to reverse loyalty points for voided booking {}: {}",
                        booking_id,
                        e
                    );
                }
            }
            "no_show" => {
                if let Err(e) =
                    reconcile_room_status_after_booking_release(&pool, new_room_id, booking_id)
                        .await
                {
                    log::warn!(
                        "Failed to reconcile room {} after no_show booking {}: {}",
                        new_room_id,
                        booking_id,
                        e
                    );
                }
            }
            "checked_out" | "completed" => {
                let upcoming_reservation_query = r#"
                    SELECT EXISTS(
                        SELECT 1 FROM bookings
                        WHERE room_id = $1 AND id != $2
                          AND status IN ('confirmed', 'pending', 'pending_payment', 'pending_confirmation')
                          AND check_in_date <= CURRENT_DATE
                          AND check_out_date >= CURRENT_DATE
                    )
                "#;

                // Only a guest arriving today holds the room while it is
                // cleaned; a future stay leaves it plain dirty.
                let has_upcoming_reservation =
                    sqlx::query_scalar::<_, bool>(upcoming_reservation_query)
                        .bind(new_room_id)
                        .bind(booking_id)
                        .fetch_one(&pool)
                        .await
                        .unwrap_or(false);

                let next_room_status = if has_upcoming_reservation {
                    "reserved_dirty"
                } else {
                    "dirty"
                };

                // Staff must clean the room before the next guest can check in.
                let other_occupied: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM bookings WHERE room_id = $1 AND id <> $2 \
                     AND status IN ('checked_in', 'auto_checked_in', 'late_checkout'))",
                )
                .bind(new_room_id)
                .bind(booking_id)
                .fetch_one(&pool)
                .await
                .unwrap_or(false);
                if !other_occupied {
                    log::info!(
                        "Setting room {} to {} after checkout (booking {})",
                        new_room_id,
                        next_room_status,
                        booking_id
                    );
                    let result = sqlx::query("UPDATE rooms SET status = $1 WHERE id = $2")
                        .bind(next_room_status)
                        .bind(new_room_id)
                        .execute(&pool)
                        .await;
                    match result {
                        Ok(r) => log::info!(
                            "Room {} set to {}, rows affected: {}",
                            new_room_id,
                            next_room_status,
                            r.rows_affected()
                        ),
                        Err(e) => log::error!(
                            "Failed to set room {} to {}: {}",
                            new_room_id,
                            next_room_status,
                            e
                        ),
                    }
                }

                if let Err(e) =
                    crate::modules::housekeeping::service::ensure_checkout_cleaning_task_for_room(
                        &pool,
                        new_room_id,
                        user_id,
                    )
                    .await
                {
                    log::warn!(
                        "Failed to create housekeeping task for checked-out booking {} in room {}: {}",
                        booking_id,
                        new_room_id,
                        e
                    );
                }

                // Generate an invoice number for this checked-out booking. Best-effort:
                // failure here must not block the checkout itself.
                match crate::modules::payments::service::ensure_invoice_for_booking(
                    &pool, booking_id, user_id,
                )
                .await
                {
                    Ok(invoice_number) => {
                        if let Err(e) =
                            crate::modules::payments::service::queue_checkout_receipt_email(
                                &pool,
                                booking_id,
                                &invoice_number,
                            )
                            .await
                        {
                            log::warn!(
                                "Failed to queue checkout receipt for booking {booking_id}: {e}"
                            );
                        }
                    }
                    Err(e) => log::warn!(
                        "Failed to create invoice for checked-out booking {}: {}",
                        booking_id,
                        e
                    ),
                }

                if let Err(e) = crate::modules::loyalty::service::award_eligible_booking_points(
                    &pool,
                    booking_id,
                    None,
                    Some(user_id),
                )
                .await
                {
                    log::warn!(
                        "Failed to award loyalty points for checked-out booking {}: {}",
                        booking_id,
                        e
                    );
                }
            }
            "checked_in" | "auto_checked_in" => {
                if let Err(e) = sqlx::query(
                    "UPDATE rooms SET status = 'occupied' WHERE id = $1 \
                     AND EXISTS(SELECT 1 FROM bookings WHERE id = $2 AND check_in_date <= CURRENT_DATE)",
                )
                .bind(new_room_id)
                .bind(booking_id)
                .execute(&pool)
                .await
                {
                    log::warn!(
                        "Failed to mark room {} occupied for booking {}: {}",
                        new_room_id,
                        booking_id,
                        e
                    );
                }
            }
            "confirmed" => {
                // The booking-confirmed trigger for staff edits (e.g. a
                // pending_confirmation reservation being accepted). The payment
                // paths confirm the booking too, but they send their own
                // payment-confirmation mail instead, so this arm is not reached
                // from there. Keyed on the booking id, so a booking that leaves
                // and re-enters `confirmed` still mails the guest only once.
                super::emails::try_queue_booking_confirmation_email(&pool, booking_id).await;
            }
            _ => {}
        }

        // Back-fill night audit postings when a booking enters a "stayed" status.
        // Handles edits that advance a back-dated booking past a closed audit.
        if matches!(
            updated_status,
            "checked_in" | "auto_checked_in" | "checked_out" | "late_checkout" | "completed"
        ) && let Err(e) = crate::modules::night_audit::service::backfill_booking_posted_nights(
            &pool, booking_id, user_id,
        )
        .await
        {
            log::warn!(
                "Failed to backfill posted nights for booking {}: {}",
                booking_id,
                e
            );
        }
    }

    // total_amount may have changed (rate override, dates, daily_rates rebuild,
    // tourism tax, extra bed) — re-derive payment_status against the unchanged
    // sum of completed payments so the chip reflects reality.
    if let Err(e) =
        crate::modules::payments::handlers::recompute_payment_status(&pool, booking_id).await
    {
        log::warn!(
            "Failed to recompute payment status for booking {}: {}",
            booking_id,
            e
        );
    }

    Ok(Json(booking))
}

// Retained although no route reaches it: tests/booking_service.rs
// (postgres_concurrent_reactivation_allows_only_one_success, run explicitly by
// .github/workflows/ci.yml:126) exercises THIS transactional implementation,
// while the live route path goes through services::bookings::reactivate_booking,
// which uses no transaction at all. Until the live path is made transactional
// and the concurrency test repointed at it, deleting this silently deletes the
// only reactivation concurrency guarantee CI enforces.
/// Reactivate a voided booking
/// Changes status from 'voided' to 'confirmed' and reserves the room
#[allow(dead_code)] // used by tests/booking_service.rs
pub async fn reactivate_booking_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(booking_id): Path<i64>,
) -> Result<Json<Booking>, ApiError> {
    let existing_query = "SELECT id, guest_id, room_id, status, check_in_date, check_out_date FROM bookings WHERE id = $1";

    let existing_row = sqlx::query(existing_query)
        .bind(booking_id)
        .fetch_optional(&pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?
        .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    let guest_id: i64 = existing_row.get("guest_id");
    let room_id: i64 = existing_row.get("room_id");
    let status: String = existing_row.get("status");
    let check_in: NaiveDate = existing_row.get("check_in_date");
    let check_out: NaiveDate = existing_row.get("check_out_date");

    if status != "voided" {
        return Err(ApiError::BadRequest(format!(
            "Cannot reactivate booking with status: {}. Only voided bookings can be reactivated.",
            status
        )));
    }

    // Check permissions
    let has_booking_update = AuthService::check_permission(&pool, user_id, "bookings:update")
        .await
        .unwrap_or(false)
        || AuthService::check_permission(&pool, user_id, "bookings:manage")
            .await
            .unwrap_or(false);

    if !has_booking_update {
        return Err(ApiError::Forbidden(
            "You don't have permission to reactivate this booking".to_string(),
        ));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;

    let conflict_query = r#"
        SELECT EXISTS(
            SELECT 1 FROM bookings
            WHERE room_id = $1
              AND status IN ('confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary')
              AND status != 'voided'
              AND id != $4
              AND daterange(
                  check_in_date,
                  GREATEST(check_out_date, check_in_date + 1),
                  '[)'
              ) && daterange(
                  $2::date,
                  GREATEST($3::date, $2::date + 1),
                  '[)'
              )
        )
    "#;

    let conflict: bool = sqlx::query_scalar::<_, bool>(conflict_query)
        .bind(room_id)
        .bind(check_in)
        .bind(check_out)
        .bind(booking_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if conflict {
        return Err(ApiError::BadRequest(
            "Cannot reactivate booking - room is already booked for these dates".to_string(),
        ));
    }

    let reactivate_query = r#"
        UPDATE bookings
        SET status = 'confirmed',
            updated_at = CURRENT_TIMESTAMP,
            remarks = COALESCE(remarks, '') || ' | Reactivated from voided status'
        WHERE id = $1
          AND status = 'voided'
    "#;

    let result = sqlx::query(reactivate_query)
        .bind(booking_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if result.rows_affected() != 1 {
        return Err(ApiError::BadRequest(
            "Booking cannot be reactivated".to_string(),
        ));
    }

    // The reactivated stay holds its room from its arrival day only.
    crate::modules::rooms::queries::reconcile_room_holds(&mut *tx, Some(room_id)).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "booking_reactivated",
            resource_type: "booking",
            resource_id: Some(booking_id),
            details: Some(serde_json::json!({"guest_id": guest_id, "room_id": room_id, "previous_status": "voided"})),
            ..Default::default()
        },
    )
    .await?;
    record_booking_history_tx(
        &mut tx,
        booking_id,
        Some("voided"),
        "confirmed",
        Some(user_id),
        Some("Booking reactivated"),
        serde_json::json!({
            "guest_id": guest_id,
            "room_id": room_id,
            "check_in_date": check_in.to_string(),
            "check_out_date": check_out.to_string(),
        }),
    )
    .await?;

    sqlx::query(
        "INSERT INTO booking_modifications (booking_id, modification_type, old_value, new_value, modified_by) VALUES ($1, $2, $3, $4, $5)"
    )
    .bind(booking_id)
    .bind("reactivation")
    .bind(serde_json::json!({"status": "voided"}))
    .bind(serde_json::json!({"status": "confirmed"}))
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    tx.commit().await.map_err(ApiError::from)?;

    let booking = booking_svc::fetch_booking_by_id(&pool, booking_id).await?;

    Ok(Json(booking))
}

pub async fn user_owns_booking<'e, E>(
    executor: E,
    user_id: i64,
    guest_id: i64,
) -> Result<bool, ApiError>
where
    E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
{
    let query = "SELECT EXISTS(SELECT 1 FROM user_guests ug WHERE ug.user_id = $1 AND ug.guest_id = $2 UNION SELECT 1 FROM users u WHERE u.id = $1 AND u.guest_id = $2)";

    let owns_booking = sqlx::query_scalar::<_, bool>(query)
        .bind(user_id)
        .bind(guest_id)
        .fetch_one(executor)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(owns_booking)
}

/// Void a booking, recording who cancelled it.
///
/// `user_id` is `None` for an automated action with no human actor — the
/// scheduled release of stale unpaid holds. `bookings.cancelled_by` is nullable
/// and carries an FK to `users`, so NULL is the only honest value there; using a
/// stand-in staff id would attribute the void to somebody who did not do it.
pub async fn void_booking_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    user_id: Option<i64>,
) -> Result<(), ApiError> {
    let update_booking_query = r#"
        UPDATE bookings
        SET status = 'voided',
            updated_at = CURRENT_TIMESTAMP,
            cancelled_at = CURRENT_TIMESTAMP,
            cancelled_by = $2
        WHERE id = $1
          AND status NOT IN ('voided', 'comp_void')
    "#;

    let result = sqlx::query(update_booking_query)
        .bind(booking_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if result.rows_affected() != 1 {
        return Err(ApiError::BadRequest("Booking cannot be voided".to_string()));
    }

    Ok(())
}

pub async fn booking_night_audit_dates<'e, E>(
    executor: E,
    booking_id: i64,
) -> Result<Vec<NaiveDate>, ApiError>
where
    E: sqlx::PgExecutor<'e>,
{
    let rows = sqlx::query(
        r#"
        SELECT DISTINCT audit_date
        FROM (
            SELECT napn.audit_date
            FROM night_audit_posted_nights napn
            WHERE napn.booking_id = $1

            UNION

            SELECT nar.audit_date
            FROM night_audit_details nad
            JOIN night_audit_runs nar ON nar.id = nad.audit_run_id
            WHERE nad.booking_id = $1
              AND nad.record_type = 'booking'
              AND nad.action = 'posted'

            UNION

            SELECT b.posted_date AS audit_date
            FROM bookings b
            WHERE b.id = $1
              AND COALESCE(b.is_posted, false)
              AND b.posted_date IS NOT NULL
        ) posted
        ORDER BY audit_date
        "#,
    )
    .bind(booking_id)
    .fetch_all(executor)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    rows.into_iter()
        .map(|row| row.try_get::<NaiveDate, _>("audit_date"))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| ApiError::Database(e.to_string()))
}

/// Release the hold a cancelled or voided booking had on its room. Only a
/// held room is released (reserved -> available, reserved_dirty -> dirty);
/// an occupied, dirty or out-of-service room keeps its state. Another guest
/// arriving today keeps the room held.
pub async fn release_room_tx(tx: &mut DbTransaction<'_>, room_id: i64) -> Result<(), ApiError> {
    let update_room_query = r#"
        UPDATE rooms
        SET status = CASE WHEN status = 'reserved_dirty' THEN 'dirty' ELSE 'available' END,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $1
          AND status IN ('reserved', 'reserved_dirty')
    "#;

    sqlx::query(update_room_query)
        .bind(room_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    crate::modules::rooms::queries::reconcile_room_holds(&mut **tx, Some(room_id)).await?;

    Ok(())
}

pub async fn void_booking_payments_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<(), ApiError> {
    let today = crate::core::db::hotel_today(&mut **tx).await?;
    let void_payments_query = r#"
        UPDATE payments p
        SET status = 'void',
            voided_at = CURRENT_TIMESTAMP,
            void_reason = COALESCE(NULLIF(p.void_reason, ''), 'Booking voided'),
            void_reversal_date = CASE
                WHEN p.status = 'completed' AND EXISTS (
                    SELECT 1 FROM night_audit_runs nar
                    WHERE nar.status = 'completed'
                      AND nar.audit_date >= (
                          p.created_at AT TIME ZONE COALESCE(
                              NULLIF(TRIM((SELECT value FROM system_settings WHERE key = 'timezone')), ''),
                              'UTC'
                          )
                      )::date
                )
                THEN GREATEST(
                    $2::date,
                    (
                        SELECT COALESCE(MAX(nar.audit_date), $2::date) + 1
                        FROM night_audit_runs nar
                        WHERE nar.status = 'completed'
                    )
                )
                ELSE NULL
            END
        WHERE p.booking_id = $1
          AND p.status NOT IN ('void', 'refunded')
    "#;

    sqlx::query(void_payments_query)
        .bind(booking_id)
        .bind(today)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    // Voiding may have removed completed deposit rows — resync the mirror so
    // the booking columns can't overstate what the ledger still holds.
    crate::modules::payments::repository::PaymentRepository::sync_booking_deposit_mirror_tx(
        tx, booking_id,
    )
    .await?;

    Ok(())
}

/// Turn completed room charges into refund rows, then mark the originals
/// refunded. Deposits stay completed so the deposit-refund screen still owns
/// them. Unfinished attempts are left for the caller to void.
pub async fn refund_completed_booking_payments_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    user_id: i64,
) -> Result<(), ApiError> {
    let has_completed_room_payment: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM payments \
         WHERE booking_id = $1 AND status = 'completed' \
           AND COALESCE(payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage'))",
    )
    .bind(booking_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    if has_completed_room_payment {
        let today = crate::core::db::hotel_today(&mut **tx).await?;
        crate::modules::payments::repository::PaymentRepository::ensure_business_date_open_tx(
            tx, today,
        )
        .await?;
    }

    sqlx::query(
        r#"
        INSERT INTO payments (
            uuid, booking_id, amount, payment_method, payment_type, status, notes, created_by
        )
        SELECT gen_uuidv7(), booking_id, amount, COALESCE(payment_method, 'cash'),
               'refund', 'refunded',
               'Room charge refunded when the group was cancelled', $2
        FROM payments
        WHERE booking_id = $1
          AND status = 'completed'
          AND COALESCE(payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
        "#,
    )
    .bind(booking_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    sqlx::query(
        r#"
        UPDATE payments
        SET status = 'refunded'
        WHERE booking_id = $1
          AND status = 'completed'
          AND COALESCE(payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
        "#,
    )
    .bind(booking_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    crate::modules::payments::repository::PaymentRepository::sync_booking_deposit_mirror_tx(
        tx, booking_id,
    )
    .await?;
    Ok(())
}

/// Void every open receivable the booking posted to the city ledger.
///
/// `auto_post_company_ledger` (and any manual ledger entry linked to the
/// booking) creates a receivable that only exists because the booking does;
/// once the booking is voided the debt basis is gone, so the row is voided
/// with it inside the same transaction. Mirrors the manual `void_ledger`
/// guard: rows with collected money (`paid_amount > 0`) are left untouched —
/// voiding them would erase evidence of real payments, so they stay open for
/// refund/reconciliation and are counted in the return value.
///
/// Returns `(voided, skipped_paid)` row counts.
pub async fn void_booking_ledgers_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    user_id: Option<i64>,
    reason: &str,
) -> Result<(u64, u64), ApiError> {
    let voided = sqlx::query(
        r#"
        UPDATE customer_ledgers
        SET void_at = CURRENT_TIMESTAMP,
            void_by = $2,
            void_reason = $3,
            status = 'void',
            updated_at = CURRENT_TIMESTAMP,
            updated_by = $2
        WHERE booking_id = $1
          AND void_at IS NULL
          AND COALESCE(is_reversal, false) = false
          AND COALESCE(paid_amount, 0) <= 0
        "#,
    )
    .bind(booking_id)
    .bind(user_id)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .rows_affected();

    let skipped_paid: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM customer_ledgers \
         WHERE booking_id = $1 AND void_at IS NULL \
         AND COALESCE(is_reversal, false) = false \
         AND COALESCE(paid_amount, 0) > 0",
    )
    .bind(booking_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let skipped_paid = u64::try_from(skipped_paid).unwrap_or(0);

    if skipped_paid > 0 {
        log::warn!(
            "void_booking: {} customer_ledgers row(s) for booking {} hold collected payments; left open for reconciliation",
            skipped_paid,
            booking_id
        );
    }

    Ok((voided, skipped_paid))
}

/// Void only unfinished payment attempts. Guest self-service cancellation must
/// retain completed payment records for reconciliation and any later refund.
pub async fn void_uncompleted_booking_payments_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<(), ApiError> {
    // `refunded` is a finished room-charge refund written just above. Only an
    // attempt that never collected money is voided.
    let void_payments_query = "UPDATE payments SET status = 'void' WHERE booking_id = $1 AND status IN ('pending', 'processing')";

    sqlx::query(void_payments_query)
        .bind(booking_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}

pub async fn restore_complimentary_credits_tx(
    tx: &mut DbTransaction<'_>,
    booking: &Booking,
) -> Result<i32, ApiError> {
    if matches!(
        booking.status.as_str(),
        "checked_in"
            | "auto_checked_in"
            | "late_checkout"
            | "checked_out"
            | "completed"
            | "no_show"
            | "comp_void"
    ) {
        return Ok(0);
    }
    let mut nights_credited = 0;
    if booking.is_complimentary == Some(true) {
        let is_ad_hoc_waiver: bool = sqlx::query_scalar(
            "SELECT EXISTS( \
                 SELECT 1 FROM booking_modifications \
                 WHERE booking_id = $1 AND modification_type = 'mark_complimentary' \
             ) AND COALESCE((SELECT source FROM bookings WHERE id = $1), '') <> 'complimentary_credits'",
        )
        .bind(booking.id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
        if is_ad_hoc_waiver {
            return Ok(0);
        }
        let stay_nights = (booking.check_out_date - booking.check_in_date)
            .num_days()
            .max(0) as i32;
        // Portal bookings record how many nights credits funded; restore
        // exactly that. Older/staff rows without the count fall back to the
        // whole stay, as before.
        let nights = booking
            .complimentary_nights
            .filter(|count| *count > 0)
            .map_or(stay_nights, |count| count.min(stay_nights));
        if nights == 0 {
            return Ok(0);
        }

        let room_type_query = "SELECT room_type_id FROM rooms WHERE id = $1";

        let room_type_id: Option<i64> = sqlx::query_scalar(room_type_query)
            .bind(booking.room_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?
            .flatten();

        if let Some(room_type_id) = room_type_id {
            let claimed = sqlx::query(
                "UPDATE bookings SET status = 'comp_void', updated_at = CURRENT_TIMESTAMP \
                 WHERE id = $1 AND status = 'voided' AND is_complimentary = true",
            )
            .bind(booking.id)
            .execute(&mut **tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?
            .rows_affected();
            if claimed != 1 {
                return Ok(0);
            }

            let credit_query = r#"
                INSERT INTO guest_complimentary_credits (guest_id, room_type_id, nights_available, notes, created_at, updated_at)
                VALUES ($1, $2, $3, 'Refunded from voided complimentary booking', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
                ON CONFLICT (guest_id, room_type_id)
                DO UPDATE SET nights_available = guest_complimentary_credits.nights_available + $3,
                              updated_at = CURRENT_TIMESTAMP
            "#;

            sqlx::query(credit_query)
                .bind(booking.guest_id)
                .bind(room_type_id)
                .bind(nights)
                .execute(&mut **tx)
                .await
                .map_err(|e| ApiError::Database(e.to_string()))?;

            nights_credited = nights;
        }
    }

    Ok(nights_credited)
}

pub async fn record_booking_void_modification_tx(
    tx: &mut DbTransaction<'_>,
    booking: &Booking,
    user_id: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO booking_modifications (booking_id, modification_type, old_value, new_value, modified_by) VALUES ($1, $2, $3, $4, $5)"
    )
    .bind(booking.id)
    .bind("voided")
    .bind(serde_json::json!({
        "status": &booking.status,
        "check_in_date": booking.check_in_date.to_string(),
        "check_out_date": booking.check_out_date.to_string()
    }))
    .bind(serde_json::json!({"status": "voided"}))
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}

// ---------------------------------------------------------------------------
// Manual check-in: transaction-scoped helpers
//
// Each helper runs on the caller's transaction so the whole check-in commits
// atomically (see `services::bookings::manual_checkin`). The core transition
// (`checkin_booking_tx`) is guarded by `status IN ('confirmed','pending')` and
// requires exactly one affected row, so a concurrent check-in cannot win twice.
// ---------------------------------------------------------------------------

/// Read a room's current status on the check-in transaction (used to block
/// check-in into a room under maintenance / out of order).
pub async fn fetch_room_status(pool: &DbPool, room_id: i64) -> Result<Option<String>, ApiError> {
    let query = "SELECT status FROM rooms WHERE id = $1";

    sqlx::query_scalar(query)
        .bind(room_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
}

pub async fn room_number(pool: &DbPool, room_id: i64) -> Result<String, ApiError> {
    let query = "SELECT room_number FROM rooms WHERE id = $1";

    sqlx::query_scalar(query)
        .bind(room_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
}

pub async fn fetch_room_status_tx(
    tx: &mut DbTransaction<'_>,
    room_id: i64,
) -> Result<Option<String>, ApiError> {
    let query = "SELECT status FROM rooms WHERE id = $1";

    sqlx::query_scalar(query)
        .bind(room_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
}

/// Read the guest's current IC / passport number outside a transaction.
///
/// The pool-based twin of [`fetch_guest_ic_number_tx`], for the eligibility
/// preview: `checkin_booking_flow` refuses check-in without an identity
/// document, so a summary that does not consult the same column reports
/// check-in as open and then fails on every attempt.
pub async fn fetch_guest_ic_number(
    pool: &DbPool,
    guest_id: i64,
) -> Result<Option<String>, ApiError> {
    let query = "SELECT ic_number FROM guests WHERE id = $1";

    sqlx::query_scalar(query)
        .bind(guest_id)
        .fetch_optional(pool)
        .await
        .map(Option::flatten)
        .map_err(|e| ApiError::Database(e.to_string()))
}

/// Read the guest's current IC / passport number within the check-in transaction
/// so the caller can enforce that one is on file before completing check-in.
pub async fn fetch_guest_ic_number_tx(
    tx: &mut DbTransaction<'_>,
    guest_id: i64,
) -> Result<Option<String>, ApiError> {
    let query = "SELECT ic_number FROM guests WHERE id = $1";

    sqlx::query_scalar(query)
        .bind(guest_id)
        .fetch_optional(&mut **tx)
        .await
        .map(Option::flatten)
        .map_err(|e| ApiError::Database(e.to_string()))
}

/// Apply optional guest-profile edits supplied at check-in. PostgreSQL-flavoured
/// dynamic update (the column set is variable). No-op when nothing changes.
pub async fn apply_guest_update_tx(
    tx: &mut DbTransaction<'_>,
    guest_id: i64,
    guest_update: &GuestUpdateInput,
) -> Result<(), ApiError> {
    let mut updates = vec!["updated_at = CURRENT_TIMESTAMP".to_string()];
    let mut params: Vec<String> = vec![];

    if let Some(ref v) = guest_update.first_name {
        updates.push(format!("first_name = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.last_name {
        updates.push(format!("last_name = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.email {
        let trimmed = v.trim();
        if trimmed.is_empty() {
            updates.push("email = NULL".to_string());
        } else {
            static EMAIL_REGEX: std::sync::LazyLock<regex::Regex> =
                std::sync::LazyLock::new(|| {
                    regex::Regex::new(r"^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$")
                        .expect("valid email validation regex")
                });
            if EMAIL_REGEX.is_match(trimmed) {
                updates.push(format!("email = ${}", params.len() + 1));
                params.push(trimmed.to_string());
            }
            // POLICY: an optional, malformed email on the check-in guest patch is
            // intentionally ignored (the rest of the check-in still proceeds) — a
            // front-desk typo must not block a guest's arrival. This is distinct
            // from required-field validation, which rejects up front. An empty
            // string clears the email to NULL; a well-formed value updates it.
        }
    }
    if let Some(ref v) = guest_update.phone {
        updates.push(format!("phone = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.ic_number {
        updates.push(format!("ic_number = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.nationality {
        updates.push(format!("nationality = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.address_line1 {
        updates.push(format!("address_line_1 = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.city {
        updates.push(format!("city = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.state_province {
        updates.push(format!("state = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.postal_code {
        updates.push(format!("postal_code = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.country {
        updates.push(format!("country = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = guest_update.language_preference {
        // Same POLICY as email above: an optional profile field must not abort
        // an arrival. Empty clears to NULL; values that fit the varchar(10)
        // column are stored verbatim — locale canonicalisation happens at read
        // time through `Locale::parse`, and overlong input is ignored rather
        // than failing the whole check-in.
        let trimmed = v.trim();
        if trimmed.is_empty() {
            updates.push("language_preference = NULL".to_string());
        } else if trimmed.chars().count() <= 10 {
            updates.push(format!("language_preference = ${}", params.len() + 1));
            params.push(trimmed.to_string());
        }
    }

    // Only the timestamp bump means no real field change was requested.
    if updates.len() <= 1 {
        return Ok(());
    }

    let query = format!(
        "UPDATE guests SET {} WHERE id = ${}",
        updates.join(", "),
        params.len() + 1
    );
    let mut q = sqlx::query(sqlx::AssertSqlSafe(&*query));
    for p in &params {
        q = q.bind(p);
    }
    q = q.bind(guest_id);
    q.execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}

/// Reconcile a caller-supplied deposit assertion (`deposit_paid` +
/// `deposit_amount` on a booking update / check-in payload) against the
/// payments ledger.
///
/// `bookings.deposit_*` is a write-through mirror of recorded
/// `payments(payment_type='deposit', status='completed')` rows — money the
/// refund flow may later pay out — so the columns can never move independently
/// of a real payment row. A "collect" assertion (`deposit_paid=true` with a
/// positive amount) names the total collected: any delta above what is
/// already recorded is inserted as a completed deposit payment in this
/// transaction, and the columns are rewritten to the recorded truth. A
/// "waive" assertion (`deposit_paid=false`, or a zero/negative amount) is
/// only allowed while no deposit payment exists — clearing a recorded deposit
/// must go through a refund or payment void so the money trail is preserved.
/// A bare `deposit_paid` flag with no amount (the edit form echoes the flag)
/// is not an assertion and changes nothing.
///
/// Returns `true` when a deposit payment row was inserted. The booking row is
/// locked `FOR UPDATE` before the deposit SUM is read, so a concurrent refund
/// or another deposit assertion on the same booking cannot interleave.
pub async fn reconcile_booking_deposit_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    booking_update: &BookingUpdateInput,
    user_id: i64,
) -> Result<bool, ApiError> {
    enum DepositIntent {
        Collect(Decimal),
        Waive,
    }

    let intent = match (booking_update.deposit_paid, booking_update.deposit_amount) {
        (Some(true), Some(amount)) if amount > 0.0 => DepositIntent::Collect(
            Decimal::from_f64_retain(amount)
                .ok_or_else(|| ApiError::BadRequest("Invalid deposit amount".to_string()))?,
        ),
        // Explicit "no deposit" — waive, or a non-positive amount. A bare
        // `deposit_paid` echo (no amount field — the edit form does this) is
        // not an assertion and changes nothing.
        (Some(false), Some(_)) | (Some(true), Some(_)) => DepositIntent::Waive,
        _ => return Ok(false),
    };

    let booking_status: String =
        sqlx::query_scalar("SELECT status FROM bookings WHERE id = $1 FOR UPDATE")
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?
            .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    let recorded: Decimal = sqlx::query_scalar::<_, Option<Decimal>>(
        "SELECT SUM(amount) FROM payments \
         WHERE booking_id = $1 AND payment_type = 'deposit' AND status = 'completed'",
    )
    .bind(booking_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .unwrap_or(Decimal::ZERO);

    match intent {
        DepositIntent::Collect(requested) => {
            if requested < recorded {
                return Err(ApiError::BadRequest(format!(
                    "Recorded deposit payments total {recorded} — lower it via a refund or \
                     payment void, not a booking edit"
                )));
            }
            let delta = requested - recorded;
            let inserted = delta > Decimal::ZERO;
            if inserted {
                if matches!(booking_status.as_str(), "voided" | "comp_void" | "no_show") {
                    return Err(ApiError::BadRequest(format!(
                        "Cannot record a deposit on a booking in '{booking_status}' status"
                    )));
                }
                let today = crate::core::db::hotel_today(&mut **tx).await?;
                crate::modules::payments::repository::PaymentRepository::ensure_business_date_open_tx(
                    tx, today,
                )
                .await?;
                // The assertion attests money physically collected at the
                // desk; record it as a real deposit payment so the refund
                // ceiling can draw on it. The tender on the row is the
                // caller-supplied `deposit_payment_method` (what the desk
                // actually collected), falling back to the booking-level
                // `payment_method` — the bill's tender — only when the
                // deposit tender is absent or blank.
                let deposit_method = booking_update
                    .deposit_payment_method
                    .as_deref()
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .or(booking_update.payment_method.as_deref())
                    .unwrap_or("Cash");
                sqlx::query(
                    "INSERT INTO payments \
                        (uuid, booking_id, amount, payment_method, payment_type, status, notes, created_by) \
                     VALUES (gen_uuidv7(), $1, $2, $3, 'deposit', 'completed', $4, $5)",
                )
                .bind(booking_id)
                .bind(decimal_to_db(delta))
                .bind(deposit_method)
                .bind(
                    booking_update
                        .payment_note
                        .as_deref()
                        .unwrap_or("Keycard deposit"),
                )
                .bind(user_id)
                .execute(&mut **tx)
                .await
                .map_err(|e| ApiError::Database(e.to_string()))?;
            }
            crate::modules::payments::repository::PaymentRepository::sync_booking_deposit_mirror_tx(
                tx, booking_id,
            )
            .await?;
            Ok(inserted)
        }
        DepositIntent::Waive => {
            if recorded > Decimal::ZERO {
                return Err(ApiError::BadRequest(format!(
                    "A deposit payment of {recorded} is recorded on this booking — refund or \
                     void the payment instead of clearing the flag"
                )));
            }
            sqlx::query(
                "UPDATE bookings SET deposit_paid = false, deposit_amount = NULL, \
                 deposit_paid_at = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = $1",
            )
            .bind(booking_id)
            .execute(&mut **tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;
            Ok(false)
        }
    }
}

/// Apply optional booking-level edits supplied at check-in (market code,
/// payment method, requests, remarks, company). PostgreSQL-flavoured dynamic
/// update. No-op when nothing changes. Returns `true` when the deposit
/// reconciliation inserted a payment row.
pub async fn apply_booking_field_update_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    booking_update: &BookingUpdateInput,
    user_id: i64,
) -> Result<bool, ApiError> {
    let mut updates: Vec<String> = vec![];
    let mut params: Vec<String> = vec![];

    if let Some(ref v) = booking_update.market_code {
        updates.push(format!("market_code = ${}", params.len() + 1));
        params.push(v.clone());
    }
    // Note: rate_code column does not exist in bookings table - skip it.
    if let Some(ref v) = booking_update.payment_method {
        updates.push(format!("payment_method = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = booking_update.special_requests {
        updates.push(format!("special_requests = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = booking_update.remarks {
        updates.push(format!("remarks = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(ref v) = booking_update.company_name {
        updates.push(format!("company_name = ${}", params.len() + 1));
        params.push(v.clone());
    }
    if let Some(v) = booking_update.company_id {
        updates.push(format!("company_id = ${}::bigint", params.len() + 1));
        params.push(v.to_string());
    }

    if !params.is_empty() {
        let query = format!(
            "UPDATE bookings SET {} WHERE id = ${}",
            updates.join(", "),
            params.len() + 1
        );
        let mut q = sqlx::query(sqlx::AssertSqlSafe(&*query));
        for p in &params {
            q = q.bind(p);
        }
        q = q.bind(booking_id);
        q.execute(&mut **tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;
    }

    // Deposit assertions travel in the same payload but are reconciled
    // against the payments ledger — a deposit column write can only happen
    // through a real payment row. Runs even when no plain field update was
    // present (a deposit-only payload is valid).
    reconcile_booking_deposit_tx(tx, booking_id, booking_update, user_id).await
}

/// Atomically transition a booking to `checked_in`, stamping the actual
/// check-in timestamp. Guarded by `status = 'confirmed'` and requires exactly
/// one affected row, so a concurrent check-in (or any other transition that
/// already moved the row) collapses to a clean `BadRequest` instead of a double
/// check-in. A `pending` booking (guest self-service, payment not yet
/// approved/captured) is deliberately NOT check-in-eligible here — the caller
/// (`services::bookings::checkin_booking_flow_for_booking`) rejects it earlier
/// with a "payment required" reason; this guard is the last-line defense.
/// Returns the refreshed booking row.
pub async fn checkin_booking_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<Booking, ApiError> {
    let update_query = r#"
        UPDATE bookings
        SET status = 'checked_in',
            actual_check_in = CURRENT_TIMESTAMP,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $1
          AND status IN ('confirmed', 'partial_complimentary', 'fully_complimentary')
    "#;

    let result = sqlx::query(update_query)
        .bind(booking_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if result.rows_affected() != 1 {
        return Err(ApiError::BadRequest(
            "Booking cannot be checked in".to_string(),
        ));
    }

    let select_query = "SELECT id, booking_number, guest_id, room_id, check_in_date, check_out_date, \
         room_rate, subtotal, tax_amount, discount_amount, total_amount, currency, status, \
         payment_status, payment_method, adults, children, special_requests, remarks, source, \
         booking_channel_id, ota_reference, market_code, discount_percentage, rate_override_weekday, \
         rate_override_weekend, pre_checkin_completed, pre_checkin_completed_at, pre_checkin_token, \
         pre_checkin_token_expires_at, created_by, is_complimentary, complimentary_reason, \
         complimentary_start_date, complimentary_end_date, original_total_amount, complimentary_nights, \
         deposit_paid, deposit_amount, deposit_paid_at, company_id, company_name, payment_note, \
         daily_rates, cleaning_preference, created_at, updated_at \
         FROM bookings WHERE id = $1";

    let row = sqlx::query(select_query)
        .bind(booking_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(row_mappers::row_to_booking(&row))
}

/// Atomically transition a booking from a payment-awaiting status to `confirmed`, used when a
/// guest payment is approved/captured. Guarded by payment-awaiting statuses so the
/// call is idempotent: a booking that is already `confirmed` (or beyond)
/// affects zero rows and returns `false` without error, letting the caller
/// still complete the payment. Both `pending` and `confirmed` are inside the
/// PostgreSQL room-overlap EXCLUDE constraint's status set, so this transition
/// cannot trip it. Returns `true` when the row actually moved to `confirmed`.
pub async fn confirm_booking_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<bool, ApiError> {
    let update_query = r#"
            UPDATE bookings
            SET status = 'confirmed', updated_at = CURRENT_TIMESTAMP
            WHERE id = $1 AND status IN ('pending', 'pending_payment', 'pending_confirmation')
        "#;

    let result = sqlx::query(update_query)
        .bind(booking_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(result.rows_affected() == 1)
}

/// Move an unpaid booking to the staff-review state after a bank-transfer claim.
pub async fn move_booking_to_pending_confirmation_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<bool, ApiError> {
    let query = "UPDATE bookings SET status = 'pending_confirmation', updated_at = CURRENT_TIMESTAMP WHERE id = $1 AND status IN ('pending', 'pending_payment')";
    Ok(sqlx::query(query)
        .bind(booking_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?
        .rows_affected()
        == 1)
}

/// Return a rejected bank-transfer claim to the payment-awaiting state.
pub async fn move_booking_to_pending_payment_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<bool, ApiError> {
    let query = "UPDATE bookings SET status = 'pending_payment', updated_at = CURRENT_TIMESTAMP WHERE id = $1 AND status = 'pending_confirmation'";
    Ok(sqlx::query(query)
        .bind(booking_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?
        .rows_affected()
        == 1)
}

/// Record an optional payment captured during check-in.
pub async fn record_checkin_payment_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    payment: &CheckInPaymentRecord,
    user_id: i64,
) -> Result<(), ApiError> {
    let pay_amount = Decimal::from_f64_retain(payment.amount).unwrap_or(Decimal::ZERO);
    let pay_type = payment.payment_type.as_deref().unwrap_or("booking");

    // `payment_type` arrives from the check-in payload — bound it to real
    // collected-payment types only. `refund` rows come exclusively from the
    // deposit-refund workflow; accepting it here would mint a forged
    // disbursement, and an unknown type would fail the CHECK constraint anyway.
    if !matches!(pay_type, "booking" | "deposit" | "service" | "damage") {
        return Err(ApiError::BadRequest("Unsupported payment type".to_string()));
    }
    if pay_amount <= Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "Payment amount must be positive".to_string(),
        ));
    }

    crate::modules::payments::repository::PaymentRepository::lock_booking_for_payment_tx(
        tx, booking_id,
    )
    .await?;
    let booking_status =
        crate::modules::payments::repository::PaymentRepository::booking_status_for_payment_tx(
            tx, booking_id,
        )
        .await?;
    if matches!(booking_status.as_str(), "voided" | "comp_void" | "no_show") {
        return Err(ApiError::BadRequest(format!(
            "Cannot record a payment on a booking in '{booking_status}' status"
        )));
    }
    let today = crate::core::db::hotel_today(&mut **tx).await?;
    crate::modules::payments::repository::PaymentRepository::ensure_business_date_open_tx(
        tx, today,
    )
    .await?;
    // Settlement lock: an online booking's room charge only takes its
    // channel's tender until the channel payout is recorded, after which desk
    // tenders are open for desk charges (tourism tax, extra beds, upgrades).
    let tender = crate::modules::payments::settlement_lock::enforce_room_payment(
        &mut **tx,
        booking_id,
        pay_type,
        &payment.payment_method,
    )
    .await?;

    if pay_type == "booking"
        && let Some(summary) =
            crate::modules::payments::repository::PaymentRepository::workflow_summary_row(
                &mut **tx, booking_id,
            )
            .await?
    {
        let balance = summary.billable_total() - summary.net_room_paid();
        if pay_amount > balance + Decimal::new(5, 3) {
            return Err(ApiError::BadRequest(format!(
                "Payment amount cannot exceed the outstanding booking total of {balance}"
            )));
        }
        // Online channels never settle front-desk charges (tourism tax / extra
        // bed). Refuse channel tenders that roll desk charges into the OTA row.
        if matches!(
            tender,
            crate::modules::payments::settlement_lock::RoomChargeTender::Channel
        ) {
            let desk_charges =
                (summary.tourism_tax_amount + summary.extra_bed_charge).max(Decimal::ZERO);
            if desk_charges > Decimal::ZERO {
                let channel_cap = online_checkin_autopost_amount_tx(tx, booking_id)
                    .await?
                    .map(|split| split.post)
                    .unwrap_or(Decimal::ZERO);
                if pay_amount > channel_cap + Decimal::new(5, 3) {
                    return Err(ApiError::BadRequest(format!(
                        "Online channel payment cannot include front-desk charges (tourism tax / extra bed); maximum channel room payment is {:.2}. Collect desk charges separately with a desk payment method.",
                        channel_cap.round_dp(2)
                    )));
                }
            }
        }
    }

    // The two schemas diverge: PostgreSQL keys payments by `uuid` + `created_by`
    // and `description`. The bind order is identical — only the column list differs.
    let insert_query = r#"
        INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status, notes, created_by)
        VALUES ($1::uuid, $2, $3, $4, $5, 'completed', $6, $7)
    "#;

    sqlx::query(insert_query)
        .bind(crate::core::db::generate_uuid())
        .bind(booking_id)
        .bind(decimal_to_db(pay_amount))
        .bind(&payment.payment_method)
        .bind(pay_type)
        .bind(&payment.notes)
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if pay_type == "deposit" {
        crate::modules::payments::repository::PaymentRepository::sync_booking_deposit_mirror_tx(
            tx, booking_id,
        )
        .await?;
    }

    Ok(())
}

/// Auto-post the channel's prepaid amount as a completed payment when an
/// online reservation is checked in. An increase of the room total since the
/// booking was received (see `split_online_checkin_autopost`) is not the
/// channel's money and stays outstanding for the desk-remainder path.
///
/// Online bookings are prepaid (OTA/web), so on arrival we record the amount
/// still owed as a `booking` payment so the folio reflects the collected money
/// and `payment_status` recomputes to `paid`. The remainder is computed in SQL
/// (billable total minus completed non-refund, non-deposit, non-forfeited payments) and the row is inserted
/// only when that remainder is positive, so the call is safe to run
/// unconditionally — it no-ops when the booking is already fully paid and never
/// double-charges an existing payment. Returns `true` when a payment row was
/// actually inserted.
pub async fn record_online_checkin_payment_tx(
    tx: &mut DbTransaction<'_>,
    booking: &Booking,
    user_id: i64,
) -> Result<bool, ApiError> {
    // Mirror the explicit check-in payment: fall back to a generic online
    // method when the reservation didn't carry one.
    //
    // Settlement lock: a booking settled by an OTA / the direct website posts
    // under its channel's tender even when the booking row carries a desk
    // tender such as "Cash"; an online booking with no channel is refused.
    let lock = crate::modules::payments::settlement_lock::load_lock(&mut **tx, booking.id)
        .await?
        .unwrap_or(crate::modules::payments::settlement_lock::SettlementLock::Unlocked);
    let payment_method = if lock.is_locked() {
        match lock.settlement_method_for(booking.payment_method.as_deref()) {
            Some(method) => method,
            None => {
                // Nothing to settle → nothing to refuse.
                let owes: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM bookings b WHERE b.id = $1 \
                       AND b.total_amount + COALESCE(b.tourism_tax_amount, 0) + COALESCE(b.extra_bed_charge, 0) \
                         - COALESCE((SELECT SUM(p.amount) FROM payments p \
                            WHERE p.booking_id = b.id AND p.status = 'completed' \
                              AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')), 0) > 0)",
                )
                .bind(booking.id)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| ApiError::Database(e.to_string()))?;
                if !owes {
                    return Ok(false);
                }
                // A lock with no settlement tender always refuses here.
                return lock.check_room_charge("").map(|()| false);
            }
        }
    } else {
        booking
            .payment_method
            .clone()
            .unwrap_or_else(|| "online_banking".to_string())
    };
    let Some(amount) = online_checkin_autopost_amount_tx(tx, booking.id).await? else {
        return Ok(false);
    };
    let today = crate::core::db::hotel_today(&mut **tx).await?;
    crate::modules::payments::repository::PaymentRepository::ensure_business_date_open_tx(
        tx, today,
    )
    .await?;
    let notes = if amount.held_back > Decimal::ZERO {
        format!(
            "Auto-recorded at check-in for online reservation (channel amount; {} added after booking left for the desk)",
            amount.held_back.round_dp(2)
        )
    } else {
        "Auto-recorded at check-in for online reservation".to_string()
    };

    let result = sqlx::query(
        "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status, notes, created_by) \
         VALUES ($1::uuid, $2, $3, $4, 'booking', 'completed', $5, $6)",
    )
    .bind(crate::core::db::generate_uuid())
    .bind(booking.id)
    .bind(decimal_to_db(amount.post))
    .bind(&payment_method)
    .bind(&notes)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(result.rows_affected() > 0)
}

/// What the check-in auto-post records for an online booking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnlineCheckinAutopost {
    /// Amount posted under the channel tender.
    pub post: Decimal,
    /// Increase in the room total since the booking was received, left
    /// outstanding for the desk (e.g. an upgrade before check-in).
    pub held_back: Decimal,
}

/// Pure split of the check-in auto-post.
///
/// `outstanding` is the billable remainder (room + tourism tax + extra bed
/// minus settled payments) — what the auto-post used to record in full.
/// `original_total` is the room total as the channel booked it. Any increase
/// of `current_total` above it was made at the hotel after the booking was
/// received (an upgrade, a re-rate), so the channel never paid it: it is held
/// back from the auto-post and stays owed for the desk-remainder path. With no
/// known original the current total stands in (the total never changed).
/// `desk_charges` (tourism tax + extra bed) are front-desk charges that online
/// channels never settle, so they are held back for the desk.
pub fn split_online_checkin_autopost(
    outstanding: Decimal,
    current_total: Decimal,
    original_total: Option<Decimal>,
    desk_charges: Decimal,
) -> Option<OnlineCheckinAutopost> {
    let desk_charges = desk_charges.max(Decimal::ZERO);
    let original = original_total.unwrap_or(current_total);
    let channel_obligation = original.min(current_total).max(Decimal::ZERO);
    let billable_total = current_total + desk_charges;
    let already_paid = (billable_total - outstanding).max(Decimal::ZERO);
    let channel_unpaid = (channel_obligation - already_paid).max(Decimal::ZERO);
    let room_outstanding = (outstanding - desk_charges).max(Decimal::ZERO);
    let post = channel_unpaid.min(room_outstanding);
    let held_back = outstanding - post;
    (post > Decimal::ZERO).then_some(OnlineCheckinAutopost { post, held_back })
}

/// The room total an online booking was received with: the `Booking created`
/// history snapshot, else the pre-edit total of the first booking edit that
/// changed it. `None` when neither exists, which means no recorded edit ever
/// changed the total, so the current total is the received one.
pub async fn online_booking_original_total_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<Option<Decimal>, ApiError> {
    let created: Option<String> = sqlx::query_scalar(
        "SELECT metadata->>'total_amount' FROM booking_history \
         WHERE booking_id = $1 AND previous_status IS NULL AND change_reason = 'Booking created' \
           AND metadata ? 'total_amount' \
         ORDER BY created_at, id LIMIT 1",
    )
    .bind(booking_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .flatten();
    if let Some(value) = created
        .as_deref()
        .and_then(|v| v.trim().parse::<Decimal>().ok())
    {
        return Ok(Some(value));
    }
    let first_edit: Option<String> = sqlx::query_scalar(
        "SELECT old_value->>'total_amount' FROM booking_modifications \
         WHERE booking_id = $1 \
           AND (old_value->>'total_amount') IS NOT NULL \
           AND (old_value->>'total_amount')::numeric IS DISTINCT FROM (new_value->>'total_amount')::numeric \
         ORDER BY modified_at, id LIMIT 1",
    )
    .bind(booking_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .flatten();
    Ok(first_edit.and_then(|v| v.trim().parse::<Decimal>().ok()))
}

/// Amount the check-in auto-post records for `booking_id`, `None` when
/// nothing is owed by the channel.
pub async fn online_checkin_autopost_amount_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<Option<OnlineCheckinAutopost>, ApiError> {
    // The settled SUM (completed, non-refund, non-deposit, non-forfeited)
    // mirrors `recompute_booking_payment_status_tx`, so the posted amount and
    // the resulting status agree; the remainder covers room + tourism tax +
    // extra bed. Desk charges (tourism tax + extra bed) are held back for the
    // desk.
    let row: Option<(Decimal, Decimal, Decimal)> = sqlx::query_as(
        "SELECT b.total_amount, \
                COALESCE(b.tourism_tax_amount, 0) + COALESCE(b.extra_bed_charge, 0) AS desk_charges, \
                b.total_amount + COALESCE(b.tourism_tax_amount, 0) + COALESCE(b.extra_bed_charge, 0) \
                  - COALESCE((SELECT SUM(p.amount) FROM payments p \
                     WHERE p.booking_id = b.id AND p.status = 'completed' \
                       AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')), 0) AS outstanding \
         FROM bookings b WHERE b.id = $1",
    )
    .bind(booking_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let Some((current_total, desk_charges, outstanding)) = row else {
        return Ok(None);
    };
    if outstanding <= Decimal::ZERO {
        return Ok(None);
    }
    let original = online_booking_original_total_tx(tx, booking_id).await?;
    Ok(split_online_checkin_autopost(
        outstanding,
        current_total,
        original,
        desk_charges,
    ))
}

/// Set the room to `occupied` as part of check-in.
pub async fn set_room_occupied_tx(
    tx: &mut DbTransaction<'_>,
    room_id: i64,
) -> Result<(), ApiError> {
    let query = "UPDATE rooms SET status = 'occupied' WHERE id = $1";

    sqlx::query(query)
        .bind(room_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}

/// Record the check-in in the `booking_modifications` audit trail.
pub async fn record_checkin_modification_tx(
    tx: &mut DbTransaction<'_>,
    booking: &Booking,
    user_id: i64,
) -> Result<(), ApiError> {
    let old_value = serde_json::json!({
        "status": &booking.status,
        "guest_id": booking.guest_id,
        "room_id": booking.room_id,
    });
    let new_value = serde_json::json!({
        "status": "checked_in",
        "guest_id": booking.guest_id,
        "room_id": booking.room_id,
    });

    sqlx::query(
        "INSERT INTO booking_modifications (booking_id, modification_type, old_value, new_value, modified_by) VALUES ($1, $2, $3, $4, $5)"
    )
    .bind(booking.id)
    .bind("check_in")
    .bind(old_value)
    .bind(new_value)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}

#[derive(Debug, Clone)]
pub struct BookingReactivationCandidate {
    pub guest_id: i64,
    pub room_id: i64,
    pub status: String,
    pub check_in: NaiveDate,
    pub check_out: NaiveDate,
}

pub async fn find_reactivation_candidate(
    pool: &DbPool,
    booking_id: i64,
) -> Result<BookingReactivationCandidate, ApiError> {
    let query = "SELECT guest_id, room_id, status, check_in_date, check_out_date FROM bookings WHERE id = $1";

    let row = sqlx::query(query)
        .bind(booking_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?
        .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    Ok(BookingReactivationCandidate {
        guest_id: row.get("guest_id"),
        room_id: row.get("room_id"),
        status: row.get("status"),
        check_in: row.get("check_in_date"),
        check_out: row.get("check_out_date"),
    })
}

pub async fn has_reactivation_conflict(
    pool: &DbPool,
    booking_id: i64,
    room_id: i64,
    check_in: NaiveDate,
    check_out: NaiveDate,
) -> Result<bool, ApiError> {
    let conflict_query = r#"
        SELECT EXISTS(
            SELECT 1 FROM bookings
            WHERE room_id = $1
              AND status IN ('confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary')
              AND status != 'voided'
              AND id != $4
              AND daterange(
                  check_in_date,
                  GREATEST(check_out_date, check_in_date + 1),
                  '[)'
              ) && daterange(
                  $2::date,
                  GREATEST($3::date, $2::date + 1),
                  '[)'
              )
        )
    "#;

    let conflict = sqlx::query_scalar::<_, bool>(conflict_query)
        .bind(room_id)
        .bind(check_in)
        .bind(check_out)
        .bind(booking_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(conflict)
}

pub async fn confirm_reactivated_booking_and_reserve_room(
    pool: &DbPool,
    booking_id: i64,
    room_id: i64,
) -> Result<Booking, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;

    let dates: Option<(NaiveDate, NaiveDate, String, bool)> = sqlx::query_as(
        "SELECT check_in_date, check_out_date, COALESCE(status, ''), COALESCE(is_complimentary, false) FROM bookings WHERE id = $1 FOR UPDATE",
    )
    .bind(booking_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let (check_in, check_out, locked_status, is_complimentary) =
        dates.ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;
    if locked_status != "voided" {
        return Err(ApiError::BadRequest(
            "Booking is no longer voided and cannot be reactivated".to_string(),
        ));
    }
    if is_complimentary {
        return Err(ApiError::BadRequest(
            "Complimentary bookings cannot be reactivated; create a new booking from the guest's credits instead.".to_string(),
        ));
    }

    let conflict: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM bookings
            WHERE room_id = $1
              AND status IN ('confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary')
              AND id != $4
              AND daterange(
                  check_in_date,
                  GREATEST(check_out_date, check_in_date + 1),
                  '[)'
              ) && daterange(
                  $2::date,
                  GREATEST($3::date, $2::date + 1),
                  '[)'
              )
        )
        "#,
    )
    .bind(room_id)
    .bind(check_in)
    .bind(check_out)
    .bind(booking_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    if conflict {
        return Err(ApiError::BadRequest(
            "Cannot reactivate booking - room is already booked for these dates".to_string(),
        ));
    }

    let result = sqlx::query(
        r#"
        UPDATE bookings b
        SET status = CASE
                WHEN (
                    (
                        SELECT bh.previous_status
                        FROM booking_history bh
                        WHERE bh.booking_id = b.id
                          AND bh.new_status = 'voided'
                        ORDER BY bh.created_at DESC
                        LIMIT 1
                    ) IN ('pending_payment', 'pending', 'pending_confirmation')
                    OR (
                        NOT COALESCE(b.is_complimentary, false)
                        AND EXISTS (
                            SELECT 1 FROM payments p
                            WHERE p.booking_id = b.id
                              AND (
                                  p.status = 'refunded'
                                  OR (p.payment_type = 'refund' AND COALESCE(p.notes, '') LIKE 'Room charge refunded%')
                              )
                        )
                    )
                )
                AND NOT EXISTS (
                    SELECT 1 FROM payments p
                    WHERE p.booking_id = b.id
                      AND p.status = 'completed'
                      AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                ) THEN 'pending_payment'
                ELSE 'confirmed'
            END,
            updated_at = CURRENT_TIMESTAMP,
            remarks = COALESCE(remarks, '') || ' | Reactivated from voided status'
        WHERE b.id = $1 AND b.status = 'voided'
        "#,
    )
    .bind(booking_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if let sqlx::Error::Database(db_err) = &e
            && db_err.code().as_deref() == Some("23P01")
        {
            ApiError::BadRequest(
                "Cannot reactivate booking - room is already booked for these dates".to_string(),
            )
        } else {
            ApiError::Database(e.to_string())
        }
    })?;

    if result.rows_affected() != 1 {
        return Err(ApiError::BadRequest(
            "Booking is no longer voided and cannot be reactivated".to_string(),
        ));
    }

    // The reactivated stay holds its room from its arrival day only.
    crate::modules::rooms::queries::reconcile_room_holds(&mut *tx, Some(room_id)).await?;
    crate::modules::payments::service::recompute_payment_status_tx(&mut tx, booking_id).await?;

    let select_booking_query = "SELECT id, booking_number, guest_id, room_id, check_in_date, check_out_date, \
        room_rate, subtotal, tax_amount, discount_amount, total_amount, status, payment_status, \
        payment_method, adults, children, special_requests, remarks, source, market_code, \
        discount_percentage, rate_override_weekday, rate_override_weekend, pre_checkin_completed, \
        pre_checkin_completed_at, pre_checkin_token, pre_checkin_token_expires_at, created_by, \
        is_complimentary, complimentary_reason, complimentary_start_date, complimentary_end_date, \
        original_total_amount, complimentary_nights, deposit_paid, deposit_amount, deposit_paid_at, \
        company_id, company_name, payment_note, daily_rates, created_at, updated_at, post_type \
        FROM bookings WHERE id = $1";

    let booking_row = sqlx::query(select_booking_query)
        .bind(booking_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let booking = row_mappers::row_to_booking(&booking_row);

    tx.commit().await.map_err(ApiError::from)?;

    Ok(booking)
}

pub async fn record_booking_reactivation_modification(
    pool: &DbPool,
    booking_id: i64,
    user_id: i64,
) -> Result<(), ApiError> {
    let result = sqlx::query(
        "INSERT INTO booking_modifications (booking_id, modification_type, old_value, new_value, modified_by) VALUES ($1, $2, $3, $4, $5)"
    )
    .bind(booking_id)
    .bind("reactivation")
    .bind(serde_json::json!({"status": "voided"}))
    .bind(serde_json::json!({"status": "confirmed"}))
    .bind(user_id)
    .execute(pool)
    .await;

    result.map_err(|e| ApiError::Database(e.to_string()))?;
    Ok(())
}

/// True when the booking belongs to a group in which some room has a
/// completed or in-flight payment, or a claim under review — the whole group
/// then keeps its hold — or whose promised hold deadline
/// (`booking_groups.hold_expires_at`) has not passed yet.
pub async fn group_hold_is_engaged(pool: &DbPool, booking_id: i64) -> Result<bool, ApiError> {
    sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM bookings b
            JOIN bookings m ON m.booking_group_id = b.booking_group_id
            WHERE b.id = $1
              AND (m.status = 'pending_confirmation' OR EXISTS (
                  SELECT 1 FROM payments mp
                  WHERE mp.booking_id = m.id
                    AND mp.status IN ('completed', 'pending', 'processing')
                    AND COALESCE(mp.payment_type, 'booking') != 'refund'
              ))
        ) OR EXISTS (
            -- The group's promised hold deadline has not passed yet.
            SELECT 1 FROM bookings b
            JOIN booking_groups g ON g.id = b.booking_group_id
            WHERE b.id = $1 AND g.hold_expires_at > CURRENT_TIMESTAMP
        )
        "#,
    )
    .bind(booking_id)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))
}

/// Validate a status transition requested via `PATCH /api/bookings/{id}`.
pub(crate) fn validate_patch_status_transition(current: &str, next: &str) -> Result<(), String> {
    if current == next {
        return Ok(());
    }
    if matches!(next, "checked_in" | "auto_checked_in") {
        return Err(
            "Check-in must be performed through the dedicated check-in endpoint.".to_string(),
        );
    }
    if next == "comp_void" {
        return Err(
            "Use 'voided' to void a booking; complimentary credit restoration transitions to 'comp_void' automatically."
                .to_string(),
        );
    }
    if matches!(current, "voided" | "comp_void" | "no_show") {
        return Err(format!(
            "Bookings in status '{current}' cannot be modified or transitioned via update; use reactivate instead."
        ));
    }
    if matches!(current, "checked_out" | "completed") {
        if matches!(next, "checked_out" | "completed") {
            return Ok(());
        }
        return Err(format!(
            "Checked-out bookings in status '{current}' cannot be reopened via update."
        ));
    }
    let allowed = match current {
        "pending" | "pending_payment" | "pending_confirmation" => {
            matches!(next, "confirmed" | "voided" | "no_show")
        }
        "confirmed" | "partial_complimentary" | "fully_complimentary" => {
            matches!(next, "checked_out" | "completed" | "voided" | "no_show")
        }
        "checked_in" | "auto_checked_in" => {
            matches!(
                next,
                "late_checkout" | "checked_out" | "completed" | "voided"
            )
        }
        "late_checkout" => matches!(next, "checked_out" | "completed" | "voided"),
        _ => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(format!(
            "Cannot transition booking directly from '{current}' to '{next}'."
        ))
    }
}

/// The group a booking belongs to, if any.
pub async fn booking_group_id<'e, E>(executor: E, booking_id: i64) -> Result<Option<i64>, ApiError>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_scalar::<_, Option<i64>>("SELECT booking_group_id FROM bookings WHERE id = $1")
        .bind(booking_id)
        .fetch_optional(executor)
        .await
        .map(Option::flatten)
        .map_err(|e| ApiError::Database(e.to_string()))
}

#[cfg(test)]
mod patch_fsm_tests {
    use proptest::prelude::*;

    use super::validate_patch_status_transition;

    const ALL_STATUSES: &[&str] = &[
        "pending",
        "pending_payment",
        "pending_confirmation",
        "confirmed",
        "partial_complimentary",
        "fully_complimentary",
        "checked_in",
        "auto_checked_in",
        "late_checkout",
        "checked_out",
        "completed",
        "no_show",
        "voided",
        "comp_void",
    ];

    proptest! {
        #[test]
        fn prop_patch_fsm_preserves_terminal_and_checkin_invariants(
            cur_idx in 0..ALL_STATUSES.len(),
            next_idx in 0..ALL_STATUSES.len(),
        ) {
            let cur = ALL_STATUSES[cur_idx];
            let next = ALL_STATUSES[next_idx];
            let res = validate_patch_status_transition(cur, next);

            if cur == next {
                prop_assert!(res.is_ok());
            } else {
                // Terminal voided / comp_void / no_show cannot leave via PATCH.
                if matches!(cur, "voided" | "comp_void" | "no_show") {
                    prop_assert!(res.is_err());
                }
                // Direct check-in via PATCH is always rejected when status changes.
                if matches!(next, "checked_in" | "auto_checked_in" | "comp_void") {
                    prop_assert!(res.is_err());
                }
                // Pending pre-arrival states can never jump straight to late_checkout / checked_out / completed.
                if matches!(
                    cur,
                    "pending" | "pending_payment" | "pending_confirmation"
                ) && matches!(next, "late_checkout" | "checked_out" | "completed")
                {
                    prop_assert!(res.is_err());
                }
                // Confirmed pre-arrival states may transition to checked_out/completed or voided/no_show,
                // never straight to late_checkout.
                if matches!(
                    cur,
                    "confirmed" | "partial_complimentary" | "fully_complimentary"
                ) {
                    if next == "late_checkout" {
                        prop_assert!(res.is_err());
                    }
                    if matches!(next, "checked_out" | "completed") {
                        prop_assert!(res.is_ok());
                    }
                }
                // In-house guests cannot be turned into no_show or pre-arrival states.
                if matches!(cur, "checked_in" | "auto_checked_in" | "late_checkout")
                    && matches!(next, "no_show" | "confirmed" | "pending" | "pending_payment")
                {
                    prop_assert!(res.is_err());
                }
            }
        }
    }
}
