use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::Value;

use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;

pub const VALID_UTILITY_TYPES: &[&str] = &[
    "electricity",
    "water",
    "gas",
    "internet",
    "chilled_water",
    "solar",
    "waste",
];

pub const VALID_UNITS: &[&str] = &["kWh", "m3", "L", "GB"];

pub const VALID_SCOPES: &[&str] = &["property", "zone", "floor", "room"];

pub const VALID_BILL_STATUSES: &[&str] = &["pending", "approved", "paid", "overdue", "cancelled"];

#[derive(Debug, Clone, Deserialize)]
pub struct TariffTier {
    #[serde(alias = "max_units", alias = "to")]
    pub up_to: Option<Decimal>,
    #[serde(alias = "rate", alias = "unit_rate")]
    pub rate_per_unit: Decimal,
}

pub fn normalize_utility_type(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_UTILITY_TYPES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid utility_type '{}'. Expected one of: {}",
            raw.trim(),
            VALID_UTILITY_TYPES.join(", ")
        )))
    }
}

pub fn normalize_unit(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    for &unit in VALID_UNITS {
        if unit.eq_ignore_ascii_case(trimmed) {
            return Ok(unit.to_string());
        }
    }
    Err(ApiError::BadRequest(format!(
        "Invalid unit '{trimmed}'. Expected one of: {}",
        VALID_UNITS.join(", ")
    )))
}

pub fn normalize_scope(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_SCOPES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid scope '{}'. Expected one of: {}",
            raw.trim(),
            VALID_SCOPES.join(", ")
        )))
    }
}

pub fn normalize_bill_status(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_BILL_STATUSES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid bill status '{}'. Expected one of: {}",
            raw.trim(),
            VALID_BILL_STATUSES.join(", ")
        )))
    }
}

pub fn sanitize_code(raw: &str, field: &str, max_len: usize) -> Result<String, ApiError> {
    let clean: String = Sanitizer::sanitize_header_line(raw)
        .to_ascii_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean.is_empty() || clean.len() > max_len {
        return Err(ApiError::BadRequest(format!(
            "{field} must be 1 to {max_len} alphanumeric/dash/underscore characters"
        )));
    }
    Ok(clean)
}

pub fn sanitize_required_line(
    raw: &str,
    field: &str,
    max_chars: usize,
) -> Result<String, ApiError> {
    let clean = Sanitizer::sanitize_header_line(raw);
    let len = clean.chars().count();
    if len == 0 || len > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field} must be between 1 and {max_chars} characters"
        )));
    }
    Ok(clean)
}

pub fn sanitize_optional_line(
    raw: Option<&str>,
    field: &str,
    max_chars: usize,
) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let clean = Sanitizer::sanitize_header_line(raw);
    if clean.is_empty() {
        return Ok(None);
    }
    if clean.chars().count() > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field} must be {max_chars} characters or fewer"
        )));
    }
    Ok(Some(clean))
}

pub fn sanitize_optional_notes(raw: Option<&str>) -> Option<String> {
    raw.map(|s| Sanitizer::sanitize_notes(s).trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn sanitize_optional_currency(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let upper = raw.to_ascii_uppercase();
    if upper.len() != 3 || !upper.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(ApiError::BadRequest(
            "currency must be a 3-letter ISO currency code".to_string(),
        ));
    }
    Ok(Some(upper))
}

pub fn sanitize_photo_url(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.starts_with('/') {
        if trimmed.starts_with("/uploads/")
            && !trimmed.contains("..")
            && !trimmed.chars().any(|c| {
                c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '\\')
            })
        {
            return Ok(Some(trimmed.to_string()));
        }
        return Err(ApiError::BadRequest("Invalid photo_url".to_string()));
    }
    Sanitizer::sanitize_http_url(trimmed)
        .map(Some)
        .ok_or_else(|| ApiError::BadRequest("Invalid photo_url".to_string()))
}

pub fn sanitize_idempotency_key(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if raw.len() > 128 || raw.chars().any(char::is_control) {
        return Err(ApiError::BadRequest(
            "idempotency_key must be at most 128 printable characters".to_string(),
        ));
    }
    Ok(Some(raw.to_string()))
}

pub fn validate_non_negative(val: Decimal, field: &str) -> Result<Decimal, ApiError> {
    if val < Decimal::ZERO {
        return Err(ApiError::BadRequest(format!(
            "{field} must be non-negative"
        )));
    }
    Ok(val)
}

pub fn validate_tax_rate(val: Decimal) -> Result<Decimal, ApiError> {
    if val < Decimal::ZERO || val > Decimal::ONE {
        return Err(ApiError::BadRequest(
            "tax_rate must be a decimal fraction between 0 and 1 (e.g. 0.06 for 6%)".to_string(),
        ));
    }
    Ok(val)
}

pub fn parse_and_validate_tiers(raw: &Value) -> Result<Vec<TariffTier>, ApiError> {
    let arr = raw.as_array().ok_or_else(|| {
        ApiError::BadRequest("tier_config_json must be a JSON array of tier objects".to_string())
    })?;
    let mut tiers = Vec::with_capacity(arr.len());
    let mut prev_bound: Option<Decimal> = None;
    let mut saw_unbounded = false;

    for (idx, item) in arr.iter().enumerate() {
        if saw_unbounded {
            return Err(ApiError::BadRequest(
                "tier_config_json cannot have tiers after an unbounded tier".to_string(),
            ));
        }
        let tier: TariffTier = serde_json::from_value(item.clone()).map_err(|_| {
            ApiError::BadRequest(format!(
                "tier_config_json[{idx}] must have numeric rate_per_unit (or rate) and optional up_to"
            ))
        })?;
        if tier.rate_per_unit < Decimal::ZERO {
            return Err(ApiError::BadRequest(format!(
                "tier_config_json[{idx}].rate_per_unit must be non-negative"
            )));
        }
        match tier.up_to {
            Some(bound) => {
                if bound <= Decimal::ZERO {
                    return Err(ApiError::BadRequest(format!(
                        "tier_config_json[{idx}].up_to must be greater than 0"
                    )));
                }
                if let Some(prev) = prev_bound
                    && bound <= prev
                {
                    return Err(ApiError::BadRequest(
                        "tier_config_json up_to bounds must be strictly increasing".to_string(),
                    ));
                }
                prev_bound = Some(bound);
            }
            None => {
                saw_unbounded = true;
            }
        }
        tiers.push(tier);
    }

    Ok(tiers)
}

/// Calculate estimated cost (including tax, rounded to 2 decimal places) for
/// `consumption` under a tariff with optional progressive slab tiers.
pub fn compute_estimated_cost(
    consumption: Decimal,
    rate_per_unit: Decimal,
    tax_rate: Decimal,
    tier_config_json: &Value,
) -> Decimal {
    if consumption <= Decimal::ZERO {
        return Decimal::ZERO.round_dp(2);
    }

    let tiers = parse_and_validate_tiers(tier_config_json).unwrap_or_default();
    let subtotal = if tiers.is_empty() {
        consumption * rate_per_unit
    } else {
        let mut remaining = consumption;
        let mut prev_limit = Decimal::ZERO;
        let mut acc = Decimal::ZERO;

        for tier in &tiers {
            if remaining <= Decimal::ZERO {
                break;
            }
            match tier.up_to {
                Some(limit) => {
                    let width = (limit - prev_limit).max(Decimal::ZERO);
                    let slab_units = remaining.min(width);
                    acc += slab_units * tier.rate_per_unit;
                    remaining -= slab_units;
                    prev_limit = limit;
                }
                None => {
                    acc += remaining * tier.rate_per_unit;
                    remaining = Decimal::ZERO;
                }
            }
        }

        if remaining > Decimal::ZERO {
            acc += remaining * rate_per_unit;
        }
        acc
    };

    (subtotal * (Decimal::ONE + tax_rate)).round_dp(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).expect("valid decimal literal")
    }

    #[test]
    fn computes_flat_and_tiered_costs_with_tax() {
        // Flat rate: 100 kWh * 0.50 = 50.00; + 6% tax = 53.00
        let flat = compute_estimated_cost(d("100"), d("0.50"), d("0.06"), &json!([]));
        assert_eq!(flat, d("53.00"));

        // Tiered slabs:
        //   0..100 @ 0.40 = 40.00
        //   100..300 @ 0.55 -> 150 * 0.55 = 82.50
        //   subtotal = 122.50; * 1.06 = 129.85
        let tiers = json!([
            { "up_to": 100, "rate": 0.40 },
            { "up_to": 300, "rate": 0.55 },
            { "up_to": null, "rate": 0.70 }
        ]);
        let tiered = compute_estimated_cost(d("250"), d("0.50"), d("0.06"), &tiers);
        assert_eq!(tiered, d("129.85"));

        // Exceeding finite slabs falls back to base rate_per_unit
        let finite_only = json!([
            { "max_units": 100, "rate_per_unit": 0.40 }
        ]);
        // 100 * 0.40 + 50 * 0.60 = 70.00
        assert_eq!(
            compute_estimated_cost(d("150"), d("0.60"), d("0"), &finite_only),
            d("70.00")
        );
    }

    #[test]
    fn validates_tier_ordering_and_bounds() {
        assert!(
            parse_and_validate_tiers(&json!([
                { "up_to": 100, "rate": 0.40 },
                { "up_to": 100, "rate": 0.50 }
            ]))
            .is_err()
        );
        assert!(
            parse_and_validate_tiers(&json!([
                { "up_to": null, "rate": 0.40 },
                { "up_to": 200, "rate": 0.50 }
            ]))
            .is_err()
        );
        assert!(parse_and_validate_tiers(&json!([{ "up_to": 50, "rate": -1 }])).is_err());
    }

    #[test]
    fn rejects_bad_photo_urls_and_units() {
        assert!(sanitize_photo_url(Some("javascript:alert(1)")).is_err());
        assert!(sanitize_photo_url(Some("/uploads/../secret")).is_err());
        assert_eq!(
            sanitize_photo_url(Some("/uploads/public/meter.jpg")).expect("valid upload url"),
            Some("/uploads/public/meter.jpg".to_string())
        );
        assert_eq!(normalize_unit("kwh").expect("kWh"), "kWh");
        assert_eq!(normalize_unit("M3").expect("m3"), "m3");
        assert!(normalize_unit("gallons").is_err());
    }
}
