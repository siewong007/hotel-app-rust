//! Typed Insights routes — the single KPI surface and the governed report
//! catalog. Same permission surface as the legacy `/analytics` + `/reports`
//! endpoints (`analytics:read`; `analytics:read` OR `reports:execute` for
//! running a report) so the dashboard keeps working for every role that
//! could see it before.

use axum::{
    Router,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
    response::Json,
    routing::get,
};

use super::handlers;
use super::models;
use super::service::InsightsReportQuery;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{require_any_permission_helper, require_permission_helper};
use crate::core::rate_limiter::RateLimiters;

async fn enforce_insights_read_limit(
    limiters: Option<Extension<RateLimiters>>,
    user_id: i64,
) -> Result<(), ApiError> {
    if let Some(Extension(limiters)) = limiters {
        let (allowed, retry_after) = limiters
            .admin_read
            .check_with_retry(format!("user:{user_id}"))
            .await;
        if !allowed {
            return Err(ApiError::TooManyRequestsRetryAfter(
                format!("Too many insights requests. Please try again in {retry_after} seconds."),
                retry_after,
            ));
        }
    }
    Ok(())
}

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/insights/overview", get(get_overview))
        .route("/insights/reports", get(get_catalog))
        .route("/insights/reports/{id}", get(get_report))
}

async fn get_overview(
    State(pool): State<DbPool>,
    limiters: Option<Extension<RateLimiters>>,
    headers: HeaderMap,
) -> Result<Json<models::InsightsOverview>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "analytics:read").await?;
    enforce_insights_read_limit(limiters, user_id).await?;
    handlers::overview_handler(State(pool)).await
}

async fn get_catalog(
    State(pool): State<DbPool>,
    limiters: Option<Extension<RateLimiters>>,
    headers: HeaderMap,
) -> Result<Json<&'static [models::ReportCatalogEntry]>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "analytics:read").await?;
    enforce_insights_read_limit(limiters, user_id).await?;
    handlers::catalog_handler(State(pool)).await
}

async fn get_report(
    State(pool): State<DbPool>,
    limiters: Option<Extension<RateLimiters>>,
    headers: HeaderMap,
    Path(report_id): Path<String>,
    Query(query): Query<InsightsReportQuery>,
) -> Result<Json<models::ReportEnvelope>, ApiError> {
    let user_id =
        require_any_permission_helper(&pool, &headers, &["analytics:read", "reports:execute"])
            .await
            .map_err(|err| {
                if matches!(err, ApiError::Forbidden(_)) {
                    ApiError::Forbidden("analytics:read or reports:execute required".to_string())
                } else {
                    err
                }
            })?;
    enforce_insights_read_limit(limiters, user_id).await?;
    handlers::report_handler(State(pool), user_id, Path(report_id), Query(query)).await
}
