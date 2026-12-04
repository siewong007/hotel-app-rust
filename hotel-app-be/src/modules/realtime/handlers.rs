use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::rate_limiter::RateLimiters;
use crate::modules::realtime::hub::{
    DataChangeHub, WS_MAX_FRAME_BYTES, WS_MAX_MESSAGE_BYTES, WS_SCOPE_STAFF,
    check_staff_ws_rate_limit, check_ws_ip_rate_limit, serve_socket, try_acquire_ws_slot,
};
use axum::{
    extract::{ConnectInfo, Extension, State, WebSocketUpgrade},
    http::{HeaderMap, HeaderValue},
    response::Response,
};
use std::net::SocketAddr;

/// Staff data-change feed. WebSocket upgrades carry no `Authorization` header,
/// so the token arrives via `Sec-WebSocket-Protocol` (`["hotel-updates",
/// <access-token>`]) — the same pattern as the loyalty socket. Any
/// authenticated staff session may subscribe: events carry only a domain
/// name, and every data refetch still goes through the client's own
/// permission-checked queries.
pub async fn updates_socket_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<DataChangeHub>,
    limiters: Option<Extension<RateLimiters>>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    crate::core::middleware::validate_request_origin(&headers)?;
    check_ws_ip_rate_limit(
        limiters.as_ref().map(|Extension(l)| l),
        &headers,
        connect_info.map(|Extension(ConnectInfo(addr))| addr),
    )
    .await?;
    let token = headers
        .get(axum::http::header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .split(',')
                .map(str::trim)
                .find(|part| *part != "hotel-updates" && !part.is_empty())
        })
        .ok_or_else(|| ApiError::Unauthorized("Missing access token".to_string()))?;
    let mut auth_headers = HeaderMap::new();
    let value = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| ApiError::Unauthorized("Invalid access token".to_string()))?;
    auth_headers.insert(axum::http::header::AUTHORIZATION, value);
    // Same replay as the loyalty socket: the global `enforce_active_session`
    // middleware only inspects Authorization headers, which this request
    // lacks — so validate the session-bound claim explicitly or a revoked
    // session keeps this feed for the token's full lifetime.
    let claims = crate::core::middleware::extract_claims(&auth_headers).await?;
    let actor_user_id = crate::core::middleware::extract_user_id(&claims)?;
    let Some(token_exp) = claims.exp.and_then(|exp| i64::try_from(exp).ok()) else {
        return Err(ApiError::Unauthorized(
            "Token expiration claim is required".to_string(),
        ));
    };
    let Some(session_id) = claims.sid else {
        return Err(ApiError::Unauthorized(
            "Session-bound authentication is required".to_string(),
        ));
    };
    match crate::core::auth::AuthService::is_session_active(&pool, actor_user_id, &session_id).await
    {
        Ok(true) => {}
        Ok(false) => {
            return Err(ApiError::Unauthorized(
                "Session has been logged out".to_string(),
            ));
        }
        Err(error) => {
            return Err(ApiError::Database(format!(
                "Session validation failed: {error}"
            )));
        }
    }
    crate::core::middleware::reject_guest_only(&pool, actor_user_id).await?;
    check_staff_ws_rate_limit(limiters.as_ref().map(|Extension(l)| l), actor_user_id).await?;
    let ws_guard = try_acquire_ws_slot(WS_SCOPE_STAFF, actor_user_id)?;
    Ok(websocket
        .max_message_size(WS_MAX_MESSAGE_BYTES)
        .max_frame_size(WS_MAX_FRAME_BYTES)
        .protocols(["hotel-updates"])
        .on_upgrade(move |socket| async move {
            let _guard = ws_guard;
            serve_socket(socket, hub, pool, actor_user_id, session_id, token_exp).await;
        }))
}
