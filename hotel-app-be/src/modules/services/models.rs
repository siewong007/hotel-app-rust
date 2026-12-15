//! Data models and DTOs for the chargeable services catalog and booking folio add-ons.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceCatalogItem {
    pub id: i64,
    pub code: Option<String>,
    pub name: String,
    pub category: String,
    pub department_code: String,
    pub description: Option<String>,
    pub unit_price: Decimal,
    pub unit_type: Option<String>,
    pub tax_rate: Decimal,
    pub is_taxable: bool,
    pub is_active: bool,
    pub is_guest_selectable: bool,
    pub sort_order: i32,
    pub image_url: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicServiceCatalogItem {
    pub id: i64,
    pub code: Option<String>,
    pub name: String,
    pub category: String,
    pub department_code: String,
    pub description: Option<String>,
    pub unit_price: Decimal,
    pub unit_type: Option<String>,
    pub tax_rate: Decimal,
    pub is_taxable: bool,
    pub sort_order: i32,
    pub image_url: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ServiceListQuery {
    pub active_only: Option<bool>,
    pub category: Option<String>,
    pub department_code: Option<String>,
    pub guest_selectable: Option<bool>,
    pub search: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateServiceInput {
    pub code: Option<String>,
    pub name: String,
    pub category: String,
    pub department_code: Option<String>,
    pub description: Option<String>,
    pub unit_price: Decimal,
    pub unit_type: Option<String>,
    pub tax_rate: Option<Decimal>,
    pub is_taxable: Option<bool>,
    pub is_active: Option<bool>,
    pub is_guest_selectable: Option<bool>,
    pub sort_order: Option<i32>,
    pub image_url: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateServiceInput {
    pub code: Option<String>,
    pub name: Option<String>,
    pub category: Option<String>,
    pub department_code: Option<String>,
    pub description: Option<String>,
    pub unit_price: Option<Decimal>,
    pub unit_type: Option<String>,
    pub tax_rate: Option<Decimal>,
    pub is_taxable: Option<bool>,
    pub is_active: Option<bool>,
    pub is_guest_selectable: Option<bool>,
    pub sort_order: Option<i32>,
    pub image_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DeleteServiceResponse {
    pub id: i64,
    pub deleted: bool,
    pub deactivated: bool,
    pub service: Option<ServiceCatalogItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookingServiceItem {
    pub id: Uuid,
    pub booking_id: i64,
    pub service_id: i64,
    pub service_code: Option<String>,
    pub service_name: String,
    pub service_category: String,
    pub department_code: String,
    pub quantity: i32,
    pub unit_price: Decimal,
    pub tax_amount: Decimal,
    pub total_price: Decimal,
    pub folio_window: String,
    pub service_date: DateTime<Utc>,
    pub status: String,
    pub notes: Option<String>,
    pub delivered_by: Option<i64>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub voided_at: Option<DateTime<Utc>>,
    pub voided_by: Option<i64>,
    pub void_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BookingServicesTotals {
    pub guest_subtotal: Decimal,
    pub guest_tax: Decimal,
    pub company_subtotal: Decimal,
    pub company_tax: Decimal,
    pub grand_total: Decimal,
}

#[derive(Debug, Serialize)]
pub struct BookingServicesResponse {
    pub booking_id: i64,
    pub items: Vec<BookingServiceItem>,
    pub totals: BookingServicesTotals,
}

#[derive(Debug, Deserialize)]
pub struct AddBookingServiceInput {
    pub service_id: i64,
    pub quantity: Option<i32>,
    pub unit_price_override: Option<Decimal>,
    pub folio_window: Option<String>,
    pub service_date: Option<DateTime<Utc>>,
    pub status: Option<String>,
    pub notes: Option<String>,
    pub delivered_by: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateBookingServiceInput {
    pub quantity: Option<i32>,
    pub status: Option<String>,
    pub folio_window: Option<String>,
    pub service_date: Option<DateTime<Utc>>,
    pub notes: Option<String>,
    pub delivered_by: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct VoidBookingServiceInput {
    pub void_reason: String,
}
