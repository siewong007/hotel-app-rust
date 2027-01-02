//! Guest portal routes
//!
//! Guest self-service routes.

use super::handlers;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::rate_limiter::RateLimiters;
use crate::models;
use crate::routes::extract_client_ip;
use axum::{
    Router,
    extract::DefaultBodyLimit,
    extract::{ConnectInfo, Extension, Multipart, Path, State},
    http::HeaderMap,
    response::Json,
    routing::{get, patch, post},
};
use std::net::SocketAddr;

/// Body cap for the portal's multipart upload routes (payment receipt proofs
/// and eKYC identity documents). A phone photo of a passport routinely exceeds
/// axum's 2MB default, which would reject the request before any handler runs.
///
/// Applied per-route rather than to the whole router on purpose: a router-wide
/// layer would also raise the ceiling on the unauthenticated, token-gated
/// `/guest-portal/pre-checkin/{token}` route, widening a DoS surface for no
/// benefit. (A router-wide `.layer()` call placed before the `.route()` calls —
/// as this file previously had — silently applies to nothing, because axum maps
/// the layer over the routes already registered at that point.)
const UPLOAD_BODY_LIMIT: usize = 10 * 1024 * 1024;

/// Create guest portal routes.
///
/// The pre-check-in routes are unauthenticated (path-token gated). Guest portal
/// sessions are created only after normal account authentication; the `/me/*`
/// routes require a valid guest bearer session.
pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/guest-portal/verify", post(verify_booking))
        .route("/guest-portal/booking", get(get_booking_header))
        .route("/guest-portal/booking/{token}", get(get_booking))
        .route("/guest-portal/pre-checkin", post(submit_precheckin_header))
        .route("/guest-portal/pre-checkin/{token}", post(submit_precheckin))
        .route("/guest-portal/auto-checkin", post(auto_checkin_header))
        .route("/guest-portal/auto-checkin/{token}", post(auto_checkin))
        .route("/guest-portal/claim-account", post(claim_account))
        .route("/guest-portal/session", post(create_session))
        .route("/guest-portal/logout", post(handlers::logout))
        .route("/guest-portal/me", get(handlers::get_me))
        .route(
            "/guest-portal/me/profile",
            patch(handlers::update_my_profile),
        )
        .route(
            "/guest-portal/me/bookings",
            get(handlers::get_my_bookings)
                .post(crate::modules::guest_booking::handlers::create_booking_handler),
        )
        .route(
            "/guest-portal/me/bookings/{id}/cancel",
            post(handlers::cancel_my_booking),
        )
        .route(
            "/guest-portal/me/bookings/{booking_id}/review",
            post(handlers::submit_my_booking_review),
        )
        .route(
            "/guest-portal/me/bookings/{booking_id}/invoice.pdf",
            get(handlers::get_my_booking_invoice_pdf),
        )
        .route(
            "/guest-portal/me/bookings/{booking_id}/requests",
            patch(handlers::update_my_booking_requests),
        )
        .route(
            "/guest-portal/me/booking-groups/{id}/cancel",
            post(handlers::cancel_my_booking_group),
        )
        .route(
            "/guest-portal/me/transactions",
            get(handlers::get_my_transactions),
        )
        .route(
            "/guest-portal/me/membership",
            get(handlers::get_my_membership),
        )
        .route("/guest-portal/me/benefits", get(handlers::get_my_benefits))
        .route("/guest-portal/me/credits", get(handlers::get_my_credits))
        // Payment configuration (PayPal client id + bank details). Requires a
        // booking access token or a guest portal session so bank account
        // numbers are not a fully public scrape target.
        .route("/guest-portal/payment-config", get(payment_config))
        // Session-authenticated guest payments.
        .route(
            "/guest-portal/me/payments/bank-transfer",
            post(handlers::session_bank_transfer),
        )
        .route(
            "/guest-portal/me/payments/{payment_id}/receipt",
            post(handlers::session_upload_payment_receipt)
                .layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT)),
        )
        // Self-service identity verification (eKYC) for the signed-in guest.
        .route(
            "/guest-portal/me/ekyc",
            get(crate::modules::ekyc::portal::get_status_handler),
        )
        .route(
            "/guest-portal/me/ekyc/documents",
            post(crate::modules::ekyc::portal::upload_document_handler)
                .layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/guest-portal/me/ekyc/submit",
            post(crate::modules::ekyc::portal::submit_handler),
        )
        .route(
            "/guest-portal/me/payments/paypal/create-order",
            post(handlers::session_paypal_create_order),
        )
        .route(
            "/guest-portal/me/payments/paypal/capture",
            post(handlers::session_paypal_capture),
        )
        // Unauthenticated token-based guest payments (rate limited per token).
        // Header-only paths first so the token never has to appear in the URL.
        .route(
            "/guest-portal/booking/payments/bank-transfer",
            post(token_bank_transfer_header),
        )
        .route(
            "/guest-portal/booking/payments/{payment_id}/receipt",
            post(token_upload_payment_receipt_header)
                .layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/guest-portal/booking/payments/paypal/create-order",
            post(token_paypal_create_order_header),
        )
        .route(
            "/guest-portal/booking/payments/paypal/capture",
            post(token_paypal_capture_header),
        )
        .route(
            "/guest-portal/booking/{token}/payments/bank-transfer",
            post(token_bank_transfer),
        )
        .route(
            "/guest-portal/booking/group-payments/bank-transfer",
            post(token_group_bank_transfer_header),
        )
        .route(
            "/guest-portal/me/booking-groups/{id}/payments/bank-transfer",
            post(handlers::session_group_bank_transfer),
        )
        .route(
            "/guest-portal/booking/group-payments/paypal/create-order",
            post(token_group_paypal_create_order_header),
        )
        .route(
            "/guest-portal/booking/group-payments/paypal/capture",
            post(token_group_paypal_capture_header),
        )
        .route(
            "/guest-portal/me/booking-groups/{id}/payments/paypal/create-order",
            post(handlers::session_group_paypal_create_order),
        )
        .route(
            "/guest-portal/me/booking-groups/{id}/payments/paypal/capture",
            post(handlers::session_group_paypal_capture),
        )
        .route(
            "/guest-portal/booking/{token}/payments/{payment_id}/receipt",
            post(token_upload_payment_receipt).layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/guest-portal/booking/{token}/payments/paypal/create-order",
            post(token_paypal_create_order),
        )
        .route(
            "/guest-portal/booking/{token}/payments/paypal/capture",
            post(token_paypal_capture),
        )
}

/// Allow up to 100 payment-write requests per booking link in 10 minutes,
/// returning a `429` with `Retry-After` when exceeded. Payment traffic uses a
/// dedicated limit so it does not consume the stricter pre-check-in budget.
async fn check_token_payment_rate_limit(
    limiters: &RateLimiters,
    token: &str,
) -> Result<(), ApiError> {
    let (allowed, retry_after) = limiters
        .guest_portal_token_payment
        .check_with_retry(token.to_string())
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many payment attempts for this booking. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        ));
    }
    Ok(())
}

async fn require_payment_booking_token(
    limiters: &RateLimiters,
    headers: &HeaderMap,
    peer_addr: SocketAddr,
    path_token: Option<&str>,
) -> Result<String, ApiError> {
    let token = resolve_booking_access_token(headers, path_token)?;
    let ip = extract_client_ip(headers, peer_addr);
    let (allowed, retry_after) = limiters.guest_portal_token_ip.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    check_token_payment_rate_limit(limiters, &token).await?;
    Ok(token)
}

async fn token_group_bank_transfer_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Json<models::TokenPaymentRequest>,
) -> Result<Json<crate::modules::payments::service::GroupPaymentActionResponse>, ApiError> {
    let token = require_payment_booking_token(&limiters, &headers, peer_addr, None).await?;
    handlers::token_group_bank_transfer(
        State(pool),
        ConnectInfo(peer_addr),
        headers,
        Path(token),
        body,
    )
    .await
}

async fn token_bank_transfer_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Json<models::TokenPaymentRequest>,
) -> Result<Json<models::PaymentActionResponse>, ApiError> {
    let token = require_payment_booking_token(&limiters, &headers, peer_addr, None).await?;
    handlers::token_bank_transfer(
        State(pool),
        ConnectInfo(peer_addr),
        headers,
        Path(token),
        body,
    )
    .await
}

async fn token_bank_transfer(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    path: Path<String>,
    body: Json<models::TokenPaymentRequest>,
) -> Result<Json<models::PaymentActionResponse>, ApiError> {
    let token =
        require_payment_booking_token(&limiters, &headers, peer_addr, Some(&path.0)).await?;
    handlers::token_bank_transfer(
        State(pool),
        ConnectInfo(peer_addr),
        headers,
        Path(token),
        body,
    )
    .await
}

async fn token_upload_payment_receipt_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(payment_id): Path<i64>,
    multipart: Multipart,
) -> Result<Json<serde_json::Value>, ApiError> {
    let token = require_payment_booking_token(&limiters, &headers, peer_addr, None).await?;
    handlers::token_upload_payment_receipt(State(pool), Path((token, payment_id)), multipart).await
}

async fn token_upload_payment_receipt(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path((path_token, payment_id)): Path<(String, i64)>,
    multipart: Multipart,
) -> Result<Json<serde_json::Value>, ApiError> {
    let token =
        require_payment_booking_token(&limiters, &headers, peer_addr, Some(&path_token)).await?;
    handlers::token_upload_payment_receipt(State(pool), Path((token, payment_id)), multipart).await
}

async fn token_paypal_create_order_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Json<models::TokenPaymentRequest>,
) -> Result<Json<models::PaypalCreateOrderResponse>, ApiError> {
    let token = require_payment_booking_token(&limiters, &headers, peer_addr, None).await?;
    handlers::token_paypal_create_order(
        State(pool),
        ConnectInfo(peer_addr),
        headers,
        Path(token),
        body,
    )
    .await
}

async fn token_paypal_create_order(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    path: Path<String>,
    body: Json<models::TokenPaymentRequest>,
) -> Result<Json<models::PaypalCreateOrderResponse>, ApiError> {
    let token =
        require_payment_booking_token(&limiters, &headers, peer_addr, Some(&path.0)).await?;
    handlers::token_paypal_create_order(
        State(pool),
        ConnectInfo(peer_addr),
        headers,
        Path(token),
        body,
    )
    .await
}

async fn token_paypal_capture_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Json<models::PaypalCaptureRequest>,
) -> Result<Json<models::PaymentActionResponse>, ApiError> {
    let token = require_payment_booking_token(&limiters, &headers, peer_addr, None).await?;
    handlers::token_paypal_capture(State(pool), Path(token), body).await
}

async fn token_paypal_capture(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    path: Path<String>,
    body: Json<models::PaypalCaptureRequest>,
) -> Result<Json<models::PaymentActionResponse>, ApiError> {
    let token =
        require_payment_booking_token(&limiters, &headers, peer_addr, Some(&path.0)).await?;
    handlers::token_paypal_capture(State(pool), Path(token), body).await
}

/// Header-only: this body carries a password, so the token is never taken from
/// the URL (access logs, browser history, Referer).
///
/// Carries the registration IP budget on top of the token-gated write budget.
/// The per-token limit alone bounds repeats against ONE booking; an attacker
/// working through many leaked or guessed links would otherwise mint accounts
/// at the token budget times the number of links, and this endpoint creates
/// real `users` rows exactly as `/auth/register` does.
async fn claim_account(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<models::GuestPortalClaimAccountRequest>,
) -> Result<Json<models::GuestPortalClaimAccountResponse>, ApiError> {
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.register.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many registration attempts. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    crate::modules::auth::turnstile::verify_request(&headers, ip, "claim_account").await?;

    let token = require_booking_token_for_write(
        &limiters,
        &headers,
        peer_addr,
        None,
        "Too many account attempts for this booking. Please try again in",
    )
    .await?;
    let consent_context =
        crate::modules::consent::service::ConsentContext::from_request(&headers, peer_addr);
    handlers::claim_account(State(pool), token, consent_context, Json(input)).await
}

async fn create_session(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<models::GuestPortalLoginResponse>, ApiError> {
    let claims = crate::core::middleware::extract_claims(&headers).await?;
    let user_id = crate::core::middleware::extract_user_id(&claims)?;
    let refresh_session_id = claims
        .sid
        .as_deref()
        .and_then(|s| uuid::Uuid::parse_str(s).ok());
    let ip = extract_client_ip(&headers, peer_addr);
    let (ip_allowed, ip_retry_after) = limiters.guest_portal_token_ip.check_with_retry(ip).await;
    if !ip_allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many portal login attempts from this connection. Please try again in {ip_retry_after} seconds."
            ),
            ip_retry_after,
        ));
    }
    let (user_allowed, user_retry_after) = limiters
        .guest_portal_token_read
        .check_with_retry(format!("guest_session_create:{user_id}"))
        .await;
    if !user_allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many portal session creations. Please try again in {user_retry_after} seconds."
            ),
            user_retry_after,
        ));
    }
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let response = super::service::create_authenticated_guest_portal_session_for_session(
        &pool,
        user_id,
        refresh_session_id,
        Some(ip.to_string()),
        user_agent,
    )
    .await?;
    Ok(Json(response))
}

async fn payment_config(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<models::GuestPaymentConfig>, ApiError> {
    match payment_config_credential(&headers)? {
        PaymentConfigCredential::BookingAccessToken(token) => {
            require_booking_token_for_read(&limiters, &headers, peer_addr, Some(&token)).await?;
            super::service::get_booking_by_token(&pool, &token).await?;
        }
        PaymentConfigCredential::GuestSession => {
            super::service::require_guest_session_for_read(&headers, &pool, &limiters).await?;
        }
    }
    handlers::get_payment_config().await
}

async fn verify_booking(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<models::GuestPortalVerifyRequest>,
) -> Result<Json<models::GuestPortalVerifyResponse>, ApiError> {
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.guest_portal_verify.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many guest portal verification attempts. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        ));
    }

    // booking_number is varchar(50); anything longer is garbage that could
    // never match, so bound the limiter key before it allocates an entry.
    if input.booking_number.len() > 50 {
        return Err(ApiError::BadRequest("Invalid booking number.".to_string()));
    }
    let booking_key = input.booking_number.trim().to_ascii_uppercase();
    let booking_key = if booking_key.is_empty() {
        "<empty>".to_string()
    } else {
        booking_key
    };
    let (allowed, retry_after) = limiters
        .guest_portal_booking
        .check_with_retry(booking_key)
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many attempts for this booking. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        ));
    }

    crate::modules::auth::turnstile::verify_request(&headers, ip, "guest_portal_verify").await?;

    handlers::verify_guest_booking(State(pool), Json(input)).await
}

/// Shape-check an unauthenticated portal path token BEFORE it reaches the
/// keyed rate limiter. Portal tokens are 64-char hex (`generate_portal_token`),
/// so anything longer than 128 chars or containing non-hex characters can
/// never match a real booking — but left unchecked, each distinct value would
/// allocate a keyed-limiter entry (up to hyper's ~400KB per header) and live
/// for the full window, making the limiter map itself the DoS target.
fn ensure_plausible_portal_token(token: &str) -> Result<(), ApiError> {
    let plausible = !token.is_empty()
        && token.len() <= 128
        && token.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    if plausible {
        Ok(())
    } else {
        Err(ApiError::BadRequest(
            "This booking link is invalid.".to_string(),
        ))
    }
}

/// Header the web client uses so the booking token never appears in the URL
/// (Caddy/Cloudflare access logs, browser history, Referer). Path tokens stay
/// accepted so already-issued pre-check-in links keep working.
const BOOKING_ACCESS_TOKEN_HEADER: &str = "x-booking-access-token";

#[derive(Debug, PartialEq, Eq)]
enum PaymentConfigCredential {
    BookingAccessToken(String),
    GuestSession,
}

fn payment_config_credential(headers: &HeaderMap) -> Result<PaymentConfigCredential, ApiError> {
    let has_booking_header = headers.get(BOOKING_ACCESS_TOKEN_HEADER).is_some();
    if has_booking_header {
        return Ok(PaymentConfigCredential::BookingAccessToken(
            resolve_booking_access_token(headers, None)?,
        ));
    }
    let has_bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .is_some_and(|token| !token.is_empty());
    if has_bearer {
        return Ok(PaymentConfigCredential::GuestSession);
    }
    Err(ApiError::Unauthorized(
        "Sign in or open your booking to view payment details.".to_string(),
    ))
}

fn resolve_booking_access_token(
    headers: &HeaderMap,
    path_token: Option<&str>,
) -> Result<String, ApiError> {
    let from_header = headers
        .get(BOOKING_ACCESS_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_string);
    let from_path = path_token
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_string);
    let token = match (from_header, from_path) {
        (Some(token), _) => token,
        (None, Some(token)) => token,
        (None, None) => {
            return Err(ApiError::Unauthorized(
                "Missing booking access token".to_string(),
            ));
        }
    };
    ensure_plausible_portal_token(&token)?;
    Ok(token)
}

async fn require_booking_token_for_read(
    limiters: &RateLimiters,
    headers: &HeaderMap,
    peer_addr: SocketAddr,
    path_token: Option<&str>,
) -> Result<String, ApiError> {
    let token = resolve_booking_access_token(headers, path_token)?;
    let ip = extract_client_ip(headers, peer_addr);
    let (allowed, retry_after) = limiters.guest_portal_token_ip.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    let (allowed, retry_after) = limiters
        .guest_portal_token_read
        .check_with_retry(token.clone())
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many requests for this booking link. Please try again in {retry_after} seconds.",
            ),
            retry_after,
        ));
    }
    Ok(token)
}

async fn require_booking_token_for_write(
    limiters: &RateLimiters,
    headers: &HeaderMap,
    peer_addr: SocketAddr,
    path_token: Option<&str>,
    retry_message: &str,
) -> Result<String, ApiError> {
    let token = resolve_booking_access_token(headers, path_token)?;
    let ip = extract_client_ip(headers, peer_addr);
    let (allowed, retry_after) = limiters.guest_portal_token_ip.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    let (allowed, retry_after) = limiters
        .guest_portal_token
        .check_with_retry(token.clone())
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("{retry_message} {retry_after} seconds."),
            retry_after,
        ));
    }
    Ok(token)
}

async fn get_booking_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<models::GuestPortalBookingResponse>, ApiError> {
    let token = require_booking_token_for_read(&limiters, &headers, peer_addr, None).await?;
    handlers::get_booking_by_token(State(pool), Path(token)).await
}

async fn get_booking(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    path: Path<String>,
) -> Result<Json<models::GuestPortalBookingResponse>, ApiError> {
    let token =
        require_booking_token_for_read(&limiters, &headers, peer_addr, Some(&path.0)).await?;
    handlers::get_booking_by_token(State(pool), Path(token)).await
}

async fn submit_precheckin_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(input): Json<models::PreCheckInUpdateRequest>,
) -> Result<Json<models::GuestPortalBookingResponse>, ApiError> {
    let token = require_booking_token_for_write(
        &limiters,
        &headers,
        peer_addr,
        None,
        "Too many pre-check-in attempts for this booking. Please try again in",
    )
    .await?;
    handlers::submit_precheckin_update(State(pool), Path(token), Json(input)).await
}

async fn submit_precheckin(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    path: Path<String>,
    Json(input): Json<models::PreCheckInUpdateRequest>,
) -> Result<Json<models::GuestPortalBookingResponse>, ApiError> {
    let token = require_booking_token_for_write(
        &limiters,
        &headers,
        peer_addr,
        Some(&path.0),
        "Too many pre-check-in attempts for this booking. Please try again in",
    )
    .await?;
    handlers::submit_precheckin_update(State(pool), Path(token), Json(input)).await
}

async fn auto_checkin_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<models::AutoCheckinResponse>, ApiError> {
    let token = require_booking_token_for_write(
        &limiters,
        &headers,
        peer_addr,
        None,
        "Too many check-in attempts for this booking. Please try again in",
    )
    .await?;
    handlers::auto_checkin_by_token(State(pool), Path(token)).await
}

async fn auto_checkin(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    path: Path<String>,
) -> Result<Json<models::AutoCheckinResponse>, ApiError> {
    let token = require_booking_token_for_write(
        &limiters,
        &headers,
        peer_addr,
        Some(&path.0),
        "Too many check-in attempts for this booking. Please try again in",
    )
    .await?;
    handlers::auto_checkin_by_token(State(pool), Path(token)).await
}

async fn token_group_paypal_create_order_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Json<models::TokenPaymentRequest>,
) -> Result<Json<models::PaypalCreateOrderResponse>, ApiError> {
    let token = require_payment_booking_token(&limiters, &headers, peer_addr, None).await?;
    handlers::token_group_paypal_create_order(
        State(pool),
        ConnectInfo(peer_addr),
        headers,
        Path(token),
        body,
    )
    .await
}

async fn token_group_paypal_capture_header(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Json<models::PaypalCaptureRequest>,
) -> Result<Json<models::PaymentActionResponse>, ApiError> {
    let token = require_payment_booking_token(&limiters, &headers, peer_addr, None).await?;
    handlers::token_group_paypal_capture(State(pool), Path(token), body).await
}

#[cfg(test)]
mod portal_token_shape_tests {
    use super::ensure_plausible_portal_token;

    #[test]
    fn accepts_minted_hex_token() {
        let token = "a".repeat(64);
        assert!(ensure_plausible_portal_token(&token).is_ok());
        // uuid-shaped legacy tokens stay plausible too.
        assert!(ensure_plausible_portal_token("3f2b-4c1d-9e8f-0a1b").is_ok());
    }

    #[test]
    fn rejects_empty_oversized_and_non_hex_tokens() {
        assert!(ensure_plausible_portal_token("").is_err());
        assert!(ensure_plausible_portal_token(&"a".repeat(129)).is_err());
        assert!(ensure_plausible_portal_token("../../etc/passwd").is_err());
        // A ~400KB header of garbage must be rejected, never reach a limiter.
        assert!(ensure_plausible_portal_token(&"x".repeat(400_000)).is_err());
        // Stored hashes are `sha256:<hex>`. The colon must never be treated as
        // a plausible URL token, or a database dump could be replayed.
        assert!(ensure_plausible_portal_token(&format!("sha256:{}", "a".repeat(64))).is_err());
    }

    fn headers_with_booking_token(token: &str) -> axum::http::HeaderMap {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            super::BOOKING_ACCESS_TOKEN_HEADER,
            token.parse().expect("test token is a valid header value"),
        );
        headers
    }

    #[test]
    fn prefers_the_booking_access_token_header_over_a_path_segment() {
        let token = "a".repeat(64);
        let resolved = super::resolve_booking_access_token(
            &headers_with_booking_token(&token),
            Some("b".repeat(64).as_str()),
        )
        .expect("header token must be accepted");
        assert_eq!(resolved, token);
    }

    #[test]
    fn falls_back_to_a_path_token_when_the_header_is_absent() {
        let token = "c".repeat(64);
        let resolved =
            super::resolve_booking_access_token(&axum::http::HeaderMap::new(), Some(&token))
                .expect("path token remains valid for old clients");
        assert_eq!(resolved, token);
    }

    #[test]
    fn rejects_a_request_with_neither_header_nor_path_token() {
        assert!(super::resolve_booking_access_token(&axum::http::HeaderMap::new(), None).is_err());
    }

    #[test]
    fn payment_config_accepts_a_booking_access_token_header() {
        let token = "d".repeat(64);
        let credential = super::payment_config_credential(&headers_with_booking_token(&token))
            .expect("booking header must authorize payment-config");
        assert_eq!(
            credential,
            super::PaymentConfigCredential::BookingAccessToken(token)
        );
    }

    #[test]
    fn payment_config_accepts_a_guest_session_bearer() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            "Bearer guest-session-token".parse().unwrap(),
        );
        let credential = super::payment_config_credential(&headers)
            .expect("guest session must authorize payment-config");
        assert_eq!(credential, super::PaymentConfigCredential::GuestSession);
    }

    #[test]
    fn payment_config_rejects_an_unauthenticated_caller() {
        assert!(super::payment_config_credential(&axum::http::HeaderMap::new()).is_err());
    }

    #[test]
    fn payment_config_prefers_the_booking_header_over_a_session_bearer() {
        let token = "e".repeat(64);
        let mut headers = headers_with_booking_token(&token);
        headers.insert(
            axum::http::header::AUTHORIZATION,
            "Bearer guest-session-token".parse().unwrap(),
        );
        let credential = super::payment_config_credential(&headers).expect("header present");
        assert_eq!(
            credential,
            super::PaymentConfigCredential::BookingAccessToken(token)
        );
    }
}
