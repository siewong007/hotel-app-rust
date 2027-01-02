use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate, Utc};
use rand::RngExt;
use rust_decimal::Decimal;
use serde_json::{Value, json};

use super::models::{
    AcknowledgeReadingRequest, AnalyticsQuery, BillListQuery, CreateBillRequest,
    CreateMeterRequest, CreateTariffRequest, MeterListQuery, PayBillRequest, ReadingListQuery,
    RecordReadingRequest, TariffListQuery, UpdateBillRequest, UpdateMeterRequest,
    UpdateTariffRequest, UtilityAnalyticsResponse, UtilityBill, UtilityMeter, UtilityMeterReading,
    UtilityMonthlyPoint, UtilityMonthlyTypeMetric, UtilityTariff, UtilityTypeTotals,
};
use super::repository::{
    InsertBillParams, InsertMeterParams, InsertReadingParams, InsertTariffParams, UpdateBillParams,
    UpdateMeterParams, UpdateTariffParams, UtilitiesRepository as Repo,
};
use super::validation::{
    compute_estimated_cost, normalize_bill_status, normalize_scope, normalize_unit,
    normalize_utility_type, parse_and_validate_tiers, sanitize_code, sanitize_idempotency_key,
    sanitize_optional_currency, sanitize_optional_line, sanitize_optional_notes,
    sanitize_photo_url, sanitize_required_line, validate_non_negative, validate_tax_rate,
};
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::modules::system::notifications::{
    StaffNotificationDraft, notify_staff_tx, publish_domain_changed, publish_notifications_changed,
};
use crate::services::audit::AuditLog;

// ---------------------------------------------------------------------------
// Tariffs
// ---------------------------------------------------------------------------

pub async fn list_tariffs(
    pool: &DbPool,
    query: TariffListQuery,
) -> Result<Vec<UtilityTariff>, ApiError> {
    let utility_type = query
        .utility_type
        .as_deref()
        .map(normalize_utility_type)
        .transpose()?;
    Repo::list_tariffs(
        pool,
        &TariffListQuery {
            utility_type,
            is_active: query.is_active,
        },
    )
    .await
}

pub async fn get_tariff(pool: &DbPool, id: i64) -> Result<UtilityTariff, ApiError> {
    Repo::find_tariff_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility tariff not found".to_string()))
}

pub async fn create_tariff(
    pool: &DbPool,
    actor_id: i64,
    input: CreateTariffRequest,
) -> Result<UtilityTariff, ApiError> {
    let code = sanitize_code(&input.code, "code", 40)?;
    if Repo::tariff_code_exists(pool, &code, None).await? {
        return Err(ApiError::Conflict(format!(
            "Utility tariff code '{code}' already exists"
        )));
    }
    let name = sanitize_required_line(&input.name, "name", 120)?;
    let utility_type = normalize_utility_type(&input.utility_type)?;
    let unit = normalize_unit(&input.unit)?;
    let rate_per_unit = validate_non_negative(input.rate_per_unit, "rate_per_unit")?;
    let fixed_monthly_charge = validate_non_negative(
        input.fixed_monthly_charge.unwrap_or(Decimal::ZERO),
        "fixed_monthly_charge",
    )?;
    let tax_rate = validate_tax_rate(input.tax_rate.unwrap_or(Decimal::ZERO))?;
    let currency = sanitize_optional_currency(input.currency.as_deref())?;
    if let Some(effective_to) = input.effective_to
        && effective_to < input.effective_from
    {
        return Err(ApiError::BadRequest(
            "effective_to must be on or after effective_from".to_string(),
        ));
    }
    let tier_config_json = input
        .tier_config_json
        .unwrap_or_else(|| Value::Array(Vec::new()));
    parse_and_validate_tiers(&tier_config_json)?;
    let is_active = input.is_active.unwrap_or(true);
    let notes = sanitize_optional_notes(input.notes.as_deref());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let id = Repo::insert_tariff_tx(
        &mut tx,
        InsertTariffParams {
            code: &code,
            name: &name,
            utility_type: &utility_type,
            unit: &unit,
            rate_per_unit,
            fixed_monthly_charge,
            tax_rate,
            currency: currency.as_deref(),
            effective_from: input.effective_from,
            effective_to: input.effective_to,
            tier_config_json: &tier_config_json,
            is_active,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_tariff.created",
            resource_type: "utility_tariff",
            resource_id: Some(id),
            details: Some(json!({
                "code": code,
                "utility_type": utility_type,
                "unit": unit,
                "rate_per_unit": rate_per_unit,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get_tariff(pool, id).await
}

pub async fn update_tariff(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: UpdateTariffRequest,
) -> Result<UtilityTariff, ApiError> {
    let existing = get_tariff(pool, id).await?;

    let code = match input.code {
        Some(ref raw) => {
            let clean = sanitize_code(raw, "code", 40)?;
            if clean != existing.code && Repo::tariff_code_exists(pool, &clean, Some(id)).await? {
                return Err(ApiError::Conflict(format!(
                    "Utility tariff code '{clean}' already exists"
                )));
            }
            clean
        }
        None => existing.code.clone(),
    };
    let name = match input.name {
        Some(ref raw) => sanitize_required_line(raw, "name", 120)?,
        None => existing.name.clone(),
    };
    let utility_type = match input.utility_type {
        Some(ref raw) => normalize_utility_type(raw)?,
        None => existing.utility_type.clone(),
    };
    let unit = match input.unit {
        Some(ref raw) => normalize_unit(raw)?,
        None => existing.unit.clone(),
    };
    let rate_per_unit = validate_non_negative(
        input.rate_per_unit.unwrap_or(existing.rate_per_unit),
        "rate_per_unit",
    )?;
    let fixed_monthly_charge = validate_non_negative(
        input
            .fixed_monthly_charge
            .unwrap_or(existing.fixed_monthly_charge),
        "fixed_monthly_charge",
    )?;
    let tax_rate = validate_tax_rate(input.tax_rate.unwrap_or(existing.tax_rate))?;
    let currency = match input.currency {
        Some(ref raw) => sanitize_optional_currency(Some(raw))?
            .ok_or_else(|| ApiError::BadRequest("currency cannot be empty".to_string()))?,
        None => existing.currency.clone(),
    };
    let effective_from = input.effective_from.unwrap_or(existing.effective_from);
    let effective_to = input.effective_to.unwrap_or(existing.effective_to);
    if let Some(to_date) = effective_to
        && to_date < effective_from
    {
        return Err(ApiError::BadRequest(
            "effective_to must be on or after effective_from".to_string(),
        ));
    }
    let tier_config_json = input
        .tier_config_json
        .unwrap_or_else(|| existing.tier_config_json.clone());
    parse_and_validate_tiers(&tier_config_json)?;
    let is_active = input.is_active.unwrap_or(existing.is_active);
    let notes = match input.notes {
        Some(opt) => sanitize_optional_notes(opt.as_deref()),
        None => existing.notes.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repo::update_tariff_tx(
        &mut tx,
        id,
        UpdateTariffParams {
            code: &code,
            name: &name,
            utility_type: &utility_type,
            unit: &unit,
            rate_per_unit,
            fixed_monthly_charge,
            tax_rate,
            currency: &currency,
            effective_from,
            effective_to,
            tier_config_json: &tier_config_json,
            is_active,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_tariff.updated",
            resource_type: "utility_tariff",
            resource_id: Some(id),
            details: Some(json!({
                "code": code,
                "is_active": is_active,
                "rate_per_unit": rate_per_unit,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get_tariff(pool, id).await
}

pub async fn delete_tariff(pool: &DbPool, actor_id: i64, id: i64) -> Result<(), ApiError> {
    let existing = get_tariff(pool, id).await?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let deleted = Repo::delete_tariff_tx(&mut tx, id).await?;
    if !deleted {
        return Err(ApiError::NotFound("Utility tariff not found".to_string()));
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_tariff.deleted",
            resource_type: "utility_tariff",
            resource_id: Some(id),
            details: Some(json!({ "code": existing.code })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Meters
// ---------------------------------------------------------------------------

pub async fn list_meters(
    pool: &DbPool,
    query: MeterListQuery,
) -> Result<Vec<UtilityMeter>, ApiError> {
    let utility_type = query
        .utility_type
        .as_deref()
        .map(normalize_utility_type)
        .transpose()?;
    let scope = query.scope.as_deref().map(normalize_scope).transpose()?;
    Repo::list_meters(
        pool,
        &MeterListQuery {
            utility_type,
            scope,
            room_id: query.room_id,
            is_active: query.is_active,
            search: query.search,
        },
    )
    .await
}

pub async fn get_meter(pool: &DbPool, id: i64) -> Result<UtilityMeter, ApiError> {
    Repo::find_meter_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility meter not found".to_string()))
}

async fn validate_meter_refs(
    pool: &DbPool,
    scope: &str,
    room_id: Option<i64>,
    tariff_id: Option<i64>,
) -> Result<(), ApiError> {
    if scope == "room" && room_id.is_none() {
        return Err(ApiError::BadRequest(
            "room_id is required when scope is 'room'".to_string(),
        ));
    }
    if let Some(rid) = room_id
        && !Repo::room_exists(pool, rid).await?
    {
        return Err(ApiError::BadRequest(format!("Room {rid} not found")));
    }
    if let Some(tid) = tariff_id
        && !Repo::tariff_exists(pool, tid).await?
    {
        return Err(ApiError::BadRequest(format!(
            "Utility tariff {tid} not found"
        )));
    }
    Ok(())
}

pub async fn create_meter(
    pool: &DbPool,
    actor_id: i64,
    input: CreateMeterRequest,
) -> Result<UtilityMeter, ApiError> {
    let meter_number = sanitize_code(&input.meter_number, "meter_number", 64)?;
    if Repo::meter_number_exists(pool, &meter_number, None).await? {
        return Err(ApiError::Conflict(format!(
            "Meter number '{meter_number}' already exists"
        )));
    }
    let name = sanitize_required_line(&input.name, "name", 160)?;
    let utility_type = normalize_utility_type(&input.utility_type)?;
    let unit = normalize_unit(&input.unit)?;
    let scope = normalize_scope(&input.scope)?;

    validate_meter_refs(pool, &scope, input.room_id, input.tariff_id).await?;

    if let Some(v) = input.max_daily_usage {
        validate_non_negative(v, "max_daily_usage")?;
    }
    if let Some(v) = input.vacant_threshold {
        validate_non_negative(v, "vacant_threshold")?;
    }

    let location = sanitize_optional_line(input.location.as_deref(), "location", 160)?;
    let provider_name =
        sanitize_optional_line(input.provider_name.as_deref(), "provider_name", 160)?;
    let provider_account =
        sanitize_optional_line(input.provider_account.as_deref(), "provider_account", 100)?;
    let is_active = input.is_active.unwrap_or(true);
    let notes = sanitize_optional_notes(input.notes.as_deref());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let id = Repo::insert_meter_tx(
        &mut tx,
        InsertMeterParams {
            meter_number: &meter_number,
            name: &name,
            utility_type: &utility_type,
            unit: &unit,
            scope: &scope,
            room_id: input.room_id,
            floor: input.floor,
            location: location.as_deref(),
            provider_name: provider_name.as_deref(),
            provider_account: provider_account.as_deref(),
            tariff_id: input.tariff_id,
            max_daily_usage: input.max_daily_usage,
            vacant_threshold: input.vacant_threshold,
            is_active,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_meter.created",
            resource_type: "utility_meter",
            resource_id: Some(id),
            details: Some(json!({
                "meter_number": meter_number,
                "utility_type": utility_type,
                "scope": scope,
                "room_id": input.room_id,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get_meter(pool, id).await
}

pub async fn update_meter(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: UpdateMeterRequest,
) -> Result<UtilityMeter, ApiError> {
    let existing = get_meter(pool, id).await?;

    let meter_number = match input.meter_number {
        Some(ref raw) => {
            let clean = sanitize_code(raw, "meter_number", 64)?;
            if clean != existing.meter_number
                && Repo::meter_number_exists(pool, &clean, Some(id)).await?
            {
                return Err(ApiError::Conflict(format!(
                    "Meter number '{clean}' already exists"
                )));
            }
            clean
        }
        None => existing.meter_number.clone(),
    };
    let name = match input.name {
        Some(ref raw) => sanitize_required_line(raw, "name", 160)?,
        None => existing.name.clone(),
    };
    let utility_type = match input.utility_type {
        Some(ref raw) => normalize_utility_type(raw)?,
        None => existing.utility_type.clone(),
    };
    let unit = match input.unit {
        Some(ref raw) => normalize_unit(raw)?,
        None => existing.unit.clone(),
    };
    let scope = match input.scope {
        Some(ref raw) => normalize_scope(raw)?,
        None => existing.scope.clone(),
    };
    let room_id = input.room_id.unwrap_or(existing.room_id);
    let floor = input.floor.unwrap_or(existing.floor);
    let tariff_id = input.tariff_id.unwrap_or(existing.tariff_id);

    validate_meter_refs(pool, &scope, room_id, tariff_id).await?;

    let max_daily_usage = input.max_daily_usage.unwrap_or(existing.max_daily_usage);
    if let Some(v) = max_daily_usage {
        validate_non_negative(v, "max_daily_usage")?;
    }
    let vacant_threshold = input.vacant_threshold.unwrap_or(existing.vacant_threshold);
    if let Some(v) = vacant_threshold {
        validate_non_negative(v, "vacant_threshold")?;
    }

    let location = match input.location {
        Some(opt) => sanitize_optional_line(opt.as_deref(), "location", 160)?,
        None => existing.location.clone(),
    };
    let provider_name = match input.provider_name {
        Some(opt) => sanitize_optional_line(opt.as_deref(), "provider_name", 160)?,
        None => existing.provider_name.clone(),
    };
    let provider_account = match input.provider_account {
        Some(opt) => sanitize_optional_line(opt.as_deref(), "provider_account", 100)?,
        None => existing.provider_account.clone(),
    };
    let is_active = input.is_active.unwrap_or(existing.is_active);
    let notes = match input.notes {
        Some(opt) => sanitize_optional_notes(opt.as_deref()),
        None => existing.notes.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repo::update_meter_tx(
        &mut tx,
        id,
        UpdateMeterParams {
            meter_number: &meter_number,
            name: &name,
            utility_type: &utility_type,
            unit: &unit,
            scope: &scope,
            room_id,
            floor,
            location: location.as_deref(),
            provider_name: provider_name.as_deref(),
            provider_account: provider_account.as_deref(),
            tariff_id,
            max_daily_usage,
            vacant_threshold,
            is_active,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_meter.updated",
            resource_type: "utility_meter",
            resource_id: Some(id),
            details: Some(json!({
                "meter_number": meter_number,
                "scope": scope,
                "is_active": is_active,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get_meter(pool, id).await
}

pub async fn delete_meter(pool: &DbPool, actor_id: i64, id: i64) -> Result<(), ApiError> {
    let existing = get_meter(pool, id).await?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let deleted = Repo::delete_meter_tx(&mut tx, id).await?;
    if !deleted {
        return Err(ApiError::NotFound("Utility meter not found".to_string()));
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_meter.deleted",
            resource_type: "utility_meter",
            resource_id: Some(id),
            details: Some(json!({ "meter_number": existing.meter_number })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Meter Readings & Transactional Anomaly Engine
// ---------------------------------------------------------------------------

pub async fn list_readings(
    pool: &DbPool,
    query: ReadingListQuery,
) -> Result<Vec<UtilityMeterReading>, ApiError> {
    let utility_type = query
        .utility_type
        .as_deref()
        .map(normalize_utility_type)
        .transpose()?;
    if let (Some(from), Some(to)) = (query.from, query.to)
        && to < from
    {
        return Err(ApiError::BadRequest(
            "to date must be on or after from date".to_string(),
        ));
    }
    Repo::list_readings(
        pool,
        &ReadingListQuery {
            meter_id: query.meter_id,
            utility_type,
            anomalies_only: query.anomalies_only,
            unacknowledged_only: query.unacknowledged_only,
            from: query.from,
            to: query.to,
            limit: query.limit,
        },
    )
    .await
}

pub async fn list_meter_readings(
    pool: &DbPool,
    meter_id: i64,
    mut query: ReadingListQuery,
) -> Result<Vec<UtilityMeterReading>, ApiError> {
    let _meter = get_meter(pool, meter_id).await?;
    query.meter_id = Some(meter_id);
    list_readings(pool, query).await
}

fn compute_daily_rate(
    consumption: Decimal,
    reading_at: chrono::DateTime<Utc>,
    prior_reading_at: chrono::DateTime<Utc>,
) -> Decimal {
    let elapsed_secs = (reading_at - prior_reading_at).num_seconds();
    if elapsed_secs <= 86_400 {
        consumption
    } else {
        consumption * Decimal::from(86_400) / Decimal::from(elapsed_secs)
    }
}

/// Record a meter reading inside a `FOR UPDATE` meter lock, honoring
/// `(meter_id, idempotency_key)` deduplication, computing consumption and
/// tariff cost, running the 4 anomaly rules, and emitting `utility_anomaly`
/// staff notifications when flagged.
///
/// Returns `(reading, created)` where `created == false` indicates an
/// idempotent replay.
pub async fn record_reading(
    pool: &DbPool,
    actor_id: i64,
    meter_id: i64,
    input: RecordReadingRequest,
    header_idempotency_key: Option<&str>,
) -> Result<(UtilityMeterReading, bool), ApiError> {
    let reading_value = validate_non_negative(input.reading_value, "reading_value")?;
    let photo_url = sanitize_photo_url(input.photo_url.as_deref())?;
    let notes = sanitize_optional_notes(input.notes.as_deref());
    let idempotency_key = match header_idempotency_key {
        Some(h) => sanitize_idempotency_key(Some(h))?,
        None => sanitize_idempotency_key(input.idempotency_key.as_deref())?,
    };
    let reading_at = input.reading_at.unwrap_or_else(Utc::now);

    let mut tx = pool.begin().await.map_err(ApiError::from)?;

    let meter = Repo::lock_meter_for_reading_tx(&mut tx, meter_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility meter not found".to_string()))?;

    if let Some(ref key) = idempotency_key
        && let Some(existing) = Repo::find_reading_by_idempotency_tx(&mut tx, meter_id, key).await?
    {
        tx.commit().await.map_err(ApiError::from)?;
        return Ok((existing, false));
    }

    let prior = Repo::latest_prior_reading_tx(&mut tx, meter_id, reading_at).await?;
    let (previous_reading, consumption, estimated_cost, is_anomaly, anomaly_reason) =
        if let Some(prior) = prior {
            let cons = reading_value - prior.reading_value;
            let cost = if cons < Decimal::ZERO {
                Some(Decimal::ZERO.round_dp(2))
            } else if let Some(tariff_id) = meter.tariff_id {
                Repo::find_tariff_by_id_tx(&mut tx, tariff_id)
                    .await?
                    .map(|t| {
                        compute_estimated_cost(
                            cons,
                            t.rate_per_unit,
                            t.tax_rate,
                            &t.tier_config_json,
                        )
                    })
            } else {
                None
            };

            let mut reason: Option<&'static str> = None;

            // 1. Negative jump
            if cons < Decimal::ZERO {
                reason = Some("negative_jump");
            }

            // 2. Vacant room usage
            if reason.is_none()
                && meter.scope == "room"
                && let Some(room_id) = meter.room_id
            {
                let has_stay =
                    Repo::room_has_active_stay_on_tx(&mut tx, room_id, reading_at).await?;
                let vacant_threshold = meter.vacant_threshold.unwrap_or(Decimal::ZERO);
                if !has_stay && cons > vacant_threshold {
                    reason = Some("vacant_room_usage");
                }
            }

            // 3. Above daily max
            if reason.is_none()
                && let Some(max_daily) = meter.max_daily_usage
            {
                let daily_rate = compute_daily_rate(cons, reading_at, prior.reading_at);
                if daily_rate > max_daily {
                    reason = Some("above_daily_max");
                }
            }

            // 4. Spike vs rolling average of last 10 positive readings (>= 3 required)
            if reason.is_none() && cons > Decimal::ZERO {
                let recent =
                    Repo::last_n_positive_consumptions_tx(&mut tx, meter_id, reading_at, 10)
                        .await?;
                if recent.len() >= 3 {
                    let sum: Decimal = recent.iter().copied().sum();
                    let avg = sum / Decimal::from(recent.len() as i64);
                    if cons > avg * Decimal::TWO {
                        reason = Some("spike_vs_avg");
                    }
                }
            }

            (
                Some(prior.reading_value),
                Some(cons),
                cost,
                reason.is_some(),
                reason,
            )
        } else {
            (None, None, None, false, None)
        };

    let reading_id = Repo::insert_reading_tx(
        &mut tx,
        InsertReadingParams {
            meter_id,
            reading_at,
            reading_value,
            previous_reading,
            consumption,
            estimated_cost,
            is_anomaly,
            anomaly_reason,
            photo_url: photo_url.as_deref(),
            notes: notes.as_deref(),
            recorded_by: actor_id,
            idempotency_key: idempotency_key.as_deref(),
        },
    )
    .await?;

    let mut notified = false;
    if is_anomaly && let Some(reason) = anomaly_reason {
        let subject = reading_id.to_string();
        let title = format!("Utility anomaly on {} ({})", meter.name, meter.meter_number);
        let body = format!(
            "Reason: {reason} — consumption {} {} (reading {}).",
            consumption.unwrap_or(Decimal::ZERO),
            meter.unit,
            reading_value
        );
        notified = notify_staff_tx(
            &mut tx,
            StaffNotificationDraft {
                audience_permission: "maintenance:read",
                kind: "utility_anomaly",
                subject: Some(&subject),
                title: &title,
                body: Some(&body),
            },
        )
        .await?;
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_reading.recorded",
            resource_type: "utility_meter_reading",
            resource_id: Some(reading_id),
            details: Some(json!({
                "meter_id": meter_id,
                "meter_number": meter.meter_number,
                "reading_value": reading_value,
                "consumption": consumption,
                "is_anomaly": is_anomaly,
                "anomaly_reason": anomaly_reason,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    if notified {
        publish_notifications_changed(pool);
    }

    let created = Repo::find_reading_by_id(pool, reading_id)
        .await?
        .ok_or_else(|| ApiError::Internal("Inserted meter reading disappeared".to_string()))?;
    Ok((created, true))
}

pub async fn acknowledge_reading(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: AcknowledgeReadingRequest,
) -> Result<UtilityMeterReading, ApiError> {
    let notes = sanitize_optional_notes(input.notes.as_deref());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = Repo::find_reading_by_id_tx(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility meter reading not found".to_string()))?;

    if !existing.is_anomaly {
        return Err(ApiError::BadRequest(
            "Only anomalous meter readings can be acknowledged".to_string(),
        ));
    }

    Repo::acknowledge_reading_tx(&mut tx, id, actor_id, notes.as_deref()).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_reading.anomaly_acknowledged",
            resource_type: "utility_meter_reading",
            resource_id: Some(id),
            details: Some(json!({
                "meter_id": existing.meter_id,
                "anomaly_reason": existing.anomaly_reason,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    publish_notifications_changed(pool);

    Repo::find_reading_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility meter reading not found".to_string()))
}

// ---------------------------------------------------------------------------
// Bills & Overdue Sweep
// ---------------------------------------------------------------------------

async fn generate_unique_bill_code(pool: &DbPool) -> Result<String, ApiError> {
    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    let date_part = today.format("%Y%m%d");
    for _ in 0..8 {
        let suffix_bytes: [u8; 2] = rand::rng().random();
        let candidate = format!(
            "UTIL-{date_part}-{:02X}{:02X}",
            suffix_bytes[0], suffix_bytes[1]
        );
        if !Repo::bill_code_exists(pool, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(ApiError::Internal(
        "Failed to allocate unique bill_code".to_string(),
    ))
}

fn dedup_meter_ids(raw: Vec<i64>) -> Vec<i64> {
    let set: BTreeSet<i64> = raw.into_iter().collect();
    set.into_iter().collect()
}

pub async fn list_bills(pool: &DbPool, query: BillListQuery) -> Result<Vec<UtilityBill>, ApiError> {
    let utility_type = query
        .utility_type
        .as_deref()
        .map(normalize_utility_type)
        .transpose()?;
    let status = query
        .status
        .as_deref()
        .map(normalize_bill_status)
        .transpose()?;
    if let (Some(from), Some(to)) = (query.from, query.to)
        && to < from
    {
        return Err(ApiError::BadRequest(
            "to date must be on or after from date".to_string(),
        ));
    }
    Repo::list_bills(
        pool,
        &BillListQuery {
            utility_type,
            status,
            from: query.from,
            to: query.to,
            search: query.search,
        },
    )
    .await
}

pub async fn get_bill(pool: &DbPool, id: i64) -> Result<UtilityBill, ApiError> {
    Repo::find_bill_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility bill not found".to_string()))
}

pub async fn create_bill(
    pool: &DbPool,
    actor_id: i64,
    input: CreateBillRequest,
) -> Result<UtilityBill, ApiError> {
    let bill_code = match input
        .bill_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let code = sanitize_code(raw, "bill_code", 40)?;
            if Repo::bill_code_exists(pool, &code).await? {
                return Err(ApiError::Conflict(format!(
                    "Utility bill code '{code}' already exists"
                )));
            }
            code
        }
        None => generate_unique_bill_code(pool).await?,
    };
    let utility_type = normalize_utility_type(&input.utility_type)?;
    let provider_name = sanitize_required_line(&input.provider_name, "provider_name", 160)?;
    let invoice_number =
        sanitize_optional_line(input.invoice_number.as_deref(), "invoice_number", 100)?;
    if input.period_end < input.period_start {
        return Err(ApiError::BadRequest(
            "period_end must be on or after period_start".to_string(),
        ));
    }
    if let Some(cons) = input.billed_consumption {
        validate_non_negative(cons, "billed_consumption")?;
    }
    let unit = input.unit.as_deref().map(normalize_unit).transpose()?;
    let subtotal_amount = validate_non_negative(input.subtotal_amount, "subtotal_amount")?;
    let tax_amount =
        validate_non_negative(input.tax_amount.unwrap_or(Decimal::ZERO), "tax_amount")?;
    let total_amount = (subtotal_amount + tax_amount).round_dp(2);
    let currency = sanitize_optional_currency(input.currency.as_deref())?;
    let notes = sanitize_optional_notes(input.notes.as_deref());
    let meter_ids = dedup_meter_ids(input.meter_ids.unwrap_or_default());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if !meter_ids.is_empty() {
        let found = Repo::count_existing_meters_tx(&mut tx, &meter_ids).await?;
        if found != meter_ids.len() as i64 {
            return Err(ApiError::BadRequest(
                "One or more meter_ids do not exist".to_string(),
            ));
        }
    }

    let id = Repo::insert_bill_tx(
        &mut tx,
        InsertBillParams {
            bill_code: &bill_code,
            utility_type: &utility_type,
            provider_name: &provider_name,
            invoice_number: invoice_number.as_deref(),
            period_start: input.period_start,
            period_end: input.period_end,
            billed_consumption: input.billed_consumption,
            unit: unit.as_deref(),
            subtotal_amount,
            tax_amount,
            total_amount,
            currency: currency.as_deref(),
            due_date: input.due_date,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    if !meter_ids.is_empty() {
        Repo::replace_bill_meters_tx(&mut tx, id, &meter_ids).await?;
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_bill.created",
            resource_type: "utility_bill",
            resource_id: Some(id),
            details: Some(json!({
                "bill_code": bill_code,
                "utility_type": utility_type,
                "total_amount": total_amount,
                "meter_count": meter_ids.len(),
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get_bill(pool, id).await
}

pub async fn update_bill(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: UpdateBillRequest,
) -> Result<UtilityBill, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = Repo::lock_bill_tx(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility bill not found".to_string()))?;

    if matches!(existing.status.as_str(), "paid" | "cancelled") {
        return Err(ApiError::Conflict(format!(
            "Cannot modify a '{}' utility bill",
            existing.status
        )));
    }

    let utility_type = match input.utility_type {
        Some(ref raw) => normalize_utility_type(raw)?,
        None => existing.utility_type.clone(),
    };
    let provider_name = match input.provider_name {
        Some(ref raw) => sanitize_required_line(raw, "provider_name", 160)?,
        None => existing.provider_name.clone(),
    };
    let invoice_number = match input.invoice_number {
        Some(opt) => sanitize_optional_line(opt.as_deref(), "invoice_number", 100)?,
        None => existing.invoice_number.clone(),
    };
    let period_start = input.period_start.unwrap_or(existing.period_start);
    let period_end = input.period_end.unwrap_or(existing.period_end);
    if period_end < period_start {
        return Err(ApiError::BadRequest(
            "period_end must be on or after period_start".to_string(),
        ));
    }
    let billed_consumption = input
        .billed_consumption
        .unwrap_or(existing.billed_consumption);
    if let Some(cons) = billed_consumption {
        validate_non_negative(cons, "billed_consumption")?;
    }
    let unit = match input.unit {
        Some(Some(ref raw)) => Some(normalize_unit(raw)?),
        Some(None) => None,
        None => existing.unit.clone(),
    };
    let subtotal_amount = validate_non_negative(
        input.subtotal_amount.unwrap_or(existing.subtotal_amount),
        "subtotal_amount",
    )?;
    let tax_amount = validate_non_negative(
        input.tax_amount.unwrap_or(existing.tax_amount),
        "tax_amount",
    )?;
    let total_amount = (subtotal_amount + tax_amount).round_dp(2);
    let currency = match input.currency {
        Some(ref raw) => sanitize_optional_currency(Some(raw))?
            .ok_or_else(|| ApiError::BadRequest("currency cannot be empty".to_string()))?,
        None => existing.currency.clone(),
    };
    let due_date = input.due_date.unwrap_or(existing.due_date);
    let status = match input.status {
        Some(ref raw) => {
            let next = normalize_bill_status(raw)?;
            if next != existing.status && next != "cancelled" {
                return Err(ApiError::BadRequest(
                    "Use /approve or /pay endpoints to approve or pay a bill; PATCH only supports keeping status or cancelling".to_string(),
                ));
            }
            next
        }
        None => existing.status.clone(),
    };
    let notes = match input.notes {
        Some(opt) => sanitize_optional_notes(opt.as_deref()),
        None => existing.notes.clone(),
    };

    if let Some(raw_meters) = input.meter_ids {
        let meter_ids = dedup_meter_ids(raw_meters);
        if !meter_ids.is_empty() {
            let found = Repo::count_existing_meters_tx(&mut tx, &meter_ids).await?;
            if found != meter_ids.len() as i64 {
                return Err(ApiError::BadRequest(
                    "One or more meter_ids do not exist".to_string(),
                ));
            }
        }
        Repo::replace_bill_meters_tx(&mut tx, id, &meter_ids).await?;
    }

    Repo::update_bill_tx(
        &mut tx,
        id,
        UpdateBillParams {
            utility_type: &utility_type,
            provider_name: &provider_name,
            invoice_number: invoice_number.as_deref(),
            period_start,
            period_end,
            billed_consumption,
            unit: unit.as_deref(),
            subtotal_amount,
            tax_amount,
            total_amount,
            currency: &currency,
            due_date,
            status: &status,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_bill.updated",
            resource_type: "utility_bill",
            resource_id: Some(id),
            details: Some(json!({
                "bill_code": existing.bill_code,
                "status": status,
                "total_amount": total_amount,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    if status != existing.status {
        publish_notifications_changed(pool);
    }

    get_bill(pool, id).await
}

pub async fn approve_bill(pool: &DbPool, actor_id: i64, id: i64) -> Result<UtilityBill, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = Repo::lock_bill_tx(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility bill not found".to_string()))?;

    if existing.status == "approved" {
        tx.commit().await.map_err(ApiError::from)?;
        return Ok(existing);
    }
    if !matches!(existing.status.as_str(), "pending" | "overdue") {
        return Err(ApiError::Conflict(format!(
            "Cannot approve a '{}' utility bill",
            existing.status
        )));
    }

    Repo::approve_bill_tx(&mut tx, id, actor_id).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_bill.approved",
            resource_type: "utility_bill",
            resource_id: Some(id),
            details: Some(json!({
                "bill_code": existing.bill_code,
                "previous_status": existing.status,
                "total_amount": existing.total_amount,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    publish_notifications_changed(pool);
    get_bill(pool, id).await
}

pub async fn pay_bill(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: PayBillRequest,
) -> Result<UtilityBill, ApiError> {
    let payment_reference =
        sanitize_optional_line(input.payment_reference.as_deref(), "payment_reference", 120)?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = Repo::lock_bill_tx(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility bill not found".to_string()))?;

    if matches!(existing.status.as_str(), "paid" | "cancelled") {
        return Err(ApiError::Conflict(format!(
            "Cannot pay a '{}' utility bill",
            existing.status
        )));
    }

    Repo::pay_bill_tx(
        &mut tx,
        id,
        actor_id,
        input.paid_at,
        payment_reference.as_deref(),
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_bill.paid",
            resource_type: "utility_bill",
            resource_id: Some(id),
            details: Some(json!({
                "bill_code": existing.bill_code,
                "previous_status": existing.status,
                "total_amount": existing.total_amount,
                "payment_reference": payment_reference,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    publish_notifications_changed(pool);
    get_bill(pool, id).await
}

pub async fn delete_bill(pool: &DbPool, actor_id: i64, id: i64) -> Result<(), ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = Repo::lock_bill_tx(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Utility bill not found".to_string()))?;

    if existing.status == "paid" {
        return Err(ApiError::Conflict(
            "Cannot delete a paid utility bill".to_string(),
        ));
    }

    Repo::delete_bill_tx(&mut tx, id).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "utility_bill.deleted",
            resource_type: "utility_bill",
            resource_id: Some(id),
            details: Some(json!({
                "bill_code": existing.bill_code,
                "status": existing.status,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    publish_notifications_changed(pool);
    Ok(())
}

/// Transition `pending` / `approved` utility bills past `due_date` (compared
/// against the hotel's configured business day) to `overdue` and emit
/// deduplicated `utility_bill_overdue` staff notifications.
pub async fn sweep_utility_overdue_notifications(pool: &DbPool) -> Result<u64, ApiError> {
    if !Repo::utilities_tables_present(pool).await {
        return Ok(0);
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let transitioned = Repo::sweep_overdue_bills_tx(&mut tx).await?;
    if transitioned.is_empty() {
        tx.commit().await.map_err(ApiError::from)?;
        return Ok(0);
    }

    let mut notified: u64 = 0;
    for bill in &transitioned {
        let title = format!("Utility bill {} overdue", bill.bill_code);
        let body = format!(
            "{} ({}) — {} {} was due on {}.",
            bill.provider_name, bill.utility_type, bill.total_amount, bill.currency, bill.due_date
        );
        if notify_staff_tx(
            &mut tx,
            StaffNotificationDraft {
                audience_permission: "maintenance:read",
                kind: "utility_bill_overdue",
                subject: Some(&bill.bill_code),
                title: &title,
                body: Some(&body),
            },
        )
        .await?
        {
            notified += 1;
        }
    }
    tx.commit().await.map_err(ApiError::from)?;

    publish_domain_changed(pool, "utilities");
    if notified > 0 {
        publish_notifications_changed(pool);
        log::info!(
            "Utility overdue sweep transitioned {} bill(s) and created {} notification(s)",
            transitioned.len(),
            notified
        );
    }

    Ok(notified)
}

// ---------------------------------------------------------------------------
// Analytics & CPOR
// ---------------------------------------------------------------------------

fn build_month_window(today: NaiveDate, months: i32) -> (NaiveDate, NaiveDate, Vec<String>) {
    let current_total_months = today.year() * 12 + (today.month0() as i32);
    let start_total_months = current_total_months - (months - 1);

    let mut keys = Vec::with_capacity(months as usize);
    for m in start_total_months..=current_total_months {
        let year = m.div_euclid(12);
        let month0 = m.rem_euclid(12) as u32;
        keys.push(format!("{year:04}-{:02}", month0 + 1));
    }

    let start_year = start_total_months.div_euclid(12);
    let start_month = (start_total_months.rem_euclid(12) as u32) + 1;
    let start_date = NaiveDate::from_ymd_opt(start_year, start_month, 1).unwrap_or(today);

    let next_total_months = current_total_months + 1;
    let next_year = next_total_months.div_euclid(12);
    let next_month = (next_total_months.rem_euclid(12) as u32) + 1;
    let end_date = NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|d| d.pred_opt())
        .unwrap_or(today);

    (start_date, end_date, keys)
}

#[derive(Default)]
struct TypeMonthAcc {
    unit: Option<String>,
    reading_consumption: Decimal,
    billed_consumption: Decimal,
    estimated_cost: Decimal,
    billed_cost: Decimal,
}

#[derive(Default)]
struct TypeTotalAcc {
    unit: Option<String>,
    consumption: Decimal,
    billed_cost: Decimal,
    estimated_cost: Decimal,
    total_cost: Decimal,
}

pub async fn analytics(
    pool: &DbPool,
    query: AnalyticsQuery,
) -> Result<UtilityAnalyticsResponse, ApiError> {
    let months = query.months.unwrap_or(6);
    if !(1..=36).contains(&months) {
        return Err(ApiError::BadRequest(
            "months must be between 1 and 36".to_string(),
        ));
    }

    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    let (start_date, end_date, month_keys) = build_month_window(today, months);

    let counts = Repo::fetch_analytics_summary_counts(pool).await?;
    let occupied_rows = Repo::fetch_monthly_occupied_nights(pool, start_date, end_date).await?;
    let bill_rows = Repo::fetch_monthly_bill_metrics(pool, start_date, end_date).await?;
    let reading_rows = Repo::fetch_monthly_reading_metrics(pool, start_date, end_date).await?;

    let mut occupied_by_month: BTreeMap<String, i64> = BTreeMap::new();
    for (m, nights) in occupied_rows {
        occupied_by_month.insert(m, nights);
    }

    // (month, utility_type) -> accumulator
    let mut by_month_type: BTreeMap<String, BTreeMap<String, TypeMonthAcc>> = BTreeMap::new();
    for key in &month_keys {
        by_month_type.insert(key.clone(), BTreeMap::new());
    }

    for row in bill_rows {
        let entry = by_month_type
            .entry(row.month)
            .or_default()
            .entry(row.utility_type)
            .or_default();
        if entry.unit.is_none() {
            entry.unit = row.unit;
        }
        entry.billed_consumption += row.billed_consumption;
        entry.billed_cost += row.billed_cost;
    }

    for row in reading_rows {
        let entry = by_month_type
            .entry(row.month)
            .or_default()
            .entry(row.utility_type)
            .or_default();
        entry.unit = Some(row.unit);
        entry.reading_consumption += row.reading_consumption;
        entry.estimated_cost += row.estimated_cost;
    }

    let mut total_cost = Decimal::ZERO;
    let mut total_occupied_nights: i64 = 0;
    let mut total_kwh = Decimal::ZERO;
    let mut total_m3 = Decimal::ZERO;
    let mut overall_by_type: BTreeMap<String, TypeTotalAcc> = BTreeMap::new();
    let mut monthly_series = Vec::with_capacity(month_keys.len());

    for month in month_keys {
        let occupied_nights = *occupied_by_month.get(&month).unwrap_or(&0);
        total_occupied_nights += occupied_nights;

        let type_map = by_month_type.remove(&month).unwrap_or_default();
        let mut month_billed_cost = Decimal::ZERO;
        let mut month_estimated_cost = Decimal::ZERO;
        let mut month_total_cost = Decimal::ZERO;
        let mut month_kwh = Decimal::ZERO;
        let mut month_m3 = Decimal::ZERO;
        let mut month_type_metrics = Vec::with_capacity(type_map.len());

        for (utility_type, acc) in type_map {
            let effective_cost = if acc.billed_cost > Decimal::ZERO {
                acc.billed_cost
            } else {
                acc.estimated_cost
            };
            let effective_consumption = if acc.reading_consumption > Decimal::ZERO {
                acc.reading_consumption
            } else {
                acc.billed_consumption
            };

            if acc.unit.as_deref() == Some("kWh") {
                month_kwh += effective_consumption;
            } else if acc.unit.as_deref() == Some("m3") {
                month_m3 += effective_consumption;
            }

            month_billed_cost += acc.billed_cost;
            month_estimated_cost += acc.estimated_cost;
            month_total_cost += effective_cost;

            let overall = overall_by_type.entry(utility_type.clone()).or_default();
            if overall.unit.is_none() {
                overall.unit = acc.unit.clone();
            }
            overall.consumption += effective_consumption;
            overall.billed_cost += acc.billed_cost;
            overall.estimated_cost += acc.estimated_cost;
            overall.total_cost += effective_cost;

            month_type_metrics.push(UtilityMonthlyTypeMetric {
                utility_type,
                unit: acc.unit,
                consumption: effective_consumption,
                reading_consumption: acc.reading_consumption,
                billed_consumption: acc.billed_consumption,
                estimated_cost: acc.estimated_cost.round_dp(2),
                billed_cost: acc.billed_cost.round_dp(2),
                total_cost: effective_cost.round_dp(2),
            });
        }

        let month_cpor = if occupied_nights > 0 {
            (month_total_cost / Decimal::from(occupied_nights)).round_dp(2)
        } else {
            Decimal::ZERO
        };
        let month_kwh_per_night = if occupied_nights > 0 {
            (month_kwh / Decimal::from(occupied_nights)).round_dp(4)
        } else {
            Decimal::ZERO
        };
        let month_m3_per_night = if occupied_nights > 0 {
            (month_m3 / Decimal::from(occupied_nights)).round_dp(4)
        } else {
            Decimal::ZERO
        };

        total_cost += month_total_cost;
        total_kwh += month_kwh;
        total_m3 += month_m3;

        monthly_series.push(UtilityMonthlyPoint {
            month,
            occupied_nights,
            total_cost: month_total_cost.round_dp(2),
            billed_cost: month_billed_cost.round_dp(2),
            estimated_cost: month_estimated_cost.round_dp(2),
            cpor: month_cpor,
            kwh: month_kwh,
            m3: month_m3,
            kwh_per_occupied_night: month_kwh_per_night,
            m3_per_occupied_night: month_m3_per_night,
            by_utility_type: month_type_metrics,
        });
    }

    let cpor = if total_occupied_nights > 0 {
        (total_cost / Decimal::from(total_occupied_nights)).round_dp(2)
    } else {
        Decimal::ZERO
    };
    let kwh_per_occupied_night = if total_occupied_nights > 0 {
        (total_kwh / Decimal::from(total_occupied_nights)).round_dp(4)
    } else {
        Decimal::ZERO
    };
    let m3_per_occupied_night = if total_occupied_nights > 0 {
        (total_m3 / Decimal::from(total_occupied_nights)).round_dp(4)
    } else {
        Decimal::ZERO
    };

    let by_utility_type = overall_by_type
        .into_iter()
        .map(|(utility_type, acc)| UtilityTypeTotals {
            utility_type,
            unit: acc.unit,
            consumption: acc.consumption,
            billed_cost: acc.billed_cost.round_dp(2),
            estimated_cost: acc.estimated_cost.round_dp(2),
            total_cost: acc.total_cost.round_dp(2),
        })
        .collect();

    Ok(UtilityAnalyticsResponse {
        months,
        active_meters: counts.active_meters,
        unacknowledged_anomalies: counts.unacknowledged_anomalies,
        overdue_bills_count: counts.overdue_bills_count,
        overdue_bills_total: counts.overdue_bills_total.round_dp(2),
        total_cost: total_cost.round_dp(2),
        total_occupied_nights,
        cpor,
        total_kwh,
        total_m3,
        kwh_per_occupied_night,
        m3_per_occupied_night,
        monthly_series,
        by_utility_type,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::str::FromStr;

    #[test]
    fn month_window_rolls_over_years_cleanly() {
        let today = NaiveDate::from_ymd_opt(2026, 2, 15).expect("valid date");
        let (start, end, keys) = build_month_window(today, 4);
        assert_eq!(start, NaiveDate::from_ymd_opt(2025, 11, 1).expect("start"));
        assert_eq!(end, NaiveDate::from_ymd_opt(2026, 2, 28).expect("end"));
        assert_eq!(keys, vec!["2025-11", "2025-12", "2026-01", "2026-02"]);
    }

    #[test]
    fn daily_rate_clamps_sub_day_intervals_and_scales_multi_day() {
        let t0 = Utc
            .with_ymd_and_hms(2026, 12, 1, 8, 0, 0)
            .single()
            .expect("t0");
        let t_2h = Utc
            .with_ymd_and_hms(2026, 12, 1, 10, 0, 0)
            .single()
            .expect("t_2h");
        let t_4d = Utc
            .with_ymd_and_hms(2026, 12, 5, 8, 0, 0)
            .single()
            .expect("t_4d");

        let cons = Decimal::from_str("200").expect("dec");
        assert_eq!(compute_daily_rate(cons, t_2h, t0), Decimal::from(200));
        assert_eq!(compute_daily_rate(cons, t_4d, t0), Decimal::from(50));
    }
}
