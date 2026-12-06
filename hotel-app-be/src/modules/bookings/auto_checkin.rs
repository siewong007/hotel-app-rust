//! eKYC-backed auto check-in workflows.

use chrono::{NaiveDate, Utc};

use super::helpers as booking_service;
use super::service::{CheckinSourceContext, SelfCheckinEventInsert, checkin_booking_flow};
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::models::{
    AutoCheckinResponse, Booking, BookingWithDetails, CheckInRequest, Guest, GuestEkycStatusSummary,
};
use crate::modules::bookings as booking_repo;
use crate::modules::ekyc::repository::{EkycRepository, GuestEkycSummaryRecord};

pub const AUTO_CHECKIN_SOURCE: &str = "ekyc_auto_checkin";

pub fn normalize_ekyc_status(status: &str) -> &'static str {
    match status {
        "approved" | "verified" => "approved",
        "rejected" => "rejected",
        "expired" => "expired",
        "void" | "cancelled" | "canceled" => "void",
        "pending_manual_review"
        | "in_review"
        | "under_review"
        | "on_hold"
        | "additional_information_required"
        | "escalated" => "in_review",
        "draft" | "submitted" | "automated_review" | "pending" => "pending",
        _ => "pending",
    }
}

pub async fn guest_ekyc_summary(
    pool: &DbPool,
    guest_id: i64,
) -> Result<GuestEkycStatusSummary, ApiError> {
    let record = EkycRepository::latest_guest_summary_record(pool, guest_id).await?;
    Ok(record
        .as_ref()
        .map(summary_from_record)
        .unwrap_or_else(|| GuestEkycStatusSummary::not_submitted(guest_id)))
}

pub async fn attach_guest_ekyc_summary(pool: &DbPool, guest: &mut Guest) -> Result<(), ApiError> {
    guest.ekyc_summary = guest_ekyc_summary(pool, guest.id).await?;
    Ok(())
}

pub async fn attach_guest_ekyc_summaries(
    pool: &DbPool,
    guests: &mut [Guest],
) -> Result<(), ApiError> {
    if guests.is_empty() {
        return Ok(());
    }

    let guest_ids: Vec<i64> = guests
        .iter()
        .map(|guest| guest.id)
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .collect();

    let records_by_guest: std::collections::HashMap<i64, GuestEkycSummaryRecord> =
        EkycRepository::latest_guest_summary_records(pool, &guest_ids)
            .await?
            .into_iter()
            .map(|record| (record.guest_id, record))
            .collect();

    for guest in guests {
        guest.ekyc_summary = records_by_guest
            .get(&guest.id)
            .map(summary_from_record)
            .unwrap_or_else(|| GuestEkycStatusSummary::not_submitted(guest.id));
    }
    Ok(())
}

pub async fn auto_checkin_eligibility(
    pool: &DbPool,
    booking_id: i64,
) -> Result<GuestEkycStatusSummary, ApiError> {
    let booking = booking_service::fetch_booking_by_id(pool, booking_id).await?;
    let (summary, _) = eligibility_for_booking(pool, &booking).await?;
    Ok(summary)
}

pub async fn attach_booking_ekyc_summaries(
    pool: &DbPool,
    bookings: &mut [BookingWithDetails],
) -> Result<(), ApiError> {
    if bookings.is_empty() {
        return Ok(());
    }

    let guest_ids: Vec<i64> = bookings
        .iter()
        .map(|booking| booking.guest_id)
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .collect();

    let records_by_guest: std::collections::HashMap<i64, GuestEkycSummaryRecord> =
        EkycRepository::latest_guest_summary_records(pool, &guest_ids)
            .await?
            .into_iter()
            .map(|record| (record.guest_id, record))
            .collect();

    let summaries: Vec<GuestEkycStatusSummary> = bookings
        .iter()
        .map(|booking| {
            records_by_guest
                .get(&booking.guest_id)
                .map(summary_from_record)
                .unwrap_or_else(|| GuestEkycStatusSummary::not_submitted(booking.guest_id))
        })
        .collect();

    if summaries.iter().any(|s| s.can_auto_checkin) {
        let today = hotel_today(pool).await?;
        let mut candidate_room_ids: std::collections::HashSet<i64> =
            std::collections::HashSet::new();
        let mut candidate_guest_ids: std::collections::HashSet<i64> =
            std::collections::HashSet::new();

        for (booking, summary) in bookings.iter().zip(summaries.iter()) {
            if summary.can_auto_checkin
                && booking_status_block_reason(&booking.status).is_none()
                && booking.check_in_date <= today
                && booking.check_out_date >= today
            {
                candidate_room_ids.insert(booking.room_id);
                candidate_guest_ids.insert(booking.guest_id);
            }
        }

        let room_statuses: std::collections::HashMap<i64, String> = if candidate_room_ids.is_empty()
        {
            std::collections::HashMap::new()
        } else {
            let room_ids: Vec<i64> = candidate_room_ids.into_iter().collect();
            sqlx::query_as::<_, (i64, String)>(
                "SELECT id, status FROM rooms WHERE id = ANY($1) AND status IS NOT NULL",
            )
            .bind(&room_ids)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?
            .into_iter()
            .collect()
        };

        let guest_ic_numbers: std::collections::HashMap<i64, String> =
            if candidate_guest_ids.is_empty() {
                std::collections::HashMap::new()
            } else {
                let gids: Vec<i64> = candidate_guest_ids.into_iter().collect();
                sqlx::query_as::<_, (i64, String)>(
                    "SELECT id, ic_number FROM guests WHERE id = ANY($1) AND ic_number IS NOT NULL",
                )
                .bind(&gids)
                .fetch_all(pool)
                .await
                .map_err(ApiError::from)?
                .into_iter()
                .collect()
            };

        for (booking, summary) in bookings.iter_mut().zip(summaries) {
            let mut summary = summary;
            apply_booking_constraints_preloaded(
                today,
                &mut summary,
                &booking.status,
                booking.check_in_date,
                booking.check_out_date,
                booking.room_id,
                &room_statuses,
                &guest_ic_numbers,
            );
            booking.ekyc_summary = summary;
        }
    } else {
        for (booking, summary) in bookings.iter_mut().zip(summaries) {
            booking.ekyc_summary = summary;
        }
    }
    Ok(())
}

pub async fn auto_checkin_for_staff(
    pool: &DbPool,
    actor_user_id: i64,
    booking_id: i64,
) -> Result<AutoCheckinResponse, ApiError> {
    let booking = booking_service::fetch_booking_by_id(pool, booking_id).await?;
    perform_auto_checkin(pool, actor_user_id, booking, None, None).await
}

pub async fn auto_checkin_for_user(
    pool: &DbPool,
    user_id: i64,
    booking_id: i64,
    device_type: Option<String>,
    checkin_location: Option<String>,
) -> Result<AutoCheckinResponse, ApiError> {
    let guest_id = EkycRepository::guest_id_for_user(pool, user_id)
        .await?
        .ok_or_else(|| {
            ApiError::BadRequest("Your account is not linked to a guest profile".to_string())
        })?;
    let booking = booking_service::fetch_booking_by_id(pool, booking_id).await?;

    if booking.guest_id != guest_id {
        return Err(ApiError::Forbidden(
            "Booking does not belong to your guest profile".to_string(),
        ));
    }

    perform_auto_checkin(pool, user_id, booking, device_type, checkin_location).await
}

pub async fn auto_checkin_for_guest_portal(
    pool: &DbPool,
    booking_id: i64,
) -> Result<AutoCheckinResponse, ApiError> {
    let booking = booking_service::fetch_booking_by_id(pool, booking_id).await?;
    let (summary, record) = eligibility_for_booking(pool, &booking).await?;
    let record = record.ok_or_else(|| ApiError::AutoCheckinBlocked {
        block_code: summary
            .auto_checkin_block_code
            .clone()
            .unwrap_or_else(|| "ekyc_not_approved".to_string()),
        message: summary
            .auto_checkin_block_reason
            .clone()
            .unwrap_or_else(|| "Approved eKYC is required for auto check-in".to_string()),
    })?;

    perform_auto_checkin_with_summary(pool, record.user_id, booking, summary, record, None, None)
        .await
}

async fn perform_auto_checkin(
    pool: &DbPool,
    actor_user_id: i64,
    booking: Booking,
    device_type: Option<String>,
    checkin_location: Option<String>,
) -> Result<AutoCheckinResponse, ApiError> {
    let (summary, record) = eligibility_for_booking(pool, &booking).await?;
    let record = record.ok_or_else(|| ApiError::AutoCheckinBlocked {
        block_code: summary
            .auto_checkin_block_code
            .clone()
            .unwrap_or_else(|| "ekyc_not_approved".to_string()),
        message: summary
            .auto_checkin_block_reason
            .clone()
            .unwrap_or_else(|| "Approved eKYC is required for auto check-in".to_string()),
    })?;

    perform_auto_checkin_with_summary(
        pool,
        actor_user_id,
        booking,
        summary,
        record,
        device_type,
        checkin_location,
    )
    .await
}

async fn perform_auto_checkin_with_summary(
    pool: &DbPool,
    actor_user_id: i64,
    booking: Booking,
    summary: GuestEkycStatusSummary,
    record: GuestEkycSummaryRecord,
    device_type: Option<String>,
    checkin_location: Option<String>,
) -> Result<AutoCheckinResponse, ApiError> {
    if !summary.can_auto_checkin {
        return Err(ApiError::AutoCheckinBlocked {
            block_code: summary
                .auto_checkin_block_code
                .clone()
                .unwrap_or_else(|| "not_eligible".to_string()),
            message: summary
                .auto_checkin_block_reason
                .clone()
                .unwrap_or_else(|| "Booking is not eligible for auto check-in".to_string()),
        });
    }

    let booking_id = booking.id;
    let room_id = booking.room_id;
    let checked_in_at = checkin_booking_flow(
        pool,
        actor_user_id,
        booking_id,
        Option::<CheckInRequest>::None,
        CheckinSourceContext {
            source: AUTO_CHECKIN_SOURCE,
            history_reason: "Guest checked in through approved eKYC auto check-in",
            self_checkin_event: Some(SelfCheckinEventInsert {
                guest_id: booking.guest_id,
                ekyc_verification_id: record.verification_id,
                source: AUTO_CHECKIN_SOURCE,
                device_type,
                checkin_location,
            }),
        },
    )
    .await?
    .1
    .unwrap_or_else(Utc::now);

    let room_number = booking_repo::room_number(pool, room_id).await?;

    Ok(AutoCheckinResponse {
        success: true,
        booking_id,
        room_number: room_number.clone(),
        digital_key_sent: true,
        checked_in_at,
        ekyc_summary: summary,
        message: format!(
            "Successfully checked in to room {}. Your digital key has been sent.",
            room_number
        ),
    })
}

async fn eligibility_for_booking(
    pool: &DbPool,
    booking: &Booking,
) -> Result<(GuestEkycStatusSummary, Option<GuestEkycSummaryRecord>), ApiError> {
    let record = EkycRepository::latest_guest_summary_record(pool, booking.guest_id).await?;
    let mut summary = record
        .as_ref()
        .map(summary_from_record)
        .unwrap_or_else(|| GuestEkycStatusSummary::not_submitted(booking.guest_id));

    apply_booking_constraints(
        pool,
        &mut summary,
        &booking.status,
        booking.check_in_date,
        booking.check_out_date,
        booking.room_id,
    )
    .await?;

    Ok((summary, record))
}

async fn apply_booking_constraints(
    pool: &DbPool,
    summary: &mut GuestEkycStatusSummary,
    booking_status: &str,
    check_in_date: NaiveDate,
    check_out_date: NaiveDate,
    room_id: i64,
) -> Result<(), ApiError> {
    if !summary.can_auto_checkin {
        return Ok(());
    }

    if let Some((code, reason)) = booking_status_block_reason(booking_status) {
        block(summary, code, reason);
        return Ok(());
    }

    let today = hotel_today(pool).await?;
    if check_in_date > today {
        block(
            summary,
            "opens_on_check_in_date",
            format!("Auto check-in opens on {}.", check_in_date),
        );
        return Ok(());
    }
    if check_out_date < today {
        block(
            summary,
            "stay_dates_passed",
            "Booking stay dates have passed.".to_string(),
        );
        return Ok(());
    }

    if let Some(room_status) = booking_repo::fetch_room_status(pool, room_id).await?
        && let Some((code, reason)) = room_status_block_reason(&room_status)
    {
        block(summary, code, reason);
        return Ok(());
    }

    // `checkin_booking_flow` refuses to complete check-in without an identity
    // document on file, and the auto path sends no check-in patch that could
    // supply one. Without this the summary reports check-in as open, offers the
    // button, and every press fails with a message the guest cannot act on from
    // there — the eligibility preview has to enforce the same gate the flow does.
    let has_identity_document = booking_repo::fetch_guest_ic_number(pool, summary.guest_id)
        .await?
        .is_some_and(|value| !value.trim().is_empty());
    if !has_identity_document {
        block(
            summary,
            "identity_document_required",
            "Add your IC or passport number to your details to check in online.".to_string(),
        );
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_booking_constraints_preloaded(
    today: NaiveDate,
    summary: &mut GuestEkycStatusSummary,
    booking_status: &str,
    check_in_date: NaiveDate,
    check_out_date: NaiveDate,
    room_id: i64,
    room_statuses: &std::collections::HashMap<i64, String>,
    guest_ic_numbers: &std::collections::HashMap<i64, String>,
) {
    if !summary.can_auto_checkin {
        return;
    }

    if let Some((code, reason)) = booking_status_block_reason(booking_status) {
        block(summary, code, reason);
        return;
    }

    if check_in_date > today {
        block(
            summary,
            "opens_on_check_in_date",
            format!("Auto check-in opens on {}.", check_in_date),
        );
        return;
    }
    if check_out_date < today {
        block(
            summary,
            "stay_dates_passed",
            "Booking stay dates have passed.".to_string(),
        );
        return;
    }

    if let Some(room_status) = room_statuses.get(&room_id)
        && let Some((code, reason)) = room_status_block_reason(room_status)
    {
        block(summary, code, reason);
        return;
    }

    let has_identity_document = guest_ic_numbers
        .get(&summary.guest_id)
        .is_some_and(|value| !value.trim().is_empty());
    if !has_identity_document {
        block(
            summary,
            "identity_document_required",
            "Add your IC or passport number to your details to check in online.".to_string(),
        );
    }
}

fn summary_from_record(record: &GuestEkycSummaryRecord) -> GuestEkycStatusSummary {
    let status = normalize_ekyc_status(&record.status).to_string();
    let approved = status == "approved";
    let can_auto_checkin = approved && record.self_checkin_enabled;
    let (auto_checkin_block_code, auto_checkin_block_reason) = if can_auto_checkin {
        (None, None)
    } else if !approved {
        let (code, reason) = ekyc_status_block_reason(&status);
        (Some(code.to_string()), Some(reason))
    } else {
        (
            Some("self_checkin_disabled".to_string()),
            Some("Self check-in is not enabled for this eKYC verification.".to_string()),
        )
    };

    GuestEkycStatusSummary {
        guest_id: record.guest_id,
        ekyc_verification_id: Some(record.verification_id),
        status,
        self_checkin_enabled: record.self_checkin_enabled,
        verified_at: record.verified_at,
        can_auto_checkin,
        auto_checkin_block_reason,
        auto_checkin_block_code,
    }
}

fn block(summary: &mut GuestEkycStatusSummary, code: &str, reason: String) {
    summary.can_auto_checkin = false;
    summary.auto_checkin_block_reason = Some(reason);
    summary.auto_checkin_block_code = Some(code.to_string());
}

fn ekyc_status_block_reason(status: &str) -> (&'static str, String) {
    match status {
        "pending" => ("ekyc_pending", "eKYC is pending approval.".to_string()),
        "in_review" => ("ekyc_in_review", "eKYC is still in review.".to_string()),
        "rejected" => ("ekyc_rejected", "eKYC was rejected.".to_string()),
        "expired" => ("ekyc_expired", "eKYC has expired.".to_string()),
        "void" => ("ekyc_voided", "eKYC has been voided.".to_string()),
        _ => (
            "ekyc_not_approved",
            "Approved eKYC is required for auto check-in.".to_string(),
        ),
    }
}

fn booking_status_block_reason(status: &str) -> Option<(&'static str, String)> {
    match status {
        "confirmed" => None,
        // A `pending` booking has no approved/captured payment yet. It must be
        // confirmed (which happens when a payment is approved/captured) before
        // check-in is allowed.
        "pending" | "pending_payment" => Some((
            "payment_required",
            "Payment required before check-in.".to_string(),
        )),
        "pending_confirmation" => Some((
            "payment_confirmation_required",
            "Payment confirmation is required before check-in.".to_string(),
        )),
        "checked_in" | "auto_checked_in" => Some((
            "already_checked_in",
            "Booking is already checked in.".to_string(),
        )),
        "checked_out" | "completed" => Some((
            "already_checked_out",
            "Booking has already checked out.".to_string(),
        )),
        "voided" | "cancelled" | "canceled" => {
            Some(("booking_not_active", "Booking is not active.".to_string()))
        }
        other => Some((
            "booking_status_blocked",
            format!("Booking status is {}.", other.replace('_', " ")),
        )),
    }
}

fn room_status_block_reason(status: &str) -> Option<(&'static str, String)> {
    match status {
        "occupied" => Some((
            "room_occupied",
            "Cannot auto check-in - room is currently occupied.".to_string(),
        )),
        "dirty" | "cleaning" | "reserved_dirty" => Some((
            "room_not_ready",
            "Cannot auto check-in - the room must be cleaned before check-in.".to_string(),
        )),
        "maintenance" | "out_of_order" => Some((
            "room_unavailable",
            format!(
                "Cannot auto check-in - room is currently under {}.",
                status.replace('_', " ")
            ),
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_ekyc_status, room_status_block_reason};

    #[test]
    fn normalizes_ekyc_status_for_guest_summary() {
        assert_eq!(normalize_ekyc_status("approved"), "approved");
        assert_eq!(normalize_ekyc_status("verified"), "approved");
        assert_eq!(normalize_ekyc_status("pending_manual_review"), "in_review");
        assert_eq!(normalize_ekyc_status("submitted"), "pending");
        assert_eq!(normalize_ekyc_status("void"), "void");
    }

    #[test]
    fn occupied_room_blocks_auto_checkin() {
        let blocked = room_status_block_reason("occupied");
        assert!(matches!(blocked, Some(("room_occupied", _))));
    }
}
