//! HTTP handlers for shift handovers and cashier shifts.

use axum::{
    Json,
    extract::{Extension, Path, Query, State},
};
use serde_json::{Value, json};

use super::models::{
    CashierShift, CashierShiftListResponse, CloseCashierShiftRequest, CreateHandoverRequest,
    CurrentCashierShiftQuery, CurrentCashierShiftResponse, ListCashierShiftsQuery,
    ListHandoversQuery, OpenCashierShiftRequest, ShiftHandover, ShiftHandoverListResponse,
    UpdateHandoverRequest,
};
use super::service::ShiftService;
use crate::core::db::DbPool;
use crate::core::error::ApiError;

pub async fn list_handovers_handler(
    State(pool): State<DbPool>,
    Query(query): Query<ListHandoversQuery>,
) -> Result<Json<ShiftHandoverListResponse>, ApiError> {
    Ok(Json(ShiftService::list_handovers(&pool, query).await?))
}

pub async fn create_handover_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Json(input): Json<CreateHandoverRequest>,
) -> Result<Json<ShiftHandover>, ApiError> {
    Ok(Json(
        ShiftService::create_handover(&pool, user_id, input).await?,
    ))
}

pub async fn update_handover_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateHandoverRequest>,
) -> Result<Json<ShiftHandover>, ApiError> {
    Ok(Json(
        ShiftService::update_handover(&pool, user_id, id, input).await?,
    ))
}

pub async fn acknowledge_handover_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
) -> Result<Json<ShiftHandover>, ApiError> {
    Ok(Json(
        ShiftService::acknowledge_handover(&pool, user_id, id).await?,
    ))
}

pub async fn resolve_handover_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
) -> Result<Json<ShiftHandover>, ApiError> {
    Ok(Json(
        ShiftService::resolve_handover(&pool, user_id, id).await?,
    ))
}

pub async fn delete_handover_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    ShiftService::delete_handover(&pool, user_id, id).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Shift handover deleted successfully"
    })))
}

pub async fn list_cashier_shifts_handler(
    State(pool): State<DbPool>,
    Query(query): Query<ListCashierShiftsQuery>,
) -> Result<Json<CashierShiftListResponse>, ApiError> {
    Ok(Json(ShiftService::list_cashier_shifts(&pool, query).await?))
}

pub async fn current_cashier_shift_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Query(query): Query<CurrentCashierShiftQuery>,
) -> Result<Json<CurrentCashierShiftResponse>, ApiError> {
    Ok(Json(
        ShiftService::current_cashier_shift(&pool, user_id, query).await?,
    ))
}

pub async fn open_cashier_shift_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Json(input): Json<OpenCashierShiftRequest>,
) -> Result<Json<CashierShift>, ApiError> {
    Ok(Json(
        ShiftService::open_cashier_shift(&pool, user_id, input).await?,
    ))
}

pub async fn close_cashier_shift_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
    Json(input): Json<CloseCashierShiftRequest>,
) -> Result<Json<CashierShift>, ApiError> {
    Ok(Json(
        ShiftService::close_cashier_shift(&pool, user_id, id, input).await?,
    ))
}

pub async fn verify_cashier_shift_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(id): Path<i64>,
) -> Result<Json<CashierShift>, ApiError> {
    Ok(Json(
        ShiftService::verify_cashier_shift(&pool, user_id, id).await?,
    ))
}
