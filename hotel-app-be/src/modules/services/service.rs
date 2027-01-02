//! Business logic for the chargeable services catalog and booking folio add-ons.

use super::models::{
    AddBookingServiceInput, BookingServiceItem, BookingServicesResponse, CreateServiceInput,
    DeleteServiceResponse, PublicServiceCatalogItem, ServiceCatalogItem, ServiceListQuery,
    UpdateBookingServiceInput, UpdateServiceInput, VoidBookingServiceInput,
};
use super::repository::{NewBookingServiceRow, NewServiceRow, ServiceRepository};
use super::validation;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::modules::system::notifications::publish_domain_changed;
use crate::services::audit::AuditLog;
use rust_decimal::Decimal;
use uuid::Uuid;

pub async fn list_services(
    pool: &DbPool,
    query: &ServiceListQuery,
) -> Result<Vec<ServiceCatalogItem>, ApiError> {
    ServiceRepository::list(pool, query).await
}

pub async fn list_public_services(
    pool: &DbPool,
) -> Result<Vec<PublicServiceCatalogItem>, ApiError> {
    ServiceRepository::list_public(pool).await
}

pub async fn get_service(pool: &DbPool, id: i64) -> Result<ServiceCatalogItem, ApiError> {
    ServiceRepository::find_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Service {id} not found")))
}

pub async fn create_service(
    pool: &DbPool,
    actor_user_id: i64,
    input: CreateServiceInput,
) -> Result<ServiceCatalogItem, ApiError> {
    let name = validation::normalize_required_text(&input.name, "name", 100)?;
    let category = validation::normalize_required_text(&input.category, "category", 50)?;
    let department_code = match input.department_code.as_deref() {
        Some(raw) => validation::normalize_required_text(raw, "department_code", 40)?,
        None => "extras".to_string(),
    };
    let code = validation::normalize_optional_text(input.code.as_deref(), "code", 40)?;
    let description =
        validation::normalize_optional_notes(input.description.as_deref(), "description", 2000)?;
    let unit_price = validation::validate_non_negative_price(input.unit_price, "unit_price")?;
    let unit_type = match input.unit_type.as_deref() {
        Some(raw) => validation::normalize_required_text(raw, "unit_type", 20)?,
        None => "item".to_string(),
    };
    let tax_rate = validation::validate_tax_rate(input.tax_rate.unwrap_or(Decimal::ZERO))?;
    let is_taxable = input.is_taxable.unwrap_or(true);
    let is_active = input.is_active.unwrap_or(true);
    let is_guest_selectable = input.is_guest_selectable.unwrap_or(false);
    let sort_order = input.sort_order.unwrap_or(0);
    let image_url =
        validation::normalize_optional_text(input.image_url.as_deref(), "image_url", 1000)?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let created = ServiceRepository::insert_tx(
        &mut tx,
        &NewServiceRow {
            code: code.as_deref(),
            name: &name,
            category: &category,
            department_code: &department_code,
            description: description.as_deref(),
            unit_price,
            unit_type: &unit_type,
            tax_rate,
            is_taxable,
            is_active,
            is_guest_selectable,
            sort_order,
            image_url: image_url.as_deref(),
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "service_catalog_created",
            resource_type: "service",
            resource_id: Some(created.id),
            details: Some(serde_json::json!({
                "name": created.name,
                "category": created.category,
                "department_code": created.department_code,
                "unit_price": created.unit_price.to_string(),
                "is_guest_selectable": created.is_guest_selectable,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    publish_domain_changed(pool, "bookings");
    Ok(created)
}

pub async fn update_service(
    pool: &DbPool,
    actor_user_id: i64,
    id: i64,
    input: UpdateServiceInput,
) -> Result<ServiceCatalogItem, ApiError> {
    let existing = get_service(pool, id).await?;

    let code = match input.code {
        Some(ref raw) => validation::normalize_optional_text(Some(raw), "code", 40)?,
        None => existing.code.clone(),
    };
    let name = match input.name.as_deref() {
        Some(raw) => validation::normalize_required_text(raw, "name", 100)?,
        None => existing.name.clone(),
    };
    let category = match input.category.as_deref() {
        Some(raw) => validation::normalize_required_text(raw, "category", 50)?,
        None => existing.category.clone(),
    };
    let department_code = match input.department_code.as_deref() {
        Some(raw) => validation::normalize_required_text(raw, "department_code", 40)?,
        None => existing.department_code.clone(),
    };
    let description = match input.description {
        Some(ref raw) => validation::normalize_optional_notes(Some(raw), "description", 2000)?,
        None => existing.description.clone(),
    };
    let unit_price = match input.unit_price {
        Some(v) => validation::validate_non_negative_price(v, "unit_price")?,
        None => existing.unit_price,
    };
    let unit_type = match input.unit_type.as_deref() {
        Some(raw) => validation::normalize_required_text(raw, "unit_type", 20)?,
        None => existing.unit_type.unwrap_or_else(|| "item".to_string()),
    };
    let tax_rate = match input.tax_rate {
        Some(v) => validation::validate_tax_rate(v)?,
        None => existing.tax_rate,
    };
    let is_taxable = input.is_taxable.unwrap_or(existing.is_taxable);
    let is_active = input.is_active.unwrap_or(existing.is_active);
    let is_guest_selectable = input
        .is_guest_selectable
        .unwrap_or(existing.is_guest_selectable);
    let sort_order = input.sort_order.unwrap_or(existing.sort_order);
    let image_url = match input.image_url {
        Some(ref raw) => validation::normalize_optional_text(Some(raw), "image_url", 1000)?,
        None => existing.image_url.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let updated = ServiceRepository::update_tx(
        &mut tx,
        id,
        &NewServiceRow {
            code: code.as_deref(),
            name: &name,
            category: &category,
            department_code: &department_code,
            description: description.as_deref(),
            unit_price,
            unit_type: &unit_type,
            tax_rate,
            is_taxable,
            is_active,
            is_guest_selectable,
            sort_order,
            image_url: image_url.as_deref(),
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "service_catalog_updated",
            resource_type: "service",
            resource_id: Some(id),
            details: Some(serde_json::json!({
                "name": updated.name,
                "unit_price": updated.unit_price.to_string(),
                "is_active": updated.is_active,
                "is_guest_selectable": updated.is_guest_selectable,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    publish_domain_changed(pool, "bookings");
    Ok(updated)
}

pub async fn delete_service(
    pool: &DbPool,
    actor_user_id: i64,
    id: i64,
) -> Result<DeleteServiceResponse, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = ServiceRepository::find_service_tx(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Service {id} not found")))?;

    let referenced = ServiceRepository::is_referenced_by_booking_services_tx(&mut tx, id).await?;
    let response = if referenced {
        let deactivated = ServiceRepository::deactivate_tx(&mut tx, id).await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "service_catalog_deactivated",
                resource_type: "service",
                resource_id: Some(id),
                details: Some(serde_json::json!({
                    "name": existing.name,
                    "reason": "referenced_by_booking_services",
                })),
                ..Default::default()
            },
        )
        .await?;
        DeleteServiceResponse {
            id,
            deleted: false,
            deactivated: true,
            service: Some(deactivated),
        }
    } else {
        ServiceRepository::delete_tx(&mut tx, id).await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "service_catalog_deleted",
                resource_type: "service",
                resource_id: Some(id),
                details: Some(serde_json::json!({ "name": existing.name })),
                ..Default::default()
            },
        )
        .await?;
        DeleteServiceResponse {
            id,
            deleted: true,
            deactivated: false,
            service: None,
        }
    };

    tx.commit().await.map_err(ApiError::from)?;
    publish_domain_changed(pool, "bookings");
    Ok(response)
}

pub async fn list_booking_services(
    pool: &DbPool,
    booking_id: i64,
) -> Result<BookingServicesResponse, ApiError> {
    let exists = ServiceRepository::find_booking_status(pool, booking_id)
        .await?
        .is_some();
    if !exists {
        return Err(ApiError::NotFound(format!(
            "Booking {booking_id} not found"
        )));
    }
    let items = ServiceRepository::list_for_booking(pool, booking_id).await?;
    let totals = validation::summarize_booking_services(&items);
    Ok(BookingServicesResponse {
        booking_id,
        items,
        totals,
    })
}

pub async fn add_booking_service(
    pool: &DbPool,
    actor_user_id: i64,
    booking_id: i64,
    input: AddBookingServiceInput,
) -> Result<BookingServiceItem, ApiError> {
    let quantity = validation::validate_quantity(input.quantity.unwrap_or(1))?;
    let folio_window =
        validation::validate_folio_window(input.folio_window.as_deref().unwrap_or("guest"))?;
    let status = validation::validate_active_status(input.status.as_deref().unwrap_or("pending"))?;
    let notes = validation::normalize_optional_notes(input.notes.as_deref(), "notes", 1000)?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let booking_status = ServiceRepository::find_booking_status_tx(&mut tx, booking_id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Booking {booking_id} not found")))?;
    if matches!(booking_status.as_str(), "voided" | "comp_void" | "no_show") {
        return Err(ApiError::Conflict(format!(
            "Cannot post service charges to a {booking_status} booking"
        )));
    }

    let catalog = ServiceRepository::find_service_tx(&mut tx, input.service_id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Service {} not found", input.service_id)))?;
    if !catalog.is_active {
        return Err(ApiError::BadRequest(format!(
            "Service '{}' is inactive and cannot be posted",
            catalog.name
        )));
    }

    let unit_price = match input.unit_price_override {
        Some(override_price) => {
            validation::validate_non_negative_price(override_price, "unit_price_override")?
        }
        None => catalog.unit_price,
    };
    let (tax_amount, total_price) =
        validation::compute_line_totals(unit_price, quantity, catalog.is_taxable, catalog.tax_rate);

    let item = ServiceRepository::insert_booking_service_tx(
        &mut tx,
        &NewBookingServiceRow {
            booking_id,
            service_id: catalog.id,
            quantity,
            unit_price,
            tax_amount,
            total_price,
            folio_window: &folio_window,
            service_date: input.service_date,
            status: &status,
            notes: notes.as_deref(),
            delivered_by: input.delivered_by,
            created_by: actor_user_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "booking_service_added",
            resource_type: "booking",
            resource_id: Some(booking_id),
            details: Some(serde_json::json!({
                "booking_service_id": item.id,
                "service_id": catalog.id,
                "service_name": catalog.name,
                "quantity": quantity,
                "unit_price": unit_price.to_string(),
                "tax_amount": tax_amount.to_string(),
                "total_price": total_price.to_string(),
                "folio_window": folio_window,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    publish_domain_changed(pool, "bookings");
    Ok(item)
}

pub async fn update_booking_service(
    pool: &DbPool,
    actor_user_id: i64,
    booking_id: i64,
    item_id: Uuid,
    input: UpdateBookingServiceInput,
) -> Result<BookingServiceItem, ApiError> {
    if input.quantity.is_none()
        && input.status.is_none()
        && input.folio_window.is_none()
        && input.service_date.is_none()
        && input.notes.is_none()
        && input.delivered_by.is_none()
    {
        return Err(ApiError::BadRequest("No fields to update".to_string()));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = ServiceRepository::find_booking_service_by_id_tx(&mut tx, booking_id, item_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Booking service item not found".to_string()))?;

    if existing.status == "void" {
        return Err(ApiError::Conflict(
            "Voided service charges cannot be modified".to_string(),
        ));
    }

    let catalog = ServiceRepository::find_service_tx(&mut tx, existing.service_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Catalog service not found".to_string()))?;

    let quantity = match input.quantity {
        Some(q) => validation::validate_quantity(q)?,
        None => existing.quantity,
    };
    let status = match input.status.as_deref() {
        Some(s) => validation::validate_active_status(s)?,
        None => existing.status.clone(),
    };
    let folio_window = match input.folio_window.as_deref() {
        Some(w) => validation::validate_folio_window(w)?,
        None => existing.folio_window.clone(),
    };
    let service_date = input.service_date.unwrap_or(existing.service_date);
    let notes = match input.notes {
        Some(ref raw) => validation::normalize_optional_notes(Some(raw), "notes", 1000)?,
        None => existing.notes.clone(),
    };
    let delivered_by = input.delivered_by.or(existing.delivered_by);

    let (tax_amount, total_price) = if quantity != existing.quantity {
        validation::compute_line_totals(
            existing.unit_price,
            quantity,
            catalog.is_taxable,
            catalog.tax_rate,
        )
    } else {
        (existing.tax_amount, existing.total_price)
    };

    let updated = ServiceRepository::update_booking_service_tx(
        &mut tx,
        booking_id,
        item_id,
        quantity,
        tax_amount,
        total_price,
        &folio_window,
        service_date,
        &status,
        notes.as_deref(),
        delivered_by,
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "booking_service_updated",
            resource_type: "booking",
            resource_id: Some(booking_id),
            details: Some(serde_json::json!({
                "booking_service_id": item_id,
                "quantity": quantity,
                "status": status,
                "folio_window": folio_window,
                "tax_amount": tax_amount.to_string(),
                "total_price": total_price.to_string(),
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    publish_domain_changed(pool, "bookings");
    Ok(updated)
}

pub async fn void_booking_service(
    pool: &DbPool,
    actor_user_id: i64,
    booking_id: i64,
    item_id: Uuid,
    input: VoidBookingServiceInput,
) -> Result<BookingServiceItem, ApiError> {
    let void_reason = validation::validate_void_reason(&input.void_reason)?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = ServiceRepository::find_booking_service_by_id_tx(&mut tx, booking_id, item_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Booking service item not found".to_string()))?;

    if existing.status == "void" {
        return Err(ApiError::Conflict(
            "Booking service item is already voided".to_string(),
        ));
    }

    let voided = ServiceRepository::void_booking_service_tx(
        &mut tx,
        booking_id,
        item_id,
        actor_user_id,
        &void_reason,
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "booking_service_voided",
            resource_type: "booking",
            resource_id: Some(booking_id),
            details: Some(serde_json::json!({
                "booking_service_id": item_id,
                "service_id": existing.service_id,
                "service_name": existing.service_name,
                "total_price": existing.total_price.to_string(),
                "void_reason": void_reason,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    publish_domain_changed(pool, "bookings");
    Ok(voided)
}
