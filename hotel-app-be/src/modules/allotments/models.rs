use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct RoomAllotment {
    pub id: i64,
    pub allotment_code: String,
    pub name: String,
    pub company_id: Option<i64>,
    pub company_name: Option<String>,
    pub room_type_id: i64,
    pub room_type_name: Option<String>,
    pub room_type_code: Option<String>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub rooms_blocked: i32,
    pub rooms_picked_up: i32,
    pub rooms_remaining: i32,
    pub cutoff_date: NaiveDate,
    pub negotiated_rate: Option<Decimal>,
    pub status: String,
    pub contact_name: Option<String>,
    pub contact_email: Option<String>,
    pub notes: Option<String>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AllotmentSummary {
    pub total_allotments: i64,
    pub active_allotments: i64,
    pub released_allotments: i64,
    pub total_rooms_blocked: i64,
    pub total_rooms_picked_up: i64,
    pub total_rooms_remaining: i64,
    pub upcoming_cutoffs: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AllotmentListQuery {
    pub status: Option<String>,
    pub company_id: Option<i64>,
    pub room_type_id: Option<i64>,
    pub search: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateAllotmentRequest {
    pub allotment_code: Option<String>,
    pub name: String,
    pub company_id: Option<i64>,
    pub room_type_id: i64,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub rooms_blocked: i32,
    pub cutoff_date: Option<NaiveDate>,
    pub negotiated_rate: Option<Decimal>,
    pub contact_name: Option<String>,
    pub contact_email: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateAllotmentRequest {
    pub name: Option<String>,
    pub company_id: Option<i64>,
    pub room_type_id: Option<i64>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    pub rooms_blocked: Option<i32>,
    pub cutoff_date: Option<NaiveDate>,
    pub negotiated_rate: Option<Decimal>,
    pub status: Option<String>,
    pub contact_name: Option<String>,
    pub contact_email: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PickupAllotmentRequest {
    #[serde(alias = "rooms")]
    pub delta: Option<i32>,
}
