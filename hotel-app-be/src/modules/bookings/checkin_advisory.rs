//! Check-in advisory.
//!
//! Flags the case where a guest who has used company / city-ledger billing
//! before is about to be checked in as a normal (non-company) guest — the
//! mistake behind orphaned guest folios like booking #1094, where the company
//! was typed as the guest name but no billing company was attached. The
//! front-desk UI calls this so the operator can confirm whether the stay should
//! be a company check-in instead of creating an uncollectable guest balance.
//!
//! Two entry points share one core:
//! - [`checkin_advisory`] — for an existing booking (check-in of a reservation).
//! - [`checkin_advisory_for_guest`] — for a guest before any booking exists
//!   (the walk-in / direct-booking dialog), keyed purely on guest history.

use super::helpers::fetch_booking_by_id;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use sqlx::Row;

/// Sentinel booking id that excludes nothing (no real booking has id -1), so the
/// guest-history query can be shared between the booking and bare-guest paths.
const EXCLUDE_NONE: i64 = -1;

/// Result of the check-in advisory check. `needs_attention == false` means the
/// booking looks normal and the UI should not interrupt the operator.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CheckInAdvisory {
    pub needs_attention: bool,
    /// Machine-readable reason code (`guest_blacklisted`, `confirm_company_checkin`, or `vip_guest`).
    pub reason: Option<String>,
    /// Human-readable prompt for the front desk.
    pub message: Option<String>,
    pub prior_total_bookings: i64,
    pub prior_company_bookings: i64,
    pub suggested_company_id: Option<i64>,
    pub suggested_company_name: Option<String>,
    pub is_blacklisted: bool,
    pub blacklist_reason: Option<String>,
    pub vip_status: Option<String>,
}

impl CheckInAdvisory {
    fn clear() -> Self {
        Self {
            needs_attention: false,
            reason: None,
            message: None,
            prior_total_bookings: 0,
            prior_company_bookings: 0,
            suggested_company_id: None,
            suggested_company_name: None,
            is_blacklisted: false,
            blacklist_reason: None,
            vip_status: None,
        }
    }
}

struct GuestTrustProfile {
    is_blacklisted: bool,
    blacklist_reason: Option<String>,
    vip_status: Option<String>,
}

async fn fetch_guest_trust_profile(
    pool: &DbPool,
    guest_id: i64,
) -> Result<GuestTrustProfile, ApiError> {
    let row = sqlx::query(
        "SELECT COALESCE(is_blacklisted, false) AS is_blacklisted, \
                NULLIF(BTRIM(blacklist_reason), '') AS blacklist_reason, \
                NULLIF(BTRIM(vip_status), '') AS vip_status \
         FROM guests WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(guest_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(match row {
        Some(r) => GuestTrustProfile {
            is_blacklisted: r.try_get("is_blacklisted").unwrap_or(false),
            blacklist_reason: r.try_get("blacklist_reason").unwrap_or(None),
            vip_status: r.try_get("vip_status").unwrap_or(None),
        },
        None => GuestTrustProfile {
            is_blacklisted: false,
            blacklist_reason: None,
            vip_status: None,
        },
    })
}

fn apply_trust_profile(advisory: &mut CheckInAdvisory, trust: GuestTrustProfile) {
    advisory.is_blacklisted = trust.is_blacklisted;
    advisory.blacklist_reason = trust.blacklist_reason;
    advisory.vip_status = trust.vip_status;

    if advisory.is_blacklisted {
        advisory.needs_attention = true;
        advisory.reason = Some("guest_blacklisted".to_string());
        advisory.message = Some(match advisory.blacklist_reason.as_deref() {
            Some(reason) => format!(
                "Do Not Rent (DNR) alert: guest is blacklisted ({reason}). Override requires bookings:manage permission and a written reason."
            ),
            None => "Do Not Rent (DNR) alert: guest is blacklisted. Override requires bookings:manage permission and a written reason.".to_string(),
        });
    } else if !advisory.needs_attention
        && let Some(ref vip) = advisory.vip_status
    {
        advisory.needs_attention = true;
        advisory.reason = Some("vip_guest".to_string());
        advisory.message = Some(format!(
            "VIP guest ({vip}) — prepare VIP welcome amenities and priority service."
        ));
    }
}

/// Decide whether to prompt the operator to confirm company billing. We flag as
/// soon as the guest has *any* prior company-billed stay (`company_count >= 1`):
/// once a guest has been company-billed before, every later check-in should
/// confirm whether it is company billing again, rather than silently defaulting
/// to a normal guest folio.
fn has_prior_company_billing(_total: i64, company_count: i64) -> bool {
    company_count > 0
}

/// Check-in advisory for an existing booking. Returns a clear company advisory if
/// the booking already has company billing attached, while still surfacing DNR
/// blacklist and VIP alerts.
pub async fn checkin_advisory(pool: &DbPool, booking_id: i64) -> Result<CheckInAdvisory, ApiError> {
    let booking = fetch_booking_by_id(pool, booking_id).await?;

    // Already company-billed → skip company prompt, still surface DNR/VIP trust signals.
    let has_company = booking.company_id.is_some()
        || booking
            .company_name
            .as_deref()
            .map(|n| !n.trim().is_empty())
            .unwrap_or(false);
    if has_company {
        let mut advisory = CheckInAdvisory::clear();
        let trust = fetch_guest_trust_profile(pool, booking.guest_id).await?;
        apply_trust_profile(&mut advisory, trust);
        return Ok(advisory);
    }

    build_guest_advisory(pool, booking.guest_id, booking_id).await
}

/// Check-in advisory for a guest before a booking exists (walk-in / direct
/// booking). Keyed on the guest's trust status and prior company-billing history.
pub async fn checkin_advisory_for_guest(
    pool: &DbPool,
    guest_id: i64,
) -> Result<CheckInAdvisory, ApiError> {
    build_guest_advisory(pool, guest_id, EXCLUDE_NONE).await
}

/// Shared core: tally the guest's prior (non-voided) bookings and, if any were
/// company-billed, build a "confirm company check-in" advisory suggesting the
/// company they most often bill to, plus DNR blacklist and VIP alerts.
async fn build_guest_advisory(
    pool: &DbPool,
    guest_id: i64,
    exclude_booking_id: i64,
) -> Result<CheckInAdvisory, ApiError> {
    let trust = fetch_guest_trust_profile(pool, guest_id).await?;
    let totals_sql = "SELECT COUNT(*) AS total, COUNT(company_id) AS company_count \
         FROM bookings WHERE guest_id = $1 AND id <> $2 AND status <> 'voided'";

    let row = sqlx::query(totals_sql)
        .bind(guest_id)
        .bind(exclude_booking_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let prior_total: i64 = row.try_get("total").unwrap_or(0);
    let prior_company: i64 = row.try_get("company_count").unwrap_or(0);

    if !has_prior_company_billing(prior_total, prior_company) {
        let mut advisory = CheckInAdvisory::clear();
        advisory.prior_total_bookings = prior_total;
        advisory.prior_company_bookings = prior_company;
        apply_trust_profile(&mut advisory, trust);
        return Ok(advisory);
    }

    // Suggest the company they most often bill to.
    let suggest_sql = "SELECT company_id, company_name, COUNT(*) AS c \
         FROM bookings WHERE guest_id = $1 AND id <> $2 AND status <> 'voided' \
         AND company_id IS NOT NULL \
         GROUP BY company_id, company_name ORDER BY c DESC, MAX(created_at) DESC LIMIT 1";

    let suggestion = sqlx::query(suggest_sql)
        .bind(guest_id)
        .bind(exclude_booking_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let (suggested_company_id, suggested_company_name) = match suggestion {
        Some(r) => (
            r.try_get::<Option<i64>, _>("company_id").unwrap_or(None),
            r.try_get::<Option<String>, _>("company_name")
                .unwrap_or(None),
        ),
        None => (None, None),
    };

    let company_label = suggested_company_name
        .clone()
        .unwrap_or_else(|| "a company account".to_string());
    let stay_word = if prior_company == 1 { "stay" } else { "stays" };
    let message = format!(
        "This guest has used company check-in before ({} of {} past {} billed to {}), \
         but no company is attached. Do you want to use company check-in for this stay?",
        prior_company, prior_total, stay_word, company_label
    );

    let mut advisory = CheckInAdvisory {
        needs_attention: true,
        reason: Some("confirm_company_checkin".to_string()),
        message: Some(message),
        prior_total_bookings: prior_total,
        prior_company_bookings: prior_company,
        suggested_company_id,
        suggested_company_name,
        is_blacklisted: false,
        blacklist_reason: None,
        vip_status: None,
    };
    apply_trust_profile(&mut advisory, trust);
    Ok(advisory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_guest_with_any_prior_company_billing() {
        assert!(has_prior_company_billing(4, 4)); // always company
        assert!(has_prior_company_billing(4, 1)); // company used once before
        assert!(has_prior_company_billing(1, 1));
    }

    #[test]
    fn does_not_flag_guests_who_never_used_company_billing() {
        assert!(!has_prior_company_billing(0, 0)); // brand-new guest
        assert!(!has_prior_company_billing(3, 0)); // never company-billed
    }
}
