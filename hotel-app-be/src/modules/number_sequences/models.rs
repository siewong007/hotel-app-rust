//! Models for atomic document number sequences (`number_sequences`).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct NumberSequenceRow {
    pub seq_code: String,
    pub name: String,
    pub prefix: String,
    pub separator: String,
    pub date_format: String,
    pub reset_period: String,
    pub pad_length: i16,
    pub next_start_value: i64,
    pub is_active: bool,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub current_period_key: String,
    pub current_counter: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NumberSequenceView {
    pub seq_code: String,
    pub name: String,
    pub prefix: String,
    pub separator: String,
    pub date_format: String,
    pub reset_period: String,
    pub pad_length: i16,
    pub next_start_value: i64,
    pub is_active: bool,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub current_period_key: String,
    pub current_counter: i64,
    pub sample_next: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateNumberSequenceInput {
    pub name: Option<String>,
    pub prefix: Option<String>,
    pub separator: Option<String>,
    pub date_format: Option<String>,
    pub reset_period: Option<String>,
    pub pad_length: Option<i16>,
    pub next_start_value: Option<i64>,
    pub is_active: Option<bool>,
}
