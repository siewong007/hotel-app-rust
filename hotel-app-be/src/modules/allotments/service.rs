use rand::RngExt;
use rust_decimal::Decimal;
use serde_json::json;

use super::models::{
    AllotmentListQuery, AllotmentSummary, CreateAllotmentRequest, PickupAllotmentRequest,
    RoomAllotment, UpdateAllotmentRequest,
};
use super::repository::{
    AllotmentsRepository as Repo, InsertAllotmentParams, UpdateAllotmentParams,
};
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;
use crate::utils::sanitization::Sanitizer;

const VALID_STATUSES: &[&str] = &["active", "released", "cancelled", "completed"];

fn sanitize_name(raw: &str) -> Result<String, ApiError> {
    let clean = Sanitizer::sanitize_header_line(raw);
    let len = clean.chars().count();
    if len == 0 || len > 160 {
        return Err(ApiError::BadRequest(
            "Allotment name must be between 1 and 160 characters".to_string(),
        ));
    }
    Ok(clean)
}

fn sanitize_code(raw: &str) -> Result<String, ApiError> {
    let clean: String = Sanitizer::sanitize_header_line(raw)
        .to_ascii_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean.is_empty() || clean.len() > 32 {
        return Err(ApiError::BadRequest(
            "allotment_code must be 1 to 32 alphanumeric/dash characters".to_string(),
        ));
    }
    Ok(clean)
}

fn sanitize_optional_contact_name(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let clean = Sanitizer::sanitize_guest_name(raw);
    if clean.is_empty() {
        return Ok(None);
    }
    if clean.chars().count() > 120 {
        return Err(ApiError::BadRequest(
            "contact_name cannot exceed 120 characters".to_string(),
        ));
    }
    Ok(Some(clean))
}

fn sanitize_optional_email(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let clean = Sanitizer::sanitize_email(raw);
    if clean.len() > 255 || !clean.contains('@') || !clean.contains('.') {
        return Err(ApiError::BadRequest(
            "contact_email must be a valid email address".to_string(),
        ));
    }
    Ok(Some(clean))
}

fn sanitize_optional_notes(raw: Option<&str>) -> Option<String> {
    raw.map(Sanitizer::sanitize_text)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

async fn generate_unique_code(pool: &DbPool) -> Result<String, ApiError> {
    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    let date_part = today.format("%Y%m%d");
    for _ in 0..8 {
        let suffix_bytes: [u8; 2] = rand::rng().random();
        let candidate = format!(
            "ALLOT-{date_part}-{:02X}{:02X}",
            suffix_bytes[0], suffix_bytes[1]
        );
        if !Repo::code_exists(pool, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(ApiError::Internal(
        "Failed to allocate unique allotment_code".to_string(),
    ))
}

pub async fn list(
    pool: &DbPool,
    query: AllotmentListQuery,
) -> Result<Vec<RoomAllotment>, ApiError> {
    if let Some(ref status) = query.status
        && !VALID_STATUSES.contains(&status.as_str())
    {
        return Err(ApiError::BadRequest(format!(
            "Invalid allotment status '{status}'"
        )));
    }
    Repo::list(pool, &query).await
}

pub async fn summary(pool: &DbPool) -> Result<AllotmentSummary, ApiError> {
    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    Repo::summary(pool, today).await
}

pub async fn get(pool: &DbPool, id: i64) -> Result<RoomAllotment, ApiError> {
    Repo::find_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Room allotment not found".to_string()))
}

pub async fn create(
    pool: &DbPool,
    actor_id: i64,
    input: CreateAllotmentRequest,
) -> Result<RoomAllotment, ApiError> {
    let name = sanitize_name(&input.name)?;
    let allotment_code = match input
        .allotment_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let code = sanitize_code(raw)?;
            if Repo::code_exists(pool, &code).await? {
                return Err(ApiError::Conflict(format!(
                    "Allotment code '{code}' already exists"
                )));
            }
            code
        }
        None => generate_unique_code(pool).await?,
    };

    if input.end_date <= input.start_date {
        return Err(ApiError::BadRequest(
            "end_date must be after start_date".to_string(),
        ));
    }
    if input.rooms_blocked <= 0 {
        return Err(ApiError::BadRequest(
            "rooms_blocked must be greater than 0".to_string(),
        ));
    }
    if let Some(rate) = input.negotiated_rate
        && rate < Decimal::ZERO
    {
        return Err(ApiError::BadRequest(
            "negotiated_rate must be non-negative".to_string(),
        ));
    }
    if !Repo::room_type_exists(pool, input.room_type_id).await? {
        return Err(ApiError::BadRequest(format!(
            "Room type {} not found",
            input.room_type_id
        )));
    }
    if let Some(cid) = input.company_id
        && !Repo::company_exists(pool, cid).await?
    {
        return Err(ApiError::BadRequest(format!("Company {cid} not found")));
    }

    let cutoff_date = input.cutoff_date.unwrap_or(input.start_date);
    let contact_name = sanitize_optional_contact_name(input.contact_name.as_deref())?;
    let contact_email = sanitize_optional_email(input.contact_email.as_deref())?;
    let notes = sanitize_optional_notes(input.notes.as_deref());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let id = Repo::insert_tx(
        &mut tx,
        InsertAllotmentParams {
            allotment_code: &allotment_code,
            name: &name,
            company_id: input.company_id,
            room_type_id: input.room_type_id,
            start_date: input.start_date,
            end_date: input.end_date,
            rooms_blocked: input.rooms_blocked,
            cutoff_date,
            negotiated_rate: input.negotiated_rate,
            contact_name: contact_name.as_deref(),
            contact_email: contact_email.as_deref(),
            notes: notes.as_deref(),
            created_by: actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "allotment.created",
            resource_type: "room_allotment",
            resource_id: Some(id),
            details: Some(json!({
                "allotment_code": allotment_code,
                "room_type_id": input.room_type_id,
                "rooms_blocked": input.rooms_blocked,
                "start_date": input.start_date.to_string(),
                "end_date": input.end_date.to_string(),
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
    input: UpdateAllotmentRequest,
) -> Result<RoomAllotment, ApiError> {
    let existing = get(pool, id).await?;

    let name = match input.name {
        Some(ref raw) => sanitize_name(raw)?,
        None => existing.name.clone(),
    };
    let company_id = input.company_id.or(existing.company_id);
    if let Some(cid) = company_id
        && input.company_id.is_some()
        && !Repo::company_exists(pool, cid).await?
    {
        return Err(ApiError::BadRequest(format!("Company {cid} not found")));
    }
    let room_type_id = input.room_type_id.unwrap_or(existing.room_type_id);
    if room_type_id != existing.room_type_id && !Repo::room_type_exists(pool, room_type_id).await? {
        return Err(ApiError::BadRequest(format!(
            "Room type {room_type_id} not found"
        )));
    }
    let start_date = input.start_date.unwrap_or(existing.start_date);
    let end_date = input.end_date.unwrap_or(existing.end_date);
    if end_date <= start_date {
        return Err(ApiError::BadRequest(
            "end_date must be after start_date".to_string(),
        ));
    }
    let rooms_blocked = input.rooms_blocked.unwrap_or(existing.rooms_blocked);
    if rooms_blocked <= 0 || rooms_blocked < existing.rooms_picked_up {
        return Err(ApiError::BadRequest(format!(
            "rooms_blocked must be > 0 and >= rooms_picked_up ({})",
            existing.rooms_picked_up
        )));
    }
    let cutoff_date = input.cutoff_date.unwrap_or(existing.cutoff_date);
    let negotiated_rate = input.negotiated_rate.or(existing.negotiated_rate);
    if let Some(rate) = negotiated_rate
        && rate < Decimal::ZERO
    {
        return Err(ApiError::BadRequest(
            "negotiated_rate must be non-negative".to_string(),
        ));
    }
    let status = match input.status {
        Some(ref s) => {
            let trimmed = s.trim().to_ascii_lowercase();
            if !VALID_STATUSES.contains(&trimmed.as_str()) {
                return Err(ApiError::BadRequest(format!(
                    "Invalid allotment status '{s}'"
                )));
            }
            trimmed
        }
        None => existing.status.clone(),
    };
    let contact_name = match input.contact_name {
        Some(ref raw) => sanitize_optional_contact_name(Some(raw))?,
        None => existing.contact_name.clone(),
    };
    let contact_email = match input.contact_email {
        Some(ref raw) => sanitize_optional_email(Some(raw))?,
        None => existing.contact_email.clone(),
    };
    let notes = match input.notes {
        Some(ref raw) => sanitize_optional_notes(Some(raw)),
        None => existing.notes.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repo::update_tx(
        &mut tx,
        id,
        UpdateAllotmentParams {
            name: &name,
            company_id,
            room_type_id,
            start_date,
            end_date,
            rooms_blocked,
            cutoff_date,
            negotiated_rate,
            status: &status,
            contact_name: contact_name.as_deref(),
            contact_email: contact_email.as_deref(),
            notes: notes.as_deref(),
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "allotment.updated",
            resource_type: "room_allotment",
            resource_id: Some(id),
            details: Some(json!({
                "status": status,
                "rooms_blocked": rooms_blocked,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get(pool, id).await
}

pub async fn pickup(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: PickupAllotmentRequest,
) -> Result<RoomAllotment, ApiError> {
    let delta = input.delta.unwrap_or(1);
    if delta <= 0 {
        return Err(ApiError::BadRequest(
            "pickup delta must be greater than 0".to_string(),
        ));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let Some((picked_up, blocked)) = Repo::pickup_atomic_tx(&mut tx, id, delta).await? else {
        tx.rollback().await.map_err(ApiError::from)?;
        let existing = get(pool, id).await?;
        if existing.status != "active" {
            return Err(ApiError::Conflict(format!(
                "Cannot pick up rooms from allotment in '{}' status",
                existing.status
            )));
        }
        return Err(ApiError::Conflict(format!(
            "Allotment capacity exceeded: {picked} + {delta} > {blocked}",
            picked = existing.rooms_picked_up,
            blocked = existing.rooms_blocked
        )));
    };

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "allotment.pickup",
            resource_type: "room_allotment",
            resource_id: Some(id),
            details: Some(json!({
                "delta": delta,
                "rooms_picked_up": picked_up,
                "rooms_blocked": blocked,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get(pool, id).await
}

pub async fn release(pool: &DbPool, actor_id: i64, id: i64) -> Result<RoomAllotment, ApiError> {
    let existing = get(pool, id).await?;
    if existing.status == "cancelled" {
        return Err(ApiError::Conflict(
            "Cancelled allotment cannot be released".to_string(),
        ));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repo::release_tx(&mut tx, id).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "allotment.released",
            resource_type: "room_allotment",
            resource_id: Some(id),
            details: Some(json!({
                "previous_status": existing.status,
                "rooms_picked_up": existing.rooms_picked_up,
                "rooms_blocked": existing.rooms_blocked,
            })),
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
        return Err(ApiError::NotFound("Room allotment not found".to_string()));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "allotment.deleted",
            resource_type: "room_allotment",
            resource_id: Some(id),
            details: None,
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}
