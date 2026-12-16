export type PromotionStatus =
  | 'draft'
  | 'published'
  | 'paused'
  | 'cancelled'
  | 'archived';

/** Derived campaign lifecycle — the stored status plus the published
 *  campaign's claim-window resolution. Never persisted. */
export type PromotionLifecycle =
  | 'draft'
  | 'scheduled'
  | 'live'
  | 'paused'
  | 'expired'
  | 'cancelled'
  | 'archived';

export type PromotionKind = 'deal' | 'voucher';
export type PromotionDiscountType = 'percentage' | 'fixed_amount';
export type StackingMode = 'exclusive' | 'stackable_with_loyalty' | 'stackable';
export type VoucherKind = 'promo' | 'gift_card' | 'stored_value';
export type CampaignObjective =
  | 'occupancy'
  | 'acquisition'
  | 'retention'
  | 'upsell'
  | 'loyalty'
  | 'other';

export interface Promotion {
  id: number;
  slug: string;
  name: string;
  description?: string | null;
  terms?: string | null;
  status: PromotionStatus;
  /** Derived lifecycle; present on staff reads only (public catalog rows
   *  omit staff fields), so renderers fall back to `status`. */
  lifecycle?: PromotionLifecycle;
  promotion_kind: PromotionKind;
  discount_type: PromotionDiscountType;
  discount_value: number;
  max_discount_amount?: number | null;
  currency: string;
  claim_starts_at?: string | null;
  claim_ends_at?: string | null;
  stay_starts_on?: string | null;
  stay_ends_on?: string | null;
  min_nights?: number | null;
  max_nights?: number | null;
  min_subtotal?: number | null;
  claim_limit?: number | null;
  claimed_count: number;
  per_guest_limit: number;
  is_public: boolean;
  is_cancellable?: boolean;
  /** Staff-only operations reference code. */
  internal_code?: string | null;
  /** Staff-only campaign objective tag. */
  objective?: CampaignObjective | null;
  room_type_ids: number[];
  /** Booking channels the campaign redeems on; empty = every channel.
   *  Staff reads only. */
  booking_channel_ids?: number[];
  /** Loyalty tiers allowed to claim/be issued vouchers; empty = everyone.
   *  Staff reads only. */
  loyalty_tier_ids?: number[];
  budget_cap?: number | null;
  budget_spent?: number;
  auto_pause_on_budget?: boolean;
  stacking_mode?: StackingMode;
  exclusion_group?: string | null;
  advance_booking_min_days?: number | null;
  advance_booking_max_days?: number | null;
  allowed_checkin_days?: number[];
  allowed_stay_days?: number[];
  cloned_from_id?: number | null;
  rate_plan_ids?: number[];
  excluded_promotion_ids?: number[];
  version: number;
  created_at: string;
  updated_at: string;
}

export interface GuestPromotion {
  promotion: Promotion;
  can_claim: boolean;
  has_voucher: boolean;
  claim_unavailable_reason?: string | null;
  /** Stable code for localizing `claim_unavailable_reason`
   *  (`insufficient_points` | `not_configured`). */
  claim_unavailable_code?: string | null;
  /** Points still required when the code is `insufficient_points`. */
  claim_unavailable_points?: number | null;
}

export interface PromotionListParams {
  page?: number;
  page_size?: number;
  search?: string;
  /** The backend accepts any lifecycle value here and maps it to a
   *  status + claim-window predicate. */
  status?: PromotionLifecycle;
  promotion_kind?: PromotionKind;
}

export interface PromotionListResponse {
  items: Promotion[];
  total: number;
  page: number;
  page_size: number;
}

export interface GuestPromotionListResponse {
  items: GuestPromotion[];
  total: number;
  page: number;
  page_size: number;
}

export interface PromotionInput {
  slug: string;
  name: string;
  description?: string | null;
  terms?: string | null;
  promotion_kind: PromotionKind;
  discount_type: PromotionDiscountType;
  discount_value: number;
  max_discount_amount?: number | null;
  currency: string;
  claim_starts_at?: string | null;
  claim_ends_at?: string | null;
  stay_starts_on?: string | null;
  stay_ends_on?: string | null;
  min_nights?: number | null;
  max_nights?: number | null;
  min_subtotal?: number | null;
  claim_limit?: number | null;
  per_guest_limit: number;
  is_public: boolean;
  is_cancellable?: boolean;
  room_type_ids: number[];
  internal_code?: string | null;
  objective?: CampaignObjective | null;
  booking_channel_ids: number[];
  loyalty_tier_ids: number[];
  budget_cap?: number | null;
  auto_pause_on_budget?: boolean;
  stacking_mode?: StackingMode;
  exclusion_group?: string | null;
  advance_booking_min_days?: number | null;
  advance_booking_max_days?: number | null;
  allowed_checkin_days?: number[];
  allowed_stay_days?: number[];
  cloned_from_id?: number | null;
  rate_plan_ids?: number[];
  excluded_promotion_ids?: number[];
  expected_version?: number;
}

export type PromotionUpdateInput = Partial<PromotionInput> & {
  expected_version?: number;
};

export type PromotionLifecycleAction = 'publish' | 'pause' | 'cancel' | 'archive';

export interface PromotionLifecycleInput {
  expected_version?: number;
  reason?: string;
}

export type VoucherStatus = 'available' | 'redeemed' | 'revoked';

/** Display-only voucher status: `available` rows past `expires_at` read as
 *  expired. Never persisted — matches the backend `status=expired` alias. */
export type VoucherDisplayStatus = VoucherStatus | 'expired';

/** `status` query param values — display statuses plus the `expiring_soon`
 *  alias (a filter can never be a row's own display status). */
export type VoucherStatusFilter = VoucherDisplayStatus | 'expiring_soon';

export interface Voucher {
  id: number;
  promotion_id: number;
  batch_id?: number | null;
  promotion_name: string;
  promotion_slug: string;
  code?: string;
  code_masked?: string;
  status: VoucherStatus;
  source: string;
  voucher_kind?: VoucherKind | string;
  initial_value?: number | null;
  remaining_balance?: number | null;
  currency?: string | null;
  max_uses?: number;
  uses_count?: number;
  /** `false` means redeeming this voucher locks the booking against
   *  cancellation — the picker badges it before the guest applies it. */
  is_cancellable?: boolean;
  guest_id?: number | null;
  guest_name?: string | null;
  /** Why the voucher was revoked; populated on admin reads only. */
  revocation_reason?: string | null;
  expires_at?: string | null;
  claimed_at?: string | null;
  redeemed_at?: string | null;
  revoked_at?: string | null;
  created_at: string;
}

export interface VoucherListParams {
  page?: number;
  page_size?: number;
  search?: string;
  status?: VoucherStatusFilter;
  promotion_id?: number;
  batch_id?: number;
  voucher_kind?: VoucherKind;
  guest_id?: number;
}

export interface VoucherSummaryDiscount {
  currency: string;
  amount: number;
}

export interface VoucherSummary {
  total: number;
  available: number;
  redeemed: number;
  revoked: number;
  expired: number;
  expiring_soon: number;
  redemption_count: number;
  discount_given: VoucherSummaryDiscount[];
}

export interface VoucherListResponse {
  items: Voucher[];
  total: number;
  page: number;
  page_size: number;
}

export interface ClaimPromotionInput {
  client_request_id?: string;
}

export interface VoucherIssueInput {
  promotion_id: number;
  guest_id: number;
  code?: string;
  expires_at?: string | null;
}

export interface VoucherRevokeInput {
  reason?: string;
}

export interface TargetingChannelOption {
  id: number;
  name: string;
  channel_type: string;
}

export interface TargetingTierOption {
  id: number;
  code?: string | null;
  name: string;
}

export interface TargetingRatePlanOption {
  id: number;
  code: string;
  name: string;
  plan_type?: string | null;
}

export interface TargetingOptionsResponse {
  channels: TargetingChannelOption[];
  loyalty_tiers: TargetingTierOption[];
  rate_plans?: TargetingRatePlanOption[];
}

export interface CampaignVoucherFunnel {
  total: number;
  available: number;
  redeemed: number;
  revoked: number;
  expired: number;
  guest_claims: number;
  admin_issues: number;
}

export interface CampaignRedemptionTotals {
  applied: number;
  reversed: number;
  gross_subtotal: number;
  discount_amount: number;
  net_total: number;
  bookings: number;
  guests: number;
  conversion_rate?: number | null;
}

export interface CampaignPerNightTotals {
  nights: number;
  gross_amount: number;
  discount_amount: number;
  net_amount: number;
}

export interface CampaignChannelMixRow {
  channel_id?: number | null;
  name: string;
  channel_type?: string | null;
  redemptions: number;
  net_total: number;
}

export interface CampaignDailySeriesRow {
  date: string;
  redemptions: number;
  discount_total: number;
  gross_revenue: number;
  net_revenue: number;
}

export interface CampaignPerformance {
  promotion_id: number;
  currency: string;
  budget_cap?: number | null;
  budget_spent?: number;
  budget_utilization_pct?: number | null;
  vouchers: CampaignVoucherFunnel;
  redemptions: CampaignRedemptionTotals;
  per_night: CampaignPerNightTotals;
  channel_mix: CampaignChannelMixRow[];
  daily_series?: CampaignDailySeriesRow[];
}

export interface ClonePromotionInput {
  slug?: string;
  name?: string;
}

export interface PromotionSimulateInput {
  promotion_id?: number | null;
  check_in_date: string;
  check_out_date: string;
  room_type_id: number;
  rate_plan_id?: number | null;
  booking_channel_id?: number | null;
  loyalty_tier_id?: number | null;
  nightly_rate: number;
  guest_id?: number | null;
}

export interface SimulationNightBreakdown {
  stay_date: string;
  gross: number;
  discount: number;
  net: number;
}

export interface PromotionSimulationItem {
  promotion_id: number;
  promotion_slug: string;
  promotion_name: string;
  stacking_mode: StackingMode | string;
  exclusion_group?: string | null;
  eligible: boolean;
  ineligible_reasons: string[];
  gross: number;
  discount: number;
  net: number;
  nightly_breakdown: SimulationNightBreakdown[];
}

export interface PromotionSimulateResponse {
  eligible: boolean;
  ineligible_reasons: string[];
  gross: number;
  discount: number;
  net: number;
  nightly_breakdown: SimulationNightBreakdown[];
  results: PromotionSimulationItem[];
}

export interface CreateVoucherBatchInput {
  promotion_id: number;
  quantity: number;
  prefix?: string | null;
  voucher_kind?: VoucherKind;
  initial_value?: number | null;
  max_uses?: number;
  expires_at?: string | null;
  notes?: string | null;
}

export interface VoucherBatch {
  id: number;
  promotion_id: number;
  promotion_name: string;
  promotion_slug: string;
  batch_code: string;
  prefix: string;
  quantity: number;
  voucher_kind: VoucherKind | string;
  initial_value?: number | null;
  currency: string;
  max_uses: number;
  expires_at?: string | null;
  notes?: string | null;
  created_by?: number | null;
  created_at: string;
  issued_count: number;
  available_count: number;
  redeemed_count: number;
  revoked_count: number;
  expired_count: number;
}

export interface VoucherBatchListParams {
  page?: number;
  page_size?: number;
  search?: string;
  promotion_id?: number;
  voucher_kind?: VoucherKind;
}

export interface VoucherBatchListResponse {
  items: VoucherBatch[];
  total: number;
  page: number;
  page_size: number;
}

export interface VoucherBatchCodeEntry {
  id: number;
  code: string;
  code_masked: string;
}

export interface CreateVoucherBatchResponse {
  batch: VoucherBatch;
  codes: string[];
  vouchers: VoucherBatchCodeEntry[];
}

export interface VoucherRedemptionAllocationItem {
  id: number;
  stay_date: string;
  gross_amount: number;
  discount_amount: number;
  net_amount: number;
}

export interface VoucherRedemptionDetail {
  id: number;
  voucher_id: number;
  promotion_id: number;
  booking_id: number;
  booking_number: string;
  guest_id: number;
  guest_name?: string | null;
  status: string;
  gross_subtotal: number;
  discount_type: string;
  discount_value: number;
  discount_amount: number;
  net_total: number;
  balance_before?: number | null;
  balance_after?: number | null;
  applied_by?: number | null;
  applied_by_name?: string | null;
  applied_at: string;
  reversed_by?: number | null;
  reversed_by_name?: string | null;
  reversed_at?: string | null;
  reversal_reason?: string | null;
  allocations: VoucherRedemptionAllocationItem[];
}

export interface VoucherRedemptionsResponse {
  voucher_id: number;
  items: VoucherRedemptionDetail[];
  total: number;
}

export interface VoucherValidateInput {
  code: string;
  booking_id?: number | null;
  guest_id?: number | null;
  room_type_id?: number | null;
  rate_plan_id?: number | null;
  booking_channel_id?: number | null;
  check_in_date?: string | null;
  check_out_date?: string | null;
  nightly_rate?: number | null;
  subtotal?: number | null;
  currency?: string | null;
}

export interface VoucherValidateResponse {
  valid: boolean;
  ineligible_reasons: string[];
  voucher_id: number;
  code_masked: string;
  voucher_kind: VoucherKind | string;
  status: VoucherStatus | string;
  promotion_id: number;
  promotion_name: string;
  promotion_slug: string;
  discount_type: PromotionDiscountType | string;
  discount_value: number;
  currency: string;
  max_uses: number;
  uses_count: number;
  initial_value?: number | null;
  remaining_balance?: number | null;
  balance_before?: number | null;
  balance_after?: number | null;
  estimated_discount?: number | null;
  gross_subtotal?: number | null;
  net_total?: number | null;
  expires_at?: string | null;
}

export interface RedeemBookingVoucherInput {
  code?: string | null;
  voucher_id?: number | null;
  booking_id: number;
  amount?: number | null;
}

export interface RedeemBookingVoucherResponse {
  redemption_id: number;
  voucher: Voucher;
  booking_id: number;
  booking_number: string;
  gross_subtotal: number;
  discount_amount: number;
  net_total: number;
  balance_before?: number | null;
  balance_after?: number | null;
  booking_discount_amount: number;
  booking_total_amount: number;
  promotion_auto_paused: boolean;
}

export interface VoucherRevealInput {
  reason?: string;
}

export interface VoucherUpdateExpiryInput {
  expires_at?: string | null;
  reason?: string;
}

export interface BulkRevokeVouchersInput {
  voucher_ids: number[];
  reason?: string;
}

export interface BulkExtendVouchersInput {
  voucher_ids: number[];
  expires_at?: string | null;
  extend_days?: number | null;
}

export interface BulkVoucherActionResponse {
  requested_count: number;
  updated_count: number;
  skipped_count: number;
  updated_ids: number[];
}

export interface PublicRoomTypeOption {
  id: number;
  name: string;
  code: string;
  description?: string | null;
  images: string[];
  sort_order: number;
}
