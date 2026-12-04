use super::models::*;
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::modules::guest_portal::service as guest_portal;
use crate::modules::loyalty::hub::{LoyaltyHub, serve_guest_socket, serve_socket};
use axum::{
    Json,
    extract::{ConnectInfo, Extension, Path, Query, State, WebSocketUpgrade},
    http::{HeaderMap, header::HeaderValue},
    response::Response,
};
use std::net::SocketAddr;

pub async fn me_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
) -> Result<Json<LoyaltyMeResponse>, ApiError> {
    Ok(Json(service::me(&pool, user_id).await?))
}

pub async fn enroll_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
) -> Result<Json<LoyaltyEnrollmentResponse>, ApiError> {
    Ok(Json(service::enroll(&pool, user_id).await?))
}

pub async fn activity_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
) -> Result<Json<Vec<LoyaltyTransaction>>, ApiError> {
    Ok(Json(service::activity(&pool, user_id).await?))
}

pub async fn guest_rewards_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Query(mut query): Query<LoyaltyRewardQuery>,
) -> Result<Json<Vec<LoyaltyReward>>, ApiError> {
    query.include_inactive = Some(false);
    Ok(Json(service::rewards(&pool, Some(user_id), query).await?))
}

pub async fn redeem_reward_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(reward_id): Path<i64>,
    Json(input): Json<RedeemRewardInput>,
) -> Result<Json<LoyaltyRedemption>, ApiError> {
    Ok(Json(
        service::redeem_reward(&pool, user_id, reward_id, input).await?,
    ))
}

pub async fn admin_members_handler(
    State(pool): State<DbPool>,
    Query(query): Query<LoyaltyMemberQuery>,
) -> Result<Json<Vec<LoyaltyMemberSummary>>, ApiError> {
    Ok(Json(service::admin_members(&pool, query).await?))
}

pub async fn admin_member_detail_handler(
    State(pool): State<DbPool>,
    Path(member_id): Path<i64>,
) -> Result<Json<LoyaltyMemberDetail>, ApiError> {
    Ok(Json(service::admin_member_detail(&pool, member_id).await?))
}

pub async fn manual_adjustment_handler(
    State(pool): State<DbPool>,
    Extension(actor_user_id): Extension<i64>,
    Path(member_id): Path<i64>,
    Json(input): Json<ManualAdjustmentInput>,
) -> Result<Json<LoyaltyTransaction>, ApiError> {
    Ok(Json(
        service::manual_adjustment(&pool, actor_user_id, member_id, input).await?,
    ))
}

pub async fn gift_points_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<LoyaltyHub>,
    Extension(actor_user_id): Extension<i64>,
    Path(member_id): Path<i64>,
    Json(input): Json<GiftPointsInput>,
) -> Result<Json<LoyaltyTransaction>, ApiError> {
    let transaction = service::gift_points(&pool, actor_user_id, member_id, input).await?;
    let member = service::admin_member_detail(&pool, member_id).await?.member;
    hub.publish_member_updated(member_id, member.guest_id);
    Ok(Json(transaction))
}

pub async fn guest_loyalty_socket_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<LoyaltyHub>,
    limiters: Option<Extension<crate::core::rate_limiter::RateLimiters>>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    crate::core::middleware::validate_request_origin(&headers)?;
    crate::modules::realtime::hub::check_ws_ip_rate_limit(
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
                .find(|part| *part != "hotel-guest-loyalty" && !part.is_empty())
        })
        .ok_or_else(|| ApiError::Unauthorized("Missing guest session token".to_string()))?;
    let guest_id = guest_portal::require_guest_session_token(token, &pool).await?;
    if let Some(Extension(limiters)) = limiters {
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
    }
    let ws_guard = crate::modules::realtime::hub::try_acquire_ws_slot(
        crate::modules::realtime::hub::WS_SCOPE_GUEST,
        guest_id,
    )?;
    let session_token = token.to_string();
    Ok(websocket
        .max_message_size(crate::modules::realtime::hub::WS_MAX_MESSAGE_BYTES)
        .max_frame_size(crate::modules::realtime::hub::WS_MAX_FRAME_BYTES)
        .protocols(["hotel-guest-loyalty"])
        .on_upgrade(move |socket| async move {
            let _guard = ws_guard;
            serve_guest_socket(socket, hub, pool, guest_id, session_token).await;
        }))
}

pub async fn loyalty_socket_handler(
    State(pool): State<DbPool>,
    Extension(hub): Extension<LoyaltyHub>,
    limiters: Option<Extension<crate::core::rate_limiter::RateLimiters>>,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    crate::core::middleware::validate_request_origin(&headers)?;
    crate::modules::realtime::hub::check_ws_ip_rate_limit(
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
                .find(|part| *part != "hotel-loyalty" && !part.is_empty())
        })
        .ok_or_else(|| ApiError::Unauthorized("Missing access token".to_string()))?;
    let mut auth_headers = HeaderMap::new();
    let value = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| ApiError::Unauthorized("Invalid access token".to_string()))?;
    auth_headers.insert(axum::http::header::AUTHORIZATION, value);
    crate::core::middleware::require_any_permission_helper(
        &pool,
        &auth_headers,
        &["loyalty:read", "loyalty:manage", "analytics:read"],
    )
    .await?;
    // WebSocket upgrades carry no Authorization header, so the global
    // session middleware short-circuits and never runs for this request.
    // Replay its check explicitly: without it, a deactivated or soft-deleted
    // account (or a revoked session) keeps this socket for the token's full
    // lifetime — `check_permission` consults only cached RBAC grants and
    // never joins users/refresh_tokens.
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
    crate::modules::realtime::hub::check_staff_ws_rate_limit(
        limiters.as_ref().map(|Extension(l)| l),
        actor_user_id,
    )
    .await?;
    let ws_guard = crate::modules::realtime::hub::try_acquire_ws_slot(
        crate::modules::realtime::hub::WS_SCOPE_STAFF,
        actor_user_id,
    )?;
    Ok(websocket
        .max_message_size(crate::modules::realtime::hub::WS_MAX_MESSAGE_BYTES)
        .max_frame_size(crate::modules::realtime::hub::WS_MAX_FRAME_BYTES)
        .protocols(["hotel-loyalty"])
        .on_upgrade(move |socket| async move {
            let _guard = ws_guard;
            serve_socket(socket, hub, pool, actor_user_id, session_id, token_exp).await;
        }))
}

pub async fn rules_handler(
    State(pool): State<DbPool>,
) -> Result<Json<LoyaltyProgramRules>, ApiError> {
    Ok(Json(service::get_rules(&pool).await?))
}

pub async fn update_rules_handler(
    State(pool): State<DbPool>,
    Json(input): Json<LoyaltyRulesInput>,
) -> Result<Json<LoyaltyProgramRules>, ApiError> {
    Ok(Json(service::update_rules(&pool, input).await?))
}

pub async fn admin_rewards_handler(
    State(pool): State<DbPool>,
    Query(query): Query<LoyaltyRewardQuery>,
) -> Result<Json<Vec<LoyaltyReward>>, ApiError> {
    Ok(Json(service::rewards(&pool, None, query).await?))
}

pub async fn create_reward_handler(
    State(pool): State<DbPool>,
    Json(input): Json<RewardInput>,
) -> Result<Json<LoyaltyReward>, ApiError> {
    Ok(Json(service::create_reward(&pool, input).await?))
}

pub async fn update_reward_handler(
    State(pool): State<DbPool>,
    Path(reward_id): Path<i64>,
    Json(input): Json<RewardUpdateInput>,
) -> Result<Json<LoyaltyReward>, ApiError> {
    Ok(Json(service::update_reward(&pool, reward_id, input).await?))
}

pub async fn redemptions_handler(
    State(pool): State<DbPool>,
    Query(query): Query<LoyaltyRedemptionQuery>,
) -> Result<Json<Vec<LoyaltyRedemption>>, ApiError> {
    Ok(Json(service::redemptions(&pool, query).await?))
}

pub async fn approve_redemption_handler(
    State(pool): State<DbPool>,
    Extension(actor_user_id): Extension<i64>,
    Path(redemption_id): Path<i64>,
) -> Result<Json<LoyaltyRedemption>, ApiError> {
    Ok(Json(
        service::approve_redemption(&pool, actor_user_id, redemption_id).await?,
    ))
}

pub async fn reject_redemption_handler(
    State(pool): State<DbPool>,
    Extension(actor_user_id): Extension<i64>,
    Path(redemption_id): Path<i64>,
    Json(input): Json<RejectRedemptionInput>,
) -> Result<Json<LoyaltyRedemption>, ApiError> {
    Ok(Json(
        service::reject_redemption(&pool, actor_user_id, redemption_id, input).await?,
    ))
}
