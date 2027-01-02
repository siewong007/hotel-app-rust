use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use serde_json::{Value, json};

use super::models::{
    AcknowledgeReadingRequest, AnalyticsQuery, BillListQuery, CreateBillRequest,
    CreateMeterRequest, CreateTariffRequest, MeterListQuery, PayBillRequest, ReadingListQuery,
    RecordReadingRequest, TariffListQuery, UpdateBillRequest, UpdateMeterRequest,
    UpdateTariffRequest, UtilityAnalyticsResponse, UtilityBill, UtilityMeter, UtilityMeterReading,
    UtilityTariff,
};
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::RequirePermission;

crate::define_permissions! {
    pub struct MaintenanceRead = "maintenance:read";
    pub struct MaintenanceWrite = "maintenance:write";
    pub struct MaintenanceManage = "maintenance:manage";
}

fn parse_header_idempotency_key(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let Some(raw) = headers.get("idempotency-key") else {
        return Ok(None);
    };
    let value = raw
        .to_str()
        .map_err(|_| ApiError::BadRequest("Idempotency-Key must be valid UTF-8".to_string()))?
        .trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value.len() > 128 || value.chars().any(char::is_control) {
        return Err(ApiError::BadRequest(
            "Idempotency-Key must be at most 128 printable characters".to_string(),
        ));
    }
    Ok(Some(value.to_string()))
}

// ---------------------------------------------------------------------------
// Tariffs
// ---------------------------------------------------------------------------

pub async fn list_tariffs_handler(
    _auth: RequirePermission<MaintenanceRead>,
    State(pool): State<DbPool>,
    Query(query): Query<TariffListQuery>,
) -> Result<Json<Vec<UtilityTariff>>, ApiError> {
    Ok(Json(service::list_tariffs(&pool, query).await?))
}

pub async fn create_tariff_handler(
    auth: RequirePermission<MaintenanceManage>,
    State(pool): State<DbPool>,
    Json(input): Json<CreateTariffRequest>,
) -> Result<(StatusCode, Json<UtilityTariff>), ApiError> {
    let tariff = service::create_tariff(&pool, auth.user_id(), input).await?;
    Ok((StatusCode::CREATED, Json(tariff)))
}

pub async fn update_tariff_handler(
    auth: RequirePermission<MaintenanceManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateTariffRequest>,
) -> Result<Json<UtilityTariff>, ApiError> {
    Ok(Json(
        service::update_tariff(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn delete_tariff_handler(
    auth: RequirePermission<MaintenanceManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    service::delete_tariff(&pool, auth.user_id(), id).await?;
    Ok(Json(json!({ "deleted": true })))
}

// ---------------------------------------------------------------------------
// Meters
// ---------------------------------------------------------------------------

pub async fn list_meters_handler(
    _auth: RequirePermission<MaintenanceRead>,
    State(pool): State<DbPool>,
    Query(query): Query<MeterListQuery>,
) -> Result<Json<Vec<UtilityMeter>>, ApiError> {
    Ok(Json(service::list_meters(&pool, query).await?))
}

pub async fn get_meter_handler(
    _auth: RequirePermission<MaintenanceRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<UtilityMeter>, ApiError> {
    Ok(Json(service::get_meter(&pool, id).await?))
}

pub async fn create_meter_handler(
    auth: RequirePermission<MaintenanceWrite>,
    State(pool): State<DbPool>,
    Json(input): Json<CreateMeterRequest>,
) -> Result<(StatusCode, Json<UtilityMeter>), ApiError> {
    let meter = service::create_meter(&pool, auth.user_id(), input).await?;
    Ok((StatusCode::CREATED, Json(meter)))
}

pub async fn update_meter_handler(
    auth: RequirePermission<MaintenanceWrite>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateMeterRequest>,
) -> Result<Json<UtilityMeter>, ApiError> {
    Ok(Json(
        service::update_meter(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn delete_meter_handler(
    auth: RequirePermission<MaintenanceManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    service::delete_meter(&pool, auth.user_id(), id).await?;
    Ok(Json(json!({ "deleted": true })))
}

// ---------------------------------------------------------------------------
// Readings & Anomalies
// ---------------------------------------------------------------------------

pub async fn list_readings_handler(
    _auth: RequirePermission<MaintenanceRead>,
    State(pool): State<DbPool>,
    Query(query): Query<ReadingListQuery>,
) -> Result<Json<Vec<UtilityMeterReading>>, ApiError> {
    Ok(Json(service::list_readings(&pool, query).await?))
}

pub async fn list_meter_readings_handler(
    _auth: RequirePermission<MaintenanceRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Query(query): Query<ReadingListQuery>,
) -> Result<Json<Vec<UtilityMeterReading>>, ApiError> {
    Ok(Json(service::list_meter_readings(&pool, id, query).await?))
}

pub async fn record_reading_handler(
    auth: RequirePermission<MaintenanceWrite>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<RecordReadingRequest>,
) -> Result<(StatusCode, Json<UtilityMeterReading>), ApiError> {
    let header_key = parse_header_idempotency_key(&headers)?;
    let (reading, created) =
        service::record_reading(&pool, auth.user_id(), id, input, header_key.as_deref()).await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(reading)))
}

pub async fn acknowledge_reading_handler(
    auth: RequirePermission<MaintenanceWrite>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    body: Option<Json<AcknowledgeReadingRequest>>,
) -> Result<Json<UtilityMeterReading>, ApiError> {
    let input = body.map(|Json(v)| v).unwrap_or_default();
    Ok(Json(
        service::acknowledge_reading(&pool, auth.user_id(), id, input).await?,
    ))
}

// ---------------------------------------------------------------------------
// Bills
// ---------------------------------------------------------------------------

pub async fn list_bills_handler(
    _auth: RequirePermission<MaintenanceRead>,
    State(pool): State<DbPool>,
    Query(query): Query<BillListQuery>,
) -> Result<Json<Vec<UtilityBill>>, ApiError> {
    Ok(Json(service::list_bills(&pool, query).await?))
}

pub async fn get_bill_handler(
    _auth: RequirePermission<MaintenanceRead>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<UtilityBill>, ApiError> {
    Ok(Json(service::get_bill(&pool, id).await?))
}

pub async fn create_bill_handler(
    auth: RequirePermission<MaintenanceWrite>,
    State(pool): State<DbPool>,
    Json(input): Json<CreateBillRequest>,
) -> Result<(StatusCode, Json<UtilityBill>), ApiError> {
    let bill = service::create_bill(&pool, auth.user_id(), input).await?;
    Ok((StatusCode::CREATED, Json(bill)))
}

pub async fn update_bill_handler(
    auth: RequirePermission<MaintenanceWrite>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateBillRequest>,
) -> Result<Json<UtilityBill>, ApiError> {
    Ok(Json(
        service::update_bill(&pool, auth.user_id(), id, input).await?,
    ))
}

pub async fn delete_bill_handler(
    auth: RequirePermission<MaintenanceManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    service::delete_bill(&pool, auth.user_id(), id).await?;
    Ok(Json(json!({ "deleted": true })))
}

pub async fn approve_bill_handler(
    auth: RequirePermission<MaintenanceManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<UtilityBill>, ApiError> {
    Ok(Json(
        service::approve_bill(&pool, auth.user_id(), id).await?,
    ))
}

pub async fn pay_bill_handler(
    auth: RequirePermission<MaintenanceManage>,
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    body: Option<Json<PayBillRequest>>,
) -> Result<Json<UtilityBill>, ApiError> {
    let input = body.map(|Json(v)| v).unwrap_or_default();
    Ok(Json(
        service::pay_bill(&pool, auth.user_id(), id, input).await?,
    ))
}

// ---------------------------------------------------------------------------
// Analytics & CPOR
// ---------------------------------------------------------------------------

pub async fn analytics_handler(
    _auth: RequirePermission<MaintenanceRead>,
    State(pool): State<DbPool>,
    Query(query): Query<AnalyticsQuery>,
) -> Result<Json<UtilityAnalyticsResponse>, ApiError> {
    Ok(Json(service::analytics(&pool, query).await?))
}
