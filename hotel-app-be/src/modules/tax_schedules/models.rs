//! Models for effective-dated tax schedules (`tax_rate_schedules`).

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct TaxRateSchedule {
    pub id: i64,
    pub tax_code: String,
    pub name: String,
    pub rate: Decimal,
    pub rate_type: String,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct TaxSchedulesQuery {
    pub tax_code: Option<String>,
    pub active_only: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct TaxStayPreviewQuery {
    pub check_in: NaiveDate,
    pub check_out: NaiveDate,
}

#[derive(Debug, Deserialize)]
pub struct CreateTaxScheduleInput {
    pub tax_code: String,
    pub name: String,
    pub rate: Decimal,
    pub rate_type: Option<String>,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    pub is_active: Option<bool>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTaxScheduleInput {
    pub name: Option<String>,
    pub rate: Option<Decimal>,
    pub effective_from: Option<NaiveDate>,
    pub effective_to: Option<Option<NaiveDate>>,
    pub is_active: Option<bool>,
    pub notes: Option<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxPreviewNight {
    pub date: NaiveDate,
    pub service_tax_rate: Decimal,
    pub tourism_tax: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxStayPreview {
    pub check_in: NaiveDate,
    pub check_out: NaiveDate,
    pub nights: usize,
    pub total_tourism_tax: Decimal,
    pub breakdown: Vec<TaxPreviewNight>,
}
