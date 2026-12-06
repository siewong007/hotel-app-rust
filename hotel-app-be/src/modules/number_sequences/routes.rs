//! Routes for atomic document number sequences (`number_sequences`).

use super::{handlers, models};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::require_permission_helper;
use axum::{
    Router,
    extract::{Path, State},
    http::HeaderMap,
    response::Json,
    routing::get,
};

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/number-sequences", get(list_sequences))
        .route(
            "/number-sequences/{seq_code}",
            axum::routing::patch(update_sequence),
        )
}

async fn list_sequences(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<models::NumberSequenceView>>, ApiError> {
    require_permission_helper(&pool, &headers, "settings:read").await?;
    handlers::list_sequences_handler(State(pool)).await
}

async fn update_sequence(
    State(pool): State<DbPool>,
    path: Path<String>,
    headers: HeaderMap,
    Json(input): Json<models::UpdateNumberSequenceInput>,
) -> Result<Json<models::NumberSequenceView>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "settings:manage").await?;
    handlers::update_sequence_handler(State(pool), path, user_id, Json(input)).await
}
