//! Shift handover logbook and cashier close routes.

use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
    routing::{get, patch, post},
};
use serde_json::Value;

use super::handlers;
use super::models::{
    CashierShift, CashierShiftListResponse, CloseCashierShiftRequest, CreateHandoverRequest,
    CurrentCashierShiftQuery, CurrentCashierShiftResponse, ListCashierShiftsQuery,
    ListHandoversQuery, OpenCashierShiftRequest, ShiftHandover, ShiftHandoverListResponse,
    UpdateHandoverRequest,
};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::require_permission_helper;

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/shifts/handovers",
            get(list_handovers).post(create_handover),
        )
        .route(
            "/shifts/handovers/{id}",
            patch(update_handover).delete(delete_handover),
        )
        .route(
            "/shifts/handovers/{id}/acknowledge",
            post(acknowledge_handover),
        )
        .route("/shifts/handovers/{id}/resolve", post(resolve_handover))
        .route("/shifts/cashier", get(list_cashier_shifts))
        .route("/shifts/cashier/current", get(current_cashier_shift))
        .route("/shifts/cashier/open", post(open_cashier_shift))
        .route("/shifts/cashier/{id}/close", post(close_cashier_shift))
        .route("/shifts/cashier/{id}/verify", post(verify_cashier_shift))
}

async fn list_handovers(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<ListHandoversQuery>,
) -> Result<Json<ShiftHandoverListResponse>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::list_handovers_handler(State(pool), query).await
}

async fn create_handover(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<CreateHandoverRequest>,
) -> Result<Json<ShiftHandover>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::create_handover_handler(State(pool), Extension(user_id), Json(input)).await
}

async fn update_handover(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<UpdateHandoverRequest>,
) -> Result<Json<ShiftHandover>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::update_handover_handler(State(pool), Extension(user_id), Path(id), Json(input)).await
}

async fn acknowledge_handover(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<ShiftHandover>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::acknowledge_handover_handler(State(pool), Extension(user_id), Path(id)).await
}

async fn resolve_handover(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<ShiftHandover>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::resolve_handover_handler(State(pool), Extension(user_id), Path(id)).await
}

async fn delete_handover(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:manage").await?;
    handlers::delete_handover_handler(State(pool), Extension(user_id), Path(id)).await
}

async fn list_cashier_shifts(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<ListCashierShiftsQuery>,
) -> Result<Json<CashierShiftListResponse>, ApiError> {
    require_permission_helper(&pool, &headers, "payments:read").await?;
    handlers::list_cashier_shifts_handler(State(pool), query).await
}

async fn current_cashier_shift(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<CurrentCashierShiftQuery>,
) -> Result<Json<CurrentCashierShiftResponse>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "payments:read").await?;
    handlers::current_cashier_shift_handler(State(pool), Extension(user_id), query).await
}

async fn open_cashier_shift(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<OpenCashierShiftRequest>,
) -> Result<Json<CashierShift>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "payments:create").await?;
    handlers::open_cashier_shift_handler(State(pool), Extension(user_id), Json(input)).await
}

async fn close_cashier_shift(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<CloseCashierShiftRequest>,
) -> Result<Json<CashierShift>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "payments:create").await?;
    handlers::close_cashier_shift_handler(State(pool), Extension(user_id), Path(id), Json(input))
        .await
}

async fn verify_cashier_shift(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<CashierShift>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "payments:manage").await?;
    handlers::verify_cashier_shift_handler(State(pool), Extension(user_id), Path(id)).await
}
