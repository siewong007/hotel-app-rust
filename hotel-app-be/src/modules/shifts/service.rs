//! Business workflows for shift handovers and cashier drawer shifts.

use serde_json::json;

use super::models::{
    CashierShift, CashierShiftListResponse, CloseCashierShiftRequest, CreateHandoverRequest,
    CurrentCashierShiftQuery, CurrentCashierShiftResponse, HandoverPatch, ListCashierShiftsQuery,
    ListHandoversQuery, OpenCashierShiftRequest, ShiftHandover, ShiftHandoverListResponse,
    UpdateHandoverRequest,
};
use super::repository::ShiftRepository;
use super::validation::{
    normalize_cashier_status, normalize_drawer_code, normalize_handover_category,
    normalize_handover_priority, normalize_handover_status, normalize_shift_name,
    sanitize_handover_body, sanitize_handover_title, validate_non_negative_amount,
};
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;
use crate::utils::pagination::normalize_pagination;
use crate::utils::sanitization::Sanitizer;

pub struct ShiftService;

impl ShiftService {
    pub async fn list_handovers(
        pool: &DbPool,
        mut query: ListHandoversQuery,
    ) -> Result<ShiftHandoverListResponse, ApiError> {
        if let Some(shift_name) = query.shift_name.as_deref() {
            let trimmed = shift_name.trim();
            query.shift_name = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_shift_name(trimmed)?)
            };
        }
        if let Some(status) = query.status.as_deref() {
            let trimmed = status.trim();
            query.status = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_handover_status(trimmed)?)
            };
        }
        if let Some(category) = query.category.as_deref() {
            let trimmed = category.trim();
            query.category = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_handover_category(trimmed)?)
            };
        }
        let pagination = normalize_pagination(query.page, query.page_size, 50, 200);
        let (items, total) = ShiftRepository::list_handovers(pool, &query, pagination).await?;
        Ok(ShiftHandoverListResponse {
            items,
            total,
            page: pagination.page,
            page_size: pagination.page_size,
        })
    }

    pub async fn create_handover(
        pool: &DbPool,
        user_id: i64,
        input: CreateHandoverRequest,
    ) -> Result<ShiftHandover, ApiError> {
        let shift_date = match input.shift_date {
            Some(date) => date,
            None => hotel_today(pool).await.map_err(ApiError::from)?,
        };
        let shift_name = normalize_shift_name(&input.shift_name)?;
        let category = match input.category.as_deref() {
            Some(raw) if !raw.trim().is_empty() => normalize_handover_category(raw)?,
            _ => "general".to_string(),
        };
        let priority = match input.priority.as_deref() {
            Some(raw) if !raw.trim().is_empty() => normalize_handover_priority(raw)?,
            _ => "normal".to_string(),
        };
        let title = sanitize_handover_title(&input.title)?;
        let body = sanitize_handover_body(&input.body)?;
        let is_pinned = input.is_pinned.unwrap_or(false);

        if let Some(room_id) = input.room_id
            && !ShiftRepository::room_exists(pool, room_id).await?
        {
            return Err(ApiError::NotFound(format!("Room {room_id} not found")));
        }
        if let Some(booking_id) = input.booking_id
            && !ShiftRepository::booking_exists(pool, booking_id).await?
        {
            return Err(ApiError::NotFound(format!(
                "Booking {booking_id} not found"
            )));
        }

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let id = ShiftRepository::insert_handover_tx(
            &mut tx,
            shift_date,
            &shift_name,
            &category,
            &priority,
            &title,
            &body,
            input.room_id,
            input.booking_id,
            is_pinned,
            user_id,
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "shift_handover.created",
                resource_type: "shift_handover",
                resource_id: Some(id),
                details: Some(json!({
                    "shift_date": shift_date,
                    "shift_name": shift_name,
                    "category": category,
                    "priority": priority,
                    "is_pinned": is_pinned,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ShiftRepository::find_handover_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::Internal("Created shift handover missing".to_string()))
    }

    pub async fn update_handover(
        pool: &DbPool,
        user_id: i64,
        id: i64,
        input: UpdateHandoverRequest,
    ) -> Result<ShiftHandover, ApiError> {
        let mut patch = HandoverPatch {
            shift_date: input.shift_date,
            is_pinned: input.is_pinned,
            clear_room: input.clear_room.unwrap_or(false),
            clear_booking: input.clear_booking.unwrap_or(false),
            ..Default::default()
        };
        if let Some(raw) = input.shift_name.as_deref() {
            patch.shift_name = Some(normalize_shift_name(raw)?);
        }
        if let Some(raw) = input.category.as_deref() {
            patch.category = Some(normalize_handover_category(raw)?);
        }
        if let Some(raw) = input.priority.as_deref() {
            patch.priority = Some(normalize_handover_priority(raw)?);
        }
        if let Some(raw) = input.title.as_deref() {
            patch.title = Some(sanitize_handover_title(raw)?);
        }
        if let Some(raw) = input.body.as_deref() {
            patch.body = Some(sanitize_handover_body(raw)?);
        }
        if !patch.clear_room
            && let Some(room_id) = input.room_id
        {
            if !ShiftRepository::room_exists(pool, room_id).await? {
                return Err(ApiError::NotFound(format!("Room {room_id} not found")));
            }
            patch.room_id = Some(room_id);
        }
        if !patch.clear_booking
            && let Some(booking_id) = input.booking_id
        {
            if !ShiftRepository::booking_exists(pool, booking_id).await? {
                return Err(ApiError::NotFound(format!(
                    "Booking {booking_id} not found"
                )));
            }
            patch.booking_id = Some(booking_id);
        }

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        if !ShiftRepository::update_handover_tx(&mut tx, id, &patch).await? {
            return Err(ApiError::NotFound(format!("Shift handover {id} not found")));
        }

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "shift_handover.updated",
                resource_type: "shift_handover",
                resource_id: Some(id),
                details: Some(json!({
                    "shift_date": patch.shift_date,
                    "shift_name": patch.shift_name,
                    "category": patch.category,
                    "priority": patch.priority,
                    "is_pinned": patch.is_pinned,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ShiftRepository::find_handover_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Shift handover {id} not found")))
    }

    pub async fn acknowledge_handover(
        pool: &DbPool,
        user_id: i64,
        id: i64,
    ) -> Result<ShiftHandover, ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some(status) = ShiftRepository::find_handover_status_for_update(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!("Shift handover {id} not found")));
        };
        if status == "resolved" {
            return Err(ApiError::Conflict(
                "Resolved shift handovers cannot be re-acknowledged".to_string(),
            ));
        }

        ShiftRepository::acknowledge_handover_tx(&mut tx, id, user_id).await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "shift_handover.acknowledged",
                resource_type: "shift_handover",
                resource_id: Some(id),
                details: Some(json!({ "previous_status": status })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ShiftRepository::find_handover_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Shift handover {id} not found")))
    }

    pub async fn resolve_handover(
        pool: &DbPool,
        user_id: i64,
        id: i64,
    ) -> Result<ShiftHandover, ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some(status) = ShiftRepository::find_handover_status_for_update(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!("Shift handover {id} not found")));
        };
        if status == "resolved" {
            return Err(ApiError::Conflict(
                "Shift handover is already resolved".to_string(),
            ));
        }

        ShiftRepository::resolve_handover_tx(&mut tx, id, user_id).await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "shift_handover.resolved",
                resource_type: "shift_handover",
                resource_id: Some(id),
                details: Some(json!({ "previous_status": status })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ShiftRepository::find_handover_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Shift handover {id} not found")))
    }

    pub async fn delete_handover(pool: &DbPool, user_id: i64, id: i64) -> Result<(), ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        if !ShiftRepository::delete_handover_tx(&mut tx, id).await? {
            return Err(ApiError::NotFound(format!("Shift handover {id} not found")));
        }
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "shift_handover.deleted",
                resource_type: "shift_handover",
                resource_id: Some(id),
                details: None,
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn list_cashier_shifts(
        pool: &DbPool,
        mut query: ListCashierShiftsQuery,
    ) -> Result<CashierShiftListResponse, ApiError> {
        if let Some(shift_name) = query.shift_name.as_deref() {
            let trimmed = shift_name.trim();
            query.shift_name = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_shift_name(trimmed)?)
            };
        }
        if let Some(status) = query.status.as_deref() {
            let trimmed = status.trim();
            query.status = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_cashier_status(trimmed)?)
            };
        }
        if let Some(drawer_code) = query.drawer_code.as_deref() {
            let trimmed = drawer_code.trim();
            query.drawer_code = if trimmed.is_empty() {
                None
            } else {
                Some(normalize_drawer_code(Some(trimmed))?)
            };
        }
        let pagination = normalize_pagination(query.page, query.page_size, 50, 200);
        let (items, total) = ShiftRepository::list_cashier_shifts(pool, &query, pagination).await?;
        Ok(CashierShiftListResponse {
            items,
            total,
            page: pagination.page,
            page_size: pagination.page_size,
        })
    }

    pub async fn current_cashier_shift(
        pool: &DbPool,
        actor_user_id: i64,
        query: CurrentCashierShiftQuery,
    ) -> Result<CurrentCashierShiftResponse, ApiError> {
        let drawer_code = match query.drawer_code.as_deref() {
            Some(raw) if !raw.trim().is_empty() => Some(normalize_drawer_code(Some(raw))?),
            _ => None,
        };
        let open_shifts =
            ShiftRepository::list_open_cashier_shifts(pool, drawer_code.as_deref(), actor_user_id)
                .await?;
        let shift = open_shifts.first().cloned();
        Ok(CurrentCashierShiftResponse { shift, open_shifts })
    }

    pub async fn open_cashier_shift(
        pool: &DbPool,
        user_id: i64,
        input: OpenCashierShiftRequest,
    ) -> Result<CashierShift, ApiError> {
        let shift_date = match input.shift_date {
            Some(date) => date,
            None => hotel_today(pool).await.map_err(ApiError::from)?,
        };
        let shift_name = normalize_shift_name(&input.shift_name)?;
        let drawer_code = normalize_drawer_code(input.drawer_code.as_deref())?;
        let opening_float = validate_non_negative_amount(input.opening_float, "opening_float")?;

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        if ShiftRepository::has_open_drawer_tx(&mut tx, &drawer_code).await? {
            return Err(ApiError::Conflict(format!(
                "Drawer '{drawer_code}' already has an open cashier shift"
            )));
        }

        let id = ShiftRepository::insert_cashier_shift_tx(
            &mut tx,
            shift_date,
            &shift_name,
            &drawer_code,
            user_id,
            opening_float,
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "cashier_shift.opened",
                resource_type: "cashier_shift",
                resource_id: Some(id),
                details: Some(json!({
                    "shift_date": shift_date,
                    "shift_name": shift_name,
                    "drawer_code": drawer_code,
                    "opening_float": opening_float,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ShiftRepository::find_cashier_shift_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::Internal("Opened cashier shift missing".to_string()))
    }

    pub async fn close_cashier_shift(
        pool: &DbPool,
        user_id: i64,
        id: i64,
        input: CloseCashierShiftRequest,
    ) -> Result<CashierShift, ApiError> {
        let counted_cash = validate_non_negative_amount(input.counted_cash, "counted_cash")?;
        let closing_notes = input
            .closing_notes
            .as_deref()
            .map(|raw| Sanitizer::sanitize_notes(raw).trim().to_string())
            .filter(|s| !s.is_empty());

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some((status, opened_at, opening_float)) =
            ShiftRepository::lock_cashier_shift_tx(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!("Cashier shift {id} not found")));
        };
        if status != "open" {
            return Err(ApiError::Conflict(format!(
                "Cashier shift {id} cannot be closed because its status is '{status}'"
            )));
        }

        let totals = ShiftRepository::compute_expected_shift_totals_tx(&mut tx, opened_at).await?;
        let cash_variance = (counted_cash - (opening_float + totals.expected_cash)).round_dp(2);

        ShiftRepository::close_cashier_shift_tx(
            &mut tx,
            id,
            &totals,
            counted_cash,
            cash_variance,
            closing_notes.as_deref(),
        )
        .await?;

        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "cashier_shift.closed",
                resource_type: "cashier_shift",
                resource_id: Some(id),
                details: Some(json!({
                    "opening_float": opening_float,
                    "expected_cash": totals.expected_cash,
                    "expected_card": totals.expected_card,
                    "expected_bank_transfer": totals.expected_bank_transfer,
                    "expected_other": totals.expected_other,
                    "counted_cash": counted_cash,
                    "cash_variance": cash_variance,
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ShiftRepository::find_cashier_shift_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Cashier shift {id} not found")))
    }

    pub async fn verify_cashier_shift(
        pool: &DbPool,
        user_id: i64,
        id: i64,
    ) -> Result<CashierShift, ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some((status, _, _)) = ShiftRepository::lock_cashier_shift_tx(&mut tx, id).await?
        else {
            return Err(ApiError::NotFound(format!("Cashier shift {id} not found")));
        };
        if status == "open" {
            return Err(ApiError::Conflict(
                "Open cashier shift must be closed before verification".to_string(),
            ));
        }
        if status == "verified" {
            return Err(ApiError::Conflict(
                "Cashier shift is already verified".to_string(),
            ));
        }

        ShiftRepository::verify_cashier_shift_tx(&mut tx, id, user_id).await?;
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: Some(user_id),
                action: "cashier_shift.verified",
                resource_type: "cashier_shift",
                resource_id: Some(id),
                details: None,
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;

        ShiftRepository::find_cashier_shift_by_id(pool, id)
            .await?
            .ok_or_else(|| ApiError::NotFound(format!("Cashier shift {id} not found")))
    }
}
