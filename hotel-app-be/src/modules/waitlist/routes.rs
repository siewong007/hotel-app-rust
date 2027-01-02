use axum::{
    Router,
    routing::{get, post},
};

use super::handlers;
use crate::core::db::DbPool;

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/waitlist",
            get(handlers::list_waitlist_handler).post(handlers::create_waitlist_handler),
        )
        .route("/waitlist/matches", get(handlers::matches_waitlist_handler))
        .route(
            "/waitlist/{id}",
            get(handlers::get_waitlist_handler)
                .patch(handlers::update_waitlist_handler)
                .delete(handlers::delete_waitlist_handler),
        )
        .route(
            "/waitlist/{id}/notify",
            post(handlers::notify_waitlist_handler),
        )
        .route(
            "/waitlist/{id}/convert",
            post(handlers::convert_waitlist_handler),
        )
}
