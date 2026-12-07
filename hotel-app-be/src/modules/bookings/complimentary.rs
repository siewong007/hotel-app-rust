//! Complimentary-night booking handlers.

use crate::core::db::DbPool;
use crate::core::db::DbRowExt;
use crate::core::error::ApiError;
use crate::models::*;
use axum::{
    extract::{Extension, Path, State},
    response::Json,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::Row;

pub async fn mark_complimentary_handler(
    State(pool): State<DbPool>,
    Extension(_user_id): Extension<i64>,
    Path(booking_id): Path<i64>,
    Json(input): Json<MarkComplimentaryRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Parse date overrides before opening the transaction so malformed input
    // fails fast without acquiring a row lock.
    let parsed_comp_start = match &input.complimentary_start_date {
        Some(date_str) => Some(
            NaiveDate::parse_from_str(date_str, "%Y-%m-%d").map_err(|_| {
                ApiError::BadRequest(
                    "Invalid complimentary_start_date format. Use YYYY-MM-DD".to_string(),
                )
            })?,
        ),
        None => None,
    };
    let parsed_comp_end = match &input.complimentary_end_date {
        Some(date_str) => Some(
            NaiveDate::parse_from_str(date_str, "%Y-%m-%d").map_err(|_| {
                ApiError::BadRequest(
                    "Invalid complimentary_end_date format. Use YYYY-MM-DD".to_string(),
                )
            })?,
        ),
        None => None,
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if let Some(group_id) =
        sqlx::query_scalar::<_, Option<i64>>("SELECT booking_group_id FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?
            .flatten()
    {
        crate::modules::booking_groups::repository::BookingGroupRepository::lock_tx(
            &mut tx, group_id,
        )
        .await?;
    }

    // Lock the booking row before checking status/complimentary flags or
    // computing totals so concurrent check-in or comp mutations serialize.
    let booking_row = sqlx::query(
        r#"
        SELECT b.id, b.guest_id, b.status, b.is_complimentary, b.check_in_date, b.check_out_date,
               b.room_rate, b.total_amount, b.subtotal, b.tax_amount,
               r.room_type_id, rt.name as room_type_name
        FROM bookings b
        INNER JOIN rooms r ON b.room_id = r.id
        INNER JOIN room_types rt ON r.room_type_id = rt.id
        WHERE b.id = $1
        FOR UPDATE OF b
        "#,
    )
    .bind(booking_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    let _guest_id: i64 = booking_row.get(1);
    let status: String = booking_row
        .try_get::<Option<String>, _>(2)
        .ok()
        .flatten()
        .unwrap_or_default();
    let is_already_complimentary: Option<bool> = booking_row.get(3);
    let check_in: NaiveDate = booking_row.get(4);
    let check_out: NaiveDate = booking_row.get(5);
    let room_rate: Decimal = booking_row.get_decimal(6);
    let original_total: Decimal = booking_row.get_decimal(7);
    let _subtotal: Decimal = booking_row.get_decimal(8);
    let _tax_amount: Option<Decimal> = booking_row.get_opt_decimal(9);
    let _room_type_id: i64 = booking_row.get(10);
    let room_type_name: String = booking_row.get(11);

    // Only allow marking as complimentary if booking is confirmed/pending (not checked in yet)
    if status != "confirmed" && status != "pending" {
        return Err(ApiError::BadRequest(format!(
            "Cannot mark booking as complimentary with status: {}. Only confirmed or pending bookings can be marked.",
            status
        )));
    }

    if is_already_complimentary == Some(true) {
        return Err(ApiError::BadRequest(
            "Booking is already marked as complimentary".to_string(),
        ));
    }

    let comp_start = parsed_comp_start.unwrap_or(check_in);
    let comp_end = parsed_comp_end.unwrap_or(check_out);

    // Validate date range is within booking period
    if comp_start < check_in || comp_end > check_out {
        return Err(ApiError::BadRequest(format!(
            "Complimentary dates must be within booking period ({} to {})",
            check_in, check_out
        )));
    }
    if comp_start >= comp_end {
        return Err(ApiError::BadRequest(
            "Complimentary end date must be after start date".to_string(),
        ));
    }

    // Calculate nights
    let total_nights = (check_out - check_in).num_days() as i32;
    let complimentary_nights = (comp_end - comp_start).num_days() as i32;
    let paid_nights = total_nights - complimentary_nights;

    // Keep operational workflow status as 'confirmed' so DB overlap constraints
    // (`bookings_no_room_date_overlap`) and check-in workflows remain enforced.
    let comp_kind = if complimentary_nights == total_nights {
        "fully_complimentary"
    } else {
        "partial_complimentary"
    };

    // Calculate new pricing (configured room rates are tax-inclusive).
    let new_subtotal = room_rate * Decimal::from(paid_nights);
    let new_tax = Decimal::ZERO;
    let new_total = new_subtotal;
    let target_status = status.as_str();

    sqlx::query(
        r#"
        UPDATE bookings
        SET is_complimentary = true,
            complimentary_reason = $1,
            complimentary_start_date = $2,
            complimentary_end_date = $3,
            complimentary_nights = $4,
            original_total_amount = COALESCE(original_total_amount, total_amount),
            subtotal = $5,
            tax_amount = $6,
            total_amount = $7,
            status = $8,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $9
        "#,
    )
    .bind(&input.reason)
    .bind(comp_start)
    .bind(comp_end)
    .bind(complimentary_nights)
    .bind(crate::core::db::decimal_to_db(new_subtotal))
    .bind(crate::core::db::decimal_to_db(new_tax))
    .bind(crate::core::db::decimal_to_db(new_total))
    .bind(target_status)
    .bind(booking_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    crate::modules::payments::repository::PaymentRepository::recompute_booking_payment_status_tx(
        &mut tx, booking_id,
    )
    .await?;
    let payment_status: String =
        sqlx::query_scalar("SELECT COALESCE(payment_status, 'unpaid') FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;

    // Record in booking_modifications audit trail
    sqlx::query(
        "INSERT INTO booking_modifications (booking_id, modification_type, old_value, new_value, price_adjustment, modified_by) VALUES ($1, $2, $3, $4, $5, $6)"
    )
    .bind(booking_id)
    .bind("mark_complimentary")
    .bind(serde_json::json!({"status": &status, "total_amount": original_total.to_string(), "is_complimentary": false}))
    .bind(serde_json::json!({"status": target_status, "complimentary_kind": comp_kind, "total_amount": new_total.to_string(), "is_complimentary": true, "complimentary_nights": complimentary_nights, "reason": &input.reason}))
    .bind(crate::core::db::decimal_to_db(new_total - original_total))
    .bind(_user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    crate::modules::booking_groups::repository::BookingGroupRepository::refresh_for_booking_tx(
        &mut tx, booking_id,
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    let status_display = comp_kind.replace("_", " ");
    Ok(Json(serde_json::json!({
        "success": true,
        "message": format!("Booking marked as {}.", status_display),
        "booking_id": booking_id,
        "status": target_status,
        "total_nights": total_nights,
        "complimentary_nights": complimentary_nights,
        "paid_nights": paid_nights,
        "complimentary_start_date": comp_start.to_string(),
        "complimentary_end_date": comp_end.to_string(),
        "original_total": original_total.to_string(),
        "new_total": new_total.to_string(),
        "payment_status": payment_status,
        "nights_credited": complimentary_nights,
        "room_type": room_type_name
    })))
}

pub async fn convert_complimentary_to_credits_handler(
    State(pool): State<DbPool>,
    Extension(_user_id): Extension<i64>,
    Path(booking_id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let booking_row = sqlx::query(
        r#"
        SELECT b.id, b.guest_id, b.room_id, b.status, b.is_complimentary,
               b.complimentary_nights, b.check_in_date, b.check_out_date,
               r.room_type_id, rt.name as room_type_name
        FROM bookings b
        JOIN rooms r ON b.room_id = r.id
        JOIN room_types rt ON r.room_type_id = rt.id
        WHERE b.id = $1
        FOR UPDATE OF b
        "#,
    )
    .bind(booking_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    let guest_id: i64 = booking_row.get("guest_id");
    let status: String = booking_row.get("status");
    let is_complimentary: Option<bool> = booking_row.get("is_complimentary");
    let complimentary_nights: Option<i32> = booking_row.get("complimentary_nights");
    let check_in: NaiveDate = booking_row.get("check_in_date");
    let check_out: NaiveDate = booking_row.get("check_out_date");
    let room_type_id: i64 = booking_row.get("room_type_id");
    let room_type_name: String = booking_row.get("room_type_name");

    if is_complimentary != Some(true) {
        return Err(ApiError::BadRequest(
            "Only complimentary bookings can be converted to credits".to_string(),
        ));
    }

    if status == "comp_void" {
        return Err(ApiError::Conflict(
            "Complimentary booking has already been converted to credits".to_string(),
        ));
    }

    let is_ad_hoc_waiver: bool = sqlx::query_scalar(
        "SELECT EXISTS( \
             SELECT 1 FROM booking_modifications \
             WHERE booking_id = $1 AND modification_type = 'mark_complimentary' \
         ) AND COALESCE((SELECT source FROM bookings WHERE id = $1), '') <> 'complimentary_credits'",
    )
    .bind(booking_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    if is_ad_hoc_waiver {
        return Err(ApiError::BadRequest(
            "Ad-hoc complimentary fee waivers cannot be converted into night credits".to_string(),
        ));
    }

    // Only allow conversion for voided bookings
    if status != "voided" {
        return Err(ApiError::BadRequest(format!(
            "Can only convert complimentary bookings with status voided. Current status: {}",
            status
        )));
    }

    let stay_nights = (check_out - check_in).num_days() as i32;
    let nights = complimentary_nights
        .unwrap_or(stay_nights)
        .clamp(0, stay_nights);
    if nights <= 0 {
        return Err(ApiError::BadRequest(
            "No complimentary nights available to convert to credits".to_string(),
        ));
    }

    // Transition atomically to comp_void so a concurrent/repeat call cannot mint again.
    let updated = sqlx::query(
        "UPDATE bookings SET status = 'comp_void', updated_at = CURRENT_TIMESTAMP \
         WHERE id = $1 AND status = 'voided'",
    )
    .bind(booking_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .rows_affected();
    if updated != 1 {
        return Err(ApiError::Conflict(
            "Complimentary booking was already converted".to_string(),
        ));
    }

    // Add to room-type specific credits
    sqlx::query(
        r#"
        INSERT INTO guest_complimentary_credits (guest_id, room_type_id, nights_available, notes, created_at, updated_at)
        VALUES ($1, $2, $3, 'Converted from voided complimentary booking', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
        ON CONFLICT (guest_id, room_type_id)
        DO UPDATE SET nights_available = guest_complimentary_credits.nights_available + $3, updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(guest_id)
    .bind(room_type_id)
    .bind(nights)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    tx.commit().await.map_err(ApiError::from)?;

    Ok(Json(serde_json::json!({
        "success": true,
        "message": format!("{} complimentary night(s) converted to {} credits for guest", nights, room_type_name),
        "nights_credited": nights,
        "guest_id": guest_id,
        "room_type": room_type_name
    })))
}

/// Get all complimentary bookings
pub async fn get_complimentary_bookings_handler(
    State(pool): State<DbPool>,
) -> Result<Json<Vec<BookingWithDetails>>, ApiError> {
    let rows = sqlx::query(
        r#"
        SELECT
            b.id, b.booking_number, b.folio_number, b.guest_id, g.nick_name as guest_name, g.email as guest_email,
            g.guest_type::text as guest_type, g.tourism_type::text as guest_tourism_type,
            b.room_id, r.room_number, rt.name as room_type, rt.code as room_type_code,
            b.check_in_date, b.check_out_date, b.room_rate, b.total_amount, b.status,
            b.payment_status, b.payment_method, b.source, b.remarks, b.special_requests, b.is_complimentary, b.complimentary_reason,
            b.complimentary_start_date, b.complimentary_end_date, b.original_total_amount, b.complimentary_nights,
            b.deposit_paid, b.deposit_amount, b.room_card_deposit, b.company_id, b.company_name, b.payment_note,
            b.created_at, b.is_posted, b.posted_date,
            b.is_tourist, b.tourism_tax_amount, b.extra_bed_count, b.extra_bed_charge,
            b.rate_override_weekday, b.rate_override_weekend, b.actual_check_out, b.daily_rates, b.cleaning_preference,
            (SELECT inv.invoice_number FROM invoices inv WHERE inv.booking_id = b.id ORDER BY inv.created_at DESC LIMIT 1) AS invoice_number
        FROM bookings b
        INNER JOIN guests g ON b.guest_id = g.id
        INNER JOIN rooms r ON b.room_id = r.id
        INNER JOIN room_types rt ON r.room_type_id = rt.id
        WHERE b.is_complimentary = true
           OR b.status IN ('partial_complimentary', 'fully_complimentary')
        ORDER BY b.created_at DESC
        "#
    )
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let mut bookings: Vec<BookingWithDetails> = rows
        .iter()
        .map(crate::models::row_mappers::row_to_booking_with_details)
        .collect();
    super::auto_checkin::attach_booking_ekyc_summaries(&pool, &mut bookings).await?;

    Ok(Json(bookings))
}

/// Get complimentary statistics summary
pub async fn get_complimentary_summary_handler(
    State(pool): State<DbPool>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Total complimentary bookings
    let total_bookings: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM bookings WHERE is_complimentary = true OR status IN ('partial_complimentary', 'fully_complimentary')"
    )
    .fetch_one(&pool)
    .await
    .unwrap_or(0);

    // Total complimentary nights
    let total_nights: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(complimentary_nights), 0) FROM bookings WHERE is_complimentary = true OR status IN ('partial_complimentary', 'fully_complimentary')"
    )
    .fetch_one(&pool)
    .await
    .unwrap_or(0);

    // Total credits available (sum of all room-type specific credits)
    let total_credits_available: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(nights_available), 0) FROM guest_complimentary_credits",
    )
    .fetch_one(&pool)
    .await
    .unwrap_or(0);

    // Value of complimentary nights (sum of original amounts - adjusted amounts)
    let value_given: Decimal = sqlx::query(
        "SELECT COALESCE(SUM(original_total_amount - total_amount), 0) FROM bookings WHERE is_complimentary = true AND original_total_amount IS NOT NULL"
    )
    .fetch_one(&pool)
    .await
    .map(|row| row.get_decimal(0))
    .unwrap_or(Decimal::ZERO);

    Ok(Json(serde_json::json!({
        "total_complimentary_bookings": total_bookings,
        "total_complimentary_nights": total_nights,
        "total_credits_available": total_credits_available,
        "value_of_complimentary_nights": value_given.to_string()
    })))
}

/// Update complimentary dates for a booking
pub async fn update_complimentary_handler(
    State(pool): State<DbPool>,
    Extension(_user_id): Extension<i64>,
    Path(booking_id): Path<i64>,
    Json(input): Json<UpdateComplimentaryRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Parse new dates before opening the transaction so malformed input fails fast.
    let comp_start = if let Some(ref date_str) = input.complimentary_start_date {
        Some(
            NaiveDate::parse_from_str(date_str, "%Y-%m-%d").map_err(|_| {
                ApiError::BadRequest("Invalid complimentary start date. Use YYYY-MM-DD".to_string())
            })?,
        )
    } else {
        None
    };

    let comp_end = if let Some(ref date_str) = input.complimentary_end_date {
        Some(
            NaiveDate::parse_from_str(date_str, "%Y-%m-%d").map_err(|_| {
                ApiError::BadRequest("Invalid complimentary end date. Use YYYY-MM-DD".to_string())
            })?,
        )
    } else {
        None
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if let Some(group_id) =
        sqlx::query_scalar::<_, Option<i64>>("SELECT booking_group_id FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?
            .flatten()
    {
        crate::modules::booking_groups::repository::BookingGroupRepository::lock_tx(
            &mut tx, group_id,
        )
        .await?;
    }

    // Lock the row inside the transaction before validating flags, status, or pricing.
    let booking_row = sqlx::query(
        "SELECT id, status, is_complimentary, check_in_date, check_out_date, room_rate, total_amount, source \
         FROM bookings WHERE id = $1 FOR UPDATE",
    )
    .bind(booking_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    let locked_status: String = booking_row
        .try_get::<Option<String>, _>(1)
        .ok()
        .flatten()
        .unwrap_or_default();
    let is_complimentary: Option<bool> = booking_row.get(2);
    let source: Option<String> = booking_row.try_get(7).ok().flatten();
    if source.as_deref() == Some("complimentary_credits") {
        return Err(ApiError::BadRequest(
            "Bookings redeemed with complimentary credits cannot be edited here; void the booking to return credits".to_string(),
        ));
    }
    if is_complimentary != Some(true) {
        return Err(ApiError::BadRequest(
            "Booking is not marked as complimentary".to_string(),
        ));
    }

    if matches!(
        locked_status.as_str(),
        "checked_in"
            | "auto_checked_in"
            | "late_checkout"
            | "checked_out"
            | "completed"
            | "voided"
            | "cancelled"
            | "no_show"
            | "comp_void"
    ) {
        return Err(ApiError::BadRequest(format!(
            "Cannot update complimentary details for booking in status: {locked_status}"
        )));
    }

    let check_in: NaiveDate = booking_row.get(3);
    let check_out: NaiveDate = booking_row.get(4);
    let room_rate: Decimal = booking_row.get_decimal(5);
    let original_total: Decimal = booking_row.get_decimal(6);

    // Validate dates if both provided
    if let (Some(start), Some(end)) = (comp_start, comp_end) {
        if start < check_in || end > check_out {
            return Err(ApiError::BadRequest(format!(
                "Complimentary dates must be within booking period ({} to {})",
                check_in, check_out
            )));
        }
        if start >= end {
            return Err(ApiError::BadRequest(
                "Complimentary end date must be after start date".to_string(),
            ));
        }

        let total_nights = (check_out - check_in).num_days() as i32;
        let complimentary_nights = (end - start).num_days() as i32;
        let paid_nights = total_nights - complimentary_nights;

        let new_subtotal = room_rate * Decimal::from(paid_nights);
        let new_tax = Decimal::ZERO;
        let new_total = new_subtotal;

        let target_status = if matches!(
            locked_status.as_str(),
            "partial_complimentary" | "fully_complimentary"
        ) {
            "confirmed"
        } else {
            locked_status.as_str()
        };

        sqlx::query(
            r#"
            UPDATE bookings
            SET complimentary_start_date = $1,
                complimentary_end_date = $2,
                complimentary_reason = COALESCE($3, complimentary_reason),
                complimentary_nights = $4,
                subtotal = $5,
                tax_amount = $6,
                total_amount = $7,
                status = $8,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $9
            "#,
        )
        .bind(start)
        .bind(end)
        .bind(&input.complimentary_reason)
        .bind(complimentary_nights)
        .bind(crate::core::db::decimal_to_db(new_subtotal))
        .bind(crate::core::db::decimal_to_db(new_tax))
        .bind(crate::core::db::decimal_to_db(new_total))
        .bind(target_status)
        .bind(booking_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
        crate::modules::payments::repository::PaymentRepository::recompute_booking_payment_status_tx(
            &mut tx, booking_id,
        )
        .await?;
        crate::modules::booking_groups::repository::BookingGroupRepository::refresh_for_booking_tx(
            &mut tx, booking_id,
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        // Record in booking_modifications audit trail
        sqlx::query(
            "INSERT INTO booking_modifications (booking_id, modification_type, old_value, new_value, price_adjustment, modified_by) VALUES ($1, $2, $3, $4, $5, $6)"
        )
        .bind(booking_id)
        .bind("update_complimentary")
        .bind(serde_json::json!({"total_amount": original_total.to_string()}))
        .bind(serde_json::json!({"total_amount": new_total.to_string(), "complimentary_nights": complimentary_nights, "status": target_status}))
        .bind(crate::core::db::decimal_to_db(new_total - original_total))
        .bind(_user_id)
        .execute(&pool)
        .await
        .ok();

        return Ok(Json(serde_json::json!({
            "success": true,
            "message": "Complimentary dates updated",
            "booking_id": booking_id,
            "complimentary_nights": complimentary_nights,
            "new_total": new_total.to_string()
        })));
    }

    // Just update reason if no dates provided
    if let Some(ref reason) = input.complimentary_reason {
        sqlx::query("UPDATE bookings SET complimentary_reason = $1, updated_at = CURRENT_TIMESTAMP WHERE id = $2")
            .bind(reason)
            .bind(booking_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;
        tx.commit().await.map_err(ApiError::from)?;

        // Record in booking_modifications audit trail
        sqlx::query(
            "INSERT INTO booking_modifications (booking_id, modification_type, old_value, new_value, modified_by) VALUES ($1, $2, $3, $4, $5)"
        )
        .bind(booking_id)
        .bind("update_complimentary")
        .bind(serde_json::json!({}))
        .bind(serde_json::json!({"complimentary_reason": reason}))
        .bind(_user_id)
        .execute(&pool)
        .await
        .ok();
    } else {
        tx.commit().await.map_err(ApiError::from)?;
    }

    Ok(Json(serde_json::json!({
        "success": true,
        "message": "Complimentary booking updated",
        "booking_id": booking_id
    })))
}

/// Remove complimentary status from a booking
pub async fn remove_complimentary_handler(
    State(pool): State<DbPool>,
    Extension(_user_id): Extension<i64>,
    Path(booking_id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if let Some(group_id) =
        sqlx::query_scalar::<_, Option<i64>>("SELECT booking_group_id FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?
            .flatten()
    {
        crate::modules::booking_groups::repository::BookingGroupRepository::lock_tx(
            &mut tx, group_id,
        )
        .await?;
    }
    // Lock booking row and validate current state atomically.
    let booking_row = sqlx::query(
        "SELECT id, guest_id, is_complimentary, original_total_amount, complimentary_nights, status, source FROM bookings WHERE id = $1 FOR UPDATE"
    )
    .bind(booking_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    let _guest_id: i64 = booking_row.get(1);
    let is_complimentary: Option<bool> = booking_row.get(2);
    let original_total: Option<Decimal> = booking_row.get_opt_decimal(3);
    let complimentary_nights: Option<i32> = booking_row.get(4);
    let status: String = booking_row.get(5);
    let source: Option<String> = booking_row.try_get(6).ok().flatten();

    if source.as_deref() == Some("complimentary_credits") {
        return Err(ApiError::BadRequest(
            "Bookings redeemed with complimentary credits cannot have complimentary status removed; void the booking instead".to_string(),
        ));
    }

    if is_complimentary != Some(true) {
        return Err(ApiError::BadRequest(
            "Booking is not marked as complimentary".to_string(),
        ));
    }

    // Only allow removal for live pre-check-in bookings
    if matches!(
        status.as_str(),
        "checked_in"
            | "auto_checked_in"
            | "late_checkout"
            | "checked_out"
            | "completed"
            | "voided"
            | "no_show"
            | "comp_void"
    ) {
        return Err(ApiError::BadRequest(format!(
            "Cannot remove complimentary status from booking with status: {}",
            status
        )));
    }

    let restored_status = if matches!(
        status.as_str(),
        "partial_complimentary" | "fully_complimentary"
    ) {
        "confirmed".to_string()
    } else {
        status.clone()
    };

    // Restore original amount and clear complimentary fields
    sqlx::query(
        r#"
        UPDATE bookings
        SET is_complimentary = false,
            complimentary_reason = NULL,
            complimentary_start_date = NULL,
            complimentary_end_date = NULL,
            complimentary_nights = NULL,
            subtotal = COALESCE(original_total_amount, total_amount),
            tax_amount = 0,
            total_amount = COALESCE(original_total_amount, total_amount),
            original_total_amount = NULL,
            status = $2,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $1
        "#,
    )
    .bind(booking_id)
    .bind(&restored_status)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    crate::modules::payments::repository::PaymentRepository::recompute_booking_payment_status_tx(
        &mut tx, booking_id,
    )
    .await?;

    // Record in booking_modifications audit trail
    sqlx::query(
        "INSERT INTO booking_modifications (booking_id, modification_type, old_value, new_value, modified_by) VALUES ($1, $2, $3, $4, $5)"
    )
    .bind(booking_id)
    .bind("remove_complimentary")
    .bind(serde_json::json!({"status": &status, "is_complimentary": true, "complimentary_nights": complimentary_nights}))
    .bind(serde_json::json!({"status": &restored_status, "is_complimentary": false, "total_amount": original_total.map(|d| d.to_string())}))
    .bind(_user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    crate::modules::booking_groups::repository::BookingGroupRepository::refresh_for_booking_tx(
        &mut tx, booking_id,
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Ok(Json(serde_json::json!({
        "success": true,
        "message": "Complimentary status removed",
        "booking_id": booking_id,
        "restored_total": original_total.map(|d| d.to_string())
    })))
}
