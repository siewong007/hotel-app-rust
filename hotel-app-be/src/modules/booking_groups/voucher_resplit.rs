//! Re-splitting a group's voucher when its rooms change.
//!
//! Fixed amounts, and percentage vouchers that share one cap, are re-split.
//! A percentage voucher with no cap is already per room and is left alone.
//!
//! A fixed voucher is split once at checkout (`prorate_fixed_discount`) and
//! each room's share is stored on the room as `bookings.group_voucher_share`.
//! When a room later leaves the group the rules are:
//!
//! * A share already **frozen** stays where it is: a room that is paid (or has
//!   money in flight) or has arrived is never re-priced.
//! * A removed **unpaid** room's share moves to the rooms that are still
//!   unpaid, pro-rata by what each still owes, in cents (the same
//!   `prorate_fixed_discount` used at checkout, so the moved cents sum
//!   exactly). It is capped at what those rooms still owe, so no room goes
//!   negative; anything left over is dropped, never carried elsewhere.
//! * A removed **paid** room's share is dropped: the other rooms are never
//!   charged more because a paid room left.
//! * A room added later never takes a share (it is created at list price).
//!
//! Callers hold the group lock ([`BookingGroupRepository::lock_tx`]) for the
//! whole transaction, taken before any booking row, which is the order every
//! payment and cancel path already uses.

use rust_decimal::Decimal;
use serde_json::json;

use super::allocation::prorate_fixed_discount;
use crate::core::db::DbTransaction;
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;

/// Booking statuses meaning the guest has arrived (or the stay is over).
pub const ARRIVED_STATUSES: &[&str] = &[
    "checked_in",
    "auto_checked_in",
    "late_checkout",
    "checked_out",
    "completed",
    "no_show",
];

/// Whether a room's voucher share is frozen: it is paid in any part, has a
/// payment that is completed or still in flight, or the guest has arrived.
pub fn share_is_frozen(status: &str, payment_status: &str, has_live_payment: bool) -> bool {
    ARRIVED_STATUSES.contains(&status)
        || !matches!(payment_status, "unpaid" | "unpaid_deposit" | "void" | "")
        || has_live_payment
}

/// Extra voucher discount for each still-unpaid room when `released` leaves a
/// removed room. `owed` is what each recipient still owes before tax; the
/// result never exceeds it (no room goes negative) and sums to
/// `min(released, Σ owed)` exactly. Whatever does not fit is dropped.
pub fn redistribute(released: Decimal, owed: &[Decimal]) -> Vec<Decimal> {
    prorate_fixed_discount(released, owed)
}

/// New per-room discount when a capped percentage voucher is re-split.
///
/// `bases` are the pre-discount room charges of the rooms that can still
/// change. Frozen rooms keep their shares, and those shares are already
/// counted in `frozen_shares`, so they consume the cap first. Each room's
/// uncapped discount is `base × percent / 100`. If that sum fits under the
/// cap that is left, the rooms keep it. If it does not, the remaining cap is
/// split pro-rata, the same way a fixed voucher is.
pub fn resplit_capped_percentage(
    percent: Decimal,
    cap: Decimal,
    frozen_shares: Decimal,
    bases: &[Decimal],
) -> Vec<Decimal> {
    let room_cap = (cap - frozen_shares).max(Decimal::ZERO);
    let uncapped: Vec<Decimal> = bases
        .iter()
        .map(|base| (*base).max(Decimal::ZERO) * percent / Decimal::from(100))
        .map(|amount| amount.round_dp(2))
        .collect();
    let total: Decimal = uncapped.iter().copied().sum();
    if total > room_cap {
        prorate_fixed_discount(room_cap, &uncapped)
    } else {
        uncapped
    }
}

/// What [`release_room_share_tx`] did, for tests and the audit trail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareRelease {
    /// The room had no share, no group, or the voucher is not a fixed amount.
    Nothing,
    /// The room's share was frozen (paid/arrived), so it is simply dropped.
    Dropped { share: Decimal },
    /// The share moved to these rooms; `dropped` is what did not fit.
    Moved {
        share: Decimal,
        moves: Vec<(i64, Decimal)>,
        dropped: Decimal,
    },
}

/// Release the voucher share of a room that is about to leave its group.
///
/// Call inside the removal transaction, after the group lock and *before* the
/// room's payments are voided (the frozen check reads them). A no-op for
/// rooms outside a group or without a fixed-voucher share.
pub async fn release_room_share_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    actor_user_id: Option<i64>,
) -> Result<ShareRelease, ApiError> {
    let row: Option<(Option<i64>, Decimal, String, String, bool)> = sqlx::query_as(
        r#"
        SELECT b.booking_group_id, b.group_voucher_share, COALESCE(b.status, 'pending'),
               COALESCE(b.payment_status::text, 'unpaid'),
               EXISTS (SELECT 1 FROM payments p WHERE p.booking_id = b.id
                       AND p.status IN ('pending', 'processing', 'completed', 'refunded'))
        FROM bookings b WHERE b.id = $1
        "#,
    )
    .bind(booking_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    let Some((Some(group_id), share, status, payment_status, has_payment)) = row else {
        return Ok(ShareRelease::Nothing);
    };
    let kind = group_voucher_kind_tx(tx, group_id).await?;
    // A percentage voucher with no cap is already per room, so removing a
    // room does not change the others. A cap is one pot, like a fixed amount,
    // and has to be re-split. Anything that is not a percentage is fixed.
    let capped_percentage = kind
        .as_ref()
        .is_some_and(|k| k.discount_type == "percentage" && k.max_discount_amount.is_some());
    let uncapped_percentage = kind
        .as_ref()
        .is_some_and(|k| k.discount_type == "percentage" && k.max_discount_amount.is_none());
    let fixed = kind
        .as_ref()
        .is_some_and(|k| k.discount_type != "percentage");
    if share <= Decimal::ZERO
        || status == "voided"
        || (!fixed && !capped_percentage && !uncapped_percentage)
    {
        return Ok(ShareRelease::Nothing);
    }
    if share_is_frozen(&status, &payment_status, has_payment) {
        if uncapped_percentage {
            return Ok(ShareRelease::Nothing);
        }
        audit_tx(tx, actor_user_id, group_id, booking_id, share, &[], share).await?;
        return Ok(ShareRelease::Dropped { share });
    }
    let Some(kind) = kind else {
        return Err(ApiError::Internal(
            "fixed or percentage voucher missing voucher kind".to_string(),
        ));
    };
    let remaining = load_remaining_rooms_tx(
        tx,
        group_id,
        booking_id,
        kind.promotion_id,
        kind.has_room_type_filter,
    )
    .await?;
    let eligible_rooms: Vec<&RemainingGroupRoom> = remaining
        .iter()
        .filter(|room| room.eligible_room_type)
        .collect();
    let eligible_subtotal: Decimal = eligible_rooms.iter().map(|room| room.subtotal).sum();
    let eligibility_lost = eligible_rooms.is_empty() || eligible_subtotal < kind.min_subtotal;

    if eligibility_lost {
        let any_frozen = remaining.iter().any(|room| room.frozen);
        if !any_frozen {
            return_unpaid_group_voucher_tx(tx, group_id).await?;
            audit_tx(tx, actor_user_id, group_id, booking_id, share, &[], share).await?;
            return Ok(ShareRelease::Dropped { share });
        }
        sqlx::query("UPDATE bookings SET group_voucher_share = 0 WHERE id = $1")
            .bind(booking_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        shift_allocations_tx(tx, booking_id, -share).await?;
        let mut moves = Vec::new();
        for room in &remaining {
            if !room.frozen && room.old_share > Decimal::ZERO {
                let delta = -room.old_share;
                adjust_room_voucher_share_tx(tx, room.id, delta).await?;
                shift_allocations_tx(tx, room.id, delta).await?;
                moves.push((room.id, delta));
            }
        }
        audit_tx(
            tx,
            actor_user_id,
            group_id,
            booking_id,
            share,
            &moves,
            share,
        )
        .await?;
        return Ok(ShareRelease::Dropped { share });
    }

    if uncapped_percentage {
        return Ok(ShareRelease::Nothing);
    }

    if capped_percentage {
        let Some(max_discount) = kind.max_discount_amount else {
            return Err(ApiError::Internal(
                "capped percentage voucher missing max discount amount".to_string(),
            ));
        };
        return apply_capped_percentage_resplit_tx(
            tx,
            group_id,
            booking_id,
            actor_user_id,
            share,
            kind.discount_value,
            max_discount,
            &remaining,
        )
        .await;
    }

    // Recipients: eligible live rooms that are still entirely unpaid, with no
    // payment in flight and no arrival. Locked in id order above.
    let recipients: Vec<&RemainingGroupRoom> = remaining
        .iter()
        .filter(|room| room.eligible_unpaid_recipient)
        .collect();
    let owed: Vec<Decimal> = recipients.iter().map(|room| room.total_amount).collect();
    let extras = redistribute(share, &owed);

    // The removed room gives its share up (it is voided right after).
    sqlx::query("UPDATE bookings SET group_voucher_share = 0 WHERE id = $1")
        .bind(booking_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    shift_allocations_tx(tx, booking_id, -share).await?;

    let mut moves = Vec::new();
    for (recipient, extra) in recipients.iter().zip(&extras) {
        if extra.is_zero() {
            continue;
        }
        adjust_room_voucher_share_tx(tx, recipient.id, *extra).await?;
        shift_allocations_tx(tx, recipient.id, *extra).await?;
        moves.push((recipient.id, *extra));
    }
    let moved: Decimal = moves.iter().map(|(_, amount)| *amount).sum();
    let dropped = share - moved;
    audit_tx(
        tx,
        actor_user_id,
        group_id,
        booking_id,
        share,
        &moves,
        dropped,
    )
    .await?;
    Ok(ShareRelease::Moved {
        share,
        moves,
        dropped,
    })
}

struct GroupVoucherKind {
    promotion_id: i64,
    discount_type: String,
    discount_value: Decimal,
    max_discount_amount: Option<Decimal>,
    min_subtotal: Decimal,
    has_room_type_filter: bool,
}

#[derive(sqlx::FromRow)]
struct GroupVoucherKindRow {
    promotion_id: i64,
    discount_type: String,
    discount_value: Decimal,
    max_discount_amount: Option<Decimal>,
    min_subtotal: Decimal,
    has_room_type_filter: bool,
}

async fn group_voucher_kind_tx(
    tx: &mut DbTransaction<'_>,
    group_id: i64,
) -> Result<Option<GroupVoucherKind>, ApiError> {
    let row: Option<GroupVoucherKindRow> = sqlx::query_as(
        r#"
        SELECT p.id AS promotion_id,
               p.discount_type::text AS discount_type,
               p.discount_value,
               p.max_discount_amount,
               COALESCE(p.min_subtotal, 0) AS min_subtotal,
               EXISTS(SELECT 1 FROM promotion_room_types prt WHERE prt.promotion_id = p.id) AS has_room_type_filter
        FROM booking_groups g
        JOIN vouchers v ON v.id = g.voucher_id
        JOIN promotions p ON p.id = v.promotion_id
        WHERE g.id = $1
        "#,
    )
    .bind(group_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    Ok(row.map(|r| GroupVoucherKind {
        promotion_id: r.promotion_id,
        discount_type: r.discount_type,
        discount_value: r.discount_value,
        max_discount_amount: r.max_discount_amount,
        min_subtotal: r.min_subtotal,
        has_room_type_filter: r.has_room_type_filter,
    }))
}

#[derive(sqlx::FromRow)]
struct RemainingGroupRoom {
    id: i64,
    subtotal: Decimal,
    total_amount: Decimal,
    old_share: Decimal,
    frozen: bool,
    eligible_room_type: bool,
    eligible_unpaid_recipient: bool,
}

async fn load_remaining_rooms_tx(
    tx: &mut DbTransaction<'_>,
    group_id: i64,
    booking_id: i64,
    promotion_id: i64,
    has_room_type_filter: bool,
) -> Result<Vec<RemainingGroupRoom>, ApiError> {
    sqlx::query_as(
        r#"
        SELECT b.id,
               COALESCE(b.subtotal, 0) AS subtotal,
               GREATEST(COALESCE(b.total_amount, 0), 0) AS total_amount,
               COALESCE(b.group_voucher_share, 0) AS old_share,
               (COALESCE(b.status, 'pending') IN
                    ('checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed', 'no_show')
                OR COALESCE(b.payment_status::text, 'unpaid') NOT IN ('unpaid', 'unpaid_deposit', 'void', '')
                OR EXISTS (SELECT 1 FROM payments p WHERE p.booking_id = b.id
                           AND p.status IN ('pending', 'processing', 'completed', 'refunded'))) AS frozen,
               (NOT $4 OR prt.room_type_id IS NOT NULL) AS eligible_room_type,
               (COALESCE(b.status, 'pending') NOT IN
                    ('voided', 'comp_void', 'checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed', 'no_show')
                AND COALESCE(b.payment_status::text, 'unpaid') IN ('unpaid', 'unpaid_deposit')
                AND NOT EXISTS (SELECT 1 FROM payments p WHERE p.booking_id = b.id
                                AND p.status IN ('pending', 'processing', 'completed', 'refunded'))
                AND (NOT $4 OR prt.room_type_id IS NOT NULL)) AS eligible_unpaid_recipient
        FROM bookings b
        JOIN rooms r ON r.id = b.room_id
        LEFT JOIN promotion_room_types prt
          ON prt.promotion_id = $3 AND prt.room_type_id = r.room_type_id
        WHERE b.booking_group_id = $1 AND b.id <> $2
          AND COALESCE(b.status, 'pending') NOT IN ('voided', 'comp_void')
        ORDER BY b.id
        FOR UPDATE OF b
        "#,
    )
    .bind(group_id)
    .bind(booking_id)
    .bind(promotion_id)
    .bind(has_room_type_filter)
    .fetch_all(&mut **tx)
    .await
    .map_err(ApiError::from)
}

async fn adjust_room_voucher_share_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    delta: Decimal,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"
        UPDATE bookings SET
            group_voucher_share = group_voucher_share + $2,
            discount_amount = GREATEST(COALESCE(discount_amount, 0) + $2, 0),
            total_amount = total_amount - $2,
            net_revenue = CASE WHEN net_revenue IS NULL THEN NULL ELSE net_revenue - $2 END,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $1
        "#,
    )
    .bind(booking_id)
    .bind(delta)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    Ok(())
}

/// Recompute the capped percentage shares of the rooms that can still change
/// after `booking_id` leaves. Frozen rooms keep what they have.
#[allow(clippy::too_many_arguments)]
async fn apply_capped_percentage_resplit_tx(
    tx: &mut DbTransaction<'_>,
    group_id: i64,
    booking_id: i64,
    actor_user_id: Option<i64>,
    share: Decimal,
    percent: Decimal,
    cap: Decimal,
    remaining: &[RemainingGroupRoom],
) -> Result<ShareRelease, ApiError> {
    sqlx::query("UPDATE bookings SET group_voucher_share = 0 WHERE id = $1")
        .bind(booking_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    shift_allocations_tx(tx, booking_id, -share).await?;

    // Voided rooms that were already settled kept their voucher share instead
    // of releasing it; include those retained shares in `frozen_shares` so
    // resplitting the remaining rooms can never breach the group cap.
    let voided_retained_shares: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(group_voucher_share), 0)
        FROM bookings
        WHERE booking_group_id = $1
          AND id <> $2
          AND COALESCE(status, '') IN ('voided', 'comp_void')
          AND COALESCE(group_voucher_share, 0) > 0
        "#,
    )
    .bind(group_id)
    .bind(booking_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    let mut frozen_shares = voided_retained_shares;
    let mut eligible: Vec<(i64, Decimal)> = Vec::new();
    for room in remaining {
        if room.frozen {
            frozen_shares += room.old_share;
        } else if room.eligible_room_type {
            eligible.push((room.id, room.total_amount + room.old_share));
        }
    }
    let bases: Vec<Decimal> = eligible.iter().map(|(_, base)| *base).collect();
    let new_shares = resplit_capped_percentage(percent, cap, frozen_shares, &bases);
    let mut target_by_id: std::collections::BTreeMap<i64, Decimal> = remaining
        .iter()
        .filter(|room| !room.frozen)
        .map(|room| (room.id, Decimal::ZERO))
        .collect();
    for ((recipient_id, _), new_share) in eligible.iter().zip(&new_shares) {
        target_by_id.insert(*recipient_id, *new_share);
    }

    let mut moves = Vec::new();
    for room in remaining {
        if room.frozen {
            continue;
        }
        let target_share = target_by_id.get(&room.id).copied().unwrap_or(Decimal::ZERO);
        let delta = target_share - room.old_share;
        if delta.is_zero() {
            continue;
        }
        adjust_room_voucher_share_tx(tx, room.id, delta).await?;
        shift_allocations_tx(tx, room.id, delta).await?;
        moves.push((room.id, delta));
    }
    audit_tx(
        tx,
        actor_user_id,
        group_id,
        booking_id,
        share,
        &moves,
        Decimal::ZERO,
    )
    .await?;
    Ok(ShareRelease::Moved {
        share,
        moves,
        dropped: Decimal::ZERO,
    })
}

/// Give a group's voucher back to the guest.
///
/// Only when nobody has paid: a completed room charge means the voucher was
/// used. Each room's current share is added back onto its price, the
/// redemption is reversed, and the voucher is `available` again. Call this
/// when the whole unpaid group is about to be voided, before any share is
/// moved onto another room.
pub async fn return_unpaid_group_voucher_tx(
    tx: &mut DbTransaction<'_>,
    group_id: i64,
) -> Result<bool, ApiError> {
    let paid: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM payments p
            JOIN bookings b ON b.id = p.booking_id
            WHERE b.booking_group_id = $1
              AND p.status = 'completed'
              AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
        )
        "#,
    )
    .bind(group_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    if paid {
        return Ok(false);
    }
    let voucher_id: Option<i64> =
        sqlx::query_scalar("SELECT voucher_id FROM booking_groups WHERE id = $1")
            .bind(group_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .flatten();
    let Some(voucher_id) = voucher_id else {
        return Ok(false);
    };

    let rooms: Vec<(i64, Decimal)> = sqlx::query_as(
        "SELECT id, COALESCE(group_voucher_share, 0) FROM bookings \
         WHERE booking_group_id = $1 AND COALESCE(group_voucher_share, 0) > 0 \
         ORDER BY id FOR UPDATE",
    )
    .bind(group_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    for (booking_id, share) in &rooms {
        sqlx::query(
            "UPDATE bookings SET total_amount = total_amount + $2, \
             discount_amount = GREATEST(COALESCE(discount_amount, 0) - $2, 0), \
             group_voucher_share = 0, updated_at = CURRENT_TIMESTAMP WHERE id = $1",
        )
        .bind(booking_id)
        .bind(share)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        shift_allocations_tx(tx, *booking_id, -*share).await?;
    }

    sqlx::query(
        "UPDATE voucher_redemptions SET status = 'reversed', reversed_at = CURRENT_TIMESTAMP, \
         reversal_reason = 'Unpaid group booking cancelled', updated_at = CURRENT_TIMESTAMP \
         WHERE voucher_id = $1 AND status = 'applied' \
           AND booking_id IN (SELECT id FROM bookings WHERE booking_group_id = $2)",
    )
    .bind(voucher_id)
    .bind(group_id)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    sqlx::query(
        "UPDATE booking_groups SET voucher_id = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = $1",
    )
    .bind(group_id)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    let restored = sqlx::query(
        "UPDATE vouchers SET status = 'available', redeemed_at = NULL, updated_at = CURRENT_TIMESTAMP \
         WHERE id = $1 AND status = 'redeemed'",
    )
    .bind(voucher_id)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?
    .rows_affected();
    Ok(restored > 0)
}

/// Return an applied voucher on a single-room (non-group) booking that has not
/// settled any room payment, restoring the voucher to `'available'`.
pub async fn return_unpaid_single_room_voucher_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    reason: &str,
) -> Result<bool, ApiError> {
    let in_group: bool =
        sqlx::query_scalar("SELECT booking_group_id IS NOT NULL FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .unwrap_or(false);
    if in_group {
        return Ok(false);
    }
    let paid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM payments p WHERE p.booking_id = $1 AND p.status = 'completed' \
         AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage'))",
    )
    .bind(booking_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    if paid {
        return Ok(false);
    }
    let reversed_rows: Vec<(i64, Decimal)> = sqlx::query_as(
        "UPDATE voucher_redemptions SET status = 'reversed', reversed_at = CURRENT_TIMESTAMP, \
         reversal_reason = $2, updated_at = CURRENT_TIMESTAMP \
         WHERE booking_id = $1 AND status = 'applied' \
         RETURNING voucher_id, COALESCE(discount_amount, 0)",
    )
    .bind(booking_id)
    .bind(reason)
    .fetch_all(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    let mut restored_any = false;
    let mut total_reversed = Decimal::ZERO;
    for (voucher_id, discount_amount) in reversed_rows {
        total_reversed += discount_amount;
        let restored = sqlx::query(
            "UPDATE vouchers SET status = 'available', redeemed_at = NULL, updated_at = CURRENT_TIMESTAMP \
             WHERE id = $1 AND status = 'redeemed' \
               AND NOT EXISTS (SELECT 1 FROM voucher_redemptions vr WHERE vr.voucher_id = $1 AND vr.status = 'applied')",
        )
        .bind(voucher_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .rows_affected();
        if restored > 0 {
            restored_any = true;
        }
    }
    if total_reversed > Decimal::ZERO {
        sqlx::query("SELECT id FROM bookings WHERE id = $1 FOR UPDATE")
            .bind(booking_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        sqlx::query(
            "UPDATE bookings SET total_amount = total_amount + $2, \
             discount_amount = GREATEST(COALESCE(discount_amount, 0) - $2, 0), \
             updated_at = CURRENT_TIMESTAMP WHERE id = $1",
        )
        .bind(booking_id)
        .bind(total_reversed)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        shift_allocations_tx(tx, booking_id, -total_reversed).await?;
    }
    Ok(restored_any)
}

/// Return the voucher when `booking_id` is the last live room of its group.
/// A no-op when other rooms stay, when the room is not in a group, or when a
/// room charge has been paid.
pub async fn return_voucher_if_final_room_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<bool, ApiError> {
    let group_id: Option<i64> =
        sqlx::query_scalar("SELECT booking_group_id FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .flatten();
    let Some(group_id) = group_id else {
        return Ok(false);
    };
    let others: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM bookings WHERE booking_group_id = $1 AND id <> $2 AND status NOT IN ('voided', 'comp_void')",
    )
    .bind(group_id)
    .bind(booking_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    if others > 0 {
        return Ok(false);
    }
    return_unpaid_group_voucher_tx(tx, group_id).await
}

/// Move `delta` of voucher discount on/off a room's per-night voucher
/// allocation rows (the redemption record), keeping each row within
/// `0 ..= gross`, then re-total the redemption. Positive deltas fill the
/// nights with the most room left first; negative deltas come off the
/// partly discounted nights first, so nights fully covered by credits are
/// touched last.
async fn shift_allocations_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    delta: Decimal,
) -> Result<(), ApiError> {
    if delta.is_zero() {
        return Ok(());
    }
    let rows: Vec<(i64, i64, Decimal, Decimal)> = sqlx::query_as(
        "SELECT id, redemption_id, gross_amount, discount_amount \
         FROM voucher_redemption_allocations WHERE booking_id = $1 \
         ORDER BY stay_date, id FOR UPDATE",
    )
    .bind(booking_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut order: Vec<usize> = (0..rows.len()).collect();
    if delta > Decimal::ZERO {
        order.sort_by(|a, b| {
            (rows[*b].2 - rows[*b].3)
                .cmp(&(rows[*a].2 - rows[*a].3))
                .then(a.cmp(b))
        });
    } else {
        order.sort_by_key(|index| (rows[*index].3 >= rows[*index].2, *index));
    }
    let mut left = delta.abs();
    let mut redemptions = std::collections::BTreeSet::new();
    for index in order {
        if left.is_zero() {
            break;
        }
        let (id, redemption_id, gross, discount) = rows[index];
        let room = if delta > Decimal::ZERO {
            gross - discount
        } else {
            discount
        };
        let step = left.min(room.max(Decimal::ZERO));
        if step.is_zero() {
            continue;
        }
        let new_discount = if delta > Decimal::ZERO {
            discount + step
        } else {
            discount - step
        };
        sqlx::query(
            "UPDATE voucher_redemption_allocations SET discount_amount = $2, net_amount = gross_amount - $2 WHERE id = $1",
        )
        .bind(id)
        .bind(new_discount)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        redemptions.insert(redemption_id);
        left -= step;
    }
    for redemption_id in redemptions {
        sqlx::query(
            r#"
            UPDATE voucher_redemptions r SET
                discount_amount = s.discount, net_total = s.gross - s.discount
            FROM (SELECT SUM(gross_amount) AS gross, SUM(discount_amount) AS discount
                  FROM voucher_redemption_allocations WHERE redemption_id = $1) s
            WHERE r.id = $1
            "#,
        )
        .bind(redemption_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    }
    Ok(())
}

async fn audit_tx(
    tx: &mut DbTransaction<'_>,
    actor_user_id: Option<i64>,
    group_id: i64,
    booking_id: i64,
    share: Decimal,
    moves: &[(i64, Decimal)],
    dropped: Decimal,
) -> Result<(), ApiError> {
    AuditLog::log_event_tx(
        tx,
        AuditEvent {
            user_id: actor_user_id,
            action: "booking_group.voucher_resplit",
            resource_type: "booking_group",
            resource_id: Some(group_id),
            details: Some(json!({
                "removed_booking_id": booking_id,
                "share": share.to_string(),
                "moved": moves.iter().map(|(id, amount)| json!({
                    "booking_id": id, "amount": amount.to_string()
                })).collect::<Vec<_>>(),
                "dropped": dropped.to_string(),
            })),
            ip_address: None,
            user_agent: None,
        },
    )
    .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn d(value: &str) -> Decimal {
        value.parse().unwrap()
    }

    #[test]
    fn paid_or_arrived_rooms_are_frozen() {
        assert!(share_is_frozen("confirmed", "paid", false));
        assert!(share_is_frozen("confirmed", "partial", false));
        assert!(share_is_frozen("pending_confirmation", "unpaid", true));
        assert!(share_is_frozen("checked_in", "unpaid", false));
        assert!(share_is_frozen("auto_checked_in", "unpaid", false));
        assert!(share_is_frozen("late_checkout", "unpaid", false));
        assert!(!share_is_frozen("pending_payment", "unpaid", false));
        assert!(!share_is_frozen("confirmed", "unpaid", false));
    }

    #[test]
    fn released_share_splits_in_cents_and_sums_exactly() {
        let extras = redistribute(d("33.33"), &[d("100"), d("100"), d("100")]);
        assert_eq!(extras.iter().copied().sum::<Decimal>(), d("33.33"));
        assert!(extras.iter().all(|x| x.scale() <= 2));
    }

    #[test]
    fn released_share_is_capped_at_what_is_still_owed() {
        // 50 released, but the rooms only owe 10 + 5: nobody goes negative,
        // and the 35 that does not fit is dropped.
        let extras = redistribute(d("50"), &[d("10"), d("5")]);
        assert_eq!(extras, vec![d("10"), d("5")]);
    }

    #[test]
    fn nothing_to_receive_drops_the_share() {
        assert!(redistribute(d("40"), &[]).is_empty());
        assert_eq!(redistribute(d("40"), &[d("0")]), vec![d("0")]);
    }

    #[test]
    fn capped_percentage_keeps_each_room_when_the_cap_is_not_reached() {
        // 50% of 80 is 40. Two rooms are 80, under a 100 cap, so neither
        // takes the other's discount when one of them leaves.
        let shares = resplit_capped_percentage(d("50"), d("100"), d("0"), &[d("80")]);
        assert_eq!(shares, vec![d("40.00")]);
    }

    #[test]
    fn capped_percentage_splits_the_remaining_cap() {
        // 50% of 200 is 100 each. The cap is 100, so the two rooms share it.
        let shares = resplit_capped_percentage(d("50"), d("100"), d("0"), &[d("200"), d("200")]);
        assert_eq!(shares, vec![d("50.00"), d("50.00")]);
        assert_eq!(shares.iter().copied().sum::<Decimal>(), d("100.00"));
    }

    #[test]
    fn capped_percentage_lets_frozen_shares_keep_their_part_of_the_cap() {
        // 50 of the 100 cap is already frozen. The room that can still change
        // gets the other 50, not a fresh 50% of its own charge.
        let shares = resplit_capped_percentage(d("50"), d("100"), d("50"), &[d("200")]);
        assert_eq!(shares, vec![d("50.00")]);
    }

    proptest! {
        #[test]
        fn prop_capped_percentage_never_exceeds_cap_or_bases(
            percent_bp in 100i64..=10_000,
            cap_cents in 0i64..=50_000,
            frozen_cents in 0i64..=60_000,
            bases_cents in proptest::collection::vec(0i64..=50_000, 0..=10),
        ) {
            let percent = Decimal::new(percent_bp, 2);
            let cap = Decimal::new(cap_cents, 2);
            let frozen = Decimal::new(frozen_cents, 2);
            let bases: Vec<Decimal> = bases_cents.iter().map(|c| Decimal::new(*c, 2)).collect();
            let shares = resplit_capped_percentage(percent, cap, frozen, &bases);

            prop_assert_eq!(shares.len(), bases.len());
            let total_new: Decimal = shares.iter().copied().sum();
            let remaining_cap = (cap - frozen).max(Decimal::ZERO);
            prop_assert!(total_new <= remaining_cap);
            for (share, base) in shares.iter().zip(bases.iter()) {
                prop_assert!(*share >= Decimal::ZERO);
                prop_assert!(*share <= *base);
                prop_assert!(share.scale() <= 2);
            }
        }
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(8)]
    fn prove_resplit_capped_percentage_never_exceeds_cap() {
        let pct_bp: i64 = kani::any();
        let cap_cents: i64 = kani::any();
        let frozen_cents: i64 = kani::any();
        let b0_cents: i64 = kani::any();
        let b1_cents: i64 = kani::any();
        kani::assume((0..=10_000).contains(&pct_bp));
        kani::assume((0..=50_000).contains(&cap_cents));
        kani::assume((0..=50_000).contains(&frozen_cents));
        kani::assume((0..=50_000).contains(&b0_cents));
        kani::assume((0..=50_000).contains(&b1_cents));

        let cap = Decimal::new(cap_cents, 2);
        let frozen = Decimal::new(frozen_cents, 2);
        let bases = [Decimal::new(b0_cents, 2), Decimal::new(b1_cents, 2)];
        let shares = resplit_capped_percentage(Decimal::new(pct_bp, 2), cap, frozen, &bases);

        assert_eq!(shares.len(), 2);
        let sum = shares[0] + shares[1];
        assert!(sum <= (cap - frozen).max(Decimal::ZERO));
        assert!(shares[0] >= Decimal::ZERO && shares[0] <= bases[0]);
        assert!(shares[1] >= Decimal::ZERO && shares[1] <= bases[1]);
    }
}
