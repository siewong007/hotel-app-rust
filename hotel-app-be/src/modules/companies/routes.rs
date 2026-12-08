//! Company routes

use super::handlers;
use crate::core::db::DbPool;
use axum::{
    Router,
    routing::{get, put},
};

/// Create company routes
pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/companies",
            get(handlers::list_companies_handler).post(handlers::create_company_handler),
        )
        .route(
            "/companies/{id}",
            put(handlers::update_company_handler)
                .get(handlers::get_company_handler)
                .delete(handlers::delete_company_handler),
        )
}
