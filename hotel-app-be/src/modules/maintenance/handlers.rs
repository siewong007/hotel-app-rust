//! Maintenance ticket HTTP handlers

use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
};

use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::{
    CreateMaintenanceTicketRequest, ListMaintenanceTicketsQuery, MaintenanceTicket,
    MaintenanceTicketListResponse, UpdateMaintenanceTicketRequest,
};

pub async fn list_tickets_handler(
    State(pool): State<DbPool>,
    Query(params): Query<ListMaintenanceTicketsQuery>,
) -> Result<Json<MaintenanceTicketListResponse>, ApiError> {
    Ok(Json(service::list_tickets(&pool, params).await?))
}

pub async fn get_ticket_handler(
    State(pool): State<DbPool>,
    Path(ticket_id): Path<i64>,
) -> Result<Json<MaintenanceTicket>, ApiError> {
    Ok(Json(service::get_ticket(&pool, ticket_id).await?))
}

pub async fn create_ticket_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    headers: HeaderMap,
    Json(input): Json<CreateMaintenanceTicketRequest>,
) -> Result<Json<MaintenanceTicket>, ApiError> {
    let idempotency_key = parse_idempotency_key(&headers)?;
    Ok(Json(
        service::create_ticket_with_idempotency(&pool, user_id, input, idempotency_key.as_deref())
            .await?,
    ))
}

fn parse_idempotency_key(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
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

pub async fn update_ticket_handler(
    State(pool): State<DbPool>,
    Extension(user_id): Extension<i64>,
    Path(ticket_id): Path<i64>,
    Json(input): Json<UpdateMaintenanceTicketRequest>,
) -> Result<Json<MaintenanceTicket>, ApiError> {
    Ok(Json(
        service::update_ticket(&pool, user_id, ticket_id, input).await?,
    ))
}
