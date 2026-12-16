use axum::{
    Router,
    routing::{get, patch, post},
};

use super::handlers;
use crate::core::db::DbPool;

pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/utilities/tariffs",
            get(handlers::list_tariffs_handler).post(handlers::create_tariff_handler),
        )
        .route(
            "/utilities/tariffs/{id}",
            patch(handlers::update_tariff_handler).delete(handlers::delete_tariff_handler),
        )
        .route(
            "/utilities/meters",
            get(handlers::list_meters_handler).post(handlers::create_meter_handler),
        )
        .route(
            "/utilities/meters/{id}",
            get(handlers::get_meter_handler)
                .patch(handlers::update_meter_handler)
                .delete(handlers::delete_meter_handler),
        )
        .route("/utilities/readings", get(handlers::list_readings_handler))
        .route(
            "/utilities/meters/{id}/readings",
            get(handlers::list_meter_readings_handler).post(handlers::record_reading_handler),
        )
        .route(
            "/utilities/readings/{id}/acknowledge",
            post(handlers::acknowledge_reading_handler),
        )
        .route(
            "/utilities/bills",
            get(handlers::list_bills_handler).post(handlers::create_bill_handler),
        )
        .route(
            "/utilities/bills/{id}",
            get(handlers::get_bill_handler)
                .patch(handlers::update_bill_handler)
                .delete(handlers::delete_bill_handler),
        )
        .route(
            "/utilities/bills/{id}/approve",
            post(handlers::approve_bill_handler),
        )
        .route(
            "/utilities/bills/{id}/pay",
            post(handlers::pay_bill_handler),
        )
        .route("/utilities/analytics", get(handlers::analytics_handler))
}
