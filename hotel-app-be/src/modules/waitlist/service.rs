use rust_decimal::Decimal;
use serde_json::json;

use super::models::{
    ConvertWaitlistRequest, CreateWaitlistRequest, NotifyWaitlistRequest, UpdateWaitlistRequest,
    WaitlistEntry, WaitlistListQuery, WaitlistMatch,
};
use super::repository::{InsertWaitlistParams, UpdateWaitlistParams, WaitlistRepository as Repo};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;
use crate::utils::sanitization::Sanitizer;

const VALID_STATUSES: &[&str] = &["waiting", "notified", "converted", "expired", "cancelled"];

fn sanitize_guest_name(raw: &str) -> Result<String, ApiError> {
    let clean = Sanitizer::sanitize_guest_name(raw);
    let len = clean.chars().count();
    if len == 0 || len > 160 {
        return Err(ApiError::BadRequest(
            "guest_name must be between 1 and 160 characters".to_string(),
        ));
    }
    Ok(clean)
}

fn sanitize_optional_email(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let clean = Sanitizer::sanitize_email(raw);
    if clean.len() > 255 || !clean.contains('@') || !clean.contains('.') {
        return Err(ApiError::BadRequest(
            "guest_email must be a valid email address".to_string(),
        ));
    }
    Ok(Some(clean))
}

fn sanitize_optional_phone(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let clean = Sanitizer::sanitize_phone(raw);
    if clean.is_empty() || clean.len() > 60 {
        return Err(ApiError::BadRequest(
            "guest_phone must contain valid phone digits".to_string(),
        ));
    }
    Ok(Some(clean))
}

fn sanitize_optional_notes(raw: Option<&str>) -> Option<String> {
    raw.map(Sanitizer::sanitize_text)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub async fn list(pool: &DbPool, query: WaitlistListQuery) -> Result<Vec<WaitlistEntry>, ApiError> {
    if let Some(ref status) = query.status
        && !VALID_STATUSES.contains(&status.as_str())
    {
        return Err(ApiError::BadRequest(format!(
            "Invalid waitlist status '{status}'"
        )));
    }
    Repo::list(pool, &query).await
}

pub async fn get(pool: &DbPool, id: i64) -> Result<WaitlistEntry, ApiError> {
    Repo::find_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Waitlist entry not found".to_string()))
}

pub async fn create(
    pool: &DbPool,
    actor_id: i64,
    input: CreateWaitlistRequest,
) -> Result<WaitlistEntry, ApiError> {
    let guest_name = sanitize_guest_name(&input.guest_name)?;
    let guest_email = sanitize_optional_email(input.guest_email.as_deref())?;
    let guest_phone = sanitize_optional_phone(input.guest_phone.as_deref())?;
    let notes = sanitize_optional_notes(input.notes.as_deref());

    if input.check_out_date <= input.check_in_date {
        return Err(ApiError::BadRequest(
            "check_out_date must be after check_in_date".to_string(),
        ));
    }
    let adults = input.adults.unwrap_or(1);
    let children = input.children.unwrap_or(0);
    if adults < 1 || children < 0 {
        return Err(ApiError::BadRequest(
            "adults must be >= 1 and children >= 0".to_string(),
        ));
    }
    if let Some(rate) = input.max_rate
        && rate < Decimal::ZERO
    {
        return Err(ApiError::BadRequest(
            "max_rate must be non-negative".to_string(),
        ));
    }
    if !Repo::room_type_exists(pool, input.room_type_id).await? {
        return Err(ApiError::BadRequest(format!(
            "Room type {} not found",
            input.room_type_id
        )));
    }
    if let Some(gid) = input.guest_id
        && !Repo::guest_exists(pool, gid).await?
    {
        return Err(ApiError::BadRequest(format!("Guest {gid} not found")));
    }

    let priority = input.priority.unwrap_or(0);
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let id = Repo::insert_tx(
        &mut tx,
        InsertWaitlistParams {
            guest_id: input.guest_id,
            guest_name: &guest_name,
            guest_email: guest_email.as_deref(),
            guest_phone: guest_phone.as_deref(),
            room_type_id: input.room_type_id,
            check_in_date: input.check_in_date,
            check_out_date: input.check_out_date,
            adults,
            children,
            max_rate: input.max_rate,
            priority,
            notes: notes.as_deref(),
            created_by: actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "waitlist.created",
            resource_type: "booking_waitlist",
            resource_id: Some(id),
            details: Some(json!({
                "room_type_id": input.room_type_id,
                "check_in_date": input.check_in_date.to_string(),
                "check_out_date": input.check_out_date.to_string(),
                "priority": priority,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get(pool, id).await
}

pub async fn update(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: UpdateWaitlistRequest,
) -> Result<WaitlistEntry, ApiError> {
    let existing = get(pool, id).await?;

    let guest_name = match input.guest_name {
        Some(ref raw) => sanitize_guest_name(raw)?,
        None => existing.guest_name.clone(),
    };
    let guest_email = match input.guest_email {
        Some(ref raw) => sanitize_optional_email(Some(raw))?,
        None => existing.guest_email.clone(),
    };
    let guest_phone = match input.guest_phone {
        Some(ref raw) => sanitize_optional_phone(Some(raw))?,
        None => existing.guest_phone.clone(),
    };
    let room_type_id = input.room_type_id.unwrap_or(existing.room_type_id);
    if room_type_id != existing.room_type_id && !Repo::room_type_exists(pool, room_type_id).await? {
        return Err(ApiError::BadRequest(format!(
            "Room type {room_type_id} not found"
        )));
    }
    let check_in_date = input.check_in_date.unwrap_or(existing.check_in_date);
    let check_out_date = input.check_out_date.unwrap_or(existing.check_out_date);
    if check_out_date <= check_in_date {
        return Err(ApiError::BadRequest(
            "check_out_date must be after check_in_date".to_string(),
        ));
    }
    let adults = input.adults.unwrap_or(existing.adults);
    let children = input.children.unwrap_or(existing.children);
    if adults < 1 || children < 0 {
        return Err(ApiError::BadRequest(
            "adults must be >= 1 and children >= 0".to_string(),
        ));
    }
    let max_rate = input.max_rate.or(existing.max_rate);
    if let Some(rate) = max_rate
        && rate < Decimal::ZERO
    {
        return Err(ApiError::BadRequest(
            "max_rate must be non-negative".to_string(),
        ));
    }
    let priority = input.priority.unwrap_or(existing.priority);
    let status = match input.status {
        Some(ref s) => {
            let trimmed = s.trim().to_ascii_lowercase();
            if !VALID_STATUSES.contains(&trimmed.as_str()) {
                return Err(ApiError::BadRequest(format!(
                    "Invalid waitlist status '{s}'"
                )));
            }
            trimmed
        }
        None => existing.status.clone(),
    };
    let notes = match input.notes {
        Some(ref raw) => sanitize_optional_notes(Some(raw)),
        None => existing.notes.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repo::update_tx(
        &mut tx,
        id,
        UpdateWaitlistParams {
            guest_name: &guest_name,
            guest_email: guest_email.as_deref(),
            guest_phone: guest_phone.as_deref(),
            room_type_id,
            check_in_date,
            check_out_date,
            adults,
            children,
            max_rate,
            priority,
            status: &status,
            notes: notes.as_deref(),
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "waitlist.updated",
            resource_type: "booking_waitlist",
            resource_id: Some(id),
            details: Some(json!({ "status": status })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get(pool, id).await
}

pub async fn delete(pool: &DbPool, actor_id: i64, id: i64) -> Result<(), ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if !Repo::delete_tx(&mut tx, id).await? {
        return Err(ApiError::NotFound("Waitlist entry not found".to_string()));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "waitlist.deleted",
            resource_type: "booking_waitlist",
            resource_id: Some(id),
            details: None,
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

pub async fn matches(pool: &DbPool) -> Result<Vec<WaitlistMatch>, ApiError> {
    Repo::list_matches(pool).await
}

pub async fn notify(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: NotifyWaitlistRequest,
) -> Result<WaitlistEntry, ApiError> {
    let existing = get(pool, id).await?;
    if !matches!(existing.status.as_str(), "waiting" | "notified") {
        return Err(ApiError::Conflict(format!(
            "Cannot notify waitlist entry in '{}' status",
            existing.status
        )));
    }
    let notes = sanitize_optional_notes(input.notes.as_deref());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repo::mark_notified_tx(&mut tx, id, notes.as_deref()).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "waitlist.notified",
            resource_type: "booking_waitlist",
            resource_id: Some(id),
            details: Some(json!({ "previous_status": existing.status })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get(pool, id).await
}

pub async fn convert(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: ConvertWaitlistRequest,
) -> Result<WaitlistEntry, ApiError> {
    let existing = get(pool, id).await?;
    if !matches!(existing.status.as_str(), "waiting" | "notified") {
        return Err(ApiError::Conflict(format!(
            "Cannot convert waitlist entry in '{}' status",
            existing.status
        )));
    }
    if let Some(booking_id) = input.converted_booking_id
        && !Repo::booking_exists(pool, booking_id).await?
    {
        return Err(ApiError::BadRequest(format!(
            "Booking {booking_id} not found"
        )));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repo::mark_converted_tx(&mut tx, id, input.converted_booking_id).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "waitlist.converted",
            resource_type: "booking_waitlist",
            resource_id: Some(id),
            details: Some(json!({
                "converted_booking_id": input.converted_booking_id,
                "previous_status": existing.status,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get(pool, id).await
}
