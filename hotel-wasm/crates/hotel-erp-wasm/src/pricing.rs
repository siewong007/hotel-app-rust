use std::collections::BTreeMap;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

const CENTS_SCALE: u32 = 2;

pub(crate) fn round_cents(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(CENTS_SCALE, RoundingStrategy::MidpointAwayFromZero)
}

pub(crate) fn to_f64(d: Decimal) -> f64 {
    round_cents(d).to_f64().unwrap_or(0.0)
}

pub(crate) fn dec_from_f64(v: f64) -> Decimal {
    if !v.is_finite() {
        return Decimal::ZERO;
    }
    // Match `toFixed(6)` string normalization in money.ts for exact minor-unit rounding.
    let s = format!("{v:.6}");
    s.parse::<Decimal>()
        .map(round_cents)
        .unwrap_or(Decimal::ZERO)
}

pub(crate) fn parse_ymd_days(raw: &str) -> Option<i64> {
    let date_part = raw.split('T').next()?;
    let mut it = date_part.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    // Howard Hinnant civil-from-days inverse algorithm (exact proleptic Gregorian day count)
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

pub(crate) fn days_between_iso_dates(start: &str, end: &str) -> i64 {
    match (parse_ymd_days(start), parse_ymd_days(end)) {
        (Some(a), Some(b)) => b - a,
        _ => 0,
    }
}

pub(crate) fn format_days_to_ymd(days: i64) -> String {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let yr = y + i64::from(m <= 2);
    format!("{yr:04}-{m:02}-{d:02}")
}

fn parse_start_day(raw: &str) -> Option<i64> {
    let date_part = raw.split('T').next()?;
    let mut it = date_part.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChargesInput {
    pub check_in_date: String,
    pub check_out_date: String,
    pub post_type: Option<String>,
    pub status: Option<String>,
    pub price_per_night: f64,
    pub room_price: f64,
    pub total_amount: f64,
    pub service_tax_rate: f64,
    pub tourism_tax_rate: f64,
    pub tourism_tax_amount: f64,
    pub extra_bed_charge: f64,
    pub discount_amount: f64,
    pub deposit_paid: bool,
    pub deposit_amount: f64,
    pub is_complimentary: bool,
    pub complimentary_nights: f64,
    pub complimentary_start_date: Option<String>,
    pub complimentary_end_date: Option<String>,
    pub guest_tourism_type: Option<String>,
    pub is_tourist: bool,
    #[serde(default)]
    pub daily_rates: BTreeMap<String, f64>,
    #[serde(default)]
    pub editable_daily_rates: BTreeMap<String, f64>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChargesBreakdownOutput {
    pub room_charges: f64,
    pub room_card_deposit: f64,
    pub service_tax: f64,
    pub tourism_tax: f64,
    pub extra_bed_charge: f64,
    pub extra_bed_service_tax: f64,
    pub discount_amount: f64,
    pub complimentary_deduction: f64,
    pub subtotal: f64,
    pub deposit_refund: f64,
    pub grand_total: f64,
}

pub fn calculate_charges(input: &ChargesInput) -> ChargesBreakdownOutput {
    let raw_nights = days_between_iso_dates(&input.check_in_date, &input.check_out_date);
    let is_hourly = input.post_type.as_deref() == Some("hourly") || raw_nights <= 0;
    let nights = if is_hourly { 1 } else { raw_nights };
    let nights_dec = Decimal::from(nights);

    let tax_rate = dec_from_f64(input.service_tax_rate) / Decimal::from(100);
    let tax_multiplier = Decimal::ONE + tax_rate;

    let mut tax_inclusive_price = dec_from_f64(input.price_per_night);
    if tax_inclusive_price.is_zero() {
        tax_inclusive_price = dec_from_f64(input.room_price);
    }
    if tax_inclusive_price.is_zero() && nights > 0 {
        tax_inclusive_price = round_cents(dec_from_f64(input.total_amount) / nights_dec);
    }

    let rates_map: Option<&BTreeMap<String, f64>> = if !input.editable_daily_rates.is_empty() {
        Some(&input.editable_daily_rates)
    } else if !input.daily_rates.is_empty() {
        Some(&input.daily_rates)
    } else {
        None
    };

    let gross_room_subtotal = if let Some(map) = rates_map {
        map.values()
            .fold(Decimal::ZERO, |acc, &v| acc + dec_from_f64(v))
    } else {
        round_cents(tax_inclusive_price * nights_dec)
    };

    let complimentary_nights = input.complimentary_nights.max(0.0);
    let is_fully_comp = input.status.as_deref() == Some("fully_complimentary")
        || (input.is_complimentary && complimentary_nights >= (nights as f64));

    let mut complimentary_deduction = Decimal::ZERO;
    if is_fully_comp {
        complimentary_deduction = gross_room_subtotal;
    } else if complimentary_nights > 0.0 {
        let comp_dec = Decimal::try_from(complimentary_nights).unwrap_or(Decimal::ZERO);
        if let (Some(map), Some(cs_raw), Some(ce_raw), Some(start_day)) = (
            rates_map,
            input.complimentary_start_date.as_deref(),
            input.complimentary_end_date.as_deref(),
            parse_start_day(&input.check_in_date),
        ) {
            let cs = cs_raw.split('T').next().unwrap_or("");
            let ce = ce_raw.split('T').next().unwrap_or("");
            let mut ranged_sum = Decimal::ZERO;
            let mut matched = 0usize;
            for i in 0..nights {
                let key = format_days_to_ymd(start_day + i);
                if key.as_str() >= cs
                    && key.as_str() < ce
                    && let Some(&val) = map.get(&key)
                {
                    ranged_sum += dec_from_f64(val);
                    matched += 1;
                }
            }
            if matched > 0 {
                complimentary_deduction = ranged_sum;
            } else {
                let per_night = round_cents(gross_room_subtotal / nights_dec);
                complimentary_deduction = round_cents(per_night * comp_dec);
            }
        } else {
            let per_night = round_cents(gross_room_subtotal / nights_dec);
            complimentary_deduction = round_cents(per_night * comp_dec);
        }
    }
    complimentary_deduction = complimentary_deduction
        .min(gross_room_subtotal)
        .max(Decimal::ZERO);

    let after_comp = (gross_room_subtotal - complimentary_deduction).max(Decimal::ZERO);
    let discount_amount = dec_from_f64(input.discount_amount)
        .max(Decimal::ZERO)
        .min(after_comp);
    let room_subtotal = (after_comp - discount_amount).max(Decimal::ZERO);

    let room_charges = if tax_multiplier.is_zero() {
        Decimal::ZERO
    } else {
        round_cents(room_subtotal / tax_multiplier)
    };
    let service_tax = round_cents(room_subtotal - room_charges);

    let room_card_deposit = if input.deposit_paid {
        dec_from_f64(input.deposit_amount)
    } else {
        Decimal::ZERO
    };

    let is_foreign = input.guest_tourism_type.as_deref() == Some("foreign") || input.is_tourist;
    let tourism_tax = if is_foreign && input.status.as_deref() != Some("fully_complimentary") {
        let override_tax = dec_from_f64(input.tourism_tax_amount);
        if override_tax > Decimal::ZERO {
            override_tax
        } else {
            let billable = Decimal::try_from(((nights as f64) - complimentary_nights).max(0.0))
                .unwrap_or(Decimal::ZERO);
            round_cents(dec_from_f64(input.tourism_tax_rate) * billable)
        }
    } else {
        Decimal::ZERO
    };

    let extra_bed_incl = dec_from_f64(input.extra_bed_charge);
    let extra_bed_charge = if extra_bed_incl > Decimal::ZERO && !tax_multiplier.is_zero() {
        round_cents(extra_bed_incl / tax_multiplier)
    } else {
        Decimal::ZERO
    };
    let extra_bed_service_tax = round_cents(extra_bed_incl - extra_bed_charge);

    let subtotal =
        room_charges + service_tax + tourism_tax + extra_bed_charge + extra_bed_service_tax;

    ChargesBreakdownOutput {
        room_charges: to_f64(room_charges),
        room_card_deposit: to_f64(room_card_deposit),
        service_tax: to_f64(service_tax),
        tourism_tax: to_f64(tourism_tax),
        extra_bed_charge: to_f64(extra_bed_charge),
        extra_bed_service_tax: to_f64(extra_bed_service_tax),
        discount_amount: to_f64(discount_amount),
        complimentary_deduction: to_f64(complimentary_deduction),
        subtotal: to_f64(subtotal),
        deposit_refund: to_f64(room_card_deposit),
        grand_total: to_f64(subtotal),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromotionInput {
    pub nightly_gross: Vec<f64>,
    pub kind: String,
    pub value: f64,
    pub cap: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NightlyPromotionOutput {
    pub gross: f64,
    pub discount: f64,
    pub net: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromotionPricingOutput {
    pub gross: f64,
    pub discount: f64,
    pub net: f64,
    pub nights: Vec<NightlyPromotionOutput>,
}

pub fn calculate_promotion(input: &PromotionInput) -> Result<PromotionPricingOutput, String> {
    if input.nightly_gross.is_empty() {
        return Err("at least one nightly gross amount is required".to_string());
    }
    let rounded_gross: Vec<Decimal> = input
        .nightly_gross
        .iter()
        .map(|&v| dec_from_f64(v).max(Decimal::ZERO))
        .collect();
    let total_gross: Decimal = rounded_gross.iter().copied().sum();
    let val = dec_from_f64(input.value).max(Decimal::ZERO);
    let raw_discount = match input.kind.as_str() {
        "percentage" => {
            let pct = val.min(Decimal::from(100));
            round_cents(total_gross * pct / Decimal::from(100))
        }
        "fixed" => val,
        other => return Err(format!("unknown discount kind: {other}")),
    };
    let capped = match input.cap {
        Some(c) => raw_discount.min(dec_from_f64(c).max(Decimal::ZERO)),
        None => raw_discount,
    };
    let stay_discount = capped.min(total_gross).max(Decimal::ZERO);

    let mut nightly_discounts = Vec::with_capacity(rounded_gross.len());
    if total_gross.is_zero() || stay_discount.is_zero() {
        nightly_discounts.resize(rounded_gross.len(), Decimal::ZERO);
    } else {
        let mut allocated = Decimal::ZERO;
        for &g in &rounded_gross {
            let exact = (g * stay_discount) / total_gross;
            let trunc = exact.round_dp_with_strategy(CENTS_SCALE, RoundingStrategy::ToZero);
            let clamped = trunc.min(g);
            nightly_discounts.push(clamped);
            allocated += clamped;
        }
        let mut residual = stay_discount - allocated;
        let step = Decimal::new(1, CENTS_SCALE);
        for idx in (0..rounded_gross.len()).rev() {
            if residual <= Decimal::ZERO {
                break;
            }
            let headroom = rounded_gross[idx] - nightly_discounts[idx];
            if headroom > Decimal::ZERO {
                let add = residual.min(headroom);
                // Step by cents cleanly
                let cents = add.min(step.max(add));
                nightly_discounts[idx] += cents;
                residual -= cents;
            }
        }
    }

    let nights = rounded_gross
        .iter()
        .zip(nightly_discounts.iter())
        .map(|(&g, &d)| NightlyPromotionOutput {
            gross: to_f64(g),
            discount: to_f64(d),
            net: to_f64(g - d),
        })
        .collect();

    Ok(PromotionPricingOutput {
        gross: to_f64(total_gross),
        discount: to_f64(stay_discount),
        net: to_f64(total_gross - stay_discount),
        nights,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StayQuoteInput {
    pub check_in_date: String,
    pub check_out_date: String,
    #[serde(default)]
    pub room_nightly_rates: Vec<f64>,
    pub custom_rate_per_night: Option<f64>,
    pub room_count: Option<u32>,
    pub is_hourly: bool,
    pub service_tax_rate: f64,
    pub tourism_tax_rate: f64,
    pub is_tourist: bool,
    pub is_complimentary: bool,
    pub extra_bed_charge: f64,
    pub discount_amount: f64,
    pub deposit_paid: bool,
    pub deposit_amount: f64,
    pub amount_paid: f64,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StayQuoteOutput {
    pub nights: i64,
    pub billable_nights: i64,
    pub room_count: u32,
    pub nightly_room_total: f64,
    pub room_subtotal: f64,
    pub tourism_tax: f64,
    pub extra_bed_charge: f64,
    pub discount_amount: f64,
    pub total_amount: f64,
    pub tax_exclusive: f64,
    pub service_tax: f64,
    pub balance_due: f64,
}

pub fn calculate_stay_quote(input: &StayQuoteInput) -> StayQuoteOutput {
    let raw_nights = days_between_iso_dates(&input.check_in_date, &input.check_out_date);
    let nights = if input.is_hourly || raw_nights <= 0 {
        1
    } else {
        raw_nights
    };
    let billable_nights = if input.is_complimentary { 0 } else { nights };
    let billable_dec = Decimal::from(billable_nights);

    let inferred_rooms = u32::try_from(input.room_nightly_rates.len())
        .unwrap_or(1)
        .max(1);
    let room_count = input.room_count.unwrap_or(inferred_rooms).max(1);

    let nightly_room_total = if let Some(custom) = input.custom_rate_per_night {
        round_cents(dec_from_f64(custom).max(Decimal::ZERO) * Decimal::from(room_count))
    } else if !input.room_nightly_rates.is_empty() {
        input
            .room_nightly_rates
            .iter()
            .fold(Decimal::ZERO, |acc, &v| {
                acc + dec_from_f64(v).max(Decimal::ZERO)
            })
    } else {
        Decimal::ZERO
    };

    let room_subtotal = if input.is_complimentary {
        Decimal::ZERO
    } else {
        round_cents(nightly_room_total * billable_dec)
    };
    let discount_amount = dec_from_f64(input.discount_amount)
        .max(Decimal::ZERO)
        .min(room_subtotal);
    let net_room = (room_subtotal - discount_amount).max(Decimal::ZERO);

    let tourism_tax = if input.is_tourist && !input.is_complimentary {
        round_cents(
            dec_from_f64(input.tourism_tax_rate).max(Decimal::ZERO)
                * billable_dec
                * Decimal::from(room_count),
        )
    } else {
        Decimal::ZERO
    };

    let extra_bed_charge = dec_from_f64(input.extra_bed_charge).max(Decimal::ZERO);
    let total_amount = net_room + tourism_tax + extra_bed_charge;

    let tax_mult = Decimal::ONE + (dec_from_f64(input.service_tax_rate) / Decimal::from(100));
    let taxable_subtotal = net_room + extra_bed_charge;
    let tax_exclusive = if tax_mult.is_zero() {
        Decimal::ZERO
    } else {
        round_cents(taxable_subtotal / tax_mult)
    };
    let service_tax = round_cents(taxable_subtotal - tax_exclusive);

    let paid = dec_from_f64(input.amount_paid).max(Decimal::ZERO);
    let deposit_credit = if input.deposit_paid {
        dec_from_f64(input.deposit_amount).max(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };
    let _ = deposit_credit;
    let balance_due = (total_amount - paid).max(Decimal::ZERO);

    StayQuoteOutput {
        nights,
        billable_nights,
        room_count,
        nightly_room_total: to_f64(nightly_room_total),
        room_subtotal: to_f64(room_subtotal),
        tourism_tax: to_f64(tourism_tax),
        extra_bed_charge: to_f64(extra_bed_charge),
        discount_amount: to_f64(discount_amount),
        total_amount: to_f64(total_amount),
        tax_exclusive: to_f64(tax_exclusive),
        service_tax: to_f64(service_tax),
        balance_due: to_f64(balance_due),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkInventoryTargetInput {
    pub key: String,
    pub stay_date: String,
    pub online_booking_enabled: bool,
    pub walk_in_reserved_rooms: i32,
    pub custom_price: Option<String>,
    pub standard_price: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BulkInventoryActionInput {
    SetEnabled { enabled: bool },
    SetHold { rooms: i32 },
    SetPrice { price: String },
    AdjustPricePercent { percent: f64 },
    AdjustPriceAmount { amount: String },
    Reset,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkInventoryInput {
    pub targets: Vec<BulkInventoryTargetInput>,
    pub action: BulkInventoryActionInput,
    pub weekdays: Option<Vec<u8>>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BulkInventoryEditOutput {
    pub key: String,
    #[serde(rename = "type")]
    pub edit_type: String,
    pub online_booking_enabled: Option<bool>,
    pub walk_in_reserved_rooms: Option<i32>,
    pub custom_price: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BulkInventoryOutput {
    pub edits: Vec<BulkInventoryEditOutput>,
    pub skipped: usize,
}

/// Howard Hinnant weekday from Howard day number (`1970-01-01` = Thursday `3` in `0=Mon..6=Sun`).
fn weekday_mon0_from_iso(date: &str) -> Option<u8> {
    let days = parse_ymd_days(date)?;
    let wd = (days + 3).rem_euclid(7);
    u8::try_from(wd).ok()
}

pub fn project_bulk_inventory(input: &BulkInventoryInput) -> BulkInventoryOutput {
    let mut edits = Vec::with_capacity(input.targets.len());
    let mut skipped = 0usize;

    for target in &input.targets {
        if let Some(allowed) = &input.weekdays {
            let Some(wd) = weekday_mon0_from_iso(&target.stay_date) else {
                continue;
            };
            if !allowed.contains(&wd) {
                continue;
            }
        }

        match &input.action {
            BulkInventoryActionInput::Reset => {
                edits.push(BulkInventoryEditOutput {
                    key: target.key.clone(),
                    edit_type: "reset".to_string(),
                    online_booking_enabled: None,
                    walk_in_reserved_rooms: None,
                    custom_price: None,
                });
            }
            BulkInventoryActionInput::SetEnabled { enabled } => {
                edits.push(BulkInventoryEditOutput {
                    key: target.key.clone(),
                    edit_type: "set".to_string(),
                    online_booking_enabled: Some(*enabled),
                    walk_in_reserved_rooms: Some(target.walk_in_reserved_rooms),
                    custom_price: target.custom_price.clone(),
                });
            }
            BulkInventoryActionInput::SetHold { rooms } => {
                edits.push(BulkInventoryEditOutput {
                    key: target.key.clone(),
                    edit_type: "set".to_string(),
                    online_booking_enabled: Some(target.online_booking_enabled),
                    walk_in_reserved_rooms: Some((*rooms).max(0)),
                    custom_price: target.custom_price.clone(),
                });
            }
            BulkInventoryActionInput::SetPrice { price } => {
                edits.push(BulkInventoryEditOutput {
                    key: target.key.clone(),
                    edit_type: "set".to_string(),
                    online_booking_enabled: Some(target.online_booking_enabled),
                    walk_in_reserved_rooms: Some(target.walk_in_reserved_rooms),
                    custom_price: Some(price.clone()),
                });
            }
            BulkInventoryActionInput::AdjustPricePercent { percent } => {
                let effective_str = target
                    .custom_price
                    .as_deref()
                    .unwrap_or(&target.standard_price);
                let effective = effective_str
                    .trim()
                    .parse::<Decimal>()
                    .unwrap_or(Decimal::ZERO);
                let pct = dec_from_f64(*percent);
                let factor = Decimal::ONE + (pct / Decimal::from(100));
                let adjusted = round_cents(effective * factor);
                if adjusted <= Decimal::ZERO {
                    skipped += 1;
                    continue;
                }
                edits.push(BulkInventoryEditOutput {
                    key: target.key.clone(),
                    edit_type: "set".to_string(),
                    online_booking_enabled: Some(target.online_booking_enabled),
                    walk_in_reserved_rooms: Some(target.walk_in_reserved_rooms),
                    custom_price: Some(format!("{adjusted:.2}")),
                });
            }
            BulkInventoryActionInput::AdjustPriceAmount { amount } => {
                let effective_str = target
                    .custom_price
                    .as_deref()
                    .unwrap_or(&target.standard_price);
                let effective = effective_str
                    .trim()
                    .parse::<Decimal>()
                    .unwrap_or(Decimal::ZERO);
                let delta = amount.trim().parse::<Decimal>().unwrap_or(Decimal::ZERO);
                let adjusted = round_cents(effective + delta);
                if adjusted <= Decimal::ZERO {
                    skipped += 1;
                    continue;
                }
                edits.push(BulkInventoryEditOutput {
                    key: target.key.clone(),
                    edit_type: "set".to_string(),
                    online_booking_enabled: Some(target.online_booking_enabled),
                    walk_in_reserved_rooms: Some(target.walk_in_reserved_rooms),
                    custom_price: Some(format!("{adjusted:.2}")),
                });
            }
        }
    }

    BulkInventoryOutput { edits, skipped }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> ChargesInput {
        ChargesInput {
            check_in_date: "2026-07-10".to_string(),
            check_out_date: "2026-07-12".to_string(),
            post_type: None,
            status: Some("checked_in".to_string()),
            price_per_night: 108.0,
            room_price: 0.0,
            total_amount: 216.0,
            service_tax_rate: 8.0,
            tourism_tax_rate: 10.0,
            tourism_tax_amount: 0.0,
            extra_bed_charge: 0.0,
            discount_amount: 0.0,
            deposit_paid: false,
            deposit_amount: 50.0,
            is_complimentary: false,
            complimentary_nights: 0.0,
            complimentary_start_date: None,
            complimentary_end_date: None,
            guest_tourism_type: None,
            is_tourist: false,
            daily_rates: BTreeMap::new(),
            editable_daily_rates: BTreeMap::new(),
        }
    }

    #[test]
    fn splits_two_night_stay_without_rounding_leak() {
        let out = calculate_charges(&base_input());
        assert_eq!(out.room_charges, 200.0);
        assert_eq!(out.service_tax, 16.0);
        assert_eq!(out.grand_total, 216.0);
    }

    #[test]
    fn rounds_to_cent_preserving_tax_inclusive_total() {
        let mut inp = base_input();
        inp.check_out_date = "2026-07-11".to_string();
        inp.price_per_night = 100.0;
        inp.service_tax_rate = 6.0;
        let out = calculate_charges(&inp);
        assert_eq!(out.room_charges, 94.34);
        assert_eq!(out.service_tax, 5.66);
    }

    #[test]
    fn promotion_allocates_residual_backward() {
        let res = calculate_promotion(&PromotionInput {
            nightly_gross: vec![100.0, 100.0, 100.0],
            kind: "fixed".to_string(),
            value: 10.0,
            cap: None,
        })
        .expect("valid promotion");
        assert_eq!(res.discount, 10.0);
        assert_eq!(res.net, 290.0);
        assert_eq!(res.nights[0].discount, 3.33);
        assert_eq!(res.nights[1].discount, 3.33);
        assert_eq!(res.nights[2].discount, 3.34);
    }

    #[test]
    fn projects_bulk_inventory_with_weekdays_and_skip_guard() {
        let out = project_bulk_inventory(&BulkInventoryInput {
            weekdays: Some(vec![0]), // 2026-12-07 is Monday (0)
            action: BulkInventoryActionInput::AdjustPriceAmount {
                amount: "-50.00".into(),
            },
            targets: vec![
                BulkInventoryTargetInput {
                    key: "1:2026-12-07".into(),
                    stay_date: "2026-12-07".into(),
                    online_booking_enabled: true,
                    walk_in_reserved_rooms: 1,
                    custom_price: Some("120.00".into()),
                    standard_price: "100.00".into(),
                },
                BulkInventoryTargetInput {
                    key: "1:2026-12-08".into(),
                    stay_date: "2026-12-08".into(),
                    online_booking_enabled: true,
                    walk_in_reserved_rooms: 0,
                    custom_price: None,
                    standard_price: "100.00".into(),
                },
                BulkInventoryTargetInput {
                    key: "2:2026-12-07".into(),
                    stay_date: "2026-12-07".into(),
                    online_booking_enabled: true,
                    walk_in_reserved_rooms: 0,
                    custom_price: Some("40.00".into()),
                    standard_price: "40.00".into(),
                },
            ],
        });
        assert_eq!(out.skipped, 1);
        assert_eq!(out.edits.len(), 1);
        assert_eq!(out.edits[0].custom_price.as_deref(), Some("70.00"));
    }

    #[test]
    fn computes_multi_room_stay_quote() {
        let q = calculate_stay_quote(&StayQuoteInput {
            check_in_date: "2026-12-06".into(),
            check_out_date: "2026-12-08".into(),
            room_nightly_rates: vec![108.0, 216.0],
            custom_rate_per_night: None,
            room_count: Some(2),
            is_hourly: false,
            service_tax_rate: 8.0,
            tourism_tax_rate: 10.0,
            is_tourist: true,
            is_complimentary: false,
            extra_bed_charge: 54.0,
            discount_amount: 0.0,
            deposit_paid: false,
            deposit_amount: 0.0,
            amount_paid: 100.0,
        });
        assert_eq!(q.nights, 2);
        assert_eq!(q.room_subtotal, 648.0);
        assert_eq!(q.tourism_tax, 40.0);
        assert_eq!(q.total_amount, 742.0);
        assert_eq!(q.balance_due, 642.0);
    }
}
