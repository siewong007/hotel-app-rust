//! Pluggable SMS delivery channel (`disabled`, `webhook`, `twilio`),
//! config management (`system_settings`), and `sms_deliveries` persistence.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;

use crate::core::db::{DbPool, DbRow, DbTransaction};
use crate::core::error::ApiError;
use crate::core::settings_cache;
use crate::core::sql_compat::current_timestamp;
use crate::models::AuditEvent;
use crate::modules::ical::parser::{
    allow_insecure_http_in_dev, validate_outbound_url_runtime, validate_outbound_url_static,
};
use crate::param;
use crate::services::audit::AuditLog;
use crate::utils::sanitization::Sanitizer;

const VALID_PROVIDERS: &[&str] = &["disabled", "webhook", "twilio"];
const KEY_PROVIDER: &str = "sms_provider";
const KEY_WEBHOOK_URL: &str = "sms_webhook_url";
const KEY_TWILIO_SID: &str = "sms_twilio_account_sid";
const KEY_TWILIO_FROM: &str = "sms_twilio_from_number";
const KEY_TWILIO_TOKEN: &str = "sms_twilio_auth_token";

#[derive(Debug, Clone, Serialize)]
pub struct SmsConfigResponse {
    pub provider: String,
    pub webhook_url: String,
    pub twilio_account_sid: Option<String>,
    pub twilio_from_number: Option<String>,
    pub twilio_auth_token_configured: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateSmsConfigRequest {
    pub provider: String,
    pub webhook_url: Option<String>,
    pub twilio_account_sid: Option<String>,
    pub twilio_auth_token: Option<String>,
    pub twilio_from_number: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendSmsRequest {
    pub recipient_phone: String,
    pub message_body: String,
    pub template_code: Option<String>,
    pub guest_id: Option<i64>,
    pub booking_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TestSmsRequest {
    pub recipient_phone: String,
    pub message_body: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SmsDeliveryListQuery {
    pub status: Option<String>,
    pub provider: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SmsDeliverySummary {
    pub id: i64,
    pub guest_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub recipient_masked: String,
    pub template_code: Option<String>,
    pub provider: String,
    pub provider_message_id: Option<String>,
    pub status: String,
    pub error_message: Option<String>,
    pub attempts: i32,
    pub sent_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SmsDeliveryListResponse {
    pub items: Vec<SmsDeliverySummary>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

pub struct OutboundSms<'a> {
    pub recipient_phone: &'a str,
    pub message_body: &'a str,
    pub template_code: Option<&'a str>,
    pub guest_id: Option<i64>,
    pub booking_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SmsSendOutcome {
    Sent { provider_message_id: Option<String> },
    Skipped { reason: String },
}

#[derive(Debug, Clone)]
pub struct SmsSendError(pub String);

pub trait SmsProvider: Send + Sync {
    fn provider_name(&self) -> &'static str;

    fn send<'a>(
        &'a self,
        msg: &'a OutboundSms<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<SmsSendOutcome, SmsSendError>> + Send + 'a>>;
}

pub struct DisabledSmsProvider;

impl SmsProvider for DisabledSmsProvider {
    fn provider_name(&self) -> &'static str {
        "disabled"
    }

    fn send<'a>(
        &'a self,
        _msg: &'a OutboundSms<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<SmsSendOutcome, SmsSendError>> + Send + 'a>> {
        Box::pin(async {
            Ok(SmsSendOutcome::Skipped {
                reason: "SMS provider is disabled".to_string(),
            })
        })
    }
}

pub struct WebhookSmsProvider {
    pub webhook_url: String,
}

impl SmsProvider for WebhookSmsProvider {
    fn provider_name(&self) -> &'static str {
        "webhook"
    }

    fn send<'a>(
        &'a self,
        msg: &'a OutboundSms<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<SmsSendOutcome, SmsSendError>> + Send + 'a>> {
        Box::pin(async move {
            let (parsed, host, pinned_addr) =
                validate_outbound_url_runtime(&self.webhook_url, allow_insecure_http_in_dev())
                    .await
                    .map_err(|e| SmsSendError(format!("SMS webhook URL blocked: {e:?}")))?;

            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(10))
                .resolve(&host, pinned_addr)
                .build()
                .map_err(|_| SmsSendError("Failed to initialize SMS HTTP client".to_string()))?;

            let payload = json!({
                "to": msg.recipient_phone,
                "body": msg.message_body,
                "template_code": msg.template_code,
                "guest_id": msg.guest_id,
                "booking_id": msg.booking_id,
            });

            let resp = client
                .post(parsed)
                .json(&payload)
                .send()
                .await
                .map_err(|e| SmsSendError(format!("SMS webhook request failed: {e}")))?;

            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(SmsSendError(format!(
                    "SMS webhook returned HTTP {}",
                    status.as_u16()
                )));
            }

            let provider_message_id = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| {
                    v.get("message_id")
                        .or_else(|| v.get("id"))
                        .or_else(|| v.get("sid"))
                        .and_then(|id| id.as_str())
                        .map(|s| s.chars().take(160).collect())
                });

            Ok(SmsSendOutcome::Sent {
                provider_message_id,
            })
        })
    }
}

pub struct TwilioSmsProvider {
    pub account_sid: String,
    pub auth_token: String,
    pub from_number: String,
}

impl SmsProvider for TwilioSmsProvider {
    fn provider_name(&self) -> &'static str {
        "twilio"
    }

    fn send<'a>(
        &'a self,
        msg: &'a OutboundSms<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<SmsSendOutcome, SmsSendError>> + Send + 'a>> {
        Box::pin(async move {
            if self.account_sid.trim().is_empty()
                || self.auth_token.trim().is_empty()
                || self.from_number.trim().is_empty()
            {
                return Err(SmsSendError(
                    "Twilio account_sid, auth_token, and from_number must be configured"
                        .to_string(),
                ));
            }
            if !self
                .account_sid
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Err(SmsSendError(
                    "Invalid Twilio account_sid format".to_string(),
                ));
            }

            let endpoint = format!(
                "https://api.twilio.com/2010-04-01/Accounts/{}/Messages.json",
                self.account_sid
            );
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(10))
                .build()
                .map_err(|_| SmsSendError("Failed to build Twilio HTTP client".to_string()))?;

            let resp = client
                .post(&endpoint)
                .basic_auth(&self.account_sid, Some(&self.auth_token))
                .form(&[
                    ("To", msg.recipient_phone),
                    ("From", self.from_number.as_str()),
                    ("Body", msg.message_body),
                ])
                .send()
                .await
                .map_err(|e| SmsSendError(format!("Twilio SMS request failed: {e}")))?;

            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(SmsSendError(format!(
                    "Twilio returned HTTP {}",
                    status.as_u16()
                )));
            }

            let sid = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| {
                    v.get("sid")
                        .and_then(|s| s.as_str())
                        .map(|s| s.chars().take(160).collect())
                });

            Ok(SmsSendOutcome::Sent {
                provider_message_id: sid,
            })
        })
    }
}

pub fn mask_phone(phone: &str) -> String {
    let trimmed = phone.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 4 {
        return "••••".to_string();
    }
    let prefix_len = if chars.first() == Some(&'+') && chars.len() > 7 {
        3
    } else {
        0
    };
    let prefix: String = chars[..prefix_len].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}••••{suffix}")
}

fn sanitize_phone_e164(raw: &str) -> Result<String, ApiError> {
    let clean = Sanitizer::sanitize_phone(raw);
    let digit_count = clean.chars().filter(|c| c.is_ascii_digit()).count();
    if digit_count < 7 || clean.len() > 40 {
        return Err(ApiError::BadRequest(
            "recipient_phone must contain 7 to 40 valid phone characters".to_string(),
        ));
    }
    Ok(clean)
}

fn sanitize_message_body(raw: &str) -> Result<String, ApiError> {
    let clean = Sanitizer::sanitize_text(raw).trim().to_string();
    let len = clean.chars().count();
    if len == 0 || len > 1600 {
        return Err(ApiError::BadRequest(
            "message_body must be between 1 and 1600 characters".to_string(),
        ));
    }
    Ok(clean)
}

fn sanitize_template_code(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let clean = Sanitizer::sanitize_header_line(raw);
    if clean.len() > 64 {
        return Err(ApiError::BadRequest(
            "template_code cannot exceed 64 characters".to_string(),
        ));
    }
    Ok(Some(clean))
}

async fn upsert_setting_tx(
    tx: &mut DbTransaction<'_>,
    key: &str,
    value: &str,
    description: &str,
    actor_id: i64,
) -> Result<(), ApiError> {
    let sql = format!(
        "INSERT INTO system_settings
            (key, value, value_type, category, description, is_public, default_value, updated_by)
         VALUES ({p1}, {p2}, 'string', 'communications', {p3}, false, {p2}, {p4})
         ON CONFLICT (key) DO UPDATE SET
            value = EXCLUDED.value,
            updated_by = EXCLUDED.updated_by,
            updated_at = {ts}",
        p1 = param!(1),
        p2 = param!(2),
        p3 = param!(3),
        p4 = param!(4),
        ts = current_timestamp(),
    );
    sqlx::query(sqlx::AssertSqlSafe(&*sql))
        .bind(key)
        .bind(value)
        .bind(description)
        .bind(actor_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    Ok(())
}

async fn read_setting_direct(pool: &DbPool, key: &str) -> Option<String> {
    settings_cache::get_optional_string(pool, key)
        .await
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub async fn get_sms_config(pool: &DbPool) -> Result<SmsConfigResponse, ApiError> {
    let provider = read_setting_direct(pool, KEY_PROVIDER)
        .await
        .unwrap_or_else(|| "disabled".to_string());
    let webhook_url = read_setting_direct(pool, KEY_WEBHOOK_URL)
        .await
        .unwrap_or_default();
    let twilio_account_sid = read_setting_direct(pool, KEY_TWILIO_SID).await.or_else(|| {
        std::env::var("TWILIO_ACCOUNT_SID")
            .ok()
            .filter(|s| !s.trim().is_empty())
    });
    let twilio_from_number = read_setting_direct(pool, KEY_TWILIO_FROM)
        .await
        .or_else(|| {
            std::env::var("TWILIO_FROM_NUMBER")
                .ok()
                .filter(|s| !s.trim().is_empty())
        });
    let twilio_auth_token_configured = read_setting_direct(pool, KEY_TWILIO_TOKEN).await.is_some()
        || std::env::var("TWILIO_AUTH_TOKEN")
            .ok()
            .is_some_and(|s| !s.trim().is_empty());

    Ok(SmsConfigResponse {
        provider,
        webhook_url,
        twilio_account_sid,
        twilio_from_number,
        twilio_auth_token_configured,
    })
}

pub async fn update_sms_config(
    pool: &DbPool,
    actor_id: i64,
    input: UpdateSmsConfigRequest,
) -> Result<SmsConfigResponse, ApiError> {
    let provider = input.provider.trim().to_ascii_lowercase();
    if !VALID_PROVIDERS.contains(&provider.as_str()) {
        return Err(ApiError::BadRequest(
            "provider must be one of: disabled, webhook, twilio".to_string(),
        ));
    }

    let allow_dev_http = allow_insecure_http_in_dev();
    let existing_webhook = read_setting_direct(pool, KEY_WEBHOOK_URL)
        .await
        .unwrap_or_default();

    let webhook_url = match input.webhook_url {
        Some(ref raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                String::new()
            } else {
                validate_outbound_url_static(trimmed, allow_dev_http)?.to_string()
            }
        }
        None => existing_webhook,
    };

    if provider == "webhook" {
        if webhook_url.is_empty() {
            return Err(ApiError::BadRequest(
                "webhook_url is required when sms_provider is 'webhook'".to_string(),
            ));
        }
        validate_outbound_url_static(&webhook_url, allow_dev_http)?;
    }

    let twilio_sid = input
        .twilio_account_sid
        .as_deref()
        .map(Sanitizer::sanitize_header_line)
        .filter(|s| !s.is_empty());
    let twilio_from = input
        .twilio_from_number
        .as_deref()
        .map(Sanitizer::sanitize_phone)
        .filter(|s| !s.is_empty());
    let twilio_token = input
        .twilio_auth_token
        .as_deref()
        .map(Sanitizer::sanitize_header_line)
        .filter(|s| !s.is_empty());

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    upsert_setting_tx(
        &mut tx,
        KEY_PROVIDER,
        &provider,
        "Outbound SMS delivery provider (disabled, webhook, twilio)",
        actor_id,
    )
    .await?;
    upsert_setting_tx(
        &mut tx,
        KEY_WEBHOOK_URL,
        &webhook_url,
        "Webhook endpoint URL for outbound SMS delivery when sms_provider is webhook",
        actor_id,
    )
    .await?;
    if let Some(ref sid) = twilio_sid {
        upsert_setting_tx(
            &mut tx,
            KEY_TWILIO_SID,
            sid,
            "Twilio Account SID for outbound SMS",
            actor_id,
        )
        .await?;
    }
    if let Some(ref from) = twilio_from {
        upsert_setting_tx(
            &mut tx,
            KEY_TWILIO_FROM,
            from,
            "Twilio sender phone number for outbound SMS",
            actor_id,
        )
        .await?;
    }
    if let Some(ref token) = twilio_token {
        upsert_setting_tx(
            &mut tx,
            KEY_TWILIO_TOKEN,
            token,
            "Twilio auth token for outbound SMS",
            actor_id,
        )
        .await?;
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "sms_config.updated",
            resource_type: "system_settings",
            resource_id: None,
            details: Some(json!({
                "provider": provider,
                "webhook_configured": !webhook_url.is_empty(),
                "twilio_sid_updated": twilio_sid.is_some(),
                "twilio_token_updated": twilio_token.is_some(),
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    for key in [
        KEY_PROVIDER,
        KEY_WEBHOOK_URL,
        KEY_TWILIO_SID,
        KEY_TWILIO_FROM,
        KEY_TWILIO_TOKEN,
    ] {
        settings_cache::invalidate_key(pool, key).await;
    }

    get_sms_config(pool).await
}

async fn resolve_provider(pool: &DbPool) -> Result<Box<dyn SmsProvider>, ApiError> {
    let cfg = get_sms_config(pool).await?;
    match cfg.provider.as_str() {
        "webhook" => Ok(Box::new(WebhookSmsProvider {
            webhook_url: cfg.webhook_url,
        })),
        "twilio" => {
            let sid = cfg.twilio_account_sid.unwrap_or_default();
            let from = cfg.twilio_from_number.unwrap_or_default();
            let token = read_setting_direct(pool, KEY_TWILIO_TOKEN)
                .await
                .or_else(|| std::env::var("TWILIO_AUTH_TOKEN").ok())
                .unwrap_or_default();
            Ok(Box::new(TwilioSmsProvider {
                account_sid: sid,
                auth_token: token,
                from_number: from,
            }))
        }
        _ => Ok(Box::new(DisabledSmsProvider)),
    }
}

fn delivery_summary_from_row(row: &DbRow) -> SmsDeliverySummary {
    let raw_phone: String = row.try_get("recipient_phone").unwrap_or_default();
    SmsDeliverySummary {
        id: row.try_get("id").unwrap_or_default(),
        guest_id: row.try_get("guest_id").ok().flatten(),
        booking_id: row.try_get("booking_id").ok().flatten(),
        recipient_masked: mask_phone(&raw_phone),
        template_code: row.try_get("template_code").ok().flatten(),
        provider: row.try_get("provider").unwrap_or_default(),
        provider_message_id: row.try_get("provider_message_id").ok().flatten(),
        status: row.try_get("status").unwrap_or_default(),
        error_message: row.try_get("error_message").ok().flatten(),
        attempts: row.try_get("attempts").unwrap_or(0),
        sent_at: row
            .try_get::<Option<DateTime<Utc>>, _>("sent_at")
            .ok()
            .flatten(),
        created_at: row.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}

pub async fn list_sms_deliveries(
    pool: &DbPool,
    query: SmsDeliveryListQuery,
) -> Result<SmsDeliveryListResponse, ApiError> {
    let page = query.page.unwrap_or(1).clamp(1, 100_000);
    let page_size = query.page_size.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    let status = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let provider = query
        .provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let count_sql = format!(
        "SELECT COUNT(*)::bigint FROM sms_deliveries
         WHERE ({p1}::text IS NULL OR status = {p1})
           AND ({p2}::text IS NULL OR provider = {p2})",
        p1 = param!(1),
        p2 = param!(2),
    );
    let total = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*count_sql))
        .bind(status.as_deref())
        .bind(provider.as_deref())
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

    let list_sql = format!(
        "SELECT id, guest_id, booking_id, recipient_phone, template_code, provider,
                provider_message_id, status, error_message, attempts, sent_at, created_at
         FROM sms_deliveries
         WHERE ({p1}::text IS NULL OR status = {p1})
           AND ({p2}::text IS NULL OR provider = {p2})
         ORDER BY created_at DESC, id DESC
         LIMIT {p3} OFFSET {p4}",
        p1 = param!(1),
        p2 = param!(2),
        p3 = param!(3),
        p4 = param!(4),
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(&*list_sql))
        .bind(status.as_deref())
        .bind(provider.as_deref())
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

    Ok(SmsDeliveryListResponse {
        items: rows.iter().map(delivery_summary_from_row).collect(),
        total,
        page,
        page_size,
    })
}

async fn dispatch_and_record(
    pool: &DbPool,
    actor_id: i64,
    audit_action: &'static str,
    input: SendSmsRequest,
) -> Result<SmsDeliverySummary, ApiError> {
    let recipient_phone = sanitize_phone_e164(&input.recipient_phone)?;
    let message_body = sanitize_message_body(&input.message_body)?;
    let template_code = sanitize_template_code(input.template_code.as_deref())?;

    if let Some(gid) = input.guest_id {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM guests WHERE id = $1)")
                .bind(gid)
                .fetch_one(pool)
                .await
                .map_err(ApiError::from)?;
        if !exists {
            return Err(ApiError::BadRequest(format!("Guest {gid} not found")));
        }
    }
    if let Some(bid) = input.booking_id {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM bookings WHERE id = $1)")
                .bind(bid)
                .fetch_one(pool)
                .await
                .map_err(ApiError::from)?;
        if !exists {
            return Err(ApiError::BadRequest(format!("Booking {bid} not found")));
        }
    }

    let provider = resolve_provider(pool).await?;
    let provider_name = provider.provider_name();

    let insert_sql = format!(
        "INSERT INTO sms_deliveries
            (guest_id, booking_id, recipient_phone, template_code, message_body, provider, status, attempts, created_by)
         VALUES ({}, {}, {}, {}, {}, {}, 'queued', 0, {})
         RETURNING id",
        param!(1),
        param!(2),
        param!(3),
        param!(4),
        param!(5),
        param!(6),
        param!(7),
    );
    let delivery_id = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*insert_sql))
        .bind(input.guest_id)
        .bind(input.booking_id)
        .bind(&recipient_phone)
        .bind(template_code.as_deref())
        .bind(&message_body)
        .bind(provider_name)
        .bind(actor_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

    let outbound = OutboundSms {
        recipient_phone: &recipient_phone,
        message_body: &message_body,
        template_code: template_code.as_deref(),
        guest_id: input.guest_id,
        booking_id: input.booking_id,
    };
    let send_res = provider.send(&outbound).await;

    let (final_status, provider_message_id, error_message, attempts, sent_now) = match send_res {
        Ok(SmsSendOutcome::Sent {
            provider_message_id,
        }) => ("sent", provider_message_id, None, 1i32, true),
        Ok(SmsSendOutcome::Skipped { reason }) => ("skipped", None, Some(reason), 0i32, false),
        Err(SmsSendError(err)) => ("failed", None, Some(err), 1i32, false),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let update_sql = format!(
        "UPDATE sms_deliveries
         SET status = {p1},
             provider_message_id = {p2},
             error_message = {p3},
             attempts = {p4},
             sent_at = CASE WHEN {p5} THEN {ts} ELSE sent_at END,
             updated_at = {ts}
         WHERE id = {p6}",
        p1 = param!(1),
        p2 = param!(2),
        p3 = param!(3),
        p4 = param!(4),
        p5 = param!(5),
        p6 = param!(6),
        ts = current_timestamp(),
    );
    sqlx::query(sqlx::AssertSqlSafe(&*update_sql))
        .bind(final_status)
        .bind(provider_message_id.as_deref())
        .bind(error_message.as_deref())
        .bind(attempts)
        .bind(sent_now)
        .bind(delivery_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: audit_action,
            resource_type: "sms_delivery",
            resource_id: Some(delivery_id),
            details: Some(json!({
                "provider": provider_name,
                "status": final_status,
                "template_code": template_code,
                "guest_id": input.guest_id,
                "booking_id": input.booking_id,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    let row = sqlx::query(
        "SELECT id, guest_id, booking_id, recipient_phone, template_code, provider,
                provider_message_id, status, error_message, attempts, sent_at, created_at
         FROM sms_deliveries
         WHERE id = $1",
    )
    .bind(delivery_id)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    Ok(delivery_summary_from_row(&row))
}

pub async fn send_sms(
    pool: &DbPool,
    actor_id: i64,
    input: SendSmsRequest,
) -> Result<SmsDeliverySummary, ApiError> {
    dispatch_and_record(pool, actor_id, "sms.sent", input).await
}

pub async fn send_test_sms(
    pool: &DbPool,
    actor_id: i64,
    input: TestSmsRequest,
) -> Result<SmsDeliverySummary, ApiError> {
    let body = input
        .message_body
        .unwrap_or_else(|| "Test SMS notification from SalimInn PMS.".to_string());
    dispatch_and_record(
        pool,
        actor_id,
        "sms.test_sent",
        SendSmsRequest {
            recipient_phone: input.recipient_phone,
            message_body: body,
            template_code: Some("sms_test".to_string()),
            guest_id: None,
            booking_id: None,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_phone_hides_middle_digits() {
        assert_eq!(mask_phone("+60123456789"), "+60••••6789");
        assert_eq!(mask_phone("0123456789"), "••••6789");
        assert_eq!(mask_phone("1234"), "••••");
    }

    #[tokio::test]
    async fn disabled_provider_returns_skipped() {
        let provider = DisabledSmsProvider;
        let msg = OutboundSms {
            recipient_phone: "+60123456789",
            message_body: "Hello",
            template_code: None,
            guest_id: None,
            booking_id: None,
        };
        let res = provider.send(&msg).await.unwrap();
        assert!(matches!(res, SmsSendOutcome::Skipped { .. }));
    }

    #[tokio::test]
    async fn webhook_provider_blocks_ssrf_targets() {
        for bad in [
            "http://127.0.0.1:8080/sms",
            "https://169.254.169.254/latest/meta-data",
            "https://10.0.0.10/sms",
            "https://192.168.1.50/sms",
            "http://sms.example.com/hook",
        ] {
            let provider = WebhookSmsProvider {
                webhook_url: bad.to_string(),
            };
            let msg = OutboundSms {
                recipient_phone: "+60123456789",
                message_body: "Hello",
                template_code: None,
                guest_id: None,
                booking_id: None,
            };
            assert!(
                provider.send(&msg).await.is_err(),
                "expected SSRF block for {bad}"
            );
        }
    }
}
