use rust_decimal::Decimal;
use serde_json::Value;

use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;

pub const VALID_VENUE_TYPES: &[&str] = &[
    "ballroom",
    "conference_room",
    "meeting_room",
    "boardroom",
    "banquet_hall",
    "rooftop",
    "outdoor",
    "other",
];

pub const VALID_VENUE_STATUSES: &[&str] = &["active", "maintenance", "inactive"];

pub const VALID_EVENT_TYPES: &[&str] = &[
    "conference",
    "wedding",
    "banquet",
    "meeting",
    "seminar",
    "private_party",
    "hotel_hosted",
    "other",
];

pub const VALID_SETUP_STYLES: &[&str] = &[
    "theater",
    "banquet",
    "classroom",
    "boardroom",
    "cocktail",
    "custom",
];

pub const VALID_EVENT_STATUSES: &[&str] = &[
    "inquiry",
    "tentative",
    "confirmed",
    "in_progress",
    "completed",
    "cancelled",
];

pub const BLOCKING_EVENT_STATUSES: &[&str] = &["tentative", "confirmed", "in_progress"];

pub const VALID_LINE_ITEM_CATEGORIES: &[&str] = &[
    "venue",
    "catering",
    "av_equipment",
    "decor",
    "staffing",
    "other",
];

pub const VALID_TASK_DEPARTMENTS: &[&str] = &[
    "banquet",
    "av",
    "housekeeping",
    "front_desk",
    "kitchen",
    "security",
];

pub const VALID_TASK_STATUSES: &[&str] = &["pending", "in_progress", "completed", "cancelled"];

pub const VALID_LEDGER_FOLIO_TYPES: &[&str] = &["city_ledger", "master_folio"];

pub fn is_blocking_status(status: &str) -> bool {
    BLOCKING_EVENT_STATUSES.contains(&status)
}

pub fn validate_enum(value: &str, allowed: &[&str], field: &str) -> Result<String, ApiError> {
    let normalized = value.trim().to_ascii_lowercase();
    if allowed.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(ApiError::BadRequest(format!("Invalid {field} '{value}'")))
    }
}

pub fn sanitize_code(raw: &str, field: &str) -> Result<String, ApiError> {
    let clean: String = Sanitizer::sanitize_header_line(raw)
        .to_ascii_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean.is_empty() || clean.len() > 32 {
        return Err(ApiError::BadRequest(format!(
            "{field} must be 1 to 32 alphanumeric, dash, or underscore characters"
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
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let clean = Sanitizer::sanitize_header_line(raw);
    if clean.is_empty() {
        return Ok(None);
    }
    if clean.chars().count() > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field} cannot exceed {max_chars} characters"
        )));
    }
    Ok(Some(clean))
}

pub fn sanitize_optional_email(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let clean = Sanitizer::sanitize_email(raw);
    if clean.len() > 255 || !clean.contains('@') || !clean.contains('.') {
        return Err(ApiError::BadRequest(
            "organizer_email must be a valid email address".to_string(),
        ));
    }
    Ok(Some(clean))
}

pub fn sanitize_optional_phone(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let clean = Sanitizer::sanitize_phone(raw);
    if clean.is_empty() {
        return Ok(None);
    }
    if clean.len() > 60 {
        return Err(ApiError::BadRequest(
            "organizer_phone cannot exceed 60 characters".to_string(),
        ));
    }
    Ok(Some(clean))
}

pub fn sanitize_optional_notes(raw: Option<&str>) -> Option<String> {
    raw.map(Sanitizer::sanitize_notes)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn validate_non_negative_decimal(value: Decimal, field: &str) -> Result<Decimal, ApiError> {
    if value < Decimal::ZERO {
        return Err(ApiError::BadRequest(format!(
            "{field} must be non-negative"
        )));
    }
    Ok(value.round_dp(2))
}

pub fn validate_positive_decimal(value: Decimal, field: &str) -> Result<Decimal, ApiError> {
    if value <= Decimal::ZERO {
        return Err(ApiError::BadRequest(format!(
            "{field} must be greater than 0"
        )));
    }
    Ok(value.round_dp(2))
}

pub fn validate_json_object(value: Value, field: &str) -> Result<Value, ApiError> {
    if !value.is_object() {
        return Err(ApiError::BadRequest(format!(
            "{field} must be a JSON object"
        )));
    }
    Ok(value)
}

pub fn validate_json_array(value: Value, field: &str) -> Result<Value, ApiError> {
    if !value.is_array() {
        return Err(ApiError::BadRequest(format!(
            "{field} must be a JSON array"
        )));
    }
    Ok(value)
}

pub fn validate_currency(raw: &str) -> Result<String, ApiError> {
    let clean = Sanitizer::sanitize_header_line(raw).to_ascii_uppercase();
    if clean.len() != 3 || !clean.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(ApiError::BadRequest(
            "currency must be a 3-letter ISO currency code".to_string(),
        ));
    }
    Ok(clean)
}
