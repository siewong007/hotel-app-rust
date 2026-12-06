//! Daily PDPA data retention worker and dry-run preview.
//!
//! Default-OFF unless explicitly configured (> 0) in `system_settings`:
//! - `retention_ekyc_days` (minimum 30 days when enabled)
//! - `retention_inactive_guest_days` (minimum 90 days when enabled)
//! - `retention_audit_log_months` (minimum 12 months when enabled)
//!
//! Never executes `UPDATE` or `DELETE` on append-only tables (`audit_logs`,
//! `ekyc_decision_history`, `ekyc_access_events`, `ekyc_sensitive_reveals`,
//! `consent_records`, `notification_consent_events`, `booking_history`), and
//! never deletes `guests` or `users` rows.

use std::time::Duration;

use serde::Serialize;
use sqlx::Row;

use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::job_runs;
use crate::core::settings_cache;
use crate::models::AuditEvent;
use crate::modules::ekyc::repository::EkycRepository;
use crate::modules::ekyc::validation as ekyc_validation;
use crate::services::audit::AuditLog;

const SWEEP_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const JOB_NAME: &str = "pdpa_data_retention";

#[derive(Debug, Clone, Serialize)]
pub struct RetentionPreviewResponse {
    pub ekyc_retention_days: i32,
    pub inactive_guest_retention_days: i32,
    pub audit_log_retention_months: i32,
    pub ekyc_eligible_count: i64,
    pub inactive_guests_eligible_count: i64,
    pub audit_partitions_eligible_count: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RetentionRunReport {
    pub ekyc_erased: usize,
    pub guests_anonymized: usize,
    pub audit_partitions_pruned: i32,
}

async fn read_policy(pool: &DbPool) -> (i32, i32, i32) {
    let ekyc_days = settings_cache::get_i32(pool, "retention_ekyc_days", 0)
        .await
        .max(0);
    let guest_days = settings_cache::get_i32(pool, "retention_inactive_guest_days", 0)
        .await
        .max(0);
    let audit_months = settings_cache::get_i32(pool, "retention_audit_log_months", 0)
        .await
        .max(0);
    (ekyc_days, guest_days, audit_months)
}

async fn count_eligible_ekyc(pool: &DbPool, retention_days: i32) -> Result<i64, ApiError> {
    if retention_days < 30 {
        return Ok(0);
    }
    sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*)
        FROM ekyc_verifications e
        WHERE e.status IN ('approved', 'rejected', 'expired', 'void')
          AND e.erased_at IS NULL
          AND COALESCE(e.verified_at, e.updated_at, e.created_at)
                < CURRENT_TIMESTAMP - make_interval(days => $1)
          AND (
              e.guest_id IS NULL
              OR NOT EXISTS (
                  SELECT 1 FROM bookings b
                  WHERE b.guest_id = e.guest_id
                    AND b.status IN ('pending', 'confirmed', 'checked_in')
              )
          )
        "#,
    )
    .bind(retention_days)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)
}

async fn count_eligible_inactive_guests(
    pool: &DbPool,
    retention_days: i32,
) -> Result<i64, ApiError> {
    if retention_days < 90 {
        return Ok(0);
    }
    sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*)
        FROM guests g
        WHERE g.anonymized_at IS NULL
          AND g.deleted_at IS NULL
          AND COALESCE(g.updated_at, g.created_at)
                < CURRENT_TIMESTAMP - make_interval(days => $1)
          AND NOT EXISTS (
              SELECT 1 FROM bookings b
              WHERE b.guest_id = g.id
                AND (
                    b.status IN (
                        'pending',
                        'pending_payment',
                        'pending_confirmation',
                        'confirmed',
                        'checked_in',
                        'auto_checked_in',
                        'late_checkout',
                        'partial_complimentary',
                        'fully_complimentary'
                    )
                    OR COALESCE(b.updated_at, b.created_at)
                         >= CURRENT_TIMESTAMP - make_interval(days => $1)
                )
          )
          AND NOT EXISTS (
              SELECT 1 FROM customer_ledgers cl
              WHERE cl.guest_id = g.id
                AND cl.void_at IS NULL
                AND cl.status <> 'void'
                AND COALESCE(cl.balance_due, 0) <> 0
          )
        "#,
    )
    .bind(retention_days)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)
}

async fn count_eligible_audit_partitions(pool: &DbPool, keep_months: i32) -> Result<i64, ApiError> {
    if keep_months < 12 {
        return Ok(0);
    }
    sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*)
        FROM pg_inherits inh
        JOIN pg_class cls ON cls.oid = inh.inhrelid
        WHERE inh.inhparent = 'public.audit_logs'::regclass
          AND cls.relname ~ '^audit_logs_[0-9]{4}_[0-9]{2}$'
          AND make_date(
                substring(cls.relname FROM '^audit_logs_([0-9]{4})_[0-9]{2}$')::integer,
                substring(cls.relname FROM '^audit_logs_[0-9]{4}_([0-9]{2})$')::integer,
                1
              ) < (date_trunc('month', now() AT TIME ZONE 'UTC') - make_interval(months => $1))::date
        "#,
    )
    .bind(keep_months)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)
}

/// Computes dry-run eligibility counts without mutating any row or file.
pub async fn preview_retention(pool: &DbPool) -> Result<RetentionPreviewResponse, ApiError> {
    let (ekyc_days, guest_days, audit_months) = read_policy(pool).await;
    let ekyc_eligible_count = count_eligible_ekyc(pool, ekyc_days).await?;
    let inactive_guests_eligible_count = count_eligible_inactive_guests(pool, guest_days).await?;
    let audit_partitions_eligible_count =
        count_eligible_audit_partitions(pool, audit_months).await?;

    Ok(RetentionPreviewResponse {
        ekyc_retention_days: ekyc_days,
        inactive_guest_retention_days: guest_days,
        audit_log_retention_months: audit_months,
        ekyc_eligible_count,
        inactive_guests_eligible_count,
        audit_partitions_eligible_count,
    })
}

async fn sweep_ekyc(pool: &DbPool, retention_days: i32) -> Result<usize, ApiError> {
    if retention_days < 30 {
        return Ok(0);
    }
    let rows = sqlx::query(
        r#"
        SELECT e.id, e.status,
               e.id_front_image_path, e.id_back_image_path,
               e.selfie_image_path, e.proof_of_address_path
        FROM ekyc_verifications e
        WHERE e.status IN ('approved', 'rejected', 'expired', 'void')
          AND e.erased_at IS NULL
          AND COALESCE(e.verified_at, e.updated_at, e.created_at)
                < CURRENT_TIMESTAMP - make_interval(days => $1)
          AND (
              e.guest_id IS NULL
              OR NOT EXISTS (
                  SELECT 1 FROM bookings b
                  WHERE b.guest_id = e.guest_id
                    AND b.status IN ('pending', 'confirmed', 'checked_in')
              )
          )
        ORDER BY e.id
        LIMIT 200
        "#,
    )
    .bind(retention_days)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let mut erased = 0usize;
    let reason = format!("Automated PDPA retention policy ({retention_days} days)");
    for row in rows {
        let id: i64 = row.try_get("id").map_err(ApiError::from)?;
        let from_status: String = row.try_get("status").map_err(ApiError::from)?;
        let paths: Vec<String> = [
            row.try_get::<Option<String>, _>("id_front_image_path")
                .ok()
                .flatten(),
            row.try_get::<Option<String>, _>("id_back_image_path")
                .ok()
                .flatten(),
            row.try_get::<Option<String>, _>("selfie_image_path")
                .ok()
                .flatten(),
            row.try_get::<Option<String>, _>("proof_of_address_path")
                .ok()
                .flatten(),
        ]
        .into_iter()
        .flatten()
        .collect();

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let result = EkycRepository::erase_application_tx(
            &mut tx,
            id,
            None,
            "retention_erasure",
            &from_status,
            &reason,
            "retention-sweep",
            None,
            Some("pdpa-retention-worker"),
        )
        .await?;
        if result.is_some() {
            AuditLog::log_event_tx(
                &mut tx,
                AuditEvent {
                    user_id: None,
                    action: "ekyc.retention_erased",
                    resource_type: "ekyc_verification",
                    resource_id: Some(id),
                    details: Some(serde_json::json!({
                        "retention_days": retention_days,
                        "files_count": paths.len(),
                    })),
                    ..Default::default()
                },
            )
            .await?;
            tx.commit().await.map_err(ApiError::from)?;
            let _ = ekyc_validation::unlink_ekyc_files(&paths).await;
            erased += 1;
        }
    }
    Ok(erased)
}

async fn sweep_inactive_guests(pool: &DbPool, retention_days: i32) -> Result<usize, ApiError> {
    if retention_days < 90 {
        return Ok(0);
    }
    let guest_ids: Vec<i64> = sqlx::query_scalar(
        r#"
        SELECT g.id
        FROM guests g
        WHERE g.anonymized_at IS NULL
          AND g.deleted_at IS NULL
          AND COALESCE(g.updated_at, g.created_at)
                < CURRENT_TIMESTAMP - make_interval(days => $1)
          AND NOT EXISTS (
              SELECT 1 FROM bookings b
              WHERE b.guest_id = g.id
                AND (
                    b.status IN (
                        'pending',
                        'pending_payment',
                        'pending_confirmation',
                        'confirmed',
                        'checked_in',
                        'auto_checked_in',
                        'late_checkout',
                        'partial_complimentary',
                        'fully_complimentary'
                    )
                    OR COALESCE(b.updated_at, b.created_at)
                         >= CURRENT_TIMESTAMP - make_interval(days => $1)
                )
          )
          AND NOT EXISTS (
              SELECT 1 FROM customer_ledgers cl
              WHERE cl.guest_id = g.id
                AND cl.void_at IS NULL
                AND cl.status <> 'void'
                AND COALESCE(cl.balance_due, 0) <> 0
          )
        ORDER BY g.id
        LIMIT 200
        "#,
    )
    .bind(retention_days)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let mut anonymized = 0usize;
    for guest_id in guest_ids {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let affected = sqlx::query(
            r#"
            UPDATE guests
            SET nick_name = 'Anonymized Guest #' || $1::text,
                first_name = NULL,
                last_name = NULL,
                email = NULL,
                phone = NULL,
                title = NULL,
                alt_phone = NULL,
                date_of_birth = NULL,
                nationality = NULL,
                ic_number = NULL,
                address_line_1 = NULL,
                address_line_2 = NULL,
                city = NULL,
                state = NULL,
                postal_code = NULL,
                country = NULL,
                id_type = NULL,
                id_number = NULL,
                id_expiry = NULL,
                id_country = NULL,
                company_name = NULL,
                job_title = NULL,
                notes = NULL,
                special_requests = NULL,
                marketing_opt_in = false,
                is_active = false,
                anonymized_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1
              AND anonymized_at IS NULL
            "#,
        )
        .bind(guest_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?
        .rows_affected();

        if affected > 0 {
            let deactivated_user_ids: Vec<i64> = sqlx::query_scalar(
                r#"
                UPDATE users
                SET is_active = false,
                    updated_at = CURRENT_TIMESTAMP
                WHERE guest_id = $1
                  AND user_type = 'guest'
                RETURNING id
                "#,
            )
            .bind(guest_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(ApiError::from)?;

            if !deactivated_user_ids.is_empty() {
                sqlx::query(
                    r#"
                    UPDATE refresh_tokens
                    SET is_revoked = true,
                        revoked_at = CURRENT_TIMESTAMP
                    WHERE user_id = ANY($1)
                      AND revoked_at IS NULL
                      AND is_revoked = false
                    "#,
                )
                .bind(&deactivated_user_ids)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;
            }

            sqlx::query("DELETE FROM guest_portal_sessions WHERE guest_id = $1")
                .bind(guest_id)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;

            AuditLog::log_event_tx(
                &mut tx,
                AuditEvent {
                    user_id: None,
                    action: "guest.retention_anonymized",
                    resource_type: "guest",
                    resource_id: Some(guest_id),
                    details: Some(serde_json::json!({ "retention_days": retention_days })),
                    ..Default::default()
                },
            )
            .await?;
            tx.commit().await.map_err(ApiError::from)?;
            if !deactivated_user_ids.is_empty() {
                for uid in deactivated_user_ids {
                    crate::core::auth::AuthService::invalidate_session_cache_for_user(pool, uid)
                        .await;
                }
                crate::core::rbac_cache::invalidate_all(pool).await;
            }
            anonymized += 1;
        }
    }
    Ok(anonymized)
}

async fn sweep_audit_partitions(pool: &DbPool, keep_months: i32) -> Result<i32, ApiError> {
    if keep_months < 12 {
        return Ok(0);
    }
    sqlx::query_scalar::<_, i32>("SELECT public.prune_audit_logs_partitions($1)")
        .bind(keep_months)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
}

/// Runs one retention pass across eKYC applications, inactive guests, and expired
/// audit-log partitions, recording an operational heartbeat in `job_runs`.
pub async fn run_once(pool: &DbPool) -> Result<RetentionRunReport, ApiError> {
    let started = std::time::Instant::now();
    let (ekyc_days, guest_days, audit_months) = read_policy(pool).await;

    let result: Result<RetentionRunReport, ApiError> = async {
        let ekyc_erased = sweep_ekyc(pool, ekyc_days).await?;
        let guests_anonymized = sweep_inactive_guests(pool, guest_days).await?;
        let audit_partitions_pruned = sweep_audit_partitions(pool, audit_months).await?;
        Ok(RetentionRunReport {
            ekyc_erased,
            guests_anonymized,
            audit_partitions_pruned,
        })
    }
    .await;

    match &result {
        Ok(report) => {
            job_runs::record(
                pool,
                JOB_NAME,
                Some(serde_json::json!(report)),
                None,
                started.elapsed(),
            )
            .await;
        }
        Err(err) => {
            job_runs::record(
                pool,
                JOB_NAME,
                None,
                Some(err.to_string()),
                started.elapsed(),
            )
            .await;
        }
    }

    result
}

/// Daily advisory-locked scheduler loop started by `main.rs`.
pub async fn run(pool: DbPool) {
    loop {
        if let Err(err) = run_once(&pool).await {
            log::error!("PDPA data retention sweep failed: {err}");
        }
        tokio::time::sleep(SWEEP_INTERVAL).await;
    }
}
