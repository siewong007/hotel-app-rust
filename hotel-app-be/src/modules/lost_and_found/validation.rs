//! Validation and sanitization helpers for Lost & Found items.

use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;

pub const VALID_STATUSES: &[&str] = &["stored", "matched", "claimed", "shipped", "disposed"];

pub fn normalize_status(raw: &str) -> Result<String, ApiError> {
    let val = raw.trim().to_ascii_lowercase();
    if VALID_STATUSES.contains(&val.as_str()) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid lost & found status '{}'. Expected one of: {}",
            raw.trim(),
            VALID_STATUSES.join(", ")
        )))
    }
}

pub fn sanitize_required_short(
    raw: &str,
    field: &str,
    max_chars: usize,
) -> Result<String, ApiError> {
    let cleaned = Sanitizer::sanitize_notes(raw).trim().to_string();
    if cleaned.is_empty() {
        return Err(ApiError::BadRequest(format!("{field} is required")));
    }
    if cleaned.chars().count() > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field} must be {max_chars} characters or fewer"
        )));
    }
    Ok(cleaned)
}

pub fn sanitize_optional_short(
    raw: Option<&str>,
    field: &str,
    max_chars: usize,
) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let cleaned = Sanitizer::sanitize_notes(raw).trim().to_string();
    if cleaned.is_empty() {
        return Ok(None);
    }
    if cleaned.chars().count() > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field} must be {max_chars} characters or fewer"
        )));
    }
    Ok(Some(cleaned))
}

pub fn sanitize_optional_notes(raw: Option<&str>) -> Option<String> {
    raw.map(|s| Sanitizer::sanitize_notes(s).trim().to_string())
        .filter(|s| !s.is_empty())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_photo_urls() {
        assert!(sanitize_photo_url(Some("javascript:alert(1)")).is_err());
        assert!(sanitize_photo_url(Some("/uploads/../etc/passwd")).is_err());
        assert_eq!(
            sanitize_photo_url(Some("/uploads/public/item.jpg")).unwrap(),
            Some("/uploads/public/item.jpg".to_string())
        );
        assert_eq!(
            sanitize_photo_url(Some("https://cdn.example.com/item.jpg")).unwrap(),
            Some("https://cdn.example.com/item.jpg".to_string())
        );
    }
}
