//! Room routes
//!
//! Routes for room CRUD, status management, and events.

use super::bulk_prices;
use super::handlers;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::require_permission_helper;
use crate::models;
use axum::{
    Extension, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, Method, Request},
    middleware,
    middleware::Next,
    response::{Json, Response},
    routing::{delete, get, patch, post, put},
};

/// Create room routes
pub fn routes() -> Router<DbPool> {
    Router::new()
        // Basic CRUD
        .route("/rooms", get(get_rooms))
        .route("/rooms", post(create_room))
        .route("/rooms/available", get(search_rooms))
        .route(
            "/rooms/blocks",
            get(list_room_blocks).post(create_room_block),
        )
        .route("/rooms/blocks/{id}/release", post(release_room_block))
        .route("/rooms/blocks/{id}", delete(delete_room_block))
        .route("/rooms/bulk-status", post(bulk_room_status))
        .route("/rooms/{id}", patch(update_room))
        .route("/rooms/{id}", delete(delete_room_handler))
        // Amenities catalog + room-type & room overrides
        .route("/amenities", get(list_amenities).post(create_amenity))
        .route(
            "/amenities/{id}",
            patch(update_amenity).delete(delete_amenity),
        )
        .route(
            "/room-types/{id}/amenities",
            get(get_room_type_amenities).put(replace_room_type_amenities),
        )
        .route(
            "/rooms/{id}/amenities",
            get(get_room_amenities).put(replace_room_amenities),
        )
        // Room types CRUD
        .route("/room-types", get(get_room_types))
        .route("/room-types/all", get(get_all_room_types))
        .route("/room-types", post(create_room_type))
        .route("/room-types/{id}", get(get_room_type))
        .route("/room-types/{id}", patch(update_room_type))
        .route("/room-types/{id}", delete(delete_room_type))
        // Bulk price updates (separate prefix so it never collides with {id})
        .route("/room-type-prices/bulk-preview", post(bulk_price_preview))
        .route("/room-type-prices/bulk-update", post(bulk_price_update))
        .route("/room-type-prices/bulk-revert", post(bulk_price_revert))
        .route("/room-type-prices/last-bulk-update", get(bulk_price_last))
        // Per-route body cap: axum's Multipart extractor honors the 2MB
        // DefaultBodyLimit, which would reject phone photos before the
        // handler's own size check runs (same trap as routes/guest_portal.rs).
        .route(
            "/room-types/{id}/images",
            post(upload_room_type_image)
                .layer(DefaultBodyLimit::max(super::service::MAX_ROOM_IMAGE_BYTES)),
        )
        .route("/rooms/{room_type}/reviews", get(get_room_reviews))
        // Status and events
        .route("/rooms/{id}/status", put(update_room_status))
        .route("/rooms/{id}/events", post(create_room_event))
        .route("/rooms/{id}/detailed", get(get_room_detailed))
        .route("/rooms/{id}/history", get(get_room_history))
        .route("/rooms/{id}/end-maintenance", post(end_maintenance))
        .route("/rooms/{id}/end-cleaning", post(end_cleaning))
        .route("/rooms/sync-statuses", post(sync_room_statuses))
        .route("/rooms/{id}/execute-change", post(execute_room_change))
        .route("/rooms/change-history", get(get_room_change_history))
        // Occupancy endpoints (automatic - derived from bookings)
        .route("/rooms/occupancy", get(get_all_room_occupancy))
        .route("/rooms/occupancy/summary", get(get_hotel_occupancy_summary))
        .route("/rooms/occupancy/by-type", get(get_occupancy_by_room_type))
        .route("/rooms/with-occupancy", get(get_rooms_with_occupancy))
        .route("/rooms/{id}/occupancy", get(get_room_occupancy))
        .route_layer(middleware::from_fn(publish_inventory_changes))
}

/// Publishes a `room_inventory_changed` availability event after any successful
/// mutating request on the router it layers. `pub(crate)` so the housekeeping
/// router can reuse it — completing a cleaning task changes `rooms.status`.
pub(crate) async fn publish_inventory_changes(
    Extension(hub): Extension<crate::modules::guest_booking::availability::AvailabilityHub>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let is_mutation = matches!(
        *request.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    let response = next.run(request).await;
    if is_mutation && response.status().is_success() {
        hub.publish(
            crate::modules::guest_booking::availability::AvailabilityEvent::room_inventory_changed(
            ),
        );
    }
    response
}

async fn get_rooms(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::RoomWithRating>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    handlers::get_rooms_handler(State(pool)).await
}

async fn search_rooms(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<models::SearchQuery>,
) -> Result<Json<Vec<models::RoomWithRating>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    handlers::search_rooms_handler(State(pool), query).await
}

async fn create_room(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::RoomCreateInput>,
) -> Result<Json<models::Room>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:write").await?;
    handlers::create_room_handler(State(pool), user_id, Json(input)).await
}

async fn update_room(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(input): Json<models::RoomUpdateInput>,
) -> Result<Json<models::Room>, ApiError> {
    let required_perm = if input.price_per_night.is_some() || input.custom_price.is_some() {
        "rooms:manage"
    } else {
        "rooms:update"
    };
    let user_id = require_permission_helper(&pool, &headers, required_perm).await?;
    handlers::update_room_handler(State(pool), user_id, path, Json(input)).await
}

async fn delete_room_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:write").await?;
    handlers::delete_room_handler(State(pool), user_id, path).await
}

async fn get_room_types(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::RoomType>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    handlers::get_room_types_handler(State(pool)).await
}

async fn get_all_room_types(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::RoomType>>, ApiError> {
    handlers::get_all_room_types_handler(State(pool), headers).await
}

async fn get_room_type(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<models::RoomType>, ApiError> {
    handlers::get_room_type_handler(State(pool), path, headers).await
}

async fn create_room_type(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::RoomTypeCreateInput>,
) -> Result<Json<models::RoomType>, ApiError> {
    handlers::create_room_type_handler(State(pool), headers, Json(input)).await
}

async fn update_room_type(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
    Json(input): Json<models::RoomTypeUpdateInput>,
) -> Result<Json<models::RoomType>, ApiError> {
    handlers::update_room_type_handler(State(pool), path, headers, Json(input)).await
}

async fn upload_room_type_image(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    multipart: axum::extract::Multipart,
) -> Result<Json<models::RoomType>, ApiError> {
    handlers::upload_room_type_image_handler(State(pool), headers, path, multipart).await
}

async fn delete_room_type(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    handlers::delete_room_type_handler(State(pool), path, headers).await
}

async fn get_room_reviews(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<String>,
) -> Result<Json<Vec<models::GuestReview>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    handlers::get_room_reviews_handler(State(pool), path).await
}

async fn update_room_status(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
    Json(input): Json<models::RoomStatusUpdateInput>,
) -> Result<Json<models::Room>, ApiError> {
    handlers::update_room_status_handler(State(pool), path, headers, Json(input)).await
}

async fn create_room_event(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
    Json(input): Json<models::RoomEventInput>,
) -> Result<Json<models::RoomEvent>, ApiError> {
    handlers::create_room_event_handler(State(pool), path, headers, Json(input)).await
}

async fn get_room_detailed(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<models::RoomDetailedStatus>, ApiError> {
    handlers::get_room_detailed_status_handler(State(pool), path, headers).await
}

async fn get_room_history(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    handlers::get_room_history_handler(State(pool), path, headers).await
}

async fn end_maintenance(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<models::Room>, ApiError> {
    handlers::end_maintenance_handler(State(pool), path, headers).await
}

async fn end_cleaning(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    handlers::end_cleaning_handler(State(pool), path, headers).await
}

async fn sync_room_statuses(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    handlers::sync_room_statuses_handler(State(pool), headers).await
}

async fn execute_room_change(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    handlers::execute_room_change_handler(State(pool), path, headers, Json(input)).await
}

async fn get_room_change_history(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    handlers::get_room_change_history_handler(State(pool), headers, query).await
}

// ==================== OCCUPANCY ROUTES ====================
// Automatic occupancy derived from bookings - no manual input

async fn get_all_room_occupancy(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::RoomCurrentOccupancy>>, ApiError> {
    handlers::get_all_room_occupancy_handler(State(pool), headers).await
}

async fn get_room_occupancy(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<models::RoomCurrentOccupancy>, ApiError> {
    handlers::get_room_occupancy_handler(State(pool), path, headers).await
}

async fn get_hotel_occupancy_summary(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<models::HotelOccupancySummary>, ApiError> {
    handlers::get_hotel_occupancy_summary_handler(State(pool), headers).await
}

async fn get_occupancy_by_room_type(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::OccupancyByRoomType>>, ApiError> {
    handlers::get_occupancy_by_room_type_handler(State(pool), headers).await
}

async fn get_rooms_with_occupancy(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::RoomWithOccupancy>>, ApiError> {
    handlers::get_rooms_with_occupancy_handler(State(pool), headers).await
}

// ==================== Room blocks (OOO / OOS / holds) ====================

async fn list_room_blocks(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<models::ListRoomBlocksQuery>,
) -> Result<Json<Vec<models::RoomBlockWithDetails>>, ApiError> {
    handlers::list_room_blocks_handler(State(pool), headers, query).await
}

async fn create_room_block(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::CreateRoomBlockInput>,
) -> Result<Json<models::RoomBlockWithDetails>, ApiError> {
    handlers::create_room_block_handler(State(pool), headers, Json(input)).await
}

async fn release_room_block(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<models::RoomBlockWithDetails>, ApiError> {
    handlers::release_room_block_handler(State(pool), path, headers).await
}

async fn delete_room_block(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    handlers::delete_room_block_handler(State(pool), path, headers).await
}

// ==================== Bulk room-type prices ====================
// Restricted to `rooms:manage` (manager / admin) so housekeeping (`rooms:update`
// for cleaning state transitions) cannot inspect or alter rate pricing.

async fn bulk_price_preview(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<bulk_prices::BulkPriceRequest>,
) -> Result<Json<bulk_prices::BulkPricePreview>, ApiError> {
    require_permission_helper(&pool, &headers, "rooms:manage").await?;
    Ok(Json(bulk_prices::preview(&pool, &input).await?))
}

async fn bulk_price_update(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<bulk_prices::BulkPriceRequest>,
) -> Result<Json<bulk_prices::BulkPriceResult>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:manage").await?;
    Ok(Json(bulk_prices::apply(&pool, user_id, &input).await?))
}

#[derive(serde::Deserialize)]
struct BulkRevertInput {
    reason: Option<String>,
}

async fn bulk_price_revert(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<BulkRevertInput>,
) -> Result<Json<bulk_prices::LastBulkPriceChange>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:manage").await?;
    Ok(Json(
        bulk_prices::revert_last(&pool, user_id, &input.reason).await?,
    ))
}

async fn bulk_price_last(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Option<bulk_prices::LastBulkPriceChange>>, ApiError> {
    require_permission_helper(&pool, &headers, "rooms:manage").await?;
    Ok(Json(bulk_prices::last_change(&pool).await?))
}

async fn bulk_room_status(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::BulkRoomStatusInput>,
) -> Result<Json<models::BulkRoomStatusResult>, ApiError> {
    handlers::bulk_room_status_handler(State(pool), headers, Json(input)).await
}

async fn list_amenities(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<models::AmenityListQuery>,
) -> Result<Json<Vec<models::Amenity>>, ApiError> {
    handlers::list_amenities_handler(State(pool), headers, query).await
}

async fn create_amenity(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::AmenityCreateInput>,
) -> Result<Json<models::Amenity>, ApiError> {
    handlers::create_amenity_handler(State(pool), headers, Json(input)).await
}

async fn update_amenity(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
    Json(input): Json<models::AmenityUpdateInput>,
) -> Result<Json<models::Amenity>, ApiError> {
    handlers::update_amenity_handler(State(pool), path, headers, Json(input)).await
}

async fn delete_amenity(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    handlers::delete_amenity_handler(State(pool), path, headers).await
}

async fn get_room_type_amenities(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::RoomTypeAmenity>>, ApiError> {
    handlers::get_room_type_amenities_handler(State(pool), path, headers).await
}

async fn replace_room_type_amenities(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
    Json(input): Json<models::ReplaceRoomTypeAmenitiesInput>,
) -> Result<Json<Vec<models::RoomTypeAmenity>>, ApiError> {
    handlers::replace_room_type_amenities_handler(State(pool), path, headers, Json(input)).await
}

async fn get_room_amenities(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<models::RoomAmenitiesResponse>, ApiError> {
    handlers::get_room_amenities_handler(State(pool), path, headers).await
}

async fn replace_room_amenities(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
    Json(input): Json<models::ReplaceRoomAmenitiesInput>,
) -> Result<Json<models::RoomAmenitiesResponse>, ApiError> {
    handlers::replace_room_amenities_handler(State(pool), path, headers, Json(input)).await
}
