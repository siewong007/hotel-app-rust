import type {
  CampaignObjective,
  PromotionDiscountType,
  PromotionInput,
  PromotionKind,
  StackingMode,
  VoucherKind,
} from './types';

export const CAMPAIGN_OBJECTIVE_OPTIONS: Array<{
  value: CampaignObjective;
  /** `promotions:objectives.<value>` */
  labelKey: string;
}> = [
  { value: 'occupancy', labelKey: 'objectives.occupancy' },
  { value: 'acquisition', labelKey: 'objectives.acquisition' },
  { value: 'retention', labelKey: 'objectives.retention' },
  { value: 'upsell', labelKey: 'objectives.upsell' },
  { value: 'loyalty', labelKey: 'objectives.loyalty' },
  { value: 'other', labelKey: 'objectives.other' },
];

export const PROMOTION_KIND_OPTIONS: Array<{ value: PromotionKind; labelKey: string }> = [
  { value: 'deal', labelKey: 'kinds.deal' },
  { value: 'voucher', labelKey: 'kinds.voucher' },
];

export const DISCOUNT_TYPE_OPTIONS: Array<{
  value: PromotionDiscountType;
  /** `promotions:discountTypes.<value>` */
  labelKey: string;
}> = [
  { value: 'percentage', labelKey: 'discountTypes.percentage' },
  { value: 'fixed_amount', labelKey: 'discountTypes.fixed_amount' },
];

export const STACKING_MODE_OPTIONS: Array<{ value: StackingMode; labelKey: string }> = [
  { value: 'exclusive', labelKey: 'stackingModes.exclusive' },
  { value: 'stackable_with_loyalty', labelKey: 'stackingModes.stackable_with_loyalty' },
  { value: 'stackable', labelKey: 'stackingModes.stackable' },
];

export const VOUCHER_KIND_OPTIONS: Array<{ value: VoucherKind; labelKey: string }> = [
  { value: 'promo', labelKey: 'vouchers.kinds.promo' },
  { value: 'gift_card', labelKey: 'vouchers.kinds.gift_card' },
  { value: 'stored_value', labelKey: 'vouchers.kinds.stored_value' },
];

/** ISO weekdays: 1 = Monday .. 7 = Sunday (matches backend chrono `number_from_monday`). */
export const ISO_WEEKDAY_OPTIONS: Array<{ value: number; labelKey: string }> = [
  { value: 1, labelKey: 'weekdays.mon' },
  { value: 2, labelKey: 'weekdays.tue' },
  { value: 3, labelKey: 'weekdays.wed' },
  { value: 4, labelKey: 'weekdays.thu' },
  { value: 5, labelKey: 'weekdays.fri' },
  { value: 6, labelKey: 'weekdays.sat' },
  { value: 7, labelKey: 'weekdays.sun' },
];

export const EMPTY_PROMOTION_INPUT: PromotionInput = {
  slug: '',
  name: '',
  description: '',
  terms: '',
  promotion_kind: 'deal',
  discount_type: 'percentage',
  discount_value: 10,
  max_discount_amount: null,
  currency: '', // empty = the hotel's configured currency (filled by the editor and the API)
  claim_starts_at: null,
  claim_ends_at: null,
  stay_starts_on: null,
  stay_ends_on: null,
  min_nights: 1,
  max_nights: null,
  min_subtotal: 0,
  claim_limit: null,
  per_guest_limit: 1,
  is_public: true,
  is_cancellable: true,
  room_type_ids: [],
  internal_code: null,
  objective: null,
  booking_channel_ids: [],
  loyalty_tier_ids: [],
  budget_cap: null,
  auto_pause_on_budget: false,
  stacking_mode: 'exclusive',
  exclusion_group: null,
  advance_booking_min_days: null,
  advance_booking_max_days: null,
  allowed_checkin_days: [],
  allowed_stay_days: [],
  rate_plan_ids: [],
  excluded_promotion_ids: [],
};
