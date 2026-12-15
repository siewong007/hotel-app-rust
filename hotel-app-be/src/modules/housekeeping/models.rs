//! Housekeeping domain models

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HousekeepingTask {
    pub id: i64,
    pub room_id: i64,
    pub room_number: String,
    pub room_type: String,
    pub task_type: String,
    pub priority: String,
    pub status: String,
    pub assigned_to: Option<i64>,
    pub assigned_to_name: Option<String>,
    pub scheduled_date: Option<NaiveDate>,
    pub task_date: NaiveDate,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub notes: Option<String>,
    pub inspection_notes: Option<String>,
    pub items_used: Option<Value>,
    pub checklist_json: Value,
    pub inspected_by: Option<i64>,
    pub inspected_by_name: Option<String>,
    pub inspected_at: Option<DateTime<Utc>>,
    pub inspection_passed: Option<bool>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<i64>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateHousekeepingTaskRequest {
    pub room_id: i64,
    pub task_type: Option<String>,
    pub priority: Option<String>,
    pub assigned_to: Option<i64>,
    pub scheduled_date: Option<NaiveDate>,
    pub notes: Option<String>,
    pub inspection_notes: Option<String>,
    pub items_used: Option<Value>,
    #[serde(default)]
    pub checklist_json: Option<Value>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateHousekeepingTaskRequest {
    pub priority: Option<String>,
    pub status: Option<String>,
    pub assigned_to: Option<i64>,
    pub scheduled_date: Option<NaiveDate>,
    pub notes: Option<String>,
    pub inspection_notes: Option<String>,
    pub items_used: Option<Value>,
    #[serde(default)]
    pub checklist_json: Option<Value>,
    /// `assigned_to` is a COALESCE patch and cannot clear an assignee; this flag
    /// is the explicit "unassign" path.
    pub clear_assignee: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct InspectHousekeepingTaskRequest {
    #[serde(alias = "inspection_passed")]
    pub passed: bool,
    pub inspection_notes: Option<String>,
    #[serde(default)]
    pub checklist_json: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct ListHousekeepingTasksQuery {
    pub status: Option<String>,
    pub task_type: Option<String>,
    pub room_id: Option<i64>,
    pub assigned_to: Option<i64>,
    /// `true` lists only unassigned tasks, `false` only assigned ones.
    pub unassigned: Option<bool>,
    pub scheduled_date: Option<NaiveDate>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct AssignableStaffQuery {
    /// Which permission set to resolve: `housekeeping` (default) or `maintenance`.
    pub scope: Option<String>,
}

/// Minimal staff identity for assignment pickers — no email, roles, or PII
/// beyond a display name.
#[derive(Debug, Clone, Serialize)]
pub struct AssignableStaffMember {
    pub id: i64,
    pub full_name: Option<String>,
    pub username: String,
}

#[derive(Debug, Serialize)]
pub struct HousekeepingTaskListResponse {
    pub items: Vec<HousekeepingTask>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct HousekeepingBoardRoom {
    pub id: i64,
    pub room_number: String,
    pub room_type: String,
    pub floor: Option<i32>,
    pub status: String,
    pub open_task: Option<HousekeepingTask>,
}

#[derive(Debug, Serialize)]
pub struct HousekeepingBoardResponse {
    pub rooms: Vec<HousekeepingBoardRoom>,
}

#[derive(Debug, Clone)]
pub struct HousekeepingTaskPatch {
    pub priority: Option<String>,
    pub status: Option<String>,
    pub assigned_to: Option<i64>,
    pub scheduled_date: Option<NaiveDate>,
    pub notes: Option<String>,
    pub inspection_notes: Option<String>,
    pub items_used: Option<Value>,
    pub checklist_json: Option<Value>,
    pub clear_assignee: bool,
}
