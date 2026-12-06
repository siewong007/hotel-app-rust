//! HTTP handlers for effective-dated tax rate schedules.

use super::models::*;
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
};

pub async fn list_schedules_handler(
    State(pool): State<DbPool>,
    Query(query): Query<TaxSchedulesQuery>,
) -> Result<Json<Vec<TaxRateSchedule>>, ApiError> {
    let active_only = query.active_only.unwrap_or(false);
    Ok(Json(
        service::list_schedules(&pool, query.tax_code.as_deref(), active_only).await?,
    ))
}

pub async fn create_schedule_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Json(input): Json<CreateTaxScheduleInput>,
) -> Result<(StatusCode, Json<TaxRateSchedule>), ApiError> {
    let created = service::create_schedule(&pool, input, user_id).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_schedule_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    user_id: i64,
    Json(input): Json<UpdateTaxScheduleInput>,
) -> Result<Json<TaxRateSchedule>, ApiError> {
    Ok(Json(
        service::update_schedule(&pool, id, input, user_id).await?,
    ))
}

pub async fn preview_stay_handler(
    State(pool): State<DbPool>,
    Query(query): Query<TaxStayPreviewQuery>,
) -> Result<Json<TaxStayPreview>, ApiError> {
    Ok(Json(
        service::preview_stay(&pool, query.check_in, query.check_out).await?,
    ))
}
