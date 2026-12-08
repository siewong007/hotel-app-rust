//! Validation and preview formatting for `number_sequences`.

use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;
use chrono::NaiveDate;

const ALLOWED_DATE_FORMATS: &[&str] = &["", "YYYY", "YYYYMM", "YYYYMMDD"];
const ALLOWED_RESET_PERIODS: &[&str] = &["never", "yearly", "monthly", "daily"];

pub fn normalize_seq_code(raw: &str) -> Result<String, ApiError> {
    let code = raw.trim().to_ascii_uppercase();
    let valid = (2..=40).contains(&code.len())
        && code.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    if !valid {
        return Err(ApiError::BadRequest(
            "seq_code must match ^[A-Z][A-Z0-9_]{1,39}$".to_string(),
        ));
    }
    Ok(code)
}

pub fn validate_name(raw: &str) -> Result<String, ApiError> {
    let clean = Sanitizer::sanitize_text(raw).trim().to_string();
    if clean.is_empty() {
        return Err(ApiError::BadRequest(
            "Sequence name is required".to_string(),
        ));
    }
    if clean.chars().count() > 120 {
        return Err(ApiError::BadRequest(
            "Sequence name must not exceed 120 characters".to_string(),
        ));
    }
    Ok(clean)
}

pub fn validate_prefix(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::BadRequest("prefix must not be empty".to_string()));
    }
    if trimmed.chars().count() > 24 {
        return Err(ApiError::BadRequest(
            "prefix must not exceed 24 characters".to_string(),
        ));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ApiError::BadRequest(
            "prefix must not contain whitespace or control characters".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_separator(raw: &str) -> Result<String, ApiError> {
    if raw.chars().count() > 4 {
        return Err(ApiError::BadRequest(
            "separator must not exceed 4 characters".to_string(),
        ));
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ApiError::BadRequest(
            "separator must not contain whitespace or control characters".to_string(),
        ));
    }
    Ok(raw.to_string())
}

pub fn validate_date_format(raw: &str) -> Result<String, ApiError> {
    let normalized = raw.trim().to_ascii_uppercase();
    if ALLOWED_DATE_FORMATS.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(ApiError::BadRequest(
            "date_format must be one of '', 'YYYY', 'YYYYMM', or 'YYYYMMDD'".to_string(),
        ))
    }
}

pub fn validate_reset_period(raw: &str) -> Result<String, ApiError> {
    let normalized = raw.trim().to_ascii_lowercase();
    if ALLOWED_RESET_PERIODS.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(ApiError::BadRequest(
            "reset_period must be one of 'never', 'yearly', 'monthly', or 'daily'".to_string(),
        ))
    }
}

pub fn validate_pad_length(val: i16) -> Result<i16, ApiError> {
    if (1..=12).contains(&val) {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(
            "pad_length must be between 1 and 12".to_string(),
        ))
    }
}

pub fn validate_next_start_value(val: i64) -> Result<i64, ApiError> {
    if val >= 1 {
        Ok(val)
    } else {
        Err(ApiError::BadRequest(
            "next_start_value must be at least 1".to_string(),
        ))
    }
}

pub fn validate_reset_period_vs_date_format(
    reset_period: &str,
    date_format: &str,
) -> Result<(), ApiError> {
    let compatible = match reset_period {
        "daily" => date_format == "YYYYMMDD",
        "monthly" => matches!(date_format, "YYYYMM" | "YYYYMMDD"),
        "yearly" => matches!(date_format, "YYYY" | "YYYYMM" | "YYYYMMDD"),
        "never" => true,
        _ => false,
    };
    if !compatible {
        return Err(ApiError::BadRequest(format!(
            "reset_period '{reset_period}' cannot be finer than date_format '{date_format}'"
        )));
    }
    Ok(())
}

pub fn validate_formatted_length(
    prefix: &str,
    separator: &str,
    date_format: &str,
    pad_length: i16,
) -> Result<(), ApiError> {
    let sep_count = if date_format.is_empty() { 1 } else { 2 };
    let total_len = prefix.chars().count()
        + date_format.len()
        + usize::try_from(pad_length.max(1)).unwrap_or(1)
        + sep_count * separator.chars().count();
    if total_len > 46 {
        return Err(ApiError::BadRequest(format!(
            "Formatted sequence length ({total_len}) exceeds safe 46-character budget"
        )));
    }
    Ok(())
}

pub fn period_key_for_date(reset_period: &str, date: NaiveDate) -> String {
    match reset_period {
        "never" => "ALL".to_string(),
        "yearly" => date.format("%Y").to_string(),
        "monthly" => date.format("%Y%m").to_string(),
        "daily" => date.format("%Y%m%d").to_string(),
        _ => date.format("%Y%m").to_string(),
    }
}

pub fn format_sample_next(
    prefix: &str,
    separator: &str,
    date_format: &str,
    pad_length: i16,
    next_start_value: i64,
    current_counter: i64,
    business_date: NaiveDate,
) -> String {
    let next_val = std::cmp::max(current_counter + 1, next_start_value);
    let width = usize::try_from(pad_length.max(1)).unwrap_or(4);
    let num_text = format!("{next_val:0>width$}");
    let date_segment = match date_format {
        "YYYY" => business_date.format("%Y").to_string(),
        "YYYYMM" => business_date.format("%Y%m").to_string(),
        "YYYYMMDD" => business_date.format("%Y%m%d").to_string(),
        _ => String::new(),
    };

    if date_segment.is_empty() {
        format!("{prefix}{separator}{num_text}")
    } else {
        format!("{prefix}{separator}{date_segment}{separator}{num_text}")
    }
}

#[cfg(test)]
mod tests {
    use super::{format_sample_next, period_key_for_date};
    use chrono::NaiveDate;

    #[test]
    fn formats_period_keys_and_samples() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        assert_eq!(period_key_for_date("never", d), "ALL");
        assert_eq!(period_key_for_date("yearly", d), "2026");
        assert_eq!(period_key_for_date("monthly", d), "202612");
        assert_eq!(period_key_for_date("daily", d), "20261206");

        assert_eq!(
            format_sample_next("INV", "-", "YYYYMM", 4, 1, 0, d),
            "INV-202612-0001"
        );
        assert_eq!(
            format_sample_next("INV", "-", "YYYYMM", 4, 10, 4, d),
            "INV-202612-0010"
        );
        assert_eq!(format_sample_next("VCH", "", "", 5, 1, 2, d), "VCH00003");
    }
}
