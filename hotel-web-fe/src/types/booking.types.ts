// Booking-related type definitions
import type { GuestUpdateRequest } from './guest.types';
import type { BookingStatus } from '../constants/booking.constants';

export type PaymentStatus =
  | 'unpaid'
  | 'unpaid_deposit'
  | 'paid_rate'
  | 'paid'
  | 'partial'
  | 'refunded'
  | 'void';

export interface Booking {
  id: string;
  booking_number?: string;
  guest_id: string;
  room_id: string;
  room_type?: string;
  check_in_date: string;
  check_out_date: string;
  room_rate?: number | string;
  total_amount: number | string;
  status: BookingStatus | string;
  payment_status?: PaymentStatus | string;
  folio_number?: string;
  post_type?: 'normal_stay' | 'same_day' | 'hourly';
  rate_code?: string;
  is_tourist?: boolean;
  tourism_tax_amount?: number | string;
  extra_bed_count?: number;
  extra_bed_charge?: number | string;
  room_card_deposit?: number | string;
  payment_method?: string;
  market_code?: string;
  discount_percentage?: number;
  rate_override_weekday?: number;
  rate_override_weekend?: number;
  check_in_time?: string;
  check_out_time?: string;
  pre_checkin_completed?: boolean;
  pre_checkin_completed_at?: string;
  created_at?: string;
  updated_at?: string;
  cancelled_at?: string;
  cancellation_reason?: string;
  special_requests?: string;
  number_of_guests?: number;
  // Occupancy breakdown. Now selected by both booking list and detail queries
  // (modules/bookings/queries.rs). They were missing from those select lists,
  // which silently made every booking count as one guest wherever occupancy was
  // summed — keep them in the select list, not just in this type.
  adults?: number;
  children?: number;
  is_complimentary?: boolean;
  complimentary_reason?: string;
  complimentary_start_date?: string;
  complimentary_end_date?: string;
  original_total_amount?: number | string;
  complimentary_nights?: number;
  deposit_paid?: boolean;
  deposit_amount?: number | string;
  deposit_paid_at?: string;
  total_paid?: number | string;
  total_refunded?: number | string;
  balance_due?: number | string;
  deposit_refunded?: boolean;
  company_id?: number;
  company_name?: string;
  payment_note?: string;
  remarks?: string;
  source?: string;
  booking_channel_id?: number | string | null;
  // Resolved server-side from booking_channel_id; authoritative for channel
  // display. Absent on bookings created before the link was written.
  booking_channel_name?: string | null;
  booking_channel_type?: string | null;
  // booking_channels.settlement_payment_methods for the linked channel: the
  // only tenders the room charge may be recorded with (settlement lock).
  booking_channel_settlement_methods?: string[] | null;
  /** Channel payout for the room charge recorded; desk tenders may then collect the remainder. */
  channel_payout_recorded?: boolean | null;
  ota_reference?: string | null;
  daily_rates?: Record<string, number>;
  // Guest daily-cleaning preference (true = wants it, false = declined, null/undefined = not set)
  cleaning_preference?: boolean | null;
  // Guest room smoking preference from the portal (null/undefined = no preference). Soft: not guaranteed.
  smoking_preference?: 'smoking' | 'non_smoking' | null;
  // `rooms.is_smoking` of the booked room, so staff views can flag a preference mismatch.
  room_is_smoking?: boolean | null;
  // Night audit posting fields
  is_posted?: boolean;
  posted_date?: string;
  posted_at?: string;
  // Staff creator's users.full_name. Absent/null for website and guest-created
  // bookings (created_by null, or the creator is not user_type staff).
  created_by_name?: string | null;
  /** Multi-room booking this room belongs to (bookings list only). */
  group_number?: string | null;
}

export interface BookingWithDetails extends Booking {
  booking_number: string;
  guest_name: string;
  guest_email: string;
  guest_phone?: string;
  guest_type?: 'member' | 'non_member';
  guest_tourism_type?: 'local' | 'foreign';
  room_number: string;
  room_type: string;
  room_type_code?: string;
  booking_remarks?: string;
  payment_status?: PaymentStatus | string;
  price_per_night: number | string;
  number_of_nights?: number;
  formatted_check_in?: string;
  formatted_check_out?: string;
  formatted_total?: string;
  is_active?: boolean;
  can_void?: boolean;
  can_modify?: boolean;
  is_tourist?: boolean;
  tourism_tax_amount?: number | string;
  extra_bed_count?: number;
  extra_bed_charge?: number | string;
  room_card_deposit?: number | string;
  payment_method?: string;
  is_complimentary?: boolean;
  complimentary_reason?: string;
  complimentary_start_date?: string;
  complimentary_end_date?: string;
  original_total_amount?: number | string;
  complimentary_nights?: number;
  discount_amount?: number | string;
  company_id?: number;
  company_name?: string;
  payment_note?: string;
  deposit_amount?: number | string;
  deposit_paid?: boolean;
  total_paid?: number | string;
  total_refunded?: number | string;
  balance_due?: number | string;
  deposit_refunded?: boolean;
  remarks?: string;
  actual_check_out?: string;
  daily_rates?: Record<string, number>;
  invoice_number?: string;
}

export interface BookingCreateRequest {
  guest_id: number;
  room_id: string;
  check_in_date: string;
  check_out_date: string;
  post_type?: 'normal_stay' | 'same_day' | 'hourly';
  rate_code?: string;
  booking_remarks?: string;
  special_requests?: string;
  number_of_guests?: number;
  is_tourist?: boolean;
  tourism_tax_amount?: number;
  extra_bed_count?: number;
  extra_bed_charge?: number;
  room_card_deposit?: number;
  payment_method?: string;
  payment_status?: 'unpaid' | 'unpaid_deposit' | 'paid';
  amount_paid?: number;
  source?: string;
  booking_channel_id?: number | string | null;
  ota_reference?: string | null;
  booking_number?: string; // Optional - auto-generated for walk-in, manual for online
  deposit_paid?: boolean;
  deposit_amount?: number;
  /** Tender actually collected for the deposit (not the bill's method). */
  deposit_payment_method?: string;
  room_rate_override?: number;
  daily_rates?: Record<string, number>;
  cleaning_preference?: boolean | null;
  company_id?: number;
  company_name?: string;
  /** Manager override reason when booking a blacklisted (DNR) guest (`bookings:manage`). */
  dnr_override_reason?: string;
}

export interface BookingUpdateRequest {
  room_id?: string;
  check_in_date?: string;
  check_out_date?: string;
  status?: string;
  payment_status?: string;
  amount_paid?: number;
  post_type?: string;
  rate_code?: string;
  booking_remarks?: string;
  market_code?: string;
  discount_percentage?: number;
  rate_override_weekday?: number;
  rate_override_weekend?: number;
  check_in_time?: string;
  check_out_time?: string;
  payment_method?: string;
  special_requests?: string;
  number_of_guests?: number;
  cancellation_reason?: string;
  deposit_paid?: boolean;
  deposit_amount?: number;
  /** Tender actually collected for the deposit (not the bill's method). */
  deposit_payment_method?: string;
  company_id?: number;
  company_name?: string;
  clear_company?: boolean;
  payment_note?: string;
  remarks?: string;
  source?: string;
  booking_channel_id?: number | string | null;
  ota_reference?: string | null;
  room_rate_override?: number;
  extra_bed_count?: number;
  extra_bed_charge?: number;
  daily_rates?: Record<string, number>;
  cleaning_preference?: boolean | null;
  is_tourist?: boolean;
  tourism_tax_amount?: number;
  late_checkout_penalty?: number;
}

/**
 * Local edit-dialog form state for the admin "Edit Booking" flow
 * (BookingsPage / useBookingsPageState). This is a superset of
 * BookingUpdateRequest: it also carries a couple of UI-only fields
 * (`has_override`) that the page strips out before calling the API, plus
 * `price_per_night` which is translated into `room_rate_override` on submit.
 */
export interface BookingEditFormData {
  status?: string;
  payment_status?: string;
  payment_method?: string;
  source?: string;
  booking_channel_id?: number | string | null;
  ota_reference?: string | null;
  check_in_date?: string;
  check_out_date?: string;
  actual_check_out?: string;
  post_type?: string;
  rate_code?: string;
  deposit_paid?: boolean;
  remarks?: string;
  special_requests?: string;
  price_per_night?: number;
  has_override?: boolean;
  extra_bed_count?: number;
  extra_bed_charge?: number;
  room_id?: string;
  // number|null is what this component ever assigns; string is accepted too
  // because the edit form's own code checks `company_id === ''` defensively.
  company_id?: number | string | null;
  company_name?: string;
}

export interface BookingCancellationRequest {
  booking_id: string | number;
  reason?: string;
}

export interface BookingVoidResponse {
  message: string;
  booking_id: string | number;
  complimentary_nights_credited?: number;
  affected_night_audit_dates?: string[];
  night_audit_rerun_required?: boolean;
}

/** Result of releasing the room held by an unpaid booking. */
export interface BookingReleaseResponse extends BookingVoidResponse {
  /** The reason recorded in booking history and the audit log. Required. */
  reason?: string;
  complimentary_nights_restored?: number;
}

export interface CheckInPaymentRecord {
  amount: number;
  payment_method: string;
  payment_type?: string;
  notes?: string;
}

export interface CheckInRequest {
  guest_update?: GuestUpdateRequest;
  booking_update?: BookingUpdateRequest;
  payment_record?: CheckInPaymentRecord;
  /** Manager override reason when checking in a blacklisted (DNR) guest (`bookings:manage`). */
  dnr_override_reason?: string;
}

export interface PreCheckInUpdateRequest {
  guest_update: GuestUpdateRequest;
  market_code?: string;
  special_requests?: string;
}

/**
 * Pre-check-in advisory. `needs_attention` is true when the guest normally
 * bills to a company ledger but this booking has no company attached.
 */
export interface CheckInAdvisory {
  needs_attention: boolean;
  reason?: string | null;
  message?: string | null;
  prior_total_bookings: number;
  prior_company_bookings: number;
  suggested_company_id?: number | null;
  suggested_company_name?: string | null;
  is_blacklisted?: boolean;
  blacklist_reason?: string | null;
  vip_status?: string | null;
}

export interface BookingTimelineEntry {
  id: string;
  source: string;
  event_type: string;
  title: string;
  description?: string;
  status_from?: string;
  status_to?: string;
  amount?: string;
  actor_id?: number;
  actor_username?: string | null;
  metadata?: Record<string, any>;
  created_at: string;
}

/**
 * The bookings board's operational figures, computed server-side by
 * `GET /bookings/summary`.
 *
 * These used to be derived in the browser from an unfiltered fetch of the whole
 * bookings table (5 requests, ~3.1 MB). Each figure is now produced by the same
 * SQL predicate that `?view=<name>` applies to the list, so a card's number and
 * the rows it opens cannot disagree.
 */
export interface BookingBoardSummary {
  arriving: number;
  ready_to_check_in: number;
  in_house: number;
  /** Headcount, not room count: SUM(adults + children) over in-house stays. */
  guests_in_house: number;
  departing: number;
  upcoming: number;
  normal_due: number;
  normal_due_amount: number | string;
  company_due: number;
  company_due_amount: number | string;
  /** Months after checkout before a company stay counts overdue. */
  company_outstanding_months: number;
}

/** Board views the list endpoint accepts as `?view=`. */
export type BookingBoardView =
  | 'all'
  | 'arriving'
  | 'in_house'
  | 'departing'
  | 'upcoming'
  | 'balance'
  | 'normal_balance'
  | 'company_balance';

export interface RateCodesResponse {
  rate_codes: string[];
}

export interface MarketCodesResponse {
  market_codes: string[];
}

export type ServiceFolioWindow = 'guest' | 'company';

export interface ServiceCatalogItem {
  id: number;
  code?: string | null;
  name: string;
  category: string;
  department_code: string;
  description?: string | null;
  unit_price: string | number;
  unit_type?: string | null;
  tax_rate: string | number;
  is_taxable: boolean;
  is_active: boolean;
  is_guest_selectable: boolean;
  sort_order: number;
  image_url?: string | null;
  created_at: string;
  updated_at: string;
}

export interface BookingServiceItem {
  id: string;
  booking_id: number;
  service_id: number;
  service_code?: string | null;
  service_name: string;
  service_category: string;
  department_code: string;
  quantity: number;
  unit_price: string | number;
  tax_amount: string | number;
  total_price: string | number;
  folio_window: ServiceFolioWindow | string;
  service_date: string;
  status: string;
  notes?: string | null;
  delivered_by?: number | null;
  created_by?: number | null;
  created_at: string;
  voided_at?: string | null;
  voided_by?: number | null;
  void_reason?: string | null;
}

export interface BookingServicesTotals {
  guest_subtotal: string | number;
  guest_tax: string | number;
  company_subtotal: string | number;
  company_tax: string | number;
  grand_total: string | number;
}

export interface BookingServicesResponse {
  booking_id: number;
  items: BookingServiceItem[];
  totals: BookingServicesTotals;
}

export interface AddBookingServiceInput {
  service_id: number;
  quantity?: number;
  unit_price_override?: number;
  folio_window?: ServiceFolioWindow;
  service_date?: string;
  status?: string;
  notes?: string;
  delivered_by?: number;
}
