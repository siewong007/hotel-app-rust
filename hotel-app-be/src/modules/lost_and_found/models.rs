//! Lost & Found item domain models.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LostAndFoundItem {
    pub id: i64,
    pub item_code: String,
    pub title: String,
    pub category: String,
    pub description: Option<String>,
    pub found_location: String,
    pub room_id: Option<i64>,
    pub room_number: Option<String>,
    pub booking_id: Option<i64>,
    pub booking_number: Option<String>,
    pub guest_id: Option<i64>,
    pub guest_name: Option<String>,
    pub found_date: NaiveDate,
    pub found_by_name: Option<String>,
    pub storage_location: Option<String>,
    pub status: String,
    pub claimed_by_name: Option<String>,
    pub claimed_id_number: Option<String>,
    pub claimed_at: Option<DateTime<Utc>>,
    pub shipping_tracking: Option<String>,
    pub disposal_notes: Option<String>,
    pub disposed_at: Option<DateTime<Utc>>,
    pub photo_url: Option<String>,
    pub notes: Option<String>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ListLostAndFoundQuery {
    pub status: Option<String>,
    pub category: Option<String>,
    pub room_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub from_date: Option<NaiveDate>,
    pub to_date: Option<NaiveDate>,
    pub search: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct LostAndFoundListResponse {
    pub items: Vec<LostAndFoundItem>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Serialize)]
pub struct LostAndFoundSummary {
    pub total: i64,
    pub stored: i64,
    pub matched: i64,
    pub claimed: i64,
    pub shipped: i64,
    pub disposed: i64,
    pub active_unclaimed: i64,
    pub older_than_30_days: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateLostAndFoundRequest {
    pub title: String,
    pub category: String,
    pub description: Option<String>,
    pub found_location: String,
    pub room_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub found_date: Option<NaiveDate>,
    pub found_by_name: Option<String>,
    pub storage_location: Option<String>,
    pub status: Option<String>,
    pub photo_url: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateLostAndFoundRequest {
    pub title: Option<String>,
    pub category: Option<String>,
    pub description: Option<String>,
    pub found_location: Option<String>,
    pub room_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub found_date: Option<NaiveDate>,
    pub found_by_name: Option<String>,
    pub storage_location: Option<String>,
    pub status: Option<String>,
    pub photo_url: Option<String>,
    pub notes: Option<String>,
    pub clear_room: Option<bool>,
    pub clear_booking: Option<bool>,
    pub clear_guest: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct LostAndFoundPatch {
    pub title: Option<String>,
    pub category: Option<String>,
    pub description: Option<String>,
    pub found_location: Option<String>,
    pub room_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub found_date: Option<NaiveDate>,
    pub found_by_name: Option<String>,
    pub storage_location: Option<String>,
    pub status: Option<String>,
    pub photo_url: Option<String>,
    pub notes: Option<String>,
    pub clear_room: bool,
    pub clear_booking: bool,
    pub clear_guest: bool,
}

#[derive(Debug, Deserialize)]
pub struct ClaimLostAndFoundRequest {
    pub claimed_by_name: String,
    pub claimed_id_number: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ShipLostAndFoundRequest {
    pub shipping_tracking: String,
    pub claimed_by_name: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct DisposeLostAndFoundRequest {
    pub disposal_notes: Option<String>,
}
