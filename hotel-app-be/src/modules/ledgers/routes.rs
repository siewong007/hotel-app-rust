//! Customer ledger routes
//!
//! Routes for customer ledgers and accounts receivable.

use super::handlers;
use crate::core::db::DbPool;
use axum::{
    Router,
    routing::{get, patch, post},
};

/// Create ledger routes
pub fn routes() -> Router<DbPool> {
    Router::new()
        .route(
            "/ledgers",
            get(handlers::list_customer_ledgers_handler)
                .post(handlers::create_customer_ledger_handler),
        )
        .route(
            "/ledgers/summary",
            get(handlers::get_ledger_summary_handler),
        )
        .route(
            "/ledgers/payments",
            get(handlers::get_ledger_payments_batch_handler),
        )
        .route(
            "/ledgers/company-payments",
            post(handlers::create_company_ledger_payment_handler),
        )
        .route(
            "/ledgers/{id}",
            get(handlers::get_customer_ledger_handler)
                .patch(handlers::update_customer_ledger_handler)
                .delete(handlers::delete_customer_ledger_handler),
        )
        .route(
            "/ledgers/{id}/with-payments",
            get(handlers::get_customer_ledger_with_payments_handler),
        )
        .route(
            "/ledgers/{id}/payments",
            get(handlers::get_ledger_payments_handler)
                .post(handlers::create_ledger_payment_handler),
        )
        .route(
            "/ledgers/{id}/payments/{payment_id}",
            patch(handlers::update_ledger_payment_handler)
                .delete(handlers::delete_ledger_payment_handler),
        )
        .route("/ledgers/{id}/void", post(handlers::void_ledger_handler))
        .route(
            "/ledgers/{id}/reverse",
            post(handlers::create_ledger_reversal_handler),
        )
}
