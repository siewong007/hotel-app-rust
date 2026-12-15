use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};

use super::models::{
    ConvertWaitlistRequest, CreateWaitlistRequest, NotifyWaitlistRequest, UpdateWaitlistRequest,
    WaitlistEntry, WaitlistListQuery, WaitlistMatch,
};
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::RequirePermission;

crate::define_permissions! {
    pub struct BookingsRead = "bookings:read";
    pub struct BookingsCreate = "bookings:create";
    pub struct BookingsUpdate = "bookings:update";
}

pub async fn list_waitlist_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Query(query): Query<WaitlistListQuery>,
) -> Result<Json<Vec<WaitlistEntry>>, ApiError> {
    Ok(Json(service::list(&pool, query).await?))
}

pub async fn get_waitlist_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<WaitlistEntry>, ApiError> {
    Ok(Json(service::get(&pool, id).await?))
}

pub async fn create_waitlist_handler(
    auth: RequirePermission<BookingsCreate>,
    State(pool): State<DbPool>,
    Json(input): Json<CreateWaitlistRequest>,
) -> Result<(StatusCode, Json<WaitlistEntry>), ApiError> {
    let entry = service::create(&pool, auth.user_id(), input).await?;
    Ok((StatusCode::CREATED, Json(entry)))
}

pub async fn update_waitlist_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateWaitlistRequest>,
) -> Result<Json<WaitlistEntry>, ApiError> {
    Ok(Json(
        service::update(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn delete_waitlist_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    service::delete(&pool, auth.user_id(), id).await?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

pub async fn matches_waitlist_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
) -> Result<Json<Vec<WaitlistMatch>>, ApiError> {
    Ok(Json(service::matches(&pool).await?))
}

pub async fn notify_waitlist_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    body: Option<Json<NotifyWaitlistRequest>>,
) -> Result<Json<WaitlistEntry>, ApiError> {
    let input = body.map(|Json(v)| v).unwrap_or_default();
    Ok(Json(
        service::notify(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn convert_waitlist_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    body: Option<Json<ConvertWaitlistRequest>>,
) -> Result<Json<WaitlistEntry>, ApiError> {
    let input = body.map(|Json(v)| v).unwrap_or_default();
    Ok(Json(
        service::convert(&pool, auth.user_id(), id, input).await?,
    ))
}
