//! HTTP handlers for concierge staff endpoints and guest portal endpoints.

use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use serde_json::{Value, json};

use super::models::{
    ConciergeSummary, CreateServiceRequestInput, CreateWakeupCallInput,
    GuestCreateServiceRequestInput, GuestPortalServiceRequestsQuery, GuestPortalWakeupCallsQuery,
    GuestServiceRequest, ListServiceRequestsQuery, ListWakeupCallsQuery,
    ServiceRequestListResponse, UpdateServiceRequestInput, UpdateWakeupCallInput, WakeupCall,
    WakeupCallListResponse,
};
use super::service::ConciergeService;
use crate::core::db::DbPool;
use crate::core::error::ApiError;

pub async fn list_requests_handler(
    State(pool): State<DbPool>,
    Query(query): Query<ListServiceRequestsQuery>,
) -> Result<Json<ServiceRequestListResponse>, ApiError> {
    Ok(Json(ConciergeService::list_requests(&pool, query).await?))
}

pub async fn create_request_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Json(input): Json<CreateServiceRequestInput>,
) -> Result<Json<GuestServiceRequest>, ApiError> {
    Ok(Json(
        ConciergeService::create_staff_request(&pool, user_id, input).await?,
    ))
}

pub async fn update_request_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateServiceRequestInput>,
) -> Result<Json<GuestServiceRequest>, ApiError> {
    Ok(Json(
        ConciergeService::update_staff_request(&pool, user_id, id, input).await?,
    ))
}

pub async fn summary_handler(
    State(pool): State<DbPool>,
) -> Result<Json<ConciergeSummary>, ApiError> {
    Ok(Json(ConciergeService::summary(&pool).await?))
}

pub async fn list_wakeup_calls_handler(
    State(pool): State<DbPool>,
    Query(query): Query<ListWakeupCallsQuery>,
) -> Result<Json<WakeupCallListResponse>, ApiError> {
    Ok(Json(
        ConciergeService::list_wakeup_calls(&pool, query).await?,
    ))
}

pub async fn create_wakeup_call_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Json(input): Json<CreateWakeupCallInput>,
) -> Result<Json<WakeupCall>, ApiError> {
    Ok(Json(
        ConciergeService::create_staff_wakeup_call(&pool, user_id, input).await?,
    ))
}

pub async fn update_wakeup_call_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateWakeupCallInput>,
) -> Result<Json<WakeupCall>, ApiError> {
    Ok(Json(
        ConciergeService::update_staff_wakeup_call(&pool, user_id, id, input).await?,
    ))
}

pub async fn guest_list_requests_handler(
    State(pool): State<DbPool>,
    guest_id: i64,
    Query(query): Query<GuestPortalServiceRequestsQuery>,
) -> Result<Json<Vec<GuestServiceRequest>>, ApiError> {
    Ok(Json(
        ConciergeService::list_guest_requests(&pool, guest_id, query).await?,
    ))
}

pub async fn guest_create_request_handler(
    State(pool): State<DbPool>,
    guest_id: i64,
    Json(input): Json<GuestCreateServiceRequestInput>,
) -> Result<Json<GuestServiceRequest>, ApiError> {
    Ok(Json(
        ConciergeService::create_guest_request(&pool, guest_id, input).await?,
    ))
}

pub async fn guest_list_wakeup_calls_handler(
    State(pool): State<DbPool>,
    guest_id: i64,
    Query(query): Query<GuestPortalWakeupCallsQuery>,
) -> Result<Json<Vec<WakeupCall>>, ApiError> {
    Ok(Json(
        ConciergeService::list_guest_wakeup_calls(&pool, guest_id, query).await?,
    ))
}

pub async fn guest_create_wakeup_call_handler(
    State(pool): State<DbPool>,
    guest_id: i64,
    Json(input): Json<CreateWakeupCallInput>,
) -> Result<Json<WakeupCall>, ApiError> {
    Ok(Json(
        ConciergeService::create_guest_wakeup_call(&pool, guest_id, input).await?,
    ))
}

pub async fn guest_delete_wakeup_call_handler(
    State(pool): State<DbPool>,
    guest_id: i64,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    ConciergeService::cancel_guest_wakeup_call(&pool, guest_id, id).await?;
    Ok(Json(json!({
        "success": true,
        "id": id,
        "status": "cancelled"
    })))
}
