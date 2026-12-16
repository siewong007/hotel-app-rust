use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct EventVenue {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub venue_type: String,
    pub floor: Option<String>,
    pub location: Option<String>,
    pub area_sqm: Option<Decimal>,
    pub capacities_json: Value,
    pub hourly_rate: Decimal,
    pub half_day_rate: Decimal,
    pub full_day_rate: Decimal,
    pub amenities_json: Value,
    pub status: String,
    pub notes: Option<String>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct VenueListQuery {
    pub status: Option<String>,
    pub venue_type: Option<String>,
    pub search: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateVenueRequest {
    pub code: String,
    pub name: String,
    pub venue_type: String,
    pub floor: Option<String>,
    pub location: Option<String>,
    pub area_sqm: Option<Decimal>,
    pub capacities_json: Option<Value>,
    pub hourly_rate: Option<Decimal>,
    pub half_day_rate: Option<Decimal>,
    pub full_day_rate: Option<Decimal>,
    pub amenities_json: Option<Value>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateVenueRequest {
    pub code: Option<String>,
    pub name: Option<String>,
    pub venue_type: Option<String>,
    pub floor: Option<String>,
    pub location: Option<String>,
    pub area_sqm: Option<Decimal>,
    pub capacities_json: Option<Value>,
    pub hourly_rate: Option<Decimal>,
    pub half_day_rate: Option<Decimal>,
    pub full_day_rate: Option<Decimal>,
    pub amenities_json: Option<Value>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HotelEvent {
    pub id: i64,
    pub event_code: String,
    pub title: String,
    pub event_type: String,
    pub venue_id: i64,
    pub venue_code: Option<String>,
    pub venue_name: Option<String>,
    pub venue_location: Option<String>,
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    pub setup_minutes: i32,
    pub teardown_minutes: i32,
    pub expected_attendees: i32,
    pub guaranteed_attendees: Option<i32>,
    pub setup_style: String,
    pub status: String,
    pub organizer_name: Option<String>,
    pub organizer_email: Option<String>,
    pub organizer_phone: Option<String>,
    pub company_id: Option<i64>,
    pub company_name: Option<String>,
    pub guest_id: Option<i64>,
    pub guest_name: Option<String>,
    pub allotment_id: Option<i64>,
    pub allotment_code: Option<String>,
    pub allotment_name: Option<String>,
    pub venue_fee: Decimal,
    pub packages_total: Decimal,
    pub tax_amount: Decimal,
    pub total_amount: Decimal,
    pub deposit_amount: Decimal,
    pub paid_amount: Decimal,
    pub currency: String,
    pub ledger_id: Option<i64>,
    pub is_public_guest_event: bool,
    pub public_description: Option<String>,
    pub av_notes: Option<String>,
    pub dietary_notes: Option<String>,
    pub internal_notes: Option<String>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct EventListQuery {
    pub status: Option<String>,
    pub event_type: Option<String>,
    pub venue_id: Option<i64>,
    pub company_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub allotment_id: Option<i64>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub is_public_guest_event: Option<bool>,
    pub search: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EventsSummary {
    pub total_events: i64,
    pub inquiry_events: i64,
    pub tentative_events: i64,
    pub confirmed_events: i64,
    pub in_progress_events: i64,
    pub completed_events: i64,
    pub cancelled_events: i64,
    pub upcoming_events: i64,
    pub total_revenue: Decimal,
    pub total_paid: Decimal,
    pub total_venues: i64,
    pub active_venues: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateEventRequest {
    pub event_code: Option<String>,
    pub title: String,
    pub event_type: String,
    pub venue_id: i64,
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    pub setup_minutes: Option<i32>,
    pub teardown_minutes: Option<i32>,
    pub expected_attendees: Option<i32>,
    pub guaranteed_attendees: Option<i32>,
    pub setup_style: Option<String>,
    pub status: Option<String>,
    pub organizer_name: Option<String>,
    pub organizer_email: Option<String>,
    pub organizer_phone: Option<String>,
    pub company_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub allotment_id: Option<i64>,
    pub venue_fee: Option<Decimal>,
    pub deposit_amount: Option<Decimal>,
    pub paid_amount: Option<Decimal>,
    pub currency: Option<String>,
    pub is_public_guest_event: Option<bool>,
    pub public_description: Option<String>,
    pub av_notes: Option<String>,
    pub dietary_notes: Option<String>,
    pub internal_notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateEventRequest {
    pub title: Option<String>,
    pub event_type: Option<String>,
    pub venue_id: Option<i64>,
    pub start_at: Option<DateTime<Utc>>,
    pub end_at: Option<DateTime<Utc>>,
    pub setup_minutes: Option<i32>,
    pub teardown_minutes: Option<i32>,
    pub expected_attendees: Option<i32>,
    pub guaranteed_attendees: Option<i32>,
    pub setup_style: Option<String>,
    pub status: Option<String>,
    pub organizer_name: Option<String>,
    pub organizer_email: Option<String>,
    pub organizer_phone: Option<String>,
    pub company_id: Option<Option<i64>>,
    pub guest_id: Option<Option<i64>>,
    pub allotment_id: Option<Option<i64>>,
    pub venue_fee: Option<Decimal>,
    pub deposit_amount: Option<Decimal>,
    pub paid_amount: Option<Decimal>,
    pub currency: Option<String>,
    pub is_public_guest_event: Option<bool>,
    pub public_description: Option<String>,
    pub av_notes: Option<String>,
    pub dietary_notes: Option<String>,
    pub internal_notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EventLineItem {
    pub id: i64,
    pub event_id: i64,
    pub category: String,
    pub description: String,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub tax_amount: Decimal,
    pub total_price: Decimal,
    pub notes: Option<String>,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateLineItemRequest {
    pub category: String,
    pub description: String,
    pub quantity: Option<Decimal>,
    pub unit_price: Decimal,
    pub tax_amount: Option<Decimal>,
    pub total_price: Option<Decimal>,
    pub notes: Option<String>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateLineItemRequest {
    pub category: Option<String>,
    pub description: Option<String>,
    pub quantity: Option<Decimal>,
    pub unit_price: Option<Decimal>,
    pub tax_amount: Option<Decimal>,
    pub total_price: Option<Decimal>,
    pub notes: Option<String>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EventTask {
    pub id: i64,
    pub event_id: i64,
    pub title: String,
    pub department: String,
    pub due_at: Option<DateTime<Utc>>,
    pub assigned_to: Option<i64>,
    pub assigned_to_name: Option<String>,
    pub status: String,
    pub notes: Option<String>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTaskRequest {
    pub title: String,
    pub department: String,
    pub due_at: Option<DateTime<Utc>>,
    pub assigned_to: Option<i64>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateTaskRequest {
    pub title: Option<String>,
    pub department: Option<String>,
    pub due_at: Option<Option<DateTime<Utc>>>,
    pub assigned_to: Option<Option<i64>>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BeoOrganizerSummary {
    pub name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BeoCompanySummary {
    pub id: i64,
    pub company_name: String,
    pub registration_number: Option<String>,
    pub contact_person: Option<String>,
    pub contact_email: Option<String>,
    pub contact_phone: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BeoGuestSummary {
    pub id: i64,
    pub nick_name: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub vip_status: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BeoAllotmentSummary {
    pub id: i64,
    pub allotment_code: String,
    pub name: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub rooms_blocked: i32,
    pub rooms_picked_up: i32,
    pub rooms_remaining: i32,
    pub cutoff_date: NaiveDate,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BeoNotesSummary {
    pub av_notes: Option<String>,
    pub dietary_notes: Option<String>,
    pub internal_notes: Option<String>,
    pub public_description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BeoLineItemGroup {
    pub category: String,
    pub items: Vec<EventLineItem>,
    pub subtotal: Decimal,
    pub tax_total: Decimal,
    pub total: Decimal,
}

#[derive(Debug, Clone, Serialize)]
pub struct BeoTotalsSummary {
    pub currency: String,
    pub venue_fee: Decimal,
    pub packages_total: Decimal,
    pub tax_amount: Decimal,
    pub total_amount: Decimal,
    pub deposit_amount: Decimal,
    pub paid_amount: Decimal,
    pub balance_due: Decimal,
}

#[derive(Debug, Clone, Serialize)]
pub struct BanquetEventOrder {
    pub event: HotelEvent,
    pub venue: EventVenue,
    pub organizer: BeoOrganizerSummary,
    pub company: Option<BeoCompanySummary>,
    pub guest: Option<BeoGuestSummary>,
    pub allotment: Option<BeoAllotmentSummary>,
    pub notes: BeoNotesSummary,
    pub line_items_by_category: Vec<BeoLineItemGroup>,
    pub totals: BeoTotalsSummary,
    pub tasks: Vec<EventTask>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PostEventToLedgerRequest {
    pub folio_type: Option<String>,
    pub due_date: Option<NaiveDate>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PostEventToLedgerResponse {
    pub event_id: i64,
    pub event_code: String,
    pub ledger_id: i64,
    pub invoice_number: Option<String>,
    pub amount: Decimal,
    pub currency: String,
    pub folio_type: String,
    pub post_type: String,
    pub expense_type: String,
    pub department_code: String,
    pub reference_number: Option<String>,
    pub already_posted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublicGuestEvent {
    pub event_code: String,
    pub title: String,
    pub event_type: String,
    pub venue_name: String,
    pub venue_location: Option<String>,
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    pub public_description: Option<String>,
}
