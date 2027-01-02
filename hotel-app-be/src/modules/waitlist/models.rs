use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct WaitlistEntry {
    pub id: i64,
    pub guest_id: Option<i64>,
    pub guest_name: String,
    pub guest_email: Option<String>,
    pub guest_phone: Option<String>,
    pub room_type_id: i64,
    pub room_type_name: Option<String>,
    pub room_type_code: Option<String>,
    pub check_in_date: NaiveDate,
    pub check_out_date: NaiveDate,
    pub adults: i32,
    pub children: i32,
    pub max_rate: Option<Decimal>,
    pub priority: i32,
    pub status: String,
    pub notes: Option<String>,
    pub converted_booking_id: Option<i64>,
    pub notified_at: Option<DateTime<Utc>>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WaitlistMatch {
    #[serde(flatten)]
    pub entry: WaitlistEntry,
    pub available_rooms: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WaitlistListQuery {
    pub status: Option<String>,
    pub room_type_id: Option<i64>,
    pub check_in_from: Option<NaiveDate>,
    pub check_in_to: Option<NaiveDate>,
    pub search: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateWaitlistRequest {
    pub guest_id: Option<i64>,
    pub guest_name: String,
    pub guest_email: Option<String>,
    pub guest_phone: Option<String>,
    pub room_type_id: i64,
    pub check_in_date: NaiveDate,
    pub check_out_date: NaiveDate,
    pub adults: Option<i32>,
    pub children: Option<i32>,
    pub max_rate: Option<Decimal>,
    pub priority: Option<i32>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateWaitlistRequest {
    pub guest_name: Option<String>,
    pub guest_email: Option<String>,
    pub guest_phone: Option<String>,
    pub room_type_id: Option<i64>,
    pub check_in_date: Option<NaiveDate>,
    pub check_out_date: Option<NaiveDate>,
    pub adults: Option<i32>,
    pub children: Option<i32>,
    pub max_rate: Option<Decimal>,
    pub priority: Option<i32>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct NotifyWaitlistRequest {
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ConvertWaitlistRequest {
    #[serde(alias = "booking_id")]
    pub converted_booking_id: Option<i64>,
}
