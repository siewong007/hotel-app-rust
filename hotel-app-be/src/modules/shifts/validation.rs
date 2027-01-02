//! Pure validation and classification helpers for shifts.

use rust_decimal::Decimal;

use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;

pub const VALID_SHIFT_NAMES: &[&str] = &["morning", "afternoon", "night"];
pub const VALID_HANDOVER_CATEGORIES: &[&str] = &[
    "general",
    "vip",
    "arrival",
    "departure",
    "maintenance",
    "billing",
    "urgent",
];
pub const VALID_HANDOVER_PRIORITIES: &[&str] = &["low", "normal", "high", "urgent"];
pub const VALID_HANDOVER_STATUSES: &[&str] = &["open", "acknowledged", "resolved"];
pub const VALID_CASHIER_STATUSES: &[&str] = &["open", "closed", "verified"];

pub fn normalize_shift_name(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_SHIFT_NAMES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid shift_name '{}'. Expected one of: {}",
            raw.trim(),
            VALID_SHIFT_NAMES.join(", ")
        )))
    }
}

pub fn normalize_handover_category(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_HANDOVER_CATEGORIES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid category '{}'. Expected one of: {}",
            raw.trim(),
            VALID_HANDOVER_CATEGORIES.join(", ")
        )))
    }
}

pub fn normalize_handover_priority(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_HANDOVER_PRIORITIES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid priority '{}'. Expected one of: {}",
            raw.trim(),
            VALID_HANDOVER_PRIORITIES.join(", ")
        )))
    }
}

pub fn normalize_handover_status(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_HANDOVER_STATUSES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid status '{}'. Expected one of: {}",
            raw.trim(),
            VALID_HANDOVER_STATUSES.join(", ")
        )))
    }
}

pub fn normalize_cashier_status(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_CASHIER_STATUSES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid cashier shift status '{}'. Expected one of: {}",
            raw.trim(),
            VALID_CASHIER_STATUSES.join(", ")
        )))
    }
}

pub fn sanitize_handover_title(raw: &str) -> Result<String, ApiError> {
    let cleaned = Sanitizer::sanitize_notes(raw).trim().to_string();
    if cleaned.is_empty() {
        return Err(ApiError::BadRequest(
            "Handover title is required".to_string(),
        ));
    }
    if cleaned.chars().count() > 160 {
        return Err(ApiError::BadRequest(
            "Handover title must be 160 characters or fewer".to_string(),
        ));
    }
    Ok(cleaned)
}

pub fn sanitize_handover_body(raw: &str) -> Result<String, ApiError> {
    let cleaned = Sanitizer::sanitize_notes(raw).trim().to_string();
    if cleaned.is_empty() {
        return Err(ApiError::BadRequest(
            "Handover body is required".to_string(),
        ));
    }
    Ok(cleaned)
}

pub fn normalize_drawer_code(raw: Option<&str>) -> Result<String, ApiError> {
    let code = raw
        .map(Sanitizer::sanitize_header_line)
        .unwrap_or_else(|| "FRONT_DESK_1".to_string());
    let code = if code.is_empty() {
        "FRONT_DESK_1".to_string()
    } else {
        code.to_ascii_uppercase()
    };
    if code.len() > 40 {
        return Err(ApiError::BadRequest(
            "drawer_code must be 40 characters or fewer".to_string(),
        ));
    }
    if !code
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(ApiError::BadRequest(
            "drawer_code may only contain letters, digits, '_' and '-'".to_string(),
        ));
    }
    Ok(code)
}

pub fn validate_non_negative_amount(amount: Decimal, field: &str) -> Result<Decimal, ApiError> {
    if amount.is_sign_negative() {
        return Err(ApiError::BadRequest(format!(
            "{field} must be greater than or equal to 0"
        )));
    }
    Ok(amount.round_dp(2))
}

/// Map a `payments.payment_method` value into one of the four cashier drawer
/// buckets (`cash`, `card`, `bank_transfer`, `other`).
pub fn classify_payment_method(method: &str) -> &'static str {
    let normalized = method.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "cash" => "cash",
        "card" | "credit_card" | "debit_card" | "visa" | "visa_card" | "mastercard"
        | "master_card" | "amex" | "american_express" => "card",
        _ if normalized.ends_with("_card") => "card",
        "bank_transfer" | "online_banking" | "duitnow" => "bank_transfer",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_payment_methods_into_drawer_buckets() {
        assert_eq!(classify_payment_method("cash"), "cash");
        assert_eq!(classify_payment_method("  CASH "), "cash");
        assert_eq!(classify_payment_method("card"), "card");
        assert_eq!(classify_payment_method("visa_card"), "card");
        assert_eq!(classify_payment_method("bank_transfer"), "bank_transfer");
        assert_eq!(classify_payment_method("duitnow"), "bank_transfer");
        assert_eq!(classify_payment_method("online_banking"), "bank_transfer");
        assert_eq!(classify_payment_method("paypal"), "other");
        assert_eq!(classify_payment_method("cheque"), "other");
    }
}
