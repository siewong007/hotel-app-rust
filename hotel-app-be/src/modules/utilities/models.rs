use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------------------------------------------------------------------------
// Tariffs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct UtilityTariff {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub utility_type: String,
    pub unit: String,
    pub rate_per_unit: Decimal,
    pub fixed_monthly_charge: Decimal,
    pub tax_rate: Decimal,
    pub currency: String,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    pub tier_config_json: Value,
    pub is_active: bool,
    pub notes: Option<String>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TariffListQuery {
    pub utility_type: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTariffRequest {
    pub code: String,
    pub name: String,
    pub utility_type: String,
    pub unit: String,
    pub rate_per_unit: Decimal,
    pub fixed_monthly_charge: Option<Decimal>,
    pub tax_rate: Option<Decimal>,
    pub currency: Option<String>,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    pub tier_config_json: Option<Value>,
    pub is_active: Option<bool>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateTariffRequest {
    pub code: Option<String>,
    pub name: Option<String>,
    pub utility_type: Option<String>,
    pub unit: Option<String>,
    pub rate_per_unit: Option<Decimal>,
    pub fixed_monthly_charge: Option<Decimal>,
    pub tax_rate: Option<Decimal>,
    pub currency: Option<String>,
    pub effective_from: Option<NaiveDate>,
    pub effective_to: Option<Option<NaiveDate>>,
    pub tier_config_json: Option<Value>,
    pub is_active: Option<bool>,
    pub notes: Option<Option<String>>,
}

// ---------------------------------------------------------------------------
// Meters
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct UtilityMeter {
    pub id: i64,
    pub meter_number: String,
    pub name: String,
    pub utility_type: String,
    pub unit: String,
    pub scope: String,
    pub room_id: Option<i64>,
    pub room_number: Option<String>,
    pub floor: Option<i32>,
    pub location: Option<String>,
    pub provider_name: Option<String>,
    pub provider_account: Option<String>,
    pub tariff_id: Option<i64>,
    pub tariff_name: Option<String>,
    pub tariff_code: Option<String>,
    pub max_daily_usage: Option<Decimal>,
    pub vacant_threshold: Option<Decimal>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub latest_reading_value: Option<Decimal>,
    pub latest_reading_at: Option<DateTime<Utc>>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MeterListQuery {
    pub utility_type: Option<String>,
    pub scope: Option<String>,
    pub room_id: Option<i64>,
    pub is_active: Option<bool>,
    pub search: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateMeterRequest {
    pub meter_number: String,
    pub name: String,
    pub utility_type: String,
    pub unit: String,
    pub scope: String,
    pub room_id: Option<i64>,
    pub floor: Option<i32>,
    pub location: Option<String>,
    pub provider_name: Option<String>,
    pub provider_account: Option<String>,
    pub tariff_id: Option<i64>,
    pub max_daily_usage: Option<Decimal>,
    pub vacant_threshold: Option<Decimal>,
    pub is_active: Option<bool>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateMeterRequest {
    pub meter_number: Option<String>,
    pub name: Option<String>,
    pub utility_type: Option<String>,
    pub unit: Option<String>,
    pub scope: Option<String>,
    pub room_id: Option<Option<i64>>,
    pub floor: Option<Option<i32>>,
    pub location: Option<Option<String>>,
    pub provider_name: Option<Option<String>>,
    pub provider_account: Option<Option<String>>,
    pub tariff_id: Option<Option<i64>>,
    pub max_daily_usage: Option<Option<Decimal>>,
    pub vacant_threshold: Option<Option<Decimal>>,
    pub is_active: Option<bool>,
    pub notes: Option<Option<String>>,
}

// ---------------------------------------------------------------------------
// Meter Readings & Anomalies
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct UtilityMeterReading {
    pub id: i64,
    pub meter_id: i64,
    pub meter_number: String,
    pub meter_name: String,
    pub utility_type: String,
    pub unit: String,
    pub scope: String,
    pub room_id: Option<i64>,
    pub room_number: Option<String>,
    pub reading_at: DateTime<Utc>,
    pub reading_value: Decimal,
    pub previous_reading: Option<Decimal>,
    pub consumption: Option<Decimal>,
    pub estimated_cost: Option<Decimal>,
    pub is_anomaly: bool,
    pub anomaly_reason: Option<String>,
    pub anomaly_acknowledged_by: Option<i64>,
    pub anomaly_acknowledged_at: Option<DateTime<Utc>>,
    pub photo_url: Option<String>,
    pub notes: Option<String>,
    pub recorded_by: Option<i64>,
    pub idempotency_key: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ReadingListQuery {
    pub meter_id: Option<i64>,
    pub utility_type: Option<String>,
    pub anomalies_only: Option<bool>,
    pub unacknowledged_only: Option<bool>,
    #[serde(alias = "start_date")]
    pub from: Option<NaiveDate>,
    #[serde(alias = "end_date")]
    pub to: Option<NaiveDate>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RecordReadingRequest {
    pub reading_at: Option<DateTime<Utc>>,
    pub reading_value: Decimal,
    pub photo_url: Option<String>,
    pub notes: Option<String>,
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AcknowledgeReadingRequest {
    pub notes: Option<String>,
}

// ---------------------------------------------------------------------------
// Utility Bills
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct UtilityBill {
    pub id: i64,
    pub bill_code: String,
    pub utility_type: String,
    pub provider_name: String,
    pub invoice_number: Option<String>,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub billed_consumption: Option<Decimal>,
    pub unit: Option<String>,
    pub subtotal_amount: Decimal,
    pub tax_amount: Decimal,
    pub total_amount: Decimal,
    pub currency: String,
    pub due_date: NaiveDate,
    pub status: String,
    pub paid_at: Option<DateTime<Utc>>,
    pub payment_reference: Option<String>,
    pub notes: Option<String>,
    pub meter_ids: Vec<i64>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub approved_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BillListQuery {
    pub utility_type: Option<String>,
    pub status: Option<String>,
    #[serde(alias = "start_date")]
    pub from: Option<NaiveDate>,
    #[serde(alias = "end_date")]
    pub to: Option<NaiveDate>,
    pub search: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateBillRequest {
    pub bill_code: Option<String>,
    pub utility_type: String,
    pub provider_name: String,
    pub invoice_number: Option<String>,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub billed_consumption: Option<Decimal>,
    pub unit: Option<String>,
    pub subtotal_amount: Decimal,
    pub tax_amount: Option<Decimal>,
    pub currency: Option<String>,
    pub due_date: NaiveDate,
    pub notes: Option<String>,
    pub meter_ids: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateBillRequest {
    pub utility_type: Option<String>,
    pub provider_name: Option<String>,
    pub invoice_number: Option<Option<String>>,
    pub period_start: Option<NaiveDate>,
    pub period_end: Option<NaiveDate>,
    pub billed_consumption: Option<Option<Decimal>>,
    pub unit: Option<Option<String>>,
    pub subtotal_amount: Option<Decimal>,
    pub tax_amount: Option<Decimal>,
    pub currency: Option<String>,
    pub due_date: Option<NaiveDate>,
    pub status: Option<String>,
    pub notes: Option<Option<String>>,
    pub meter_ids: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PayBillRequest {
    pub payment_reference: Option<String>,
    pub paid_at: Option<DateTime<Utc>>,
}

// ---------------------------------------------------------------------------
// Analytics & CPOR
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AnalyticsQuery {
    pub months: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UtilityMonthlyTypeMetric {
    pub utility_type: String,
    pub unit: Option<String>,
    pub consumption: Decimal,
    pub reading_consumption: Decimal,
    pub billed_consumption: Decimal,
    pub estimated_cost: Decimal,
    pub billed_cost: Decimal,
    pub total_cost: Decimal,
}

#[derive(Debug, Clone, Serialize)]
pub struct UtilityMonthlyPoint {
    pub month: String,
    pub occupied_nights: i64,
    pub total_cost: Decimal,
    pub billed_cost: Decimal,
    pub estimated_cost: Decimal,
    pub cpor: Decimal,
    pub kwh: Decimal,
    pub m3: Decimal,
    pub kwh_per_occupied_night: Decimal,
    pub m3_per_occupied_night: Decimal,
    pub by_utility_type: Vec<UtilityMonthlyTypeMetric>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UtilityTypeTotals {
    pub utility_type: String,
    pub unit: Option<String>,
    pub consumption: Decimal,
    pub billed_cost: Decimal,
    pub estimated_cost: Decimal,
    pub total_cost: Decimal,
}

#[derive(Debug, Clone, Serialize)]
pub struct UtilityAnalyticsResponse {
    pub months: i32,
    pub active_meters: i64,
    pub unacknowledged_anomalies: i64,
    pub overdue_bills_count: i64,
    pub overdue_bills_total: Decimal,
    pub total_cost: Decimal,
    pub total_occupied_nights: i64,
    pub cpor: Decimal,
    pub total_kwh: Decimal,
    pub total_m3: Decimal,
    pub kwh_per_occupied_night: Decimal,
    pub m3_per_occupied_night: Decimal,
    pub monthly_series: Vec<UtilityMonthlyPoint>,
    pub by_utility_type: Vec<UtilityTypeTotals>,
}
