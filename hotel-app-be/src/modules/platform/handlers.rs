//! HTTP handlers and fail-closed `X-Platform-Token` guard for `vps-core` probes.

use axum::{Json, extract::State, http::HeaderMap};
use constant_time_eq::constant_time_eq;

use super::models::{
    PLATFORM_TOKEN_HEADER, PlatformHealthReport, PlatformManifest, PlatformSummaryReport,
};
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;

fn configured_platform_token() -> Option<String> {
    crate::core::config::try_get()
        .and_then(|c| c.platform_hub_token.clone())
        .or_else(|| std::env::var("PLATFORM_HUB_TOKEN").ok())
}

/// Fail closed unless `expected` is configured and matches `X-Platform-Token`
/// in constant time.
pub fn verify_platform_token_with(
    headers: &HeaderMap,
    expected: Option<&str>,
) -> Result<(), ApiError> {
    let Some(expected) = expected.map(str::trim).filter(|t| !t.is_empty()) else {
        return Err(ApiError::ServiceUnavailable(
            "Platform hub integration is disabled".to_string(),
        ));
    };

    let presented = headers
        .get(PLATFORM_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or("");

    if constant_time_eq(presented.as_bytes(), expected.as_bytes()) {
        Ok(())
    } else {
        Err(ApiError::Unauthorized(
            "Invalid or missing platform token".to_string(),
        ))
    }
}

pub async fn manifest_handler(headers: HeaderMap) -> Result<Json<PlatformManifest>, ApiError> {
    verify_platform_token_with(&headers, configured_platform_token().as_deref())?;
    Ok(Json(service::build_manifest()))
}

pub async fn health_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<PlatformHealthReport>, ApiError> {
    verify_platform_token_with(&headers, configured_platform_token().as_deref())?;
    Ok(Json(service::build_health(&pool).await))
}

pub async fn summary_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<PlatformSummaryReport>, ApiError> {
    verify_platform_token_with(&headers, configured_platform_token().as_deref())?;
    Ok(Json(service::build_summary(&pool).await?))
}
