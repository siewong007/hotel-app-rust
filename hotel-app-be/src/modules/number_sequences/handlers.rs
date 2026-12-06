//! HTTP handlers for atomic document number sequences.

use super::models::*;
use super::service;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use axum::{
    extract::{Path, State},
    response::Json,
};

pub async fn list_sequences_handler(
    State(pool): State<DbPool>,
) -> Result<Json<Vec<NumberSequenceView>>, ApiError> {
    Ok(Json(service::list_sequences(&pool).await?))
}

pub async fn update_sequence_handler(
    State(pool): State<DbPool>,
    Path(seq_code): Path<String>,
    user_id: i64,
    Json(input): Json<UpdateNumberSequenceInput>,
) -> Result<Json<NumberSequenceView>, ApiError> {
    Ok(Json(
        service::update_sequence(&pool, &seq_code, input, user_id).await?,
    ))
}
