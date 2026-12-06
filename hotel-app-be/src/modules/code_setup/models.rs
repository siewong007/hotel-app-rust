//! DTOs and domain models for master code setup (`code_groups` and `code_items`).

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct CodeGroup {
    pub group_code: String,
    pub name: String,
    pub description: Option<String>,
    pub parent_group_code: Option<String>,
    pub is_public: bool,
    pub is_system: bool,
    pub allow_custom_items: bool,
    pub metadata_schema: Value,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct CodeGroupSummary {
    pub group_code: String,
    pub name: String,
    pub description: Option<String>,
    pub parent_group_code: Option<String>,
    pub is_public: bool,
    pub is_system: bool,
    pub allow_custom_items: bool,
    pub metadata_schema: Value,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub active_count: i64,
    pub total_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct CodeItem {
    pub id: i64,
    pub group_code: String,
    pub code: String,
    pub label: String,
    pub labels: Value,
    pub short_code: Option<String>,
    pub parent_item_id: Option<i64>,
    pub sort_order: i32,
    pub is_system: bool,
    pub is_default: bool,
    pub is_active: bool,
    pub effective_from: Option<NaiveDate>,
    pub effective_to: Option<NaiveDate>,
    pub metadata: Value,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicCodeItemDto {
    pub id: i64,
    pub code: String,
    pub label: String,
    pub resolved_label: String,
    pub short_code: Option<String>,
    pub parent_item_id: Option<i64>,
    pub sort_order: i32,
    pub is_default: bool,
    pub metadata: Value,
}

pub type PublicCodesMap = BTreeMap<String, Vec<PublicCodeItemDto>>;

#[derive(Debug, Clone, Deserialize)]
pub struct PublicCodesQuery {
    pub locale: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CodeItemsQuery {
    pub include_inactive: Option<bool>,
    pub as_of: Option<NaiveDate>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateCodeGroupInput {
    pub group_code: String,
    pub name: String,
    pub description: Option<String>,
    pub parent_group_code: Option<String>,
    pub is_public: Option<bool>,
    pub allow_custom_items: Option<bool>,
    pub metadata_schema: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateCodeGroupInput {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub is_public: Option<bool>,
    pub allow_custom_items: Option<bool>,
    pub metadata_schema: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateCodeItemInput {
    pub code: String,
    pub label: String,
    pub labels: Option<Value>,
    pub short_code: Option<String>,
    pub parent_item_id: Option<i64>,
    pub sort_order: Option<i32>,
    pub is_default: Option<bool>,
    pub is_active: Option<bool>,
    pub effective_from: Option<NaiveDate>,
    pub effective_to: Option<NaiveDate>,
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateCodeItemInput {
    pub code: Option<String>,
    pub label: Option<String>,
    pub labels: Option<Value>,
    pub short_code: Option<Option<String>>,
    pub parent_item_id: Option<Option<i64>>,
    pub sort_order: Option<i32>,
    pub is_default: Option<bool>,
    pub is_active: Option<bool>,
    pub effective_from: Option<Option<NaiveDate>>,
    pub effective_to: Option<Option<NaiveDate>>,
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReorderCodeItemsInput {
    pub item_ids: Vec<i64>,
}
