//! Parameterized PostgreSQL queries for `tax_rate_schedules`.

use super::models::TaxRateSchedule;
use super::validation::{TAX_CODE_SERVICE, expected_rate_type, legacy_setting_key};
use crate::core::db::{DbPool, decimal_to_db};
use crate::core::error::ApiError;
use crate::modules::settings::repository::SettingsRepository;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::{Postgres, Transaction};

const SCHEDULE_COLUMNS: &str = "id, tax_code, name, rate, rate_type, effective_from, effective_to, \
    is_active, notes, created_by, updated_by, created_at, updated_at";

pub struct TaxScheduleRepository;

pub(crate) fn map_db_error(err: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(ref db_err) = err {
        match db_err.code().as_deref() {
            Some("23P01") => {
                return ApiError::Conflict(
                    "Effective date range overlaps with an existing active tax schedule"
                        .to_string(),
                );
            }
            Some("23514") => {
                return ApiError::BadRequest(format!(
                    "Tax schedule violates constraint: {}",
                    db_err.message()
                ));
            }
            _ => {}
        }
    }
    ApiError::Database(err.to_string())
}

impl TaxScheduleRepository {
    pub async fn list_active_for_cache(pool: &DbPool) -> Result<Vec<TaxRateSchedule>, ApiError> {
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS} FROM public.tax_rate_schedules \
             WHERE is_active = true \
             ORDER BY tax_code ASC, effective_from DESC"
        );
        sqlx::query_as::<_, TaxRateSchedule>(sqlx::AssertSqlSafe(sql))
            .fetch_all(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn list(
        pool: &DbPool,
        tax_code: Option<&str>,
        active_only: bool,
    ) -> Result<Vec<TaxRateSchedule>, ApiError> {
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS} FROM public.tax_rate_schedules \
             WHERE ($1::text IS NULL OR tax_code = $1) \
               AND ($2::boolean = false OR is_active = true) \
             ORDER BY tax_code ASC, effective_from DESC, id DESC"
        );
        sqlx::query_as::<_, TaxRateSchedule>(sqlx::AssertSqlSafe(sql))
            .bind(tax_code)
            .bind(active_only)
            .fetch_all(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn find_by_id(pool: &DbPool, id: i64) -> Result<Option<TaxRateSchedule>, ApiError> {
        let sql = format!("SELECT {SCHEDULE_COLUMNS} FROM public.tax_rate_schedules WHERE id = $1");
        sqlx::query_as::<_, TaxRateSchedule>(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn find_active_for_date_tx(
        tx: &mut Transaction<'_, Postgres>,
        tax_code: &str,
        as_of: NaiveDate,
    ) -> Result<Option<TaxRateSchedule>, ApiError> {
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS} FROM public.tax_rate_schedules \
             WHERE tax_code = $1 \
               AND is_active = true \
               AND effective_from <= $2 \
               AND (effective_to IS NULL OR effective_to >= $2) \
             LIMIT 1"
        );
        sqlx::query_as::<_, TaxRateSchedule>(sqlx::AssertSqlSafe(sql))
            .bind(tax_code)
            .bind(as_of)
            .fetch_optional(&mut **tx)
            .await
            .map_err(map_db_error)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_tx(
        tx: &mut Transaction<'_, Postgres>,
        tax_code: &str,
        name: &str,
        rate: Decimal,
        rate_type: &str,
        effective_from: NaiveDate,
        effective_to: Option<NaiveDate>,
        is_active: bool,
        notes: Option<&str>,
        user_id: i64,
    ) -> Result<TaxRateSchedule, ApiError> {
        let sql = format!(
            "INSERT INTO public.tax_rate_schedules \
             (tax_code, name, rate, rate_type, effective_from, effective_to, is_active, notes, created_by, updated_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9) \
             RETURNING {SCHEDULE_COLUMNS}"
        );
        sqlx::query_as::<_, TaxRateSchedule>(sqlx::AssertSqlSafe(sql))
            .bind(tax_code)
            .bind(name)
            .bind(decimal_to_db(rate))
            .bind(rate_type)
            .bind(effective_from)
            .bind(effective_to)
            .bind(is_active)
            .bind(notes)
            .bind(user_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(map_db_error)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_tx(
        tx: &mut Transaction<'_, Postgres>,
        id: i64,
        name: &str,
        rate: Decimal,
        effective_from: NaiveDate,
        effective_to: Option<NaiveDate>,
        is_active: bool,
        notes: Option<&str>,
        user_id: i64,
    ) -> Result<TaxRateSchedule, ApiError> {
        let sql = format!(
            "UPDATE public.tax_rate_schedules \
             SET name = $2, rate = $3, effective_from = $4, effective_to = $5, \
                 is_active = $6, notes = $7, updated_by = $8, updated_at = CURRENT_TIMESTAMP \
             WHERE id = $1 \
             RETURNING {SCHEDULE_COLUMNS}"
        );
        sqlx::query_as::<_, TaxRateSchedule>(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .bind(name)
            .bind(decimal_to_db(rate))
            .bind(effective_from)
            .bind(effective_to)
            .bind(is_active)
            .bind(notes)
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(map_db_error)?
            .ok_or_else(|| ApiError::NotFound("Tax schedule not found".to_string()))
    }

    /// Synchronize a tax rate change from legacy `PATCH /api/settings/{key}`
    /// into `tax_rate_schedules`, splitting at `today` so dates prior to
    /// `today` keep their historical rate.
    pub async fn sync_rate_from_legacy_setting_tx(
        tx: &mut Transaction<'_, Postgres>,
        tax_code: &str,
        new_rate: Decimal,
        today: NaiveDate,
        user_id: i64,
    ) -> Result<(), ApiError> {
        let current_sql = format!(
            "SELECT {SCHEDULE_COLUMNS} FROM public.tax_rate_schedules \
             WHERE tax_code = $1 \
               AND is_active = true \
               AND effective_from <= $2 \
               AND (effective_to IS NULL OR effective_to >= $2) \
             LIMIT 1 \
             FOR UPDATE"
        );
        let current = sqlx::query_as::<_, TaxRateSchedule>(sqlx::AssertSqlSafe(current_sql))
            .bind(tax_code)
            .bind(today)
            .fetch_optional(&mut **tx)
            .await
            .map_err(map_db_error)?;

        let normalized_rate = new_rate.round_dp(4);
        match current {
            Some(existing) if existing.rate == normalized_rate => Ok(()),
            Some(existing) if existing.effective_from == today => {
                sqlx::query(
                    "UPDATE public.tax_rate_schedules \
                     SET rate = $2, updated_by = $3, updated_at = CURRENT_TIMESTAMP \
                     WHERE id = $1",
                )
                .bind(existing.id)
                .bind(decimal_to_db(normalized_rate))
                .bind(user_id)
                .execute(&mut **tx)
                .await
                .map_err(map_db_error)?;
                Ok(())
            }
            Some(existing) => {
                let yesterday = today
                    .pred_opt()
                    .ok_or_else(|| ApiError::BadRequest("Date underflow".to_string()))?;
                sqlx::query(
                    "UPDATE public.tax_rate_schedules \
                     SET effective_to = $2, updated_by = $3, updated_at = CURRENT_TIMESTAMP \
                     WHERE id = $1",
                )
                .bind(existing.id)
                .bind(yesterday)
                .bind(user_id)
                .execute(&mut **tx)
                .await
                .map_err(map_db_error)?;

                let rate_type = expected_rate_type(tax_code);
                let name = if tax_code == TAX_CODE_SERVICE {
                    "Service Tax"
                } else {
                    "Tourism Tax"
                };
                sqlx::query(
                    "INSERT INTO public.tax_rate_schedules \
                     (tax_code, name, rate, rate_type, effective_from, effective_to, is_active, notes, created_by, updated_by) \
                     VALUES ($1, $2, $3, $4, $5, $6, true, $7, $8, $8)",
                )
                .bind(tax_code)
                .bind(name)
                .bind(decimal_to_db(normalized_rate))
                .bind(rate_type)
                .bind(today)
                .bind(existing.effective_to)
                .bind("Split via system_settings rate update")
                .bind(user_id)
                .execute(&mut **tx)
                .await
                .map_err(map_db_error)?;
                Ok(())
            }
            None => {
                let next_future_start: Option<NaiveDate> = sqlx::query_scalar(
                    "SELECT MIN(effective_from) FROM public.tax_rate_schedules \
                     WHERE tax_code = $1 AND is_active = true AND effective_from > $2",
                )
                .bind(tax_code)
                .bind(today)
                .fetch_one(&mut **tx)
                .await
                .map_err(map_db_error)?;

                let effective_to = next_future_start.and_then(|d| d.pred_opt());
                let rate_type = expected_rate_type(tax_code);
                let name = if tax_code == TAX_CODE_SERVICE {
                    "Service Tax"
                } else {
                    "Tourism Tax"
                };
                sqlx::query(
                    "INSERT INTO public.tax_rate_schedules \
                     (tax_code, name, rate, rate_type, effective_from, effective_to, is_active, notes, created_by, updated_by) \
                     VALUES ($1, $2, $3, $4, $5, $6, true, $7, $8, $8)",
                )
                .bind(tax_code)
                .bind(name)
                .bind(decimal_to_db(normalized_rate))
                .bind(rate_type)
                .bind(today)
                .bind(effective_to)
                .bind("Created via system_settings rate update")
                .bind(user_id)
                .execute(&mut **tx)
                .await
                .map_err(map_db_error)?;
                Ok(())
            }
        }
    }

    /// When a schedule covering `today` is created/updated directly via `/api/tax-schedules`,
    /// keep the mirrored `system_settings` key in sync for legacy readers.
    pub async fn sync_today_to_legacy_setting_tx(
        tx: &mut Transaction<'_, Postgres>,
        tax_code: &str,
        today: NaiveDate,
        user_id: i64,
    ) -> Result<Option<(&'static str, String)>, ApiError> {
        let Some(setting_key) = legacy_setting_key(tax_code) else {
            return Ok(None);
        };
        let active_today = Self::find_active_for_date_tx(tx, tax_code, today).await?;
        let Some(schedule) = active_today else {
            return Err(ApiError::BadRequest(format!(
                "An active tax schedule must cover today ({today}) for {tax_code}"
            )));
        };
        let value = schedule.rate.normalize().to_string();
        SettingsRepository::update_value_by_user_tx(tx, setting_key, &value, user_id).await?;
        Ok(Some((setting_key, value)))
    }
}
