//! Room service workflows
//!
//! Business logic (branching, permission checks, audit calls) for the room
//! domain. SQL text and row mapping live in `repositories::rooms_queries`.

use super::queries as rq;
use crate::core::auth::AuthService;
use crate::core::db::{DbPool, DbTransaction};
use crate::core::error::ApiError;
use crate::core::middleware::{
    check_permission, require_any_permission_helper, require_permission_helper,
};
use crate::models::*;
use crate::services::audit::AuditLog;
use crate::utils::sanitization::Sanitizer;
use axum::{
    extract::{Multipart, Path, Query, State},
    http::HeaderMap,
    response::Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use std::fs;
use std::path::PathBuf;

/// Deletes a file previously stored under the public room-image directory.
/// `path` comes from the database, so it is treated as untrusted: only
/// `/uploads/room-types/<file>` values with a bare filename are touched.
fn delete_public_room_image(path: &str) {
    let Some(name) = path.strip_prefix(ROOM_IMAGE_URL_PREFIX) else {
        return;
    };
    let name = name.strip_prefix('/').unwrap_or(name);
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return;
    }
    let _ = fs::remove_file(PathBuf::from(ROOM_IMAGE_UPLOAD_DIR).join(name));
}

const ROOM_IMAGE_UPLOAD_DIR: &str = "uploads/public/room-types";
const ROOM_IMAGE_URL_PREFIX: &str = "/uploads/room-types";
pub(crate) const MAX_ROOM_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// JPEG/PNG/WebP only — sniffs magic bytes, never trusts the declared type.
fn room_image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// Pull the `file` field out of a room-image upload, streaming in chunks and
/// aborting past the size cap. The route raises axum's `DefaultBodyLimit` to
/// the same cap; reading chunks (rather than `field.bytes()`) keeps a large
/// upload from being buffered wholesale and yields the size-specific message.
async fn image_upload_bytes(mut multipart: Multipart) -> Result<Vec<u8>, ApiError> {
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|_| ApiError::BadRequest("Unable to read image upload.".to_string()))?
    {
        if field.name() == Some("file") {
            let mut bytes = Vec::new();
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|_| ApiError::BadRequest("Unable to read image upload.".to_string()))?
            {
                if bytes.len() + chunk.len() > MAX_ROOM_IMAGE_BYTES {
                    return Err(ApiError::BadRequest(
                        "Image file size must be between 1 byte and 10MB".to_string(),
                    ));
                }
                bytes.extend_from_slice(&chunk);
            }
            return Ok(bytes);
        }
    }
    Err(ApiError::BadRequest(
        "Select an image file to upload.".to_string(),
    ))
}

/// POST /room-types/{id}/images — stores a staff-uploaded photo under the
/// public uploads directory and appends its URL to `room_types.images`.
pub async fn upload_room_type_image_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    multipart: Multipart,
) -> Result<Json<RoomType>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:manage").await?;
    // Fail fast on a missing type — a 404 here never touches the filesystem.
    rq::fetch_room_type_by_id(&pool, id).await?;
    let bytes = image_upload_bytes(multipart).await?;
    if bytes.is_empty() {
        return Err(ApiError::BadRequest(
            "Image file size must be between 1 byte and 10MB".to_string(),
        ));
    }
    let extension = room_image_extension(&bytes).ok_or_else(|| {
        ApiError::BadRequest("Image must be a JPEG, PNG, or WebP file.".to_string())
    })?;
    let sanitized = crate::utils::image_sanitize::sanitize_uploaded_image(&bytes)
        .map_err(ApiError::BadRequest)?;
    let directory = PathBuf::from(ROOM_IMAGE_UPLOAD_DIR);
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|_| ApiError::Internal("Unable to prepare image storage.".to_string()))?;
    let filename = format!("{}.{}", uuid::Uuid::new_v4(), extension);
    let disk_path = directory.join(&filename);
    tokio::fs::write(&disk_path, &sanitized)
        .await
        .map_err(|_| ApiError::Internal("Unable to save the image.".to_string()))?;
    let url_path = format!("{}/{}", ROOM_IMAGE_URL_PREFIX, filename);
    if let Err(error) = rq::append_room_type_image(&pool, id, &url_path).await {
        let _ = tokio::fs::remove_file(&disk_path).await;
        return Err(error);
    }
    let room_type = rq::fetch_room_type_by_id(&pool, id).await?;
    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_type_image_added",
            resource_type: "room_type",
            resource_id: Some(id),
            details: Some(serde_json::json!({ "path": url_path })),
            ..Default::default()
        },
    )
    .await;
    Ok(Json(room_type))
}

fn normalize_transition_permission(permission: &str) -> &str {
    match permission {
        "housekeeping" => "housekeeping:update",
        value => value,
    }
}

async fn enforce_transition_permission(
    pool: &DbPool,
    user_id: i64,
    from_status: Option<&str>,
    to_status: &str,
) -> Result<(), ApiError> {
    let Some(from_status) = from_status else {
        return Ok(());
    };

    if from_status == to_status {
        return Ok(());
    }

    if let Some(permission) =
        rq::required_transition_permission(pool, from_status, to_status).await?
    {
        check_permission(pool, user_id, normalize_transition_permission(&permission)).await?;
    }

    Ok(())
}

fn date_to_utc(d: NaiveDate) -> Option<DateTime<Utc>> {
    d.and_hms_opt(0, 0, 0)
        .map(|ndt| DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc))
}

pub async fn complete_housekeeping_cleaning_tx(
    tx: &mut DbTransaction<'_>,
    room_id: i64,
    user_id: i64,
    notes: Option<&str>,
) -> Result<String, ApiError> {
    let current_status = rq::room_status(&mut **tx, room_id).await?;
    let current_status =
        current_status.ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;

    if !matches!(
        current_status.as_str(),
        "dirty" | "cleaning" | "reserved_dirty"
    ) {
        return Err(ApiError::BadRequest(format!(
            "Cannot complete cleaning while room is {}",
            current_status
        )));
    }

    // A clean room is held for a guest arriving today (or an arrival that is
    // already due); otherwise it is available. A future stay does not hold the
    // room yet, even when the room was reserved_dirty for it.
    let reservation = rq::arrival_hold(&mut **tx, room_id).await?;
    let (target_status, auto_reserved_dates): (String, Option<(NaiveDate, NaiveDate)>) =
        match reservation {
            Some((_booking_id, check_in, check_out)) => {
                ("reserved".to_string(), Some((check_in, check_out)))
            }
            None => {
                let active_booking = rq::has_active_booking(&mut **tx, room_id).await?;
                if active_booking {
                    return Err(ApiError::BadRequest(
                        "Cannot mark room available while there is an active booking.".to_string(),
                    ));
                }
                ("available".to_string(), None)
            }
        };

    let (reserved_start, reserved_end) = match auto_reserved_dates {
        Some((check_in, check_out)) => (date_to_utc(check_in), date_to_utc(check_out)),
        None => (None, None),
    };

    let status_notes = if target_status == "available" {
        Some(format!(
            "{} [via update_room_status]",
            notes.unwrap_or("Housekeeping completed")
        ))
    } else {
        notes
            .map(str::to_string)
            .or_else(|| Some("Housekeeping completed".to_string()))
    };

    rq::update_room_status_with_dates(
        &mut **tx,
        rq::RoomStatusUpdateValues {
            target_status: &target_status,
            notes,
            status_notes: &status_notes,
            reserved_start,
            reserved_end,
            maintenance_start: None,
            maintenance_end: None,
            cleaning_start: None,
            cleaning_end: Some(Utc::now()),
            room_id,
        },
    )
    .await?;

    rq::touch_last_cleaned_at_tx(tx, room_id).await?;

    // Record the status-change event. This is best-effort audit bookkeeping and
    // must not fail the cleaning-completion transaction; the repository call
    // wraps it in a SAVEPOINT so a failure can't poison the parent tx (see
    // lessons.md 2026-07-10b).
    let event_note = format!("Status changed to: {}", target_status);
    rq::insert_room_status_event_best_effort_tx(tx, room_id, event_note, user_id).await?;

    Ok(target_status)
}

pub async fn get_rooms_handler(
    State(pool): State<DbPool>,
) -> Result<Json<Vec<RoomWithRating>>, ApiError> {
    let rooms = rq::fetch_rooms(&pool).await?;
    Ok(Json(rooms))
}

pub async fn search_rooms_handler(
    State(pool): State<DbPool>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Vec<RoomWithRating>>, ApiError> {
    // Parse date range if provided for availability check
    let check_in: Option<NaiveDate> = query
        .check_in_date
        .as_ref()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let check_out: Option<NaiveDate> = query
        .check_out_date
        .as_ref()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let room_type = query.room_type.as_deref().filter(|s| !s.trim().is_empty());
    let max_price = query.max_price;

    let rooms = if let (Some(ci), Some(co)) = (check_in, check_out) {
        rq::search_rooms_with_dates(
            &pool,
            ci,
            co,
            query.exclude_booking_id,
            room_type.map(str::trim),
            max_price,
        )
        .await?
    } else {
        rq::search_rooms_no_dates(&pool, room_type.map(str::trim), max_price).await?
    };

    Ok(Json(rooms))
}

pub async fn update_room_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Path(room_id): Path<i64>,
    Json(input): Json<RoomUpdateInput>,
) -> Result<Json<Room>, ApiError> {
    if input.price_per_night.is_some() || input.custom_price.is_some() {
        check_permission(&pool, user_id, "rooms:manage").await?;
    }
    let existing = rq::fetch_existing_room_for_update(&pool, room_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;

    let connecting_room_change = if input.clear_connecting_room == Some(true) {
        Some(None)
    } else {
        input.connecting_room_id
    };

    let has_any_change = input.room_number.is_some()
        || input.room_type.is_some()
        || input.room_type_id.is_some()
        || input.price_per_night.is_some()
        || input.custom_price.is_some()
        || input.available.is_some()
        || input.notes.is_some()
        || input.status_notes.is_some()
        || input.is_smoking.is_some()
        || input.floor.is_some()
        || input.building.is_some()
        || input.wing.is_some()
        || input.bed_override.is_some()
        || input.is_accessible.is_some()
        || input.has_view.is_some()
        || input.view_type.is_some()
        || input.is_active.is_some()
        || connecting_room_change.is_some();

    if !has_any_change {
        return Ok(Json(Room {
            id: existing.id,
            room_number: existing.room_number,
            room_type: existing.room_type,
            price_per_night: existing.price_per_night,
            available: existing.available,
            description: existing.description,
            max_occupancy: existing.max_occupancy,
            status: existing.status,
            created_at: existing.created_at,
            updated_at: existing.updated_at,
            notes: existing.notes,
            is_smoking: existing.is_smoking,
            floor: existing.floor,
            building: existing.building,
            wing: existing.wing,
            bed_override: existing.bed_override,
            is_accessible: existing.is_accessible,
            has_view: existing.has_view,
            view_type: existing.view_type,
            connecting_room_id: existing.connecting_room_id,
            last_cleaned_at: existing.last_cleaned_at,
            last_inspected_at: existing.last_inspected_at,
            status_notes: existing.status_notes,
            custom_price: existing.custom_price,
            is_active: existing.is_active,
        }));
    }

    let room_number = match &input.room_number {
        Some(rn) => {
            let clean = Sanitizer::sanitize_text(rn).trim().to_string();
            if clean.is_empty() {
                return Err(ApiError::BadRequest(
                    "room_number cannot be empty".to_string(),
                ));
            }
            clean
        }
        None => existing.room_number.clone(),
    };

    let room_type_id = if let Some(rt_id) = input.room_type_id {
        if !rq::room_type_exists(&pool, Some(rt_id)).await? {
            return Err(ApiError::BadRequest("Invalid room_type_id".to_string()));
        }
        rt_id
    } else if let Some(ref rt_name) = input.room_type {
        rq::resolve_room_type_id_by_name_or_code(&pool, rt_name)
            .await?
            .ok_or_else(|| ApiError::BadRequest(format!("Unknown room_type '{}'", rt_name)))?
    } else {
        existing.room_type_id
    };

    let custom_price = input
        .custom_price
        .or(input.price_per_night)
        .map(|p| parse_positive_price("custom_price", p))
        .transpose()?;

    let notes = if let Some(ref n) = input.notes {
        Some(Sanitizer::sanitize_notes(n))
    } else {
        existing.notes.clone()
    };
    let status_notes = if let Some(ref sn) = input.status_notes {
        Some(Sanitizer::sanitize_notes(sn))
    } else {
        existing.status_notes.clone()
    };

    let sanitize_opt = |opt: &Option<String>| -> Option<String> {
        opt.as_deref()
            .map(|s| Sanitizer::sanitize_text(s.trim()))
            .filter(|s| !s.is_empty())
    };
    let building = sanitize_opt(&input.building);
    let wing = sanitize_opt(&input.wing);
    let bed_override = sanitize_opt(&input.bed_override);
    let view_type = sanitize_opt(&input.view_type);

    let new_status = if let Some(avail) = input.available {
        if avail {
            Some("available")
        } else {
            Some("out_of_order")
        }
    } else {
        None
    };

    if new_status == Some("available") {
        let active_booking = rq::has_active_booking(&pool, room_id).await?;
        if active_booking {
            return Err(ApiError::BadRequest(
                "Cannot set room as available for booking while there is an active booking. Please check out the guest first.".to_string()
            ));
        }
    }

    rq::update_room_full_tx(
        &pool,
        rq::RoomFullUpdateValues {
            room_id,
            room_number: &room_number,
            room_type_id,
            custom_price,
            new_status,
            notes: &notes,
            status_notes: &status_notes,
            is_smoking: input.is_smoking,
            floor: input.floor,
            building: &building,
            wing: &wing,
            bed_override: &bed_override,
            is_accessible: input.is_accessible,
            has_view: input.has_view,
            view_type: &view_type,
            is_active: input.is_active,
            connecting_room_change,
        },
    )
    .await?;

    let updated_room = rq::fetch_room_by_id(&pool, room_id).await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_updated",
            resource_type: "room",
            resource_id: Some(updated_room.id),
            details: Some(serde_json::json!({
                "room_number": &updated_room.room_number,
                "floor": updated_room.floor,
                "building": &updated_room.building,
                "wing": &updated_room.wing,
                "bed_override": &updated_room.bed_override,
                "is_accessible": updated_room.is_accessible,
                "has_view": updated_room.has_view,
                "view_type": &updated_room.view_type,
                "connecting_room_id": updated_room.connecting_room_id,
                "is_active": updated_room.is_active,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(updated_room))
}

pub async fn create_room_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Json(input): Json<RoomCreateInput>,
) -> Result<Json<Room>, ApiError> {
    if rq::room_number_exists(&pool, &input.room_number).await? {
        return Err(ApiError::BadRequest(format!(
            "Room number '{}' already exists",
            input.room_number
        )));
    }

    if !rq::room_type_exists(&pool, input.room_type_id).await? {
        return Err(ApiError::BadRequest("Invalid room type".to_string()));
    }

    let _ = parse_positive_price("price_per_night", input.price_per_night)?;
    let custom_price_decimal = input
        .custom_price
        .map(|p| parse_positive_price("custom_price", p))
        .transpose()?;

    let room_id = rq::insert_room(
        &pool,
        rq::RoomInsertValues {
            room_number: &input.room_number,
            room_type_id: input.room_type_id,
            floor: input.floor,
            building: &input.building,
            custom_price: custom_price_decimal,
            is_accessible: input.is_accessible.unwrap_or(false),
            is_smoking: input.is_smoking.unwrap_or(false),
        },
    )
    .await?;

    let created_room = rq::fetch_room_by_id(&pool, room_id).await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_created",
            resource_type: "room",
            resource_id: Some(created_room.id),
            details: Some(serde_json::json!({"room_number": &created_room.room_number})),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(created_room))
}

pub async fn delete_room_handler(
    State(pool): State<DbPool>,
    user_id: i64,
    Path(room_id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !rq::room_exists_by_id(&pool, room_id).await? {
        return Err(ApiError::NotFound("Room not found".to_string()));
    }

    // Only block deletion if there are currently checked-in guests
    if rq::room_has_active_checked_in_booking(&pool, room_id).await? {
        return Err(ApiError::BadRequest(
            "Cannot delete room with a guest currently checked in. Please complete the checkout first.".to_string()
        ));
    }

    // Delete all bookings associated with this room (past, pending, confirmed, voided),
    // then status change logs, then the room itself.
    rq::delete_room_cascade(&pool, room_id).await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_deleted",
            resource_type: "room",
            resource_id: Some(room_id),
            details: None,
            ..Default::default()
        },
    )
    .await;

    Ok(Json(serde_json::json!({
        "success": true,
        "message": "Room and associated bookings deleted successfully"
    })))
}

pub async fn get_room_types_handler(
    State(pool): State<DbPool>,
) -> Result<Json<Vec<RoomType>>, ApiError> {
    let room_types = rq::fetch_active_room_types(&pool).await?;
    Ok(Json(room_types))
}

pub async fn get_all_room_types_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<RoomType>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let room_types = rq::fetch_all_room_types(&pool).await?;
    Ok(Json(room_types))
}

pub async fn get_room_type_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomType>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let room_type = rq::fetch_room_type_by_id(&pool, id).await?;
    Ok(Json(room_type))
}

pub async fn create_room_type_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<RoomTypeCreateInput>,
) -> Result<Json<RoomType>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:write").await?;

    // Convert f64 prices to Decimal for proper binding to DECIMAL columns
    let base_price_decimal = parse_positive_price("base_price", input.base_price)?;
    let weekday_rate_decimal = input
        .weekday_rate
        .map(|v| parse_positive_price("weekday_rate", v))
        .transpose()?;
    let weekend_rate_decimal = input
        .weekend_rate
        .map(|v| parse_positive_price("weekend_rate", v))
        .transpose()?;
    let extra_bed_charge_decimal =
        parse_non_negative_price("extra_bed_charge", input.extra_bed_charge.unwrap_or(0.0))?;

    let room_type_id = rq::insert_room_type(
        &pool,
        rq::NewRoomType {
            name: &input.name,
            code: &input.code,
            description: &input.description,
            base_price: base_price_decimal,
            weekday_rate: weekday_rate_decimal,
            weekend_rate: weekend_rate_decimal,
            max_occupancy: input.max_occupancy.unwrap_or(2),
            bed_type: &input.bed_type,
            bed_count: input.bed_count.unwrap_or(1),
            allows_extra_bed: input.allows_extra_bed.unwrap_or(false),
            max_extra_beds: input.max_extra_beds.unwrap_or(0),
            extra_bed_charge: extra_bed_charge_decimal,
            sort_order: input.sort_order.unwrap_or(0),
        },
    )
    .await?;

    // Fetch the created room type
    let room_type = rq::fetch_room_type_by_id(&pool, room_type_id).await?;

    // Audit log: room type created
    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_type_created",
            resource_type: "room_type",
            resource_id: Some(room_type.id),
            details: Some(serde_json::json!({
                "name": room_type.name,
                "code": room_type.code,
                "base_price": input.base_price
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(room_type))
}

fn is_safe_bare_room_image_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn is_safe_salim_inn_asset_path(rel: &str) -> bool {
    !rel.is_empty()
        && rel.len() <= 255
        && !rel.contains("..")
        && !rel.contains('\\')
        && !rel
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
        && rel.split('/').all(|seg| !seg.is_empty() && seg != ".")
}

/// Validates room-type photo references before persisting to `room_types.images`.
/// Accepts `/uploads/room-types/<filename>`, bundled `/salim-inn/<path>`, or `https://` URLs.
pub(crate) fn validate_room_type_images(images: &[String]) -> Result<Vec<String>, ApiError> {
    let mut validated = Vec::with_capacity(images.len());
    for raw in images {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("/uploads/room-types/")
            && is_safe_bare_room_image_name(rest)
        {
            validated.push(trimmed.to_string());
        } else if let Some(rest) = trimmed.strip_prefix("/salim-inn/")
            && is_safe_salim_inn_asset_path(rest)
        {
            validated.push(trimmed.to_string());
        } else if trimmed.to_ascii_lowercase().starts_with("https://")
            && let Some(clean_url) =
                crate::utils::sanitization::Sanitizer::sanitize_http_url(trimmed)
        {
            validated.push(clean_url);
        } else {
            return Err(ApiError::BadRequest(
                "Room type image entries must be /uploads/room-types/<file>, /salim-inn/<path>, or https:// URLs"
                    .to_string(),
            ));
        }
    }
    Ok(validated)
}

fn parse_positive_price(field: &str, value: f64) -> Result<Decimal, ApiError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(ApiError::BadRequest(format!(
            "{field} must be a finite positive amount"
        )));
    }
    let decimal = Decimal::from_f64_retain(value)
        .ok_or_else(|| ApiError::BadRequest(format!("Invalid {field} amount")))?;
    if decimal <= Decimal::ZERO {
        return Err(ApiError::BadRequest(format!(
            "{field} must be greater than zero"
        )));
    }
    Ok(decimal)
}

fn parse_non_negative_price(field: &str, value: f64) -> Result<Decimal, ApiError> {
    if !value.is_finite() || value < 0.0 {
        return Err(ApiError::BadRequest(format!(
            "{field} must be a finite non-negative amount"
        )));
    }
    Decimal::from_f64_retain(value)
        .ok_or_else(|| ApiError::BadRequest(format!("Invalid {field} amount")))
}

fn sanitize_json_strings(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::String(s) => serde_json::Value::String(Sanitizer::sanitize_text(&s)),
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.into_iter().map(sanitize_json_strings).collect())
        }
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.into_iter()
                .map(|(k, v)| (Sanitizer::sanitize_text(&k), sanitize_json_strings(v)))
                .collect(),
        ),
        other => other,
    }
}

pub async fn update_room_type_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<RoomTypeUpdateInput>,
) -> Result<Json<RoomType>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:manage").await?;
    let validated_images = input
        .images
        .as_deref()
        .map(validate_room_type_images)
        .transpose()?;

    // Convert f64 prices/measurements to Decimal for proper binding to DECIMAL columns
    let base_price_decimal = input
        .base_price
        .map(|v| parse_positive_price("base_price", v))
        .transpose()?;
    let weekday_rate_decimal = input
        .weekday_rate
        .map(|v| parse_positive_price("weekday_rate", v))
        .transpose()?;
    let weekend_rate_decimal = input
        .weekend_rate
        .map(|v| parse_positive_price("weekend_rate", v))
        .transpose()?;
    let extra_bed_charge_decimal = input
        .extra_bed_charge
        .map(|v| parse_non_negative_price("extra_bed_charge", v))
        .transpose()?;
    let keycard_deposit_decimal = input
        .keycard_deposit_amount
        .map(|v| parse_non_negative_price("keycard_deposit_amount", v))
        .transpose()?;
    let service_charge_decimal = input
        .service_charge_percentage
        .map(|v| {
            if !v.is_finite() || !(0.0..=100.0).contains(&v) {
                return Err(ApiError::BadRequest(
                    "service_charge_percentage must be between 0 and 100".to_string(),
                ));
            }
            parse_non_negative_price("service_charge_percentage", v)
        })
        .transpose()?;
    let size_sqm_decimal = input
        .size_sqm
        .map(|v| parse_non_negative_price("size_sqm", v))
        .transpose()?;
    let size_sqft_decimal = input
        .size_sqft
        .map(|v| parse_non_negative_price("size_sqft", v))
        .transpose()?;

    let sanitized_name = input
        .name
        .as_deref()
        .map(|s| Sanitizer::sanitize_text(s.trim()));
    let sanitized_code = input
        .code
        .as_deref()
        .map(|s| Sanitizer::sanitize_text(s.trim()));
    let sanitized_description = input.description.as_deref().map(Sanitizer::sanitize_notes);
    let sanitized_bed_type = input
        .bed_type
        .as_deref()
        .map(|s| Sanitizer::sanitize_text(s.trim()));
    let sanitized_floor_range = input
        .floor_range
        .as_deref()
        .map(|s| Sanitizer::sanitize_text(s.trim()));
    let sanitized_features = input.features.clone().map(sanitize_json_strings);
    let sanitized_captions = input.image_captions.clone().map(sanitize_json_strings);
    if let Some(ref captions) = sanitized_captions
        && !captions.is_object()
    {
        return Err(ApiError::BadRequest(
            "image_captions must be a JSON object".to_string(),
        ));
    }

    // Snapshot the current list so files dropped by this update can be
    // removed from disk afterwards.
    let before_images = if validated_images.is_some() {
        rq::fetch_room_type_by_id(&pool, id).await?.images
    } else {
        Vec::new()
    };

    rq::update_room_type(
        &pool,
        id,
        rq::RoomTypeUpdate {
            name: &sanitized_name,
            code: &sanitized_code,
            description: &sanitized_description,
            base_price: base_price_decimal,
            weekday_rate: weekday_rate_decimal,
            weekend_rate: weekend_rate_decimal,
            max_occupancy: input.max_occupancy,
            bed_type: &sanitized_bed_type,
            bed_count: input.bed_count,
            allows_extra_bed: input.allows_extra_bed,
            max_extra_beds: input.max_extra_beds,
            extra_bed_charge: extra_bed_charge_decimal,
            keycard_deposit_amount: keycard_deposit_decimal,
            service_charge_percentage: service_charge_decimal,
            size_sqm: size_sqm_decimal,
            size_sqft: size_sqft_decimal,
            floor_range: &sanitized_floor_range,
            features: &sanitized_features,
            is_active: input.is_active,
            sort_order: input.sort_order,
            images: &validated_images,
            image_captions: &sanitized_captions,
        },
    )
    .await?;

    // Fetch the updated room type
    let room_type = rq::fetch_room_type_by_id(&pool, id).await?;

    if let Some(new_images) = &validated_images {
        for removed in before_images.iter().filter(|p| !new_images.contains(p)) {
            if !rq::is_room_type_image_referenced_elsewhere(&pool, id, removed).await? {
                delete_public_room_image(removed);
            }
        }
    }

    // Audit log: room type updated
    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_type_updated",
            resource_type: "room_type",
            resource_id: Some(id),
            details: Some(serde_json::json!({
                "name": room_type.name,
                "code": room_type.code,
                "is_active": room_type.is_active,
                "changes": input
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(room_type))
}

pub async fn delete_room_type_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:write").await?;

    // Get room type info before deletion for audit log
    let room_type_info = rq::room_type_name_and_code(&pool, id).await?;

    // Check if any rooms use this room type
    let room_count = rq::count_rooms_by_type(&pool, id).await?;

    if room_count > 0 {
        return Err(ApiError::BadRequest(format!(
            "Cannot delete room type: {} rooms are using this type. Deactivate it instead.",
            room_count
        )));
    }

    rq::delete_room_type(&pool, id).await?;

    // Audit log: room type deleted
    if let Some((name, code)) = room_type_info {
        let _ = AuditLog::log_event(
            &pool,
            AuditEvent {
                user_id: Some(user_id),
                action: "room_type_deleted",
                resource_type: "room_type",
                resource_id: Some(id),
                details: Some(serde_json::json!({
                    "name": name,
                    "code": code
                })),
                ..Default::default()
            },
        )
        .await;
    }

    Ok(Json(serde_json::json!({
        "success": true,
        "message": "Room type deleted successfully"
    })))
}

pub async fn update_room_status_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<RoomStatusUpdateInput>,
) -> Result<Json<Room>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;
    let room = transition_room_status_inner(&pool, user_id, room_id, &input).await?;
    Ok(Json(room))
}

pub async fn bulk_room_status_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<BulkRoomStatusInput>,
) -> Result<Json<BulkRoomStatusResult>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;
    if input.room_ids.is_empty() {
        return Err(ApiError::BadRequest(
            "room_ids must contain at least one room id".to_string(),
        ));
    }
    if input.room_ids.len() > 200 {
        return Err(ApiError::BadRequest(
            "room_ids cannot exceed 200 rooms per bulk request".to_string(),
        ));
    }

    let valid_statuses = [
        "available",
        "occupied",
        "maintenance",
        "out_of_order",
        "reserved",
        "reserved_dirty",
        "dirty",
        "cleaning",
        "clean",
    ];
    if !valid_statuses.contains(&input.status.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "Invalid status. Must be one of: {:?}",
            valid_statuses
        )));
    }

    let mut seen = std::collections::HashSet::new();
    let room_ids: Vec<i64> = input
        .room_ids
        .iter()
        .copied()
        .filter(|id| seen.insert(*id))
        .collect();

    let notes = input
        .notes
        .as_deref()
        .map(Sanitizer::sanitize_notes)
        .filter(|s| !s.trim().is_empty());
    let reason = input
        .reason
        .as_deref()
        .map(Sanitizer::sanitize_notes)
        .filter(|s| !s.trim().is_empty());

    let mut succeeded = Vec::new();
    let mut failed = Vec::new();
    for room_id in room_ids {
        let single = RoomStatusUpdateInput {
            status: input.status.clone(),
            reason: reason.clone(),
            notes: notes.clone(),
            reserved_start_date: None,
            reserved_end_date: None,
            maintenance_start_date: None,
            maintenance_end_date: None,
            cleaning_start_date: None,
            cleaning_end_date: None,
            target_room_id: None,
            booking_id: None,
            guest_id: None,
            reward_id: None,
        };
        match transition_room_status_inner(&pool, user_id, room_id, &single).await {
            Ok(_) => succeeded.push(room_id),
            Err(e) => failed.push(BulkRoomStatusFailure {
                room_id,
                error: e.to_string(),
            }),
        }
    }

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "rooms_bulk_status_changed",
            resource_type: "room",
            resource_id: None,
            details: Some(serde_json::json!({
                "target_status": &input.status,
                "succeeded": &succeeded,
                "failed_count": failed.len(),
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(BulkRoomStatusResult {
        status: input.status,
        succeeded,
        failed,
    }))
}

async fn transition_room_status_inner(
    pool: &DbPool,
    user_id: i64,
    room_id: i64,
    input: &RoomStatusUpdateInput,
) -> Result<Room, ApiError> {
    let valid_statuses = [
        "available",
        "occupied",
        "maintenance",
        "out_of_order",
        "reserved",
        "reserved_dirty",
        "dirty",
        "cleaning",
        "clean",
    ];
    if !valid_statuses.contains(&input.status.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "Invalid status. Must be one of: {:?}",
            valid_statuses
        )));
    }

    // Map "clean" to "available" for consistency
    let mut target_status = if input.status == "clean" {
        "available".to_string()
    } else {
        input.status.clone()
    };

    // Get current status to check if we're transitioning from a protected status
    let current_status_check = rq::room_status(pool, room_id).await?;
    if current_status_check.is_none() {
        return Err(ApiError::NotFound("Room not found".to_string()));
    }

    // If transitioning from dirty/cleaning/maintenance to available, we need to include
    // the magic marker in status_notes to bypass the database trigger protection
    let needs_bypass_marker = current_status_check
        .as_ref()
        .map(|s| {
            [
                "dirty",
                "cleaning",
                "reserved_dirty",
                "maintenance",
                "out_of_order",
            ]
            .contains(&s.as_str())
        })
        .unwrap_or(false)
        && target_status == "available";

    let status_notes = if needs_bypass_marker {
        Some(format!(
            "{} [via update_room_status]",
            input.notes.as_deref().unwrap_or("Status updated")
        ))
    } else {
        input.notes.clone()
    };

    let current_status = rq::room_status(pool, room_id).await?;

    // When auto-flipping "available" -> "reserved" below, remember the
    // reservation so we can stamp the room's reservation window.
    let mut auto_reserved_dates: Option<(NaiveDate, NaiveDate)> = None;

    if target_status == "dirty" {
        let reservation = rq::arrival_hold(pool, room_id).await?;

        if let Some((_booking_id, check_in, check_out)) = reservation {
            target_status = "reserved_dirty".to_string();
            auto_reserved_dates = Some((check_in, check_out));
        }
    }

    if target_status == "available" {
        let active_booking = rq::has_active_booking(pool, room_id).await?;

        if active_booking {
            return Err(ApiError::BadRequest(
                "Cannot change room to available status while there is an active booking. Please check out the guest first.".to_string()
            ));
        }

        let reservation = rq::arrival_hold(pool, room_id).await?;

        if let Some((_booking_id, check_in, check_out)) = reservation {
            target_status = "reserved".to_string();
            auto_reserved_dates = Some((check_in, check_out));
        }
    }

    if target_status == "reserved" && auto_reserved_dates.is_none() {
        if input.booking_id.is_none() {
            return Err(ApiError::BadRequest(
                "Cannot reserve a room directly. Please create a booking with guest details first. Use the 'Book Room' or 'Walk-in Check-in' option instead.".to_string()
            ));
        }

        let booking_valid =
            rq::booking_valid_for_reservation(pool, input.booking_id, room_id).await?;

        if !booking_valid {
            return Err(ApiError::BadRequest(
                "Invalid booking_id or booking is not for this room.".to_string(),
            ));
        }
    }

    rq::validate_room_status_transition(pool, room_id, target_status.as_str(), user_id).await?;

    enforce_transition_permission(
        pool,
        user_id,
        current_status.as_deref(),
        target_status.as_str(),
    )
    .await?;

    let parse_datetime = |s: &Option<String>| -> Option<DateTime<Utc>> {
        s.as_ref().and_then(|date_str| {
            if date_str.is_empty() {
                return None;
            }
            if let Ok(dt) = DateTime::parse_from_rfc3339(date_str) {
                return Some(dt.with_timezone(&Utc));
            }
            if let Ok(nd) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") {
                return nd
                    .and_hms_opt(0, 0, 0)
                    .map(|ndt| DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc));
            }
            None
        })
    };

    let (reserved_start, reserved_end) = match auto_reserved_dates {
        Some((check_in, check_out)) => (date_to_utc(check_in), date_to_utc(check_out)),
        None => (
            parse_datetime(&input.reserved_start_date),
            parse_datetime(&input.reserved_end_date),
        ),
    };
    let maintenance_start = parse_datetime(&input.maintenance_start_date);
    let maintenance_end = parse_datetime(&input.maintenance_end_date);
    let cleaning_start = parse_datetime(&input.cleaning_start_date);
    let cleaning_end = parse_datetime(&input.cleaning_end_date);

    rq::update_room_status_with_dates(
        pool,
        rq::RoomStatusUpdateValues {
            target_status: &target_status,
            notes: input.notes.as_deref(),
            status_notes: &status_notes,
            reserved_start,
            reserved_end,
            maintenance_start,
            maintenance_end,
            cleaning_start,
            cleaning_end,
            room_id,
        },
    )
    .await?;

    if matches!(target_status.as_str(), "dirty" | "reserved_dirty") {
        rq::ensure_pending_cleaning_task(pool, room_id, user_id, input.notes.as_deref()).await?;
    }

    // Record ALL status transitions in `room_history`.
    let history_start = reserved_start.or(maintenance_start).or(cleaning_start);
    let history_end = reserved_end.or(maintenance_end).or(cleaning_end);
    let history_notes = input.notes.clone().or_else(|| input.reason.clone());
    let _ = rq::insert_room_history(
        pool,
        rq::RoomHistoryValues {
            room_id,
            from_status: &current_status,
            to_status: &target_status,
            start: history_start,
            end: history_end,
            user_id,
            notes: &history_notes,
        },
    )
    .await;

    let _ = rq::insert_room_status_event(
        pool,
        room_id,
        format!("Status changed to: {}", target_status),
        user_id,
    )
    .await;

    let room = rq::fetch_room_by_id(pool, room_id).await?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_status_changed",
            resource_type: "room",
            resource_id: Some(room_id),
            details: Some(serde_json::json!({
                "room_number": room.room_number,
                "from_status": current_status,
                "to_status": target_status,
                "notes": input.notes
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(room)
}

pub async fn end_maintenance_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<Room>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;

    let current_status = rq::room_status(&pool, room_id).await?;

    let current_status =
        current_status.ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;
    let status = &current_status;
    if status == "available" {
        rq::clear_maintenance_dates(&pool, room_id).await?;

        let room = rq::fetch_room_by_id(&pool, room_id).await?;
        return Ok(Json(room));
    }

    if status == "occupied" {
        return Err(ApiError::BadRequest(
            "Cannot clear status for occupied room. Please check out the guest first.".to_string(),
        ));
    }

    if matches!(status.as_str(), "dirty" | "cleaning" | "reserved_dirty") {
        return Err(ApiError::BadRequest(format!(
            "Room is not in maintenance status (current status: {})",
            status
        )));
    }

    let next_status = rq::next_room_status(&pool, room_id).await?;
    rq::end_maintenance_set_available(&pool, &next_status, room_id).await?;

    let status_label = current_status.clone();

    let _ = rq::insert_room_status_event(
        &pool,
        room_id,
        format!("Ended {} - Room now {}", status_label, next_status),
        user_id,
    )
    .await;

    let room = rq::fetch_room_by_id(&pool, room_id).await?;

    // Audit log: maintenance ended
    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "maintenance_ended",
            resource_type: "room",
            resource_id: Some(room_id),
            details: Some(serde_json::json!({
                "room_number": room.room_number,
                "from_status": status_label,
                "to_status": next_status
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(room))
}

pub async fn end_cleaning_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;

    let current_status = rq::room_status(&pool, room_id).await?;

    if let Some(status) = &current_status {
        if status != "cleaning" {
            return Err(ApiError::BadRequest(format!(
                "Room is not in cleaning status. Current status: {}. Only rooms in 'cleaning' status can be marked as cleaned.",
                status
            )));
        }
    } else {
        return Err(ApiError::NotFound("Room not found".to_string()));
    }

    let next_status = rq::next_room_status(&pool, room_id).await?;

    rq::end_cleaning_update(&pool, &next_status, room_id).await?;

    let _ = rq::insert_room_status_event(
        &pool,
        room_id,
        format!("Cleaning completed - Room now {}", next_status),
        user_id,
    )
    .await;

    // Get room number for audit log
    let room_number = rq::room_number(&pool, room_id)
        .await
        .unwrap_or_else(|_| format!("{}", room_id));

    // Audit log: cleaning completed
    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "cleaning_completed",
            resource_type: "room",
            resource_id: Some(room_id),
            details: Some(serde_json::json!({
                "room_number": room_number,
                "from_status": "cleaning",
                "to_status": next_status
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(serde_json::json!({
        "success": true,
        "room_id": room_id,
        "previous_status": "cleaning",
        "new_status": next_status,
        "message": format!("Room cleaning completed. Status changed to '{}'.", next_status)
    })))
}

pub async fn sync_room_statuses_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;

    let synced = rq::sync_all_room_statuses(&pool, user_id).await?;

    let changes: Vec<serde_json::Value> = synced
        .iter()
        .map(|c| {
            serde_json::json!({
                "room_id": c.room_id,
                "room_number": c.room_number,
                "old_status": c.old_status,
                "new_status": c.new_status,
            })
        })
        .collect();

    // Audit log: bulk room-status sync
    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_statuses_synced",
            resource_type: "room",
            resource_id: None,
            details: Some(serde_json::json!({
                "synced_count": changes.len(),
                "changes": changes.clone(),
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(serde_json::json!({
        "success": true,
        "synced_count": changes.len(),
        "changes": changes.clone(),
        "message": if !changes.is_empty() {
            format!("Successfully synchronized {} room(s)", changes.len())
        } else {
            "All room statuses are already consistent".to_string()
        }
    })))
}

pub async fn execute_room_change_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:update").await?;

    let target_id: i64 = input
        .get("target_room_id")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .ok_or_else(|| ApiError::BadRequest("Invalid target room".to_string()))?;

    let reason = input
        .get("reason")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "Room change requested".to_string());

    // Optional re-price applied inside the same transaction — omitted means
    // the booking keeps its current rate and override columns.
    let room_rate_override = input
        .get("room_rate_override")
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
        })
        .and_then(Decimal::from_f64_retain)
        .filter(|d| *d > Decimal::ZERO);

    // Prevent changing to the same room
    if room_id == target_id {
        return Err(ApiError::BadRequest(
            "Cannot change to the same room".to_string(),
        ));
    }

    // Find the currently active booking for this room
    // Priority: checked_in first, then confirmed bookings that are currently active
    let booking = rq::active_booking_for_room(&pool, room_id).await?;

    let (booking_id, guest_id) = booking.ok_or_else(||
        ApiError::BadRequest("No active booking found for this room. The room must have a guest currently checked in or a confirmed booking for today.".to_string())
    )?;

    // Check target room exists and is available using dynamic status computation
    // This matches the logic used in get_rooms_handler for consistency
    let target_room = rq::target_room_status(&pool, target_id).await?;

    let (target_status, target_active, _) =
        target_room.ok_or_else(|| ApiError::BadRequest("Target room not found".to_string()))?;

    if !target_active {
        return Err(ApiError::BadRequest(
            "Target room is not active".to_string(),
        ));
    }

    if target_status != "available" {
        return Err(ApiError::BadRequest(format!(
            "Target room is not available (current status: {})",
            target_status
        )));
    }

    // Get room numbers for the history notes
    let from_room_number = rq::room_number(&pool, room_id).await?;
    let to_room_number = rq::room_number(&pool, target_id).await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    rq::execute_room_change_tx(
        &mut tx,
        rq::RoomChangeValues {
            booking_id,
            room_id,
            target_id,
            guest_id,
            reason: &reason,
            user_id,
            from_room_number: &from_room_number,
            to_room_number: &to_room_number,
            room_rate_override,
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    // Audit log: room change
    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_changed",
            resource_type: "room",
            resource_id: Some(room_id),
            details: Some(serde_json::json!({
                "from_room_id": room_id,
                "from_room_number": from_room_number,
                "to_room_id": target_id,
                "to_room_number": to_room_number,
                "booking_id": booking_id,
                "guest_id": guest_id,
                "reason": reason,
                "room_rate_override": room_rate_override
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(serde_json::json!({
        "success": true,
        "message": "Room change completed successfully",
        "from_room_id": room_id,
        "from_room_number": from_room_number,
        "to_room_id": target_id,
        "to_room_number": to_room_number,
        "booking_id": booking_id,
        "reason": reason
    })))
}

pub async fn get_room_change_history_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "bookings:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let booking_id = params.get("booking_id").and_then(|v| v.parse::<i64>().ok());
    let guest_id = params.get("guest_id").and_then(|v| v.parse::<i64>().ok());
    let room_id = params.get("room_id").and_then(|v| v.parse::<i64>().ok());
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(50)
        .clamp(1, 500);

    let rows = rq::fetch_room_change_history(&pool, booking_id, guest_id, room_id, limit).await?;

    let changes: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": row.id,
                "booking_id": row.booking_id,
                "booking_number": row.booking_number,
                "from_room": {
                    "id": row.from_room_id,
                    "room_number": row.from_room_number,
                    "room_type": row.from_room_type
                },
                "to_room": {
                    "id": row.to_room_id,
                    "room_number": row.to_room_number,
                    "room_type": row.to_room_type
                },
                "guest": {
                    "id": row.guest_id,
                    "name": row.guest_name
                },
                "reason": row.reason,
                "changed_by": {
                    "id": row.changed_by,
                    "name": row.changed_by_name
                },
                "changed_at": row.changed_at
            })
        })
        .collect();

    Ok(Json(changes))
}

pub async fn create_room_event_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<RoomEventInput>,
) -> Result<Json<RoomEvent>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;

    let valid_types = vec!["reserved", "maintenance"];
    if !valid_types.contains(&input.event_type.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "Invalid event type. Must be one of: {:?}",
            valid_types
        )));
    }

    let valid_statuses = vec!["pending", "in_progress", "completed", "void"];
    if !valid_statuses.contains(&input.status.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "Invalid status. Must be one of: {:?}",
            valid_statuses
        )));
    }

    let scheduled_date = if let Some(date_str) = &input.scheduled_date {
        Some(
            crate::utils::date::parse_date_flexible(date_str)
                .map_err(|_| ApiError::BadRequest("Invalid date. Use YYYY-MM-DD".to_string()))?,
        )
    } else {
        None
    };

    let today = crate::core::db::hotel_today(&pool).await?;
    let is_immediate = scheduled_date.is_none_or(|d| d <= today);
    let current_status = rq::room_status(&pool, room_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;
    if input.event_type == "maintenance"
        && input.status != "completed"
        && input.status != "void"
        && is_immediate
        && current_status == "occupied"
    {
        return Err(ApiError::BadRequest(
            "Cannot schedule maintenance while room is occupied".to_string(),
        ));
    }

    let priority = input.priority.as_deref().unwrap_or("normal");

    let valid_priorities = vec!["low", "normal", "high", "urgent"];
    if !valid_priorities.contains(&priority) {
        return Err(ApiError::BadRequest(format!(
            "Invalid priority. Must be one of: {:?}",
            valid_priorities
        )));
    }

    let event = rq::insert_room_event_full(
        &pool,
        rq::RoomEventValues {
            room_id,
            event_type: &input.event_type,
            status: &input.status,
            priority,
            notes: &input.notes,
            scheduled_date,
            user_id,
        },
    )
    .await?;

    if (input.event_type == "cleaning" || input.event_type == "maintenance")
        && input.status != "completed"
        && input.status != "void"
        && is_immediate
        && current_status != "occupied"
    {
        let _ = rq::set_room_status_simple(&pool, &input.event_type, room_id).await;
    }

    Ok(Json(event))
}

/// Permission floor for the room-operations reads (`/rooms/{id}/detailed` and
/// `/rooms/{id}/history`). Either permission opens the endpoint.
///
/// `bookings:read` alone was too narrow: the seeded `housekeeping` role is
/// granted `navigation_room_management:read` — it is *meant* to work the Room
/// Management page — but deliberately holds no bookings permission, so the H6
/// hardening locked the entire role out of room history and the room event
/// dialog. `rooms:read` would be too wide in the other direction: the `guest`
/// role holds it, and re-admitting guests here is exactly the boundary H6
/// closed. `housekeeping:read` is held by admin, manager, receptionist and
/// housekeeping, and by neither `guest` nor `staff`-without-bookings.
const ROOM_OPERATIONS_READ: &[&str] = &["bookings:read", "housekeeping:read"];

pub async fn get_room_detailed_status_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomDetailedStatus>, ApiError> {
    let user_id = require_any_permission_helper(&pool, &headers, ROOM_OPERATIONS_READ).await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    // `current_booking`/`next_booking` are full `BookingWithDetails`: guest
    // name, email and the whole financial state — the same data `bookings:read`
    // guards everywhere else. A caller who only holds `housekeeping:read` gets
    // the room itself (status, cleaning/maintenance windows, the event log, and
    // `reserved_start_date`/`reserved_end_date`, which the status trigger
    // copies from the stay dates) with both booking slots omitted — everything
    // a turnover needs, no guest identity.
    //
    // Omitted rather than blanked on purpose: this stays fail-closed when a
    // field is added to `BookingWithDetails`, where a per-field scrub list
    // would silently start leaking it.
    let may_read_bookings = AuthService::check_permission(&pool, user_id, "bookings:read")
        .await
        .map_err(|error| ApiError::Database(error.to_string()))?;

    let room_row = rq::fetch_room_detailed_status(&pool, room_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;

    let (current_booking, next_booking) = if may_read_bookings {
        (
            rq::fetch_current_booking_for_room(&pool, room_id).await?,
            rq::fetch_next_booking_for_room(&pool, room_id).await?,
        )
    } else {
        (None, None)
    };

    // Query room_events if table exists, otherwise return empty list
    let recent_events = rq::fetch_room_events(&pool, room_id).await;

    let detailed_status = RoomDetailedStatus {
        id: room_row.id,
        room_number: room_row.room_number,
        room_type: room_row.room_type,
        status: room_row.status.unwrap_or_else(|| "available".to_string()),
        available: room_row.available,
        current_booking,
        next_booking,
        recent_events,
        maintenance_notes: room_row.notes,
        last_maintenance_date: room_row.last_cleaned_at,
        next_maintenance_date: room_row.last_inspected_at,
        reserved_start_date: room_row.reserved_start_date,
        reserved_end_date: room_row.reserved_end_date,
        maintenance_start_date: room_row.maintenance_start_date,
        maintenance_end_date: room_row.maintenance_end_date,
        cleaning_start_date: room_row.cleaning_start_date,
        cleaning_end_date: room_row.cleaning_end_date,
        target_room_id: room_row.connecting_room_id,
        status_notes: room_row.status_notes,
        floor: room_row.floor,
        building: room_row.building,
        wing: room_row.wing,
        bed_override: room_row.bed_override,
        is_accessible: room_row.is_accessible,
        has_view: room_row.has_view,
        view_type: room_row.view_type,
        connecting_room_id: room_row.connecting_room_id,
        last_cleaned_at: room_row.last_cleaned_at,
        last_inspected_at: room_row.last_inspected_at,
        custom_price: room_row.custom_price,
        is_active: room_row.is_active,
        is_smoking: room_row.is_smoking,
    };

    Ok(Json(detailed_status))
}

pub async fn get_room_history_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    let actor_id = require_any_permission_helper(&pool, &headers, ROOM_OPERATIONS_READ).await?;
    crate::core::middleware::reject_guest_only(&pool, actor_id).await?;
    let may_read_bookings = AuthService::check_permission(&pool, actor_id, "bookings:read")
        .await
        .map_err(|error| ApiError::Database(error.to_string()))?;

    let history = match rq::fetch_room_history(&pool, room_id).await {
        Ok(rows) => rows,
        Err(ApiError::Database(msg))
            if msg.contains("relation") && msg.contains("does not exist") =>
        {
            return Ok(Json(vec![]));
        }
        Err(e) => return Err(e),
    };

    let history_json: Vec<serde_json::Value> = history
        .iter()
        .map(|row| {
            let changed_at = row.created_at.to_rfc3339();
            serde_json::json!({
                "id": row.id.to_string(),
                "room_id": row.room_id.to_string(),
                "from_status": row.from_status,
                "to_status": row.to_status,
                "start_date": row.start_date.map(|d| d.to_rfc3339()),
                "end_date": row.end_date.map(|d| d.to_rfc3339()),
                "changed_by": row.changed_by.map(|id| id.to_string()),
                "changed_by_username": row.changed_by_username,
                "changed_by_name": row.changed_by_name,
                "changed_at": changed_at,
                "created_at": row.created_at.to_rfc3339(),
                "notes": row.notes,
                "is_auto_generated": row.is_auto_generated,
                "booking_id": if may_read_bookings { row.booking_id } else { None },
                "guest_name": if may_read_bookings { row.guest_name.clone() } else { None },
            })
        })
        .collect();

    Ok(Json(history_json))
}

pub async fn get_room_reviews_handler(
    State(pool): State<DbPool>,
    Path(room_type): Path<String>,
) -> Result<Json<Vec<GuestReview>>, ApiError> {
    let reviews = rq::fetch_room_reviews(&pool, &room_type).await?;
    Ok(Json(reviews))
}

// ==================== OCCUPANCY HANDLERS ====================
// These handlers provide automatic occupancy data derived from active bookings
// No manual input required - all computed from booking status

/// Get all rooms with their current occupancy status
pub async fn get_all_room_occupancy_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<RoomCurrentOccupancy>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let occupancy = rq::fetch_all_room_occupancy(&pool).await?;
    Ok(Json(occupancy))
}

/// Get occupancy for a specific room
pub async fn get_room_occupancy_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomCurrentOccupancy>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let occupancy = rq::fetch_room_occupancy(&pool, room_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;

    Ok(Json(occupancy))
}

/// Get hotel-wide occupancy summary
pub async fn get_hotel_occupancy_summary_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<HotelOccupancySummary>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let summary = rq::fetch_hotel_occupancy_summary(&pool).await?;
    Ok(Json(summary))
}

/// Get occupancy breakdown by room type
pub async fn get_occupancy_by_room_type_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<OccupancyByRoomType>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let occupancy = rq::fetch_occupancy_by_room_type(&pool).await?;
    Ok(Json(occupancy))
}

/// Get rooms with their occupancy combined
pub async fn get_rooms_with_occupancy_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<RoomWithOccupancy>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let rooms_with_occupancy = rq::fetch_rooms_with_occupancy(&pool).await?;
    Ok(Json(rooms_with_occupancy))
}

// ==================== Room blocks (OOO / OOS / holds) ====================

const VALID_BLOCK_TYPES: &[&str] = &[
    "out_of_order",
    "out_of_service",
    "renovation",
    "management_hold",
];

const VALID_BLOCK_STATUSES: &[&str] = &["active", "released"];

pub async fn list_room_blocks_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Query(query): Query<ListRoomBlocksQuery>,
) -> Result<Json<Vec<RoomBlockWithDetails>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    if let Some(status) = query.status.as_deref()
        && !VALID_BLOCK_STATUSES.contains(&status)
    {
        return Err(ApiError::BadRequest(format!(
            "Invalid status filter. Must be one of: {:?}",
            VALID_BLOCK_STATUSES
        )));
    }
    if let Some(block_type) = query.block_type.as_deref()
        && !VALID_BLOCK_TYPES.contains(&block_type)
    {
        return Err(ApiError::BadRequest(format!(
            "Invalid block_type filter. Must be one of: {:?}",
            VALID_BLOCK_TYPES
        )));
    }
    if let (Some(from), Some(to)) = (query.from_date, query.to_date)
        && to < from
    {
        return Err(ApiError::BadRequest(
            "to_date must not be before from_date".to_string(),
        ));
    }

    let blocks = rq::list_room_blocks(&pool, &query).await?;
    Ok(Json(blocks))
}

pub async fn create_room_block_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<CreateRoomBlockInput>,
) -> Result<Json<RoomBlockWithDetails>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;

    if !VALID_BLOCK_TYPES.contains(&input.block_type.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "Invalid block_type. Must be one of: {:?}",
            VALID_BLOCK_TYPES
        )));
    }
    if input.end_date < input.start_date {
        return Err(ApiError::BadRequest(
            "end_date must be on or after start_date".to_string(),
        ));
    }
    let reason = Sanitizer::sanitize_notes(&input.reason).trim().to_string();
    if reason.is_empty() {
        return Err(ApiError::BadRequest(
            "reason is required for a room block".to_string(),
        ));
    }

    rq::find_active_room_by_id(&pool, input.room_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;

    if rq::has_overlapping_booking_for_block(&pool, input.room_id, input.start_date, input.end_date)
        .await?
    {
        return Err(ApiError::Conflict(
            "Room has an active or confirmed booking overlapping the block dates".to_string(),
        ));
    }

    let block = rq::insert_room_block(
        &pool,
        rq::NewRoomBlock {
            room_id: input.room_id,
            block_type: &input.block_type,
            start_date: input.start_date,
            end_date: input.end_date,
            reason: &reason,
            maintenance_ticket_id: input.maintenance_ticket_id,
            user_id,
        },
    )
    .await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_block_created",
            resource_type: "room_block",
            resource_id: Some(block.id),
            details: Some(serde_json::json!({
                "room_id": block.room_id,
                "room_number": block.room_number,
                "block_type": block.block_type,
                "start_date": block.start_date,
                "end_date": block.end_date,
                "reason": block.reason,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(block))
}

pub async fn release_room_block_handler(
    State(pool): State<DbPool>,
    Path(block_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomBlockWithDetails>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;
    let block = rq::release_room_block(&pool, block_id, user_id).await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_block_released",
            resource_type: "room_block",
            resource_id: Some(block.id),
            details: Some(serde_json::json!({
                "room_id": block.room_id,
                "room_number": block.room_number,
                "block_type": block.block_type,
                "start_date": block.start_date,
                "end_date": block.end_date,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(block))
}

pub async fn delete_room_block_handler(
    State(pool): State<DbPool>,
    Path(block_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;
    let deleted = rq::delete_room_block(&pool, block_id).await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_block_deleted",
            resource_type: "room_block",
            resource_id: Some(deleted.id),
            details: Some(serde_json::json!({
                "room_id": deleted.room_id,
                "room_number": deleted.room_number,
                "block_type": deleted.block_type,
                "start_date": deleted.start_date,
                "end_date": deleted.end_date,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(serde_json::json!({
        "success": true,
        "id": deleted.id,
        "message": "Room block deleted"
    })))
}

// ==================== Amenities & Room/RoomType Amenities ====================

pub async fn list_amenities_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Query(query): Query<AmenityListQuery>,
) -> Result<Json<Vec<Amenity>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let include_inactive = query.include_inactive.unwrap_or(true);
    let category = query
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let rows = rq::list_amenities(&pool, include_inactive, category).await?;
    Ok(Json(rows))
}

pub async fn create_amenity_handler(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<AmenityCreateInput>,
) -> Result<Json<Amenity>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:manage").await?;

    let name = Sanitizer::sanitize_text(input.name.trim());
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::BadRequest(
            "Amenity name is required and must be at most 100 characters".to_string(),
        ));
    }
    let category = Sanitizer::sanitize_text(input.category.trim());
    if category.is_empty() || category.chars().count() > 50 {
        return Err(ApiError::BadRequest(
            "Amenity category is required and must be at most 50 characters".to_string(),
        ));
    }
    let icon = input
        .icon
        .as_deref()
        .map(|s| Sanitizer::sanitize_text(s.trim()))
        .filter(|s| !s.is_empty());
    let description = input
        .description
        .as_deref()
        .map(Sanitizer::sanitize_notes)
        .filter(|s| !s.trim().is_empty());
    let price = input
        .price
        .map(|p| parse_non_negative_price("price", p))
        .transpose()?;
    let is_paid = input.is_paid.unwrap_or(false);
    let is_active = input.is_active.unwrap_or(true);

    let amenity = rq::create_amenity(
        &pool,
        rq::NewAmenity {
            name: &name,
            category: &category,
            icon: icon.as_deref(),
            description: description.as_deref(),
            is_paid,
            price,
            is_active,
        },
    )
    .await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "amenity_created",
            resource_type: "amenity",
            resource_id: Some(amenity.id),
            details: Some(serde_json::json!({
                "name": &amenity.name,
                "category": &amenity.category,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(amenity))
}

pub async fn update_amenity_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<AmenityUpdateInput>,
) -> Result<Json<Amenity>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:manage").await?;

    let name = match input.name.as_deref() {
        Some(raw) => {
            let clean = Sanitizer::sanitize_text(raw.trim());
            if clean.is_empty() || clean.chars().count() > 100 {
                return Err(ApiError::BadRequest(
                    "Amenity name must be between 1 and 100 characters".to_string(),
                ));
            }
            Some(clean)
        }
        None => None,
    };
    let category = match input.category.as_deref() {
        Some(raw) => {
            let clean = Sanitizer::sanitize_text(raw.trim());
            if clean.is_empty() || clean.chars().count() > 50 {
                return Err(ApiError::BadRequest(
                    "Amenity category must be between 1 and 50 characters".to_string(),
                ));
            }
            Some(clean)
        }
        None => None,
    };
    let icon = input
        .icon
        .as_deref()
        .map(|s| Sanitizer::sanitize_text(s.trim()));
    let description = input.description.as_deref().map(Sanitizer::sanitize_notes);
    let price = input
        .price
        .map(|p| parse_non_negative_price("price", p))
        .transpose()?;

    let amenity = rq::update_amenity(
        &pool,
        id,
        rq::UpdateAmenity {
            name: name.as_deref(),
            category: category.as_deref(),
            icon: icon.as_deref(),
            description: description.as_deref(),
            is_paid: input.is_paid,
            price,
            is_active: input.is_active,
        },
    )
    .await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "amenity_updated",
            resource_type: "amenity",
            resource_id: Some(amenity.id),
            details: Some(serde_json::json!({
                "name": &amenity.name,
                "category": &amenity.category,
                "is_active": amenity.is_active,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(amenity))
}

pub async fn delete_amenity_handler(
    State(pool): State<DbPool>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:manage").await?;
    let existing = rq::find_amenity_by_id(&pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Amenity not found".to_string()))?;

    if !rq::delete_amenity(&pool, id).await? {
        return Err(ApiError::NotFound("Amenity not found".to_string()));
    }

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "amenity_deleted",
            resource_type: "amenity",
            resource_id: Some(id),
            details: Some(serde_json::json!({ "name": existing.name })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(serde_json::json!({
        "success": true,
        "id": id,
        "message": "Amenity deleted successfully"
    })))
}

pub async fn get_room_type_amenities_handler(
    State(pool): State<DbPool>,
    Path(room_type_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<Vec<RoomTypeAmenity>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    if rq::room_type_name_and_code(&pool, room_type_id)
        .await?
        .is_none()
    {
        return Err(ApiError::NotFound("Room type not found".to_string()));
    }

    let amenities = rq::list_room_type_amenities(&pool, room_type_id).await?;
    Ok(Json(amenities))
}

pub async fn replace_room_type_amenities_handler(
    State(pool): State<DbPool>,
    Path(room_type_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<ReplaceRoomTypeAmenitiesInput>,
) -> Result<Json<Vec<RoomTypeAmenity>>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:manage").await?;

    if rq::room_type_name_and_code(&pool, room_type_id)
        .await?
        .is_none()
    {
        return Err(ApiError::NotFound("Room type not found".to_string()));
    }

    let items = input.into_items();
    let mut seen = std::collections::HashSet::new();
    let mut deduped = Vec::with_capacity(items.len());
    for item in items {
        if !seen.insert(item.amenity_id) {
            return Err(ApiError::BadRequest(format!(
                "Duplicate amenity_id {}",
                item.amenity_id
            )));
        }
        deduped.push(item);
    }

    let ids: Vec<i64> = deduped.iter().map(|i| i.amenity_id).collect();
    let existing = rq::existing_amenity_ids(&pool, &ids).await?;
    for id in &ids {
        if !existing.contains(id) {
            return Err(ApiError::BadRequest(format!(
                "Amenity with id {id} does not exist"
            )));
        }
    }

    rq::replace_room_type_amenities(&pool, room_type_id, &deduped).await?;
    let updated = rq::list_room_type_amenities(&pool, room_type_id).await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_type_amenities_updated",
            resource_type: "room_type",
            resource_id: Some(room_type_id),
            details: Some(serde_json::json!({ "amenity_ids": ids })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(updated))
}

pub async fn get_room_amenities_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Json<RoomAmenitiesResponse>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:read").await?;
    crate::core::middleware::reject_guest_only(&pool, user_id).await?;

    let response = build_room_amenities_response(&pool, room_id).await?;
    Ok(Json(response))
}

pub async fn replace_room_amenities_handler(
    State(pool): State<DbPool>,
    Path(room_id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<ReplaceRoomAmenitiesInput>,
) -> Result<Json<RoomAmenitiesResponse>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "rooms:update").await?;

    if rq::room_id_and_type_id(&pool, room_id).await?.is_none() {
        return Err(ApiError::NotFound("Room not found".to_string()));
    }

    let items = input.into_items();
    let mut seen = std::collections::HashSet::new();
    let mut sanitized = Vec::with_capacity(items.len());
    for mut item in items {
        if !seen.insert(item.amenity_id) {
            return Err(ApiError::BadRequest(format!(
                "Duplicate amenity_id {}",
                item.amenity_id
            )));
        }
        item.notes = item
            .notes
            .as_deref()
            .map(Sanitizer::sanitize_notes)
            .filter(|s| !s.trim().is_empty());
        sanitized.push(item);
    }

    let ids: Vec<i64> = sanitized.iter().map(|i| i.amenity_id).collect();
    let existing = rq::existing_amenity_ids(&pool, &ids).await?;
    for id in &ids {
        if !existing.contains(id) {
            return Err(ApiError::BadRequest(format!(
                "Amenity with id {id} does not exist"
            )));
        }
    }

    rq::replace_room_amenities(&pool, room_id, &sanitized).await?;
    let response = build_room_amenities_response(&pool, room_id).await?;

    let _ = AuditLog::log_event(
        &pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "room_amenities_updated",
            resource_type: "room",
            resource_id: Some(room_id),
            details: Some(serde_json::json!({ "amenity_ids": ids })),
            ..Default::default()
        },
    )
    .await;

    Ok(Json(response))
}

async fn build_room_amenities_response(
    pool: &DbPool,
    room_id: i64,
) -> Result<RoomAmenitiesResponse, ApiError> {
    let (_rid, room_type_id) = rq::room_id_and_type_id(pool, room_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Room not found".to_string()))?;
    let base_amenities = rq::list_room_type_amenities(pool, room_type_id).await?;
    let room_overrides = rq::list_room_amenity_overrides(pool, room_id).await?;

    let mut merged: std::collections::BTreeMap<i64, EffectiveRoomAmenity> =
        std::collections::BTreeMap::new();
    for base in &base_amenities {
        merged.insert(
            base.amenity_id,
            EffectiveRoomAmenity {
                amenity_id: base.amenity_id,
                name: base.name.clone(),
                category: base.category.clone(),
                icon: base.icon.clone(),
                description: base.description.clone(),
                is_paid: base.is_paid,
                price: base.price,
                is_active: base.is_active,
                is_complimentary: base.is_complimentary,
                notes: None,
                source: "room_type".to_string(),
                inherited_from_room_type: true,
                has_room_override: false,
            },
        );
    }

    for ov in &room_overrides {
        merged
            .entry(ov.amenity_id)
            .and_modify(|entry| {
                entry.is_complimentary = ov.is_complimentary;
                entry.notes = ov.notes.clone();
                entry.source = "room_override".to_string();
                entry.has_room_override = true;
            })
            .or_insert_with(|| EffectiveRoomAmenity {
                amenity_id: ov.amenity_id,
                name: ov.name.clone(),
                category: ov.category.clone(),
                icon: ov.icon.clone(),
                description: ov.description.clone(),
                is_paid: ov.is_paid,
                price: ov.price,
                is_active: ov.is_active,
                is_complimentary: ov.is_complimentary,
                notes: ov.notes.clone(),
                source: "room_override".to_string(),
                inherited_from_room_type: false,
                has_room_override: true,
            });
    }

    let mut effective_amenities: Vec<EffectiveRoomAmenity> = merged.into_values().collect();
    effective_amenities.sort_by(|a, b| a.category.cmp(&b.category).then(a.name.cmp(&b.name)));

    Ok(RoomAmenitiesResponse {
        room_id,
        room_type_id,
        base_amenities,
        room_overrides,
        effective_amenities,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        ApiError, MAX_ROOM_IMAGE_BYTES, delete_public_room_image, image_upload_bytes,
        room_image_extension,
    };
    use axum::body::Body;
    use axum::extract::{FromRequest, Multipart};
    use axum::http::Request;

    async fn image_multipart(payload: &[u8]) -> Multipart {
        let boundary = "testboundary";
        let mut body = format!(
            "--{boundary}\r\ncontent-disposition: form-data; name=\"file\"; \
             filename=\"room.bin\"\r\ncontent-type: application/octet-stream\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(payload);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let request = Request::builder()
            .method("POST")
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap();
        // `()` satisfies the state bound; Multipart never reads it.
        Multipart::from_request(request, &()).await.unwrap()
    }

    #[tokio::test]
    async fn image_upload_accepts_small_file() {
        let bytes = image_upload_bytes(image_multipart(b"tiny").await)
            .await
            .unwrap();
        assert_eq!(bytes, b"tiny");
    }

    #[tokio::test]
    async fn image_upload_rejects_oversized_field() {
        // Past the cap the read must fail rather than buffer the whole field.
        // This harness carries no DefaultBodyLimit extension, so axum's 2MB
        // multipart default trips first; on the real route the 10MB route layer
        // and the per-field MAX_ROOM_IMAGE_BYTES check bound it identically.
        let payload = vec![b'x'; MAX_ROOM_IMAGE_BYTES + 1];
        let err = image_upload_bytes(image_multipart(&payload).await)
            .await
            .unwrap_err();
        assert!(
            matches!(err, ApiError::BadRequest(_)),
            "expected BadRequest, got {err:?}"
        );
    }

    #[tokio::test]
    async fn image_upload_rejects_missing_file_field() {
        let boundary = "testboundary";
        let body = format!("--{boundary}--\r\n");
        let request = Request::builder()
            .method("POST")
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap();
        let multipart = Multipart::from_request(request, &()).await.unwrap();
        let err = image_upload_bytes(multipart).await.unwrap_err();
        assert!(matches!(err, ApiError::BadRequest(_)));
    }

    #[test]
    fn room_image_extension_sniffs_magic_bytes() {
        assert_eq!(room_image_extension(&[0xff, 0xd8, 0xff, 0xe0]), Some("jpg"));
        assert_eq!(room_image_extension(b"\x89PNG\r\n\x1a\nrest"), Some("png"));
        assert_eq!(
            room_image_extension(b"RIFF\x10\x00\x00\x00WEBPreset"),
            Some("webp")
        );
        assert_eq!(room_image_extension(b"%PDF-1.7"), None);
        assert_eq!(room_image_extension(b"GIF89a"), None);
    }

    #[test]
    fn delete_public_room_image_rejects_foreign_paths() {
        // A sentinel one directory up must survive: if the guard naively joined
        // `../guard-sentinel.txt`, this file is exactly what would be deleted.
        let dir = std::path::PathBuf::from("uploads/public");
        std::fs::create_dir_all(&dir).unwrap();
        let sentinel = dir.join("guard-sentinel.txt");
        std::fs::write(&sentinel, b"keep").unwrap();

        delete_public_room_image("/uploads/room-types/../../etc/passwd");
        delete_public_room_image("uploads/room-types/x.jpg");
        delete_public_room_image("/uploads/room-types/");
        delete_public_room_image("/uploads/room-types/sub/x.jpg");
        delete_public_room_image("/uploads/room-types/../guard-sentinel.txt");
        delete_public_room_image("/etc/passwd");

        assert!(sentinel.exists());
        let _ = std::fs::remove_file(&sentinel);
    }

    #[test]
    fn delete_public_room_image_removes_guarded_file() {
        let dir = std::path::PathBuf::from("uploads/public/room-types");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t.jpg"), b"x").unwrap();
        delete_public_room_image("/uploads/room-types/t.jpg");
        assert!(!dir.join("t.jpg").exists());
    }
}
