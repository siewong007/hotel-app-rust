use axum::{
    Router,
    routing::{get, post},
};

use super::handlers;
use crate::core::db::DbPool;

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/allotments",
            get(handlers::list_allotments_handler).post(handlers::create_allotment_handler),
        )
        .route(
            "/allotments/summary",
            get(handlers::summary_allotments_handler),
        )
        .route(
            "/allotments/{id}",
            get(handlers::get_allotment_handler)
                .patch(handlers::update_allotment_handler)
                .delete(handlers::delete_allotment_handler),
        )
        .route(
            "/allotments/{id}/pickup",
            post(handlers::pickup_allotment_handler),
        )
        .route(
            "/allotments/{id}/release",
            post(handlers::release_allotment_handler),
        )
}
