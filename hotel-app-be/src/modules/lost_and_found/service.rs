//! Business workflows for Lost & Found items.

use serde_json::json;

use super::models::{
    ClaimLostAndFoundRequest, CreateLostAndFoundRequest, DisposeLostAndFoundRequest,
    ListLostAndFoundQuery, LostAndFoundItem, LostAndFoundListResponse, LostAndFoundPatch,
    LostAndFoundSummary, ShipLostAndFoundRequest, UpdateLostAndFoundRequest,
};
use super::repository::LostAndFoundRepository;
use super::validation::{
    normalize_status, sanitize_optional_notes, sanitize_optional_short, sanitize_photo_url,
    sanitize_required_short,
};
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;
use crate::utils::pagination::normalize_pagination;

pub struct LostAndFoundService;

impl LostAndFoundService {
    pub async fn list(
        pool: &DbPool,
        mut query: ListLostAndFoundQuery,
    ) -> Result<LostAndFoundListResponse, ApiError> {
        if let Some(status) = query.status.as_deref() {
            let trimmed = status.trim();
            query.status = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_status(trimmed)?)
            };
        }
        let pagination = normalize_pagination(query.page, query.page_size, 50, 200);
        let (items, total) = LostAndFoundRepository::list(pool, &query, pagination).await?;
        Ok(LostAndFoundListResponse {
            items,
            total,
            page: pagination.page,
            page_size: pagination.page_size,
        })
    }

    pub async fn summary(pool: &DbPool) -> Result<LostAndFoundSummary, ApiError> {
        let today = hotel_today(pool).await.map_err(ApiError::from)?;
        LostAndFoundRepository::summary(pool, today).await
    }

    pub async fn get(pool: &DbPool, id: i64) -> Result<LostAndFoundItem, ApiError> {
        LostAndFoundRepository::find_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Lost & found item {id} not found")))
    }

    pub async fn create(
        pool: &DbPool,
        actor_user_id: i64,
        input: CreateLostAndFoundRequest,
    ) -> Result<LostAndFoundItem, ApiError> {
        let title = sanitize_required_short(&input.title, "title", 160)?;
        let category =
            sanitize_required_short(&input.category, "category", 40)?.to_ascii_lowercase();
        let description = sanitize_optional_notes(input.description.as_deref());
        let found_location = sanitize_required_short(&input.found_location, "found_location", 160)?;
        let found_date = match input.found_date {
            Some(d) => d,
            None => hotel_today(pool).await.map_err(ApiError::from)?,
        };
        let found_by_name =
            sanitize_optional_short(input.found_by_name.as_deref(), "found_by_name", 120)?;
        let storage_location =
            sanitize_optional_short(input.storage_location.as_deref(), "storage_location", 120)?;
        let status = match input.status.as_deref() {
            Some(raw) if !raw.trim().is_empty() => {
                let s = normalize_status(raw)?;
                if !matches!(s.as_str(), "stored" | "matched") {
                    return Err(ApiError::BadRequest(
                        "New lost & found items must start as 'stored' or 'matched'".to_string(),
                    ));
                }
                s
            }
            _ => {
                if input.booking_id.is_some() || input.guest_id.is_some() {
                    "matched".to_string()
                } else {
                    "stored".to_string()
                }
            }
        };
        let photo_url = sanitize_photo_url(input.photo_url.as_deref())?;
        let notes = sanitize_optional_notes(input.notes.as_deref());

        if let Some(room_id) = input.room_id
            && !LostAndFoundRepository::room_exists(pool, room_id).await?
        {
            return Err(ApiError::NotFound(format!("Room {room_id} not found")));
        }
        if let Some(booking_id) = input.booking_id
            && !LostAndFoundRepository::booking_exists(pool, booking_id).await?
        {
            return Err(ApiError::NotFound(format!(
                "Booking {booking_id} not found"
            )));
        }
        if let Some(guest_id) = input.guest_id
            && !LostAndFoundRepository::guest_exists(pool, guest_id).await?
        {
            return Err(ApiError::NotFound(format!("Guest {guest_id} not found")));
        }

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let item_code = LostAndFoundRepository::next_item_code_tx(&mut tx, found_date).await?;
        let id = LostAndFoundRepository::insert_tx(
            &mut tx,
            &item_code,
            &title,
            &category,
            description.as_deref(),
            &found_location,
            input.room_id,
            input.booking_id,
            input.guest_id,
            found_date,
            found_by_name.as_deref(),
            storage_location.as_deref(),
            &status,
            photo_url.as_deref(),
            notes.as_deref(),
            actor_user_id,
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "lost_and_found.created",
                resource_type: "lost_and_found_item",
                resource_id: Some(id),
                details: Some(json!({
                    "item_code": item_code,
                    "category": category,
                    "status": status,
                    "found_date": found_date,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        Self::get(pool, id).await
    }

    pub async fn update(
        pool: &DbPool,
        actor_user_id: i64,
        id: i64,
        input: UpdateLostAndFoundRequest,
    ) -> Result<LostAndFoundItem, ApiError> {
        let mut patch = LostAndFoundPatch {
            found_date: input.found_date,
            clear_room: input.clear_room.unwrap_or(false),
            clear_booking: input.clear_booking.unwrap_or(false),
            clear_guest: input.clear_guest.unwrap_or(false),
            ..Default::default()
        };
        if let Some(raw) = input.title.as_deref() {
            patch.title = Some(sanitize_required_short(raw, "title", 160)?);
        }
        if let Some(raw) = input.category.as_deref() {
            patch.category =
                Some(sanitize_required_short(raw, "category", 40)?.to_ascii_lowercase());
        }
        if let Some(raw) = input.description.as_deref() {
            patch.description = sanitize_optional_notes(Some(raw));
        }
        if let Some(raw) = input.found_location.as_deref() {
            patch.found_location = Some(sanitize_required_short(raw, "found_location", 160)?);
        }
        if let Some(raw) = input.found_by_name.as_deref() {
            patch.found_by_name = sanitize_optional_short(Some(raw), "found_by_name", 120)?;
        }
        if let Some(raw) = input.storage_location.as_deref() {
            patch.storage_location = sanitize_optional_short(Some(raw), "storage_location", 120)?;
        }
        if let Some(raw) = input.status.as_deref() {
            let status = normalize_status(raw)?;
            if !matches!(status.as_str(), "stored" | "matched") {
                return Err(ApiError::BadRequest(
                    "Use /claim, /ship, or /dispose to transition items to terminal states"
                        .to_string(),
                ));
            }
            patch.status = Some(status);
        }
        if let Some(raw) = input.photo_url.as_deref() {
            patch.photo_url = sanitize_photo_url(Some(raw))?;
        }
        if let Some(raw) = input.notes.as_deref() {
            patch.notes = sanitize_optional_notes(Some(raw));
        }

        if !patch.clear_room
            && let Some(room_id) = input.room_id
        {
            if !LostAndFoundRepository::room_exists(pool, room_id).await? {
                return Err(ApiError::NotFound(format!("Room {room_id} not found")));
            }
            patch.room_id = Some(room_id);
        }
        if !patch.clear_booking
            && let Some(booking_id) = input.booking_id
        {
            if !LostAndFoundRepository::booking_exists(pool, booking_id).await? {
                return Err(ApiError::NotFound(format!(
                    "Booking {booking_id} not found"
                )));
            }
            patch.booking_id = Some(booking_id);
        }
        if !patch.clear_guest
            && let Some(guest_id) = input.guest_id
        {
            if !LostAndFoundRepository::guest_exists(pool, guest_id).await? {
                return Err(ApiError::NotFound(format!("Guest {guest_id} not found")));
            }
            patch.guest_id = Some(guest_id);
        }

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some((item_code, current_status)) =
            LostAndFoundRepository::lock_status_tx(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!(
                "Lost & found item {id} not found"
            )));
        };
        if matches!(current_status.as_str(), "claimed" | "shipped" | "disposed")
            && patch.status.is_some()
        {
            return Err(ApiError::Conflict(format!(
                "Cannot change status from terminal state '{current_status}'"
            )));
        }

        LostAndFoundRepository::update_tx(&mut tx, id, &patch, actor_user_id).await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "lost_and_found.updated",
                resource_type: "lost_and_found_item",
                resource_id: Some(id),
                details: Some(json!({
                    "item_code": item_code,
                    "status": patch.status,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        Self::get(pool, id).await
    }

    pub async fn claim(
        pool: &DbPool,
        actor_user_id: i64,
        id: i64,
        input: ClaimLostAndFoundRequest,
    ) -> Result<LostAndFoundItem, ApiError> {
        let claimed_by_name =
            sanitize_required_short(&input.claimed_by_name, "claimed_by_name", 120)?;
        let claimed_id_number =
            sanitize_optional_short(input.claimed_id_number.as_deref(), "claimed_id_number", 80)?;
        let notes = sanitize_optional_notes(input.notes.as_deref());

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some((item_code, status)) = LostAndFoundRepository::lock_status_tx(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!(
                "Lost & found item {id} not found"
            )));
        };
        if matches!(status.as_str(), "claimed" | "shipped" | "disposed") {
            return Err(ApiError::Conflict(format!(
                "Lost & found item {item_code} cannot be claimed from status '{status}'"
            )));
        }

        LostAndFoundRepository::mark_claimed_tx(
            &mut tx,
            id,
            &claimed_by_name,
            claimed_id_number.as_deref(),
            notes.as_deref(),
            actor_user_id,
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "lost_and_found.claimed",
                resource_type: "lost_and_found_item",
                resource_id: Some(id),
                details: Some(json!({
                    "item_code": item_code,
                    "previous_status": status,
                    "has_id_number": claimed_id_number.is_some(),
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        Self::get(pool, id).await
    }

    pub async fn ship(
        pool: &DbPool,
        actor_user_id: i64,
        id: i64,
        input: ShipLostAndFoundRequest,
    ) -> Result<LostAndFoundItem, ApiError> {
        let shipping_tracking =
            sanitize_required_short(&input.shipping_tracking, "shipping_tracking", 120)?;
        let claimed_by_name =
            sanitize_optional_short(input.claimed_by_name.as_deref(), "claimed_by_name", 120)?;
        let notes = sanitize_optional_notes(input.notes.as_deref());

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some((item_code, status)) = LostAndFoundRepository::lock_status_tx(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!(
                "Lost & found item {id} not found"
            )));
        };
        if matches!(status.as_str(), "claimed" | "shipped" | "disposed") {
            return Err(ApiError::Conflict(format!(
                "Lost & found item {item_code} cannot be shipped from status '{status}'"
            )));
        }

        LostAndFoundRepository::mark_shipped_tx(
            &mut tx,
            id,
            &shipping_tracking,
            claimed_by_name.as_deref(),
            notes.as_deref(),
            actor_user_id,
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "lost_and_found.shipped",
                resource_type: "lost_and_found_item",
                resource_id: Some(id),
                details: Some(json!({
                    "item_code": item_code,
                    "previous_status": status,
                    "shipping_tracking": shipping_tracking,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        Self::get(pool, id).await
    }

    pub async fn dispose(
        pool: &DbPool,
        actor_user_id: i64,
        id: i64,
        input: DisposeLostAndFoundRequest,
    ) -> Result<LostAndFoundItem, ApiError> {
        let disposal_notes = sanitize_optional_notes(input.disposal_notes.as_deref());

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some((item_code, status)) = LostAndFoundRepository::lock_status_tx(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!(
                "Lost & found item {id} not found"
            )));
        };
        if matches!(status.as_str(), "claimed" | "shipped" | "disposed") {
            return Err(ApiError::Conflict(format!(
                "Lost & found item {item_code} cannot be disposed from status '{status}'"
            )));
        }

        LostAndFoundRepository::mark_disposed_tx(
            &mut tx,
            id,
            disposal_notes.as_deref(),
            actor_user_id,
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "lost_and_found.disposed",
                resource_type: "lost_and_found_item",
                resource_id: Some(id),
                details: Some(json!({
                    "item_code": item_code,
                    "previous_status": status,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        Self::get(pool, id).await
    }

    pub async fn delete(pool: &DbPool, actor_user_id: i64, id: i64) -> Result<(), ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some((item_code, status)) = LostAndFoundRepository::lock_status_tx(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!(
                "Lost & found item {id} not found"
            )));
        };

        LostAndFoundRepository::delete_tx(&mut tx, id).await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(actor_user_id),
                action: "lost_and_found.deleted",
                resource_type: "lost_and_found_item",
                resource_id: Some(id),
                details: Some(json!({
                    "item_code": item_code,
                    "status": status,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;
        Ok(())
    }
}
