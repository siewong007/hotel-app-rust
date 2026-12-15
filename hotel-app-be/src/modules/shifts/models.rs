//! Shift handover logbook and cashier drawer close models.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShiftHandover {
    pub id: i64,
    pub shift_date: NaiveDate,
    pub shift_name: String,
    pub category: String,
    pub priority: String,
    pub title: String,
    pub body: String,
    pub room_id: Option<i64>,
    pub room_number: Option<String>,
    pub booking_id: Option<i64>,
    pub booking_number: Option<String>,
    pub is_pinned: bool,
    pub status: String,
    pub created_by: Option<i64>,
    pub created_by_name: Option<String>,
    pub acknowledged_by: Option<i64>,
    pub acknowledged_by_name: Option<String>,
    pub acknowledged_at: Option<DateTime<Utc>>,
    pub resolved_by: Option<i64>,
    pub resolved_by_name: Option<String>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ListHandoversQuery {
    pub shift_date: Option<NaiveDate>,
    pub shift_name: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    pub pinned_only: Option<bool>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ShiftHandoverListResponse {
    pub items: Vec<ShiftHandover>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateHandoverRequest {
    pub shift_date: Option<NaiveDate>,
    pub shift_name: String,
    pub category: Option<String>,
    pub priority: Option<String>,
    pub title: String,
    pub body: String,
    pub room_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub is_pinned: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateHandoverRequest {
    pub shift_date: Option<NaiveDate>,
    pub shift_name: Option<String>,
    pub category: Option<String>,
    pub priority: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub room_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub is_pinned: Option<bool>,
    pub clear_room: Option<bool>,
    pub clear_booking: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct HandoverPatch {
    pub shift_date: Option<NaiveDate>,
    pub shift_name: Option<String>,
    pub category: Option<String>,
    pub priority: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub room_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub is_pinned: Option<bool>,
    pub clear_room: bool,
    pub clear_booking: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashierShift {
    pub id: i64,
    pub shift_date: NaiveDate,
    pub shift_name: String,
    pub drawer_code: String,
    pub cashier_user_id: i64,
    pub cashier_name: Option<String>,
    pub status: String,
    pub opening_float: Decimal,
    pub expected_cash: Decimal,
    pub expected_card: Decimal,
    pub expected_bank_transfer: Decimal,
    pub expected_other: Decimal,
    pub counted_cash: Option<Decimal>,
    pub cash_variance: Option<Decimal>,
    pub closing_notes: Option<String>,
    pub opened_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub verified_by: Option<i64>,
    pub verified_by_name: Option<String>,
    pub verified_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ListCashierShiftsQuery {
    pub shift_date: Option<NaiveDate>,
    pub shift_name: Option<String>,
    pub drawer_code: Option<String>,
    pub status: Option<String>,
    pub cashier_user_id: Option<i64>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct CashierShiftListResponse {
    pub items: Vec<CashierShift>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Deserialize)]
pub struct CurrentCashierShiftQuery {
    pub drawer_code: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CurrentCashierShiftResponse {
    pub shift: Option<CashierShift>,
    pub open_shifts: Vec<CashierShift>,
}

#[derive(Debug, Deserialize)]
pub struct OpenCashierShiftRequest {
    pub shift_date: Option<NaiveDate>,
    pub shift_name: String,
    pub drawer_code: Option<String>,
    pub opening_float: Decimal,
}

#[derive(Debug, Deserialize)]
pub struct CloseCashierShiftRequest {
    pub counted_cash: Decimal,
    pub closing_notes: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ExpectedShiftTotals {
    pub expected_cash: Decimal,
    pub expected_card: Decimal,
    pub expected_bank_transfer: Decimal,
    pub expected_other: Decimal,
}
