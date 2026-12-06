//! Maintenance ticket workflows

use super::repository::{self, NewMaintenanceTicket};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::models::{
    CreateMaintenanceTicketRequest, ListMaintenanceTicketsQuery, MaintenanceTicket,
    MaintenanceTicketListResponse, MaintenanceTicketPatch, UpdateMaintenanceTicketRequest,
};
use crate::modules::housekeeping::repository as housekeeping_repo;
use crate::services::audit::AuditLog;
use crate::utils::pagination::normalize_pagination;
use crate::utils::sanitization::Sanitizer;

const VALID_PRIORITIES: &[&str] = &["low", "medium", "high", "critical"];
const VALID_STATUSES: &[&str] = &["open", "in_progress", "on_hold", "resolved", "closed"];
const VALID_CATEGORIES: &[&str] = &[
    "electrical",
    "plumbing",
    "hvac",
    "furniture",
    "appliance",
    "structural",
    "other",
];

fn validate_priority(priority: &str) -> Result<(), ApiError> {
    if VALID_PRIORITIES.contains(&priority) {
        Ok(())
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid priority. Must be one of: {:?}",
            VALID_PRIORITIES
        )))
    }
}

fn validate_status(status: &str) -> Result<(), ApiError> {
    if VALID_STATUSES.contains(&status) {
        Ok(())
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid status. Must be one of: {:?}",
            VALID_STATUSES
        )))
    }
}

fn validate_category(category: &str) -> Result<(), ApiError> {
    if VALID_CATEGORIES.contains(&category) {
        Ok(())
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid category. Must be one of: {:?}",
            VALID_CATEGORIES
        )))
    }
}

fn validate_status_transition(current: &str, next: &str) -> Result<(), ApiError> {
    if current == next {
        return Ok(());
    }

    let valid = matches!(
        (current, next),
        ("open", "in_progress")
            | ("open", "on_hold")
            | ("open", "closed")
            | ("in_progress", "on_hold")
            | ("in_progress", "resolved")
            | ("in_progress", "closed")
            | ("on_hold", "in_progress")
            | ("on_hold", "closed")
            | ("resolved", "closed")
            | ("resolved", "in_progress")
    );

    if valid {
        Ok(())
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid maintenance ticket status transition from {} to {}",
            current, next
        )))
    }
}

fn sanitize_optional_notes(value: Option<String>) -> Option<String> {
    value
        .map(|notes| Sanitizer::sanitize_notes(&notes).trim().to_string())
        .filter(|notes| !notes.is_empty())
}

pub async fn list_tickets(
    pool: &DbPool,
    params: ListMaintenanceTicketsQuery,
) -> Result<MaintenanceTicketListResponse, ApiError> {
    if let Some(status) = params.status.as_deref() {
        validate_status(status)?;
    }
    if let Some(category) = params.category.as_deref() {
        validate_category(category)?;
    }
    if let Some(priority) = params.priority.as_deref() {
        validate_priority(priority)?;
    }

    let pagination = normalize_pagination(params.page, params.page_size, 50, 200);
    let (total, items) = repository::list_tickets(
        pool,
        repository::MaintenanceTicketFilters {
            status: params.status.as_deref(),
            room_id: params.room_id,
            assigned_to: params.assigned_to,
            category: params.category.as_deref(),
            priority: params.priority.as_deref(),
            page_size: pagination.page_size,
            offset: pagination.offset,
        },
    )
    .await?;

    Ok(MaintenanceTicketListResponse {
        items,
        total,
        page: pagination.page,
        page_size: pagination.page_size,
    })
}

pub async fn get_ticket(pool: &DbPool, ticket_id: i64) -> Result<MaintenanceTicket, ApiError> {
    repository::find_ticket(pool, ticket_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Maintenance ticket not found".to_string()))
}

fn validate_ticket_images(
    images: Option<serde_json::Value>,
) -> Result<Option<serde_json::Value>, ApiError> {
    let Some(value) = images else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(value));
    }
    let items = value.as_array().ok_or_else(|| {
        ApiError::BadRequest("Ticket images must be an array of image URLs".to_string())
    })?;
    if items.len() > 20 {
        return Err(ApiError::BadRequest(
            "A maintenance ticket may reference at most 20 images".to_string(),
        ));
    }
    let mut normalized = Vec::with_capacity(items.len());
    for item in items {
        let raw = item.as_str().ok_or_else(|| {
            ApiError::BadRequest("Each ticket image must be a URL string".to_string())
        })?;
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.len() > 512
            || trimmed.chars().any(char::is_control)
            || trimmed.contains('\\')
        {
            return Err(ApiError::BadRequest(
                "Ticket image URL contains invalid characters or length".to_string(),
            ));
        }
        let is_valid_upload =
            trimmed.starts_with("/uploads/") && !trimmed.split('/').any(|seg| seg == "..");
        let is_valid_https = reqwest::Url::parse(trimmed).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str().is_some_and(|h| !h.is_empty())
                && url.username().is_empty()
                && url.password().is_none()
        });
        if !is_valid_upload && !is_valid_https {
            return Err(ApiError::BadRequest(
                "Ticket images must use /uploads/ paths or HTTPS URLs without credentials"
                    .to_string(),
            ));
        }
        normalized.push(serde_json::Value::String(trimmed.to_string()));
    }
    Ok(Some(serde_json::Value::Array(normalized)))
}

pub async fn create_ticket(
    pool: &DbPool,
    user_id: i64,
    input: CreateMaintenanceTicketRequest,
) -> Result<MaintenanceTicket, ApiError> {
    create_ticket_with_idempotency(pool, user_id, input, None).await
}

pub async fn create_ticket_with_idempotency(
    pool: &DbPool,
    user_id: i64,
    input: CreateMaintenanceTicketRequest,
    idempotency_key: Option<&str>,
) -> Result<MaintenanceTicket, ApiError> {
    let normalized_key = idempotency_key
        .map(str::trim)
        .filter(|value| !value.is_empty());

    if let Some(key) = normalized_key
        && key.len() > 128
    {
        return Err(ApiError::BadRequest(
            "Idempotency-Key must not exceed 128 characters".to_string(),
        ));
    }

    if let Some(key) = normalized_key
        && let Some(existing) =
            repository::find_ticket_by_idempotency_key(pool, user_id, key).await?
    {
        return Ok(existing);
    }

    if let Some(room_id) = input.room_id
        && !housekeeping_repo::room_exists(pool, room_id).await?
    {
        return Err(ApiError::BadRequest("Room does not exist".to_string()));
    }

    let category = input.category.unwrap_or_else(|| "other".to_string());
    validate_category(&category)?;
    let priority = input.priority.unwrap_or_else(|| "medium".to_string());
    validate_priority(&priority)?;
    let images = validate_ticket_images(input.images)?;

    let title = Sanitizer::sanitize_text(&input.title).trim().to_string();
    if title.is_empty() {
        return Err(ApiError::BadRequest("Title is required".to_string()));
    }
    let description = sanitize_optional_notes(input.description);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('maintenance_ticket_number'))")
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if let Some(key) = normalized_key
        && let Some(existing) =
            repository::find_ticket_by_idempotency_key_tx(&mut tx, user_id, key).await?
    {
        tx.rollback()
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;
        return Ok(existing);
    }

    let ticket_number = repository::next_ticket_number(&mut *tx).await?;

    let inserted = repository::insert_ticket_tx(
        &mut tx,
        NewMaintenanceTicket {
            room_id: input.room_id,
            ticket_number: &ticket_number,
            title: &title,
            description: description.as_deref(),
            category: &category,
            priority: &priority,
            assigned_to: input.assigned_to,
            reported_by: Some(user_id),
            estimated_cost: input.estimated_cost,
            estimated_hours: input.estimated_hours,
            scheduled_date: input.scheduled_date,
            images,
            idempotency_key: normalized_key,
        },
    )
    .await;

    let ticket = match inserted {
        Ok(ticket) => ticket,
        Err(ApiError::Conflict(_)) if normalized_key.is_some() => {
            let _ = tx.rollback().await;
            if let Some(key) = normalized_key
                && let Some(existing) =
                    repository::find_ticket_by_idempotency_key(pool, user_id, key).await?
            {
                return Ok(existing);
            }
            return Err(ApiError::Conflict(
                "Duplicate maintenance ticket idempotency key".to_string(),
            ));
        }
        Err(error) => return Err(error),
    };

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "maintenance_ticket_created",
            resource_type: "maintenance",
            resource_id: Some(ticket.id),
            details: Some(serde_json::json!({
                "room_id": ticket.room_id,
                "category": ticket.category,
                "priority": ticket.priority,
                "ticket_number": ticket.ticket_number
            })),
            ..Default::default()
        },
    )
    .await;

    if matches!(ticket.priority.as_str(), "critical" | "high") {
        let is_critical = ticket.priority == "critical";
        let room_label = ticket
            .room_number
            .as_deref()
            .map(|r| format!(" (Room {r})"))
            .unwrap_or_default();
        crate::modules::system::notifications::notify_staff(
            pool,
            crate::modules::system::notifications::StaffNotificationDraft {
                audience_permission: "maintenance:read",
                kind: if is_critical {
                    "maintenance_critical"
                } else {
                    "maintenance_high"
                },
                subject: Some(&ticket.ticket_number),
                title: if is_critical {
                    "Critical maintenance ticket"
                } else {
                    "High-priority maintenance ticket"
                },
                body: Some(&format!(
                    "{}: {}{room_label}.",
                    ticket.ticket_number, ticket.title
                )),
            },
        )
        .await;
    }
    crate::modules::system::notifications::publish_domain_changed(pool, "maintenance");

    Ok(ticket)
}

pub async fn update_ticket(
    pool: &DbPool,
    user_id: i64,
    ticket_id: i64,
    input: UpdateMaintenanceTicketRequest,
) -> Result<MaintenanceTicket, ApiError> {
    if let Some(category) = input.category.as_deref() {
        validate_category(category)?;
    }
    if let Some(priority) = input.priority.as_deref() {
        validate_priority(priority)?;
    }
    if let Some(status) = input.status.as_deref() {
        validate_status(status)?;
    }

    let title = match input.title {
        Some(title) => {
            let sanitized = Sanitizer::sanitize_text(&title).trim().to_string();
            if sanitized.is_empty() {
                return Err(ApiError::BadRequest("Title cannot be empty".to_string()));
            }
            Some(sanitized)
        }
        None => None,
    };
    let description = sanitize_optional_notes(input.description);
    let resolution_notes = sanitize_optional_notes(input.resolution_notes);
    let images = validate_ticket_images(input.images)?;

    let patch = MaintenanceTicketPatch {
        title,
        description,
        category: input.category,
        priority: input.priority,
        status: input.status,
        assigned_to: input.assigned_to,
        estimated_cost: input.estimated_cost,
        actual_cost: input.actual_cost,
        estimated_hours: input.estimated_hours,
        actual_hours: input.actual_hours,
        scheduled_date: input.scheduled_date,
        resolution_notes,
        images,
        clear_assignee: input.clear_assignee.unwrap_or(false),
    };

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let existing = repository::find_ticket_for_update_tx(&mut tx, ticket_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Maintenance ticket not found".to_string()))?;

    if let Some(status) = patch.status.as_deref() {
        validate_status_transition(&existing.status, status)?;
    }

    let ticket = repository::patch_ticket_tx(&mut tx, ticket_id, &patch).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "maintenance_ticket_updated",
            resource_type: "maintenance",
            resource_id: Some(ticket_id),
            details: Some(serde_json::json!({
                "previous_status": existing.status,
                "status": ticket.status
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let priority_escalated = existing.priority != ticket.priority
        && matches!(ticket.priority.as_str(), "critical" | "high");
    if priority_escalated {
        let is_critical = ticket.priority == "critical";
        let room_label = ticket
            .room_number
            .as_deref()
            .map(|r| format!(" (Room {r})"))
            .unwrap_or_default();
        crate::modules::system::notifications::notify_staff(
            pool,
            crate::modules::system::notifications::StaffNotificationDraft {
                audience_permission: "maintenance:read",
                kind: if is_critical {
                    "maintenance_critical"
                } else {
                    "maintenance_high"
                },
                subject: Some(&ticket.ticket_number),
                title: if is_critical {
                    "Critical maintenance ticket"
                } else {
                    "High-priority maintenance ticket"
                },
                body: Some(&format!(
                    "{}: {}{room_label}.",
                    ticket.ticket_number, ticket.title
                )),
            },
        )
        .await;
    } else if matches!(ticket.status.as_str(), "resolved" | "closed")
        && existing.status != ticket.status
    {
        crate::modules::system::notifications::publish_notifications_changed(pool);
    }
    crate::modules::system::notifications::publish_domain_changed(pool, "maintenance");

    Ok(ticket)
}
