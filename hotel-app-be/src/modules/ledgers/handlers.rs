//! Customer ledger handlers
//!
//! Handles customer ledgers and accounts receivable.

use axum::{
    Json,
    extract::{Path, Query, State},
};

use super::service as svc;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::RequirePermission;
use crate::models::*;
use std::collections::HashMap;

crate::define_permissions! {
    pub struct LedgersRead = "ledgers:read";
    pub struct LedgersCreate = "ledgers:create";
    pub struct LedgersUpdate = "ledgers:update";
    pub struct LedgersVoid = "ledgers:void";
    pub struct LedgersManage = "ledgers:manage";
}

pub async fn list_customer_ledgers_handler(
    _auth: RequirePermission<LedgersRead>,
    State(pool): State<DbPool>,
    Query(query): Query<LedgerListQuery>,
) -> Result<Json<LedgerPaginatedResponse>, ApiError> {
    Ok(Json(svc::list_customer_ledgers(&pool, query).await?))
}

pub async fn get_customer_ledger_handler(
    _auth: RequirePermission<LedgersRead>,
    State(pool): State<DbPool>,
    Path(ledger_id): Path<i64>,
) -> Result<Json<CustomerLedger>, ApiError> {
    Ok(Json(svc::get_customer_ledger(&pool, ledger_id).await?))
}

pub async fn get_customer_ledger_with_payments_handler(
    _auth: RequirePermission<LedgersRead>,
    State(pool): State<DbPool>,
    Path(ledger_id): Path<i64>,
) -> Result<Json<CustomerLedgerWithPayments>, ApiError> {
    Ok(Json(
        svc::get_customer_ledger_with_payments(&pool, ledger_id).await?,
    ))
}

pub async fn create_customer_ledger_handler(
    State(pool): State<DbPool>,
    auth: RequirePermission<LedgersCreate>,
    Json(request): Json<CustomerLedgerCreateRequest>,
) -> Result<Json<CustomerLedger>, ApiError> {
    Ok(Json(
        svc::create_customer_ledger(&pool, auth.user_id(), request).await?,
    ))
}

pub async fn update_customer_ledger_handler(
    State(pool): State<DbPool>,
    Path(ledger_id): Path<i64>,
    auth: RequirePermission<LedgersUpdate>,
    Json(request): Json<CustomerLedgerUpdateRequest>,
) -> Result<Json<CustomerLedger>, ApiError> {
    Ok(Json(
        svc::update_customer_ledger(&pool, ledger_id, auth.user_id(), request).await?,
    ))
}

pub async fn delete_customer_ledger_handler(
    State(pool): State<DbPool>,
    Path(ledger_id): Path<i64>,
    auth: RequirePermission<LedgersManage>,
) -> Result<Json<serde_json::Value>, ApiError> {
    Ok(Json(
        svc::delete_customer_ledger(&pool, ledger_id, auth.user_id()).await?,
    ))
}

pub async fn create_ledger_payment_handler(
    State(pool): State<DbPool>,
    Path(ledger_id): Path<i64>,
    auth: RequirePermission<LedgersCreate>,
    Json(request): Json<CustomerLedgerPaymentRequest>,
) -> Result<Json<CustomerLedgerPayment>, ApiError> {
    Ok(Json(
        svc::create_ledger_payment(&pool, ledger_id, auth.user_id(), request).await?,
    ))
}

pub async fn create_company_ledger_payment_handler(
    State(pool): State<DbPool>,
    auth: RequirePermission<LedgersCreate>,
    Json(request): Json<CompanyLedgerPaymentRequest>,
) -> Result<Json<CompanyLedgerPaymentResponse>, ApiError> {
    Ok(Json(
        svc::create_company_ledger_payment(&pool, auth.user_id(), request).await?,
    ))
}

pub async fn get_ledger_payments_handler(
    _auth: RequirePermission<LedgersRead>,
    State(pool): State<DbPool>,
    Path(ledger_id): Path<i64>,
) -> Result<Json<Vec<CustomerLedgerPayment>>, ApiError> {
    Ok(Json(svc::get_ledger_payments(&pool, ledger_id).await?))
}

pub async fn get_ledger_payments_batch_handler(
    _auth: RequirePermission<LedgersRead>,
    State(pool): State<DbPool>,
    axum::extract::Query(query): axum::extract::Query<BatchLedgerPaymentsQuery>,
) -> Result<Json<HashMap<i64, Vec<CustomerLedgerPayment>>>, ApiError> {
    Ok(Json(
        svc::get_ledger_payments_batch(&pool, &query.ledger_ids).await?,
    ))
}

pub async fn get_ledger_summary_handler(
    _auth: RequirePermission<LedgersRead>,
    State(pool): State<DbPool>,
) -> Result<Json<serde_json::Value>, ApiError> {
    Ok(Json(svc::get_ledger_summary(&pool).await?))
}

pub async fn void_ledger_handler(
    State(pool): State<DbPool>,
    Path(ledger_id): Path<i64>,
    auth: RequirePermission<LedgersVoid>,
    Json(request): Json<LedgerVoidRequest>,
) -> Result<Json<CustomerLedger>, ApiError> {
    Ok(Json(
        svc::void_ledger(&pool, ledger_id, auth.user_id(), request).await?,
    ))
}

pub async fn create_ledger_reversal_handler(
    State(pool): State<DbPool>,
    Path(ledger_id): Path<i64>,
    auth: RequirePermission<LedgersVoid>,
    Json(request): Json<LedgerReversalRequest>,
) -> Result<Json<CustomerLedger>, ApiError> {
    Ok(Json(
        svc::create_ledger_reversal(&pool, ledger_id, auth.user_id(), request).await?,
    ))
}

pub async fn update_ledger_payment_handler(
    State(pool): State<DbPool>,
    Path((ledger_id, payment_id)): Path<(i64, i64)>,
    auth: RequirePermission<LedgersUpdate>,
    Json(request): Json<UpdateLedgerPaymentRequest>,
) -> Result<Json<CustomerLedgerPayment>, ApiError> {
    Ok(Json(
        svc::update_ledger_payment(&pool, ledger_id, payment_id, auth.user_id(), request).await?,
    ))
}

pub async fn delete_ledger_payment_handler(
    State(pool): State<DbPool>,
    Path((ledger_id, payment_id)): Path<(i64, i64)>,
    auth: RequirePermission<LedgersManage>,
) -> Result<Json<serde_json::Value>, ApiError> {
    Ok(Json(
        svc::delete_ledger_payment(&pool, ledger_id, payment_id, auth.user_id()).await?,
    ))
}
