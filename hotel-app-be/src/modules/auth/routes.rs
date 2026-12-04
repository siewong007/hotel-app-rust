//! Authentication routes (login, registration, email verification).
//!
//! 2FA routes are in `routes::two_factor`, passkey routes in `routes::passkey`.

use super::handlers;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::require_auth;
use crate::core::rate_limiter::RateLimiters;
use crate::models;
use crate::routes::extract_client_ip;
use axum::{
    Router,
    extract::{ConnectInfo, Extension, State},
    http::HeaderMap,
    response::Json,
    routing::{get, post},
};
use axum_extra::extract::cookie::CookieJar;
use std::net::SocketAddr;

use super::handlers::REFRESH_COOKIE;

/// Extracts the refresh token from the `HttpOnly` cookie and wraps it in a
/// `RefreshTokenRequest`. Returns `Unauthorized` when the cookie is absent so a
/// missing session is treated as logged-out rather than a 500.
fn refresh_request_from_cookie(jar: &CookieJar) -> Result<models::RefreshTokenRequest, ApiError> {
    let token = jar
        .get(REFRESH_COOKIE)
        .map(|c| c.value().to_string())
        .ok_or_else(|| ApiError::Unauthorized("Missing refresh token".to_string()))?;
    Ok(models::RefreshTokenRequest {
        refresh_token: token,
    })
}

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/auth/login", post(login))
        .route("/auth/login/lookup", post(login_lookup))
        .route("/auth/google", post(google_login))
        .route("/auth/access", get(access_snapshot))
        .route("/auth/refresh", post(refresh))
        .route("/auth/session-hint", get(session_hint))
        .route("/auth/logout", post(logout))
        .route("/auth/register", post(register))
        .route("/auth/verify-email", post(verify_email))
        .route("/auth/resend-verification", post(resend_verification))
        .route("/auth/accept-invite", post(accept_invite))
}

async fn login_lookup(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<models::LoginLookupRequest>,
) -> Result<Json<models::LoginLookupResponse>, ApiError> {
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.auth.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many login attempts. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        ));
    }
    handlers::lookup_login_identifier_handler(State(pool), Json(req)).await
}

// Basic auth handlers

async fn access_snapshot(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<models::AccessSnapshot>, ApiError> {
    let user_id = require_auth(&headers).await?;
    handlers::access_snapshot_handler(State(pool), user_id).await
}

/// Landing-page nav check: always 200, never rotates the refresh cookie, and
/// never cached (the answer is per-visitor).
async fn session_hint(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    crate::core::middleware::validate_request_origin(&headers)?;
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.refresh.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    let token = jar
        .get(REFRESH_COOKIE)
        .map(|c| c.value().to_string())
        .filter(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()));
    let hint = super::service::session_hint(&pool, token.as_deref()).await;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "no-store, private")],
        Json(hint),
    ))
}

async fn login(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(req): Json<models::LoginRequest>,
) -> Result<(CookieJar, Json<models::AuthResponse>), ApiError> {
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.auth.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many login attempts. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        ));
    }
    // After the rate limiter (cheap, local) and before any password work, so a
    // bot never reaches the hashing path. Tokens are single-use, so the client
    // must mint a fresh one per attempt — including the second `/auth/login`
    // call that carries the 2FA code.
    super::turnstile::verify_request(&headers, ip, "login").await?;
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(512).collect());
    handlers::login_handler(
        State(pool),
        jar,
        Json(req),
        Some(ip.to_string()),
        user_agent,
        crate::routes::extract_client_timezone(&headers),
    )
    .await
}

async fn google_login(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(req): Json<models::GoogleLoginRequest>,
) -> Result<(CookieJar, Json<models::AuthResponse>), ApiError> {
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.auth.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many Google sign-in attempts. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        ));
    }
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(512).collect());
    handlers::google_login_handler(
        State(pool),
        jar,
        Json(req),
        Some(ip.to_string()),
        user_agent,
        crate::routes::extract_client_timezone(&headers),
    )
    .await
}

async fn refresh(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<(CookieJar, Json<models::RefreshTokenResponse>), ApiError> {
    crate::core::middleware::validate_request_origin(&headers)?;
    // Require the HttpOnly cookie before spending an IP budget so cookie-less
    // anonymous page loads cannot exhaust shared LAN NAT refresh quotas.
    let req = refresh_request_from_cookie(&jar)?;
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.refresh.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many refresh attempts. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        ));
    }
    handlers::refresh_token_handler(State(pool), jar, req).await
}

async fn logout(
    State(pool): State<DbPool>,
    limiters: Option<Extension<RateLimiters>>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<(CookieJar, Json<serde_json::Value>), ApiError> {
    crate::core::middleware::validate_request_origin(&headers)?;
    // Only for the sign-out audit row and rate limiting; optional so a missing
    // peer address can never stop someone signing out.
    let ip = connect_info.map(|Extension(ConnectInfo(peer))| extract_client_ip(&headers, peer));
    if let (Some(Extension(limiters)), Some(client_ip)) = (limiters, ip) {
        let (allowed, retry_after) = limiters.sensitive.check_with_retry(client_ip).await;
        if !allowed {
            return Err(ApiError::TooManyRequestsRetryAfter(
                format!(
                    "Too many logout attempts. Please try again in {} seconds.",
                    retry_after
                ),
                retry_after,
            ));
        }
    }
    let req = refresh_request_from_cookie(&jar)?;
    let ip_str = ip.map(|addr| addr.to_string());
    let user_agent: Option<String> = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(512).collect());
    handlers::logout_handler(State(pool), jar, req, ip_str, user_agent).await
}

async fn register(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<models::RegisterRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.register.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many registration attempts. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        ));
    }
    super::turnstile::verify_request(&headers, ip, "register").await?;
    handlers::register_handler(State(pool), headers, peer_addr, Json(req)).await
}

async fn verify_email(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<models::EmailVerificationConfirm>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.sensitive.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    handlers::verify_email_handler(State(pool), Json(req)).await
}

async fn resend_verification(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<models::ResendVerificationRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Unmetered until now: each call is an unconditional users-table UPDATE
    // against a small pool. The sensitive-operations budget fits — rare in
    // normal use, tight on abuse.
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.sensitive.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    super::turnstile::verify_request(&headers, ip, "resend_verification").await?;
    let sanitized_email = crate::utils::sanitization::Sanitizer::sanitize_email(&req.email);
    let (email_allowed, email_retry_after) = limiters
        .resend_verification_email
        .check_with_retry(format!("verify_email:{sanitized_email}"))
        .await;
    if !email_allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Try again in {email_retry_after} seconds."),
            email_retry_after,
        ));
    }
    handlers::resend_verification_handler(State(pool), Json(req)).await
}

/// Public staff-invite acceptance. Rate-limited like other credential minting:
/// the token itself is 256 bits of entropy, so the limiter exists to stop
/// password-spraying through it, not guessing.
async fn accept_invite(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<models::AcceptInviteInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let ip = extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.sensitive.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    handlers::accept_invite_handler(State(pool), Json(req)).await
}
