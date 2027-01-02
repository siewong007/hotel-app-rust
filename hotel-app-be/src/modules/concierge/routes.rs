//! Concierge staff routes and guest portal self-service routes.

use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
    routing::{delete, get, patch},
};
use serde_json::Value;

use super::handlers;
use super::models::{
    ConciergeSummary, CreateServiceRequestInput, CreateWakeupCallInput,
    GuestCreateServiceRequestInput, GuestPortalServiceRequestsQuery, GuestPortalWakeupCallsQuery,
    GuestServiceRequest, ListServiceRequestsQuery, ListWakeupCallsQuery,
    ServiceRequestListResponse, UpdateServiceRequestInput, UpdateWakeupCallInput, WakeupCall,
    WakeupCallListResponse,
};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{require_any_permission_helper, require_permission_helper};
use crate::core::rate_limiter::RateLimiters;
use crate::modules::guest_portal::service::{
    require_guest_session, require_guest_session_for_read,
};

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/concierge/requests",
            get(list_requests).post(create_request),
        )
        .route("/concierge/requests/{id}", patch(update_request))
        .route("/concierge/summary", get(summary))
        .route(
            "/concierge/wakeup-calls",
            get(list_wakeup_calls).post(create_wakeup_call),
        )
        .route("/concierge/wakeup-calls/{id}", patch(update_wakeup_call))
        .route(
            "/guest-portal/me/service-requests",
            get(guest_list_requests).post(guest_create_request),
        )
        .route(
            "/guest-portal/me/wakeup-calls",
            get(guest_list_wakeup_calls).post(guest_create_wakeup_call),
        )
        .route(
            "/guest-portal/me/wakeup-calls/{id}",
            delete(guest_delete_wakeup_call),
        )
}

async fn list_requests(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<ListServiceRequestsQuery>,
) -> Result<Json<ServiceRequestListResponse>, ApiError> {
    require_any_permission_helper(&pool, &headers, &["bookings:read", "housekeeping:read"]).await?;
    handlers::list_requests_handler(State(pool), query).await
}

async fn create_request(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<CreateServiceRequestInput>,
) -> Result<Json<GuestServiceRequest>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::create_request_handler(State(pool), Extension(user_id), Json(input)).await
}

async fn update_request(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<UpdateServiceRequestInput>,
) -> Result<Json<GuestServiceRequest>, ApiError> {
    let user_id =
        require_any_permission_helper(&pool, &headers, &["bookings:update", "housekeeping:update"])
            .await?;
    handlers::update_request_handler(State(pool), Extension(user_id), Path(id), Json(input)).await
}

async fn summary(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<ConciergeSummary>, ApiError> {
    require_any_permission_helper(&pool, &headers, &["bookings:read", "housekeeping:read"]).await?;
    handlers::summary_handler(State(pool)).await
}

async fn list_wakeup_calls(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<ListWakeupCallsQuery>,
) -> Result<Json<WakeupCallListResponse>, ApiError> {
    require_any_permission_helper(&pool, &headers, &["bookings:read", "housekeeping:read"]).await?;
    handlers::list_wakeup_calls_handler(State(pool), query).await
}

async fn create_wakeup_call(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<CreateWakeupCallInput>,
) -> Result<Json<WakeupCall>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::create_wakeup_call_handler(State(pool), Extension(user_id), Json(input)).await
}

async fn update_wakeup_call(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<UpdateWakeupCallInput>,
) -> Result<Json<WakeupCall>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::update_wakeup_call_handler(State(pool), Extension(user_id), Path(id), Json(input))
        .await
}

async fn guest_list_requests(
    State(pool): State<DbPool>,
    limiters: Option<Extension<RateLimiters>>,
    headers: HeaderMap,
    query: Query<GuestPortalServiceRequestsQuery>,
) -> Result<Json<Vec<GuestServiceRequest>>, ApiError> {
    let guest_id = match limiters {
        Some(Extension(limiters)) => {
            require_guest_session_for_read(&headers, &pool, &limiters).await?
        }
        None => require_guest_session(&headers, &pool).await?,
    };
    handlers::guest_list_requests_handler(State(pool), guest_id, query).await
}

async fn guest_create_request(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<GuestCreateServiceRequestInput>,
) -> Result<Json<GuestServiceRequest>, ApiError> {
    let guest_id = require_guest_session(&headers, &pool).await?;
    handlers::guest_create_request_handler(State(pool), guest_id, Json(input)).await
}

async fn guest_list_wakeup_calls(
    State(pool): State<DbPool>,
    limiters: Option<Extension<RateLimiters>>,
    headers: HeaderMap,
    query: Query<GuestPortalWakeupCallsQuery>,
) -> Result<Json<Vec<WakeupCall>>, ApiError> {
    let guest_id = match limiters {
        Some(Extension(limiters)) => {
            require_guest_session_for_read(&headers, &pool, &limiters).await?
        }
        None => require_guest_session(&headers, &pool).await?,
    };
    handlers::guest_list_wakeup_calls_handler(State(pool), guest_id, query).await
}

async fn guest_create_wakeup_call(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<CreateWakeupCallInput>,
) -> Result<Json<WakeupCall>, ApiError> {
    let guest_id = require_guest_session(&headers, &pool).await?;
    handlers::guest_create_wakeup_call_handler(State(pool), guest_id, Json(input)).await
}

async fn guest_delete_wakeup_call(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let guest_id = require_guest_session(&headers, &pool).await?;
    handlers::guest_delete_wakeup_call_handler(State(pool), guest_id, Path(id)).await
}
