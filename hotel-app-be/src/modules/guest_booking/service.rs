use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

use crate::modules::booking_channels::models::ChannelPricingRule;

use super::availability::{AvailabilityEvent, AvailabilityHub};
use super::models::{
    AnonymousBookingRequest, BookingInsert, BookingQuoteRequest, BookingSearchQuery,
    BulkOnlineInventoryOutcome, BulkUpdateOnlineInventoryRequest, CreateGuestBookingRequest,
    CustomPriceInput, GuestBookingConfirmation, GuestBookingOffer, GuestBookingQuote,
    GuestBookingVoucherOptions, NightlyRate, OnlineInventoryAffectedSpan,
    OnlineInventoryAllocation, OnlineInventoryCellUpdate, OnlineInventoryConflict,
    OnlineInventoryQuery, RoomTypeInventory, UpdateOnlineInventoryRequest, VoucherPricing,
};
use super::repository::{
    GuestBookingRepository as Repository, VoucherEligibilityQuery, VoucherRedemptionAllocation,
    VoucherRedemptionValues,
};
use super::validation::{
    ValidatedStay, smoking_preference_note, validate_anonymous_client_request_id,
    validate_anonymous_guest, validate_client_request_id, validate_complimentary_dates,
    validate_smoking_preference, validate_stay,
};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::tax_schedule_cache;
use crate::models::AuditEvent;
use crate::modules::communications::email_layout::{self, Cta, GuestEmail};
use crate::modules::communications::repository::{CommunicationsRepository, DeliveryValues};
use crate::modules::communications::service as communications_service;
use crate::modules::communications::validation::html_escape;
use crate::modules::consent::models::{ConsentDocument, ConsentSource};
use crate::modules::consent::service::{self as consent_service, ConsentContext, ConsentSubject};
use crate::modules::consent::validation as consent_validation;
use crate::modules::profile::service::completion_for_guest;
use crate::modules::promotions::pricing::{
    PromotionDiscount, PromotionPricing, calculate_promotion_pricing,
};
use crate::services::audit::AuditLog;
use crate::services::google_identity::ProfileCompletion;
use crate::utils::sanitization::Sanitizer;

pub(super) const PORTAL_SOURCE: &str = "website";

/// Minimum life of an anonymous booking's access token.
const ANONYMOUS_ACCESS_TOKEN_DAYS: i64 = 14;

/// How far before arrival `POST /guest-portal/verify` starts reissuing a token
/// (`verify_guest_booking` rejects anything earlier). Mirrored here so the two
/// windows can be made to meet.
const VERIFY_REISSUE_WINDOW_DAYS: i64 = 7;

/// When an anonymous booking's access token should lapse.
///
/// The booking is created unpaid, and an anonymous guest has no account to sign
/// in to — so their only routes to paying it are this token and, closer to
/// arrival, re-verifying with their booking number and email. Expiring the
/// token at a flat 14 days would strand a booking made further ahead than that:
/// the token would be gone and `verify` would not yet answer, leaving the guest
/// unable to pay their own reservation. Holding it until the verify window
/// opens makes the two periods meet with no gap.
/// Tourism tax billed to a foreign guest: `rate × billable nights`.
///
/// Matches the staff booking path (`canonical_tourism_tax_for_guest`): local
/// (and anything that is not `foreign`) is not charged, and a same-day stay
/// still bills one night. Room rates stay tax-inclusive; this is the extra
/// per-night levy stored on `bookings.tourism_tax_amount`.
#[cfg(test)]
fn tourism_tax_for_type(tourism_type: &str, nights: i64, rate: Decimal) -> Decimal {
    if !tourism_type.eq_ignore_ascii_case("foreign") {
        return Decimal::ZERO;
    }
    rate * Decimal::from(nights.max(1))
}

pub(super) fn is_foreign_tourist(tourism_type: &str) -> bool {
    tourism_type.eq_ignore_ascii_case("foreign")
}

pub(crate) fn anonymous_access_token_expiry(
    now: chrono::DateTime<chrono::Utc>,
    check_in: NaiveDate,
) -> chrono::DateTime<chrono::Utc> {
    let minimum = now + Duration::days(ANONYMOUS_ACCESS_TOKEN_DAYS);
    let verify_opens = check_in
        .and_hms_opt(0, 0, 0)
        .map(|naive| naive.and_utc() - Duration::days(VERIFY_REISSUE_WINDOW_DAYS));
    match verify_opens {
        Some(verify_opens) if verify_opens > minimum => verify_opens,
        _ => minimum,
    }
}

/// Expiry used when an anonymous create is retried with the same client
/// request id. Only valid while the original deadline is still in the future
/// (`None` if missing or expired, refusing replay of stale holds).
pub(super) fn replay_anonymous_access_token_expiry(
    now: chrono::DateTime<chrono::Utc>,
    _check_in: NaiveDate,
    stored_expiry: Option<chrono::DateTime<chrono::Utc>>,
) -> Option<chrono::DateTime<chrono::Utc>> {
    stored_expiry.filter(|expiry| *expiry > now)
}

async fn currency(pool: &DbPool) -> String {
    crate::modules::settings::service::hotel_currency(pool).await
}

fn base_rate_for_date(room_type: &RoomTypeInventory, date: NaiveDate) -> Decimal {
    use chrono::Datelike;
    match date.weekday() {
        chrono::Weekday::Sat | chrono::Weekday::Sun => {
            room_type.weekend_rate.unwrap_or(room_type.base_price)
        }
        _ => room_type.weekday_rate.unwrap_or(room_type.base_price),
    }
}

fn compute_nightly_rates(
    room_type: &RoomTypeInventory,
    stay: ValidatedStay,
    custom_prices: Option<&HashMap<NaiveDate, Decimal>>,
    channel_rules: &[ChannelPricingRule],
) -> Vec<NightlyRate> {
    let mut rates = Vec::new();
    let mut date = stay.check_in_date;
    while date < stay.check_out_date {
        // Public pricing is the room's sold rate only: an explicit
        // online-inventory custom price wins over every channel rule,
        // otherwise base/weekday/weekend → channel rule. Rate plans are a
        // staff-side tool and never auto-apply online; complimentary nights
        // are credit redemptions handled downstream.
        let (rate_plan_code, amount, rule_id) =
            if let Some(custom_price) = custom_prices.and_then(|prices| prices.get(&date)) {
                ("ONLINE_CUSTOM".to_string(), *custom_price, None)
            } else {
                let priced = crate::modules::booking_channels::pricing::price_night(
                    date,
                    base_rate_for_date(room_type, date),
                    channel_rules,
                    room_type.id,
                    None,
                );
                match priced.selling_price {
                    Some(sell) => (priced.rule_label, sell, priced.rule_id),
                    // A net-rate rule on the direct channel is meaningless — the
                    // PMS owns this channel's sell price — so the night falls back
                    // to the source rate instead of leaving the portal unpriced.
                    None => ("BASE".to_string(), priced.source_rate, None),
                }
            };
        rates.push(NightlyRate {
            date,
            rate_plan_code,
            amount,
            rule_id,
        });
        date += Duration::days(1);
    }
    rates
}

async fn nightly_rates(
    pool: &DbPool,
    room_type: &RoomTypeInventory,
    stay: ValidatedStay,
) -> Result<Vec<NightlyRate>, ApiError> {
    let custom_prices = Repository::online_custom_prices_for_stay(
        pool,
        room_type.id,
        stay.check_in_date,
        stay.check_out_date,
    )
    .await?;
    // The portal sells on the direct channel — its pricing rules apply here.
    // With no rules configured the resolver returns the source rate verbatim,
    // so the portal's prices are identical to before this feature existed.
    let channel_rules = match Repository::direct_booking_channel(pool).await? {
        Some(channel_id) if stay.check_out_date > stay.check_in_date => {
            crate::modules::booking_channels::repository::active_pricing_rules(
                pool,
                &[channel_id],
                stay.check_in_date,
                stay.check_out_date - Duration::days(1),
            )
            .await?
        }
        _ => Vec::new(),
    };
    Ok(compute_nightly_rates(
        room_type,
        stay,
        Some(&custom_prices),
        &channel_rules,
    ))
}

/// The complimentary-night credits in play for one quote.
#[derive(Debug, Clone, Default)]
struct ComplimentaryContext {
    /// Nights the guest chose to fund with credits (validated, sorted, unique).
    dates: Vec<NaiveDate>,
    /// Credits the guest holds for this room type right now.
    credits_available: i32,
}

/// What the comped nights are worth, at the rates actually quoted for them.
///
/// Nightly rates vary (weekday/weekend, rate plans, online custom prices), so a
/// credit is worth exactly the night it is spent on — never an average.
fn complimentary_discount(nightly_rates: &[NightlyRate], dates: &[NaiveDate]) -> Decimal {
    nightly_rates
        .iter()
        .filter(|rate| dates.contains(&rate.date))
        .fold(Decimal::ZERO, |total, rate| total + rate.amount)
        .round_dp(2)
}

/// Resolve and bounds-check the guest's complimentary-night selection.
async fn complimentary_context(
    pool: &DbPool,
    guest_id: Option<i64>,
    room_type_id: i64,
    stay: ValidatedStay,
    requested_dates: Option<&[String]>,
) -> Result<ComplimentaryContext, ApiError> {
    // An anonymous booker holds no account, so there are no credits to spend.
    // Reject an explicit selection rather than silently pricing it at zero
    // discount: the caller asked for money off it is not entitled to.
    let Some(guest_id) = guest_id else {
        if requested_dates.is_some_and(|dates| !dates.is_empty()) {
            return Err(ApiError::BadRequest(
                "Complimentary nights require a signed-in account.".to_string(),
            ));
        }
        return Ok(ComplimentaryContext::default());
    };
    let credits_available =
        Repository::complimentary_credits_available(pool, guest_id, room_type_id).await?;
    let dates = validate_complimentary_dates(requested_dates, stay)?;
    if dates.len() as i32 > credits_available {
        return Err(ApiError::BadRequest(format!(
            "You have {credits_available} complimentary night(s) for this room type but selected {}",
            dates.len()
        )));
    }
    Ok(ComplimentaryContext {
        dates,
        credits_available,
    })
}

/// What the guest owes once credits and any voucher are applied.
///
/// Credits settle their nights first, then the voucher discounts whatever is
/// still payable — so the two can never combine to push the total below zero.
/// `discount_amount` is the combined discount that keeps
/// `total = subtotal - discount` true for the booking row; `total_amount` is
/// the room total before tourism tax. All voucher math delegates to the shared
/// promotion-pricing engine.
struct Settlement {
    /// Combined discount (credits + voucher); stored on `bookings.discount_amount`.
    discount_amount: Decimal,
    /// Room total before tourism tax: `subtotal - discount_amount`.
    total_amount: Decimal,
    /// Credit-funded share of `discount_amount`.
    complimentary_discount: Decimal,
    /// Engine result for the voucher — the quote carries it so `create()`
    /// persists exactly the nightly split the guest was shown.
    voucher_pricing: Option<PromotionPricing>,
}

/// Per-night payable amounts: comped nights contribute zero (credits settle
/// them first), so a voucher only discounts what the guest still owes.
fn payable_nightly_amounts(
    nightly_rates: &[NightlyRate],
    complimentary_dates: &[NaiveDate],
) -> Vec<Decimal> {
    nightly_rates
        .iter()
        .map(|rate| {
            if complimentary_dates.contains(&rate.date) {
                Decimal::ZERO
            } else {
                rate.amount
            }
        })
        .collect()
}

/// Run the shared pricing engine for a voucher against the payable nights.
/// Eligibility already validated the promotion's ranges, so an engine error
/// here is a bug, not bad input.
fn voucher_pricing(
    nightly_rates: &[NightlyRate],
    complimentary_dates: &[NaiveDate],
    voucher: &VoucherPricing,
) -> Result<PromotionPricing, ApiError> {
    let discount = match voucher.discount_type.as_str() {
        "percentage" => {
            PromotionDiscount::percentage(voucher.discount_value, voucher.max_discount_amount)
        }
        _ => PromotionDiscount::fixed(voucher.discount_value, voucher.max_discount_amount),
    };
    calculate_promotion_pricing(
        &payable_nightly_amounts(nightly_rates, complimentary_dates),
        discount,
        2,
    )
    .map_err(|error| ApiError::Internal(format!("Voucher pricing failed: {error}")))
}

fn settlement(
    nightly_rates: &[NightlyRate],
    complimentary_dates: &[NaiveDate],
    voucher: Option<&VoucherPricing>,
) -> Result<Settlement, ApiError> {
    let subtotal = nightly_rates
        .iter()
        .fold(Decimal::ZERO, |total, rate| total + rate.amount)
        .round_dp(2);
    let complimentary_discount = complimentary_discount(nightly_rates, complimentary_dates);
    let voucher_pricing = voucher
        .map(|voucher| voucher_pricing(nightly_rates, complimentary_dates, voucher))
        .transpose()?;
    let voucher_amount = voucher_pricing
        .as_ref()
        .map(|pricing| pricing.discount)
        .unwrap_or(Decimal::ZERO);
    let discount_amount = (complimentary_discount + voucher_amount).round_dp(2);
    let total_amount = (subtotal - discount_amount).round_dp(2);
    Ok(Settlement {
        discount_amount,
        total_amount,
        complimentary_discount,
        voucher_pricing,
    })
}

/// Split a redemption across stay nights: comped nights record their full
/// rate as discount (settled by credits), payable nights record the voucher
/// share the engine allocated. Order matches `nightly_rates`, and the sums
/// always reconcile with the parent `voucher_redemptions` row.
fn nightly_redemption_allocations(
    nightly_rates: &[NightlyRate],
    complimentary_dates: &[NaiveDate],
    voucher_pricing: Option<&PromotionPricing>,
) -> Vec<VoucherRedemptionAllocation> {
    nightly_rates
        .iter()
        .enumerate()
        .map(|(index, rate)| {
            let credit_share = if complimentary_dates.contains(&rate.date) {
                rate.amount
            } else {
                Decimal::ZERO
            };
            let voucher_share = voucher_pricing
                .map(|pricing| pricing.nights[index].discount)
                .unwrap_or(Decimal::ZERO);
            let discount_amount = credit_share + voucher_share;
            VoucherRedemptionAllocation {
                stay_date: rate.date,
                gross_amount: rate.amount,
                discount_amount,
                net_amount: rate.amount - discount_amount,
            }
        })
        .collect()
}

async fn voucher_for_quote(
    pool: &DbPool,
    guest_id: Option<i64>,
    room_type_id: i64,
    stay: ValidatedStay,
    subtotal: Decimal,
    currency: &str,
    voucher_id: Option<i64>,
) -> Result<Option<VoucherPricing>, ApiError> {
    let Some(voucher_id) = voucher_id else {
        return Ok(None);
    };
    // Vouchers are issued to an account, so an anonymous booking can never hold
    // one. Fail loudly instead of quoting the undiscounted total under a
    // voucher the caller believes was applied.
    let Some(guest_id) = guest_id else {
        return Err(ApiError::BadRequest(
            "Vouchers require a signed-in account.".to_string(),
        ));
    };
    // Channel targeting resolves against the portal's own channel — this path
    // is the guest portal, so the channel is always the direct one.
    let booking_channel_id = Repository::direct_booking_channel(pool).await?;
    Repository::eligible_voucher(
        pool,
        voucher_id,
        VoucherEligibilityQuery {
            guest_id,
            room_type_id,
            check_in: stay.check_in_date,
            check_out: stay.check_out_date,
            nights: (stay.check_out_date - stay.check_in_date).num_days(),
            subtotal,
            currency,
            booking_channel_id,
        },
    )
    .await
    .map(Some)
}

async fn quote_for_inventory(
    pool: &DbPool,
    guest_id: Option<i64>,
    room_type: RoomTypeInventory,
    stay: ValidatedStay,
    voucher_id: Option<i64>,
    complimentary: &ComplimentaryContext,
    tourism_type: Option<&str>,
) -> Result<GuestBookingQuote, ApiError> {
    if stay.adults + stay.children > room_type.max_occupancy {
        return Err(ApiError::BadRequest(
            "The selected room type cannot accommodate this party".to_string(),
        ));
    }
    let currency = currency(pool).await;
    let nightly_rates = nightly_rates(pool, &room_type, stay).await?;
    let subtotal = nightly_rates
        .iter()
        .fold(Decimal::ZERO, |total, rate| total + rate.amount)
        .round_dp(2);
    // Voucher eligibility (min-spend and the like) still reads the gross
    // subtotal, so applying credits never changes which vouchers qualify.
    let voucher = voucher_for_quote(
        pool,
        guest_id,
        room_type.id,
        stay,
        subtotal,
        &currency,
        voucher_id,
    )
    .await?;
    let settled = settlement(&nightly_rates, &complimentary.dates, voucher.as_ref())?;
    let discount_amount = settled.discount_amount;
    let room_total = settled.total_amount;
    // Room prices are tax-inclusive. `tax_amount` here is tourism tax for a
    // foreign guest, billed on top of the room total (same levy the front
    // desk stores on `bookings.tourism_tax_amount`).
    let tax_amount = match tourism_type {
        Some(tourism_type) if is_foreign_tourist(tourism_type) => {
            tax_schedule_cache::calculate_tourism_tax_for_stay(
                pool,
                stay.check_in_date,
                stay.check_out_date,
            )
            .await
        }
        _ => Decimal::ZERO,
    };
    let total_amount = room_total + tax_amount;
    // The window the unpaid-hold sweep actually enforces, surfaced so the
    // review step can tell the guest how long an unpaid booking keeps its room.
    let hold_release_hours =
        crate::modules::bookings::service::unpaid_hold_window_hours(pool).await;
    Ok(GuestBookingQuote {
        room_type_id: room_type.id,
        room_type_code: room_type.code,
        room_type_name: room_type.name,
        check_in_date: stay.check_in_date,
        check_out_date: stay.check_out_date,
        adults: stay.adults,
        children: stay.children,
        currency,
        nightly_rates,
        subtotal,
        discount_amount,
        tax_amount,
        total_amount,
        voucher_id: voucher.as_ref().map(|voucher| voucher.voucher_id),
        voucher_name: voucher
            .as_ref()
            .map(|voucher| voucher.promotion_name.clone()),
        voucher_is_cancellable: voucher.as_ref().map(|voucher| voucher.is_cancellable),
        complimentary_nights: complimentary.dates.len() as i32,
        complimentary_dates: complimentary.dates.clone(),
        complimentary_discount: settled.complimentary_discount,
        credits_available: complimentary.credits_available,
        hold_release_hours,
        voucher_pricing: settled.voucher_pricing,
    })
}

async fn apply_online_allocation(
    pool: &DbPool,
    mut room_type: RoomTypeInventory,
    stay: ValidatedStay,
) -> Result<RoomTypeInventory, ApiError> {
    let (walk_in_reserved_rooms, online_booking_enabled) = Repository::online_allocation_for_stay(
        pool,
        room_type.id,
        stay.check_in_date,
        stay.check_out_date,
    )
    .await?;
    room_type.available_rooms = if online_booking_enabled {
        (room_type.available_rooms - walk_in_reserved_rooms).max(0)
    } else {
        0
    };
    Ok(room_type)
}

/// The search party clamped to what one room of this type can hold, so a
/// room type smaller than the whole party can still be priced as an offer.
fn stay_for_room(stay: ValidatedStay, max_occupancy: i32) -> ValidatedStay {
    let max_occupancy = max_occupancy.max(1);
    let adults = stay.adults.clamp(1, max_occupancy);
    let children = stay.children.min(max_occupancy - adults).max(0);
    ValidatedStay {
        adults,
        children,
        ..stay
    }
}

/// Price every bookable room type for a stay.
///
/// `guest_id` is `None` for an anonymous (not signed-in) booker, who is quoted
/// undiscounted list prices — no vouchers, no complimentary credits.
pub async fn search(
    pool: &DbPool,
    guest_id: Option<i64>,
    query: BookingSearchQuery,
) -> Result<Vec<GuestBookingOffer>, ApiError> {
    let _ = guest_id;
    let stay = validate_stay(
        pool,
        &query.check_in_date,
        &query.check_out_date,
        query.adults,
        query.children,
    )
    .await?;
    // Multi-room: a party larger than one room can still book several rooms,
    // so every available type is offered (the portal warns when the cart's
    // combined capacity falls short). Prices don't depend on head count.
    let room_types =
        Repository::list_inventory(pool, stay.check_in_date, stay.check_out_date, 1).await?;
    if room_types.is_empty() {
        return Ok(Vec::new());
    }

    let room_type_ids: Vec<i64> = room_types.iter().map(|rt| rt.id).collect();
    let (allocations_map, custom_prices_map, extra_beds_map, direct_channel_id, currency) = tokio::try_join!(
        Repository::online_allocations_for_stay_batch(
            pool,
            &room_type_ids,
            stay.check_in_date,
            stay.check_out_date,
        ),
        Repository::online_custom_prices_for_stay_batch(
            pool,
            &room_type_ids,
            stay.check_in_date,
            stay.check_out_date,
        ),
        super::group::extra_bed_policies_batch(pool, &room_type_ids),
        Repository::direct_booking_channel(pool),
        async { Ok::<String, ApiError>(currency(pool).await) },
    )?;

    let channel_rules = match direct_channel_id {
        Some(channel_id) if stay.check_out_date > stay.check_in_date => {
            crate::modules::booking_channels::repository::active_pricing_rules(
                pool,
                &[channel_id],
                stay.check_in_date,
                stay.check_out_date - Duration::days(1),
            )
            .await?
        }
        _ => Vec::new(),
    };

    let mut offers = Vec::with_capacity(room_types.len());
    for mut room_type in room_types {
        let (walk_in_reserved_rooms, online_booking_enabled) = allocations_map
            .get(&room_type.id)
            .copied()
            .unwrap_or((0, true));
        room_type.available_rooms = if online_booking_enabled {
            (room_type.available_rooms - walk_in_reserved_rooms).max(0)
        } else {
            0
        };
        if room_type.available_rooms == 0 {
            continue;
        }
        let room_stay = stay_for_room(stay, room_type.max_occupancy);
        if room_stay.adults + room_stay.children > room_type.max_occupancy {
            return Err(ApiError::BadRequest(
                "The selected room type cannot accommodate this party".to_string(),
            ));
        }
        let extra_beds = extra_beds_map
            .get(&room_type.id)
            .ok_or_else(|| ApiError::NotFound("Room type not found".to_string()))?;

        let custom_prices = custom_prices_map.get(&room_type.id);
        let rates = compute_nightly_rates(&room_type, room_stay, custom_prices, &channel_rules);
        let subtotal = rates
            .iter()
            .fold(Decimal::ZERO, |total, rate| total + rate.amount)
            .round_dp(2);
        let settled = settlement(&rates, &[], None)?;

        offers.push(GuestBookingOffer {
            room_type_id: room_type.id,
            room_type_code: room_type.code,
            room_type_name: room_type.name,
            description: room_type.description,
            max_occupancy: room_type.max_occupancy,
            bed_type: room_type.bed_type,
            bed_count: room_type.bed_count,
            images: room_type.images,
            features: room_type.features,
            available_rooms: room_type.available_rooms,
            max_extra_beds: if extra_beds.allows {
                extra_beds.max.max(0)
            } else {
                0
            },
            extra_bed_charge: extra_beds.charge,
            currency: currency.clone(),
            nightly_rates: rates,
            subtotal,
            discount_amount: settled.discount_amount,
            tax_amount: Decimal::ZERO,
            total_amount: settled.total_amount,
        });
    }
    Ok(offers)
}

/// Price one selected room type. `guest_id` is `None` for an anonymous booker.
pub async fn quote(
    pool: &DbPool,
    guest_id: Option<i64>,
    request: BookingQuoteRequest,
) -> Result<GuestBookingQuote, ApiError> {
    let stay = validate_stay(
        pool,
        &request.check_in_date,
        &request.check_out_date,
        request.adults,
        request.children,
    )
    .await?;
    let room_type = Repository::find_inventory(
        pool,
        request.room_type_id,
        stay.check_in_date,
        stay.check_out_date,
        stay.adults + stay.children,
    )
    .await?;
    let room_type = apply_online_allocation(pool, room_type, stay).await?;
    if room_type.available_rooms == 0 {
        return Err(ApiError::Conflict(
            "This room type is reserved for walk-in guests or unavailable online".to_string(),
        ));
    }
    let complimentary = complimentary_context(
        pool,
        guest_id,
        room_type.id,
        stay,
        request.complimentary_dates.as_deref(),
    )
    .await?;
    let tourism_type =
        resolve_quote_tourism_type(pool, guest_id, request.tourism_type.as_deref()).await?;
    quote_for_inventory(
        pool,
        guest_id,
        room_type,
        stay,
        request.voucher_id,
        &complimentary,
        tourism_type.as_deref(),
    )
    .await
}

async fn resolve_quote_tourism_type(
    pool: &DbPool,
    guest_id: Option<i64>,
    requested: Option<&str>,
) -> Result<Option<String>, ApiError> {
    if let Some(requested) = requested.map(str::trim).filter(|value| !value.is_empty()) {
        return Ok(Some(requested.to_string()));
    }
    let Some(guest_id) = guest_id else {
        return Ok(None);
    };
    Repository::guest_tourism_type(pool, guest_id).await
}

pub async fn quote_with_eligible_vouchers(
    pool: &DbPool,
    guest_id: i64,
    request: BookingQuoteRequest,
) -> Result<GuestBookingVoucherOptions, ApiError> {
    let quote = quote(
        pool,
        Some(guest_id),
        BookingQuoteRequest {
            voucher_id: None,
            ..request
        },
    )
    .await?;
    let booking_channel_id = Repository::direct_booking_channel(pool).await?;
    let eligible_voucher_ids = Repository::eligible_voucher_ids(
        pool,
        VoucherEligibilityQuery {
            guest_id,
            room_type_id: quote.room_type_id,
            check_in: quote.check_in_date,
            check_out: quote.check_out_date,
            nights: (quote.check_out_date - quote.check_in_date).num_days(),
            subtotal: quote.subtotal,
            currency: &quote.currency,
            booking_channel_id,
        },
    )
    .await?;
    Ok(GuestBookingVoucherOptions {
        quote,
        eligible_voucher_ids,
    })
}

/// Inclusive span limit for the range read — a 31-date window is the most the
/// grid ever asks for.
pub const MAX_ONLINE_INVENTORY_SPAN_DAYS: i64 = 30;

/// Snapshot the channel's distribution economics for a portal quote:
/// commission on the room revenue actually charged (post-credit, post-voucher,
/// before tourism tax) and the hotel's estimated net revenue. The snapshot is
/// frozen at booking write time — later channel edits never rewrite it.
pub(super) async fn channel_economics(
    pool: &DbPool,
    channel_id: Option<i64>,
    quote: &GuestBookingQuote,
) -> Result<(Option<Decimal>, Option<Decimal>, Option<serde_json::Value>), ApiError> {
    let Some(channel_id) = channel_id else {
        return Ok((None, None, None));
    };
    let channel =
        crate::modules::booking_channels::repository::find_by_id(pool, channel_id).await?;
    let commission = crate::modules::booking_channels::service::commission_config_for(
        pool,
        &channel,
        quote.check_in_date,
    )
    .await?;
    let room_total = (quote.subtotal - quote.discount_amount).round_dp(2);
    let nights = (quote.check_out_date - quote.check_in_date)
        .num_days()
        .max(1);
    let commission_amount = crate::modules::booking_channels::pricing::commission_amount(
        &commission,
        room_total,
        nights,
    );
    let net_revenue = (room_total - commission_amount).round_dp(2);
    let snapshot = serde_json::json!({
        "channel_id": channel_id,
        "rule_ids": quote
            .nightly_rates
            .iter()
            .filter_map(|rate| rate.rule_id)
            .collect::<Vec<_>>(),
        "selling_subtotal": quote.subtotal.to_string(),
        "commission_type": commission.commission_type,
        "commission_value": commission.value.to_string(),
        "commission_scope": commission.scope,
        "commission_amount": commission_amount.to_string(),
        "net_revenue": net_revenue.to_string(),
    });
    Ok((Some(commission_amount), Some(net_revenue), Some(snapshot)))
}

fn parse_online_inventory_range(from: &str, to: &str) -> Result<(NaiveDate, NaiveDate), ApiError> {
    let from = NaiveDate::parse_from_str(from.trim(), "%Y-%m-%d")
        .map_err(|_| ApiError::BadRequest("Invalid 'from' date. Use YYYY-MM-DD".to_string()))?;
    let to = NaiveDate::parse_from_str(to.trim(), "%Y-%m-%d")
        .map_err(|_| ApiError::BadRequest("Invalid 'to' date. Use YYYY-MM-DD".to_string()))?;
    if to < from {
        return Err(ApiError::BadRequest(
            "'to' must not be before 'from'".to_string(),
        ));
    }
    if (to - from).num_days() > MAX_ONLINE_INVENTORY_SPAN_DAYS {
        return Err(ApiError::BadRequest(
            "Date range cannot exceed 31 days".to_string(),
        ));
    }
    Ok((from, to))
}

/// `?stay_date=` is the legacy single-date form; `?from=&to=` is the range
/// form. Exactly one must be present and complete.
fn resolve_online_inventory_range(
    query: &OnlineInventoryQuery,
) -> Result<(NaiveDate, NaiveDate), ApiError> {
    match (&query.stay_date, &query.from, &query.to) {
        (Some(stay_date), None, None) => parse_online_inventory_range(stay_date, stay_date),
        (None, Some(from), Some(to)) => parse_online_inventory_range(from, to),
        (Some(_), _, _) => Err(ApiError::BadRequest(
            "Provide either 'stay_date' or 'from'/'to', not both".to_string(),
        )),
        (None, None, None) => Err(ApiError::BadRequest(
            "Provide 'stay_date' or both 'from' and 'to'".to_string(),
        )),
        _ => Err(ApiError::BadRequest(
            "Provide both 'from' and 'to' dates".to_string(),
        )),
    }
}

pub async fn list_online_inventory(
    pool: &DbPool,
    query: OnlineInventoryQuery,
) -> Result<Vec<OnlineInventoryAllocation>, ApiError> {
    let (from, to) = resolve_online_inventory_range(&query)?;
    Repository::list_online_inventory_range(pool, from, to).await
}

/// Parses a client-supplied custom online price. Accepts only a plain
/// decimal literal — digits with an optional fraction (`150`, `149.5`,
/// `149.50`) — so scientific notation (`"1e3"`), signs other than a leading
/// minus, blanks and other spellings are refused with a clear message instead
/// of being silently reinterpreted. The value must be positive and carry at
/// most two decimal places once trailing zeros are dropped.
pub(crate) fn parse_custom_price(raw: &CustomPriceInput) -> Result<Decimal, ApiError> {
    let literal = raw.as_literal();
    let unsigned = literal.strip_prefix('-').unwrap_or(&literal);
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned, None),
    };
    let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !is_digits(whole) || fraction.is_some_and(|fraction| !is_digits(fraction)) {
        return Err(ApiError::BadRequest(
            "Custom online price must be a plain number such as 150 or 149.50".to_string(),
        ));
    }
    let price = literal.parse::<Decimal>().map_err(|_| {
        ApiError::BadRequest(
            "Custom online price must be a plain number such as 150 or 149.50".to_string(),
        )
    })?;
    if price <= Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "Custom online price must be greater than zero".to_string(),
        ));
    }
    if price.normalize().scale() > 2 {
        return Err(ApiError::BadRequest(
            "Custom online price can have at most two decimal places".to_string(),
        ));
    }
    // numeric(10,2): at most eight integer digits.
    if price >= Decimal::new(100_000_000, 0) {
        return Err(ApiError::BadRequest(
            "Custom online price is too large".to_string(),
        ));
    }
    Ok(price.round_dp(2))
}

fn validate_inventory_fields(
    reserved: i32,
    custom_price: Option<&CustomPriceInput>,
) -> Result<Option<Decimal>, ApiError> {
    if reserved < 0 {
        return Err(ApiError::BadRequest(
            "Walk-in reserve cannot be negative".to_string(),
        ));
    }
    custom_price.map(parse_custom_price).transpose()
}

/// One bulk write must never apply half its cells — the grid's review-and-apply
/// flow promises the hotel an all-or-nothing commit.
pub const MAX_BULK_INVENTORY_CELLS: usize = 500;

/// The optimistic-concurrency precondition a cell write carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Precondition {
    /// The client sent no `expected_updated_at` — write unconditionally.
    Unchecked,
    /// The client saw no stored row.
    Absent,
    /// The client saw a row with exactly this `updated_at`.
    At(DateTime<Utc>),
}

impl Precondition {
    fn from_request(expected: Option<Option<DateTime<Utc>>>) -> Self {
        match expected {
            None => Self::Unchecked,
            Some(None) => Self::Absent,
            Some(Some(at)) => Self::At(at),
        }
    }
}

enum ResolvedCell {
    Set {
        room_type_id: i64,
        stay_date: NaiveDate,
        reserved: i32,
        enabled: bool,
        price: Option<Decimal>,
        expected: Precondition,
    },
    Reset {
        room_type_id: i64,
        stay_date: NaiveDate,
        expected: Precondition,
    },
}

impl ResolvedCell {
    fn key(&self) -> (i64, NaiveDate) {
        match *self {
            ResolvedCell::Set {
                room_type_id,
                stay_date,
                ..
            }
            | ResolvedCell::Reset {
                room_type_id,
                stay_date,
                ..
            } => (room_type_id, stay_date),
        }
    }
}

fn resolve_bulk_cells(
    cells: Vec<OnlineInventoryCellUpdate>,
) -> Result<Vec<ResolvedCell>, ApiError> {
    if cells.is_empty() {
        return Err(ApiError::BadRequest(
            "At least one cell is required".to_string(),
        ));
    }
    if cells.len() > MAX_BULK_INVENTORY_CELLS {
        return Err(ApiError::BadRequest(
            "Too many cells in one update (max 500)".to_string(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    let mut resolved = Vec::with_capacity(cells.len());
    for cell in cells {
        let stay_date = NaiveDate::parse_from_str(cell.stay_date.trim(), "%Y-%m-%d")
            .map_err(|_| ApiError::BadRequest("Invalid stay date. Use YYYY-MM-DD".to_string()))?;
        if !seen.insert((cell.room_type_id, stay_date)) {
            return Err(ApiError::BadRequest(
                "Duplicate cell for a room type and date".to_string(),
            ));
        }
        let expected = Precondition::from_request(cell.expected_updated_at);
        if cell.reset {
            resolved.push(ResolvedCell::Reset {
                room_type_id: cell.room_type_id,
                stay_date,
                expected,
            });
            continue;
        }
        let (Some(reserved), Some(enabled)) =
            (cell.walk_in_reserved_rooms, cell.online_booking_enabled)
        else {
            return Err(ApiError::BadRequest(
                "walk_in_reserved_rooms and online_booking_enabled are required".to_string(),
            ));
        };
        let price = validate_inventory_fields(reserved, cell.custom_price.as_ref())?;
        resolved.push(ResolvedCell::Set {
            room_type_id: cell.room_type_id,
            stay_date,
            reserved,
            enabled,
            price,
            expected,
        });
    }
    // Lock and write cells in canonical ascending `(room_type_id, stay_date)`
    // order so overlapping concurrent bulk updates cannot deadlock.
    resolved.sort_by_key(|cell| cell.key());
    Ok(resolved)
}

/// Writes one resolved cell inside the caller's transaction. Returns `false`
/// when the cell's precondition failed — nothing was written for it, and the
/// caller must roll the whole transaction back.
async fn write_resolved_cell(
    tx: &mut crate::core::db::DbTransaction<'_>,
    cell: &ResolvedCell,
    actor_id: i64,
) -> Result<bool, ApiError> {
    match *cell {
        ResolvedCell::Set {
            room_type_id,
            stay_date,
            reserved,
            enabled,
            price,
            expected,
        } => match expected {
            Precondition::Unchecked => {
                Repository::upsert_online_inventory_tx(
                    tx,
                    room_type_id,
                    stay_date,
                    reserved,
                    enabled,
                    price,
                    Some(actor_id),
                )
                .await?;
                Ok(true)
            }
            Precondition::Absent => {
                Repository::insert_online_inventory_if_absent_tx(
                    tx,
                    room_type_id,
                    stay_date,
                    reserved,
                    enabled,
                    price,
                    Some(actor_id),
                )
                .await
            }
            Precondition::At(at) => {
                Repository::update_online_inventory_if_unchanged_tx(
                    tx,
                    room_type_id,
                    stay_date,
                    reserved,
                    enabled,
                    price,
                    Some(actor_id),
                    at,
                )
                .await
            }
        },
        ResolvedCell::Reset {
            room_type_id,
            stay_date,
            expected,
        } => match expected {
            Precondition::Unchecked => {
                Repository::delete_online_inventory_tx(tx, room_type_id, stay_date).await?;
                Ok(true)
            }
            Precondition::Absent => {
                Repository::delete_online_inventory_if_unchanged_tx(
                    tx,
                    room_type_id,
                    stay_date,
                    None,
                )
                .await
            }
            Precondition::At(at) => {
                Repository::delete_online_inventory_if_unchanged_tx(
                    tx,
                    room_type_id,
                    stay_date,
                    Some(at),
                )
                .await
            }
        },
    }
}

/// The 409 a failed precondition returns: every stale cell, so the client
/// can reload exactly those days. Nothing was written.
fn stale_inventory_error(conflicts: Vec<OnlineInventoryConflict>) -> ApiError {
    ApiError::StaleWrite {
        message: "Someone else changed these days since you loaded them. Reload to see the latest."
            .to_string(),
        conflicts: json!(conflicts),
    }
}

pub async fn update_online_inventory(
    pool: &DbPool,
    room_type_id: i64,
    stay_date: &str,
    request: UpdateOnlineInventoryRequest,
    actor_id: i64,
) -> Result<OnlineInventoryAllocation, ApiError> {
    let price = validate_inventory_fields(
        request.walk_in_reserved_rooms,
        request.custom_price.as_ref(),
    )?;
    let stay_date = NaiveDate::parse_from_str(stay_date.trim(), "%Y-%m-%d")
        .map_err(|_| ApiError::BadRequest("Invalid stay date. Use YYYY-MM-DD".to_string()))?;
    let cell = ResolvedCell::Set {
        room_type_id,
        stay_date,
        reserved: request.walk_in_reserved_rooms,
        enabled: request.online_booking_enabled,
        price,
        expected: Precondition::from_request(request.expected_updated_at),
    };
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if !write_resolved_cell(&mut tx, &cell, actor_id).await? {
        tx.rollback().await.map_err(ApiError::from)?;
        return Err(stale_inventory_error(vec![OnlineInventoryConflict {
            room_type_id,
            stay_date,
        }]));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "online_inventory.updated",
            resource_type: "online_inventory",
            resource_id: None,
            details: Some(json!({
                "room_type_id": room_type_id,
                "stay_date": stay_date.to_string(),
            })),
            ip_address: None,
            user_agent: None,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Repository::list_online_inventory(pool, stay_date)
        .await?
        .into_iter()
        .find(|allocation| allocation.room_type_id == room_type_id)
        .ok_or_else(|| ApiError::NotFound("Room type not found".to_string()))
}

pub async fn bulk_update_online_inventory(
    pool: &DbPool,
    request: BulkUpdateOnlineInventoryRequest,
    actor_id: i64,
) -> Result<BulkOnlineInventoryOutcome, ApiError> {
    let resolved = resolve_bulk_cells(request.cells)?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    // Every cell is attempted so the 409 can name all stale days at once; a
    // failed precondition writes nothing, and any failure rolls back the lot.
    let mut conflicts = Vec::new();
    for cell in &resolved {
        if !write_resolved_cell(&mut tx, cell, actor_id).await? {
            let (room_type_id, stay_date) = cell.key();
            conflicts.push(OnlineInventoryConflict {
                room_type_id,
                stay_date,
            });
        }
    }
    if !conflicts.is_empty() {
        tx.rollback().await.map_err(ApiError::from)?;
        return Err(stale_inventory_error(conflicts));
    }

    let mut span_by_room_type: std::collections::BTreeMap<i64, (NaiveDate, NaiveDate)> =
        std::collections::BTreeMap::new();
    for cell in &resolved {
        let (room_type_id, stay_date) = cell.key();
        span_by_room_type
            .entry(room_type_id)
            .and_modify(|span| {
                span.0 = span.0.min(stay_date);
                span.1 = span.1.max(stay_date);
            })
            .or_insert((stay_date, stay_date));
    }
    let (min_date, max_date) = span_by_room_type
        .values()
        .fold((NaiveDate::MAX, NaiveDate::MIN), |(lo, hi), (a, b)| {
            (lo.min(*a), hi.max(*b))
        });
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "online_inventory.bulk_updated",
            resource_type: "online_inventory",
            resource_id: None,
            details: Some(json!({
                "cell_count": resolved.len(),
                "room_type_ids": span_by_room_type.keys().copied().collect::<Vec<i64>>(),
                "date_min": min_date.to_string(),
                "date_max": max_date.to_string(),
            })),
            ip_address: None,
            user_agent: None,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    let room_type_ids: std::collections::HashSet<i64> = span_by_room_type.keys().copied().collect();
    let allocations = Repository::list_online_inventory_range(pool, min_date, max_date)
        .await?
        .into_iter()
        .filter(|a| room_type_ids.contains(&a.room_type_id))
        .collect();
    let spans = span_by_room_type
        .into_iter()
        .map(
            |(room_type_id, (first_date, last_date))| OnlineInventoryAffectedSpan {
                room_type_id,
                first_date,
                last_date,
            },
        )
        .collect();
    Ok(BulkOnlineInventoryOutcome { allocations, spans })
}

/// Maps an incomplete profile-completion verdict into the 422 the booking
/// guard returns, carrying the missing field names for the client.
pub(super) fn profile_incomplete_error(completion: ProfileCompletion) -> ApiError {
    ApiError::ProfileIncomplete(
        completion
            .missing_fields
            .into_iter()
            .map(str::to_string)
            .collect(),
    )
}

pub async fn create(
    pool: &DbPool,
    hub: &AvailabilityHub,
    guest_id: i64,
    request: CreateGuestBookingRequest,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<GuestBookingConfirmation, ApiError> {
    let request_id = validate_client_request_id(&request.client_request_id)?;
    let smoking_preference = validate_smoking_preference(request.smoking_preference.as_deref())?;
    consent_validation::validate_locales(&request.consents)?;
    consent_validation::require_consents(&request.consents, consent_validation::BOOKING_REQUIRED)?;
    if let Some(existing) = Repository::find_by_request_id(pool, guest_id, &request_id).await? {
        return Ok(existing);
    }

    Repository::ensure_guest_not_blacklisted(pool, guest_id).await?;

    let completion = completion_for_guest(pool, guest_id).await?;
    if !completion.complete {
        return Err(profile_incomplete_error(completion));
    }

    let quote = quote(
        pool,
        Some(guest_id),
        BookingQuoteRequest {
            room_type_id: request.room_type_id,
            check_in_date: request.check_in_date.clone(),
            check_out_date: request.check_out_date.clone(),
            adults: request.adults,
            children: request.children,
            voucher_id: request.voucher_id,
            complimentary_dates: request.complimentary_dates.clone(),
            tourism_type: None,
        },
    )
    .await?;
    if quote.total_amount != request.expected_total.round_dp(2) {
        return Err(ApiError::Conflict(
            "The booking price changed. Please review the refreshed total.".to_string(),
        ));
    }

    let contact = Repository::guest_contact(pool, guest_id).await?;
    let booking_channel_id = Repository::direct_booking_channel(pool).await?;
    let voucher_to_redeem = if let Some(voucher_id) = quote.voucher_id {
        Some(
            Repository::eligible_voucher(
                pool,
                voucher_id,
                VoucherEligibilityQuery {
                    guest_id,
                    room_type_id: request.room_type_id,
                    check_in: quote.check_in_date,
                    check_out: quote.check_out_date,
                    nights: (quote.check_out_date - quote.check_in_date).num_days(),
                    subtotal: quote.subtotal,
                    currency: &quote.currency,
                    booking_channel_id,
                },
            )
            .await?,
        )
    } else {
        None
    };
    let special_requests = request
        .special_requests
        .as_deref()
        .map(Sanitizer::sanitize_notes)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let first_rate = quote
        .nightly_rates
        .first()
        .map(|rate| rate.amount)
        .ok_or_else(|| ApiError::BadRequest("A booking requires at least one night".to_string()))?;
    let daily_rates = json!(
        quote
            .nightly_rates
            .iter()
            .map(|rate| (rate.date.to_string(), rate.amount))
            .collect::<std::collections::BTreeMap<_, _>>()
    );
    let booking_number =
        crate::modules::bookings::helpers::generate_booking_number_for_date(quote.check_in_date);
    let stay_nights = (quote.check_out_date - quote.check_in_date).num_days();
    let complimentary_reason = (quote.complimentary_nights > 0).then(|| {
        let dates = quote
            .complimentary_dates
            .iter()
            .map(|date| date.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "Guest portal: {} of {} night(s) funded by complimentary credits for {} (dates: {})",
            quote.complimentary_nights, stay_nights, quote.room_type_name, dates
        )
    });
    let settled_by_credits = (quote.complimentary_nights > 0
        || quote.discount_amount > Decimal::ZERO)
        && quote.total_amount <= Decimal::ZERO;
    let booking_status = if settled_by_credits {
        "confirmed"
    } else {
        "pending_payment"
    };
    let (commission_amount, net_revenue, channel_pricing_snapshot) =
        channel_economics(pool, booking_channel_id, &quote).await?;

    let locale = crate::core::i18n::mail_locale(pool, contact.language_preference.as_deref()).await;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if !settled_by_credits {
        Repository::ensure_unpaid_hold_cap_tx(&mut tx, guest_id, 1).await?;
    }
    Repository::ensure_online_room_available_tx(
        &mut tx,
        request.room_type_id,
        quote.check_in_date,
        quote.check_out_date,
    )
    .await?;
    let allocated = Repository::allocate_room_tx(
        &mut tx,
        request.room_type_id,
        quote.check_in_date,
        quote.check_out_date,
        smoking_preference,
    )
    .await?;
    let room_id = allocated.room_id;
    let preference_note = smoking_preference_note(smoking_preference, allocated.is_smoking);
    let insert = BookingInsert {
        portal_request_id: request_id.clone(),
        guest_id,
        actor_user_id: contact.actor_user_id,
        room_id,
        booking_number: booking_number.clone(),
        check_in_date: quote.check_in_date,
        check_out_date: quote.check_out_date,
        adults: quote.adults,
        children: quote.children,
        room_rate: first_rate,
        subtotal: quote.subtotal,
        discount_amount: quote.discount_amount,
        total_amount: quote.total_amount - quote.tax_amount,
        currency: quote.currency.clone(),
        special_requests,
        cleaning_preference: request.cleaning_preference,
        smoking_preference,
        internal_notes: preference_note.clone(),
        booking_channel_id,
        nightly_rates: daily_rates,
        complimentary_reason,
        complimentary_nights: quote.complimentary_nights,
        settled_by_credits,
        is_tourist: quote.tax_amount > Decimal::ZERO,
        tourism_tax_amount: quote.tax_amount,
        commission_amount,
        net_revenue,
        channel_pricing_snapshot,
    };
    let booking_id = match Repository::insert_booking_tx(&mut tx, &insert).await {
        Ok(booking_id) => booking_id,
        Err(error) => {
            let _ = tx.rollback().await;
            if let Some(existing) =
                Repository::find_by_request_id(pool, guest_id, &request_id).await?
            {
                return Ok(existing);
            }
            return Err(error);
        }
    };

    if quote.complimentary_nights > 0 {
        Repository::redeem_complimentary_credits_tx(
            &mut tx,
            guest_id,
            request.room_type_id,
            quote.complimentary_nights,
        )
        .await?;
    }

    if let Some(voucher) = voucher_to_redeem.as_ref() {
        Repository::redeem_voucher_tx(
            &mut tx,
            VoucherRedemptionValues {
                voucher,
                booking_id,
                guest_id,
                actor_user_id: contact.actor_user_id,
                subtotal: quote.subtotal,
                discount_amount: quote.discount_amount,
                total_amount: quote.total_amount - quote.tax_amount,
                allocations: nightly_redemption_allocations(
                    &quote.nightly_rates,
                    &quote.complimentary_dates,
                    quote.voucher_pricing.as_ref(),
                ),
            },
        )
        .await?;
    }

    Repository::mark_room_reserved_tx(&mut tx, room_id).await?;
    crate::modules::bookings::record_booking_history_tx(
        &mut tx,
        booking_id,
        None,
        booking_status,
        contact.actor_user_id,
        Some(if settled_by_credits {
            "Booking created in guest portal (settled with complimentary credits)"
        } else {
            "Booking created in guest portal (pending payment)"
        }),
        json!({
            "source": PORTAL_SOURCE,
            "guest_id": guest_id,
            "room_type_id": request.room_type_id,
            "portal_request_id": request_id,
            "smoking_preference": smoking_preference.map(|preference| preference.as_str()),
            "smoking_preference_met": preference_note.is_none(),
            "complimentary_nights": quote.complimentary_nights,
        }),
    )
    .await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: contact.actor_user_id,
            action: "guest_portal.booking_created",
            resource_type: "booking",
            resource_id: Some(booking_id),
            details: Some(json!({
                "booking_number": booking_number,
                "room_type_id": request.room_type_id,
                "check_in_date": quote.check_in_date,
                "check_out_date": quote.check_out_date,
                "total_amount": quote.total_amount.to_string(),
                "currency": quote.currency,
                "complimentary_nights": quote.complimentary_nights,
                "complimentary_discount": quote.complimentary_discount.to_string(),
            })),
            ip_address: ip_address.clone(),
            user_agent: user_agent.clone(),
        },
    )
    .await?;
    consent_service::record_tx(
        &mut tx,
        ConsentSubject::guest(guest_id).with_booking(booking_id),
        &request.consents,
        ConsentSource::OnlineBooking,
        &ConsentContext {
            ip_address: ip_address.clone(),
            user_agent: user_agent.clone(),
        },
    )
    .await?;

    if let Some(email) = contact
        .email
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        let (subject, body_html, body_text) = portal_booking_mail_resolved(
            pool,
            PortalBookingMail {
                guest_name: &contact.nick_name,
                booking_number: &booking_number,
                room_type_name: &quote.room_type_name,
                check_in: quote.check_in_date,
                check_out: quote.check_out_date,
                currency: &quote.currency,
                total: quote.total_amount,
                settled_by_credits,
                anonymous: false,
                access_token: None,
                locale,
            },
        )
        .await;
        CommunicationsRepository::insert_delivery_tx(
            &mut tx,
            DeliveryValues {
                campaign_id: None,
                kind: "booking_confirmation",
                guest_id,
                topic: "booking_confirmation",
                recipient_email: email,
                subject: &subject,
                body_html: &body_html,
                body_text: Some(&body_text),
                voucher_id: None,
                idempotency_key: &format!("booking-confirmation:{booking_id}"),
            },
        )
        .await?;
    }

    tx.commit().await.map_err(ApiError::from)?;
    crate::modules::system::notifications::notify_staff(
        pool,
        crate::modules::system::notifications::StaffNotificationDraft {
            audience_permission: "bookings:read",
            kind: "online_booking_created",
            subject: Some(&booking_number),
            title: "New online booking",
            body: Some(&format!(
                "Online booking {booking_number} for {} ({} — {}, {} to {}).",
                contact.nick_name,
                quote.room_type_name,
                booking_status,
                quote.check_in_date,
                quote.check_out_date,
            )),
        },
    )
    .await;
    crate::modules::system::notifications::publish_domain_changed(pool, "bookings");
    let confirmation = Repository::confirmation_by_id(pool, booking_id).await?;
    let remaining_rooms = Repository::available_count(
        pool,
        request.room_type_id,
        quote.check_in_date,
        quote.check_out_date,
    )
    .await?;
    hub.publish(AvailabilityEvent {
        event_id: Uuid::new_v4().to_string(),
        event_type: "availability_changed",
        reason: "booking_created",
        room_type_id: Some(request.room_type_id),
        check_in_date: Some(quote.check_in_date),
        check_out_date: Some(quote.check_out_date),
        remaining_rooms: Some(remaining_rooms),
    });
    Ok(confirmation)
}

/// Create a booking for someone with no account.
///
/// Anonymous bookings are quoted at list price. Vouchers, complimentary-night
/// credits and loyalty all belong to an account, so `quote` is called with no
/// guest and the request body carries no way to ask for them.
///
/// A fresh guest profile is always created rather than matched to an existing
/// one by email. Matching would let anyone book using somebody else's address
/// and then read — and through pre-check-in, rewrite — that person's stored
/// profile with the access token this returns.
pub async fn create_anonymous(
    pool: &DbPool,
    hub: &AvailabilityHub,
    request: AnonymousBookingRequest,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<GuestBookingConfirmation, ApiError> {
    let request_id = validate_anonymous_client_request_id(&request.client_request_id)?;
    let guest = validate_anonymous_guest(&request.guest)?;
    let smoking_preference = validate_smoking_preference(request.smoking_preference.as_deref())?;

    // Checked before the idempotent-replay branch below, so a replayed request
    // that has dropped its consent cannot reissue an access token either.
    consent_validation::validate_locales(&request.consents)?;
    consent_validation::require_consents(&request.consents, consent_validation::BOOKING_REQUIRED)?;

    Repository::ensure_anonymous_not_blacklisted(
        pool,
        &guest.email,
        &guest.nick_name,
        guest.phone.as_deref(),
    )
    .await?;

    // Idempotent retry: same client request id, same email. The stored
    // access token is hashed, so the original plaintext cannot be recovered
    // — mint a replacement so a lost first response can still pay, but never
    // after the original access-token deadline has expired.
    if let Some(mut existing) =
        Repository::find_anonymous_by_request_id(pool, &request_id, &guest.email).await?
    {
        let access_token_expires_at = replay_anonymous_access_token_expiry(
            chrono::Utc::now(),
            existing.check_in_date,
            existing.access_token_expires_at,
        )
        .ok_or_else(|| {
            ApiError::Conflict(
                "This reservation hold has expired; please submit a new booking.".to_string(),
            )
        })?;
        let access_token = crate::modules::guest_portal::service::generate_session_token();
        crate::modules::guest_portal::repository::GuestPortalRepository::update_precheckin_token(
            pool,
            existing.booking_id,
            &access_token,
            access_token_expires_at,
        )
        .await?;
        existing.access_token = Some(access_token);
        existing.access_token_expires_at = Some(access_token_expires_at);
        return Ok(existing);
    }

    let quote = quote(
        pool,
        None,
        BookingQuoteRequest {
            room_type_id: request.room_type_id,
            check_in_date: request.check_in_date.clone(),
            check_out_date: request.check_out_date.clone(),
            adults: request.adults,
            children: request.children,
            voucher_id: None,
            complimentary_dates: None,
            tourism_type: Some(guest.tourism_type.clone()),
        },
    )
    .await?;
    if quote.total_amount != request.expected_total.round_dp(2) {
        return Err(ApiError::Conflict(
            "The booking price changed. Please review the refreshed total.".to_string(),
        ));
    }

    let booking_channel_id = Repository::direct_booking_channel(pool).await?;
    let special_requests = request
        .special_requests
        .as_deref()
        .map(Sanitizer::sanitize_notes)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let first_rate = quote
        .nightly_rates
        .first()
        .map(|rate| rate.amount)
        .ok_or_else(|| ApiError::BadRequest("A booking requires at least one night".to_string()))?;
    let daily_rates = json!(
        quote
            .nightly_rates
            .iter()
            .map(|rate| (rate.date.to_string(), rate.amount))
            .collect::<std::collections::BTreeMap<_, _>>()
    );
    let booking_number =
        crate::modules::bookings::helpers::generate_booking_number_for_date(quote.check_in_date);
    let access_token = crate::modules::guest_portal::service::generate_session_token();
    let access_token_expires_at =
        anonymous_access_token_expiry(chrono::Utc::now(), quote.check_in_date);
    let (commission_amount, net_revenue, channel_pricing_snapshot) =
        channel_economics(pool, booking_channel_id, &quote).await?;
    let language_preference = consent_validation::preferred_locale(&request.consents);
    let locale = crate::core::i18n::mail_locale(pool, Some(language_preference.as_str())).await;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repository::ensure_online_room_available_tx(
        &mut tx,
        request.room_type_id,
        quote.check_in_date,
        quote.check_out_date,
    )
    .await?;
    let allocated = Repository::allocate_room_tx(
        &mut tx,
        request.room_type_id,
        quote.check_in_date,
        quote.check_out_date,
        smoking_preference,
    )
    .await?;
    let room_id = allocated.room_id;
    let preference_note = smoking_preference_note(smoking_preference, allocated.is_smoking);
    let guest_id =
        Repository::insert_anonymous_guest_tx(&mut tx, &guest, &language_preference).await?;
    let insert = BookingInsert {
        portal_request_id: request_id.clone(),
        guest_id,
        // Nobody on staff created this row, and the booker holds no user
        // account, so every actor column stays NULL.
        actor_user_id: None,
        room_id,
        booking_number: booking_number.clone(),
        check_in_date: quote.check_in_date,
        check_out_date: quote.check_out_date,
        adults: quote.adults,
        children: quote.children,
        room_rate: first_rate,
        subtotal: quote.subtotal,
        discount_amount: quote.discount_amount,
        total_amount: quote.total_amount - quote.tax_amount,
        currency: quote.currency.clone(),
        special_requests,
        cleaning_preference: request.cleaning_preference,
        smoking_preference,
        internal_notes: preference_note.clone(),
        booking_channel_id,
        nightly_rates: daily_rates,
        // No credits, so never a complimentary reason and never settled by them.
        complimentary_reason: None,
        complimentary_nights: 0,
        settled_by_credits: false,
        is_tourist: is_foreign_tourist(&guest.tourism_type),
        tourism_tax_amount: quote.tax_amount,
        commission_amount,
        net_revenue,
        channel_pricing_snapshot,
    };
    let booking_id = match Repository::insert_booking_tx(&mut tx, &insert).await {
        Ok(booking_id) => booking_id,
        Err(error) => {
            let _ = tx.rollback().await;
            if let Some(mut existing) =
                Repository::find_anonymous_by_request_id(pool, &request_id, &guest.email).await?
            {
                let access_token_expires_at = replay_anonymous_access_token_expiry(
                    chrono::Utc::now(),
                    existing.check_in_date,
                    existing.access_token_expires_at,
                )
                .ok_or_else(|| {
                    ApiError::Conflict(
                        "This reservation hold has expired; please submit a new booking."
                            .to_string(),
                    )
                })?;
                let access_token = crate::modules::guest_portal::service::generate_session_token();
                crate::modules::guest_portal::repository::GuestPortalRepository::update_precheckin_token(
                    pool,
                    existing.booking_id,
                    &access_token,
                    access_token_expires_at,
                )
                .await?;
                existing.access_token = Some(access_token);
                existing.access_token_expires_at = Some(access_token_expires_at);
                return Ok(existing);
            }
            return Err(error);
        }
    };
    Repository::issue_access_token_tx(&mut tx, booking_id, &access_token, access_token_expires_at)
        .await?;
    Repository::mark_room_reserved_tx(&mut tx, room_id).await?;
    crate::modules::bookings::record_booking_history_tx(
        &mut tx,
        booking_id,
        None,
        "pending_payment",
        None,
        Some("Booking created on the website without an account (pending payment)"),
        json!({
            "source": PORTAL_SOURCE,
            "guest_id": guest_id,
            "room_type_id": request.room_type_id,
            "portal_request_id": request_id,
            "smoking_preference": smoking_preference.map(|preference| preference.as_str()),
            "smoking_preference_met": preference_note.is_none(),
            "anonymous": true,
        }),
    )
    .await?;
    // Consent joins this transaction: the guest row, the booking and the consent
    // that authorised them commit together or not at all.
    consent_service::record_tx(
        &mut tx,
        ConsentSubject::anonymous_booking(guest_id, booking_id),
        &request.consents,
        ConsentSource::OnlineBooking,
        &ConsentContext {
            ip_address: ip_address.clone(),
            user_agent: user_agent.clone(),
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: None,
            action: "guest_portal.anonymous_booking_created",
            resource_type: "booking",
            resource_id: Some(booking_id),
            details: Some(json!({
                "booking_number": booking_number,
                "room_type_id": request.room_type_id,
                "check_in_date": quote.check_in_date,
                "check_out_date": quote.check_out_date,
                "total_amount": quote.total_amount.to_string(),
                "currency": quote.currency,
                "guest_id": guest_id,
            })),
            ip_address: ip_address.clone(),
            user_agent: user_agent.clone(),
        },
    )
    .await?;

    // The booking number and email are the only way back to this booking once
    // the access token lapses, so the confirmation must always carry both.
    let (subject, body_html, body_text) = portal_booking_mail_resolved(
        pool,
        PortalBookingMail {
            guest_name: &guest.nick_name,
            booking_number: &booking_number,
            room_type_name: &quote.room_type_name,
            check_in: quote.check_in_date,
            check_out: quote.check_out_date,
            currency: &quote.currency,
            total: quote.total_amount,
            settled_by_credits: false,
            anonymous: true,
            access_token: Some(&access_token),
            locale,
        },
    )
    .await;
    CommunicationsRepository::insert_delivery_tx(
        &mut tx,
        DeliveryValues {
            campaign_id: None,
            kind: "booking_confirmation",
            guest_id,
            topic: "booking_confirmation",
            recipient_email: &guest.email,
            subject: &subject,
            body_html: &body_html,
            body_text: Some(&body_text),
            voucher_id: None,
            idempotency_key: &format!("booking-confirmation:{booking_id}"),
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;
    crate::modules::system::notifications::notify_staff(
        pool,
        crate::modules::system::notifications::StaffNotificationDraft {
            audience_permission: "bookings:read",
            kind: "online_booking_created",
            subject: Some(&booking_number),
            title: "New online booking",
            body: Some(&format!(
                "Online booking {booking_number} for {} ({}, {} to {}).",
                guest.nick_name, quote.room_type_name, quote.check_in_date, quote.check_out_date,
            )),
        },
    )
    .await;
    crate::modules::system::notifications::publish_domain_changed(pool, "bookings");

    // Outside the booking transaction on purpose: failing to store a mailing
    // preference must not roll back a booking the guest is about to pay for.
    // The binding consent is already committed above in `consent_records`.
    if let Err(error) = communications_service::record_signup_marketing_consent(
        pool,
        guest_id,
        request.marketing_opt_in,
        "online_booking",
        Some(ConsentDocument::PrivacyNotice.current_version()),
        ip_address.clone(),
        user_agent.clone(),
    )
    .await
    {
        log::warn!("Failed to record marketing preference for guest {guest_id}: {error}");
    }

    let mut confirmation = Repository::confirmation_by_id(pool, booking_id).await?;
    confirmation.access_token = Some(access_token);
    confirmation.access_token_expires_at = Some(access_token_expires_at);

    let remaining_rooms = Repository::available_count(
        pool,
        request.room_type_id,
        quote.check_in_date,
        quote.check_out_date,
    )
    .await?;
    hub.publish(AvailabilityEvent {
        event_id: Uuid::new_v4().to_string(),
        event_type: "availability_changed",
        reason: "booking_created",
        room_type_id: Some(request.room_type_id),
        check_in_date: Some(quote.check_in_date),
        check_out_date: Some(quote.check_out_date),
        remaining_rooms: Some(remaining_rooms),
    });
    Ok(confirmation)
}

fn money_label(currency: &str, amount: Decimal) -> String {
    let currency = currency.trim();
    if currency.is_empty() {
        format!("{amount:.2}")
    } else {
        format!("{currency} {amount:.2}")
    }
}

#[derive(Clone, Copy)]
pub(super) struct PortalBookingMail<'a> {
    pub(super) guest_name: &'a str,
    pub(super) booking_number: &'a str,
    pub(super) room_type_name: &'a str,
    pub(super) check_in: NaiveDate,
    pub(super) check_out: NaiveDate,
    pub(super) currency: &'a str,
    pub(super) total: Decimal,
    pub(super) settled_by_credits: bool,
    pub(super) anonymous: bool,
    /// Booking access token for anonymous pending-payment deep links.
    /// Logged-in portal bookings leave this `None`.
    pub(super) access_token: Option<&'a str>,
    /// Resolved from the guest's `language_preference` chain by the caller.
    pub(super) locale: crate::core::i18n::Locale,
}

pub(super) async fn portal_booking_mail_resolved(
    pool: &DbPool,
    mail: PortalBookingMail<'_>,
) -> (String, String, String) {
    let hotel = email_layout::hotel_display_name();
    let stay_in = mail.locale.format_date(mail.check_in);
    let stay_out = mail.locale.format_date(mail.check_out);
    let total_label = money_label(mail.currency, mail.total);
    let view_url = email_layout::absolute_url("/portal");
    let pay_url = match mail
        .access_token
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(token) => email_layout::absolute_url(&format!("/guest-checkin/form?token={}", token)),
        None => email_layout::absolute_url("/guest-checkin"),
    };
    let (preheader, heading, cta_label, cta_url) = if mail.settled_by_credits {
        (
            mail.locale.format(
                "email.bookingConfirmed.preheader",
                &[("hotel", &hotel), ("booking", mail.booking_number)],
            ),
            mail.locale.message("email.bookingConfirmed.heading"),
            mail.locale.message("email.cta.viewBooking"),
            view_url,
        )
    } else {
        (
            mail.locale.format(
                "email.portalBooking.pendingPreheader",
                &[("hotel", &hotel), ("booking", mail.booking_number)],
            ),
            mail.locale.message("email.portalBooking.pendingHeading"),
            mail.locale.message("email.cta.completePayment"),
            if mail.anonymous { pay_url } else { view_url },
        )
    };
    let vars = std::collections::HashMap::from([
        ("guest_name".to_string(), mail.guest_name.to_string()),
        ("hotel_name".to_string(), hotel),
        (
            "booking_number".to_string(),
            mail.booking_number.to_string(),
        ),
        (
            "room_type_name".to_string(),
            mail.room_type_name.to_string(),
        ),
        ("check_in_date".to_string(), stay_in),
        ("check_out_date".to_string(), stay_out),
        ("total_amount".to_string(), total_label),
        ("cta_url".to_string(), cta_url.clone()),
    ]);
    let season = email_layout::resolve_active_email_season(pool).await;
    crate::modules::communications::transactional_templates::resolve_override_or_default(
        pool,
        "portal_booking_received",
        mail.locale,
        &vars,
        &preheader,
        heading,
        Some(
            crate::modules::communications::transactional_templates::OverrideCta {
                label: cta_label,
                url: &cta_url,
            },
        ),
        || portal_booking_mail_with_season(mail, season.as_deref()),
    )
    .await
}

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn portal_booking_mail(mail: PortalBookingMail<'_>) -> (String, String, String) {
    portal_booking_mail_with_season(mail, None)
}

fn portal_booking_mail_with_season(
    mail: PortalBookingMail<'_>,
    seasonal_theme: Option<&str>,
) -> (String, String, String) {
    let PortalBookingMail {
        guest_name,
        booking_number,
        room_type_name,
        check_in,
        check_out,
        currency,
        total,
        settled_by_credits,
        anonymous,
        access_token,
        locale,
    } = mail;
    let hotel = email_layout::hotel_display_name();
    let stay_in = locale.format_date(check_in);
    let stay_out = locale.format_date(check_out);
    let total_label = money_label(currency, total);
    let details = email_layout::details_table(&[
        (locale.message("email.labels.booking"), booking_number),
        (locale.message("email.labels.room"), room_type_name),
        (locale.message("email.labels.checkIn"), &stay_in),
        (locale.message("email.labels.checkOut"), &stay_out),
        (locale.message("email.labels.total"), &total_label),
    ]);
    let view_url = email_layout::absolute_url("/portal");
    // Prefer a token deep-link into the pre-arrival payment form. The frontend
    // captures `?token=` into sessionStorage and strips it from the URL.
    // Fall back to the booking-number lookup page only when no token exists.
    let pay_url = match access_token
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(token) => email_layout::absolute_url(&format!("/guest-checkin/form?token={}", token)),
        None => email_layout::absolute_url("/guest-checkin"),
    };

    let (subject, heading, preheader, intro_html, closing_html, intro_text, closing_text, cta) =
        if settled_by_credits {
            (
                locale.format(
                    "email.bookingConfirmed.subject",
                    &[("hotel", &hotel), ("booking", booking_number)],
                ),
                locale.message("email.bookingConfirmed.heading").to_string(),
                locale.format(
                    "email.bookingConfirmed.preheader",
                    &[("hotel", &hotel), ("booking", booking_number)],
                ),
                format!(
                    "<p>{}</p><p>{}</p>",
                    locale.format("email.greeting", &[("name", &html_escape(guest_name))]),
                    locale.format(
                        "email.portalBooking.creditSettledHtml",
                        &[("booking", &html_escape(booking_number))],
                    ),
                ),
                format!(
                    "<p>{}</p><p>{}</p>",
                    locale.message("email.portalBooking.nothingToPay"),
                    locale.message("email.chrome.spamNote"),
                ),
                format!(
                    "{}\n{}",
                    locale.format("email.greeting", &[("name", guest_name)]),
                    locale.format(
                        "email.portalBooking.creditSettledText",
                        &[("booking", booking_number)],
                    ),
                ),
                format!(
                    "{}\n{}",
                    locale.message("email.portalBooking.nothingToPay"),
                    locale.message("email.chrome.spamNote"),
                ),
                Cta {
                    label: locale.message("email.cta.viewBooking"),
                    url: &view_url,
                },
            )
        } else {
            let spam_html = format!("<p>{}</p>", locale.message("email.chrome.spamNote"));
            let spam_text = locale.message("email.chrome.spamNote");
            let closing_html = if anonymous {
                format!(
                    "<p>{}</p>\
                     <p>{}</p>\
                     {spam_html}",
                    locale.message("email.portalBooking.payToConfirm"),
                    locale.format(
                        "email.portalBooking.viewLater",
                        &[("booking", &html_escape(booking_number))],
                    ),
                )
            } else {
                format!(
                    "<p>{}</p>\
                     {spam_html}",
                    locale.message("email.portalBooking.payToConfirmOnline"),
                )
            };
            let closing_text = if anonymous {
                format!(
                    "{}\n{}\n{spam_text}",
                    locale.message("email.portalBooking.payToConfirm"),
                    locale.format(
                        "email.portalBooking.viewLaterText",
                        &[("booking", booking_number)],
                    ),
                )
            } else {
                format!(
                    "{}\n{spam_text}",
                    locale.message("email.portalBooking.payToConfirmOnline"),
                )
            };
            let cta_url = if anonymous { &pay_url } else { &view_url };
            (
                locale.format(
                    "email.portalBooking.pendingSubject",
                    &[("hotel", &hotel), ("booking", booking_number)],
                ),
                locale
                    .message("email.portalBooking.pendingHeading")
                    .to_string(),
                locale.format(
                    "email.portalBooking.pendingPreheader",
                    &[("hotel", &hotel), ("booking", booking_number)],
                ),
                format!(
                    "<p>{}</p><p>{}</p>",
                    locale.format("email.greeting", &[("name", &html_escape(guest_name))]),
                    locale.format(
                        "email.portalBooking.pendingIntroHtml",
                        &[("booking", &html_escape(booking_number))],
                    ),
                ),
                closing_html,
                format!(
                    "{}\n{}",
                    locale.format("email.greeting", &[("name", guest_name)]),
                    locale.format(
                        "email.portalBooking.pendingIntroText",
                        &[("booking", booking_number)],
                    ),
                ),
                closing_text,
                Cta {
                    label: locale.message("email.cta.completePayment"),
                    url: cta_url,
                },
            )
        };

    let inner_html = format!("{intro_html}{details}{closing_html}");
    let inner_text = format!(
        "{intro_text}\n\n{}\n\n{closing_text}",
        locale.format(
            "email.portalBooking.detailsText",
            &[
                ("booking", booking_number),
                ("room", room_type_name),
                ("checkIn", &stay_in),
                ("checkOut", &stay_out),
                ("total", &total_label),
            ],
        ),
    );
    let rendered = email_layout::render_with_season(
        GuestEmail {
            locale,
            preheader: &preheader,
            heading: &heading,
            inner_html: &inner_html,
            inner_text: &inner_text,
            cta: Some(cta),
        },
        seasonal_theme,
    );
    (subject, rendered.html, rendered.text)
}

#[cfg(test)]
mod tourism_tax_tests {
    use super::*;

    #[test]
    fn local_and_blank_tourism_types_are_not_charged() {
        assert_eq!(
            tourism_tax_for_type("local", 3, Decimal::from(10)),
            Decimal::ZERO
        );
        assert_eq!(
            tourism_tax_for_type("", 3, Decimal::from(10)),
            Decimal::ZERO
        );
        assert_eq!(
            tourism_tax_for_type("LOCAL", 1, Decimal::from(10)),
            Decimal::ZERO
        );
    }

    #[test]
    fn foreign_guests_pay_the_nightly_rate_times_nights() {
        assert_eq!(
            tourism_tax_for_type("foreign", 2, Decimal::from(10)),
            Decimal::from(20)
        );
        assert_eq!(
            tourism_tax_for_type("Foreign", 1, Decimal::from(10)),
            Decimal::from(10)
        );
    }

    #[test]
    fn a_zero_night_stay_still_bills_one_night_of_tourism_tax() {
        assert_eq!(
            tourism_tax_for_type("foreign", 0, Decimal::from(10)),
            Decimal::from(10)
        );
    }

    #[test]
    fn guest_facing_total_adds_tourism_tax_on_top_of_the_room_total() {
        let room = Decimal::from(250);
        let tax = tourism_tax_for_type("foreign", 2, Decimal::from(10));
        assert_eq!(room + tax, Decimal::from(270));
        assert_eq!(
            room + tourism_tax_for_type("local", 2, Decimal::from(10)),
            room
        );
    }
}

#[cfg(test)]
mod anonymous_access_token_expiry_tests {
    use super::*;

    fn at(date: &str) -> chrono::DateTime<chrono::Utc> {
        NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap()
            .and_utc()
    }

    fn day(date: &str) -> NaiveDate {
        NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn near_stay_keeps_the_flat_minimum() {
        // Arrival is soon, so 14 days already outlasts the verify window.
        let expiry = anonymous_access_token_expiry(at("2026-09-05"), day("2026-09-10"));
        assert_eq!(expiry, at("2026-09-05") + Duration::days(14));
    }

    #[test]
    fn distant_stay_holds_until_verify_can_reissue() {
        // Booked three months out: the token must survive until verify opens,
        // or the guest has no way to pay in between.
        let expiry = anonymous_access_token_expiry(at("2026-09-05"), day("2026-12-01"));
        assert_eq!(
            expiry,
            day("2026-11-24").and_hms_opt(0, 0, 0).unwrap().and_utc()
        );
    }

    #[test]
    fn the_two_windows_never_leave_a_gap() {
        let now = at("2026-09-05");
        for offset in [0_i64, 1, 7, 13, 14, 15, 30, 90] {
            let check_in = day("2026-09-05") + Duration::days(offset);
            let expiry = anonymous_access_token_expiry(now, check_in);
            let verify_opens = check_in.and_hms_opt(0, 0, 0).unwrap().and_utc()
                - Duration::days(VERIFY_REISSUE_WINDOW_DAYS);
            assert!(
                expiry >= verify_opens
                    || expiry >= check_in.and_hms_opt(0, 0, 0).unwrap().and_utc(),
                "gap for check-in in {offset} days: token dies {expiry}, verify opens {verify_opens}"
            );
        }
    }

    #[test]
    fn idempotent_retry_keeps_an_unexpired_deadline() {
        let now = at("2026-09-05");
        let stored = now + Duration::days(20);
        assert_eq!(
            replay_anonymous_access_token_expiry(now, day("2026-12-01"), Some(stored)),
            Some(stored)
        );
    }

    #[test]
    fn idempotent_retry_rejects_when_the_stored_deadline_is_gone_or_past() {
        let now = at("2026-09-05");
        let check_in = day("2026-12-01");
        assert_eq!(
            replay_anonymous_access_token_expiry(now, check_in, None),
            None
        );
        assert_eq!(
            replay_anonymous_access_token_expiry(now, check_in, Some(now - Duration::seconds(1))),
            None
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voucher(kind: &str, value: i64, cap: Option<i64>) -> VoucherPricing {
        VoucherPricing {
            voucher_id: 1,
            promotion_id: 2,
            promotion_name: "Deal".to_string(),
            discount_type: kind.to_string(),
            discount_value: Decimal::from(value),
            max_discount_amount: cap.map(Decimal::from),
            is_cancellable: true,
        }
    }

    #[test]
    fn percentage_voucher_is_capped() {
        let rates = vec![rate(10, 100)];
        let pricing = voucher_pricing(&rates, &[], &voucher("percentage", 25, Some(10))).unwrap();
        assert_eq!(pricing.discount, Decimal::from(10));
    }

    #[test]
    fn fixed_voucher_cannot_make_total_negative() {
        let rates = vec![rate(10, 100)];
        let pricing = voucher_pricing(&rates, &[], &voucher("fixed_amount", 250, None)).unwrap();
        assert_eq!(pricing.discount, Decimal::from(100));
    }

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 8, day).expect("valid test date")
    }

    fn rate(day: u32, amount: i64) -> NightlyRate {
        NightlyRate {
            date: date(day),
            rate_plan_code: "BASE".to_string(),
            amount: Decimal::from(amount),
            rule_id: None,
        }
    }

    #[test]
    fn complimentary_discount_uses_the_rate_of_each_comped_night() {
        // A weekend night costs more than a weekday night, so comping night 2
        // must credit 300 — not the 200 average of the three nights.
        let rates = vec![rate(10, 100), rate(11, 300), rate(12, 200)];
        assert_eq!(
            complimentary_discount(&rates, &[date(11)]),
            Decimal::from(300)
        );
    }

    #[test]
    fn complimentary_discount_ignores_dates_outside_the_quoted_nights() {
        let rates = vec![rate(10, 100), rate(11, 300)];
        assert_eq!(complimentary_discount(&rates, &[date(20)]), Decimal::ZERO);
    }

    #[test]
    fn credits_covering_every_night_leave_nothing_to_pay() {
        let rates = vec![rate(10, 100), rate(11, 300)];
        let settled = settlement(&rates, &[date(10), date(11)], None).unwrap();
        assert_eq!(settled.discount_amount, Decimal::from(400));
        assert_eq!(settled.total_amount, Decimal::ZERO);
    }

    #[test]
    fn percentage_voucher_discounts_only_what_credits_left_payable() {
        // 400 stay, one 300 night comped -> 100 payable, 25% off that is 25.
        let rates = vec![rate(10, 100), rate(11, 300)];
        let settled =
            settlement(&rates, &[date(11)], Some(&voucher("percentage", 25, None))).unwrap();
        assert_eq!(settled.discount_amount, Decimal::from(325));
        assert_eq!(settled.total_amount, Decimal::from(75));
    }

    #[test]
    fn credits_and_voucher_together_never_produce_a_negative_total() {
        let rates = vec![rate(10, 100), rate(11, 300)];
        let settled = settlement(
            &rates,
            &[date(11)],
            Some(&voucher("fixed_amount", 500, None)),
        )
        .unwrap();
        assert_eq!(settled.discount_amount, Decimal::from(400));
        assert_eq!(settled.total_amount, Decimal::ZERO);
    }

    #[test]
    fn a_stay_with_no_credits_prices_exactly_as_before() {
        let rates = vec![rate(10, 100), rate(11, 300)];
        let settled = settlement(&rates, &[], Some(&voucher("percentage", 10, None))).unwrap();
        assert_eq!(settled.discount_amount, Decimal::from(40));
        assert_eq!(settled.total_amount, Decimal::from(360));
    }

    #[test]
    fn voucher_allocations_reconcile_with_stay_totals() {
        // 600 stay: the 300 night comped, a 10% voucher on the 300 payable -> 30.
        let rates = vec![rate(10, 100), rate(11, 300), rate(12, 200)];
        let settled =
            settlement(&rates, &[date(11)], Some(&voucher("percentage", 10, None))).unwrap();
        let rows =
            nightly_redemption_allocations(&rates, &[date(11)], settled.voucher_pricing.as_ref());
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].gross_amount, Decimal::from(100));
        assert_eq!(rows[0].discount_amount, Decimal::from(10));
        assert_eq!(rows[0].net_amount, Decimal::from(90));
        // The comped night records its full rate as discount (settled by credits).
        assert_eq!(rows[1].gross_amount, Decimal::from(300));
        assert_eq!(rows[1].discount_amount, Decimal::from(300));
        assert_eq!(rows[1].net_amount, Decimal::ZERO);
        assert_eq!(rows[2].discount_amount, Decimal::from(20));
        let sum_discount: Decimal = rows.iter().map(|row| row.discount_amount).sum();
        let sum_net: Decimal = rows.iter().map(|row| row.net_amount).sum();
        assert_eq!(sum_discount, settled.discount_amount);
        assert_eq!(sum_net, settled.total_amount);
    }

    #[test]
    fn incomplete_profile_renders_as_422_with_missing_fields() {
        // ApiError has no status_code() helper — assert on the real rendered
        // response so this test tracks IntoResponse rather than a fabricated API.
        use axum::response::IntoResponse;

        let completion = ProfileCompletion {
            complete: false,
            missing_fields: vec!["phone"],
        };
        let error = profile_incomplete_error(completion);

        match &error {
            ApiError::ProfileIncomplete(fields) => {
                assert_eq!(fields, &vec!["phone".to_string()]);
            }
            other => panic!("expected ApiError::ProfileIncomplete, got {other:?}"),
        }

        let response = error.into_response();
        assert_eq!(
            response.status(),
            axum::http::StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    #[allow(unsafe_code)]
    #[test]
    fn anonymous_pending_mail_is_branded_and_tells_the_guest_how_to_pay() {
        unsafe {
            std::env::set_var("PUBLIC_BASE_URL", "https://saliminn.my");
            std::env::set_var("SMTP_FROM_NAME", "Salim Inn");
        }
        let (subject, html, text) = portal_booking_mail(PortalBookingMail {
            guest_name: "Paul <Wong>",
            booking_number: "BK-20260908-6eed1312",
            room_type_name: "Deluxe King",
            check_in: NaiveDate::from_ymd_opt(2026, 9, 8).unwrap(),
            check_out: NaiveDate::from_ymd_opt(2026, 9, 9).unwrap(),
            currency: "MYR",
            total: Decimal::ZERO,
            settled_by_credits: false,
            anonymous: true,
            access_token: Some("deadbeefcafebabe"),
            locale: crate::core::i18n::Locale::default_locale(),
        });
        assert!(subject.contains("Salim Inn"));
        assert!(subject.contains("BK-20260908-6eed1312"));
        assert!(html.contains("Salim Inn"));
        assert!(html.contains("<table"));
        assert!(html.contains("Deluxe King"));
        assert!(html.contains("08 Sep 2026"));
        assert!(html.contains("MYR 0.00"));
        assert!(html.contains("Complete payment"));
        assert!(html.contains("https://saliminn.my/guest-checkin/form?token=deadbeefcafebabe"));
        assert!(!html.contains("https://saliminn.my/guest-checkin\""));
        assert!(html.contains("Paul &lt;Wong&gt;"));
        assert!(!html.contains("Paul <Wong>"));
        assert!(text.contains("Salim Inn"));
        assert!(text.contains("Complete payment"));
        assert!(!text.contains("<table"));
        assert!(
            html.contains(
                "If this message is not in your Primary inbox, check Spam and Promotions"
            )
        );
        assert!(
            text.contains(
                "If this message is not in your Primary inbox, check Spam and Promotions"
            )
        );
    }

    #[allow(unsafe_code)]
    #[test]
    fn credit_settled_mail_is_a_confirmation_not_a_payment_nudge() {
        unsafe {
            std::env::set_var("PUBLIC_BASE_URL", "https://saliminn.my");
        }
        let (subject, html, _) = portal_booking_mail(PortalBookingMail {
            guest_name: "Guest",
            booking_number: "BK-1",
            room_type_name: "Deluxe King",
            check_in: NaiveDate::from_ymd_opt(2026, 9, 8).unwrap(),
            check_out: NaiveDate::from_ymd_opt(2026, 9, 9).unwrap(),
            currency: "MYR",
            total: Decimal::ZERO,
            settled_by_credits: true,
            anonymous: false,
            access_token: None,
            locale: crate::core::i18n::Locale::default_locale(),
        });
        assert!(subject.contains("confirmed"));
        assert!(html.contains("View your booking"));
        assert!(html.contains("https://saliminn.my/portal"));
        assert!(!html.contains("pending payment"));
    }

    #[test]
    fn range_rejects_span_over_31_dates() {
        let err = parse_online_inventory_range("2026-09-01", "2026-10-02")
            .expect_err("32-day span must fail");
        assert!(matches!(err, ApiError::BadRequest(_)));
    }

    #[test]
    fn range_accepts_31_date_span_and_rejects_inverted() {
        assert!(parse_online_inventory_range("2026-09-01", "2026-10-01").is_ok());
        assert!(parse_online_inventory_range("2026-10-01", "2026-09-01").is_err());
    }

    #[test]
    fn range_rejects_malformed_dates() {
        assert!(parse_online_inventory_range("01/09/2026", "2026-09-14").is_err());
        assert!(parse_online_inventory_range("2026-09-01", "tomorrow").is_err());
    }

    fn query(
        from: Option<&str>,
        to: Option<&str>,
        stay_date: Option<&str>,
    ) -> OnlineInventoryQuery {
        OnlineInventoryQuery {
            from: from.map(str::to_string),
            to: to.map(str::to_string),
            stay_date: stay_date.map(str::to_string),
        }
    }

    #[test]
    fn range_query_accepts_legacy_stay_date_alias() {
        // Deployed frontends predating the grid still send ?stay_date= — the
        // alias keeps them working until the new build ships.
        let (from, to) = resolve_online_inventory_range(&query(None, None, Some("2026-09-13")))
            .expect("stay_date must resolve to a one-day range");
        assert_eq!(from, NaiveDate::from_ymd_opt(2026, 9, 13).unwrap());
        assert_eq!(to, from);
    }

    #[test]
    fn range_query_requires_a_complete_form() {
        assert!(resolve_online_inventory_range(&query(Some("2026-09-01"), None, None)).is_err());
        assert!(resolve_online_inventory_range(&query(None, Some("2026-09-14"), None)).is_err());
        assert!(resolve_online_inventory_range(&query(None, None, None)).is_err());
        assert!(
            resolve_online_inventory_range(&query(
                Some("2026-09-01"),
                Some("2026-09-14"),
                Some("2026-09-13"),
            ))
            .is_err()
        );
        assert!(
            resolve_online_inventory_range(&query(Some("2026-09-01"), Some("2026-09-14"), None))
                .is_ok()
        );
    }

    fn bulk_cell(id: i64, date: &str) -> OnlineInventoryCellUpdate {
        OnlineInventoryCellUpdate {
            room_type_id: id,
            stay_date: date.to_string(),
            reset: false,
            walk_in_reserved_rooms: Some(1),
            online_booking_enabled: Some(true),
            custom_price: None,
            expected_updated_at: None,
        }
    }

    fn text(price: &str) -> CustomPriceInput {
        CustomPriceInput::Text(price.to_string())
    }

    #[test]
    fn bulk_rejects_empty_over_cap_and_duplicates() {
        assert!(resolve_bulk_cells(vec![]).is_err());
        let too_many: Vec<OnlineInventoryCellUpdate> = (0..=MAX_BULK_INVENTORY_CELLS)
            .map(|i| bulk_cell(i as i64, "2026-09-01"))
            .collect();
        assert!(resolve_bulk_cells(too_many).is_err());
        let dup = vec![bulk_cell(1, "2026-09-01"), bulk_cell(1, "2026-09-01")];
        assert!(resolve_bulk_cells(dup).is_err());
    }

    #[test]
    fn bulk_requires_all_fields_unless_reset_and_validates_values() {
        let mut missing = bulk_cell(1, "2026-09-01");
        missing.custom_price = None;
        missing.walk_in_reserved_rooms = None;
        assert!(resolve_bulk_cells(vec![missing]).is_err());

        let mut bad_price = bulk_cell(1, "2026-09-01");
        bad_price.custom_price = Some(text("0"));
        assert!(resolve_bulk_cells(vec![bad_price]).is_err());

        let mut reset = bulk_cell(1, "2026-09-01");
        reset.reset = true;
        reset.walk_in_reserved_rooms = None;
        reset.online_booking_enabled = None;
        assert!(resolve_bulk_cells(vec![reset]).is_ok());
    }

    #[test]
    fn inventory_fields_match_single_put_rules() {
        assert!(validate_inventory_fields(-1, None).is_err());
        assert!(validate_inventory_fields(0, Some(&text("0"))).is_err());
        assert_eq!(
            validate_inventory_fields(0, Some(&text("10.01"))).unwrap(),
            Some(Decimal::new(1001, 2))
        );
        assert!(validate_inventory_fields(0, Some(&text("10.001"))).is_err());
    }

    fn bad_request_message(result: Result<Decimal, ApiError>) -> String {
        match result {
            Err(ApiError::BadRequest(message)) => message,
            other => panic!("expected a 400, got {other:?}"),
        }
    }

    #[test]
    fn custom_price_accepts_plain_decimals_only() {
        for (raw, expected) in [
            ("150", Decimal::new(150, 0)),
            ("149.5", Decimal::new(1495, 1)),
            ("149.50", Decimal::new(14950, 2)),
            (" 99.99 ", Decimal::new(9999, 2)),
            ("10.500", Decimal::new(1050, 2)),
            ("0.01", Decimal::new(1, 2)),
        ] {
            assert_eq!(parse_custom_price(&text(raw)).unwrap(), expected, "{raw}");
        }
        for raw in [
            "1e3", "1E3", "1.5e2", "+150", "", ".5", "5.", "abc", "1,000", "NaN", "Infinity",
            "0x10",
        ] {
            assert!(
                bad_request_message(parse_custom_price(&text(raw))).contains("plain number"),
                "{raw:?} must be refused as a non-plain number"
            );
        }
        assert!(bad_request_message(parse_custom_price(&text("0"))).contains("greater than zero"));
        assert!(bad_request_message(parse_custom_price(&text("-5"))).contains("greater than zero"));
        assert!(
            bad_request_message(parse_custom_price(&text("199.999")))
                .contains("two decimal places")
        );
        assert!(bad_request_message(parse_custom_price(&text("100000000"))).contains("too large"));
    }

    #[test]
    fn custom_price_json_numbers_and_strings_deserialize_raw() {
        let cell: OnlineInventoryCellUpdate = serde_json::from_value(json!({
            "room_type_id": 1, "stay_date": "2026-12-08",
            "walk_in_reserved_rooms": 0, "online_booking_enabled": true,
            "custom_price": 175.5
        }))
        .unwrap();
        assert_eq!(
            parse_custom_price(cell.custom_price.as_ref().unwrap()).unwrap(),
            Decimal::new(1755, 1)
        );
        let cell: OnlineInventoryCellUpdate = serde_json::from_value(json!({
            "room_type_id": 1, "stay_date": "2026-12-08",
            "walk_in_reserved_rooms": 0, "online_booking_enabled": true,
            "custom_price": 1e3
        }))
        .unwrap();
        // serde_json renders the float 1e3 as "1000.0" — plain, so accepted.
        assert_eq!(
            parse_custom_price(cell.custom_price.as_ref().unwrap()).unwrap(),
            Decimal::new(1000, 0)
        );
        let cell: OnlineInventoryCellUpdate = serde_json::from_value(json!({
            "room_type_id": 1, "stay_date": "2026-12-08",
            "walk_in_reserved_rooms": 0, "online_booking_enabled": true,
            "custom_price": "1e3"
        }))
        .unwrap();
        assert!(parse_custom_price(cell.custom_price.as_ref().unwrap()).is_err());
    }

    #[test]
    fn expected_updated_at_distinguishes_absent_null_and_timestamp() {
        let base = json!({
            "room_type_id": 1, "stay_date": "2026-12-08", "reset": true
        });
        let absent: OnlineInventoryCellUpdate = serde_json::from_value(base.clone()).unwrap();
        assert_eq!(
            Precondition::from_request(absent.expected_updated_at),
            Precondition::Unchecked
        );

        let mut with_null = base.clone();
        with_null["expected_updated_at"] = serde_json::Value::Null;
        let null: OnlineInventoryCellUpdate = serde_json::from_value(with_null).unwrap();
        assert_eq!(
            Precondition::from_request(null.expected_updated_at),
            Precondition::Absent
        );

        let mut with_ts = base;
        with_ts["expected_updated_at"] = json!("2026-09-26T06:06:35.326671Z");
        let ts: OnlineInventoryCellUpdate = serde_json::from_value(with_ts).unwrap();
        let expected = DateTime::parse_from_rfc3339("2026-09-26T06:06:35.326671Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            Precondition::from_request(ts.expected_updated_at),
            Precondition::At(expected)
        );
    }

    #[tokio::test]
    async fn stale_inventory_error_is_a_409_listing_every_cell() {
        use axum::response::IntoResponse;
        let response = stale_inventory_error(vec![
            OnlineInventoryConflict {
                room_type_id: 1,
                stay_date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
            },
            OnlineInventoryConflict {
                room_type_id: 3,
                stay_date: NaiveDate::from_ymd_opt(2026, 12, 16).unwrap(),
            },
        ])
        .into_response();
        assert_eq!(response.status(), axum::http::StatusCode::CONFLICT);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["code"], "stale_write");
        assert_eq!(
            body["conflicts"],
            json!([
                { "room_type_id": 1, "stay_date": "2026-12-15" },
                { "room_type_id": 3, "stay_date": "2026-12-16" }
            ])
        );
    }
}

#[cfg(test)]
mod stay_for_room_tests {
    use super::*;
    use chrono::NaiveDate;

    fn stay(adults: i32, children: i32) -> ValidatedStay {
        ValidatedStay {
            check_in_date: NaiveDate::from_ymd_opt(2030, 1, 1).unwrap(),
            check_out_date: NaiveDate::from_ymd_opt(2030, 1, 2).unwrap(),
            adults,
            children,
        }
    }

    #[test]
    fn keeps_a_party_that_fits() {
        let s = stay_for_room(stay(2, 1), 4);
        assert_eq!((s.adults, s.children), (2, 1));
    }

    #[test]
    fn clamps_a_large_party_to_one_room() {
        let s = stay_for_room(stay(8, 0), 2);
        assert_eq!((s.adults, s.children), (2, 0));
        let s = stay_for_room(stay(3, 2), 4);
        assert_eq!((s.adults, s.children), (3, 1));
    }
}
