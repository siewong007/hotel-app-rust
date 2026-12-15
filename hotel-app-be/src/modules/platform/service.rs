//! Read-only KPI, pending-action, health, and manifest builders for `vps-core`.

use sqlx::Row;

use super::models::{
    PROTOCOL_VERSION, PlatformActionItem, PlatformActionSeverity, PlatformHealthReport,
    PlatformHealthStatus, PlatformKpiMetric, PlatformManifest, PlatformSpokeLink,
    PlatformSummaryReport,
};
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::modules::revenue::repository::RevenueRepository;
use crate::modules::revenue::validation::RevenueRange;
use crate::modules::settings::service::hotel_currency;
use crate::modules::system::service::{build_version_metadata, process_uptime_secs};

pub fn build_manifest() -> PlatformManifest {
    let (version, commit, _) = build_version_metadata();
    PlatformManifest {
        protocol_version: PROTOCOL_VERSION.to_string(),
        service_id: "saliminn".to_string(),
        name: "Salim Inn PMS".to_string(),
        version: version.to_string(),
        git_sha: commit.map(str::to_string),
        capabilities: vec![
            "health".to_string(),
            "summary".to_string(),
            "actions".to_string(),
        ],
        links: vec![
            PlatformSpokeLink {
                label: "Bookings".to_string(),
                path: "/bookings".to_string(),
            },
            PlatformSpokeLink {
                label: "Payment Approvals".to_string(),
                path: "/payment-approvals".to_string(),
            },
            PlatformSpokeLink {
                label: "eKYC Queue".to_string(),
                path: "/ekyc-admin".to_string(),
            },
            PlatformSpokeLink {
                label: "Support Inbox".to_string(),
                path: "/support".to_string(),
            },
            PlatformSpokeLink {
                label: "Night Audit".to_string(),
                path: "/night-audit".to_string(),
            },
            PlatformSpokeLink {
                label: "System Health".to_string(),
                path: "/system-health".to_string(),
            },
        ],
    }
}

pub async fn build_health(pool: &DbPool) -> PlatformHealthReport {
    let uptime = Some(process_uptime_secs());
    match sqlx::query("SELECT 1").execute(pool).await {
        Ok(_) => PlatformHealthReport {
            status: PlatformHealthStatus::Ok,
            db_ok: true,
            uptime_secs: uptime,
            last_backup_at: None,
            message: None,
        },
        Err(err) => {
            log::warn!("platform health DB probe failed: {err}");
            PlatformHealthReport {
                status: PlatformHealthStatus::Down,
                db_ok: false,
                uptime_secs: uptime,
                last_backup_at: None,
                message: Some("database unavailable".to_string()),
            }
        }
    }
}

pub async fn build_summary(pool: &DbPool) -> Result<PlatformSummaryReport, ApiError> {
    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    let currency = hotel_currency(pool).await;
    let sums = RevenueRepository::stay_sums(
        pool,
        &RevenueRange {
            from: today,
            to: today,
        },
        None,
        None,
    )
    .await?;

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
               AND priority IN ('high', 'urgent', 'critical')) AS urgent_maintenance
        "#,
    )
    .bind(today)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    let checkins_today = counts.get::<i64, _>("checkins_today");
    let pending_bank_transfers = counts.get::<i64, _>("pending_bank_transfers");
    let pending_ekyc = counts.get::<i64, _>("pending_ekyc");
    let waiting_support = counts.get::<i64, _>("waiting_support");
    let urgent_maintenance = counts.get::<i64, _>("urgent_maintenance");

    let occ_pct = if sums.sellable_rooms > 0 {
        ((sums.room_nights_sold as f64) / (sums.sellable_rooms as f64)) * 100.0
    } else {
        0.0
    };

    let kpis = vec![
        PlatformKpiMetric {
            key: "occupancy".to_string(),
            label: "Occupancy".to_string(),
            value: format!("{occ_pct:.1}"),
            unit: Some("%".to_string()),
            delta_pct: None,
        },
        PlatformKpiMetric {
            key: "room_revenue_today".to_string(),
            label: "Room Revenue".to_string(),
            value: format!("{:.2}", sums.room_revenue.round_dp(2)),
            unit: Some(currency),
            delta_pct: None,
        },
        PlatformKpiMetric {
            key: "checkins_today".to_string(),
            label: "Check-ins Today".to_string(),
            value: checkins_today.to_string(),
            unit: None,
            delta_pct: None,
        },
        PlatformKpiMetric {
            key: "in_house_rooms".to_string(),
            label: "In-House Rooms".to_string(),
            value: sums.room_nights_sold.to_string(),
            unit: None,
            delta_pct: None,
        },
    ];

    let mut pending_actions = Vec::new();
    push_action_if_nonzero(
        &mut pending_actions,
        "bank_transfer_approvals",
        "Pending Bank-Transfer Approvals",
        pending_bank_transfers,
        PlatformActionSeverity::High,
        "/payment-approvals",
    );
    push_action_if_nonzero(
        &mut pending_actions,
        "ekyc_pending_review",
        "eKYC Verification Queue",
        pending_ekyc,
        PlatformActionSeverity::Warning,
        "/ekyc-admin",
    );
    push_action_if_nonzero(
        &mut pending_actions,
        "support_waiting_for_staff",
        "Support Conversations Waiting",
        waiting_support,
        PlatformActionSeverity::Warning,
        "/support",
    );
    push_action_if_nonzero(
        &mut pending_actions,
        "urgent_maintenance",
        "High-Priority Maintenance Tickets",
        urgent_maintenance,
        PlatformActionSeverity::Warning,
        "/maintenance",
    );

    Ok(PlatformSummaryReport {
        period_label: format!("Today ({today})"),
        generated_at: chrono::Utc::now().to_rfc3339(),
        kpis,
        pending_actions,
    })
}

fn push_action_if_nonzero(
    out: &mut Vec<PlatformActionItem>,
    id: &str,
    title: &str,
    count: i64,
    severity: PlatformActionSeverity,
    deep_link: &str,
) {
    if count > 0 {
        out.push(PlatformActionItem {
            id: id.to_string(),
            title: title.to_string(),
            count: count as u64,
            severity,
            deep_link: deep_link.to_string(),
        });
    }
}
