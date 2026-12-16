use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::Row;

use super::models::{
    BillListQuery, MeterListQuery, ReadingListQuery, TariffListQuery, UtilityBill, UtilityMeter,
    UtilityMeterReading, UtilityTariff,
};
use crate::core::db::{DbPool, DbRow, DbTransaction, decimal_to_db, opt_decimal_to_db};
use crate::core::error::ApiError;
use crate::models::row_mappers::{get_decimal, get_opt_decimal};
use crate::utils::sanitization::Sanitizer;

macro_rules! tariff_select {
    () => {
        "SELECT id, code, name, utility_type, unit, rate_per_unit,
                fixed_monthly_charge, tax_rate, currency, effective_from,
                effective_to, tier_config_json, is_active, notes,
                created_by, updated_by, created_at, updated_at
         FROM utility_tariffs"
    };
}

macro_rules! meter_select {
    () => {
        "SELECT m.id, m.meter_number, m.name, m.utility_type, m.unit, m.scope,
                m.room_id, r.room_number, m.floor, m.location,
                m.provider_name, m.provider_account,
                m.tariff_id, t.name AS tariff_name, t.code AS tariff_code,
                m.max_daily_usage, m.vacant_threshold, m.is_active, m.notes,
                lr.reading_value AS latest_reading_value,
                lr.reading_at AS latest_reading_at,
                m.created_by, m.updated_by, m.created_at, m.updated_at
         FROM utility_meters m
         LEFT JOIN rooms r ON r.id = m.room_id
         LEFT JOIN utility_tariffs t ON t.id = m.tariff_id
         LEFT JOIN LATERAL (
             SELECT umr.reading_value, umr.reading_at
             FROM utility_meter_readings umr
             WHERE umr.meter_id = m.id
             ORDER BY umr.reading_at DESC, umr.id DESC
             LIMIT 1
         ) lr ON true"
    };
}

macro_rules! reading_select {
    () => {
        "SELECT umr.id, umr.meter_id, m.meter_number, m.name AS meter_name,
                m.utility_type, m.unit, m.scope, m.room_id, r.room_number,
                umr.reading_at, umr.reading_value, umr.previous_reading,
                umr.consumption, umr.estimated_cost, umr.is_anomaly,
                umr.anomaly_reason, umr.anomaly_acknowledged_by,
                umr.anomaly_acknowledged_at, umr.photo_url, umr.notes,
                umr.recorded_by, umr.idempotency_key,
                umr.created_at, umr.updated_at
         FROM utility_meter_readings umr
         JOIN utility_meters m ON m.id = umr.meter_id
         LEFT JOIN rooms r ON r.id = m.room_id"
    };
}

macro_rules! bill_select {
    () => {
        "SELECT b.id, b.bill_code, b.utility_type, b.provider_name, b.invoice_number,
                b.period_start, b.period_end, b.billed_consumption, b.unit,
                b.subtotal_amount, b.tax_amount, b.total_amount, b.currency,
                b.due_date, b.status, b.paid_at, b.payment_reference, b.notes,
                COALESCE(
                    ARRAY_AGG(ubm.meter_id ORDER BY ubm.meter_id)
                        FILTER (WHERE ubm.meter_id IS NOT NULL),
                    ARRAY[]::bigint[]
                ) AS meter_ids,
                b.created_by, b.updated_by, b.approved_by, b.created_at, b.updated_at
         FROM utility_bills b
         LEFT JOIN utility_bill_meters ubm ON ubm.bill_id = b.id"
    };
}

fn tariff_from_row(row: &DbRow) -> Result<UtilityTariff, ApiError> {
    Ok(UtilityTariff {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        name: row.try_get("name")?,
        utility_type: row.try_get("utility_type")?,
        unit: row.try_get("unit")?,
        rate_per_unit: get_decimal(row, "rate_per_unit"),
        fixed_monthly_charge: get_decimal(row, "fixed_monthly_charge"),
        tax_rate: get_decimal(row, "tax_rate"),
        currency: row.try_get("currency")?,
        effective_from: row.try_get("effective_from")?,
        effective_to: row.try_get("effective_to")?,
        tier_config_json: row.try_get("tier_config_json")?,
        is_active: row.try_get("is_active")?,
        notes: row.try_get("notes")?,
        created_by: row.try_get("created_by")?,
        updated_by: row.try_get("updated_by")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn meter_from_row(row: &DbRow) -> Result<UtilityMeter, ApiError> {
    Ok(UtilityMeter {
        id: row.try_get("id")?,
        meter_number: row.try_get("meter_number")?,
        name: row.try_get("name")?,
        utility_type: row.try_get("utility_type")?,
        unit: row.try_get("unit")?,
        scope: row.try_get("scope")?,
        room_id: row.try_get("room_id")?,
        room_number: row.try_get("room_number")?,
        floor: row.try_get("floor")?,
        location: row.try_get("location")?,
        provider_name: row.try_get("provider_name")?,
        provider_account: row.try_get("provider_account")?,
        tariff_id: row.try_get("tariff_id")?,
        tariff_name: row.try_get("tariff_name")?,
        tariff_code: row.try_get("tariff_code")?,
        max_daily_usage: get_opt_decimal(row, "max_daily_usage"),
        vacant_threshold: get_opt_decimal(row, "vacant_threshold"),
        is_active: row.try_get("is_active")?,
        notes: row.try_get("notes")?,
        latest_reading_value: get_opt_decimal(row, "latest_reading_value"),
        latest_reading_at: row.try_get("latest_reading_at")?,
        created_by: row.try_get("created_by")?,
        updated_by: row.try_get("updated_by")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn reading_from_row(row: &DbRow) -> Result<UtilityMeterReading, ApiError> {
    Ok(UtilityMeterReading {
        id: row.try_get("id")?,
        meter_id: row.try_get("meter_id")?,
        meter_number: row.try_get("meter_number")?,
        meter_name: row.try_get("meter_name")?,
        utility_type: row.try_get("utility_type")?,
        unit: row.try_get("unit")?,
        scope: row.try_get("scope")?,
        room_id: row.try_get("room_id")?,
        room_number: row.try_get("room_number")?,
        reading_at: row.try_get("reading_at")?,
        reading_value: get_decimal(row, "reading_value"),
        previous_reading: get_opt_decimal(row, "previous_reading"),
        consumption: get_opt_decimal(row, "consumption"),
        estimated_cost: get_opt_decimal(row, "estimated_cost"),
        is_anomaly: row.try_get("is_anomaly")?,
        anomaly_reason: row.try_get("anomaly_reason")?,
        anomaly_acknowledged_by: row.try_get("anomaly_acknowledged_by")?,
        anomaly_acknowledged_at: row.try_get("anomaly_acknowledged_at")?,
        photo_url: row.try_get("photo_url")?,
        notes: row.try_get("notes")?,
        recorded_by: row.try_get("recorded_by")?,
        idempotency_key: row.try_get("idempotency_key")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn bill_from_row(row: &DbRow) -> Result<UtilityBill, ApiError> {
    Ok(UtilityBill {
        id: row.try_get("id")?,
        bill_code: row.try_get("bill_code")?,
        utility_type: row.try_get("utility_type")?,
        provider_name: row.try_get("provider_name")?,
        invoice_number: row.try_get("invoice_number")?,
        period_start: row.try_get("period_start")?,
        period_end: row.try_get("period_end")?,
        billed_consumption: get_opt_decimal(row, "billed_consumption"),
        unit: row.try_get("unit")?,
        subtotal_amount: get_decimal(row, "subtotal_amount"),
        tax_amount: get_decimal(row, "tax_amount"),
        total_amount: get_decimal(row, "total_amount"),
        currency: row.try_get("currency")?,
        due_date: row.try_get("due_date")?,
        status: row.try_get("status")?,
        paid_at: row.try_get("paid_at")?,
        payment_reference: row.try_get("payment_reference")?,
        notes: row.try_get("notes")?,
        meter_ids: row.try_get("meter_ids")?,
        created_by: row.try_get("created_by")?,
        updated_by: row.try_get("updated_by")?,
        approved_by: row.try_get("approved_by")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub struct InsertTariffParams<'a> {
    pub code: &'a str,
    pub name: &'a str,
    pub utility_type: &'a str,
    pub unit: &'a str,
    pub rate_per_unit: Decimal,
    pub fixed_monthly_charge: Decimal,
    pub tax_rate: Decimal,
    pub currency: Option<&'a str>,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    pub tier_config_json: &'a Value,
    pub is_active: bool,
    pub notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct UpdateTariffParams<'a> {
    pub code: &'a str,
    pub name: &'a str,
    pub utility_type: &'a str,
    pub unit: &'a str,
    pub rate_per_unit: Decimal,
    pub fixed_monthly_charge: Decimal,
    pub tax_rate: Decimal,
    pub currency: &'a str,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    pub tier_config_json: &'a Value,
    pub is_active: bool,
    pub notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct InsertMeterParams<'a> {
    pub meter_number: &'a str,
    pub name: &'a str,
    pub utility_type: &'a str,
    pub unit: &'a str,
    pub scope: &'a str,
    pub room_id: Option<i64>,
    pub floor: Option<i32>,
    pub location: Option<&'a str>,
    pub provider_name: Option<&'a str>,
    pub provider_account: Option<&'a str>,
    pub tariff_id: Option<i64>,
    pub max_daily_usage: Option<Decimal>,
    pub vacant_threshold: Option<Decimal>,
    pub is_active: bool,
    pub notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct UpdateMeterParams<'a> {
    pub meter_number: &'a str,
    pub name: &'a str,
    pub utility_type: &'a str,
    pub unit: &'a str,
    pub scope: &'a str,
    pub room_id: Option<i64>,
    pub floor: Option<i32>,
    pub location: Option<&'a str>,
    pub provider_name: Option<&'a str>,
    pub provider_account: Option<&'a str>,
    pub tariff_id: Option<i64>,
    pub max_daily_usage: Option<Decimal>,
    pub vacant_threshold: Option<Decimal>,
    pub is_active: bool,
    pub notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct LockedMeter {
    pub id: i64,
    pub meter_number: String,
    pub name: String,
    pub utility_type: String,
    pub unit: String,
    pub scope: String,
    pub room_id: Option<i64>,
    pub tariff_id: Option<i64>,
    pub max_daily_usage: Option<Decimal>,
    pub vacant_threshold: Option<Decimal>,
}

pub struct PriorReading {
    pub reading_value: Decimal,
    pub reading_at: DateTime<Utc>,
}

pub struct InsertReadingParams<'a> {
    pub meter_id: i64,
    pub reading_at: DateTime<Utc>,
    pub reading_value: Decimal,
    pub previous_reading: Option<Decimal>,
    pub consumption: Option<Decimal>,
    pub estimated_cost: Option<Decimal>,
    pub is_anomaly: bool,
    pub anomaly_reason: Option<&'a str>,
    pub photo_url: Option<&'a str>,
    pub notes: Option<&'a str>,
    pub recorded_by: i64,
    pub idempotency_key: Option<&'a str>,
}

pub struct InsertBillParams<'a> {
    pub bill_code: &'a str,
    pub utility_type: &'a str,
    pub provider_name: &'a str,
    pub invoice_number: Option<&'a str>,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub billed_consumption: Option<Decimal>,
    pub unit: Option<&'a str>,
    pub subtotal_amount: Decimal,
    pub tax_amount: Decimal,
    pub total_amount: Decimal,
    pub currency: Option<&'a str>,
    pub due_date: NaiveDate,
    pub notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct UpdateBillParams<'a> {
    pub utility_type: &'a str,
    pub provider_name: &'a str,
    pub invoice_number: Option<&'a str>,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub billed_consumption: Option<Decimal>,
    pub unit: Option<&'a str>,
    pub subtotal_amount: Decimal,
    pub tax_amount: Decimal,
    pub total_amount: Decimal,
    pub currency: &'a str,
    pub due_date: NaiveDate,
    pub status: &'a str,
    pub notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct OverdueBillRow {
    pub id: i64,
    pub bill_code: String,
    pub utility_type: String,
    pub provider_name: String,
    pub total_amount: Decimal,
    pub currency: String,
    pub due_date: NaiveDate,
}

pub struct AnalyticsSummaryCounts {
    pub active_meters: i64,
    pub unacknowledged_anomalies: i64,
    pub overdue_bills_count: i64,
    pub overdue_bills_total: Decimal,
}

pub struct MonthlyBillMetricRow {
    pub month: String,
    pub utility_type: String,
    pub unit: Option<String>,
    pub billed_consumption: Decimal,
    pub billed_cost: Decimal,
}

pub struct MonthlyReadingMetricRow {
    pub month: String,
    pub utility_type: String,
    pub unit: String,
    pub reading_consumption: Decimal,
    pub estimated_cost: Decimal,
}

pub struct UtilitiesRepository;

impl UtilitiesRepository {
    // -----------------------------------------------------------------------
    // Tariffs
    // -----------------------------------------------------------------------

    pub async fn list_tariffs(
        pool: &DbPool,
        query: &TariffListQuery,
    ) -> Result<Vec<UtilityTariff>, ApiError> {
        let rows = sqlx::query(concat!(
            tariff_select!(),
            " WHERE ($1::text IS NULL OR utility_type = $1)
                AND ($2::boolean IS NULL OR is_active = $2)
              ORDER BY is_active DESC, effective_from DESC, id DESC"
        ))
        .bind(query.utility_type.as_deref())
        .bind(query.is_active)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        rows.iter().map(tariff_from_row).collect()
    }

    pub async fn find_tariff_by_id(
        pool: &DbPool,
        id: i64,
    ) -> Result<Option<UtilityTariff>, ApiError> {
        let row = sqlx::query(concat!(tariff_select!(), " WHERE id = $1"))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        row.as_ref().map(tariff_from_row).transpose()
    }

    pub async fn find_tariff_by_id_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
    ) -> Result<Option<UtilityTariff>, ApiError> {
        let row = sqlx::query(concat!(tariff_select!(), " WHERE id = $1"))
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        row.as_ref().map(tariff_from_row).transpose()
    }

    pub async fn tariff_code_exists(
        pool: &DbPool,
        code: &str,
        exclude_id: Option<i64>,
    ) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM utility_tariffs WHERE code = $1 AND ($2::bigint IS NULL OR id <> $2))",
        )
        .bind(code)
        .bind(exclude_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn insert_tariff_tx(
        tx: &mut DbTransaction<'_>,
        p: InsertTariffParams<'_>,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO utility_tariffs (
                code, name, utility_type, unit, rate_per_unit,
                fixed_monthly_charge, tax_rate, currency, effective_from,
                effective_to, tier_config_json, is_active, notes,
                created_by, updated_by
            ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, COALESCE($8, public.hotel_currency()), $9,
                $10, $11, $12, $13,
                $14, $14
            ) RETURNING id",
        )
        .bind(p.code)
        .bind(p.name)
        .bind(p.utility_type)
        .bind(p.unit)
        .bind(decimal_to_db(p.rate_per_unit))
        .bind(decimal_to_db(p.fixed_monthly_charge))
        .bind(decimal_to_db(p.tax_rate))
        .bind(p.currency)
        .bind(p.effective_from)
        .bind(p.effective_to)
        .bind(p.tier_config_json)
        .bind(p.is_active)
        .bind(p.notes)
        .bind(p.actor_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn update_tariff_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        p: UpdateTariffParams<'_>,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE utility_tariffs
             SET code = $2, name = $3, utility_type = $4, unit = $5,
                 rate_per_unit = $6, fixed_monthly_charge = $7, tax_rate = $8,
                 currency = $9, effective_from = $10, effective_to = $11,
                 tier_config_json = $12, is_active = $13, notes = $14,
                 updated_by = $15, updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(p.code)
        .bind(p.name)
        .bind(p.utility_type)
        .bind(p.unit)
        .bind(decimal_to_db(p.rate_per_unit))
        .bind(decimal_to_db(p.fixed_monthly_charge))
        .bind(decimal_to_db(p.tax_rate))
        .bind(p.currency)
        .bind(p.effective_from)
        .bind(p.effective_to)
        .bind(p.tier_config_json)
        .bind(p.is_active)
        .bind(p.notes)
        .bind(p.actor_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_tariff_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let res = sqlx::query("DELETE FROM utility_tariffs WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    // -----------------------------------------------------------------------
    // Meters
    // -----------------------------------------------------------------------

    pub async fn list_meters(
        pool: &DbPool,
        query: &MeterListQuery,
    ) -> Result<Vec<UtilityMeter>, ApiError> {
        let search_pattern = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", Sanitizer::escape_like_pattern(s)));

        let rows = sqlx::query(concat!(
            meter_select!(),
            " WHERE ($1::text IS NULL OR m.utility_type = $1)
                AND ($2::text IS NULL OR m.scope = $2)
                AND ($3::bigint IS NULL OR m.room_id = $3)
                AND ($4::boolean IS NULL OR m.is_active = $4)
                AND ($5::text IS NULL OR m.meter_number ILIKE $5 ESCAPE '\\'
                     OR m.name ILIKE $5 ESCAPE '\\'
                     OR COALESCE(m.location, '') ILIKE $5 ESCAPE '\\'
                     OR COALESCE(r.room_number, '') ILIKE $5 ESCAPE '\\')
              ORDER BY m.is_active DESC, m.utility_type ASC, m.meter_number ASC, m.id ASC"
        ))
        .bind(query.utility_type.as_deref())
        .bind(query.scope.as_deref())
        .bind(query.room_id)
        .bind(query.is_active)
        .bind(search_pattern.as_deref())
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        rows.iter().map(meter_from_row).collect()
    }

    pub async fn find_meter_by_id(
        pool: &DbPool,
        id: i64,
    ) -> Result<Option<UtilityMeter>, ApiError> {
        let row = sqlx::query(concat!(meter_select!(), " WHERE m.id = $1"))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        row.as_ref().map(meter_from_row).transpose()
    }

    pub async fn meter_number_exists(
        pool: &DbPool,
        meter_number: &str,
        exclude_id: Option<i64>,
    ) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM utility_meters WHERE meter_number = $1 AND ($2::bigint IS NULL OR id <> $2))",
        )
        .bind(meter_number)
        .bind(exclude_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn room_exists(pool: &DbPool, room_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM rooms WHERE id = $1)")
            .bind(room_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn tariff_exists(pool: &DbPool, tariff_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM utility_tariffs WHERE id = $1)")
            .bind(tariff_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn insert_meter_tx(
        tx: &mut DbTransaction<'_>,
        p: InsertMeterParams<'_>,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO utility_meters (
                meter_number, name, utility_type, unit, scope, room_id, floor,
                location, provider_name, provider_account, tariff_id,
                max_daily_usage, vacant_threshold, is_active, notes,
                created_by, updated_by
            ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, $9, $10, $11,
                $12, $13, $14, $15,
                $16, $16
            ) RETURNING id",
        )
        .bind(p.meter_number)
        .bind(p.name)
        .bind(p.utility_type)
        .bind(p.unit)
        .bind(p.scope)
        .bind(p.room_id)
        .bind(p.floor)
        .bind(p.location)
        .bind(p.provider_name)
        .bind(p.provider_account)
        .bind(p.tariff_id)
        .bind(opt_decimal_to_db(p.max_daily_usage))
        .bind(opt_decimal_to_db(p.vacant_threshold))
        .bind(p.is_active)
        .bind(p.notes)
        .bind(p.actor_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn update_meter_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        p: UpdateMeterParams<'_>,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE utility_meters
             SET meter_number = $2, name = $3, utility_type = $4, unit = $5,
                 scope = $6, room_id = $7, floor = $8, location = $9,
                 provider_name = $10, provider_account = $11, tariff_id = $12,
                 max_daily_usage = $13, vacant_threshold = $14,
                 is_active = $15, notes = $16,
                 updated_by = $17, updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(p.meter_number)
        .bind(p.name)
        .bind(p.utility_type)
        .bind(p.unit)
        .bind(p.scope)
        .bind(p.room_id)
        .bind(p.floor)
        .bind(p.location)
        .bind(p.provider_name)
        .bind(p.provider_account)
        .bind(p.tariff_id)
        .bind(opt_decimal_to_db(p.max_daily_usage))
        .bind(opt_decimal_to_db(p.vacant_threshold))
        .bind(p.is_active)
        .bind(p.notes)
        .bind(p.actor_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_meter_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let res = sqlx::query("DELETE FROM utility_meters WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    // -----------------------------------------------------------------------
    // Readings & Anomaly Engine
    // -----------------------------------------------------------------------

    pub async fn lock_meter_for_reading_tx(
        tx: &mut DbTransaction<'_>,
        meter_id: i64,
    ) -> Result<Option<LockedMeter>, ApiError> {
        let row = sqlx::query(
            "SELECT id, meter_number, name, utility_type, unit, scope, room_id,
                    tariff_id, max_daily_usage, vacant_threshold
             FROM utility_meters
             WHERE id = $1
             FOR UPDATE",
        )
        .bind(meter_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        row.map(|r| {
            Ok(LockedMeter {
                id: r.try_get("id")?,
                meter_number: r.try_get("meter_number")?,
                name: r.try_get("name")?,
                utility_type: r.try_get("utility_type")?,
                unit: r.try_get("unit")?,
                scope: r.try_get("scope")?,
                room_id: r.try_get("room_id")?,
                tariff_id: r.try_get("tariff_id")?,
                max_daily_usage: get_opt_decimal(&r, "max_daily_usage"),
                vacant_threshold: get_opt_decimal(&r, "vacant_threshold"),
            })
        })
        .transpose()
    }

    pub async fn find_reading_by_idempotency_tx(
        tx: &mut DbTransaction<'_>,
        meter_id: i64,
        key: &str,
    ) -> Result<Option<UtilityMeterReading>, ApiError> {
        let row = sqlx::query(concat!(
            reading_select!(),
            " WHERE umr.meter_id = $1 AND umr.idempotency_key = $2"
        ))
        .bind(meter_id)
        .bind(key)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        row.as_ref().map(reading_from_row).transpose()
    }

    pub async fn latest_prior_reading_tx(
        tx: &mut DbTransaction<'_>,
        meter_id: i64,
        reading_at: DateTime<Utc>,
    ) -> Result<Option<PriorReading>, ApiError> {
        let row = sqlx::query(
            "SELECT reading_value, reading_at
             FROM utility_meter_readings
             WHERE meter_id = $1 AND reading_at <= $2
             ORDER BY reading_at DESC, id DESC
             LIMIT 1",
        )
        .bind(meter_id)
        .bind(reading_at)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        row.map(|r| {
            Ok(PriorReading {
                reading_value: get_decimal(&r, "reading_value"),
                reading_at: r.try_get("reading_at")?,
            })
        })
        .transpose()
    }

    pub async fn last_n_positive_consumptions_tx(
        tx: &mut DbTransaction<'_>,
        meter_id: i64,
        reading_at: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<Decimal>, ApiError> {
        let rows = sqlx::query(
            "SELECT consumption
             FROM utility_meter_readings
             WHERE meter_id = $1
               AND reading_at <= $2
               AND consumption IS NOT NULL
               AND consumption > 0
             ORDER BY reading_at DESC, id DESC
             LIMIT $3",
        )
        .bind(meter_id)
        .bind(reading_at)
        .bind(limit)
        .fetch_all(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        Ok(rows.iter().map(|r| get_decimal(r, "consumption")).collect())
    }

    pub async fn room_has_active_stay_on_tx(
        tx: &mut DbTransaction<'_>,
        room_id: i64,
        reading_at: DateTime<Utc>,
    ) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (
                SELECT 1
                FROM bookings b
                WHERE b.room_id = $1
                  AND b.status IN ('checked_in', 'auto_checked_in', 'late_checkout')
                  AND b.check_in_date <= ($2 AT TIME ZONE current_setting('TimeZone'))::date
                  AND b.check_out_date >= ($2 AT TIME ZONE current_setting('TimeZone'))::date
            )",
        )
        .bind(room_id)
        .bind(reading_at)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn insert_reading_tx(
        tx: &mut DbTransaction<'_>,
        p: InsertReadingParams<'_>,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO utility_meter_readings (
                meter_id, reading_at, reading_value, previous_reading,
                consumption, estimated_cost, is_anomaly, anomaly_reason,
                photo_url, notes, recorded_by, idempotency_key
            ) VALUES (
                $1, $2, $3, $4,
                $5, $6, $7, $8,
                $9, $10, $11, $12
            ) RETURNING id",
        )
        .bind(p.meter_id)
        .bind(p.reading_at)
        .bind(decimal_to_db(p.reading_value))
        .bind(opt_decimal_to_db(p.previous_reading))
        .bind(opt_decimal_to_db(p.consumption))
        .bind(opt_decimal_to_db(p.estimated_cost))
        .bind(p.is_anomaly)
        .bind(p.anomaly_reason)
        .bind(p.photo_url)
        .bind(p.notes)
        .bind(p.recorded_by)
        .bind(p.idempotency_key)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn find_reading_by_id(
        pool: &DbPool,
        id: i64,
    ) -> Result<Option<UtilityMeterReading>, ApiError> {
        let row = sqlx::query(concat!(reading_select!(), " WHERE umr.id = $1"))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        row.as_ref().map(reading_from_row).transpose()
    }

    pub async fn find_reading_by_id_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
    ) -> Result<Option<UtilityMeterReading>, ApiError> {
        let row = sqlx::query(concat!(reading_select!(), " WHERE umr.id = $1"))
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        row.as_ref().map(reading_from_row).transpose()
    }

    pub async fn list_readings(
        pool: &DbPool,
        query: &ReadingListQuery,
    ) -> Result<Vec<UtilityMeterReading>, ApiError> {
        let limit = query.limit.unwrap_or(200).clamp(1, 500);
        let rows = sqlx::query(concat!(
            reading_select!(),
            " WHERE ($1::bigint IS NULL OR umr.meter_id = $1)
                AND ($2::text IS NULL OR m.utility_type = $2)
                AND ($3::boolean IS NOT TRUE OR umr.is_anomaly = true)
                AND ($4::boolean IS NOT TRUE OR (umr.is_anomaly = true AND umr.anomaly_acknowledged_at IS NULL))
                AND ($5::date IS NULL OR (umr.reading_at AT TIME ZONE current_setting('TimeZone'))::date >= $5)
                AND ($6::date IS NULL OR (umr.reading_at AT TIME ZONE current_setting('TimeZone'))::date <= $6)
              ORDER BY umr.reading_at DESC, umr.id DESC
              LIMIT $7"
        ))
        .bind(query.meter_id)
        .bind(query.utility_type.as_deref())
        .bind(query.anomalies_only)
        .bind(query.unacknowledged_only)
        .bind(query.from)
        .bind(query.to)
        .bind(limit)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        rows.iter().map(reading_from_row).collect()
    }

    pub async fn acknowledge_reading_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        actor_id: i64,
        notes: Option<&str>,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE utility_meter_readings
             SET anomaly_acknowledged_by = COALESCE(anomaly_acknowledged_by, $2),
                 anomaly_acknowledged_at = COALESCE(anomaly_acknowledged_at, CURRENT_TIMESTAMP),
                 notes = CASE
                     WHEN $3::text IS NOT NULL THEN $3
                     ELSE notes
                 END,
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(actor_id)
        .bind(notes)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Bills & Overdue Sweep
    // -----------------------------------------------------------------------

    pub async fn list_bills(
        pool: &DbPool,
        query: &BillListQuery,
    ) -> Result<Vec<UtilityBill>, ApiError> {
        let search_pattern = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", Sanitizer::escape_like_pattern(s)));

        let rows = sqlx::query(concat!(
            bill_select!(),
            " WHERE ($1::text IS NULL OR b.utility_type = $1)
                AND ($2::text IS NULL OR b.status = $2)
                AND ($3::date IS NULL OR b.period_end >= $3)
                AND ($4::date IS NULL OR b.period_start <= $4)
                AND ($5::text IS NULL OR b.bill_code ILIKE $5 ESCAPE '\\'
                     OR b.provider_name ILIKE $5 ESCAPE '\\'
                     OR COALESCE(b.invoice_number, '') ILIKE $5 ESCAPE '\\')
              GROUP BY b.id
              ORDER BY b.due_date DESC, b.id DESC"
        ))
        .bind(query.utility_type.as_deref())
        .bind(query.status.as_deref())
        .bind(query.from)
        .bind(query.to)
        .bind(search_pattern.as_deref())
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        rows.iter().map(bill_from_row).collect()
    }

    pub async fn find_bill_by_id(pool: &DbPool, id: i64) -> Result<Option<UtilityBill>, ApiError> {
        let row = sqlx::query(concat!(bill_select!(), " WHERE b.id = $1 GROUP BY b.id"))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        row.as_ref().map(bill_from_row).transpose()
    }

    pub async fn lock_bill_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
    ) -> Result<Option<UtilityBill>, ApiError> {
        let row = sqlx::query(
            "SELECT id, bill_code, utility_type, provider_name, invoice_number,
                    period_start, period_end, billed_consumption, unit,
                    subtotal_amount, tax_amount, total_amount, currency,
                    due_date, status, paid_at, payment_reference, notes,
                    created_by, updated_by, approved_by, created_at, updated_at
             FROM utility_bills
             WHERE id = $1
             FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        let Some(row) = row else {
            return Ok(None);
        };

        let meter_ids = sqlx::query_scalar::<_, i64>(
            "SELECT meter_id FROM utility_bill_meters WHERE bill_id = $1 ORDER BY meter_id",
        )
        .bind(id)
        .fetch_all(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        Ok(Some(UtilityBill {
            id: row.try_get("id")?,
            bill_code: row.try_get("bill_code")?,
            utility_type: row.try_get("utility_type")?,
            provider_name: row.try_get("provider_name")?,
            invoice_number: row.try_get("invoice_number")?,
            period_start: row.try_get("period_start")?,
            period_end: row.try_get("period_end")?,
            billed_consumption: get_opt_decimal(&row, "billed_consumption"),
            unit: row.try_get("unit")?,
            subtotal_amount: get_decimal(&row, "subtotal_amount"),
            tax_amount: get_decimal(&row, "tax_amount"),
            total_amount: get_decimal(&row, "total_amount"),
            currency: row.try_get("currency")?,
            due_date: row.try_get("due_date")?,
            status: row.try_get("status")?,
            paid_at: row.try_get("paid_at")?,
            payment_reference: row.try_get("payment_reference")?,
            notes: row.try_get("notes")?,
            meter_ids,
            created_by: row.try_get("created_by")?,
            updated_by: row.try_get("updated_by")?,
            approved_by: row.try_get("approved_by")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        }))
    }

    pub async fn bill_code_exists(pool: &DbPool, bill_code: &str) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM utility_bills WHERE bill_code = $1)",
        )
        .bind(bill_code)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn count_existing_meters_tx(
        tx: &mut DbTransaction<'_>,
        meter_ids: &[i64],
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(DISTINCT id) FROM utility_meters WHERE id = ANY($1)",
        )
        .bind(meter_ids)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn insert_bill_tx(
        tx: &mut DbTransaction<'_>,
        p: InsertBillParams<'_>,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO utility_bills (
                bill_code, utility_type, provider_name, invoice_number,
                period_start, period_end, billed_consumption, unit,
                subtotal_amount, tax_amount, total_amount, currency,
                due_date, status, notes, created_by, updated_by
            ) VALUES (
                $1, $2, $3, $4,
                $5, $6, $7, $8,
                $9, $10, $11, COALESCE($12, public.hotel_currency()),
                $13, 'pending', $14, $15, $15
            ) RETURNING id",
        )
        .bind(p.bill_code)
        .bind(p.utility_type)
        .bind(p.provider_name)
        .bind(p.invoice_number)
        .bind(p.period_start)
        .bind(p.period_end)
        .bind(opt_decimal_to_db(p.billed_consumption))
        .bind(p.unit)
        .bind(decimal_to_db(p.subtotal_amount))
        .bind(decimal_to_db(p.tax_amount))
        .bind(decimal_to_db(p.total_amount))
        .bind(p.currency)
        .bind(p.due_date)
        .bind(p.notes)
        .bind(p.actor_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn replace_bill_meters_tx(
        tx: &mut DbTransaction<'_>,
        bill_id: i64,
        meter_ids: &[i64],
    ) -> Result<(), ApiError> {
        sqlx::query("DELETE FROM utility_bill_meters WHERE bill_id = $1")
            .bind(bill_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;

        if !meter_ids.is_empty() {
            sqlx::query(
                "INSERT INTO utility_bill_meters (bill_id, meter_id)
                 SELECT $1, m_id
                 FROM UNNEST($2::bigint[]) AS m_id
                 ON CONFLICT (bill_id, meter_id) DO NOTHING",
            )
            .bind(bill_id)
            .bind(meter_ids)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        }
        Ok(())
    }

    pub async fn update_bill_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        p: UpdateBillParams<'_>,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE utility_bills
             SET utility_type = $2, provider_name = $3, invoice_number = $4,
                 period_start = $5, period_end = $6, billed_consumption = $7,
                 unit = $8, subtotal_amount = $9, tax_amount = $10,
                 total_amount = $11, currency = $12, due_date = $13,
                 status = $14, notes = $15, updated_by = $16,
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(p.utility_type)
        .bind(p.provider_name)
        .bind(p.invoice_number)
        .bind(p.period_start)
        .bind(p.period_end)
        .bind(opt_decimal_to_db(p.billed_consumption))
        .bind(p.unit)
        .bind(decimal_to_db(p.subtotal_amount))
        .bind(decimal_to_db(p.tax_amount))
        .bind(decimal_to_db(p.total_amount))
        .bind(p.currency)
        .bind(p.due_date)
        .bind(p.status)
        .bind(p.notes)
        .bind(p.actor_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn approve_bill_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        actor_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE utility_bills
             SET status = 'approved',
                 approved_by = $2,
                 updated_by = $2,
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(actor_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn pay_bill_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        actor_id: i64,
        paid_at: Option<DateTime<Utc>>,
        payment_reference: Option<&str>,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE utility_bills
             SET status = 'paid',
                 paid_at = COALESCE($2, CURRENT_TIMESTAMP),
                 payment_reference = COALESCE($3, payment_reference),
                 updated_by = $4,
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(paid_at)
        .bind(payment_reference)
        .bind(actor_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_bill_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let res = sqlx::query("DELETE FROM utility_bills WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn utilities_tables_present(pool: &DbPool) -> bool {
        sqlx::query_scalar::<_, bool>(
            "SELECT to_regclass('public.utility_bills') IS NOT NULL
                AND to_regclass('public.staff_notifications') IS NOT NULL",
        )
        .fetch_one(pool)
        .await
        .unwrap_or(false)
    }

    pub async fn sweep_overdue_bills_tx(
        tx: &mut DbTransaction<'_>,
    ) -> Result<Vec<OverdueBillRow>, ApiError> {
        let rows = sqlx::query(
            "UPDATE utility_bills
             SET status = 'overdue',
                 updated_at = CURRENT_TIMESTAMP
             WHERE status IN ('pending', 'approved')
               AND due_date < CURRENT_DATE
             RETURNING id, bill_code, utility_type, provider_name, total_amount, currency, due_date",
        )
        .fetch_all(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        rows.iter()
            .map(|r| {
                Ok(OverdueBillRow {
                    id: r.try_get("id")?,
                    bill_code: r.try_get("bill_code")?,
                    utility_type: r.try_get("utility_type")?,
                    provider_name: r.try_get("provider_name")?,
                    total_amount: get_decimal(r, "total_amount"),
                    currency: r.try_get("currency")?,
                    due_date: r.try_get("due_date")?,
                })
            })
            .collect()
    }

    // -----------------------------------------------------------------------
    // Analytics & CPOR
    // -----------------------------------------------------------------------

    pub async fn fetch_analytics_summary_counts(
        pool: &DbPool,
    ) -> Result<AnalyticsSummaryCounts, ApiError> {
        let row = sqlx::query(
            "SELECT
                (SELECT COUNT(*) FROM utility_meters WHERE is_active = true) AS active_meters,
                (SELECT COUNT(*) FROM utility_meter_readings
                 WHERE is_anomaly = true AND anomaly_acknowledged_at IS NULL) AS unacknowledged_anomalies,
                (SELECT COUNT(*) FROM utility_bills WHERE status = 'overdue') AS overdue_bills_count,
                COALESCE((SELECT SUM(total_amount) FROM utility_bills WHERE status = 'overdue'), 0) AS overdue_bills_total",
        )
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        Ok(AnalyticsSummaryCounts {
            active_meters: row.try_get("active_meters")?,
            unacknowledged_anomalies: row.try_get("unacknowledged_anomalies")?,
            overdue_bills_count: row.try_get("overdue_bills_count")?,
            overdue_bills_total: get_decimal(&row, "overdue_bills_total"),
        })
    }

    pub async fn fetch_monthly_occupied_nights(
        pool: &DbPool,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<Vec<(String, i64)>, ApiError> {
        let rows = sqlx::query(
            "SELECT TO_CHAR(gs::date, 'YYYY-MM') AS month,
                    COUNT(*) AS occupied_nights
             FROM bookings b
             CROSS JOIN LATERAL generate_series(
                 GREATEST(b.check_in_date, $1::date),
                 LEAST(GREATEST(b.check_out_date - 1, b.check_in_date), $2::date),
                 interval '1 day'
             ) AS gs
             WHERE b.status IN ('checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed')
               AND b.check_in_date <= $2::date
               AND b.check_out_date >= $1::date
               AND gs::date BETWEEN $1::date AND $2::date
             GROUP BY 1
             ORDER BY 1 ASC",
        )
        .bind(start_date)
        .bind(end_date)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        rows.iter()
            .map(|r| Ok((r.try_get("month")?, r.try_get("occupied_nights")?)))
            .collect()
    }

    pub async fn fetch_monthly_bill_metrics(
        pool: &DbPool,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<Vec<MonthlyBillMetricRow>, ApiError> {
        let rows = sqlx::query(
            "SELECT TO_CHAR(date_trunc('month', period_end), 'YYYY-MM') AS month,
                    utility_type,
                    MAX(unit) AS unit,
                    COALESCE(SUM(COALESCE(billed_consumption, 0)), 0) AS billed_consumption,
                    COALESCE(SUM(total_amount), 0) AS billed_cost
             FROM utility_bills
             WHERE status <> 'cancelled'
               AND period_end >= $1::date
               AND period_end <= $2::date
             GROUP BY 1, 2
             ORDER BY 1 ASC, 2 ASC",
        )
        .bind(start_date)
        .bind(end_date)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        rows.iter()
            .map(|r| {
                Ok(MonthlyBillMetricRow {
                    month: r.try_get("month")?,
                    utility_type: r.try_get("utility_type")?,
                    unit: r.try_get("unit")?,
                    billed_consumption: get_decimal(r, "billed_consumption"),
                    billed_cost: get_decimal(r, "billed_cost"),
                })
            })
            .collect()
    }

    pub async fn fetch_monthly_reading_metrics(
        pool: &DbPool,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<Vec<MonthlyReadingMetricRow>, ApiError> {
        let rows = sqlx::query(
            "SELECT TO_CHAR(date_trunc('month', umr.reading_at AT TIME ZONE current_setting('TimeZone')), 'YYYY-MM') AS month,
                    m.utility_type,
                    m.unit,
                    COALESCE(SUM(GREATEST(COALESCE(umr.consumption, 0), 0)), 0) AS reading_consumption,
                    COALESCE(SUM(GREATEST(COALESCE(umr.estimated_cost, 0), 0)), 0) AS estimated_cost
             FROM utility_meter_readings umr
             JOIN utility_meters m ON m.id = umr.meter_id
             WHERE (umr.reading_at AT TIME ZONE current_setting('TimeZone'))::date >= $1::date
               AND (umr.reading_at AT TIME ZONE current_setting('TimeZone'))::date <= $2::date
             GROUP BY 1, 2, 3
             ORDER BY 1 ASC, 2 ASC, 3 ASC",
        )
        .bind(start_date)
        .bind(end_date)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        rows.iter()
            .map(|r| {
                Ok(MonthlyReadingMetricRow {
                    month: r.try_get("month")?,
                    utility_type: r.try_get("utility_type")?,
                    unit: r.try_get("unit")?,
                    reading_consumption: get_decimal(r, "reading_consumption"),
                    estimated_cost: get_decimal(r, "estimated_cost"),
                })
            })
            .collect()
    }
}
