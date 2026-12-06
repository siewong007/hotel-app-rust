//! System settings repository for database operations

use super::models::{PublicSetting, SeasonalThemeSchedule, SystemSetting};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use chrono::{DateTime, Utc};

pub struct SettingsRepository;

/// The full `SystemSetting` projection. `default_value` is read through
/// `to_jsonb` so the query keeps working on databases installed before the
/// column existed — those report NULL, i.e. "no recorded default".
const SETTING_COLUMNS: &str = "id, key, value, description, category, is_public, value_type, \
     created_at, updated_at, \
     to_jsonb(system_settings)->>'default_value' AS default_value";

impl SettingsRepository {
    /// Find all settings
    pub async fn find_all(pool: &DbPool) -> Result<Vec<SystemSetting>, ApiError> {
        sqlx::query_as::<_, SystemSetting>(sqlx::AssertSqlSafe(format!(
            "SELECT {SETTING_COLUMNS} FROM system_settings ORDER BY category, key"
        )))
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Find the settings marked `is_public` in the schema (branding, contact
    /// details, check-in/out times). These are served without authentication so
    /// the login screen and a freshly installed browser can render the real
    /// hotel identity instead of the frontend's built-in defaults.
    pub async fn find_public(pool: &DbPool) -> Result<Vec<PublicSetting>, ApiError> {
        sqlx::query_as::<_, PublicSetting>(
            r#"
            SELECT key, value
            FROM system_settings
            WHERE is_public = true
            ORDER BY key
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Find setting by key
    #[allow(dead_code)] // used by tests/audit_analytics_settings.rs
    pub async fn find_by_key(pool: &DbPool, key: &str) -> Result<Option<SystemSetting>, ApiError> {
        sqlx::query_as::<_, SystemSetting>(sqlx::AssertSqlSafe(format!(
            "SELECT {SETTING_COLUMNS} FROM system_settings WHERE key = $1"
        )))
        .bind(key)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Get setting value
    pub async fn get_value(pool: &DbPool, key: &str) -> Result<Option<String>, ApiError> {
        sqlx::query_scalar("SELECT value FROM system_settings WHERE key = $1")
            .bind(key)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// When this setting last changed. `None` when the key has never been
    /// written. Used as a policy-effective-from stamp by callers that must
    /// date a rule from the moment an administrator turned it on.
    pub async fn updated_at(pool: &DbPool, key: &str) -> Result<Option<DateTime<Utc>>, ApiError> {
        sqlx::query_scalar(concat!(
            "SELECT updated_at FROM system_settings WHERE key = ",
            crate::param!(1)
        ))
        .bind(key)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Update setting value and stamp the user that changed it.
    pub async fn update_value_by_user(
        pool: &DbPool,
        key: &str,
        value: &str,
        user_id: i64,
    ) -> Result<Option<SystemSetting>, ApiError> {
        sqlx::query_as::<_, SystemSetting>(sqlx::AssertSqlSafe(format!(
            "UPDATE system_settings \
             SET value = $1, updated_at = CURRENT_TIMESTAMP, updated_by = $2 \
             WHERE key = $3 \
             RETURNING {SETTING_COLUMNS}"
        )))
        .bind(value)
        .bind(user_id)
        .bind(key)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn update_value_by_user_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        key: &str,
        value: &str,
        user_id: i64,
    ) -> Result<Option<SystemSetting>, ApiError> {
        sqlx::query_as::<_, SystemSetting>(sqlx::AssertSqlSafe(format!(
            "UPDATE system_settings \
             SET value = $1, updated_at = CURRENT_TIMESTAMP, updated_by = $2 \
             WHERE key = $3 \
             RETURNING {SETTING_COLUMNS}"
        )))
        .bind(value)
        .bind(user_id)
        .bind(key)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Restore a setting to its recorded default. Returns `None` when the key
    /// does not exist or has no `default_value` — the service distinguishes
    /// the two cases via `find_by_key` first.
    pub async fn reset_to_default(
        pool: &DbPool,
        key: &str,
        user_id: i64,
    ) -> Result<Option<SystemSetting>, ApiError> {
        sqlx::query_as::<_, SystemSetting>(sqlx::AssertSqlSafe(format!(
            "UPDATE system_settings \
             SET value = to_jsonb(system_settings)->>'default_value', \
                 updated_at = CURRENT_TIMESTAMP, updated_by = $2 \
             WHERE key = $1 \
               AND to_jsonb(system_settings)->>'default_value' IS NOT NULL \
             RETURNING {SETTING_COLUMNS}"
        )))
        .bind(key)
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn reset_to_default_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        key: &str,
        user_id: i64,
    ) -> Result<Option<SystemSetting>, ApiError> {
        sqlx::query_as::<_, SystemSetting>(sqlx::AssertSqlSafe(format!(
            "UPDATE system_settings \
             SET value = to_jsonb(system_settings)->>'default_value', \
                 updated_at = CURRENT_TIMESTAMP, updated_by = $2 \
             WHERE key = $1 \
               AND to_jsonb(system_settings)->>'default_value' IS NOT NULL \
             RETURNING {SETTING_COLUMNS}"
        )))
        .bind(key)
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Auto check in today's confirmed bookings that reached the configured check-in time.
    pub async fn auto_check_in_bookings(
        pool: &DbPool,
        check_in_time: &str,
        check_out_time: &str,
        requires_ekyc: bool,
    ) -> Result<u64, ApiError> {
        let ekyc_clause = if requires_ekyc {
            r#"
              AND (
                    SELECT e.status
                    FROM ekyc_verifications e
                    WHERE e.guest_id = bookings.guest_id
                    ORDER BY COALESCE(e.submitted_at, e.created_at) DESC, e.updated_at DESC, e.id DESC
                    LIMIT 1
                  ) IN ('approved', 'verified')
              AND COALESCE((
                    SELECT e.self_checkin_enabled
                    FROM ekyc_verifications e
                    WHERE e.guest_id = bookings.guest_id
                    ORDER BY COALESCE(e.submitted_at, e.created_at) DESC, e.updated_at DESC, e.id DESC
                    LIMIT 1
                  ), false) = true
            "#
        } else {
            ""
        };

        let query = format!(
            r#"
            UPDATE bookings
            SET status = 'auto_checked_in', updated_at = CURRENT_TIMESTAMP
            WHERE status = 'confirmed'
              AND check_in_date = CURRENT_DATE
              AND CURRENT_TIME >= $1::TIME
              {ekyc_clause}
            "#
        );
        let _ = check_out_time;

        sqlx::query(sqlx::AssertSqlSafe(&*query))
            .bind(check_in_time)
            .execute(pool)
            .await
            .map(|result| result.rows_affected())
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Mark rooms occupied for bookings auto-checked-in today.
    pub async fn mark_auto_checked_in_rooms_occupied(pool: &DbPool) -> Result<u64, ApiError> {
        let query = r#"
            UPDATE rooms
            SET status = 'occupied'
            WHERE id IN (
                SELECT room_id FROM bookings
                WHERE status = 'auto_checked_in'
                  AND check_in_date = CURRENT_DATE
            )
            "#;

        sqlx::query(query)
            .execute(pool)
            .await
            .map(|result| result.rows_affected())
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Mark checked-in bookings late after the configured checkout time.
    pub async fn mark_late_checkouts(pool: &DbPool, check_out_time: &str) -> Result<u64, ApiError> {
        let query = r#"
            UPDATE bookings
            SET status = 'late_checkout', updated_at = CURRENT_TIMESTAMP
            WHERE status IN ('checked_in', 'auto_checked_in')
              AND check_out_date = CURRENT_DATE
              AND CURRENT_TIME > $1::TIME
            "#;

        sqlx::query(query)
            .bind(check_out_time)
            .execute(pool)
            .await
            .map(|result| result.rows_affected())
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Create or update setting
    #[allow(dead_code)] // used by tests/audit_analytics_settings.rs
    pub async fn upsert(
        pool: &DbPool,
        key: &str,
        value: &str,
        description: Option<&str>,
        category: Option<&str>,
    ) -> Result<SystemSetting, ApiError> {
        sqlx::query_as::<_, SystemSetting>(sqlx::AssertSqlSafe(format!(
            "INSERT INTO system_settings (key, value, description, category) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (key) DO UPDATE SET value = $2, updated_at = CURRENT_TIMESTAMP \
             RETURNING {SETTING_COLUMNS}"
        )))
        .bind(key)
        .bind(value)
        .bind(description)
        .bind(category)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Update an existing setting from a background scheduler without a user actor.
    pub async fn update_value_system(
        pool: &DbPool,
        key: &str,
        value: &str,
    ) -> Result<u64, ApiError> {
        sqlx::query(
            "UPDATE system_settings SET value = $1, updated_at = CURRENT_TIMESTAMP WHERE key = $2",
        )
        .bind(value)
        .bind(key)
        .execute(pool)
        .await
        .map(|res| res.rows_affected())
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn list_seasonal_schedules(
        pool: &DbPool,
    ) -> Result<Vec<SeasonalThemeSchedule>, ApiError> {
        sqlx::query_as::<_, SeasonalThemeSchedule>(
            "SELECT id, season, label, starts_at, ends_at, priority, auto_revert_to, \
                    enabled, created_by, created_at, updated_at \
             FROM seasonal_theme_schedules \
             ORDER BY starts_at ASC, priority DESC, id ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn find_seasonal_schedule_by_id(
        pool: &DbPool,
        id: i64,
    ) -> Result<Option<SeasonalThemeSchedule>, ApiError> {
        sqlx::query_as::<_, SeasonalThemeSchedule>(
            "SELECT id, season, label, starts_at, ends_at, priority, auto_revert_to, \
                    enabled, created_by, created_at, updated_at \
             FROM seasonal_theme_schedules \
             WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn find_active_seasonal_schedule(
        pool: &DbPool,
    ) -> Result<Option<SeasonalThemeSchedule>, ApiError> {
        sqlx::query_as::<_, SeasonalThemeSchedule>(
            "SELECT id, season, label, starts_at, ends_at, priority, auto_revert_to, \
                    enabled, created_by, created_at, updated_at \
             FROM seasonal_theme_schedules \
             WHERE enabled = true \
               AND starts_at <= CURRENT_TIMESTAMP \
               AND ends_at > CURRENT_TIMESTAMP \
             ORDER BY priority DESC, starts_at DESC, id DESC \
             LIMIT 1",
        )
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_seasonal_schedule(
        pool: &DbPool,
        season: &str,
        label: &str,
        starts_at: DateTime<Utc>,
        ends_at: DateTime<Utc>,
        priority: i32,
        auto_revert_to: &str,
        enabled: bool,
        created_by: i64,
    ) -> Result<SeasonalThemeSchedule, ApiError> {
        sqlx::query_as::<_, SeasonalThemeSchedule>(
            "INSERT INTO seasonal_theme_schedules \
                 (season, label, starts_at, ends_at, priority, auto_revert_to, enabled, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             RETURNING id, season, label, starts_at, ends_at, priority, auto_revert_to, \
                       enabled, created_by, created_at, updated_at",
        )
        .bind(season)
        .bind(label)
        .bind(starts_at)
        .bind(ends_at)
        .bind(priority)
        .bind(auto_revert_to)
        .bind(enabled)
        .bind(created_by)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_seasonal_schedule(
        pool: &DbPool,
        id: i64,
        season: &str,
        label: &str,
        starts_at: DateTime<Utc>,
        ends_at: DateTime<Utc>,
        priority: i32,
        auto_revert_to: &str,
        enabled: bool,
    ) -> Result<Option<SeasonalThemeSchedule>, ApiError> {
        sqlx::query_as::<_, SeasonalThemeSchedule>(
            "UPDATE seasonal_theme_schedules \
             SET season = $1, label = $2, starts_at = $3, ends_at = $4, \
                 priority = $5, auto_revert_to = $6, enabled = $7, updated_at = CURRENT_TIMESTAMP \
             WHERE id = $8 \
             RETURNING id, season, label, starts_at, ends_at, priority, auto_revert_to, \
                       enabled, created_by, created_at, updated_at",
        )
        .bind(season)
        .bind(label)
        .bind(starts_at)
        .bind(ends_at)
        .bind(priority)
        .bind(auto_revert_to)
        .bind(enabled)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn delete_seasonal_schedule(pool: &DbPool, id: i64) -> Result<bool, ApiError> {
        sqlx::query("DELETE FROM seasonal_theme_schedules WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await
            .map(|res| res.rows_affected() > 0)
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn exists_seasonal_schedule_window(
        pool: &DbPool,
        season: &str,
        starts_at: DateTime<Utc>,
        ends_at: DateTime<Utc>,
    ) -> Result<bool, ApiError> {
        sqlx::query_scalar(
            "SELECT EXISTS( \
                 SELECT 1 FROM seasonal_theme_schedules \
                 WHERE season = $1 AND starts_at = $2 AND ends_at = $3 \
             )",
        )
        .bind(season)
        .bind(starts_at)
        .bind(ends_at)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }
}
