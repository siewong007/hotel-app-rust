//! Payment routes
//!
//! Routes for payments and invoices.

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
    body::Bytes,
    extract::{ConnectInfo, Extension, Path, Query, State},
    http::HeaderMap,
    response::Json,
    routing::{delete, get, patch, post, put},
};
use std::net::SocketAddr;

const PAYMENTS_READ: &str = "payments:read";
const PAYMENTS_CREATE: &str = "payments:create";
const PAYMENTS_UPDATE: &str = "payments:update";
const PAYMENTS_DELETE: &str = "payments:delete";
// Deposit refunds are part of routine front-desk checkout, so they gate on a
// dedicated payments:refund (held by receptionist + manager); payments:manage
// still implies it via rbac_cache. Reverting a refund is not checkout work —
// it re-opens a deposit for refunding — so it stays on payments:manage and a
// receptionist cannot cycle refund/revert on their own.
const PAYMENTS_REFUND: &str = "payments:refund";
const PAYMENTS_MANAGE: &str = "payments:manage";
// Guest-payment claim review (approve/reject). Held by manager/admin; any role
// with payments:manage is auto-covered via rbac_cache.
const PAYMENTS_APPROVE: &str = "payments:approve";

/// Create payment routes
pub fn routes() -> Router<DbPool> {
    Router::new()
        // Payment routes
        .route("/payments/calculate/{booking_id}", get(calculate_payment))
        .route("/payments/record-payment", post(record_payment))
        .route("/payments/all-payments/{booking_id}", get(get_all_payments))
        .route(
            "/payments/workflow-summary/{booking_id}",
            get(get_payment_workflow_summary),
        )
        .route(
            "/payments/refund-deposit/{booking_id}",
            post(refund_deposit),
        )
        .route(
            "/payments/forfeit-deposit/{booking_id}",
            post(forfeit_deposit),
        )
        .route(
            "/payments/revert-deposit-refund/{booking_id}",
            post(revert_deposit_refund),
        )
        .route(
            "/payments/revert-deposit-void/{booking_id}",
            post(revert_deposit_void),
        )
        .route("/payments/booking/{booking_id}", get(get_payment))
        .route("/payments/{payment_id}", patch(update_payment))
        .route("/payments/{payment_id}", delete(delete_payment))
        .route("/payments/{payment_id}/void", post(void_payment))
        .route("/payments/{payment_id}/void-preview", get(get_void_preview))
        .route(
            "/payments/{payment_id}/adjust-date",
            post(adjust_payment_date),
        )
        .route("/payments", post(create_payment))
        // Guest-payment claim review queue (staff)
        .route("/admin/payments/pending", get(list_pending_payments))
        .route(
            "/admin/payments/urgent-claims",
            get(list_urgent_bank_transfer_claims),
        )
        .route(
            "/admin/payments/history",
            get(list_payment_approval_history),
        )
        .route(
            "/admin/payments/paypal-conflicts",
            get(list_paypal_conflicts),
        )
        .route(
            "/admin/payments/{payment_id}/receipt",
            get(download_payment_receipt),
        )
        .route("/admin/payments/{payment_id}/approve", put(approve_payment))
        .route("/admin/payments/{payment_id}/reject", put(reject_payment))
        .route(
            "/admin/payments/{payment_id}/request-receipt",
            post(request_payment_receipt),
        )
        // Invoice routes
        .route("/invoices/preview/{booking_id}", get(get_invoice_preview))
        .route("/invoices/{booking_id}/pdf", get(download_invoice_pdf))
        .route("/invoices/generate/{booking_id}", post(generate_invoice))
        .route("/invoices", get(get_user_invoices))
        .route(
            "/booking-groups/{id}/receipt",
            get(get_group_receipt).post(issue_group_receipt),
        )
}

async fn get_group_receipt(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(group_id): Path<i64>,
) -> Result<Json<super::group_receipt::GroupReceipt>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    super::group_receipt::group_receipt_read_only(&pool, group_id)
        .await
        .map(Json)
}

async fn issue_group_receipt(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(group_id): Path<i64>,
) -> Result<Json<super::group_receipt::GroupReceipt>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_CREATE).await?;
    super::group_receipt::group_receipt(&pool, user_id, group_id)
        .await
        .map(Json)
}

async fn calculate_payment(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::PaymentSummary>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::calculate_payment_summary_handler(State(pool), path).await
}

async fn create_payment(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::PaymentRequest>,
) -> Result<Json<models::Payment>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_CREATE).await?;
    handlers::create_payment_handler(State(pool), Extension(user_id), Json(input)).await
}

async fn get_payment(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<Option<models::Payment>>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::get_payment_handler(State(pool), path).await
}

async fn record_payment(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::RecordPaymentRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_CREATE).await?;
    handlers::record_payment_handler(State(pool), Extension(user_id), Json(input)).await
}

async fn get_all_payments(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::get_all_payments_handler(State(pool), path).await
}

async fn get_payment_workflow_summary(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::PaymentWorkflowSummary>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::get_payment_workflow_summary_handler(State(pool), path).await
}

async fn refund_deposit(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_REFUND).await?;
    handlers::refund_deposit_handler(State(pool), Extension(user_id), path, Json(body)).await
}

// Forfeiting a held deposit (lost keycard, damage) is checkout-side money
// handling, same as refunding it, so it shares the payments:refund gate —
// not the heavier payments:manage used to reverse a refund.
async fn forfeit_deposit(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_REFUND).await?;
    handlers::forfeit_deposit_handler(State(pool), Extension(user_id), path, Json(body)).await
}

/// Parse an optional `{ "reason": "..." }` body. A missing or empty body is
/// not a transport error — the service answers it with a readable "reason is
/// required" instead of axum's bare 4xx — but malformed JSON is.
fn reason_body(body: &Bytes) -> Result<models::PaymentReasonRequest, ApiError> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(models::PaymentReasonRequest::default());
    }
    serde_json::from_slice(body).map_err(|_| {
        ApiError::BadRequest("Request body must be JSON: {\"reason\": \"...\"}".to_string())
    })
}

async fn revert_deposit_refund(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_MANAGE).await?;
    let body = reason_body(&body)?;
    handlers::revert_deposit_refund_handler(State(pool), Extension(user_id), path, body).await
}

// Reverting a deposit cancellation rides the same payments:delete ("Void
// payments") gate as the cancellation itself — reception holds it again
// since patch 0020; a reason is required and audited.
async fn revert_deposit_void(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_DELETE).await?;
    let body = reason_body(&body)?;
    handlers::revert_deposit_void_handler(State(pool), Extension(user_id), path, body).await
}

async fn get_invoice_preview(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::InvoicePreview>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::get_invoice_preview_handler(State(pool), Extension(user_id), path).await
}

async fn download_invoice_pdf(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<axum::response::Response, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::download_invoice_pdf_handler(State(pool), Extension(user_id), path).await
}

async fn generate_invoice(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::Invoice>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_CREATE).await?;
    handlers::generate_invoice_handler(State(pool), Extension(user_id), path).await
}

async fn get_user_invoices(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::Invoice>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::get_user_invoices_handler(State(pool), Extension(user_id)).await
}

async fn update_payment(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(input): Json<models::UpdatePaymentRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_UPDATE).await?;
    handlers::update_payment_handler(State(pool), Extension(user_id), path, Json(input)).await
}

// DELETE is kept for compatibility and behaves exactly like POST .../void:
// both void the row (never a hard delete) and both need `{ "reason": ... }`.
async fn delete_payment(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_DELETE).await?;
    let body = reason_body(&body)?;
    handlers::delete_payment_handler(State(pool), Extension(user_id), path, body).await
}

// Read-only, but gated like the void itself: only staff who can void see it.
async fn get_void_preview(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::PaymentVoidPreview>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_DELETE).await?;
    handlers::void_preview_handler(State(pool), path).await
}

async fn void_payment(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_DELETE).await?;
    let body = reason_body(&body)?;
    handlers::delete_payment_handler(State(pool), Extension(user_id), path, body).await
}

async fn adjust_payment_date(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(input): Json<models::AdjustPaymentDateRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let peer_addr = peer
        .map(|Extension(ConnectInfo(addr))| addr)
        .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 0)));
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.sensitive.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many attempts. Please try again in {retry_after} seconds."),
            retry_after,
        ));
    }

    let claims = extract_claims(&headers).await?;
    let user_id = extract_user_id(&claims)?;
    check_permission(&pool, user_id, PAYMENTS_MANAGE).await?;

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

    handlers::adjust_payment_date_handler(State(pool), claims, path, Json(input)).await
}

async fn list_pending_payments(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<models::PendingPaymentsQuery>,
) -> Result<Json<models::PendingPaymentPage>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::list_pending_payments_handler(State(pool), query).await
}

/// Gated on `payments:approve`: the alert is for the staff who can resolve
/// it (reception/admin), not every `payments:read` holder.
async fn list_urgent_bank_transfer_claims(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<models::PendingPaymentPage>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_APPROVE).await?;
    handlers::list_urgent_bank_transfer_claims_handler(State(pool)).await
}

async fn list_payment_approval_history(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<models::PendingPaymentsQuery>,
) -> Result<Json<models::PendingPaymentPage>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::list_payment_approval_history_handler(State(pool), query).await
}

async fn list_paypal_conflicts(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::list_paypal_conflict_events_handler(State(pool)).await
}

async fn download_payment_receipt(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<axum::response::Response, ApiError> {
    require_permission_helper(&pool, &headers, PAYMENTS_READ).await?;
    handlers::download_payment_receipt_handler(State(pool), path).await
}

async fn approve_payment(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::PaymentActionResponse>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_APPROVE).await?;
    handlers::approve_payment_handler(State(pool), Extension(user_id), path).await
}

async fn reject_payment(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(body): Json<models::RejectPaymentRequest>,
) -> Result<Json<models::PaymentActionResponse>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_APPROVE).await?;
    handlers::reject_payment_handler(State(pool), Extension(user_id), path, Json(body)).await
}

async fn request_payment_receipt(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(body): Json<models::RequestPaymentReceiptRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, PAYMENTS_APPROVE).await?;
    handlers::request_payment_receipt_handler(State(pool), Extension(user_id), path, Json(body))
        .await
}
