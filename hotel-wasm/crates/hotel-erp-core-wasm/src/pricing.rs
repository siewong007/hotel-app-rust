use std::collections::BTreeMap;
use std::fmt;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

const CENTS_SCALE: u32 = 2;

pub(crate) fn round_cents(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(CENTS_SCALE, RoundingStrategy::MidpointAwayFromZero)
}

pub(crate) fn to_f64(d: Decimal) -> f64 {
    round_cents(d).to_f64().unwrap_or(0.0)
}

pub(crate) fn format_cents(d: Decimal) -> String {
    format!("{:.2}", round_cents(d))
}

pub(crate) fn dec_from_f64_raw(v: f64) -> Decimal {
    if !v.is_finite() {
        return Decimal::ZERO;
    }
    format!("{v:.6}")
        .parse::<Decimal>()
        .unwrap_or(Decimal::ZERO)
}

/// Deserializes either a JSON string (`"108.05"`) or JSON number (`108.05`) directly into `Decimal`.
pub(crate) fn de_decimal_flexible<'de, D>(deserializer: D) -> Result<Decimal, D::Error>
where
    D: Deserializer<'de>,
{
    struct FlexVisitor;
    impl<'de> Visitor<'de> for FlexVisitor {
        type Value = Decimal;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a decimal string or number")
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Decimal, E> {
            Ok(Decimal::from(v))
        }
        fn visit_u64<E: de::Error>(self, v: u64) -> Result<Decimal, E> {
            Ok(Decimal::from(v))
        }
        fn visit_f64<E: de::Error>(self, v: f64) -> Result<Decimal, E> {
            if !v.is_finite() {
                return Err(E::custom(
                    "non-finite float cannot be represented as Decimal",
                ));
            }
            Ok(dec_from_f64_raw(v))
        }
        fn visit_str<E: de::Error>(self, v: &str) -> Result<Decimal, E> {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Ok(Decimal::ZERO);
            }
            trimmed
                .parse::<Decimal>()
                .map_err(|_| E::custom(format!("invalid decimal string: {v}")))
        }
    }
    deserializer.deserialize_any(FlexVisitor)
}

pub(crate) fn de_opt_decimal_flexible<'de, D>(deserializer: D) -> Result<Option<Decimal>, D::Error>
where
    D: Deserializer<'de>,
{
    struct OptVisitor;
    impl<'de> Visitor<'de> for OptVisitor {
        type Value = Option<Decimal>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("null, a decimal string, or a number")
        }
        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_some<D2: Deserializer<'de>>(
            self,
            deserializer: D2,
        ) -> Result<Self::Value, D2::Error> {
            de_decimal_flexible(deserializer).map(Some)
        }
    }
    deserializer.deserialize_option(OptVisitor)
}

#[derive(Deserialize)]
#[serde(transparent)]
struct FlexItem(#[serde(deserialize_with = "de_decimal_flexible")] Decimal);

pub(crate) fn de_decimal_vec_flexible<'de, D>(deserializer: D) -> Result<Vec<Decimal>, D::Error>
where
    D: Deserializer<'de>,
{
    struct VecVisitor;
    impl<'de> Visitor<'de> for VecVisitor {
        type Value = Vec<Decimal>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a sequence of decimal strings or numbers")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0));
            while let Some(item) = seq.next_element::<FlexItem>()? {
                out.push(item.0);
            }
            Ok(out)
        }
    }
    deserializer.deserialize_seq(VecVisitor)
}

pub(crate) fn de_decimal_map_flexible<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, Decimal>, D::Error>
where
    D: Deserializer<'de>,
{
    struct MapVisitor;
    impl<'de> Visitor<'de> for MapVisitor {
        type Value = BTreeMap<String, Decimal>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a map of date keys to decimal strings or numbers")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut out = BTreeMap::new();
            while let Some((k, v)) = map.next_entry::<String, FlexItem>()? {
                out.insert(k, v.0);
            }
            Ok(out)
        }
    }
    deserializer.deserialize_map(MapVisitor)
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChargesInput {
    pub check_in_date: String,
    pub check_out_date: String,
    pub post_type: Option<String>,
    pub status: Option<String>,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub price_per_night: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub room_price: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub total_amount: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub service_tax_rate: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub tourism_tax_rate: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub tourism_tax_amount: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub extra_bed_charge: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub discount_amount: Decimal,
    pub deposit_paid: bool,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub deposit_amount: Decimal,
    pub is_complimentary: bool,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub complimentary_nights: Decimal,
    pub complimentary_start_date: Option<String>,
    pub complimentary_end_date: Option<String>,
    pub guest_tourism_type: Option<String>,
    pub is_tourist: bool,
    #[serde(default, deserialize_with = "de_decimal_map_flexible")]
    pub daily_rates: BTreeMap<String, Decimal>,
    #[serde(default, deserialize_with = "de_decimal_map_flexible")]
    pub editable_daily_rates: BTreeMap<String, Decimal>,
    #[serde(default, deserialize_with = "de_decimal_vec_flexible")]
    pub nightly_service_tax_rates: Vec<Decimal>,
    #[serde(default, deserialize_with = "de_decimal_vec_flexible")]
    pub nightly_tourism_tax_rates: Vec<Decimal>,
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

    let tax_rate = round_cents(input.service_tax_rate) / Decimal::from(100);
    let tax_multiplier = Decimal::ONE + tax_rate;

    let mut tax_inclusive_price = round_cents(input.price_per_night);
    if tax_inclusive_price.is_zero() {
        tax_inclusive_price = round_cents(input.room_price);
    }
    if tax_inclusive_price.is_zero() && nights > 0 {
        tax_inclusive_price = round_cents(round_cents(input.total_amount) / nights_dec);
    }

    let rates_map: Option<&BTreeMap<String, Decimal>> = if !input.editable_daily_rates.is_empty() {
        Some(&input.editable_daily_rates)
    } else if !input.daily_rates.is_empty() {
        Some(&input.daily_rates)
    } else {
        None
    };

    let gross_room_subtotal = if let Some(map) = rates_map {
        map.values()
            .fold(Decimal::ZERO, |acc, &v| acc + round_cents(v))
    } else {
        round_cents(tax_inclusive_price * nights_dec)
    };

    let complimentary_nights = input.complimentary_nights.max(Decimal::ZERO);
    let is_fully_comp = input.status.as_deref() == Some("fully_complimentary")
        || (input.is_complimentary && complimentary_nights >= nights_dec);

    let mut complimentary_deduction = Decimal::ZERO;
    if is_fully_comp {
        complimentary_deduction = gross_room_subtotal;
    } else if complimentary_nights > Decimal::ZERO {
        if let (Some(map), Some(cs_raw), Some(ce_raw), Some(start_day)) = (
            rates_map,
            input.complimentary_start_date.as_deref(),
            input.complimentary_end_date.as_deref(),
            parse_ymd_days(&input.check_in_date),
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
                    ranged_sum += round_cents(val);
                    matched += 1;
                }
            }
            if matched > 0 {
                complimentary_deduction = ranged_sum;
            } else {
                let per_night = round_cents(gross_room_subtotal / nights_dec);
                complimentary_deduction = round_cents(per_night * complimentary_nights);
            }
        } else {
            let per_night = round_cents(gross_room_subtotal / nights_dec);
            complimentary_deduction = round_cents(per_night * complimentary_nights);
        }
    }
    complimentary_deduction = complimentary_deduction
        .min(gross_room_subtotal)
        .max(Decimal::ZERO);

    let after_comp = (gross_room_subtotal - complimentary_deduction).max(Decimal::ZERO);
    let discount_amount = round_cents(input.discount_amount)
        .max(Decimal::ZERO)
        .min(after_comp);
    let room_subtotal = (after_comp - discount_amount).max(Decimal::ZERO);

    let (room_charges, service_tax) = if input.nightly_service_tax_rates.is_empty() {
        let rc = if tax_multiplier.is_zero() {
            Decimal::ZERO
        } else {
            round_cents(room_subtotal / tax_multiplier)
        };
        (rc, round_cents(room_subtotal - rc))
    } else {
        let count = usize::try_from(nights.max(1)).unwrap_or(1);
        let mut net_sum = Decimal::ZERO;
        let mut remaining_gross = room_subtotal;
        for idx in 0..count {
            let night_gross = if idx + 1 == count {
                remaining_gross
            } else {
                let share = round_cents(room_subtotal / Decimal::from(count as i64));
                remaining_gross -= share;
                share
            };
            let rate_pct = input
                .nightly_service_tax_rates
                .get(idx)
                .or_else(|| input.nightly_service_tax_rates.last())
                .copied()
                .unwrap_or(input.service_tax_rate)
                .max(Decimal::ZERO);
            let mult = Decimal::ONE + (round_cents(rate_pct) / Decimal::from(100));
            let night_net = if mult.is_zero() {
                night_gross
            } else {
                round_cents(night_gross / mult)
            };
            net_sum += night_net;
        }
        (net_sum, round_cents(room_subtotal - net_sum))
    };

    let room_card_deposit = if input.deposit_paid {
        round_cents(input.deposit_amount)
    } else {
        Decimal::ZERO
    };

    let is_foreign = input.guest_tourism_type.as_deref() == Some("foreign") || input.is_tourist;
    let tourism_tax = if is_foreign && input.status.as_deref() != Some("fully_complimentary") {
        let override_tax = round_cents(input.tourism_tax_amount);
        if override_tax > Decimal::ZERO {
            override_tax
        } else if !input.nightly_tourism_tax_rates.is_empty() {
            let billable_n = usize::try_from(
                (nights_dec - complimentary_nights)
                    .max(Decimal::ZERO)
                    .ceil()
                    .to_i64()
                    .unwrap_or(0),
            )
            .unwrap_or(0);
            let mut sum = Decimal::ZERO;
            for idx in 0..billable_n {
                let rate = input
                    .nightly_tourism_tax_rates
                    .get(idx)
                    .or_else(|| input.nightly_tourism_tax_rates.last())
                    .copied()
                    .unwrap_or(input.tourism_tax_rate)
                    .max(Decimal::ZERO);
                sum += round_cents(rate);
            }
            round_cents(sum)
        } else {
            let billable = (nights_dec - complimentary_nights).max(Decimal::ZERO);
            round_cents(round_cents(input.tourism_tax_rate) * billable)
        }
    } else {
        Decimal::ZERO
    };

    let extra_bed_incl = round_cents(input.extra_bed_charge);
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
    #[serde(deserialize_with = "de_decimal_vec_flexible")]
    pub nightly_gross: Vec<Decimal>,
    pub kind: String,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub value: Decimal,
    #[serde(default, deserialize_with = "de_opt_decimal_flexible")]
    pub cap: Option<Decimal>,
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
        .map(|&v| round_cents(v).max(Decimal::ZERO))
        .collect();
    let total_gross: Decimal = rounded_gross.iter().copied().sum();
    let val = round_cents(input.value).max(Decimal::ZERO);
    let raw_discount = match input.kind.as_str() {
        "percentage" => {
            let pct = input.value.max(Decimal::ZERO).min(Decimal::from(100));
            round_cents(total_gross * pct / Decimal::from(100))
        }
        "fixed" => val,
        other => return Err(format!("unknown discount kind: {other}")),
    };
    let capped = match input.cap {
        Some(c) => raw_discount.min(round_cents(c).max(Decimal::ZERO)),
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
    #[serde(default, deserialize_with = "de_decimal_vec_flexible")]
    pub room_nightly_rates: Vec<Decimal>,
    #[serde(default, deserialize_with = "de_opt_decimal_flexible")]
    pub custom_rate_per_night: Option<Decimal>,
    pub room_count: Option<u32>,
    pub is_hourly: bool,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub service_tax_rate: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub tourism_tax_rate: Decimal,
    pub is_tourist: bool,
    pub is_complimentary: bool,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub extra_bed_charge: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub discount_amount: Decimal,
    pub deposit_paid: bool,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub deposit_amount: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub amount_paid: Decimal,
    #[serde(default, deserialize_with = "de_decimal_vec_flexible")]
    pub nightly_service_tax_rates: Vec<Decimal>,
    #[serde(default, deserialize_with = "de_decimal_vec_flexible")]
    pub nightly_tourism_tax_rates: Vec<Decimal>,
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
        round_cents(round_cents(custom).max(Decimal::ZERO) * Decimal::from(room_count))
    } else if !input.room_nightly_rates.is_empty() {
        input
            .room_nightly_rates
            .iter()
            .fold(Decimal::ZERO, |acc, &v| {
                acc + round_cents(v).max(Decimal::ZERO)
            })
    } else {
        Decimal::ZERO
    };

    let room_subtotal = if input.is_complimentary {
        Decimal::ZERO
    } else {
        round_cents(nightly_room_total * billable_dec)
    };
    let discount_amount = round_cents(input.discount_amount)
        .max(Decimal::ZERO)
        .min(room_subtotal);
    let net_room = (room_subtotal - discount_amount).max(Decimal::ZERO);

    let tourism_tax = if input.is_tourist && !input.is_complimentary {
        if !input.nightly_tourism_tax_rates.is_empty() {
            let billable_n = usize::try_from(billable_nights.max(0)).unwrap_or(0);
            let mut sum = Decimal::ZERO;
            for idx in 0..billable_n {
                let rate = input
                    .nightly_tourism_tax_rates
                    .get(idx)
                    .or_else(|| input.nightly_tourism_tax_rates.last())
                    .copied()
                    .unwrap_or(input.tourism_tax_rate)
                    .max(Decimal::ZERO);
                sum += round_cents(rate);
            }
            round_cents(sum * Decimal::from(room_count))
        } else {
            round_cents(
                round_cents(input.tourism_tax_rate).max(Decimal::ZERO)
                    * billable_dec
                    * Decimal::from(room_count),
            )
        }
    } else {
        Decimal::ZERO
    };

    let extra_bed_charge = round_cents(input.extra_bed_charge).max(Decimal::ZERO);
    let total_amount = net_room + tourism_tax + extra_bed_charge;

    let taxable_subtotal = net_room + extra_bed_charge;
    let (tax_exclusive, service_tax) = if input.nightly_service_tax_rates.is_empty() {
        let tax_mult = Decimal::ONE + (round_cents(input.service_tax_rate) / Decimal::from(100));
        let ex = if tax_mult.is_zero() {
            Decimal::ZERO
        } else {
            round_cents(taxable_subtotal / tax_mult)
        };
        (ex, round_cents(taxable_subtotal - ex))
    } else {
        let count = usize::try_from(billable_nights.max(1)).unwrap_or(1);
        let mut net_sum = Decimal::ZERO;
        let mut remaining_gross = taxable_subtotal;
        for idx in 0..count {
            let night_gross = if idx + 1 == count {
                remaining_gross
            } else {
                let share = round_cents(taxable_subtotal / Decimal::from(count as i64));
                remaining_gross -= share;
                share
            };
            let rate_pct = input
                .nightly_service_tax_rates
                .get(idx)
                .or_else(|| input.nightly_service_tax_rates.last())
                .copied()
                .unwrap_or(input.service_tax_rate)
                .max(Decimal::ZERO);
            let mult = Decimal::ONE + (round_cents(rate_pct) / Decimal::from(100));
            net_sum += if mult.is_zero() {
                night_gross
            } else {
                round_cents(night_gross / mult)
            };
        }
        (net_sum, round_cents(taxable_subtotal - net_sum))
    };

    let paid = round_cents(input.amount_paid).max(Decimal::ZERO);
    let deposit_credit = if input.deposit_paid {
        round_cents(input.deposit_amount).max(Decimal::ZERO)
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
    SetEnabled {
        enabled: bool,
    },
    SetHold {
        rooms: i32,
    },
    SetPrice {
        price: String,
    },
    AdjustPricePercent {
        #[serde(deserialize_with = "de_decimal_flexible")]
        percent: Decimal,
    },
    AdjustPriceAmount {
        amount: String,
    },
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
                let factor = Decimal::ONE + (*percent / Decimal::from(100));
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SumMoneyInput {
    #[serde(default, deserialize_with = "de_decimal_vec_flexible")]
    pub values: Vec<Decimal>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MoneySumOutput {
    pub total: f64,
    pub total_formatted: String,
}

pub fn sum_money(values: &[Decimal]) -> MoneySumOutput {
    let total = round_cents(
        values
            .iter()
            .fold(Decimal::ZERO, |acc, &v| acc + round_cents(v)),
    );
    MoneySumOutput {
        total: to_f64(total),
        total_formatted: format_cents(total),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveTaxInput {
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub amount: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub service_tax_rate: Decimal,
    #[serde(default, deserialize_with = "de_decimal_flexible")]
    pub tourism_tax_rate: Decimal,
    #[serde(default)]
    pub nights: i64,
    #[serde(default)]
    pub room_count: u32,
    #[serde(default)]
    pub is_tourist: bool,
    #[serde(default = "default_true")]
    pub tax_inclusive: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveTaxOutput {
    pub subtotal: f64,
    pub service_tax: f64,
    pub tourism_tax: f64,
    pub total: f64,
    pub subtotal_formatted: String,
    pub service_tax_formatted: String,
    pub tourism_tax_formatted: String,
    pub total_formatted: String,
}

pub fn calculate_effective_tax(input: &EffectiveTaxInput) -> EffectiveTaxOutput {
    let amount = round_cents(input.amount).max(Decimal::ZERO);
    let rate = input.service_tax_rate.max(Decimal::ZERO) / Decimal::from(100);
    let mult = Decimal::ONE + rate;
    let (subtotal, service_tax, room_incl) = if input.tax_inclusive {
        let ex = if mult.is_zero() {
            Decimal::ZERO
        } else {
            round_cents(amount / mult)
        };
        (ex, round_cents(amount - ex), amount)
    } else {
        let tax = round_cents(amount * rate);
        (amount, tax, round_cents(amount + tax))
    };
    let tourism_tax = if input.is_tourist && input.nights > 0 {
        let rooms = Decimal::from(input.room_count.max(1));
        round_cents(input.tourism_tax_rate.max(Decimal::ZERO) * Decimal::from(input.nights) * rooms)
    } else {
        Decimal::ZERO
    };
    let total = round_cents(room_incl + tourism_tax);
    EffectiveTaxOutput {
        subtotal: to_f64(subtotal),
        service_tax: to_f64(service_tax),
        tourism_tax: to_f64(tourism_tax),
        total: to_f64(total),
        subtotal_formatted: format_cents(subtotal),
        service_tax_formatted: format_cents(service_tax),
        tourism_tax_formatted: format_cents(tourism_tax),
        total_formatted: format_cents(total),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkRateRoomInput {
    pub room_type_id: i64,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub current_price: Decimal,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkRateProjectionInput {
    pub effective_from: String,
    pub effective_to: String,
    pub rooms: Vec<BulkRateRoomInput>,
    pub mode: String, // "set" | "adjust_percent" | "adjust_amount"
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub value: Decimal,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectedRoomRateOutput {
    pub room_type_id: i64,
    pub projected_price: f64,
    pub projected_price_formatted: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BulkRateProjectionOutput {
    pub days: i64,
    pub band_count: usize,
    pub valid: bool,
    pub items: Vec<ProjectedRoomRateOutput>,
    pub min_projected: f64,
    pub max_projected: f64,
}

pub fn project_bulk_rates(
    input: &BulkRateProjectionInput,
) -> Result<BulkRateProjectionOutput, String> {
    let raw_days = days_between_iso_dates(&input.effective_from, &input.effective_to);
    let days = if input.effective_from.is_empty() || input.effective_to.is_empty() {
        0
    } else if raw_days < 0 {
        return Ok(BulkRateProjectionOutput {
            days: 0,
            band_count: 0,
            valid: false,
            items: Vec::new(),
            min_projected: 0.0,
            max_projected: 0.0,
        });
    } else {
        raw_days + 1
    };

    let mut items = Vec::with_capacity(input.rooms.len());
    let mut min_p: Option<Decimal> = None;
    let mut max_p: Option<Decimal> = None;
    let mut all_positive = !input.rooms.is_empty() && days > 0;

    for r in &input.rooms {
        let base = round_cents(r.current_price).max(Decimal::ZERO);
        let projected = match input.mode.as_str() {
            "set" => round_cents(input.value),
            "adjust_percent" => {
                let factor = Decimal::ONE + (input.value / Decimal::from(100));
                round_cents(base * factor)
            }
            "adjust_amount" => round_cents(base + input.value),
            other => return Err(format!("unknown bulk rate projection mode: {other}")),
        };
        if projected <= Decimal::ZERO {
            all_positive = false;
        }
        min_p = Some(min_p.map_or(projected, |m| m.min(projected)));
        max_p = Some(max_p.map_or(projected, |m| m.max(projected)));
        items.push(ProjectedRoomRateOutput {
            room_type_id: r.room_type_id,
            projected_price: to_f64(projected),
            projected_price_formatted: format_cents(projected),
        });
    }

    Ok(BulkRateProjectionOutput {
        days,
        band_count: items.len(),
        valid: all_positive,
        items,
        min_projected: to_f64(min_p.unwrap_or(Decimal::ZERO)),
        max_projected: to_f64(max_p.unwrap_or(Decimal::ZERO)),
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelSourceNightInput {
    pub date: String,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub source_rate: Decimal,
    #[serde(default, deserialize_with = "de_opt_decimal_flexible")]
    pub selling_price: Option<Decimal>,
    #[serde(default, deserialize_with = "de_opt_decimal_flexible")]
    pub net_rate: Option<Decimal>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelPricingInput {
    pub nights: Vec<ChannelSourceNightInput>,
    #[serde(default, deserialize_with = "de_decimal_flexible")]
    pub markup_percent: Decimal,
    #[serde(default, deserialize_with = "de_decimal_flexible")]
    pub markup_fixed: Decimal,
    #[serde(default, deserialize_with = "de_decimal_flexible")]
    pub commission_percent: Decimal,
    #[serde(default)]
    pub pricing_model: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SimulatedChannelNightOutput {
    pub date: String,
    pub source_rate: f64,
    pub selling_price: f64,
    pub net_rate: f64,
    pub commission_amount: f64,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChannelPricingOutput {
    pub total_source: f64,
    pub total_selling: f64,
    pub total_net: f64,
    pub total_commission: f64,
    pub nights: Vec<SimulatedChannelNightOutput>,
}

pub fn simulate_channel_pricing(input: &ChannelPricingInput) -> ChannelPricingOutput {
    let markup_factor = Decimal::ONE + (input.markup_percent / Decimal::from(100));
    let comm_rate =
        (input.commission_percent.max(Decimal::ZERO) / Decimal::from(100)).min(Decimal::ONE);
    let mut total_source = Decimal::ZERO;
    let mut total_selling = Decimal::ZERO;
    let mut total_net = Decimal::ZERO;
    let mut total_commission = Decimal::ZERO;
    let mut nights = Vec::with_capacity(input.nights.len());

    let is_net_model = input.pricing_model.as_deref() == Some("net_rate");

    for n in &input.nights {
        let src = round_cents(n.source_rate).max(Decimal::ZERO);
        let net_first = is_net_model || (n.net_rate.is_some() && n.selling_price.is_none());
        let (selling, net) = if net_first {
            let net_val = match n.net_rate {
                Some(nr) => round_cents(nr).max(Decimal::ZERO),
                None => round_cents(src * markup_factor + input.markup_fixed).max(Decimal::ZERO),
            };
            let sell_val = match n.selling_price {
                Some(s) => round_cents(s).max(Decimal::ZERO),
                None => {
                    if comm_rate > Decimal::ZERO && comm_rate < Decimal::ONE {
                        round_cents(net_val / (Decimal::ONE - comm_rate))
                    } else {
                        net_val
                    }
                }
            };
            (sell_val, net_val)
        } else {
            let sell_val = match n.selling_price {
                Some(s) => round_cents(s).max(Decimal::ZERO),
                None => round_cents(src * markup_factor + input.markup_fixed).max(Decimal::ZERO),
            };
            let net_val = match n.net_rate {
                Some(nr) => round_cents(nr).max(Decimal::ZERO),
                None => round_cents(sell_val * (Decimal::ONE - comm_rate)),
            };
            (sell_val, net_val)
        };
        let comm = round_cents((selling - net).max(Decimal::ZERO));
        total_source += src;
        total_selling += selling;
        total_net += net;
        total_commission += comm;
        nights.push(SimulatedChannelNightOutput {
            date: n.date.clone(),
            source_rate: to_f64(src),
            selling_price: to_f64(selling),
            net_rate: to_f64(net),
            commission_amount: to_f64(comm),
        });
    }

    ChannelPricingOutput {
        total_source: to_f64(total_source),
        total_selling: to_f64(total_selling),
        total_net: to_f64(total_net),
        total_commission: to_f64(total_commission),
        nights,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(v: &str) -> Decimal {
        v.parse::<Decimal>().expect("valid test decimal")
    }

    fn base_input() -> ChargesInput {
        ChargesInput {
            check_in_date: "2026-07-10".to_string(),
            check_out_date: "2026-07-12".to_string(),
            post_type: None,
            status: Some("checked_in".to_string()),
            price_per_night: d("108.00"),
            room_price: d("0"),
            total_amount: d("216.00"),
            service_tax_rate: d("8"),
            tourism_tax_rate: d("10"),
            tourism_tax_amount: d("0"),
            extra_bed_charge: d("0"),
            discount_amount: d("0"),
            deposit_paid: false,
            deposit_amount: d("50"),
            is_complimentary: false,
            complimentary_nights: d("0"),
            complimentary_start_date: None,
            complimentary_end_date: None,
            guest_tourism_type: None,
            is_tourist: false,
            daily_rates: BTreeMap::new(),
            editable_daily_rates: BTreeMap::new(),
            nightly_service_tax_rates: Vec::new(),
            nightly_tourism_tax_rates: Vec::new(),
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
        inp.price_per_night = d("100.00");
        inp.service_tax_rate = d("6");
        let out = calculate_charges(&inp);
        assert_eq!(out.room_charges, 94.34);
        assert_eq!(out.service_tax, 5.66);
    }

    #[test]
    fn promotion_allocates_residual_backward() {
        let res = calculate_promotion(&PromotionInput {
            nightly_gross: vec![d("100"), d("100"), d("100")],
            kind: "fixed".to_string(),
            value: d("10"),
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
            room_nightly_rates: vec![d("108"), d("216")],
            custom_rate_per_night: None,
            room_count: Some(2),
            is_hourly: false,
            service_tax_rate: d("8"),
            tourism_tax_rate: d("10"),
            is_tourist: true,
            is_complimentary: false,
            extra_bed_charge: d("54"),
            discount_amount: d("0"),
            deposit_paid: false,
            deposit_amount: d("0"),
            amount_paid: d("100"),
            nightly_service_tax_rates: Vec::new(),
            nightly_tourism_tax_rates: Vec::new(),
        });
        assert_eq!(q.nights, 2);
        assert_eq!(q.room_subtotal, 648.0);
        assert_eq!(q.tourism_tax, 40.0);
        assert_eq!(q.total_amount, 742.0);
        assert_eq!(q.balance_due, 642.0);
    }

    #[test]
    fn parses_flexible_string_or_number_money_and_calculates_sum_tax_channel_rates() {
        let q: StayQuoteInput = serde_json::from_str(
            r#"{"checkInDate":"2026-12-06","checkOutDate":"2026-12-07","roomNightlyRates":["108.05",200],"isHourly":false,"serviceTaxRate":"8","tourismTaxRate":10,"isTourist":false,"isComplimentary":false,"extraBedCharge":"0","discountAmount":"0","depositPaid":false,"depositAmount":0,"amountPaid":"0.10"}"#,
        )
        .expect("flexible decimal deserialize");
        let out = calculate_stay_quote(&q);
        assert_eq!(out.room_subtotal, 308.05);
        assert_eq!(out.balance_due, 307.95);

        let sum = sum_money(&[d("0.1"), d("0.2")]);
        assert_eq!(sum.total, 0.3);
        assert_eq!(sum.total_formatted, "0.30");

        let tax = calculate_effective_tax(&EffectiveTaxInput {
            amount: d("216.00"),
            service_tax_rate: d("8"),
            tourism_tax_rate: d("10"),
            nights: 2,
            room_count: 1,
            is_tourist: true,
            tax_inclusive: true,
        });
        assert_eq!(tax.subtotal, 200.0);
        assert_eq!(tax.service_tax, 16.0);
        assert_eq!(tax.tourism_tax, 20.0);
        assert_eq!(tax.total, 236.0);

        let ch = simulate_channel_pricing(&ChannelPricingInput {
            nights: vec![ChannelSourceNightInput {
                date: "2026-12-06".into(),
                source_rate: d("100.00"),
                selling_price: None,
                net_rate: None,
            }],
            markup_percent: d("15"),
            markup_fixed: d("5"),
            commission_percent: d("18"),
            pricing_model: None,
        });
        assert_eq!(ch.total_selling, 120.0);
        assert_eq!(ch.total_commission, 21.6);
        assert_eq!(ch.total_net, 98.4);

        let bulk = project_bulk_rates(&BulkRateProjectionInput {
            effective_from: "2026-12-01".into(),
            effective_to: "2026-12-03".into(),
            rooms: vec![BulkRateRoomInput {
                room_type_id: 1,
                current_price: d("100.00"),
            }],
            mode: "adjust_percent".into(),
            value: d("10"),
        })
        .expect("bulk projection");
        assert!(bulk.valid);
        assert_eq!(bulk.days, 3);
        assert_eq!(bulk.items[0].projected_price_formatted, "110.00");
    }

    #[test]
    fn supports_adr018_per_night_tax_schedules_and_net_rate_channel_model() {
        let mut inp = base_input();
        inp.price_per_night = d("106.00");
        inp.total_amount = d("214.00");
        inp.is_tourist = true;
        inp.nightly_service_tax_rates = vec![d("6"), d("8")];
        inp.nightly_tourism_tax_rates = vec![d("10"), d("15")];
        let charges = calculate_charges(&inp);
        // 2 * 106 = 212 room_subtotal => night1: 106/1.06 = 100.00 (tax 6.00), night2: 106/1.08 = 98.15 (tax 7.85)
        assert_eq!(charges.room_charges, 198.15);
        assert_eq!(charges.service_tax, 13.85);
        assert_eq!(charges.tourism_tax, 25.0);

        let net_ch = simulate_channel_pricing(&ChannelPricingInput {
            nights: vec![ChannelSourceNightInput {
                date: "2026-12-06".into(),
                source_rate: d("100.00"),
                selling_price: None,
                net_rate: Some(d("82.00")),
            }],
            markup_percent: d("0"),
            markup_fixed: d("0"),
            commission_percent: d("18"),
            pricing_model: Some("net_rate".to_string()),
        });
        assert_eq!(net_ch.total_net, 82.0);
        assert_eq!(net_ch.total_selling, 100.0);
        assert_eq!(net_ch.total_commission, 18.0);
    }
}
