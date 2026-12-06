//! Background scheduler & Malaysian festive presets for automated seasonal theme windows.

use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};
use tokio::time::{Duration, sleep};

use super::models::CreateSeasonalScheduleInput;
use super::repository::SettingsRepository;
use super::service::{
    DEFAULT_SEASONAL_THEME, SEASONAL_SCHEDULE_ACTIVE_ID_KEY, SEASONAL_THEME_KEY,
    normalize_seasonal_theme,
};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::settings_cache;
use crate::models::AuditEvent;
use crate::modules::realtime::hub::DataChangeHub;
use crate::services::audit::AuditLog;

const EVAL_INTERVAL: Duration = Duration::from_secs(60);

/// Encode the active schedule id and its resolved season together (`<id>:<season>`)
/// so editing an active schedule's season triggers an update without breaking
/// front-desk manual overrides when both id and season remain unchanged.
fn active_schedule_token(id: i64, season: &str) -> String {
    format!("{id}:{season}")
}

fn parse_tracked_schedule_id(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.split(':').next()?.parse::<i64>().ok()
}

/// Evaluate scheduled festive windows and apply or revert `seasonal_theme`.
///
/// Precedence rules:
/// 1. When an enabled schedule covers `CURRENT_TIMESTAMP` and its `<id>:<season>`
///    token differs from the tracked `seasonal_schedule_active_id`, switch
///    `seasonal_theme` to that schedule's season and stamp the new token.
///    If both schedule id and season still match, leave `seasonal_theme`
///    untouched so a front-desk manual override during a festival sticks.
/// 2. When no enabled schedule covers `CURRENT_TIMESTAMP` and
///    `seasonal_schedule_active_id` is non-empty, revert `seasonal_theme` to
///    that schedule's `auto_revert_to` (or `normal` if deleted) and clear the tracker.
pub async fn evaluate_seasonal_schedules(pool: &DbPool) -> Result<bool, ApiError> {
    let active_schedule = SettingsRepository::find_active_seasonal_schedule(pool).await?;
    let tracked_raw = SettingsRepository::get_value(pool, SEASONAL_SCHEDULE_ACTIVE_ID_KEY)
        .await?
        .unwrap_or_default()
        .trim()
        .to_string();

    if let Some(schedule) = active_schedule {
        let target_season = normalize_seasonal_theme(&schedule.season)
            .unwrap_or_else(|_| DEFAULT_SEASONAL_THEME.to_string());
        let next_token = active_schedule_token(schedule.id, &target_season);
        if tracked_raw == next_token {
            return Ok(false);
        }
        apply_transition(
            pool,
            &target_season,
            &next_token,
            "seasonal_schedule_activated",
            Some(schedule.id),
        )
        .await?;
        return Ok(true);
    }

    if tracked_raw.is_empty() {
        return Ok(false);
    }

    let tracked_schedule_id = parse_tracked_schedule_id(&tracked_raw);
    let revert_to = match tracked_schedule_id {
        Some(id) => match SettingsRepository::find_seasonal_schedule_by_id(pool, id).await? {
            Some(prev) => normalize_seasonal_theme(&prev.auto_revert_to)
                .unwrap_or_else(|_| DEFAULT_SEASONAL_THEME.to_string()),
            None => DEFAULT_SEASONAL_THEME.to_string(),
        },
        None => DEFAULT_SEASONAL_THEME.to_string(),
    };

    apply_transition(
        pool,
        &revert_to,
        "",
        "seasonal_schedule_reverted",
        tracked_schedule_id,
    )
    .await?;
    Ok(true)
}

async fn apply_transition(
    pool: &DbPool,
    next_season: &str,
    next_tracked_id: &str,
    action: &str,
    schedule_id: Option<i64>,
) -> Result<(), ApiError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    sqlx::query(
        "INSERT INTO system_settings (key, value, description, category) \
         VALUES ($1, $2, $3, 'appearance') \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = CURRENT_TIMESTAMP",
    )
    .bind(SEASONAL_THEME_KEY)
    .bind(next_season)
    .bind("Active seasonal theme preset")
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    sqlx::query(
        "INSERT INTO system_settings (key, value, description, category) \
         VALUES ($1, $2, $3, 'appearance') \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = CURRENT_TIMESTAMP",
    )
    .bind(SEASONAL_SCHEDULE_ACTIVE_ID_KEY)
    .bind(next_tracked_id)
    .bind("Currently tracked seasonal schedule token")
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    settings_cache::invalidate_key(pool, SEASONAL_THEME_KEY).await;
    settings_cache::invalidate_key(pool, SEASONAL_SCHEDULE_ACTIVE_ID_KEY).await;

    if let Some(hub) = DataChangeHub::for_fanout(pool.clone()) {
        hub.publish_data_changed("settings");
    }

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action,
            resource_type: "seasonal_theme_schedule",
            resource_id: schedule_id,
            details: Some(serde_json::json!({
                "season": next_season,
                "tracked_schedule_id": next_tracked_id,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(())
}

/// Long-running leader task checking scheduled theme transitions every 60 seconds.
pub async fn run(pool: DbPool) {
    loop {
        if let Err(err) = evaluate_seasonal_schedules(&pool).await {
            log::warn!("seasonal theme scheduler tick failed: {err}");
        }
        sleep(EVAL_INTERVAL).await;
    }
}

fn myt_start_of_day(year: i32, month: u32, day: u32) -> DateTime<Utc> {
    let offset = FixedOffset::east_opt(8 * 3600).expect("UTC+8 fixed offset is valid");
    let date = NaiveDate::from_ymd_opt(year, month, day)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, 1, 1).expect("Jan 1 is always valid"));
    let naive = date.and_time(NaiveTime::MIN);
    offset
        .from_local_datetime(&naive)
        .single()
        .expect("UTC+8 has no DST ambiguity")
        .with_timezone(&Utc)
}

/// Annual Malaysian festive calendar windows (UTC+8 hotel boundaries).
pub fn malaysian_festive_presets(year: i32) -> Vec<CreateSeasonalScheduleInput> {
    let clamped_year = year.clamp(2024, 2100);
    let (cny_start, cny_end) = match clamped_year {
        2026 => ((2, 14), (2, 23)),
        2027 => ((2, 3), (2, 12)),
        2028 => ((1, 23), (2, 1)),
        _ => ((1, 25), (2, 5)),
    };
    let (raya_start, raya_end) = match clamped_year {
        2026 => ((3, 18), (3, 27)),
        2027 => ((3, 7), (3, 16)),
        2028 => ((2, 24), (3, 4)),
        _ => ((3, 15), (3, 24)),
    };
    let (deepavali_start, deepavali_end) = match clamped_year {
        2026 => ((11, 5), (11, 12)),
        2027 => ((10, 25), (11, 1)),
        2028 => ((10, 14), (10, 21)),
        _ => ((10, 28), (11, 4)),
    };

    vec![
        CreateSeasonalScheduleInput {
            season: "chinese_new_year".to_string(),
            label: Some(format!("Chinese New Year {clamped_year}")),
            starts_at: myt_start_of_day(clamped_year, cny_start.0, cny_start.1),
            ends_at: myt_start_of_day(clamped_year, cny_end.0, cny_end.1),
            priority: Some(10),
            auto_revert_to: Some("normal".to_string()),
            enabled: Some(true),
        },
        CreateSeasonalScheduleInput {
            season: "hari_raya".to_string(),
            label: Some(format!("Hari Raya Aidilfitri {clamped_year}")),
            starts_at: myt_start_of_day(clamped_year, raya_start.0, raya_start.1),
            ends_at: myt_start_of_day(clamped_year, raya_end.0, raya_end.1),
            priority: Some(10),
            auto_revert_to: Some("normal".to_string()),
            enabled: Some(true),
        },
        CreateSeasonalScheduleInput {
            season: "merdeka".to_string(),
            label: Some(format!("Merdeka & Malaysia Day {clamped_year}")),
            starts_at: myt_start_of_day(clamped_year, 8, 29),
            ends_at: myt_start_of_day(clamped_year, 9, 17),
            priority: Some(10),
            auto_revert_to: Some("normal".to_string()),
            enabled: Some(true),
        },
        CreateSeasonalScheduleInput {
            season: "deepavali".to_string(),
            label: Some(format!("Deepavali {clamped_year}")),
            starts_at: myt_start_of_day(clamped_year, deepavali_start.0, deepavali_start.1),
            ends_at: myt_start_of_day(clamped_year, deepavali_end.0, deepavali_end.1),
            priority: Some(10),
            auto_revert_to: Some("normal".to_string()),
            enabled: Some(true),
        },
        CreateSeasonalScheduleInput {
            season: "christmas".to_string(),
            label: Some(format!("Christmas {clamped_year}")),
            starts_at: myt_start_of_day(clamped_year, 12, 15),
            ends_at: myt_start_of_day(clamped_year, 12, 27),
            priority: Some(10),
            auto_revert_to: Some("normal".to_string()),
            enabled: Some(true),
        },
        CreateSeasonalScheduleInput {
            season: "new_year".to_string(),
            label: Some(format!("New Year's Eve {clamped_year}")),
            starts_at: myt_start_of_day(clamped_year, 12, 30),
            ends_at: myt_start_of_day(clamped_year + 1, 1, 3),
            priority: Some(15),
            auto_revert_to: Some("normal".to_string()),
            enabled: Some(true),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_six_ordered_valid_presets() {
        let presets = malaysian_festive_presets(2026);
        assert_eq!(presets.len(), 6);
        for item in &presets {
            assert!(
                item.ends_at > item.starts_at,
                "preset {} must have ends_at > starts_at",
                item.label.as_deref().unwrap_or("")
            );
            assert!(
                normalize_seasonal_theme(&item.season).is_ok(),
                "invalid preset season {}",
                item.season
            );
        }
        assert_eq!(presets[5].season, "new_year");
        assert!(presets[5].ends_at > myt_start_of_day(2027, 1, 2));
    }

    #[test]
    fn active_schedule_token_tracks_edited_seasons_and_parses_legacy_ids() {
        let christmas_tok = active_schedule_token(42, "christmas");
        let new_year_tok = active_schedule_token(42, "new_year");
        assert_ne!(christmas_tok, new_year_tok);
        assert_eq!(parse_tracked_schedule_id(&christmas_tok), Some(42));
        assert_eq!(parse_tracked_schedule_id(&new_year_tok), Some(42));
        assert_eq!(parse_tracked_schedule_id("42"), Some(42));
        assert_eq!(parse_tracked_schedule_id("  "), None);
        assert_eq!(parse_tracked_schedule_id("invalid"), None);
    }
}
