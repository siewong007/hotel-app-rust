//! System settings routes
//!
//! Routes for system configuration and settings.

use super::handlers;
use super::models;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{require_auth, require_permission_helper};
use axum::{
    Router,
    extract::{Path, State},
    http::HeaderMap,
    response::{Json, Response},
    routing::{get, patch, post},
};

/// Create settings routes
pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/settings", get(get_settings))
        .route("/settings/public", get(get_public_settings))
        .route(
            "/settings/seasonal-schedules",
            get(list_seasonal_schedules).post(create_seasonal_schedule),
        )
        .route(
            "/settings/seasonal-schedules/apply-presets",
            post(apply_seasonal_presets),
        )
        .route(
            "/settings/seasonal-schedules/{id}",
            patch(update_seasonal_schedule).delete(delete_seasonal_schedule),
        )
        .route("/settings/{key}", patch(update_setting))
        .route("/settings/{key}/reset", post(reset_setting))
        .route("/system/process-checkins", post(process_checkins))
}

/// Unauthenticated: returns only the settings the schema marks `is_public`
/// (hotel name, address, phone, email, check-in/out times, currency and the
/// public code lists). The login and register screens render before any token
/// exists, so a permission-gated read can never give them the configured hotel
/// identity — without this they fall back to the frontend's built-in defaults.
async fn get_public_settings(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    handlers::get_public_settings_handler(State(pool), headers).await
}

async fn get_settings(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: axum::extract::Query<models::SettingsListQuery>,
) -> Result<Json<Vec<models::SystemSetting>>, ApiError> {
    require_permission_helper(&pool, &headers, "settings:read").await?;
    handlers::get_system_settings_handler(State(pool), query).await
}

async fn update_setting(
    State(pool): State<DbPool>,
    path: Path<String>,
    headers: HeaderMap,
    Json(input): Json<models::SystemSettingUpdate>,
) -> Result<Json<models::SystemSetting>, ApiError> {
    let user_id = require_auth(&headers).await?;
    super::service::authorize_setting_editor(&pool, user_id, path.as_str()).await?;
    handlers::update_system_setting_handler(State(pool), path, user_id, Json(input)).await
}

async fn reset_setting(
    State(pool): State<DbPool>,
    path: Path<String>,
    headers: HeaderMap,
) -> Result<Json<models::SystemSetting>, ApiError> {
    let user_id = require_auth(&headers).await?;
    super::service::authorize_setting_editor(&pool, user_id, path.as_str()).await?;
    handlers::reset_system_setting_handler(State(pool), path, user_id).await
}

async fn process_checkins(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let _user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::process_auto_checkin_checkout_handler(State(pool)).await
}

async fn authorize_schedule_reader(pool: &DbPool, headers: &HeaderMap) -> Result<i64, ApiError> {
    let user_id = require_auth(headers).await?;
    if crate::core::auth::AuthService::check_permission(pool, user_id, "settings:read")
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?
    {
        return Ok(user_id);
    }
    super::service::authorize_seasonal_manager(pool, user_id).await?;
    Ok(user_id)
}

async fn list_seasonal_schedules(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::SeasonalThemeSchedule>>, ApiError> {
    authorize_schedule_reader(&pool, &headers).await?;
    handlers::list_seasonal_schedules_handler(State(pool)).await
}

async fn create_seasonal_schedule(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::CreateSeasonalScheduleInput>,
) -> Result<Json<models::SeasonalThemeSchedule>, ApiError> {
    let user_id = require_auth(&headers).await?;
    super::service::authorize_seasonal_manager(&pool, user_id).await?;
    handlers::create_seasonal_schedule_handler(State(pool), user_id, Json(input)).await
}

async fn update_seasonal_schedule(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
    Json(input): Json<models::UpdateSeasonalScheduleInput>,
) -> Result<Json<models::SeasonalThemeSchedule>, ApiError> {
    let user_id = require_auth(&headers).await?;
    super::service::authorize_seasonal_manager(&pool, user_id).await?;
    handlers::update_seasonal_schedule_handler(State(pool), path, user_id, Json(input)).await
}

async fn delete_seasonal_schedule(
    State(pool): State<DbPool>,
    path: Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_auth(&headers).await?;
    super::service::authorize_seasonal_manager(&pool, user_id).await?;
    handlers::delete_seasonal_schedule_handler(State(pool), path, user_id).await
}

async fn apply_seasonal_presets(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::ApplySeasonalPresetsInput>,
) -> Result<Json<models::ApplySeasonalPresetsResult>, ApiError> {
    let user_id = require_auth(&headers).await?;
    super::service::authorize_seasonal_manager(&pool, user_id).await?;
    handlers::apply_seasonal_presets_handler(State(pool), user_id, Json(input)).await
}
