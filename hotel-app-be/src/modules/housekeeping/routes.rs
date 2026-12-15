//! Housekeeping routes

use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
    middleware,
    routing::{get, patch, post},
};

use super::handlers;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::{require_any_permission_helper, require_permission_helper};
use crate::models::{
    AssignableStaffMember, AssignableStaffQuery, CreateHousekeepingTaskRequest,
    HousekeepingBoardResponse, HousekeepingTask, HousekeepingTaskListResponse,
    InspectHousekeepingTaskRequest, ListHousekeepingTasksQuery, UpdateHousekeepingTaskRequest,
};

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route("/housekeeping/tasks", get(list_tasks))
        .route("/housekeeping/tasks", post(create_task))
        .route(
            "/housekeeping/tasks/{id}",
            patch(update_task).delete(delete_task),
        )
        .route("/housekeeping/tasks/{id}/inspect", post(inspect_task))
        .route("/housekeeping/board", get(board))
        .route("/housekeeping/assignable-staff", get(assignable_staff))
        // Task completion can flip a room to available — let availability
        // subscribers see the inventory change like any /rooms mutation.
        .route_layer(middleware::from_fn(
            crate::modules::rooms::routes::publish_inventory_changes,
        ))
}

async fn list_tasks(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<ListHousekeepingTasksQuery>,
) -> Result<Json<HousekeepingTaskListResponse>, ApiError> {
    require_permission_helper(&pool, &headers, "housekeeping:read").await?;
    handlers::list_tasks_handler(State(pool), query).await
}

async fn create_task(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Json(input): Json<CreateHousekeepingTaskRequest>,
) -> Result<Json<HousekeepingTask>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "housekeeping:create").await?;
    handlers::create_task_handler(State(pool), Extension(user_id), Json(input)).await
}

async fn update_task(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(task_id): Path<i64>,
    Json(input): Json<UpdateHousekeepingTaskRequest>,
) -> Result<Json<HousekeepingTask>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "housekeeping:update").await?;
    handlers::update_task_handler(State(pool), Extension(user_id), Path(task_id), Json(input)).await
}

async fn delete_task(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(task_id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = require_permission_helper(&pool, &headers, "housekeeping:manage").await?;
    handlers::delete_task_handler(State(pool), Extension(user_id), Path(task_id)).await
}

async fn inspect_task(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    Path(task_id): Path<i64>,
    Json(input): Json<InspectHousekeepingTaskRequest>,
) -> Result<Json<HousekeepingTask>, ApiError> {
    let user_id = require_any_permission_helper(
        &pool,
        &headers,
        &["housekeeping:update", "housekeeping:manage"],
    )
    .await?;
    handlers::inspect_task_handler(State(pool), Extension(user_id), Path(task_id), Json(input))
        .await
}

async fn board(
    State(pool): State<DbPool>,
    headers: HeaderMap,
) -> Result<Json<HousekeepingBoardResponse>, ApiError> {
    require_permission_helper(&pool, &headers, "housekeeping:read").await?;
    handlers::board_handler(State(pool)).await
}

/// Gated on the write permissions the assignment actions require, so read-only
/// viewers cannot enumerate staff accounts. `maintenance:write` is included
/// because the maintenance scope serves that domain's pickers too.
async fn assignable_staff(
    State(pool): State<DbPool>,
    headers: HeaderMap,
    query: Query<AssignableStaffQuery>,
) -> Result<Json<Vec<AssignableStaffMember>>, ApiError> {
    require_any_permission_helper(
        &pool,
        &headers,
        &[
            "housekeeping:update",
            "housekeeping:manage",
            "maintenance:write",
            "maintenance:manage",
        ],
    )
    .await?;
    handlers::assignable_staff_handler(State(pool), query).await
}
