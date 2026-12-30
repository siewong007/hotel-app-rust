//! Payment and invoice models

use crate::constants::PaymentMethod;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

/// Payment request input
#[derive(Debug, Serialize, Deserialize)]
pub struct PaymentRequest {
    pub booking_id: i64,
    pub payment_method: PaymentMethod,
    pub amount: Option<f64>,
    pub transaction_reference: Option<String>,
    pub card_last_four: Option<String>,
    pub card_brand: Option<String>,
    pub bank_name: Option<String>,
    pub account_reference: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: String,
}

/// Payment record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Payment {
    pub id: i64,
    pub booking_id: i64,
    pub user_id: Option<i64>,
    pub payment_method: String,
    pub payment_status: String,
    pub subtotal: Decimal,
    pub service_charge: Decimal,
    pub tax_amount: Decimal,
    pub keycard_deposit: Decimal,
    pub total_amount: Decimal,
    pub transaction_reference: Option<String>,
    pub payment_gateway: Option<String>,
    pub card_last_four: Option<String>,
    pub card_brand: Option<String>,
    pub bank_name: Option<String>,
    pub account_reference: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    #[allow(dead_code)] // Consumed by idempotent replay lookups, introduced in the next task.
    #[serde(skip)]
    pub(crate) idempotency_key: Option<String>,
    #[allow(dead_code)] // Consumed by idempotent replay lookups, introduced in the next task.
    #[serde(skip)]
    pub(crate) idempotency_fingerprint: Option<String>,
}

/// A payment awaiting staff review (bank-transfer claim or pre-capture record),
/// enriched with booking + guest context for the staff approval queue.
/// `amount` and `created_at` are selected as text to decode uniformly across
#[derive(Debug, Serialize, FromRow)]
pub struct PendingPaymentEntry {
    pub id: i64,
    pub booking_id: i64,
    pub booking_number: Option<String>,
    pub guest_id: Option<i64>,
    pub guest_name: Option<String>,
    pub amount: String,
    pub payment_method: String,
    pub status: String,
    pub reference: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub receipt_requested: bool,
    pub receipt_uploaded: bool,
    pub receipt_file_available: bool,
    pub processed_at: Option<String>,
    pub processed_by_name: Option<String>,
    pub decision_reason: Option<String>,
    /// Stay window of the claimed booking (`YYYY-MM-DD`), so staff can see how
    /// soon the guest arrives without opening the booking.
    pub check_in_date: String,
    pub check_out_date: String,
    /// Room the booking currently holds; `None` only for a booking without a
    /// room row (legacy/imported data).
    pub room_number: Option<String>,
    /// Current booking status. A claim whose booking is no longer awaiting
    /// payment (e.g. staff confirmed it by hand) can still be approved but no
    /// longer rejected.
    pub booking_status: String,
}

/// Paginated wrapper for the staff pending-payments queue.
#[derive(Debug, Serialize)]
pub struct PendingPaymentPage {
    pub items: Vec<PendingPaymentEntry>,
    pub total: i64,
}

/// A private, guest-provided proof of payment. The path is never serialized;
/// staff retrieve it through the permission-protected download endpoint.
#[derive(Debug, Clone)]
pub struct PaymentReceiptFile {
    pub path: String,
    pub content_type: String,
}

/// Public-facing payment configuration for the guest portal payment panel.
/// `paypal_client_id` is public by design; it is only present when the PayPal
/// integration is fully configured.
#[derive(Debug, Serialize)]
pub struct GuestPaymentConfig {
    pub paypal_enabled: bool,
    pub paypal_client_id: Option<String>,
    pub bank_details: GuestBankDetails,
}

/// Hotel bank-transfer display details for the manual payment path.
#[derive(Debug, Serialize)]
pub struct GuestBankDetails {
    pub bank_name: Option<String>,
    pub account_name: Option<String>,
    pub account_number: Option<String>,
}

/// Result of creating a PayPal order (returned to the browser to launch the
/// PayPal approval popup).
#[derive(Debug, Serialize)]
pub struct PaypalCreateOrderResponse {
    pub order_id: String,
    pub payment_id: i64,
}

/// Request body for capturing a previously created PayPal order (token flow —
/// the booking is identified by the path token).
#[derive(Debug, Deserialize)]
pub struct PaypalCaptureRequest {
    pub order_id: String,
    pub payment_id: i64,
}

/// Request body identifying a booking for the session-authenticated guest
/// payment routes (the booking id comes from the body, ownership is verified
/// against the session's guest).
#[derive(Debug, Deserialize)]
pub struct GuestBookingPaymentRequest {
    pub booking_id: i64,
    /// Payment-terms consent taken on the payment form. The request is refused
    /// before any payment row is written if it is missing, refused, or pinned
    /// to a superseded version.
    #[serde(default)]
    pub consents: Vec<crate::modules::consent::models::ConsentAcceptance>,
}

/// Request body for the token-scoped guest payment routes. The booking comes
/// from the path token, so the body carries only the consent evidence.
#[derive(Debug, Deserialize)]
pub struct TokenPaymentRequest {
    #[serde(default)]
    pub consents: Vec<crate::modules::consent::models::ConsentAcceptance>,
}

/// Request body for capturing a PayPal order on the session-authenticated flow.
#[derive(Debug, Deserialize)]
pub struct SessionPaypalCaptureRequest {
    pub booking_id: i64,
    pub order_id: String,
    pub payment_id: i64,
}

/// Request body for rejecting a payment claim (staff).
#[derive(Debug, Deserialize)]
pub struct RejectPaymentRequest {
    pub reason: String,
}

/// Staff message asking a guest to upload proof for a pending bank transfer.
#[derive(Debug, Deserialize)]
pub struct RequestPaymentReceiptRequest {
    pub message: Option<String>,
}

/// Pagination query for the staff pending-payments queue.
#[derive(Debug, Deserialize)]
pub struct PendingPaymentsQuery {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

impl PendingPaymentsQuery {
    /// Clamp page to >= 1 and per_page to 1..=100 (default 20), returning
    /// (limit, offset).
    pub fn limit_offset(&self) -> (i64, i64) {
        let per_page = self.per_page.unwrap_or(20).clamp(1, 100);
        let page = self.page.unwrap_or(1).clamp(1, 100_000);
        (per_page, (page - 1).saturating_mul(per_page))
    }
}

/// Generic acknowledgement returned by the guest payment mutation endpoints.
#[derive(Debug, Serialize)]
pub struct PaymentActionResponse {
    pub payment_id: i64,
    pub status: String,
    pub booking_status: Option<String>,
}

/// Payment summary for display
#[derive(Debug, Serialize, Deserialize)]
pub struct PaymentSummary {
    pub subtotal: Decimal,
    pub service_charge: Decimal,
    pub service_charge_percentage: Decimal,
    pub tax_amount: Decimal,
    pub tax_percentage: Decimal,
    pub keycard_deposit: Decimal,
    pub total_amount: Decimal,
    pub payment_method: Option<String>,
}

/// Booking-level payment workflow summary.
#[derive(Debug, Serialize, Deserialize)]
pub struct PaymentWorkflowSummary {
    pub booking_id: i64,
    pub booking_status: String,
    pub payment_status: String,
    pub total_amount: Decimal,
    pub total_paid: Decimal,
    pub total_refunded: Decimal,
    pub balance_due: Decimal,
    pub deposit_collected: Decimal,
    pub deposit_refunded: Decimal,
    pub deposit_forfeited: Decimal,
    pub has_failed_payment: bool,
    pub next_action: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PaymentBookingStay {
    pub room_id: i64,
}

#[derive(Debug, Clone, FromRow)]
pub struct PaidOnlineBookingRoomAssignment {
    pub booking_id: i64,
    pub booking_number: String,
    pub guest_id: i64,
    pub guest_name: String,
    pub guest_email: String,
    pub room_number: String,
    pub room_type_name: String,
    pub check_in_date: NaiveDate,
    pub check_out_date: NaiveDate,
}

#[derive(Debug, Clone)]
pub struct PaymentRoomPricing {
    pub keycard_deposit: Decimal,
    pub service_charge_percentage: Decimal,
}

#[derive(Debug, Clone, FromRow)]
pub struct PaymentEntryRow {
    pub id: i64,
    pub booking_id: i64,
    pub total_amount: String,
    #[sqlx(default)]
    pub refund_amount: Option<String>,
    pub payment_method: String,
    pub payment_type: Option<String>,
    pub payment_status: Option<String>,
    pub transaction_reference: Option<String>,
    pub notes: Option<String>,
    pub payment_date: Option<String>,
    pub created_at: DateTime<Utc>,
    #[sqlx(default)]
    pub(crate) idempotency_fingerprint: Option<String>,
    /// Why, when and by whom the row was voided — only the booking payment
    /// list selects these; every other reader leaves them `None`.
    #[sqlx(default)]
    pub void_reason: Option<String>,
    #[sqlx(default)]
    pub voided_at: Option<DateTime<Utc>>,
    #[sqlx(default)]
    pub voided_by_name: Option<String>,
    /// Business date the reversing journal line posts on when the void
    /// landed after the night audit closed the payment's own day.
    #[sqlx(default)]
    pub void_reversal_date: Option<chrono::NaiveDate>,
    /// Staff who approved this payment claim (bank transfer / receipt
    /// review) and when — from the `payment_approved` audit row.
    #[sqlx(default)]
    pub approved_by_name: Option<String>,
    #[sqlx(default)]
    pub approved_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Latest manager/admin date adjustment metadata from `audit_logs`
    /// (`action = 'payment_date_adjusted'`). Staff-only; omitted from guest PDFs.
    #[sqlx(default)]
    pub date_adjusted_from: Option<String>,
    #[sqlx(default)]
    pub date_adjusted_by_name: Option<String>,
    #[sqlx(default)]
    pub date_adjusted_at: Option<chrono::DateTime<chrono::Utc>>,
    #[sqlx(default)]
    pub date_adjusted_notes: Option<String>,
}

impl PaymentEntryRow {
    pub fn into_response(self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "booking_id": self.booking_id,
            "total_amount": self.total_amount,
            "refund_amount": self.refund_amount,
            "payment_method": self.payment_method,
            "payment_type": self.payment_type,
            "payment_status": self.payment_status,
            "transaction_reference": self.transaction_reference,
            "notes": self.notes,
            "payment_date": self.payment_date,
            "created_at": self.created_at,
            "void_reason": self.void_reason,
            "voided_at": self.voided_at,
            "voided_by_name": self.voided_by_name,
            "void_reversal_date": self.void_reversal_date,
            "approved_by_name": self.approved_by_name,
            "approved_at": self.approved_at,
            "date_adjusted_from": self.date_adjusted_from,
            "date_adjusted_by_name": self.date_adjusted_by_name,
            "date_adjusted_at": self.date_adjusted_at,
            "date_adjusted_notes": self.date_adjusted_notes,
        })
    }
}

#[derive(Debug, Clone)]
pub struct PaymentWorkflowSummaryRow {
    pub booking_status: String,
    pub payment_status: String,
    pub total_amount: Decimal,
    /// Tourism tax billed to the guest. Stored separately from `total_amount`
    /// (which is room-only), but it is part of what the checkout invoice asks
    /// the guest to settle.
    pub tourism_tax_amount: Decimal,
    /// Extra-bed charge billed to the guest. Like tourism tax, this is invoiced
    /// on top of the room-only `total_amount`.
    pub extra_bed_charge: Decimal,
    pub total_paid: Decimal,
    pub total_refunded: Decimal,
    pub deposit_collected: Decimal,
    pub deposit_refunded: Decimal,
    /// Completed `deposit_forfeited` rows — deposit money the hotel kept
    /// instead of refunding. It still counts toward `deposit_collected` but
    /// is no longer refundable, so callers subtract it from the held balance.
    pub deposit_forfeited: Decimal,
    pub has_failed_payment: bool,
}

impl PaymentWorkflowSummaryRow {
    /// The full amount invoiced to the guest: the room-only `total_amount` plus
    /// ancillary charges (tourism tax, extra bed) that the checkout invoice adds
    /// on top of it. Payment balances are computed against this so a fully
    /// room-paid booking still shows the tourism tax / extra bed as collectable.
    pub fn billable_total(&self) -> Decimal {
        self.total_amount + self.tourism_tax_amount + self.extra_bed_charge
    }

    /// Room-charge refunds (excludes keycard deposit refunds).
    pub fn room_refunded(&self) -> Decimal {
        (self.total_refunded - self.deposit_refunded).max(Decimal::ZERO)
    }

    /// Net room-charge payments still retained against the booking.
    pub fn net_room_paid(&self) -> Decimal {
        (self.total_paid - self.room_refunded()).max(Decimal::ZERO)
    }
}

/// Invoice record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invoice {
    pub id: i64,
    pub uuid: Uuid,
    pub invoice_number: String,
    pub booking_id: i64,
    pub user_id: Option<i64>,
    pub billing_name: String,
    pub billing_address: Option<String>,
    pub billing_email: Option<String>,
    pub invoice_date: Option<NaiveDate>,
    pub issue_date: NaiveDate,
    pub due_date: Option<NaiveDate>,
    pub check_in_date: Option<NaiveDate>,
    pub check_out_date: Option<NaiveDate>,
    pub number_of_nights: Option<i32>,
    pub room_number: Option<String>,
    pub room_type: Option<String>,
    pub subtotal: Decimal,
    pub tax_amount: Decimal,
    pub discount_amount: Decimal,
    pub total_amount: Decimal,
    pub paid_amount: Decimal,
    pub balance_due: Decimal,
    pub currency: String,
    pub status: String,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Invoice preview with related data
#[derive(Debug, Serialize, Deserialize)]
pub struct InvoicePreview {
    pub invoice: Invoice,
    pub payment: Option<Payment>,
    pub booking_details: serde_json::Value,
}

/// Record payment request (explicit payment recording)
#[derive(Debug, Serialize, Deserialize)]
pub struct RecordPaymentRequest {
    pub booking_id: i64,
    pub amount: f64,
    pub payment_method: String,
    pub payment_type: Option<String>,
    pub transaction_reference: Option<String>,
    pub notes: Option<String>,
    /// Payment date override (YYYY-MM-DD). Sets created_at to this date.
    pub payment_date: Option<String>,
    #[serde(default)]
    pub idempotency_key: String,
}

/// Body of a void / refund-revert / deposit-restore request: the staff
/// reason is mandatory and lands on the row and in the audit log.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PaymentReasonRequest {
    pub reason: Option<String>,
}

/// Update payment request
#[derive(Debug, Serialize, Deserialize)]
pub struct UpdatePaymentRequest {
    pub amount: Option<f64>,
    pub payment_method: Option<String>,
    pub transaction_reference: Option<String>,
    pub notes: Option<String>,
    /// Payment date override (YYYY-MM-DD). Updates created_at to this date.
    pub payment_date: Option<String>,
    /// Required only when the amount of a posted (completed) bill payment
    /// actually changes. Stored on the audit row with the old and new
    /// amounts — not written onto the payment's own notes.
    #[serde(default)]
    pub amount_change_reason: Option<String>,
    /// Required only when the payment method of a posted (completed) bill
    /// payment actually changes. Stored on the audit row with the old and new
    /// methods — not written onto the payment's own notes.
    #[serde(default)]
    pub method_change_reason: Option<String>,
}

/// Manager/Admin request to adjust a completed bill payment's business date.
/// Requires credential re-verification and mandatory audit notes.
#[derive(Debug, Deserialize)]
pub struct AdjustPaymentDateRequest {
    /// Target business date (`YYYY-MM-DD`) in the hotel timezone.
    pub payment_date: String,
    /// Mandatory reason / notes (sanitized, 3..=500 chars).
    pub notes: String,
    /// Caller's account password (required for password-authenticated accounts).
    #[serde(default)]
    pub password: String,
    /// Single-use TOTP code (required when the caller has 2FA enabled).
    #[serde(default)]
    pub totp_code: Option<String>,
}

// This manual `FromRow` is currently unreachable (no `query_as::<_, Payment>`
// call sites exist), but is kept so any future adoption maps the SAME real
// columns as `row_mappers::row_to_payment`. Delegating keeps a single source of
// truth instead of two contradictory mappings.
impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for Payment {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        Ok(crate::models::row_mappers::row_to_payment(row))
    }
}

// Unreachable manual `FromRow` (no `query_as::<_, Invoice>` call sites); kept and
// delegated to `row_mappers::row_to_invoice` so a single mapping stays canonical.
impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for Invoice {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        Ok(crate::models::row_mappers::row_to_invoice(row))
    }
}

/// Read-only preview of how voiding a payment would post, computed with the
/// same rule the void itself uses (`PaymentBusinessDays::reversal_date`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PaymentVoidPreview {
    pub payment_id: i64,
    /// The payment's business date: its created time in the hotel timezone.
    pub original_business_date: NaiveDate,
    /// Whether the night audit has already closed that business date.
    pub day_closed: bool,
    /// The latest completed night-audit date, if any.
    pub last_closed_audit_date: Option<NaiveDate>,
    /// Where the automatic reversal would post; `None` while the day is open
    /// (the void simply removes the payment from its own day).
    pub reversal_date: Option<NaiveDate>,
}

#[cfg(test)]
mod workflow_summary_tests {
    use super::PaymentWorkflowSummaryRow;
    use rust_decimal::Decimal;

    #[test]
    fn separates_deposit_refunds_from_room_charge_refunds() {
        let row = PaymentWorkflowSummaryRow {
            booking_status: "confirmed".to_string(),
            payment_status: "paid".to_string(),
            total_amount: Decimal::new(20000, 2),
            tourism_tax_amount: Decimal::new(1000, 2),
            extra_bed_charge: Decimal::new(3000, 2),
            total_paid: Decimal::new(24000, 2),
            total_refunded: Decimal::new(15000, 2), // 100 deposit refund + 50 room refund
            deposit_collected: Decimal::new(10000, 2),
            deposit_refunded: Decimal::new(10000, 2),
            deposit_forfeited: Decimal::ZERO,
            has_failed_payment: false,
        };
        assert_eq!(row.billable_total(), Decimal::new(24000, 2));
        assert_eq!(row.room_refunded(), Decimal::new(5000, 2));
        assert_eq!(row.net_room_paid(), Decimal::new(19000, 2));
    }
}
