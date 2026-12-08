// gRPC implementations of core BookingsService methods — same public
// signatures and REST-shaped return values as BookingsService.

import { APIError } from '../client';
import { bookingClient } from '../grpcClient';
import { t } from '../../i18n';
import { batchWithRetry, withRetry } from '../../utils/retry';
import { enhanceBookingDetails } from '../../utils/bookingUtils';
import {
  bookingChannelName,
  bookingName,
  companyName,
  decimalToNumber,
  gdateToString,
  guestName,
  jsonToValue,
  majorToMoney,
  moneyToMajor,
  nameId,
  nameIdString,
  numberToDecimal,
  roomName,
  stringToGdate,
  toGrpcError,
  tsToIso,
  valueToJson,
} from './convert';
import { ekycFromPb, GUEST_UPDATE_FIELDS, guestToPb } from './guests';
import type {
  Booking as PbBooking,
  BookingBoardSummary as PbBookingBoardSummary,
  BookingStats as PbBookingStats,
  BookingTimelineEntry as PbBookingTimelineEntry,
  BookingUpdatePatch as PbBookingUpdatePatch,
  BookingWithDetails as PbBookingWithDetails,
  CheckInAdvisory as PbCheckInAdvisory,
} from '../../gen/hotel/bookings/v1/booking_pb';
import type { BookingListFilters, BookingStatsResponse, NewReservationsResponse } from '../bookings.service';
import type {
  Booking,
  BookingBoardSummary,
  BookingBoardView,
  BookingCancellationRequest,
  BookingCreateRequest,
  BookingReleaseResponse,
  BookingTimelineEntry,
  BookingUpdateRequest,
  BookingVoidResponse,
  BookingWithDetails,
  CheckInAdvisory,
  CheckInRequest,
} from '../../types';

// ---------------------------------------------------------------------------
// pb → REST shapes
// ---------------------------------------------------------------------------

export function bookingFromPb(b: PbBooking): Booking {
  return {
    id: nameIdString(b.name),
    booking_number: b.bookingNumber,
    guest_id: nameIdString(b.guest),
    room_id: nameIdString(b.room),
    check_in_date: gdateToString(b.checkInDate) ?? '',
    check_out_date: gdateToString(b.checkOutDate) ?? '',
    ...(b.roomRate ? { room_rate: moneyToMajor(b.roomRate) ?? 0 } : {}),
    total_amount: moneyToMajor(b.totalAmount) ?? 0,
    status: b.status,
    ...(b.paymentStatus !== undefined ? { payment_status: b.paymentStatus } : {}),
    ...(b.paymentMethod !== undefined ? { payment_method: b.paymentMethod } : {}),
    ...(b.adults !== undefined ? { adults: b.adults } : {}),
    ...(b.children !== undefined ? { children: b.children } : {}),
    ...(b.specialRequests !== undefined ? { special_requests: b.specialRequests } : {}),
    ...(b.remarks !== undefined ? { remarks: b.remarks } : {}),
    ...(b.source !== undefined ? { source: b.source } : {}),
    ...(b.bookingChannel !== undefined
      ? { booking_channel_id: nameId(b.bookingChannel) }
      : {}),
    ...(b.otaReference !== undefined ? { ota_reference: b.otaReference } : {}),
    ...(b.marketCode !== undefined ? { market_code: b.marketCode } : {}),
    ...(b.discountPercentage
      ? { discount_percentage: decimalToNumber(b.discountPercentage) }
      : {}),
    ...(b.rateOverrideWeekday
      ? { rate_override_weekday: moneyToMajor(b.rateOverrideWeekday) }
      : {}),
    ...(b.rateOverrideWeekend
      ? { rate_override_weekend: moneyToMajor(b.rateOverrideWeekend) }
      : {}),
    ...(b.preCheckinCompleted !== undefined
      ? { pre_checkin_completed: b.preCheckinCompleted }
      : {}),
    ...(tsToIso(b.preCheckinCompletedAt) !== undefined
      ? { pre_checkin_completed_at: tsToIso(b.preCheckinCompletedAt) }
      : {}),
    ...(b.isComplimentary !== undefined ? { is_complimentary: b.isComplimentary } : {}),
    ...(b.complimentaryReason !== undefined
      ? { complimentary_reason: b.complimentaryReason }
      : {}),
    ...(gdateToString(b.complimentaryStartDate) !== undefined
      ? { complimentary_start_date: gdateToString(b.complimentaryStartDate) }
      : {}),
    ...(gdateToString(b.complimentaryEndDate) !== undefined
      ? { complimentary_end_date: gdateToString(b.complimentaryEndDate) }
      : {}),
    ...(b.originalTotalAmount
      ? { original_total_amount: moneyToMajor(b.originalTotalAmount) }
      : {}),
    ...(b.complimentaryNights !== undefined
      ? { complimentary_nights: b.complimentaryNights }
      : {}),
    ...(b.depositPaid !== undefined ? { deposit_paid: b.depositPaid } : {}),
    ...(b.depositAmount ? { deposit_amount: moneyToMajor(b.depositAmount) } : {}),
    ...(tsToIso(b.depositPaidAt) !== undefined
      ? { deposit_paid_at: tsToIso(b.depositPaidAt) }
      : {}),
    ...(b.company !== undefined ? { company_id: nameId(b.company) } : {}),
    ...(b.companyName !== undefined ? { company_name: b.companyName } : {}),
    ...(b.paymentNote !== undefined ? { payment_note: b.paymentNote } : {}),
    ...(b.dailyRates !== undefined
      ? { daily_rates: valueToJson(b.dailyRates) as Record<string, number> }
      : {}),
    ...(b.cleaningPreference !== undefined
      ? { cleaning_preference: b.cleaningPreference }
      : {}),
    ...(b.smokingPreference !== undefined
      ? { smoking_preference: b.smokingPreference as Booking['smoking_preference'] }
      : {}),
    ...(tsToIso(b.createdAt) !== undefined ? { created_at: tsToIso(b.createdAt) } : {}),
    ...(tsToIso(b.updatedAt) !== undefined ? { updated_at: tsToIso(b.updatedAt) } : {}),
  };
}

export function bookingWithDetailsFromPb(b: PbBookingWithDetails): BookingWithDetails {
  const details: BookingWithDetails = {
    id: nameIdString(b.name),
    booking_number: b.bookingNumber,
    ...(b.folioNumber !== undefined ? { folio_number: b.folioNumber } : {}),
    guest_id: nameIdString(b.guest),
    guest_name: b.guestName,
    guest_email: b.guestEmail ?? '',
    ...(b.guestType !== undefined
      ? { guest_type: b.guestType as BookingWithDetails['guest_type'] }
      : {}),
    ...(b.guestTourismType !== undefined
      ? { guest_tourism_type: b.guestTourismType as BookingWithDetails['guest_tourism_type'] }
      : {}),
    room_id: nameIdString(b.room),
    room_number: b.roomNumber,
    room_type: b.roomType,
    ...(b.roomTypeCode !== undefined ? { room_type_code: b.roomTypeCode } : {}),
    check_in_date: gdateToString(b.checkInDate) ?? '',
    check_out_date: gdateToString(b.checkOutDate) ?? '',
    ...(b.adults !== undefined ? { adults: b.adults } : {}),
    ...(b.children !== undefined ? { children: b.children } : {}),
    price_per_night: moneyToMajor(b.pricePerNight) ?? 0,
    ...(b.discountAmount ? { discount_amount: moneyToMajor(b.discountAmount) } : {}),
    total_amount: moneyToMajor(b.totalAmount) ?? 0,
    status: b.status,
    ...(b.paymentStatus !== undefined ? { payment_status: b.paymentStatus } : {}),
    ...(b.paymentMethod !== undefined ? { payment_method: b.paymentMethod } : {}),
    ...(b.source !== undefined ? { source: b.source } : {}),
    booking_channel_id: b.bookingChannel !== undefined ? nameId(b.bookingChannel) : null,
    booking_channel_name: b.bookingChannelName ?? null,
    booking_channel_type: b.bookingChannelType ?? null,
    booking_channel_settlement_methods: b.hasBookingChannelSettlementMethods
      ? [...b.bookingChannelSettlementMethods]
      : null,
    channel_payout_recorded: b.channelPayoutRecorded ?? null,
    ota_reference: b.otaReference ?? null,
    ...(b.remarks !== undefined ? { remarks: b.remarks } : {}),
    ...(b.specialRequests !== undefined ? { special_requests: b.specialRequests } : {}),
    ...(b.isComplimentary !== undefined ? { is_complimentary: b.isComplimentary } : {}),
    ...(b.complimentaryReason !== undefined
      ? { complimentary_reason: b.complimentaryReason }
      : {}),
    ...(gdateToString(b.complimentaryStartDate) !== undefined
      ? { complimentary_start_date: gdateToString(b.complimentaryStartDate) }
      : {}),
    ...(gdateToString(b.complimentaryEndDate) !== undefined
      ? { complimentary_end_date: gdateToString(b.complimentaryEndDate) }
      : {}),
    ...(b.originalTotalAmount
      ? { original_total_amount: moneyToMajor(b.originalTotalAmount) }
      : {}),
    ...(b.complimentaryNights !== undefined
      ? { complimentary_nights: b.complimentaryNights }
      : {}),
    ...(b.depositPaid !== undefined ? { deposit_paid: b.depositPaid } : {}),
    ...(b.depositAmount ? { deposit_amount: moneyToMajor(b.depositAmount) } : {}),
    ...(b.roomCardDeposit ? { room_card_deposit: moneyToMajor(b.roomCardDeposit) } : {}),
    ...(b.totalPaid ? { total_paid: moneyToMajor(b.totalPaid) } : {}),
    ...(b.totalRefunded ? { total_refunded: moneyToMajor(b.totalRefunded) } : {}),
    ...(b.balanceDue ? { balance_due: moneyToMajor(b.balanceDue) } : {}),
    ...(b.depositRefunded !== undefined ? { deposit_refunded: b.depositRefunded } : {}),
    ...(b.company !== undefined ? { company_id: nameId(b.company) } : {}),
    ...(b.companyName !== undefined ? { company_name: b.companyName } : {}),
    ...(b.paymentNote !== undefined ? { payment_note: b.paymentNote } : {}),
    created_at: tsToIso(b.createdAt),
    ...(b.isPosted !== undefined ? { is_posted: b.isPosted } : {}),
    ...(gdateToString(b.postedDate) !== undefined
      ? { posted_date: gdateToString(b.postedDate) }
      : {}),
    ...(b.isTourist !== undefined ? { is_tourist: b.isTourist } : {}),
    ...(b.tourismTaxAmount ? { tourism_tax_amount: moneyToMajor(b.tourismTaxAmount) } : {}),
    ...(b.extraBedCount !== undefined ? { extra_bed_count: b.extraBedCount } : {}),
    ...(b.extraBedCharge ? { extra_bed_charge: moneyToMajor(b.extraBedCharge) } : {}),
    ...(b.rateOverrideWeekday
      ? { rate_override_weekday: moneyToMajor(b.rateOverrideWeekday) }
      : {}),
    ...(b.rateOverrideWeekend
      ? { rate_override_weekend: moneyToMajor(b.rateOverrideWeekend) }
      : {}),
    ...(tsToIso(b.actualCheckOut) !== undefined
      ? { actual_check_out: tsToIso(b.actualCheckOut) }
      : {}),
    ...(b.dailyRates !== undefined
      ? { daily_rates: valueToJson(b.dailyRates) as Record<string, number> }
      : {}),
    ...(b.invoiceNumber !== undefined ? { invoice_number: b.invoiceNumber } : {}),
    ...(b.cleaningPreference !== undefined
      ? { cleaning_preference: b.cleaningPreference }
      : {}),
    ...(b.smokingPreference !== undefined
      ? { smoking_preference: b.smokingPreference as Booking['smoking_preference'] }
      : {}),
    ...(b.roomIsSmoking !== undefined ? { room_is_smoking: b.roomIsSmoking } : {}),
    created_by_name: b.createdByName ?? null,
    group_number: b.groupNumber ?? null,
    ...(b.ekycSummary ? { ekyc_summary: ekycFromPb(b.ekycSummary) } : {}),
  };
  return details;
}

export function bookingBoardSummaryFromPb(s: PbBookingBoardSummary): BookingBoardSummary {
  return {
    arriving: Number(s.arriving),
    ready_to_check_in: Number(s.readyToCheckIn),
    in_house: Number(s.inHouse),
    guests_in_house: Number(s.guestsInHouse),
    departing: Number(s.departing),
    upcoming: Number(s.upcoming),
    normal_due: Number(s.normalDue),
    normal_due_amount: moneyToMajor(s.normalDueAmount) ?? 0,
    company_due: Number(s.companyDue),
    company_due_amount: moneyToMajor(s.companyDueAmount) ?? 0,
    company_outstanding_months: s.companyOutstandingMonths,
  };
}

export function bookingStatsFromPb(s: PbBookingStats): BookingStatsResponse {
  return {
    total: Number(s.total),
    checked_in: Number(s.checkedIn),
    confirmed: Number(s.confirmed),
    today_check_ins: Number(s.todayCheckIns),
    today_check_outs: Number(s.todayCheckOuts),
    pending: Number(s.pending),
    active: Number(s.active),
    total_revenue: s.totalRevenue,
    revenue_last_7_days: s.revenueLast7Days.map(p => ({
      date: gdateToString(p.date) ?? '',
      revenue: p.revenue,
    })),
  };
}

export function checkInAdvisoryFromPb(a: PbCheckInAdvisory): CheckInAdvisory {
  return {
    needs_attention: a.needsAttention,
    reason: a.reason ?? null,
    message: a.message ?? null,
    prior_total_bookings: Number(a.priorTotalBookings),
    prior_company_bookings: Number(a.priorCompanyBookings),
    suggested_company_id:
      a.suggestedCompany !== undefined ? nameId(a.suggestedCompany) : null,
    suggested_company_name: a.suggestedCompanyName ?? null,
  };
}

function timelineEntryFromPb(e: PbBookingTimelineEntry): BookingTimelineEntry {
  return {
    id: e.id,
    source: e.source,
    event_type: e.eventType,
    title: e.title,
    ...(e.description !== undefined ? { description: e.description } : {}),
    ...(e.statusFrom !== undefined ? { status_from: e.statusFrom } : {}),
    ...(e.statusTo !== undefined ? { status_to: e.statusTo } : {}),
    ...(e.amount !== undefined ? { amount: e.amount } : {}),
    ...(e.actor !== undefined ? { actor_id: nameId(e.actor) } : {}),
    actor_username: e.actorUsername ?? null,
    ...(e.metadata !== undefined
      ? { metadata: valueToJson(e.metadata) as Record<string, any> }
      : {}),
    created_at: tsToIso(e.createdAt) ?? '',
  };
}

const BOOKING_UPDATE_FIELDS = new Map<string, string>([
  ['room_id', 'room_id'],
  ['check_in_date', 'check_in_date'],
  ['check_out_date', 'check_out_date'],
  ['actual_check_out', 'actual_check_out'],
  ['total_amount', 'total_amount'],
  ['status', 'status'],
  ['payment_status', 'payment_status'],
  ['post_type', 'post_type'],
  ['rate_code', 'rate_code'],
  ['is_tourist', 'is_tourist'],
  ['tourism_tax_amount', 'tourism_tax_amount'],
  ['extra_bed_count', 'extra_bed_count'],
  ['extra_bed_charge', 'extra_bed_charge'],
  ['late_checkout_penalty', 'late_checkout_penalty'],
  ['payment_method', 'payment_method'],
  ['market_code', 'market_code'],
  ['discount_percentage', 'discount_percentage'],
  ['rate_override_weekday', 'rate_override_weekday'],
  ['rate_override_weekend', 'rate_override_weekend'],
  ['check_in_time', 'check_in_time'],
  ['check_out_time', 'check_out_time'],
  ['deposit_paid', 'deposit_paid'],
  ['deposit_amount', 'deposit_amount'],
  ['deposit_payment_method', 'deposit_payment_method'],
  ['company_id', 'company_id'],
  ['company_name', 'company_name'],
  ['clear_company', 'clear_company'],
  ['payment_note', 'payment_note'],
  ['remarks', 'remarks'],
  ['booking_remarks', 'remarks'],
  ['special_requests', 'special_requests'],
  ['source', 'source'],
  ['booking_channel_id', 'booking_channel_id'],
  ['ota_reference', 'ota_reference'],
  ['room_rate_override', 'room_rate_override'],
  ['daily_rates', 'daily_rates'],
  ['cleaning_preference', 'cleaning_preference'],
]);

function bookingUpdatePatchToPb(u: BookingUpdateRequest): {
  patch: PbBookingUpdatePatch;
  paths: string[];
} {
  const paths: string[] = [];
  for (const [k, v] of Object.entries(u)) {
    const mapped = BOOKING_UPDATE_FIELDS.get(k);
    if (mapped && v !== undefined) {
      paths.push(mapped);
    }
  }
  const actualCheckOut = (u as BookingUpdateRequest & { actual_check_out?: string })
    .actual_check_out;
  const totalAmount = (u as BookingUpdateRequest & { total_amount?: number }).total_amount;
  const bookingRemarks = u.booking_remarks;
  const patch: PbBookingUpdatePatch = {
    $typeName: 'hotel.bookings.v1.BookingUpdatePatch',
    room: u.room_id ? roomName(u.room_id) : undefined,
    checkInDate: u.check_in_date,
    checkOutDate: u.check_out_date,
    actualCheckOut,
    totalAmount: majorToMoney(totalAmount),
    status: u.status,
    paymentStatus: u.payment_status,
    postType: u.post_type,
    rateCode: u.rate_code,
    isTourist: u.is_tourist,
    tourismTaxAmount: majorToMoney(u.tourism_tax_amount),
    lateCheckoutPenalty: majorToMoney(u.late_checkout_penalty),
    paymentMethod: u.payment_method,
    marketCode: u.market_code,
    discountPercentage: numberToDecimal(u.discount_percentage),
    rateOverrideWeekday: majorToMoney(u.rate_override_weekday),
    rateOverrideWeekend: majorToMoney(u.rate_override_weekend),
    checkInTime: u.check_in_time,
    checkOutTime: u.check_out_time,
    depositPaid: u.deposit_paid,
    depositAmount: majorToMoney(u.deposit_amount),
    depositPaymentMethod: u.deposit_payment_method,
    company: u.company_id !== undefined ? companyName(u.company_id) : undefined,
    companyName: u.company_name,
    clearCompany: u.clear_company,
    paymentNote: u.payment_note,
    remarks: u.remarks ?? bookingRemarks,
    specialRequests: u.special_requests,
    source: u.source,
    bookingChannel:
      u.booking_channel_id !== undefined && u.booking_channel_id !== null
        ? bookingChannelName(u.booking_channel_id)
        : undefined,
    otaReference: u.ota_reference ?? undefined,
    roomRateOverride: majorToMoney(u.room_rate_override),
    extraBedCount: u.extra_bed_count,
    extraBedCharge: majorToMoney(u.extra_bed_charge),
    dailyRates: jsonToValue(u.daily_rates),
    cleaningPreference: u.cleaning_preference ?? undefined,
  };
  return { patch, paths };
}

// ---------------------------------------------------------------------------
// RPCs
// ---------------------------------------------------------------------------

export async function getBookingsPage(params: {
  page?: number;
  page_size?: number;
  search?: string;
  status?: string;
  room_number?: string;
  payment_method?: string;
  online_channel?: string;
  company_billed?: boolean;
  date_search?: string;
  check_in_from?: string;
  check_in_to?: string;
  include_in_house?: boolean;
  month_search?: string;
  view?: BookingBoardView;
  sort_by?: string;
  sort_order?: string;
} = {}): Promise<{ data: BookingWithDetails[]; total: number; page: number; page_size: number }> {
  try {
    const res = await withRetry(
      () =>
        bookingClient().listBookings({
          page: BigInt(params.page ?? 1),
          pageSize: BigInt(params.page_size ?? 50),
          search: params.search,
          status: params.status && params.status !== 'all' ? params.status : undefined,
          roomNumber: params.room_number,
          paymentMethod: params.payment_method,
          onlineChannel: params.online_channel,
          companyBilled: params.company_billed,
          dateSearch: stringToGdate(params.date_search),
          checkInFrom: stringToGdate(params.check_in_from),
          checkInTo: stringToGdate(params.check_in_to),
          includeInHouse: params.include_in_house,
          monthSearch: stringToGdate(params.month_search),
          view: params.view && params.view !== 'all' ? params.view : undefined,
          sortBy: params.sort_by,
          sortOrder: params.sort_order,
        }),
      { maxAttempts: 3, initialDelay: 1000 },
    );
    return {
      data: res.bookings.map(bookingWithDetailsFromPb).map(b => enhanceBookingDetails(b)),
      total: Number(res.total),
      page: Number(res.page),
      page_size: Number(res.pageSize),
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getAllBookings(filters?: BookingListFilters): Promise<BookingWithDetails[]> {
  const pageSize = 500;
  const firstPage = await getBookingsPage({
    page: 1,
    page_size: pageSize,
    room_number: filters?.room_number,
    company_billed: filters?.company_billed,
    status: filters?.status,
    check_in_from: filters?.check_in_from,
    check_in_to: filters?.check_in_to,
    include_in_house: filters?.include_in_house,
  });
  const total = firstPage.total || firstPage.data.length;
  if (total <= pageSize) return firstPage.data;

  const totalPages = Math.ceil(total / pageSize);
  const remainingPages = await batchWithRetry(
    Array.from({ length: totalPages - 1 }, (_, i) => () =>
      getBookingsPage({
        page: i + 2,
        page_size: pageSize,
        room_number: filters?.room_number,
        company_billed: filters?.company_billed,
        status: filters?.status,
        check_in_from: filters?.check_in_from,
        check_in_to: filters?.check_in_to,
        include_in_house: filters?.include_in_house,
      }),
    ),
    { maxAttempts: 3, initialDelay: 1000, concurrency: 2 },
  );

  return remainingPages.reduce((acc, res) => acc.concat(res.data), firstPage.data);
}

export async function getBookingById(bookingId: string): Promise<BookingWithDetails> {
  try {
    const res = await bookingClient().getBooking({ name: bookingName(bookingId) });
    return enhanceBookingDetails(bookingWithDetailsFromPb(res.booking!));
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getBookingTimeline(
  bookingId: string | number,
): Promise<BookingTimelineEntry[]> {
  try {
    const res = await bookingClient().listBookingTimeline({ name: bookingName(bookingId) });
    return res.entries.map(timelineEntryFromPb);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getBookingBoardSummary(): Promise<BookingBoardSummary> {
  try {
    const res = await bookingClient().getBookingBoardSummary({});
    return bookingBoardSummaryFromPb(res.summary!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getBookingStats(): Promise<BookingStatsResponse> {
  try {
    const res = await withRetry(
      () => bookingClient().getBookingStats({}),
      { maxAttempts: 3, initialDelay: 1000 },
    );
    return bookingStatsFromPb(res.stats!);
  } catch {
    return {
      total: 0,
      checked_in: 0,
      confirmed: 0,
      today_check_ins: 0,
      today_check_outs: 0,
      pending: 0,
      active: 0,
      total_revenue: 0,
      revenue_last_7_days: [],
    };
  }
}

export async function getNewReservations(): Promise<NewReservationsResponse> {
  try {
    const res = await bookingClient().listNewReservations({});
    return {
      visible_from: res.visibleFrom,
      reservations: res.reservations.map(r => ({
        id: nameId(r.booking),
        booking_number: r.bookingNumber ?? null,
        guest_name: r.guestName,
        room_number: r.roomNumber,
        check_in_date: gdateToString(r.checkInDate) ?? '',
        check_out_date: gdateToString(r.checkOutDate) ?? '',
        status: r.status,
      })),
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getCheckInAdvisory(bookingId: string): Promise<CheckInAdvisory> {
  try {
    const res = await bookingClient().getCheckInAdvisory({ name: bookingName(bookingId) });
    return checkInAdvisoryFromPb(res.advisory!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getGuestCheckInAdvisory(
  guestId: number | string,
): Promise<CheckInAdvisory> {
  try {
    const res = await bookingClient().getGuestCheckInAdvisory({ guest: guestName(guestId) });
    return checkInAdvisoryFromPb(res.advisory!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function createBooking(bookingData: BookingCreateRequest): Promise<Booking> {
  try {
    const res = await bookingClient().createBooking({
      input: {
        $typeName: 'hotel.bookings.v1.BookingCreateInput',
        guest: guestName(bookingData.guest_id),
        room: roomName(parseInt(bookingData.room_id, 10)),
        checkInDate: bookingData.check_in_date,
        checkOutDate: bookingData.check_out_date,
        postType: bookingData.post_type,
        rateCode: bookingData.rate_code,
        bookingRemarks: bookingData.booking_remarks,
        isTourist: bookingData.is_tourist,
        tourismTaxAmount: majorToMoney(bookingData.tourism_tax_amount),
        extraBedCount: bookingData.extra_bed_count,
        extraBedCharge: majorToMoney(bookingData.extra_bed_charge),
        paymentMethod: bookingData.payment_method,
        paymentStatus: bookingData.payment_status,
        amountPaid: majorToMoney(bookingData.amount_paid),
        source: bookingData.source,
        bookingChannel:
          bookingData.booking_channel_id !== undefined && bookingData.booking_channel_id !== null
            ? bookingChannelName(bookingData.booking_channel_id)
            : undefined,
        otaReference: bookingData.ota_reference ?? undefined,
        bookingNumber: bookingData.booking_number,
        depositPaid: bookingData.deposit_paid,
        depositAmount: majorToMoney(bookingData.deposit_amount),
        depositPaymentMethod: bookingData.deposit_payment_method,
        roomRateOverride: majorToMoney(bookingData.room_rate_override),
        specialRequests: bookingData.special_requests,
        dailyRates: jsonToValue(bookingData.daily_rates),
        cleaningPreference: bookingData.cleaning_preference ?? undefined,
        company: bookingData.company_id !== undefined ? companyName(bookingData.company_id) : undefined,
        companyName: bookingData.company_name,
      },
      requestId: '',
    });
    return bookingFromPb(res.booking!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function updateBooking(
  bookingId: string,
  updateData: BookingUpdateRequest,
): Promise<Booking> {
  try {
    const { patch, paths } = bookingUpdatePatchToPb(updateData);
    const res = await bookingClient().updateBooking({
      name: bookingName(bookingId),
      patch,
      updateMask: { paths },
      requestId: '',
    });
    return bookingFromPb(res.booking!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function checkInGuest(
  bookingId: string,
  checkinData?: CheckInRequest,
): Promise<Booking> {
  try {
    const guestPaths = checkinData?.guest_update
      ? Object.entries(checkinData.guest_update)
          .filter(([k, v]) => v !== undefined && GUEST_UPDATE_FIELDS.has(k))
          .map(([k]) => k)
      : [];
    const bookingPatch = checkinData?.booking_update
      ? bookingUpdatePatchToPb(checkinData.booking_update)
      : undefined;
    const res = await bookingClient().checkInBooking({
      name: bookingName(bookingId),
      guestUpdate: checkinData?.guest_update ? guestToPb(checkinData.guest_update) : undefined,
      guestUpdateMask: guestPaths.length ? { paths: guestPaths } : undefined,
      bookingUpdate: bookingPatch?.patch,
      bookingUpdateMask: bookingPatch ? { paths: bookingPatch.paths } : undefined,
      paymentRecord: checkinData?.payment_record
        ? {
            $typeName: 'hotel.bookings.v1.CheckInPaymentRecord',
            amount: majorToMoney(checkinData.payment_record.amount),
            paymentMethod: checkinData.payment_record.payment_method,
            paymentType: checkinData.payment_record.payment_type,
            notes: checkinData.payment_record.notes,
          }
        : undefined,
      requestId: '',
    });
    return bookingFromPb(res.booking!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function voidBooking(
  cancellationData: BookingCancellationRequest,
): Promise<BookingVoidResponse> {
  try {
    const res = await bookingClient().voidBooking({
      name: bookingName(cancellationData.booking_id),
      reason: cancellationData.reason,
      requestId: '',
    });
    return {
      message: res.message,
      booking_id: nameId(res.booking),
      complimentary_nights_credited: res.complimentaryNightsCredited,
      affected_night_audit_dates: res.affectedNightAuditDates
        .map(d => gdateToString(d) ?? '')
        .filter(Boolean),
      night_audit_rerun_required: res.nightAuditRerunRequired,
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function releaseBooking(
  bookingId: string | number,
  reason: string,
): Promise<BookingReleaseResponse> {
  try {
    const res = await bookingClient().releaseBooking({
      name: bookingName(bookingId),
      reason,
      requestId: '',
    });
    return {
      message: res.message,
      booking_id: nameId(res.booking),
      reason: res.reason,
      complimentary_nights_restored: res.complimentaryNightsRestored,
      affected_night_audit_dates: res.affectedNightAuditDates
        .map(d => gdateToString(d) ?? '')
        .filter(Boolean),
      night_audit_rerun_required: res.nightAuditRerunRequired,
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function reactivateBooking(bookingId: string): Promise<Booking> {
  try {
    const res = await bookingClient().reactivateBooking({
      name: bookingName(bookingId),
      requestId: '',
    });
    return bookingFromPb(res.booking!);
  } catch (error) {
    if (error instanceof APIError) throw error;
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}
