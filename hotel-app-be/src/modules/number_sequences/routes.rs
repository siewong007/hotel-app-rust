//! Routes for atomic document number sequences (`number_sequences`).

use super::handlers;
use crate::core::db::DbPool;
use axum::{Router, routing::get};

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/number-sequences", get(handlers::list_sequences_handler))
        .route(
            "/number-sequences/{seq_code}",
            axum::routing::patch(handlers::update_sequence_handler),
        )
}
