use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};

use super::models::{
    CreateIcalFeedRequest, IcalConflictItem, IcalExternalEvent, IcalFeed, IcalFeedCreateResponse,
    IcalFeedListQuery, IcalSyncResult, UpdateIcalFeedRequest,
};
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::RequirePermission;

crate::define_permissions! {
    pub struct ChannelsRead = "channels:read";
    pub struct ChannelsManage = "channels:manage";
}

/// Public capability-token `.ics` export endpoint.
pub async fn export_feed_ics_handler(
    State(pool): State<DbPool>,
    Path(token): Path<String>,
) -> Result<Response, ApiError> {
    let ics = service::export_ics_by_token(&pool, &token).await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok((StatusCode::OK, headers, ics).into_response())
}

pub async fn list_feeds_handler(
    _auth: RequirePermission<ChannelsRead>,
    State(pool): State<DbPool>,
    Query(query): Query<IcalFeedListQuery>,
) -> Result<Json<Vec<IcalFeed>>, ApiError> {
    Ok(Json(service::list_feeds(&pool, query).await?))
}

pub async fn create_feed_handler(
    auth: RequirePermission<ChannelsManage>,
    State(pool): State<DbPool>,
    Json(input): Json<CreateIcalFeedRequest>,
) -> Result<(StatusCode, Json<IcalFeedCreateResponse>), ApiError> {
    let created = service::create_feed(&pool, auth.user_id(), input).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_feed_handler(
    auth: RequirePermission<ChannelsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateIcalFeedRequest>,
) -> Result<Json<IcalFeed>, ApiError> {
    Ok(Json(
        service::update_feed(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn delete_feed_handler(
    auth: RequirePermission<ChannelsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    service::delete_feed(&pool, auth.user_id(), id).await?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

pub async fn sync_feed_handler(
    auth: RequirePermission<ChannelsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<IcalSyncResult>, ApiError> {
    Ok(Json(service::sync_feed(&pool, auth.user_id(), id).await?))
}

pub async fn list_feed_events_handler(
    _auth: RequirePermission<ChannelsRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<IcalExternalEvent>>, ApiError> {
    Ok(Json(service::list_feed_events(&pool, id).await?))
}

pub async fn list_conflicts_handler(
    _auth: RequirePermission<ChannelsRead>,
    State(pool): State<DbPool>,
) -> Result<Json<Vec<IcalConflictItem>>, ApiError> {
    Ok(Json(service::list_conflicts(&pool).await?))
}
