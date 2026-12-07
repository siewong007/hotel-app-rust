//! Financial & System Integrity Verifier + Self-Healing Reconciliation Engine.
//!
//! Runs 10 read-only invariant checks inside a `READ ONLY` transaction covering
//! booking payment status algebra, materialized invoice settlements, customer
//! ledger balances, orphaned portal sessions, stuck PayPal locks, night-audit
//! postings, room occupancy sync, booking/room integrity, overlapping active
//! tax schedules, and required system number sequences.
//!
//! Only explicitly safe, idempotent drift classes (payment status derivation,
//! invoice paid_amount resync, ledger balance/status resync, expired/orphaned
//! portal session pruning) are auto-healable under `FOR UPDATE` row locks.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::core::alerting::{AlertSeverity, emit_alert};
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;

const SAMPLE_LIMIT: i64 = 20;

const REQUIRED_NUMBER_SEQUENCES: &[&str] = &[
    "INVOICE", "FOLIO_GF", "FOLIO_MF", "FOLIO_CL", "FOLIO_GP", "FOLIO_AR", "BOOKING", "VOUCHER",
];

pub const AUTO_HEALABLE_CHECK_IDS: &[&str] = &[
    "booking_payment_status_drift",
    "invoice_settlement_drift",
    "ledger_balance_drift",
    "orphaned_guest_portal_sessions",
];

pub const ALL_CHECK_IDS: &[&str] = &[
    "booking_payment_status_drift",
    "invoice_settlement_drift",
    "ledger_balance_drift",
    "orphaned_guest_portal_sessions",
    "stuck_paypal_processing",
    "failed_night_audit_runs",
    "room_status_booking_mismatch",
    "active_bookings_invalid_references",
    "overlapping_active_tax_schedules",
    "broken_number_sequences",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IntegrityCheckItem {
    pub id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
    pub drift_count: i64,
    pub auto_healable: bool,
    pub sample_ids: Vec<i64>,
    pub summary: String,
    pub details: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrityReport {
    pub checked_at: DateTime<Utc>,
    pub overall_status: String,
    pub total_checks: usize,
    pub failing_checks: usize,
    pub total_drift_items: i64,
    pub checks: Vec<IntegrityCheckItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReconcileRequest {
    #[serde(default)]
    pub check_ids: Option<Vec<String>>,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReconcileActionResult {
    pub check_id: String,
    pub healed_count: i64,
    pub skipped_count: i64,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReconcileResponse {
    pub reconciled_at: DateTime<Utc>,
    pub dry_run: bool,
    pub results: Vec<ReconcileActionResult>,
    pub post_report: IntegrityReport,
}

const BOOKING_PAYMENT_DRIFT_SQL: &str = r#"
WITH pay_agg AS (
    SELECT
        p.booking_id,
        COALESCE(SUM(CASE
            WHEN p.status IN ('completed', 'refunded')
             AND COALESCE(p.payment_type, 'booking') NOT IN ('deposit', 'refund')
            THEN p.amount - COALESCE(p.refund_amount, 0)
            ELSE 0
        END), 0) AS room_gross_less_inrow,
        COALESCE(SUM(CASE
            WHEN p.status = 'refunded'
             AND COALESCE(p.payment_type, 'booking') NOT IN ('deposit', 'refund')
            THEN p.amount - COALESCE(p.refund_amount, 0)
            ELSE 0
        END), 0) AS refunded_original_rows,
        COALESCE(SUM(CASE
            WHEN COALESCE(p.payment_type, 'booking') = 'refund'
             AND p.status IN ('completed', 'refunded')
            THEN p.amount
            ELSE 0
        END), 0) AS refund_rows_total
    FROM payments p
    GROUP BY p.booking_id
),
calc AS (
    SELECT
        b.id,
        COALESCE(b.payment_status, '') AS current_status,
        CASE
            WHEN COALESCE(b.total_amount, 0) <= 0 THEN 'paid'
            WHEN (COALESCE(pa.room_gross_less_inrow, 0) - GREATEST(COALESCE(pa.refund_rows_total, 0) - COALESCE(pa.refunded_original_rows, 0), 0)) <= 0 THEN 'unpaid'
            WHEN (COALESCE(pa.room_gross_less_inrow, 0) - GREATEST(COALESCE(pa.refund_rows_total, 0) - COALESCE(pa.refunded_original_rows, 0), 0)) < b.total_amount - 0.01 THEN 'partial'
            ELSE 'paid'
        END AS expected_status
    FROM bookings b
    LEFT JOIN pay_agg pa ON pa.booking_id = b.id
    WHERE b.status NOT IN ('voided', 'cancelled', 'no_show', 'fully_complimentary')
)
SELECT id FROM calc WHERE current_status <> expected_status ORDER BY id
"#;

const INVOICE_SETTLEMENT_DRIFT_SQL: &str = r#"
WITH pay_agg AS (
    SELECT
        p.booking_id,
        COALESCE(SUM(CASE
            WHEN p.status IN ('completed', 'refunded')
             AND COALESCE(p.payment_type, 'booking') NOT IN ('deposit', 'refund')
            THEN p.amount - COALESCE(p.refund_amount, 0)
            ELSE 0
        END), 0) AS room_gross_less_inrow,
        COALESCE(SUM(CASE
            WHEN p.status = 'refunded'
             AND COALESCE(p.payment_type, 'booking') NOT IN ('deposit', 'refund')
            THEN p.amount - COALESCE(p.refund_amount, 0)
            ELSE 0
        END), 0) AS refunded_original_rows,
        COALESCE(SUM(CASE
            WHEN COALESCE(p.payment_type, 'booking') = 'refund'
             AND p.status IN ('completed', 'refunded')
            THEN p.amount
            ELSE 0
        END), 0) AS refund_rows_total
    FROM payments p
    GROUP BY p.booking_id
),
calc AS (
    SELECT
        i.id,
        COALESCE(i.paid_amount, 0) AS current_paid,
        COALESCE(i.total_amount, 0) AS total_amount,
        COALESCE(i.status, 'draft') AS current_status,
        LEAST(
            COALESCE(i.total_amount, 0),
            GREATEST(
                0,
                COALESCE(pa.room_gross_less_inrow, 0) - GREATEST(COALESCE(pa.refund_rows_total, 0) - COALESCE(pa.refunded_original_rows, 0), 0)
            )
        ) AS expected_paid
    FROM invoices i
    LEFT JOIN pay_agg pa ON pa.booking_id = i.booking_id
    WHERE COALESCE(i.status, 'draft') <> 'void'
)
SELECT id FROM calc
WHERE ABS(current_paid - expected_paid) > 0.01
   OR (expected_paid >= total_amount - 0.01 AND total_amount > 0 AND current_status <> 'paid')
   OR (expected_paid < total_amount - 0.01 AND current_status = 'paid')
ORDER BY id
"#;

const LEDGER_BALANCE_DRIFT_SQL: &str = r#"
WITH pay_sum AS (
    SELECT ledger_id, COALESCE(SUM(payment_amount), 0) AS actual_paid
    FROM customer_ledger_payments
    GROUP BY ledger_id
),
calc AS (
    SELECT
        l.id,
        COALESCE(l.amount, 0) AS amount,
        COALESCE(l.paid_amount, 0) AS current_paid,
        l.status AS current_status,
        LEAST(COALESCE(l.amount, 0), GREATEST(0, COALESCE(ps.actual_paid, 0))) AS expected_paid
    FROM customer_ledgers l
    LEFT JOIN pay_sum ps ON ps.ledger_id = l.id
    WHERE l.status <> 'void'
      AND l.void_at IS NULL
      AND COALESCE(l.is_reversal, false) = false
)
SELECT id FROM calc
WHERE ABS(current_paid - expected_paid) > 0.01
   OR (expected_paid >= amount - 0.01 AND current_status <> 'paid')
   OR (expected_paid <= 0 AND amount > 0.01 AND current_status IN ('paid', 'partial'))
   OR (expected_paid > 0 AND expected_paid < amount - 0.01 AND current_status NOT IN ('partial', 'overdue'))
ORDER BY id
"#;

const ORPHANED_PORTAL_SESSIONS_SQL: &str = r#"
SELECT s.id
FROM guest_portal_sessions s
WHERE s.expires_at <= CURRENT_TIMESTAMP
   OR (
       EXISTS (
           SELECT 1 FROM users u
           WHERE u.guest_id = s.guest_id
             AND u.user_type::text = 'guest'
             AND (u.is_active = false OR u.deleted_at IS NOT NULL OR COALESCE(u.is_locked, false) = true)
       )
       AND NOT EXISTS (
           SELECT 1 FROM users u2
           WHERE u2.guest_id = s.guest_id
             AND u2.user_type::text = 'guest'
             AND u2.is_active = true
             AND u2.deleted_at IS NULL
             AND COALESCE(u2.is_locked, false) = false
       )
   )
ORDER BY s.id
"#;

struct CheckSpec<'a> {
    id: &'a str,
    category: &'a str,
    title: &'a str,
    fail_severity: &'a str,
    auto_healable: bool,
    ok_summary: &'a str,
    fail_summary_prefix: &'a str,
}

fn make_item(spec: CheckSpec<'_>, ids: Vec<i64>, details: serde_json::Value) -> IntegrityCheckItem {
    let drift_count = ids.len() as i64;
    let severity = if drift_count > 0 {
        spec.fail_severity.to_string()
    } else {
        "ok".to_string()
    };
    let sample_ids = ids.into_iter().take(SAMPLE_LIMIT as usize).collect();
    let summary = if drift_count == 0 {
        spec.ok_summary.to_string()
    } else {
        format!(
            "{}: {drift_count} item(s) detected",
            spec.fail_summary_prefix
        )
    };
    IntegrityCheckItem {
        id: spec.id.to_string(),
        category: spec.category.to_string(),
        title: spec.title.to_string(),
        severity,
        drift_count,
        auto_healable: spec.auto_healable,
        sample_ids,
        summary,
        details,
    }
}

pub async fn run_integrity_check(pool: &DbPool) -> Result<IntegrityReport, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    let mut checks = Vec::with_capacity(10);

    // 1. Booking payment status drift (auto-healable)
    let booking_drift_ids: Vec<i64> = sqlx::query_scalar(BOOKING_PAYMENT_DRIFT_SQL)
        .fetch_all(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    checks.push(make_item(
        CheckSpec {
            id: "booking_payment_status_drift",
            category: "payments",
            title: "Booking payment status vs canonical payments",
            fail_severity: "critical",
            auto_healable: true,
            ok_summary: "All active booking payment statuses match canonical settlement totals",
            fail_summary_prefix: "Bookings with stale payment_status",
        },
        booking_drift_ids,
        serde_json::json!({ "rule": "two-row refund algebra" }),
    ));

    // 2. Invoice settlement drift (auto-healable)
    let invoice_drift_ids: Vec<i64> = sqlx::query_scalar(INVOICE_SETTLEMENT_DRIFT_SQL)
        .fetch_all(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    checks.push(make_item(
        CheckSpec {
            id: "invoice_settlement_drift",
            category: "invoices",
            title: "Materialized invoices vs settled booking payments",
            fail_severity: "critical",
            auto_healable: true,
            ok_summary: "All non-void invoices reflect settled booking payments",
            fail_summary_prefix: "Invoices out of sync with booking payments",
        },
        invoice_drift_ids,
        serde_json::json!({ "rule": "paid_amount and status sync" }),
    ));

    // 3. Customer ledger balance drift (auto-healable)
    let ledger_drift_ids: Vec<i64> = sqlx::query_scalar(LEDGER_BALANCE_DRIFT_SQL)
        .fetch_all(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    checks.push(make_item(
        CheckSpec {
            id: "ledger_balance_drift",
            category: "ledgers",
            title: "Customer ledger paid_amount & status vs ledger payments",
            fail_severity: "critical",
            auto_healable: true,
            ok_summary: "All active customer ledgers reconcile cleanly with payment rows",
            fail_summary_prefix: "Ledgers out of sync with payment rows",
        },
        ledger_drift_ids,
        serde_json::json!({ "rule": "SUM(customer_ledger_payments)" }),
    ));

    // 4. Orphaned or expired guest portal sessions (auto-healable)
    let portal_drift_ids: Vec<i64> = sqlx::query_scalar(ORPHANED_PORTAL_SESSIONS_SQL)
        .fetch_all(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    checks.push(make_item(
        CheckSpec {
            id: "orphaned_guest_portal_sessions",
            category: "security",
            title: "Expired or locked/deleted guest portal sessions",
            fail_severity: "warning",
            auto_healable: true,
            ok_summary: "No expired or orphaned guest portal sessions remain",
            fail_summary_prefix: "Expired or orphaned portal sessions present",
        },
        portal_drift_ids,
        serde_json::json!({ "rule": "expires_at <= now OR disabled guest account" }),
    ));

    // 5. Stuck PayPal processing locks (manual review)
    let stuck_paypal_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM payments \
         WHERE status = 'processing' \
           AND COALESCE(processed_at, created_at) < CURRENT_TIMESTAMP - INTERVAL '15 minutes' \
         ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    checks.push(make_item(
        CheckSpec {
            id: "stuck_paypal_processing",
            category: "payments",
            title: "Stale PayPal capture locks (> 15 min)",
            fail_severity: "critical",
            auto_healable: false,
            ok_summary: "No PayPal payments are stuck in processing",
            fail_summary_prefix: "PayPal payments stuck in processing lock (manual gateway check needed)",
        },
        stuck_paypal_ids,
        serde_json::json!({ "threshold_minutes": 15 }),
    ));

    // 6. Failed night audit runs or unbalanced posted nights (manual review)
    let bad_audit_run_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM night_audit_runs WHERE status <> 'completed' ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    let unbalanced_posted_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM night_audit_posted_nights \
         WHERE ABS((room_charge + service_tax + tourism_tax + extra_bed_charge + extra_bed_tax) - total_posted) > 0.01 \
         ORDER BY id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    let mut audit_ids = bad_audit_run_ids.clone();
    audit_ids.extend(unbalanced_posted_ids.iter().copied());
    checks.push(make_item(
        CheckSpec {
            id: "failed_night_audit_runs",
            category: "night_audit",
            title: "Night audit run status & posted-night arithmetic",
            fail_severity: "critical",
            auto_healable: false,
            ok_summary: "All night audit runs completed and posted-night totals balance",
            fail_summary_prefix: "Incomplete night audit runs or unbalanced posted nights",
        },
        audit_ids,
        serde_json::json!({
            "failed_runs": bad_audit_run_ids.len(),
            "unbalanced_postings": unbalanced_posted_ids.len(),
        }),
    ));

    // 7. Room occupancy status vs checked_in bookings (manual review)
    let room_mismatch_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT r.id FROM rooms r \
         WHERE COALESCE(r.is_active, true) = true \
           AND ( \
               (r.status = 'occupied' AND NOT EXISTS (SELECT 1 FROM bookings b WHERE b.room_id = r.id AND b.status = 'checked_in')) \
               OR (r.status = 'available' AND EXISTS (SELECT 1 FROM bookings b WHERE b.room_id = r.id AND b.status = 'checked_in')) \
           ) \
         ORDER BY r.id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    checks.push(make_item(
        CheckSpec {
            id: "room_status_booking_mismatch",
            category: "rooms",
            title: "Room occupancy status vs checked-in bookings",
            fail_severity: "warning",
            auto_healable: false,
            ok_summary: "All active room statuses match checked-in stays",
            fail_summary_prefix: "Rooms disagree with checked_in booking state",
        },
        room_mismatch_ids,
        serde_json::json!({ "rule": "occupied <-> checked_in" }),
    ));

    // 8. Active bookings with invalid dates or inactive room references (manual review)
    let invalid_booking_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT b.id FROM bookings b \
         JOIN rooms r ON r.id = b.room_id \
         WHERE b.status NOT IN ('voided', 'cancelled', 'no_show', 'checked_out') \
           AND (b.check_out_date < b.check_in_date OR COALESCE(r.is_active, true) = false) \
         ORDER BY b.id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    checks.push(make_item(
        CheckSpec {
            id: "active_bookings_invalid_references",
            category: "bookings",
            title: "Active bookings with invalid dates or inactive rooms",
            fail_severity: "critical",
            auto_healable: false,
            ok_summary: "All active bookings reference active rooms with valid date ranges",
            fail_summary_prefix: "Active bookings have invalid dates or inactive rooms",
        },
        invalid_booking_ids,
        serde_json::json!({ "rule": "check_out >= check_in AND room.is_active" }),
    ));

    // 9. Overlapping active tax rate schedules (manual review)
    let tax_overlap_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT a.id \
         FROM public.tax_rate_schedules a \
         JOIN public.tax_rate_schedules b \
           ON a.id < b.id AND a.tax_code = b.tax_code \
         WHERE a.is_active = true AND b.is_active = true \
           AND daterange(a.effective_from, COALESCE(a.effective_to, '9999-12-31'::date), '[]') \
               && daterange(b.effective_from, COALESCE(b.effective_to, '9999-12-31'::date), '[]') \
         ORDER BY a.id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    checks.push(make_item(
        CheckSpec {
            id: "overlapping_active_tax_schedules",
            category: "taxes",
            title: "Overlapping active ADR 018 tax rate schedules",
            fail_severity: "warning",
            auto_healable: false,
            ok_summary: "All active tax schedules have non-overlapping effective date windows",
            fail_summary_prefix: "Active tax schedules have overlapping date ranges",
        },
        tax_overlap_ids,
        serde_json::json!({ "table": "tax_rate_schedules" }),
    ));

    // 10. Broken or inactive required system number sequences (manual review)
    let active_codes: HashSet<String> = sqlx::query_scalar::<_, String>(
        "SELECT seq_code FROM public.number_sequences WHERE is_active = true",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?
    .into_iter()
    .collect();
    let missing_codes: Vec<String> = REQUIRED_NUMBER_SEQUENCES
        .iter()
        .filter(|code| !active_codes.contains(**code))
        .map(|code| (*code).to_string())
        .collect();
    let missing_count = missing_codes.len() as i64;
    checks.push(IntegrityCheckItem {
        id: "broken_number_sequences".to_string(),
        category: "sequences".to_string(),
        title: "Required system folio & document number sequences".to_string(),
        severity: if missing_count > 0 {
            "warning".to_string()
        } else {
            "ok".to_string()
        },
        drift_count: missing_count,
        auto_healable: false,
        sample_ids: Vec::new(),
        summary: if missing_count == 0 {
            "All required system number sequences are present and active".to_string()
        } else {
            format!(
                "Missing or inactive system sequence(s): {}",
                missing_codes.join(", ")
            )
        },
        details: serde_json::json!({ "missing_or_inactive": missing_codes }),
    });

    tx.rollback().await.map_err(ApiError::from)?;

    let failing_checks = checks.iter().filter(|c| c.drift_count > 0).count();
    let total_drift_items: i64 = checks.iter().map(|c| c.drift_count).sum();
    let overall_status = if checks
        .iter()
        .any(|c| c.drift_count > 0 && c.severity == "critical")
    {
        "critical"
    } else if failing_checks > 0 {
        "warning"
    } else {
        "healthy"
    };

    Ok(IntegrityReport {
        checked_at: Utc::now(),
        overall_status: overall_status.to_string(),
        total_checks: checks.len(),
        failing_checks,
        total_drift_items,
        checks,
    })
}

pub async fn reconcile_integrity(
    pool: &DbPool,
    actor_id: i64,
    ip_address: Option<String>,
    user_agent: Option<String>,
    req: ReconcileRequest,
) -> Result<ReconcileResponse, ApiError> {
    let selected: Vec<String> = match req.check_ids {
        Some(ids) if !ids.is_empty() => {
            let mut seen = HashSet::with_capacity(ids.len());
            let mut deduped = Vec::with_capacity(ids.len());
            for id in ids {
                if !ALL_CHECK_IDS.contains(&id.as_str()) {
                    return Err(ApiError::BadRequest(format!(
                        "Unknown integrity check ID: {id}"
                    )));
                }
                if seen.insert(id.clone()) {
                    deduped.push(id);
                }
            }
            deduped
        }
        _ => AUTO_HEALABLE_CHECK_IDS
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
    };

    let mut results = Vec::new();
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let business_today = hotel_today(&mut *tx).await?;

    for check_id in &selected {
        if !AUTO_HEALABLE_CHECK_IDS.contains(&check_id.as_str()) {
            results.push(ReconcileActionResult {
                check_id: check_id.clone(),
                healed_count: 0,
                skipped_count: 1,
                notes:
                    "Manual investigation required; check is not eligible for automated mutation"
                        .to_string(),
            });
            continue;
        }

        match check_id.as_str() {
            "booking_payment_status_drift" => {
                let ids: Vec<i64> = sqlx::query_scalar(BOOKING_PAYMENT_DRIFT_SQL)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(ApiError::from)?;
                let healed = if req.dry_run || ids.is_empty() {
                    ids.len() as i64
                } else {
                    let res = sqlx::query(
                        r#"
                        WITH pay_agg AS (
                            SELECT
                                p.booking_id,
                                COALESCE(SUM(CASE
                                    WHEN p.status IN ('completed', 'refunded')
                                     AND COALESCE(p.payment_type, 'booking') NOT IN ('deposit', 'refund')
                                    THEN p.amount - COALESCE(p.refund_amount, 0)
                                    ELSE 0
                                END), 0) AS room_gross_less_inrow,
                                COALESCE(SUM(CASE
                                    WHEN p.status = 'refunded'
                                     AND COALESCE(p.payment_type, 'booking') NOT IN ('deposit', 'refund')
                                    THEN p.amount - COALESCE(p.refund_amount, 0)
                                    ELSE 0
                                END), 0) AS refunded_original_rows,
                                COALESCE(SUM(CASE
                                    WHEN COALESCE(p.payment_type, 'booking') = 'refund'
                                     AND p.status IN ('completed', 'refunded')
                                    THEN p.amount
                                    ELSE 0
                                END), 0) AS refund_rows_total
                            FROM payments p
                            GROUP BY p.booking_id
                        ),
                        locked AS (
                            SELECT b.id, b.total_amount
                            FROM bookings b
                            WHERE b.id = ANY($1)
                            ORDER BY b.id
                            FOR UPDATE
                        )
                        UPDATE bookings b
                        SET payment_status = CASE
                                WHEN COALESCE(l.total_amount, 0) <= 0 THEN 'paid'
                                WHEN (COALESCE(pa.room_gross_less_inrow, 0) - GREATEST(COALESCE(pa.refund_rows_total, 0) - COALESCE(pa.refunded_original_rows, 0), 0)) <= 0 THEN 'unpaid'
                                WHEN (COALESCE(pa.room_gross_less_inrow, 0) - GREATEST(COALESCE(pa.refund_rows_total, 0) - COALESCE(pa.refunded_original_rows, 0), 0)) < l.total_amount - 0.01 THEN 'partial'
                                ELSE 'paid'
                            END,
                            updated_at = CURRENT_TIMESTAMP
                        FROM locked l
                        LEFT JOIN pay_agg pa ON pa.booking_id = l.id
                        WHERE b.id = l.id
                        "#,
                    )
                    .bind(&ids)
                    .execute(&mut *tx)
                    .await
                    .map_err(ApiError::from)?;
                    res.rows_affected() as i64
                };
                results.push(ReconcileActionResult {
                    check_id: check_id.clone(),
                    healed_count: healed,
                    skipped_count: 0,
                    notes: if req.dry_run {
                        format!("Dry run: {healed} booking payment status row(s) would be synced")
                    } else {
                        format!("Synced payment_status on {healed} booking row(s)")
                    },
                });
            }
            "invoice_settlement_drift" => {
                let ids: Vec<i64> = sqlx::query_scalar(INVOICE_SETTLEMENT_DRIFT_SQL)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(ApiError::from)?;
                let healed = if req.dry_run || ids.is_empty() {
                    ids.len() as i64
                } else {
                    let res = sqlx::query(
                        r#"
                        WITH pay_agg AS (
                            SELECT
                                p.booking_id,
                                COALESCE(SUM(CASE
                                    WHEN p.status IN ('completed', 'refunded')
                                     AND COALESCE(p.payment_type, 'booking') NOT IN ('deposit', 'refund')
                                    THEN p.amount - COALESCE(p.refund_amount, 0)
                                    ELSE 0
                                END), 0) AS room_gross_less_inrow,
                                COALESCE(SUM(CASE
                                    WHEN p.status = 'refunded'
                                     AND COALESCE(p.payment_type, 'booking') NOT IN ('deposit', 'refund')
                                    THEN p.amount - COALESCE(p.refund_amount, 0)
                                    ELSE 0
                                END), 0) AS refunded_original_rows,
                                COALESCE(SUM(CASE
                                    WHEN COALESCE(p.payment_type, 'booking') = 'refund'
                                     AND p.status IN ('completed', 'refunded')
                                    THEN p.amount
                                    ELSE 0
                                END), 0) AS refund_rows_total
                            FROM payments p
                            GROUP BY p.booking_id
                        ),
                        locked AS (
                            SELECT i.id, i.booking_id, i.total_amount, i.status, i.paid_at
                            FROM invoices i
                            WHERE i.id = ANY($1)
                            ORDER BY i.id
                            FOR UPDATE
                        ),
                        targets AS (
                            SELECT
                                l.id,
                                l.total_amount,
                                l.status,
                                l.paid_at,
                                LEAST(
                                    COALESCE(l.total_amount, 0),
                                    GREATEST(
                                        0,
                                        COALESCE(pa.room_gross_less_inrow, 0) - GREATEST(COALESCE(pa.refund_rows_total, 0) - COALESCE(pa.refunded_original_rows, 0), 0)
                                    )
                                ) AS expected_paid
                            FROM locked l
                            LEFT JOIN pay_agg pa ON pa.booking_id = l.booking_id
                        )
                        UPDATE invoices i
                        SET paid_amount = t.expected_paid,
                            status = CASE
                                WHEN t.expected_paid >= t.total_amount - 0.01 AND t.total_amount > 0 THEN 'paid'
                                WHEN t.status = 'paid' THEN 'issued'
                                ELSE t.status
                            END,
                            paid_at = CASE
                                WHEN t.expected_paid >= t.total_amount - 0.01 AND t.total_amount > 0 THEN COALESCE(t.paid_at, CURRENT_TIMESTAMP)
                                ELSE NULL
                            END,
                            updated_at = CURRENT_TIMESTAMP
                        FROM targets t
                        WHERE i.id = t.id
                        "#,
                    )
                    .bind(&ids)
                    .execute(&mut *tx)
                    .await
                    .map_err(ApiError::from)?;
                    res.rows_affected() as i64
                };
                results.push(ReconcileActionResult {
                    check_id: check_id.clone(),
                    healed_count: healed,
                    skipped_count: 0,
                    notes: if req.dry_run {
                        format!("Dry run: {healed} invoice settlement row(s) would be synced")
                    } else {
                        format!("Reconciled {healed} invoice settlement row(s)")
                    },
                });
            }
            "ledger_balance_drift" => {
                let ids: Vec<i64> = sqlx::query_scalar(LEDGER_BALANCE_DRIFT_SQL)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(ApiError::from)?;
                let healed = if req.dry_run || ids.is_empty() {
                    ids.len() as i64
                } else {
                    let res = sqlx::query(
                        r#"
                        WITH pay_sum AS (
                            SELECT ledger_id, COALESCE(SUM(payment_amount), 0) AS actual_paid
                            FROM customer_ledger_payments
                            GROUP BY ledger_id
                        ),
                        locked AS (
                            SELECT l.id, l.amount, l.due_date
                            FROM customer_ledgers l
                            WHERE l.id = ANY($1)
                            ORDER BY l.id
                            FOR UPDATE
                        ),
                        targets AS (
                            SELECT
                                l.id,
                                l.amount,
                                l.due_date,
                                LEAST(COALESCE(l.amount, 0), GREATEST(0, COALESCE(ps.actual_paid, 0))) AS expected_paid
                            FROM locked l
                            LEFT JOIN pay_sum ps ON ps.ledger_id = l.id
                        )
                        UPDATE customer_ledgers l
                        SET paid_amount = t.expected_paid,
                            status = CASE
                                WHEN t.expected_paid >= t.amount - 0.01 THEN 'paid'
                                WHEN t.due_date IS NOT NULL AND t.due_date < $2 THEN 'overdue'
                                WHEN t.expected_paid > 0 THEN 'partial'
                                ELSE 'pending'
                            END,
                            updated_at = CURRENT_TIMESTAMP
                        FROM targets t
                        WHERE l.id = t.id
                        "#,
                    )
                    .bind(&ids)
                    .bind(business_today)
                    .execute(&mut *tx)
                    .await
                    .map_err(ApiError::from)?;
                    res.rows_affected() as i64
                };
                results.push(ReconcileActionResult {
                    check_id: check_id.clone(),
                    healed_count: healed,
                    skipped_count: 0,
                    notes: if req.dry_run {
                        format!("Dry run: {healed} customer ledger row(s) would be reconciled")
                    } else {
                        format!("Reconciled {healed} customer ledger row(s)")
                    },
                });
            }
            "orphaned_guest_portal_sessions" => {
                let ids: Vec<i64> = sqlx::query_scalar(ORPHANED_PORTAL_SESSIONS_SQL)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(ApiError::from)?;
                let healed = if req.dry_run || ids.is_empty() {
                    ids.len() as i64
                } else {
                    let res = sqlx::query(
                        r#"
                        WITH locked AS (
                            SELECT id
                            FROM guest_portal_sessions
                            WHERE id = ANY($1)
                            ORDER BY id
                            FOR UPDATE
                        )
                        DELETE FROM guest_portal_sessions s
                        USING locked l
                        WHERE s.id = l.id
                        "#,
                    )
                    .bind(&ids)
                    .execute(&mut *tx)
                    .await
                    .map_err(ApiError::from)?;
                    res.rows_affected() as i64
                };
                results.push(ReconcileActionResult {
                    check_id: check_id.clone(),
                    healed_count: healed,
                    skipped_count: 0,
                    notes: if req.dry_run {
                        format!(
                            "Dry run: {healed} expired/orphaned portal session(s) would be pruned"
                        )
                    } else {
                        format!("Pruned {healed} expired/orphaned portal session(s)")
                    },
                });
            }
            _ => unreachable!("guarded by AUTO_HEALABLE_CHECK_IDS"),
        }
    }

    if req.dry_run {
        tx.rollback().await.map_err(ApiError::from)?;
    } else {
        tx.commit().await.map_err(ApiError::from)?;
        AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: Some(actor_id),
                action: "system.integrity_reconcile",
                resource_type: "system",
                resource_id: None,
                details: Some(serde_json::json!({ "results": &results })),
                ip_address,
                user_agent,
            },
        )
        .await?;
    }

    let post_report = run_integrity_check(pool).await?;
    if !req.dry_run && post_report.overall_status == "critical" {
        let critical_names: Vec<&str> = post_report
            .checks
            .iter()
            .filter(|c| c.drift_count > 0 && c.severity == "critical")
            .map(|c| c.id.as_str())
            .collect();
        emit_alert(
            AlertSeverity::Critical,
            "integrity_drift",
            "Critical financial/system integrity drift remains after reconciliation",
            &format!(
                "{} critical check(s) still require manual review: {}",
                critical_names.len(),
                critical_names.join(", ")
            ),
            "system:integrity_reconcile",
        );
    }

    Ok(ReconcileResponse {
        reconciled_at: Utc::now(),
        dry_run: req.dry_run,
        results,
        post_report,
    })
}
