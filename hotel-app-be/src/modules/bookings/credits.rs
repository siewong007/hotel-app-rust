//! Guest complimentary-credit handlers.

use super::credits_repository as repo;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::require_auth;
use crate::models::*;
use crate::services::audit::AuditLog;
use crate::utils::sanitization::Sanitizer;
use axum::{
    extract::{Extension, Path, State},
    http::HeaderMap,
    response::Json,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;

/// Book a room using complimentary credits
pub async fn book_with_credits_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<BookWithCreditsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_auth(&headers).await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    if !crate::core::auth::AuthService::check_permission(&pool, user_id, "bookings:create").await?
        || !crate::core::auth::AuthService::check_permission(&pool, user_id, "guests:read").await?
    {
        return Err(ApiError::Forbidden(
            "Insufficient permissions to create complimentary bookings".to_string(),
        ));
    }

    let has_access =
        super::service::can_book_with_credits_for_guest(&pool, user_id, input.guest_id).await?;

    if !has_access {
        return Err(ApiError::Unauthorized(
            "You don't have access to this guest profile".to_string(),
        ));
    }

    let check_in = NaiveDate::parse_from_str(&input.check_in_date, "%Y-%m-%d")
        .map_err(|_| ApiError::BadRequest("Invalid check-in date. Use YYYY-MM-DD".to_string()))?;
    let check_out = NaiveDate::parse_from_str(&input.check_out_date, "%Y-%m-%d")
        .map_err(|_| ApiError::BadRequest("Invalid check-out date. Use YYYY-MM-DD".to_string()))?;

    let total_nights_i64 = (check_out - check_in).num_days();
    if total_nights_i64 <= 0 {
        return Err(ApiError::BadRequest(
            "Check-out date must be after check-in date".to_string(),
        ));
    }
    if total_nights_i64 > 365 {
        return Err(ApiError::BadRequest(
            "Complimentary bookings cannot exceed 365 nights".to_string(),
        ));
    }
    let total_nights = total_nights_i64 as i32;

    let adults = input.adults.unwrap_or(1);
    if adults < 1 {
        return Err(ApiError::BadRequest(
            "At least 1 adult is required".to_string(),
        ));
    }
    let children = input.children.unwrap_or(0);
    if children < 0 {
        return Err(ApiError::BadRequest(
            "Children count cannot be negative".to_string(),
        ));
    }
    let sanitized_special_requests = input
        .special_requests
        .as_deref()
        .map(Sanitizer::sanitize_notes)
        .filter(|s| !s.trim().is_empty());

    if input.complimentary_dates.is_empty() {
        return Err(ApiError::BadRequest(
            "You must select at least 1 complimentary date".to_string(),
        ));
    }

    let mut complimentary_dates: Vec<NaiveDate> = Vec::new();
    for date_str in &input.complimentary_dates {
        let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
            .map_err(|_| ApiError::BadRequest(format!("Invalid date format: {}", date_str)))?;

        if date < check_in || date >= check_out {
            return Err(ApiError::BadRequest(format!(
                "Date {} is outside the booking range ({} to {})",
                date_str, input.check_in_date, input.check_out_date
            )));
        }

        if !complimentary_dates.contains(&date) {
            complimentary_dates.push(date);
        }
    }

    let complimentary_nights = complimentary_dates.len() as i32;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;

    let today = crate::core::db::hotel_today(&mut *tx).await?;
    if check_in < today {
        return Err(ApiError::BadRequest(
            "Check-in date cannot be in the past".to_string(),
        ));
    }

    match repo::fetch_guest_blacklist_status_tx(&mut tx, input.guest_id).await? {
        None => return Err(ApiError::NotFound("Guest profile not found".to_string())),
        Some(true) => {
            return Err(ApiError::Forbidden(
                "This guest account is restricted from making complimentary bookings".to_string(),
            ));
        }
        Some(false) => {}
    }

    let room_info = repo::fetch_room_info_for_credit_booking_tx(&mut tx, input.room_id)
        .await?
        .ok_or_else(|| {
            ApiError::NotFound("Room not found or unavailable for booking".to_string())
        })?;

    if adults
        .checked_add(children)
        .is_none_or(|total| total > room_info.max_occupancy)
    {
        return Err(ApiError::BadRequest(format!(
            "Total guests ({}) exceed room maximum occupancy ({})",
            adults.saturating_add(children),
            room_info.max_occupancy
        )));
    }

    if !repo::is_room_available_tx(&mut tx, input.room_id, check_in, check_out).await? {
        return Err(ApiError::BadRequest(
            "Room is not available for the selected dates".to_string(),
        ));
    }

    if repo::deduct_complimentary_credits_tx(
        &mut tx,
        input.guest_id,
        room_info.room_type_id,
        complimentary_nights,
    )
    .await?
    .is_none()
    {
        let available_credits =
            repo::get_available_credits_tx(&mut tx, input.guest_id, room_info.room_type_id).await?;
        return Err(ApiError::BadRequest(format!(
            "Insufficient complimentary credits for {}. Requested: {} nights, Available: {} nights",
            room_info.room_type_name, complimentary_nights, available_credits
        )));
    }

    let (is_tourist, tourism_tax_amount) = super::lifecycle::canonical_tourism_tax_for_guest_tx(
        &mut *tx,
        input.guest_id,
        check_in,
        check_out,
    )
    .await?;

    let paid_nights = total_nights - complimentary_nights;
    let subtotal = room_info.room_rate * Decimal::from(paid_nights);
    let tax_amount = Decimal::ZERO;
    let total_amount = subtotal;
    let billable_total = total_amount + tourism_tax_amount;
    let payment_status = if billable_total <= Decimal::ZERO {
        "paid"
    } else {
        "unpaid"
    };

    let booking_number = format!(
        "COMP-{}-{}",
        check_in.format("%Y%m%d"),
        &crate::core::db::generate_uuid()[..8]
    );

    let complimentary_dates_str: Vec<String> = complimentary_dates
        .iter()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .collect();

    let is_fully_complimentary = complimentary_nights == total_nights;
    let complimentary_reason = if is_fully_complimentary {
        format!(
            "Free Gift - {} complimentary night(s) for {}",
            complimentary_nights, room_info.room_type_name
        )
    } else {
        format!(
            "Partial Free Gift - {} of {} nights complimentary for {} (dates: {})",
            complimentary_nights,
            total_nights,
            room_info.room_type_name,
            complimentary_dates_str.join(", ")
        )
    };

    let booking_id = repo::insert_credit_booking_tx(
        &mut tx,
        &repo::NewCreditBooking {
            booking_number: &booking_number,
            guest_id: input.guest_id,
            room_id: input.room_id,
            check_in,
            check_out,
            room_rate: room_info.room_rate,
            subtotal,
            tax_amount,
            total_amount,
            payment_status,
            adults,
            children,
            special_requests: sanitized_special_requests.as_deref(),
            complimentary_reason: &complimentary_reason,
            complimentary_nights,
            created_by: user_id,
            is_tourist,
            tourism_tax_amount,
        },
    )
    .await?;

    crate::modules::rooms::queries::reconcile_room_holds(&mut *tx, Some(input.room_id)).await?;

    tx.commit().await.map_err(ApiError::from)?;

    Ok(Json(serde_json::json!({
        "success": true,
        "message": format!("Successfully booked room using {} complimentary night(s)", complimentary_nights),
        "booking_id": booking_id,
        "booking_number": booking_number,
        "total_nights": total_nights,
        "complimentary_nights": complimentary_nights,
        "complimentary_dates": complimentary_dates_str,
        "paid_nights": paid_nights,
        "total_amount": total_amount.to_string(),
        "tourism_tax_amount": tourism_tax_amount.to_string(),
        "payment_status": payment_status,
        "room_type": room_info.room_type_name,
        "is_free_gift": is_fully_complimentary
    })))
}

/// Get all guests with complimentary credits
pub async fn get_guests_with_credits_handler(
    State(pool): State<DbPool>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let credits: Vec<serde_json::Value> = repo::list_guests_with_credits(&pool)
        .await?
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "guest_id": row.guest_id,
                "guest_name": row.guest_name,
                "email": row.email,
                "room_type_id": row.room_type_id,
                "room_type_name": row.room_type_name,
                "room_type_code": row.room_type_code,
                "nights_available": row.nights_available,
                "notes": row.notes
            })
        })
        .collect();

    Ok(Json(serde_json::json!({
        "credits": credits
    })))
}

/// Add complimentary credits to a guest
pub async fn add_guest_credits_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Json(input): Json<AddGuestCreditsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let reason = normalize_credit_reason(input.reason.as_deref())?;

    if !repo::guest_exists(&pool, input.guest_id).await? {
        return Err(ApiError::NotFound(format!(
            "Guest with id {} not found",
            input.guest_id
        )));
    }

    if !repo::room_type_exists(&pool, input.room_type_id).await? {
        return Err(ApiError::NotFound(format!(
            "Room type with id {} not found",
            input.room_type_id
        )));
    }

    if input.nights <= 0 {
        return Err(ApiError::BadRequest(
            "Nights must be greater than 0".to_string(),
        ));
    }

    repo::upsert_guest_credits(
        &pool,
        input.guest_id,
        input.room_type_id,
        input.nights,
        &reason,
    )
    .await?;

    let credit = repo::find_credit_detail(&pool, input.guest_id, input.room_type_id).await?;

    if let Err(e) = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "guest_complimentary_credits_granted",
            resource_type: "guest",
            resource_id: Some(input.guest_id),
            details: Some(serde_json::json!({
                "guest_id": input.guest_id,
                "room_type_id": input.room_type_id,
                "room_type_name": credit.room_type_name,
                "nights_added": input.nights,
                "nights_available": credit.nights_available,
                "reason": reason,
            })),
            ..Default::default()
        },
    )
    .await
    {
        log::warn!("Failed to record audit log for credit grant: {e}");
    }

    Ok(Json(serde_json::json!({
        "success": true,
        "message": format!("Added {} nights to guest credits", input.nights),
        "credit": {
            "guest_id": credit.guest_id,
            "guest_name": credit.guest_name,
            "room_type_id": credit.room_type_id,
            "room_type_name": credit.room_type_name,
            "nights_available": credit.nights_available,
            "reason": reason,
            "notes": reason
        }
    })))
}

fn normalize_credit_reason(reason: Option<&str>) -> Result<String, ApiError> {
    let reason = reason
        .map(Sanitizer::sanitize_notes)
        .unwrap_or_default()
        .trim()
        .to_string();

    if reason.is_empty() {
        return Err(ApiError::BadRequest(
            "A reason is required when granting complimentary credits".to_string(),
        ));
    }

    if reason.chars().count() > 500 {
        return Err(ApiError::BadRequest(
            "Complimentary credit reason must be 500 characters or fewer".to_string(),
        ));
    }

    Ok(reason)
}

fn sanitize_credit_notes(notes: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = notes else {
        return Ok(None);
    };
    let cleaned = Sanitizer::sanitize_notes(raw).trim().to_string();
    if cleaned.chars().count() > 500 {
        return Err(ApiError::BadRequest(
            "Complimentary credit notes must be 500 characters or fewer".to_string(),
        ));
    }
    Ok(Some(cleaned))
}

/// Update guest complimentary credits with explicit acting staff `user_id` for auditing.
pub async fn update_guest_credits_for_actor(
    pool: &DbPool,
    actor_user_id: Option<i64>,
    guest_id: i64,
    room_type_id: i64,
    input: UpdateGuestCreditsRequest,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !repo::credit_record_exists(pool, guest_id, room_type_id).await? {
        return Err(ApiError::NotFound(format!(
            "Credit record not found for guest {} and room type {}",
            guest_id, room_type_id
        )));
    }

    if let Some(nights) = input.nights_available
        && nights < 0
    {
        return Err(ApiError::BadRequest(
            "Nights available cannot be negative".to_string(),
        ));
    }

    let sanitized_notes = sanitize_credit_notes(input.notes.as_deref())?;

    repo::update_guest_credits(
        pool,
        guest_id,
        room_type_id,
        input.nights_available,
        sanitized_notes.as_deref(),
    )
    .await?;

    let credit = repo::find_credit_detail(pool, guest_id, room_type_id).await?;

    if let Err(e) = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: actor_user_id,
            action: "guest_complimentary_credits_updated",
            resource_type: "guest",
            resource_id: Some(guest_id),
            details: Some(serde_json::json!({
                "guest_id": guest_id,
                "room_type_id": room_type_id,
                "room_type_name": credit.room_type_name,
                "nights_available": credit.nights_available,
                "notes": credit.notes,
            })),
            ..Default::default()
        },
    )
    .await
    {
        log::warn!("Failed to record audit log for credit update: {e}");
    }

    Ok(Json(serde_json::json!({
        "success": true,
        "message": "Credits updated successfully",
        "credit": {
            "guest_id": credit.guest_id,
            "guest_name": credit.guest_name,
            "room_type_id": credit.room_type_id,
            "room_type_name": credit.room_type_name,
            "nights_available": credit.nights_available,
            "notes": credit.notes
        }
    })))
}

/// Update guest complimentary credits (legacy 3-arg signature preserved for direct test callers).
pub async fn update_guest_credits_handler(
    State(pool): State<DbPool>,
    Path((guest_id, room_type_id)): Path<(i64, i64)>,
    Json(input): Json<UpdateGuestCreditsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    update_guest_credits_for_actor(&pool, None, guest_id, room_type_id, input).await
}

/// Delete guest complimentary credits with explicit acting staff `user_id` for auditing.
pub async fn delete_guest_credits_for_actor(
    pool: &DbPool,
    actor_user_id: Option<i64>,
    guest_id: i64,
    room_type_id: i64,
) -> Result<Json<serde_json::Value>, ApiError> {
    let credit = repo::find_credit_for_delete(pool, guest_id, room_type_id)
        .await?
        .ok_or_else(|| {
            ApiError::NotFound(format!(
                "Credit record not found for guest {} and room type {}",
                guest_id, room_type_id
            ))
        })?;

    repo::delete_guest_credits(pool, guest_id, room_type_id).await?;

    if let Err(e) = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: actor_user_id,
            action: "guest_complimentary_credits_deleted",
            resource_type: "guest",
            resource_id: Some(guest_id),
            details: Some(serde_json::json!({
                "guest_id": guest_id,
                "guest_name": credit.guest_name,
                "room_type_id": room_type_id,
                "room_type_name": credit.room_type_name,
                "nights_deleted": credit.nights_available,
            })),
            ..Default::default()
        },
    )
    .await
    {
        log::warn!("Failed to record audit log for credit delete: {e}");
    }

    Ok(Json(serde_json::json!({
        "success": true,
        "message": format!(
            "Deleted {} nights of {} credits for {}",
            credit.nights_available, credit.room_type_name, credit.guest_name
        ),
        "deleted": {
            "guest_id": guest_id,
            "guest_name": credit.guest_name,
            "room_type_id": room_type_id,
            "room_type_name": credit.room_type_name,
            "nights_deleted": credit.nights_available
        }
    })))
}

/// Delete guest complimentary credits (legacy 2-arg signature preserved for direct test callers).
pub async fn delete_guest_credits_handler(
    State(pool): State<DbPool>,
    Path((guest_id, room_type_id)): Path<(i64, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    delete_guest_credits_for_actor(&pool, None, guest_id, room_type_id).await
}

#[cfg(test)]
mod tests {
    use super::{normalize_credit_reason, sanitize_credit_notes};

    #[test]
    fn complimentary_credit_reason_is_required() {
        assert!(normalize_credit_reason(None).is_err());
        assert!(normalize_credit_reason(Some("   ")).is_err());
    }

    #[test]
    fn complimentary_credit_reason_is_sanitized_and_trimmed() {
        let reason = normalize_credit_reason(Some("  Loyalty reward\u{0007}  ")).unwrap();
        assert_eq!(reason, "Loyalty reward");
    }

    #[test]
    fn complimentary_credit_reason_is_limited_to_five_hundred_characters() {
        assert!(normalize_credit_reason(Some(&"a".repeat(500))).is_ok());
        assert!(normalize_credit_reason(Some(&"a".repeat(501))).is_err());
    }

    #[test]
    fn complimentary_credit_notes_are_sanitized_and_bounded() {
        assert_eq!(
            sanitize_credit_notes(Some("  Manager adjusted\u{0007}  ")).unwrap(),
            Some("Manager adjusted".to_string())
        );
        assert!(sanitize_credit_notes(Some(&"b".repeat(501))).is_err());
    }
}
