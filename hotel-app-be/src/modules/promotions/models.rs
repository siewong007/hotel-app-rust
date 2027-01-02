use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Promotion {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub terms: Option<String>,
    pub status: String,
    pub promotion_kind: String,
    pub discount_type: String,
    pub discount_value: f64,
    pub max_discount_amount: Option<f64>,
    pub currency: String,
    pub claim_starts_at: Option<DateTime<Utc>>,
    pub claim_ends_at: Option<DateTime<Utc>>,
    pub stay_starts_on: Option<NaiveDate>,
    pub stay_ends_on: Option<NaiveDate>,
    pub min_nights: Option<i32>,
    pub max_nights: Option<i32>,
    pub min_subtotal: Option<f64>,
    pub claim_limit: Option<i64>,
    pub claimed_count: i64,
    pub per_guest_limit: i32,
    pub is_public: bool,
    pub is_cancellable: bool,
    /// Staff-only operations reference code; never exposed on public reads.
    pub internal_code: Option<String>,
    /// Staff-only campaign objective tag; never exposed on public reads.
    pub objective: Option<String>,
    pub room_type_ids: Vec<i64>,
    /// Booking channels the campaign's vouchers may be redeemed on. Empty =
    /// every channel.
    pub booking_channel_ids: Vec<i64>,
    /// Loyalty tiers allowed to claim or be issued the campaign's vouchers.
    /// Empty = every guest.
    pub loyalty_tier_ids: Vec<i64>,
    pub budget_cap: Option<f64>,
    pub budget_spent: f64,
    pub auto_pause_on_budget: bool,
    pub stacking_mode: String,
    pub exclusion_group: Option<String>,
    pub advance_booking_min_days: Option<i32>,
    pub advance_booking_max_days: Option<i32>,
    pub allowed_checkin_days: Vec<i16>,
    pub allowed_stay_days: Vec<i16>,
    pub cloned_from_id: Option<i64>,
    pub rate_plan_ids: Vec<i64>,
    pub excluded_promotion_ids: Vec<i64>,
    /// Derived lifecycle: stored status plus `scheduled`/`live`/`expired`
    /// resolution for published rows. Never persisted.
    pub lifecycle: String,
    pub version: i64,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub type PromotionAdminDetail = Promotion;

/// Promotion fields safe to expose to guests and public catalogue visitors.
/// Staff actor identifiers deliberately remain on [`Promotion`].
#[derive(Debug, Clone, Serialize)]
pub struct PublicPromotion {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub terms: Option<String>,
    pub status: String,
    pub promotion_kind: String,
    pub discount_type: String,
    pub discount_value: f64,
    pub max_discount_amount: Option<f64>,
    pub currency: String,
    pub claim_starts_at: Option<DateTime<Utc>>,
    pub claim_ends_at: Option<DateTime<Utc>>,
    pub stay_starts_on: Option<NaiveDate>,
    pub stay_ends_on: Option<NaiveDate>,
    pub min_nights: Option<i32>,
    pub max_nights: Option<i32>,
    pub min_subtotal: Option<f64>,
    pub claim_limit: Option<i64>,
    pub claimed_count: i64,
    pub per_guest_limit: i32,
    pub is_public: bool,
    pub is_cancellable: bool,
    pub room_type_ids: Vec<i64>,
    pub version: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<Promotion> for PublicPromotion {
    fn from(value: Promotion) -> Self {
        Self {
            id: value.id,
            slug: value.slug,
            name: value.name,
            description: value.description,
            terms: value.terms,
            status: value.status,
            promotion_kind: value.promotion_kind,
            discount_type: value.discount_type,
            discount_value: value.discount_value,
            max_discount_amount: value.max_discount_amount,
            currency: value.currency,
            claim_starts_at: value.claim_starts_at,
            claim_ends_at: value.claim_ends_at,
            stay_starts_on: value.stay_starts_on,
            stay_ends_on: value.stay_ends_on,
            min_nights: value.min_nights,
            max_nights: value.max_nights,
            min_subtotal: value.min_subtotal,
            claim_limit: value.claim_limit,
            claimed_count: value.claimed_count,
            per_guest_limit: value.per_guest_limit,
            is_public: value.is_public,
            is_cancellable: value.is_cancellable,
            room_type_ids: value.room_type_ids,
            version: value.version,
            created_at: value.created_at,
            updated_at: value.updated_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PromotionListResponse {
    pub items: Vec<Promotion>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Serialize)]
pub struct PublicPromotionListResponse {
    pub items: Vec<PublicPromotion>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Serialize)]
pub struct GuestPromotion {
    pub promotion: PublicPromotion,
    pub can_claim: bool,
    pub has_voucher: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim_unavailable_reason: Option<String>,
    /// Stable machine code for `claim_unavailable_reason` so clients can
    /// localize instead of rendering the English string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim_unavailable_code: Option<String>,
    /// Points still required when `claim_unavailable_code` is
    /// `insufficient_points`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim_unavailable_points: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct GuestPromotionListResponse {
    pub items: Vec<GuestPromotion>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Voucher {
    pub id: i64,
    pub promotion_id: i64,
    pub guest_id: Option<i64>,
    pub batch_id: Option<i64>,
    pub promotion_name: String,
    pub promotion_slug: String,
    /// The owning portal guest is allowed to see the full code. Staff lists
    /// receive `None` here and should display `code_masked` instead.
    pub code: Option<String>,
    pub code_masked: String,
    pub status: String,
    pub source: String,
    pub voucher_kind: String,
    pub initial_value: Option<f64>,
    pub remaining_balance: Option<f64>,
    pub currency: Option<String>,
    pub max_uses: i32,
    pub uses_count: i32,
    /// `promotions.is_cancellable` — a non-cancellable voucher locks the
    /// booking against cancellation, so the guest must see it before applying.
    pub is_cancellable: bool,
    /// Display name of the owning guest (`guests.nick_name`). Only populated
    /// for staff/admin reads; guest-facing queries leave it `None`.
    pub guest_name: Option<String>,
    /// Why the voucher was revoked. Staff/admin reads only — guest-facing
    /// queries leave it `None`.
    pub revocation_reason: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub claimed_at: Option<DateTime<Utc>>,
    pub redeemed_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct VoucherListResponse {
    pub items: Vec<Voucher>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Deserialize)]
pub struct PromotionListQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub status: Option<String>,
    pub search: Option<String>,
    /// Optional voucher-list filter; promotion and guest lists ignore it.
    pub promotion_id: Option<i64>,
    /// Optional voucher-list/batch-list filter.
    pub batch_id: Option<i64>,
    /// Optional voucher-list filter (`promo`, `gift_card`, `stored_value`).
    pub voucher_kind: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PromotionInput {
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub terms: Option<String>,
    pub promotion_kind: String,
    pub discount_type: String,
    pub discount_value: f64,
    pub max_discount_amount: Option<f64>,
    pub currency: Option<String>,
    pub claim_starts_at: Option<DateTime<Utc>>,
    pub claim_ends_at: Option<DateTime<Utc>>,
    pub stay_starts_on: Option<NaiveDate>,
    pub stay_ends_on: Option<NaiveDate>,
    pub min_nights: Option<i32>,
    pub max_nights: Option<i32>,
    pub min_subtotal: Option<f64>,
    pub claim_limit: Option<i64>,
    pub per_guest_limit: Option<i32>,
    pub is_public: Option<bool>,
    pub is_cancellable: Option<bool>,
    pub room_type_ids: Option<Vec<i64>>,
    pub internal_code: Option<String>,
    pub objective: Option<String>,
    pub booking_channel_ids: Option<Vec<i64>>,
    pub loyalty_tier_ids: Option<Vec<i64>>,
    pub budget_cap: Option<f64>,
    pub auto_pause_on_budget: Option<bool>,
    pub stacking_mode: Option<String>,
    pub exclusion_group: Option<String>,
    pub advance_booking_min_days: Option<i32>,
    pub advance_booking_max_days: Option<i32>,
    pub allowed_checkin_days: Option<Vec<i16>>,
    pub allowed_stay_days: Option<Vec<i16>>,
    pub cloned_from_id: Option<i64>,
    pub rate_plan_ids: Option<Vec<i64>>,
    pub excluded_promotion_ids: Option<Vec<i64>>,
    pub expected_version: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct PromotionActionInput {
    pub expected_version: Option<i64>,
    /// Optional operator note recorded in the audit event (e.g. cancel reason).
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimPromotionInput {
    /// The unique guest/promotion constraint makes repeated claims idempotent;
    /// this client identifier is retained for API compatibility and tracing.
    pub client_request_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoucherIssueInput {
    pub promotion_id: i64,
    pub guest_id: i64,
    pub code: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoucherRevokeInput {
    pub reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct VoucherSummaryDiscount {
    pub currency: String,
    pub amount: f64,
}

/// Aggregate counters for the staff voucher dashboard. `expired` and
/// `expiring_soon` are overlapping subsets of `available` (the persisted
/// status never changes), so `available + redeemed + revoked == total`.
#[derive(Debug, Serialize)]
pub struct VoucherSummary {
    pub total: i64,
    pub available: i64,
    pub redeemed: i64,
    pub revoked: i64,
    /// `available` rows whose `expires_at` is already past.
    pub expired: i64,
    /// `available` rows expiring within the next 7 days.
    pub expiring_soon: i64,
    /// `voucher_redemptions` rows with status `applied`.
    pub redemption_count: i64,
    /// Sum of applied `discount_amount` grouped by the promotion's currency.
    pub discount_given: Vec<VoucherSummaryDiscount>,
}

#[derive(Debug, Serialize)]
pub struct TargetingChannelOption {
    pub id: i64,
    pub name: String,
    pub channel_type: String,
}

#[derive(Debug, Serialize)]
pub struct TargetingTierOption {
    pub id: i64,
    pub code: Option<String>,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct TargetingRatePlanOption {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub plan_type: Option<String>,
}

/// Pick-list values for the campaign editor's channel/tier/rate-plan targeting controls.
#[derive(Debug, Serialize)]
pub struct TargetingOptionsResponse {
    pub channels: Vec<TargetingChannelOption>,
    pub loyalty_tiers: Vec<TargetingTierOption>,
    pub rate_plans: Vec<TargetingRatePlanOption>,
}

#[derive(Debug, Serialize)]
pub struct CampaignVoucherFunnel {
    pub total: i64,
    pub available: i64,
    pub redeemed: i64,
    pub revoked: i64,
    /// `available` rows whose `expires_at` is already past.
    pub expired: i64,
    pub guest_claims: i64,
    pub admin_issues: i64,
}

#[derive(Debug, Serialize)]
pub struct CampaignRedemptionTotals {
    pub applied: i64,
    pub reversed: i64,
    pub gross_subtotal: f64,
    pub discount_amount: f64,
    pub net_total: f64,
    pub bookings: i64,
    pub guests: i64,
    /// applied / total vouchers; `null` when the campaign issued none.
    pub conversion_rate: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct CampaignPerNightTotals {
    pub nights: i64,
    pub gross_amount: f64,
    pub discount_amount: f64,
    pub net_amount: f64,
}

#[derive(Debug, Serialize)]
pub struct CampaignChannelMixRow {
    pub channel_id: Option<i64>,
    pub name: String,
    pub channel_type: Option<String>,
    pub redemptions: i64,
    pub net_total: f64,
}

#[derive(Debug, Serialize)]
pub struct CampaignDailySeriesRow {
    pub date: NaiveDate,
    pub redemptions: i64,
    pub discount_total: f64,
    pub gross_revenue: f64,
    pub net_revenue: f64,
}

/// Per-campaign performance over `vouchers`, `voucher_redemptions`, and
/// `voucher_redemption_allocations`. Everything here is counted from real
/// rows — there are no impression or click metrics to fabricate.
#[derive(Debug, Serialize)]
pub struct CampaignPerformance {
    pub promotion_id: i64,
    pub currency: String,
    pub budget_cap: Option<f64>,
    pub budget_spent: f64,
    pub budget_utilization_pct: Option<f64>,
    pub vouchers: CampaignVoucherFunnel,
    pub redemptions: CampaignRedemptionTotals,
    pub per_night: CampaignPerNightTotals,
    pub channel_mix: Vec<CampaignChannelMixRow>,
    pub daily_series: Vec<CampaignDailySeriesRow>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClonePromotionInput {
    pub slug: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PromotionSimulateInput {
    pub promotion_id: Option<i64>,
    pub check_in_date: NaiveDate,
    pub check_out_date: NaiveDate,
    pub room_type_id: i64,
    pub rate_plan_id: Option<i64>,
    pub booking_channel_id: Option<i64>,
    pub loyalty_tier_id: Option<i64>,
    pub nightly_rate: f64,
    pub guest_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimulationNightBreakdown {
    pub stay_date: NaiveDate,
    pub gross: f64,
    pub discount: f64,
    pub net: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PromotionSimulationItem {
    pub promotion_id: i64,
    pub promotion_slug: String,
    pub promotion_name: String,
    pub stacking_mode: String,
    pub exclusion_group: Option<String>,
    pub eligible: bool,
    pub ineligible_reasons: Vec<String>,
    pub gross: f64,
    pub discount: f64,
    pub net: f64,
    pub nightly_breakdown: Vec<SimulationNightBreakdown>,
}

#[derive(Debug, Serialize)]
pub struct PromotionSimulateResponse {
    pub eligible: bool,
    pub ineligible_reasons: Vec<String>,
    pub gross: f64,
    pub discount: f64,
    pub net: f64,
    pub nightly_breakdown: Vec<SimulationNightBreakdown>,
    pub results: Vec<PromotionSimulationItem>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateVoucherBatchInput {
    pub promotion_id: i64,
    pub quantity: i32,
    pub prefix: Option<String>,
    pub voucher_kind: Option<String>,
    pub initial_value: Option<f64>,
    pub max_uses: Option<i32>,
    pub expires_at: Option<DateTime<Utc>>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoucherBatch {
    pub id: i64,
    pub promotion_id: i64,
    pub promotion_name: String,
    pub promotion_slug: String,
    pub batch_code: String,
    pub prefix: String,
    pub quantity: i32,
    pub voucher_kind: String,
    pub initial_value: Option<f64>,
    pub currency: String,
    pub max_uses: i32,
    pub expires_at: Option<DateTime<Utc>>,
    pub notes: Option<String>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub issued_count: i64,
    pub available_count: i64,
    pub redeemed_count: i64,
    pub revoked_count: i64,
    pub expired_count: i64,
}

#[derive(Debug, Serialize)]
pub struct VoucherBatchListResponse {
    pub items: Vec<VoucherBatch>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Serialize)]
pub struct VoucherBatchCodeEntry {
    pub id: i64,
    pub code: String,
    pub code_masked: String,
}

#[derive(Debug, Serialize)]
pub struct CreateVoucherBatchResponse {
    pub batch: VoucherBatch,
    pub codes: Vec<String>,
    pub vouchers: Vec<VoucherBatchCodeEntry>,
}

#[derive(Debug, Serialize)]
pub struct VoucherRedemptionAllocationItem {
    pub id: i64,
    pub stay_date: NaiveDate,
    pub gross_amount: f64,
    pub discount_amount: f64,
    pub net_amount: f64,
}

#[derive(Debug, Serialize)]
pub struct VoucherRedemptionDetail {
    pub id: i64,
    pub voucher_id: i64,
    pub promotion_id: i64,
    pub booking_id: i64,
    pub booking_number: String,
    pub guest_id: i64,
    pub guest_name: Option<String>,
    pub status: String,
    pub gross_subtotal: f64,
    pub discount_type: String,
    pub discount_value: f64,
    pub discount_amount: f64,
    pub net_total: f64,
    pub balance_before: Option<f64>,
    pub balance_after: Option<f64>,
    pub applied_by: Option<i64>,
    pub applied_by_name: Option<String>,
    pub applied_at: DateTime<Utc>,
    pub reversed_by: Option<i64>,
    pub reversed_by_name: Option<String>,
    pub reversed_at: Option<DateTime<Utc>>,
    pub reversal_reason: Option<String>,
    pub allocations: Vec<VoucherRedemptionAllocationItem>,
}

#[derive(Debug, Serialize)]
pub struct VoucherRedemptionsResponse {
    pub voucher_id: i64,
    pub items: Vec<VoucherRedemptionDetail>,
    pub total: i64,
}

#[derive(Debug, Deserialize)]
pub struct VoucherValidateInput {
    pub code: String,
    pub booking_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub room_type_id: Option<i64>,
    pub rate_plan_id: Option<i64>,
    pub booking_channel_id: Option<i64>,
    pub check_in_date: Option<NaiveDate>,
    pub check_out_date: Option<NaiveDate>,
    pub nightly_rate: Option<f64>,
    pub subtotal: Option<f64>,
    pub currency: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct VoucherValidateResponse {
    pub valid: bool,
    pub ineligible_reasons: Vec<String>,
    pub voucher_id: i64,
    pub code_masked: String,
    pub voucher_kind: String,
    pub status: String,
    pub promotion_id: i64,
    pub promotion_name: String,
    pub promotion_slug: String,
    pub discount_type: String,
    pub discount_value: f64,
    pub currency: String,
    pub max_uses: i32,
    pub uses_count: i32,
    pub initial_value: Option<f64>,
    pub remaining_balance: Option<f64>,
    pub balance_before: Option<f64>,
    pub balance_after: Option<f64>,
    pub estimated_discount: Option<f64>,
    pub gross_subtotal: Option<f64>,
    pub net_total: Option<f64>,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RedeemBookingVoucherInput {
    pub code: Option<String>,
    pub voucher_id: Option<i64>,
    pub booking_id: i64,
    pub amount: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct RedeemBookingVoucherResponse {
    pub redemption_id: i64,
    pub voucher: Voucher,
    pub booking_id: i64,
    pub booking_number: String,
    pub gross_subtotal: f64,
    pub discount_amount: f64,
    pub net_total: f64,
    pub balance_before: Option<f64>,
    pub balance_after: Option<f64>,
    pub booking_discount_amount: f64,
    pub booking_total_amount: f64,
    pub promotion_auto_paused: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoucherRevealInput {
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoucherUpdateExpiryInput {
    pub expires_at: Option<DateTime<Utc>>,
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkRevokeVouchersInput {
    pub voucher_ids: Vec<i64>,
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkExtendVouchersInput {
    pub voucher_ids: Vec<i64>,
    pub expires_at: Option<DateTime<Utc>>,
    pub extend_days: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct BulkVoucherActionResponse {
    pub requested_count: i64,
    pub updated_count: i64,
    pub skipped_count: i64,
    pub updated_ids: Vec<i64>,
}

#[cfg(test)]
mod tests {
    use super::{ClaimPromotionInput, VoucherIssueInput, VoucherRevokeInput};

    #[test]
    fn voucher_inputs_reject_mass_assignment_fields() {
        assert!(
            serde_json::from_value::<ClaimPromotionInput>(serde_json::json!({
                "client_request_id": "claim-1",
                "guest_id": 99
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<VoucherIssueInput>(serde_json::json!({
                "promotion_id": 1,
                "guest_id": 2,
                "status": "redeemed"
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<VoucherRevokeInput>(serde_json::json!({
                "reason": "test",
                "revoked_by": 99
            }))
            .is_err()
        );
    }
}
