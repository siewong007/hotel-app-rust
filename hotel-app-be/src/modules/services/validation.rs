//! Pure validation, sanitization, and folio-charge calculation helpers for `services`.

use super::models::{BookingServiceItem, BookingServicesTotals};
use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;
use rust_decimal::Decimal;

pub const VALID_FOLIO_WINDOWS: &[&str] = &["guest", "company"];
pub const VALID_ACTIVE_SERVICE_STATUSES: &[&str] = &["pending", "in_progress", "completed"];

/// Normalize a required bounded text label (name, category, department_code, etc.).
pub fn normalize_required_text(
    raw: &str,
    field: &str,
    max_chars: usize,
) -> Result<String, ApiError> {
    let cleaned = Sanitizer::sanitize_text(raw).trim().to_string();
    if cleaned.is_empty() {
        return Err(ApiError::BadRequest(format!("{field} cannot be empty")));
    }
    if cleaned.chars().count() > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field} must be {max_chars} characters or fewer"
        )));
    }
    Ok(cleaned)
}

/// Normalize an optional bounded text field (None or blank -> None).
pub fn normalize_optional_text(
    raw: Option<&str>,
    field: &str,
    max_chars: usize,
) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let cleaned = Sanitizer::sanitize_text(raw).trim().to_string();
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

/// Normalize optional free-text notes (preserves punctuation, strips control chars).
pub fn normalize_optional_notes(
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

/// Validate a non-negative price.
pub fn validate_non_negative_price(value: Decimal, field: &str) -> Result<Decimal, ApiError> {
    if value < Decimal::ZERO {
        return Err(ApiError::BadRequest(format!("{field} cannot be negative")));
    }
    Ok(value.round_dp(2))
}

/// Validate tax rate stored on `services.tax_rate` (`0..=100`).
pub fn validate_tax_rate(value: Decimal) -> Result<Decimal, ApiError> {
    if value < Decimal::ZERO || value > Decimal::from(100) {
        return Err(ApiError::BadRequest(
            "tax_rate must be between 0 and 100".to_string(),
        ));
    }
    Ok(value.round_dp(2))
}

/// Validate quantity (`1..=1000`).
pub fn validate_quantity(quantity: i32) -> Result<i32, ApiError> {
    if !(1..=1000).contains(&quantity) {
        return Err(ApiError::BadRequest(
            "quantity must be between 1 and 1000".to_string(),
        ));
    }
    Ok(quantity)
}

/// Validate `folio_window` (`'guest'` or `'company'`).
pub fn validate_folio_window(raw: &str) -> Result<String, ApiError> {
    let normalized = raw.trim().to_ascii_lowercase();
    if VALID_FOLIO_WINDOWS.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(ApiError::BadRequest(
            "folio_window must be 'guest' or 'company'".to_string(),
        ))
    }
}

/// Validate non-void `booking_services.status` (`'pending'`, `'in_progress'`, `'completed'`).
pub fn validate_active_status(raw: &str) -> Result<String, ApiError> {
    let normalized = raw.trim().to_ascii_lowercase();
    if VALID_ACTIVE_SERVICE_STATUSES.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(ApiError::BadRequest(
            "status must be 'pending', 'in_progress', or 'completed'".to_string(),
        ))
    }
}

/// Validate non-empty sanitized `void_reason`.
pub fn validate_void_reason(raw: &str) -> Result<String, ApiError> {
    let cleaned = Sanitizer::sanitize_notes(raw).trim().to_string();
    if cleaned.is_empty() {
        return Err(ApiError::BadRequest(
            "void_reason is required when voiding a service charge".to_string(),
        ));
    }
    if cleaned.chars().count() > 500 {
        return Err(ApiError::BadRequest(
            "void_reason must be 500 characters or fewer".to_string(),
        ));
    }
    Ok(cleaned)
}

/// Normalize `services.tax_rate` into a multiplier fraction (`0.08` for both `0.08` and `8.00`).
pub fn effective_tax_fraction(tax_rate: Decimal) -> Decimal {
    if tax_rate <= Decimal::ZERO {
        Decimal::ZERO
    } else if tax_rate >= Decimal::ONE {
        tax_rate / Decimal::from(100)
    } else {
        tax_rate
    }
}

/// Compute `(tax_amount, total_price)` for a folio service line item.
pub fn compute_line_totals(
    unit_price: Decimal,
    quantity: i32,
    is_taxable: bool,
    tax_rate: Decimal,
) -> (Decimal, Decimal) {
    let subtotal = (unit_price * Decimal::from(quantity)).round_dp(2);
    let tax_amount = if is_taxable {
        (subtotal * effective_tax_fraction(tax_rate)).round_dp(2)
    } else {
        Decimal::ZERO
    };
    let total_price = (subtotal + tax_amount).round_dp(2);
    (tax_amount, total_price)
}

/// Aggregate non-void `booking_services` into `guest` and `company` folio windows.
pub fn summarize_booking_services(items: &[BookingServiceItem]) -> BookingServicesTotals {
    let mut totals = BookingServicesTotals::default();
    for item in items {
        if item.status == "void" {
            continue;
        }
        let line_subtotal = (item.unit_price * Decimal::from(item.quantity)).round_dp(2);
        let line_tax = item.tax_amount.round_dp(2);
        if item.folio_window == "company" {
            totals.company_subtotal += line_subtotal;
            totals.company_tax += line_tax;
        } else {
            totals.guest_subtotal += line_subtotal;
            totals.guest_tax += line_tax;
        }
    }
    totals.grand_total =
        (totals.guest_subtotal + totals.guest_tax + totals.company_subtotal + totals.company_tax)
            .round_dp(2);
    totals
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    #[test]
    fn computes_tax_for_both_fraction_and_percentage_rates() {
        assert_eq!(
            compute_line_totals(Decimal::new(3500, 2), 2, true, Decimal::new(8, 2)),
            (Decimal::new(560, 2), Decimal::new(7560, 2))
        );
        assert_eq!(
            compute_line_totals(Decimal::new(3500, 2), 2, true, Decimal::new(800, 2)),
            (Decimal::new(560, 2), Decimal::new(7560, 2))
        );
        assert_eq!(
            compute_line_totals(Decimal::new(12000, 2), 1, false, Decimal::new(800, 2)),
            (Decimal::ZERO, Decimal::new(12000, 2))
        );
    }

    #[test]
    fn summarizes_non_void_items_by_folio_window() {
        let now = Utc::now();
        let make = |window: &str, status: &str, unit: i64, qty: i32, tax: i64| BookingServiceItem {
            id: Uuid::now_v7(),
            booking_id: 1,
            service_id: 1,
            service_code: None,
            service_name: "Item".to_string(),
            service_category: "dining".to_string(),
            department_code: "extras".to_string(),
            quantity: qty,
            unit_price: Decimal::new(unit, 2),
            tax_amount: Decimal::new(tax, 2),
            total_price: Decimal::new(unit * i64::from(qty) + tax, 2),
            folio_window: window.to_string(),
            service_date: now,
            status: status.to_string(),
            notes: None,
            delivered_by: None,
            created_by: None,
            created_at: now,
            voided_at: None,
            voided_by: None,
            void_reason: None,
        };
        let totals = summarize_booking_services(&[
            make("guest", "completed", 3500, 2, 560),
            make("company", "pending", 10000, 1, 800),
            make("guest", "void", 5000, 1, 400),
        ]);
        assert_eq!(totals.guest_subtotal, Decimal::new(7000, 2));
        assert_eq!(totals.guest_tax, Decimal::new(560, 2));
        assert_eq!(totals.company_subtotal, Decimal::new(10000, 2));
        assert_eq!(totals.company_tax, Decimal::new(800, 2));
        assert_eq!(totals.grand_total, Decimal::new(18360, 2));
    }

    #[test]
    fn rejects_blank_void_reason_and_invalid_folio_window() {
        assert!(validate_void_reason("   \u{0007} ").is_err());
        assert_eq!(
            validate_void_reason("  Wrong room charged\u{0007} ").unwrap(),
            "Wrong room charged"
        );
        assert!(validate_folio_window("other").is_err());
        assert_eq!(validate_folio_window(" Company ").unwrap(), "company");
    }
}
