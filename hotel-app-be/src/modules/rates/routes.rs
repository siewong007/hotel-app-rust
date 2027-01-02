//! Rate plan routes
//!
//! Routes for rate plans and room rates management.

use super::handlers;
use crate::core::db::DbPool;
use axum::{
    Router,
    routing::{delete, get, post},
};

/// Create rate routes
pub fn routes() -> Router<DbPool> {
    Router::new()
        // Rate plan routes
        .route(
            "/rate-plans",
            get(handlers::get_rate_plans).post(handlers::create_rate_plan),
        )
        .route(
            "/rate-plans/{id}",
            get(handlers::get_rate_plan)
                .patch(handlers::update_rate_plan)
                .delete(handlers::delete_rate_plan),
        )
        .route(
            "/rate-plans/{id}/with-rates",
            get(handlers::get_rate_plan_with_rates),
        )
        // Per-date rate restrictions & stay quote
        .route(
            "/rates/plans/{id}/restrictions",
            get(handlers::list_rate_plan_restrictions).put(handlers::upsert_rate_plan_restrictions),
        )
        .route(
            "/rates/plans/{id}/restrictions/{date}",
            delete(handlers::delete_rate_plan_restriction),
        )
        .route("/rates/quote", get(handlers::quote_stay_rate))
        // Room rate routes
        .route(
            "/room-rates",
            get(handlers::get_room_rates).post(handlers::create_room_rate),
        )
        .route("/room-rates/bulk", post(handlers::bulk_upsert_room_rates))
        .route(
            "/room-rates/by-plan/{rate_plan_id}",
            get(handlers::get_room_rates_by_plan),
        )
        .route(
            "/room-rates/{id}",
            get(handlers::get_room_rate)
                .patch(handlers::update_room_rate)
                .delete(handlers::delete_room_rate),
        )
        .route("/room-rates/applicable", get(handlers::get_applicable_rate))
        // Room types for rate management
        .route(
            "/rate-management/room-types",
            get(handlers::get_room_types_for_rates),
        )
}
