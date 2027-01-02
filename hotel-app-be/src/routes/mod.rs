//! Route definitions organized by domain
//!
//! This module provides a modular structure for routes.
//! Each submodule defines routes for a specific domain.

// analytics routes live in modules::analytics.
// audit routes live in modules::audit.
// auth routes live in modules::auth.
// booking_channels routes live in modules::booking_channels.
// bookings routes live in modules::bookings.
// companies routes live in modules::companies.
// data_transfer routes live in modules::data_transfer.
// eKYC routes now live in modules::ekyc::routes
// (the old routes/ekyc.rs file is preserved for backward reference during migration)
// guest_portal routes live in modules::guest_portal.
// guests routes live in modules::guests.
// housekeeping routes live in modules::housekeeping.
// ledgers routes live in modules::ledgers.
// Loyalty routes live in modules::loyalty::routes (merged below).
// maintenance routes live in modules::maintenance.
// night_audit routes live in modules::night_audit.
// passkey routes live in modules::passkey.
// payment_retry routes live in modules::payment_retry.
// payments routes live in modules::payments.
// profile routes live in modules::profile.
// rates routes live in modules::rates.
// rbac routes live in modules::rbac.
// rooms routes live in modules::rooms.
// search routes live in modules::search.
// two_factor routes live in modules::two_factor.
// users routes live in modules::users.
// webhooks routes live in modules::webhooks.

use crate::core::config::{self, AllowedOrigins};
use crate::core::db::DbPool;
use crate::core::rate_limiter::RateLimiters;
use crate::core::{AuthService, middleware};
use axum::{
    Router,
    extract::{ConnectInfo, Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use std::net::{IpAddr, SocketAddr};
use tower::ServiceBuilder;
use tower_http::{
    catch_panic::CatchPanicLayer, cors::CorsLayer, services::ServeDir,
    set_header::SetResponseHeaderLayer, trace::TraceLayer,
};

pub const DESKTOP_CLIENT_TOKEN_HEADER: &str = "x-desktop-client-token";

fn is_allowed_desktop_host(host: &str) -> bool {
    let host = host.trim();
    let host_only = if let Some(rest) = host.strip_prefix('[') {
        let Some(end) = rest.find(']') else {
            return false;
        };
        let after = &rest[end + 1..];
        if !after.is_empty()
            && after
                .strip_prefix(':')
                .is_none_or(|port| port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()))
        {
            return false;
        }
        &host[..=end + 1]
    } else {
        match host.rsplit_once(':') {
            Some((name, port))
                if !name.is_empty()
                    && !port.is_empty()
                    && port.bytes().all(|b| b.is_ascii_digit()) =>
            {
                name
            }
            Some(_) => return false,
            None => host,
        }
    };
    host_only.eq_ignore_ascii_case("localhost") || host_only == "127.0.0.1" || host_only == "[::1]"
}

const DESKTOP_WEBSOCKET_ROUTES: &[&str] = &[
    "/api/updates/socket",
    "/api/admin/loyalty/socket",
    "/api/guest-portal/me/loyalty/socket",
    "/api/guest-portal/me/support/socket",
    "/api/guest-portal/me/availability",
];

fn is_valid_desktop_websocket_upgrade(request: &Request) -> bool {
    if request.method() != Method::GET {
        return false;
    }
    if !DESKTOP_WEBSOCKET_ROUTES.contains(&request.uri().path()) {
        return false;
    }
    let upgrade_ok = request
        .headers()
        .get(axum::http::header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("websocket"));
    let connection_ok = request
        .headers()
        .get(axum::http::header::CONNECTION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(',')
                .any(|token| token.trim().eq_ignore_ascii_case("upgrade"))
        });
    let ws_key_ok = request
        .headers()
        .get(axum::http::header::SEC_WEBSOCKET_KEY)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !v.trim().is_empty());
    upgrade_ok && connection_ok && ws_key_ok
}

pub async fn enforce_desktop_local_guard_with(
    desktop_mode: bool,
    expected_token: Option<&str>,
    request: Request,
    next: Next,
) -> Response {
    if !desktop_mode || request.method() == Method::OPTIONS {
        return next.run(request).await;
    }

    let valid_host = request
        .headers()
        .get(axum::http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .is_some_and(is_allowed_desktop_host);
    if !valid_host {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(serde_json::json!({"error": "Forbidden Host header for desktop backend"})),
        )
            .into_response();
    }

    let path = request.uri().path();
    let skips_token = path == "/health"
        || path == "/uploads"
        || path.starts_with("/uploads/")
        || is_valid_desktop_websocket_upgrade(&request);

    if !skips_token {
        let Some(expected) = expected_token.map(str::trim).filter(|t| !t.is_empty()) else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(serde_json::json!({"error": "Desktop guard token unavailable"})),
            )
                .into_response();
        };
        let presented = request
            .headers()
            .get(DESKTOP_CLIENT_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .unwrap_or("");
        if !constant_time_eq::constant_time_eq(presented.as_bytes(), expected.as_bytes()) {
            return (
                StatusCode::UNAUTHORIZED,
                axum::Json(serde_json::json!({"error": "Missing or invalid desktop client token"})),
            )
                .into_response();
        }
    }

    next.run(request).await
}

async fn enforce_desktop_local_guard(request: Request, next: Next) -> Response {
    let Some(cfg) = config::try_get() else {
        return next.run(request).await;
    };
    enforce_desktop_local_guard_with(
        cfg.desktop_mode,
        cfg.desktop_client_token.as_deref(),
        request,
        next,
    )
    .await
}

/// Extract client IP from trusted proxy headers or the direct peer address.
///
/// `X-Forwarded-For` is parsed **right-to-left**: proxies append the peer they
/// saw, so the last entry is the only one this deployment's proxy added. The
/// leftmost entry is client-controlled; trusting it (the historical behaviour)
/// let one host rotate a spoofed IP per request and bypass every per-IP rate
/// limiter. Callers behind a proxy should also set
/// `header_up X-Forwarded-For {remote_host}` so the proxy replaces, rather
/// than appends to, whatever the client sent.
pub(crate) fn extract_client_ip(headers: &axum::http::HeaderMap, peer_addr: SocketAddr) -> IpAddr {
    extract_client_ip_with(config::get().trust_proxy_headers, headers, peer_addr)
}

/// Header carrying the browser's IANA timezone, used as the approximate
/// location shown against a signed-in device. Must stay in the CORS
/// `allow_headers` list below or the preflight fails for cross-origin
/// deployments only — green locally, broken in production.
pub(crate) const CLIENT_TIMEZONE_HEADER: &str = "x-client-timezone";

/// Reads the client-reported IANA timezone, or `None` when absent or malformed.
pub(crate) fn extract_client_timezone(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get(CLIENT_TIMEZONE_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(sanitize_client_timezone)
}

/// Accepts only IANA-zone-shaped values. This string is client-supplied and is
/// rendered back to the account owner, so it is validated rather than
/// truncated: anything unexpected is dropped instead of stored.
fn sanitize_client_timezone(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 64 {
        return None;
    }
    // "UTC" and "Asia/Kuala_Lumpur" are both valid; "America/Argentina/Salta"
    // is the deepest real shape, so cap at three segments.
    let segments: Vec<&str> = value.split('/').collect();
    if segments.len() > 3 {
        return None;
    }
    let segment_ok = |segment: &&str| {
        !segment.is_empty()
            && segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+'))
    };
    if !segments.iter().all(segment_ok) {
        return None;
    }
    Some(value.to_string())
}

/// Pure core of [`extract_client_ip`], split out so the proxy-trust decision
/// has a deterministic unit test despite the process-global config.
fn extract_client_ip_with(
    trust_proxy_headers: bool,
    headers: &axum::http::HeaderMap,
    peer_addr: SocketAddr,
) -> IpAddr {
    if !trust_proxy_headers {
        return peer_addr.ip();
    }

    if let Some(last_xff) = headers.get_all("x-forwarded-for").into_iter().next_back() {
        return last_xff
            .to_str()
            .ok()
            .and_then(|s| s.rsplit(',').next())
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or_else(|| peer_addr.ip());
    }

    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or_else(|| peer_addr.ip())
}

/// Session-bound JWTs are checked against their active refresh-session record
/// before any authenticated API handler runs. Guest portal bearer tokens use a
/// separate authentication scheme, so only a non-JWT bearer is allowed through
/// to the guest portal's own validator.
async fn enforce_active_session(
    State(pool): State<DbPool>,
    request: Request,
    next: Next,
) -> Response {
    let has_bearer_token = request
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("Bearer "));
    if !has_bearer_token {
        return next.run(request).await;
    }

    let token = match middleware::extract_bearer_token(request.headers()) {
        Ok(token) => token.to_string(),
        Err(_error) if request.uri().path().contains("/guest-portal/") => {
            return next.run(request).await;
        }
        Err(error) => return error.into_response(),
    };
    let claims = match middleware::extract_claims(request.headers()).await {
        Ok(claims) => claims,
        Err(_error) if request.uri().path().contains("/guest-portal/") => {
            return next.run(request).await;
        }
        Err(error) => return error.into_response(),
    };
    let Some(session_id) = claims.sid.clone() else {
        return crate::core::error::ApiError::Unauthorized(
            "Session-bound authentication is required".to_string(),
        )
        .into_response();
    };
    let Ok(user_id) = claims.sub.parse::<i64>() else {
        return crate::core::error::ApiError::Unauthorized("Invalid user ID in token".to_string())
            .into_response();
    };

    match AuthService::is_session_active(&pool, user_id, &session_id).await {
        Ok(true) => middleware::scope_verified_claims(token, claims, next.run(request)).await,
        Ok(false) => {
            crate::core::error::ApiError::Unauthorized("Session has been logged out".to_string())
                .into_response()
        }
        Err(error) => {
            crate::core::error::ApiError::Database(format!("Session validation failed: {error}"))
                .into_response()
        }
    }
}

/// Handler for `CatchPanicLayer`: turn a panicked request task into the same
/// generic JSON 500 every other internal error returns. The panic payload is
/// logged server-side only.
fn panic_response(panic: Box<dyn std::any::Any + Send>) -> Response {
    let detail = panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_string());
    log::error!("Request handler panicked: {}", detail);
    crate::core::error::ApiError::Internal(format!("Request handler panicked: {detail}"))
        .into_response()
}

/// Rewrite error responses that never reached `ApiError` — extractor rejections,
/// unrouted-path 404s, method mismatches, body-size limits — into the same
/// `{"error": ...}` JSON shape every handled error returns. Status and headers
/// (CORS, security headers, Retry-After) are preserved; only the body changes.
/// Error responses already carrying a JSON body pass through untouched.
async fn normalize_error_response(response: Response) -> Response {
    let status = response.status();
    if !status.is_client_error() && !status.is_server_error() {
        return response;
    }
    let is_json = response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    if is_json {
        return response;
    }

    let message = match status {
        StatusCode::NOT_FOUND => "We couldn't find what you were looking for.",
        StatusCode::METHOD_NOT_ALLOWED => "That method isn't allowed here.",
        StatusCode::PAYLOAD_TOO_LARGE => "That request was too large.",
        StatusCode::UNSUPPORTED_MEDIA_TYPE => "That content type isn't supported.",
        s if s.is_client_error() => "That request couldn't be processed.",
        _ => "Something went wrong on our end. Please try again.",
    };

    let mut body = serde_json::json!({ "error": message });
    if let Ok(id) = crate::core::error::REQUEST_ID.try_with(|id| id.clone()) {
        body["request_id"] = serde_json::Value::String(id);
    }

    let (mut parts, _) = response.into_parts();
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    parts.headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/json"),
    );
    Response::from_parts(parts, axum::body::Body::from(body.to_string()))
}

/// Count every request's status and latency into `core::metrics`.
///
/// This exists instead of raising `RUST_LOG` to capture request telemetry.
/// `TraceLayer` emits its spans at DEBUG while production runs `RUST_LOG=warn`
/// (`deploy/docker-compose.prod.yml`), so those events are filtered out; raising
/// the level globally would instead log every SQL statement, including guest
/// PII, into a file with no rotation. Counters give the alerter what it needs
/// (traffic volume, error rate, slow-request rate) at a fixed cost per request
/// and with no PII.
///
/// A 5xx is additionally logged at WARN so it survives production filtering and
/// leaves a line an operator can correlate with the counter.
///
/// Also mints the request's correlation id: an inbound `x-request-id` is
/// honored when it is short and printable, otherwise a UUID is generated. The
/// id rides the `REQUEST_ID` task-local so `ApiError` bodies and
/// `normalize_error_response` echo it, and it goes out as the `x-request-id`
/// response header — support can hand us the id from any error and find the
/// matching WARN line.
async fn record_request_metrics(request: Request, next: Next) -> Response {
    let request_id = request
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 64
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let started = std::time::Instant::now();
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0)
        .unwrap_or_else(|| SocketAddr::from(([0, 0, 0, 0], 0)));
    let audit_meta = crate::services::audit::RequestAuditMeta {
        ip_address: Some(extract_client_ip(request.headers(), peer).to_string()),
        user_agent: request
            .headers()
            .get(axum::http::header::USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.chars().take(512).collect()),
    };

    let presented_desktop_token = request
        .headers()
        .get(DESKTOP_CLIENT_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .map(str::to_string);

    let mut response = crate::core::error::REQUEST_ID
        .scope(
            request_id.clone(),
            crate::services::audit::REQUEST_AUDIT.scope(audit_meta, next.run(request)),
        )
        .await;
    if let Ok(value) = axum::http::HeaderValue::from_str(&request_id) {
        response.headers_mut().insert("x-request-id", value);
    }

    let status = response.status();
    let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    crate::core::metrics::record_response(status.as_u16(), elapsed_ms);

    let health_nonce_allowed = path != "/health"
        || config::try_get()
            .and_then(|c| c.desktop_client_token.as_deref())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .is_some_and(|expected| {
                let presented = presented_desktop_token.as_deref().unwrap_or("");
                constant_time_eq::constant_time_eq(presented.as_bytes(), expected.as_bytes())
            });
    if health_nonce_allowed
        && let Ok(nonce) = std::env::var("DESKTOP_INSTANCE_NONCE")
        && !nonce.trim().is_empty()
        && let Ok(header_value) = axum::http::HeaderValue::from_str(nonce.trim())
    {
        response.headers_mut().insert(
            axum::http::HeaderName::from_static("x-desktop-instance"),
            header_value,
        );
    }

    if status.is_server_error() {
        log::warn!(
            "{method} {path} -> {} in {elapsed_ms}ms request_id={request_id}",
            status.as_u16()
        );
    }

    response
}

/// Health check handler.
///
/// Verifies the database connection pool can actually serve a query rather
/// than returning a hardcoded 200. The pool (not the HTTP listener) is what
/// is most likely to fail in production (DB restart, network partition,
/// exhausted connections), so a naive /health would falsely report healthy
/// while every real request 500s.
async fn health_handler(
    axum::extract::State(pool): axum::extract::State<DbPool>,
) -> impl axum::response::IntoResponse {
    match sqlx::query("SELECT 1").execute(&pool).await {
        Ok(_) => (
            axum::http::StatusCode::OK,
            axum::response::Json(serde_json::json!({"status": "ok"})),
        ),
        Err(err) => {
            log::error!("Health check failed: database unreachable: {err}");
            (
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                axum::response::Json(
                    serde_json::json!({"status": "error", "message": "database unreachable"}),
                ),
            )
        }
    }
}

/// WebSocket status handler
async fn websocket_status_handler() -> axum::response::Json<serde_json::Value> {
    axum::response::Json(serde_json::json!({"status": "connected"}))
}

/// Create the complete application router by composing all domain routes
pub fn create_router(pool: DbPool) -> Router {
    let allowed_origins = &config::get().allowed_origins;

    // CORS configuration - use permissive settings for desktop app (when "*" is specified)
    // or specific origins for web deployment
    let cors = match allowed_origins {
        AllowedOrigins::Any => {
            log::info!("Using permissive CORS (allow any origin) for desktop mode");
            CorsLayer::new()
                .allow_origin(tower_http::cors::Any)
                .allow_headers(tower_http::cors::Any)
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                    Method::OPTIONS,
                ])
        }
        AllowedOrigins::List(origins) => {
            log::info!("CORS allowed origins: {:?}", origins);

            CorsLayer::new()
                .allow_origin(origins.clone())
                .allow_headers([
                    axum::http::header::AUTHORIZATION,
                    axum::http::header::CONTENT_TYPE,
                    axum::http::header::ACCEPT,
                    axum::http::header::IF_NONE_MATCH,
                    // Turnstile token on /auth/login and /auth/register. Omitting
                    // it breaks the preflight for cross-origin deployments only —
                    // the development branch above allows any header, so this is
                    // the kind of gap that ships green and 403s in production.
                    axum::http::HeaderName::from_static(
                        crate::modules::auth::turnstile::TURNSTILE_HEADER,
                    ),
                    axum::http::HeaderName::from_static(CLIENT_TIMEZONE_HEADER),
                    // Step-up token and backup passphrase on the data-transfer
                    // endpoints. Same trap as the two above: the development
                    // branch allows any header, so leaving these out is
                    // invisible until a cross-origin deployment preflights.
                    axum::http::HeaderName::from_static(
                        crate::modules::data_transfer::step_up::STEP_UP_HEADER,
                    ),
                    axum::http::HeaderName::from_static(
                        crate::modules::data_transfer::routes::BACKUP_PASSPHRASE_HEADER,
                    ),
                    axum::http::HeaderName::from_static("x-booking-access-token"),
                    axum::http::HeaderName::from_static("x-client-tab-id"),
                    axum::http::HeaderName::from_static(DESKTOP_CLIENT_TOKEN_HEADER),
                    axum::http::HeaderName::from_static("x-requested-with"),
                    // Connect/gRPC-Web request headers — needed for cross-origin
                    // browser calls to the tonic services (dev mode's Any
                    // branch already permits them).
                    axum::http::HeaderName::from_static("x-grpc-web"),
                    axum::http::HeaderName::from_static("x-user-agent"),
                    axum::http::HeaderName::from_static("grpc-timeout"),
                    axum::http::HeaderName::from_static("grpc-encoding"),
                    axum::http::HeaderName::from_static("grpc-accept-encoding"),
                    axum::http::HeaderName::from_static("connect-protocol-version"),
                ])
                .expose_headers([
                    axum::http::header::ETAG,
                    // Connect/gRPC-Web status in trailer headers the browser
                    // can only read when exposed.
                    axum::http::HeaderName::from_static("grpc-status"),
                    axum::http::HeaderName::from_static("grpc-message"),
                    axum::http::HeaderName::from_static("grpc-status-details-bin"),
                    axum::http::HeaderName::from_static("grpc-encoding"),
                    axum::http::HeaderName::from_static("grpc-accept-encoding"),
                ])
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                    Method::OPTIONS,
                ])
                .allow_credentials(true)
        }
    };

    // Initialize rate limiters
    let rate_limiters = RateLimiters::new(pool.clone());
    let availability_hub =
        crate::modules::guest_booking::availability::AvailabilityHub::new(pool.clone());
    let support_hub = crate::modules::support::hub::SupportHub::new(pool.clone());
    let loyalty_hub = crate::modules::loyalty::hub::LoyaltyHub::new(pool.clone());
    let data_change_hub = crate::modules::realtime::hub::DataChangeHub::new(pool.clone());

    // All domain routes live under the `/api` prefix so that frontend
    // navigation paths (e.g. `/bookings/123`) never collide with the API and
    // can be served by the SPA. Infra-facing routes (`/health`, `/ws/status`,
    // `/uploads`) stay at the root because Docker/desktop healthchecks and
    // static asset URLs depend on them.
    let api_routes = Router::new()
        .merge(crate::modules::auth::routes::routes())
        .merge(crate::modules::payment_retry::routes::routes())
        .merge(crate::modules::booking_channels::routes::routes())
        .merge(crate::modules::rooms::routes::routes())
        .merge(crate::modules::guests::routes::routes())
        .merge(crate::modules::housekeeping::routes::routes())
        .merge(crate::modules::maintenance::routes::routes())
        .merge(crate::modules::bookings::routes::routes())
        .merge(crate::modules::rates::routes::routes())
        .merge(crate::modules::payments::routes::routes())
        .merge(crate::modules::ledgers::routes::routes())
        .merge(crate::modules::loyalty::routes::routes())
        .merge(crate::modules::promotions::routes::routes())
        .merge(crate::modules::communications::routes::routes())
        .merge(crate::modules::revenue::routes::routes())
        .merge(crate::modules::segments::routes::routes())
        .merge(crate::modules::rbac::routes::routes())
        .merge(crate::modules::users::routes::routes())
        .merge(crate::modules::profile::routes::routes())
        .merge(crate::modules::analytics::routes::routes())
        .merge(crate::modules::settings::routes::routes())
        .merge(crate::modules::code_setup::routes::routes())
        .merge(crate::modules::number_sequences::routes::routes())
        .merge(crate::modules::tax_schedules::routes::routes())
        .merge(crate::modules::system::routes::routes())
        .merge(crate::modules::insights::routes::routes())
        .merge(crate::modules::ekyc::routes::routes())
        .merge(crate::modules::support::routes::routes())
        .merge(crate::modules::guest_relations::routes::routes())
        .merge(crate::modules::teams::routes::routes())
        .merge(crate::modules::guest_booking::routes::routes())
        .merge(crate::modules::guest_portal::routes::routes())
        .merge(crate::modules::companies::routes::routes())
        .merge(crate::modules::audit::routes::routes())
        .merge(crate::modules::search::routes::routes())
        .merge(crate::modules::services::routes::routes())
        .merge(crate::modules::night_audit::routes::routes())
        .merge(crate::modules::data_transfer::routes::routes())
        .merge(crate::modules::passkey::routes::routes())
        .merge(crate::modules::two_factor::routes::routes())
        .merge(crate::modules::webhooks::routes::routes())
        .merge(crate::modules::realtime::routes::routes())
        .merge(crate::modules::shifts::routes::routes())
        .merge(crate::modules::lost_and_found::routes::routes())
        .merge(crate::modules::concierge::routes::routes())
        .merge(crate::modules::ical::routes::routes())
        .merge(crate::modules::waitlist::routes::routes())
        .merge(crate::modules::allotments::routes::routes())
        .merge(crate::modules::utilities::routes::routes())
        .merge(crate::modules::events::routes::routes())
        .layer(axum::middleware::from_fn_with_state(
            data_change_hub.clone(),
            crate::modules::realtime::middleware::publish_data_changes,
        ))
        .layer(axum::middleware::from_fn_with_state(
            pool.clone(),
            enforce_active_session,
        ));

    // gRPC services (hotel.*.v1.*) at root paths — same port, same process,
    // canonical `/{package}.{Service}/{Method}` URLs. Built before `app`
    // because the pool moves into `with_state` below; the tonic router is
    // Router<()> and merges into the completed Router<()> afterwards.
    let grpc_router = crate::grpc::grpc_router(
        pool.clone(),
        data_change_hub.clone(),
        availability_hub.clone(),
    );

    // Build all routes
    let app = Router::new()
        // Public routes
        .route("/health", get(health_handler))
        .route("/ws/status", get(websocket_status_handler))
        // Loopback-only vps-core spoke endpoints (fail closed unless PLATFORM_HUB_TOKEN is set)
        .route(
            "/platform/manifest",
            get(crate::modules::platform::handlers::manifest_handler),
        )
        .route(
            "/platform/health",
            get(crate::modules::platform::handlers::health_handler),
        )
        .route(
            "/platform/summary",
            get(crate::modules::platform::handlers::summary_handler),
        )
        // Serve only explicitly public uploads. Sensitive documents use authenticated routes.
        .nest_service("/uploads", ServeDir::new("uploads/public"))
        // Merge all domain routes under /api
        .nest("/api", api_routes)
        .with_state(pool)
        .merge(grpc_router)
        .layer(axum::Extension(rate_limiters))
        .layer(axum::Extension(loyalty_hub))
        .layer(axum::Extension(availability_hub))
        .layer(axum::Extension(support_hub))
        .layer(axum::Extension(data_change_hub));

    // Add middleware layers
    app.layer(
        ServiceBuilder::new()
            // Outermost: a handler panic becomes the same JSON 500 every other
            // internal error produces, instead of an aborted connection.
            .layer(CatchPanicLayer::custom(panic_response))
            .layer(TraceLayer::new_for_http())
            // Sits outside the router and the CORS layer, so it observes every
            // response on the way out: 404s for unrouted paths, 429s from the
            // per-route rate limiters, and CORS preflight replies alike. It
            // must wrap normalize_error_response — the normalizer reads the
            // REQUEST_ID task-local this layer scopes around the inner call.
            .layer(axum::middleware::from_fn(record_request_metrics))
            // Normalizes error responses that never reached ApiError — extractor
            // rejections, unrouted-path 404s, body-size limits — into the
            // `{"error": ...}` shape clients always parse.
            .layer(axum::middleware::map_response(normalize_error_response))
            .layer(cors)
            .layer(axum::middleware::from_fn(enforce_desktop_local_guard))
            // Security headers
            .layer(SetResponseHeaderLayer::if_not_present(
                axum::http::header::STRICT_TRANSPORT_SECURITY,
                axum::http::HeaderValue::from_static("max-age=31536000; includeSubDomains"),
            ))
            .layer(SetResponseHeaderLayer::if_not_present(
                axum::http::header::X_CONTENT_TYPE_OPTIONS,
                axum::http::HeaderValue::from_static("nosniff"),
            ))
            .layer(SetResponseHeaderLayer::if_not_present(
                axum::http::header::X_FRAME_OPTIONS,
                axum::http::HeaderValue::from_static("DENY"),
            ))
            .layer(SetResponseHeaderLayer::if_not_present(
                axum::http::header::X_XSS_PROTECTION,
                axum::http::HeaderValue::from_static("1; mode=block"),
            ))
            .layer(SetResponseHeaderLayer::if_not_present(
                axum::http::header::CONTENT_SECURITY_POLICY,
                axum::http::HeaderValue::from_static(
                    "default-src 'self'; \
                     script-src 'self' https://challenges.cloudflare.com https://www.paypal.com https://www.sandbox.paypal.com https://www.paypalobjects.com; \
                     style-src 'self' https://*.paypal.com https://*.paypalobjects.com https://*.venmo.com; \
                     img-src 'self' data: https:; \
                     font-src 'self' data:; \
                     connect-src 'self' https://*.paypal.com https://*.paypalobjects.com https://*.venmo.com; \
                     frame-src 'self' https://challenges.cloudflare.com https://*.paypal.com https://*.paypalobjects.com https://*.venmo.com; \
                     frame-ancestors 'none';",
                ),
            ))
            .layer(SetResponseHeaderLayer::if_not_present(
                axum::http::header::REFERRER_POLICY,
                axum::http::HeaderValue::from_static("strict-origin-when-cross-origin"),
            )),
    )
}

#[cfg(test)]
mod client_timezone_tests {
    use super::sanitize_client_timezone;

    #[test]
    fn accepts_real_zone_shapes() {
        for zone in [
            "UTC",
            "Asia/Kuala_Lumpur",
            "America/Argentina/Salta",
            "Etc/GMT+8",
        ] {
            assert_eq!(sanitize_client_timezone(zone).as_deref(), Some(zone));
        }
    }

    #[test]
    fn trims_surrounding_whitespace() {
        assert_eq!(
            sanitize_client_timezone("  Europe/London  ").as_deref(),
            Some("Europe/London")
        );
    }

    #[test]
    fn rejects_anything_not_zone_shaped() {
        // The value is stored and rendered back to the account owner, so
        // free-text, markup and over-long input are dropped, not truncated.
        for value in [
            "",
            "   ",
            "<script>alert(1)</script>",
            "Asia/Kuala Lumpur",
            "a/b/c/d",
            "Asia//Tokyo",
            "/Tokyo",
        ] {
            assert_eq!(sanitize_client_timezone(value), None, "accepted {value:?}");
        }
        assert_eq!(sanitize_client_timezone(&"A".repeat(65)), None);
    }

    mod property_tests {
        use super::sanitize_client_timezone;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(96))]

            #[test]
            fn prop_sanitize_client_timezone_enforces_segment_and_length_bounds(
                s in "\\PC{0,90}",
            ) {
                if let Some(tz) = sanitize_client_timezone(&s) {
                    prop_assert!(!tz.is_empty() && tz.len() <= 64);
                    prop_assert!(tz.split('/').count() <= 3);
                    prop_assert!(tz.split('/').all(|seg| !seg.is_empty()));
                    prop_assert!(tz.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/')));
                }
            }
        }
    }
}

#[cfg(test)]
mod client_ip_tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    const PEER: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), 5555);

    fn headers_with_xff(value: &str) -> axum::http::HeaderMap {
        axum::http::HeaderMap::from_iter([(
            axum::http::HeaderName::from_static("x-forwarded-for"),
            axum::http::HeaderValue::from_str(value).expect("valid header value"),
        )])
    }

    #[test]
    fn untrusted_proxy_ignores_forwarded_for_entirely() {
        let headers = headers_with_xff("203.0.113.9");
        assert_eq!(
            extract_client_ip_with(false, &headers, PEER),
            IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))
        );
    }

    #[test]
    fn trusted_proxy_takes_last_hop_not_the_client_controlled_first() {
        // The attacker sends "spoofed" as their X-Forwarded-For; the proxy
        // appends the real peer address. Only the last entry is trustworthy.
        let headers = headers_with_xff("203.0.113.9, 198.51.100.7");
        assert_eq!(
            extract_client_ip_with(true, &headers, PEER),
            IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7))
        );
    }

    #[test]
    fn trusted_proxy_falls_back_to_peer_on_garbage_header() {
        let headers = headers_with_xff("not-an-ip");
        assert_eq!(
            extract_client_ip_with(true, &headers, PEER),
            IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))
        );
    }

    #[test]
    fn trusted_proxy_prefers_last_xff_header_and_does_not_fall_back_to_real_ip() {
        let mut headers = axum::http::HeaderMap::new();
        headers.append("x-forwarded-for", "198.51.100.1".parse().unwrap());
        headers.append(
            "x-forwarded-for",
            "198.51.100.2, 203.0.113.44".parse().unwrap(),
        );
        headers.insert("x-real-ip", "192.0.2.9".parse().unwrap());
        assert_eq!(
            extract_client_ip_with(true, &headers, PEER),
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 44))
        );

        let mut garbage_xff = axum::http::HeaderMap::new();
        garbage_xff.insert("x-forwarded-for", "not-an-ip".parse().unwrap());
        garbage_xff.insert("x-real-ip", "192.0.2.9".parse().unwrap());
        assert_eq!(
            extract_client_ip_with(true, &garbage_xff, PEER),
            IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))
        );
    }
}

#[cfg(test)]
mod desktop_guard_tests {
    use super::*;
    use axum::{body::Body, routing::get};
    use tower::ServiceExt;

    fn test_router(desktop_mode: bool, expected_token: Option<&'static str>) -> Router {
        let health_path = ["/", "health"].concat();
        let private_path = ["/api", "/private"].concat();
        Router::new()
            .route(&health_path, get(|| async { StatusCode::OK }))
            .route(&private_path, get(|| async { StatusCode::OK }))
            .layer(axum::middleware::from_fn(move |req, next| {
                enforce_desktop_local_guard_with(desktop_mode, expected_token, req, next)
            }))
    }

    #[tokio::test]
    async fn desktop_guard_fails_closed_with_503_when_expected_token_missing() {
        let app = test_router(true, None);
        let req = Request::builder()
            .uri("/api/private")
            .header(axum::http::header::HOST, "127.0.0.1:3030")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn desktop_guard_rejects_bad_token_and_accepts_valid_token() {
        let app = test_router(true, Some("secret-desktop-token"));
        let bad_req = Request::builder()
            .uri("/api/private")
            .header(axum::http::header::HOST, "localhost:3030")
            .header(DESKTOP_CLIENT_TOKEN_HEADER, "wrong-token")
            .body(Body::empty())
            .unwrap();
        let bad_resp = app.clone().oneshot(bad_req).await.unwrap();
        assert_eq!(bad_resp.status(), StatusCode::UNAUTHORIZED);

        let ok_req = Request::builder()
            .uri("/api/private")
            .header(axum::http::header::HOST, "127.0.0.1:3030")
            .header(DESKTOP_CLIENT_TOKEN_HEADER, "secret-desktop-token")
            .body(Body::empty())
            .unwrap();
        let ok_resp = app.oneshot(ok_req).await.unwrap();
        assert_eq!(ok_resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn desktop_guard_allows_health_without_token_when_host_valid() {
        let app = test_router(true, None);
        let req = Request::builder()
            .uri("/health")
            .header(axum::http::header::HOST, "localhost:3030")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        fn ipv4_strat() -> impl Strategy<Value = std::net::Ipv4Addr> {
            (any::<u8>(), any::<u8>(), any::<u8>(), any::<u8>())
                .prop_map(|(a, b, c, d)| std::net::Ipv4Addr::new(a, b, c, d))
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(96))]

            #[test]
            fn prop_extract_client_ip_is_immune_to_leftmost_spoofing(
                spoof1 in ipv4_strat(),
                spoof2 in "[a-zA-Z0-9.:_-]{1,20}",
                real_ip in ipv4_strat(),
                peer_ip in ipv4_strat(),
                trust_proxy in any::<bool>(),
            ) {
                let mut headers = axum::http::HeaderMap::new();
                headers.append(
                    "x-forwarded-for",
                    spoof1.to_string().parse().expect("valid header"),
                );
                headers.append(
                    "x-forwarded-for",
                    format!("{spoof2}, {real_ip}").parse().expect("valid header"),
                );
                let peer = SocketAddr::new(IpAddr::V4(peer_ip), 4444);
                let resolved = extract_client_ip_with(trust_proxy, &headers, peer);
                let expected = if trust_proxy { IpAddr::V4(real_ip) } else { IpAddr::V4(peer_ip) };
                prop_assert_eq!(resolved, expected);
            }

            #[test]
            fn prop_is_allowed_desktop_host_rejects_non_loopback(
                base in prop_oneof![Just("localhost"), Just("127.0.0.1"), Just("[::1]")],
                port in prop::option::of(1u16..=65535),
                suffix in "[a-z]{1,8}",
                bad_port in "[A-Za-z!@]{1,6}",
            ) {
                let valid = match port {
                    Some(p) => format!("{base}:{p}"),
                    None => base.to_string(),
                };
                prop_assert!(is_allowed_desktop_host(&valid));

                let prefixed = format!("{base}.{suffix}");
                prop_assert!(!is_allowed_desktop_host(&prefixed));
                let bad_port_host = format!("{base}:{bad_port}");
                prop_assert!(!is_allowed_desktop_host(&bad_port_host));
            }
        }
    }
}
