//! Validation and SLA calculation helpers for concierge service requests and wake-up calls.

use chrono::{DateTime, Duration, Utc};

use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;

pub const VALID_REQUEST_TYPES: &[&str] = &[
    "amenities",
    "housekeeping",
    "maintenance",
    "transport",
    "luggage",
    "extra_towels",
    "late_checkout",
    "room_service",
    "other",
];
pub const VALID_PRIORITIES: &[&str] = &["low", "normal", "high", "urgent"];
pub const VALID_REQUEST_STATUSES: &[&str] = &[
    "pending",
    "acknowledged",
    "in_progress",
    "completed",
    "cancelled",
];
pub const VALID_SOURCES: &[&str] = &["guest_portal", "front_desk", "android"];
pub const VALID_WAKEUP_STATUSES: &[&str] = &[
    "scheduled",
    "triggered",
    "answered",
    "snoozed",
    "missed",
    "cancelled",
];

pub fn normalize_request_type(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_REQUEST_TYPES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid request_type '{}'. Expected one of: {}",
            raw.trim(),
            VALID_REQUEST_TYPES.join(", ")
        )))
    }
}

pub fn normalize_priority(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_PRIORITIES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid priority '{}'. Expected one of: {}",
            raw.trim(),
            VALID_PRIORITIES.join(", ")
        )))
    }
}

pub fn normalize_request_status(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_REQUEST_STATUSES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid service request status '{}'. Expected one of: {}",
            raw.trim(),
            VALID_REQUEST_STATUSES.join(", ")
        )))
    }
}

pub fn normalize_source(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_SOURCES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid source '{}'. Expected one of: {}",
            raw.trim(),
            VALID_SOURCES.join(", ")
        )))
    }
}

pub fn normalize_wakeup_status(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_WAKEUP_STATUSES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid wakeup call status '{}'. Expected one of: {}",
            raw.trim(),
            VALID_WAKEUP_STATUSES.join(", ")
        )))
    }
}

pub fn sanitize_subject(raw: &str) -> Result<String, ApiError> {
    let cleaned = Sanitizer::sanitize_notes(raw).trim().to_string();
    if cleaned.is_empty() {
        return Err(ApiError::BadRequest("subject is required".to_string()));
    }
    if cleaned.chars().count() > 160 {
        return Err(ApiError::BadRequest(
            "subject must be 160 characters or fewer".to_string(),
        ));
    }
    Ok(cleaned)
}

pub fn sanitize_optional_notes(raw: Option<&str>) -> Option<String> {
    raw.map(|s| Sanitizer::sanitize_notes(s).trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn compute_sla_due_at(
    priority: &str,
    now: DateTime<Utc>,
    requested_for: Option<DateTime<Utc>>,
) -> DateTime<Utc> {
    let sla_minutes = match priority {
        "urgent" => 15,
        "high" => 30,
        "normal" => 60,
        "low" => 120,
        _ => 60,
    };
    let anchor = requested_for.filter(|dt| *dt > now).unwrap_or(now);
    anchor + Duration::minutes(sla_minutes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sla_due_scales_with_priority_and_future_requested_for() {
        let now = Utc::now();
        assert_eq!(
            (compute_sla_due_at("urgent", now, None) - now).num_minutes(),
            15
        );
        assert_eq!(
            (compute_sla_due_at("high", now, None) - now).num_minutes(),
            30
        );
        assert_eq!(
            (compute_sla_due_at("normal", now, None) - now).num_minutes(),
            60
        );
        let future = now + Duration::hours(2);
        assert_eq!(
            (compute_sla_due_at("normal", now, Some(future)) - future).num_minutes(),
            60
        );
    }
}
