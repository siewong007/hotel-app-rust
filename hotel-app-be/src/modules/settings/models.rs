//! System settings models

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// System setting entry
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SystemSetting {
    pub id: i64,
    pub key: String,
    pub value: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub value_type: Option<String>,
    pub is_public: bool,
    /// The seeded default this key can be reset to. `None` when the key has no
    /// recorded default — including every row on a database created before the
    /// `default_value` column existed.
    #[serde(default)]
    pub default_value: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Optional filter for `GET /settings`.
#[derive(Debug, Deserialize)]
pub struct SettingsListQuery {
    pub category: Option<String>,
}

/// A single setting flagged `is_public` — safe to expose without authentication.
/// Only the key/value pair is returned; metadata stays behind `settings:read`.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct PublicSetting {
    pub key: String,
    pub value: String,
}

/// Input for updating a system setting
#[derive(Debug, Serialize, Deserialize)]
pub struct SystemSettingUpdate {
    pub value: String,
}

/// Response containing available rate codes
#[derive(Debug, Serialize, Deserialize)]
pub struct RateCodesResponse {
    pub rate_codes: Vec<String>,
}

/// Response containing available market codes
#[derive(Debug, Serialize, Deserialize)]
pub struct MarketCodesResponse {
    pub market_codes: Vec<String>,
}

/// Scheduled festive theme window stored in `seasonal_theme_schedules`.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SeasonalThemeSchedule {
    pub id: i64,
    pub season: String,
    pub label: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub priority: i32,
    pub auto_revert_to: String,
    pub enabled: bool,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Payload for `POST /settings/seasonal-schedules`.
#[derive(Debug, Clone, Deserialize)]
pub struct CreateSeasonalScheduleInput {
    pub season: String,
    pub label: Option<String>,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub priority: Option<i32>,
    pub auto_revert_to: Option<String>,
    pub enabled: Option<bool>,
}

/// Payload for `PATCH /settings/seasonal-schedules/{id}`.
#[derive(Debug, Clone, Deserialize)]
pub struct UpdateSeasonalScheduleInput {
    pub season: Option<String>,
    pub label: Option<String>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub priority: Option<i32>,
    pub auto_revert_to: Option<String>,
    pub enabled: Option<bool>,
}

/// Payload for `POST /settings/seasonal-schedules/apply-presets`.
#[derive(Debug, Clone, Deserialize)]
pub struct ApplySeasonalPresetsInput {
    pub year: Option<i32>,
}

/// Response for preset installation.
#[derive(Debug, Clone, Serialize)]
pub struct ApplySeasonalPresetsResult {
    pub created: Vec<SeasonalThemeSchedule>,
    pub skipped: usize,
}
