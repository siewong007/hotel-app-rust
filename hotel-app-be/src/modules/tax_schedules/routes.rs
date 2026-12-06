//! Routes for effective-dated tax rate schedules (`tax_rate_schedules`).

use super::{handlers, models};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{require_any_permission_helper, require_permission_helper};
use axum::{
    Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Json,
    routing::{get, patch},
};

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/tax-schedules", get(list_schedules).post(create_schedule))
        .route("/tax-schedules/preview", get(preview_stay))
        .route("/tax-schedules/{id}", patch(update_schedule))
}

async fn list_schedules(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<models::TaxSchedulesQuery>,
) -> Result<Json<Vec<models::TaxRateSchedule>>, ApiError> {
    require_permission_helper(&pool, &headers, "settings:read").await?;
    handlers::list_schedules_handler(State(pool), query).await
}

async fn create_schedule(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::CreateTaxScheduleInput>,
) -> Result<(StatusCode, Json<models::TaxRateSchedule>), ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::create_schedule_handler(State(pool), user_id, Json(input)).await
}

async fn update_schedule(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
    Json(input): Json<models::UpdateTaxScheduleInput>,
) -> Result<Json<models::TaxRateSchedule>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::update_schedule_handler(State(pool), path, user_id, Json(input)).await
}

async fn preview_stay(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<models::TaxStayPreviewQuery>,
) -> Result<Json<models::TaxStayPreview>, ApiError> {
    require_any_permission_helper(&pool, &headers, &["bookings:read", "settings:read"]).await?;
    handlers::preview_stay_handler(State(pool), query).await
}
