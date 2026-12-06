//! Validation and sanitization helpers for master code setup inputs.

use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;
use chrono::NaiveDate;
use serde_json::{Map, Value};

const VALID_LOCALES: &[&str] = &["en", "ms", "zh", "zh-TW"];

pub fn validate_group_code(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim().to_ascii_uppercase();
    let bytes = trimmed.as_bytes();
    let valid_len = (2..=64).contains(&bytes.len());
    let valid_chars = bytes.first().is_some_and(|b| b.is_ascii_uppercase())
        && bytes
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_');
    if !valid_len || !valid_chars {
        return Err(ApiError::BadRequest(
            "group_code must be 2-64 characters starting with A-Z using only A-Z, 0-9, or '_'"
                .to_string(),
        ));
    }
    Ok(trimmed)
}

pub fn validate_code(raw: &str) -> Result<String, ApiError> {
    let sanitized = Sanitizer::sanitize_text(raw).trim().to_string();
    if sanitized.is_empty() || sanitized.chars().count() > 64 {
        return Err(ApiError::BadRequest(
            "code must be between 1 and 64 non-whitespace characters".to_string(),
        ));
    }
    Ok(sanitized)
}

pub fn validate_required_label(
    raw: &str,
    field: &str,
    max_chars: usize,
) -> Result<String, ApiError> {
    let sanitized = Sanitizer::sanitize_text(raw).trim().to_string();
    let count = sanitized.chars().count();
    if count == 0 || count > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field} must be between 1 and {max_chars} characters"
        )));
    }
    Ok(sanitized)
}

pub fn validate_optional_text(
    raw: Option<&str>,
    field: &str,
    max_chars: usize,
) -> Result<Option<String>, ApiError> {
    let Some(value) = raw else {
        return Ok(None);
    };
    let sanitized = Sanitizer::sanitize_text(value).trim().to_string();
    if sanitized.is_empty() {
        return Ok(None);
    }
    if sanitized.chars().count() > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field} must be at most {max_chars} characters"
        )));
    }
    Ok(Some(sanitized))
}

pub fn validate_labels(input: Option<&Value>, fallback_label: &str) -> Result<Value, ApiError> {
    let Some(value) = input else {
        return Ok(serde_json::json!({ "en": fallback_label }));
    };
    let obj = value.as_object().ok_or_else(|| {
        ApiError::BadRequest("labels must be a JSON object keyed by locale".to_string())
    })?;
    let mut cleaned = Map::new();
    for (locale, entry) in obj {
        if !VALID_LOCALES.contains(&locale.as_str()) {
            return Err(ApiError::BadRequest(format!(
                "Unsupported locale key '{locale}' in labels (expected en, ms, zh, zh-TW)"
            )));
        }
        let text = entry
            .as_str()
            .ok_or_else(|| ApiError::BadRequest(format!("labels['{locale}'] must be a string")))?;
        let sanitized = Sanitizer::sanitize_text(text).trim().to_string();
        if sanitized.chars().count() > 160 {
            return Err(ApiError::BadRequest(format!(
                "labels['{locale}'] must be at most 160 characters"
            )));
        }
        if !sanitized.is_empty() {
            cleaned.insert(locale.clone(), Value::String(sanitized));
        }
    }
    if !cleaned.contains_key("en") {
        cleaned.insert("en".to_string(), Value::String(fallback_label.to_string()));
    }
    Ok(Value::Object(cleaned))
}

pub fn validate_json_object(input: Option<&Value>, field: &str) -> Result<Value, ApiError> {
    let Some(value) = input else {
        return Ok(serde_json::json!({}));
    };
    if !value.is_object() {
        return Err(ApiError::BadRequest(format!(
            "{field} must be a JSON object"
        )));
    }
    Ok(value.clone())
}

pub fn validate_effective_window(
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<(), ApiError> {
    if let (Some(f), Some(t)) = (from, to)
        && t < f
    {
        return Err(ApiError::BadRequest(
            "effective_to must be on or after effective_from".to_string(),
        ));
    }
    Ok(())
}

pub fn resolve_localized_label(
    labels: &Value,
    default_label: &str,
    locale: Option<&str>,
) -> String {
    if let Some(loc) = locale.map(str::trim).filter(|s| !s.is_empty())
        && let Some(val) = labels.get(loc).and_then(|v| v.as_str())
        && !val.trim().is_empty()
    {
        return val.to_string();
    }
    if let Some(val) = labels.get("en").and_then(|v| v.as_str())
        && !val.trim().is_empty()
    {
        return val.to_string();
    }
    default_label.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_group_codes_and_windows() {
        assert_eq!(validate_group_code("rate_code").unwrap(), "RATE_CODE");
        assert!(validate_group_code("1BAD").is_err());
        assert!(validate_group_code("A").is_err());
        assert!(validate_group_code("BAD-CODE").is_err());

        let d1 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        assert!(validate_effective_window(Some(d1), Some(d2)).is_ok());
        assert!(validate_effective_window(Some(d2), Some(d1)).is_err());
    }

    #[test]
    fn validates_labels_and_resolution() {
        let val = serde_json::json!({ "ms": "Tunai", "zh": "现金" });
        let cleaned = validate_labels(Some(&val), "Cash").unwrap();
        assert_eq!(
            resolve_localized_label(&cleaned, "Cash", Some("zh")),
            "现金"
        );
        assert_eq!(
            resolve_localized_label(&cleaned, "Cash", Some("ms")),
            "Tunai"
        );
        assert_eq!(
            resolve_localized_label(&cleaned, "Cash", Some("en")),
            "Cash"
        );
        assert!(validate_labels(Some(&serde_json::json!({ "fr": "Espèces" })), "Cash").is_err());
    }
}
