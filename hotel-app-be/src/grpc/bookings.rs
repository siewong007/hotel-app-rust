//! `BookingService` gRPC adapter.
//!
//! Translates protobuf requests into the exact domain models/handlers used
//! by `modules::bookings::routes`, preserving permissions, validation, audit
//! logging, night-audit guards, and `"bookings"` + availability broadcasts.

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use rust_decimal::prelude::ToPrimitive;
use tonic::{Request, Response, Status};

use crate::core::db::DbPool;
use crate::core::middleware::check_permission;
use crate::models::{
    AutoCheckinResponse, Booking, BookingBoardSummary, BookingInput, BookingPaginationParams,
    BookingStats, BookingTimelineEntry, BookingUpdateInput, BookingWithDetails,
    CheckInPaymentRecord, CheckInRequest,
};
use crate::modules::bookings::{
    self as bookings_mod, CheckInAdvisory, NewReservationsResponse, auto_checkin,
    handlers as booking_handlers, service as booking_svc,
};
use crate::modules::guest_booking::availability::{AvailabilityEvent, AvailabilityHub};
use crate::modules::realtime::hub::DataChangeHub;

use super::auth::authenticate;
use super::convert as c;
use super::error::to_status;
use super::guests::ekyc_pb;
use super::idempotency::IdempotencyCache;
use super::pb::hotel::bookings::v1 as pb;
use super::pb::hotel::bookings::v1::booking_service_server::BookingService;

const BOOKINGS_READ: &str = "bookings:read";
const BOOKINGS_CREATE: &str = "bookings:create";
const BOOKINGS_UPDATE: &str = "bookings:update";

fn booking_pb(b: &Booking, default_cur: &str) -> pb::Booking {
    let cur = b.currency.as_deref().unwrap_or(default_cur);
    pb::Booking {
        name: c::booking_name(b.id),
        booking_number: b.booking_number.clone(),
        guest: c::guest_name(b.guest_id),
        room: c::room_name(b.room_id),
        check_in_date: Some(c::date(&b.check_in_date)),
        check_out_date: Some(c::date(&b.check_out_date)),
        room_rate: Some(c::money(&b.room_rate, cur)),
        subtotal: Some(c::money(&b.subtotal, cur)),
        tax_amount: c::opt_money(b.tax_amount.as_ref(), cur),
        discount_amount: c::opt_money(b.discount_amount.as_ref(), cur),
        total_amount: Some(c::money(&b.total_amount, cur)),
        currency: b.currency.clone(),
        status: b.status.clone(),
        payment_status: b.payment_status.clone(),
        payment_method: b.payment_method.clone(),
        adults: b.adults,
        children: b.children,
        special_requests: b.special_requests.clone(),
        remarks: b.remarks.clone(),
        source: b.source.clone(),
        booking_channel: b.booking_channel_id.map(c::booking_channel_name),
        ota_reference: b.ota_reference.clone(),
        market_code: b.market_code.clone(),
        discount_percentage: b.discount_percentage.as_ref().map(c::decimal),
        rate_override_weekday: c::opt_money(b.rate_override_weekday.as_ref(), cur),
        rate_override_weekend: c::opt_money(b.rate_override_weekend.as_ref(), cur),
        pre_checkin_completed: b.pre_checkin_completed,
        pre_checkin_completed_at: c::opt_ts(&b.pre_checkin_completed_at),
        created_by: b.created_by.map(c::user_name),
        is_complimentary: b.is_complimentary,
        complimentary_reason: b.complimentary_reason.clone(),
        complimentary_start_date: c::opt_date(&b.complimentary_start_date),
        complimentary_end_date: c::opt_date(&b.complimentary_end_date),
        original_total_amount: c::opt_money(b.original_total_amount.as_ref(), cur),
        complimentary_nights: b.complimentary_nights,
        deposit_paid: b.deposit_paid,
        deposit_amount: c::opt_money(b.deposit_amount.as_ref(), cur),
        deposit_paid_at: c::opt_ts(&b.deposit_paid_at),
        company: b.company_id.map(c::company_name),
        company_name: b.company_name.clone(),
        payment_note: b.payment_note.clone(),
        daily_rates: b.daily_rates.as_ref().map(c::json_to_value),
        cleaning_preference: b.cleaning_preference,
        smoking_preference: b.smoking_preference.clone(),
        rate_plan: b.rate_plan_id.map(c::rate_plan_name),
        commission_amount: c::opt_money(b.commission_amount.as_ref(), cur),
        net_revenue: c::opt_money(b.net_revenue.as_ref(), cur),
        channel_pricing_snapshot: b.channel_pricing_snapshot.as_ref().map(c::json_to_value),
        created_at: Some(c::ts(&b.created_at)),
        updated_at: Some(c::ts(&b.updated_at)),
    }
}

fn booking_details_pb(b: &BookingWithDetails, cur: &str) -> pb::BookingWithDetails {
    let (settlement_methods, has_settlement) = match &b.booking_channel_settlement_methods {
        Some(v) => (v.clone(), true),
        None => (Vec::new(), false),
    };
    pb::BookingWithDetails {
        name: c::booking_name(b.id),
        booking_number: b.booking_number.clone(),
        folio_number: b.folio_number.clone(),
        guest: c::guest_name(b.guest_id),
        guest_name: b.guest_name.clone(),
        guest_email: b.guest_email.clone(),
        guest_type: b.guest_type.clone(),
        guest_tourism_type: b.guest_tourism_type.clone(),
        room: c::room_name(b.room_id),
        room_number: b.room_number.clone(),
        room_type: b.room_type.clone(),
        room_type_code: b.room_type_code.clone(),
        check_in_date: Some(c::date(&b.check_in_date)),
        check_out_date: Some(c::date(&b.check_out_date)),
        adults: b.adults,
        children: b.children,
        price_per_night: Some(c::money(&b.room_rate, cur)),
        discount_amount: c::opt_money(b.discount_amount.as_ref(), cur),
        total_amount: Some(c::money(&b.total_amount, cur)),
        status: b.status.clone(),
        payment_status: b.payment_status.clone(),
        payment_method: b.payment_method.clone(),
        source: b.source.clone(),
        booking_channel: b.booking_channel_id.map(c::booking_channel_name),
        booking_channel_name: b.booking_channel_name.clone(),
        booking_channel_type: b.booking_channel_type.clone(),
        booking_channel_settlement_methods: settlement_methods,
        has_booking_channel_settlement_methods: has_settlement,
        channel_payout_recorded: b.channel_payout_recorded,
        ota_reference: b.ota_reference.clone(),
        remarks: b.remarks.clone(),
        special_requests: b.special_requests.clone(),
        is_complimentary: b.is_complimentary,
        complimentary_reason: b.complimentary_reason.clone(),
        complimentary_start_date: c::opt_date(&b.complimentary_start_date),
        complimentary_end_date: c::opt_date(&b.complimentary_end_date),
        original_total_amount: c::opt_money(b.original_total_amount.as_ref(), cur),
        complimentary_nights: b.complimentary_nights,
        deposit_paid: b.deposit_paid,
        deposit_amount: c::opt_money(b.deposit_amount.as_ref(), cur),
        room_card_deposit: c::opt_money(b.room_card_deposit.as_ref(), cur),
        total_paid: c::opt_money(b.total_paid.as_ref(), cur),
        total_refunded: c::opt_money(b.total_refunded.as_ref(), cur),
        balance_due: c::opt_money(b.balance_due.as_ref(), cur),
        deposit_refunded: b.deposit_refunded,
        company: b.company_id.map(c::company_name),
        company_name: b.company_name.clone(),
        payment_note: b.payment_note.clone(),
        created_at: Some(c::ts(&b.created_at)),
        is_posted: b.is_posted,
        posted_date: c::opt_date(&b.posted_date),
        is_tourist: b.is_tourist,
        tourism_tax_amount: c::opt_money(b.tourism_tax_amount.as_ref(), cur),
        extra_bed_count: b.extra_bed_count,
        extra_bed_charge: c::opt_money(b.extra_bed_charge.as_ref(), cur),
        rate_override_weekday: c::opt_money(b.rate_override_weekday.as_ref(), cur),
        rate_override_weekend: c::opt_money(b.rate_override_weekend.as_ref(), cur),
        actual_check_out: c::opt_ts(&b.actual_check_out),
        daily_rates: b.daily_rates.as_ref().map(c::json_to_value),
        invoice_number: b.invoice_number.clone(),
        cleaning_preference: b.cleaning_preference,
        smoking_preference: b.smoking_preference.clone(),
        room_is_smoking: b.room_is_smoking,
        created_by_name: b.created_by_name.clone(),
        group_number: b.group_number.clone(),
        ekyc_summary: Some(ekyc_pb(&b.ekyc_summary)),
    }
}

fn board_summary_pb(s: &BookingBoardSummary, cur: &str) -> pb::BookingBoardSummary {
    pb::BookingBoardSummary {
        arriving: s.arriving,
        ready_to_check_in: s.ready_to_check_in,
        in_house: s.in_house,
        guests_in_house: s.guests_in_house,
        departing: s.departing,
        upcoming: s.upcoming,
        normal_due: s.normal_due,
        normal_due_amount: Some(c::money(&s.normal_due_amount, cur)),
        company_due: s.company_due,
        company_due_amount: Some(c::money(&s.company_due_amount, cur)),
        company_outstanding_months: s.company_outstanding_months,
    }
}

fn stats_pb(s: &BookingStats) -> pb::BookingStats {
    pb::BookingStats {
        total: s.total,
        checked_in: s.checked_in,
        confirmed: s.confirmed,
        today_check_ins: s.today_check_ins,
        today_check_outs: s.today_check_outs,
        pending: s.pending,
        active: s.active,
        total_revenue: s.total_revenue,
        revenue_last_7_days: s
            .revenue_last_7_days
            .iter()
            .map(|p| pb::BookingRevenuePoint {
                date: Some(c::date(&p.date)),
                revenue: p.revenue,
            })
            .collect(),
    }
}

fn new_reservations_pb(r: &NewReservationsResponse) -> pb::ListNewReservationsResponse {
    pb::ListNewReservationsResponse {
        visible_from: r.visible_from.clone(),
        reservations: r
            .reservations
            .iter()
            .map(|item| pb::NewReservationItem {
                booking: c::booking_name(item.id),
                booking_number: item.booking_number.clone(),
                guest_name: item.guest_name.clone(),
                room_number: item.room_number.clone(),
                check_in_date: Some(c::date(&item.check_in_date)),
                check_out_date: Some(c::date(&item.check_out_date)),
                status: item.status.clone(),
            })
            .collect(),
    }
}

fn timeline_entry_pb(e: &BookingTimelineEntry) -> pb::BookingTimelineEntry {
    pb::BookingTimelineEntry {
        id: e.id.clone(),
        source: e.source.clone(),
        event_type: e.event_type.clone(),
        title: e.title.clone(),
        description: e.description.clone(),
        status_from: e.status_from.clone(),
        status_to: e.status_to.clone(),
        amount: e.amount.clone(),
        actor: e.actor_id.map(c::user_name),
        actor_username: e.actor_username.clone(),
        metadata: e.metadata.as_ref().map(c::json_to_value),
        created_at: Some(c::ts(&e.created_at)),
    }
}

fn advisory_pb(a: &CheckInAdvisory) -> pb::CheckInAdvisory {
    pb::CheckInAdvisory {
        needs_attention: a.needs_attention,
        reason: a.reason.clone(),
        message: a.message.clone(),
        prior_total_bookings: a.prior_total_bookings,
        prior_company_bookings: a.prior_company_bookings,
        suggested_company: a.suggested_company_id.map(c::company_name),
        suggested_company_name: a.suggested_company_name.clone(),
    }
}

fn auto_checkin_pb(r: &AutoCheckinResponse) -> pb::AutoCheckInResult {
    pb::AutoCheckInResult {
        success: r.success,
        booking: c::booking_name(r.booking_id),
        room_number: r.room_number.clone(),
        digital_key_sent: r.digital_key_sent,
        checked_in_at: Some(c::ts(&r.checked_in_at)),
        ekyc_summary: Some(ekyc_pb(&r.ekyc_summary)),
        message: r.message.clone(),
    }
}

fn booking_update_from_mask(
    p: &pb::BookingUpdatePatch,
    mask: Option<&prost_types::FieldMask>,
    expected_currency: &str,
) -> Result<BookingUpdateInput, Status> {
    let paths = c::require_update_mask(mask, "update_mask")?;
    let mut input = BookingUpdateInput::default();
    for path in paths {
        match path.as_str() {
            "room" | "room_id" => {
                input.room_id = p
                    .room
                    .as_deref()
                    .map(|n| c::require_name(n, "rooms").map(|id| id.to_string()))
                    .transpose()?;
            }
            "check_in_date" => input.check_in_date = p.check_in_date.clone(),
            "check_out_date" => input.check_out_date = p.check_out_date.clone(),
            "actual_check_out" => input.actual_check_out = p.actual_check_out.clone(),
            "total_amount" => {
                input.total_amount =
                    c::money_to_f64_checked(p.total_amount.as_ref(), expected_currency)?
            }
            "status" => input.status = p.status.clone(),
            "payment_status" => input.payment_status = p.payment_status.clone(),
            "post_type" => input.post_type = p.post_type.clone(),
            "rate_code" => input.rate_code = p.rate_code.clone(),
            "is_tourist" => input.is_tourist = p.is_tourist,
            "tourism_tax_amount" => {
                input.tourism_tax_amount =
                    c::money_to_f64_checked(p.tourism_tax_amount.as_ref(), expected_currency)?
            }
            "extra_bed_count" => input.extra_bed_count = p.extra_bed_count,
            "extra_bed_charge" => {
                input.extra_bed_charge =
                    c::money_to_f64_checked(p.extra_bed_charge.as_ref(), expected_currency)?
            }
            "late_checkout_penalty" => {
                input.late_checkout_penalty =
                    c::money_to_f64_checked(p.late_checkout_penalty.as_ref(), expected_currency)?
            }
            "payment_method" => input.payment_method = p.payment_method.clone(),
            "market_code" => input.market_code = p.market_code.clone(),
            "discount_percentage" => {
                input.discount_percentage =
                    c::decimal_from_pb(p.discount_percentage.as_ref())?.and_then(|d| d.to_f64());
            }
            "rate_override_weekday" => {
                input.rate_override_weekday =
                    c::money_to_f64_checked(p.rate_override_weekday.as_ref(), expected_currency)?
            }
            "rate_override_weekend" => {
                input.rate_override_weekend =
                    c::money_to_f64_checked(p.rate_override_weekend.as_ref(), expected_currency)?
            }
            "check_in_time" => input.check_in_time = p.check_in_time.clone(),
            "check_out_time" => input.check_out_time = p.check_out_time.clone(),
            "deposit_paid" => input.deposit_paid = p.deposit_paid,
            "deposit_amount" => {
                input.deposit_amount =
                    c::money_to_f64_checked(p.deposit_amount.as_ref(), expected_currency)?
            }
            "deposit_payment_method" => {
                input.deposit_payment_method = p.deposit_payment_method.clone()
            }
            "company" | "company_id" => {
                input.company_id = p
                    .company
                    .as_deref()
                    .map(|n| c::parse_name(n, "companies"))
                    .transpose()?
                    .flatten();
            }
            "company_name" => input.company_name = p.company_name.clone(),
            "clear_company" => input.clear_company = p.clear_company,
            "payment_note" => input.payment_note = p.payment_note.clone(),
            "remarks" => input.remarks = p.remarks.clone(),
            "special_requests" => input.special_requests = p.special_requests.clone(),
            "source" => input.source = p.source.clone(),
            "booking_channel" | "booking_channel_id" => {
                input.booking_channel_id = p
                    .booking_channel
                    .as_deref()
                    .map(|n| c::parse_name(n, "bookingChannels"))
                    .transpose()?
                    .flatten();
            }
            "rate_plan" | "rate_plan_id" => {
                input.rate_plan_id = p
                    .rate_plan
                    .as_deref()
                    .map(|n| c::parse_name(n, "ratePlans"))
                    .transpose()?
                    .flatten();
            }
            "commission_type_override" => {
                input.commission_type_override = p.commission_type_override.clone()
            }
            "commission_value_override" => {
                input.commission_value_override =
                    c::decimal_from_pb(p.commission_value_override.as_ref())?
                        .and_then(|d| d.to_f64());
            }
            "commission_scope_override" => {
                input.commission_scope_override = p.commission_scope_override.clone()
            }
            "ota_reference" => input.ota_reference = p.ota_reference.clone(),
            "room_rate_override" => {
                input.room_rate_override = c::money_to_f64(p.room_rate_override.as_ref())
            }
            "daily_rates" => input.daily_rates = p.daily_rates.as_ref().map(c::value_to_json),
            "cleaning_preference" => input.cleaning_preference = p.cleaning_preference,
            other => {
                return Err(Status::invalid_argument(format!(
                    "update_mask contains unsupported field '{other}'"
                )));
            }
        }
    }
    Ok(input)
}

fn extract_audit_dates(val: &serde_json::Value) -> Vec<super::pb::google::r#type::Date> {
    val.get("affected_night_audit_dates")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| c::parse_ymd_date(item.as_str()))
                .collect()
        })
        .unwrap_or_default()
}

pub struct BookingGrpc {
    pool: DbPool,
    idem: IdempotencyCache,
    data_change_hub: Option<DataChangeHub>,
    availability_hub: Option<AvailabilityHub>,
}

impl BookingGrpc {
    pub fn new(pool: DbPool) -> Self {
        let idem = IdempotencyCache::with_pool(pool.clone());
        Self {
            pool,
            idem,
            data_change_hub: None,
            availability_hub: None,
        }
    }

    pub fn with_hubs(
        pool: DbPool,
        data_change_hub: DataChangeHub,
        availability_hub: AvailabilityHub,
    ) -> Self {
        let idem = IdempotencyCache::with_pool(pool.clone());
        Self {
            pool,
            idem,
            data_change_hub: Some(data_change_hub),
            availability_hub: Some(availability_hub),
        }
    }

    fn publish_change(&self) {
        if let Some(ref hub) = self.data_change_hub {
            hub.publish_data_changed("bookings");
        }
        if let Some(ref hub) = self.availability_hub {
            hub.publish(AvailabilityEvent::room_inventory_changed());
        }
    }

    async fn currency(&self) -> Result<String, Status> {
        crate::modules::settings::service::get_setting_value(&self.pool, "currency")
            .await
            .map_err(to_status)
    }
}

#[tonic::async_trait]
impl BookingService for BookingGrpc {
    async fn list_bookings(
        &self,
        request: Request<pb::ListBookingsRequest>,
    ) -> Result<Response<pb::ListBookingsResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_READ)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        let params = BookingPaginationParams {
            page: req.page,
            page_size: req.page_size,
            search: req.search,
            status: req.status,
            room_number: req.room_number,
            payment_method: req.payment_method,
            online_channel: req.online_channel,
            company_billed: req.company_billed,
            date_search: c::date_from_pb(req.date_search.as_ref())?,
            check_in_from: c::date_from_pb(req.check_in_from.as_ref())?,
            check_in_to: c::date_from_pb(req.check_in_to.as_ref())?,
            include_in_house: req.include_in_house,
            month_search: c::date_from_pb(req.month_search.as_ref())?,
            view: req.view,
            sort_by: req.sort_by,
            sort_order: req.sort_order,
            sort: None,
        };
        let Json(res) =
            booking_handlers::get_bookings_handler(State(self.pool.clone()), Query(params))
                .await
                .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::ListBookingsResponse {
            bookings: res
                .data
                .iter()
                .map(|b| booking_details_pb(b, &cur))
                .collect(),
            total: res.total,
            page: res.page,
            page_size: res.page_size,
        }))
    }

    async fn get_booking(
        &self,
        request: Request<pb::GetBookingRequest>,
    ) -> Result<Response<pb::GetBookingResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_READ)
            .await
            .map_err(to_status)?;
        let booking_id = c::require_name(&request.into_inner().name, "bookings")?;
        let Json(booking) = booking_handlers::get_booking_handler(
            State(self.pool.clone()),
            Extension(auth.user_id),
            Path(booking_id),
        )
        .await
        .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::GetBookingResponse {
            booking: Some(booking_details_pb(&booking, &cur)),
        }))
    }

    async fn get_booking_board_summary(
        &self,
        request: Request<pb::GetBookingBoardSummaryRequest>,
    ) -> Result<Response<pb::GetBookingBoardSummaryResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_READ)
            .await
            .map_err(to_status)?;
        let Json(summary_row) =
            booking_handlers::get_booking_board_summary_handler(State(self.pool.clone()))
                .await
                .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::GetBookingBoardSummaryResponse {
            summary: Some(board_summary_pb(&summary_row, &cur)),
        }))
    }

    async fn get_booking_stats(
        &self,
        request: Request<pb::GetBookingStatsRequest>,
    ) -> Result<Response<pb::GetBookingStatsResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_READ)
            .await
            .map_err(to_status)?;
        let Json(stats) = booking_handlers::get_booking_stats_handler(State(self.pool.clone()))
            .await
            .map_err(to_status)?;
        Ok(Response::new(pb::GetBookingStatsResponse {
            stats: Some(stats_pb(&stats)),
        }))
    }

    async fn list_new_reservations(
        &self,
        request: Request<pb::ListNewReservationsRequest>,
    ) -> Result<Response<pb::ListNewReservationsResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_READ)
            .await
            .map_err(to_status)?;
        let res = bookings_mod::list_new_reservations(&self.pool)
            .await
            .map_err(to_status)?;
        Ok(Response::new(new_reservations_pb(&res)))
    }

    async fn list_booking_timeline(
        &self,
        request: Request<pb::ListBookingTimelineRequest>,
    ) -> Result<Response<pb::ListBookingTimelineResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_READ)
            .await
            .map_err(to_status)?;
        let booking_id = c::require_name(&request.into_inner().name, "bookings")?;
        let Json(entries) = booking_handlers::get_booking_timeline_handler(
            State(self.pool.clone()),
            Extension(auth.user_id),
            Path(booking_id),
        )
        .await
        .map_err(to_status)?;
        Ok(Response::new(pb::ListBookingTimelineResponse {
            entries: entries.iter().map(timeline_entry_pb).collect(),
        }))
    }

    async fn get_check_in_advisory(
        &self,
        request: Request<pb::GetCheckInAdvisoryRequest>,
    ) -> Result<Response<pb::GetCheckInAdvisoryResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_READ)
            .await
            .map_err(to_status)?;
        let booking_id = c::require_name(&request.into_inner().name, "bookings")?;
        let advisory = bookings_mod::checkin_advisory(&self.pool, booking_id)
            .await
            .map_err(to_status)?;
        Ok(Response::new(pb::GetCheckInAdvisoryResponse {
            advisory: Some(advisory_pb(&advisory)),
        }))
    }

    async fn get_guest_check_in_advisory(
        &self,
        request: Request<pb::GetGuestCheckInAdvisoryRequest>,
    ) -> Result<Response<pb::GetGuestCheckInAdvisoryResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_READ)
            .await
            .map_err(to_status)?;
        let guest_id = c::require_name(&request.into_inner().guest, "guests")?;
        let advisory = bookings_mod::checkin_advisory_for_guest(&self.pool, guest_id)
            .await
            .map_err(to_status)?;
        Ok(Response::new(pb::GetGuestCheckInAdvisoryResponse {
            advisory: Some(advisory_pb(&advisory)),
        }))
    }

    async fn get_auto_check_in_eligibility(
        &self,
        request: Request<pb::GetAutoCheckInEligibilityRequest>,
    ) -> Result<Response<pb::GetAutoCheckInEligibilityResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_READ)
            .await
            .map_err(to_status)?;
        let booking_id = c::require_name(&request.into_inner().name, "bookings")?;
        let summary = auto_checkin::auto_checkin_eligibility(&self.pool, booking_id)
            .await
            .map_err(to_status)?;
        Ok(Response::new(pb::GetAutoCheckInEligibilityResponse {
            ekyc_summary: Some(ekyc_pb(&summary)),
        }))
    }

    async fn create_booking(
        &self,
        request: Request<pb::CreateBookingRequest>,
    ) -> Result<Response<pb::CreateBookingResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_CREATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "CreateBooking",
                &req.request_id,
                &req,
                || async {
                    let i = req.input.clone().unwrap_or_default();
                    let guest_id = c::require_name(&i.guest, "guests")?;
                    let room_id = c::require_name(&i.room, "rooms")?;
                    let booking_channel_id = i
                        .booking_channel
                        .as_deref()
                        .map(|n| c::parse_name(n, "bookingChannels"))
                        .transpose()?
                        .flatten();
                    let rate_plan_id = i
                        .rate_plan
                        .as_deref()
                        .map(|n| c::parse_name(n, "ratePlans"))
                        .transpose()?
                        .flatten();
                    let company_id = i
                        .company
                        .as_deref()
                        .map(|n| c::parse_name(n, "companies"))
                        .transpose()?
                        .flatten();
                    let commission_value_override =
                        c::decimal_from_pb(i.commission_value_override.as_ref())?
                            .and_then(|d| d.to_f64());

                    let cur = self.currency().await?;
                    let input = BookingInput {
                        guest_id,
                        room_id,
                        check_in_date: i.check_in_date,
                        check_out_date: i.check_out_date,
                        post_type: i.post_type,
                        rate_code: i.rate_code,
                        booking_remarks: i.booking_remarks,
                        is_tourist: i.is_tourist,
                        tourism_tax_amount: c::money_to_f64_checked(
                            i.tourism_tax_amount.as_ref(),
                            &cur,
                        )?,
                        extra_bed_count: i.extra_bed_count,
                        extra_bed_charge: c::money_to_f64_checked(
                            i.extra_bed_charge.as_ref(),
                            &cur,
                        )?,
                        late_checkout_penalty: c::money_to_f64_checked(
                            i.late_checkout_penalty.as_ref(),
                            &cur,
                        )?,
                        payment_method: i.payment_method,
                        payment_status: i.payment_status,
                        amount_paid: c::money_to_f64_checked(i.amount_paid.as_ref(), &cur)?,
                        source: i.source,
                        booking_channel_id,
                        rate_plan_id,
                        commission_type_override: i.commission_type_override,
                        commission_value_override,
                        commission_scope_override: i.commission_scope_override,
                        ota_reference: i.ota_reference,
                        booking_number: i.booking_number,
                        deposit_paid: i.deposit_paid,
                        deposit_amount: c::money_to_f64_checked(i.deposit_amount.as_ref(), &cur)?,
                        deposit_payment_method: i.deposit_payment_method,
                        room_rate_override: c::money_to_f64_checked(
                            i.room_rate_override.as_ref(),
                            &cur,
                        )?,
                        special_requests: i.special_requests,
                        daily_rates: i.daily_rates.as_ref().map(c::value_to_json),
                        cleaning_preference: i.cleaning_preference,
                        company_id,
                        company_name: i.company_name,
                    };
                    let Json(booking) = booking_handlers::create_booking_handler(
                        State(self.pool.clone()),
                        Extension(auth.user_id),
                        Json(input),
                    )
                    .await
                    .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::CreateBookingResponse {
                        booking: Some(booking_pb(&booking, &cur)),
                    }))
                },
            )
            .await
    }

    async fn update_booking(
        &self,
        request: Request<pb::UpdateBookingRequest>,
    ) -> Result<Response<pb::UpdateBookingResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_UPDATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "UpdateBooking",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.name, "bookings")?;
                    let cur = self.currency().await?;
                    let patch = req.patch.clone().unwrap_or_default();
                    let input = booking_update_from_mask(&patch, req.update_mask.as_ref(), &cur)?;
                    let Json(booking) = booking_handlers::update_booking_handler(
                        State(self.pool.clone()),
                        Extension(auth.user_id),
                        Path(booking_id),
                        Json(input),
                    )
                    .await
                    .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::UpdateBookingResponse {
                        booking: Some(booking_pb(&booking, &cur)),
                    }))
                },
            )
            .await
    }

    async fn check_in_booking(
        &self,
        request: Request<pb::CheckInBookingRequest>,
    ) -> Result<Response<pb::CheckInBookingResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_UPDATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "CheckInBooking",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.name, "bookings")?;
                    let cur = self.currency().await?;
                    let guest_update = req
                        .guest_update
                        .as_ref()
                        .map(|g| {
                            crate::grpc::guests::guest_update_from_mask(
                                g,
                                req.guest_update_mask.as_ref(),
                            )
                        })
                        .transpose()?;
                    let booking_update = req
                        .booking_update
                        .as_ref()
                        .map(|p| {
                            booking_update_from_mask(p, req.booking_update_mask.as_ref(), &cur)
                        })
                        .transpose()?;
                    let payment_record = req
                        .payment_record
                        .as_ref()
                        .map(|pr| {
                            c::require_non_empty(
                                &pr.payment_method,
                                "payment_record.payment_method",
                            )?;
                            Ok::<_, Status>(CheckInPaymentRecord {
                                amount: c::money_to_f64_checked(pr.amount.as_ref(), &cur)?
                                    .ok_or_else(|| {
                                        Status::invalid_argument(
                                            "payment_record.amount is required",
                                        )
                                    })?,
                                payment_method: pr.payment_method.clone(),
                                payment_type: pr.payment_type.clone(),
                                notes: pr.notes.clone(),
                            })
                        })
                        .transpose()?;
                    let checkin_req = if guest_update.is_none()
                        && booking_update.is_none()
                        && payment_record.is_none()
                    {
                        None
                    } else {
                        Some(CheckInRequest {
                            guest_update,
                            booking_update,
                            payment_record,
                        })
                    };
                    let booking = booking_svc::manual_checkin(
                        &self.pool,
                        auth.user_id,
                        booking_id,
                        checkin_req,
                    )
                    .await
                    .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::CheckInBookingResponse {
                        booking: Some(booking_pb(&booking, &cur)),
                    }))
                },
            )
            .await
    }

    async fn auto_check_in_booking(
        &self,
        request: Request<pb::AutoCheckInBookingRequest>,
    ) -> Result<Response<pb::AutoCheckInBookingResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_UPDATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "AutoCheckInBooking",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.name, "bookings")?;
                    let res =
                        auto_checkin::auto_checkin_for_staff(&self.pool, auth.user_id, booking_id)
                            .await
                            .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::AutoCheckInBookingResponse {
                        result: Some(auto_checkin_pb(&res)),
                    }))
                },
            )
            .await
    }

    async fn void_booking(
        &self,
        request: Request<pb::VoidBookingRequest>,
    ) -> Result<Response<pb::VoidBookingResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_UPDATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "VoidBooking",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.name, "bookings")?;
                    let res = booking_svc::void_booking(
                        &self.pool,
                        auth.user_id,
                        booking_id,
                        req.reason.clone(),
                    )
                    .await
                    .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::VoidBookingResponse {
                        message: res
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Booking voided successfully")
                            .to_string(),
                        booking: c::booking_name(booking_id),
                        complimentary_nights_credited: res
                            .get("complimentary_nights_credited")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0)
                            as i32,
                        ledger_entries_voided: res
                            .get("ledger_entries_voided")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0),
                        ledger_entries_with_payments: res
                            .get("ledger_entries_with_payments")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0),
                        affected_night_audit_dates: extract_audit_dates(&res),
                        night_audit_rerun_required: res
                            .get("night_audit_rerun_required")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                    }))
                },
            )
            .await
    }

    async fn release_booking(
        &self,
        request: Request<pb::ReleaseBookingRequest>,
    ) -> Result<Response<pb::ReleaseBookingResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_UPDATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "ReleaseBooking",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.name, "bookings")?;
                    let res = booking_svc::release_pending_payment_booking(
                        &self.pool,
                        auth.user_id,
                        booking_id,
                        &req.reason,
                    )
                    .await
                    .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::ReleaseBookingResponse {
                        message: res
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Room released. The booking is now voided.")
                            .to_string(),
                        booking: c::booking_name(booking_id),
                        reason: res
                            .get("reason")
                            .and_then(|v| v.as_str())
                            .unwrap_or(&req.reason)
                            .to_string(),
                        complimentary_nights_restored: res
                            .get("complimentary_nights_restored")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0)
                            as i32,
                        affected_night_audit_dates: extract_audit_dates(&res),
                        night_audit_rerun_required: res
                            .get("night_audit_rerun_required")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                    }))
                },
            )
            .await
    }

    async fn reactivate_booking(
        &self,
        request: Request<pb::ReactivateBookingRequest>,
    ) -> Result<Response<pb::ReactivateBookingResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, BOOKINGS_UPDATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "ReactivateBooking",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.name, "bookings")?;
                    let Json(booking) = booking_handlers::reactivate_booking_handler(
                        State(self.pool.clone()),
                        Extension(auth.user_id),
                        Path(booking_id),
                    )
                    .await
                    .map_err(to_status)?;
                    let cur = self.currency().await?;
                    self.publish_change();
                    Ok(Response::new(pb::ReactivateBookingResponse {
                        booking: Some(booking_pb(&booking, &cur)),
                    }))
                },
            )
            .await
    }
}
