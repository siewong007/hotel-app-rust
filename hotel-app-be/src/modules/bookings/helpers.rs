//! Booking business logic

use chrono::NaiveDate;
use uuid::Uuid;

use super::repository::BookingRepository;
use crate::core::db::{DbPool, DbTransaction};
use crate::core::error::ApiError;
use crate::models::Booking;
use crate::utils::sanitization::Sanitizer;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use sqlx::Row;

/// Reservation statuses that hold a room for an arriving or future stay, as a
/// SQL `IN (...)` list.
///
/// `pending_payment` (an unpaid website booking) and `pending_confirmation`
/// (payment submitted, e.g. a bank transfer awaiting staff confirmation) hold
/// the room exactly like `pending`/`confirmed`: the guest web flow allocates the
/// room and marks it reserved, and booking creation already treats them as
/// conflicts. Anything that asks "is this room held?" must use this list, or a
/// held room reads as free (the room 210 case). Voided bookings never hold a
/// room, and there is no `cancelled`/`expired` booking status — an unpaid hold
/// that expires is voided by the unpaid-hold sweep.
///
/// Deliberately NOT for check-in eligibility: check-in accepts only
/// `confirmed`/`pending`, so an awaiting-payment hold holds the room without
/// being check-in-ready. Mirrors `ROOM_HOLDING_RESERVATION_STATUSES` in
/// `hotel-web-fe/src/constants/booking.constants.ts`.
pub const ROOM_HOLDING_RESERVATION_STATUSES_SQL: &str = "'pending', 'pending_payment', 'pending_confirmation', 'confirmed', 'partial_complimentary', 'fully_complimentary'";

/// Generate a unique booking number using the provided hotel-local date.
pub fn generate_booking_number_for_date(date: NaiveDate) -> String {
    format!(
        "BK-{}-{}",
        date.format("%Y%m%d"),
        &Uuid::new_v4().to_string()[..8],
    )
}

/// Generate a unique booking number using the current UTC date.
#[allow(dead_code)] // used by tests/booking_service.rs
pub fn generate_booking_number() -> String {
    generate_booking_number_for_date(chrono::Utc::now().date_naive())
}

/// Fetch a single booking row by ID, returning a fully-mapped `Booking`.
pub async fn fetch_booking_by_id(pool: &DbPool, booking_id: i64) -> Result<Booking, ApiError> {
    fetch_booking_by_id_with(pool, booking_id).await
}

/// Executor-generic variant so open transactions can read uncommitted writes
/// without acquiring a second pool connection.
pub async fn fetch_booking_by_id_with<'e, E>(
    executor: E,
    booking_id: i64,
) -> Result<Booking, ApiError>
where
    E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
{
    BookingRepository::find_mapped_by_id(executor, booking_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))
}

pub(crate) const GUEST_BLACKLISTED_PREFIX: &str = "guest_blacklisted:";

pub fn guest_blacklisted_error(blacklist_reason: Option<&str>) -> ApiError {
    let clean_reason = blacklist_reason
        .map(Sanitizer::sanitize_notes)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let message = match clean_reason {
        Some(reason) => format!("{GUEST_BLACKLISTED_PREFIX} Guest is blacklisted ({reason})."),
        None => format!("{GUEST_BLACKLISTED_PREFIX} Guest is blacklisted."),
    };
    ApiError::Forbidden(message)
}

/// Convert `ApiError` to an HTTP response, emitting `"code": "guest_blacklisted"`
/// when the error is a DNR/blacklist rejection.
pub fn into_dnr_aware_response(err: ApiError) -> Response {
    if let ApiError::Forbidden(ref msg) = err
        && let Some(stripped) = msg.strip_prefix(GUEST_BLACKLISTED_PREFIX)
    {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": stripped.trim(),
                "code": "guest_blacklisted",
            })),
        )
            .into_response();
    }
    err.into_response()
}

pub(crate) struct DnrOverride {
    pub reason: String,
}

/// Enforce Do-Not-Rent (`guests.is_blacklisted`) inside a booking transaction.
///
/// Rejects blacklisted guests unless `can_override` (`bookings:manage`) is true
/// AND a non-empty sanitized `override_reason` is supplied.
pub(crate) async fn enforce_guest_dnr_tx(
    tx: &mut DbTransaction<'_>,
    guest_id: i64,
    can_override: bool,
    override_reason: Option<&str>,
) -> Result<Option<DnrOverride>, ApiError> {
    let row = sqlx::query(
        "SELECT COALESCE(is_blacklisted, false) AS is_blacklisted, blacklist_reason \
         FROM guests WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(guest_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .ok_or_else(|| ApiError::NotFound("Guest not found".to_string()))?;

    let is_blacklisted: bool = row.try_get("is_blacklisted").unwrap_or(false);
    if !is_blacklisted {
        return Ok(None);
    }

    let blacklist_reason: Option<String> = row.try_get("blacklist_reason").unwrap_or(None);
    let sanitized_override = override_reason
        .map(Sanitizer::sanitize_notes)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if can_override && let Some(reason) = sanitized_override {
        if reason.chars().count() > 500 {
            return Err(ApiError::BadRequest(
                "DNR override reason must be 500 characters or fewer".to_string(),
            ));
        }
        return Ok(Some(DnrOverride { reason }));
    }

    Err(guest_blacklisted_error(blacklist_reason.as_deref()))
}
