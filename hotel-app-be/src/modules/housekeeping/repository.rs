//! Housekeeping data access

use chrono::NaiveDate;
use serde_json::Value;
use sqlx::Row;

use crate::core::db::{DbPool, DbRow, DbTransaction};
use crate::core::error::ApiError;
use crate::models::{
    AssignableStaffMember, HousekeepingBoardRoom, HousekeepingTask, HousekeepingTaskPatch,
};

const TASK_SELECT: &str = r#"
SELECT
    t.id,
    t.room_id,
    r.room_number,
    rt.name AS room_type,
    t.task_type,
    t.priority,
    t.status,
    t.assigned_to,
    u.full_name AS assigned_to_name,
    t.scheduled_date,
    t.task_date,
    t.started_at,
    t.completed_at,
    t.notes,
    t.inspection_notes,
    t.items_used,
    t.checklist_json,
    t.inspected_by,
    iu.full_name AS inspected_by_name,
    t.inspected_at,
    t.inspection_passed,
    t.created_at,
    t.created_by,
    t.updated_at
FROM housekeeping_tasks t
INNER JOIN rooms r ON r.id = t.room_id
INNER JOIN room_types rt ON rt.id = r.room_type_id
LEFT JOIN users u ON u.id = t.assigned_to
LEFT JOIN users iu ON iu.id = t.inspected_by
"#;

pub struct NewHousekeepingTask<'a> {
    pub room_id: i64,
    pub task_type: &'a str,
    pub priority: &'a str,
    pub assigned_to: Option<i64>,
    pub scheduled_date: Option<NaiveDate>,
    pub notes: Option<&'a str>,
    pub inspection_notes: Option<&'a str>,
    pub items_used: Option<Value>,
    pub checklist_json: Option<Value>,
    pub created_by: i64,
}

fn items_from_row(row: &DbRow) -> Option<Value> {
    row.try_get::<Option<Value>, _>("items_used").ok().flatten()
}

fn row_to_task(row: DbRow) -> HousekeepingTask {
    HousekeepingTask {
        id: row.get("id"),
        room_id: row.get("room_id"),
        room_number: row.get("room_number"),
        room_type: row.get("room_type"),
        task_type: row.get("task_type"),
        priority: row.get("priority"),
        status: row.get("status"),
        assigned_to: row.try_get("assigned_to").ok(),
        assigned_to_name: row.try_get("assigned_to_name").ok(),
        scheduled_date: row.try_get("scheduled_date").ok(),
        task_date: row.get("task_date"),
        started_at: row.try_get("started_at").ok(),
        completed_at: row.try_get("completed_at").ok(),
        notes: row.try_get("notes").ok(),
        inspection_notes: row.try_get("inspection_notes").ok(),
        items_used: items_from_row(&row),
        checklist_json: row
            .try_get::<Value, _>("checklist_json")
            .unwrap_or_else(|_| Value::Array(Vec::new())),
        inspected_by: row.try_get("inspected_by").ok(),
        inspected_by_name: row.try_get("inspected_by_name").ok(),
        inspected_at: row.try_get("inspected_at").ok(),
        inspection_passed: row.try_get("inspection_passed").ok(),
        created_at: row.get("created_at"),
        created_by: row.try_get("created_by").ok(),
        updated_at: row.get("updated_at"),
    }
}

pub async fn room_exists(pool: &DbPool, room_id: i64) -> Result<bool, ApiError> {
    let query = "SELECT EXISTS(SELECT 1 FROM rooms WHERE id = $1 AND is_active = true)";

    let exists = sqlx::query_scalar::<_, bool>(query)
        .bind(room_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(exists)
}

pub async fn find_task(pool: &DbPool, task_id: i64) -> Result<Option<HousekeepingTask>, ApiError> {
    let query = format!("{} WHERE t.id = {}", TASK_SELECT, crate::param!(1));

    let row = sqlx::query(sqlx::AssertSqlSafe(&*query))
        .bind(task_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(row.map(row_to_task))
}

#[derive(Debug, Default)]
pub struct HousekeepingTaskFilters<'a> {
    pub status: Option<&'a str>,
    pub task_type: Option<&'a str>,
    pub room_id: Option<i64>,
    pub assigned_to: Option<i64>,
    /// `true` → only unassigned tasks, `false` → only assigned ones.
    pub unassigned: Option<bool>,
    pub scheduled_date: Option<NaiveDate>,
    pub page_size: i64,
    pub offset: i64,
}

pub async fn list_tasks(
    pool: &DbPool,
    filters: HousekeepingTaskFilters<'_>,
) -> Result<(i64, Vec<HousekeepingTask>), ApiError> {
    let where_clause = r#"
WHERE ($1::text IS NULL OR t.status = $1)
  AND ($2::bigint IS NULL OR t.room_id = $2)
  AND ($3::bigint IS NULL OR t.assigned_to = $3)
  AND ($4::date IS NULL OR t.scheduled_date = $4)
  AND ($5::text IS NULL OR t.task_type = $5)
  AND ($6::boolean IS NULL OR (t.assigned_to IS NULL) = $6)
"#;
    let count_query = format!("SELECT COUNT(*) FROM housekeeping_tasks t {}", where_clause);
    let list_query = format!(
        "{} {} ORDER BY t.created_at DESC LIMIT {} OFFSET {}",
        TASK_SELECT,
        where_clause,
        crate::param!(7),
        crate::param!(8)
    );

    let total = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*count_query))
        .bind(filters.status)
        .bind(filters.room_id)
        .bind(filters.assigned_to)
        .bind(filters.scheduled_date)
        .bind(filters.task_type)
        .bind(filters.unassigned)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let rows = sqlx::query(sqlx::AssertSqlSafe(&*list_query))
        .bind(filters.status)
        .bind(filters.room_id)
        .bind(filters.assigned_to)
        .bind(filters.scheduled_date)
        .bind(filters.task_type)
        .bind(filters.unassigned)
        .bind(filters.page_size)
        .bind(filters.offset)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok((total, rows.into_iter().map(row_to_task).collect()))
}

pub async fn insert_task(
    pool: &DbPool,
    task: NewHousekeepingTask<'_>,
) -> Result<HousekeepingTask, ApiError> {
    let query = r#"
INSERT INTO housekeeping_tasks (
    room_id, task_type, priority, assigned_to, scheduled_date,
    notes, inspection_notes, items_used, checklist_json, created_by
)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, COALESCE($10, '[]'::jsonb), $9)
RETURNING id
"#;

    let items_bind = task.items_used;

    let task_id = sqlx::query_scalar::<_, i64>(query)
        .bind(task.room_id)
        .bind(task.task_type)
        .bind(task.priority)
        .bind(task.assigned_to)
        .bind(task.scheduled_date)
        .bind(task.notes)
        .bind(task.inspection_notes)
        .bind(items_bind)
        .bind(task.created_by)
        .bind(task.checklist_json)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    find_task(pool, task_id)
        .await?
        .ok_or_else(|| ApiError::Database("Created housekeeping task was not found".to_string()))
}

const PATCH_TASK_SQL: &str = r#"
UPDATE housekeeping_tasks
SET priority = COALESCE($2, priority),
    status = COALESCE($3, status),
    assigned_to = CASE WHEN $9::bool THEN NULL ELSE COALESCE($4, assigned_to) END,
    scheduled_date = COALESCE($5, scheduled_date),
    notes = COALESCE($6, notes),
    inspection_notes = COALESCE($7, inspection_notes),
    items_used = COALESCE($8, items_used),
    checklist_json = COALESCE($10, checklist_json),
    started_at = CASE WHEN $3 = 'in_progress' AND started_at IS NULL THEN CURRENT_TIMESTAMP ELSE started_at END,
    completed_at = CASE WHEN $3 = 'completed' AND completed_at IS NULL THEN CURRENT_TIMESTAMP ELSE completed_at END,
    updated_at = CURRENT_TIMESTAMP
WHERE id = $1
"#;

pub async fn find_task_for_update_tx(
    tx: &mut DbTransaction<'_>,
    task_id: i64,
) -> Result<Option<HousekeepingTask>, ApiError> {
    let locked: Option<i64> =
        sqlx::query_scalar("SELECT id FROM housekeeping_tasks WHERE id = $1 FOR UPDATE")
            .bind(task_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;
    if locked.is_none() {
        return Ok(None);
    }
    let query = format!("{TASK_SELECT} WHERE t.id = $1");
    let row = sqlx::query(sqlx::AssertSqlSafe(query))
        .bind(task_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    Ok(row.map(row_to_task))
}

pub async fn patch_task_tx(
    tx: &mut DbTransaction<'_>,
    task_id: i64,
    patch: &HousekeepingTaskPatch,
) -> Result<(), ApiError> {
    let items_bind = patch.items_used.clone();

    sqlx::query(PATCH_TASK_SQL)
        .bind(task_id)
        .bind(patch.priority.as_deref())
        .bind(patch.status.as_deref())
        .bind(patch.assigned_to)
        .bind(patch.scheduled_date)
        .bind(patch.notes.as_deref())
        .bind(patch.inspection_notes.as_deref())
        .bind(items_bind)
        .bind(patch.clear_assignee)
        .bind(patch.checklist_json.clone())
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}

pub async fn delete_task(pool: &DbPool, task_id: i64) -> Result<HousekeepingTask, ApiError> {
    let existing = find_task(pool, task_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Housekeeping task not found".to_string()))?;

    let result = sqlx::query("DELETE FROM housekeeping_tasks WHERE id = $1")
        .bind(task_id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound(
            "Housekeeping task not found".to_string(),
        ));
    }

    Ok(existing)
}

pub async fn inspect_task_tx(
    tx: &mut DbTransaction<'_>,
    task_id: i64,
    inspector_id: i64,
    passed: bool,
    inspection_notes: Option<&str>,
    checklist_json: Option<Value>,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"
        UPDATE housekeeping_tasks
        SET inspected_by = $2,
            inspected_at = CURRENT_TIMESTAMP,
            inspection_passed = $3,
            inspection_notes = COALESCE($4, inspection_notes),
            checklist_json = COALESCE($5, checklist_json),
            status = CASE
                WHEN $3 AND status IN ('pending', 'in_progress') THEN 'completed'
                ELSE status
            END,
            completed_at = CASE
                WHEN $3 AND status IN ('pending', 'in_progress') AND completed_at IS NULL
                    THEN CURRENT_TIMESTAMP
                ELSE completed_at
            END,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $1
        "#,
    )
    .bind(task_id)
    .bind(inspector_id)
    .bind(passed)
    .bind(inspection_notes)
    .bind(checklist_json)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}

pub async fn touch_room_inspected_at_tx(
    tx: &mut DbTransaction<'_>,
    room_id: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE rooms SET last_inspected_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP WHERE id = $1",
    )
    .bind(room_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    Ok(())
}

pub async fn list_board_rooms(pool: &DbPool) -> Result<Vec<HousekeepingBoardRoom>, ApiError> {
    let query = r#"
SELECT r.id, r.room_number, rt.name AS room_type, r.floor, r.status
FROM rooms r
INNER JOIN room_types rt ON rt.id = r.room_type_id
WHERE r.is_active = true
ORDER BY r.floor NULLS LAST, r.room_number
"#;

    let rows = sqlx::query(query)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(rows
        .into_iter()
        .map(|row| HousekeepingBoardRoom {
            id: row.get("id"),
            room_number: row.get("room_number"),
            room_type: row.get("room_type"),
            floor: row.try_get("floor").ok(),
            status: row.get("status"),
            open_task: None,
        })
        .collect())
}

/// Active users holding ANY of `permissions` through effective roles — the
/// inverse of `rbac_cache::EFFECTIVE_ROLES_CTE`, evaluated per candidate user
/// (direct user_roles UNION team-conferred roles, expiry-filtered). Used to
/// populate assignment pickers without exposing the full user directory.
pub async fn list_assignable_staff(
    pool: &DbPool,
    permissions: &[&str],
) -> Result<Vec<AssignableStaffMember>, ApiError> {
    let query = r#"
SELECT DISTINCT u.id, u.full_name, u.username
FROM users u
WHERE u.is_active = true
  AND u.deleted_at IS NULL
  AND EXISTS (
      SELECT 1
      FROM permissions p
      INNER JOIN role_permissions rp ON p.id = rp.permission_id
      INNER JOIN (
          SELECT ur.role_id
          FROM user_roles ur
          WHERE ur.user_id = u.id
            AND (ur.expires_at IS NULL OR ur.expires_at > CURRENT_TIMESTAMP)
          UNION
          SELECT tr.role_id
          FROM team_roles tr
          INNER JOIN team_members tm ON tm.team_id = tr.team_id
          INNER JOIN teams t ON t.id = tm.team_id
          WHERE tm.user_id = u.id
            AND t.is_active
            AND t.deleted_at IS NULL
            AND (tm.expires_at IS NULL OR tm.expires_at > CURRENT_TIMESTAMP)
      ) er ON er.role_id = rp.role_id
      WHERE p.name = ANY($1)
  )
ORDER BY u.full_name NULLS LAST, u.username
"#;

    let rows = sqlx::query(query)
        .bind(permissions)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(rows
        .into_iter()
        .map(|row| AssignableStaffMember {
            id: row.get("id"),
            full_name: row.try_get("full_name").ok(),
            username: row.get("username"),
        })
        .collect())
}

pub async fn list_open_tasks(pool: &DbPool) -> Result<Vec<HousekeepingTask>, ApiError> {
    let query = format!(
        "{} WHERE t.status IN ('pending', 'in_progress') ORDER BY t.created_at DESC",
        TASK_SELECT
    );

    let rows = sqlx::query(sqlx::AssertSqlSafe(&*query))
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(rows.into_iter().map(row_to_task).collect())
}

pub async fn has_open_task_tx(
    tx: &mut DbTransaction<'_>,
    room_id: i64,
    task_type: &str,
) -> Result<bool, ApiError> {
    let query = r#"
SELECT EXISTS(
    SELECT 1 FROM housekeeping_tasks
    WHERE room_id = $1
      AND task_type = $2
      AND status IN ('pending', 'in_progress')
)
"#;

    let exists = sqlx::query_scalar::<_, bool>(query)
        .bind(room_id)
        .bind(task_type)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(exists)
}

pub async fn insert_checkout_task_tx(
    tx: &mut DbTransaction<'_>,
    room_id: i64,
    created_by: i64,
) -> Result<(), ApiError> {
    let query = r#"
INSERT INTO housekeeping_tasks (room_id, task_type, priority, status, created_by, notes)
VALUES ($1, 'checkout_clean', 'normal', 'pending', $2, 'Auto-created on checkout')
"#;

    sqlx::query(query)
        .bind(room_id)
        .bind(created_by)
        .execute(&mut **tx)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(())
}
