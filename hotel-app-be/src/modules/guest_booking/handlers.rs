use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, Extension, Query, State, WebSocketUpgrade},
    http::HeaderMap,
    response::{IntoResponse, Response},
};

use super::availability::{AvailabilityHub, serve_socket};
use super::models::{
    AnonymousBookingRequest, BookingQuoteRequest, BookingSearchQuery, CreateGuestBookingRequest,
    GuestBookingOffer, GuestBookingQuote, GuestBookingVoucherOptions, OnlineInventoryAllocation,
    OnlineInventoryQuery, UpdateOnlineInventoryRequest,
};
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::rate_limiter::RateLimiters;
use crate::modules::guest_portal::service as guest_portal;

fn user_agent(headers: &HeaderMap) -> Option<String> {
    headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
}

async fn require_read_capacity(limiters: &RateLimiters, guest_id: i64) -> Result<(), ApiError> {
    let (allowed, retry_after) = limiters
        .guest_portal_token_read
        .check_with_retry(format!("guest:{guest_id}"))
        .await;
    if allowed {
        Ok(())
    } else {
        Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many portal requests. Please try again in {retry_after} seconds."),
            retry_after,
        ))
    }
}

/// Bound an unauthenticated booking request by origin IP.
///
/// The authenticated endpoints key their budget on the guest id. Anonymous
/// callers have no account and no token, so the IP is the only identity there
/// is to throttle.
async fn require_public_capacity(
    limiter: &crate::core::rate_limiter::RateLimiter,
    ip: std::net::IpAddr,
    what: &str,
) -> Result<(), ApiError> {
    let (allowed, retry_after) = limiter.check_with_retry(ip).await;
    if allowed {
        Ok(())
    } else {
        Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many {what} from this connection. Please try again in {retry_after} seconds."
            ),
            retry_after,
        ))
    }
}

pub async fn search_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Query(query): Query<BookingSearchQuery>,
) -> Result<Json<Vec<GuestBookingOffer>>, ApiError> {
    let guest_id = guest_portal::require_guest_session(&headers, &pool).await?;
    require_read_capacity(&limiters, guest_id).await?;
    Ok(Json(service::search(&pool, Some(guest_id), query).await?))
}

/// `GET /booking/offers` — room types and prices for a stay, no account needed.
///
/// Quoted with no guest, so list prices only: no vouchers and no
/// complimentary-night credits, which belong to an account.
pub async fn public_search_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<BookingSearchQuery>,
) -> Result<Json<Vec<GuestBookingOffer>>, ApiError> {
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    require_public_capacity(&limiters.public_booking_read_ip, ip, "booking searches").await?;
    Ok(Json(service::search(&pool, None, query).await?))
}

/// `GET /booking/room-types` — active room types with photos, no account needed.
///
/// Powers the public site's room gallery; intentionally carries no pricing or
/// availability so it stays a cheap, cacheable read.
pub async fn public_room_types_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<Vec<super::models::PublicRoomType>>, ApiError> {
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    require_public_capacity(&limiters.public_booking_read_ip, ip, "room-type lookups").await?;
    Ok(Json(
        super::repository::GuestBookingRepository::list_public_room_types(&pool).await?,
    ))
}

/// `POST /booking/quote` — price one room type, no account needed.
pub async fn public_quote_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<BookingQuoteRequest>,
) -> Result<Json<GuestBookingQuote>, ApiError> {
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    require_public_capacity(&limiters.public_booking_read_ip, ip, "booking quotes").await?;
    // Discounts belong to an account. Drop anything the caller asked for rather
    // than letting `quote` reject the request: the public page has no way to
    // offer these, so a value here is a crafted body, not a user mistake.
    Ok(Json(
        service::quote(
            &pool,
            None,
            BookingQuoteRequest {
                voucher_id: None,
                complimentary_dates: None,
                ..request
            },
        )
        .await?,
    ))
}

/// `POST /booking/reservations` — create a booking without an account.
pub async fn public_create_booking_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<AvailabilityHub>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<AnonymousBookingRequest>,
) -> Response {
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    if let Err(e) =
        require_public_capacity(&limiters.public_booking_create_ip, ip, "booking attempts").await
    {
        return e.into_response();
    }
    if let Err(e) =
        crate::modules::auth::turnstile::verify_request(&headers, ip, "public_booking_create").await
    {
        return e.into_response();
    }
    match service::create_anonymous(
        &pool,
        &hub,
        request,
        Some(ip.to_string()),
        user_agent(&headers),
    )
    .await
    {
        Ok(confirmation) => Json(confirmation).into_response(),
        Err(e) => crate::modules::bookings::helpers::into_dnr_aware_response(e),
    }
}

pub async fn quote_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Json(request): Json<BookingQuoteRequest>,
) -> Result<Json<GuestBookingQuote>, ApiError> {
    let guest_id = guest_portal::require_guest_session(&headers, &pool).await?;
    require_read_capacity(&limiters, guest_id).await?;
    Ok(Json(service::quote(&pool, Some(guest_id), request).await?))
}

pub async fn quote_with_eligible_vouchers_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Json(request): Json<BookingQuoteRequest>,
) -> Result<Json<GuestBookingVoucherOptions>, ApiError> {
    let guest_id = guest_portal::require_guest_session(&headers, &pool).await?;
    require_read_capacity(&limiters, guest_id).await?;
    Ok(Json(
        service::quote_with_eligible_vouchers(&pool, guest_id, request).await?,
    ))
}

pub async fn list_online_inventory_handler(
    State(pool): State<DbPool>,
    Query(query): Query<OnlineInventoryQuery>,
) -> Result<Json<Vec<OnlineInventoryAllocation>>, ApiError> {
    Ok(Json(service::list_online_inventory(&pool, query).await?))
}

pub async fn update_online_inventory_handler(
    State(pool): State<DbPool>,
    Extension(actor_id): Extension<i64>,
    Extension(hub): Extension<AvailabilityHub>,
    axum::extract::Path((room_type_id, stay_date)): axum::extract::Path<(i64, String)>,
    Json(request): Json<UpdateOnlineInventoryRequest>,
) -> Result<Json<OnlineInventoryAllocation>, ApiError> {
    let allocation =
        service::update_online_inventory(&pool, room_type_id, &stay_date, request, actor_id)
            .await?;
    hub.publish(super::availability::AvailabilityEvent {
        event_id: uuid::Uuid::new_v4().to_string(),
        event_type: "availability_changed",
        reason: "online_inventory_changed",
        room_type_id: Some(room_type_id),
        check_in_date: Some(allocation.stay_date),
        check_out_date: Some(
            allocation
                .stay_date
                .succ_opt()
                .ok_or_else(|| ApiError::BadRequest("Invalid stay date".to_string()))?,
        ),
        remaining_rooms: Some(allocation.online_available_rooms),
    });
    Ok(Json(allocation))
}

/// One availability event per affected room type spanning its changed dates —
/// subscribers refresh a range, so a contiguous span over-notifies slightly but
/// never misses a date.
pub async fn bulk_update_online_inventory_handler(
    State(pool): State<DbPool>,
    Extension(actor_id): Extension<i64>,
    Extension(hub): Extension<AvailabilityHub>,
    Json(request): Json<super::models::BulkUpdateOnlineInventoryRequest>,
) -> Result<Json<Vec<super::models::OnlineInventoryAllocation>>, ApiError> {
    let outcome = service::bulk_update_online_inventory(&pool, request, actor_id).await?;
    for span in &outcome.spans {
        hub.publish(super::availability::AvailabilityEvent {
            event_id: uuid::Uuid::new_v4().to_string(),
            event_type: "availability_changed",
            reason: "online_inventory_changed",
            room_type_id: Some(span.room_type_id),
            check_in_date: Some(span.first_date),
            check_out_date: span.last_date.succ_opt(),
            remaining_rooms: None,
        });
    }
    Ok(Json(outcome.allocations))
}

pub async fn create_booking_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<AvailabilityHub>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<CreateGuestBookingRequest>,
) -> Response {
    let guest_id = match guest_portal::require_guest_session(&headers, &pool).await {
        Ok(id) => id,
        Err(e) => return e.into_response(),
    };
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    let (ip_allowed, ip_retry_after) = limiters
        .guest_portal_booking_create_ip
        .check_with_retry(ip)
        .await;
    if !ip_allowed {
        return ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many booking attempts from this connection. Please try again in {ip_retry_after} seconds."
            ),
            ip_retry_after,
        )
        .into_response();
    }
    let (allowed, retry_after) = limiters
        .guest_portal_booking_create
        .check_with_retry(format!("guest:{guest_id}"))
        .await;
    if !allowed {
        return ApiError::TooManyRequestsRetryAfter(
            format!("Too many booking attempts. Please try again in {retry_after} seconds."),
            retry_after,
        )
        .into_response();
    }
    match service::create(
        &pool,
        &hub,
        guest_id,
        request,
        Some(ip.to_string()),
        user_agent(&headers),
    )
    .await
    {
        Ok(confirmation) => Json(confirmation).into_response(),
        Err(e) => crate::modules::bookings::helpers::into_dnr_aware_response(e),
    }
}

fn websocket_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .split(',')
                .map(str::trim)
                .find(|protocol| *protocol != "hotel-guest-availability" && !protocol.is_empty())
        })
}

pub async fn availability_socket_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<AvailabilityHub>,
    Extension(limiters): Extension<RateLimiters>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    crate::core::middleware::validate_request_origin(&headers)?;
    crate::modules::realtime::hub::check_ws_ip_rate_limit(
        Some(&limiters),
        &headers,
        connect_info.map(|Extension(ConnectInfo(addr))| addr),
    )
    .await?;
    let token = websocket_token(&headers)
        .ok_or_else(|| ApiError::Unauthorized("Missing guest session token".to_string()))?;
    let guest_id = guest_portal::require_guest_session_token(token, &pool).await?;
    require_read_capacity(&limiters, guest_id).await?;
    let ws_guard = crate::modules::realtime::hub::try_acquire_ws_slot(
        crate::modules::realtime::hub::WS_SCOPE_GUEST,
        guest_id,
    )?;
    let session_token = token.to_string();
    Ok(websocket
        .max_message_size(crate::modules::realtime::hub::WS_MAX_MESSAGE_BYTES)
        .max_frame_size(crate::modules::realtime::hub::WS_MAX_FRAME_BYTES)
        .protocols(["hotel-guest-availability"])
        .on_upgrade(move |socket| async move {
            let _guard = ws_guard;
            serve_socket(socket, hub, pool, session_token).await;
        }))
}

// ------------------------------------------------------- multi-room carts

use super::group::{
    AnonymousGroupBookingRequest, GroupBookingConfirmation, GroupQuote, GroupQuoteRequest,
    GuestGroupBookingRequest,
};

/// `POST /booking/group-quote` — price a multi-room cart, no account needed.
pub async fn public_group_quote_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<GroupQuoteRequest>,
) -> Result<Json<GroupQuote>, ApiError> {
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    require_public_capacity(&limiters.public_booking_read_ip, ip, "booking quotes").await?;
    Ok(Json(
        super::group::quote_group(&pool, None, &request).await?,
    ))
}

/// `POST /booking/group-reservations` — book several rooms without an account.
pub async fn public_create_group_booking_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<AvailabilityHub>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<AnonymousGroupBookingRequest>,
) -> Response {
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    if let Err(e) =
        require_public_capacity(&limiters.public_booking_create_ip, ip, "booking attempts").await
    {
        return e.into_response();
    }
    if let Err(e) =
        crate::modules::auth::turnstile::verify_request(&headers, ip, "public_booking_create").await
    {
        return e.into_response();
    }
    match super::group::create_anonymous(
        &pool,
        &hub,
        request,
        Some(ip.to_string()),
        user_agent(&headers),
    )
    .await
    {
        Ok(confirmation) => Json(confirmation).into_response(),
        Err(e) => crate::modules::bookings::helpers::into_dnr_aware_response(e),
    }
}

/// `POST /guest-portal/me/booking-group-quote` — signed-in cart quote.
pub async fn group_quote_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Json(request): Json<GroupQuoteRequest>,
) -> Result<Json<GroupQuote>, ApiError> {
    let guest_id = guest_portal::require_guest_session(&headers, &pool).await?;
    require_read_capacity(&limiters, guest_id).await?;
    // The profile decides tourism tax for a signed-in guest.
    let request = GroupQuoteRequest {
        tourism_type: None,
        ..request
    };
    Ok(Json(
        super::group::quote_group(&pool, Some(guest_id), &request).await?,
    ))
}

/// `POST /guest-portal/me/booking-groups` — signed-in multi-room checkout.
pub async fn create_group_booking_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<AvailabilityHub>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<GuestGroupBookingRequest>,
) -> Response {
    let guest_id = match guest_portal::require_guest_session(&headers, &pool).await {
        Ok(id) => id,
        Err(e) => return e.into_response(),
    };
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    let (ip_allowed, ip_retry_after) = limiters
        .guest_portal_booking_create_ip
        .check_with_retry(ip)
        .await;
    if !ip_allowed {
        return ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many booking attempts from this connection. Please try again in {ip_retry_after} seconds."
            ),
            ip_retry_after,
        )
        .into_response();
    }
    let (allowed, retry_after) = limiters
        .guest_portal_booking_create
        .check_with_retry(format!("guest:{guest_id}"))
        .await;
    if !allowed {
        return ApiError::TooManyRequestsRetryAfter(
            format!("Too many booking attempts. Please try again in {retry_after} seconds."),
            retry_after,
        )
        .into_response();
    }
    match super::group::create_for_guest(
        &pool,
        &hub,
        guest_id,
        request,
        Some(ip.to_string()),
        user_agent(&headers),
    )
    .await
    {
        Ok(confirmation) => Json(confirmation).into_response(),
        Err(e) => crate::modules::bookings::helpers::into_dnr_aware_response(e),
    }
}

/// `POST /guest-portal/me/booking-groups/{id}/rooms` — add one room to the
/// guest's own multi-room booking (unpaid, list price, no voucher share).
pub async fn add_group_room_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<AvailabilityHub>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    axum::extract::Path(group_id): axum::extract::Path<i64>,
    Json(request): Json<super::group::AddGroupRoomRequest>,
) -> Result<Json<GroupBookingConfirmation>, ApiError> {
    let guest_id = guest_portal::require_guest_session(&headers, &pool).await?;
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    let (ip_allowed, ip_retry_after) = limiters
        .guest_portal_booking_create_ip
        .check_with_retry(ip)
        .await;
    if !ip_allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many booking attempts from this connection. Please try again in {ip_retry_after} seconds."
            ),
            ip_retry_after,
        ));
    }
    let (allowed, retry_after) = limiters
        .guest_portal_booking_create
        .check_with_retry(format!("guest:{guest_id}"))
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many booking attempts. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    Ok(Json(
        super::group::add_room_for_guest(
            &pool,
            &hub,
            guest_id,
            group_id,
            request,
            Some(ip.to_string()),
            user_agent(&headers),
        )
        .await?,
    ))
}

/// `GET /guest-portal/me/booking-groups/{id}` — one of the guest's own groups.
pub async fn get_group_booking_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    axum::extract::Path(group_id): axum::extract::Path<i64>,
) -> Result<Json<GroupBookingConfirmation>, ApiError> {
    let guest_id = guest_portal::require_guest_session(&headers, &pool).await?;
    require_read_capacity(&limiters, guest_id).await?;
    Ok(Json(
        super::group::get_for_guest(&pool, guest_id, group_id).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn websocket_token_comes_from_subprotocol_header() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::SEC_WEBSOCKET_PROTOCOL,
            HeaderValue::from_static("hotel-guest-availability, abc123"),
        );
        assert_eq!(websocket_token(&headers), Some("abc123"));
    }
}
