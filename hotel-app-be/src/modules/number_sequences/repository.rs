//! Parameterized PostgreSQL queries for `number_sequences`.

use super::models::NumberSequenceRow;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use chrono::NaiveDate;
use sqlx::{Postgres, Transaction};

pub struct NumberSequenceRepository;

fn map_db_error(err: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(ref db_err) = err
        && db_err.code().as_deref() == Some("23514")
    {
        return ApiError::BadRequest(format!(
            "Number sequence violates constraint: {}",
            db_err.message()
        ));
    }
    ApiError::Database(err.to_string())
}

const SELECT_WITH_COUNTER: &str = r#"
SELECT
    ns.seq_code,
    ns.name,
    ns.prefix,
    ns.separator,
    ns.date_format,
    ns.reset_period,
    ns.pad_length,
    ns.next_start_value,
    ns.is_active,
    ns.updated_by,
    ns.created_at,
    ns.updated_at,
    CASE ns.reset_period
        WHEN 'never' THEN 'ALL'
        WHEN 'yearly' THEN to_char($1::date, 'YYYY')
        WHEN 'monthly' THEN to_char($1::date, 'YYYYMM')
        WHEN 'daily' THEN to_char($1::date, 'YYYYMMDD')
    END AS current_period_key,
    COALESCE(nsc.last_value, 0) AS current_counter
FROM public.number_sequences ns
LEFT JOIN public.number_sequence_counters nsc
  ON nsc.seq_code = ns.seq_code
 AND nsc.period_key = CASE ns.reset_period
        WHEN 'never' THEN 'ALL'
        WHEN 'yearly' THEN to_char($1::date, 'YYYY')
        WHEN 'monthly' THEN to_char($1::date, 'YYYYMM')
        WHEN 'daily' THEN to_char($1::date, 'YYYYMMDD')
    END
"#;

impl NumberSequenceRepository {
    pub async fn list(
        pool: &DbPool,
        business_date: NaiveDate,
    ) -> Result<Vec<NumberSequenceRow>, ApiError> {
        let sql = format!("{SELECT_WITH_COUNTER} ORDER BY ns.seq_code ASC");
        sqlx::query_as::<_, NumberSequenceRow>(sqlx::AssertSqlSafe(sql))
            .bind(business_date)
            .fetch_all(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn find_by_code(
        pool: &DbPool,
        seq_code: &str,
        business_date: NaiveDate,
    ) -> Result<Option<NumberSequenceRow>, ApiError> {
        let sql = format!("{SELECT_WITH_COUNTER} WHERE ns.seq_code = $2");
        sqlx::query_as::<_, NumberSequenceRow>(sqlx::AssertSqlSafe(sql))
            .bind(business_date)
            .bind(seq_code)
            .fetch_optional(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn find_by_code_tx(
        tx: &mut Transaction<'_, Postgres>,
        seq_code: &str,
        business_date: NaiveDate,
    ) -> Result<Option<NumberSequenceRow>, ApiError> {
        let sql = format!("{SELECT_WITH_COUNTER} WHERE ns.seq_code = $2");
        sqlx::query_as::<_, NumberSequenceRow>(sqlx::AssertSqlSafe(sql))
            .bind(business_date)
            .bind(seq_code)
            .fetch_optional(&mut **tx)
            .await
            .map_err(map_db_error)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_tx(
        tx: &mut Transaction<'_, Postgres>,
        seq_code: &str,
        name: &str,
        prefix: &str,
        separator: &str,
        date_format: &str,
        reset_period: &str,
        pad_length: i16,
        next_start_value: i64,
        is_active: bool,
        user_id: i64,
    ) -> Result<u64, ApiError> {
        let res = sqlx::query(
            r#"
            UPDATE public.number_sequences
            SET name = $2,
                prefix = $3,
                separator = $4,
                date_format = $5,
                reset_period = $6,
                pad_length = $7,
                next_start_value = $8,
                is_active = $9,
                updated_by = $10,
                updated_at = CURRENT_TIMESTAMP
            WHERE seq_code = $1
            "#,
        )
        .bind(seq_code)
        .bind(name)
        .bind(prefix)
        .bind(separator)
        .bind(date_format)
        .bind(reset_period)
        .bind(pad_length)
        .bind(next_start_value)
        .bind(is_active)
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(map_db_error)?;
        Ok(res.rows_affected())
    }
}
