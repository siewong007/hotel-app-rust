//! HTTP handlers for Lost & Found management.

use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use serde_json::{Value, json};

use super::models::{
    ClaimLostAndFoundRequest, CreateLostAndFoundRequest, DisposeLostAndFoundRequest,
    ListLostAndFoundQuery, LostAndFoundItem, LostAndFoundListResponse, LostAndFoundSummary,
    ShipLostAndFoundRequest, UpdateLostAndFoundRequest,
};
use super::service::LostAndFoundService;
use crate::core::db::DbPool;
use crate::core::error::ApiError;

pub async fn list_handler(
    State(pool): State<DbPool>,
    Query(query): Query<ListLostAndFoundQuery>,
) -> Result<Json<LostAndFoundListResponse>, ApiError> {
    Ok(Json(LostAndFoundService::list(&pool, query).await?))
}

pub async fn summary_handler(
    State(pool): State<DbPool>,
) -> Result<Json<LostAndFoundSummary>, ApiError> {
    Ok(Json(LostAndFoundService::summary(&pool).await?))
}

pub async fn get_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    Ok(Json(LostAndFoundService::get(&pool, id).await?))
}

pub async fn create_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Json(input): Json<CreateLostAndFoundRequest>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    Ok(Json(
        LostAndFoundService::create(&pool, user_id, input).await?,
    ))
}

pub async fn update_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateLostAndFoundRequest>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    Ok(Json(
        LostAndFoundService::update(&pool, user_id, id, input).await?,
    ))
}

pub async fn claim_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
    Json(input): Json<ClaimLostAndFoundRequest>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    Ok(Json(
        LostAndFoundService::claim(&pool, user_id, id, input).await?,
    ))
}

pub async fn ship_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
    Json(input): Json<ShipLostAndFoundRequest>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    Ok(Json(
        LostAndFoundService::ship(&pool, user_id, id, input).await?,
    ))
}

pub async fn dispose_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
    input: Option<Json<DisposeLostAndFoundRequest>>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    let payload = input
        .map(|Json(v)| v)
        .unwrap_or(DisposeLostAndFoundRequest {
            disposal_notes: None,
        });
    Ok(Json(
        LostAndFoundService::dispose(&pool, user_id, id, payload).await?,
    ))
}

pub async fn delete_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    LostAndFoundService::delete(&pool, user_id, id).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Lost & found item deleted successfully"
    })))
}
