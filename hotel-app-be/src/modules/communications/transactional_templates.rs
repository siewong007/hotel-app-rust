//! Catalog, compiled localized defaults, and DB override resolution for
//! transactional guest emails.
//!
//! Resolution contract:
//! - Active DB overrides are matched strictly by `(code, locale)` with
//!   `category = 'transactional' AND is_active = true`.
//! - A non-English guest locale (e.g. `ms`, `zh`, `zh-TW`) NEVER falls back
//!   to a DB override row stored under `en`; when no active override exists
//!   for `(code, locale)`, rendering immediately falls back to the compiled
//!   Rust localized default for that exact `locale`.
//! - Every override render applies variable validation, HTML-escaping inside
//!   HTML bodies, ammonia sanitization, and shared `email_layout::render` chrome.

use std::collections::HashMap;

use super::email_layout::{self, Cta, GuestEmail};
use super::models::{EmailTemplate, TemplatePreviewResponse, TransactionalTemplateCatalogEntry};
use super::repository::CommunicationsRepository as Repo;
use super::validation::{self, ALLOWED_TEMPLATE_VARIABLES};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::i18n::{Locale, SUPPORTED_LOCALES};
use crate::utils::sanitization::Sanitizer;

/// Optional call-to-action button passed by transactional call sites when
/// wrapping a DB override inside `email_layout::render`.
pub struct OverrideCta<'a> {
    pub label: &'a str,
    pub url: &'a str,
}

/// Metadata + allowed placeholders for a built-in transactional email template.
pub struct TransactionalTemplateSpec {
    pub code: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub allowed_variables: &'static [&'static str],
}

/// Complete catalog of built-in transactional email templates (11 total).
pub const TRANSACTIONAL_CATALOG: &[TransactionalTemplateSpec] = &[
    TransactionalTemplateSpec {
        code: "email_verification",
        name: "Email Verification",
        description: "Sent when a new guest portal account is registered or requests verification link re-issue.",
        allowed_variables: &["full_name", "guest_name", "hotel_name", "verify_url"],
    },
    TransactionalTemplateSpec {
        code: "booking_confirmation",
        name: "Booking Confirmation",
        description: "Sent when a reservation is confirmed by front-desk or payment settlement.",
        allowed_variables: &[
            "guest_name",
            "hotel_name",
            "booking_number",
            "room_type_name",
            "room_number",
            "check_in_date",
            "check_out_date",
            "total_amount",
            "portal_url",
        ],
    },
    TransactionalTemplateSpec {
        code: "payment_confirmed",
        name: "Payment Confirmed",
        description: "Sent after a guest payment or online bank transfer is verified and posted.",
        allowed_variables: &[
            "guest_name",
            "hotel_name",
            "booking_number",
            "amount",
            "method",
            "paid_total",
            "balance",
            "check_in_date",
            "check_out_date",
            "cta_url",
        ],
    },
    TransactionalTemplateSpec {
        code: "portal_booking_received",
        name: "Portal Booking Received",
        description: "Sent immediately when a guest creates a booking via the portal or anonymous flow.",
        allowed_variables: &[
            "guest_name",
            "hotel_name",
            "booking_number",
            "room_type_name",
            "check_in_date",
            "check_out_date",
            "total_amount",
            "cta_url",
        ],
    },
    TransactionalTemplateSpec {
        code: "room_assigned",
        name: "Room Assigned",
        description: "Sent when staff assign a physical room number to an upcoming reservation.",
        allowed_variables: &[
            "guest_name",
            "hotel_name",
            "booking_number",
            "room_number",
            "room_type_name",
            "check_in_date",
            "check_out_date",
            "portal_url",
        ],
    },
    TransactionalTemplateSpec {
        code: "checkout_receipt",
        name: "Check-out Receipt",
        description: "Sent upon check-out with final folio invoice and balance summary.",
        allowed_variables: &[
            "guest_name",
            "hotel_name",
            "booking_number",
            "invoice_number",
            "stay_range",
            "total_amount",
            "paid_total",
            "balance",
            "portal_url",
        ],
    },
    TransactionalTemplateSpec {
        code: "payment_receipt_request",
        name: "Payment Receipt Request",
        description: "Sent when staff request upload or re-upload of a bank transfer receipt.",
        allowed_variables: &[
            "guest_name",
            "hotel_name",
            "booking_number",
            "staff_message",
            "cta_url",
        ],
    },
    TransactionalTemplateSpec {
        code: "payment_rejected",
        name: "Payment Rejected",
        description: "Sent when a submitted payment or proof is declined, with optional recovery link.",
        allowed_variables: &[
            "guest_name",
            "hotel_name",
            "booking_number",
            "reason",
            "link_valid_until",
            "cta_url",
        ],
    },
    TransactionalTemplateSpec {
        code: "pre_arrival_reminder",
        name: "Pre-arrival Reminder",
        description: "Scheduled reminder sent before check-in with an online pre-arrival check-in link.",
        allowed_variables: &[
            "guest_name",
            "hotel_name",
            "booking_number",
            "room_number",
            "room_type_name",
            "check_in_date",
            "check_out_date",
            "checkin_url",
        ],
    },
    TransactionalTemplateSpec {
        code: "birthday_voucher",
        name: "Birthday Voucher",
        description: "Automated birthday reward email containing the issued promotional voucher code.",
        allowed_variables: &[
            "first_name",
            "guest_name",
            "hotel_name",
            "gift_name",
            "voucher_code",
            "valid_until",
            "portal_url",
        ],
    },
    TransactionalTemplateSpec {
        code: "post_stay_review",
        name: "Post-Stay Review",
        description: "Sent after check-out inviting guests to share feedback on their stay.",
        allowed_variables: &[
            "guest_name",
            "hotel_name",
            "booking_number",
            "room_type_name",
            "check_in_date",
            "check_out_date",
            "review_url",
            "portal_url",
        ],
    },
];

pub fn find_spec(code: &str) -> Option<&'static TransactionalTemplateSpec> {
    TRANSACTIONAL_CATALOG.iter().find(|spec| spec.code == code)
}

pub fn allowed_variables_for(code: &str) -> Option<Vec<String>> {
    find_spec(code).map(|spec| {
        spec.allowed_variables
            .iter()
            .map(|v| (*v).to_string())
            .collect()
    })
}

pub fn validate_supported_locale(raw: Option<&str>) -> Result<Locale, ApiError> {
    let tag = raw.unwrap_or("en").trim();
    if tag.is_empty() {
        return Ok(Locale::default_locale());
    }
    let canonical = SUPPORTED_LOCALES
        .iter()
        .find(|&&supported| supported.eq_ignore_ascii_case(tag))
        .copied()
        .ok_or_else(|| {
            ApiError::BadRequest(format!(
                "Unsupported template locale '{tag}'; expected one of: en, ms, zh, zh-TW"
            ))
        })?;
    Ok(Locale::parse(canonical).unwrap_or_else(Locale::default_locale))
}

/// Builds the localized compiled default `(subject, body_html, body_text, preheader, heading, cta_label)`
/// using `{{variable}}` placeholders so staff can preview or copy the default markup in Template Studio.
pub fn compiled_default_source(
    code: &str,
    locale: Locale,
) -> Option<(String, String, String, String, String, String)> {
    let hotel = "{{hotel_name}}";
    let booking = "{{booking_number}}";
    match code {
        "email_verification" => Some((
            locale.format("email.verifyEmail.subject", &[("hotel", hotel)]),
            format!(
                "<p>{}</p><p>{}</p>",
                locale.format("email.greeting", &[("name", "{{full_name}}")]),
                locale.message("email.verifyEmail.bodyHtml"),
            ),
            format!(
                "{}\n{}",
                locale.format("email.greeting", &[("name", "{{full_name}}")]),
                locale.message("email.verifyEmail.bodyText"),
            ),
            locale.format("email.verifyEmail.preheader", &[("hotel", hotel)]),
            locale.message("email.verifyEmail.heading").to_string(),
            locale.message("email.cta.verifyEmail").to_string(),
        )),
        "booking_confirmation" => Some((
            locale.format(
                "email.bookingConfirmed.subject",
                &[("hotel", hotel), ("booking", booking)],
            ),
            format!(
                "<p>{}</p><p>{}</p><p><strong>{}</strong>: {{{{room_type_name}}}} ({{{{room_number}}}})<br><strong>{}</strong>: {{{{check_in_date}}}} – {{{{check_out_date}}}}<br><strong>{}</strong>: {{{{total_amount}}}}</p><p>{}</p>",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format("email.bookingConfirmed.bodyHtml", &[("booking", booking)]),
                locale.message("email.labels.room"),
                locale.message("email.labels.stay"),
                locale.message("email.labels.total"),
                locale.message("email.bookingConfirmed.portalNote"),
            ),
            format!(
                "{}\n{}\n{}: {{{{room_type_name}}}} ({{{{room_number}}}})\n{}: {{{{check_in_date}}}} - {{{{check_out_date}}}}\n{}: {{{{total_amount}}}}\n{}",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format("email.bookingConfirmed.bodyText", &[("booking", booking)]),
                locale.message("email.labels.room"),
                locale.message("email.labels.stay"),
                locale.message("email.labels.total"),
                locale.message("email.bookingConfirmed.portalNote"),
            ),
            locale.format(
                "email.bookingConfirmed.preheader",
                &[("hotel", hotel), ("booking", booking)],
            ),
            locale.message("email.bookingConfirmed.heading").to_string(),
            locale.message("email.cta.viewBooking").to_string(),
        )),
        "payment_confirmed" => Some((
            locale.format(
                "email.paymentConfirmed.subject",
                &[("hotel", hotel), ("booking", booking)],
            ),
            format!(
                "<p>{}</p><p>{}</p><p><strong>{}</strong>: {{{{paid_total}}}}<br><strong>{}</strong>: {{{{balance}}}}<br><strong>{}</strong>: {{{{check_in_date}}}} – {{{{check_out_date}}}}</p>",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format(
                    "email.paymentConfirmed.bodyHtml",
                    &[
                        ("amount", "{{amount}}"),
                        ("method", "{{method}}"),
                        ("booking", booking),
                    ],
                ),
                locale.message("email.labels.paymentsReceived"),
                locale.message("email.labels.balance"),
                locale.message("email.labels.stay"),
            ),
            format!(
                "{}\n{}\n{}: {{{{paid_total}}}}\n{}: {{{{balance}}}}\n{}: {{{{check_in_date}}}} - {{{{check_out_date}}}}",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format(
                    "email.paymentConfirmed.bodyText",
                    &[
                        ("amount", "{{amount}}"),
                        ("method", "{{method}}"),
                        ("booking", booking),
                    ],
                ),
                locale.message("email.labels.paymentsReceived"),
                locale.message("email.labels.balance"),
                locale.message("email.labels.stay"),
            ),
            locale.format(
                "email.paymentConfirmed.preheader",
                &[("hotel", hotel), ("booking", booking)],
            ),
            locale.message("email.paymentConfirmed.heading").to_string(),
            locale.message("email.cta.viewBooking").to_string(),
        )),
        "portal_booking_received" => Some((
            locale.format(
                "email.portalBooking.pendingSubject",
                &[("hotel", hotel), ("booking", booking)],
            ),
            format!(
                "<p>{}</p><p>{}</p><p><strong>{}</strong>: {{{{room_type_name}}}}<br><strong>{}</strong>: {{{{check_in_date}}}} – {{{{check_out_date}}}}<br><strong>{}</strong>: {{{{total_amount}}}}</p><p>{}</p>",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format(
                    "email.portalBooking.pendingIntroHtml",
                    &[("booking", booking)]
                ),
                locale.message("email.labels.room"),
                locale.message("email.labels.stay"),
                locale.message("email.labels.total"),
                locale.message("email.portalBooking.payToConfirm"),
            ),
            format!(
                "{}\n{}\n\n{}",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format(
                    "email.portalBooking.pendingIntroText",
                    &[("booking", booking)]
                ),
                locale.format(
                    "email.portalBooking.detailsText",
                    &[
                        ("booking", booking),
                        ("room", "{{room_type_name}}"),
                        ("checkIn", "{{check_in_date}}"),
                        ("checkOut", "{{check_out_date}}"),
                        ("total", "{{total_amount}}"),
                    ],
                ),
            ),
            locale.format(
                "email.portalBooking.pendingPreheader",
                &[("hotel", hotel), ("booking", booking)],
            ),
            locale
                .message("email.portalBooking.pendingHeading")
                .to_string(),
            locale.message("email.cta.completePayment").to_string(),
        )),
        "room_assigned" => Some((
            locale.format(
                "email.roomAssigned.subject",
                &[
                    ("hotel", hotel),
                    ("room", "{{room_number}}"),
                    ("booking", booking),
                ],
            ),
            format!(
                "<p>{}</p><p>{}</p><p><strong>{}</strong>: {{{{booking_number}}}}<br><strong>{}</strong>: {{{{room_number}}}} ({{{{room_type_name}}}})<br><strong>{}</strong>: {{{{check_in_date}}}} – {{{{check_out_date}}}}</p><p>{}</p>",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.message("email.roomAssigned.bodyHtml"),
                locale.message("email.labels.booking"),
                locale.message("email.labels.room"),
                locale.message("email.labels.stay"),
                locale.message("email.roomAssigned.portalNote"),
            ),
            format!(
                "{}\n{}",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format(
                    "email.roomAssigned.bodyText",
                    &[
                        ("booking", booking),
                        ("room", "{{room_number}}"),
                        ("roomType", "{{room_type_name}}"),
                        ("from", "{{check_in_date}}"),
                        ("to", "{{check_out_date}}"),
                    ],
                ),
            ),
            locale.format(
                "email.roomAssigned.preheader",
                &[
                    ("room", "{{room_number}}"),
                    ("hotel", hotel),
                    ("booking", booking),
                ],
            ),
            locale.message("email.roomAssigned.heading").to_string(),
            locale.message("email.cta.viewBooking").to_string(),
        )),
        "checkout_receipt" => Some((
            locale.format(
                "email.receipt.subject",
                &[("hotel", hotel), ("booking", booking)],
            ),
            format!(
                "<p>{}</p><p>{}</p><p><strong>{}</strong>: {{{{booking_number}}}}<br><strong>{}</strong>: {{{{invoice_number}}}}<br><strong>{}</strong>: {{{{stay_range}}}}<br><strong>{}</strong>: {{{{total_amount}}}} ({{{{paid_total}}}} / {{{{balance}}}})</p><p>{}</p>",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.message("email.receipt.bodyHtml"),
                locale.message("email.labels.booking"),
                locale.message("email.labels.invoice"),
                locale.message("email.labels.stay"),
                locale.message("email.labels.total"),
                locale.message("email.receipt.portalNote"),
            ),
            locale.format(
                "email.receipt.bodyText",
                &[
                    ("name", "{{guest_name}}"),
                    ("booking", booking),
                    ("invoice", "{{invoice_number}}"),
                    ("stay", "{{stay_range}}"),
                    ("total", "{{total_amount}}"),
                    ("paid", "{{paid_total}}"),
                    ("balance", "{{balance}}"),
                ],
            ),
            locale.format(
                "email.receipt.preheader",
                &[("hotel", hotel), ("booking", booking)],
            ),
            locale.message("email.receipt.heading").to_string(),
            locale.message("email.cta.viewBooking").to_string(),
        )),
        "payment_receipt_request" => Some((
            locale.format(
                "email.receiptRequest.subject",
                &[("hotel", hotel), ("booking", booking)],
            ),
            format!(
                "<p>{}</p><p>{}</p><p>{{{{staff_message}}}}</p>",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format("email.receiptRequest.bodyHtml", &[("booking", booking)]),
            ),
            locale.format(
                "email.receiptRequest.bodyText",
                &[
                    ("name", "{{guest_name}}"),
                    ("booking", booking),
                    ("message", "{{staff_message}}"),
                ],
            ),
            locale.format(
                "email.receiptRequest.preheader",
                &[("hotel", hotel), ("booking", booking)],
            ),
            locale.message("email.receiptRequest.heading").to_string(),
            locale.message("email.cta.uploadReceipt").to_string(),
        )),
        "payment_rejected" => Some((
            locale.format(
                "email.paymentRejected.subject",
                &[("hotel", hotel), ("booking", booking)],
            ),
            format!(
                "<p>{}</p><p>{}</p><p><strong>{}</strong>: {{{{reason}}}}<br><strong>{}</strong>: {{{{link_valid_until}}}}</p>",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format("email.paymentRejected.bodyHtml", &[("booking", booking)]),
                locale.message("email.labels.reason"),
                locale.message("email.labels.linkValidUntil"),
            ),
            locale.format(
                "email.paymentRejected.bodyText",
                &[
                    ("name", "{{guest_name}}"),
                    ("booking", booking),
                    ("reason", "{{reason}}"),
                    (
                        "action",
                        locale.message("email.paymentRejected.payAgainText"),
                    ),
                    ("seal", ""),
                ],
            ),
            locale.format(
                "email.paymentRejected.preheader",
                &[("hotel", hotel), ("booking", booking)],
            ),
            locale.message("email.paymentRejected.heading").to_string(),
            locale.message("email.cta.completePayment").to_string(),
        )),
        "pre_arrival_reminder" => Some((
            locale.format(
                "email.preArrival.subject",
                &[("hotel", hotel), ("booking", booking)],
            ),
            format!(
                "<p>{}</p><p>{}</p><p><strong>{}</strong>: {{{{room_number}}}} ({{{{room_type_name}}}})<br><strong>{}</strong>: {{{{check_in_date}}}} – {{{{check_out_date}}}}</p><p>{}</p>",
                locale.format("email.greeting", &[("name", "{{guest_name}}")]),
                locale.format(
                    "email.preArrival.bodyHtml",
                    &[("booking", booking), ("checkIn", "{{check_in_date}}")],
                ),
                locale.message("email.labels.room"),
                locale.message("email.labels.stay"),
                locale.message("email.preArrival.checkInNote"),
            ),
            locale.format(
                "email.preArrival.bodyText",
                &[
                    ("name", "{{guest_name}}"),
                    ("booking", booking),
                    ("checkIn", "{{check_in_date}}"),
                    ("room", "{{room_number}} ({{room_type_name}})"),
                    ("checkOut", "{{check_out_date}}"),
                ],
            ),
            locale.format(
                "email.preArrival.preheader",
                &[
                    ("hotel", hotel),
                    ("booking", booking),
                    ("checkIn", "{{check_in_date}}"),
                ],
            ),
            locale.message("email.preArrival.heading").to_string(),
            locale.message("email.preArrival.cta").to_string(),
        )),
        "birthday_voucher" => Some((
            locale.format("email.birthday.subject", &[("hotel", hotel)]),
            format!(
                "<p>{}</p><p>{}</p><p><strong>{}</strong>: {{{{gift_name}}}}<br><strong>{}</strong>: {{{{voucher_code}}}}<br><strong>{}</strong>: {{{{valid_until}}}}</p><p>{}</p>",
                locale.format("email.greeting", &[("name", "{{first_name}}")]),
                locale.message("email.birthday.bodyHtml"),
                locale.message("email.birthday.giftLabel"),
                locale.message("email.birthday.codeLabel"),
                locale.message("email.birthday.validUntil"),
                locale.message("email.birthday.walletNote"),
            ),
            locale.format(
                "email.birthday.bodyText",
                &[
                    ("name", "{{first_name}}"),
                    ("gift", "{{gift_name}}"),
                    ("code", "{{voucher_code}}"),
                    ("expiry", "{{valid_until}}"),
                    ("hotel", hotel),
                ],
            ),
            locale.format("email.birthday.preheader", &[("hotel", hotel)]),
            locale.message("email.birthday.heading").to_string(),
            locale.message("email.birthday.cta").to_string(),
        )),
        "post_stay_review" => Some(match locale.as_str() {
            "ms" => (
                "Bagaimana penginapan anda di {{hotel_name}}? · {{booking_number}}".to_string(),
                "<p>Salam sejahtera {{guest_name}},</p><p>Terima kasih kerana memilih <strong>{{hotel_name}}</strong> untuk penginapan anda baru-baru ini (<strong>{{booking_number}}</strong>, {{room_type_name}}, {{check_in_date}} – {{check_out_date}}).</p><p>Kami amat menghargai maklum balas anda untuk membantu kami meningkatkan perkhidmatan kami.</p>".to_string(),
                "Salam sejahtera {{guest_name}},\nTerima kasih kerana memilih {{hotel_name}} untuk penginapan anda ({{booking_number}}, {{room_type_name}}, {{check_in_date}} - {{check_out_date}}).\nKongsi ulasan anda di: {{review_url}}".to_string(),
                "Kongsi ulasan ringkas tentang penginapan {{booking_number}} anda di {{hotel_name}}.".to_string(),
                "Terima kasih kerana menginap bersama kami".to_string(),
                "Tulis ulasan".to_string(),
            ),
            "zh" => (
                "您在{{hotel_name}}的入住体验如何？· {{booking_number}}".to_string(),
                "<p>尊敬的 {{guest_name}}：</p><p>感谢您近期选择入住<strong>{{hotel_name}}</strong>（预订号：<strong>{{booking_number}}</strong>，{{room_type_name}}，{{check_in_date}} – {{check_out_date}}）。</p><p>我们非常期待您的宝贵反馈，您的意见将帮助我们持续提升服务品质。</p>".to_string(),
                "尊敬的 {{guest_name}}：\n感谢您近期选择入住{{hotel_name}}（预订号：{{booking_number}}，{{room_type_name}}，{{check_in_date}} - {{check_out_date}}）。\n欢迎在此分享您的评价：{{review_url}}".to_string(),
                "诚邀您对近期在{{hotel_name}}的住宿（{{booking_number}}）分享评价。".to_string(),
                "感谢您的入住".to_string(),
                "撰写评价".to_string(),
            ),
            "zh-TW" => (
                "您在{{hotel_name}}的住宿體驗如何？· {{booking_number}}".to_string(),
                "<p>親愛的 {{guest_name}} 您好：</p><p>感謝您近期選擇入住<strong>{{hotel_name}}</strong>（預訂編號：<strong>{{booking_number}}</strong>，{{room_type_name}}，{{check_in_date}} – {{check_out_date}}）。</p><p>我們非常期待您的寶貴意見，您的回饋將協助我們持續提升服務品質。</p>".to_string(),
                "親愛的 {{guest_name}} 您好：\n感謝您近期選擇入住{{hotel_name}}（預訂編號：{{booking_number}}，{{room_type_name}}，{{check_in_date}} - {{check_out_date}}）。\n歡迎在此分享您的評價：{{review_url}}".to_string(),
                "誠邀您對近期在{{hotel_name}}的住宿（{{booking_number}}）分享評價。".to_string(),
                "感謝您的入住".to_string(),
                "填寫評價".to_string(),
            ),
            _ => (
                "How was your stay at {{hotel_name}}? · {{booking_number}}".to_string(),
                "<p>Dear {{guest_name}},</p><p>Thank you for choosing <strong>{{hotel_name}}</strong> for your recent stay (<strong>{{booking_number}}</strong>, {{room_type_name}}, {{check_in_date}} – {{check_out_date}}).</p><p>We would love to hear about your experience. Your feedback helps us serve you better.</p>".to_string(),
                "Dear {{guest_name}},\nThank you for choosing {{hotel_name}} for your recent stay ({{booking_number}}, {{room_type_name}}, {{check_in_date}} - {{check_out_date}}).\nWe would love to hear about your experience. Please share your review at: {{review_url}}".to_string(),
                "Share a quick review of your recent stay {{booking_number}} at {{hotel_name}}.".to_string(),
                "Thank you for staying with us".to_string(),
                "Leave a review".to_string(),
            ),
        }),
        _ => None,
    }
}

pub fn catalog_for_locale(locale: Locale) -> Vec<TransactionalTemplateCatalogEntry> {
    TRANSACTIONAL_CATALOG
        .iter()
        .filter_map(|spec| {
            let (subject, body_html, body_text, _, _, _) =
                compiled_default_source(spec.code, locale)?;
            Some(TransactionalTemplateCatalogEntry {
                code: spec.code.to_string(),
                name: spec.name.to_string(),
                description: spec.description.to_string(),
                locale: locale.as_str().to_string(),
                allowed_variables: spec
                    .allowed_variables
                    .iter()
                    .map(|v| (*v).to_string())
                    .collect(),
                default_subject: subject,
                default_body_html: body_html,
                default_body_text: body_text,
            })
        })
        .collect()
}

pub fn sample_vars(locale: Locale) -> HashMap<String, String> {
    let hotel = email_layout::hotel_display_name();
    let portal = email_layout::absolute_url("/portal");
    let verify_url = email_layout::absolute_url("/verify-email?token=sample-token");
    let checkin_url = email_layout::absolute_url("/guest-checkin/form?token=sample-token");
    let check_in = chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap_or_default();
    let check_out = chrono::NaiveDate::from_ymd_opt(2026, 6, 17).unwrap_or_default();
    let stay_in = locale.format_date(check_in);
    let stay_out = locale.format_date(check_out);

    HashMap::from([
        ("first_name".to_string(), "Amina".to_string()),
        ("full_name".to_string(), "Amina binti Salleh".to_string()),
        ("guest_name".to_string(), "Amina binti Salleh".to_string()),
        ("email".to_string(), "amina@example.com".to_string()),
        ("hotel_name".to_string(), hotel),
        ("booking_number".to_string(), "BK-2026-0142".to_string()),
        ("room_type_name".to_string(), "Deluxe King".to_string()),
        ("room_number".to_string(), "302".to_string()),
        ("check_in_date".to_string(), stay_in.clone()),
        ("check_out_date".to_string(), stay_out.clone()),
        ("stay_range".to_string(), format!("{stay_in} – {stay_out}")),
        ("total_amount".to_string(), "MYR 420.00".to_string()),
        ("amount".to_string(), "MYR 210.00".to_string()),
        ("method".to_string(), "Bank Transfer".to_string()),
        ("paid_total".to_string(), "MYR 210.00".to_string()),
        ("balance".to_string(), "MYR 210.00".to_string()),
        ("invoice_number".to_string(), "INV-2026-0088".to_string()),
        ("portal_url".to_string(), portal.clone()),
        (
            "review_url".to_string(),
            email_layout::absolute_url("/portal/review"),
        ),
        ("cta_url".to_string(), portal.clone()),
        ("verify_url".to_string(), verify_url),
        ("checkin_url".to_string(), checkin_url),
        (
            "staff_message".to_string(),
            "Please upload a clearer photo showing the transaction reference number.".to_string(),
        ),
        (
            "reason".to_string(),
            "Transfer slip amount did not match booking deposit.".to_string(),
        ),
        (
            "link_valid_until".to_string(),
            format!("{stay_in}, 23:59 UTC"),
        ),
        ("gift_name".to_string(), "15% Birthday Discount".to_string()),
        ("voucher_code".to_string(), "BDAY-AMINA26".to_string()),
        ("valid_until".to_string(), stay_out),
        (
            "unsubscribe_url".to_string(),
            email_layout::absolute_url("/communications/unsubscribe/sample"),
        ),
    ])
}

/// Resolves an active DB override strictly for `(code, locale.as_str())`.
/// Falls back directly to `fallback()` when no active override row exists for that
/// exact `(code, locale)` or when template rendering fails.
#[allow(clippy::too_many_arguments)]
pub async fn resolve_override_or_default<F>(
    pool: &DbPool,
    code: &str,
    locale: Locale,
    vars: &HashMap<String, String>,
    preheader: &str,
    heading: &str,
    cta: Option<OverrideCta<'_>>,
    fallback: F,
) -> (String, String, String)
where
    F: FnOnce() -> (String, String, String),
{
    let override_tpl = match Repo::get_active_transactional_template(pool, code, locale.as_str())
        .await
    {
        Ok(Some(tpl)) => tpl,
        Ok(None) => return fallback(),
        Err(error) => {
            log::warn!(
                "Failed loading transactional template override '{code}' ({}); using compiled default: {error}",
                locale.as_str()
            );
            return fallback();
        }
    };

    let season = if code == "email_verification" {
        None
    } else {
        email_layout::resolve_active_email_season(pool).await
    };
    match render_override_template_with_season(
        &override_tpl,
        locale,
        vars,
        preheader,
        heading,
        cta,
        season.as_deref(),
    ) {
        Ok(rendered) => rendered,
        Err(error) => {
            log::warn!(
                "Transactional template override '{code}' ({}) failed to render; falling back to compiled default: {error}",
                locale.as_str()
            );
            fallback()
        }
    }
}

pub fn render_override_template(
    tpl: &EmailTemplate,
    locale: Locale,
    vars: &HashMap<String, String>,
    preheader: &str,
    heading: &str,
    cta: Option<OverrideCta<'_>>,
) -> Result<(String, String, String), ApiError> {
    render_override_template_with_season(tpl, locale, vars, preheader, heading, cta, None)
}

pub fn render_override_template_with_season(
    tpl: &EmailTemplate,
    locale: Locale,
    vars: &HashMap<String, String>,
    preheader: &str,
    heading: &str,
    cta: Option<OverrideCta<'_>>,
    season: Option<&str>,
) -> Result<(String, String, String), ApiError> {
    let allowed = allowed_variables_for(&tpl.code).unwrap_or_else(|| tpl.variables.clone());
    let raw_subject = validation::render_template_plain(&tpl.subject, vars, &allowed)?;
    let subject = Sanitizer::sanitize_header_line(&raw_subject);
    if subject.is_empty() {
        return Err(ApiError::BadRequest(
            "Rendered template subject is empty".to_string(),
        ));
    }

    let rendered_html = validation::render_template(&tpl.body_html, vars, &allowed)?;
    let sanitized_inner_html = validation::sanitize_email_html(&rendered_html);
    if sanitized_inner_html.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "Rendered template body_html is empty".to_string(),
        ));
    }

    let rendered_text = match tpl
        .body_text
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        Some(text_tpl) => validation::render_template_plain(text_tpl, vars, &allowed)?,
        None => strip_html_tags(&sanitized_inner_html),
    };

    let rendered = email_layout::render_with_season(
        GuestEmail {
            locale,
            preheader,
            heading,
            inner_html: &sanitized_inner_html,
            inner_text: &rendered_text,
            cta: cta.map(|c| Cta {
                label: c.label,
                url: c.url,
            }),
        },
        season,
    );
    Ok((subject, rendered.html, rendered.text))
}

/// Renders a template draft (transactional or campaign) with sample variables for studio preview.
pub fn preview_template_draft(
    code: &str,
    category: &str,
    locale: Locale,
    subject_tpl: &str,
    body_html_tpl: &str,
    body_text_tpl: Option<&str>,
    requested_variables: Option<&[String]>,
) -> Result<TemplatePreviewResponse, ApiError> {
    let vars = sample_vars(locale);
    let subject_clean = validation::sanitize_required_header_line(subject_tpl, "subject", 1, 255)?;
    let body_clean = validation::validate_body_without_header_drop(body_html_tpl)?;

    if category == "transactional" {
        let allowed = allowed_variables_for(code).ok_or_else(|| {
            ApiError::BadRequest(format!("Unknown transactional template code '{code}'"))
        })?;
        let subject = Sanitizer::sanitize_header_line(&validation::render_template_plain(
            &subject_clean,
            &vars,
            &allowed,
        )?);
        let rendered_inner = validation::render_template(&body_clean, &vars, &allowed)?;
        let sanitized_inner = validation::sanitize_email_html(&rendered_inner);
        let rendered_text = match body_text_tpl.map(str::trim).filter(|t| !t.is_empty()) {
            Some(text_tpl) => validation::render_template_plain(text_tpl, &vars, &allowed)?,
            None => strip_html_tags(&sanitized_inner),
        };
        let (_, _, _, default_preheader, default_heading, cta_label) =
            compiled_default_source(code, locale).ok_or_else(|| {
                ApiError::BadRequest(format!("Unknown transactional template code '{code}'"))
            })?;
        let preheader = validation::render_template_plain(&default_preheader, &vars, &allowed)
            .unwrap_or(default_preheader);
        let cta_url = vars
            .get("cta_url")
            .map(String::as_str)
            .unwrap_or("http://localhost:3000/portal");
        let rendered = email_layout::render(GuestEmail {
            locale,
            preheader: &preheader,
            heading: &default_heading,
            inner_html: &sanitized_inner,
            inner_text: &rendered_text,
            cta: Some(Cta {
                label: &cta_label,
                url: cta_url,
            }),
        });
        return Ok(TemplatePreviewResponse {
            subject,
            body_html: rendered.html,
            body_text: Some(rendered.text),
        });
    }

    let allowed: Vec<String> = match requested_variables {
        Some(list) if !list.is_empty() => {
            for v in list {
                if !ALLOWED_TEMPLATE_VARIABLES.contains(&v.as_str()) {
                    return Err(ApiError::BadRequest(format!(
                        "Invalid or unsupported template variable name: {v}"
                    )));
                }
            }
            list.to_vec()
        }
        _ => ALLOWED_TEMPLATE_VARIABLES
            .iter()
            .map(|v| (*v).to_string())
            .collect(),
    };
    let subject = Sanitizer::sanitize_header_line(&validation::render_template_plain(
        &subject_clean,
        &vars,
        &allowed,
    )?);
    let rendered_html = validation::render_template(&body_clean, &vars, &allowed)?;
    let sanitized_html = validation::sanitize_email_html(&rendered_html);
    let rendered_text = match body_text_tpl.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text_tpl) => Some(validation::render_template_plain(
            text_tpl, &vars, &allowed,
        )?),
        None => Some(strip_html_tags(&sanitized_html)),
    };
    Ok(TemplatePreviewResponse {
        subject,
        body_html: sanitized_html,
        body_text: rendered_text,
    })
}

/// Renders an active DB transactional override OR its compiled localized default for test-send.
pub async fn render_transactional_for_test_send(
    pool: &DbPool,
    code: &str,
    locale: Locale,
) -> Result<(String, String, String), ApiError> {
    if find_spec(code).is_none() {
        return Err(ApiError::BadRequest(format!(
            "Unknown transactional template code '{code}'"
        )));
    }
    let vars = sample_vars(locale);
    let allowed = allowed_variables_for(code).unwrap_or_default();
    let (default_subj, default_html, default_text, default_pre, default_heading, cta_label) =
        compiled_default_source(code, locale).ok_or_else(|| {
            ApiError::BadRequest(format!("Unknown transactional template code '{code}'"))
        })?;
    let preheader =
        validation::render_template_plain(&default_pre, &vars, &allowed).unwrap_or(default_pre);
    let cta_url = vars
        .get("cta_url")
        .map(String::as_str)
        .unwrap_or("http://localhost:3000/portal");

    let active_override =
        Repo::get_active_transactional_template(pool, code, locale.as_str()).await?;
    if let Some(tpl) = active_override {
        return render_override_template(
            &tpl,
            locale,
            &vars,
            &preheader,
            &default_heading,
            Some(OverrideCta {
                label: &cta_label,
                url: cta_url,
            }),
        );
    }

    let subject = Sanitizer::sanitize_header_line(&validation::render_template_plain(
        &default_subj,
        &vars,
        &allowed,
    )?);
    let inner_html = validation::sanitize_email_html(&validation::render_template(
        &default_html,
        &vars,
        &allowed,
    )?);
    let inner_text = validation::render_template_plain(&default_text, &vars, &allowed)?;
    let rendered = email_layout::render(GuestEmail {
        locale,
        preheader: &preheader,
        heading: &default_heading,
        inner_html: &inner_html,
        inner_text: &inner_text,
        cta: Some(Cta {
            label: &cta_label,
            url: cta_url,
        }),
    });
    Ok((subject, rendered.html, rendered.text))
}

fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => {
                in_tag = true;
            }
            '>' => {
                in_tag = false;
                if !out.ends_with(['\n', ' ']) {
                    out.push(' ');
                }
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_all_eleven_transactional_templates_and_all_four_locales() {
        assert_eq!(TRANSACTIONAL_CATALOG.len(), 11);
        for &tag in SUPPORTED_LOCALES {
            let locale = Locale::parse(tag).unwrap();
            let catalog = catalog_for_locale(locale);
            assert_eq!(catalog.len(), 11, "missing catalog entry for locale {tag}");
            for entry in catalog {
                let draft = preview_template_draft(
                    &entry.code,
                    "transactional",
                    locale,
                    &entry.default_subject,
                    &entry.default_body_html,
                    Some(&entry.default_body_text),
                    Some(&entry.allowed_variables),
                );
                assert!(
                    draft.is_ok(),
                    "default template '{}' failed preview for locale '{}': {:?}",
                    entry.code,
                    tag,
                    draft.err()
                );
            }
        }
    }

    #[test]
    fn override_render_escapes_html_vars_and_keeps_plain_subject_unescaped() {
        let locale = Locale::parse("ms").unwrap();
        let tpl = EmailTemplate {
            id: 1,
            code: "room_assigned".to_string(),
            name: "Room Assigned MS".to_string(),
            subject: "Bilik anda siap {{guest_name}}".to_string(),
            body_html: "<p>Hai {{guest_name}}, bilik {{room_number}} sedia.</p>".to_string(),
            body_text: Some("Hai {{guest_name}}, bilik {{room_number}} sedia.".to_string()),
            variables: vec!["guest_name".to_string(), "room_number".to_string()],
            locale: "ms".to_string(),
            category: "transactional".to_string(),
            is_active: true,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };
        let vars = HashMap::from([
            ("guest_name".to_string(), "Ali & Co <VIP>".to_string()),
            ("room_number".to_string(), "301".to_string()),
        ]);

        let (subject, html, text) = render_override_template(
            &tpl,
            locale,
            &vars,
            "Preheader",
            "Bilik Sedia",
            Some(OverrideCta {
                label: "Lihat Tempahan",
                url: "https://example.com/portal",
            }),
        )
        .unwrap();

        assert_eq!(subject, "Bilik anda siap Ali & Co <VIP>");
        assert!(html.contains("Ali &amp; Co &lt;VIP&gt;"));
        assert!(!html.contains("<VIP>"));
        assert!(text.contains("Ali & Co <VIP>"));
        assert!(html.contains("lang=\"ms\""));
    }

    #[test]
    fn preview_rejects_unknown_transactional_variable() {
        let locale = Locale::parse("en").unwrap();
        let err = preview_template_draft(
            "email_verification",
            "transactional",
            locale,
            "Verify",
            "<p>Secret {{internal_admin_token}}</p>",
            None,
            None,
        )
        .unwrap_err();
        assert!(matches!(err, ApiError::BadRequest(_)));
    }
}
