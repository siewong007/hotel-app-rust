//! HTTP handlers for the chargeable services catalog and booking folio add-ons.

use super::models::{
    AddBookingServiceInput, BookingServiceItem, BookingServicesResponse, CreateServiceInput,
    DeleteServiceResponse, PublicServiceCatalogItem, ServiceCatalogItem, ServiceListQuery,
    UpdateBookingServiceInput, UpdateServiceInput, VoidBookingServiceInput,
};
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::rate_limiter::RateLimiters;
use axum::{
    Json,
    extract::{ConnectInfo, Extension, Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use std::net::SocketAddr;
use uuid::Uuid;

pub async fn list_services_handler(
    State(pool): State<DbPool>,
    Query(query): Query<ServiceListQuery>,
) -> Result<Json<Vec<ServiceCatalogItem>>, ApiError> {
    Ok(Json(service::list_services(&pool, &query).await?))
}

pub async fn list_public_services_handler(
    State(pool): State<DbPool>,
    Extension(limiters): Extension<RateLimiters>,
    ConnectInfo(peer_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<Vec<PublicServiceCatalogItem>>, ApiError> {
    let ip = crate::routes::extract_client_ip(&headers, peer_addr);
    let (allowed, retry_after) = limiters.public_booking_read_ip.check_with_retry(ip).await;
    if !allowed {
        return Err(ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many requests for public services. Please try again in {retry_after} seconds."
            ),
            retry_after,
        ));
    }
    Ok(Json(service::list_public_services(&pool).await?))
}

pub async fn get_service_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
) -> Result<Json<ServiceCatalogItem>, ApiError> {
    Ok(Json(service::get_service(&pool, id).await?))
}

pub async fn create_service_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Json(input): Json<CreateServiceInput>,
) -> Result<(StatusCode, Json<ServiceCatalogItem>), ApiError> {
    let created = service::create_service(&pool, user_id, input).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_service_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    user_id: i64,
    Json(input): Json<UpdateServiceInput>,
) -> Result<Json<ServiceCatalogItem>, ApiError> {
    Ok(Json(
        service::update_service(&pool, user_id, id, input).await?,
    ))
}

pub async fn delete_service_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    user_id: i64,
) -> Result<Json<DeleteServiceResponse>, ApiError> {
    Ok(Json(service::delete_service(&pool, user_id, id).await?))
}

pub async fn list_booking_services_handler(
    State(pool): State<DbPool>,
    Path(booking_id): Path<i64>,
) -> Result<Json<BookingServicesResponse>, ApiError> {
    Ok(Json(
        service::list_booking_services(&pool, booking_id).await?,
    ))
}

pub async fn add_booking_service_handler(
    State(pool): State<DbPool>,
    Path(booking_id): Path<i64>,
    user_id: i64,
    Json(input): Json<AddBookingServiceInput>,
) -> Result<(StatusCode, Json<BookingServiceItem>), ApiError> {
    let item = service::add_booking_service(&pool, user_id, booking_id, input).await?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub async fn update_booking_service_handler(
    State(pool): State<DbPool>,
    Path((booking_id, item_id)): Path<(i64, Uuid)>,
    user_id: i64,
    Json(input): Json<UpdateBookingServiceInput>,
) -> Result<Json<BookingServiceItem>, ApiError> {
    Ok(Json(
        service::update_booking_service(&pool, user_id, booking_id, item_id, input).await?,
    ))
}

pub async fn void_booking_service_handler(
    State(pool): State<DbPool>,
    Path((booking_id, item_id)): Path<(i64, Uuid)>,
    user_id: i64,
    Json(input): Json<VoidBookingServiceInput>,
) -> Result<Json<BookingServiceItem>, ApiError> {
    Ok(Json(
        service::void_booking_service(&pool, user_id, booking_id, item_id, input).await?,
    ))
}
