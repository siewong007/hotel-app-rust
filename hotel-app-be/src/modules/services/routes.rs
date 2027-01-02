//! Routes for the chargeable services catalog and booking folio add-ons.

use super::{handlers, models};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::require_permission_helper;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, patch, post},
};
use uuid::Uuid;

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/booking/services",
            get(handlers::list_public_services_handler),
        )
        .route("/services", get(list_services).post(create_service))
        .route(
            "/services/{id}",
            get(get_service)
                .patch(update_service)
                .delete(delete_service),
        )
        .route(
            "/bookings/{booking_id}/services",
            get(list_booking_services).post(add_booking_service),
        )
        .route(
            "/bookings/{booking_id}/services/{item_id}",
            patch(update_booking_service),
        )
        .route(
            "/bookings/{booking_id}/services/{item_id}/void",
            post(void_booking_service),
        )
}

async fn list_services(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<models::ServiceListQuery>,
) -> Result<Json<Vec<models::ServiceCatalogItem>>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::list_services_handler(State(pool), query).await
}

async fn create_service(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<models::CreateServiceInput>,
) -> Result<(StatusCode, Json<models::ServiceCatalogItem>), ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:manage").await?;
    handlers::create_service_handler(State(pool), user_id, Json(input)).await
}

async fn get_service(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::ServiceCatalogItem>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::get_service_handler(State(pool), path).await
}

async fn update_service(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(input): Json<models::UpdateServiceInput>,
) -> Result<Json<models::ServiceCatalogItem>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:manage").await?;
    handlers::update_service_handler(State(pool), path, user_id, Json(input)).await
}

async fn delete_service(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::DeleteServiceResponse>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:manage").await?;
    handlers::delete_service_handler(State(pool), path, user_id).await
}

async fn list_booking_services(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
) -> Result<Json<models::BookingServicesResponse>, ApiError> {
    require_permission_helper(&pool, &headers, "bookings:read").await?;
    handlers::list_booking_services_handler(State(pool), path).await
}

async fn add_booking_service(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<i64>,
    Json(input): Json<models::AddBookingServiceInput>,
) -> Result<(StatusCode, Json<models::BookingServiceItem>), ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::add_booking_service_handler(State(pool), path, user_id, Json(input)).await
}

async fn update_booking_service(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<(i64, Uuid)>,
    Json(input): Json<models::UpdateBookingServiceInput>,
) -> Result<Json<models::BookingServiceItem>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::update_booking_service_handler(State(pool), path, user_id, Json(input)).await
}

async fn void_booking_service(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    path: Path<(i64, Uuid)>,
    Json(input): Json<models::VoidBookingServiceInput>,
) -> Result<Json<models::BookingServiceItem>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;
    handlers::void_booking_service_handler(State(pool), path, user_id, Json(input)).await
}
