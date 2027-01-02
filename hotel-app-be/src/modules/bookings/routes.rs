//! Booking routes
//!
//! Routes for booking CRUD, check-in/out, and history.

use super::handlers;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::require_permission_helper;
use crate::core::rate_limiter::RateLimiters;
use crate::models;
use axum::{
    Router,
    extract::{ConnectInfo, Extension, Path, Query, State},
    http::HeaderMap,
    response::{IntoResponse, Json, Response},
    routing::{delete, get, patch, post, put},
};
use std::net::SocketAddr;

/// Create booking routes
pub fn routes() -> Router<DbPool> {
    Router::new()
        // Static routes MUST come before parameterized routes
        .route("/bookings", get(get_bookings))
        .route("/bookings", post(create_booking))
        .route("/bookings/checkin-advisory", get(guest_checkin_advisory))
        .route("/bookings/stats", get(get_booking_stats))
        .route("/bookings/summary", get(get_booking_board_summary))
        .route("/bookings/new-reservations", get(get_new_reservations))
        .route("/bookings/complimentary", get(get_complimentary_bookings))
        .route("/bookings/book-with-credits", post(book_with_credits))
        .route("/bookings/void", post(void_booking))
        .route("/bookings/group", post(create_group_booking))
        // Complimentary management routes (static paths)
        .route("/complimentary/summary", get(get_complimentary_summary))
        .route(
            "/guests/credits",
            get(get_guests_with_credits).post(add_guest_credits),
        )
        .route(
            "/guests/{guest_id}/credits/{room_type_id}",
            patch(update_guest_credits).delete(delete_guest_credits),
        )
        // Code lookup routes
        .route("/rate-codes", get(get_rate_codes))
        .route("/market-codes", get(get_market_codes))
        // Specific parameterized routes (MUST come before generic /bookings/:id routes)
        .route("/bookings/{id}/reactivate", post(reactivate_booking))
        .route("/bookings/{id}/checkin", post(manual_checkin))
        .route("/bookings/{id}/release", post(release_booking))
        .route(
            "/bookings/{id}/auto-checkin-eligibility",
            get(auto_checkin_eligibility),
        )
        .route("/bookings/{id}/auto-checkin", post(auto_checkin))
        .route("/bookings/{id}/checkin-advisory", get(checkin_advisory))
        .route("/bookings/{id}/timeline", get(get_booking_timeline))
        .route("/bookings/{id}/complimentary", post(mark_complimentary))
        .route("/bookings/{id}/complimentary", patch(update_complimentary))
        .route("/bookings/{id}/complimentary", delete(remove_complimentary))
        .route(
            "/bookings/{id}/convert-credits",
            post(convert_complimentary_to_credits),
        )
        .route("/bookings/{id}/group", get(get_booking_group))
        .route("/bookings/{id}/group/cancel", post(group_cancel_all))
        .route("/bookings/{id}/group/checkin", post(group_checkin_all))
        .route("/bookings/{id}/group/checkout", post(group_checkout_all))
        .route("/bookings/{id}/group/reactivate", post(group_reactivate))
        .route("/bookings/{id}/group/pay", post(group_pay))
        // Generic parameterized routes come AFTER specific ones
        .route("/bookings/{id}", get(get_booking))
        .route("/bookings/{id}", patch(update_booking))
        .route("/bookings/{id}", put(update_booking))
        .route("/bookings/{id}", delete(delete_booking))
}

/// Staff view of the multi-room booking a room belongs to: the group and all
/// of its rooms (cancelled ones included, so staff see the full history).
/// `null` for a booking that isn't part of a group.
async fn get_booking_group(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    axum::extract::Path(booking_id): axum::extract::Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    use crate::modules::booking_groups::repository::BookingGroupRepository;
    let Some(group_id) = crate::modules::bookings::booking_group_id(&pool, booking_id).await?
    else {
        return Ok(Json(serde_json::Value::Null));
    };
    let group = BookingGroupRepository::find_by_id(&pool, group_id).await?;
    let rooms = BookingGroupRepository::members(&pool, group_id).await?;
    let remaining_balance: rust_decimal::Decimal = rooms
        .iter()
        .filter(|r| !matches!(r.status.as_str(), "voided" | "comp_void" | "no_show"))
        .map(|r| r.balance_due)
        .sum();
    Ok(Json(serde_json::json!({
        "group": group,
        "rooms": rooms,
        "remaining_balance": remaining_balance,
    })))
}

/// Staff group actions. Same permission as the per-room void, check-in and
/// checkout routes (`bookings:update`). `{id}` is any room in the group.
async fn group_action(
    pool: DbPool,
    headers: HeaderMap,
    booking_id: i64,
    action: crate::modules::bookings::group_actions::GroupAction,
    reason: Option<String>,
) -> Result<Json<crate::modules::bookings::group_actions::GroupActionResult>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    crate::modules::bookings::group_actions::run_group_action(
        &pool, user_id, booking_id, action, reason,
    )
    .await
    .map(Json)
}

async fn group_cancel_all(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    axum::extract::Path(booking_id): axum::extract::Path<i64>,
    body: Option<Json<crate::modules::bookings::group_actions::GroupActionRequest>>,
) -> Result<Json<crate::modules::bookings::group_actions::GroupActionResult>, ApiError> {
    let reason = body.and_then(|Json(b)| b.reason);
    group_action(
        pool,
        headers,
        booking_id,
        crate::modules::bookings::group_actions::GroupAction::Cancel,
        reason,
    )
    .await
}

async fn group_reactivate(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    axum::extract::Path(booking_id): axum::extract::Path<i64>,
) -> Result<Json<crate::modules::bookings::group_actions::GroupActionResult>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    crate::modules::bookings::group_actions::reactivate_group(&pool, user_id, booking_id)
        .await
        .map(Json)
}

#[derive(serde::Deserialize)]
struct GroupPayRequest {
    payment_method: String,
    transaction_reference: Option<String>,
    notes: Option<String>,
    expected_amount: Option<rust_decimal::Decimal>,
}

/// One desk payment for every unpaid room of the group. `payments:create`,
/// the same permission as recording a payment on a single booking.
async fn group_pay(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    axum::extract::Path(booking_id): axum::extract::Path<i64>,
    Json(body): Json<GroupPayRequest>,
) -> Result<Json<crate::modules::payments::service::GroupPaymentActionResponse>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "payments:create").await?;
    let group_id = crate::modules::bookings::booking_group_id(&pool, booking_id)
        .await?
        .ok_or_else(|| ApiError::BadRequest("Booking is not part of a group".to_string()))?;
    crate::modules::payments::service::record_group_desk_payment_with_expected(
        &pool,
        user_id,
        group_id,
        &body.payment_method,
        body.transaction_reference.as_deref(),
        body.notes.as_deref(),
        body.expected_amount,
    )
    .await
    .map(Json)
}

async fn group_checkin_all(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    axum::extract::Path(booking_id): axum::extract::Path<i64>,
) -> Result<Json<crate::modules::bookings::group_actions::GroupActionResult>, ApiError> {
    group_action(
        pool,
        headers,
        booking_id,
        crate::modules::bookings::group_actions::GroupAction::CheckIn,
        None,
    )
    .await
}

async fn group_checkout_all(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    axum::extract::Path(booking_id): axum::extract::Path<i64>,
) -> Result<Json<crate::modules::bookings::group_actions::GroupActionResult>, ApiError> {
    group_action(
        pool,
        headers,
        booking_id,
        crate::modules::bookings::group_actions::GroupAction::CheckOut,
        None,
    )
    .await
}

async fn get_bookings(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<models::BookingPaginationParams>,
) -> Result<Json<models::PaginatedResponse<Vec<models::BookingWithDetails>>>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::get_bookings_handler(State(pool), query).await
}

#[derive(serde::Deserialize)]
struct CreateBookingPayload {
    #[serde(flatten)]
    input: models::BookingInput,
    #[serde(default)]
    dnr_override_reason: Option<String>,
}

async fn create_booking(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(payload): Json<CreateBookingPayload>,
) -> Response {
    let user_id = match require_permission_helper(&pool, &headers, "bookings:create").await {
        Ok(id) => id,
        Err(e) => return e.into_response(),
    };
    match handlers::create_booking_with_dnr_override_handler(
        pool,
        user_id,
        payload.input,
        payload.dnr_override_reason,
    )
    .await
    {
        Ok(booking) => Json(booking).into_response(),
        Err(e) => super::helpers::into_dnr_aware_response(e),
    }
}

/// Staff multi-room booking: every room plus the group, in one transaction.
async fn create_group_booking(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<super::group_create::GroupBookingInput>,
) -> Result<Json<super::group_create::GroupBookingResponse>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:create").await?;
    super::group_create::create_group_booking_handler(&pool, user_id, input)
        .await
        .map(Json)
}

async fn get_new_reservations(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<super::NewReservationsResponse>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::get_new_reservations_handler(State(pool)).await
}

async fn get_booking_stats(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<models::BookingStats>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::get_booking_stats_handler(State(pool)).await
}

/// Operational figures for the bookings board. Same permission as reading the
/// list it summarises — it exposes no booking this caller could not already
/// page through.
async fn get_booking_board_summary(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<models::BookingBoardSummary>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::get_booking_board_summary_handler(State(pool)).await
}

async fn get_booking(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::BookingWithDetails>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::get_booking_handler(State(pool), Extension(user_id), path).await
}

async fn get_booking_timeline(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<Vec<models::BookingTimelineEntry>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::get_booking_timeline_handler(State(pool), Extension(user_id), path).await
}

async fn update_booking(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(input): Json<models::BookingUpdateInput>,
) -> Result<Json<models::Booking>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::update_booking_handler(State(pool), Extension(user_id), path, Json(input)).await
}

async fn delete_booking(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:delete").await?;
    handlers::delete_booking_handler(State(pool), Extension(user_id), path).await
}

async fn void_booking(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::BookingCancellationRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::void_booking_handler(State(pool), Extension(user_id), Json(input)).await
}

/// Release the room held by an unpaid booking. Same permission as voiding —
/// this is a narrower, reason-required form of the same override, not a wider
/// one, so it must not be reachable by anyone who could not already void.
async fn release_booking(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(input): Json<models::ReleaseBookingRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::release_booking_handler(State(pool), Extension(user_id), path, Json(input)).await
}

#[derive(serde::Deserialize)]
struct CheckInPayload {
    #[serde(default)]
    guest_update: Option<models::GuestUpdateInput>,
    #[serde(default)]
    booking_update: Option<models::BookingUpdateInput>,
    #[serde(default)]
    payment_record: Option<models::CheckInPaymentRecord>,
    #[serde(default)]
    dnr_override_reason: Option<String>,
}

async fn manual_checkin(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    body: Option<Json<Option<CheckInPayload>>>,
) -> Response {
    let user_id = match require_permission_helper(&pool, &headers, "bookings:update").await {
        Ok(id) => id,
        Err(e) => return e.into_response(),
    };
    let (checkin_data, dnr_override_reason) = match body.and_then(|Json(opt)| opt) {
        Some(payload) => {
            let has_checkin_fields = payload.guest_update.is_some()
                || payload.booking_update.is_some()
                || payload.payment_record.is_some();
            let req = has_checkin_fields.then_some(models::CheckInRequest {
                guest_update: payload.guest_update,
                booking_update: payload.booking_update,
                payment_record: payload.payment_record,
            });
            (req, payload.dnr_override_reason)
        }
        None => (None, None),
    };
    match handlers::manual_checkin_with_dnr_override_handler(
        &pool,
        user_id,
        path.0,
        checkin_data,
        dnr_override_reason,
    )
    .await
    {
        Ok(booking) => Json(booking).into_response(),
        Err(e) => super::helpers::into_dnr_aware_response(e),
    }
}

async fn auto_checkin_eligibility(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::GuestEkycStatusSummary>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::auto_checkin_eligibility_handler(State(pool), path).await
}

async fn auto_checkin(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::AutoCheckinResponse>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::auto_checkin_handler(State(pool), Extension(user_id), path).await
}

async fn checkin_advisory(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<crate::modules::bookings::CheckInAdvisory>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::checkin_advisory_handler(State(pool), path).await
}

#[derive(serde::Deserialize)]
struct GuestAdvisoryParams {
    guest_id: i64,
}

async fn guest_checkin_advisory(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Query(params): Query<GuestAdvisoryParams>,
) -> Result<Json<crate::modules::bookings::CheckInAdvisory>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::guest_checkin_advisory_handler(State(pool), params.guest_id).await
}

async fn get_rate_codes(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<crate::modules::settings::models::RateCodesResponse>, ApiError> {
    let user_id = crate::core::middleware::require_any_permission_helper(
        &pool,
        &headers,
        &["bookings:read", "rooms:read"],
    )
    .await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    crate::modules::settings::handlers::get_rate_codes_handler(State(pool)).await
}

async fn get_market_codes(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<crate::modules::settings::models::MarketCodesResponse>, ApiError> {
    let user_id = crate::core::middleware::require_any_permission_helper(
        &pool,
        &headers,
        &["bookings:read", "rooms:read"],
    )
    .await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    crate::modules::settings::handlers::get_market_codes_handler(State(pool)).await
}

async fn mark_complimentary(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(input): Json<models::MarkComplimentaryRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::mark_complimentary_handler(State(pool), Extension(user_id), path, Json(input)).await
}

async fn convert_complimentary_to_credits(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::convert_complimentary_to_credits_handler(State(pool), Extension(user_id), path).await
}

async fn book_with_credits(
    State(pool): State<DbPool>,
    limiters: Option<Extension<RateLimiters>>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(input): Json<models::BookWithCreditsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if let (Some(Extension(limiters)), Some(Extension(ConnectInfo(peer_addr)))) =
        (limiters, connect_info)
    {
        let ip = crate::routes::extract_client_ip(&headers, peer_addr);
        let (allowed, retry_after) = limiters.sensitive.check_with_retry(ip).await;
        if !allowed {
            return Err(ApiError::TooManyRequestsRetryAfter(
                format!("Too many requests. Please try again in {retry_after} seconds."),
                retry_after,
            ));
        }
    }
    let user_id = require_permission_helper(&pool, &headers, "bookings:create").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    handlers::book_with_credits_handler(State(pool), headers, Json(input)).await
}

async fn get_complimentary_bookings(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::BookingWithDetails>>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::get_complimentary_bookings_handler(State(pool)).await
}

async fn get_complimentary_summary(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::get_complimentary_summary_handler(State(pool)).await
}

async fn update_complimentary(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(input): Json<models::UpdateComplimentaryRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::update_complimentary_handler(State(pool), Extension(user_id), path, Json(input)).await
}

async fn remove_complimentary(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::remove_complimentary_handler(State(pool), Extension(user_id), path).await
}

async fn get_guests_with_credits(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_permission_helper(&pool, &headers, "guests:read").await?;
    handlers::get_guests_with_credits_handler(State(pool)).await
}

async fn add_guest_credits(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::AddGuestCreditsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "guests:manage").await?;
    handlers::add_guest_credits_handler(State(pool), Extension(user_id), Json(input)).await
}

async fn update_guest_credits(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<(i64, i64)>,
    Json(input): Json<models::UpdateGuestCreditsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "guests:manage").await?;
    handlers::update_guest_credits_with_actor_handler(
        State(pool),
        Extension(user_id),
        path,
        Json(input),
    )
    .await
}

async fn delete_guest_credits(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<(i64, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "guests:manage").await?;
    handlers::delete_guest_credits_with_actor_handler(State(pool), Extension(user_id), path).await
}

async fn reactivate_booking(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::Booking>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::reactivate_booking_handler(State(pool), Extension(user_id), path).await
}
