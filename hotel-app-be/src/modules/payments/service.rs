use super::repository::{PaymentRepository, PendingPaymentValues};
use crate::constants::PaymentMethod;
use crate::core::db::{DbPool, DbTransaction};
use crate::core::error::ApiError;
use crate::core::i18n;
use crate::models::AuditEvent;
use crate::models::{
    AdjustPaymentDateRequest, Booking, GuestBankDetails, GuestPaymentConfig, Invoice,
    InvoicePreview, Payment, PaymentActionResponse, PaymentRequest, PaymentSummary,
    PaymentWorkflowSummary, PaypalCreateOrderResponse, PendingPaymentEntry, PendingPaymentPage,
    RecordPaymentRequest, UpdatePaymentRequest,
};
use crate::modules::communications::email_layout::{self, Cta, GuestEmail};
use crate::modules::communications::repository::{CommunicationsRepository, DeliveryValues};
use crate::modules::communications::validation::html_escape;
use crate::modules::guest_portal::repository::GuestPortalRepository;
use crate::modules::payment_retry::service as payment_retry;
use crate::services::audit::AuditLog;
use crate::utils::sanitization::Sanitizer;
use rust_decimal::Decimal;
use std::path::{Path, PathBuf};

const PAYMENT_RECEIPT_UPLOAD_DIR: &str = "private_uploads/payment_receipts";
pub(crate) const MAX_PAYMENT_RECEIPT_BYTES: usize = 10 * 1024 * 1024;

#[allow(dead_code)] // Reused by ledger payment validation in the next task.
pub(crate) fn normalized_idempotency_key(value: &str) -> Result<&str, ApiError> {
    let key = value.trim();
    if key.is_empty() || key.len() > 160 {
        return Err(ApiError::BadRequest(
            "Idempotency key must be between 1 and 160 characters".to_string(),
        ));
    }
    Ok(key)
}

/// Shortest staff reason accepted for a void, refund or reversal.
pub const MIN_STAFF_REASON_CHARS: usize = 3;
/// Longest staff reason kept (the audit trail is not a document store).
pub const MAX_STAFF_REASON_CHARS: usize = 500;

/// A mandatory staff reason: sanitized like every other notes field,
/// trimmed, and at least [`MIN_STAFF_REASON_CHARS`] characters.
pub fn required_staff_reason(raw: Option<&str>, label: &str) -> Result<String, ApiError> {
    let reason = raw
        .map(|value| Sanitizer::sanitize_notes(value).trim().to_string())
        .unwrap_or_default();
    let length = reason.chars().count();
    if length < MIN_STAFF_REASON_CHARS {
        return Err(ApiError::BadRequest(format!(
            "{label} is required (at least {MIN_STAFF_REASON_CHARS} characters)"
        )));
    }
    if length > MAX_STAFF_REASON_CHARS {
        return Err(ApiError::BadRequest(format!(
            "{label} must be at most {MAX_STAFF_REASON_CHARS} characters"
        )));
    }
    Ok(reason)
}

/// Returns whether this booking is covered by the room-assignment
/// notification — i.e. whether the guest is being told, by this mail, that
/// their payment is confirmed. Callers that would otherwise send their own
/// payment-confirmation mail use it to suppress the duplicate. `false` means
/// the booking was not eligible (not a portal booking, not fully paid, no
/// guest email, or not an online payment method), so nothing was queued.
pub async fn queue_paid_online_booking_room_assignment(
    pool: &DbPool,
    booking_id: i64,
) -> Result<bool, ApiError> {
    let Some(assignment) =
        PaymentRepository::paid_online_booking_room_assignment(pool, booking_id).await?
    else {
        return Ok(false);
    };

    let stored_locale =
        CommunicationsRepository::guest_language_preference(pool, assignment.guest_id)
            .await
            .ok()
            .flatten();
    let locale = i18n::mail_locale(pool, stored_locale.as_deref()).await;
    let hotel = email_layout::hotel_display_name();
    let subject = locale.format(
        "email.roomAssigned.subject",
        &[
            ("hotel", &hotel),
            ("room", &assignment.room_number),
            ("booking", &assignment.booking_number),
        ],
    );
    let portal = email_layout::absolute_url("/portal");
    let stay = locale.format(
        "email.stay.rangeShort",
        &[
            ("from", &locale.format_date(assignment.check_in_date)),
            ("to", &locale.format_date(assignment.check_out_date)),
        ],
    );
    let room = format!("{} ({})", assignment.room_number, assignment.room_type_name);
    let stay_in = locale.format_date(assignment.check_in_date);
    let stay_out = locale.format_date(assignment.check_out_date);
    let preheader = locale.format(
        "email.roomAssigned.preheader",
        &[
            ("room", &assignment.room_number),
            ("hotel", &hotel),
            ("booking", &assignment.booking_number),
        ],
    );
    let vars = std::collections::HashMap::from([
        ("guest_name".to_string(), assignment.guest_name.clone()),
        ("hotel_name".to_string(), hotel.clone()),
        (
            "booking_number".to_string(),
            assignment.booking_number.clone(),
        ),
        ("room_number".to_string(), assignment.room_number.clone()),
        (
            "room_type_name".to_string(),
            assignment.room_type_name.clone(),
        ),
        ("check_in_date".to_string(), stay_in.clone()),
        ("check_out_date".to_string(), stay_out.clone()),
        ("portal_url".to_string(), portal.clone()),
    ]);
    let season = email_layout::resolve_active_email_season(pool).await;
    let (subject, body_html, body_text) =
        crate::modules::communications::transactional_templates::resolve_override_or_default(
            pool,
            "room_assigned",
            locale,
            &vars,
            &preheader,
            locale.message("email.roomAssigned.heading"),
            Some(
                crate::modules::communications::transactional_templates::OverrideCta {
                    label: locale.message("email.cta.viewBooking"),
                    url: &portal,
                },
            ),
            || {
                let details = email_layout::details_table(&[
                    (
                        locale.message("email.labels.booking"),
                        &assignment.booking_number,
                    ),
                    (locale.message("email.labels.room"), &room),
                    (locale.message("email.labels.stay"), &stay),
                ]);
                let inner_html = format!(
                    "<p>{}</p><p>{}</p>{}<p>{}</p>",
                    locale.format(
                        "email.greeting",
                        &[("name", &html_escape(&assignment.guest_name))]
                    ),
                    locale.message("email.roomAssigned.bodyHtml"),
                    details,
                    locale.message("email.roomAssigned.portalNote"),
                );
                let inner_text = format!(
                    "{}\n{}",
                    locale.format("email.greeting", &[("name", &assignment.guest_name)]),
                    locale.format(
                        "email.roomAssigned.bodyText",
                        &[
                            ("booking", &assignment.booking_number),
                            ("room", &assignment.room_number),
                            ("roomType", &assignment.room_type_name),
                            ("from", &stay_in),
                            ("to", &stay_out),
                        ],
                    ),
                );
                let rendered = email_layout::render_with_season(
                    GuestEmail {
                        locale,
                        preheader: &preheader,
                        heading: locale.message("email.roomAssigned.heading"),
                        inner_html: &inner_html,
                        inner_text: &inner_text,
                        cta: Some(Cta {
                            label: locale.message("email.cta.viewBooking"),
                            url: &portal,
                        }),
                    },
                    season.as_deref(),
                );
                (subject, rendered.html, rendered.text)
            },
        )
        .await;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    CommunicationsRepository::insert_delivery_tx(
        &mut tx,
        DeliveryValues {
            campaign_id: None,
            kind: "booking_confirmation",
            guest_id: assignment.guest_id,
            topic: "booking_confirmation",
            recipient_email: &assignment.guest_email,
            subject: &subject,
            body_html: &body_html,
            body_text: Some(&body_text),
            voucher_id: None,
            idempotency_key: &format!("online-room-assignment:{}", assignment.booking_id),
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(true)
}

/// Best-effort wrapper. `false` on failure as well as on ineligibility: no
/// mail reached the guest either way, so a caller suppressing its own mail on
/// this signal still sends one.
async fn try_queue_paid_online_booking_room_assignment(pool: &DbPool, booking_id: i64) -> bool {
    match queue_paid_online_booking_room_assignment(pool, booking_id).await {
        Ok(queued) => queued,
        Err(error) => {
            log::error!(
                "Failed to queue room assignment notification for booking {}: {}",
                booking_id,
                error
            );
            false
        }
    }
}

pub async fn recompute_payment_status(pool: &DbPool, booking_id: i64) -> Result<(), ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    recompute_payment_status_tx(&mut tx, booking_id).await?;
    tx.commit().await.map_err(ApiError::from)
}

pub async fn recompute_payment_status_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<(), ApiError> {
    PaymentRepository::recompute_booking_payment_status_tx(tx, booking_id).await?;
    // A room's payment status feeds its group's; keep the group in step.
    crate::modules::booking_groups::repository::BookingGroupRepository::refresh_for_booking_tx(
        tx, booking_id,
    )
    .await
}

pub async fn calculate_payment_summary_conn(
    conn: &mut sqlx::PgConnection,
    booking_id: i64,
) -> Result<PaymentSummary, ApiError> {
    let stay = PaymentRepository::payment_booking_stay(&mut *conn, booking_id).await?;
    let pricing = PaymentRepository::room_pricing(&mut *conn, stay.room_id).await?;
    // Quote the booking's billable total (room + tourism tax + extra bed) —
    // the same amount `record_payment` caps collection at and the checkout
    // guard enforces — not a base_price*nights recomputation that ignores
    // the booking's stored total/discount/ancillary charges.
    let summary = PaymentRepository::workflow_summary_row(&mut *conn, booking_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    Ok(PaymentSummary {
        // subtotal + tax must equal total: subtotal carries the non-tax
        // charges (room net total + extra bed), tax carries tourism tax.
        subtotal: summary.total_amount + summary.extra_bed_charge,
        service_charge: Decimal::ZERO,
        service_charge_percentage: pricing.service_charge_percentage,
        tax_amount: summary.tourism_tax_amount,
        tax_percentage: Decimal::ZERO,
        keycard_deposit: pricing.keycard_deposit,
        total_amount: summary.billable_total(),
        payment_method: None,
    })
}

pub async fn calculate_payment_summary(
    pool: &DbPool,
    booking_id: i64,
) -> Result<PaymentSummary, ApiError> {
    let mut conn = pool.acquire().await.map_err(ApiError::from)?;
    calculate_payment_summary_conn(&mut conn, booking_id).await
}

async fn ensure_booking_accepts_payment_tx(
    tx: &mut crate::core::db::DbTransaction<'_>,
    booking_id: i64,
) -> Result<(), ApiError> {
    let status = PaymentRepository::booking_status_for_payment_tx(tx, booking_id).await?;
    if matches!(status.as_str(), "voided" | "comp_void" | "no_show") {
        return Err(ApiError::BadRequest(format!(
            "Cannot record a payment on a booking in '{status}' status"
        )));
    }
    Ok(())
}

pub async fn create_payment(
    pool: &DbPool,
    user_id: i64,
    mut request: PaymentRequest,
) -> Result<Payment, ApiError> {
    request.idempotency_key = normalized_idempotency_key(&request.idempotency_key)?.to_string();
    let payment_gateway = match &request.payment_method {
        PaymentMethod::Card => Some("card_processor"),
        PaymentMethod::Duitnow => Some("duitnow"),
        PaymentMethod::OnlineBanking => Some("online_banking"),
        _ => None,
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    lock_group_of_booking_tx(&mut tx, request.booking_id).await?;
    PaymentRepository::lock_booking_for_payment_tx(&mut tx, request.booking_id).await?;
    ensure_booking_accepts_payment_tx(&mut tx, request.booking_id).await?;
    let today = crate::core::db::hotel_today(&mut *tx).await?;
    PaymentRepository::ensure_business_date_open_tx(&mut tx, today).await?;
    refuse_single_room_of_group_tx(&mut tx, request.booking_id).await?;
    super::settlement_lock::enforce_payment(
        &mut *tx,
        request.booking_id,
        "booking",
        &request.payment_method.to_string(),
    )
    .await?;
    let summary = calculate_payment_summary_conn(&mut tx, request.booking_id).await?;
    let completed_payment = PaymentRepository::create_completed_payment_tx(
        &mut tx,
        user_id,
        &request,
        &summary,
        payment_gateway,
    )
    .await?;
    let payment = completed_payment.payment;
    if !completed_payment.was_inserted {
        tx.commit().await.map_err(ApiError::from)?;
        return Ok(payment);
    }
    recompute_payment_status_tx(&mut tx, payment.booking_id).await?;
    PaymentRepository::refresh_booking_invoice_settlement_tx(&mut tx, payment.booking_id).await?;
    tx.commit().await.map_err(ApiError::from)?;
    try_queue_paid_online_booking_room_assignment(pool, payment.booking_id).await;

    if let Err(err) = crate::modules::loyalty::service::award_eligible_booking_points(
        pool,
        payment.booking_id,
        Some(payment.id),
        Some(user_id),
    )
    .await
    {
        log::warn!(
            "Failed to award loyalty points for payment {} on booking {}: {}",
            payment.id,
            payment.booking_id,
            err
        );
    }

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "payment_created",
            resource_type: "payment",
            resource_id: Some(payment.id),
            details: Some(serde_json::json!({
                "booking_id": payment.booking_id,
                "amount": payment.total_amount,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(payment)
}

pub async fn record_payment(
    pool: &DbPool,
    user_id: i64,
    mut request: RecordPaymentRequest,
) -> Result<serde_json::Value, ApiError> {
    request.idempotency_key = normalized_idempotency_key(&request.idempotency_key)?.to_string();
    let amount = Decimal::from_f64_retain(request.amount)
        .ok_or_else(|| ApiError::BadRequest("Invalid amount".to_string()))?;

    // This endpoint only mints real collected-payment rows. `refund` is
    // excluded: refund markers are written exclusively by the deposit-refund
    // workflow (with its own `refunded` status and eligibility checks) — a
    // caller-selected type here would let `payments:create` forge a
    // disbursement or inflate the refundable deposit ceiling.
    let payment_type = request.payment_type.as_deref().unwrap_or("booking");
    if !matches!(payment_type, "booking" | "deposit" | "service" | "damage") {
        return Err(ApiError::BadRequest("Unsupported payment type".to_string()));
    }
    if amount <= Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "Payment amount must be positive".to_string(),
        ));
    }

    let fingerprint = PaymentRepository::canonical_payment_fingerprint(
        request.booking_id,
        Some(amount),
        &request.payment_method,
        payment_type,
        request.transaction_reference.as_deref(),
        request.notes.as_deref(),
        request.payment_date.as_deref(),
    );

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    lock_group_of_booking_tx(&mut tx, request.booking_id).await?;
    PaymentRepository::lock_booking_for_payment_tx(&mut tx, request.booking_id).await?;
    ensure_booking_accepts_payment_tx(&mut tx, request.booking_id).await?;
    if payment_type == "booking" {
        refuse_single_room_of_group_tx(&mut tx, request.booking_id).await?;
    }

    if let Some(transaction_reference) = request
        .transaction_reference
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        PaymentRepository::lock_transaction_references_tx(&mut tx, &[transaction_reference])
            .await?;
        let mut matches =
            PaymentRepository::list_keyed_reference_payments_tx(&mut tx, transaction_reference)
                .await?;
        if matches.len() > 1 {
            return Err(ApiError::Conflict(
                "Transaction reference has multiple existing payment owners".to_string(),
            ));
        }
        if let Some(existing) = matches.pop() {
            if existing.idempotency_fingerprint.as_deref() == Some(fingerprint.as_str()) {
                return Ok(existing.into_response());
            }
            return Err(PaymentRepository::transaction_reference_conflict_tx(
                &mut tx,
                existing.booking_id,
                request.booking_id,
            )
            .await);
        }
    }

    if let Some(existing) = PaymentRepository::find_idempotent_payment_tx(
        &mut tx,
        request.booking_id,
        &request.idempotency_key,
    )
    .await?
    {
        if existing.idempotency_fingerprint.as_deref() == Some(fingerprint.as_str()) {
            return Ok(existing.into_response());
        }
        return Err(ApiError::Conflict(
            "Idempotency key was already used with different payment data".to_string(),
        ));
    }

    // Whether this payment settles the booking's outstanding balance in full —
    // if so, and the booking is still `pending` (a guest self-service booking
    // awaiting payment), staff recording a desk payment (e.g. cash/card at
    // walk-in check-in) must confirm it, the same as an approved bank-transfer
    // claim or captured PayPal payment would. Without this, a guest who elects
    // to pay in person instead of online would be stuck: the booking never
    // leaves `pending` and check-in now requires `confirmed`.
    // Settlement lock: an online booking's room charge may only be recorded
    // under the tender its channel settles with (see settlement_lock). Once the
    // channel payout is recorded, the desk may collect what is still owed (an
    // upgrade / room-change difference) with its own tenders, capped below.
    let room_tender = super::settlement_lock::enforce_room_payment(
        &mut tx,
        request.booking_id,
        payment_type,
        &request.payment_method,
    )
    .await?;
    let desk_remainder_platform = match &room_tender {
        super::settlement_lock::RoomChargeTender::DeskRemainder { platform } => {
            Some(platform.clone())
        }
        _ => None,
    };

    let mut settles_balance_in_full = false;

    // A booking room-charge payment can never exceed the outstanding balance.
    // This also blocks recording any payment once the booking is fully settled
    // (balance is zero). Deposit/service/damage rows are intentionally exempt —
    // a keycard deposit legitimately exceeds the room balance.
    if payment_type == "booking"
        && let Some(summary) =
            PaymentRepository::workflow_summary_row(&mut *tx, request.booking_id).await?
    {
        // Validate against the full invoiced amount (room + tourism tax +
        // extra bed), not the room-only `total_amount`. Otherwise a booking
        // whose room charge is fully paid would reject collection of the
        // tourism tax / extra bed that the checkout invoice still bills.
        let billable_total = summary.billable_total();
        let net_paid = summary.net_room_paid();
        let balance_due = if billable_total > net_paid {
            billable_total - net_paid
        } else {
            Decimal::ZERO
        };
        // Allow a sub-cent rounding tolerance to match the frontend guard.
        let tolerance = Decimal::new(5, 3); // 0.005
        if let Some(platform) = desk_remainder_platform.as_deref()
            && amount > balance_due + tolerance
        {
            return Err(ApiError::BadRequest(format!(
                "This booking is settled via {platform}: the desk can only collect the remaining balance of {balance_due} (e.g. a room upgrade difference)."
            )));
        }
        if amount > balance_due + tolerance {
            return Err(ApiError::BadRequest(format!(
                "Payment amount cannot exceed the outstanding balance of {balance_due}"
            )));
        }
        settles_balance_in_full = amount + tolerance >= balance_due;
    }

    let created_at_override = match request
        .payment_date
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        Some(d) => {
            let parsed_date = chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| {
                ApiError::BadRequest(format!("Invalid payment_date '{d}'. Expected YYYY-MM-DD"))
            })?;
            PaymentRepository::ensure_business_date_open_tx(&mut tx, parsed_date).await?;
            Some(format!("{parsed_date} 12:00:00"))
        }
        None => {
            let today = crate::core::db::hotel_today(&mut *tx).await?;
            PaymentRepository::ensure_business_date_open_tx(&mut tx, today).await?;
            None
        }
    };

    let recorded_payment = PaymentRepository::record_payment(
        &mut tx,
        user_id,
        &request,
        amount,
        payment_type,
        created_at_override.as_deref(),
    )
    .await?;
    if !recorded_payment.was_inserted {
        return Ok(recorded_payment.row.into_response());
    }
    let row = recorded_payment.row;

    if payment_type == "deposit" {
        PaymentRepository::sync_booking_deposit_mirror_tx(&mut tx, request.booking_id).await?;
    }
    recompute_payment_status_tx(&mut tx, request.booking_id).await?;
    if settles_guest_bill(Some(payment_type)) {
        PaymentRepository::refresh_booking_invoice_settlement_tx(&mut tx, request.booking_id)
            .await?;
    }

    let mut confirmed_by_this_payment = false;
    if payment_type == "booking" && settles_balance_in_full {
        let confirmed =
            crate::modules::bookings::confirm_booking_tx(&mut tx, request.booking_id).await?;
        if confirmed {
            confirmed_by_this_payment = true;
            crate::modules::bookings::record_booking_history_tx(
                &mut tx,
                request.booking_id,
                Some("pending"),
                "confirmed",
                Some(user_id),
                Some("Payment recorded in full"),
                serde_json::json!({ "payment_id": row.id }),
            )
            .await?;
        }
    }

    let booking_id = row.booking_id;
    let payment_id = row.id;
    tx.commit().await.map_err(ApiError::from)?;
    let room_assignment_notified =
        try_queue_paid_online_booking_room_assignment(pool, booking_id).await;

    // Front-desk counterpart of the staff approval path: a recorded payment
    // that settles the balance confirms the booking, so tell the guest.
    //
    // Two gates. `confirmed_by_this_payment` keeps an instalment from mailing a
    // "payment confirmed" notice for a booking that is still pending — only the
    // payment that actually flips the booking to `confirmed` mails.
    // `room_assignment_notified` suppresses the duplicate for a portal booking
    // paid by card/DuitNow/online banking, where the room-assignment mail
    // queued just above already opens with "Your online payment is confirmed".
    if confirmed_by_this_payment && !room_assignment_notified {
        crate::modules::bookings::emails::try_queue_payment_confirmation_email(
            pool, booking_id, payment_id,
        )
        .await;
    }

    if let Err(err) = crate::modules::loyalty::service::award_eligible_booking_points(
        pool,
        booking_id,
        Some(payment_id),
        Some(user_id),
    )
    .await
    {
        log::warn!(
            "Failed to award loyalty points for payment {} on booking {}: {}",
            payment_id,
            booking_id,
            err
        );
    }

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "payment_recorded",
            resource_type: "payment",
            resource_id: Some(payment_id),
            details: Some(match desk_remainder_platform.as_deref() {
                Some(platform) => serde_json::json!({
                    "booking_id": booking_id,
                    "amount": request.amount,
                    "payment_method": request.payment_method,
                    "settlement": "desk_remainder",
                    "channel": platform,
                }),
                None => serde_json::json!({
                    "booking_id": booking_id,
                    "amount": request.amount,
                }),
            }),
            ..Default::default()
        },
    )
    .await;

    Ok(row.into_response())
}

pub async fn get_all_payments(
    pool: &DbPool,
    booking_id: i64,
) -> Result<Vec<serde_json::Value>, ApiError> {
    Ok(PaymentRepository::list_payment_entries(pool, booking_id)
        .await?
        .into_iter()
        .map(|row| row.into_response())
        .collect())
}

pub async fn get_payment_workflow_summary(
    pool: &DbPool,
    booking_id: i64,
) -> Result<PaymentWorkflowSummary, ApiError> {
    let row = PaymentRepository::workflow_summary_row(pool, booking_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    // Report against the full invoiced amount (room + tourism tax + extra bed)
    // so the summary's balance mirrors what the checkout invoice bills.
    let billable_total = row.billable_total();
    let net_paid = row.net_room_paid();
    let balance_due = if billable_total > net_paid {
        billable_total - net_paid
    } else {
        Decimal::ZERO
    };

    let mut warnings = Vec::new();
    if row.has_failed_payment {
        warnings.push("One or more payments failed and need review".to_string());
    }
    if balance_due > Decimal::ZERO {
        warnings.push(format!("Outstanding balance: {}", balance_due));
    }
    // A forfeited deposit is still "collected" but can no longer be refunded,
    // so the outstanding-deposit check compares what is actually still held
    // and returnable to the guest.
    if row.deposit_collected - row.deposit_refunded - row.deposit_forfeited > Decimal::ZERO
        && matches!(row.booking_status.as_str(), "checked_out" | "completed")
    {
        warnings.push("Collected deposit has not been fully refunded".to_string());
    }
    if row.room_refunded() > row.total_paid || row.deposit_refunded > row.deposit_collected {
        warnings.push("Refund total is greater than collected payments".to_string());
    }

    let next_action = if row.booking_status == "voided" {
        "No payment action - booking is voided".to_string()
    } else if row.has_failed_payment {
        "Review failed payment".to_string()
    } else if balance_due > Decimal::ZERO {
        "Collect balance due".to_string()
    } else if row.deposit_collected - row.deposit_refunded - row.deposit_forfeited > Decimal::ZERO
        && matches!(row.booking_status.as_str(), "checked_out" | "completed")
    {
        "Refund deposit".to_string()
    } else {
        "Settled".to_string()
    };

    Ok(PaymentWorkflowSummary {
        booking_id,
        booking_status: row.booking_status,
        payment_status: row.payment_status,
        total_amount: billable_total,
        total_paid: row.total_paid,
        total_refunded: row.total_refunded,
        balance_due,
        deposit_collected: row.deposit_collected,
        deposit_refunded: row.deposit_refunded,
        deposit_forfeited: row.deposit_forfeited,
        has_failed_payment: row.has_failed_payment,
        next_action,
        warnings,
    })
}

pub async fn refund_deposit(
    pool: &DbPool,
    user_id: i64,
    booking_id: i64,
    body: serde_json::Value,
) -> Result<serde_json::Value, ApiError> {
    let payment_method = body
        .get("payment_method")
        .and_then(|v| v.as_str())
        .unwrap_or("cash")
        .to_string();

    let deposit_amount_f64 = body.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let deposit_amount = Decimal::from_f64_retain(deposit_amount_f64).unwrap_or(Decimal::ZERO);

    if deposit_amount <= Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "No deposit amount provided".to_string(),
        ));
    }

    // Optional provenance: the reference lands on payments.transaction_id
    // (e.g. a receipt-book number) and the note is appended to the refund
    // marker. Both are free text — sanitize like every other notes field.
    let transaction_reference = body
        .get("transaction_reference")
        .and_then(|v| v.as_str())
        .map(|value| Sanitizer::sanitize_text(value).trim().to_string())
        .filter(|value| !value.is_empty());
    // A refund moves money out of the till, so the desk must say why — the
    // note lands on the refund row (and its journal line) and in the audit.
    let note = Some(required_staff_reason(
        body.get("note").and_then(|v| v.as_str()),
        "A refund note",
    )?);

    let row = PaymentRepository::refund_deposit(
        pool,
        user_id,
        booking_id,
        &payment_method,
        deposit_amount,
        transaction_reference.as_deref(),
        note.as_deref(),
    )
    .await?;

    recompute_payment_status(pool, booking_id).await?;

    let mut audit_details = serde_json::json!({
        "booking_id": booking_id,
        "amount": deposit_amount_f64,
        "payment_method": payment_method,
    });
    if let Some(reference) = &transaction_reference {
        audit_details["transaction_reference"] = serde_json::json!(reference);
    }
    if let Some(note) = &note {
        audit_details["note"] = serde_json::json!(note);
    }
    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "payment_refunded",
            resource_type: "payment",
            resource_id: Some(row.id),
            details: Some(audit_details),
            ..Default::default()
        },
    )
    .await;

    Ok(serde_json::json!({
        "id": row.id,
        "booking_id": row.booking_id,
        "total_amount": row.total_amount,
        "payment_method": row.payment_method,
        "payment_type": row.payment_type,
        "payment_status": row.payment_status,
        "transaction_reference": row.transaction_reference,
        "notes": row.notes,
        "created_at": row.created_at,
    }))
}

/// Forfeit part or all of a booking's held keycard deposit (lost keycard,
/// damage). A reason is mandatory — the row's notes carry it — and the repo
/// op enforces the refundable ceiling under the booking's FOR UPDATE lock,
/// so a forfeit can never exceed the deposit money still held.
pub async fn forfeit_deposit(
    pool: &DbPool,
    user_id: i64,
    booking_id: i64,
    body: serde_json::Value,
) -> Result<serde_json::Value, ApiError> {
    let reason = body
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if reason.is_empty() {
        return Err(ApiError::BadRequest(
            "A forfeit reason is required".to_string(),
        ));
    }

    let forfeit_amount_f64 = body.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let forfeit_amount = Decimal::from_f64_retain(forfeit_amount_f64).unwrap_or(Decimal::ZERO);

    if forfeit_amount <= Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "Forfeit amount must be positive".to_string(),
        ));
    }

    // Optional staff detail appended to the row's notes after the reason —
    // same free-text handling as every other notes field.
    let notes = body
        .get("notes")
        .and_then(|v| v.as_str())
        .map(|value| Sanitizer::sanitize_notes(value).trim().to_string())
        .filter(|value| !value.is_empty());

    let row = PaymentRepository::forfeit_deposit(
        pool,
        user_id,
        booking_id,
        forfeit_amount,
        &reason,
        notes.as_deref(),
    )
    .await?;

    recompute_payment_status(pool, booking_id).await?;

    let mut audit_details = serde_json::json!({
        "booking_id": booking_id,
        "amount": forfeit_amount_f64,
        "reason": reason,
    });
    if let Some(notes) = &notes {
        audit_details["notes"] = serde_json::json!(notes);
    }
    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "payment_deposit_forfeited",
            resource_type: "payment",
            resource_id: Some(row.id),
            details: Some(audit_details),
            ..Default::default()
        },
    )
    .await;

    Ok(serde_json::json!({
        "id": row.id,
        "booking_id": row.booking_id,
        "total_amount": row.total_amount,
        "payment_method": row.payment_method,
        "payment_type": row.payment_type,
        "payment_status": row.payment_status,
        "notes": row.notes,
        "created_at": row.created_at,
    }))
}

/// Revert a keycard deposit refund that was recorded by mistake.
///
/// Voids the refund payment row (the record is kept, not deleted) and
/// recomputes the booking's payment status so the deposit is presented as
/// not-yet-refunded again.
pub async fn revert_deposit_refund(
    pool: &DbPool,
    user_id: i64,
    booking_id: i64,
    reason: Option<&str>,
) -> Result<serde_json::Value, ApiError> {
    let reason = required_staff_reason(reason, "A reason for reverting the refund")?;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    PaymentRepository::lock_booking_for_payment_tx(&mut tx, booking_id).await?;
    let (reverted_payment_id, reversal_date) =
        PaymentRepository::revert_deposit_refund_tx(&mut tx, booking_id, user_id, &reason).await?;
    recompute_payment_status_tx(&mut tx, booking_id).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "payment_refund_reverted",
            resource_type: "payment",
            resource_id: Some(reverted_payment_id),
            details: Some(serde_json::json!({
                "booking_id": booking_id,
                "reason": reason,
                "void_reversal_date": reversal_date,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Ok(serde_json::json!({
        "booking_id": booking_id,
        "reverted_payment_id": reverted_payment_id,
        "deposit_refunded": false,
        "void_reversal_date": reversal_date,
    }))
}

/// Revert a voided (cancelled) deposit — the row flips back to `completed`
/// and the booking mirror shows the deposit held again. Refused when the
/// void already sits in a day the night audit closed.
pub async fn revert_deposit_void(
    pool: &DbPool,
    user_id: i64,
    booking_id: i64,
    reason: Option<&str>,
) -> Result<serde_json::Value, ApiError> {
    let reason = required_staff_reason(reason, "A reason for restoring the deposit")?;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    PaymentRepository::lock_booking_for_payment_tx(&mut tx, booking_id).await?;
    let reverted_payment_id =
        PaymentRepository::revert_deposit_void_tx(&mut tx, booking_id).await?;
    recompute_payment_status_tx(&mut tx, booking_id).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "deposit_void_reverted",
            resource_type: "payment",
            resource_id: Some(reverted_payment_id),
            details: Some(serde_json::json!({
                "booking_id": booking_id,
                "reason": reason,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Ok(serde_json::json!({
        "booking_id": booking_id,
        "reverted_payment_id": reverted_payment_id,
        "deposit_restored": true,
    }))
}

pub async fn get_payment(pool: &DbPool, booking_id: i64) -> Result<Option<Payment>, ApiError> {
    PaymentRepository::find_by_booking_id(pool, booking_id).await
}

pub async fn generate_invoice(
    pool: &DbPool,
    user_id: i64,
    booking_id: i64,
) -> Result<Invoice, ApiError> {
    let invoice =
        PaymentRepository::create_generated_invoice(pool, user_id, booking_id, None).await?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "invoice_generated",
            resource_type: "invoice",
            resource_id: Some(invoice.id),
            details: Some(serde_json::json!({
                "booking_id": booking_id,
                "invoice_number": invoice.invoice_number,
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(invoice)
}

pub async fn get_invoice_preview(
    pool: &DbPool,
    user_id: i64,
    booking_id: i64,
) -> Result<InvoicePreview, ApiError> {
    let invoice = PaymentRepository::preview_invoice(pool, user_id, booking_id).await?;

    let payment = PaymentRepository::find_by_booking_id(pool, booking_id).await?;
    let booking_details = serde_json::json!({
        "booking_id": booking_id,
        "check_in": invoice.check_in_date,
        "check_out": invoice.check_out_date,
        "nights": invoice.number_of_nights,
        "room": format!("{} ({})", invoice.room_number.as_ref().unwrap_or(&"N/A".to_string()), invoice.room_type.as_ref().unwrap_or(&"N/A".to_string()))
    });

    Ok(InvoicePreview {
        invoice,
        payment,
        booking_details,
    })
}

/// Render a server-side multi-page PDF folio for `booking_id` using the
/// runtime CJK font, `skrifa` right-alignment, and a verification QR code.
pub async fn render_invoice_pdf_bytes(
    pool: &DbPool,
    user_id: i64,
    booking_id: i64,
) -> Result<(String, Vec<u8>), ApiError> {
    let preview = get_invoice_preview(pool, user_id, booking_id).await?;
    let inv = &preview.invoice;
    let hotel = email_layout::hotel_display_name();
    let cur = inv.currency.as_str();
    let mut rows = vec![
        ("Invoice Number".to_string(), inv.invoice_number.clone()),
        ("Status".to_string(), inv.status.clone()),
        ("Issue Date".to_string(), inv.issue_date.to_string()),
    ];
    if let Some(check_in) = inv.check_in_date {
        rows.push(("Check-in".to_string(), check_in.to_string()));
    }
    if let Some(check_out) = inv.check_out_date {
        rows.push(("Check-out".to_string(), check_out.to_string()));
    }
    if let Some(nights) = inv.number_of_nights {
        rows.push(("Nights".to_string(), nights.to_string()));
    }
    if let Some(room) = inv.room_number.as_deref() {
        let label = match inv.room_type.as_deref() {
            Some(rt) => format!("{room} ({rt})"),
            None => room.to_string(),
        };
        rows.push(("Room".to_string(), label));
    }
    rows.push(("Subtotal".to_string(), format!("{cur} {:.2}", inv.subtotal)));
    if inv.tax_amount > Decimal::ZERO {
        rows.push(("Tax".to_string(), format!("{cur} {:.2}", inv.tax_amount)));
    }
    if inv.discount_amount > Decimal::ZERO {
        rows.push((
            "Discount".to_string(),
            format!("-{cur} {:.2}", inv.discount_amount),
        ));
    }
    rows.push((
        "Total".to_string(),
        format!("{cur} {:.2}", inv.total_amount),
    ));
    rows.push(("Paid".to_string(), format!("{cur} {:.2}", inv.paid_amount)));
    rows.push((
        "Balance Due".to_string(),
        format!("{cur} {:.2}", inv.balance_due),
    ));

    let folio = super::receipt_pdf::FolioPdf {
        hotel,
        heading: format!("Invoice {}", inv.invoice_number),
        subtitle: inv.billing_name.clone(),
        rows,
        qr_payload: Some(format!("invoice:{}:{}", inv.invoice_number, inv.booking_id)),
    };
    let bytes = tokio::task::spawn_blocking(move || super::receipt_pdf::render_folio_pdf(&folio))
        .await
        .map_err(|e| ApiError::Internal(format!("invoice PDF task failed: {e}")))?
        .map_err(ApiError::Internal)?;

    let safe_num: String = inv
        .invoice_number
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok((format!("invoice-{safe_num}.pdf"), bytes))
}

pub async fn get_user_invoices(pool: &DbPool, user_id: i64) -> Result<Vec<Invoice>, ApiError> {
    PaymentRepository::find_user_invoices(pool, user_id).await
}

fn payment_amounts_differ(before: &str, after: &str) -> bool {
    match (before.parse::<Decimal>(), after.parse::<Decimal>()) {
        (Ok(left), Ok(right)) => left != right,
        _ => before != after,
    }
}

/// Room-charge rows are what the invoice's `paid_amount` and loyalty awards
/// follow. Service and damage payments are folio lines too, but they are
/// excluded from that settlement sum.
fn settles_guest_bill(payment_type: Option<&str>) -> bool {
    matches!(payment_type.unwrap_or("booking"), "booking")
}

pub async fn update_payment(
    pool: &DbPool,
    user_id: i64,
    payment_id: i64,
    request: UpdatePaymentRequest,
) -> Result<serde_json::Value, ApiError> {
    let booking_id = PaymentRepository::payment_booking_id(pool, payment_id).await?;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    lock_group_of_booking_tx(&mut tx, booking_id).await?;
    PaymentRepository::lock_booking_for_payment_tx(&mut tx, booking_id).await?;
    let (before, row) =
        PaymentRepository::update_payment_tx(&mut tx, booking_id, payment_id, &request).await?;
    recompute_payment_status_tx(&mut tx, booking_id).await?;

    let amount_changed = payment_amounts_differ(&before.total_amount, &row.total_amount);
    let method_changed = !before
        .payment_method
        .trim()
        .eq_ignore_ascii_case(row.payment_method.trim());
    let is_completed = before.payment_status.as_deref() == Some("completed");
    let is_deposit_like = matches!(
        row.payment_type.as_deref().unwrap_or("booking"),
        "deposit" | "deposit_forfeited"
    );
    // A posted amount or payment-method correction on a bill payment is a
    // change to the books. The reason is mandatory, and the audit row is
    // written in this transaction so the correction cannot commit without the
    // old value, the new value, the reason, and who changed it. Pending rows
    // and open-day deposit method edits stay editable without a reason.
    let posted_correction = amount_changed && is_completed;
    let posted_method_correction = method_changed && is_completed && !is_deposit_like;
    let amount_change_reason = if posted_correction {
        Some(required_staff_reason(
            request.amount_change_reason.as_deref(),
            "An amount-change reason",
        )?)
    } else {
        None
    };
    let method_change_reason = if posted_method_correction {
        Some(required_staff_reason(
            request
                .method_change_reason
                .as_deref()
                .or(request.amount_change_reason.as_deref()),
            "A payment-method-change reason",
        )?)
    } else {
        None
    };
    if (posted_correction || posted_method_correction)
        && settles_guest_bill(row.payment_type.as_deref())
    {
        PaymentRepository::refresh_booking_invoice_settlement_tx(&mut tx, booking_id).await?;
    }
    if posted_correction && settles_guest_bill(row.payment_type.as_deref()) {
        // Points already awarded on the old amount are reversed here and
        // re-awarded from the corrected amount after commit. In-house stays
        // have nothing to reverse; the award below no-ops until checkout.
        crate::modules::loyalty::service::reverse_payment_points_tx(
            &mut tx,
            payment_id,
            Some(user_id),
            amount_change_reason
                .as_deref()
                .unwrap_or("payment amount corrected"),
        )
        .await?;
    }

    let mut details = serde_json::json!({
        "booking_id": row.booking_id,
        "before": {
            "amount": before.total_amount,
            "payment_method": before.payment_method,
            "payment_type": before.payment_type,
            "status": before.payment_status,
            "transaction_reference": before.transaction_reference,
            "notes": before.notes,
            "payment_date": before.payment_date,
        },
        "after": {
            "amount": row.total_amount,
            "payment_method": row.payment_method,
            "payment_type": row.payment_type,
            "status": row.payment_status,
            "transaction_reference": row.transaction_reference,
            "notes": row.notes,
            "payment_date": row.payment_date,
        },
    });
    if amount_changed {
        details["previous_amount"] = serde_json::json!(before.total_amount);
        details["new_amount"] = serde_json::json!(row.total_amount);
    }
    if let Some(reason) = amount_change_reason.as_deref() {
        details["amount_change_reason"] = serde_json::json!(reason);
    }
    if method_changed {
        details["previous_payment_method"] = serde_json::json!(before.payment_method);
        details["new_payment_method"] = serde_json::json!(row.payment_method);
    }
    if let Some(reason) = method_change_reason.as_deref() {
        details["method_change_reason"] = serde_json::json!(reason);
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "payment_updated",
            resource_type: "payment",
            resource_id: Some(row.id),
            details: Some(details),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    try_queue_paid_online_booking_room_assignment(pool, row.booking_id).await;
    if let Err(err) = crate::modules::loyalty::service::award_eligible_booking_points(
        pool,
        row.booking_id,
        Some(row.id),
        None,
    )
    .await
    {
        log::warn!(
            "Failed to reconcile loyalty points for updated payment {}: {}",
            payment_id,
            err
        );
    }

    Ok(row.into_response())
}

pub const PAYMENT_DATE_ADJUSTED_ACTION: &str = "payment_date_adjusted";
pub const PAYMENT_DATE_ADJUST_DENIED_ACTION: &str = "payment_date_adjust_denied";

/// Re-authenticate the signed-in Manager/Admin before adjusting a payment's
/// business date. Mirrors `data_transfer::step_up::issue_step_up`: verifies
/// account lockout state, checks password first, and consumes a single-use
/// TOTP code only after the password factor clears (or on passwordless
/// accounts). Failures increment failed login counters and record an audit event.
async fn verify_sensitive_payment_reauth(
    pool: &DbPool,
    user_id: i64,
    username: &str,
    payment_id: i64,
    password: &str,
    totp_code: Option<&str>,
) -> Result<(), ApiError> {
    use crate::core::auth::AuthService;
    use crate::modules::auth::repository::AuthRepository;

    crate::modules::auth::service::ensure_not_locked(pool, user_id, username, None, None).await?;

    let stored_hash = AuthRepository::password_hash(pool, user_id).await?;
    let (totp_enabled, stored_secret) = AuthRepository::two_factor_state(pool, user_id).await?;
    let totp_enabled = totp_enabled.unwrap_or(false);

    if stored_hash.is_none() && !totp_enabled {
        let _ = AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: Some(user_id),
                action: PAYMENT_DATE_ADJUST_DENIED_ACTION,
                resource_type: "payment",
                resource_id: Some(payment_id),
                details: Some(serde_json::json!({
                    "reason": "account has no re-authentication credential",
                })),
                ..Default::default()
            },
        )
        .await;
        return Err(ApiError::BadRequest(
            "Set a password or enable two-factor authentication before changing a payment date."
                .to_string(),
        ));
    }

    let password_ok = match stored_hash.as_deref() {
        Some(hash) if !password.is_empty() => AuthService::verify_password(password, hash)
            .await
            .unwrap_or(false),
        _ => false,
    };

    // Only verify and consume the single-use TOTP code when the password factor
    // already cleared (or the account is passwordless), so a wrong password
    // never burns a valid TOTP code.
    let totp_ok = if totp_enabled && (stored_hash.is_none() || password_ok) {
        match (
            totp_code.map(str::trim).filter(|c| !c.is_empty()),
            stored_secret.as_deref(),
        ) {
            (Some(code), Some(stored)) => match AuthService::decrypt_stored_totp_secret(stored) {
                Ok(secret) => {
                    AuthService::verify_and_consume_totp_code(pool, user_id, &secret, code)
                        .await
                        .unwrap_or(false)
                }
                Err(error) => {
                    log::warn!(
                        "adjust_payment_date: TOTP secret undecryptable for user {user_id}: {error}"
                    );
                    false
                }
            },
            _ => false,
        }
    } else {
        false
    };

    let passed = if stored_hash.is_some() {
        password_ok && (!totp_enabled || totp_ok)
    } else {
        totp_enabled && totp_ok
    };

    if !passed {
        let reason = match (stored_hash.is_some(), totp_enabled) {
            (true, true) => "password or TOTP verification failed",
            (true, false) => "password verification failed",
            (false, true) => "TOTP verification failed",
            (false, false) => "account has no re-authentication credential",
        };
        let _ = crate::modules::auth::service::record_failed_login(
            pool, user_id, username, reason, None, None,
        )
        .await;
        let _ = AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: Some(user_id),
                action: PAYMENT_DATE_ADJUST_DENIED_ACTION,
                resource_type: "payment",
                resource_id: Some(payment_id),
                details: Some(serde_json::json!({ "reason": reason })),
                ..Default::default()
            },
        )
        .await;
        return Err(ApiError::Unauthorized(if totp_enabled {
            "Re-authentication failed — check your password and two-factor code and try again."
                .to_string()
        } else {
            "Re-authentication failed — check your password and try again.".to_string()
        }));
    }

    let _ = AuthRepository::unlock_user(pool, user_id).await;
    Ok(())
}

/// Adjust the business date (`created_at`) of a completed bill payment
/// (`booking`, `service`, `damage`), including on checked-out invoices and
/// into/out of closed Night Audit days. Requires `payments:manage`, credential
/// re-verification, and mandatory audit notes.
pub async fn adjust_payment_date(
    pool: &DbPool,
    user_id: i64,
    username: &str,
    payment_id: i64,
    request: AdjustPaymentDateRequest,
) -> Result<serde_json::Value, ApiError> {
    // Validate cheap input syntax first so malformed requests never burn a
    // single-use TOTP code or trigger a password check.
    let notes = required_staff_reason(Some(request.notes.as_str()), "A date-change note")?;
    let trimmed_date = request.payment_date.trim();
    let target_date =
        chrono::NaiveDate::parse_from_str(trimmed_date, "%Y-%m-%d").map_err(|_| {
            ApiError::BadRequest(format!(
                "Invalid payment_date '{trimmed_date}'. Expected YYYY-MM-DD"
            ))
        })?;

    verify_sensitive_payment_reauth(
        pool,
        user_id,
        username,
        payment_id,
        &request.password,
        request.totp_code.as_deref(),
    )
    .await?;

    let booking_id = PaymentRepository::payment_booking_id(pool, payment_id).await?;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    lock_group_of_booking_tx(&mut tx, booking_id).await?;
    PaymentRepository::lock_booking_for_payment_tx(&mut tx, booking_id).await?;
    let (before, mut row, meta) =
        PaymentRepository::adjust_payment_date_tx(&mut tx, booking_id, payment_id, target_date)
            .await?;
    let actor_name = PaymentRepository::actor_display_name_tx(&mut tx, user_id).await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: PAYMENT_DATE_ADJUSTED_ACTION,
            resource_type: "payment",
            resource_id: Some(payment_id),
            details: Some(serde_json::json!({
                "booking_id": booking_id,
                "amount": row.total_amount,
                "payment_method": row.payment_method,
                "payment_type": row.payment_type,
                "previous_date": meta.previous_day.to_string(),
                "new_date": meta.target_day.to_string(),
                "previous_created_at": before.created_at,
                "new_created_at": row.created_at,
                "notes": notes,
                "moved_from_closed_audit_day": meta.moved_from_closed_audit_day,
                "moved_to_closed_audit_day": meta.moved_to_closed_audit_day,
                "last_closed_audit_date": meta.last_closed_audit_date,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    row.date_adjusted_from = Some(meta.previous_day.to_string());
    row.date_adjusted_by_name = actor_name;
    row.date_adjusted_at = Some(chrono::Utc::now());
    row.date_adjusted_notes = Some(notes);

    Ok(row.into_response())
}

/// "Delete" a payment — implemented as a void, never a hard delete.
///
/// A payment row is a posted financial record: deleting it would erase the
/// money trail (collect cash → delete → the recompute hides it). The row is
/// kept with status 'void' so it drops out of every aggregate while staying
/// auditable. A staff reason is mandatory; it is stored on the row with the
/// actor and time, and the audit row (with the full pre-void snapshot) is
/// written in the same transaction, so a void without its audit trail
/// cannot commit. Every void — posted payments included — is gated by the
/// route's `payments:delete` ("Void payments"); only un-forfeiting a
/// `deposit_forfeited` row additionally needs `payments:manage`. When the night audit has already closed the
/// payment's own day, that day keeps its line and the void posts as a
/// reversing line on the first open business date (`void_reversal_date`).
/// Read-only: how a void of `payment_id` would post (closed day → reversal).
pub async fn void_preview(
    pool: &DbPool,
    payment_id: i64,
) -> Result<crate::models::PaymentVoidPreview, ApiError> {
    PaymentRepository::void_preview(pool, payment_id).await
}

pub async fn delete_payment(
    pool: &DbPool,
    user_id: i64,
    payment_id: i64,
    reason: Option<&str>,
) -> Result<serde_json::Value, ApiError> {
    let reason = required_staff_reason(reason, "A void reason")?;
    let booking_id = PaymentRepository::payment_booking_id(pool, payment_id).await?;
    let can_unforfeit =
        crate::core::auth::AuthService::check_permission(pool, user_id, "payments:manage")
            .await
            .unwrap_or(false);

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let group_id = lock_group_of_booking_tx(&mut tx, booking_id).await?;
    PaymentRepository::lock_booking_for_payment_tx(&mut tx, booking_id).await?;
    let (voided, reversal_date) = PaymentRepository::void_payment_tx(
        &mut tx,
        booking_id,
        payment_id,
        user_id,
        can_unforfeit,
        &reason,
    )
    .await?;
    recompute_payment_status_tx(&mut tx, booking_id).await?;
    PaymentRepository::refresh_booking_invoice_settlement_tx(&mut tx, booking_id).await?;
    crate::modules::loyalty::service::reverse_payment_points_tx(
        &mut tx,
        payment_id,
        Some(user_id),
        &reason,
    )
    .await?;
    if let Some(group_id) = group_id {
        crate::modules::booking_groups::repository::BookingGroupRepository::refresh_totals_tx(
            &mut tx, group_id,
        )
        .await?;
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "payment_voided",
            resource_type: "payment",
            resource_id: Some(payment_id),
            details: Some(serde_json::json!({
                "booking_id": booking_id,
                "reason": reason,
                "void_reversal_date": reversal_date,
                "voided_payment": {
                    "amount": voided.total_amount,
                    "payment_method": voided.payment_method,
                    "payment_type": voided.payment_type,
                    "status": voided.payment_status,
                    "transaction_reference": voided.transaction_reference,
                    "notes": voided.notes,
                    "payment_date": voided.payment_date,
                },
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Ok(serde_json::json!({
        "success": true,
        "message": "Payment voided",
        "deleted_id": payment_id,
        "voided_id": payment_id,
        "void_reversal_date": reversal_date,
    }))
}

/// Ensure a checkout invoice row exists for a booking, transaction-scoped.
///
/// Idempotent: returns the existing invoice number if one is already linked
/// (via the `invoices` table or a prior `customer_ledgers` posting), otherwise
/// allocates the next number and inserts the invoice row. Every read and the
/// insert run on the caller's transaction so the checkout invoice commits
/// atomically with the company ledger posting.
pub async fn ensure_invoice_for_booking(
    pool: &DbPool,
    booking_id: i64,
    user_id: i64,
) -> Result<String, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let result = ensure_invoice_for_booking_tx(&mut tx, booking_id, user_id).await;
    if result.is_ok() {
        tx.commit().await.map_err(ApiError::from)?;
    }
    result
}

pub async fn ensure_invoice_for_booking_tx(
    tx: &mut crate::core::db::DbTransaction<'_>,
    booking_id: i64,
    user_id: i64,
) -> Result<String, ApiError> {
    let booking_exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM bookings WHERE id = $1 FOR UPDATE")
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
    if booking_exists.is_none() {
        return Err(ApiError::NotFound("Booking not found".to_string()));
    }

    if let Some(invoice_number) =
        PaymentRepository::existing_invoice_number(&mut **tx, booking_id).await?
    {
        return Ok(invoice_number);
    }

    let invoice_number =
        match PaymentRepository::ledger_invoice_number(&mut **tx, booking_id).await? {
            Some(number) => number,
            None => crate::services::invoice_numbers::next_invoice_number_tx(tx).await?,
        };

    PaymentRepository::insert_checkout_invoice(&mut **tx, booking_id, user_id, &invoice_number)
        .await?;

    Ok(invoice_number)
}

const CHECKOUT_RECEIPT_KEY_PREFIX: &str = "checkout-receipt:";

/// Idempotency key of a checkout-receipt delivery; the invoice number makes
/// retries and night-audit auto-checkouts unable to double-send.
pub fn checkout_receipt_idempotency_key(invoice_number: &str) -> String {
    format!("{CHECKOUT_RECEIPT_KEY_PREFIX}{invoice_number}")
}

/// The invoice number back out of a checkout-receipt delivery's key.
pub fn invoice_from_checkout_receipt_key(key: &str) -> Option<&str> {
    key.strip_prefix(CHECKOUT_RECEIPT_KEY_PREFIX)
        .filter(|invoice| !invoice.is_empty())
}

#[derive(sqlx::FromRow)]
struct ReceiptSource {
    guest_id: i64,
    guest_name: String,
    guest_email: Option<String>,
    company_id: Option<i64>,
    booking_number: Option<String>,
    check_in_date: chrono::NaiveDate,
    check_out_date: chrono::NaiveDate,
    total_amount: rust_decimal::Decimal,
    tourism_tax_amount: rust_decimal::Decimal,
    extra_bed_charge: rust_decimal::Decimal,
    room_number: Option<String>,
    room_type: Option<String>,
    guest_locale: Option<String>,
}

/// Everything the checkout receipt prints, loaded once so the email body and
/// its PDF copy cannot disagree.
struct CheckoutReceipt {
    source: ReceiptSource,
    paid: rust_decimal::Decimal,
    balance: rust_decimal::Decimal,
    nights: i64,
    locale: i18n::Locale,
}

impl CheckoutReceipt {
    fn booking_number(&self) -> &str {
        self.source.booking_number.as_deref().unwrap_or("")
    }

    fn stay(&self) -> String {
        let locale = self.locale;
        locale.format(
            "email.stay.range",
            &[
                ("from", &locale.format_date(self.source.check_in_date)),
                ("to", &locale.format_date(self.source.check_out_date)),
                ("nights", &self.nights.to_string()),
            ],
        )
    }

    /// Room charges plus the desk charges (tourism tax, extra bed) that are
    /// collected at the front desk on arrival. Payments received includes
    /// those desk collections, so the total must too or the receipt reads as
    /// an overpayment.
    fn billable_total(&self) -> rust_decimal::Decimal {
        self.source.total_amount + self.source.tourism_tax_amount + self.source.extra_bed_charge
    }

    fn total_label(&self) -> String {
        format!("{:.2}", self.billable_total())
    }

    fn paid_label(&self) -> String {
        format!("{:.2}", self.paid)
    }

    fn balance_label(&self) -> String {
        format!("{:.2}", self.balance)
    }

    /// The label/value rows shared by the email's details table and the PDF.
    fn detail_rows(&self, invoice_number: &str) -> Vec<(&'static str, String)> {
        let locale = self.locale;
        let room = format!(
            "{} ({})",
            self.source.room_number.as_deref().unwrap_or("-"),
            self.source.room_type.as_deref().unwrap_or("-"),
        );
        let mut rows = vec![
            (
                locale.message("email.labels.booking"),
                self.booking_number().to_string(),
            ),
            (
                locale.message("email.labels.invoice"),
                invoice_number.to_string(),
            ),
            (locale.message("email.labels.room"), room),
            (locale.message("email.labels.stay"), self.stay()),
        ];
        // Itemise only when a desk charge exists; otherwise the room charges
        // line would just repeat the total.
        let desk_charges = [
            ("email.labels.tourismTax", self.source.tourism_tax_amount),
            ("email.labels.extraBed", self.source.extra_bed_charge),
        ];
        if desk_charges.iter().any(|(_, amount)| !amount.is_zero()) {
            rows.push((
                locale.message("email.labels.roomCharges"),
                format!("{:.2}", self.source.total_amount),
            ));
            for (key, amount) in desk_charges {
                if !amount.is_zero() {
                    rows.push((locale.message(key), format!("{amount:.2}")));
                }
            }
        }
        rows.extend([
            (
                locale.message("email.labels.totalCharged"),
                self.total_label(),
            ),
            (
                locale.message("email.labels.paymentsReceived"),
                self.paid_label(),
            ),
            (locale.message("email.labels.balance"), self.balance_label()),
        ]);
        rows
    }
}

async fn load_checkout_receipt(
    pool: &DbPool,
    booking_id: i64,
) -> Result<CheckoutReceipt, ApiError> {
    let source = sqlx::query_as::<_, ReceiptSource>(
        r#"
        SELECT g.id AS guest_id,
               g.nick_name AS guest_name,
               g.email AS guest_email,
               b.company_id,
               b.booking_number,
               b.check_in_date,
               b.check_out_date,
               b.total_amount,
               COALESCE(b.tourism_tax_amount, 0) AS tourism_tax_amount,
               COALESCE(b.extra_bed_charge, 0) AS extra_bed_charge,
               r.room_number,
               rt.name AS room_type,
               g.language_preference AS guest_locale
        FROM bookings b
        JOIN guests g ON g.id = b.guest_id
        LEFT JOIN rooms r ON r.id = b.room_id
        LEFT JOIN room_types rt ON rt.id = r.room_type_id
        WHERE b.id = $1
        "#,
    )
    .bind(booking_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;

    // Money that settles the booking's charges — held deposits are collateral
    // and forfeited deposits are income, so neither reduces the balance the
    // receipt still shows as outstanding.
    let paid = sqlx::query_scalar::<_, rust_decimal::Decimal>(
        r#"
        SELECT GREATEST(
            COALESCE(SUM(amount - COALESCE(refund_amount, 0)) FILTER (
                WHERE status = 'completed'
                  AND COALESCE(payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
            ), 0)
            - GREATEST(
                COALESCE(SUM(amount) FILTER (
                    WHERE status <> 'void'
                      AND COALESCE(payment_type, 'booking') = 'refund'
                      AND COALESCE(notes, '') LIKE 'Room charge refunded%'
                ), 0)
                - COALESCE(SUM(GREATEST(amount - COALESCE(refund_amount, 0), 0)) FILTER (
                    WHERE status = 'refunded'
                      AND COALESCE(payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                ), 0),
                0
            ),
            0
        )
        FROM payments
        WHERE booking_id = $1
        "#,
    )
    .bind(booking_id)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    let nights = (source.check_out_date - source.check_in_date)
        .num_days()
        .max(0);
    let locale = i18n::mail_locale(pool, source.guest_locale.as_deref()).await;

    let mut receipt = CheckoutReceipt {
        source,
        paid,
        balance: rust_decimal::Decimal::ZERO,
        nights,
        locale,
    };
    receipt.balance = (receipt.billable_total() - paid).max(rust_decimal::Decimal::ZERO);
    Ok(receipt)
}

/// Render the PDF copy of a checkout receipt for its invoice number, as
/// `(filename, bytes)`. `Ok(None)` when no invoice carries that number.
///
/// Called by the email worker at send time (the delivery row stores only the
/// rendered body), so a retried delivery prints the booking as it stands
/// when the retry runs.
pub async fn checkout_receipt_pdf(
    pool: &DbPool,
    invoice_number: &str,
) -> Result<Option<(String, Vec<u8>)>, ApiError> {
    let booking_id = sqlx::query_scalar::<_, i64>(
        "SELECT booking_id FROM invoices WHERE invoice_number = $1 AND booking_id IS NOT NULL",
    )
    .bind(invoice_number)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;
    let Some(booking_id) = booking_id else {
        return Ok(None);
    };
    let receipt = load_checkout_receipt(pool, booking_id).await?;
    let document = super::receipt_pdf::ReceiptPdf {
        hotel: email_layout::hotel_display_name(),
        heading: receipt.locale.message("email.receipt.heading").to_string(),
        guest_name: receipt.source.guest_name.clone(),
        rows: receipt
            .detail_rows(invoice_number)
            .into_iter()
            .map(|(label, value)| (label.to_string(), value))
            .collect(),
    };
    let bytes = tokio::task::spawn_blocking(move || super::receipt_pdf::render(&document))
        .await
        .map_err(|e| ApiError::Internal(format!("receipt PDF task failed: {e}")))?
        .map_err(ApiError::Internal)?;
    let safe_invoice: String = invoice_number
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok(Some((format!("receipt-{safe_invoice}.pdf"), bytes)))
}

/// Queue the transactional checkout-receipt email for a just-invoiced booking.
///
/// Called from the checkout transition's post-commit best-effort block
/// (`repositories/bookings/lifecycle.rs`), immediately after
/// [`ensure_invoice_for_booking`] succeeds — the invoice number is the
/// idempotency key, so retries and night-audit auto-checkouts cannot
/// double-send. Company-billed folios and guests without an email are skipped:
/// the receipt is a personal document. The worker attaches the PDF copy
/// ([`checkout_receipt_pdf`]) when it sends.
pub async fn queue_checkout_receipt_email(
    pool: &DbPool,
    booking_id: i64,
    invoice_number: &str,
) -> Result<(), ApiError> {
    let receipt = load_checkout_receipt(pool, booking_id).await?;
    let source = &receipt.source;

    let Some(recipient) = source
        .guest_email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
    else {
        return Ok(());
    };
    // Corporate stays are billed to the company; no personal receipt.
    if source.company_id.is_some() {
        return Ok(());
    }

    let locale = receipt.locale;
    let hotel = email_layout::hotel_display_name();
    let booking_number = receipt.booking_number();
    let subject = locale.format(
        "email.receipt.subject",
        &[("hotel", &hotel), ("booking", booking_number)],
    );
    let portal = email_layout::absolute_url("/portal");
    let stay = receipt.stay();
    let total = receipt.total_label();
    let paid_label = receipt.paid_label();
    let balance_label = receipt.balance_label();
    let preheader = locale.format(
        "email.receipt.preheader",
        &[("hotel", &hotel), ("booking", booking_number)],
    );
    let vars = std::collections::HashMap::from([
        ("guest_name".to_string(), source.guest_name.clone()),
        ("hotel_name".to_string(), hotel.clone()),
        ("booking_number".to_string(), booking_number.to_string()),
        ("invoice_number".to_string(), invoice_number.to_string()),
        ("stay_range".to_string(), stay.clone()),
        ("total_amount".to_string(), total.clone()),
        ("paid_total".to_string(), paid_label.clone()),
        ("balance".to_string(), balance_label.clone()),
        ("portal_url".to_string(), portal.clone()),
    ]);
    let season = email_layout::resolve_active_email_season(pool).await;
    let (subject, rendered_html, body_text) =
        crate::modules::communications::transactional_templates::resolve_override_or_default(
            pool,
            "checkout_receipt",
            locale,
            &vars,
            &preheader,
            locale.message("email.receipt.heading"),
            Some(
                crate::modules::communications::transactional_templates::OverrideCta {
                    label: locale.message("email.cta.viewBooking"),
                    url: &portal,
                },
            ),
            || {
                let rows = receipt.detail_rows(invoice_number);
                let row_refs: Vec<(&str, &str)> = rows
                    .iter()
                    .map(|(label, value)| (*label, value.as_str()))
                    .collect();
                let details = email_layout::details_table(&row_refs);
                let inner_html = format!(
                    "<p>{}</p><p>{}</p>{}<p>{}</p>",
                    locale.format(
                        "email.greeting",
                        &[("name", &html_escape(&source.guest_name))]
                    ),
                    locale.message("email.receipt.bodyHtml"),
                    details,
                    locale.message("email.receipt.portalNote"),
                );
                let inner_text = locale.format(
                    "email.receipt.bodyText",
                    &[
                        ("name", &source.guest_name),
                        ("booking", booking_number),
                        ("invoice", invoice_number),
                        ("stay", &stay),
                        ("total", &total),
                        ("paid", &paid_label),
                        ("balance", &balance_label),
                    ],
                );
                let rendered = email_layout::render_with_season(
                    GuestEmail {
                        locale,
                        preheader: &preheader,
                        heading: locale.message("email.receipt.heading"),
                        inner_html: &inner_html,
                        inner_text: &inner_text,
                        cta: Some(Cta {
                            label: locale.message("email.cta.viewBooking"),
                            url: &portal,
                        }),
                    },
                    season.as_deref(),
                );
                (subject, rendered.html, rendered.text)
            },
        )
        .await;
    let footer =
        crate::modules::communications::scheduler::unsubscribe_footer_html(source.guest_id, locale);
    let body_html_with_footer = format!("{rendered_html}{footer}");

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    CommunicationsRepository::insert_delivery_tx(
        &mut tx,
        DeliveryValues {
            campaign_id: None,
            kind: "checkout_receipt",
            guest_id: source.guest_id,
            topic: "checkout_receipt",
            recipient_email: &recipient,
            subject: &subject,
            body_html: &body_html_with_footer,
            body_text: Some(&body_text),
            voucher_id: None,
            idempotency_key: &checkout_receipt_idempotency_key(invoice_number),
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

#[cfg(test)]
mod checkout_receipt_key_tests {
    use super::{checkout_receipt_idempotency_key, invoice_from_checkout_receipt_key};

    #[test]
    fn the_invoice_round_trips_through_the_delivery_key() {
        let key = checkout_receipt_idempotency_key("INV-2026-000123");
        assert_eq!(key, "checkout-receipt:INV-2026-000123");
        assert_eq!(
            invoice_from_checkout_receipt_key(&key),
            Some("INV-2026-000123")
        );
        assert_eq!(invoice_from_checkout_receipt_key("checkout-receipt:"), None);
        assert_eq!(invoice_from_checkout_receipt_key("campaign:7:12"), None);
    }
}

#[cfg(test)]
mod checkout_receipt_rows_tests {
    use super::{CheckoutReceipt, ReceiptSource};
    use crate::core::i18n::Locale;
    use rust_decimal::Decimal;

    fn receipt(tax: i64, extra_bed: i64, paid: i64) -> CheckoutReceipt {
        let source = ReceiptSource {
            guest_id: 1,
            guest_name: "Guest".into(),
            guest_email: None,
            company_id: None,
            booking_number: Some("BK-1".into()),
            check_in_date: chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            check_out_date: chrono::NaiveDate::from_ymd_opt(2026, 11, 4).unwrap(),
            total_amount: Decimal::from(540),
            tourism_tax_amount: Decimal::from(tax),
            extra_bed_charge: Decimal::from(extra_bed),
            room_number: Some("101".into()),
            room_type: Some("Deluxe".into()),
            guest_locale: None,
        };
        let mut receipt = CheckoutReceipt {
            source,
            paid: Decimal::from(paid),
            balance: Decimal::ZERO,
            nights: 3,
            locale: Locale::parse("en").unwrap(),
        };
        receipt.balance = (receipt.billable_total() - receipt.paid).max(Decimal::ZERO);
        receipt
    }

    fn value<'a>(rows: &'a [(&'static str, String)], label: &str) -> Option<&'a str> {
        rows.iter()
            .find(|(l, _)| *l == label)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn desk_charges_are_itemised_and_counted_in_the_total() {
        // Tourism tax is collected at the desk on arrival, so it is already in
        // payments received; the total must include it to reconcile.
        let rows = receipt(30, 0, 570).detail_rows("INV-1");
        assert_eq!(value(&rows, "Room charges"), Some("540.00"));
        assert_eq!(value(&rows, "Tourism tax"), Some("30.00"));
        assert_eq!(value(&rows, "Extra bed"), None);
        assert_eq!(value(&rows, "Total charged"), Some("570.00"));
        assert_eq!(value(&rows, "Payments received"), Some("570.00"));
        assert_eq!(value(&rows, "Balance"), Some("0.00"));
    }

    #[test]
    fn no_desk_charges_keeps_the_short_form() {
        let rows = receipt(0, 0, 500).detail_rows("INV-1");
        assert_eq!(value(&rows, "Room charges"), None);
        assert_eq!(value(&rows, "Tourism tax"), None);
        assert_eq!(value(&rows, "Total charged"), Some("540.00"));
        assert_eq!(value(&rows, "Balance"), Some("40.00"));
    }
}

// ===========================================================================
// Guest-portal payments: manual bank-transfer claims + PayPal + staff review
// ===========================================================================

/// Last-resort settlement currency. Only used when a booking's `currency` column
/// is somehow absent/empty (the column is nullable; new rows default to
/// `public.hotel_currency()`). The real currency is read from
/// `booking.currency` (populated by the guest-portal `BOOKING_SELECT`).
const DEFAULT_CURRENCY: &str = crate::modules::settings::service::FALLBACK_CURRENCY;

/// The booking's real settlement currency, falling back to [`DEFAULT_CURRENCY`]
/// only when the column is NULL/empty. This threads `bookings.currency` through
/// to the PayPal order amount and the recorded payment so non-USD bookings are
/// charged and recorded in their own currency.
fn booking_currency(booking: &Booking) -> &str {
    match booking.currency.as_deref() {
        Some(c) if !c.trim().is_empty() => c,
        _ => DEFAULT_CURRENCY,
    }
}

/// Public, unauthenticated payment configuration for the guest portal payment
/// panel. The PayPal client id is public by design and only present when the
/// integration is fully configured.
pub fn guest_payment_config() -> GuestPaymentConfig {
    let cfg = crate::core::config::get();
    GuestPaymentConfig {
        paypal_enabled: super::paypal_client::is_enabled(),
        paypal_client_id: cfg.paypal.public_client_id(),
        bank_details: GuestBankDetails {
            bank_name: Some(cfg.bank_details.bank_name.clone()),
            account_name: Some(cfg.bank_details.account_name.clone()),
            account_number: Some(cfg.bank_details.account_number.clone()),
        },
    }
}

/// Guard: a guest may only initiate payment while the booking is still awaiting
/// it (`status = 'pending_payment'`). Anything else (already confirmed/checked-in,
/// cancelled, voided) is a no-op the caller should reject.
/// Booking states that may take a new guest payment.
///
/// Exported because the emailed recovery path must not offer a payment button
/// the guard below would then refuse: anything deciding whether to *invite* a
/// payment has to narrow from this list rather than keep its own copy.
pub const BOOKING_STATUSES_AWAITING_PAYMENT: [&str; 2] = ["pending", "pending_payment"];

fn ensure_booking_awaiting_payment(status: &str) -> Result<(), ApiError> {
    if BOOKING_STATUSES_AWAITING_PAYMENT.contains(&status) {
        Ok(())
    } else {
        Err(ApiError::BadRequest(
            "This booking is not awaiting payment.".to_string(),
        ))
    }
}

/// Guard: reject a new guest payment attempt when the booking already has a
/// `booking`-type payment that is pending, processing, or completed. Prevents
/// duplicate claims / orders (and the resulting double approval) for one booking.
async fn ensure_no_active_booking_payment_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<(), ApiError> {
    if let Some((payment_method, status)) =
        PaymentRepository::active_or_completed_booking_payment_tx(tx, booking_id).await?
    {
        return Err(ApiError::Conflict(active_payment_conflict_message(
            &payment_method,
            &status,
        )));
    }
    Ok(())
}

fn active_payment_conflict_message(payment_method: &str, status: &str) -> String {
    if payment_method == PaymentMethod::Paypal.to_string() && status == "pending" {
        "A PayPal payment for this booking is already pending. Please wait up to 10 minutes before trying again.".to_string()
    } else {
        "A payment for this booking is already pending or completed.".to_string()
    }
}

/// Create a manual bank-transfer payment claim (no proof required). Inserts a
/// `pending` payment for the full booking total; staff later approve/reject it.
pub async fn create_bank_transfer_claim(
    pool: &DbPool,
    booking: &Booking,
) -> Result<PaymentActionResponse, ApiError> {
    create_bank_transfer_claim_inner(pool, booking, None).await
}

/// Bank-transfer claim raised from an emailed recovery link.
///
/// Identical to the portal path in every business rule -- the booking lock,
/// the status guard and the duplicate-payment guard all still apply and remain
/// authoritative -- except that spending the capability happens inside the same
/// transaction as the insert. If the capability turns out to be already spent
/// (a second submission racing the first), the whole transaction rolls back,
/// so a capability is never marked used against a payment that did not survive
/// and the guest is never charged twice.
pub async fn create_bank_transfer_claim_for_capability(
    pool: &DbPool,
    booking: &Booking,
    capability_id: i64,
) -> Result<PaymentActionResponse, ApiError> {
    create_bank_transfer_claim_inner(pool, booking, Some(capability_id)).await
}

async fn create_bank_transfer_claim_inner(
    pool: &DbPool,
    booking: &Booking,
    capability_id: Option<i64>,
) -> Result<PaymentActionResponse, ApiError> {
    let currency = booking_currency(booking);
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    PaymentRepository::lock_booking_for_payment_tx(&mut tx, booking.id).await?;
    refuse_single_room_of_group_tx(&mut tx, booking.id).await?;
    let status = PaymentRepository::booking_status_for_payment_tx(&mut tx, booking.id).await?;
    ensure_booking_awaiting_payment(&status)?;
    ensure_no_active_booking_payment_tx(&mut tx, booking.id).await?;
    super::settlement_lock::enforce_payment(
        &mut *tx,
        booking.id,
        "booking",
        &PaymentMethod::BankTransfer.to_string(),
    )
    .await?;

    let due = match PaymentRepository::workflow_summary_row(&mut *tx, booking.id).await? {
        Some(summary) => (summary.billable_total() - summary.net_room_paid()).max(Decimal::ZERO),
        None => booking.total_amount.max(Decimal::ZERO),
    };
    if due <= Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "This booking has nothing left to pay.".to_string(),
        ));
    }

    let payment_id = PaymentRepository::insert_pending_payment_tx(
        &mut tx,
        PendingPaymentValues {
            booking_id: booking.id,
            guest_id: booking.guest_id,
            amount: due,
            currency,
            payment_method: &PaymentMethod::BankTransfer.to_string(),
            payment_gateway: None,
            gateway_order_id: None,
            description: Some("Guest-submitted bank transfer claim (pending staff review)"),
            created_by: None,
        },
    )
    .await?;

    let moved_to_confirmation =
        crate::modules::bookings::move_booking_to_pending_confirmation_tx(&mut tx, booking.id)
            .await?;
    if moved_to_confirmation {
        crate::modules::bookings::record_booking_history_tx(
            &mut tx,
            booking.id,
            Some(&booking.status),
            "pending_confirmation",
            None,
            Some("Bank transfer submitted for staff confirmation"),
            serde_json::json!({ "payment_id": payment_id }),
        )
        .await?;
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: None,
            action: "payment_pending_approval",
            resource_type: "payment",
            resource_id: Some(payment_id),
            details: Some(serde_json::json!({
                "booking_id": booking.id,
                "amount": due.to_string(),
                "method": "bank_transfer",
                "source": "guest_portal",
            })),
            ..Default::default()
        },
    )
    .await?;

    // Reception already holds payments:read. The bell lists by audience
    // permission, so this reaches the front desk without a new grant and
    // without emailing the guest. Approval still sends the confirmation mail.
    notify_bank_transfer_claim_tx(&mut tx, &booking.booking_number).await?;

    if let Some(capability_id) = capability_id {
        let spent = crate::modules::payment_retry::repository::PaymentRetryRepository::consume_tx(
            &mut tx,
            capability_id,
            payment_id,
        )
        .await?;
        if !spent {
            // Another submission won the race, or the link expired between the
            // lookup and here. Dropping the transaction unwinds the payment.
            return Err(ApiError::Conflict(
                "This payment link has already been used.".to_string(),
            ));
        }
    }

    tx.commit().await.map_err(ApiError::from)?;
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "payments");

    Ok(PaymentActionResponse {
        payment_id,
        status: "pending".to_string(),
        booking_status: Some("pending_confirmation".to_string()),
    })
}

/// Staff-bell row for a guest bank-transfer claim. Addressed to
/// `payments:read`, which reception already holds. `:manage` holders see it
/// too, via the notification audience rule.
async fn notify_bank_transfer_claim_tx(
    tx: &mut crate::core::db::DbTransaction<'_>,
    booking_number: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO staff_notifications (audience_permission, kind, subject, title, body)
         VALUES ('payments:read', 'bank_transfer_pending', $1, 'Payment pending approval', $2)",
    )
    .bind(booking_number)
    .bind(format!(
        "A guest submitted a bank transfer for booking {booking_number}. It is waiting for approval."
    ))
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    Ok(())
}

/// Create a PayPal order for a booking and return the order id + our internal
/// payment id. Inserts a `pending` PayPal payment first (so the id can be
/// embedded in PayPal's `custom_id`), then records the returned order id.
pub async fn create_paypal_order(
    pool: &DbPool,
    booking: &Booking,
) -> Result<PaypalCreateOrderResponse, ApiError> {
    create_paypal_order_inner(pool, booking, None).await
}

/// PayPal order raised from an emailed recovery link.
///
/// Same business rules as the portal path; the capability is spent inside the
/// same transaction as the pending payment. PayPal is contacted only after that
/// transaction commits (it needs the payment id in `custom_id`), so if PayPal
/// then refuses, the released payment is accompanied by a restored capability --
/// otherwise the guest would be left holding a spent link that bought nothing.
pub async fn create_paypal_order_for_capability(
    pool: &DbPool,
    booking: &Booking,
    capability_id: i64,
) -> Result<PaypalCreateOrderResponse, ApiError> {
    create_paypal_order_inner(pool, booking, Some(capability_id)).await
}

async fn create_paypal_order_inner(
    pool: &DbPool,
    booking: &Booking,
    capability_id: Option<i64>,
) -> Result<PaypalCreateOrderResponse, ApiError> {
    let currency = booking_currency(booking);
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    PaymentRepository::lock_booking_for_payment_tx(&mut tx, booking.id).await?;
    refuse_single_room_of_group_tx(&mut tx, booking.id).await?;
    let status = PaymentRepository::booking_status_for_payment_tx(&mut tx, booking.id).await?;
    ensure_booking_awaiting_payment(&status)?;
    ensure_no_active_booking_payment_tx(&mut tx, booking.id).await?;
    super::settlement_lock::enforce_payment(
        &mut *tx,
        booking.id,
        "booking",
        &PaymentMethod::Paypal.to_string(),
    )
    .await?;

    let due = match PaymentRepository::workflow_summary_row(&mut *tx, booking.id).await? {
        Some(summary) => (summary.billable_total() - summary.net_room_paid()).max(Decimal::ZERO),
        None => booking.total_amount.max(Decimal::ZERO),
    };
    if due <= Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "This booking has nothing left to pay.".to_string(),
        ));
    }

    let payment_id = PaymentRepository::insert_pending_payment_tx(
        &mut tx,
        PendingPaymentValues {
            booking_id: booking.id,
            guest_id: booking.guest_id,
            amount: due,
            currency,
            payment_method: &PaymentMethod::Paypal.to_string(),
            payment_gateway: Some("paypal"),
            gateway_order_id: None,
            description: Some("PayPal order (awaiting capture)"),
            created_by: None,
        },
    )
    .await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: None,
            action: "payment_created",
            resource_type: "payment",
            resource_id: Some(payment_id),
            details: Some(serde_json::json!({
                "booking_id": booking.id,
                "amount": due.to_string(),
                "method": "paypal",
                "source": "guest_portal",
            })),
            ..Default::default()
        },
    )
    .await?;

    if let Some(capability_id) = capability_id {
        let spent = crate::modules::payment_retry::repository::PaymentRetryRepository::consume_tx(
            &mut tx,
            capability_id,
            payment_id,
        )
        .await?;
        if !spent {
            return Err(ApiError::Conflict(
                "This payment link has already been used.".to_string(),
            ));
        }
    }

    tx.commit().await.map_err(ApiError::from)?;

    let custom_id = format!("{}:{}", booking.id, payment_id);
    // The database record must be committed before PayPal can receive its id in
    // `custom_id`. If PayPal cannot create the external order, immediately move
    // that local record to a terminal state so it cannot block the guest from
    // trying again.
    let order_id = match super::paypal_client::create_order(due, currency, &custom_id).await {
        Ok(order_id) => order_id,
        Err(error) => {
            release_failed_paypal_payment(
                pool,
                payment_id,
                "PayPal could not create an order. No payment was captured.",
            )
            .await?;
            if let Some(capability_id) = capability_id {
                // Best effort: the guest already has an error, and failing here
                // too would replace it with a less useful one.
                if let Err(restore_error) =
                    crate::modules::payment_retry::repository::PaymentRetryRepository::restore(
                        pool,
                        capability_id,
                        payment_id,
                    )
                    .await
                {
                    log::error!(
                        "Failed to restore payment retry capability {capability_id} after a PayPal order failure: {restore_error}"
                    );
                }
            }
            return Err(error);
        }
    };

    PaymentRepository::set_payment_gateway_order(pool, payment_id, &order_id).await?;

    Ok(PaypalCreateOrderResponse {
        order_id,
        payment_id,
    })
}

/// Capture a PayPal order and, on `COMPLETED`, complete the payment and confirm
/// the booking atomically. `payment_id` must belong to `booking`.
pub async fn capture_paypal_payment(
    pool: &DbPool,
    booking: &Booking,
    order_id: &str,
    payment_id: i64,
) -> Result<PaymentActionResponse, ApiError> {
    // Validate the payment belongs to this booking before touching PayPal.
    let review = PaymentRepository::get_payment_for_review(pool, payment_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if review.booking_id != booking.id {
        return Err(ApiError::Forbidden(
            "Payment does not belong to this booking.".to_string(),
        ));
    }

    // Capturing an already-completed PayPal order is a normal retry scenario
    // (for example when the browser lost the first response). Return the same
    // successful result rather than attempting a second settlement.
    if review.status == "completed" {
        return Ok(PaymentActionResponse {
            payment_id,
            status: "completed".to_string(),
            booking_status: Some("confirmed".to_string()),
        });
    }
    if review.status != "pending" && review.status != "processing" {
        return Err(ApiError::BadRequest(
            "This PayPal payment is no longer available for capture.".to_string(),
        ));
    }

    if order_id.is_empty()
        || order_id.len() > 64
        || !order_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(ApiError::BadRequest("Invalid PayPal order id.".to_string()));
    }
    let stored_order_id = PaymentRepository::find_gateway_order_id(pool, payment_id).await?;
    if stored_order_id.as_deref() != Some(order_id) {
        return Err(ApiError::BadRequest(
            "PayPal order does not match this payment attempt.".to_string(),
        ));
    }

    let mut proc_tx = pool.begin().await.map_err(ApiError::from)?;
    PaymentRepository::lock_booking_for_payment_tx(&mut proc_tx, booking.id).await?;
    let live_booking_status =
        PaymentRepository::booking_status_for_payment_tx(&mut proc_tx, booking.id).await?;
    if matches!(
        live_booking_status.as_str(),
        "voided" | "comp_void" | "no_show"
    ) {
        return Err(ApiError::Conflict(format!(
            "Booking is no longer payable (status: '{live_booking_status}')."
        )));
    }
    let live_payment_status =
        PaymentRepository::lock_payment_status_tx(&mut proc_tx, payment_id, booking.id)
            .await?
            .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if live_payment_status == "completed" {
        proc_tx.commit().await.map_err(ApiError::from)?;
        return Ok(PaymentActionResponse {
            payment_id,
            status: "completed".to_string(),
            booking_status: Some("confirmed".to_string()),
        });
    }
    if live_payment_status == "pending" {
        sqlx::query(
            "UPDATE payments SET status = 'processing', processed_at = CURRENT_TIMESTAMP \
             WHERE id = $1 AND status = 'pending'",
        )
        .bind(payment_id)
        .execute(&mut *proc_tx)
        .await
        .map_err(ApiError::from)?;
    } else if live_payment_status == "processing" {
        let claimed = sqlx::query(
            "UPDATE payments SET processed_at = CURRENT_TIMESTAMP \
             WHERE id = $1 AND status = 'processing' \
               AND (processed_at IS NULL OR processed_at < CURRENT_TIMESTAMP - INTERVAL '60 seconds')",
        )
        .bind(payment_id)
        .execute(&mut *proc_tx)
        .await
        .map_err(ApiError::from)?
        .rows_affected();
        if claimed == 0 {
            return Err(ApiError::Conflict(
                "Payment capture is already in progress. Please wait a moment and check status."
                    .to_string(),
            ));
        }
    } else {
        return Err(ApiError::BadRequest(
            "This PayPal payment is no longer available for capture.".to_string(),
        ));
    }
    proc_tx.commit().await.map_err(ApiError::from)?;

    let outcome = super::paypal_client::capture_order(order_id).await?;
    if outcome.status == "PENDING" {
        AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: None,
                action: "paypal_capture_pending",
                resource_type: "payment",
                resource_id: Some(payment_id),
                details: Some(serde_json::json!({
                    "booking_id": booking.id,
                    "order_id": order_id,
                    "status": outcome.status,
                })),
                ..Default::default()
            },
        )
        .await?;
        return Ok(PaymentActionResponse {
            payment_id,
            status: "processing".to_string(),
            booking_status: None,
        });
    }
    if outcome.status != "COMPLETED" {
        release_failed_paypal_payment(
            pool,
            payment_id,
            &format!(
                "PayPal returned {} before completing the payment.",
                outcome.status
            ),
        )
        .await?;
        return Err(ApiError::BadRequest(format!(
            "PayPal payment was not completed (status: {}).",
            outcome.status
        )));
    }

    // custom_id is MANDATORY: PayPal must echo back exactly the
    // "<booking_id>:<payment_id>" we set on the order. A missing or mismatched
    // value means this capture cannot be trusted to settle this payment.
    let expected_custom_id = format!("{}:{}", booking.id, payment_id);
    match outcome.custom_id.as_deref() {
        Some(custom_id) if custom_id == expected_custom_id => {}
        other => {
            log::error!(
                "PayPal capture custom_id mismatch: expected {expected_custom_id}, got {other:?}"
            );
            // Funds are already captured at PayPal: never release/reopen the
            // payment row. Flag for staff reconciliation instead.
            AuditLog::log_event(
                pool,
                AuditEvent {
                    user_id: None,
                    action: "paypal_capture_conflict",
                    resource_type: "booking",
                    resource_id: Some(booking.id),
                    details: Some(serde_json::json!({
                        "source": "paypal_capture",
                        "payment_id": payment_id,
                        "order_id": order_id,
                        "expected_custom_id": expected_custom_id,
                        "actual_custom_id": other,
                        "reason": "custom_id_mismatch",
                    })),
                    ..Default::default()
                },
            )
            .await?;
            return Err(ApiError::Conflict(
                "The captured PayPal payment reference does not match this booking. It has been flagged for hotel staff to review — please do not pay again.".to_string(),
            ));
        }
    }

    // Verify the money that actually moved against the payment row's stored
    // amount — the amount the PayPal order was created for — not the booking
    // total, which staff may have edited while the order was outstanding.
    // Currency still comes from the booking (payments do not store one).
    if let Err(reason) =
        verify_captured_against_stored(&outcome, &review.amount, booking_currency(booking))
    {
        log::error!("PayPal capture amount/currency mismatch for payment {payment_id}: {reason}");
        // The capture already settled at PayPal — do NOT mark the payment
        // failed: a failed row reopens payment creation and would invite a
        // second charge. Leave it pending and flag it for staff, exactly like
        // the webhook path does on the same disagreement.
        AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: None,
                action: "paypal_capture_conflict",
                resource_type: "payment",
                resource_id: Some(payment_id),
                details: Some(serde_json::json!({
                    "source": "paypal_capture",
                    "order_id": order_id,
                    "booking_id": booking.id,
                    "reason": reason,
                })),
                ..Default::default()
            },
        )
        .await?;
        return Err(ApiError::Conflict(
            "The captured PayPal payment does not match this booking's payment record. It has been flagged for hotel staff to review — please do not pay again.".to_string(),
        ));
    }

    match complete_and_confirm(pool, payment_id, booking.id, None, "payment_captured").await {
        Err(ApiError::BadRequest(reason)) => {
            // The webhook reconciliation path can complete this payment between
            // our capture call and this transaction. Losing that race is
            // success, not an error, from the guest's point of view.
            let now = PaymentRepository::get_payment_for_review(pool, payment_id).await?;
            if now.as_ref().is_some_and(|p| p.status == "completed") {
                Ok(PaymentActionResponse {
                    payment_id,
                    status: "completed".to_string(),
                    booking_status: Some("confirmed".to_string()),
                })
            } else {
                flag_paypal_capture_conflict(
                    pool,
                    "payment",
                    payment_id,
                    booking.id,
                    Some(order_id),
                    None,
                    &reason,
                )
                .await?;
                Err(ApiError::Conflict(
                    "Your PayPal payment was captured, but booking confirmation hit a state conflict. Our staff has been alerted — please do not pay again.".to_string(),
                ))
            }
        }
        Err(ApiError::Conflict(reason)) => {
            flag_paypal_capture_conflict(
                pool,
                "payment",
                payment_id,
                booking.id,
                Some(order_id),
                None,
                &reason,
            )
            .await?;
            Err(ApiError::Conflict(
                "Your PayPal payment was captured, but booking confirmation hit a state conflict. Our staff has been alerted — please do not pay again.".to_string(),
            ))
        }
        other => other,
    }
}

async fn flag_paypal_capture_conflict(
    pool: &DbPool,
    resource_type: &str,
    resource_id: i64,
    booking_id: i64,
    order_id: Option<&str>,
    group_payment_ref: Option<&str>,
    reason: &str,
) -> Result<(), ApiError> {
    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "paypal_capture_conflict",
            resource_type,
            resource_id: Some(resource_id),
            details: Some(serde_json::json!({
                "source": "paypal_capture",
                "booking_id": booking_id,
                "order_id": order_id,
                "group_payment_ref": group_payment_ref,
                "reason": reason,
            })),
            ..Default::default()
        },
    )
    .await?;
    let subject = booking_id.to_string();
    crate::modules::system::notifications::notify_staff(
        pool,
        crate::modules::system::notifications::StaffNotificationDraft {
            audience_permission: "payments:read",
            kind: "paypal_capture_conflict",
            subject: Some(&subject),
            title: "PayPal capture conflict requires review",
            body: Some(reason),
        },
    )
    .await;
    crate::core::alerting::emit_alert(
        crate::core::alerting::AlertSeverity::Critical,
        "paypal_capture_conflict",
        &format!("PayPal capture conflict on {resource_type} #{resource_id}"),
        reason,
        &format!(
            "paypal_capture_conflict:{resource_type}:{resource_id}:{}",
            order_id.unwrap_or("none")
        ),
    );
    Ok(())
}

/// Release a PayPal attempt that definitively did not complete. This is kept
/// separate from network/transport failures: when the outcome is unknown we
/// retain the pending row, because marking it failed could invite a duplicate
/// charge. A concrete non-COMPLETED response, malformed matching data, or a
/// failed order creation can safely become retryable. Returns whether the
/// payment actually transitioned to `failed` (false when a concurrent update
/// already moved it out of pending/processing).
async fn release_failed_paypal_payment(
    pool: &DbPool,
    payment_id: i64,
    reason: &str,
) -> Result<bool, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let updated = PaymentRepository::mark_payment_failed_tx(&mut tx, payment_id, reason).await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(updated.is_some())
}

/// Compare a PayPal capture's echoed amount/currency against what we expect for
/// the booking. Uses a numeric (`Decimal`) comparison so legitimate string
/// formatting differences (`"100"` vs `"100.00"`) do not trip the check.
/// Returns `Err(reason)` describing the mismatch.
fn verify_captured_amount(
    outcome: &super::paypal_client::PaypalCaptureOutcome,
    expected_amount: Decimal,
    expected_currency: &str,
) -> Result<(), String> {
    let captured_amount = outcome
        .captured_amount
        .as_deref()
        .ok_or_else(|| "PayPal capture response did not include an amount.".to_string())?;
    let captured_currency = outcome
        .captured_currency
        .as_deref()
        .ok_or_else(|| "PayPal capture response did not include a currency.".to_string())?;

    let parsed = Decimal::from_str_exact(captured_amount.trim())
        .map_err(|_| format!("Unparseable captured amount '{captured_amount}'."))?;
    if parsed != expected_amount {
        return Err(format!(
            "Captured amount {parsed} does not match expected {expected_amount}."
        ));
    }
    if !captured_currency.eq_ignore_ascii_case(expected_currency) {
        return Err(format!(
            "Captured currency {captured_currency} does not match expected {expected_currency}."
        ));
    }
    Ok(())
}

/// Verify a capture against the payment row's stored text amount. The stored
/// amount is authoritative for PayPal captures: it is what the order was
/// created for, immune to booking edits made while the order was outstanding.
fn verify_captured_against_stored(
    outcome: &super::paypal_client::PaypalCaptureOutcome,
    stored_amount: &str,
    expected_currency: &str,
) -> Result<(), String> {
    let expected = Decimal::from_str_exact(stored_amount.trim())
        .map_err(|_| "Stored payment amount is unparseable.".to_string())?;
    verify_captured_amount(outcome, expected, expected_currency)
}

/// The webhook event types this system acts on. Everything else is
/// acknowledged and audit-logged by the handler without reaching here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaypalWebhookKind {
    CaptureCompleted,
    CaptureDenied,
}

impl PaypalWebhookKind {
    fn event_type(self) -> &'static str {
        match self {
            Self::CaptureCompleted => "PAYMENT.CAPTURE.COMPLETED",
            Self::CaptureDenied => "PAYMENT.CAPTURE.DENIED",
        }
    }
}

/// A signature-verified PayPal webhook event reduced to the fields this system
/// acts on. `booking_id`/`payment_id` come from the order's `custom_id`
/// (`"<booking_id>:<payment_id>"`) that `create_paypal_order` set.
pub struct PaypalWebhookEvent {
    pub kind: PaypalWebhookKind,
    pub event_id: String,
    pub capture_id: Option<String>,
    pub booking_id: i64,
    pub payment_id: i64,
    pub captured_amount: Option<String>,
    pub captured_currency: Option<String>,
    pub client_ip: Option<String>,
}

/// Outcome of applying a verified PayPal webhook event to local records. Every
/// variant answers HTTP 200 to PayPal — redelivery cannot fix any of the
/// non-`Applied` cases, and the audit trail is the operator-facing flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaypalWebhookApplyOutcome {
    /// The event changed local state (payment completed or marked failed).
    Applied,
    /// Local state already reflected the event (duplicate delivery, or the
    /// synchronous capture path won the race).
    AlreadyApplied,
    /// The event references a payment this system cannot act on; the reason
    /// is in the audit log.
    Ignored,
    /// The event disagrees with local money state in a way that needs staff
    /// review; the reason is in the audit log. Money state is deliberately
    /// left untouched — never guess on a disagreement about funds.
    ConflictFlagged,
}

impl PaypalWebhookApplyOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::AlreadyApplied => "already_applied",
            Self::Ignored => "ignored",
            Self::ConflictFlagged => "conflict_flagged",
        }
    }
}

/// Apply a signature-verified PayPal webhook event to local payment state.
///
/// This is the asynchronous counterpart to `capture_paypal_payment`: it closes
/// the gap where PayPal finished a capture but the synchronous response never
/// reached us (crash, timeout), leaving money moved with the local payment
/// still `pending`. All transitions are idempotent, and any disagreement with
/// local money state is audited and left for staff instead of guessed at.
pub async fn apply_paypal_webhook_event(
    pool: &DbPool,
    event: &PaypalWebhookEvent,
) -> Result<PaypalWebhookApplyOutcome, ApiError> {
    let Some(review) = PaymentRepository::get_payment_for_review(pool, event.payment_id).await?
    else {
        audit_paypal_webhook(
            pool,
            event,
            "paypal_webhook_ignored",
            "No payment with this id exists.",
        )
        .await?;
        return Ok(PaypalWebhookApplyOutcome::Ignored);
    };
    if review.booking_id != event.booking_id {
        log::warn!(
            "PayPal webhook {}: custom_id names booking {} but payment {} belongs to booking {}",
            event.event_id,
            event.booking_id,
            event.payment_id,
            review.booking_id
        );
        audit_paypal_webhook(
            pool,
            event,
            "paypal_webhook_ignored",
            "custom_id booking does not match the payment's booking.",
        )
        .await?;
        return Ok(PaypalWebhookApplyOutcome::Ignored);
    }
    if review.payment_method != PaymentMethod::Paypal.to_string() {
        audit_paypal_webhook(
            pool,
            event,
            "paypal_webhook_ignored",
            "Payment is not a PayPal payment.",
        )
        .await?;
        return Ok(PaypalWebhookApplyOutcome::Ignored);
    }

    // A group attempt: custom_id names the lead row, but the capture settles
    // every room linked by its group_payment_ref.
    let group_ref = group_payment_ref(pool, event.payment_id).await?;
    match (event.kind, group_ref) {
        (PaypalWebhookKind::CaptureCompleted, Some(reference)) => {
            apply_webhook_group_capture_completed(pool, event, &reference).await
        }
        (PaypalWebhookKind::CaptureDenied, Some(reference))
            if matches!(review.status.as_str(), "pending" | "processing") =>
        {
            for (id, _, status, _) in group_paypal_rows(pool, &reference).await? {
                if status == "pending" || status == "processing" {
                    release_failed_paypal_payment(pool, id, "PayPal denied the capture.").await?;
                }
            }
            audit_paypal_webhook(
                pool,
                event,
                "paypal_webhook_applied",
                "Group capture denied; every room's payment marked failed.",
            )
            .await?;
            Ok(PaypalWebhookApplyOutcome::Applied)
        }
        (PaypalWebhookKind::CaptureCompleted, None) => {
            apply_webhook_capture_completed(pool, event, &review).await
        }
        (PaypalWebhookKind::CaptureDenied, _) => {
            apply_webhook_capture_denied(pool, event, &review).await
        }
    }
}

/// `PAYMENT.CAPTURE.COMPLETED`: the money already moved at PayPal. Make the
/// local records reflect that via the same completion path the synchronous
/// capture uses, after re-verifying the amount against the booking.
async fn apply_webhook_capture_completed(
    pool: &DbPool,
    event: &PaypalWebhookEvent,
    review: &PendingPaymentEntry,
) -> Result<PaypalWebhookApplyOutcome, ApiError> {
    if review.status == "completed" {
        audit_paypal_webhook(
            pool,
            event,
            "paypal_webhook_duplicate",
            "Payment already completed.",
        )
        .await?;
        return Ok(PaypalWebhookApplyOutcome::AlreadyApplied);
    }
    if review.status != "pending" && review.status != "processing" {
        // Money moved at PayPal but the local row is terminal (for example
        // marked failed after a non-COMPLETED synchronous response). Staff
        // must reconcile; silently un-failing a payment is not this system's
        // call to make.
        return flag_paypal_webhook_conflict(
            pool,
            event,
            &format!(
                "Capture completed at PayPal but the local payment is '{}'.",
                review.status
            ),
        )
        .await;
    }

    // Verify against the payment row's own amount — the amount the PayPal
    // order was created for — not the booking total, which staff may have
    // edited while the order was outstanding. Currency still comes from the
    // booking (payments do not store one).
    let Ok(expected_amount) = Decimal::from_str_exact(review.amount.trim()) else {
        return flag_paypal_webhook_conflict(pool, event, "Stored payment amount is unparseable.")
            .await;
    };
    let booking = GuestPortalRepository::find_booking_by_id(pool, event.booking_id).await?;
    let echoed = super::paypal_client::PaypalCaptureOutcome {
        status: "COMPLETED".to_string(),
        // verify_captured_amount ignores custom_id; the ids were already
        // derived from it upstream.
        custom_id: None,
        captured_amount: event.captured_amount.clone(),
        captured_currency: event.captured_currency.clone(),
    };
    if let Err(reason) =
        verify_captured_amount(&echoed, expected_amount, booking_currency(&booking))
    {
        log::error!(
            "PayPal webhook {} amount mismatch for payment {}: {reason}",
            event.event_id,
            event.payment_id
        );
        // Unlike the synchronous path, the capture has already settled — do
        // NOT mark the payment failed; flag it for staff instead.
        return flag_paypal_webhook_conflict(pool, event, &reason).await;
    }

    match complete_and_confirm(
        pool,
        event.payment_id,
        event.booking_id,
        None,
        "payment_captured",
    )
    .await
    {
        Ok(_) => {
            audit_paypal_webhook(
                pool,
                event,
                "paypal_webhook_applied",
                "Capture completed; payment completed and booking confirmed.",
            )
            .await?;
            Ok(PaypalWebhookApplyOutcome::Applied)
        }
        Err(ApiError::BadRequest(_)) => {
            // The completion CAS lost a race between our status read and the
            // transaction. Re-read to tell "sync path won" from a real conflict.
            let now = PaymentRepository::get_payment_for_review(pool, event.payment_id).await?;
            if now.as_ref().is_some_and(|p| p.status == "completed") {
                audit_paypal_webhook(
                    pool,
                    event,
                    "paypal_webhook_duplicate",
                    "Payment was completed concurrently.",
                )
                .await?;
                Ok(PaypalWebhookApplyOutcome::AlreadyApplied)
            } else {
                flag_paypal_webhook_conflict(
                    pool,
                    event,
                    "Payment left pending concurrently with a completed capture.",
                )
                .await
            }
        }
        Err(ApiError::Conflict(_)) => {
            // A different completed payment already covers this booking, yet
            // PayPal verified a second settled capture: possible double charge.
            flag_paypal_webhook_conflict(
                pool,
                event,
                "Booking already has a different completed payment; possible double capture.",
            )
            .await
        }
        Err(error) => Err(error),
    }
}

/// `PAYMENT.CAPTURE.DENIED`: PayPal definitively refused the capture, so a
/// still-open local payment can safely become retryable (`failed`), exactly
/// like the synchronous path's handling of a non-COMPLETED response.
async fn apply_webhook_capture_denied(
    pool: &DbPool,
    event: &PaypalWebhookEvent,
    review: &PendingPaymentEntry,
) -> Result<PaypalWebhookApplyOutcome, ApiError> {
    match review.status.as_str() {
        "pending" | "processing" => {
            if release_failed_paypal_payment(pool, event.payment_id, "PayPal denied the capture.")
                .await?
            {
                audit_paypal_webhook(
                    pool,
                    event,
                    "paypal_webhook_applied",
                    "Capture denied; payment marked failed.",
                )
                .await?;
                Ok(PaypalWebhookApplyOutcome::Applied)
            } else {
                // The payment left pending/processing between our read and the
                // update — most likely completed concurrently, which now
                // disagrees with a verified denial. Flag it, don't guess.
                flag_paypal_webhook_conflict(
                    pool,
                    event,
                    "Payment changed state concurrently; denial was not applied.",
                )
                .await
            }
        }
        "completed" => {
            flag_paypal_webhook_conflict(
                pool,
                event,
                "Capture denied at PayPal but the local payment is completed.",
            )
            .await
        }
        other => {
            audit_paypal_webhook(
                pool,
                event,
                "paypal_webhook_duplicate",
                &format!("Payment already in terminal state '{other}'."),
            )
            .await?;
            Ok(PaypalWebhookApplyOutcome::AlreadyApplied)
        }
    }
}

/// Record an audit entry, staff notification, and external alert whenever a
/// verified PayPal webhook conflicts with local payment state.
async fn flag_paypal_webhook_conflict(
    pool: &DbPool,
    event: &PaypalWebhookEvent,
    reason: &str,
) -> Result<PaypalWebhookApplyOutcome, ApiError> {
    audit_paypal_webhook(pool, event, "paypal_webhook_conflict", reason).await?;
    let booking_subject = event.booking_id.to_string();
    crate::modules::system::notifications::notify_staff(
        pool,
        crate::modules::system::notifications::StaffNotificationDraft {
            audience_permission: "payments:read",
            kind: "paypal_webhook_conflict",
            subject: Some(&booking_subject),
            title: "PayPal webhook conflict requires review",
            body: Some(reason),
        },
    )
    .await;
    crate::core::alerting::emit_alert(
        crate::core::alerting::AlertSeverity::Critical,
        "paypal_webhook_conflict",
        &format!("PayPal webhook conflict on booking #{}", event.booking_id),
        reason,
        &format!("paypal_webhook_conflict:{}", event.event_id),
    );
    Ok(PaypalWebhookApplyOutcome::ConflictFlagged)
}

/// One audit row per webhook delivery outcome, carrying full provenance so
/// staff can trace any decision back to the exact PayPal event.
async fn audit_paypal_webhook(
    pool: &DbPool,
    event: &PaypalWebhookEvent,
    action: &str,
    reason: &str,
) -> Result<(), ApiError> {
    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action,
            resource_type: "payment",
            resource_id: Some(event.payment_id),
            details: Some(serde_json::json!({
                "source": "paypal_webhook",
                "event_id": event.event_id,
                "event_type": event.kind.event_type(),
                "capture_id": event.capture_id,
                "booking_id": event.booking_id,
                "reason": reason,
            })),
            ip_address: event.client_ip.clone(),
            user_agent: None,
        },
    )
    .await
}

/// Staff action: approve a pending payment. Completes the payment AND confirms
/// the booking in one transaction.
pub async fn approve_payment(
    pool: &DbPool,
    actor_user_id: i64,
    payment_id: i64,
) -> Result<PaymentActionResponse, ApiError> {
    let review = PaymentRepository::get_payment_for_review(pool, payment_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if review.status != "pending" {
        return Err(ApiError::BadRequest(
            "Only pending payments can be approved.".to_string(),
        ));
    }
    if review.payment_method == PaymentMethod::Paypal.to_string() {
        return Err(ApiError::BadRequest(
            "PayPal payments cannot be approved manually because their capture has not been verified."
                .to_string(),
        ));
    }

    // A group claim is approved once, atomically: every room of the claim is
    // completed and confirmed in one transaction, so a group is never left
    // partly confirmed.
    let mut group_claim: Option<(i64, String)> = None;
    let response = if let Some(reference) = group_payment_ref(pool, payment_id).await? {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let group_id = lock_group_of_booking_tx(&mut tx, review.booking_id).await?;
        group_claim = group_id.map(|id| (id, reference.clone()));
        let mut claim = vec![(payment_id, review.booking_id)];
        claim.extend(pending_group_siblings_tx(&mut tx, &reference, payment_id).await?);
        claim.sort_by_key(|(_, booking_id)| *booking_id);
        let award_targets = claim.clone();
        let mut primary = None;
        for (id, booking_id) in claim {
            let done = complete_and_confirm_tx(
                &mut tx,
                id,
                booking_id,
                Some(actor_user_id),
                "payment_approved",
            )
            .await?;
            if id == payment_id {
                primary = Some(done);
            }
        }
        if let Some(group_id) = group_id {
            crate::modules::booking_groups::repository::BookingGroupRepository::refresh_totals_tx(
                &mut tx, group_id,
            )
            .await?;
        }
        tx.commit().await.map_err(ApiError::from)?;
        for (id, booking_id) in award_targets {
            if let Err(err) = crate::modules::loyalty::service::award_eligible_booking_points(
                pool,
                booking_id,
                Some(id),
                Some(actor_user_id),
            )
            .await
            {
                log::warn!(
                    "Loyalty award skipped after group payment approval (booking {booking_id}, payment {id}): {err}"
                );
            }
        }
        primary.ok_or_else(|| ApiError::Internal("Group approval lost its payment".to_string()))?
    } else {
        complete_and_confirm(
            pool,
            payment_id,
            review.booking_id,
            Some(actor_user_id),
            "payment_approved",
        )
        .await?
    };

    // Guest-facing confirmation that staff accepted the payment and the
    // booking is confirmed. Best-effort and post-commit: a mail failure must
    // not undo an approval that has already been committed. The online
    // card/DuitNow paths keep their own room-assignment mail
    // (`queue_paid_online_booking_room_assignment`), which this staff-review
    // path never reaches.
    // A group claim gets ONE confirmation covering every room of the claim.
    match &group_claim {
        Some((group_id, reference)) => {
            crate::modules::bookings::emails::try_queue_group_payment_confirmation_email(
                pool, *group_id, reference,
            )
            .await;
        }
        None => {
            crate::modules::bookings::emails::try_queue_payment_confirmation_email(
                pool,
                review.booking_id,
                payment_id,
            )
            .await;
        }
    }

    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "payments");

    Ok(response)
}

/// Staff action: request proof for an unresolved bank-transfer claim without
/// rejecting it. The claim remains pending for review; the request is safe to
/// repeat and is restricted by the payments approval permission at the route.
pub async fn request_payment_receipt(
    pool: &DbPool,
    actor_user_id: i64,
    payment_id: i64,
    message: Option<&str>,
) -> Result<(), ApiError> {
    let review = PaymentRepository::get_payment_for_review(pool, payment_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if review.status != "pending"
        || review.payment_method != PaymentMethod::BankTransfer.to_string()
    {
        return Err(ApiError::BadRequest(
            "A receipt can only be requested for a pending bank-transfer claim.".to_string(),
        ));
    }
    let message = message.map(str::trim).filter(|value| !value.is_empty());
    PaymentRepository::request_receipt(pool, payment_id, actor_user_id, message).await?;
    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "payment_receipt_requested",
            resource_type: "payment",
            resource_id: Some(payment_id),
            details: Some(
                serde_json::json!({ "booking_id": review.booking_id, "message": message }),
            ),
            ..Default::default()
        },
    )
    .await?;
    queue_payment_receipt_request_notification(
        pool,
        review.guest_id,
        review.guest_name.as_deref(),
        review.booking_id,
        review.booking_number.as_deref(),
        payment_id,
        message,
    )
    .await;
    Ok(())
}

/// Branded receipt-request mail. Signed-in guests keep the portal CTA;
/// anonymous bookers get a booking-scoped upload link because they have no
/// account to sign in with.
#[cfg_attr(not(test), allow(dead_code))]
fn receipt_request_mail(
    guest_name: &str,
    booking: &str,
    message: &str,
    access_token: Option<&str>,
    locale: crate::core::i18n::Locale,
) -> (String, String, String) {
    receipt_request_mail_with_season(guest_name, booking, message, access_token, locale, None)
}

fn receipt_request_mail_with_season(
    guest_name: &str,
    booking: &str,
    message: &str,
    access_token: Option<&str>,
    locale: crate::core::i18n::Locale,
    seasonal_theme: Option<&str>,
) -> (String, String, String) {
    let hotel = email_layout::hotel_display_name();
    let subject = locale.format(
        "email.receiptRequest.subject",
        &[("hotel", &hotel), ("booking", booking)],
    );
    let cta_url = match access_token
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(token) => email_layout::absolute_url(&format!("/guest-checkin/form?token={token}")),
        None => email_layout::absolute_url("/portal"),
    };
    let cta_label = if access_token
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some()
    {
        locale.message("email.cta.uploadReceipt")
    } else {
        locale.message("email.cta.portal")
    };
    let inner_html = format!(
        "<p>{}</p><p>{}</p><p>{}</p>",
        locale.format("email.greeting", &[("name", &html_escape(guest_name))]),
        locale.format(
            "email.receiptRequest.bodyHtml",
            &[("booking", &html_escape(booking))],
        ),
        html_escape(message)
    );
    let inner_text = locale.format(
        "email.receiptRequest.bodyText",
        &[
            ("name", guest_name),
            ("booking", booking),
            ("message", message),
        ],
    );
    let rendered = email_layout::render_with_season(
        GuestEmail {
            locale,
            preheader: &locale.format(
                "email.receiptRequest.preheader",
                &[("hotel", &hotel), ("booking", booking)],
            ),
            heading: locale.message("email.receiptRequest.heading"),
            inner_html: &inner_html,
            inner_text: &inner_text,
            cta: Some(Cta {
                label: cta_label,
                url: &cta_url,
            }),
        },
        seasonal_theme,
    );
    (subject, rendered.html, rendered.text)
}

/// Mint a fresh booking access token when this guest has no portal account.
/// The original Complete-payment token is stored hashed, so a later receipt
/// request cannot reuse it — reissuing is the same move anonymous create uses.
async fn issue_anonymous_receipt_upload_token(
    pool: &DbPool,
    guest_id: i64,
    booking_id: i64,
) -> Option<String> {
    if crate::modules::guest_portal::service::guest_has_portal_account(pool, guest_id).await {
        return None;
    }
    let booking = match GuestPortalRepository::find_booking_by_id(pool, booking_id).await {
        Ok(booking) => booking,
        Err(error) => {
            log::error!("Failed to load booking {booking_id} for receipt-upload token: {error}");
            return None;
        }
    };
    crate::modules::guest_portal::service::issue_booking_access_token(
        pool,
        booking_id,
        booking.check_in_date,
    )
    .await
}

/// Notify the guest each time staff request or re-request proof of a bank transfer.
async fn queue_payment_receipt_request_notification(
    pool: &DbPool,
    guest_id: Option<i64>,
    guest_name: Option<&str>,
    booking_id: i64,
    booking_number: Option<&str>,
    payment_id: i64,
    message: Option<&str>,
) {
    let Some(guest_id) = guest_id else { return };
    let email = match CommunicationsRepository::get_guest_email(pool, guest_id).await {
        Ok(Some(email)) => email,
        Ok(None) => return,
        Err(error) => {
            log::error!("Failed to find guest email for payment receipt request: {error}");
            return;
        }
    };
    let stored_locale = CommunicationsRepository::guest_language_preference(pool, guest_id)
        .await
        .ok()
        .flatten();
    let locale = i18n::mail_locale(pool, stored_locale.as_deref()).await;
    let booking = booking_number.unwrap_or_else(|| locale.message("email.fallback.booking"));
    let default_message = locale.message("email.receiptRequest.defaultMessage");
    let message = message.unwrap_or(default_message);
    let fallback_name = locale.message("email.fallback.guest");
    let resolved_guest_name = guest_name.unwrap_or(fallback_name);
    let access_token = issue_anonymous_receipt_upload_token(pool, guest_id, booking_id).await;
    let hotel = email_layout::hotel_display_name();
    let preheader = locale.format(
        "email.receiptRequest.preheader",
        &[("hotel", &hotel), ("booking", booking)],
    );
    let has_token = access_token
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let cta_url = match has_token {
        Some(token) => email_layout::absolute_url(&format!("/guest-checkin/form?token={token}")),
        None => email_layout::absolute_url("/portal"),
    };
    let cta_label = if has_token.is_some() {
        locale.message("email.cta.uploadReceipt")
    } else {
        locale.message("email.cta.portal")
    };
    let vars = std::collections::HashMap::from([
        ("guest_name".to_string(), resolved_guest_name.to_string()),
        ("hotel_name".to_string(), hotel),
        ("booking_number".to_string(), booking.to_string()),
        ("staff_message".to_string(), message.to_string()),
        ("cta_url".to_string(), cta_url.clone()),
    ]);
    let season = email_layout::resolve_active_email_season(pool).await;
    let (subject, body_html, body_text) =
        crate::modules::communications::transactional_templates::resolve_override_or_default(
            pool,
            "payment_receipt_request",
            locale,
            &vars,
            &preheader,
            locale.message("email.receiptRequest.heading"),
            Some(
                crate::modules::communications::transactional_templates::OverrideCta {
                    label: cta_label,
                    url: &cta_url,
                },
            ),
            || {
                receipt_request_mail_with_season(
                    resolved_guest_name,
                    booking,
                    message,
                    access_token.as_deref(),
                    locale,
                    season.as_deref(),
                )
            },
        )
        .await;
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            log::error!("Failed to start receipt-request notification transaction: {error}");
            return;
        }
    };
    let idempotency_key = format!(
        "payment-receipt-request:{payment_id}:{}",
        chrono::Utc::now().timestamp_millis()
    );
    if let Err(error) = CommunicationsRepository::insert_delivery_tx(
        &mut tx,
        DeliveryValues {
            campaign_id: None,
            kind: "booking_confirmation",
            guest_id,
            topic: "booking_confirmation",
            recipient_email: &email,
            subject: &subject,
            body_html: &body_html,
            body_text: Some(&body_text),
            voucher_id: None,
            idempotency_key: &idempotency_key,
        },
    )
    .await
    {
        log::error!("Failed to queue payment receipt request notification: {error}");
        return;
    }
    if let Err(error) = tx.commit().await {
        log::error!("Failed to commit payment receipt request notification: {error}");
    }
}

/// Shared completion path: CAS the payment to `completed`, confirm the booking
/// (idempotently), record booking history, recompute the folio payment status,
/// and audit — all in one transaction.
async fn complete_and_confirm(
    pool: &DbPool,
    payment_id: i64,
    booking_id: i64,
    actor_user_id: Option<i64>,
    audit_action: &str,
) -> Result<PaymentActionResponse, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    lock_group_of_booking_tx(&mut tx, booking_id).await?;
    let response =
        complete_and_confirm_tx(&mut tx, payment_id, booking_id, actor_user_id, audit_action)
            .await?;
    tx.commit().await.map_err(ApiError::from)?;
    if let Err(err) = crate::modules::loyalty::service::award_eligible_booking_points(
        pool,
        booking_id,
        Some(payment_id),
        actor_user_id,
    )
    .await
    {
        log::warn!(
            "Loyalty award skipped after payment completion (booking {booking_id}, payment {payment_id}): {err}"
        );
    }
    Ok(response)
}

async fn complete_and_confirm_tx(
    tx: &mut DbTransaction<'_>,
    payment_id: i64,
    booking_id: i64,
    actor_user_id: Option<i64>,
    audit_action: &str,
) -> Result<PaymentActionResponse, ApiError> {
    PaymentRepository::lock_booking_for_payment_tx(tx, booking_id).await?;
    // Read under the booking lock so the history row records the status the
    // booking actually left (normally `pending_confirmation` for a bank claim),
    // not an assumed one.
    let previous_booking_status =
        PaymentRepository::booking_status_for_payment_tx(tx, booking_id).await?;
    if matches!(
        previous_booking_status.as_str(),
        "voided" | "comp_void" | "no_show"
    ) {
        return Err(ApiError::Conflict(format!(
            "Cannot complete payment for a booking in '{previous_booking_status}' status."
        )));
    }
    let status = PaymentRepository::lock_payment_status_tx(tx, payment_id, booking_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if !matches!(status.as_str(), "pending" | "processing") {
        return Err(ApiError::BadRequest(
            "Payment is no longer pending.".to_string(),
        ));
    }

    // Defense in depth: even if a race slipped a second claim past the
    // pre-insert guard, never complete a payment when the booking already has a
    // DIFFERENT completed booking payment.
    if PaymentRepository::has_other_completed_booking_payment_tx(tx, booking_id, payment_id).await?
    {
        return Err(ApiError::Conflict(
            "This booking already has a completed payment.".to_string(),
        ));
    }

    let completed =
        PaymentRepository::mark_payment_completed_tx(tx, payment_id, actor_user_id).await?;
    if completed.is_none() {
        return Err(ApiError::BadRequest(
            "Payment is no longer pending.".to_string(),
        ));
    }

    let confirmed = crate::modules::bookings::confirm_booking_tx(tx, booking_id).await?;
    if confirmed {
        crate::modules::bookings::record_booking_history_tx(
            tx,
            booking_id,
            Some(&previous_booking_status),
            "confirmed",
            actor_user_id,
            Some("Payment approved"),
            serde_json::json!({ "payment_id": payment_id }),
        )
        .await?;
    }

    recompute_payment_status_tx(tx, booking_id).await?;
    PaymentRepository::refresh_booking_invoice_settlement_tx(tx, booking_id).await?;

    AuditLog::log_event_tx(
        tx,
        AuditEvent {
            user_id: actor_user_id,
            action: audit_action,
            resource_type: "payment",
            resource_id: Some(payment_id),
            details: Some(serde_json::json!({
                "booking_id": booking_id,
                "booking_confirmed": confirmed,
            })),
            ..Default::default()
        },
    )
    .await?;

    Ok(PaymentActionResponse {
        payment_id,
        status: "completed".to_string(),
        booking_status: Some("confirmed".to_string()),
    })
}

/// Queue a guest-facing email explaining why their payment claim was
/// rejected. Mirrors `queue_paid_online_booking_room_assignment`'s use of the
/// `booking_confirmation` kind/topic — the database constraints allow that
/// pair with `campaign_id IS NULL`, so no schema change is needed for a new
/// notification kind.
async fn queue_payment_rejected_notification(
    pool: &DbPool,
    guest_id: i64,
    guest_name: &str,
    booking_id: i64,
    booking_number: &str,
    payment_id: i64,
    reason: &str,
) -> Result<(), ApiError> {
    let Some(email) = CommunicationsRepository::get_guest_email(pool, guest_id).await? else {
        return Ok(());
    };

    // An anonymous booker has no account, so "log in to your guest portal" is
    // advice they cannot follow -- it was the whole reason a rejected payment
    // lost the reservation. Offer a scoped recovery link when the booking can
    // still take one, and fall back to the portal otherwise.
    //
    // A failure to mint must never suppress the notification itself: the guest
    // still needs to know the payment did not go through.
    let recovery = match payment_retry::issue_recovery_link(pool, booking_id, payment_id).await {
        Ok(link) => link,
        Err(error) => {
            log::error!("Failed to issue payment recovery link for booking {booking_id}: {error}");
            None
        }
    };

    let stored_locale = CommunicationsRepository::guest_language_preference(pool, guest_id)
        .await
        .ok()
        .flatten();
    let locale = i18n::mail_locale(pool, stored_locale.as_deref()).await;
    let hotel = email_layout::hotel_display_name();
    let subject = locale.format(
        "email.paymentRejected.subject",
        &[("hotel", &hotel), ("booking", booking_number)],
    );
    let portal = email_layout::absolute_url("/portal");
    let seal_html = email_layout::identity_seal_html(locale);
    let seal_text = email_layout::identity_seal_text(locale);

    let expiry_label = recovery.as_ref().map(|link| {
        format!(
            "{}, {} UTC",
            locale.format_date(link.expires_at.date_naive()),
            link.expires_at.format("%H:%M")
        )
    });
    let mut rows: Vec<(&str, &str)> = vec![
        (locale.message("email.labels.booking"), booking_number),
        (locale.message("email.labels.reason"), reason),
    ];
    if let Some(expiry) = expiry_label.as_deref() {
        rows.push((locale.message("email.labels.linkValidUntil"), expiry));
    }
    let details = email_layout::details_table(&rows);

    let (action_html, action_text, cta) = match recovery.as_ref() {
        Some(link) => (
            format!(
                "<p>{}</p>",
                locale.message("email.paymentRejected.payAgainHtml")
            ),
            locale
                .message("email.paymentRejected.payAgainText")
                .to_string(),
            Cta {
                label: locale.message("email.cta.completePayment"),
                url: &link.url,
            },
        ),
        None => (
            format!(
                "<p>{}</p>",
                locale.message("email.paymentRejected.contactHtml")
            ),
            locale
                .message("email.paymentRejected.contactText")
                .to_string(),
            Cta {
                label: locale.message("email.cta.portal"),
                url: &portal,
            },
        ),
    };

    let preheader = locale.format(
        "email.paymentRejected.preheader",
        &[("hotel", &hotel), ("booking", booking_number)],
    );
    let recovery_cta_url = recovery
        .as_ref()
        .map(|link| link.url.clone())
        .unwrap_or_else(|| portal.clone());
    let recovery_cta_label = if recovery.is_some() {
        locale.message("email.cta.completePayment")
    } else {
        locale.message("email.cta.portal")
    };
    let vars = std::collections::HashMap::from([
        ("guest_name".to_string(), guest_name.to_string()),
        ("hotel_name".to_string(), hotel.clone()),
        ("booking_number".to_string(), booking_number.to_string()),
        ("reason".to_string(), reason.to_string()),
        (
            "link_valid_until".to_string(),
            expiry_label.as_deref().unwrap_or("-").to_string(),
        ),
        ("cta_url".to_string(), recovery_cta_url.clone()),
    ]);
    let season = email_layout::resolve_active_email_season(pool).await;
    let (subject, rendered_html, rendered_text) =
        crate::modules::communications::transactional_templates::resolve_override_or_default(
            pool,
            "payment_rejected",
            locale,
            &vars,
            &preheader,
            locale.message("email.paymentRejected.heading"),
            Some(
                crate::modules::communications::transactional_templates::OverrideCta {
                    label: recovery_cta_label,
                    url: &recovery_cta_url,
                },
            ),
            || {
                let inner_html = format!(
                    "<p>{}</p><p>{}</p>{}{}{}",
                    locale.format("email.greeting", &[("name", &html_escape(guest_name))]),
                    locale.format(
                        "email.paymentRejected.bodyHtml",
                        &[("booking", &html_escape(booking_number))],
                    ),
                    details,
                    action_html,
                    seal_html,
                );
                let inner_text = locale.format(
                    "email.paymentRejected.bodyText",
                    &[
                        ("name", guest_name),
                        ("booking", booking_number),
                        ("reason", reason),
                        ("action", &action_text),
                        ("seal", &seal_text),
                    ],
                );
                let rendered = email_layout::render_with_season(
                    GuestEmail {
                        locale,
                        preheader: &preheader,
                        heading: locale.message("email.paymentRejected.heading"),
                        inner_html: &inner_html,
                        inner_text: &inner_text,
                        cta: Some(cta),
                    },
                    season.as_deref(),
                );
                (subject, rendered.html, rendered.text)
            },
        )
        .await;
    // Ensure the anti-phishing identity seal is always present even when a custom override is active.
    let body_html = if rendered_html.contains(&seal_html) {
        rendered_html
    } else {
        format!("{rendered_html}{seal_html}")
    };
    let body_text = if rendered_text.contains(&seal_text) {
        rendered_text
    } else {
        format!("{rendered_text}\n\n{seal_text}")
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    CommunicationsRepository::insert_delivery_tx(
        &mut tx,
        DeliveryValues {
            campaign_id: None,
            kind: "booking_confirmation",
            guest_id,
            topic: "booking_confirmation",
            recipient_email: &email,
            subject: &subject,
            body_html: &body_html,
            body_text: Some(&body_text),
            voucher_id: None,
            idempotency_key: &format!("payment-rejected:{payment_id}"),
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

/// Best-effort wrapper: a notification failure must never undo a staff
/// rejection that has already been committed.
async fn try_queue_payment_rejected_notification(
    pool: &DbPool,
    guest_id: Option<i64>,
    guest_name: Option<&str>,
    booking_id: i64,
    booking_number: Option<&str>,
    payment_id: i64,
    reason: &str,
) {
    let Some(guest_id) = guest_id else { return };
    let booking_label = booking_number
        .map(str::to_string)
        .unwrap_or_else(|| format!("#{booking_id}"));

    if let Err(error) = queue_payment_rejected_notification(
        pool,
        guest_id,
        guest_name.unwrap_or("Guest"),
        booking_id,
        &booking_label,
        payment_id,
        reason,
    )
    .await
    {
        log::error!(
            "Failed to queue payment-rejected notification for payment {}: {}",
            payment_id,
            error
        );
    }
}

/// Staff action: reject a pending payment. A rejected bank claim returns the
/// booking to `pending_payment` so the guest can choose another payment method.
pub async fn reject_payment(
    pool: &DbPool,
    actor_user_id: i64,
    payment_id: i64,
    reason: &str,
) -> Result<PaymentActionResponse, ApiError> {
    reject_claim_by(pool, Some(actor_user_id), payment_id, reason).await
}

/// Reject a pending claim. A row of a group claim takes the whole claim with
/// it, so a multi-room booking never ends up with some rooms claimed (and
/// later paid) while the others are back to unpaid. `actor_user_id` is `None`
/// for the automated expiry sweep.
async fn reject_claim_by(
    pool: &DbPool,
    actor_user_id: Option<i64>,
    payment_id: i64,
    reason: &str,
) -> Result<PaymentActionResponse, ApiError> {
    match group_payment_ref(pool, payment_id).await? {
        Some(reference) => {
            reject_group_payment(pool, actor_user_id, payment_id, &reference, reason).await
        }
        None => reject_payment_by(pool, actor_user_id, payment_id, reason).await,
    }
}

/// Reject every room of a group claim in one transaction: either all rooms
/// return to `pending_payment` or none do.
async fn reject_group_payment(
    pool: &DbPool,
    actor_user_id: Option<i64>,
    payment_id: i64,
    reference: &str,
    reason: &str,
) -> Result<PaymentActionResponse, ApiError> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(ApiError::BadRequest(
            "A rejection reason is required.".to_string(),
        ));
    }
    let review = PaymentRepository::get_payment_for_review(pool, payment_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if review.status != "pending" {
        return Err(ApiError::BadRequest(
            "Only pending payments can be rejected.".to_string(),
        ));
    }
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let group_id = lock_group_of_booking_tx(&mut tx, review.booking_id).await?;
    let mut claim = vec![(payment_id, review.booking_id)];
    claim.extend(pending_group_siblings_tx(&mut tx, reference, payment_id).await?);
    claim.sort_by_key(|(_, booking_id)| *booking_id);
    let mut reset_primary = false;
    for (id, booking_id) in claim {
        let reset = reject_payment_tx(&mut tx, booking_id, actor_user_id, id, reason).await?;
        if id == payment_id {
            reset_primary = reset;
        }
    }
    if let Some(group_id) = group_id {
        crate::modules::booking_groups::repository::BookingGroupRepository::refresh_totals_tx(
            &mut tx, group_id,
        )
        .await?;
    }
    tx.commit().await.map_err(ApiError::from)?;
    try_queue_payment_rejected_notification(
        pool,
        review.guest_id,
        review.guest_name.as_deref(),
        review.booking_id,
        review.booking_number.as_deref(),
        payment_id,
        reason,
    )
    .await;
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "payments");
    Ok(PaymentActionResponse {
        payment_id,
        status: "void".to_string(),
        booking_status: reset_primary.then(|| "pending_payment".to_string()),
    })
}

/// Lock the booking's group row (if any) so a group's payment review
/// serialises with its cancellation and hold expiry.
async fn lock_group_of_booking_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<Option<i64>, ApiError> {
    let group_id: Option<i64> =
        sqlx::query_scalar("SELECT booking_group_id FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .flatten();
    if let Some(group_id) = group_id {
        crate::modules::booking_groups::repository::BookingGroupRepository::lock_tx(tx, group_id)
            .await?;
    }
    Ok(group_id)
}

async fn pending_group_siblings_tx(
    tx: &mut DbTransaction<'_>,
    reference: &str,
    payment_id: i64,
) -> Result<Vec<(i64, i64)>, ApiError> {
    sqlx::query_as(
        "SELECT id, booking_id FROM payments \
         WHERE metadata->>'group_payment_ref' = $1 AND id <> $2 AND status = 'pending' \
         ORDER BY booking_id",
    )
    .bind(reference)
    .bind(payment_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(ApiError::from)
}

/// Reject overdue receipt requests without attributing the automated decision
/// to a staff account. A request on one room of a group claim rejects the
/// whole claim, as a staff rejection would.
pub async fn reject_expired_receipt_requests(pool: &DbPool) -> Result<usize, ApiError> {
    let ids = PaymentRepository::expired_receipt_request_payment_ids(pool).await?;
    let mut rejected = 0;
    for payment_id in ids {
        if reject_claim_by(
            pool,
            None,
            payment_id,
            "Receipt was not uploaded within 24 hours of the request.",
        )
        .await
        .is_ok()
        {
            rejected += 1;
        }
    }
    Ok(rejected)
}

/// Release PayPal orders that were never passed to capture within ten minutes.
/// A capture claims its row as `processing` before it calls PayPal, so the
/// scheduler only sees attempts for which no money-movement request began.
pub async fn reject_expired_paypal_attempts(pool: &DbPool) -> Result<usize, ApiError> {
    let ids = PaymentRepository::expired_paypal_attempt_ids(pool).await?;
    let mut rejected = 0;
    for payment_id in ids {
        if reject_claim_by(
            pool,
            None,
            payment_id,
            "PayPal payment was not completed within 10 minutes. Please start a new payment attempt.",
        )
        .await
        .is_ok()
        {
            rejected += 1;
        }
    }
    Ok(rejected)
}

/// Booking states in which a staff rejection is allowed: the booking is still
/// waiting on this payment, so rejecting returns it to `pending_payment`.
const STAFF_REJECTABLE_BOOKING_STATUSES: [&str; 3] =
    ["pending", "pending_payment", "pending_confirmation"];

/// Why staff may not reject a pending claim on a booking in `booking_status`,
/// or `None` when the rejection may proceed. Pure so the rule and its copy are
/// unit-tested without a database.
pub fn staff_reject_block_reason(booking_status: &str) -> Option<String> {
    if STAFF_REJECTABLE_BOOKING_STATUSES.contains(&booking_status) {
        return None;
    }
    const NEXT_STEP: &str = "Approve the payment, or void/refund the booking instead.";
    Some(match booking_status {
        "confirmed" => format!("This booking was already confirmed by staff. {NEXT_STEP}"),
        "checked_in" | "auto_checked_in" => {
            format!("This booking is already checked in. {NEXT_STEP}")
        }
        other => {
            format!("This booking is no longer awaiting payment (status: {other}). {NEXT_STEP}")
        }
    })
}

async fn reject_payment_by(
    pool: &DbPool,
    actor_user_id: Option<i64>,
    payment_id: i64,
    reason: &str,
) -> Result<PaymentActionResponse, ApiError> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(ApiError::BadRequest(
            "A rejection reason is required.".to_string(),
        ));
    }

    let review = PaymentRepository::get_payment_for_review(pool, payment_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if review.status != "pending" {
        return Err(ApiError::BadRequest(
            "Only pending payments can be rejected.".to_string(),
        ));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let reset_to_payment = reject_payment_tx(
        &mut tx,
        review.booking_id,
        actor_user_id,
        payment_id,
        reason,
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    try_queue_payment_rejected_notification(
        pool,
        review.guest_id,
        review.guest_name.as_deref(),
        review.booking_id,
        review.booking_number.as_deref(),
        payment_id,
        reason,
    )
    .await;
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "payments");

    Ok(PaymentActionResponse {
        payment_id,
        status: "void".to_string(),
        booking_status: reset_to_payment.then(|| "pending_payment".to_string()),
    })
}

/// Staff queue: paginated list of pending payment claims awaiting review.
pub async fn list_pending_payments(
    pool: &DbPool,
    limit: i64,
    offset: i64,
) -> Result<PendingPaymentPage, ApiError> {
    let limit = limit.clamp(1, 200);
    let offset = offset.max(0);
    let (items, total) = PaymentRepository::list_pending_payments(pool, limit, offset).await?;
    Ok(PendingPaymentPage { items, total })
}

/// Reception urgent alert: every guest bank-transfer claim still pending.
/// Capped at 100 rows; `total` carries the true count for the badge.
pub async fn list_urgent_bank_transfer_claims(
    pool: &DbPool,
) -> Result<PendingPaymentPage, ApiError> {
    let (items, total) = PaymentRepository::list_urgent_bank_transfer_claims(pool, 100).await?;
    Ok(PendingPaymentPage { items, total })
}

/// Staff history of resolved guest payment claims.
pub async fn list_payment_approval_history(
    pool: &DbPool,
    limit: i64,
    offset: i64,
) -> Result<PendingPaymentPage, ApiError> {
    let (items, total) =
        PaymentRepository::list_payment_approval_history(pool, limit.clamp(1, 200), offset.max(0))
            .await?;
    Ok(PendingPaymentPage { items, total })
}

fn receipt_extension(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(("jpg", "image/jpeg"))
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "image/png"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else if bytes.starts_with(b"%PDF-") {
        Some(("pdf", "application/pdf"))
    } else {
        None
    }
}

/// Store a guest-provided proof privately after validating its actual contents.
pub async fn save_payment_receipt(
    pool: &DbPool,
    payment_id: i64,
    bytes: &[u8],
) -> Result<(), ApiError> {
    if bytes.is_empty() || bytes.len() > MAX_PAYMENT_RECEIPT_BYTES {
        return Err(ApiError::BadRequest(
            "Receipt file size must be between 1 byte and 10MB".to_string(),
        ));
    }
    let receipt = PaymentRepository::get_payment_for_review(pool, payment_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if receipt.payment_method != PaymentMethod::BankTransfer.to_string()
        || receipt.status != "pending"
    {
        return Err(ApiError::BadRequest(
            "A receipt can only be uploaded for a pending bank-transfer claim.".to_string(),
        ));
    }
    let (extension, content_type) = receipt_extension(bytes).ok_or_else(|| {
        ApiError::BadRequest("Receipt must be a JPEG, PNG, WebP, or PDF file.".to_string())
    })?;
    let previous_receipt = PaymentRepository::receipt_file(pool, payment_id).await?;
    let directory = PathBuf::from(PAYMENT_RECEIPT_UPLOAD_DIR);
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|_| ApiError::Internal("Unable to prepare receipt storage.".to_string()))?;
    let path = directory.join(format!(
        "payment_{payment_id}_{}.{}",
        uuid::Uuid::new_v4(),
        extension
    ));
    tokio::fs::write(&path, bytes)
        .await
        .map_err(|_| ApiError::Internal("Unable to save the receipt.".to_string()))?;
    let tx_result: Result<(), ApiError> = async {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let locked: Option<(String, String)> =
            sqlx::query_as("SELECT payment_method, status FROM payments WHERE id = $1 FOR UPDATE")
                .bind(payment_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        let (locked_method, locked_status) =
            locked.ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
        if locked_method != PaymentMethod::BankTransfer.to_string() || locked_status != "pending" {
            return Err(ApiError::BadRequest(
                "A receipt can only be uploaded for a pending bank-transfer claim.".to_string(),
            ));
        }
        PaymentRepository::save_receipt_file_tx(
            &mut tx,
            payment_id,
            &path.to_string_lossy(),
            content_type,
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)
    }
    .await;
    if let Err(error) = tx_result {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(error);
    }
    if let Some(previous) = previous_receipt
        && previous.path != path.to_string_lossy()
        && let Ok(root) = tokio::fs::canonicalize(&directory).await
        && let Ok(prev_canonical) = tokio::fs::canonicalize(Path::new(&previous.path)).await
        && prev_canonical.starts_with(&root)
    {
        let _ = tokio::fs::remove_file(prev_canonical).await;
    }
    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "payment_receipt_uploaded",
            resource_type: "payment",
            resource_id: Some(payment_id),
            details: Some(serde_json::json!({ "booking_id": receipt.booking_id })),
            ..Default::default()
        },
    )
    .await?;
    let subject = receipt
        .booking_number
        .clone()
        .unwrap_or_else(|| format!("PAY-{payment_id}"));
    crate::modules::system::notifications::notify_staff(
        pool,
        crate::modules::system::notifications::StaffNotificationDraft {
            audience_permission: "payments:read",
            kind: "payment_receipt_uploaded",
            subject: Some(&subject),
            title: "Payment receipt uploaded",
            body: Some(&format!(
                "A guest uploaded a payment receipt for {subject}. It is ready for review."
            )),
        },
    )
    .await;
    crate::modules::system::notifications::publish_domain_changed(pool, "payments");
    Ok(())
}

/// Load a receipt that was saved by `save_payment_receipt`; never serve files
/// outside its private directory and always re-sniff magic bytes rather than
/// trusting database-stored `Content-Type` metadata.
pub async fn load_payment_receipt(
    pool: &DbPool,
    payment_id: i64,
) -> Result<(Vec<u8>, &'static str, &'static str), ApiError> {
    let receipt = PaymentRepository::receipt_file(pool, payment_id)
        .await?
        .ok_or_else(|| {
            ApiError::NotFound("No receipt has been uploaded for this payment.".to_string())
        })?;
    let prefix = format!("{PAYMENT_RECEIPT_UPLOAD_DIR}/");
    let Some(filename) = receipt.path.strip_prefix(&prefix) else {
        return Err(ApiError::NotFound(
            "Receipt file is unavailable.".to_string(),
        ));
    };
    if filename.is_empty()
        || filename == "."
        || filename == ".."
        || filename.contains('/')
        || filename.contains('\\')
    {
        return Err(ApiError::NotFound(
            "Receipt file is unavailable.".to_string(),
        ));
    }
    let root = tokio::fs::canonicalize(Path::new(PAYMENT_RECEIPT_UPLOAD_DIR))
        .await
        .map_err(|_| ApiError::NotFound("Receipt file is unavailable.".to_string()))?;
    let path = tokio::fs::canonicalize(Path::new(&receipt.path))
        .await
        .map_err(|_| ApiError::NotFound("Receipt file is unavailable.".to_string()))?;
    if !path.starts_with(&root) {
        return Err(ApiError::NotFound(
            "Receipt file is unavailable.".to_string(),
        ));
    }
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| ApiError::NotFound("Receipt file is unavailable.".to_string()))?;
    let (extension, content_type) = receipt_extension(&bytes).ok_or_else(|| {
        ApiError::Internal("Stored receipt failed file signature validation.".to_string())
    })?;
    Ok((bytes, content_type, extension))
}

#[allow(unsafe_code)]
#[cfg(test)]
mod receipt_request_mail_tests {
    use super::receipt_request_mail;
    use crate::core::i18n::Locale;

    #[test]
    fn signed_in_guest_is_sent_to_the_guest_portal() {
        unsafe {
            std::env::set_var("PUBLIC_BASE_URL", "https://saliminn.my");
            std::env::set_var("SMTP_FROM_NAME", "Salim Inn");
        }
        let (subject, html, text) = receipt_request_mail(
            "zz",
            "BK-20260910-a3a2579f",
            "Please upload a clear receipt showing the transfer reference and date.",
            None,
            Locale::default_locale(),
        );
        assert!(subject.contains("Receipt requested"));
        assert!(html.contains("Receipt needed"));
        assert!(html.contains("Open guest portal"));
        assert!(html.contains("https://saliminn.my/portal"));
        assert!(!html.contains("/guest-checkin/form"));
        assert!(text.contains("Open guest portal"));
    }

    #[test]
    fn anonymous_guest_is_sent_a_booking_token_upload_link() {
        unsafe {
            std::env::set_var("PUBLIC_BASE_URL", "https://saliminn.my");
            std::env::set_var("SMTP_FROM_NAME", "Salim Inn");
        }
        let (subject, html, text) = receipt_request_mail(
            "zz",
            "BK-20260910-a3a2579f",
            "Please upload a clear receipt showing the transfer reference and date.",
            Some("deadbeefcafebabe"),
            Locale::default_locale(),
        );
        assert!(subject.contains("BK-20260910-a3a2579f"));
        assert!(html.contains("Upload receipt"));
        assert!(html.contains("https://saliminn.my/guest-checkin/form?token=deadbeefcafebabe"));
        assert!(!html.contains("Open guest portal"));
        assert!(!html.contains("https://saliminn.my/portal\""));
        assert!(text.contains("Upload receipt"));
        assert!(text.contains("/guest-checkin/form?token=deadbeefcafebabe"));
    }
}

#[cfg(test)]
mod receipt_tests {
    use super::receipt_extension;

    #[test]
    fn accepts_supported_receipt_signatures_only() {
        assert_eq!(
            receipt_extension(&[0xff, 0xd8, 0xff, 0x00]),
            Some(("jpg", "image/jpeg"))
        );
        assert_eq!(
            receipt_extension(b"%PDF-1.7"),
            Some(("pdf", "application/pdf"))
        );
        assert_eq!(receipt_extension(b"not a receipt"), None);
    }
}

#[cfg(test)]
mod staff_reject_guard_tests {
    use super::staff_reject_block_reason;

    #[test]
    fn claims_on_payment_awaiting_bookings_can_be_rejected() {
        for status in ["pending", "pending_payment", "pending_confirmation"] {
            assert_eq!(staff_reject_block_reason(status), None, "{status}");
        }
    }

    #[test]
    fn a_booking_confirmed_by_hand_refuses_rejection_with_next_steps() {
        assert_eq!(
            staff_reject_block_reason("confirmed").as_deref(),
            Some(
                "This booking was already confirmed by staff. Approve the payment, or void/refund the booking instead."
            )
        );
    }

    #[test]
    fn checked_in_and_other_statuses_refuse_rejection() {
        for status in ["checked_in", "auto_checked_in"] {
            let message = staff_reject_block_reason(status).expect(status);
            assert!(
                message.starts_with("This booking is already checked in."),
                "{message}"
            );
        }
        let message = staff_reject_block_reason("checked_out").expect("checked_out");
        assert!(message.contains("(status: checked_out)"), "{message}");
        assert!(message.ends_with("Approve the payment, or void/refund the booking instead."));
    }
}

#[cfg(test)]
mod idempotency_key_tests {
    use super::normalized_idempotency_key;
    use crate::core::error::ApiError;

    const INVALID_KEY_MESSAGE: &str = "Idempotency key must be between 1 and 160 characters";

    #[test]
    fn normalized_idempotency_key_trims_valid_input() {
        assert_eq!(
            normalized_idempotency_key("  payment-key  ").expect("valid key"),
            "payment-key"
        );
    }

    #[test]
    fn normalized_idempotency_key_rejects_empty_or_whitespace_input() {
        for value in ["", " \t\n "] {
            assert!(matches!(
                normalized_idempotency_key(value),
                Err(ApiError::BadRequest(message)) if message == INVALID_KEY_MESSAGE
            ));
        }
    }

    #[test]
    fn normalized_idempotency_key_accepts_exactly_160_characters() {
        let value = "x".repeat(160);
        assert_eq!(
            normalized_idempotency_key(&value).expect("160-character key"),
            value
        );
    }

    #[test]
    fn normalized_idempotency_key_rejects_161_characters() {
        let value = "x".repeat(161);
        assert!(matches!(
            normalized_idempotency_key(&value),
            Err(ApiError::BadRequest(message)) if message == INVALID_KEY_MESSAGE
        ));
    }
}

#[cfg(test)]
mod paypal_capture_verification_tests {
    use super::verify_captured_against_stored;
    use crate::modules::payments::paypal_client::PaypalCaptureOutcome;

    fn outcome(amount: &str, currency: &str) -> PaypalCaptureOutcome {
        PaypalCaptureOutcome {
            status: "COMPLETED".to_string(),
            custom_id: None,
            captured_amount: Some(amount.to_string()),
            captured_currency: Some(currency.to_string()),
        }
    }

    #[test]
    fn accepts_matching_amount_regardless_of_formatting_and_case() {
        assert_eq!(
            verify_captured_against_stored(&outcome("450.00", "MYR"), "450", "MYR"),
            Ok(())
        );
        assert_eq!(
            verify_captured_against_stored(&outcome("450", "myr"), " 450.00 ", "MYR"),
            Ok(())
        );
    }

    #[test]
    fn rejects_amount_mismatch() {
        assert!(
            verify_captured_against_stored(&outcome("449.99", "MYR"), "450.00", "MYR").is_err()
        );
    }

    #[test]
    fn rejects_currency_mismatch() {
        assert!(
            verify_captured_against_stored(&outcome("450.00", "USD"), "450.00", "MYR").is_err()
        );
    }

    #[test]
    fn rejects_unparseable_stored_amount() {
        assert_eq!(
            verify_captured_against_stored(&outcome("450.00", "MYR"), "not-a-number", "MYR"),
            Err("Stored payment amount is unparseable.".to_string())
        );
    }
}

#[cfg(test)]
mod paypal_expiry_tests {
    use super::active_payment_conflict_message;

    #[test]
    fn tells_guests_when_a_pending_paypal_attempt_will_be_released() {
        assert_eq!(
            active_payment_conflict_message("paypal", "pending"),
            "A PayPal payment for this booking is already pending. Please wait up to 10 minutes before trying again."
        );
    }
}

// ---------------------------------------------------------------------------
// Multi-room groups: one bank-transfer claim and one approval per group.
// ---------------------------------------------------------------------------

/// Result of a group bank-transfer claim: one pending payment per room, tied
/// together by `payments.metadata.group_payment_ref`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct GroupPaymentActionResponse {
    pub booking_group_id: i64,
    pub group_payment_ref: String,
    pub payment_ids: Vec<i64>,
    pub amount: Decimal,
    pub status: String,
}

/// The group a payment belongs to, if it was made as part of a group claim.
async fn group_payment_ref(pool: &DbPool, payment_id: i64) -> Result<Option<String>, ApiError> {
    sqlx::query_scalar::<_, Option<String>>(
        "SELECT metadata->>'group_payment_ref' FROM payments WHERE id = $1",
    )
    .bind(payment_id)
    .fetch_optional(pool)
    .await
    .map(Option::flatten)
    .map_err(ApiError::from)
}

/// A room one group payment covers: (booking id, booking number, status,
/// amount due, currency).
type UnpaidGroupRoom = (i64, String, String, Decimal, Option<String>);

/// A room charge on one room of a group is refused. The group is paid once,
/// for every room that still owes money.
async fn refuse_single_room_of_group_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
) -> Result<(), ApiError> {
    let grouped: Option<bool> =
        sqlx::query_scalar("SELECT booking_group_id IS NOT NULL FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
    if grouped == Some(true) {
        return Err(ApiError::GroupOnePayment);
    }
    Ok(())
}

/// Every live room of the group that still owes money, each with the balance
/// of its full billable total: room charge + tourism tax + extra beds, minus
/// room charges already completed. That is the total the guest was shown and
/// the amount `recompute_booking_payment_status_tx` settles a room against, so
/// one group payment leaves every room `paid`, never `partial`.
async fn unpaid_group_rooms_tx(
    tx: &mut DbTransaction<'_>,
    group_id: i64,
) -> Result<Vec<UnpaidGroupRoom>, ApiError> {
    let rooms: Vec<UnpaidGroupRoom> = sqlx::query_as(
        "SELECT b.id, b.booking_number, COALESCE(b.status, 'pending'), \
         (b.total_amount + COALESCE(b.tourism_tax_amount, 0) + COALESCE(b.extra_bed_charge, 0)) \
         - GREATEST( \
             COALESCE((SELECT SUM(p.amount - COALESCE(p.refund_amount, 0)) FROM payments p WHERE p.booking_id = b.id \
                 AND p.status = 'completed' \
                 AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')), 0) \
             - GREATEST( \
                 COALESCE((SELECT SUM(p.amount) FROM payments p WHERE p.booking_id = b.id \
                     AND p.status <> 'void' AND COALESCE(p.payment_type, 'booking') = 'refund' \
                     AND COALESCE(p.notes, '') LIKE 'Room charge refunded%'), 0) \
                 - COALESCE((SELECT SUM(GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0)) FROM payments p WHERE p.booking_id = b.id \
                     AND p.status = 'refunded' \
                     AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')), 0), \
                 0), \
             0), \
         b.currency \
         FROM bookings b WHERE b.booking_group_id = $1 AND b.status NOT IN ('voided', 'comp_void', 'no_show') \
         AND NULLIF(BTRIM(COALESCE(b.company_name, '')), '') IS NULL \
         AND NOT EXISTS ( \
             SELECT 1 FROM customer_ledgers cl \
             WHERE cl.booking_id = b.id \
               AND cl.post_type = 'room_charge' \
               AND cl.status <> 'void' \
               AND cl.void_at IS NULL \
               AND COALESCE(cl.is_reversal, FALSE) = FALSE \
         ) \
         ORDER BY b.id",
    )
    .bind(group_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    Ok(rooms
        .into_iter()
        .filter(|(_, _, _, due, _)| *due > Decimal::ZERO)
        .collect())
}

/// Total remaining billable balance across all unpaid rooms in a booking group.
pub async fn group_remaining_balance(pool: &DbPool, group_id: i64) -> Result<Decimal, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let payable = unpaid_group_rooms_tx(&mut tx, group_id).await?;
    tx.rollback().await.map_err(ApiError::from)?;
    Ok(payable.into_iter().map(|(_, _, _, due, _)| due).sum())
}

/// Guest action: one bank-transfer claim for every unpaid room of a group.
///
/// Only rooms still unpaid are claimed, so a paid room is never charged twice,
/// and each is claimed for its full billable total ([`unpaid_group_rooms_tx`]).
/// All rooms move to `pending_confirmation` together in one transaction; each
/// gets its own pending payment for its own amount (so ledgers and a later
/// single-room refund stay per booking), and staff review the claim once.
pub async fn create_group_bank_transfer_claim(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
) -> Result<GroupPaymentActionResponse, ApiError> {
    create_group_bank_transfer_claim_inner(pool, guest_id, group_id, None).await
}

/// Same group bank-transfer claim flow authorised and consumed via a payment-retry capability.
pub async fn create_group_bank_transfer_claim_for_capability(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
    capability_id: i64,
) -> Result<GroupPaymentActionResponse, ApiError> {
    create_group_bank_transfer_claim_inner(pool, guest_id, group_id, Some(capability_id)).await
}

async fn create_group_bank_transfer_claim_inner(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
    capability_id: Option<i64>,
) -> Result<GroupPaymentActionResponse, ApiError> {
    use crate::modules::booking_groups::repository::BookingGroupRepository;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let group = BookingGroupRepository::lock_tx(&mut tx, group_id).await?;
    if group.guest_id != guest_id {
        return Err(ApiError::NotFound("Booking not found".to_string()));
    }
    let payable = unpaid_group_rooms_tx(&mut tx, group_id).await?;
    if payable.is_empty() {
        return Err(ApiError::BadRequest(
            "This booking has nothing left to pay.".to_string(),
        ));
    }

    let reference = uuid::Uuid::new_v4().to_string();
    let method = PaymentMethod::BankTransfer.to_string();
    let mut payment_ids = Vec::new();
    let mut amount = Decimal::ZERO;
    for (booking_id, booking_number, status, due, currency) in &payable {
        PaymentRepository::lock_booking_for_payment_tx(&mut tx, *booking_id).await?;
        ensure_booking_awaiting_payment(status).map_err(|_| {
            ApiError::Conflict(format!(
                "Room booking {booking_number} is no longer awaiting payment."
            ))
        })?;
        ensure_no_active_booking_payment_tx(&mut tx, *booking_id).await?;
        super::settlement_lock::enforce_payment(&mut *tx, *booking_id, "booking", &method).await?;
        let currency = currency
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .unwrap_or(DEFAULT_CURRENCY);
        let payment_id = PaymentRepository::insert_pending_payment_tx(
            &mut tx,
            PendingPaymentValues {
                booking_id: *booking_id,
                guest_id,
                amount: *due,
                currency,
                payment_method: &method,
                payment_gateway: None,
                gateway_order_id: None,
                description: Some(
                    "Guest-submitted bank transfer claim for a multi-room booking (pending staff review)",
                ),
                created_by: None,
            },
        )
        .await?;
        sqlx::query(
            "UPDATE payments SET metadata = COALESCE(metadata, '{}'::jsonb) || \
             jsonb_build_object('booking_group_id', $2::bigint, 'group_payment_ref', $3::text, \
             'group_number', $4::text) WHERE id = $1",
        )
        .bind(payment_id)
        .bind(group_id)
        .bind(&reference)
        .bind(&group.group_number)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if crate::modules::bookings::move_booking_to_pending_confirmation_tx(&mut tx, *booking_id)
            .await?
        {
            crate::modules::bookings::record_booking_history_tx(
                &mut tx,
                *booking_id,
                Some(status),
                "pending_confirmation",
                None,
                Some("Bank transfer submitted for staff confirmation (multi-room booking)"),
                serde_json::json!({ "payment_id": payment_id, "booking_group_id": group_id }),
            )
            .await?;
        }
        payment_ids.push(payment_id);
        amount += *due;
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: None,
            action: "payment_pending_approval",
            resource_type: "booking_group",
            resource_id: Some(group_id),
            details: Some(serde_json::json!({
                "payment_ids": payment_ids,
                "amount": amount.to_string(),
                "method": "bank_transfer",
                "source": "guest_portal",
                "group_payment_ref": reference,
            })),
            ..Default::default()
        },
    )
    .await?;
    notify_bank_transfer_claim_tx(&mut tx, &group.group_number).await?;
    BookingGroupRepository::refresh_totals_tx(&mut tx, group_id).await?;
    if let Some(capability_id) = capability_id {
        let lead_payment_id = payment_ids[0];
        let spent = crate::modules::payment_retry::repository::PaymentRetryRepository::consume_tx(
            &mut tx,
            capability_id,
            lead_payment_id,
        )
        .await?;
        if !spent {
            return Err(ApiError::Conflict(
                "This payment link has already been used.".to_string(),
            ));
        }
    }
    tx.commit().await.map_err(ApiError::from)?;
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "payments");

    Ok(GroupPaymentActionResponse {
        booking_group_id: group_id,
        group_payment_ref: reference,
        payment_ids,
        amount,
        status: "pending".to_string(),
    })
}

/// Staff action: one completed payment for every room of the group that still
/// owes money. The amount is the balance of each room's billable total. A
/// caller cannot pay one room, or pay less than that balance.
///
/// A part-paid room (paid on an older basis, or whose total grew after the
/// group was paid) is charged only its balance; only an unfinished attempt
/// blocks it. A transaction reference already on another payment is refused,
/// the same global rule `record_payment` applies: one incoming payment is
/// never credited twice.
pub async fn record_group_desk_payment(
    pool: &DbPool,
    user_id: i64,
    group_id: i64,
    payment_method: &str,
    transaction_reference: Option<&str>,
    notes: Option<&str>,
) -> Result<GroupPaymentActionResponse, ApiError> {
    record_group_desk_payment_with_expected(
        pool,
        user_id,
        group_id,
        payment_method,
        transaction_reference,
        notes,
        None,
    )
    .await
}

/// Variant of [`record_group_desk_payment`] that rejects stale UI previews when
/// `expected_amount` no longer matches the current unpaid group balance.
pub async fn record_group_desk_payment_with_expected(
    pool: &DbPool,
    user_id: i64,
    group_id: i64,
    payment_method: &str,
    transaction_reference: Option<&str>,
    notes: Option<&str>,
    expected_amount: Option<Decimal>,
) -> Result<GroupPaymentActionResponse, ApiError> {
    use crate::modules::booking_groups::repository::BookingGroupRepository;

    let method = payment_method.trim();
    if method.is_empty() {
        return Err(ApiError::BadRequest(
            "A payment method is required.".to_string(),
        ));
    }
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let group = BookingGroupRepository::lock_tx(&mut tx, group_id).await?;
    let _locked_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM bookings WHERE booking_group_id = $1 ORDER BY id FOR UPDATE",
    )
    .bind(group_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    let payable = unpaid_group_rooms_tx(&mut tx, group_id).await?;
    if payable.is_empty() {
        return Err(ApiError::BadRequest(
            "This booking has nothing left to pay.".to_string(),
        ));
    }
    let total_due: Decimal = payable.iter().map(|(_, _, _, due, _)| *due).sum();
    if let Some(expected) = expected_amount {
        let tolerance = Decimal::new(5, 3); // 0.005
        if (total_due - expected).abs() > tolerance {
            return Err(ApiError::Conflict(format!(
                "Group remaining balance changed (expected {expected:.2}, current {total_due:.2}). Refresh and try again."
            )));
        }
    }
    // Every room is locked before the reference, the order `record_payment`
    // takes them in. When settling with an online channel's tender, hold back
    // front-desk charges (tourism tax / extra bed / post-booking upgrades) so
    // they stay owed for desk collection instead of being rolled into the OTA.
    let mut desk_remainder_channels: Vec<String> = Vec::new();
    let mut room_charges: Vec<(i64, String, String, Decimal)> = Vec::with_capacity(payable.len());
    for (booking_id, booking_number, status, due, _) in &payable {
        PaymentRepository::lock_booking_for_payment_tx(&mut tx, *booking_id).await?;
        ensure_booking_accepts_payment_tx(&mut tx, *booking_id).await?;
        if let Some((payment_method, status)) =
            PaymentRepository::in_flight_booking_payment_tx(&mut tx, *booking_id).await?
        {
            return Err(ApiError::Conflict(active_payment_conflict_message(
                &payment_method,
                &status,
            )));
        }
        let tender =
            super::settlement_lock::enforce_room_payment(&mut tx, *booking_id, "booking", method)
                .await?;
        let charge_amount = match &tender {
            super::settlement_lock::RoomChargeTender::Channel => {
                crate::modules::bookings::online_checkin_autopost_amount_tx(&mut tx, *booking_id)
                    .await?
                    .map(|split| split.post.min(*due))
                    .unwrap_or(Decimal::ZERO)
            }
            _ => *due,
        };
        if let super::settlement_lock::RoomChargeTender::DeskRemainder { platform } = tender
            && !desk_remainder_channels.contains(&platform)
        {
            desk_remainder_channels.push(platform);
        }
        if charge_amount > Decimal::ZERO {
            room_charges.push((
                *booking_id,
                booking_number.clone(),
                status.clone(),
                charge_amount,
            ));
        }
    }
    if room_charges.is_empty() {
        return Err(ApiError::BadRequest(
            "Online channel room charges are already settled; collect remaining desk charges (such as tourism tax) with a desk payment method."
                .to_string(),
        ));
    }
    let today = crate::core::db::hotel_today(&mut *tx).await?;
    PaymentRepository::ensure_business_date_open_tx(&mut tx, today).await?;
    let transaction_reference = transaction_reference
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(transaction_reference) = transaction_reference {
        PaymentRepository::lock_transaction_references_tx(&mut tx, &[transaction_reference])
            .await?;
        let existing =
            PaymentRepository::list_keyed_reference_payments_tx(&mut tx, transaction_reference)
                .await?;
        if let Some(owner) = existing.first() {
            return Err(PaymentRepository::transaction_reference_conflict_tx(
                &mut tx,
                owner.booking_id,
                payable[0].0,
            )
            .await);
        }
    }

    let reference = uuid::Uuid::new_v4().to_string();
    let mut payment_ids = Vec::new();
    let mut award_targets: Vec<(i64, i64)> = Vec::new();
    let mut amount = Decimal::ZERO;
    let mut confirmed_rooms = Vec::new();
    for (booking_id, booking_number, status, due) in &room_charges {
        let request = RecordPaymentRequest {
            booking_id: *booking_id,
            amount: 0.0,
            payment_method: method.to_string(),
            payment_type: Some("booking".to_string()),
            transaction_reference: transaction_reference.map(str::to_string),
            notes: notes.map(str::to_string),
            payment_date: None,
            idempotency_key: format!("group-desk-{reference}-{booking_id}"),
        };
        let row =
            PaymentRepository::insert_payment(&mut *tx, user_id, &request, *due, "booking", None)
                .await?;
        sqlx::query(
            "UPDATE payments SET metadata = COALESCE(metadata, '{}'::jsonb) || \
             jsonb_build_object('booking_group_id', $2::bigint, 'group_payment_ref', $3::text, \
             'group_number', $4::text, 'source', 'staff_group') WHERE id = $1",
        )
        .bind(row.id)
        .bind(group_id)
        .bind(&reference)
        .bind(&group.group_number)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        recompute_payment_status_tx(&mut tx, *booking_id).await?;
        PaymentRepository::refresh_booking_invoice_settlement_tx(&mut tx, *booking_id).await?;
        let confirmed = crate::modules::bookings::confirm_booking_tx(&mut tx, *booking_id).await?;
        if confirmed {
            crate::modules::bookings::record_booking_history_tx(
                &mut tx,
                *booking_id,
                Some(status),
                "confirmed",
                Some(user_id),
                Some("Group paid in full at the desk"),
                serde_json::json!({ "payment_id": row.id, "booking_group_id": group_id }),
            )
            .await?;
            confirmed_rooms.push((*booking_id, row.id));
        }
        payment_ids.push(row.id);
        award_targets.push((*booking_id, row.id));
        amount += *due;
        let _ = booking_number;
    }
    let mut audit_details = serde_json::json!({
        "payment_ids": payment_ids,
        "amount": amount.to_string(),
        "method": method,
        "source": "staff_group",
        "group_payment_ref": reference,
    });
    if !desk_remainder_channels.is_empty()
        && let Some(obj) = audit_details.as_object_mut()
    {
        obj.insert(
            "settlement".to_string(),
            serde_json::json!("desk_remainder"),
        );
        obj.insert(
            "channels".to_string(),
            serde_json::json!(desk_remainder_channels),
        );
        if desk_remainder_channels.len() == 1 {
            obj.insert(
                "channel".to_string(),
                serde_json::json!(desk_remainder_channels[0]),
            );
        }
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "payment_recorded",
            resource_type: "booking_group",
            resource_id: Some(group_id),
            details: Some(audit_details),
            ..Default::default()
        },
    )
    .await?;
    BookingGroupRepository::refresh_totals_tx(&mut tx, group_id).await?;
    tx.commit().await.map_err(ApiError::from)?;

    for (award_booking_id, award_payment_id) in award_targets {
        if let Err(err) = crate::modules::loyalty::service::award_eligible_booking_points(
            pool,
            award_booking_id,
            Some(award_payment_id),
            Some(user_id),
        )
        .await
        {
            log::warn!(
                "Loyalty award skipped after group payment {} for booking {}: {}",
                award_payment_id,
                award_booking_id,
                err
            );
        }
    }

    for (booking_id, payment_id) in confirmed_rooms {
        crate::modules::bookings::emails::try_queue_payment_confirmation_email(
            pool, booking_id, payment_id,
        )
        .await;
    }

    Ok(GroupPaymentActionResponse {
        booking_group_id: group_id,
        group_payment_ref: reference,
        payment_ids,
        amount,
        status: "completed".to_string(),
    })
}

async fn reject_payment_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    actor_user_id: Option<i64>,
    payment_id: i64,
    reason: &str,
) -> Result<bool, ApiError> {
    PaymentRepository::lock_booking_for_payment_tx(tx, booking_id).await?;
    let status = PaymentRepository::lock_payment_status_tx(tx, payment_id, booking_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if status != "pending" {
        return Err(ApiError::BadRequest(
            "Payment is no longer pending.".to_string(),
        ));
    }
    // A staff reviewer must not reject a claim once the booking has moved on
    // by hand (confirmed, checked in, ...): the guest would be told their
    // payment failed while the booking stays confirmed and unpaid. Returning
    // here drops the transaction, so nothing changes and no mail is queued.
    // The automated expiry sweeps (`actor_user_id == None`) keep their
    // existing behaviour.
    if actor_user_id.is_some() {
        let booking_status =
            PaymentRepository::booking_status_for_payment_tx(tx, booking_id).await?;
        if let Some(message) = staff_reject_block_reason(&booking_status) {
            return Err(ApiError::Conflict(message));
        }
    }
    let rejected =
        PaymentRepository::mark_payment_rejected_tx(tx, payment_id, actor_user_id, reason).await?;
    if rejected.is_none() {
        return Err(ApiError::BadRequest(
            "Payment is no longer pending.".to_string(),
        ));
    }

    let reset_to_payment =
        crate::modules::bookings::move_booking_to_pending_payment_tx(tx, booking_id).await?;
    if reset_to_payment {
        crate::modules::bookings::record_booking_history_tx(
            tx,
            booking_id,
            Some("pending_confirmation"),
            "pending_payment",
            actor_user_id,
            Some("Payment claim rejected; awaiting another payment"),
            serde_json::json!({ "payment_id": payment_id }),
        )
        .await?;
    }

    AuditLog::log_event_tx(
        tx,
        AuditEvent {
            user_id: actor_user_id,
            action: "payment_rejected",
            resource_type: "payment",
            resource_id: Some(payment_id),
            details: Some(serde_json::json!({
                "booking_id": booking_id,
                "reason": reason,
            })),
            ..Default::default()
        },
    )
    .await?;
    Ok(reset_to_payment)
}

// ---------------------------------------------------------------------------
// Group (multi-room) PayPal checkout
// ---------------------------------------------------------------------------
//
// One PayPal order pays for every unpaid room of a group. Locally each room
// still gets its own pending PayPal payment for its own payable amount (so
// ledgers, receipts and a later single-room refund stay per booking), all
// linked by one `group_payment_ref`. The order's `custom_id` names the LEAD
// row ("<lead_booking_id>:<lead_payment_id>") so the existing webhook parser
// still resolves it; the capture is then verified against the SUM of the
// linked rows and every row is completed in one transaction.

/// A row of a group PayPal attempt: (payment_id, booking_id, status, amount).
type GroupPaypalRow = (i64, i64, String, Decimal);

async fn group_paypal_rows<'e, E>(
    executor: E,
    reference: &str,
) -> Result<Vec<GroupPaypalRow>, ApiError>
where
    E: sqlx::Executor<'e, Database = crate::core::db::DbDatabase>,
{
    sqlx::query_as(
        "SELECT id, booking_id, COALESCE(status::text, 'pending'), amount FROM payments \
         WHERE metadata->>'group_payment_ref' = $1 AND payment_method = 'paypal' \
         ORDER BY id ASC",
    )
    .bind(reference)
    .fetch_all(executor)
    .await
    .map_err(ApiError::from)
}

/// Guest action: create ONE PayPal order for every unpaid room of a group.
pub async fn create_group_paypal_order(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
) -> Result<PaypalCreateOrderResponse, ApiError> {
    create_group_paypal_order_inner(pool, guest_id, group_id, None).await
}

/// Same group PayPal order creation authorised and consumed via a payment-retry capability.
pub async fn create_group_paypal_order_for_capability(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
    capability_id: i64,
) -> Result<PaypalCreateOrderResponse, ApiError> {
    create_group_paypal_order_inner(pool, guest_id, group_id, Some(capability_id)).await
}

async fn create_group_paypal_order_inner(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
    capability_id: Option<i64>,
) -> Result<PaypalCreateOrderResponse, ApiError> {
    use crate::modules::booking_groups::repository::BookingGroupRepository;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let group = BookingGroupRepository::lock_tx(&mut tx, group_id).await?;
    if group.guest_id != guest_id {
        return Err(ApiError::NotFound("Booking not found".to_string()));
    }
    let payable = unpaid_group_rooms_tx(&mut tx, group_id).await?;
    if payable.is_empty() {
        return Err(ApiError::BadRequest(
            "This booking has nothing left to pay.".to_string(),
        ));
    }
    let currency_of = |c: &Option<String>| {
        c.as_deref()
            .filter(|c| !c.trim().is_empty())
            .unwrap_or(DEFAULT_CURRENCY)
            .to_string()
    };
    let currency = currency_of(&payable[0].4);
    if payable.iter().any(|m| currency_of(&m.4) != currency) {
        return Err(ApiError::BadRequest(
            "Rooms in this booking use different currencies and cannot be paid together."
                .to_string(),
        ));
    }

    let reference = uuid::Uuid::new_v4().to_string();
    let method = PaymentMethod::Paypal.to_string();
    let mut rows: Vec<(i64, i64)> = Vec::new();
    let mut amount = Decimal::ZERO;
    for (booking_id, booking_number, status, due, _) in &payable {
        PaymentRepository::lock_booking_for_payment_tx(&mut tx, *booking_id).await?;
        ensure_booking_awaiting_payment(status).map_err(|_| {
            ApiError::Conflict(format!(
                "Room booking {booking_number} is no longer awaiting payment."
            ))
        })?;
        ensure_no_active_booking_payment_tx(&mut tx, *booking_id).await?;
        super::settlement_lock::enforce_payment(&mut *tx, *booking_id, "booking", &method).await?;
        let payment_id = PaymentRepository::insert_pending_payment_tx(
            &mut tx,
            PendingPaymentValues {
                booking_id: *booking_id,
                guest_id,
                amount: *due,
                currency: &currency,
                payment_method: &method,
                payment_gateway: Some("paypal"),
                gateway_order_id: None,
                description: Some("PayPal order for a multi-room booking (awaiting capture)"),
                created_by: None,
            },
        )
        .await?;
        sqlx::query(
            "UPDATE payments SET metadata = COALESCE(metadata, '{}'::jsonb) || \
             jsonb_build_object('booking_group_id', $2::bigint, 'group_payment_ref', $3::text, \
             'group_number', $4::text) WHERE id = $1",
        )
        .bind(payment_id)
        .bind(group_id)
        .bind(&reference)
        .bind(&group.group_number)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        rows.push((payment_id, *booking_id));
        amount += *due;
    }
    let (lead_payment, lead_booking) = rows[0];
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: None,
            action: "payment_created",
            resource_type: "booking_group",
            resource_id: Some(group_id),
            details: Some(serde_json::json!({
                "payment_ids": rows.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
                "amount": amount.to_string(),
                "method": "paypal",
                "source": "guest_portal",
                "group_payment_ref": reference,
            })),
            ..Default::default()
        },
    )
    .await?;
    if let Some(capability_id) = capability_id {
        let spent = crate::modules::payment_retry::repository::PaymentRetryRepository::consume_tx(
            &mut tx,
            capability_id,
            lead_payment,
        )
        .await?;
        if !spent {
            return Err(ApiError::Conflict(
                "This payment link has already been used.".to_string(),
            ));
        }
    }
    tx.commit().await.map_err(ApiError::from)?;

    let custom_id = format!("{lead_booking}:{lead_payment}");
    let order_id = match super::paypal_client::create_order(amount, &currency, &custom_id).await {
        Ok(order_id) => order_id,
        Err(error) => {
            for (payment_id, _) in &rows {
                release_failed_paypal_payment(
                    pool,
                    *payment_id,
                    "PayPal could not create an order. No payment was captured.",
                )
                .await?;
            }
            if let Some(capability_id) = capability_id {
                let _ = crate::modules::payment_retry::repository::PaymentRetryRepository::restore(
                    pool,
                    capability_id,
                    lead_payment,
                )
                .await;
            }
            return Err(error);
        }
    };
    for (payment_id, _) in &rows {
        PaymentRepository::set_payment_gateway_order(pool, *payment_id, &order_id).await?;
    }
    Ok(PaypalCreateOrderResponse {
        order_id,
        payment_id: lead_payment,
    })
}

/// Guest action: capture the group's PayPal order and, when PayPal confirms the
/// full amount, complete every room's payment in one transaction.
pub async fn capture_group_paypal_payment(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
    order_id: &str,
    payment_id: i64,
) -> Result<PaymentActionResponse, ApiError> {
    let review = PaymentRepository::get_payment_for_review(pool, payment_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    let owner: Option<(Option<i64>, i64)> = sqlx::query_as(
        "SELECT b.booking_group_id, g.guest_id FROM bookings b \
         JOIN booking_groups g ON g.id = b.booking_group_id WHERE b.id = $1",
    )
    .bind(review.booking_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;
    if owner != Some((Some(group_id), guest_id))
        || review.payment_method != PaymentMethod::Paypal.to_string()
    {
        return Err(ApiError::Forbidden(
            "Payment does not belong to this booking.".to_string(),
        ));
    }
    let reference = group_payment_ref(pool, payment_id).await?.ok_or_else(|| {
        ApiError::BadRequest("This is not a multi-room PayPal payment.".to_string())
    })?;
    let rows = group_paypal_rows(pool, &reference).await?;
    let done = || PaymentActionResponse {
        payment_id,
        status: "completed".to_string(),
        booking_status: Some("confirmed".to_string()),
    };
    if rows.iter().all(|r| r.2 == "completed") {
        return Ok(done());
    }
    if rows.iter().any(|r| r.2 != "pending" && r.2 != "processing") {
        return Err(ApiError::BadRequest(
            "This PayPal payment is no longer available for capture.".to_string(),
        ));
    }
    let Some(&(lead_payment_id, lead_booking_id, _, _)) = rows.first() else {
        return Err(ApiError::BadRequest(
            "PayPal group payment rows not found.".to_string(),
        ));
    };
    if payment_id != lead_payment_id {
        return Err(ApiError::BadRequest(
            "PayPal capture must target the lead payment of this group.".to_string(),
        ));
    }
    if order_id.is_empty()
        || order_id.len() > 64
        || !order_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(ApiError::BadRequest("Invalid PayPal order id.".to_string()));
    }
    for (id, _, _, _) in &rows {
        let stored_order_id = PaymentRepository::find_gateway_order_id(pool, *id).await?;
        if stored_order_id.as_deref() != Some(order_id) {
            return Err(ApiError::BadRequest(
                "PayPal order does not match this payment attempt.".to_string(),
            ));
        }
    }
    let mut claim_ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    claim_ids.sort_unstable();
    let mut booking_ids: Vec<i64> = rows.iter().map(|r| r.1).collect();
    booking_ids.sort_unstable();
    booking_ids.dedup();
    let mut proc_tx = pool.begin().await.map_err(ApiError::from)?;
    lock_group_of_booking_tx(&mut proc_tx, lead_booking_id).await?;
    for bk_id in &booking_ids {
        PaymentRepository::lock_booking_for_payment_tx(&mut proc_tx, *bk_id).await?;
        let status = PaymentRepository::booking_status_for_payment_tx(&mut proc_tx, *bk_id).await?;
        if matches!(status.as_str(), "voided" | "comp_void" | "no_show") {
            return Err(ApiError::Conflict(format!(
                "Booking is no longer payable (status: '{status}')."
            )));
        }
    }
    let in_flight: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM payments \
         WHERE id = ANY($1) AND status = 'processing' \
           AND processed_at IS NOT NULL \
           AND processed_at >= CURRENT_TIMESTAMP - INTERVAL '60 seconds')",
    )
    .bind(&claim_ids)
    .fetch_one(&mut *proc_tx)
    .await
    .map_err(ApiError::from)?;
    if in_flight {
        return Err(ApiError::Conflict(
            "Payment capture is already in progress. Please wait a moment and check status."
                .to_string(),
        ));
    }
    let claimed = sqlx::query(
        "UPDATE payments SET status = 'processing', processed_at = CURRENT_TIMESTAMP \
         WHERE id = ANY($1) AND status IN ('pending', 'processing')",
    )
    .bind(&claim_ids)
    .execute(&mut *proc_tx)
    .await
    .map_err(ApiError::from)?
    .rows_affected();
    if claimed as usize != claim_ids.len() {
        return Err(ApiError::BadRequest(
            "This PayPal payment is no longer available for capture.".to_string(),
        ));
    }
    proc_tx.commit().await.map_err(ApiError::from)?;
    let release_all = |reason: String| {
        let ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
        async move {
            for id in ids {
                release_failed_paypal_payment(pool, id, &reason).await?;
            }
            Ok::<(), ApiError>(())
        }
    };

    let outcome = super::paypal_client::capture_order(order_id).await?;
    if outcome.status == "PENDING" {
        AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: None,
                action: "paypal_capture_pending",
                resource_type: "booking_group",
                resource_id: Some(group_id),
                details: Some(serde_json::json!({
                    "lead_payment_id": lead_payment_id,
                    "lead_booking_id": lead_booking_id,
                    "group_payment_ref": reference,
                    "order_id": order_id,
                    "status": outcome.status,
                })),
                ..Default::default()
            },
        )
        .await?;
        return Ok(PaymentActionResponse {
            payment_id: lead_payment_id,
            status: "processing".to_string(),
            booking_status: None,
        });
    }
    if outcome.status != "COMPLETED" {
        release_all(format!(
            "PayPal returned {} before completing the payment.",
            outcome.status
        ))
        .await?;
        return Err(ApiError::BadRequest(format!(
            "PayPal payment was not completed (status: {}).",
            outcome.status
        )));
    }
    let expected_custom_id = format!("{lead_booking_id}:{lead_payment_id}");
    if outcome.custom_id.as_deref() != Some(expected_custom_id.as_str()) {
        log::error!(
            "Group PayPal capture custom_id mismatch: expected {expected_custom_id}, got {:?}",
            outcome.custom_id
        );
        // Funds are already captured at PayPal: never release/reopen the group
        // rows. Flag for staff reconciliation instead.
        AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: None,
                action: "paypal_capture_conflict",
                resource_type: "booking_group",
                resource_id: Some(group_id),
                details: Some(serde_json::json!({
                    "source": "paypal_capture",
                    "order_id": order_id,
                    "group_payment_ref": reference,
                    "expected_custom_id": expected_custom_id,
                    "actual_custom_id": outcome.custom_id,
                    "reason": "custom_id_mismatch",
                })),
                ..Default::default()
            },
        )
        .await?;
        return Err(ApiError::Conflict(
            "The captured PayPal payment reference does not match this booking group. It has been flagged for hotel staff to review — please do not pay again.".to_string(),
        ));
    }
    let expected: Decimal = rows.iter().map(|r| r.3).sum();
    let currency: String = sqlx::query_scalar(
        "SELECT COALESCE(NULLIF(TRIM(currency), ''), $2) FROM bookings WHERE id = $1",
    )
    .bind(review.booking_id)
    .bind(DEFAULT_CURRENCY)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;
    if let Err(reason) = verify_captured_amount(&outcome, expected, &currency) {
        log::error!("Group PayPal capture mismatch for ref {reference}: {reason}");
        // Settled at PayPal: never mark failed (that reopens payment and
        // invites a second charge). Leave the rows and flag for staff.
        AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: None,
                action: "paypal_capture_conflict",
                resource_type: "booking_group",
                resource_id: Some(group_id),
                details: Some(serde_json::json!({
                    "source": "paypal_capture",
                    "order_id": order_id,
                    "group_payment_ref": reference,
                    "reason": reason,
                })),
                ..Default::default()
            },
        )
        .await?;
        return Err(ApiError::Conflict(
            "The captured PayPal payment does not match this booking's payment record. It has been flagged for hotel staff to review — please do not pay again.".to_string(),
        ));
    }

    match complete_group_paypal(pool, &reference).await {
        Ok(()) => Ok(done()),
        Err(ApiError::BadRequest(reason)) => {
            // The webhook may have completed the group first.
            let now = group_paypal_rows(pool, &reference).await?;
            if now.iter().all(|r| r.2 == "completed") {
                Ok(done())
            } else {
                flag_paypal_capture_conflict(
                    pool,
                    "booking_group",
                    group_id,
                    lead_booking_id,
                    Some(order_id),
                    Some(&reference),
                    &reason,
                )
                .await?;
                Err(ApiError::Conflict(
                    "Your PayPal payment was captured, but group booking confirmation hit a state conflict. Our staff has been alerted — please do not pay again.".to_string(),
                ))
            }
        }
        Err(ApiError::Conflict(reason)) => {
            flag_paypal_capture_conflict(
                pool,
                "booking_group",
                group_id,
                lead_booking_id,
                Some(order_id),
                Some(&reference),
                &reason,
            )
            .await?;
            Err(ApiError::Conflict(
                "Your PayPal payment was captured, but group booking confirmation hit a state conflict. Our staff has been alerted — please do not pay again.".to_string(),
            ))
        }
        Err(other) => Err(other),
    }
}

/// Complete every row of a group PayPal attempt and confirm each room, in one
/// transaction under the group lock.
async fn complete_group_paypal(pool: &DbPool, reference: &str) -> Result<(), ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let rows = group_paypal_rows(&mut *tx, reference).await?;
    let Some(first) = rows.first() else {
        return Err(ApiError::BadRequest("Payment not found.".to_string()));
    };
    let group_id = lock_group_of_booking_tx(&mut tx, first.1).await?;
    for (id, booking_id, _, _) in &rows {
        complete_and_confirm_tx(&mut tx, *id, *booking_id, None, "payment_captured").await?;
    }
    if let Some(group_id) = group_id {
        crate::modules::booking_groups::repository::BookingGroupRepository::refresh_totals_tx(
            &mut tx, group_id,
        )
        .await?;
    }
    tx.commit().await.map_err(ApiError::from)?;
    for (id, booking_id, _, _) in &rows {
        if let Err(err) = crate::modules::loyalty::service::award_eligible_booking_points(
            pool,
            *booking_id,
            Some(*id),
            None,
        )
        .await
        {
            log::warn!(
                "Loyalty award skipped after group PayPal completion (booking {booking_id}, payment {id}): {err}"
            );
        }
    }
    Ok(())
}

/// Webhook `PAYMENT.CAPTURE.COMPLETED` for a group attempt (custom_id names
/// the lead row). Verifies against the sum of the linked rows.
async fn apply_webhook_group_capture_completed(
    pool: &DbPool,
    event: &PaypalWebhookEvent,
    reference: &str,
) -> Result<PaypalWebhookApplyOutcome, ApiError> {
    let rows = group_paypal_rows(pool, reference).await?;
    if !rows.is_empty() && rows.iter().all(|r| r.2 == "completed") {
        audit_paypal_webhook(
            pool,
            event,
            "paypal_webhook_duplicate",
            "Group payment already completed.",
        )
        .await?;
        return Ok(PaypalWebhookApplyOutcome::AlreadyApplied);
    }
    if rows.is_empty() || rows.iter().any(|r| r.2 != "pending" && r.2 != "processing") {
        return flag_paypal_webhook_conflict(
            pool,
            event,
            "Capture completed at PayPal but the group's local payments are not all pending.",
        )
        .await;
    }
    let expected: Decimal = rows.iter().map(|r| r.3).sum();
    let booking = GuestPortalRepository::find_booking_by_id(pool, event.booking_id).await?;
    let echoed = super::paypal_client::PaypalCaptureOutcome {
        status: "COMPLETED".to_string(),
        custom_id: None,
        captured_amount: event.captured_amount.clone(),
        captured_currency: event.captured_currency.clone(),
    };
    if let Err(reason) = verify_captured_amount(&echoed, expected, booking_currency(&booking)) {
        return flag_paypal_webhook_conflict(pool, event, &reason).await;
    }
    match complete_group_paypal(pool, reference).await {
        Ok(()) => {
            audit_paypal_webhook(
                pool,
                event,
                "paypal_webhook_applied",
                "Group capture completed; every room's payment completed and booking confirmed.",
            )
            .await?;
            Ok(PaypalWebhookApplyOutcome::Applied)
        }
        Err(ApiError::BadRequest(_)) => {
            let now = group_paypal_rows(pool, reference).await?;
            if now.iter().all(|r| r.2 == "completed") {
                audit_paypal_webhook(
                    pool,
                    event,
                    "paypal_webhook_duplicate",
                    "Group payment was completed concurrently.",
                )
                .await?;
                Ok(PaypalWebhookApplyOutcome::AlreadyApplied)
            } else {
                flag_paypal_webhook_conflict(
                    pool,
                    event,
                    "Group payment changed state concurrently with a completed capture.",
                )
                .await
            }
        }
        Err(ApiError::Conflict(reason)) => flag_paypal_webhook_conflict(pool, event, &reason).await,
        Err(other) => Err(other),
    }
}
