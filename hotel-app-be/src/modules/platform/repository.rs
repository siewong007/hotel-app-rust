//! SQL queries for `vps-core` platform health and summary probes.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::Row;

use crate::core::db::DbPool;
use crate::core::error::ApiError;

pub struct SummaryCounts {
    pub checkins_today: i64,
    pub pending_bank_transfers: i64,
    pub pending_ekyc: i64,
    pub waiting_support: i64,
    pub urgent_maintenance: i64,
}

pub async fn probe_db(pool: &DbPool) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT 1").execute(pool).await.map(|_| ())
}

pub async fn last_backup_at(pool: &DbPool) -> Option<DateTime<Utc>> {
    let from_audit: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT MAX(created_at) FROM audit_logs \
         WHERE resource_type = 'data_transfer' \
           AND action IN ('data_export', 'data_backup', 'backup_created')",
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    let from_jobs: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT MAX(created_at) FROM job_runs \
         WHERE job_name IN ('backup', 'data_backup', 'data_transfer_backup') \
           AND status = 'ok'",
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    match (from_audit, from_jobs) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

pub async fn summary_counts(pool: &DbPool, today: NaiveDate) -> Result<SummaryCounts, ApiError> {
    let counts = sqlx::query(
        r#"
        SELECT
            (SELECT COUNT(*) FROM bookings
             WHERE check_in_date = $1
               AND status NOT IN ('voided', 'comp_void', 'no_show')) AS checkins_today,
            (SELECT COUNT(*) FROM payments
             WHERE status = 'pending'
               AND payment_method = 'bank_transfer') AS pending_bank_transfers,
            (SELECT COUNT(*) FROM ekyc_verifications
             WHERE status IN (
                 'submitted', 'automated_review', 'pending_manual_review',
                 'in_review', 'escalated', 'on_hold'
             )) AS pending_ekyc,
            (SELECT COUNT(*) FROM support_conversations
             WHERE status = 'waiting_for_staff') AS waiting_support,
            (SELECT COUNT(*) FROM maintenance_tickets
             WHERE status NOT IN ('resolved', 'closed')
               AND priority IN ('high', 'critical')) AS urgent_maintenance
        "#,
    )
    .bind(today)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    Ok(SummaryCounts {
        checkins_today: counts.get::<i64, _>("checkins_today"),
        pending_bank_transfers: counts.get::<i64, _>("pending_bank_transfers"),
        pending_ekyc: counts.get::<i64, _>("pending_ekyc"),
        waiting_support: counts.get::<i64, _>("waiting_support"),
        urgent_maintenance: counts.get::<i64, _>("urgent_maintenance"),
    })
}
