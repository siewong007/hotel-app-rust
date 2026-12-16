use std::net::{IpAddr, SocketAddr};

use axum::{
    Json,
    extract::{ConnectInfo, Path, Query, State},
    http::{Extensions, HeaderMap, StatusCode},
};

use super::models::{
    BanquetEventOrder, CreateEventRequest, CreateLineItemRequest, CreateTaskRequest,
    CreateVenueRequest, EventLineItem, EventListQuery, EventTask, EventVenue, EventsSummary,
    HotelEvent, PostEventToLedgerRequest, PostEventToLedgerResponse, PublicGuestEvent,
    UpdateEventRequest, UpdateLineItemRequest, UpdateTaskRequest, UpdateVenueRequest,
    VenueListQuery,
};
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::RequirePermission;
use crate::core::rate_limiter::RateLimiters;

crate::define_permissions! {
    pub struct BookingsRead = "bookings:read";
    pub struct BookingsCreate = "bookings:create";
    pub struct BookingsUpdate = "bookings:update";
    pub struct BookingsManage = "bookings:manage";
    pub struct LedgersCreate = "ledgers:create";
}

// =============================================================================
// Venues
// =============================================================================

pub async fn list_venues_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Query(query): Query<VenueListQuery>,
) -> Result<Json<Vec<EventVenue>>, ApiError> {
    Ok(Json(service::list_venues(&pool, query).await?))
}

pub async fn create_venue_handler(
    auth: RequirePermission<BookingsManage>,
    State(pool): State<DbPool>,
    Json(input): Json<CreateVenueRequest>,
) -> Result<(StatusCode, Json<EventVenue>), ApiError> {
    let venue = service::create_venue(&pool, auth.user_id(), input).await?;
    Ok((StatusCode::CREATED, Json(venue)))
}

pub async fn get_venue_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<EventVenue>, ApiError> {
    Ok(Json(service::get_venue(&pool, id).await?))
}

pub async fn update_venue_handler(
    auth: RequirePermission<BookingsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateVenueRequest>,
) -> Result<Json<EventVenue>, ApiError> {
    Ok(Json(
        service::update_venue(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn delete_venue_handler(
    auth: RequirePermission<BookingsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    service::delete_venue(&pool, auth.user_id(), id).await?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

// =============================================================================
// Events
// =============================================================================

pub async fn list_events_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Query(query): Query<EventListQuery>,
) -> Result<Json<Vec<HotelEvent>>, ApiError> {
    Ok(Json(service::list_events(&pool, query).await?))
}

pub async fn summary_events_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
) -> Result<Json<EventsSummary>, ApiError> {
    Ok(Json(service::summary(&pool).await?))
}

pub async fn create_event_handler(
    auth: RequirePermission<BookingsCreate>,
    State(pool): State<DbPool>,
    Json(input): Json<CreateEventRequest>,
) -> Result<(StatusCode, Json<HotelEvent>), ApiError> {
    let event = service::create_event(&pool, auth.user_id(), input).await?;
    Ok((StatusCode::CREATED, Json(event)))
}

pub async fn get_event_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<HotelEvent>, ApiError> {
    Ok(Json(service::get_event(&pool, id).await?))
}

pub async fn update_event_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateEventRequest>,
) -> Result<Json<HotelEvent>, ApiError> {
    Ok(Json(
        service::update_event(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn delete_event_handler(
    auth: RequirePermission<BookingsManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    service::delete_event(&pool, auth.user_id(), id).await?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

// =============================================================================
// Line Items
// =============================================================================

pub async fn list_line_items_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<EventLineItem>>, ApiError> {
    Ok(Json(service::list_line_items(&pool, id).await?))
}

pub async fn create_line_item_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<CreateLineItemRequest>,
) -> Result<(StatusCode, Json<EventLineItem>), ApiError> {
    let item = service::create_line_item(&pool, auth.user_id(), id, input).await?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub async fn update_line_item_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path((id, item_id)): Path<(i64, i64)>,
    Json(input): Json<UpdateLineItemRequest>,
) -> Result<Json<EventLineItem>, ApiError> {
    Ok(Json(
        service::update_line_item(&pool, auth.user_id(), id, item_id, input).await?,
    ))
}

pub async fn delete_line_item_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path((id, item_id)): Path<(i64, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    service::delete_line_item(&pool, auth.user_id(), id, item_id).await?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

// =============================================================================
// Run-Sheet Tasks
// =============================================================================

pub async fn list_tasks_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<EventTask>>, ApiError> {
    Ok(Json(service::list_tasks(&pool, id).await?))
}

pub async fn create_task_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<CreateTaskRequest>,
) -> Result<(StatusCode, Json<EventTask>), ApiError> {
    let task = service::create_task(&pool, auth.user_id(), id, input).await?;
    Ok((StatusCode::CREATED, Json(task)))
}

pub async fn update_task_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path((id, task_id)): Path<(i64, i64)>,
    Json(input): Json<UpdateTaskRequest>,
) -> Result<Json<EventTask>, ApiError> {
    Ok(Json(
        service::update_task(&pool, auth.user_id(), id, task_id, input).await?,
    ))
}

pub async fn delete_task_handler(
    auth: RequirePermission<BookingsUpdate>,
    State(pool): State<DbPool>,
    Path((id, task_id)): Path<(i64, i64)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    service::delete_task(&pool, auth.user_id(), id, task_id).await?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

// =============================================================================
// BEO & Ledger Posting
// =============================================================================

pub async fn get_beo_handler(
    _auth: RequirePermission<BookingsRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<BanquetEventOrder>, ApiError> {
    Ok(Json(service::get_beo(&pool, id).await?))
}

pub async fn post_to_ledger_handler(
    auth: RequirePermission<BookingsUpdate>,
    _ledger_auth: RequirePermission<LedgersCreate>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    body: Option<Json<PostEventToLedgerRequest>>,
) -> Result<Json<PostEventToLedgerResponse>, ApiError> {
    let input = body.map(|Json(v)| v).unwrap_or_default();
    Ok(Json(
        service::post_to_ledger(&pool, auth.user_id(), id, input).await?,
    ))
}

// =============================================================================
// Public Guest Portal Events Feed
// =============================================================================

pub async fn list_public_events_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    extensions: Extensions,
) -> Result<Json<Vec<PublicGuestEvent>>, ApiError> {
    if let Some(limiters) = extensions.get::<RateLimiters>() {
        let peer = extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| *addr)
            .unwrap_or_else(|| SocketAddr::from((IpAddr::from([127, 0, 0, 1]), 0)));
        let ip = crate::routes::extract_client_ip(&headers, peer);
        let (allowed, retry_after) = limiters.public_booking_read_ip.check_with_retry(ip).await;
        if !allowed {
            return Err(ApiError::TooManyRequestsRetryAfter(
                format!(
                    "Too many requests for public events. Please try again in {retry_after} seconds."
                ),
                retry_after,
            ));
        }
    }
    Ok(Json(service::list_public_guest_events(&pool).await?))
}
