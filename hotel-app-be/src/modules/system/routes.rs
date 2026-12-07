//! Operational-health routes (System Health + Jobs admin surfaces).
//!
//! Gated on `settings:manage` — the same grant that guards security settings —
//! rather than inventing a `system:read` permission for a read-only surface.
//! (Data transfer moved to dedicated `data_transfer:*` grants.)

use axum::{
    Router,
    extract::{ConnectInfo, Path, State},
    http::HeaderMap,
    response::Json,
    routing::{get, post},
};
use std::net::SocketAddr;

use super::handlers;
use super::models;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{require_auth, require_permission_helper};

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/system/health", get(get_system_health))
        .route("/system/integrity-check", get(get_integrity_check))
        .route(
            "/system/integrity-check/reconcile",
            post(reconcile_integrity),
        )
        .route("/system/alerts/test", post(send_test_alert))
        .route("/system/retention/preview", get(get_retention_preview))
        .route("/system/jobs/failures", get(get_job_failures))
        .route("/system/notifications", get(get_my_notifications))
        .route(
            "/system/notifications/{id}/read",
            post(mark_notification_read),
        )
        .route(
            "/system/notifications/read-all",
            post(mark_all_notifications_read),
        )
}

async fn get_system_health(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<models::SystemHealthResponse>, ApiError> {
    require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::get_system_health_handler(State(pool)).await
}

async fn send_test_alert(
    State(pool): State<DbPool>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let actor_id = require_permission_helper(&pool, &headers, "settings:manage").await?;
    let ip_address = Some(crate::routes::extract_client_ip(&headers, peer_addr).to_string());
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    handlers::send_test_alert_handler(State(pool), actor_id, ip_address, user_agent).await
}

async fn get_job_failures(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::JobRunRow>>, ApiError> {
    require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::get_job_failures_handler(State(pool)).await
}

async fn get_retention_preview(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<super::retention::RetentionPreviewResponse>, ApiError> {
    require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::get_retention_preview_handler(State(pool)).await
}

async fn get_integrity_check(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<super::integrity::IntegrityReport>, ApiError> {
    require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::get_integrity_check_handler(State(pool)).await
}

async fn reconcile_integrity(
    State(pool): State<DbPool>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    payload: Option<Json<super::integrity::ReconcileRequest>>,
) -> Result<Json<super::integrity::ReconcileResponse>, ApiError> {
    let actor_id = require_permission_helper(&pool, &headers, "settings:manage").await?;
    let ip_address = Some(crate::routes::extract_client_ip(&headers, peer_addr).to_string());
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    let body = payload.map(|Json(req)| req).unwrap_or_default();
    handlers::reconcile_integrity_handler(State(pool), actor_id, ip_address, user_agent, body).await
}

// Notifications are self-scoped: authentication is enough, the audience
// filter (effective permission names) decides what each caller can see.
async fn get_my_notifications(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<models::StaffNotificationsResponse>, ApiError> {
    let user_id = require_auth(&headers).await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    handlers::get_my_notifications_handler(State(pool), user_id).await
}

async fn mark_notification_read(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_auth(&headers).await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    handlers::mark_notification_read_handler(State(pool), Path(id), user_id).await
}

async fn mark_all_notifications_read(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_auth(&headers).await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;
    handlers::mark_all_notifications_read_handler(State(pool), user_id).await
}
