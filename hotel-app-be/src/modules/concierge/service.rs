//! Business workflows for staff concierge operations and guest portal service requests.

use chrono::Utc;
use serde_json::json;

use super::models::{
    ConciergeSummary, CreateServiceRequestInput, CreateWakeupCallInput,
    GuestCreateServiceRequestInput, GuestPortalServiceRequestsQuery, GuestPortalWakeupCallsQuery,
    GuestServiceRequest, ListServiceRequestsQuery, ListWakeupCallsQuery,
    ServiceRequestListResponse, ServiceRequestPatch, UpdateServiceRequestInput,
    UpdateWakeupCallInput, WakeupCall, WakeupCallListResponse,
};
use super::repository::{BookingContext, ConciergeRepository};
use super::validation::{
    compute_sla_due_at, normalize_priority, normalize_request_status, normalize_request_type,
    normalize_source, normalize_wakeup_status, sanitize_optional_notes, sanitize_subject,
};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::modules::system::notifications::{
    StaffNotificationDraft, notify_staff_tx, publish_notifications_changed,
};
use crate::services::audit::AuditLog;
use crate::utils::pagination::normalize_pagination;

const ACTIVE_BOOKING_STATUSES: &[&str] = &[
    "confirmed",
    "partial_complimentary",
    "fully_complimentary",
    "checked_in",
    "auto_checked_in",
    "late_checkout",
];

async fn require_booking(pool: &DbPool, booking_id: i64) -> Result<BookingContext, ApiError> {
    ConciergeRepository::find_booking_context(pool, booking_id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Booking {booking_id} not found")))
}

async fn require_owned_booking(
    pool: &DbPool,
    booking_id: i64,
    guest_id: i64,
) -> Result<BookingContext, ApiError> {
    let ctx = require_booking(pool, booking_id).await?;
    if ctx.guest_id != guest_id {
        return Err(ApiError::Forbidden(
            "You do not have access to this booking".to_string(),
        ));
    }
    Ok(ctx)
}

fn ensure_active_guest_booking(ctx: &BookingContext) -> Result<(), ApiError> {
    if !ACTIVE_BOOKING_STATUSES.contains(&ctx.status.as_str()) {
        return Err(ApiError::Conflict(format!(
            "Booking {} is '{}' and cannot accept new concierge requests",
            ctx.booking_number, ctx.status
        )));
    }
    Ok(())
}

pub struct ConciergeService;

impl ConciergeService {
    pub async fn list_requests(
        pool: &DbPool,
        mut query: ListServiceRequestsQuery,
    ) -> Result<ServiceRequestListResponse, ApiError> {
        if let Some(status) = query.status.as_deref() {
            let trimmed = status.trim();
            query.status = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_request_status(trimmed)?)
            };
        }
        if let Some(request_type) = query.request_type.as_deref() {
            let trimmed = request_type.trim();
            query.request_type = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_request_type(trimmed)?)
            };
        }
        if let Some(priority) = query.priority.as_deref() {
            let trimmed = priority.trim();
            query.priority = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_priority(trimmed)?)
            };
        }
        if let Some(source) = query.source.as_deref() {
            let trimmed = source.trim();
            query.source = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_source(trimmed)?)
            };
        }
        let pagination = normalize_pagination(query.page, query.page_size, 50, 200);
        let (items, total) = ConciergeRepository::list_requests(pool, &query, pagination).await?;
        Ok(ServiceRequestListResponse {
            items,
            total,
            page: pagination.page,
            page_size: pagination.page_size,
        })
    }

    pub async fn create_staff_request(
        pool: &DbPool,
        actor_user_id: i64,
        input: CreateServiceRequestInput,
    ) -> Result<GuestServiceRequest, ApiError> {
        let booking = require_booking(pool, input.booking_id).await?;
        let request_type = normalize_request_type(&input.request_type)?;
        let priority = match input.priority.as_deref() {
            Some(raw) if !raw.trim().is_empty() => normalize_priority(raw)?,
            _ => "normal".to_string(),
        };
        let subject = sanitize_subject(&input.subject)?;
        let details = sanitize_optional_notes(input.details.as_deref());
        let staff_notes = sanitize_optional_notes(input.staff_notes.as_deref());
        let source = match input.source.as_deref() {
            Some(raw) if !raw.trim().is_empty() => normalize_source(raw)?,
            _ => "front_desk".to_string(),
        };
        if let Some(assigned_to) = input.assigned_to
            && !ConciergeRepository::staff_user_exists(pool, assigned_to).await?
        {
            return Err(ApiError::NotFound(format!("User {assigned_to} not found")));
        }

        let sla_due_at = compute_sla_due_at(&priority, Utc::now(), input.requested_for);

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let id = ConciergeRepository::insert_request_tx(
            &mut tx,
            booking.id,
            Some(booking.room_id),
            Some(booking.guest_id),
            &request_type,
            &priority,
            &subject,
            details.as_deref(),
            input.requested_for,
            input.assigned_to,
            sla_due_at,
            staff_notes.as_deref(),
            &source,
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "concierge.service_request.created",
                resource_type: "guest_service_request",
                resource_id: Some(id),
                details: Some(json!({
                    "booking_id": booking.id,
                    "request_type": request_type,
                    "priority": priority,
                    "source": source,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ConciergeRepository::find_request_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::Internal("Created service request missing".to_string()))
    }

    pub async fn update_staff_request(
        pool: &DbPool,
        actor_user_id: i64,
        id: i64,
        input: UpdateServiceRequestInput,
    ) -> Result<GuestServiceRequest, ApiError> {
        let mut patch = ServiceRequestPatch {
            clear_assignee: input.clear_assignee.unwrap_or(false),
            requested_for: input.requested_for,
            ..Default::default()
        };
        if let Some(raw) = input.priority.as_deref() {
            patch.priority = Some(normalize_priority(raw)?);
        }
        if let Some(raw) = input.status.as_deref() {
            let status = normalize_request_status(raw)?;
            patch.mark_completed = status == "completed";
            patch.status = Some(status);
        }
        if !patch.clear_assignee
            && let Some(assigned_to) = input.assigned_to
        {
            if !ConciergeRepository::staff_user_exists(pool, assigned_to).await? {
                return Err(ApiError::NotFound(format!("User {assigned_to} not found")));
            }
            patch.assigned_to = Some(assigned_to);
        }
        if let Some(raw) = input.staff_notes.as_deref() {
            patch.staff_notes = sanitize_optional_notes(Some(raw));
        }

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        if !ConciergeRepository::update_request_tx(&mut tx, id, &patch).await? {
            return Err(ApiError::NotFound(format!(
                "Service request {id} not found"
            )));
        }
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "concierge.service_request.updated",
                resource_type: "guest_service_request",
                resource_id: Some(id),
                details: Some(json!({
                    "status": patch.status,
                    "priority": patch.priority,
                    "assigned_to": patch.assigned_to,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ConciergeRepository::find_request_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Service request {id} not found")))
    }

    pub async fn summary(pool: &DbPool) -> Result<ConciergeSummary, ApiError> {
        ConciergeRepository::summary(pool).await
    }

    pub async fn list_wakeup_calls(
        pool: &DbPool,
        mut query: ListWakeupCallsQuery,
    ) -> Result<WakeupCallListResponse, ApiError> {
        if let Some(status) = query.status.as_deref() {
            let trimmed = status.trim();
            query.status = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_wakeup_status(trimmed)?)
            };
        }
        let pagination = normalize_pagination(query.page, query.page_size, 50, 200);
        let (items, total) =
            ConciergeRepository::list_wakeup_calls(pool, &query, pagination).await?;
        Ok(WakeupCallListResponse {
            items,
            total,
            page: pagination.page,
            page_size: pagination.page_size,
        })
    }

    pub async fn create_staff_wakeup_call(
        pool: &DbPool,
        actor_user_id: i64,
        input: CreateWakeupCallInput,
    ) -> Result<WakeupCall, ApiError> {
        let booking = require_booking(pool, input.booking_id).await?;
        let notes = sanitize_optional_notes(input.notes.as_deref());

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let id = ConciergeRepository::insert_wakeup_tx(
            &mut tx,
            booking.id,
            Some(booking.room_id),
            Some(booking.guest_id),
            input.scheduled_for,
            notes.as_deref(),
            Some(actor_user_id),
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "concierge.wakeup_call.created",
                resource_type: "wakeup_call",
                resource_id: Some(id),
                details: Some(json!({
                    "booking_id": booking.id,
                    "scheduled_for": input.scheduled_for,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ConciergeRepository::find_wakeup_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::Internal("Created wakeup call missing".to_string()))
    }

    pub async fn update_staff_wakeup_call(
        pool: &DbPool,
        actor_user_id: i64,
        id: i64,
        input: UpdateWakeupCallInput,
    ) -> Result<WakeupCall, ApiError> {
        let status = match input.status.as_deref() {
            Some(raw) => Some(normalize_wakeup_status(raw)?),
            None => None,
        };
        let notes = sanitize_optional_notes(input.notes.as_deref());
        let mark_completed = status
            .as_deref()
            .is_some_and(|s| matches!(s, "answered" | "missed" | "cancelled"));

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        if !ConciergeRepository::update_wakeup_tx(
            &mut tx,
            id,
            input.scheduled_for,
            status.as_deref(),
            notes.as_deref(),
            Some(actor_user_id),
            mark_completed,
        )
        .await?
        {
            return Err(ApiError::NotFound(format!("Wake-up call {id} not found")));
        }

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "concierge.wakeup_call.updated",
                resource_type: "wakeup_call",
                resource_id: Some(id),
                details: Some(json!({
                    "status": status,
                    "scheduled_for": input.scheduled_for,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ConciergeRepository::find_wakeup_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Wake-up call {id} not found")))
    }

    // -------------------------------------------------------------------------
    // Guest Portal Self-Service Workflows
    // -------------------------------------------------------------------------

    pub async fn list_guest_requests(
        pool: &DbPool,
        guest_id: i64,
        mut query: GuestPortalServiceRequestsQuery,
    ) -> Result<Vec<GuestServiceRequest>, ApiError> {
        if let Some(booking_id) = query.booking_id {
            require_owned_booking(pool, booking_id, guest_id).await?;
        }
        if let Some(status) = query.status.as_deref() {
            let trimmed = status.trim();
            query.status = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_request_status(trimmed)?)
            };
        }
        ConciergeRepository::list_guest_requests(pool, guest_id, &query).await
    }

    pub async fn create_guest_request(
        pool: &DbPool,
        guest_id: i64,
        input: GuestCreateServiceRequestInput,
    ) -> Result<GuestServiceRequest, ApiError> {
        let booking = require_owned_booking(pool, input.booking_id, guest_id).await?;
        ensure_active_guest_booking(&booking)?;

        let request_type = normalize_request_type(&input.request_type)?;
        let priority = match input.priority.as_deref() {
            Some(raw) if !raw.trim().is_empty() => normalize_priority(raw)?,
            _ => "normal".to_string(),
        };
        let subject = sanitize_subject(&input.subject)?;
        let details = sanitize_optional_notes(input.details.as_deref());
        let sla_due_at = compute_sla_due_at(&priority, Utc::now(), input.requested_for);

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let id = ConciergeRepository::insert_request_tx(
            &mut tx,
            booking.id,
            Some(booking.room_id),
            Some(guest_id),
            &request_type,
            &priority,
            &subject,
            details.as_deref(),
            input.requested_for,
            None,
            sla_due_at,
            None,
            "guest_portal",
        )
        .await?;

        let notif_subject = format!("gsr:{id}");
        let notif_title = format!(
            "Guest service request — Room {} ({})",
            booking.room_number, booking.booking_number
        );
        let notif_body = format!("[{request_type} / {priority}] {subject}");
        notify_staff_tx(
            &mut tx,
            StaffNotificationDraft {
                audience_permission: "bookings:read",
                kind: "guest_service_request",
                subject: Some(&notif_subject),
                title: &notif_title,
                body: Some(&notif_body),
            },
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: None,
                action: "guest_portal.service_request.created",
                resource_type: "guest_service_request",
                resource_id: Some(id),
                details: Some(json!({
                    "booking_id": booking.id,
                    "guest_id": guest_id,
                    "request_type": request_type,
                    "priority": priority,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        publish_notifications_changed(pool);

        ConciergeRepository::find_request_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::Internal("Created service request missing".to_string()))
    }

    pub async fn list_guest_wakeup_calls(
        pool: &DbPool,
        guest_id: i64,
        query: GuestPortalWakeupCallsQuery,
    ) -> Result<Vec<WakeupCall>, ApiError> {
        if let Some(booking_id) = query.booking_id {
            require_owned_booking(pool, booking_id, guest_id).await?;
        }
        ConciergeRepository::list_guest_wakeup_calls(pool, guest_id, &query).await
    }

    pub async fn create_guest_wakeup_call(
        pool: &DbPool,
        guest_id: i64,
        input: CreateWakeupCallInput,
    ) -> Result<WakeupCall, ApiError> {
        let booking = require_owned_booking(pool, input.booking_id, guest_id).await?;
        ensure_active_guest_booking(&booking)?;
        let notes = sanitize_optional_notes(input.notes.as_deref());

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let id = ConciergeRepository::insert_wakeup_tx(
            &mut tx,
            booking.id,
            Some(booking.room_id),
            Some(guest_id),
            input.scheduled_for,
            notes.as_deref(),
            None,
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: None,
                action: "guest_portal.wakeup_call.created",
                resource_type: "wakeup_call",
                resource_id: Some(id),
                details: Some(json!({
                    "booking_id": booking.id,
                    "guest_id": guest_id,
                    "scheduled_for": input.scheduled_for,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ConciergeRepository::find_wakeup_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::Internal("Created wakeup call missing".to_string()))
    }

    pub async fn cancel_guest_wakeup_call(
        pool: &DbPool,
        guest_id: i64,
        id: i64,
    ) -> Result<(), ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some((booking_id, owner_guest_id, status)) =
            ConciergeRepository::lock_wakeup_for_guest_cancel_tx(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!("Wake-up call {id} not found")));
        };
        if owner_guest_id != guest_id {
            return Err(ApiError::Forbidden(
                "You do not have access to this wake-up call".to_string(),
            ));
        }
        if matches!(status.as_str(), "answered" | "missed" | "cancelled") {
            return Err(ApiError::Conflict(format!(
                "Wake-up call {id} cannot be cancelled from status '{status}'"
            )));
        }

        ConciergeRepository::cancel_wakeup_tx(&mut tx, id).await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: None,
                action: "guest_portal.wakeup_call.cancelled",
                resource_type: "wakeup_call",
                resource_id: Some(id),
                details: Some(json!({
                    "booking_id": booking_id,
                    "guest_id": guest_id,
                    "previous_status": status,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;
        Ok(())
    }
}
