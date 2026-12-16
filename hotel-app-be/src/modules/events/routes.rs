use axum::{
    Router,
    routing::{get, patch, post},
};

use super::handlers;
use crate::core::db::DbPool;

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/events/venues",
            get(handlers::list_venues_handler).post(handlers::create_venue_handler),
        )
        .route(
            "/events/venues/{id}",
            get(handlers::get_venue_handler)
                .patch(handlers::update_venue_handler)
                .delete(handlers::delete_venue_handler),
        )
        .route(
            "/events",
            get(handlers::list_events_handler).post(handlers::create_event_handler),
        )
        .route("/events/summary", get(handlers::summary_events_handler))
        .route(
            "/events/{id}",
            get(handlers::get_event_handler)
                .patch(handlers::update_event_handler)
                .delete(handlers::delete_event_handler),
        )
        .route(
            "/events/{id}/line-items",
            get(handlers::list_line_items_handler).post(handlers::create_line_item_handler),
        )
        .route(
            "/events/{id}/line-items/{item_id}",
            patch(handlers::update_line_item_handler).delete(handlers::delete_line_item_handler),
        )
        .route(
            "/events/{id}/tasks",
            get(handlers::list_tasks_handler).post(handlers::create_task_handler),
        )
        .route(
            "/events/{id}/tasks/{task_id}",
            patch(handlers::update_task_handler).delete(handlers::delete_task_handler),
        )
        .route("/events/{id}/beo", get(handlers::get_beo_handler))
        .route(
            "/events/{id}/post-to-ledger",
            post(handlers::post_to_ledger_handler),
        )
        .route(
            "/guest-portal/events",
            get(handlers::list_public_events_handler),
        )
}
