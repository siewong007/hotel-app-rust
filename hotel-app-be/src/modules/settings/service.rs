//! System settings workflows

use super::models::{
    MarketCodesResponse, PublicSetting, RateCodesResponse, SystemSetting, SystemSettingUpdate,
};
use super::repository::SettingsRepository;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::settings_cache;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;

/// Categories and individual keys whose edits alter authentication, eKYC gates,
/// or financial/tax calculations. Both require elevated `settings:manage`.
const ELEVATED_SETTING_CATEGORIES: &[&str] = &["security"];
const ELEVATED_SETTING_KEYS: &[&str] = &[
    "auto_checkin_requires_ekyc",
    "service_tax_rate",
    "tourism_tax_rate",
];

/// Update/reset guard for the target setting's category and key. Callers
/// already passed `settings:update` at the route; this adds `settings:manage`
/// for elevated categories or security/financial keys once the row is loaded.
async fn ensure_setting_allowed(
    pool: &DbPool,
    user_id: i64,
    key: &str,
    category: Option<&str>,
) -> Result<(), ApiError> {
    if ELEVATED_SETTING_CATEGORIES.contains(&category.unwrap_or("general"))
        || ELEVATED_SETTING_KEYS.contains(&key)
    {
        crate::core::middleware::check_permission(pool, user_id, "settings:manage").await?;
    }
    Ok(())
}

fn validate_setting_value(
    key: &str,
    value_type: Option<&str>,
    raw: &str,
) -> Result<String, ApiError> {
    if raw.len() > 4096
        || raw
            .chars()
            .any(|c| c == '\0' || (c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
    {
        return Err(ApiError::BadRequest(format!(
            "Setting '{key}' value exceeds limit or contains invalid control characters"
        )));
    }
    let trimmed = raw.trim();
    match value_type
        .unwrap_or("string")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "boolean" => match trimmed.to_ascii_lowercase().as_str() {
            "true" => Ok("true".to_string()),
            "false" => Ok("false".to_string()),
            _ => Err(ApiError::BadRequest(format!(
                "Setting '{key}' must be a boolean ('true' or 'false')"
            ))),
        },
        "number" | "integer" | "decimal" => {
            let num: rust_decimal::Decimal = trimmed.parse().map_err(|_| {
                ApiError::BadRequest(format!("Setting '{key}' must be a valid number"))
            })?;
            if num.is_sign_negative() {
                return Err(ApiError::BadRequest(format!(
                    "Setting '{key}' must not be negative"
                )));
            }
            let integer_only = matches!(
                key,
                "max_login_attempts"
                    | "session_timeout"
                    | "session_max_active_per_user"
                    | "session_idle_days"
                    | "session_purge_expired_days"
                    | "session_purge_revoked_days"
                    | "require_two_factor_grace_days"
                    | "pre_arrival_reminder_hours_before"
                    | "unpaid_hold_release_hours"
                    | "default_payment_terms_days"
                    | "retention_ekyc_days"
                    | "retention_inactive_guest_days"
                    | "retention_audit_log_months"
            ) || value_type.is_some_and(|vt| vt.eq_ignore_ascii_case("integer"));
            if integer_only && !num.fract().is_zero() {
                return Err(ApiError::BadRequest(format!(
                    "Setting '{key}' must be a whole number"
                )));
            }
            let max_i64 = |min: i64, max: i64| -> Result<(), ApiError> {
                let val = i64::try_from(num).unwrap_or(i64::MAX);
                if val < min || val > max {
                    return Err(ApiError::BadRequest(format!(
                        "Setting '{key}' must be between {min} and {max}"
                    )));
                }
                Ok(())
            };
            match key {
                "max_login_attempts" => max_i64(1, 50)?,
                "session_timeout" => max_i64(60, 2_592_000)?,
                "session_max_active_per_user" => max_i64(1, 100)?,
                "session_idle_days"
                | "session_purge_expired_days"
                | "session_purge_revoked_days"
                | "require_two_factor_grace_days" => max_i64(0, 3650)?,
                "pre_arrival_reminder_hours_before" => max_i64(2, 168)?,
                "unpaid_hold_release_hours" => max_i64(1, 720)?,
                "retention_ekyc_days" => {
                    let val = i64::try_from(num).unwrap_or(i64::MAX);
                    if val != 0 && !(30..=3650).contains(&val) {
                        return Err(ApiError::BadRequest(
                            "Setting 'retention_ekyc_days' must be 0 (disabled) or between 30 and 3650"
                                .to_string(),
                        ));
                    }
                }
                "retention_inactive_guest_days" => {
                    let val = i64::try_from(num).unwrap_or(i64::MAX);
                    if val != 0 && !(90..=3650).contains(&val) {
                        return Err(ApiError::BadRequest(
                            "Setting 'retention_inactive_guest_days' must be 0 (disabled) or between 90 and 3650"
                                .to_string(),
                        ));
                    }
                }
                "retention_audit_log_months" => {
                    let val = i64::try_from(num).unwrap_or(i64::MAX);
                    if val != 0 && !(12..=120).contains(&val) {
                        return Err(ApiError::BadRequest(
                            "Setting 'retention_audit_log_months' must be 0 (disabled) or between 12 and 120"
                                .to_string(),
                        ));
                    }
                }
                "service_tax_rate" if num > rust_decimal::Decimal::from(100) => {
                    return Err(ApiError::BadRequest(
                        "Setting 'service_tax_rate' must be between 0 and 100".to_string(),
                    ));
                }
                "tourism_tax_rate" if num > rust_decimal::Decimal::from(1000) => {
                    return Err(ApiError::BadRequest(
                        "Setting 'tourism_tax_rate' must be between 0 and 1000".to_string(),
                    ));
                }
                _ => {}
            }
            Ok(trimmed.to_string())
        }
        "json" => {
            serde_json::from_str::<serde_json::Value>(trimmed).map_err(|_| {
                ApiError::BadRequest(format!("Setting '{key}' must contain valid JSON"))
            })?;
            Ok(trimmed.to_string())
        }
        _ => Ok(raw.to_string()),
    }
}

pub async fn list_system_settings(
    pool: &DbPool,
    category: Option<&str>,
) -> Result<Vec<SystemSetting>, ApiError> {
    let settings = SettingsRepository::find_all(pool).await?;
    Ok(match category {
        Some(category) => settings
            .into_iter()
            .filter(|setting| setting.category.as_deref() == Some(category))
            .collect(),
        None => settings,
    })
}

pub async fn list_public_settings(pool: &DbPool) -> Result<Vec<PublicSetting>, ApiError> {
    SettingsRepository::find_public(pool).await
}

/// Hotel-local clock when today's new reservations appear on the strip.
pub const NEW_RESERVATION_VISIBLE_TIME_KEY: &str = "new_reservation_visible_time";

/// No existing setting is a morning "show new bookings" clock (check-in is
/// 15:00, check-out 11:00, night audit 23:00), so the product default is 07:00.
pub const DEFAULT_NEW_RESERVATION_VISIBLE_TIME: &str = "07:00";

/// Hotel-wide seasonal theme across web interfaces.
pub const SEASONAL_THEME_KEY: &str = "seasonal_theme";
pub const DEFAULT_SEASONAL_THEME: &str = "normal";
pub const ALLOWED_SEASONAL_THEMES: &[&str] = &[
    "normal",
    "christmas",
    "hari_raya",
    "chinese_new_year",
    "deepavali",
];

/// Accept only registered seasonal theme identifiers (trimmed, lowercased).
pub fn normalize_seasonal_theme(raw: &str) -> Result<String, ApiError> {
    let normalized = raw.trim().to_ascii_lowercase();
    if ALLOWED_SEASONAL_THEMES.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid seasonal theme '{}'. Expected one of: {}",
            raw.trim(),
            ALLOWED_SEASONAL_THEMES.join(", ")
        )))
    }
}

/// Accept `HH:MM` only, 00:00 through 23:59.
pub fn normalize_clock_time(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split(':');
    let hour_text = parts.next().unwrap_or("");
    let minute_text = parts.next().unwrap_or("");
    let extra = parts.next();
    let bad = || ApiError::BadRequest("Time must be HH:MM in 24-hour form".to_string());
    if extra.is_some()
        || hour_text.len() != 2
        || minute_text.len() != 2
        || !hour_text.chars().all(|c| c.is_ascii_digit())
        || !minute_text.chars().all(|c| c.is_ascii_digit())
    {
        return Err(bad());
    }
    let hour: u32 = hour_text.parse().map_err(|_| bad())?;
    let minute: u32 = minute_text.parse().map_err(|_| bad())?;
    if hour > 23 || minute > 59 {
        return Err(bad());
    }
    Ok(format!("{hour:02}:{minute:02}"))
}

/// `settings:update` covers every ordinary setting (admins). The new-reservation
/// clock is also editable by a manager, and by nobody else.
pub async fn authorize_setting_editor(
    pool: &DbPool,
    user_id: i64,
    key: &str,
) -> Result<(), ApiError> {
    let can_update =
        crate::core::auth::AuthService::check_permission(pool, user_id, "settings:update")
            .await
            .map_err(|err| ApiError::Database(err.to_string()))?;
    if can_update {
        return Ok(());
    }
    if key == NEW_RESERVATION_VISIBLE_TIME_KEY {
        let roles = crate::core::auth::AuthService::get_user_roles(pool, user_id)
            .await
            .map_err(|err| ApiError::Database(err.to_string()))?;
        if roles
            .iter()
            .any(|role| matches!(role.as_str(), "admin" | "manager" | "super_admin"))
        {
            return Ok(());
        }
        return Err(ApiError::Forbidden(
            "Only an admin or a manager can change when new reservations appear".to_string(),
        ));
    }
    Err(ApiError::Forbidden(
        "Missing permission: settings:update".to_string(),
    ))
}

pub async fn update_system_setting(
    pool: &DbPool,
    key: &str,
    mut input: SystemSettingUpdate,
    user_id: i64,
) -> Result<SystemSetting, ApiError> {
    if key == NEW_RESERVATION_VISIBLE_TIME_KEY {
        input.value = normalize_clock_time(&input.value)?;
    }
    if key == SEASONAL_THEME_KEY {
        input.value = normalize_seasonal_theme(&input.value)?;
    }
    if key == "timezone" {
        let tz = input.value.trim();
        let valid_tz: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_timezone_names WHERE name = $1)")
                .bind(tz)
                .fetch_one(pool)
                .await
                .map_err(|e| ApiError::Database(e.to_string()))?;
        if tz.is_empty() || !valid_tz {
            return Err(ApiError::BadRequest(format!(
                "Invalid timezone '{}'. Use a valid PostgreSQL timezone name (e.g. 'Asia/Kuala_Lumpur' or 'UTC')",
                input.value
            )));
        }
        input.value = tz.to_string();
    }
    // Read before the write: `system_settings` keeps only `updated_by`/`updated_at`,
    // so the row itself cannot say what a value was replaced with. Two admins
    // racing the same key could make the recorded `old_value` one revision stale,
    // which is acceptable for a trail gated behind `settings:update`. The row
    // load doubles as the category lookup for the elevated-permission check.
    let existing = SettingsRepository::find_by_key(pool, key)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?;
    ensure_setting_allowed(pool, user_id, key, existing.category.as_deref()).await?;
    input.value = validate_setting_value(key, existing.value_type.as_deref(), &input.value)?;
    let old_value = Some(existing.value);

    let setting = SettingsRepository::update_value_by_user(pool, key, &input.value, user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?;
    settings_cache::invalidate_key(pool, key).await;
    if key == "timezone" {
        crate::core::db::clear_timezone_cache();
    }

    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "settings_changed",
            resource_type: "system_setting",
            resource_id: Some(setting.id),
            details: Some(serde_json::json!({
                "key": key,
                "old_value": old_value,
                "new_value": setting.value
            })),
            ..Default::default()
        },
    )
    .await?;

    Ok(setting)
}

/// Restore a setting to its seeded default. The permission shape matches an
/// update: `settings:update` at the route, `settings:manage` for elevated
/// categories.
pub async fn reset_system_setting(
    pool: &DbPool,
    key: &str,
    user_id: i64,
) -> Result<SystemSetting, ApiError> {
    let existing = SettingsRepository::find_by_key(pool, key)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?;
    ensure_setting_allowed(pool, user_id, key, existing.category.as_deref()).await?;
    if existing.default_value.is_none() {
        return Err(ApiError::BadRequest(format!(
            "Setting '{key}' has no recorded default to reset to"
        )));
    }

    let setting = SettingsRepository::reset_to_default(pool, key, user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?;
    settings_cache::invalidate_key(pool, key).await;
    if key == "timezone" {
        crate::core::db::clear_timezone_cache();
    }

    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "settings_reset",
            resource_type: "system_setting",
            resource_id: Some(setting.id),
            details: Some(serde_json::json!({
                "key": key,
                "old_value": existing.value,
                "new_value": setting.value
            })),
            ..Default::default()
        },
    )
    .await?;

    Ok(setting)
}

pub async fn get_rate_codes(pool: &DbPool) -> Result<RateCodesResponse, ApiError> {
    let value = get_setting_value(pool, "rate_codes").await?;
    let rate_codes: Vec<String> = serde_json::from_str(&value)
        .unwrap_or_else(|_| vec!["RACK".to_string(), "OVR".to_string()]);

    Ok(RateCodesResponse { rate_codes })
}

pub async fn get_market_codes(pool: &DbPool) -> Result<MarketCodesResponse, ApiError> {
    let value = get_setting_value(pool, "market_codes").await?;
    let market_codes: Vec<String> = serde_json::from_str(&value)
        .unwrap_or_else(|_| vec!["WKII".to_string(), "CORP".to_string()]);

    Ok(MarketCodesResponse { market_codes })
}

pub async fn process_auto_checkin_checkout(pool: &DbPool) -> Result<serde_json::Value, ApiError> {
    let auto_checkin_enabled = get_setting_value(pool, "auto_checkin_enabled").await?;
    let late_checkout_enabled = get_setting_value(pool, "late_checkout_enabled").await?;
    let check_in_time = get_setting_value(pool, "check_in_time").await?;
    let check_out_time = get_setting_value(pool, "check_out_time").await?;
    let auto_checkin_requires_ekyc =
        SettingsRepository::get_value(pool, "auto_checkin_requires_ekyc")
            .await?
            .unwrap_or_else(|| "true".to_string())
            != "false";

    let mut checked_in = 0;
    let mut marked_late = 0;

    if auto_checkin_enabled == "true" {
        checked_in = SettingsRepository::auto_check_in_bookings(
            pool,
            &check_in_time,
            &check_out_time,
            auto_checkin_requires_ekyc,
        )
        .await? as i32;

        if checked_in > 0 {
            let _ = SettingsRepository::mark_auto_checked_in_rooms_occupied(pool).await;
        }
    }

    if late_checkout_enabled == "true" {
        marked_late = SettingsRepository::mark_late_checkouts(pool, &check_out_time).await? as i32;
    }

    Ok(serde_json::json!({
        "checked_in": checked_in,
        "marked_late": marked_late
    }))
}

/// Currency used when `system_settings.currency` is unset or malformed. The
/// database's `public.hotel_currency()` uses the same fallback.
pub const FALLBACK_CURRENCY: &str = "MYR";

/// A settings value as an ISO 4217 code: trimmed, upper-cased, three letters.
pub fn normalize_currency(raw: &str) -> Option<String> {
    let code = raw.trim().to_ascii_uppercase();
    (code.len() == 3 && code.chars().all(|c| c.is_ascii_alphabetic())).then_some(code)
}

/// The hotel's configured currency (`system_settings.currency`), falling back
/// to [`FALLBACK_CURRENCY`]. Every money column defaults to this, never USD.
pub async fn hotel_currency(pool: &DbPool) -> String {
    settings_cache::get_optional_string(pool, "currency")
        .await
        .as_deref()
        .and_then(normalize_currency)
        .unwrap_or_else(|| FALLBACK_CURRENCY.to_string())
}

pub async fn get_setting_value(pool: &DbPool, key: &str) -> Result<String, ApiError> {
    let value = SettingsRepository::get_value(pool, key)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?;

    Ok(value)
}

#[cfg(test)]
mod currency_tests {
    use super::{FALLBACK_CURRENCY, normalize_currency};

    #[test]
    fn falls_back_to_ringgit_not_usd() {
        assert_eq!(FALLBACK_CURRENCY, "MYR");
    }

    #[test]
    fn normalizes_configured_codes() {
        assert_eq!(normalize_currency(" myr ").as_deref(), Some("MYR"));
        assert_eq!(normalize_currency("SGD").as_deref(), Some("SGD"));
        for bad in ["", "RM", "MYRR", "12$"] {
            assert_eq!(normalize_currency(bad), None, "{bad}");
        }
    }
}

#[cfg(test)]
mod clock_time_tests {
    use super::normalize_clock_time;

    #[test]
    fn accepts_a_24_hour_clock() {
        assert_eq!(normalize_clock_time("14:00").unwrap(), "14:00");
        assert_eq!(normalize_clock_time(" 09:05 ").unwrap(), "09:05");
    }

    #[test]
    fn rejects_anything_that_is_not_hh_mm() {
        for raw in ["2pm", "14", "14:00:00", "24:00", "14:60", "9:00"] {
            assert!(normalize_clock_time(raw).is_err(), "{raw}");
        }
    }
}

#[cfg(test)]
mod seasonal_theme_tests {
    use super::{ALLOWED_SEASONAL_THEMES, DEFAULT_SEASONAL_THEME, normalize_seasonal_theme};

    #[test]
    fn defaults_to_normal_and_accepts_all_registered_seasons() {
        assert_eq!(DEFAULT_SEASONAL_THEME, "normal");
        for season in ALLOWED_SEASONAL_THEMES {
            assert_eq!(normalize_seasonal_theme(season).unwrap(), *season);
        }
        assert_eq!(
            normalize_seasonal_theme("  Christmas ").unwrap(),
            "christmas"
        );
        assert_eq!(normalize_seasonal_theme("HARI_RAYA").unwrap(), "hari_raya");
    }

    #[test]
    fn rejects_unknown_seasonal_themes() {
        for raw in ["", "halloween", "winter", "cny", "raya"] {
            assert!(normalize_seasonal_theme(raw).is_err(), "{raw}");
        }
    }
}
