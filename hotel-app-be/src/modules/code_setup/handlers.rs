//! HTTP handlers for master code setup (`code_groups` & `code_items`).

use super::models::*;
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
};

pub async fn get_public_codes_handler(
    State(pool): State<DbPool>,
    Query(query): Query<PublicCodesQuery>,
) -> Result<Json<PublicCodesMap>, ApiError> {
    Ok(Json(
        service::get_public_codes(&pool, query.locale.as_deref()).await?,
    ))
}

pub async fn list_groups_handler(
    State(pool): State<DbPool>,
) -> Result<Json<Vec<CodeGroupSummary>>, ApiError> {
    Ok(Json(service::list_groups(&pool).await?))
}

pub async fn create_group_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Json(input): Json<CreateCodeGroupInput>,
) -> Result<(StatusCode, Json<CodeGroup>), ApiError> {
    let created = service::create_group(&pool, input, user_id).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_group_handler(
    State(pool): State<DbPool>,
    Path(group_code): Path<String>,
    user_id: i64,
    Json(input): Json<UpdateCodeGroupInput>,
) -> Result<Json<CodeGroup>, ApiError> {
    Ok(Json(
        service::update_group(&pool, &group_code, input, user_id).await?,
    ))
}

pub async fn list_items_handler(
    State(pool): State<DbPool>,
    Path(group_code): Path<String>,
    Query(query): Query<CodeItemsQuery>,
) -> Result<Json<Vec<CodeItem>>, ApiError> {
    let include_inactive = query.include_inactive.unwrap_or(false);
    Ok(Json(
        service::list_items(&pool, &group_code, include_inactive, query.as_of).await?,
    ))
}

pub async fn create_item_handler(
    State(pool): State<DbPool>,
    Path(group_code): Path<String>,
    user_id: i64,
    Json(input): Json<CreateCodeItemInput>,
) -> Result<(StatusCode, Json<CodeItem>), ApiError> {
    let created = service::create_item(&pool, &group_code, input, user_id).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_item_handler(
    State(pool): State<DbPool>,
    Path((group_code, id)): Path<(String, i64)>,
    user_id: i64,
    Json(input): Json<UpdateCodeItemInput>,
) -> Result<Json<CodeItem>, ApiError> {
    Ok(Json(
        service::update_item(&pool, &group_code, id, input, user_id).await?,
    ))
}

pub async fn reorder_items_handler(
    State(pool): State<DbPool>,
    Path(group_code): Path<String>,
    user_id: i64,
    Json(input): Json<ReorderCodeItemsInput>,
) -> Result<Json<Vec<CodeItem>>, ApiError> {
    Ok(Json(
        service::reorder_items(&pool, &group_code, input, user_id).await?,
    ))
}

pub async fn delete_item_handler(
    State(pool): State<DbPool>,
    Path((group_code, id)): Path<(String, i64)>,
    user_id: i64,
) -> Result<StatusCode, ApiError> {
    service::delete_item(&pool, &group_code, id, user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
