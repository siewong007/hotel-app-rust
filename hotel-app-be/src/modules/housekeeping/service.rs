//! Housekeeping workflows

use std::collections::HashMap;

use super::repository::{self, NewHousekeepingTask};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::models::{
    AssignableStaffMember, CreateHousekeepingTaskRequest, HousekeepingBoardResponse,
    HousekeepingTask, HousekeepingTaskListResponse, HousekeepingTaskPatch,
    InspectHousekeepingTaskRequest, ListHousekeepingTasksQuery, UpdateHousekeepingTaskRequest,
};
use crate::modules::rooms::queries as rooms_queries;
use crate::modules::rooms::service as rooms;
use crate::services::audit::AuditLog;
use crate::utils::pagination::normalize_pagination;
use crate::utils::sanitization::Sanitizer;

const VALID_PRIORITIES: &[&str] = &["low", "normal", "high", "urgent"];
const VALID_TASK_TYPES: &[&str] = &[
    "cleaning",
    "turndown",
    "deep_clean",
    "inspection",
    "checkout_clean",
    "maintenance_followup",
];

/// Permission sets an `assignable-staff` scope resolves to. Keep this an
/// allowlist: the query parameter must never become an arbitrary permission
/// oracle.
const ASSIGNABLE_SCOPES: &[(&str, &[&str])] = &[
    (
        "housekeeping",
        &["housekeeping:update", "housekeeping:manage"],
    ),
    ("maintenance", &["maintenance:write", "maintenance:manage"]),
];

fn sanitize_optional_notes(value: Option<String>) -> Option<String> {
    value
        .map(|notes| Sanitizer::sanitize_notes(&notes).trim().to_string())
        .filter(|notes| !notes.is_empty())
}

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

fn validate_task_type(task_type: &str) -> Result<(), ApiError> {
    if VALID_TASK_TYPES.contains(&task_type) {
        Ok(())
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid task_type. Must be one of: {:?}",
            VALID_TASK_TYPES
        )))
    }
}

fn validate_status_transition(current: &str, next: &str) -> Result<(), ApiError> {
    if current == next {
        return Ok(());
    }

    let valid = matches!(
        (current, next),
        ("pending", "in_progress")
            | ("pending", "void")
            | ("in_progress", "completed")
            | ("in_progress", "void")
    );

    if valid {
        Ok(())
    } else {
        Err(ApiError::BadRequest(format!(
            "Invalid housekeeping task status transition from {} to {}",
            current, next
        )))
    }
}

fn patch_from_update(
    input: UpdateHousekeepingTaskRequest,
) -> Result<HousekeepingTaskPatch, ApiError> {
    if let Some(priority) = input.priority.as_deref() {
        validate_priority(priority)?;
    }

    if let Some(status) = input.status.as_deref()
        && !matches!(status, "pending" | "in_progress" | "completed" | "void")
    {
        return Err(ApiError::BadRequest(
            "Invalid status. Must be one of: pending, in_progress, completed, void".to_string(),
        ));
    }

    Ok(HousekeepingTaskPatch {
        priority: input.priority,
        status: input.status,
        assigned_to: input.assigned_to,
        scheduled_date: input.scheduled_date,
        notes: sanitize_optional_notes(input.notes),
        inspection_notes: sanitize_optional_notes(input.inspection_notes),
        items_used: input.items_used,
        checklist_json: input.checklist_json,
        clear_assignee: input.clear_assignee.unwrap_or(false),
    })
}

pub async fn list_tasks(
    pool: &DbPool,
    params: ListHousekeepingTasksQuery,
) -> Result<HousekeepingTaskListResponse, ApiError> {
    if let Some(status) = params.status.as_deref()
        && !matches!(status, "pending" | "in_progress" | "completed" | "void")
    {
        return Err(ApiError::BadRequest(
            "Invalid status filter. Must be one of: pending, in_progress, completed, void"
                .to_string(),
        ));
    }

    if let Some(task_type) = params.task_type.as_deref() {
        validate_task_type(task_type)?;
    }

    let pagination = normalize_pagination(params.page, params.page_size, 50, 200);
    let (total, items) = repository::list_tasks(
        pool,
        repository::HousekeepingTaskFilters {
            status: params.status.as_deref(),
            task_type: params.task_type.as_deref(),
            room_id: params.room_id,
            assigned_to: params.assigned_to,
            unassigned: params.unassigned,
            scheduled_date: params.scheduled_date,
            page_size: pagination.page_size,
            offset: pagination.offset,
        },
    )
    .await?;

    Ok(HousekeepingTaskListResponse {
        items,
        total,
        page: pagination.page,
        page_size: pagination.page_size,
    })
}

pub async fn create_task(
    pool: &DbPool,
    user_id: i64,
    input: CreateHousekeepingTaskRequest,
) -> Result<HousekeepingTask, ApiError> {
    if !repository::room_exists(pool, input.room_id).await? {
        return Err(ApiError::BadRequest("Room does not exist".to_string()));
    }

    let task_type = input.task_type.unwrap_or_else(|| "cleaning".to_string());
    validate_task_type(&task_type)?;
    let priority = input.priority.unwrap_or_else(|| "normal".to_string());
    validate_priority(&priority)?;
    let notes = sanitize_optional_notes(input.notes);
    let inspection_notes = sanitize_optional_notes(input.inspection_notes);

    let task = repository::insert_task(
        pool,
        NewHousekeepingTask {
            room_id: input.room_id,
            task_type: &task_type,
            priority: &priority,
            assigned_to: input.assigned_to,
            scheduled_date: input.scheduled_date,
            notes: notes.as_deref(),
            inspection_notes: inspection_notes.as_deref(),
            items_used: input.items_used,
            checklist_json: input.checklist_json,
            created_by: user_id,
        },
    )
    .await?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "housekeeping_task_created",
            resource_type: "housekeeping",
            resource_id: Some(task.id),
            details: Some(serde_json::json!({
                "room_id": task.room_id,
                "task_type": task.task_type,
                "priority": task.priority
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(task)
}

pub async fn update_task(
    pool: &DbPool,
    user_id: i64,
    task_id: i64,
    input: UpdateHousekeepingTaskRequest,
) -> Result<HousekeepingTask, ApiError> {
    let patch = patch_from_update(input)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let existing = repository::find_task_for_update_tx(&mut tx, task_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Housekeeping task not found".to_string()))?;

    if let Some(status) = patch.status.as_deref() {
        validate_status_transition(&existing.status, status)?;
    }

    let completed_cleaning = existing.status != "completed"
        && patch.status.as_deref() == Some("completed")
        && matches!(existing.task_type.as_str(), "cleaning" | "checkout_clean");

    repository::patch_task_tx(&mut tx, task_id, &patch).await?;
    let mut details = serde_json::json!({
        "previous_status": existing.status,
        "status": patch.status.as_deref().unwrap_or(&existing.status),
        "room_id": existing.room_id,
    });
    let action = if completed_cleaning {
        let room_status = rooms::complete_housekeeping_cleaning_tx(
            &mut tx,
            existing.room_id,
            user_id,
            patch.notes.as_deref().or(existing.notes.as_deref()),
        )
        .await?;
        details = serde_json::json!({
            "room_id": existing.room_id,
            "room_status": room_status
        });
        "housekeeping_task_completed"
    } else {
        "housekeeping_task_updated"
    };

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action,
            resource_type: "housekeeping",
            resource_id: Some(task_id),
            details: Some(details),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    repository::find_task(pool, task_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Housekeeping task not found".to_string()))
}

pub async fn delete_task(pool: &DbPool, user_id: i64, task_id: i64) -> Result<(), ApiError> {
    let deleted = repository::delete_task(pool, task_id).await?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "housekeeping_task_deleted",
            resource_type: "housekeeping",
            resource_id: Some(task_id),
            details: Some(serde_json::json!({
                "room_id": deleted.room_id,
                "task_type": deleted.task_type,
                "status": deleted.status,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(())
}

pub async fn inspect_task(
    pool: &DbPool,
    user_id: i64,
    task_id: i64,
    input: InspectHousekeepingTaskRequest,
) -> Result<HousekeepingTask, ApiError> {
    let inspection_notes = sanitize_optional_notes(input.inspection_notes);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let existing = repository::find_task_for_update_tx(&mut tx, task_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Housekeeping task not found".to_string()))?;

    if existing.status == "void" {
        return Err(ApiError::BadRequest(
            "Cannot inspect a voided housekeeping task".to_string(),
        ));
    }

    repository::inspect_task_tx(
        &mut tx,
        task_id,
        user_id,
        input.passed,
        inspection_notes.as_deref(),
        input.checklist_json,
    )
    .await?;

    let mut room_status_after: Option<String> = None;
    if input.passed {
        let current_room_status = rooms_queries::room_status(&mut *tx, existing.room_id).await?;
        if matches!(
            current_room_status.as_deref(),
            Some("dirty" | "cleaning" | "reserved_dirty")
        ) {
            let next = rooms::complete_housekeeping_cleaning_tx(
                &mut tx,
                existing.room_id,
                user_id,
                inspection_notes.as_deref().or(existing.notes.as_deref()),
            )
            .await?;
            room_status_after = Some(next);
        } else {
            room_status_after = current_room_status;
        }
        repository::touch_room_inspected_at_tx(&mut tx, existing.room_id).await?;
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "housekeeping_task_inspected",
            resource_type: "housekeeping",
            resource_id: Some(task_id),
            details: Some(serde_json::json!({
                "room_id": existing.room_id,
                "passed": input.passed,
                "room_status": room_status_after,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    repository::find_task(pool, task_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Housekeeping task not found".to_string()))
}

/// Staff members an assignment picker may offer: active users holding the
/// scope's permissions. `housekeeping:manage` implies `housekeeping:update`, so
/// both names are listed — same for `maintenance:manage`/`maintenance:write`.
pub async fn assignable_staff(
    pool: &DbPool,
    scope: Option<&str>,
) -> Result<Vec<AssignableStaffMember>, ApiError> {
    let scope = scope.unwrap_or("housekeeping");
    let permissions = ASSIGNABLE_SCOPES
        .iter()
        .find(|(name, _)| *name == scope)
        .map(|(_, permissions)| *permissions)
        .ok_or_else(|| {
            ApiError::BadRequest(format!(
                "Invalid scope. Must be one of: {:?}",
                ASSIGNABLE_SCOPES
                    .iter()
                    .map(|(name, _)| name)
                    .collect::<Vec<_>>()
            ))
        })?;

    repository::list_assignable_staff(pool, permissions).await
}

pub async fn board(pool: &DbPool) -> Result<HousekeepingBoardResponse, ApiError> {
    let mut rooms = repository::list_board_rooms(pool).await?;
    let open_tasks = repository::list_open_tasks(pool).await?;
    let mut open_by_room: HashMap<i64, HousekeepingTask> = HashMap::new();

    for task in open_tasks {
        open_by_room.entry(task.room_id).or_insert(task);
    }

    for room in &mut rooms {
        room.open_task = open_by_room.remove(&room.id);
    }

    Ok(HousekeepingBoardResponse { rooms })
}

pub async fn ensure_checkout_cleaning_task(
    tx: &mut crate::core::db::DbTransaction<'_>,
    room_id: i64,
    created_by: i64,
) -> Result<(), ApiError> {
    if repository::has_open_task_tx(tx, room_id, "checkout_clean").await? {
        return Ok(());
    }

    repository::insert_checkout_task_tx(tx, room_id, created_by).await
}

pub async fn ensure_checkout_cleaning_task_for_room(
    pool: &DbPool,
    room_id: i64,
    created_by: i64,
) -> Result<(), ApiError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    ensure_checkout_cleaning_task(&mut tx, room_id, created_by).await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}
