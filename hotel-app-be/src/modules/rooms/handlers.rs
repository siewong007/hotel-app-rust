//! Room handlers
//!
//! Thin HTTP-facing wrappers for room workflows.

use super::service as room_service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::*;
use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Json,
};

pub async fn get_rooms_handler(
    State(pool): State<DbPool>,
) -> Result<Json<Vec<RoomWithRating>>, ApiError> {
    room_service::get_rooms_handler(State(pool)).await
}

pub async fn search_rooms_handler(
    State(pool): State<DbPool>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Vec<RoomWithRating>>, ApiError> {
    room_service::search_rooms_handler(State(pool), Query(query)).await
}

pub async fn update_room_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Path(room_id): Path<i64>,
    Json(input): Json<RoomUpdateInput>,
) -> Result<Json<Room>, ApiError> {
    room_service::update_room_handler(State(pool), user_id, Path(room_id), Json(input)).await
}

pub async fn create_room_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Json(input): Json<RoomCreateInput>,
) -> Result<Json<Room>, ApiError> {
    room_service::create_room_handler(State(pool), user_id, Json(input)).await
}

pub async fn delete_room_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Path(room_id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    room_service::delete_room_handler(State(pool), user_id, Path(room_id)).await
}

pub async fn get_room_types_handler(
    State(pool): State<DbPool>,
) -> Result<Json<Vec<RoomType>>, ApiError> {
    room_service::get_room_types_handler(State(pool)).await
}

pub async fn get_all_room_types_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<RoomType>>, ApiError> {
    room_service::get_all_room_types_handler(State(pool), headers).await
}

pub async fn get_room_type_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomType>, ApiError> {
    room_service::get_room_type_handler(State(pool), Path(id), headers).await
}

pub async fn create_room_type_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<RoomTypeCreateInput>,
) -> Result<Json<RoomType>, ApiError> {
    room_service::create_room_type_handler(State(pool), headers, Json(input)).await
}

pub async fn update_room_type_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<RoomTypeUpdateInput>,
) -> Result<Json<RoomType>, ApiError> {
    room_service::update_room_type_handler(State(pool), Path(id), headers, Json(input)).await
}

/// POST /room-types/{id}/images — staff photo upload for a room type.
pub async fn upload_room_type_image_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    multipart: axum::extract::Multipart,
) -> Result<Json<RoomType>, ApiError> {
    room_service::upload_room_type_image_handler(State(pool), headers, Path(id), multipart).await
}

pub async fn delete_room_type_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    room_service::delete_room_type_handler(State(pool), Path(id), headers).await
}

pub async fn update_room_status_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<RoomStatusUpdateInput>,
) -> Result<Json<Room>, ApiError> {
    room_service::update_room_status_handler(State(pool), Path(room_id), headers, Json(input)).await
}

pub async fn end_maintenance_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<Room>, ApiError> {
    room_service::end_maintenance_handler(State(pool), Path(room_id), headers).await
}

pub async fn end_cleaning_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    room_service::end_cleaning_handler(State(pool), Path(room_id), headers).await
}

pub async fn sync_room_statuses_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    room_service::sync_room_statuses_handler(State(pool), headers).await
}

pub async fn execute_room_change_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    room_service::execute_room_change_handler(State(pool), Path(room_id), headers, Json(input))
        .await
}

pub async fn get_room_change_history_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    room_service::get_room_change_history_handler(State(pool), headers, Query(params)).await
}

pub async fn create_room_event_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<RoomEventInput>,
) -> Result<Json<RoomEvent>, ApiError> {
    room_service::create_room_event_handler(State(pool), Path(room_id), headers, Json(input)).await
}

pub async fn get_room_detailed_status_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomDetailedStatus>, ApiError> {
    room_service::get_room_detailed_status_handler(State(pool), Path(room_id), headers).await
}

pub async fn get_room_history_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    room_service::get_room_history_handler(State(pool), Path(room_id), headers).await
}

pub async fn get_room_reviews_handler(
    State(pool): State<DbPool>,
    Path(room_type): Path<String>,
) -> Result<Json<Vec<GuestReview>>, ApiError> {
    room_service::get_room_reviews_handler(State(pool), Path(room_type)).await
}

pub async fn get_all_room_occupancy_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<RoomCurrentOccupancy>>, ApiError> {
    room_service::get_all_room_occupancy_handler(State(pool), headers).await
}

pub async fn get_room_occupancy_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomCurrentOccupancy>, ApiError> {
    room_service::get_room_occupancy_handler(State(pool), Path(room_id), headers).await
}

pub async fn get_hotel_occupancy_summary_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<HotelOccupancySummary>, ApiError> {
    room_service::get_hotel_occupancy_summary_handler(State(pool), headers).await
}

pub async fn get_occupancy_by_room_type_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<OccupancyByRoomType>>, ApiError> {
    room_service::get_occupancy_by_room_type_handler(State(pool), headers).await
}

pub async fn get_rooms_with_occupancy_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<RoomWithOccupancy>>, ApiError> {
    room_service::get_rooms_with_occupancy_handler(State(pool), headers).await
}

pub async fn list_room_blocks_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Query(query): Query<ListRoomBlocksQuery>,
) -> Result<Json<Vec<RoomBlockWithDetails>>, ApiError> {
    room_service::list_room_blocks_handler(State(pool), headers, Query(query)).await
}

pub async fn create_room_block_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<CreateRoomBlockInput>,
) -> Result<Json<RoomBlockWithDetails>, ApiError> {
    room_service::create_room_block_handler(State(pool), headers, Json(input)).await
}

pub async fn release_room_block_handler(
    State(pool): State<DbPool>,
    Path(block_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomBlockWithDetails>, ApiError> {
    room_service::release_room_block_handler(State(pool), Path(block_id), headers).await
}

pub async fn delete_room_block_handler(
    State(pool): State<DbPool>,
    Path(block_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    room_service::delete_room_block_handler(State(pool), Path(block_id), headers).await
}

pub async fn bulk_room_status_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<BulkRoomStatusInput>,
) -> Result<Json<BulkRoomStatusResult>, ApiError> {
    room_service::bulk_room_status_handler(State(pool), headers, Json(input)).await
}

pub async fn list_amenities_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Query(query): Query<AmenityListQuery>,
) -> Result<Json<Vec<Amenity>>, ApiError> {
    room_service::list_amenities_handler(State(pool), headers, Query(query)).await
}

pub async fn create_amenity_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<AmenityCreateInput>,
) -> Result<Json<Amenity>, ApiError> {
    room_service::create_amenity_handler(State(pool), headers, Json(input)).await
}

pub async fn update_amenity_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<AmenityUpdateInput>,
) -> Result<Json<Amenity>, ApiError> {
    room_service::update_amenity_handler(State(pool), Path(id), headers, Json(input)).await
}

pub async fn delete_amenity_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    room_service::delete_amenity_handler(State(pool), Path(id), headers).await
}

pub async fn get_room_type_amenities_handler(
    State(pool): State<DbPool>,
    Path(room_type_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<Vec<RoomTypeAmenity>>, ApiError> {
    room_service::get_room_type_amenities_handler(State(pool), Path(room_type_id), headers).await
}

pub async fn replace_room_type_amenities_handler(
    State(pool): State<DbPool>,
    Path(room_type_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<ReplaceRoomTypeAmenitiesInput>,
) -> Result<Json<Vec<RoomTypeAmenity>>, ApiError> {
    room_service::replace_room_type_amenities_handler(
        State(pool),
        Path(room_type_id),
        headers,
        Json(input),
    )
    .await
}

pub async fn get_room_amenities_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomAmenitiesResponse>, ApiError> {
    room_service::get_room_amenities_handler(State(pool), Path(room_id), headers).await
}

pub async fn replace_room_amenities_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<ReplaceRoomAmenitiesInput>,
) -> Result<Json<RoomAmenitiesResponse>, ApiError> {
    room_service::replace_room_amenities_handler(State(pool), Path(room_id), headers, Json(input))
        .await
}
