//! HTTP adapters for the support workflow.

use axum::{
    Json,
    extract::{ConnectInfo, Extension, Path, Query, State, WebSocketUpgrade},
    http::HeaderMap,
    response::Response,
};
use std::net::SocketAddr;

use super::hub::{SupportHub, serve_socket};
use super::models::{
    CreateGuestSupportConversationRequest, CreateStaffConversationRequest,
    GuestSupportConversationDetail, GuestSupportConversationListResponse,
    GuestSupportMessageRequest, SupportActionRequest, SupportConversationDetail,
    SupportConversationListResponse, SupportListQuery, SupportMessageRequest,
};
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{
    require_any_permission_helper, require_auth, require_permission_helper,
};
use crate::core::rate_limiter::RateLimiters;
use crate::modules::guest_portal::service as guest_portal;

#[derive(Debug, serde::Deserialize)]
pub struct GuestSupportListQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

fn client_ip(headers: &HeaderMap, peer_addr: SocketAddr) -> Option<String> {
    Some(crate::routes::extract_client_ip(headers, peer_addr).to_string())
}

fn user_agent(headers: &HeaderMap) -> Option<String> {
    headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned)
}

async fn enforce_guest_support_mutation_limit(
    limiters: &RateLimiters,
    guest_id: i64,
    headers: &HeaderMap,
    peer_addr: SocketAddr,
) -> Result<(), ApiError> {
    let (ip_allowed, ip_retry_after) = limiters
        .guest_portal_support_mutation_ip
        .check_with_retry(crate::routes::extract_client_ip(headers, peer_addr))
        .await;
    if !ip_allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many support requests from this connection. Please try again in {ip_retry_after} seconds."
            ),
            ip_retry_after,
        ));
    }
    let (allowed, retry_after) = limiters
        .guest_portal_support_mutation
        .check_with_retry(format!("guest:{guest_id}"))
        .await;
    if allowed {
        Ok(())
    } else {
        Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many support messages. Please try again in {retry_after} seconds."),
            retry_after,
        ))
    }
}

pub async fn list_staff_conversations_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Query(query): Query<SupportListQuery>,
) -> Result<Json<SupportConversationListResponse>, ApiError> {
    let actor_id = require_permission_helper(&pool, &headers, "support:read").await?;
    Ok(Json(
        service::list_staff_conversations(&pool, actor_id, query).await?,
    ))
}

pub async fn get_staff_conversation_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(conversation_id): Path<i64>,
) -> Result<Json<SupportConversationDetail>, ApiError> {
    require_permission_helper(&pool, &headers, "support:read").await?;
    Ok(Json(
        service::get_staff_conversation(&pool, conversation_id).await?,
    ))
}

pub async fn list_support_agents_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<super::models::SupportAgent>>, ApiError> {
    require_any_permission_helper(&pool, &headers, &["support:assign", "support:manage"]).await?;
    Ok(Json(service::list_support_agents(&pool).await?))
}

pub async fn create_staff_conversation_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<SupportHub>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<CreateStaffConversationRequest>,
) -> Result<Json<SupportConversationDetail>, ApiError> {
    let actor_id = require_permission_helper(&pool, &headers, "support:write").await?;
    Ok(Json(
        service::create_staff_conversation(
            &pool,
            &hub,
            actor_id,
            request,
            client_ip(&headers, peer_addr),
            user_agent(&headers),
        )
        .await?,
    ))
}

pub async fn send_staff_message_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<SupportHub>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(conversation_id): Path<i64>,
    Json(request): Json<SupportMessageRequest>,
) -> Result<Json<SupportConversationDetail>, ApiError> {
    let actor_id = require_auth(&headers).await?;
    Ok(Json(
        service::send_staff_message(
            &pool,
            &hub,
            actor_id,
            conversation_id,
            request,
            client_ip(&headers, peer_addr),
            user_agent(&headers),
        )
        .await?,
    ))
}

pub async fn apply_staff_action_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<SupportHub>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(conversation_id): Path<i64>,
    Json(request): Json<SupportActionRequest>,
) -> Result<Json<SupportConversationDetail>, ApiError> {
    let actor_id = require_auth(&headers).await?;
    Ok(Json(
        service::apply_staff_action(
            &pool,
            &hub,
            actor_id,
            conversation_id,
            request.into(),
            client_ip(&headers, peer_addr),
            user_agent(&headers),
        )
        .await?,
    ))
}

pub async fn list_guest_conversations_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Query(query): Query<GuestSupportListQuery>,
) -> Result<Json<GuestSupportConversationListResponse>, ApiError> {
    let guest_id = guest_portal::require_guest_session_for_read(&headers, &pool, &limiters).await?;
    Ok(Json(
        service::list_guest_conversations(&pool, guest_id, query.page, query.page_size).await?,
    ))
}

pub async fn create_guest_conversation_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    Extension(hub): Extension<SupportHub>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<CreateGuestSupportConversationRequest>,
) -> Result<Json<GuestSupportConversationDetail>, ApiError> {
    let guest_id = guest_portal::require_guest_session(&headers, &pool).await?;
    enforce_guest_support_mutation_limit(&limiters, guest_id, &headers, peer_addr).await?;
    Ok(Json(
        service::create_guest_conversation(
            &pool,
            &hub,
            guest_id,
            request,
            client_ip(&headers, peer_addr),
            user_agent(&headers),
        )
        .await?,
    ))
}

pub async fn get_guest_conversation_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Path(conversation_id): Path<i64>,
) -> Result<Json<GuestSupportConversationDetail>, ApiError> {
    let guest_id = guest_portal::require_guest_session_for_read(&headers, &pool, &limiters).await?;
    Ok(Json(
        service::get_guest_conversation(&pool, guest_id, conversation_id).await?,
    ))
}

pub async fn send_guest_message_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    Extension(hub): Extension<SupportHub>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(conversation_id): Path<i64>,
    Json(request): Json<GuestSupportMessageRequest>,
) -> Result<Json<GuestSupportConversationDetail>, ApiError> {
    let guest_id = guest_portal::require_guest_session(&headers, &pool).await?;
    enforce_guest_support_mutation_limit(&limiters, guest_id, &headers, peer_addr).await?;
    Ok(Json(
        service::send_guest_message(
            &pool,
            &hub,
            guest_id,
            conversation_id,
            request,
            client_ip(&headers, peer_addr),
            user_agent(&headers),
        )
        .await?,
    ))
}

pub async fn reopen_guest_conversation_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    Extension(hub): Extension<SupportHub>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(conversation_id): Path<i64>,
) -> Result<Json<GuestSupportConversationDetail>, ApiError> {
    let guest_id = guest_portal::require_guest_session(&headers, &pool).await?;
    enforce_guest_support_mutation_limit(&limiters, guest_id, &headers, peer_addr).await?;
    Ok(Json(
        service::reopen_guest_conversation(
            &pool,
            &hub,
            guest_id,
            conversation_id,
            client_ip(&headers, peer_addr),
            user_agent(&headers),
        )
        .await?,
    ))
}

fn websocket_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .split(',')
                .map(str::trim)
                .find(|protocol| *protocol != "hotel-guest-support" && !protocol.is_empty())
        })
}

pub async fn guest_support_socket_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<SupportHub>,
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
    let (allowed, retry_after) = limiters
        .guest_portal_token_read
        .check_with_retry(format!("guest:{guest_id}"))
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many portal requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    let ws_guard = crate::modules::realtime::hub::try_acquire_ws_slot(
        crate::modules::realtime::hub::WS_SCOPE_GUEST,
        guest_id,
    )?;
    let session_token = token.to_string();
    Ok(websocket
        .max_message_size(crate::modules::realtime::hub::WS_MAX_MESSAGE_BYTES)
        .max_frame_size(crate::modules::realtime::hub::WS_MAX_FRAME_BYTES)
        .protocols(["hotel-guest-support"])
        .on_upgrade(move |socket| async move {
            let _guard = ws_guard;
            serve_socket(socket, hub, pool, guest_id, session_token).await;
        }))
}

#[cfg(test)]
mod websocket_tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn websocket_token_comes_from_subprotocol_header() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::SEC_WEBSOCKET_PROTOCOL,
            HeaderValue::from_static("hotel-guest-support, abc123"),
        );
        assert_eq!(websocket_token(&headers), Some("abc123"));
    }
}
