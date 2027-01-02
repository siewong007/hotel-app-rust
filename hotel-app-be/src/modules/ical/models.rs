use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct IcalFeed {
    pub id: i64,
    pub room_id: Option<i64>,
    pub room_number: Option<String>,
    pub room_type_id: Option<i64>,
    pub room_type_name: Option<String>,
    pub channel_id: Option<i64>,
    pub channel_name: Option<String>,
    pub name: String,
    pub direction: String,
    pub external_url: Option<String>,
    pub is_active: bool,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub last_sync_status: Option<String>,
    pub last_sync_error: Option<String>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IcalFeedCreateResponse {
    #[serde(flatten)]
    pub feed: IcalFeed,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IcalExternalEvent {
    pub id: i64,
    pub feed_id: i64,
    pub external_uid: String,
    pub summary: Option<String>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub has_conflict: bool,
    pub conflict_booking_id: Option<i64>,
    pub raw_status: Option<String>,
    pub synced_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IcalConflictItem {
    pub event_id: i64,
    pub feed_id: i64,
    pub feed_name: String,
    pub room_id: Option<i64>,
    pub room_number: Option<String>,
    pub room_type_id: Option<i64>,
    pub external_uid: String,
    pub summary: Option<String>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub conflict_booking_id: Option<i64>,
    pub conflict_booking_number: Option<String>,
    pub synced_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IcalSyncResult {
    pub feed_id: i64,
    pub events_parsed: usize,
    pub events_upserted: usize,
    pub conflicts_detected: usize,
    pub synced_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IcalFeedListQuery {
    pub direction: Option<String>,
    pub room_id: Option<i64>,
    pub room_type_id: Option<i64>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateIcalFeedRequest {
    pub name: String,
    pub direction: String,
    pub room_id: Option<i64>,
    pub room_type_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub external_url: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateIcalFeedRequest {
    pub name: Option<String>,
    pub room_id: Option<i64>,
    pub room_type_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub external_url: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct ExportCalendarItem {
    pub uid: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedIcsEvent {
    pub uid: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub summary: Option<String>,
    pub status: Option<String>,
}
