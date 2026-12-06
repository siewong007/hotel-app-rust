//! Routes for master code setup (`code_groups` & `code_items`).

use super::{handlers, models};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{require_auth, require_permission_helper};
use axum::{
    Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Json,
    routing::{get, patch, post},
};

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/codes/public", get(get_public_codes))
        .route("/codes/groups", get(list_groups).post(create_group))
        .route("/codes/groups/{group_code}", patch(update_group))
        .route(
            "/codes/groups/{group_code}/items",
            get(list_items).post(create_item),
        )
        .route(
            "/codes/groups/{group_code}/items/reorder",
            post(reorder_items),
        )
        .route(
            "/codes/groups/{group_code}/items/{id}",
            patch(update_item).delete(delete_item),
        )
}

async fn get_public_codes(
    State(pool): State<DbPool>,
    query: Query<models::PublicCodesQuery>,
) -> Result<Json<models::PublicCodesMap>, ApiError> {
    handlers::get_public_codes_handler(State(pool), query).await
}

async fn list_groups(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::CodeGroupSummary>>, ApiError> {
    require_permission_helper(&pool, &headers, "settings:read").await?;
    handlers::list_groups_handler(State(pool)).await
}

async fn create_group(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::CreateCodeGroupInput>,
) -> Result<(StatusCode, Json<models::CodeGroup>), ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::create_group_handler(State(pool), user_id, Json(input)).await
}

async fn update_group(
    State(pool): State<DbPool>,
    path: Path<String>,
    headers: HeaderMap,
    Json(input): Json<models::UpdateCodeGroupInput>,
) -> Result<Json<models::CodeGroup>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::update_group_handler(State(pool), path, user_id, Json(input)).await
}

async fn list_items(
    State(pool): State<DbPool>,
    path: Path<String>,
    headers: HeaderMap,
    query: Query<models::CodeItemsQuery>,
) -> Result<Json<Vec<models::CodeItem>>, ApiError> {
    require_permission_helper(&pool, &headers, "settings:read").await?;
    handlers::list_items_handler(State(pool), path, query).await
}

async fn create_item(
    State(pool): State<DbPool>,
    path: Path<String>,
    headers: HeaderMap,
    Json(input): Json<models::CreateCodeItemInput>,
) -> Result<(StatusCode, Json<models::CodeItem>), ApiError> {
    let user_id = require_auth(&headers).await?;
    handlers::create_item_handler(State(pool), path, user_id, Json(input)).await
}

async fn update_item(
    State(pool): State<DbPool>,
    path: Path<(String, i64)>,
    headers: HeaderMap,
    Json(input): Json<models::UpdateCodeItemInput>,
) -> Result<Json<models::CodeItem>, ApiError> {
    let user_id = require_auth(&headers).await?;
    handlers::update_item_handler(State(pool), path, user_id, Json(input)).await
}

async fn reorder_items(
    State(pool): State<DbPool>,
    path: Path<String>,
    headers: HeaderMap,
    Json(input): Json<models::ReorderCodeItemsInput>,
) -> Result<Json<Vec<models::CodeItem>>, ApiError> {
    let user_id = require_auth(&headers).await?;
    handlers::reorder_items_handler(State(pool), path, user_id, Json(input)).await
}

async fn delete_item(
    State(pool): State<DbPool>,
    path: Path<(String, i64)>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::delete_item_handler(State(pool), path, user_id).await
}
