//! Reject overdue bank-transfer receipts and unstarted PayPal attempts.

use std::time::Duration;

use super::service;
use crate::core::db::DbPool;

const POLL_INTERVAL: Duration = Duration::from_secs(60);

/// The scheduler loop. Never returns under normal operation; multi-replica
/// deployments drive it under `core::leader::spawn_exclusive`.
pub async fn run(pool: DbPool) {
    log::info!(
        "Payment receipt scheduler started (polling every {}s)",
        POLL_INTERVAL.as_secs()
    );
    loop {
        let started = std::time::Instant::now();
        let outcome = tick(&pool).await;
        crate::core::job_runs::record_outcome(
            &pool,
            "payment_receipts",
            &outcome,
            started.elapsed(),
        )
        .await;
        if let Err(error) = &outcome {
            log::warn!("Payment receipt scheduler tick failed: {error}");
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

async fn tick(pool: &DbPool) -> Result<serde_json::Value, crate::core::error::ApiError> {
    let rejected = service::reject_expired_receipt_requests(pool).await?;
    if rejected > 0 {
        log::info!(
            "Automatically rejected {rejected} payment claim(s) with overdue receipt requests"
        );
    }
    let expired_paypal = service::reject_expired_paypal_attempts(pool).await?;
    if expired_paypal > 0 {
        log::info!("Automatically released {expired_paypal} stale PayPal payment attempt(s)");
    }
    if rejected > 0 || expired_paypal > 0 {
        crate::modules::system::notifications::publish_notifications_changed(pool);
        crate::modules::system::notifications::publish_domain_changed(pool, "payments");
    }
    let support_sla_alerts =
        crate::modules::system::notifications::sweep_support_sla_notifications(pool).await?;
    let utility_overdue_alerts =
        crate::modules::utilities::service::sweep_utility_overdue_notifications(pool).await?;
    Ok(serde_json::json!({
        "rejected_receipts": rejected,
        "expired_paypal_attempts": expired_paypal,
        "support_sla_alerts": support_sla_alerts,
        "utility_overdue_alerts": utility_overdue_alerts,
    }))
}
