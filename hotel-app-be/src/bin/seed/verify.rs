//! Post-seed relational, financial, status, currency, and sequence verifier.
//! Runs inside the seed transaction before COMMIT (unless `--skip-verify`) so
//! broken fixtures or drifting triggers fail fast instead of silently persisting.

use crate::engine::{RESYNC_SEQUENCES, Tx};

/// Verify core seeded invariants across the 800000..899999 band and all
/// resynced identity sequences.
pub async fn verify_invariants(tx: &mut Tx<'_>) -> Result<(), anyhow::Error> {
    let orphan_payments: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.payments p \
         WHERE p.id BETWEEN 800000 AND 899999 \
           AND NOT EXISTS (SELECT 1 FROM public.bookings b WHERE b.id = p.booking_id)",
    )
    .fetch_one(&mut **tx)
    .await?;
    anyhow::ensure!(
        orphan_payments == 0,
        "post-seed check failed: {orphan_payments} orphan seeded payment(s)"
    );

    let orphan_invoices: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.invoices i \
         WHERE i.id BETWEEN 800000 AND 899999 \
           AND i.booking_id IS NOT NULL \
           AND NOT EXISTS (SELECT 1 FROM public.bookings b WHERE b.id = i.booking_id)",
    )
    .fetch_one(&mut **tx)
    .await?;
    anyhow::ensure!(
        orphan_invoices == 0,
        "post-seed check failed: {orphan_invoices} orphan seeded invoice(s)"
    );

    for table in [
        "bookings",
        "payments",
        "invoices",
        "promotions",
        "booking_groups",
    ] {
        let usd_rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM public.{table} WHERE id BETWEEN 800000 AND 899999 AND currency = 'USD'"
        )))
        .fetch_one(&mut **tx)
        .await?;
        anyhow::ensure!(
            usd_rows == 0,
            "post-seed check failed: public.{table} has {usd_rows} 'USD' row(s) in band"
        );
    }

    let mismatched_groups: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.booking_groups bg \
         WHERE bg.id BETWEEN 800000 AND 899999 \
           AND ( \
             bg.room_count <> (SELECT COUNT(*) FROM public.bookings b WHERE b.booking_group_id = bg.id) \
             OR bg.total_amount <> (SELECT COALESCE(SUM(b.total_amount), 0) FROM public.bookings b WHERE b.booking_group_id = bg.id) \
           )",
    )
    .fetch_one(&mut **tx)
    .await?;
    anyhow::ensure!(
        mismatched_groups == 0,
        "post-seed check failed: {mismatched_groups} booking_groups header(s) disagree with child bookings"
    );

    let invalid_paid_invoices: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.invoices i \
         WHERE i.id BETWEEN 800000 AND 899999 \
           AND i.status = 'paid' \
           AND (i.paid_at IS NULL OR COALESCE(i.paid_amount, 0) < COALESCE(i.total_amount, 0))",
    )
    .fetch_one(&mut **tx)
    .await?;
    anyhow::ensure!(
        invalid_paid_invoices == 0,
        "post-seed check failed: {invalid_paid_invoices} paid invoice(s) missing paid_at or full paid_amount"
    );

    let invalid_active_bookings: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.bookings b \
         WHERE b.id BETWEEN 800000 AND 899999 \
           AND b.status NOT IN ('voided', 'comp_void', 'no_show') \
           AND (b.check_out_date < b.check_in_date OR b.total_amount < 0)",
    )
    .fetch_one(&mut **tx)
    .await?;
    anyhow::ensure!(
        invalid_active_bookings == 0,
        "post-seed check failed: {invalid_active_bookings} active booking(s) have invalid date range or negative total"
    );

    let scale_collision_user_guests: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM public.user_guests WHERE id >= 850000")
            .fetch_one(&mut **tx)
            .await?;
    anyhow::ensure!(
        scale_collision_user_guests == 0,
        "post-seed check failed: {scale_collision_user_guests} user_guests row(s) encroach on 850000..899999 scale band"
    );

    // Consent ledger upgrade: when seeded, enforce 2026-11-18 version and 4-locale coverage.
    let seeded_consents: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.consent_records WHERE id BETWEEN 800000 AND 899999",
    )
    .fetch_one(&mut **tx)
    .await?;
    if seeded_consents > 0 {
        let (v2026, locales): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*) FILTER (WHERE document_version = '2026-11-18'), \
                    COUNT(DISTINCT locale) \
             FROM public.consent_records WHERE id BETWEEN 800000 AND 899999",
        )
        .fetch_one(&mut **tx)
        .await?;
        anyhow::ensure!(
            v2026 >= 10 && locales == 4,
            "post-seed check failed: consent_records version/locale coverage ({v2026} v2026-11-18, {locales} locales)"
        );
    }

    // Seasonal theme schedules must never activate on `today` (preserves default visual theme).
    let active_today_themes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.seasonal_theme_schedules \
         WHERE id BETWEEN 800000 AND 899999 \
           AND enabled = TRUE \
           AND (SELECT today FROM staging_ref)::timestamptz >= starts_at \
           AND (SELECT today FROM staging_ref)::timestamptz < ends_at",
    )
    .fetch_one(&mut **tx)
    .await?;
    anyhow::ensure!(
        active_today_themes == 0,
        "post-seed check failed: {active_today_themes} seasonal theme schedule(s) overlap staging_ref.today"
    );

    // Finance scenario fixtures (pending guest bank transfers, damage/forfeited, closed-day reversal).
    let has_enhanced_finance: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM public.payments WHERE id = 804161)")
            .fetch_one(&mut **tx)
            .await?;
    if has_enhanced_finance {
        let (pending_bt, forfeited, damage, void_rev): (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
                COUNT(*) FILTER (WHERE status = 'pending' AND payment_method = 'bank_transfer' AND created_by IS NULL), \
                COUNT(*) FILTER (WHERE payment_type = 'deposit_forfeited' AND status = 'completed'), \
                COUNT(*) FILTER (WHERE payment_type = 'damage' AND status = 'completed'), \
                COUNT(*) FILTER (WHERE status = 'void' AND void_reversal_date IS NOT NULL) \
             FROM public.payments WHERE id BETWEEN 800000 AND 849999",
        )
        .fetch_one(&mut **tx)
        .await?;
        anyhow::ensure!(
            pending_bt >= 2 && forfeited >= 1 && damage >= 1 && void_rev >= 1,
            "post-seed check failed: finance fixture gap (pending_bt={pending_bt}, forfeited={forfeited}, damage={damage}, void_rev={void_rev})"
        );
    }

    // Multi-locale transactional templates when marketing is seeded.
    let seeded_tx_templates: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.email_templates \
         WHERE id BETWEEN 800000 AND 849999 AND category = 'transactional'",
    )
    .fetch_one(&mut **tx)
    .await?;
    if seeded_tx_templates > 0 {
        let locales: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT locale) FROM public.email_templates \
             WHERE id BETWEEN 800000 AND 849999 AND category = 'transactional'",
        )
        .fetch_one(&mut **tx)
        .await?;
        anyhow::ensure!(
            locales == 4,
            "post-seed check failed: transactional email_templates cover {locales} of 4 locales"
        );
    }

    // Booking lifecycle status completeness & Playwright reserved-available rooms check.
    let has_full_bookings: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM public.bookings WHERE id = 802132) \
            AND EXISTS (SELECT 1 FROM public.bookings WHERE id = 802133)",
    )
    .fetch_one(&mut **tx)
    .await?;
    if has_full_bookings {
        let distinct_statuses: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT status) FROM public.bookings WHERE id BETWEEN 800000 AND 849999",
        )
        .fetch_one(&mut **tx)
        .await?;
        anyhow::ensure!(
            distinct_statuses == 14,
            "post-seed check failed: expected 14 distinct booking statuses, got {distinct_statuses}"
        );
    }

    let has_rooms_state: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM public.room_events WHERE id = 806801)")
            .fetch_one(&mut **tx)
            .await?;
    if has_rooms_state {
        let non_available_e2e_rooms: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM public.rooms WHERE id IN (800305, 800308, 800310) AND status <> 'available'",
        )
        .fetch_one(&mut **tx)
        .await?;
        anyhow::ensure!(
            non_available_e2e_rooms == 0,
            "post-seed check failed: {non_available_e2e_rooms} Playwright fixture room(s) (800305/800308/800310) not 'available'"
        );
    }

    // Loyalty redemptions cover all 4 lifecycle states when loyalty is seeded.
    let seeded_redemptions: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.loyalty_redemptions WHERE id BETWEEN 800000 AND 849999",
    )
    .fetch_one(&mut **tx)
    .await?;
    if seeded_redemptions > 0 {
        let distinct_redemption_statuses: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT status) FROM public.loyalty_redemptions WHERE id BETWEEN 800000 AND 849999",
        )
        .fetch_one(&mut **tx)
        .await?;
        anyhow::ensure!(
            distinct_redemption_statuses == 4,
            "post-seed check failed: expected 4 loyalty_redemptions statuses, got {distinct_redemption_statuses}"
        );
    }

    // Opt-in eKYC PDPA erasure & forensic reveal trails.
    let seeded_ekyc: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.ekyc_verifications WHERE id BETWEEN 800000 AND 849999",
    )
    .fetch_one(&mut **tx)
    .await?;
    if seeded_ekyc > 0 {
        let erased: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM public.ekyc_verifications WHERE id BETWEEN 800000 AND 849999 AND status = 'erased' AND erased_at IS NOT NULL",
        )
        .fetch_one(&mut **tx)
        .await?;
        let access_events: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM public.ekyc_access_events WHERE id BETWEEN 800000 AND 849999",
        )
        .fetch_one(&mut **tx)
        .await?;
        let reveals: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM public.ekyc_sensitive_reveals WHERE id BETWEEN 800000 AND 849999",
        )
        .fetch_one(&mut **tx)
        .await?;
        anyhow::ensure!(
            erased >= 1 && access_events >= 1 && reveals >= 1,
            "post-seed check failed: eKYC PDPA/forensic coverage missing (erased={erased}, access_events={access_events}, reveals={reveals})"
        );
    }

    for (table, seq) in RESYNC_SEQUENCES {
        let max_id: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT COALESCE(MAX(id), 0)::bigint FROM public.{table}"
        )))
        .fetch_one(&mut **tx)
        .await?;
        let (last_value, is_called): (i64, bool) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT last_value, is_called FROM public.{seq}"
        )))
        .fetch_one(&mut **tx)
        .await?;
        let next_val = if is_called {
            last_value + 1
        } else {
            last_value
        };
        anyhow::ensure!(
            next_val > max_id,
            "post-seed check failed: sequence public.{seq} next_val ({next_val}) <= MAX({table}.id) ({max_id})"
        );
    }

    Ok(())
}
