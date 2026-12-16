use std::collections::BTreeMap;

use chrono::Duration;
use rand::RngExt;
use rust_decimal::Decimal;
use serde_json::json;

use super::models::{
    BanquetEventOrder, BeoLineItemGroup, BeoNotesSummary, BeoOrganizerSummary, BeoTotalsSummary,
    CreateEventRequest, CreateLineItemRequest, CreateTaskRequest, CreateVenueRequest,
    EventLineItem, EventListQuery, EventTask, EventVenue, EventsSummary, HotelEvent,
    PostEventToLedgerRequest, PostEventToLedgerResponse, PublicGuestEvent, UpdateEventRequest,
    UpdateLineItemRequest, UpdateTaskRequest, UpdateVenueRequest, VenueListQuery,
};
use super::repository::{
    EventsRepository as Repo, InsertEventParams, LineItemParams, TaskParams, UpdateEventParams,
    VenueParams,
};
use super::validation::{
    VALID_EVENT_STATUSES, VALID_EVENT_TYPES, VALID_LEDGER_FOLIO_TYPES, VALID_LINE_ITEM_CATEGORIES,
    VALID_SETUP_STYLES, VALID_TASK_DEPARTMENTS, VALID_TASK_STATUSES, VALID_VENUE_STATUSES,
    VALID_VENUE_TYPES, is_blocking_status, sanitize_code, sanitize_optional_email,
    sanitize_optional_line, sanitize_optional_notes, sanitize_optional_phone,
    sanitize_required_line, validate_currency, validate_enum, validate_json_array,
    validate_json_object, validate_non_negative_decimal, validate_positive_decimal,
};
use crate::core::db::{DbPool, DbTransaction, hotel_today};
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

async fn generate_unique_event_code_tx(tx: &mut DbTransaction<'_>) -> Result<String, ApiError> {
    let today = hotel_today(&mut **tx).await.map_err(ApiError::from)?;
    let date_part = today.format("%Y%m%d");
    for _ in 0..10 {
        let suffix_bytes: [u8; 2] = rand::rng().random();
        let candidate = format!(
            "EVT-{date_part}-{:02X}{:02X}",
            suffix_bytes[0], suffix_bytes[1]
        );
        if !Repo::event_code_exists_tx(tx, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(ApiError::Internal(
        "Failed to allocate unique event_code".to_string(),
    ))
}

async fn validate_foreign_links(
    pool: &DbPool,
    company_id: Option<i64>,
    guest_id: Option<i64>,
    allotment_id: Option<i64>,
) -> Result<(), ApiError> {
    if let Some(cid) = company_id
        && !Repo::company_exists(pool, cid).await?
    {
        return Err(ApiError::BadRequest(format!("Company {cid} not found")));
    }
    if let Some(gid) = guest_id
        && !Repo::guest_exists(pool, gid).await?
    {
        return Err(ApiError::BadRequest(format!("Guest {gid} not found")));
    }
    if let Some(aid) = allotment_id
        && !Repo::allotment_exists(pool, aid).await?
    {
        return Err(ApiError::BadRequest(format!(
            "Room allotment {aid} not found"
        )));
    }
    Ok(())
}

// =============================================================================
// Venues
// =============================================================================

pub async fn list_venues(
    pool: &DbPool,
    query: VenueListQuery,
) -> Result<Vec<EventVenue>, ApiError> {
    let status = query
        .status
        .as_deref()
        .map(|s| validate_enum(s, VALID_VENUE_STATUSES, "venue status"))
        .transpose()?;
    let venue_type = query
        .venue_type
        .as_deref()
        .map(|t| validate_enum(t, VALID_VENUE_TYPES, "venue_type"))
        .transpose()?;
    let normalized = VenueListQuery {
        status,
        venue_type,
        search: query.search,
    };
    Repo::list_venues(pool, &normalized).await
}

pub async fn get_venue(pool: &DbPool, id: i64) -> Result<EventVenue, ApiError> {
    Repo::find_venue_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event venue not found".to_string()))
}

pub async fn create_venue(
    pool: &DbPool,
    actor_id: i64,
    input: CreateVenueRequest,
) -> Result<EventVenue, ApiError> {
    let code = sanitize_code(&input.code, "code")?;
    if Repo::venue_code_exists(pool, &code, None).await? {
        return Err(ApiError::Conflict(format!(
            "Venue code '{code}' already exists"
        )));
    }
    let name = sanitize_required_line(&input.name, "name", 160)?;
    let venue_type = validate_enum(&input.venue_type, VALID_VENUE_TYPES, "venue_type")?;
    let floor = sanitize_optional_line(input.floor.as_deref(), "floor", 40)?;
    let location = sanitize_optional_line(input.location.as_deref(), "location", 160)?;
    let area_sqm = input
        .area_sqm
        .map(|v| validate_non_negative_decimal(v, "area_sqm"))
        .transpose()?;
    let capacities_json = validate_json_object(
        input.capacities_json.unwrap_or_else(|| json!({})),
        "capacities_json",
    )?;
    let hourly_rate =
        validate_non_negative_decimal(input.hourly_rate.unwrap_or(Decimal::ZERO), "hourly_rate")?;
    let half_day_rate = validate_non_negative_decimal(
        input.half_day_rate.unwrap_or(Decimal::ZERO),
        "half_day_rate",
    )?;
    let full_day_rate = validate_non_negative_decimal(
        input.full_day_rate.unwrap_or(Decimal::ZERO),
        "full_day_rate",
    )?;
    let amenities_json = validate_json_array(
        input.amenities_json.unwrap_or_else(|| json!([])),
        "amenities_json",
    )?;
    let status = match input.status.as_deref() {
        Some(raw) => validate_enum(raw, VALID_VENUE_STATUSES, "status")?,
        None => "active".to_string(),
    };
    let notes = sanitize_optional_notes(input.notes.as_deref());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let id = Repo::insert_venue_tx(
        &mut tx,
        VenueParams {
            code: &code,
            name: &name,
            venue_type: &venue_type,
            floor: floor.as_deref(),
            location: location.as_deref(),
            area_sqm,
            capacities_json: &capacities_json,
            hourly_rate,
            half_day_rate,
            full_day_rate,
            amenities_json: &amenities_json,
            status: &status,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event_venue.created",
            resource_type: "event_venue",
            resource_id: Some(id),
            details: Some(json!({
                "code": code,
                "name": name,
                "venue_type": venue_type,
                "status": status,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get_venue(pool, id).await
}

pub async fn update_venue(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: UpdateVenueRequest,
) -> Result<EventVenue, ApiError> {
    let existing = get_venue(pool, id).await?;

    let code = match input.code {
        Some(ref raw) => {
            let c = sanitize_code(raw, "code")?;
            if Repo::venue_code_exists(pool, &c, Some(id)).await? {
                return Err(ApiError::Conflict(format!(
                    "Venue code '{c}' already exists"
                )));
            }
            c
        }
        None => existing.code.clone(),
    };
    let name = match input.name {
        Some(ref raw) => sanitize_required_line(raw, "name", 160)?,
        None => existing.name.clone(),
    };
    let venue_type = match input.venue_type {
        Some(ref raw) => validate_enum(raw, VALID_VENUE_TYPES, "venue_type")?,
        None => existing.venue_type.clone(),
    };
    let floor = match input.floor {
        Some(ref raw) => sanitize_optional_line(Some(raw), "floor", 40)?,
        None => existing.floor.clone(),
    };
    let location = match input.location {
        Some(ref raw) => sanitize_optional_line(Some(raw), "location", 160)?,
        None => existing.location.clone(),
    };
    let area_sqm = match input.area_sqm {
        Some(v) => Some(validate_non_negative_decimal(v, "area_sqm")?),
        None => existing.area_sqm,
    };
    let capacities_json = match input.capacities_json {
        Some(v) => validate_json_object(v, "capacities_json")?,
        None => existing.capacities_json.clone(),
    };
    let hourly_rate = validate_non_negative_decimal(
        input.hourly_rate.unwrap_or(existing.hourly_rate),
        "hourly_rate",
    )?;
    let half_day_rate = validate_non_negative_decimal(
        input.half_day_rate.unwrap_or(existing.half_day_rate),
        "half_day_rate",
    )?;
    let full_day_rate = validate_non_negative_decimal(
        input.full_day_rate.unwrap_or(existing.full_day_rate),
        "full_day_rate",
    )?;
    let amenities_json = match input.amenities_json {
        Some(v) => validate_json_array(v, "amenities_json")?,
        None => existing.amenities_json.clone(),
    };
    let status = match input.status {
        Some(ref raw) => validate_enum(raw, VALID_VENUE_STATUSES, "status")?,
        None => existing.status.clone(),
    };
    let notes = match input.notes {
        Some(ref raw) => sanitize_optional_notes(Some(raw)),
        None => existing.notes.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repo::update_venue_tx(
        &mut tx,
        id,
        VenueParams {
            code: &code,
            name: &name,
            venue_type: &venue_type,
            floor: floor.as_deref(),
            location: location.as_deref(),
            area_sqm,
            capacities_json: &capacities_json,
            hourly_rate,
            half_day_rate,
            full_day_rate,
            amenities_json: &amenities_json,
            status: &status,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event_venue.updated",
            resource_type: "event_venue",
            resource_id: Some(id),
            details: Some(json!({
                "code": code,
                "status": status,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get_venue(pool, id).await
}

pub async fn delete_venue(pool: &DbPool, actor_id: i64, id: i64) -> Result<(), ApiError> {
    let existing = get_venue(pool, id).await?;
    if Repo::venue_has_events(pool, id).await? {
        return Err(ApiError::Conflict(format!(
            "Venue '{}' is referenced by existing events; mark it 'inactive' instead",
            existing.code
        )));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if !Repo::delete_venue_tx(&mut tx, id).await? {
        return Err(ApiError::NotFound("Event venue not found".to_string()));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event_venue.deleted",
            resource_type: "event_venue",
            resource_id: Some(id),
            details: Some(json!({ "code": existing.code })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

// =============================================================================
// Events & Conflict Engine
// =============================================================================

pub async fn list_events(
    pool: &DbPool,
    query: EventListQuery,
) -> Result<Vec<HotelEvent>, ApiError> {
    let status = query
        .status
        .as_deref()
        .map(|s| validate_enum(s, VALID_EVENT_STATUSES, "status"))
        .transpose()?;
    let event_type = query
        .event_type
        .as_deref()
        .map(|t| validate_enum(t, VALID_EVENT_TYPES, "event_type"))
        .transpose()?;

    let normalized = EventListQuery {
        status,
        event_type,
        ..query
    };
    Repo::list_events(pool, &normalized).await
}

pub async fn summary(pool: &DbPool) -> Result<EventsSummary, ApiError> {
    Repo::summary(pool).await
}

pub async fn get_event(pool: &DbPool, id: i64) -> Result<HotelEvent, ApiError> {
    Repo::find_event_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event not found".to_string()))
}

pub async fn create_event(
    pool: &DbPool,
    actor_id: i64,
    input: CreateEventRequest,
) -> Result<HotelEvent, ApiError> {
    let title = sanitize_required_line(&input.title, "title", 200)?;
    let event_type = validate_enum(&input.event_type, VALID_EVENT_TYPES, "event_type")?;
    let setup_style = match input.setup_style.as_deref() {
        Some(raw) => validate_enum(raw, VALID_SETUP_STYLES, "setup_style")?,
        None => "banquet".to_string(),
    };
    let status = match input.status.as_deref() {
        Some(raw) => validate_enum(raw, VALID_EVENT_STATUSES, "status")?,
        None => "inquiry".to_string(),
    };

    if input.end_at <= input.start_at {
        return Err(ApiError::BadRequest(
            "end_at must be after start_at".to_string(),
        ));
    }
    let setup_minutes = input.setup_minutes.unwrap_or(0);
    let teardown_minutes = input.teardown_minutes.unwrap_or(0);
    if setup_minutes < 0 || teardown_minutes < 0 {
        return Err(ApiError::BadRequest(
            "setup_minutes and teardown_minutes must be non-negative".to_string(),
        ));
    }
    let expected_attendees = input.expected_attendees.unwrap_or(1);
    if expected_attendees <= 0 {
        return Err(ApiError::BadRequest(
            "expected_attendees must be greater than 0".to_string(),
        ));
    }
    if let Some(guaranteed) = input.guaranteed_attendees
        && guaranteed <= 0
    {
        return Err(ApiError::BadRequest(
            "guaranteed_attendees must be greater than 0".to_string(),
        ));
    }

    let venue = Repo::find_venue_by_id(pool, input.venue_id)
        .await?
        .ok_or_else(|| ApiError::BadRequest(format!("Event venue {} not found", input.venue_id)))?;
    if venue.status == "inactive" {
        return Err(ApiError::BadRequest(format!(
            "Event venue '{}' is inactive",
            venue.code
        )));
    }

    validate_foreign_links(pool, input.company_id, input.guest_id, input.allotment_id).await?;

    let organizer_name =
        sanitize_optional_line(input.organizer_name.as_deref(), "organizer_name", 160)?;
    let organizer_email = sanitize_optional_email(input.organizer_email.as_deref())?;
    let organizer_phone = sanitize_optional_phone(input.organizer_phone.as_deref())?;

    let venue_fee =
        validate_non_negative_decimal(input.venue_fee.unwrap_or(Decimal::ZERO), "venue_fee")?;
    let deposit_amount = validate_non_negative_decimal(
        input.deposit_amount.unwrap_or(Decimal::ZERO),
        "deposit_amount",
    )?;
    let paid_amount =
        validate_non_negative_decimal(input.paid_amount.unwrap_or(Decimal::ZERO), "paid_amount")?;
    let currency = input
        .currency
        .as_deref()
        .map(validate_currency)
        .transpose()?;

    let public_description = sanitize_optional_notes(input.public_description.as_deref());
    let av_notes = sanitize_optional_notes(input.av_notes.as_deref());
    let dietary_notes = sanitize_optional_notes(input.dietary_notes.as_deref());
    let internal_notes = sanitize_optional_notes(input.internal_notes.as_deref());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;

    let event_code = match input
        .event_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let code = sanitize_code(raw, "event_code")?;
            if Repo::event_code_exists_tx(&mut tx, &code).await? {
                return Err(ApiError::Conflict(format!(
                    "Event code '{code}' already exists"
                )));
            }
            code
        }
        None => generate_unique_event_code_tx(&mut tx).await?,
    };

    if is_blocking_status(&status) {
        Repo::acquire_venue_lock_tx(&mut tx, input.venue_id).await?;
        if let Some((_, conflict_code, conflict_title)) = Repo::find_overlapping_event_tx(
            &mut tx,
            input.venue_id,
            input.start_at,
            input.end_at,
            setup_minutes,
            teardown_minutes,
            None,
        )
        .await?
        {
            return Err(ApiError::Conflict(format!(
                "Venue time slot overlaps with event '{conflict_code}' ({conflict_title})"
            )));
        }
    }

    let id = Repo::insert_event_tx(
        &mut tx,
        InsertEventParams {
            event_code: &event_code,
            title: &title,
            event_type: &event_type,
            venue_id: input.venue_id,
            start_at: input.start_at,
            end_at: input.end_at,
            setup_minutes,
            teardown_minutes,
            expected_attendees,
            guaranteed_attendees: input.guaranteed_attendees,
            setup_style: &setup_style,
            status: &status,
            organizer_name: organizer_name.as_deref(),
            organizer_email: organizer_email.as_deref(),
            organizer_phone: organizer_phone.as_deref(),
            company_id: input.company_id,
            guest_id: input.guest_id,
            allotment_id: input.allotment_id,
            venue_fee,
            deposit_amount,
            paid_amount,
            currency: currency.as_deref(),
            is_public_guest_event: input.is_public_guest_event.unwrap_or(false),
            public_description: public_description.as_deref(),
            av_notes: av_notes.as_deref(),
            dietary_notes: dietary_notes.as_deref(),
            internal_notes: internal_notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event.created",
            resource_type: "hotel_event",
            resource_id: Some(id),
            details: Some(json!({
                "event_code": event_code,
                "venue_id": input.venue_id,
                "status": status,
                "start_at": input.start_at.to_rfc3339(),
                "end_at": input.end_at.to_rfc3339(),
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get_event(pool, id).await
}

pub async fn update_event(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: UpdateEventRequest,
) -> Result<HotelEvent, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = Repo::lock_event_for_update_tx(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event not found".to_string()))?;

    let title = match input.title {
        Some(ref raw) => sanitize_required_line(raw, "title", 200)?,
        None => existing.title.clone(),
    };
    let event_type = match input.event_type {
        Some(ref raw) => validate_enum(raw, VALID_EVENT_TYPES, "event_type")?,
        None => existing.event_type.clone(),
    };
    let venue_id = input.venue_id.unwrap_or(existing.venue_id);
    if venue_id != existing.venue_id {
        let venue = Repo::find_venue_by_id(pool, venue_id)
            .await?
            .ok_or_else(|| ApiError::BadRequest(format!("Event venue {venue_id} not found")))?;
        if venue.status == "inactive" {
            return Err(ApiError::BadRequest(format!(
                "Event venue '{}' is inactive",
                venue.code
            )));
        }
    }

    let start_at = input.start_at.unwrap_or(existing.start_at);
    let end_at = input.end_at.unwrap_or(existing.end_at);
    if end_at <= start_at {
        return Err(ApiError::BadRequest(
            "end_at must be after start_at".to_string(),
        ));
    }
    let setup_minutes = input.setup_minutes.unwrap_or(existing.setup_minutes);
    let teardown_minutes = input.teardown_minutes.unwrap_or(existing.teardown_minutes);
    if setup_minutes < 0 || teardown_minutes < 0 {
        return Err(ApiError::BadRequest(
            "setup_minutes and teardown_minutes must be non-negative".to_string(),
        ));
    }
    let expected_attendees = input
        .expected_attendees
        .unwrap_or(existing.expected_attendees);
    if expected_attendees <= 0 {
        return Err(ApiError::BadRequest(
            "expected_attendees must be greater than 0".to_string(),
        ));
    }
    let guaranteed_attendees = input.guaranteed_attendees.or(existing.guaranteed_attendees);
    if let Some(guaranteed) = guaranteed_attendees
        && guaranteed <= 0
    {
        return Err(ApiError::BadRequest(
            "guaranteed_attendees must be greater than 0".to_string(),
        ));
    }

    let setup_style = match input.setup_style {
        Some(ref raw) => validate_enum(raw, VALID_SETUP_STYLES, "setup_style")?,
        None => existing.setup_style.clone(),
    };
    let status = match input.status {
        Some(ref raw) => validate_enum(raw, VALID_EVENT_STATUSES, "status")?,
        None => existing.status.clone(),
    };

    let company_id = match input.company_id {
        Some(v) => v,
        None => existing.company_id,
    };
    let guest_id = match input.guest_id {
        Some(v) => v,
        None => existing.guest_id,
    };
    let allotment_id = match input.allotment_id {
        Some(v) => v,
        None => existing.allotment_id,
    };
    validate_foreign_links(
        pool,
        if company_id != existing.company_id {
            company_id
        } else {
            None
        },
        if guest_id != existing.guest_id {
            guest_id
        } else {
            None
        },
        if allotment_id != existing.allotment_id {
            allotment_id
        } else {
            None
        },
    )
    .await?;

    let organizer_name = match input.organizer_name {
        Some(ref raw) => sanitize_optional_line(Some(raw), "organizer_name", 160)?,
        None => existing.organizer_name.clone(),
    };
    let organizer_email = match input.organizer_email {
        Some(ref raw) => sanitize_optional_email(Some(raw))?,
        None => existing.organizer_email.clone(),
    };
    let organizer_phone = match input.organizer_phone {
        Some(ref raw) => sanitize_optional_phone(Some(raw))?,
        None => existing.organizer_phone.clone(),
    };

    let venue_fee_changed = input.venue_fee.is_some();
    let venue_fee =
        validate_non_negative_decimal(input.venue_fee.unwrap_or(existing.venue_fee), "venue_fee")?;
    let deposit_amount = validate_non_negative_decimal(
        input.deposit_amount.unwrap_or(existing.deposit_amount),
        "deposit_amount",
    )?;
    let paid_amount = validate_non_negative_decimal(
        input.paid_amount.unwrap_or(existing.paid_amount),
        "paid_amount",
    )?;
    let currency = match input.currency {
        Some(ref raw) => validate_currency(raw)?,
        None => existing.currency.clone(),
    };
    let is_public_guest_event = input
        .is_public_guest_event
        .unwrap_or(existing.is_public_guest_event);
    let public_description = match input.public_description {
        Some(ref raw) => sanitize_optional_notes(Some(raw)),
        None => existing.public_description.clone(),
    };
    let av_notes = match input.av_notes {
        Some(ref raw) => sanitize_optional_notes(Some(raw)),
        None => existing.av_notes.clone(),
    };
    let dietary_notes = match input.dietary_notes {
        Some(ref raw) => sanitize_optional_notes(Some(raw)),
        None => existing.dietary_notes.clone(),
    };
    let internal_notes = match input.internal_notes {
        Some(ref raw) => sanitize_optional_notes(Some(raw)),
        None => existing.internal_notes.clone(),
    };

    let touches_schedule_or_venue = input.venue_id.is_some()
        || input.start_at.is_some()
        || input.end_at.is_some()
        || input.setup_minutes.is_some()
        || input.teardown_minutes.is_some();
    let entering_blocking = !is_blocking_status(&existing.status) && is_blocking_status(&status);

    if is_blocking_status(&status) && (touches_schedule_or_venue || entering_blocking) {
        Repo::acquire_venue_lock_tx(&mut tx, venue_id).await?;
        if let Some((_, conflict_code, conflict_title)) = Repo::find_overlapping_event_tx(
            &mut tx,
            venue_id,
            start_at,
            end_at,
            setup_minutes,
            teardown_minutes,
            Some(id),
        )
        .await?
        {
            return Err(ApiError::Conflict(format!(
                "Venue time slot overlaps with event '{conflict_code}' ({conflict_title})"
            )));
        }
    }

    Repo::update_event_tx(
        &mut tx,
        id,
        UpdateEventParams {
            title: &title,
            event_type: &event_type,
            venue_id,
            start_at,
            end_at,
            setup_minutes,
            teardown_minutes,
            expected_attendees,
            guaranteed_attendees,
            setup_style: &setup_style,
            status: &status,
            organizer_name: organizer_name.as_deref(),
            organizer_email: organizer_email.as_deref(),
            organizer_phone: organizer_phone.as_deref(),
            company_id,
            guest_id,
            allotment_id,
            venue_fee,
            deposit_amount,
            paid_amount,
            currency: &currency,
            is_public_guest_event,
            public_description: public_description.as_deref(),
            av_notes: av_notes.as_deref(),
            dietary_notes: dietary_notes.as_deref(),
            internal_notes: internal_notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    if venue_fee_changed {
        Repo::recalculate_event_totals_tx(&mut tx, id, actor_id).await?;
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event.updated",
            resource_type: "hotel_event",
            resource_id: Some(id),
            details: Some(json!({
                "event_code": existing.event_code,
                "status": status,
                "venue_id": venue_id,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    get_event(pool, id).await
}

pub async fn delete_event(pool: &DbPool, actor_id: i64, id: i64) -> Result<(), ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = Repo::lock_event_for_update_tx(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event not found".to_string()))?;

    if existing.ledger_id.is_some() {
        return Err(ApiError::Conflict(
            "Cannot delete an event that has already been posted to a customer ledger".to_string(),
        ));
    }

    Repo::delete_event_tx(&mut tx, id).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event.deleted",
            resource_type: "hotel_event",
            resource_id: Some(id),
            details: Some(json!({ "event_code": existing.event_code })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

// =============================================================================
// Line Items
// =============================================================================

pub async fn list_line_items(pool: &DbPool, event_id: i64) -> Result<Vec<EventLineItem>, ApiError> {
    get_event(pool, event_id).await?;
    Repo::list_line_items(pool, event_id).await
}

pub async fn create_line_item(
    pool: &DbPool,
    actor_id: i64,
    event_id: i64,
    input: CreateLineItemRequest,
) -> Result<EventLineItem, ApiError> {
    let category = validate_enum(&input.category, VALID_LINE_ITEM_CATEGORIES, "category")?;
    let description = sanitize_required_line(&input.description, "description", 255)?;
    let quantity = validate_positive_decimal(input.quantity.unwrap_or(Decimal::ONE), "quantity")?;
    let unit_price = validate_non_negative_decimal(input.unit_price, "unit_price")?;
    let tax_amount =
        validate_non_negative_decimal(input.tax_amount.unwrap_or(Decimal::ZERO), "tax_amount")?;
    let total_price = match input.total_price {
        Some(v) => validate_non_negative_decimal(v, "total_price")?,
        None => (quantity * unit_price).round_dp(2),
    };
    let notes = sanitize_optional_notes(input.notes.as_deref());
    let sort_order = input.sort_order.unwrap_or(0);

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let _event = Repo::lock_event_for_update_tx(&mut tx, event_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event not found".to_string()))?;

    let item_id = Repo::insert_line_item_tx(
        &mut tx,
        event_id,
        LineItemParams {
            category: &category,
            description: &description,
            quantity,
            unit_price,
            tax_amount,
            total_price,
            notes: notes.as_deref(),
            sort_order,
        },
    )
    .await?;

    Repo::recalculate_event_totals_tx(&mut tx, event_id, actor_id).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event_line_item.created",
            resource_type: "event_line_item",
            resource_id: Some(item_id),
            details: Some(json!({
                "event_id": event_id,
                "category": category,
                "total_price": total_price.to_string(),
                "tax_amount": tax_amount.to_string(),
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Repo::find_line_item_by_id(pool, event_id, item_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event line item not found".to_string()))
}

pub async fn update_line_item(
    pool: &DbPool,
    actor_id: i64,
    event_id: i64,
    item_id: i64,
    input: UpdateLineItemRequest,
) -> Result<EventLineItem, ApiError> {
    let existing = Repo::find_line_item_by_id(pool, event_id, item_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event line item not found".to_string()))?;

    let category = match input.category {
        Some(ref raw) => validate_enum(raw, VALID_LINE_ITEM_CATEGORIES, "category")?,
        None => existing.category.clone(),
    };
    let description = match input.description {
        Some(ref raw) => sanitize_required_line(raw, "description", 255)?,
        None => existing.description.clone(),
    };
    let quantity =
        validate_positive_decimal(input.quantity.unwrap_or(existing.quantity), "quantity")?;
    let unit_price = validate_non_negative_decimal(
        input.unit_price.unwrap_or(existing.unit_price),
        "unit_price",
    )?;
    let tax_amount = validate_non_negative_decimal(
        input.tax_amount.unwrap_or(existing.tax_amount),
        "tax_amount",
    )?;
    let total_price = match input.total_price {
        Some(v) => validate_non_negative_decimal(v, "total_price")?,
        None if input.quantity.is_some() || input.unit_price.is_some() => {
            (quantity * unit_price).round_dp(2)
        }
        None => existing.total_price,
    };
    let notes = match input.notes {
        Some(ref raw) => sanitize_optional_notes(Some(raw)),
        None => existing.notes.clone(),
    };
    let sort_order = input.sort_order.unwrap_or(existing.sort_order);

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let _event = Repo::lock_event_for_update_tx(&mut tx, event_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event not found".to_string()))?;

    if !Repo::update_line_item_tx(
        &mut tx,
        event_id,
        item_id,
        LineItemParams {
            category: &category,
            description: &description,
            quantity,
            unit_price,
            tax_amount,
            total_price,
            notes: notes.as_deref(),
            sort_order,
        },
    )
    .await?
    {
        return Err(ApiError::NotFound("Event line item not found".to_string()));
    }

    Repo::recalculate_event_totals_tx(&mut tx, event_id, actor_id).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event_line_item.updated",
            resource_type: "event_line_item",
            resource_id: Some(item_id),
            details: Some(json!({
                "event_id": event_id,
                "category": category,
                "total_price": total_price.to_string(),
                "tax_amount": tax_amount.to_string(),
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Repo::find_line_item_by_id(pool, event_id, item_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event line item not found".to_string()))
}

pub async fn delete_line_item(
    pool: &DbPool,
    actor_id: i64,
    event_id: i64,
    item_id: i64,
) -> Result<(), ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let _event = Repo::lock_event_for_update_tx(&mut tx, event_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event not found".to_string()))?;

    if !Repo::delete_line_item_tx(&mut tx, event_id, item_id).await? {
        return Err(ApiError::NotFound("Event line item not found".to_string()));
    }

    Repo::recalculate_event_totals_tx(&mut tx, event_id, actor_id).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event_line_item.deleted",
            resource_type: "event_line_item",
            resource_id: Some(item_id),
            details: Some(json!({ "event_id": event_id })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

// =============================================================================
// Run-Sheet Tasks
// =============================================================================

pub async fn list_tasks(pool: &DbPool, event_id: i64) -> Result<Vec<EventTask>, ApiError> {
    get_event(pool, event_id).await?;
    Repo::list_tasks(pool, event_id).await
}

pub async fn create_task(
    pool: &DbPool,
    actor_id: i64,
    event_id: i64,
    input: CreateTaskRequest,
) -> Result<EventTask, ApiError> {
    get_event(pool, event_id).await?;
    let title = sanitize_required_line(&input.title, "title", 200)?;
    let department = validate_enum(&input.department, VALID_TASK_DEPARTMENTS, "department")?;
    let status = match input.status.as_deref() {
        Some(raw) => validate_enum(raw, VALID_TASK_STATUSES, "status")?,
        None => "pending".to_string(),
    };
    if let Some(assignee) = input.assigned_to
        && !Repo::user_exists(pool, assignee).await?
    {
        return Err(ApiError::BadRequest(format!(
            "Assigned user {assignee} not found"
        )));
    }
    let notes = sanitize_optional_notes(input.notes.as_deref());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let task_id = Repo::insert_task_tx(
        &mut tx,
        event_id,
        TaskParams {
            title: &title,
            department: &department,
            due_at: input.due_at,
            assigned_to: input.assigned_to,
            status: &status,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event_task.created",
            resource_type: "event_task",
            resource_id: Some(task_id),
            details: Some(json!({
                "event_id": event_id,
                "department": department,
                "status": status,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Repo::find_task_by_id(pool, event_id, task_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event task not found".to_string()))
}

pub async fn update_task(
    pool: &DbPool,
    actor_id: i64,
    event_id: i64,
    task_id: i64,
    input: UpdateTaskRequest,
) -> Result<EventTask, ApiError> {
    let existing = Repo::find_task_by_id(pool, event_id, task_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event task not found".to_string()))?;

    let title = match input.title {
        Some(ref raw) => sanitize_required_line(raw, "title", 200)?,
        None => existing.title.clone(),
    };
    let department = match input.department {
        Some(ref raw) => validate_enum(raw, VALID_TASK_DEPARTMENTS, "department")?,
        None => existing.department.clone(),
    };
    let due_at = match input.due_at {
        Some(v) => v,
        None => existing.due_at,
    };
    let assigned_to = match input.assigned_to {
        Some(v) => v,
        None => existing.assigned_to,
    };
    if assigned_to != existing.assigned_to
        && let Some(assignee) = assigned_to
        && !Repo::user_exists(pool, assignee).await?
    {
        return Err(ApiError::BadRequest(format!(
            "Assigned user {assignee} not found"
        )));
    }
    let status = match input.status {
        Some(ref raw) => validate_enum(raw, VALID_TASK_STATUSES, "status")?,
        None => existing.status.clone(),
    };
    let notes = match input.notes {
        Some(ref raw) => sanitize_optional_notes(Some(raw)),
        None => existing.notes.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if !Repo::update_task_tx(
        &mut tx,
        event_id,
        task_id,
        TaskParams {
            title: &title,
            department: &department,
            due_at,
            assigned_to,
            status: &status,
            notes: notes.as_deref(),
            actor_id,
        },
    )
    .await?
    {
        return Err(ApiError::NotFound("Event task not found".to_string()));
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event_task.updated",
            resource_type: "event_task",
            resource_id: Some(task_id),
            details: Some(json!({
                "event_id": event_id,
                "status": status,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Repo::find_task_by_id(pool, event_id, task_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event task not found".to_string()))
}

pub async fn delete_task(
    pool: &DbPool,
    actor_id: i64,
    event_id: i64,
    task_id: i64,
) -> Result<(), ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if !Repo::delete_task_tx(&mut tx, event_id, task_id).await? {
        return Err(ApiError::NotFound("Event task not found".to_string()));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event_task.deleted",
            resource_type: "event_task",
            resource_id: Some(task_id),
            details: Some(json!({ "event_id": event_id })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

// =============================================================================
// Banquet Event Order (BEO) & Ledger Posting
// =============================================================================

pub async fn get_beo(pool: &DbPool, event_id: i64) -> Result<BanquetEventOrder, ApiError> {
    let event = get_event(pool, event_id).await?;
    let venue = get_venue(pool, event.venue_id).await?;
    let company = match event.company_id {
        Some(cid) => Repo::find_beo_company(pool, cid).await?,
        None => None,
    };
    let guest = match event.guest_id {
        Some(gid) => Repo::find_beo_guest(pool, gid).await?,
        None => None,
    };
    let allotment = match event.allotment_id {
        Some(aid) => Repo::find_beo_allotment(pool, aid).await?,
        None => None,
    };
    let line_items = Repo::list_line_items(pool, event_id).await?;
    let tasks = Repo::list_tasks(pool, event_id).await?;

    let mut grouped: BTreeMap<String, Vec<EventLineItem>> = BTreeMap::new();
    for item in line_items {
        grouped.entry(item.category.clone()).or_default().push(item);
    }

    let mut line_items_by_category = Vec::new();
    for cat in VALID_LINE_ITEM_CATEGORIES {
        if let Some(items) = grouped.remove(*cat) {
            let subtotal: Decimal = items.iter().map(|i| i.total_price).sum();
            let tax_total: Decimal = items.iter().map(|i| i.tax_amount).sum();
            line_items_by_category.push(BeoLineItemGroup {
                category: (*cat).to_string(),
                items,
                subtotal,
                tax_total,
                total: subtotal + tax_total,
            });
        }
    }

    let balance_due = (event.total_amount - event.paid_amount).max(Decimal::ZERO);

    Ok(BanquetEventOrder {
        organizer: BeoOrganizerSummary {
            name: event.organizer_name.clone(),
            email: event.organizer_email.clone(),
            phone: event.organizer_phone.clone(),
        },
        notes: BeoNotesSummary {
            av_notes: event.av_notes.clone(),
            dietary_notes: event.dietary_notes.clone(),
            internal_notes: event.internal_notes.clone(),
            public_description: event.public_description.clone(),
        },
        totals: BeoTotalsSummary {
            currency: event.currency.clone(),
            venue_fee: event.venue_fee,
            packages_total: event.packages_total,
            tax_amount: event.tax_amount,
            total_amount: event.total_amount,
            deposit_amount: event.deposit_amount,
            paid_amount: event.paid_amount,
            balance_due,
        },
        event,
        venue,
        company,
        guest,
        allotment,
        line_items_by_category,
        tasks,
    })
}

pub async fn post_to_ledger(
    pool: &DbPool,
    actor_id: i64,
    event_id: i64,
    input: PostEventToLedgerRequest,
) -> Result<PostEventToLedgerResponse, ApiError> {
    let folio_type = match input.folio_type.as_deref() {
        Some(raw) => validate_enum(raw, VALID_LEDGER_FOLIO_TYPES, "folio_type")?,
        None => "city_ledger".to_string(),
    };
    let notes = sanitize_optional_notes(input.notes.as_deref());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let event = Repo::lock_event_for_update_tx(&mut tx, event_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Event not found".to_string()))?;

    if let Some(existing_ledger_id) = event.ledger_id
        && let Some(existing) =
            Repo::find_ledger_posting_tx(&mut tx, &event, existing_ledger_id).await?
    {
        tx.commit().await.map_err(ApiError::from)?;
        return Ok(existing);
    }

    if event.status == "cancelled" {
        return Err(ApiError::Conflict(
            "Cannot post a cancelled event to customer ledger".to_string(),
        ));
    }
    if event.total_amount <= Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "Cannot post an event with zero total_amount to customer ledger".to_string(),
        ));
    }

    let company = match event.company_id {
        Some(cid) => Repo::find_company_billing_tx(&mut tx, cid).await?,
        None => None,
    };

    let raw_company_name = company
        .as_ref()
        .map(|c| c.company_name.clone())
        .or_else(|| event.organizer_name.clone())
        .unwrap_or_else(|| event.title.clone());
    let company_name = truncate_chars(&raw_company_name, 255);
    let company_reg = company
        .as_ref()
        .and_then(|c| c.registration_number.as_deref())
        .map(|s| truncate_chars(s, 100));
    let contact_person = company
        .as_ref()
        .and_then(|c| c.contact_person.clone())
        .or_else(|| event.organizer_name.clone())
        .map(|s| truncate_chars(&s, 255));
    let contact_email = company
        .as_ref()
        .and_then(|c| c.contact_email.clone())
        .or_else(|| event.organizer_email.clone())
        .map(|s| truncate_chars(&s, 255));
    let contact_phone = company
        .as_ref()
        .and_then(|c| c.contact_phone.clone())
        .or_else(|| event.organizer_phone.clone())
        .map(|s| truncate_chars(&s, 50));
    let billing_address_line1 = company
        .as_ref()
        .and_then(|c| c.billing_address.as_deref())
        .map(|s| truncate_chars(s, 255));
    let billing_city = company
        .as_ref()
        .and_then(|c| c.billing_city.as_deref())
        .map(|s| truncate_chars(s, 100));
    let billing_state = company
        .as_ref()
        .and_then(|c| c.billing_state.as_deref())
        .map(|s| truncate_chars(s, 100));
    let billing_postal_code = company
        .as_ref()
        .and_then(|c| c.billing_postal_code.as_deref())
        .map(|s| truncate_chars(s, 20));
    let billing_country = company
        .as_ref()
        .and_then(|c| c.billing_country.as_deref())
        .map(|s| truncate_chars(s, 100));

    let posting_date = hotel_today(&mut *tx).await.map_err(ApiError::from)?;
    let terms_days = company
        .as_ref()
        .and_then(|c| c.payment_terms_days)
        .unwrap_or(30)
        .max(0);
    let due_date = input
        .due_date
        .unwrap_or_else(|| posting_date + Duration::days(i64::from(terms_days)));

    let description = format!("Banquet & Event {}: {}", event.event_code, event.title);
    let invoice_number = crate::services::invoice_numbers::next_invoice_number_tx(&mut tx).await?;

    let ledger_id = Repo::insert_event_ledger_tx(
        &mut tx,
        &event,
        &company_name,
        company_reg.as_deref(),
        contact_person.as_deref(),
        contact_email.as_deref(),
        contact_phone.as_deref(),
        billing_address_line1.as_deref(),
        billing_city.as_deref(),
        billing_state.as_deref(),
        billing_postal_code.as_deref(),
        billing_country.as_deref(),
        &description,
        &invoice_number,
        posting_date,
        due_date,
        &folio_type,
        notes.as_deref(),
        actor_id,
    )
    .await?;

    Repo::link_event_ledger_tx(&mut tx, event.id, ledger_id, actor_id).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "event.posted_to_ledger",
            resource_type: "hotel_event",
            resource_id: Some(event.id),
            details: Some(json!({
                "event_code": event.event_code,
                "ledger_id": ledger_id,
                "invoice_number": invoice_number,
                "folio_type": folio_type,
                "post_type": "fnb_banquet",
                "expense_type": "conference",
                "department_code": "FNB",
                "amount": event.total_amount.to_string(),
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Ok(PostEventToLedgerResponse {
        event_id: event.id,
        event_code: event.event_code.clone(),
        ledger_id,
        invoice_number: Some(invoice_number),
        amount: event.total_amount,
        currency: event.currency,
        folio_type,
        post_type: "fnb_banquet".to_string(),
        expense_type: "conference".to_string(),
        department_code: "FNB".to_string(),
        reference_number: Some(event.event_code),
        already_posted: false,
    })
}

// =============================================================================
// Public Guest Portal Events Feed
// =============================================================================

pub async fn list_public_guest_events(pool: &DbPool) -> Result<Vec<PublicGuestEvent>, ApiError> {
    Repo::list_public_guest_events(pool).await
}
