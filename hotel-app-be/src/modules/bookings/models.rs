//! Booking-related models

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::models::{GuestEkycStatusSummary, GuestUpdateInput};

/// Pagination and filter query parameters for bookings.
///
/// `Default` is derived so tests can build a params struct around the one or
/// two fields they care about; every field is already `Option`, so the default
/// is "no filter" and adding a field cannot silently change an existing query.
#[derive(Debug, Default, Deserialize)]
pub struct BookingPaginationParams {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    /// General text search: guest name, booking fields, invoices, and linked ledger fields.
    pub search: Option<String>,
    /// Filter by exact booking status. Pass "all" to include every status (including voided).
    pub status: Option<String>,
    /// Filter by room number (partial match).
    pub room_number: Option<String>,
    /// Filter by exact payment method.
    pub payment_method: Option<String>,
    /// Filter by online booking channel (matched against booking source/remarks).
    pub online_channel: Option<String>,
    /// Only return bookings billed to a company.
    pub company_billed: Option<bool>,
    /// Only bookings whose check-in date matches this date.
    pub date_search: Option<NaiveDate>,
    /// Bookings with check-in >= this date.
    pub check_in_from: Option<NaiveDate>,
    /// Bookings with check-in <= this date.
    pub check_in_to: Option<NaiveDate>,
    /// When set alongside a stay window, also retain currently in-house stays
    /// (`checked_in`, `auto_checked_in`) even if overdue past `check_in_from`.
    pub include_in_house: Option<bool>,
    /// Filter by calendar month (bookings overlapping this month). Pass a date in YYYY-MM-01 format.
    pub month_search: Option<NaiveDate>,
    /// Bookings board view: `arriving`, `in_house`, `departing`, `upcoming`,
    /// `balance`, `normal_balance`, `company_balance`. Applies exactly the
    /// predicate behind the matching summary count, so the card's number and
    /// the list it opens always agree. `all`, absent and unrecognised values
    /// mean no view filter. See `modules::bookings::summary::board_view_filter`.
    pub view: Option<String>,
    /// Column to sort by.
    pub sort_by: Option<String>,
    /// Sort direction: asc | desc.
    pub sort_order: Option<String>,
    /// Multi-column sort clauses: `field:dir,field2:dir`. Overrides `sort_by`/`sort_order` when non-empty.
    pub sort: Option<String>,
}

/// Lightweight booking statistics.
#[derive(Debug, Serialize)]
pub struct BookingStats {
    pub total: i64,
    pub checked_in: i64,
    pub confirmed: i64,
    pub today_check_ins: i64,
    pub today_check_outs: i64,
    pub pending: i64,
    pub active: i64,
    pub total_revenue: f64,
    pub revenue_last_7_days: Vec<BookingRevenuePoint>,
}

#[derive(Debug, Serialize)]
pub struct BookingRevenuePoint {
    pub date: NaiveDate,
    pub revenue: f64,
}

/// The bookings board's operational figures, computed server-side.
///
/// Replaces a client-side reduction over the entire non-voided bookings table.
/// See `modules::bookings::summary` for each predicate and why it is worded the
/// way it is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookingBoardSummary {
    /// Stays arriving today that have not already been checked in or closed.
    pub arriving: i64,
    /// Of those, the ones whose status actually permits check-in now.
    pub ready_to_check_in: i64,
    pub in_house: i64,
    /// Headcount, not room count: `SUM(adults + children)` over in-house stays.
    pub guests_in_house: i64,
    pub departing: i64,
    pub upcoming: i64,
    /// Non-company stays past checkout still carrying a balance.
    pub normal_due: i64,
    pub normal_due_amount: Decimal,
    /// Company-billed stays past their payment terms still carrying a balance.
    pub company_due: i64,
    pub company_due_amount: Decimal,
    /// Months after checkout before a company stay counts as overdue. Returned
    /// so the UI can label the bucket without hardcoding the same number twice.
    pub company_outstanding_months: i32,
}

/// Paginated response wrapper.
#[derive(Debug, Serialize)]
pub struct PaginatedResponse<T: Serialize> {
    pub data: T,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

/// Core booking entity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Booking {
    pub id: i64,
    pub booking_number: String,
    pub guest_id: i64,
    pub room_id: i64,
    pub check_in_date: NaiveDate,
    pub check_out_date: NaiveDate,
    pub room_rate: Decimal,
    pub subtotal: Decimal,
    pub tax_amount: Option<Decimal>,
    pub discount_amount: Option<Decimal>,
    pub total_amount: Decimal,
    /// Settlement currency (ISO 4217, e.g. "USD"/"MYR"). Sourced from the
    /// `bookings.currency` column. `None` when a query does not select it (most
    /// booking fetches don't need it); guest-portal payment paths do select it.
    pub currency: Option<String>,
    pub status: String,
    pub payment_status: Option<String>,
    pub payment_method: Option<String>,
    pub adults: Option<i32>,
    pub children: Option<i32>,
    pub special_requests: Option<String>,
    pub remarks: Option<String>,
    pub source: Option<String>,
    pub booking_channel_id: Option<i64>,
    pub ota_reference: Option<String>,
    pub market_code: Option<String>,
    pub discount_percentage: Option<Decimal>,
    pub rate_override_weekday: Option<Decimal>,
    pub rate_override_weekend: Option<Decimal>,
    pub pre_checkin_completed: Option<bool>,
    pub pre_checkin_completed_at: Option<DateTime<Utc>>,
    /// Capability token for the unauthenticated guest portal. Never serialized
    /// into API responses; guests obtain it only via POST /guest-portal/verify
    /// or an anonymous booking confirmation. Stored as `sha256:<hex>` (legacy
    /// plaintext rows still authenticate until they are overwritten).
    #[serde(skip_serializing)]
    pub pre_checkin_token: Option<String>,
    #[serde(skip_serializing)]
    pub pre_checkin_token_expires_at: Option<DateTime<Utc>>,
    pub created_by: Option<i64>,
    pub is_complimentary: Option<bool>,
    pub complimentary_reason: Option<String>,
    pub complimentary_start_date: Option<NaiveDate>,
    pub complimentary_end_date: Option<NaiveDate>,
    pub original_total_amount: Option<Decimal>,
    pub complimentary_nights: Option<i32>,
    pub deposit_paid: Option<bool>,
    pub deposit_amount: Option<Decimal>,
    pub deposit_paid_at: Option<DateTime<Utc>>,
    pub company_id: Option<i64>,
    pub company_name: Option<String>,
    pub payment_note: Option<String>,
    pub daily_rates: Option<serde_json::Value>,

    pub cleaning_preference: Option<bool>,
    /// Guest's room smoking preference from the portal (`smoking` /
    /// `non_smoking`); NULL = no preference. Tolerant: absent from most
    /// SELECT lists.
    pub smoking_preference: Option<String>,
    /// Channel attribution economics snapshotted at write time — later rule
    /// edits never rewrite these. Tolerant: absent from most SELECT lists.
    pub rate_plan_id: Option<i64>,
    pub commission_amount: Option<Decimal>,
    pub net_revenue: Option<Decimal>,
    /// Resolved rule/commission detail frozen at write time (JSONB).
    pub channel_pricing_snapshot: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for creating a booking
#[derive(Debug, Serialize, Deserialize)]
pub struct BookingInput {
    pub guest_id: i64,
    pub room_id: i64,
    pub check_in_date: String,
    pub check_out_date: String,
    pub post_type: Option<String>,
    pub rate_code: Option<String>,
    pub booking_remarks: Option<String>,
    pub is_tourist: Option<bool>,
    pub tourism_tax_amount: Option<f64>,
    pub extra_bed_count: Option<i32>,
    pub extra_bed_charge: Option<f64>,
    pub late_checkout_penalty: Option<f64>,
    pub payment_method: Option<String>,
    pub payment_status: Option<String>, // unpaid, unpaid_deposit, paid
    pub amount_paid: Option<f64>,
    pub source: Option<String>, // walk_in, online, phone, agent
    pub booking_channel_id: Option<i64>,
    /// Rate plan the staff member attached; drives channel-rule scoping.
    pub rate_plan_id: Option<i64>,
    /// Explicit commission terms for this booking — win over dated rules and
    /// channel defaults when supplied (e.g. an actual OTA statement).
    pub commission_type_override: Option<String>,
    pub commission_value_override: Option<f64>,
    pub commission_scope_override: Option<String>,
    pub ota_reference: Option<String>,
    pub booking_number: Option<String>, // Optional - if provided, use this instead of auto-generating
    pub deposit_paid: Option<bool>,
    pub deposit_amount: Option<f64>,
    /// Tender actually collected for the deposit (cash, card…). When set it —
    /// not `payment_method` (the bill's tender) — lands on the deposit row.
    pub deposit_payment_method: Option<String>,
    pub room_rate_override: Option<f64>,
    pub special_requests: Option<String>,
    pub daily_rates: Option<serde_json::Value>,
    pub cleaning_preference: Option<bool>,
    /// Company / city-ledger billing, attached at booking time (e.g. inline from
    /// the check-in advisory in the walk-in flow).
    pub company_id: Option<i64>,
    pub company_name: Option<String>,
}

/// Input for cancelling a booking
#[derive(Debug, Serialize, Deserialize)]
pub struct BookingCancellationRequest {
    pub booking_id: i64,
    pub reason: Option<String>,
}

/// Input for releasing the room held by an unpaid booking.
///
/// `reason` is required, unlike [`BookingCancellationRequest`]. Releasing frees
/// inventory somebody else was refused, so the audit trail has to say why —
/// a blank reason silently defaulted to "Voided by admin" is exactly the gap
/// this action exists to close.
#[derive(Debug, Serialize, Deserialize)]
pub struct ReleaseBookingRequest {
    pub reason: String,
}

/// Input for updating a booking
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct BookingUpdateInput {
    pub room_id: Option<String>,
    pub check_in_date: Option<String>,
    pub check_out_date: Option<String>,
    /// Explicit actual checkout timestamp override (date-only or datetime).
    /// When present, it wins over the automatic checkout-transition stamping so
    /// staff can correct a backdated / mis-recorded stay.
    pub actual_check_out: Option<String>,
    pub total_amount: Option<f64>,
    pub status: Option<String>,
    pub payment_status: Option<String>,
    pub post_type: Option<String>,
    pub rate_code: Option<String>,
    pub is_tourist: Option<bool>,
    pub tourism_tax_amount: Option<f64>,
    pub extra_bed_count: Option<i32>,
    pub extra_bed_charge: Option<f64>,
    pub late_checkout_penalty: Option<f64>,
    pub payment_method: Option<String>,
    pub market_code: Option<String>,
    pub discount_percentage: Option<f64>,
    pub rate_override_weekday: Option<f64>,
    pub rate_override_weekend: Option<f64>,
    pub check_in_time: Option<String>,
    pub check_out_time: Option<String>,
    pub deposit_paid: Option<bool>,
    pub deposit_amount: Option<f64>,
    /// Tender actually collected for the deposit (cash, card…). When set it —
    /// not `payment_method` (the bill's tender) — lands on the deposit row.
    pub deposit_payment_method: Option<String>,
    pub company_id: Option<i64>,
    pub company_name: Option<String>,
    pub clear_company: Option<bool>,
    pub payment_note: Option<String>,
    pub remarks: Option<String>,
    pub special_requests: Option<String>,
    pub source: Option<String>,
    pub booking_channel_id: Option<i64>,
    /// Rate plan the staff member attached; drives channel-rule scoping.
    pub rate_plan_id: Option<i64>,
    /// Explicit commission terms — win over dated rules and channel defaults.
    pub commission_type_override: Option<String>,
    pub commission_value_override: Option<f64>,
    pub commission_scope_override: Option<String>,
    pub ota_reference: Option<String>,
    pub room_rate_override: Option<f64>,
    pub daily_rates: Option<serde_json::Value>,
    pub cleaning_preference: Option<bool>,
}

/// Payment to record during check-in
#[derive(Debug, Serialize, Deserialize)]
pub struct CheckInPaymentRecord {
    pub amount: f64,
    pub payment_method: String,
    pub payment_type: Option<String>,
    pub notes: Option<String>,
}

/// Request for checking in a guest
#[derive(Debug, Serialize, Deserialize)]
pub struct CheckInRequest {
    pub guest_update: Option<GuestUpdateInput>,
    pub booking_update: Option<BookingUpdateInput>,
    pub payment_record: Option<CheckInPaymentRecord>,
}

/// Request for pre-check-in update
#[derive(Debug, Serialize, Deserialize)]
pub struct PreCheckInUpdateRequest {
    pub guest_update: GuestUpdateInput,
    pub market_code: Option<String>,
    pub special_requests: Option<String>,
}

/// Request for marking a booking as complimentary (with date range)
#[derive(Debug, Serialize, Deserialize)]
pub struct MarkComplimentaryRequest {
    pub reason: Option<String>,
    pub complimentary_start_date: Option<String>, // YYYY-MM-DD format
    pub complimentary_end_date: Option<String>,   // YYYY-MM-DD format
}

/// Request for booking with complimentary credits.
#[derive(Debug, Deserialize)]
pub struct BookWithCreditsRequest {
    pub guest_id: i64,
    pub room_id: i64,
    pub check_in_date: String,
    pub check_out_date: String,
    pub adults: Option<i32>,
    pub children: Option<i32>,
    pub special_requests: Option<String>,
    /// Specific dates to mark as complimentary (YYYY-MM-DD format).
    pub complimentary_dates: Vec<String>,
}

/// Request for updating complimentary dates.
#[derive(Debug, Deserialize)]
pub struct UpdateComplimentaryRequest {
    pub complimentary_start_date: Option<String>,
    pub complimentary_end_date: Option<String>,
    pub complimentary_reason: Option<String>,
}

/// Request to add credits to a guest.
#[derive(Debug, Deserialize)]
pub struct AddGuestCreditsRequest {
    pub guest_id: i64,
    pub room_type_id: i64,
    pub nights: i32,
    /// Required business reason for granting the credits. `notes` remains an
    /// accepted input alias for older API clients.
    #[serde(default, alias = "notes")]
    pub reason: Option<String>,
}

/// Request to update guest credits.
#[derive(Debug, Deserialize)]
pub struct UpdateGuestCreditsRequest {
    pub nights_available: Option<i32>,
    pub notes: Option<String>,
}

/// Booking with related details (guest, room info)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookingWithDetails {
    pub id: i64,
    pub booking_number: String,
    pub folio_number: Option<String>,
    pub guest_id: i64,
    pub guest_name: String,
    pub guest_email: Option<String>,
    pub guest_type: Option<String>,
    pub guest_tourism_type: Option<String>,
    pub room_id: i64,
    pub room_number: String,
    pub room_type: String,
    pub room_type_code: Option<String>,
    pub check_in_date: NaiveDate,
    pub check_out_date: NaiveDate,
    /// Occupancy. Consumed by the bookings board's in-house headcount; absent
    /// from this struct the card could only ever report one guest per room.
    pub adults: Option<i32>,
    pub children: Option<i32>,
    #[serde(rename = "price_per_night")]
    pub room_rate: Decimal,
    pub discount_amount: Option<Decimal>,
    pub total_amount: Decimal,
    pub status: String,
    pub payment_status: Option<String>,
    pub payment_method: Option<String>,
    pub source: Option<String>,
    pub booking_channel_id: Option<i64>,
    /// Channel name resolved from `booking_channel_id`. The structured link is
    /// authoritative for display; callers fall back to parsing `remarks` only
    /// for historical rows created before the link was written.
    pub booking_channel_name: Option<String>,
    /// `booking_channels.channel_type` for the linked channel, so callers can
    /// tell an OTA apart from a direct/walk-in link without matching names.
    pub booking_channel_type: Option<String>,
    /// `booking_channels.settlement_payment_methods` for the linked channel:
    /// the only tenders its room charge may be recorded with (see
    /// `payments::settlement_lock`). `None` for desk channels / no channel.
    #[serde(default)]
    pub booking_channel_settlement_methods: Option<Vec<String>>,
    /// Whether the channel payout for the room charge is recorded (a completed
    /// `booking` payment under the channel tender). The desk may then collect
    /// any remainder with its own tenders, capped at `balance_due`.
    #[serde(default)]
    pub channel_payout_recorded: Option<bool>,
    pub ota_reference: Option<String>,
    pub remarks: Option<String>,
    pub special_requests: Option<String>,
    pub is_complimentary: Option<bool>,
    pub complimentary_reason: Option<String>,
    pub complimentary_start_date: Option<NaiveDate>,
    pub complimentary_end_date: Option<NaiveDate>,
    pub original_total_amount: Option<Decimal>,
    pub complimentary_nights: Option<i32>,
    pub deposit_paid: Option<bool>,
    pub deposit_amount: Option<Decimal>,
    pub room_card_deposit: Option<Decimal>,
    pub total_paid: Option<Decimal>,
    pub total_refunded: Option<Decimal>,
    pub balance_due: Option<Decimal>,
    pub deposit_refunded: Option<bool>,
    pub company_id: Option<i64>,
    pub company_name: Option<String>,
    pub payment_note: Option<String>,
    pub created_at: DateTime<Utc>,
    // Night audit posting fields
    pub is_posted: Option<bool>,
    pub posted_date: Option<NaiveDate>,
    // Tourist and extra charges
    pub is_tourist: Option<bool>,
    pub tourism_tax_amount: Option<Decimal>,
    pub extra_bed_count: Option<i32>,
    pub extra_bed_charge: Option<Decimal>,
    // Rate override fields
    pub rate_override_weekday: Option<Decimal>,
    pub rate_override_weekend: Option<Decimal>,
    // Actual checkout timestamp (for early checkout detection)
    pub actual_check_out: Option<DateTime<Utc>>,
    // Per-day rate overrides
    pub daily_rates: Option<serde_json::Value>,
    // Joined from invoices table (set after checkout)
    pub invoice_number: Option<String>,
    // Per-booking daily-cleaning preference (NULL = not set)
    pub cleaning_preference: Option<bool>,
    /// Guest's room smoking preference (`smoking` / `non_smoking`); NULL = no
    /// preference. Soft: compared against the room's `is_smoking` by staff UI.
    pub smoking_preference: Option<String>,
    /// `rooms.is_smoking` of the booked room, so staff views can flag a
    /// booking whose smoking preference the room does not satisfy.
    /// Tolerant: absent from most SELECT lists.
    pub room_is_smoking: Option<bool>,
    /// `users.full_name` of the staff user who created the booking.
    /// Null when `created_by` is null, the user is a guest, the account is
    /// deleted, or `full_name` is blank. Room cards use this as the only
    /// signal for the receptionist/staff badge — no per-card lookup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by_name: Option<String>,
    /// Group number of the multi-room booking this room belongs to. Tolerant:
    /// only the bookings list selects it; NULL for single-room bookings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_number: Option<String>,
    /// Computed from the booking guest's latest eKYC verification and booking eligibility.
    #[serde(default)]
    pub ekyc_summary: GuestEkycStatusSummary,
}

/// Response returned after staff or guest eKYC auto-check-in.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoCheckinResponse {
    pub success: bool,
    pub booking_id: i64,
    pub room_number: String,
    pub digital_key_sent: bool,
    pub checked_in_at: DateTime<Utc>,
    pub ekyc_summary: GuestEkycStatusSummary,
    pub message: String,
}

/// Timeline event for a booking workflow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookingTimelineEntry {
    pub id: String,
    pub source: String,
    pub event_type: String,
    pub title: String,
    pub description: Option<String>,
    pub status_from: Option<String>,
    pub status_to: Option<String>,
    pub amount: Option<String>,
    pub actor_id: Option<i64>,
    pub actor_username: Option<String>,
    pub metadata: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
}

impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for Booking {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Booking {
            id: row.try_get("id")?,
            booking_number: row.try_get("booking_number")?,
            guest_id: row.try_get("guest_id")?,
            room_id: row.try_get("room_id")?,
            check_in_date: row.try_get("check_in_date")?,
            check_out_date: row.try_get("check_out_date")?,
            room_rate: { row.try_get("room_rate")? },
            subtotal: { row.try_get("subtotal")? },
            tax_amount: { row.try_get("tax_amount")? },
            discount_amount: { row.try_get("discount_amount")? },
            total_amount: { row.try_get("total_amount")? },
            // Not always selected; keep defensive so non-payment booking
            // queries that omit `currency` still map cleanly.
            currency: row.try_get("currency").ok().flatten(),
            status: row.try_get("status")?,
            payment_status: row.try_get("payment_status")?,
            payment_method: row.try_get("payment_method")?,
            adults: row.try_get("adults")?,
            children: row.try_get("children")?,
            special_requests: row.try_get("special_requests")?,
            remarks: row.try_get("remarks")?,
            source: row.try_get("source")?,
            booking_channel_id: row.try_get("booking_channel_id").ok().flatten(),
            ota_reference: row.try_get("ota_reference").ok().flatten(),
            market_code: row.try_get("market_code")?,
            discount_percentage: { row.try_get("discount_percentage")? },
            rate_override_weekday: { row.try_get("rate_override_weekday")? },
            rate_override_weekend: { row.try_get("rate_override_weekend")? },
            pre_checkin_completed: row.try_get("pre_checkin_completed")?,
            pre_checkin_completed_at: row.try_get("pre_checkin_completed_at")?,
            pre_checkin_token: row.try_get("pre_checkin_token")?,
            pre_checkin_token_expires_at: row.try_get("pre_checkin_token_expires_at")?,
            created_by: row.try_get("created_by")?,
            is_complimentary: row.try_get("is_complimentary")?,
            complimentary_reason: row.try_get("complimentary_reason")?,
            complimentary_start_date: row.try_get("complimentary_start_date")?,
            complimentary_end_date: row.try_get("complimentary_end_date")?,
            original_total_amount: { row.try_get("original_total_amount")? },
            complimentary_nights: row.try_get("complimentary_nights")?,
            deposit_paid: row.try_get("deposit_paid")?,
            deposit_amount: { row.try_get("deposit_amount")? },
            deposit_paid_at: row.try_get("deposit_paid_at")?,
            company_id: row.try_get("company_id")?,
            company_name: row.try_get("company_name")?,
            payment_note: row.try_get("payment_note")?,
            daily_rates: row.try_get("daily_rates")?,
            cleaning_preference: row.try_get("cleaning_preference")?,
            smoking_preference: row.try_get("smoking_preference").ok().flatten(),
            rate_plan_id: row.try_get("rate_plan_id").ok().flatten(),
            commission_amount: row.try_get("commission_amount").ok().flatten(),
            net_revenue: row.try_get("net_revenue").ok().flatten(),
            channel_pricing_snapshot: row.try_get("channel_pricing_snapshot").ok().flatten(),
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for BookingWithDetails {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        let guest_id = row.try_get("guest_id")?;
        Ok(BookingWithDetails {
            id: row.try_get("id")?,
            booking_number: row.try_get("booking_number")?,
            folio_number: row.try_get("folio_number")?,
            guest_id,
            guest_name: row.try_get("guest_name")?,
            guest_email: row.try_get("guest_email")?,
            guest_type: row.try_get("guest_type")?,
            guest_tourism_type: row.try_get("guest_tourism_type")?,
            booking_channel_id: row.try_get("booking_channel_id").ok().flatten(),
            booking_channel_name: row.try_get("booking_channel_name").ok().flatten(),
            booking_channel_type: row.try_get("booking_channel_type").ok().flatten(),
            booking_channel_settlement_methods: row
                .try_get("booking_channel_settlement_methods")
                .ok()
                .flatten(),
            channel_payout_recorded: row.try_get("channel_payout_recorded").ok(),
            ota_reference: row.try_get("ota_reference").ok().flatten(),
            room_id: row.try_get("room_id")?,
            room_number: row.try_get("room_number")?,
            room_type: row.try_get("room_type")?,
            room_type_code: row.try_get("room_type_code")?,
            check_in_date: row.try_get("check_in_date")?,
            check_out_date: row.try_get("check_out_date")?,
            // Tolerant like `booking_channel_id` above: not every query that maps
            // into this struct selects occupancy, and a column this struct can do
            // without must not fail the whole row.
            adults: row.try_get("adults").ok().flatten(),
            children: row.try_get("children").ok().flatten(),
            room_rate: { row.try_get("room_rate")? },
            discount_amount: row.try_get("discount_amount").ok().flatten(),
            total_amount: { row.try_get("total_amount")? },
            status: row.try_get("status")?,
            payment_status: row.try_get("payment_status")?,
            payment_method: row.try_get("payment_method")?,
            source: row.try_get("source")?,
            remarks: row.try_get("remarks")?,
            special_requests: row.try_get("special_requests")?,
            is_complimentary: row.try_get("is_complimentary")?,
            complimentary_reason: row.try_get("complimentary_reason")?,
            complimentary_start_date: row.try_get("complimentary_start_date")?,
            complimentary_end_date: row.try_get("complimentary_end_date")?,
            original_total_amount: { row.try_get("original_total_amount")? },
            complimentary_nights: row.try_get("complimentary_nights")?,
            deposit_paid: row.try_get("deposit_paid")?,
            deposit_amount: { row.try_get("deposit_amount")? },
            room_card_deposit: { row.try_get("room_card_deposit")? },
            total_paid: { row.try_get("total_paid")? },
            total_refunded: { row.try_get("total_refunded")? },
            balance_due: { row.try_get("balance_due")? },
            deposit_refunded: row.try_get("deposit_refunded")?,
            company_id: row.try_get("company_id")?,
            company_name: row.try_get("company_name")?,
            payment_note: row.try_get("payment_note")?,
            created_at: row.try_get("created_at")?,
            is_posted: row.try_get("is_posted")?,
            posted_date: row.try_get("posted_date")?,
            is_tourist: row.try_get("is_tourist")?,
            tourism_tax_amount: { row.try_get("tourism_tax_amount")? },
            extra_bed_count: row.try_get("extra_bed_count")?,
            extra_bed_charge: { row.try_get("extra_bed_charge")? },
            rate_override_weekday: { row.try_get("rate_override_weekday")? },
            rate_override_weekend: { row.try_get("rate_override_weekend")? },
            actual_check_out: row.try_get("actual_check_out")?,
            daily_rates: row.try_get("daily_rates")?,
            invoice_number: row.try_get("invoice_number")?,
            cleaning_preference: row.try_get("cleaning_preference")?,
            smoking_preference: row.try_get("smoking_preference").ok().flatten(),
            room_is_smoking: row.try_get("room_is_smoking").ok().flatten(),
            created_by_name: row.try_get("created_by_name").ok().flatten(),
            group_number: row.try_get("group_number").ok().flatten(),
            ekyc_summary: GuestEkycStatusSummary::not_submitted(guest_id),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_booking() -> Booking {
        Booking {
            id: 1,
            booking_number: "BK-0001".to_string(),
            guest_id: 1,
            room_id: 1,
            check_in_date: NaiveDate::from_ymd_opt(2026, 7, 10).unwrap(),
            check_out_date: NaiveDate::from_ymd_opt(2026, 7, 12).unwrap(),
            room_rate: Decimal::ZERO,
            subtotal: Decimal::ZERO,
            tax_amount: None,
            discount_amount: None,
            total_amount: Decimal::ZERO,
            currency: Some("USD".to_string()),
            status: "reserved".to_string(),
            payment_status: None,
            payment_method: None,
            adults: Some(2),
            children: None,
            special_requests: None,
            remarks: None,
            source: None,
            market_code: None,
            booking_channel_id: None,
            ota_reference: None,
            discount_percentage: None,
            rate_override_weekday: None,
            rate_override_weekend: None,
            pre_checkin_completed: None,
            pre_checkin_completed_at: None,
            pre_checkin_token: Some("secret-portal-token".to_string()),
            pre_checkin_token_expires_at: Some(Utc::now()),
            created_by: None,
            is_complimentary: None,
            complimentary_reason: None,
            complimentary_start_date: None,
            complimentary_end_date: None,
            original_total_amount: None,
            complimentary_nights: None,
            deposit_paid: None,
            deposit_amount: None,
            deposit_paid_at: None,
            company_id: None,
            company_name: None,
            payment_note: None,
            daily_rates: None,
            cleaning_preference: None,
            smoking_preference: None,
            rate_plan_id: None,
            commission_amount: None,
            net_revenue: None,
            channel_pricing_snapshot: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn booking_serialization_never_exposes_pre_checkin_token() {
        let json = serde_json::to_value(sample_booking()).unwrap();
        let obj = json.as_object().unwrap();
        assert!(!obj.contains_key("pre_checkin_token"));
        assert!(!obj.contains_key("pre_checkin_token_expires_at"));
        // Sibling pre-check-in fields must still serialize.
        assert!(obj.contains_key("pre_checkin_completed"));
    }
}
