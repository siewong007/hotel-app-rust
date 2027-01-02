use axum::{
    Router,
    routing::{get, patch, post},
};

use super::handlers;
use crate::core::db::DbPool;

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/ical/export/{token}",
            get(handlers::export_feed_ics_handler),
        )
        .route(
            "/ical/feeds",
            get(handlers::list_feeds_handler).post(handlers::create_feed_handler),
        )
        .route(
            "/ical/feeds/{id}",
            patch(handlers::update_feed_handler).delete(handlers::delete_feed_handler),
        )
        .route("/ical/feeds/{id}/sync", post(handlers::sync_feed_handler))
        .route(
            "/ical/feeds/{id}/events",
            get(handlers::list_feed_events_handler),
        )
        .route("/ical/conflicts", get(handlers::list_conflicts_handler))
}
