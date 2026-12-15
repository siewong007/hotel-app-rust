use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};

use super::models::{
    AllotmentListQuery, AllotmentSummary, CreateAllotmentRequest, PickupAllotmentRequest,
    RoomAllotment, UpdateAllotmentRequest,
};
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::RequirePermission;

crate::define_permissions! {
    pub struct BookingsRead = "bookings:read";
    pub struct BookingsManage = "bookings:manage";
}

pub async fn list_allotments_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Query(query): Query<AllotmentListQuery>,
) -> Result<Json<Vec<RoomAllotment>>, ApiError> {
    Ok(Json(service::list(&pool, query).await?))
}

pub async fn summary_allotments_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
) -> Result<Json<AllotmentSummary>, ApiError> {
    Ok(Json(service::summary(&pool).await?))
}

pub async fn create_allotment_handler(
    auth: RequirePermission<BookingsManage>,
    State(pool): State<DbPool>,
    Json(input): Json<CreateAllotmentRequest>,
) -> Result<(StatusCode, Json<RoomAllotment>), ApiError> {
    let allotment = service::create(&pool, auth.user_id(), input).await?;
    Ok((StatusCode::CREATED, Json(allotment)))
}

pub async fn get_allotment_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<RoomAllotment>, ApiError> {
    Ok(Json(service::get(&pool, id).await?))
}

pub async fn update_allotment_handler(
    auth: RequirePermission<BookingsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateAllotmentRequest>,
) -> Result<Json<RoomAllotment>, ApiError> {
    Ok(Json(
        service::update(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn pickup_allotment_handler(
    auth: RequirePermission<BookingsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    body: Option<Json<PickupAllotmentRequest>>,
) -> Result<Json<RoomAllotment>, ApiError> {
    let input = body.map(|Json(v)| v).unwrap_or_default();
    Ok(Json(
        service::pickup(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn release_allotment_handler(
    auth: RequirePermission<BookingsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<RoomAllotment>, ApiError> {
    Ok(Json(service::release(&pool, auth.user_id(), id).await?))
}

pub async fn delete_allotment_handler(
    auth: RequirePermission<BookingsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    service::delete(&pool, auth.user_id(), id).await?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}
