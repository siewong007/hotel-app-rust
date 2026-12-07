//! Service layer for effective-dated tax rate schedules (`tax_rate_schedules`).

use super::models::{
    CreateTaxScheduleInput, TaxRateSchedule, TaxStayPreview, UpdateTaxScheduleInput,
};
use super::repository::TaxScheduleRepository;
use super::validation::{
    normalize_tax_code, validate_effective_window, validate_name, validate_notes, validate_rate,
    validate_rate_type_for_tax_code,
};
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::core::{settings_cache, tax_schedule_cache};
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;
use chrono::NaiveDate;

pub async fn list_schedules(
    pool: &DbPool,
    tax_code: Option<&str>,
    active_only: bool,
) -> Result<Vec<TaxRateSchedule>, ApiError> {
    let normalized = match tax_code.map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(normalize_tax_code(raw)?),
        _ => None,
    };
    TaxScheduleRepository::list(pool, normalized.as_deref(), active_only).await
}

pub async fn create_schedule(
    pool: &DbPool,
    input: CreateTaxScheduleInput,
    user_id: i64,
) -> Result<TaxRateSchedule, ApiError> {
    let tax_code = normalize_tax_code(&input.tax_code)?;
    let name = validate_name(&input.name)?;
    let rate_type = validate_rate_type_for_tax_code(&tax_code, input.rate_type.as_deref())?;
    let rate = validate_rate(&rate_type, input.rate)?;
    validate_effective_window(input.effective_from, input.effective_to)?;
    let is_active = input.is_active.unwrap_or(true);
    let notes = validate_notes(input.notes.as_deref())?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let today = hotel_today(&mut *tx).await.map_err(ApiError::from)?;
    if is_active {
        let overlaps_closed_audit: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM night_audit_runs \
             WHERE status = 'completed' \
               AND audit_date >= $1 \
               AND ($2::date IS NULL OR audit_date <= $2))",
        )
        .bind(input.effective_from)
        .bind(input.effective_to)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if overlaps_closed_audit {
            return Err(ApiError::BadRequest(
                "Active tax schedule effective window cannot overlap completed night audit dates"
                    .to_string(),
            ));
        }
    }
    let created = TaxScheduleRepository::insert_tx(
        &mut tx,
        &tax_code,
        &name,
        rate,
        &rate_type,
        input.effective_from,
        input.effective_to,
        is_active,
        notes.as_deref(),
        user_id,
    )
    .await?;

    let synced_setting =
        TaxScheduleRepository::sync_today_to_legacy_setting_tx(&mut tx, &tax_code, today, user_id)
            .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "create",
            resource_type: "tax_rate_schedule",
            resource_id: Some(created.id),
            details: Some(serde_json::json!({
                "tax_code": created.tax_code,
                "name": created.name,
                "rate": created.rate,
                "rate_type": created.rate_type,
                "effective_from": created.effective_from,
                "effective_to": created.effective_to,
                "is_active": created.is_active,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;

    tax_schedule_cache::invalidate_all(pool).await;
    if let Some((setting_key, _)) = synced_setting {
        settings_cache::invalidate_key(pool, setting_key).await;
    }

    Ok(created)
}

pub async fn update_schedule(
    pool: &DbPool,
    id: i64,
    input: UpdateTaxScheduleInput,
    user_id: i64,
) -> Result<TaxRateSchedule, ApiError> {
    let existing = TaxScheduleRepository::find_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Tax schedule {id} not found")))?;

    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    let is_strictly_historical = existing.effective_to.is_some_and(|end| end < today);
    if is_strictly_historical
        && (input.rate.is_some() || input.effective_from.is_some() || input.effective_to.is_some())
    {
        return Err(ApiError::BadRequest(
            "Historical tax schedules cannot have their rate or effective window modified"
                .to_string(),
        ));
    }

    let name = match input.name {
        Some(raw) => validate_name(&raw)?,
        None => existing.name.clone(),
    };
    let rate = match input.rate {
        Some(r) => validate_rate(&existing.rate_type, r)?,
        None => existing.rate,
    };
    let effective_from = input.effective_from.unwrap_or(existing.effective_from);
    let effective_to = match input.effective_to {
        Some(opt) => opt,
        None => existing.effective_to,
    };
    validate_effective_window(effective_from, effective_to)?;
    let is_active = input.is_active.unwrap_or(existing.is_active);
    let notes = match input.notes {
        Some(opt) => validate_notes(opt.as_deref())?,
        None => existing.notes.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing_overlaps_closed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM night_audit_runs \
         WHERE status = 'completed' \
           AND audit_date >= $1 \
           AND ($2::date IS NULL OR audit_date <= $2))",
    )
    .bind(existing.effective_from)
    .bind(existing.effective_to)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    if existing.effective_from < today || existing_overlaps_closed {
        if rate != existing.rate {
            return Err(ApiError::BadRequest(
                "Historical or audited tax schedules cannot have their rate modified".to_string(),
            ));
        }
        if effective_from != existing.effective_from {
            return Err(ApiError::BadRequest(
                "Historical or audited tax schedules cannot change effective_from".to_string(),
            ));
        }
        if existing.is_active && !is_active {
            return Err(ApiError::BadRequest(
                "Historical or audited tax schedules cannot be deactivated; set effective_to >= today instead".to_string(),
            ));
        }
        if effective_to.is_some_and(|end| end < today) && existing.effective_to != effective_to {
            return Err(ApiError::BadRequest(
                "Historical or audited tax schedules cannot be truncated before today".to_string(),
            ));
        }
    } else if is_active {
        let new_overlaps_closed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM night_audit_runs \
             WHERE status = 'completed' \
               AND audit_date >= $1 \
               AND ($2::date IS NULL OR audit_date <= $2))",
        )
        .bind(effective_from)
        .bind(effective_to)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if new_overlaps_closed {
            return Err(ApiError::BadRequest(
                "Active tax schedule effective window cannot overlap completed night audit dates"
                    .to_string(),
            ));
        }
    }

    let updated = TaxScheduleRepository::update_tx(
        &mut tx,
        id,
        &name,
        rate,
        effective_from,
        effective_to,
        is_active,
        notes.as_deref(),
        user_id,
    )
    .await?;

    let synced_setting = TaxScheduleRepository::sync_today_to_legacy_setting_tx(
        &mut tx,
        &updated.tax_code,
        today,
        user_id,
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "update",
            resource_type: "tax_rate_schedule",
            resource_id: Some(updated.id),
            details: Some(serde_json::json!({
                "tax_code": updated.tax_code,
                "name": updated.name,
                "rate": updated.rate,
                "effective_from": updated.effective_from,
                "effective_to": updated.effective_to,
                "is_active": updated.is_active,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;

    tax_schedule_cache::invalidate_all(pool).await;
    if let Some((setting_key, _)) = synced_setting {
        settings_cache::invalidate_key(pool, setting_key).await;
    }

    Ok(updated)
}

pub async fn preview_stay(
    pool: &DbPool,
    check_in: NaiveDate,
    check_out: NaiveDate,
) -> Result<TaxStayPreview, ApiError> {
    if check_out < check_in {
        return Err(ApiError::BadRequest(
            "check_out must be on or after check_in".to_string(),
        ));
    }
    let span = (check_out - check_in).num_days();
    if span > 366 {
        return Err(ApiError::BadRequest(
            "Tax preview range cannot exceed 366 nights".to_string(),
        ));
    }
    let breakdown = tax_schedule_cache::preview_stay_taxes(pool, check_in, check_out).await;
    let total_tourism_tax = breakdown
        .iter()
        .map(|night| night.tourism_tax)
        .sum::<rust_decimal::Decimal>()
        .round_dp(2);

    Ok(TaxStayPreview {
        check_in,
        check_out,
        nights: breakdown.len(),
        total_tourism_tax,
        breakdown,
    })
}
