//! Parameterized PostgreSQL queries for `services` and `booking_services`.

use super::models::{
    BookingServiceItem, PublicServiceCatalogItem, ServiceCatalogItem, ServiceListQuery,
};
use crate::core::db::{DbPool, DbRow, DbTransaction};
use crate::core::error::ApiError;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::Row;
use uuid::Uuid;

const SERVICE_COLUMNS: &str = "id, code, name, category, department_code, description, \
    unit_price, unit_type, COALESCE(tax_rate, 0) AS tax_rate, \
    COALESCE(is_taxable, true) AS is_taxable, COALESCE(is_active, true) AS is_active, \
    is_guest_selectable, sort_order, image_url, created_at, updated_at";

const BOOKING_SERVICE_SELECT: &str = "SELECT bs.id, bs.booking_id, bs.service_id, \
    s.code AS service_code, s.name AS service_name, s.category AS service_category, \
    s.department_code, bs.quantity, bs.unit_price, bs.tax_amount, bs.total_price, \
    bs.folio_window, COALESCE(bs.service_date, bs.created_at, CURRENT_TIMESTAMP) AS service_date, \
    COALESCE(bs.status, 'pending') AS status, bs.notes, bs.delivered_by, bs.created_by, \
    COALESCE(bs.created_at, CURRENT_TIMESTAMP) AS created_at, \
    bs.voided_at, bs.voided_by, bs.void_reason \
    FROM booking_services bs \
    JOIN services s ON s.id = bs.service_id";

fn row_to_service(row: &DbRow) -> Result<ServiceCatalogItem, ApiError> {
    Ok(ServiceCatalogItem {
        id: row.try_get("id").map_err(ApiError::from)?,
        code: row.try_get("code").map_err(ApiError::from)?,
        name: row.try_get("name").map_err(ApiError::from)?,
        category: row.try_get("category").map_err(ApiError::from)?,
        department_code: row.try_get("department_code").map_err(ApiError::from)?,
        description: row.try_get("description").map_err(ApiError::from)?,
        unit_price: row.try_get("unit_price").map_err(ApiError::from)?,
        unit_type: row.try_get("unit_type").map_err(ApiError::from)?,
        tax_rate: row.try_get("tax_rate").map_err(ApiError::from)?,
        is_taxable: row.try_get("is_taxable").map_err(ApiError::from)?,
        is_active: row.try_get("is_active").map_err(ApiError::from)?,
        is_guest_selectable: row.try_get("is_guest_selectable").map_err(ApiError::from)?,
        sort_order: row.try_get("sort_order").map_err(ApiError::from)?,
        image_url: row.try_get("image_url").map_err(ApiError::from)?,
        created_at: row.try_get("created_at").map_err(ApiError::from)?,
        updated_at: row.try_get("updated_at").map_err(ApiError::from)?,
    })
}

fn row_to_public_service(row: &DbRow) -> Result<PublicServiceCatalogItem, ApiError> {
    Ok(PublicServiceCatalogItem {
        id: row.try_get("id").map_err(ApiError::from)?,
        code: row.try_get("code").map_err(ApiError::from)?,
        name: row.try_get("name").map_err(ApiError::from)?,
        category: row.try_get("category").map_err(ApiError::from)?,
        department_code: row.try_get("department_code").map_err(ApiError::from)?,
        description: row.try_get("description").map_err(ApiError::from)?,
        unit_price: row.try_get("unit_price").map_err(ApiError::from)?,
        unit_type: row.try_get("unit_type").map_err(ApiError::from)?,
        tax_rate: row.try_get("tax_rate").map_err(ApiError::from)?,
        is_taxable: row.try_get("is_taxable").map_err(ApiError::from)?,
        sort_order: row.try_get("sort_order").map_err(ApiError::from)?,
        image_url: row.try_get("image_url").map_err(ApiError::from)?,
    })
}

fn row_to_booking_service(row: &DbRow) -> Result<BookingServiceItem, ApiError> {
    Ok(BookingServiceItem {
        id: row.try_get("id").map_err(ApiError::from)?,
        booking_id: row.try_get("booking_id").map_err(ApiError::from)?,
        service_id: row.try_get("service_id").map_err(ApiError::from)?,
        service_code: row.try_get("service_code").map_err(ApiError::from)?,
        service_name: row.try_get("service_name").map_err(ApiError::from)?,
        service_category: row.try_get("service_category").map_err(ApiError::from)?,
        department_code: row.try_get("department_code").map_err(ApiError::from)?,
        quantity: row.try_get("quantity").map_err(ApiError::from)?,
        unit_price: row.try_get("unit_price").map_err(ApiError::from)?,
        tax_amount: row.try_get("tax_amount").map_err(ApiError::from)?,
        total_price: row.try_get("total_price").map_err(ApiError::from)?,
        folio_window: row.try_get("folio_window").map_err(ApiError::from)?,
        service_date: row.try_get("service_date").map_err(ApiError::from)?,
        status: row.try_get("status").map_err(ApiError::from)?,
        notes: row.try_get("notes").map_err(ApiError::from)?,
        delivered_by: row.try_get("delivered_by").map_err(ApiError::from)?,
        created_by: row.try_get("created_by").map_err(ApiError::from)?,
        created_at: row.try_get("created_at").map_err(ApiError::from)?,
        voided_at: row.try_get("voided_at").map_err(ApiError::from)?,
        voided_by: row.try_get("voided_by").map_err(ApiError::from)?,
        void_reason: row.try_get("void_reason").map_err(ApiError::from)?,
    })
}

pub struct NewServiceRow<'a> {
    pub code: Option<&'a str>,
    pub name: &'a str,
    pub category: &'a str,
    pub department_code: &'a str,
    pub description: Option<&'a str>,
    pub unit_price: Decimal,
    pub unit_type: &'a str,
    pub tax_rate: Decimal,
    pub is_taxable: bool,
    pub is_active: bool,
    pub is_guest_selectable: bool,
    pub sort_order: i32,
    pub image_url: Option<&'a str>,
}

pub struct NewBookingServiceRow<'a> {
    pub booking_id: i64,
    pub service_id: i64,
    pub quantity: i32,
    pub unit_price: Decimal,
    pub tax_amount: Decimal,
    pub total_price: Decimal,
    pub folio_window: &'a str,
    pub service_date: Option<DateTime<Utc>>,
    pub status: &'a str,
    pub notes: Option<&'a str>,
    pub delivered_by: Option<i64>,
    pub created_by: i64,
}

pub struct ServiceRepository;

impl ServiceRepository {
    pub async fn list(
        pool: &DbPool,
        query: &ServiceListQuery,
    ) -> Result<Vec<ServiceCatalogItem>, ApiError> {
        let search = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_ascii_lowercase()));
        let category = query
            .category
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let department_code = query
            .department_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let sql = format!(
            "SELECT {SERVICE_COLUMNS} FROM public.services \
             WHERE ($1::boolean IS NULL OR COALESCE(is_active, true) = $1) \
               AND ($2::text IS NULL OR LOWER(category) = LOWER($2)) \
               AND ($3::text IS NULL OR LOWER(department_code) = LOWER($3)) \
               AND ($4::boolean IS NULL OR is_guest_selectable = $4) \
               AND ($5::text IS NULL OR LOWER(name) LIKE $5 OR LOWER(COALESCE(code, '')) LIKE $5) \
             ORDER BY sort_order ASC, name ASC, id ASC"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(query.active_only)
            .bind(category)
            .bind(department_code)
            .bind(query.guest_selectable)
            .bind(search.as_deref())
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        rows.iter().map(row_to_service).collect()
    }

    pub async fn list_public(pool: &DbPool) -> Result<Vec<PublicServiceCatalogItem>, ApiError> {
        let rows = sqlx::query(
            "SELECT id, code, name, category, department_code, description, \
                    unit_price, unit_type, COALESCE(tax_rate, 0) AS tax_rate, \
                    COALESCE(is_taxable, true) AS is_taxable, sort_order, image_url \
             FROM public.services \
             WHERE COALESCE(is_active, true) = true \
               AND is_guest_selectable = true \
             ORDER BY sort_order ASC, name ASC, id ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        rows.iter().map(row_to_public_service).collect()
    }

    pub async fn find_by_id(
        pool: &DbPool,
        id: i64,
    ) -> Result<Option<ServiceCatalogItem>, ApiError> {
        let sql = format!("SELECT {SERVICE_COLUMNS} FROM public.services WHERE id = $1");
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        row.as_ref().map(row_to_service).transpose()
    }

    pub async fn insert_tx(
        tx: &mut DbTransaction<'_>,
        row: &NewServiceRow<'_>,
    ) -> Result<ServiceCatalogItem, ApiError> {
        let sql = format!(
            "INSERT INTO public.services \
                (code, name, category, department_code, description, unit_price, unit_type, \
                 tax_rate, is_taxable, is_active, is_guest_selectable, sort_order, image_url) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) \
             RETURNING {SERVICE_COLUMNS}"
        );
        let inserted = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(row.code)
            .bind(row.name)
            .bind(row.category)
            .bind(row.department_code)
            .bind(row.description)
            .bind(row.unit_price)
            .bind(row.unit_type)
            .bind(row.tax_rate)
            .bind(row.is_taxable)
            .bind(row.is_active)
            .bind(row.is_guest_selectable)
            .bind(row.sort_order)
            .bind(row.image_url)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        row_to_service(&inserted)
    }

    pub async fn update_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        row: &NewServiceRow<'_>,
    ) -> Result<ServiceCatalogItem, ApiError> {
        let sql = format!(
            "UPDATE public.services \
             SET code = $2, name = $3, category = $4, department_code = $5, \
                 description = $6, unit_price = $7, unit_type = $8, tax_rate = $9, \
                 is_taxable = $10, is_active = $11, is_guest_selectable = $12, \
                 sort_order = $13, image_url = $14, updated_at = CURRENT_TIMESTAMP \
             WHERE id = $1 \
             RETURNING {SERVICE_COLUMNS}"
        );
        let updated = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .bind(row.code)
            .bind(row.name)
            .bind(row.category)
            .bind(row.department_code)
            .bind(row.description)
            .bind(row.unit_price)
            .bind(row.unit_type)
            .bind(row.tax_rate)
            .bind(row.is_taxable)
            .bind(row.is_active)
            .bind(row.is_guest_selectable)
            .bind(row.sort_order)
            .bind(row.image_url)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::NotFound(format!("Service {id} not found")))?;
        row_to_service(&updated)
    }

    pub async fn is_referenced_by_booking_services_tx(
        tx: &mut DbTransaction<'_>,
        service_id: i64,
    ) -> Result<bool, ApiError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.booking_services WHERE service_id = $1)",
        )
        .bind(service_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn deactivate_tx(
        tx: &mut DbTransaction<'_>,
        service_id: i64,
    ) -> Result<ServiceCatalogItem, ApiError> {
        let sql = format!(
            "UPDATE public.services SET is_active = false, updated_at = CURRENT_TIMESTAMP \
             WHERE id = $1 RETURNING {SERVICE_COLUMNS}"
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(service_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::NotFound(format!("Service {service_id} not found")))?;
        row_to_service(&row)
    }

    pub async fn delete_tx(tx: &mut DbTransaction<'_>, service_id: i64) -> Result<bool, ApiError> {
        let done = sqlx::query("DELETE FROM public.services WHERE id = $1")
            .bind(service_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn find_booking_status(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<Option<String>, ApiError> {
        sqlx::query_scalar("SELECT status FROM public.bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn find_booking_status_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<Option<String>, ApiError> {
        sqlx::query_scalar("SELECT status FROM public.bookings WHERE id = $1 FOR UPDATE")
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn find_service_tx(
        tx: &mut DbTransaction<'_>,
        service_id: i64,
    ) -> Result<Option<ServiceCatalogItem>, ApiError> {
        let sql = format!("SELECT {SERVICE_COLUMNS} FROM public.services WHERE id = $1");
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(service_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        row.as_ref().map(row_to_service).transpose()
    }

    pub async fn list_for_booking(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<Vec<BookingServiceItem>, ApiError> {
        let sql = format!(
            "{BOOKING_SERVICE_SELECT} WHERE bs.booking_id = $1 \
             ORDER BY COALESCE(bs.service_date, bs.created_at) ASC, bs.created_at ASC, bs.id ASC"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(booking_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        rows.iter().map(row_to_booking_service).collect()
    }

    pub async fn find_booking_service_by_id_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        item_id: Uuid,
    ) -> Result<Option<BookingServiceItem>, ApiError> {
        let sql = format!(
            "{BOOKING_SERVICE_SELECT} WHERE bs.booking_id = $1 AND bs.id = $2 FOR UPDATE OF bs"
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(booking_id)
            .bind(item_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        row.as_ref().map(row_to_booking_service).transpose()
    }

    pub async fn insert_booking_service_tx(
        tx: &mut DbTransaction<'_>,
        row: &NewBookingServiceRow<'_>,
    ) -> Result<BookingServiceItem, ApiError> {
        let inserted_id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.booking_services \
                (booking_id, service_id, quantity, unit_price, tax_amount, total_price, \
                 folio_window, service_date, status, notes, delivered_by, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, COALESCE($8, CURRENT_TIMESTAMP), $9, $10, $11, $12) \
             RETURNING id",
        )
        .bind(row.booking_id)
        .bind(row.service_id)
        .bind(row.quantity)
        .bind(row.unit_price)
        .bind(row.tax_amount)
        .bind(row.total_price)
        .bind(row.folio_window)
        .bind(row.service_date)
        .bind(row.status)
        .bind(row.notes)
        .bind(row.delivered_by)
        .bind(row.created_by)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        Self::find_booking_service_by_id_tx(tx, row.booking_id, inserted_id)
            .await?
            .ok_or_else(|| ApiError::Internal("Inserted booking service disappeared".to_string()))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_booking_service_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        item_id: Uuid,
        quantity: i32,
        tax_amount: Decimal,
        total_price: Decimal,
        folio_window: &str,
        service_date: DateTime<Utc>,
        status: &str,
        notes: Option<&str>,
        delivered_by: Option<i64>,
    ) -> Result<BookingServiceItem, ApiError> {
        sqlx::query(
            "UPDATE public.booking_services \
             SET quantity = $3, tax_amount = $4, total_price = $5, folio_window = $6, \
                 service_date = $7, status = $8, notes = $9, delivered_by = $10 \
             WHERE booking_id = $1 AND id = $2",
        )
        .bind(booking_id)
        .bind(item_id)
        .bind(quantity)
        .bind(tax_amount)
        .bind(total_price)
        .bind(folio_window)
        .bind(service_date)
        .bind(status)
        .bind(notes)
        .bind(delivered_by)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        Self::find_booking_service_by_id_tx(tx, booking_id, item_id)
            .await?
            .ok_or_else(|| ApiError::NotFound("Booking service item not found".to_string()))
    }

    pub async fn void_booking_service_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        item_id: Uuid,
        voided_by: i64,
        void_reason: &str,
    ) -> Result<BookingServiceItem, ApiError> {
        let updated = sqlx::query(
            "UPDATE public.booking_services \
             SET status = 'void', voided_at = CURRENT_TIMESTAMP, voided_by = $3, void_reason = $4 \
             WHERE booking_id = $1 AND id = $2 AND COALESCE(status, 'pending') <> 'void'",
        )
        .bind(booking_id)
        .bind(item_id)
        .bind(voided_by)
        .bind(void_reason)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        if updated.rows_affected() == 0 {
            return Err(ApiError::Conflict(
                "Booking service item is already voided or missing".to_string(),
            ));
        }

        Self::find_booking_service_by_id_tx(tx, booking_id, item_id)
            .await?
            .ok_or_else(|| ApiError::NotFound("Booking service item not found".to_string()))
    }
}
