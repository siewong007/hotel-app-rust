//! System settings workflows

use super::models::{
    ApplySeasonalPresetsResult, CreateSeasonalScheduleInput, MarketCodesResponse, PublicSetting,
    RateCodesResponse, SeasonalThemeSchedule, SystemSetting, SystemSettingUpdate,
    UpdateSeasonalScheduleInput,
};
use super::repository::SettingsRepository;
use crate::core::code_setup_cache;
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::core::settings_cache;
use crate::core::tax_schedule_cache;
use crate::models::AuditEvent;
use crate::modules::code_setup::repository::CodeSetupRepository;
use crate::modules::tax_schedules::repository::TaxScheduleRepository;
use crate::modules::tax_schedules::validation::{TAX_CODE_SERVICE, TAX_CODE_TOURISM};
use crate::services::audit::AuditLog;
use rust_decimal::Decimal;

const LEGACY_CODE_SETTINGS: &[(&str, &str)] = &[
    ("rate_codes", "RATE_CODE"),
    ("market_codes", "MARKET_CODE"),
    ("payment_methods", "PAYMENT_METHOD"),
    ("guest_titles", "GUEST_TITLE"),
    ("support_categories", "SUPPORT_CATEGORY"),
];

fn legacy_group_for_key(key: &str) -> Option<&'static str> {
    LEGACY_CODE_SETTINGS
        .iter()
        .find(|(setting_key, _)| *setting_key == key)
        .map(|(_, group_code)| *group_code)
}

fn legacy_tax_code_for_key(key: &str) -> Option<&'static str> {
    match key {
        "service_tax_rate" => Some(TAX_CODE_SERVICE),
        "tourism_tax_rate" => Some(TAX_CODE_TOURISM),
        _ => None,
    }
}

fn parse_legacy_code_array(key: &str, raw: &str) -> Result<Vec<String>, ApiError> {
    let items: Vec<String> = serde_json::from_str(raw.trim()).map_err(|_| {
        ApiError::BadRequest(format!(
            "Setting '{key}' must be a JSON array of code strings"
        ))
    })?;
    let mut cleaned = Vec::with_capacity(items.len());
    for entry in items {
        let trimmed = crate::utils::sanitization::Sanitizer::sanitize_text(&entry)
            .trim()
            .to_string();
        if trimmed.is_empty() || trimmed.chars().count() > 64 {
            return Err(ApiError::BadRequest(format!(
                "Entries in '{key}' must be non-empty strings (max 64 chars)"
            )));
        }
        if !cleaned.contains(&trimmed) {
            cleaned.push(trimmed);
        }
    }
    Ok(cleaned)
}

async fn project_code_setting_value(pool: &DbPool, key: &str, current: String) -> String {
    let Some(group_code) = legacy_group_for_key(key) else {
        return current;
    };
    if let Ok(items) = code_setup_cache::get_active_codes(pool, group_code).await
        && !items.is_empty()
    {
        let codes: Vec<&str> = items.iter().map(|i| i.code.as_str()).collect();
        if let Ok(json) = serde_json::to_string(&codes) {
            return json;
        }
    }
    current
}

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
    let mut settings = SettingsRepository::find_all(pool).await?;
    for setting in &mut settings {
        if legacy_group_for_key(&setting.key).is_some() {
            setting.value =
                project_code_setting_value(pool, &setting.key, setting.value.clone()).await;
        }
    }
    Ok(match category {
        Some(category) => settings
            .into_iter()
            .filter(|setting| setting.category.as_deref() == Some(category))
            .collect(),
        None => settings,
    })
}

pub async fn list_public_settings(pool: &DbPool) -> Result<Vec<PublicSetting>, ApiError> {
    let mut settings = SettingsRepository::find_public(pool).await?;
    for setting in &mut settings {
        if legacy_group_for_key(&setting.key).is_some() {
            setting.value =
                project_code_setting_value(pool, &setting.key, setting.value.clone()).await;
        }
    }
    Ok(settings)
}

/// Hotel-local clock when today's new reservations appear on the strip.
pub const NEW_RESERVATION_VISIBLE_TIME_KEY: &str = "new_reservation_visible_time";

/// No existing setting is a morning "show new bookings" clock (check-in is
/// 15:00, check-out 11:00, night audit 23:00), so the product default is 07:00.
pub const DEFAULT_NEW_RESERVATION_VISIBLE_TIME: &str = "07:00";

/// Hotel-wide seasonal theme across web, mobile, and email interfaces.
pub const SEASONAL_THEME_KEY: &str = "seasonal_theme";
pub const DEFAULT_SEASONAL_THEME: &str = "normal";
pub const ALLOWED_SEASONAL_THEMES: &[&str] = &[
    "normal",
    "christmas",
    "hari_raya",
    "chinese_new_year",
    "deepavali",
    "new_year",
    "merdeka",
];

pub const SEASONAL_THEME_SURFACES_KEY: &str = "seasonal_theme_surfaces";
pub const SEASONAL_EFFECTS_INTENSITY_KEY: &str = "seasonal_effects_intensity";
pub const DEFAULT_SEASONAL_INTENSITY: &str = "standard";
pub const ALLOWED_SEASONAL_INTENSITIES: &[&str] = &["subtle", "standard", "festive"];
pub const SEASONAL_PROMO_BANNER_KEY: &str = "seasonal_promo_banner";
pub const SEASONAL_SCHEDULE_ACTIVE_ID_KEY: &str = "seasonal_schedule_active_id";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SeasonalThemeSurfaces {
    pub guest_landing: bool,
    pub guest_portal: bool,
    pub staff_pms: bool,
    pub android_staff: bool,
    pub guest_emails: bool,
}

impl Default for SeasonalThemeSurfaces {
    fn default() -> Self {
        Self {
            guest_landing: true,
            guest_portal: true,
            staff_pms: true,
            android_staff: true,
            guest_emails: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SeasonalPromoBanner {
    pub enabled: bool,
    pub custom_message: String,
    pub promo_code: String,
    pub cta_label: String,
}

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

pub fn normalize_seasonal_intensity(raw: &str) -> Result<String, ApiError> {
    let normalized = raw.trim().to_ascii_lowercase();
    if ALLOWED_SEASONAL_INTENSITIES.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid seasonal effects intensity '{}'. Expected one of: {}",
            raw.trim(),
            ALLOWED_SEASONAL_INTENSITIES.join(", ")
        )))
    }
}

pub fn normalize_seasonal_surfaces(raw: &str) -> Result<String, ApiError> {
    let value: serde_json::Value = serde_json::from_str(raw.trim()).map_err(|_| {
        ApiError::BadRequest("Setting 'seasonal_theme_surfaces' must be valid JSON".to_string())
    })?;
    let obj = value.as_object().ok_or_else(|| {
        ApiError::BadRequest("Setting 'seasonal_theme_surfaces' must be a JSON object".to_string())
    })?;
    let mut surfaces = SeasonalThemeSurfaces::default();
    for (k, v) in obj {
        let flag = v.as_bool().ok_or_else(|| {
            ApiError::BadRequest(format!(
                "Surface flag '{k}' in 'seasonal_theme_surfaces' must be a boolean"
            ))
        })?;
        match k.as_str() {
            "guest_landing" => surfaces.guest_landing = flag,
            "guest_portal" => surfaces.guest_portal = flag,
            "staff_pms" => surfaces.staff_pms = flag,
            "android_staff" => surfaces.android_staff = flag,
            "guest_emails" => surfaces.guest_emails = flag,
            _ => {
                return Err(ApiError::BadRequest(format!(
                    "Unknown surface key '{k}' in 'seasonal_theme_surfaces'"
                )));
            }
        }
    }
    serde_json::to_string(&surfaces)
        .map_err(|e| ApiError::Internal(format!("Failed to serialize surfaces: {e}")))
}

pub fn parse_seasonal_surfaces(raw: &str) -> SeasonalThemeSurfaces {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(raw.trim()) else {
        return SeasonalThemeSurfaces::default();
    };
    SeasonalThemeSurfaces {
        guest_landing: map
            .get("guest_landing")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        guest_portal: map
            .get("guest_portal")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        staff_pms: map
            .get("staff_pms")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        android_staff: map
            .get("android_staff")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        guest_emails: map
            .get("guest_emails")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
    }
}

fn sanitize_banner_text(raw: &str, field: &str, max_chars: usize) -> Result<String, ApiError> {
    if raw
        .chars()
        .any(|c| c == '\0' || (c.is_control() && c != ' '))
    {
        return Err(ApiError::BadRequest(format!(
            "Field '{field}' in 'seasonal_promo_banner' contains invalid control characters"
        )));
    }
    let trimmed = raw.trim().to_string();
    if trimmed.chars().count() > max_chars {
        return Err(ApiError::BadRequest(format!(
            "Field '{field}' in 'seasonal_promo_banner' exceeds {max_chars} characters"
        )));
    }
    Ok(trimmed)
}

pub fn normalize_seasonal_promo_banner(raw: &str) -> Result<String, ApiError> {
    let value: serde_json::Value = serde_json::from_str(raw.trim()).map_err(|_| {
        ApiError::BadRequest("Setting 'seasonal_promo_banner' must be valid JSON".to_string())
    })?;
    let obj = value.as_object().ok_or_else(|| {
        ApiError::BadRequest("Setting 'seasonal_promo_banner' must be a JSON object".to_string())
    })?;
    let mut banner = SeasonalPromoBanner::default();
    for (k, v) in obj {
        match k.as_str() {
            "enabled" => {
                banner.enabled = v.as_bool().ok_or_else(|| {
                    ApiError::BadRequest(
                        "Field 'enabled' in 'seasonal_promo_banner' must be a boolean".to_string(),
                    )
                })?;
            }
            "custom_message" => {
                let s = v.as_str().ok_or_else(|| {
                    ApiError::BadRequest(
                        "Field 'custom_message' in 'seasonal_promo_banner' must be a string"
                            .to_string(),
                    )
                })?;
                banner.custom_message = sanitize_banner_text(s, "custom_message", 240)?;
            }
            "promo_code" => {
                let s = v.as_str().ok_or_else(|| {
                    ApiError::BadRequest(
                        "Field 'promo_code' in 'seasonal_promo_banner' must be a string"
                            .to_string(),
                    )
                })?;
                banner.promo_code = sanitize_banner_text(s, "promo_code", 40)?.to_ascii_uppercase();
            }
            "cta_label" => {
                let s = v.as_str().ok_or_else(|| {
                    ApiError::BadRequest(
                        "Field 'cta_label' in 'seasonal_promo_banner' must be a string".to_string(),
                    )
                })?;
                banner.cta_label = sanitize_banner_text(s, "cta_label", 60)?;
            }
            _ => {
                return Err(ApiError::BadRequest(format!(
                    "Unknown field '{k}' in 'seasonal_promo_banner'"
                )));
            }
        }
    }
    serde_json::to_string(&banner)
        .map_err(|e| ApiError::Internal(format!("Failed to serialize promo banner: {e}")))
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

fn is_manager_delegated_setting(key: &str) -> bool {
    matches!(
        key,
        NEW_RESERVATION_VISIBLE_TIME_KEY
            | SEASONAL_THEME_KEY
            | SEASONAL_THEME_SURFACES_KEY
            | SEASONAL_EFFECTS_INTENSITY_KEY
            | SEASONAL_PROMO_BANNER_KEY
    )
}

async fn has_admin_or_manager_role(pool: &DbPool, user_id: i64) -> Result<bool, ApiError> {
    let roles = crate::core::auth::AuthService::get_user_roles(pool, user_id)
        .await
        .map_err(|err| ApiError::Database(err.to_string()))?;
    Ok(roles
        .iter()
        .any(|role| matches!(role.as_str(), "admin" | "manager" | "super_admin")))
}

/// Authorize admins (`settings:update`) or managers for seasonal theme settings & schedules.
pub async fn authorize_seasonal_manager(pool: &DbPool, user_id: i64) -> Result<(), ApiError> {
    let can_update =
        crate::core::auth::AuthService::check_permission(pool, user_id, "settings:update")
            .await
            .map_err(|err| ApiError::Database(err.to_string()))?;
    if can_update || has_admin_or_manager_role(pool, user_id).await? {
        return Ok(());
    }
    Err(ApiError::Forbidden(
        "Missing permission: settings:update".to_string(),
    ))
}

/// `settings:update` covers every ordinary setting (admins). The new-reservation
/// clock and seasonal theme controls are also editable by a manager, and by nobody else.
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
    if is_manager_delegated_setting(key) {
        if has_admin_or_manager_role(pool, user_id).await? {
            return Ok(());
        }
        return Err(ApiError::Forbidden(
            "Only an admin or a manager can change this setting".to_string(),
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
    if key == SEASONAL_THEME_SURFACES_KEY {
        input.value = normalize_seasonal_surfaces(&input.value)?;
    }
    if key == SEASONAL_EFFECTS_INTENSITY_KEY {
        input.value = normalize_seasonal_intensity(&input.value)?;
    }
    if key == SEASONAL_PROMO_BANNER_KEY {
        input.value = normalize_seasonal_promo_banner(&input.value)?;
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

    let setting = if let Some(group_code) = legacy_group_for_key(key) {
        let codes = parse_legacy_code_array(key, &input.value)?;
        let normalized_json = serde_json::to_string(&codes)
            .map_err(|e| ApiError::Internal(format!("Failed to serialize code array: {e}")))?;
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let updated =
            SettingsRepository::update_value_by_user_tx(&mut tx, key, &normalized_json, user_id)
                .await?
                .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?;
        CodeSetupRepository::sync_legacy_codes_tx(&mut tx, group_code, &codes, user_id).await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "settings_changed",
                resource_type: "system_setting",
                resource_id: Some(updated.id),
                details: Some(serde_json::json!({
                    "key": key,
                    "old_value": old_value,
                    "new_value": updated.value
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;
        settings_cache::invalidate_key(pool, key).await;
        code_setup_cache::invalidate_group(pool, group_code).await;
        return Ok(updated);
    } else if let Some(tax_code) = legacy_tax_code_for_key(key) {
        let rate = input.value.trim().parse::<Decimal>().map_err(|_| {
            ApiError::BadRequest(format!("Setting '{key}' must contain a valid number"))
        })?;
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let today = hotel_today(&mut *tx).await.map_err(ApiError::from)?;
        let updated =
            SettingsRepository::update_value_by_user_tx(&mut tx, key, &input.value, user_id)
                .await?
                .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?;
        TaxScheduleRepository::sync_rate_from_legacy_setting_tx(
            &mut tx, tax_code, rate, today, user_id,
        )
        .await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "settings_changed",
                resource_type: "system_setting",
                resource_id: Some(updated.id),
                details: Some(serde_json::json!({
                    "key": key,
                    "old_value": old_value,
                    "new_value": updated.value
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;
        settings_cache::invalidate_key(pool, key).await;
        tax_schedule_cache::invalidate_all(pool).await;
        return Ok(updated);
    } else {
        SettingsRepository::update_value_by_user(pool, key, &input.value, user_id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?
    };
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

    if let Some(group_code) = legacy_group_for_key(key) {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let setting = SettingsRepository::reset_to_default_tx(&mut tx, key, user_id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?;
        if let Ok(codes) = parse_legacy_code_array(key, &setting.value) {
            CodeSetupRepository::sync_legacy_codes_tx(&mut tx, group_code, &codes, user_id).await?;
        }
        AuditLog::log_event_tx(
            &mut tx,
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
        tx.commit().await.map_err(ApiError::from)?;
        settings_cache::invalidate_key(pool, key).await;
        code_setup_cache::invalidate_group(pool, group_code).await;
        return Ok(setting);
    }

    if let Some(tax_code) = legacy_tax_code_for_key(key) {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let today = hotel_today(&mut *tx).await.map_err(ApiError::from)?;
        let setting = SettingsRepository::reset_to_default_tx(&mut tx, key, user_id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Setting '{}' not found", key)))?;
        if let Ok(rate) = setting.value.trim().parse::<Decimal>() {
            TaxScheduleRepository::sync_rate_from_legacy_setting_tx(
                &mut tx, tax_code, rate, today, user_id,
            )
            .await?;
        }
        AuditLog::log_event_tx(
            &mut tx,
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
        tx.commit().await.map_err(ApiError::from)?;
        settings_cache::invalidate_key(pool, key).await;
        tax_schedule_cache::invalidate_all(pool).await;
        return Ok(setting);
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
    if let Ok(items) = code_setup_cache::get_active_codes(pool, "RATE_CODE").await
        && !items.is_empty()
    {
        return Ok(RateCodesResponse {
            rate_codes: items.into_iter().map(|i| i.code).collect(),
        });
    }
    let value = get_setting_value(pool, "rate_codes").await?;
    let rate_codes: Vec<String> = serde_json::from_str(&value)
        .unwrap_or_else(|_| vec!["RACK".to_string(), "OVR".to_string()]);

    Ok(RateCodesResponse { rate_codes })
}

pub async fn get_market_codes(pool: &DbPool) -> Result<MarketCodesResponse, ApiError> {
    if let Ok(items) = code_setup_cache::get_active_codes(pool, "MARKET_CODE").await
        && !items.is_empty()
    {
        return Ok(MarketCodesResponse {
            market_codes: items.into_iter().map(|i| i.code).collect(),
        });
    }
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

fn sanitize_schedule_label(raw: Option<String>, fallback_season: &str) -> Result<String, ApiError> {
    let label = raw.unwrap_or_default().trim().to_string();
    if label
        .chars()
        .any(|c| c == '\0' || (c.is_control() && c != ' '))
    {
        return Err(ApiError::BadRequest(
            "Schedule label contains invalid control characters".to_string(),
        ));
    }
    if label.chars().count() > 120 {
        return Err(ApiError::BadRequest(
            "Schedule label must be 120 characters or fewer".to_string(),
        ));
    }
    if label.is_empty() {
        Ok(fallback_season.replace('_', " "))
    } else {
        Ok(label)
    }
}

pub async fn list_seasonal_schedules(
    pool: &DbPool,
) -> Result<Vec<SeasonalThemeSchedule>, ApiError> {
    SettingsRepository::list_seasonal_schedules(pool).await
}

pub async fn create_seasonal_schedule(
    pool: &DbPool,
    input: CreateSeasonalScheduleInput,
    user_id: i64,
) -> Result<SeasonalThemeSchedule, ApiError> {
    let season = normalize_seasonal_theme(&input.season)?;
    let auto_revert_to = normalize_seasonal_theme(
        input
            .auto_revert_to
            .as_deref()
            .unwrap_or(DEFAULT_SEASONAL_THEME),
    )?;
    if input.ends_at <= input.starts_at {
        return Err(ApiError::BadRequest(
            "Schedule end timestamp must be after start timestamp".to_string(),
        ));
    }
    let label = sanitize_schedule_label(input.label, &season)?;
    let priority = input.priority.unwrap_or(0);
    let enabled = input.enabled.unwrap_or(true);

    let created = SettingsRepository::insert_seasonal_schedule(
        pool,
        &season,
        &label,
        input.starts_at,
        input.ends_at,
        priority,
        &auto_revert_to,
        enabled,
        user_id,
    )
    .await?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "seasonal_schedule_created",
            resource_type: "seasonal_theme_schedule",
            resource_id: Some(created.id),
            details: Some(serde_json::json!({
                "season": created.season,
                "starts_at": created.starts_at,
                "ends_at": created.ends_at,
            })),
            ..Default::default()
        },
    )
    .await;

    let _ = super::seasonal_scheduler::evaluate_seasonal_schedules(pool).await;
    Ok(created)
}

pub async fn update_seasonal_schedule(
    pool: &DbPool,
    id: i64,
    input: UpdateSeasonalScheduleInput,
    user_id: i64,
) -> Result<SeasonalThemeSchedule, ApiError> {
    let existing = SettingsRepository::find_seasonal_schedule_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Seasonal schedule {id} not found")))?;

    let season = match input.season.as_deref() {
        Some(raw) => normalize_seasonal_theme(raw)?,
        None => existing.season,
    };
    let auto_revert_to = match input.auto_revert_to.as_deref() {
        Some(raw) => normalize_seasonal_theme(raw)?,
        None => existing.auto_revert_to,
    };
    let starts_at = input.starts_at.unwrap_or(existing.starts_at);
    let ends_at = input.ends_at.unwrap_or(existing.ends_at);
    if ends_at <= starts_at {
        return Err(ApiError::BadRequest(
            "Schedule end timestamp must be after start timestamp".to_string(),
        ));
    }
    let label = match input.label {
        Some(raw) => sanitize_schedule_label(Some(raw), &season)?,
        None => existing.label,
    };
    let priority = input.priority.unwrap_or(existing.priority);
    let enabled = input.enabled.unwrap_or(existing.enabled);

    let updated = SettingsRepository::update_seasonal_schedule(
        pool,
        id,
        &season,
        &label,
        starts_at,
        ends_at,
        priority,
        &auto_revert_to,
        enabled,
    )
    .await?
    .ok_or_else(|| ApiError::NotFound(format!("Seasonal schedule {id} not found")))?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "seasonal_schedule_updated",
            resource_type: "seasonal_theme_schedule",
            resource_id: Some(updated.id),
            details: Some(serde_json::json!({
                "season": updated.season,
                "enabled": updated.enabled,
            })),
            ..Default::default()
        },
    )
    .await;

    let _ = super::seasonal_scheduler::evaluate_seasonal_schedules(pool).await;
    Ok(updated)
}

pub async fn delete_seasonal_schedule(
    pool: &DbPool,
    id: i64,
    user_id: i64,
) -> Result<(), ApiError> {
    let deleted = SettingsRepository::delete_seasonal_schedule(pool, id).await?;
    if !deleted {
        return Err(ApiError::NotFound(format!(
            "Seasonal schedule {id} not found"
        )));
    }

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "seasonal_schedule_deleted",
            resource_type: "seasonal_theme_schedule",
            resource_id: Some(id),
            details: None,
            ..Default::default()
        },
    )
    .await;

    let _ = super::seasonal_scheduler::evaluate_seasonal_schedules(pool).await;
    Ok(())
}

pub async fn apply_seasonal_presets(
    pool: &DbPool,
    year: Option<i32>,
    user_id: i64,
) -> Result<ApplySeasonalPresetsResult, ApiError> {
    use chrono::Datelike as _;
    let target_year = year.unwrap_or_else(|| chrono::Utc::now().year());
    if !(2024..=2100).contains(&target_year) {
        return Err(ApiError::BadRequest(
            "Year must be between 2024 and 2100".to_string(),
        ));
    }
    let presets = super::seasonal_scheduler::malaysian_festive_presets(target_year);
    let mut created = Vec::new();
    let mut skipped = 0usize;

    for preset in presets {
        let exists = SettingsRepository::exists_seasonal_schedule_window(
            pool,
            &preset.season,
            preset.starts_at,
            preset.ends_at,
        )
        .await?;
        if exists {
            skipped += 1;
            continue;
        }
        let label = sanitize_schedule_label(preset.label, &preset.season)?;
        let row = SettingsRepository::insert_seasonal_schedule(
            pool,
            &preset.season,
            &label,
            preset.starts_at,
            preset.ends_at,
            preset.priority.unwrap_or(10),
            preset
                .auto_revert_to
                .as_deref()
                .unwrap_or(DEFAULT_SEASONAL_THEME),
            preset.enabled.unwrap_or(true),
            user_id,
        )
        .await?;
        created.push(row);
    }

    let _ = super::seasonal_scheduler::evaluate_seasonal_schedules(pool).await;
    Ok(ApplySeasonalPresetsResult { created, skipped })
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
    use super::{
        ALLOWED_SEASONAL_INTENSITIES, ALLOWED_SEASONAL_THEMES, DEFAULT_SEASONAL_INTENSITY,
        DEFAULT_SEASONAL_THEME, SeasonalThemeSurfaces, normalize_seasonal_intensity,
        normalize_seasonal_promo_banner, normalize_seasonal_surfaces, normalize_seasonal_theme,
        parse_seasonal_surfaces,
    };

    #[test]
    fn defaults_to_normal_and_accepts_all_registered_seasons() {
        assert_eq!(DEFAULT_SEASONAL_THEME, "normal");
        assert_eq!(ALLOWED_SEASONAL_THEMES.len(), 7);
        for season in ALLOWED_SEASONAL_THEMES {
            assert_eq!(normalize_seasonal_theme(season).unwrap(), *season);
        }
        assert_eq!(
            normalize_seasonal_theme("  Christmas ").unwrap(),
            "christmas"
        );
        assert_eq!(normalize_seasonal_theme("HARI_RAYA").unwrap(), "hari_raya");
        assert_eq!(normalize_seasonal_theme("new_year").unwrap(), "new_year");
        assert_eq!(normalize_seasonal_theme("MERDEKA").unwrap(), "merdeka");
    }

    #[test]
    fn rejects_unknown_seasonal_themes() {
        for raw in ["", "halloween", "winter", "cny", "raya"] {
            assert!(normalize_seasonal_theme(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn validates_surfaces_json_and_defaults_safely() {
        let normalized = normalize_seasonal_surfaces(r#"{"staff_pms":false,"guest_emails":true}"#)
            .expect("valid surfaces must normalize");
        let parsed = parse_seasonal_surfaces(&normalized);
        assert_eq!(
            parsed,
            SeasonalThemeSurfaces {
                guest_landing: true,
                guest_portal: true,
                staff_pms: false,
                android_staff: true,
                guest_emails: true,
            }
        );
        assert!(normalize_seasonal_surfaces("not json").is_err());
        assert!(normalize_seasonal_surfaces("[]").is_err());
        assert!(normalize_seasonal_surfaces(r#"{"staff_pms":"yes"}"#).is_err());
        assert!(normalize_seasonal_surfaces(r#"{"unknown":true}"#).is_err());
    }

    #[test]
    fn validates_intensity_tiers() {
        assert_eq!(DEFAULT_SEASONAL_INTENSITY, "standard");
        for tier in ALLOWED_SEASONAL_INTENSITIES {
            assert_eq!(normalize_seasonal_intensity(tier).unwrap(), *tier);
        }
        assert_eq!(
            normalize_seasonal_intensity(" FESTIVE ").unwrap(),
            "festive"
        );
        assert!(normalize_seasonal_intensity("extreme").is_err());
    }

    #[test]
    fn validates_promo_banner_json() {
        let ok = normalize_seasonal_promo_banner(
            r#"{"enabled":true,"custom_message":"Selamat Hari Raya","promo_code":" raya26 ","cta_label":"Book now"}"#,
        )
        .unwrap();
        let decoded: serde_json::Value = serde_json::from_str(&ok).unwrap();
        assert_eq!(decoded["enabled"], true);
        assert_eq!(decoded["promo_code"], "RAYA26");
        assert!(normalize_seasonal_promo_banner(r#"{"enabled":"yes"}"#).is_err());
        assert!(normalize_seasonal_promo_banner(r#"{"bogus":1}"#).is_err());
        let too_long = format!(r#"{{"custom_message":"{}"}}"#, "a".repeat(241));
        assert!(normalize_seasonal_promo_banner(&too_long).is_err());
    }
}
