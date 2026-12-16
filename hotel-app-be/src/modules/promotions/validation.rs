use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;

use super::lifecycle;
use super::models::PromotionInput;
use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;

pub const PROMOTION_KINDS: &[&str] = &["deal", "voucher"];
pub const DISCOUNT_TYPES: &[&str] = &["percentage", "fixed_amount"];
pub const VOUCHER_STATUSES: &[&str] = &["available", "redeemed", "revoked"];
pub const VOUCHER_KINDS: &[&str] = &["promo", "gift_card", "stored_value"];
pub const STACKING_MODES: &[&str] = &["exclusive", "stackable_with_loyalty", "stackable"];
pub const PROMOTION_OBJECTIVES: &[&str] = &[
    "occupancy",
    "acquisition",
    "retention",
    "upsell",
    "loyalty",
    "other",
];

#[derive(Debug, Clone)]
pub struct PromotionDraft {
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub terms: Option<String>,
    pub promotion_kind: String,
    pub discount_type: String,
    pub discount_value: Decimal,
    pub max_discount_amount: Option<Decimal>,
    pub currency: String,
    pub claim_starts_at: Option<DateTime<Utc>>,
    pub claim_ends_at: Option<DateTime<Utc>>,
    pub stay_starts_on: Option<NaiveDate>,
    pub stay_ends_on: Option<NaiveDate>,
    pub min_nights: Option<i32>,
    pub max_nights: Option<i32>,
    pub min_subtotal: Option<Decimal>,
    pub claim_limit: Option<i64>,
    pub per_guest_limit: i32,
    pub is_public: bool,
    pub is_cancellable: bool,
    pub room_type_ids: Vec<i64>,
    pub internal_code: Option<String>,
    pub objective: Option<String>,
    pub booking_channel_ids: Vec<i64>,
    pub loyalty_tier_ids: Vec<i64>,
}

/// Patch 0007 promotion fields kept separate from [`PromotionDraft`] so
/// existing callers constructing `PromotionDraft` literals keep compiling.
#[derive(Debug, Clone)]
pub struct PromotionRuleExtras {
    pub budget_cap: Option<Decimal>,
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
}

impl Default for PromotionRuleExtras {
    fn default() -> Self {
        Self {
            budget_cap: None,
            auto_pause_on_budget: false,
            stacking_mode: "exclusive".to_string(),
            exclusion_group: None,
            advance_booking_min_days: None,
            advance_booking_max_days: None,
            allowed_checkin_days: Vec::new(),
            allowed_stay_days: Vec::new(),
            cloned_from_id: None,
            rate_plan_ids: Vec::new(),
            excluded_promotion_ids: Vec::new(),
        }
    }
}

pub fn normalized_choice(value: &str) -> String {
    value.trim().to_ascii_lowercase().replace([' ', '-'], "_")
}

/// Admin list filter: accepts a stored status or a derived lifecycle value
/// (`scheduled`/`live`/`expired`). The service maps the result through
/// [`lifecycle::lifecycle_clause`].
pub fn validate_lifecycle_filter(value: &str) -> Result<String, ApiError> {
    let value = normalized_choice(value);
    if lifecycle::LIFECYCLES.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(ApiError::BadRequest(
            "Unsupported campaign lifecycle filter".to_string(),
        ))
    }
}

pub fn validate_voucher_status(value: &str) -> Result<String, ApiError> {
    let value = normalized_choice(value);
    if VOUCHER_STATUSES.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(ApiError::BadRequest(
            "Unsupported voucher status".to_string(),
        ))
    }
}

fn sanitize_required_text(
    value: &str,
    field: &str,
    min: usize,
    max: usize,
) -> Result<String, ApiError> {
    let value = Sanitizer::sanitize_notes(value).trim().to_string();
    let len = value.chars().count();
    if len < min || len > max {
        return Err(ApiError::BadRequest(format!(
            "{field} must be between {min} and {max} characters"
        )));
    }
    Ok(value)
}

fn sanitize_optional_text(
    value: Option<String>,
    field: &str,
    max: usize,
) -> Result<Option<String>, ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = Sanitizer::sanitize_notes(&value).trim().to_string();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > max {
        return Err(ApiError::BadRequest(format!(
            "{field} cannot exceed {max} characters"
        )));
    }
    Ok(Some(value))
}

pub fn normalize_slug(value: &str) -> Result<String, ApiError> {
    let value = value.trim().to_ascii_lowercase();
    let value = value.trim_matches('-');
    if value.len() < 3
        || value.len() > 80
        || !value.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
    {
        return Err(ApiError::BadRequest(
            "Promotion slug must use 3-80 lowercase letters, numbers, or hyphens".to_string(),
        ));
    }
    Ok(value.to_string())
}

pub fn normalize_voucher_code(value: &str) -> Result<String, ApiError> {
    let value = value.trim().to_ascii_uppercase().replace([' ', '-'], "");
    if value.len() < 8
        || value.len() > 64
        || !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
    {
        return Err(ApiError::BadRequest(
            "Voucher code must use 8-64 letters or numbers".to_string(),
        ));
    }
    Ok(value)
}

fn normalize_internal_code(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = value.trim().to_ascii_uppercase();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > 64
        || !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(ApiError::BadRequest(
            "Internal code must use up to 64 letters, numbers, hyphens, or underscores".to_string(),
        ));
    }
    Ok(Some(value))
}

fn validate_objective(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = normalized_choice(&value);
    if value.is_empty() {
        return Ok(None);
    }
    if PROMOTION_OBJECTIVES.contains(&value.as_str()) {
        Ok(Some(value))
    } else {
        Err(ApiError::BadRequest(
            "Unsupported campaign objective".to_string(),
        ))
    }
}

pub fn validate_voucher_kind(value: &str) -> Result<String, ApiError> {
    let value = normalized_choice(value);
    if VOUCHER_KINDS.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(ApiError::BadRequest("Unsupported voucher kind".to_string()))
    }
}

pub fn normalize_voucher_prefix(value: &str) -> Result<String, ApiError> {
    let value = value.trim().to_ascii_uppercase().replace([' ', '-'], "");
    if value.is_empty()
        || value.len() > 16
        || !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
    {
        return Err(ApiError::BadRequest(
            "Voucher prefix must use 1-16 letters or numbers".to_string(),
        ));
    }
    Ok(value)
}

fn validate_stacking_mode(value: Option<String>) -> Result<String, ApiError> {
    let Some(value) = value else {
        return Ok("exclusive".to_string());
    };
    let value = normalized_choice(&value);
    if value.is_empty() {
        return Ok("exclusive".to_string());
    }
    if STACKING_MODES.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(ApiError::BadRequest(
            "Unsupported promotion stacking mode".to_string(),
        ))
    }
}

fn validate_day_list(value: Option<Vec<i16>>, field: &str) -> Result<Vec<i16>, ApiError> {
    let mut days = value.unwrap_or_default();
    if days.iter().any(|day| *day < 1 || *day > 7) {
        return Err(ApiError::BadRequest(format!(
            "{field} values must use ISO weekdays 1 (Monday) through 7 (Sunday)"
        )));
    }
    days.sort_unstable();
    days.dedup();
    Ok(days)
}

pub fn validate_bulk_voucher_ids(ids: Vec<i64>) -> Result<Vec<i64>, ApiError> {
    let mut ids = validate_id_list(Some(ids), "voucher id")?;
    if ids.is_empty() || ids.len() > 500 {
        return Err(ApiError::BadRequest(
            "Bulk voucher operations require between 1 and 500 voucher IDs".to_string(),
        ));
    }
    ids.shrink_to_fit();
    Ok(ids)
}

pub fn validate_id_list(value: Option<Vec<i64>>, field: &str) -> Result<Vec<i64>, ApiError> {
    let mut ids = value.unwrap_or_default();
    if ids.iter().any(|id| *id <= 0) {
        return Err(ApiError::BadRequest(format!("Invalid {field}")));
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

pub fn decimal_from_f64(value: f64, field: &str) -> Result<Decimal, ApiError> {
    if !value.is_finite() {
        return Err(ApiError::BadRequest(format!(
            "{field} must be a finite number"
        )));
    }
    value
        .to_string()
        .parse::<Decimal>()
        .map_err(|_| ApiError::BadRequest(format!("Invalid {field}")))
}

pub fn validate_promotion_input(input: PromotionInput) -> Result<PromotionDraft, ApiError> {
    let (draft, _) = validate_promotion_input_full(input)?;
    Ok(draft)
}

pub fn validate_promotion_input_full(
    input: PromotionInput,
) -> Result<(PromotionDraft, PromotionRuleExtras), ApiError> {
    let promotion_kind = normalized_choice(&input.promotion_kind);
    if !PROMOTION_KINDS.contains(&promotion_kind.as_str()) {
        return Err(ApiError::BadRequest(
            "Unsupported promotion kind".to_string(),
        ));
    }
    let discount_type = normalized_choice(&input.discount_type);
    if !DISCOUNT_TYPES.contains(&discount_type.as_str()) {
        return Err(ApiError::BadRequest(
            "Unsupported discount type".to_string(),
        ));
    }
    let discount_value = decimal_from_f64(input.discount_value, "discount value")?;
    if discount_value <= Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "Discount value must be greater than zero".to_string(),
        ));
    }
    if discount_type == "percentage" && discount_value > Decimal::new(100, 0) {
        return Err(ApiError::BadRequest(
            "Percentage discounts cannot exceed 100".to_string(),
        ));
    }
    let max_discount_amount = input
        .max_discount_amount
        .map(|value| decimal_from_f64(value, "maximum discount"))
        .transpose()?;
    if max_discount_amount.is_some_and(|value| value <= Decimal::ZERO) {
        return Err(ApiError::BadRequest(
            "Maximum discount must be greater than zero".to_string(),
        ));
    }
    if discount_type == "fixed_amount" && max_discount_amount.is_some() {
        return Err(ApiError::BadRequest(
            "A maximum discount is only available for percentage promotions".to_string(),
        ));
    }
    let min_subtotal = input
        .min_subtotal
        .map(|value| decimal_from_f64(value, "minimum subtotal"))
        .transpose()?
        .unwrap_or(Decimal::ZERO);
    if min_subtotal < Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "Minimum subtotal cannot be negative".to_string(),
        ));
    }
    let min_nights = input.min_nights.unwrap_or(1);
    if min_nights < 1 || input.max_nights.is_some_and(|value| value < min_nights) {
        return Err(ApiError::BadRequest(
            "Invalid minimum or maximum stay length".to_string(),
        ));
    }
    if input.claim_limit.is_some_and(|value| value < 0) {
        return Err(ApiError::BadRequest(
            "Claim limit cannot be negative".to_string(),
        ));
    }
    let per_guest_limit = input.per_guest_limit.unwrap_or(1);
    if per_guest_limit != 1 {
        return Err(ApiError::BadRequest(
            "Per-guest limit is currently limited to one voucher per promotion".to_string(),
        ));
    }
    if input
        .claim_starts_at
        .zip(input.claim_ends_at)
        .is_some_and(|(start, end)| start >= end)
        || input
            .stay_starts_on
            .zip(input.stay_ends_on)
            .is_some_and(|(start, end)| start > end)
    {
        return Err(ApiError::BadRequest(
            "Promotion date windows are invalid".to_string(),
        ));
    }
    // The service fills a missing currency with the hotel's; MYR is only the
    // fallback for callers that skip it.
    let currency = input
        .currency
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "MYR".to_string());
    let currency = currency.trim().to_ascii_uppercase();
    if currency.len() != 3
        || !currency
            .chars()
            .all(|character| character.is_ascii_uppercase())
    {
        return Err(ApiError::BadRequest(
            "Currency must be a three-letter ISO code".to_string(),
        ));
    }
    let room_type_ids = validate_id_list(input.room_type_ids, "room type target")?;
    let booking_channel_ids =
        validate_id_list(input.booking_channel_ids, "booking channel target")?;
    let loyalty_tier_ids = validate_id_list(input.loyalty_tier_ids, "loyalty tier target")?;
    let rate_plan_ids = validate_id_list(input.rate_plan_ids, "rate plan target")?;
    let excluded_promotion_ids =
        validate_id_list(input.excluded_promotion_ids, "excluded promotion")?;

    let budget_cap = input
        .budget_cap
        .map(|value| decimal_from_f64(value, "budget cap"))
        .transpose()?;
    if budget_cap.is_some_and(|value| value <= Decimal::ZERO) {
        return Err(ApiError::BadRequest(
            "Budget cap must be greater than zero".to_string(),
        ));
    }
    let stacking_mode = validate_stacking_mode(input.stacking_mode)?;
    let exclusion_group = sanitize_optional_text(input.exclusion_group, "Exclusion group", 64)?;
    if input.advance_booking_min_days.is_some_and(|d| d < 0)
        || input.advance_booking_max_days.is_some_and(|d| d < 0)
        || input
            .advance_booking_min_days
            .zip(input.advance_booking_max_days)
            .is_some_and(|(min_d, max_d)| max_d < min_d)
    {
        return Err(ApiError::BadRequest(
            "Invalid advance booking day window".to_string(),
        ));
    }
    let allowed_checkin_days =
        validate_day_list(input.allowed_checkin_days, "allowed check-in days")?;
    let allowed_stay_days = validate_day_list(input.allowed_stay_days, "allowed stay days")?;
    if input.cloned_from_id.is_some_and(|id| id <= 0) {
        return Err(ApiError::BadRequest("Invalid cloned_from_id".to_string()));
    }

    let draft = PromotionDraft {
        slug: normalize_slug(&input.slug)?,
        name: sanitize_required_text(&input.name, "Promotion name", 2, 160)?,
        description: sanitize_optional_text(input.description, "Promotion description", 2_000)?,
        terms: sanitize_optional_text(input.terms, "Promotion terms", 4_000)?,
        promotion_kind,
        discount_type,
        discount_value,
        max_discount_amount,
        currency,
        claim_starts_at: input.claim_starts_at,
        claim_ends_at: input.claim_ends_at,
        stay_starts_on: input.stay_starts_on,
        stay_ends_on: input.stay_ends_on,
        min_nights: Some(min_nights),
        max_nights: input.max_nights,
        min_subtotal: Some(min_subtotal),
        claim_limit: input.claim_limit,
        per_guest_limit,
        is_public: input.is_public.unwrap_or(false),
        is_cancellable: input.is_cancellable.unwrap_or(true),
        room_type_ids,
        internal_code: normalize_internal_code(input.internal_code)?,
        objective: validate_objective(input.objective)?,
        booking_channel_ids,
        loyalty_tier_ids,
    };
    let extras = PromotionRuleExtras {
        budget_cap,
        auto_pause_on_budget: input.auto_pause_on_budget.unwrap_or(false),
        stacking_mode,
        exclusion_group,
        advance_booking_min_days: input.advance_booking_min_days,
        advance_booking_max_days: input.advance_booking_max_days,
        allowed_checkin_days,
        allowed_stay_days,
        cloned_from_id: input.cloned_from_id,
        rate_plan_ids,
        excluded_promotion_ids,
    };
    Ok((draft, extras))
}

pub fn sanitize_optional_reason(value: Option<String>) -> Result<Option<String>, ApiError> {
    sanitize_optional_text(value, "Reason", 1_000)
}

pub fn sanitize_optional_notes(value: Option<String>) -> Result<Option<String>, ApiError> {
    sanitize_optional_text(value, "Notes", 1_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_voucher_codes_without_preserving_separators() {
        assert_eq!(
            normalize_voucher_code(" vch-ab12 34cd ").unwrap(),
            "VCHAB1234CD"
        );
    }

    fn sample_input(slug: &str, discount_value: f64) -> PromotionInput {
        PromotionInput {
            slug: slug.to_string(),
            name: "Welcome deal".to_string(),
            description: None,
            terms: None,
            promotion_kind: "voucher".to_string(),
            discount_type: "percentage".to_string(),
            discount_value,
            max_discount_amount: None,
            currency: Some("USD".to_string()),
            claim_starts_at: None,
            claim_ends_at: None,
            stay_starts_on: None,
            stay_ends_on: None,
            min_nights: None,
            max_nights: None,
            min_subtotal: None,
            claim_limit: None,
            per_guest_limit: None,
            is_public: None,
            is_cancellable: None,
            room_type_ids: None,
            internal_code: None,
            objective: None,
            booking_channel_ids: None,
            loyalty_tier_ids: None,
            budget_cap: None,
            auto_pause_on_budget: None,
            stacking_mode: None,
            exclusion_group: None,
            advance_booking_min_days: None,
            advance_booking_max_days: None,
            allowed_checkin_days: None,
            allowed_stay_days: None,
            cloned_from_id: None,
            rate_plan_ids: None,
            excluded_promotion_ids: None,
            expected_version: None,
        }
    }

    #[test]
    fn rejects_percentage_above_one_hundred() {
        let input = sample_input("welcome-deal", 100.01);
        assert!(validate_promotion_input(input).is_err());
    }

    #[test]
    fn rejects_per_guest_limits_that_the_voucher_constraint_cannot_honor() {
        let mut input = sample_input("welcome-deal", 10.0);
        input.per_guest_limit = Some(2);

        assert!(validate_promotion_input(input).is_err());
    }

    #[test]
    fn defaults_an_omitted_minimum_stay_to_one_night() {
        let mut input = sample_input("one-night-default", 10.0);
        input.promotion_kind = "deal".to_string();
        input.is_public = Some(true);

        let draft = validate_promotion_input(input).unwrap();
        assert_eq!(draft.min_nights, Some(1));
        assert_eq!(draft.min_subtotal, Some(Decimal::ZERO));
    }
}
