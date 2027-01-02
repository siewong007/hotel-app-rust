//! Inbound webhook receivers for external services.
//!
//! These endpoints are deliberately unauthenticated: the caller is a payment
//! provider, not a logged-in user. Authenticity comes from cryptographic
//! verification of each delivery (PayPal's verify-webhook-signature API), and
//! every mutation stays idempotent because providers redeliver events.

use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::modules::payments::paypal_client::{self, PaypalWebhookHeaders};
use crate::modules::payments::service::{PaypalWebhookEvent, PaypalWebhookKind};
use crate::modules::system::notifications::{StaffNotificationDraft, notify_staff};
use crate::services::audit::AuditLog;
use crate::utils::sanitization::Sanitizer;
use axum::Json;
use axum::http::HeaderMap;
use serde_json::Value;
use std::net::IpAddr;

/// POST /api/webhooks/paypal — receive one PayPal webhook delivery.
///
/// Verified events always answer 200 regardless of how they were applied:
/// PayPal redelivers on non-2xx, and redelivery cannot fix a business-state
/// conflict — the audit log carries those. Non-2xx is reserved for deliveries
/// that should be retried (infra failures → 5xx) or were never valid
/// (malformed → 400, unverifiable → 403).
pub async fn paypal_webhook(
    pool: &DbPool,
    client_ip: IpAddr,
    headers: &HeaderMap,
    body: &str,
) -> Result<Json<Value>, ApiError> {
    if !paypal_client::is_enabled() {
        return Err(ApiError::ServiceUnavailable(
            "PayPal integration is not configured.".to_string(),
        ));
    }

    let paypal_headers = extract_paypal_headers(headers)?;

    // Cheap shape checks before the network verification roundtrip.
    let event: Value = serde_json::from_str(body)
        .map_err(|_| ApiError::BadRequest("Webhook body is not valid JSON.".to_string()))?;
    // Bounded copies: until the signature is verified these strings are
    // attacker-controlled, and they end up in audit rows even on rejection.
    let event_type: String = event
        .get("event_type")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::BadRequest("Webhook event has no event_type.".to_string()))?
        .chars()
        .take(128)
        .collect();
    let event_id: String = event
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .take(128)
        .collect();

    if !paypal_client::verify_webhook_signature(&paypal_headers, body).await? {
        // Not yet authenticated, so no durable audit row — an attacker could
        // otherwise grow audit_logs at the rate limit. Server logs carry the
        // trace; PayPal's dashboard shows failed deliveries on their side.
        log::warn!(
            "Rejected PayPal webhook from {client_ip}: signature verification failed \
             (event_id={event_id}, event_type={event_type})"
        );
        return Err(ApiError::Forbidden(
            "Webhook signature verification failed.".to_string(),
        ));
    }

    if is_reconciliation_event_type(&event_type) {
        record_reconciliation_alert(pool, client_ip, &event_id, &event_type, &event).await?;
        return Ok(Json(serde_json::json!({
            "received": true,
            "outcome": "reconciliation_alerted",
        })));
    }

    let kind = match event_type.as_str() {
        "PAYMENT.CAPTURE.COMPLETED" => PaypalWebhookKind::CaptureCompleted,
        "PAYMENT.CAPTURE.DENIED" => PaypalWebhookKind::CaptureDenied,
        _ => {
            // Verified but not a type this system acts on (refunds, disputes,
            // order lifecycle…): acknowledge so PayPal stops redelivering, and
            // keep the provenance for staff.
            AuditLog::log_event(
                pool,
                AuditEvent {
                    user_id: None,
                    action: "paypal_webhook_ignored",
                    resource_type: "payment",
                    resource_id: None,
                    details: Some(serde_json::json!({
                        "source": "paypal_webhook",
                        "event_id": event_id,
                        "event_type": event_type,
                        "reason": "Event type not handled.",
                    })),
                    ip_address: Some(client_ip.to_string()),
                    user_agent: None,
                },
            )
            .await?;
            return Ok(Json(serde_json::json!({ "received": true })));
        }
    };

    let resource = event.get("resource").cloned().unwrap_or(Value::Null);
    let custom_id = resource
        .get("custom_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some((booking_id, payment_id)) = parse_custom_id(custom_id) else {
        AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: None,
                action: "paypal_webhook_ignored",
                resource_type: "payment",
                resource_id: None,
                details: Some(serde_json::json!({
                    "source": "paypal_webhook",
                    "event_id": event_id,
                    "event_type": event_type,
                    "reason": "resource.custom_id is missing or not \"<booking_id>:<payment_id>\".",
                })),
                ip_address: Some(client_ip.to_string()),
                user_agent: None,
            },
        )
        .await?;
        return Ok(Json(serde_json::json!({ "received": true })));
    };

    let webhook_event = PaypalWebhookEvent {
        kind,
        event_id,
        capture_id: resource
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string),
        booking_id,
        payment_id,
        captured_amount: resource
            .get("amount")
            .and_then(|amount| amount.get("value"))
            .and_then(Value::as_str)
            .map(str::to_string),
        captured_currency: resource
            .get("amount")
            .and_then(|amount| amount.get("currency_code"))
            .and_then(Value::as_str)
            .map(str::to_string),
        client_ip: Some(client_ip.to_string()),
    };

    let outcome =
        crate::modules::payments::service::apply_paypal_webhook_event(pool, &webhook_event).await?;
    Ok(Json(
        serde_json::json!({ "received": true, "outcome": outcome.as_str() }),
    ))
}

/// Collect the five verification headers PayPal sends with every delivery.
/// A request missing any of them cannot be verified and is rejected before
/// spending an upstream API call.
fn extract_paypal_headers(headers: &HeaderMap) -> Result<PaypalWebhookHeaders, ApiError> {
    Ok(PaypalWebhookHeaders {
        transmission_id: required_header(headers, "paypal-transmission-id")?,
        transmission_time: required_header(headers, "paypal-transmission-time")?,
        transmission_sig: required_header(headers, "paypal-transmission-sig")?,
        cert_url: required_header(headers, "paypal-cert-url")?,
        auth_algo: required_header(headers, "paypal-auth-algo")?,
    })
}

fn required_header(headers: &HeaderMap, name: &str) -> Result<String, ApiError> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| ApiError::BadRequest(format!("Missing webhook header {name}.")))
}

/// Parse the `custom_id` this system sets on every PayPal order:
/// `"<booking_id>:<payment_id>"`.
fn parse_custom_id(custom_id: &str) -> Option<(i64, i64)> {
    let (booking, payment) = custom_id.split_once(':')?;
    Some((booking.trim().parse().ok()?, payment.trim().parse().ok()?))
}

pub(crate) fn is_reconciliation_event_type(event_type: &str) -> bool {
    matches!(
        event_type,
        "PAYMENT.CAPTURE.REFUNDED" | "PAYMENT.CAPTURE.REVERSED"
    ) || event_type.starts_with("CUSTOMER.DISPUTE.")
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReconciliationAlertMetadata {
    pub resource_id: String,
    pub dedup_subject: String,
    pub booking_id: Option<i64>,
    pub payment_id: Option<i64>,
    pub amount_value: Option<String>,
    pub currency_code: Option<String>,
    pub reason: Option<String>,
    pub title: String,
    pub body: String,
}

fn bounded_sanitized_field(val: Option<&str>, max_chars: usize) -> Option<String> {
    val.map(Sanitizer::sanitize_notes)
        .map(|s| s.trim().chars().take(max_chars).collect::<String>())
        .filter(|s| !s.is_empty())
}

pub(crate) fn extract_reconciliation_metadata(
    event_id: &str,
    event_type: &str,
    event: &Value,
) -> ReconciliationAlertMetadata {
    let resource = event.get("resource").unwrap_or(&Value::Null);
    let resource_id = bounded_sanitized_field(
        resource
            .get("dispute_id")
            .or_else(|| resource.get("id"))
            .and_then(Value::as_str),
        128,
    )
    .unwrap_or_default();

    let dedup_key = if !resource_id.is_empty() {
        resource_id.as_str()
    } else if !event_id.trim().is_empty() {
        event_id.trim()
    } else {
        event_type
    };
    let dedup_subject = format!("paypal:{dedup_key}");

    let custom_id = resource
        .get("custom_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let (booking_id, payment_id) = match parse_custom_id(custom_id) {
        Some((b, p)) => (Some(b), Some(p)),
        None => (None, None),
    };

    let amount_obj = resource
        .get("amount")
        .or_else(|| resource.get("dispute_amount"));
    let amount_value = bounded_sanitized_field(
        amount_obj
            .and_then(|a| a.get("value"))
            .and_then(Value::as_str),
        32,
    );
    let currency_code = bounded_sanitized_field(
        amount_obj
            .and_then(|a| a.get("currency_code"))
            .and_then(Value::as_str),
        16,
    );
    let reason = bounded_sanitized_field(
        resource
            .get("reason")
            .or_else(|| resource.get("status"))
            .or_else(|| event.get("summary"))
            .and_then(Value::as_str),
        300,
    );

    let title = if event_type.starts_with("CUSTOMER.DISPUTE.") {
        format!("PayPal dispute alert ({event_type})")
    } else if event_type == "PAYMENT.CAPTURE.REVERSED" {
        "PayPal capture reversed — reconcile payment".to_string()
    } else {
        "PayPal capture refunded — reconcile payment".to_string()
    };

    let amount_desc = match (&currency_code, &amount_value) {
        (Some(cur), Some(val)) => format!(" ({cur} {val})"),
        (None, Some(val)) => format!(" ({val})"),
        _ => String::new(),
    };
    let booking_desc = booking_id
        .map(|id| format!(" for booking #{id}"))
        .unwrap_or_default();
    let reason_desc = reason
        .as_deref()
        .map(|r| format!(" Reason: {r}"))
        .unwrap_or_default();
    let body = format!(
        "PayPal delivered {event_type}{amount_desc}{booking_desc} [ref: {dedup_key}].{reason_desc} Review and reconcile in Payment Approvals."
    );

    ReconciliationAlertMetadata {
        resource_id,
        dedup_subject,
        booking_id,
        payment_id,
        amount_value,
        currency_code,
        reason,
        title,
        body,
    }
}

pub async fn record_reconciliation_alert(
    pool: &DbPool,
    client_ip: IpAddr,
    event_id: &str,
    event_type: &str,
    event: &Value,
) -> Result<(), ApiError> {
    let meta = extract_reconciliation_metadata(event_id, event_type, event);
    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "paypal_webhook_reconciliation_alert",
            resource_type: "payment",
            resource_id: meta.payment_id,
            details: Some(serde_json::json!({
                "source": "paypal_webhook",
                "event_id": event_id,
                "event_type": event_type,
                "paypal_resource_id": meta.resource_id,
                "booking_id": meta.booking_id,
                "payment_id": meta.payment_id,
                "amount": meta.amount_value,
                "currency": meta.currency_code,
                "reason": meta.reason,
                "dedup_subject": meta.dedup_subject,
            })),
            ip_address: Some(client_ip.to_string()),
            user_agent: None,
        },
    )
    .await?;

    notify_staff(
        pool,
        StaffNotificationDraft {
            audience_permission: "payments:read",
            kind: "paypal_webhook_conflict",
            subject: Some(&meta.dedup_subject),
            title: &meta.title,
            body: Some(&meta.body),
        },
    )
    .await;

    crate::core::alerting::emit_alert(
        crate::core::alerting::AlertSeverity::Critical,
        "paypal_webhook_reconciliation_alert",
        &meta.title,
        &meta.body,
        &meta.dedup_subject,
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn parse_custom_id_accepts_the_shape_create_order_writes() {
        assert_eq!(parse_custom_id("42:1007"), Some((42, 1007)));
        assert_eq!(parse_custom_id(" 42 : 1007 "), Some((42, 1007)));
    }

    #[test]
    fn parse_custom_id_rejects_everything_else() {
        assert_eq!(parse_custom_id(""), None);
        assert_eq!(parse_custom_id("42"), None);
        assert_eq!(parse_custom_id("42:"), None);
        assert_eq!(parse_custom_id(":1007"), None);
        assert_eq!(parse_custom_id("abc:def"), None);
        assert_eq!(parse_custom_id("42:10x7"), None);
    }

    #[test]
    fn required_header_trims_and_rejects_blank() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "paypal-cert-url",
            HeaderValue::from_static("  https://api.paypal.com/cert  "),
        );
        assert_eq!(
            required_header(&headers, "paypal-cert-url").unwrap(),
            "https://api.paypal.com/cert"
        );
        headers.insert("paypal-auth-algo", HeaderValue::from_static("   "));
        assert!(required_header(&headers, "paypal-auth-algo").is_err());
        assert!(required_header(&headers, "paypal-transmission-id").is_err());
    }

    #[test]
    fn reconciliation_events_extract_metadata_and_dedup_subject() {
        assert!(is_reconciliation_event_type("PAYMENT.CAPTURE.REFUNDED"));
        assert!(is_reconciliation_event_type("PAYMENT.CAPTURE.REVERSED"));
        assert!(is_reconciliation_event_type("CUSTOMER.DISPUTE.CREATED"));
        assert!(!is_reconciliation_event_type("PAYMENT.CAPTURE.COMPLETED"));

        let dispute = serde_json::json!({
            "id": "WH-DISPUTE-1",
            "event_type": "CUSTOMER.DISPUTE.CREATED",
            "resource": {
                "dispute_id": "PP-D-998877",
                "reason": "MERCHANDISE_OR_SERVICE_NOT_RECEIVED",
                "dispute_amount": { "value": "250.00", "currency_code": "MYR" }
            }
        });
        let meta =
            extract_reconciliation_metadata("WH-DISPUTE-1", "CUSTOMER.DISPUTE.CREATED", &dispute);
        assert_eq!(meta.resource_id, "PP-D-998877");
        assert_eq!(meta.dedup_subject, "paypal:PP-D-998877");
        assert_eq!(meta.amount_value.as_deref(), Some("250.00"));
        assert_eq!(meta.currency_code.as_deref(), Some("MYR"));
        assert!(meta.body.contains("Payment Approvals"));
    }
}
