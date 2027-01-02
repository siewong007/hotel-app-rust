//! Communications scheduler: campaign fan-out and daily birthday vouchers.
//!
//! Campaign fan-out: campaigns whose `scheduled_at` has arrived move
//! scheduled→running, then eligible recipients are expanded in bounded
//! batches into the `email_deliveries` outbox (the worker does the actual
//! sending). Expansion is restart-safe: recipients are selected by "no
//! delivery row for this campaign yet" and inserts dedup on idempotency key.
//!
//! Birthday vouchers: once per hotel-local day, guests whose birthday is
//! today (Feb-29 birthdays are honoured on Feb-28 in non-leap years), hold a
//! live `birthday_voucher` subscription, and have not yet received this
//! year's voucher get — in ONE transaction — a voucher, an audit event, and a
//! queued email. Annual uniqueness is enforced by the partial unique index on
//! `vouchers (guest_id, source_reference)`, so retries and replicas cannot
//! double-issue.

use std::collections::HashMap;
use std::time::Duration;

use chrono::{Datelike, NaiveDate, Utc};
use serde_json::json;

use super::email_layout::{self, Cta, GuestEmail};
use super::models::{AudienceGuest, EmailCampaign, EmailTemplate};
use super::repository::{
    BirthdayTargetParams, CommunicationsRepository as Repo, DeliveryValues, OwnedDeliveryValues,
};
use super::tokens;
use super::validation::{self, html_escape};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::i18n::{self, Locale};
use crate::core::settings_cache;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;

const POLL_INTERVAL: Duration = Duration::from_secs(60);
const EXPANSION_BATCH: i64 = 200;

fn public_base_url() -> String {
    email_layout::public_base_url()
}

/// Standard per-guest variables available to campaign templates.
///
/// The `full_name` KEY is a template contract: campaigns already in the
/// database interpolate `{{full_name}}`, so it keeps its name even though the
/// value it carries is now read from `guests.nick_name`.
fn guest_vars(guest: &AudienceGuest) -> HashMap<String, String> {
    HashMap::from([
        ("first_name".to_string(), guest.first_name.clone()),
        ("full_name".to_string(), guest.nick_name.clone()),
        ("email".to_string(), guest.email.clone()),
    ])
}

pub(crate) fn unsubscribe_footer_html(guest_id: i64, locale: Locale) -> String {
    let base_url = html_escape(&public_base_url());
    match tokens::sign_unsubscribe_token(guest_id) {
        Ok(token) => format!(
            "<p style=\"font-size:12px;color:#888\"><a href=\"{}/unsubscribe/{}\">{}</a></p>",
            base_url,
            token,
            html_escape(locale.message("email.chrome.unsubscribe"))
        ),
        Err(_) => String::new(),
    }
}

/// The scheduler loop. Never returns under normal operation; multi-replica
/// deployments drive it under `core::leader::spawn_exclusive`.
pub async fn run(pool: DbPool) {
    log::info!(
        "Communications scheduler started (polling every {}s)",
        POLL_INTERVAL.as_secs()
    );
    let mut last_birthday_run: Option<NaiveDate> = None;
    loop {
        tokio::time::sleep(POLL_INTERVAL).await;

        let started = std::time::Instant::now();
        let outcome = tick_campaigns(&pool).await;
        crate::core::job_runs::record(
            &pool,
            "email_campaigns",
            outcome
                .as_ref()
                .ok()
                .map(|n| serde_json::json!({ "enqueued": n })),
            outcome.as_ref().err().map(|e| e.to_string()),
            started.elapsed(),
        )
        .await;
        if let Err(e) = &outcome {
            log::warn!("Campaign scheduler tick failed: {e}");
        }

        let started = std::time::Instant::now();
        let outcome = tick_birthdays(&pool, &mut last_birthday_run).await;
        crate::core::job_runs::record(
            &pool,
            "birthday_vouchers",
            outcome
                .as_ref()
                .ok()
                .map(|n| serde_json::json!({ "issued": n })),
            outcome.as_ref().err().map(|e| e.to_string()),
            started.elapsed(),
        )
        .await;
        match &outcome {
            Ok(issued) if *issued > 0 => {
                log::info!("Birthday scheduler issued {issued} voucher(s)")
            }
            Ok(_) => {}
            Err(e) => log::warn!("Birthday scheduler tick failed: {e}"),
        }

        let started = std::time::Instant::now();
        let outcome = tick_pre_arrival_reminders(&pool).await;
        crate::core::job_runs::record(
            &pool,
            "pre_arrival_reminders",
            outcome
                .as_ref()
                .ok()
                .map(|n| serde_json::json!({ "sent": n })),
            outcome.as_ref().err().map(|e| e.to_string()),
            started.elapsed(),
        )
        .await;
        if let Err(e) = &outcome {
            log::warn!("Pre-arrival scheduler tick failed: {e}");
        }
    }
}

// ----------------------------------------------------------------------
// Pre-arrival reminders
// ----------------------------------------------------------------------

/// Settings clamp: at least 2 hours (a reminder must be actionable) and at
/// most one week out.
fn clamped_hours_before(hours: i32) -> i32 {
    hours.clamp(2, 168)
}

/// Whole days the reminder window spans for a configured hours-before value.
fn reminder_window_days(hours_before: i32) -> i64 {
    (clamped_hours_before(hours_before) as f64 / 24.0).ceil() as i64
}

pub async fn tick_pre_arrival_reminders(pool: &DbPool) -> Result<usize, ApiError> {
    if settings_cache::get_string(pool, "pre_arrival_reminder_enabled", "false").await != "true" {
        return Ok(0);
    }
    let hours = settings_cache::get_i32(pool, "pre_arrival_reminder_hours_before", 48).await;
    let window_days = reminder_window_days(hours);
    let today = Repo::hotel_local_date(pool).await?;

    let due = Repo::due_pre_arrival_bookings(pool, today, window_days).await?;
    let season = email_layout::resolve_active_email_season(pool).await;
    let mut queued = 0;
    for booking in due {
        let locale = i18n::mail_locale(pool, booking.language_preference.as_deref()).await;
        let hotel = email_layout::hotel_display_name();
        let subject = locale.format(
            "email.preArrival.subject",
            &[("hotel", &hotel), ("booking", &booking.booking_number)],
        );
        // Deep-link into the wizard with a booking token. Without one the CTA
        // lands on the lookup page and the guest has to retype their booking
        // number and name — the reminder exists to remove that friction. The
        // token is minted for guests WITH an account too: the wizard reads the
        // booking through the booking token, not a portal session, so an
        // account holder without one cannot use it either. The token is
        // minted here but only persisted inside the dedup transaction below:
        // writing it earlier would let an overlapping leader rotate the token
        // after this email was already queued, orphaning the emailed link.
        let token = crate::modules::guest_portal::service::generate_session_token();
        let token_expires_at =
            crate::modules::guest_booking::service::anonymous_access_token_expiry(
                Utc::now(),
                booking.check_in_date,
            );
        let checkin = email_layout::absolute_url(&format!("/guest-checkin/form?token={token}"));
        let stay_in = locale.format_date(booking.check_in_date);
        let stay_out = locale.format_date(booking.check_out_date);
        let room = format!(
            "{} ({})",
            booking.room_number.as_deref().unwrap_or("-"),
            booking.room_type_name.as_deref().unwrap_or("-"),
        );
        let preheader = locale.format(
            "email.preArrival.preheader",
            &[
                ("hotel", &hotel),
                ("booking", &booking.booking_number),
                ("checkIn", &stay_in),
            ],
        );
        let vars = std::collections::HashMap::from([
            ("guest_name".to_string(), booking.guest_name.clone()),
            ("hotel_name".to_string(), hotel.clone()),
            ("booking_number".to_string(), booking.booking_number.clone()),
            (
                "room_number".to_string(),
                booking.room_number.as_deref().unwrap_or("-").to_string(),
            ),
            (
                "room_type_name".to_string(),
                booking.room_type_name.as_deref().unwrap_or("-").to_string(),
            ),
            ("check_in_date".to_string(), stay_in.clone()),
            ("check_out_date".to_string(), stay_out.clone()),
            ("checkin_url".to_string(), checkin.clone()),
        ]);
        let (subject, rendered_html, body_text) =
            super::transactional_templates::resolve_override_or_default(
                pool,
                "pre_arrival_reminder",
                locale,
                &vars,
                &preheader,
                locale.message("email.preArrival.heading"),
                Some(super::transactional_templates::OverrideCta {
                    label: locale.message("email.preArrival.cta"),
                    url: &checkin,
                }),
                || {
                    let details = email_layout::details_table(&[
                        (
                            locale.message("email.labels.booking"),
                            &booking.booking_number,
                        ),
                        (locale.message("email.labels.room"), &room),
                        (locale.message("email.labels.checkIn"), &stay_in),
                        (locale.message("email.labels.checkOut"), &stay_out),
                    ]);
                    let inner_html = format!(
                        "<p>{}</p><p>{}</p>{}<p>{}</p>",
                        locale.format(
                            "email.greeting",
                            &[("name", &html_escape(&booking.guest_name))]
                        ),
                        locale.format(
                            "email.preArrival.bodyHtml",
                            &[
                                ("booking", &html_escape(&booking.booking_number)),
                                ("checkIn", &html_escape(&stay_in)),
                            ],
                        ),
                        details,
                        locale.message("email.preArrival.checkInNote"),
                    );
                    let inner_text = locale.format(
                        "email.preArrival.bodyText",
                        &[
                            ("name", &booking.guest_name),
                            ("booking", &booking.booking_number),
                            ("checkIn", &stay_in),
                            ("room", &room),
                            ("checkOut", &stay_out),
                        ],
                    );
                    let rendered = email_layout::render_with_season(
                        GuestEmail {
                            locale,
                            preheader: &preheader,
                            heading: locale.message("email.preArrival.heading"),
                            inner_html: &inner_html,
                            inner_text: &inner_text,
                            cta: Some(Cta {
                                label: locale.message("email.preArrival.cta"),
                                url: &checkin,
                            }),
                        },
                        season.as_deref(),
                    );
                    (subject, rendered.html, rendered.text)
                },
            )
            .await;
        let footer = unsubscribe_footer_html(booking.guest_id, locale);
        let body_html = format!("{rendered_html}{footer}");

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let Some(_delivery_id) = Repo::insert_delivery_tx(
            &mut tx,
            DeliveryValues {
                campaign_id: None,
                kind: "pre_arrival_reminder",
                guest_id: booking.guest_id,
                topic: "pre_arrival_reminder",
                recipient_email: &booking.guest_email,
                subject: &subject,
                body_html: &body_html,
                body_text: Some(&body_text),
                voucher_id: None,
                idempotency_key: &format!("pre-arrival:{}", booking.id),
            },
        )
        .await?
        else {
            // Another leader already queued this reminder — rolling back also
            // abandons our token write, so the token embedded in the queued
            // email stays the live one.
            continue;
        };
        crate::modules::guest_portal::repository::GuestPortalRepository::update_precheckin_token_tx(
            &mut tx,
            booking.id,
            &token,
            token_expires_at,
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;
        queued += 1;
    }
    Ok(queued)
}

// ----------------------------------------------------------------------
// Campaign fan-out
// ----------------------------------------------------------------------

pub async fn tick_campaigns(pool: &DbPool) -> Result<usize, ApiError> {
    let mut expanded = 0;
    for campaign in Repo::due_scheduled_campaigns(pool).await? {
        if !Repo::mark_campaign_running(pool, campaign.id).await? {
            continue; // another instance won the transition
        }
        expanded += expand_campaign(pool, &campaign).await?;
    }
    // A leader that died mid-expansion leaves the campaign 'running' with a
    // partial audience. Re-expansion is idempotent — audience_batch skips
    // guests that already have a delivery row.
    for campaign in Repo::stale_running_campaigns(pool).await? {
        expanded += expand_campaign(pool, &campaign).await?;
    }
    Ok(expanded)
}

fn campaign_body_for_guest_with_template(
    campaign: &EmailCampaign,
    template: Option<&EmailTemplate>,
    guest: &AudienceGuest,
    locale: Locale,
) -> Result<String, ApiError> {
    let rendered = match template {
        Some(template) => validation::render_template(
            &template.body_html,
            &guest_vars(guest),
            &template.variables,
        )?,
        None => campaign.body_html.clone(),
    };
    let sanitized = validation::sanitize_email_html(&rendered);
    Ok(format!(
        "{sanitized}{}",
        unsubscribe_footer_html(guest.id, locale)
    ))
}

async fn expand_campaign(pool: &DbPool, campaign: &EmailCampaign) -> Result<usize, ApiError> {
    // Resolve the segment once per expansion — the live rules apply at send
    // time; a deleted/inactive segment fails closed to zero recipients.
    let scope =
        crate::modules::segments::service::audience_scope_for(pool, campaign.segment_id).await?;
    let mut cached_template: Option<EmailTemplate> = None;
    let mut locale_cache: HashMap<Option<String>, Locale> = HashMap::new();
    let mut total = 0;
    loop {
        let batch =
            Repo::audience_batch(pool, &campaign.topic, campaign.id, &scope, EXPANSION_BATCH)
                .await?;
        if batch.is_empty() {
            break;
        }
        if let Some(template_id) = campaign.template_id
            && cached_template.is_none()
        {
            let template = Repo::get_template(pool, template_id)
                .await?
                .ok_or_else(|| ApiError::NotFound("Campaign template not found".to_string()))?;
            cached_template = Some(template);
        }

        let mut deliveries = Vec::with_capacity(batch.len());
        for guest in &batch {
            let locale = if let Some(cached) = locale_cache.get(&guest.language_preference) {
                *cached
            } else {
                let resolved = i18n::mail_locale(pool, guest.language_preference.as_deref()).await;
                locale_cache.insert(guest.language_preference.clone(), resolved);
                resolved
            };
            let body_html = campaign_body_for_guest_with_template(
                campaign,
                cached_template.as_ref(),
                guest,
                locale,
            )?;
            deliveries.push(OwnedDeliveryValues {
                campaign_id: Some(campaign.id),
                kind: "campaign".to_string(),
                guest_id: guest.id,
                topic: campaign.topic.clone(),
                recipient_email: guest.email.clone(),
                subject: campaign.subject.clone(),
                body_html,
                body_text: campaign.body_text.clone(),
                voucher_id: None,
                idempotency_key: format!("campaign:{}:guest:{}", campaign.id, guest.id),
            });
        }

        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        Repo::insert_deliveries_batch_tx(&mut tx, &deliveries).await?;
        tx.commit().await.map_err(ApiError::from)?;
        total += deliveries.len();
    }
    Repo::refresh_campaign_total(pool, campaign.id).await?;
    // A campaign with zero recipients completes immediately once running.
    Repo::complete_campaign_if_done(pool, campaign.id).await?;
    log::info!("Campaign {} expanded to {total} recipient(s)", campaign.id);
    Ok(total)
}

// ----------------------------------------------------------------------
// Birthday vouchers
// ----------------------------------------------------------------------

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Month/day pairs honoured today. On Feb 28 of a non-leap year this also
/// covers Feb-29 birthdays (recommended default policy).
fn birthday_match_pairs(today: NaiveDate) -> ((i32, i32), (i32, i32)) {
    let primary = (today.month() as i32, today.day() as i32);
    if today.month() == 2 && today.day() == 28 && !is_leap_year(today.year()) {
        (primary, (2, 29))
    } else {
        (primary, primary)
    }
}

pub async fn tick_birthdays(
    pool: &DbPool,
    last_run: &mut Option<NaiveDate>,
) -> Result<usize, ApiError> {
    if settings_cache::get_string(pool, "birthday_voucher_enabled", "false").await != "true" {
        return Ok(0);
    }
    let today = Repo::hotel_local_date(pool).await?;
    if *last_run == Some(today) {
        return Ok(0);
    }

    let promotion_id = settings_cache::get_i32(pool, "birthday_promotion_id", 0).await as i64;
    if promotion_id <= 0 {
        log::warn!("Birthday vouchers enabled but 'birthday_promotion_id' is not configured");
        *last_run = Some(today);
        return Ok(0);
    }
    match Repo::promotion_status(pool, promotion_id).await? {
        Some(status) if status == "published" => {}
        Some(status) => {
            log::warn!(
                "Birthday promotion {promotion_id} is '{status}', not 'published'; skipping issuance"
            );
            *last_run = Some(today);
            return Ok(0);
        }
        None => {
            log::warn!("Birthday promotion {promotion_id} does not exist; skipping issuance");
            *last_run = Some(today);
            return Ok(0);
        }
    }
    let expiry_days =
        settings_cache::get_positive_i32(pool, "birthday_voucher_expiry_days", 30).await as i64;
    let promotion_name = Repo::promotion_name(pool, promotion_id).await?;
    let hotel_name = settings_cache::get_string(pool, "hotel_name", "our hotel").await;
    let source_reference = format!("birthday:{}", today.year());
    let ((m1, d1), (m2, d2)) = birthday_match_pairs(today);

    let mut issued = 0;
    'batches: loop {
        let targets = Repo::birthday_targets(
            pool,
            BirthdayTargetParams {
                month1: m1,
                day1: d1,
                month2: m2,
                day2: d2,
                source_reference: &source_reference,
                promotion_id,
                limit: EXPANSION_BATCH,
            },
        )
        .await?;
        if targets.is_empty() {
            break;
        }
        let mut batch_issued = 0;
        for guest in &targets {
            match issue_birthday_voucher(
                pool,
                guest,
                promotion_id,
                promotion_name.as_deref(),
                &hotel_name,
                expiry_days,
                &source_reference,
            )
            .await?
            {
                BirthdayIssueOutcome::Issued => {
                    issued += 1;
                    batch_issued += 1;
                }
                BirthdayIssueOutcome::SkippedGuestConflict => {}
                BirthdayIssueOutcome::CapacityExhausted => break 'batches,
            }
        }
        if batch_issued == 0 {
            break;
        }
    }
    *last_run = Some(today);
    Ok(issued)
}

enum BirthdayIssueOutcome {
    Issued,
    SkippedGuestConflict,
    CapacityExhausted,
}

/// One transaction per guest: voucher + audit + queued email. If the voucher
/// insert conflicts (already issued this year, or this promotion already gave
/// this guest a voucher in a previous year), nothing is written.
async fn issue_birthday_voucher(
    pool: &DbPool,
    guest: &AudienceGuest,
    promotion_id: i64,
    promotion_name: Option<&str>,
    hotel_name: &str,
    expiry_days: i64,
    source_reference: &str,
) -> Result<BirthdayIssueOutcome, ApiError> {
    let expires_at = Utc::now() + chrono::Duration::days(expiry_days);
    let locale = i18n::mail_locale(pool, guest.language_preference.as_deref()).await;
    let season = email_layout::resolve_active_email_season(pool).await;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if !crate::modules::promotions::repository::PromotionRepository::reserve_claim_capacity(
        &mut tx,
        promotion_id,
    )
    .await?
    {
        tx.rollback().await.map_err(ApiError::from)?;
        log::warn!(
            "Birthday promotion {promotion_id} has no remaining claim capacity or is closed; \
             stopping birthday issuance at guest {}",
            guest.id
        );
        return Ok(BirthdayIssueOutcome::CapacityExhausted);
    }
    let code =
        crate::modules::promotions::service::allocate_voucher_code_tx(&mut tx, Some("BDY")).await?;
    let Some(voucher_id) = Repo::insert_birthday_voucher_tx(
        &mut tx,
        promotion_id,
        guest.id,
        &code,
        expires_at,
        source_reference,
    )
    .await?
    else {
        tx.rollback().await.map_err(ApiError::from)?;
        log::warn!(
            "Birthday voucher skipped for guest {}: voucher uniqueness conflict \
             (already issued this year, or promotion {promotion_id} previously issued to this guest)",
            guest.id
        );
        return Ok(BirthdayIssueOutcome::SkippedGuestConflict);
    };

    let gift = promotion_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| locale.message("email.birthday.fallbackGift").to_string());
    let expiry_text = locale.format_date(expires_at.date_naive());
    let subject = crate::utils::sanitization::Sanitizer::sanitize_header_line(
        &locale.format("email.birthday.subject", &[("hotel", hotel_name)]),
    );
    let portal = email_layout::absolute_url("/portal");
    let preheader = locale.format("email.birthday.preheader", &[("hotel", hotel_name)]);
    let guest_full_name = crate::modules::guests::models::display_guest_name(
        &guest.first_name,
        Some(&guest.first_name),
        None,
    );
    let vars = std::collections::HashMap::from([
        ("first_name".to_string(), guest.first_name.clone()),
        ("guest_name".to_string(), guest_full_name),
        ("hotel_name".to_string(), hotel_name.to_string()),
        ("gift_name".to_string(), gift.clone()),
        ("voucher_code".to_string(), code.clone()),
        ("valid_until".to_string(), expiry_text.clone()),
        ("portal_url".to_string(), portal.clone()),
    ]);
    let (subject, rendered_html, body_text) =
        super::transactional_templates::resolve_override_or_default(
            pool,
            "birthday_voucher",
            locale,
            &vars,
            &preheader,
            locale.message("email.birthday.heading"),
            Some(super::transactional_templates::OverrideCta {
                label: locale.message("email.birthday.cta"),
                url: &portal,
            }),
            || {
                let details = email_layout::details_table(&[
                    (locale.message("email.birthday.giftLabel"), &gift),
                    (locale.message("email.birthday.codeLabel"), &code),
                    (locale.message("email.birthday.validUntil"), &expiry_text),
                ]);
                let inner_html = format!(
                    "<p>{}</p>\
                     <p>{}</p>\
                     {details}\
                     <p>{}</p>\
                     <p>{}<br>{}</p>",
                    locale.format(
                        "email.greeting",
                        &[("name", &html_escape(&guest.first_name))]
                    ),
                    locale.message("email.birthday.bodyHtml"),
                    locale.message("email.birthday.walletNote"),
                    locale.message("email.birthday.signoff"),
                    html_escape(hotel_name),
                );
                let inner_text = locale.format(
                    "email.birthday.bodyText",
                    &[
                        ("name", &guest.first_name),
                        ("gift", &gift),
                        ("code", &code),
                        ("expiry", &expiry_text),
                        ("hotel", hotel_name),
                    ],
                );
                let rendered = email_layout::render_with_season(
                    GuestEmail {
                        locale,
                        preheader: &preheader,
                        heading: locale.message("email.birthday.heading"),
                        inner_html: &inner_html,
                        inner_text: &inner_text,
                        cta: Some(Cta {
                            label: locale.message("email.birthday.cta"),
                            url: &portal,
                        }),
                    },
                    season.as_deref(),
                );
                (subject, rendered.html, rendered.text)
            },
        )
        .await;
    let body_html = format!(
        "{rendered_html}{}",
        unsubscribe_footer_html(guest.id, locale)
    );

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: None,
            action: "voucher.birthday_issued",
            resource_type: "voucher",
            resource_id: Some(voucher_id),
            details: Some(json!({
                "guest_id": guest.id,
                "promotion_id": promotion_id,
                "source_reference": source_reference,
            })),
            ..Default::default()
        },
    )
    .await?;

    Repo::insert_delivery_tx(
        &mut tx,
        DeliveryValues {
            campaign_id: None,
            kind: "birthday_voucher",
            guest_id: guest.id,
            topic: "birthday_voucher",
            recipient_email: &guest.email,
            subject: &subject,
            body_html: &body_html,
            body_text: Some(&body_text),
            voucher_id: Some(voucher_id),
            idempotency_key: &format!("{source_reference}:guest:{}", guest.id),
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(BirthdayIssueOutcome::Issued)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feb29_policy_matches_feb28_in_non_leap_years() {
        let non_leap = NaiveDate::from_ymd_opt(2026, 2, 28).unwrap();
        assert_eq!(birthday_match_pairs(non_leap), ((2, 28), (2, 29)));

        let leap_feb28 = NaiveDate::from_ymd_opt(2028, 2, 28).unwrap();
        assert_eq!(birthday_match_pairs(leap_feb28), ((2, 28), (2, 28)));

        let leap_feb29 = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();
        assert_eq!(birthday_match_pairs(leap_feb29), ((2, 29), (2, 29)));

        let ordinary = NaiveDate::from_ymd_opt(2026, 7, 15).unwrap();
        assert_eq!(birthday_match_pairs(ordinary), ((7, 15), (7, 15)));
    }

    #[test]
    fn century_leap_rules() {
        assert!(is_leap_year(2000));
        assert!(!is_leap_year(1900));
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2026));
    }

    #[test]
    fn birthday_codes_have_distinct_prefix() {
        let prefix = crate::modules::promotions::validation::normalize_voucher_prefix("bdy")
            .expect("BDY prefix should validate");
        let normalized = crate::modules::promotions::validation::normalize_voucher_code(&format!(
            "{prefix}-202612-00001"
        ))
        .expect("BDY sequence code should normalize");
        assert!(normalized.starts_with("BDY"));
        assert_eq!(normalized, "BDY20261200001");
    }

    #[test]
    fn reminder_window_spans_whole_days_from_clamped_hours() {
        // Default 48h -> 2 days; a week cap; tiny values still cover today.
        assert_eq!(reminder_window_days(48), 2);
        assert_eq!(reminder_window_days(24), 1);
        assert_eq!(reminder_window_days(168), 7);
        assert_eq!(reminder_window_days(2), 1);
        // Clamped: below the floor and above the ceiling.
        assert_eq!(reminder_window_days(0), 1);
        assert_eq!(reminder_window_days(1_000), 7);
    }
}
