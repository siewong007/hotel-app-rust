//! Data transfer routes for export + staged backup imports
//!
//! Imports run as a staged pipeline — `upload → preview → execute → poll` —
//! so a 256 MB backup never buffers inside a request handler and never blocks
//! one for the minutes a restore can take.

use std::net::SocketAddr;
use std::sync::{Arc, LazyLock};

use super::handlers;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{
    check_permission, extract_claims, extract_user_id, require_permission_helper,
};
use crate::core::rate_limiter::RateLimiters;
use crate::models;
use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, DefaultBodyLimit, Extension, Path, Query, State},
    http::HeaderMap,
    response::{Json, Response},
    routing::{delete, get, post},
};
use futures_core::Stream;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// Backup uploads cap at 256 MB — above that, split the export first. The
/// limit also bounds what preview/execute ever stage on disk.
const MAX_UPLOAD_BODY_BYTES: usize = 256 * 1024 * 1024;

/// Cap concurrent heavy export/preview snapshot reads so simultaneous
/// full-database transfers cannot exhaust PostgreSQL connections or memory.
static EXPORT_SEMAPHORE: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(2)));

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/data-transfer/export/preview", get(preview_export_counts))
        .route("/data-transfer/export", get(export_data))
        .route("/data-transfer/step-up", post(step_up))
        .route("/data-transfer/history", get(transfer_history))
        .route(
            "/data-transfer/import/uploads",
            post(stage_backup_upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BODY_BYTES)),
        )
        .route("/data-transfer/import/preview", post(preview_import))
        .route("/data-transfer/import/execute", post(execute_import))
        .route(
            "/data-transfer/import/jobs/{job_id}",
            get(import_job_status),
        )
        .route(
            "/data-transfer/import/uploads/{upload_id}",
            delete(discard_staged_upload),
        )
}

/// Every data-transfer endpoint runs on the grantable `data_transfer:*`
/// permission set — no `settings:manage`, no super-admin flag. Conditional
/// permissions (`export_sensitive`, `import_sensitive`, `override`,
/// `restore`) and step-up re-authentication are enforced deeper, where the
/// file and request mode are known.
async fn export_data(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Query(query): Query<models::ExportScopeQuery>,
) -> Result<Response, ApiError> {
    let claims = extract_claims(&headers).await?;
    let user_id = extract_user_id(&claims)?;
    let permission = if query.scope.includes_sensitive() {
        "data_transfer:export_sensitive"
    } else {
        "data_transfer:export"
    };
    check_permission(&pool, user_id, permission).await?;
    if query.scope.includes_sensitive() {
        super::step_up::require_step_up(&headers, &claims)?;
    }
    // The `system` scope is the only one whose file is itself a credential
    // store, so it is not delegatable through RBAC: it needs the super-admin
    // flag on top of the permission and the step-up token.
    if query.scope.includes_protected() {
        crate::core::middleware::ensure_super_admin(&pool, user_id).await?;
    }
    let (allowed, retry_after) = limiters
        .admin_write
        .check_with_retry(user_id.to_string())
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    let permit = EXPORT_SEMAPHORE.clone().try_acquire_owned().map_err(|_| {
        ApiError::TooManyRequests(
            "Another export is already in progress. Please try again shortly.".to_string(),
        )
    })?;
    let passphrase = backup_passphrase(&headers)?;
    let response =
        handlers::export_booking_data_handler(State(pool), user_id, query.scope, passphrase)
            .await?;
    let (parts, body) = response.into_parts();
    let mut data_stream = Box::pin(body.into_data_stream());
    let stream: futures_core::stream::BoxStream<
        'static,
        Result<axum::body::Bytes, std::io::Error>,
    > = Box::pin(async_stream::try_stream! {
        let _permit = permit;
        while let Some(chunk) =
            std::future::poll_fn(|cx| data_stream.as_mut().poll_next(cx)).await
        {
            yield chunk.map_err(std::io::Error::other)?;
        }
    });
    Ok(Response::from_parts(parts, Body::from_stream(stream)))
}

/// Header carrying the passphrase a `system` export is encrypted under.
///
/// A header rather than a query parameter on purpose: `?passphrase=` would be
/// captured by access logs, proxy logs and browser history, which for the one
/// secret protecting a credential-bearing backup is the whole ballgame.
///
/// Must stay in the CORS `allow_headers` list in `routes/mod.rs` or the
/// preflight fails for cross-origin deployments only — green locally, broken
/// in production.
pub const BACKUP_PASSPHRASE_HEADER: &str = "x-backup-passphrase";

/// The export passphrase, read from [`BACKUP_PASSPHRASE_HEADER`].
fn backup_passphrase(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let Some(value) = headers.get(BACKUP_PASSPHRASE_HEADER) else {
        return Ok(None);
    };
    let passphrase = value
        .to_str()
        .map_err(|_| ApiError::BadRequest("the backup passphrase must be ASCII".to_string()))?;
    if passphrase.is_empty() {
        return Ok(None);
    }
    Ok(Some(passphrase.to_string()))
}

async fn preview_export_counts(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Query(query): Query<models::ExportScopeQuery>,
) -> Result<Json<models::ExportPreview>, ApiError> {
    let claims = extract_claims(&headers).await?;
    let user_id = extract_user_id(&claims)?;
    // Seeing the sensitive tiers' entity list still requires the export
    // permission — the preview is a map of exactly what a file would carry.
    let permission = if query.scope.includes_sensitive() {
        "data_transfer:export_sensitive"
    } else {
        "data_transfer:view"
    };
    check_permission(&pool, user_id, permission).await?;
    // Same gate as the export itself: the system preview enumerates the
    // protected entities and their row counts, so it is super-admin only.
    if query.scope.includes_protected() {
        crate::core::middleware::ensure_super_admin(&pool, user_id).await?;
    }
    let (allowed, retry_after) = limiters
        .admin_write
        .check_with_retry(user_id.to_string())
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    let _permit = EXPORT_SEMAPHORE.clone().try_acquire_owned().map_err(|_| {
        ApiError::TooManyRequests(
            "Another export is already in progress. Please try again shortly.".to_string(),
        )
    })?;
    handlers::preview_export_counts_handler(State(pool), query.scope).await
}

/// Re-authenticate for a privileged operation. Gated on authentication alone
/// — the token it mints only unlocks endpoints that check the operation's own
/// permission — but rate-limited like every credential check.
async fn step_up(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<models::StepUpRequest>,
) -> Result<Json<models::StepUpResponse>, ApiError> {
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.sensitive.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many attempts. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    let claims = extract_claims(&headers).await?;
    if let Ok(user_id) = crate::core::middleware::extract_user_id(&claims) {
        let (user_allowed, user_retry_after) = limiters
            .reauth_user
            .check_with_retry(user_id.to_string())
            .await;
        if !user_allowed {
            return Err(ApiError::TooManyRequestsRetryAfter(
                format!(
                    "Too many re-authentication attempts. Please try again in {user_retry_after} seconds."
                ),
                user_retry_after,
            ));
        }
    }
    handlers::step_up_handler(State(pool), claims, request).await
}

async fn transfer_history(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Query(query): Query<models::TransferHistoryQuery>,
) -> Result<Json<models::TransferHistory>, ApiError> {
    require_permission_helper(&pool, &headers, "data_transfer:view").await?;
    handlers::transfer_history_handler(State(pool), query.limit).await
}

async fn stage_backup_upload(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, ApiError> {
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.sensitive.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    let user_id = require_permission_helper(&pool, &headers, "data_transfer:import").await?;
    handlers::stage_backup_upload_handler(user_id, body).await
}

async fn preview_import(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Json(request): Json<models::ImportPreviewRequest>,
) -> Result<Json<models::ImportPreview>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "data_transfer:import").await?;
    let (allowed, retry_after) = limiters
        .admin_write
        .check_with_retry(user_id.to_string())
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    handlers::preview_import_handler(State(pool), user_id, Json(request)).await
}

async fn execute_import(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    headers: HeaderMap,
    Json(request): Json<models::ImportExecuteRequest>,
) -> Result<Response, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "data_transfer:import").await?;
    let (allowed, retry_after) = limiters
        .admin_write
        .check_with_retry(user_id.to_string())
        .await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many requests. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }
    handlers::execute_import_handler(State(pool), user_id, headers, Json(request)).await
}

async fn import_job_status(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(job_id): Path<Uuid>,
) -> Result<Json<models::ImportJobStatus>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "data_transfer:import").await?;
    handlers::import_job_status_handler(State(pool), user_id, Path(job_id)).await
}

async fn discard_staged_upload(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(upload_id): Path<Uuid>,
) -> Result<axum::http::StatusCode, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "data_transfer:import").await?;
    handlers::delete_staged_upload_handler(State(pool), user_id, Path(upload_id)).await
}
