//! System settings handlers
//!
//! Handles system configuration and settings management.

use super::models::*;
use super::service as settings_service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use axum::{
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{Json, Response},
};

/// Get all system settings, optionally narrowed to one category
pub async fn get_system_settings_handler(
    State(pool): State<DbPool>,
    axum::extract::Query(query): axum::extract::Query<SettingsListQuery>,
) -> Result<Json<Vec<SystemSetting>>, ApiError> {
    Ok(Json(
        settings_service::list_system_settings(&pool, query.category.as_deref()).await?,
    ))
}

/// Get the publicly readable settings (no authentication required)
pub async fn get_public_settings_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (body_bytes, etag) = match crate::core::settings_cache::get_public_settings_cached() {
        Some(cached) => cached,
        None => {
            let settings = settings_service::list_public_settings(&pool).await?;
            let encoded = serde_json::to_vec(&settings).map_err(|e| {
                ApiError::Internal(format!("Failed to serialize public settings: {e}"))
            })?;
            let bytes = axum::body::Bytes::from(encoded);
            let etag = crate::core::settings_cache::store_public_settings_cached(bytes.clone());
            (bytes, etag)
        }
    };

    const CACHE_CONTROL: &str = "public, max-age=30, stale-while-revalidate=300";
    if let Some(inm) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        && crate::core::settings_cache::etag_matches_if_none_match(inm, &etag)
    {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, &etag)
            .header(header::CACHE_CONTROL, CACHE_CONTROL)
            .body(Body::empty())
            .map_err(|e| ApiError::Internal(format!("Failed to build 304 response: {e}")));
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ETAG, &etag)
        .header(header::CACHE_CONTROL, CACHE_CONTROL)
        .body(Body::from(body_bytes))
        .map_err(|e| ApiError::Internal(format!("Failed to build public settings response: {e}")))
}

/// Update a system setting by key
pub async fn update_system_setting_handler(
    State(pool): State<DbPool>,
    Path(key): Path<String>,
    user_id: i64,
    Json(input): Json<SystemSettingUpdate>,
) -> Result<Json<SystemSetting>, ApiError> {
    Ok(Json(
        settings_service::update_system_setting(&pool, &key, input, user_id).await?,
    ))
}

/// Reset a system setting to its recorded default
pub async fn reset_system_setting_handler(
    State(pool): State<DbPool>,
    Path(key): Path<String>,
    user_id: i64,
) -> Result<Json<SystemSetting>, ApiError> {
    Ok(Json(
        settings_service::reset_system_setting(&pool, &key, user_id).await?,
    ))
}

/// Get available rate codes from settings
pub async fn get_rate_codes_handler(
    State(pool): State<DbPool>,
) -> Result<Json<RateCodesResponse>, ApiError> {
    Ok(Json(settings_service::get_rate_codes(&pool).await?))
}

/// Get available market codes from settings
pub async fn get_market_codes_handler(
    State(pool): State<DbPool>,
) -> Result<Json<MarketCodesResponse>, ApiError> {
    Ok(Json(settings_service::get_market_codes(&pool).await?))
}

/// Process auto check-in and late checkout based on system settings
pub async fn process_auto_checkin_checkout_handler(
    State(pool): State<DbPool>,
) -> Result<Json<serde_json::Value>, ApiError> {
    Ok(Json(
        settings_service::process_auto_checkin_checkout(&pool).await?,
    ))
}

pub async fn list_seasonal_schedules_handler(
    State(pool): State<DbPool>,
) -> Result<Json<Vec<SeasonalThemeSchedule>>, ApiError> {
    Ok(Json(
        settings_service::list_seasonal_schedules(&pool).await?,
    ))
}

pub async fn create_seasonal_schedule_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Json(input): Json<CreateSeasonalScheduleInput>,
) -> Result<Json<SeasonalThemeSchedule>, ApiError> {
    Ok(Json(
        settings_service::create_seasonal_schedule(&pool, input, user_id).await?,
    ))
}

pub async fn update_seasonal_schedule_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    user_id: i64,
    Json(input): Json<UpdateSeasonalScheduleInput>,
) -> Result<Json<SeasonalThemeSchedule>, ApiError> {
    Ok(Json(
        settings_service::update_seasonal_schedule(&pool, id, input, user_id).await?,
    ))
}

pub async fn delete_seasonal_schedule_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    user_id: i64,
) -> Result<Json<serde_json::Value>, ApiError> {
    settings_service::delete_seasonal_schedule(&pool, id, user_id).await?;
    Ok(Json(serde_json::json!({ "deleted": true, "id": id })))
}

pub async fn apply_seasonal_presets_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Json(input): Json<ApplySeasonalPresetsInput>,
) -> Result<Json<ApplySeasonalPresetsResult>, ApiError> {
    Ok(Json(
        settings_service::apply_seasonal_presets(&pool, input.year, user_id).await?,
    ))
}
