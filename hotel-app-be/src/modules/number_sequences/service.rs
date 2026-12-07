//! Service layer for atomic document number sequences (`number_sequences`).

use super::models::{NumberSequenceRow, NumberSequenceView, UpdateNumberSequenceInput};
use super::repository::NumberSequenceRepository;
use super::validation;
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;
use chrono::NaiveDate;

fn to_view(row: NumberSequenceRow, business_date: NaiveDate) -> NumberSequenceView {
    let sample_next = validation::format_sample_next(
        &row.prefix,
        &row.separator,
        &row.date_format,
        row.pad_length,
        row.next_start_value,
        row.current_counter,
        business_date,
    );
    NumberSequenceView {
        seq_code: row.seq_code,
        name: row.name,
        prefix: row.prefix,
        separator: row.separator,
        date_format: row.date_format,
        reset_period: row.reset_period,
        pad_length: row.pad_length,
        next_start_value: row.next_start_value,
        is_active: row.is_active,
        updated_by: row.updated_by,
        created_at: row.created_at,
        updated_at: row.updated_at,
        current_period_key: row.current_period_key,
        current_counter: row.current_counter,
        sample_next,
    }
}

pub async fn list_sequences(pool: &DbPool) -> Result<Vec<NumberSequenceView>, ApiError> {
    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    let rows = NumberSequenceRepository::list(pool, today).await?;
    Ok(rows.into_iter().map(|r| to_view(r, today)).collect())
}

pub async fn update_sequence(
    pool: &DbPool,
    seq_code_raw: &str,
    input: UpdateNumberSequenceInput,
    user_id: i64,
) -> Result<NumberSequenceView, ApiError> {
    let seq_code = validation::normalize_seq_code(seq_code_raw)?;
    let today = hotel_today(pool).await.map_err(ApiError::from)?;

    let existing = NumberSequenceRepository::find_by_code(pool, &seq_code, today)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Number sequence '{seq_code}' not found")))?;

    let name = match input.name {
        Some(raw) => validation::validate_name(&raw)?,
        None => existing.name.clone(),
    };
    let prefix = match input.prefix {
        Some(raw) => validation::validate_prefix(&raw)?,
        None => existing.prefix.clone(),
    };
    let separator = match input.separator {
        Some(raw) => validation::validate_separator(&raw)?,
        None => existing.separator.clone(),
    };
    let date_format = match input.date_format {
        Some(raw) => validation::validate_date_format(&raw)?,
        None => existing.date_format.clone(),
    };
    let reset_period = match input.reset_period {
        Some(raw) => validation::validate_reset_period(&raw)?,
        None => existing.reset_period.clone(),
    };
    let pad_length = match input.pad_length {
        Some(val) => validation::validate_pad_length(val)?,
        None => existing.pad_length,
    };
    let next_start_value = match input.next_start_value {
        Some(val) => validation::validate_next_start_value(val)?,
        None => existing.next_start_value,
    };
    let is_active = input.is_active.unwrap_or(existing.is_active);
    const REQUIRED_SYSTEM_SEQUENCES: &[&str] = &[
        "INVOICE", "FOLIO_GF", "FOLIO_MF", "FOLIO_CL", "FOLIO_GP", "FOLIO_AR", "BOOKING", "VOUCHER",
    ];
    if !is_active && REQUIRED_SYSTEM_SEQUENCES.contains(&seq_code.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "Required system sequence '{seq_code}' cannot be deactivated"
        )));
    }
    validation::validate_reset_period_vs_date_format(&reset_period, &date_format)?;
    validation::validate_formatted_length(&prefix, &separator, &date_format, pad_length)?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let target_period_key = validation::period_key_for_date(&reset_period, today);
    let max_counter_for_period: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(last_value), 0) \
         FROM public.number_sequence_counters \
         WHERE seq_code = $1 \
           AND ($2 = 'ALL' OR period_key = $2 OR period_key LIKE ($2 || '%'))",
    )
    .bind(&seq_code)
    .bind(&target_period_key)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    if (input.next_start_value.is_some() || reset_period != existing.reset_period)
        && max_counter_for_period > 0
        && next_start_value < max_counter_for_period
    {
        return Err(ApiError::BadRequest(format!(
            "next_start_value ({next_start_value}) cannot be set below the current counter ({max_counter_for_period}) for period '{target_period_key}'"
        )));
    }
    let affected = NumberSequenceRepository::update_tx(
        &mut tx,
        &seq_code,
        &name,
        &prefix,
        &separator,
        &date_format,
        &reset_period,
        pad_length,
        next_start_value,
        is_active,
        user_id,
    )
    .await?;

    if affected == 0 {
        return Err(ApiError::NotFound(format!(
            "Number sequence '{seq_code}' not found"
        )));
    }

    let updated = NumberSequenceRepository::find_by_code_tx(&mut tx, &seq_code, today)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Number sequence '{seq_code}' not found")))?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "update",
            resource_type: "number_sequence",
            resource_id: None,
            details: Some(serde_json::json!({
                "seq_code": updated.seq_code,
                "prefix": updated.prefix,
                "separator": updated.separator,
                "date_format": updated.date_format,
                "reset_period": updated.reset_period,
                "pad_length": updated.pad_length,
                "next_start_value": updated.next_start_value,
                "is_active": updated.is_active,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;
    Ok(to_view(updated, today))
}
