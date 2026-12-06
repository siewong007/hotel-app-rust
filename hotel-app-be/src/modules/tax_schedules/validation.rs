//! Validation rules for effective-dated tax rate schedules.

use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;
use chrono::NaiveDate;
use rust_decimal::Decimal;

pub const TAX_CODE_SERVICE: &str = "SERVICE_TAX";
pub const TAX_CODE_TOURISM: &str = "TOURISM_TAX";
pub const RATE_TYPE_PERCENTAGE: &str = "percentage";
pub const RATE_TYPE_FIXED_PER_NIGHT: &str = "fixed_per_night";

pub fn normalize_tax_code(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim().to_ascii_uppercase();
    match trimmed.as_str() {
        TAX_CODE_SERVICE | TAX_CODE_TOURISM => Ok(trimmed),
        _ => Err(ApiError::BadRequest(
            "tax_code must be 'SERVICE_TAX' or 'TOURISM_TAX'".to_string(),
        )),
    }
}

pub fn expected_rate_type(tax_code: &str) -> &'static str {
    if tax_code == TAX_CODE_SERVICE {
        RATE_TYPE_PERCENTAGE
    } else {
        RATE_TYPE_FIXED_PER_NIGHT
    }
}

pub fn legacy_setting_key(tax_code: &str) -> Option<&'static str> {
    match tax_code {
        TAX_CODE_SERVICE => Some("service_tax_rate"),
        TAX_CODE_TOURISM => Some("tourism_tax_rate"),
        _ => None,
    }
}

pub fn validate_rate_type_for_tax_code(
    tax_code: &str,
    rate_type: Option<&str>,
) -> Result<String, ApiError> {
    let expected = expected_rate_type(tax_code);
    if let Some(raw) = rate_type {
        let normalized = raw.trim().to_ascii_lowercase();
        if normalized != expected {
            return Err(ApiError::BadRequest(format!(
                "rate_type for '{tax_code}' must be '{expected}'"
            )));
        }
    }
    Ok(expected.to_string())
}

pub fn validate_rate(rate_type: &str, rate: Decimal) -> Result<Decimal, ApiError> {
    if rate < Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "Tax rate must be non-negative".to_string(),
        ));
    }
    if rate_type == RATE_TYPE_PERCENTAGE && rate > Decimal::from(100) {
        return Err(ApiError::BadRequest(
            "Service tax percentage must be between 0 and 100".to_string(),
        ));
    }
    if rate_type == RATE_TYPE_FIXED_PER_NIGHT && rate > Decimal::from(1000) {
        return Err(ApiError::BadRequest(
            "Tourism tax rate must be between 0 and 1000".to_string(),
        ));
    }
    Ok(rate.round_dp(4))
}

pub fn validate_name(raw: &str) -> Result<String, ApiError> {
    let clean = Sanitizer::sanitize_text(raw).trim().to_string();
    if clean.is_empty() {
        return Err(ApiError::BadRequest(
            "Schedule name is required".to_string(),
        ));
    }
    if clean.chars().count() > 120 {
        return Err(ApiError::BadRequest(
            "Schedule name must not exceed 120 characters".to_string(),
        ));
    }
    Ok(clean)
}

pub fn validate_notes(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    match raw {
        None => Ok(None),
        Some(text) => {
            let clean = Sanitizer::sanitize_text(text).trim().to_string();
            if clean.is_empty() {
                Ok(None)
            } else if clean.chars().count() > 1000 {
                Err(ApiError::BadRequest(
                    "Notes must not exceed 1000 characters".to_string(),
                ))
            } else {
                Ok(Some(clean))
            }
        }
    }
}

pub fn validate_effective_window(from: NaiveDate, to: Option<NaiveDate>) -> Result<(), ApiError> {
    if let Some(end) = to
        && end < from
    {
        return Err(ApiError::BadRequest(
            "effective_to must be on or after effective_from".to_string(),
        ));
    }
    Ok(())
}
