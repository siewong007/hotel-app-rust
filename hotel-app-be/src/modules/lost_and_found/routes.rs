//! Lost & Found management routes.

use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
    routing::{get, post},
};
use serde_json::Value;

use super::handlers;
use super::models::{
    ClaimLostAndFoundRequest, CreateLostAndFoundRequest, DisposeLostAndFoundRequest,
    ListLostAndFoundQuery, LostAndFoundItem, LostAndFoundListResponse, LostAndFoundSummary,
    ShipLostAndFoundRequest, UpdateLostAndFoundRequest,
};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{require_any_permission_helper, require_permission_helper};

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/lost-and-found", get(list_items).post(create_item))
        .route("/lost-and-found/summary", get(summary))
        .route(
            "/lost-and-found/{id}",
            get(get_item).patch(update_item).delete(delete_item),
        )
        .route("/lost-and-found/{id}/claim", post(claim_item))
        .route("/lost-and-found/{id}/ship", post(ship_item))
        .route("/lost-and-found/{id}/dispose", post(dispose_item))
}

async fn list_items(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<ListLostAndFoundQuery>,
) -> Result<Json<LostAndFoundListResponse>, ApiError> {
    require_any_permission_helper(&pool, &headers, &["bookings:read", "housekeeping:read"]).await?;
    handlers::list_handler(State(pool), query).await
}

async fn summary(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<LostAndFoundSummary>, ApiError> {
    require_any_permission_helper(&pool, &headers, &["bookings:read", "housekeeping:read"]).await?;
    handlers::summary_handler(State(pool)).await
}

async fn get_item(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    require_any_permission_helper(&pool, &headers, &["bookings:read", "housekeeping:read"]).await?;
    handlers::get_handler(State(pool), Path(id)).await
}

async fn create_item(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<CreateLostAndFoundRequest>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    let user_id =
        require_any_permission_helper(&pool, &headers, &["bookings:update", "housekeeping:update"])
            .await?;
    handlers::create_handler(State(pool), Extension(user_id), Json(input)).await
}

async fn update_item(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<UpdateLostAndFoundRequest>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    let user_id =
        require_any_permission_helper(&pool, &headers, &["bookings:update", "housekeeping:update"])
            .await?;
    handlers::update_handler(State(pool), Extension(user_id), Path(id), Json(input)).await
}

async fn claim_item(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<ClaimLostAndFoundRequest>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    let user_id =
        require_any_permission_helper(&pool, &headers, &["bookings:update", "housekeeping:update"])
            .await?;
    handlers::claim_handler(State(pool), Extension(user_id), Path(id), Json(input)).await
}

async fn ship_item(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<ShipLostAndFoundRequest>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    let user_id =
        require_any_permission_helper(&pool, &headers, &["bookings:update", "housekeeping:update"])
            .await?;
    handlers::ship_handler(State(pool), Extension(user_id), Path(id), Json(input)).await
}

async fn dispose_item(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    input: Option<Json<DisposeLostAndFoundRequest>>,
) -> Result<Json<LostAndFoundItem>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:manage").await?;
    handlers::dispose_handler(State(pool), Extension(user_id), Path(id), input).await
}

async fn delete_item(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:manage").await?;
    handlers::delete_handler(State(pool), Extension(user_id), Path(id)).await
}
