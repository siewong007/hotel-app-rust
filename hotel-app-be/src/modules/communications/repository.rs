//! Persistence for notification subscriptions, consent history, campaigns,
//! the email delivery outbox, suppressions, and email templates.

use chrono::{DateTime, Utc};
use sqlx::{Row, query, query_scalar};

use super::models::{
    AudienceCount, AudienceGuest, ConsentEvent, EmailCampaign, EmailDelivery, EmailSuppression,
    EmailTemplate, NotificationSubscription, PreArrivalBooking,
};
use super::validation::{CampaignDraft, SuppressionDraft, TemplateDraft};
use crate::core::db::{DbPool, DbRow, DbTransaction};
use crate::core::error::ApiError;
use crate::models::row_mappers::get_bool;
use crate::modules::segments::models::SegmentScope;
use crate::modules::segments::rules as segment_rules;

const SUBSCRIPTION_COLUMNS: &str = r#"
    id, guest_id, channel, topic, subscribed, source, policy_version, created_at, updated_at
"#;

const CONSENT_COLUMNS: &str = r#"
    id, guest_id, channel, topic, action, source, policy_version, actor_type,
    actor_user_id, created_at
"#;

const CAMPAIGN_COLUMNS: &str = r#"
    id, name, campaign_type, topic, status, subject, body_html, body_text,
    template_id, promotion_id, segment_id, scheduled_at, started_at, completed_at,
    cancelled_at, total_recipients, sent_count, failed_count, error,
    created_by, cancelled_by, created_at, updated_at
"#;

const DELIVERY_COLUMNS: &str = r#"
    id, campaign_id, kind, guest_id, topic, recipient_email, subject, body_html,
    body_text, voucher_id, status, attempts, max_attempts, next_attempt_at,
    lease_owner, lease_expires_at, provider_message_id, idempotency_key,
    last_error, sent_at, created_at, updated_at
"#;

const SUPPRESSION_COLUMNS: &str = r#"
    id, email, reason, source, notes, created_at
"#;

const TEMPLATE_COLUMNS: &str = r#"
    id, code, name, subject, body_html, body_text, variables, locale, category, is_active,
    created_at, updated_at
"#;

fn opt_timestamp(row: &DbRow, col: &str) -> Option<DateTime<Utc>> {
    row.try_get::<Option<DateTime<Utc>>, _>(col).ok().flatten()
}

fn required_timestamp(row: &DbRow, col: &str) -> DateTime<Utc> {
    row.try_get(col).unwrap_or_else(|_| Utc::now())
}

fn subscription_from_row(row: &DbRow) -> NotificationSubscription {
    NotificationSubscription {
        id: row.try_get("id").unwrap_or_default(),
        guest_id: row.try_get("guest_id").unwrap_or_default(),
        channel: row.try_get("channel").unwrap_or_default(),
        topic: row.try_get("topic").unwrap_or_default(),
        subscribed: get_bool(row, "subscribed"),
        source: row.try_get("source").ok().flatten(),
        policy_version: row.try_get("policy_version").ok().flatten(),
        created_at: required_timestamp(row, "created_at"),
        updated_at: required_timestamp(row, "updated_at"),
    }
}

fn consent_event_from_row(row: &DbRow) -> ConsentEvent {
    ConsentEvent {
        id: row.try_get("id").unwrap_or_default(),
        guest_id: row.try_get("guest_id").unwrap_or_default(),
        channel: row.try_get("channel").unwrap_or_default(),
        topic: row.try_get("topic").unwrap_or_default(),
        action: row.try_get("action").unwrap_or_default(),
        source: row.try_get("source").unwrap_or_default(),
        policy_version: row.try_get("policy_version").ok().flatten(),
        actor_type: row.try_get("actor_type").unwrap_or_default(),
        actor_user_id: row.try_get("actor_user_id").ok().flatten(),
        created_at: required_timestamp(row, "created_at"),
    }
}

fn campaign_from_row(row: &DbRow) -> EmailCampaign {
    EmailCampaign {
        id: row.try_get("id").unwrap_or_default(),
        name: row.try_get("name").unwrap_or_default(),
        campaign_type: row.try_get("campaign_type").unwrap_or_default(),
        topic: row.try_get("topic").unwrap_or_default(),
        status: row.try_get("status").unwrap_or_default(),
        subject: row.try_get("subject").unwrap_or_default(),
        body_html: row.try_get("body_html").unwrap_or_default(),
        body_text: row.try_get("body_text").ok().flatten(),
        template_id: row.try_get("template_id").ok().flatten(),
        promotion_id: row.try_get("promotion_id").ok().flatten(),
        segment_id: row.try_get("segment_id").ok().flatten(),
        scheduled_at: opt_timestamp(row, "scheduled_at"),
        started_at: opt_timestamp(row, "started_at"),
        completed_at: opt_timestamp(row, "completed_at"),
        cancelled_at: opt_timestamp(row, "cancelled_at"),
        total_recipients: row.try_get("total_recipients").unwrap_or_default(),
        sent_count: row.try_get("sent_count").unwrap_or_default(),
        failed_count: row.try_get("failed_count").unwrap_or_default(),
        error: row.try_get("error").ok().flatten(),
        created_by: row.try_get("created_by").ok().flatten(),
        cancelled_by: row.try_get("cancelled_by").ok().flatten(),
        created_at: required_timestamp(row, "created_at"),
        updated_at: required_timestamp(row, "updated_at"),
    }
}

fn delivery_from_row(row: &DbRow) -> EmailDelivery {
    EmailDelivery {
        id: row.try_get("id").unwrap_or_default(),
        campaign_id: row.try_get("campaign_id").ok().flatten(),
        kind: row.try_get("kind").unwrap_or_default(),
        guest_id: row.try_get("guest_id").unwrap_or_default(),
        topic: row.try_get("topic").unwrap_or_default(),
        recipient_email: row.try_get("recipient_email").unwrap_or_default(),
        subject: row.try_get("subject").unwrap_or_default(),
        body_html: row.try_get("body_html").unwrap_or_default(),
        body_text: row.try_get("body_text").ok().flatten(),
        voucher_id: row.try_get("voucher_id").ok().flatten(),
        status: row.try_get("status").unwrap_or_default(),
        attempts: row.try_get("attempts").unwrap_or_default(),
        max_attempts: row.try_get("max_attempts").unwrap_or(5),
        next_attempt_at: required_timestamp(row, "next_attempt_at"),
        lease_owner: row.try_get("lease_owner").ok().flatten(),
        lease_expires_at: opt_timestamp(row, "lease_expires_at"),
        provider_message_id: row.try_get("provider_message_id").ok().flatten(),
        idempotency_key: row.try_get("idempotency_key").unwrap_or_default(),
        last_error: row.try_get("last_error").ok().flatten(),
        sent_at: opt_timestamp(row, "sent_at"),
        created_at: required_timestamp(row, "created_at"),
        updated_at: required_timestamp(row, "updated_at"),
    }
}

fn audience_guest_from_row(row: &DbRow) -> AudienceGuest {
    AudienceGuest {
        id: row.try_get("id").unwrap_or_default(),
        email: row.try_get("email").unwrap_or_default(),
        first_name: row.try_get("first_name").unwrap_or_default(),
        nick_name: row.try_get("nick_name").unwrap_or_default(),
        language_preference: row.try_get("language_preference").ok().flatten(),
    }
}

fn suppression_from_row(row: &DbRow) -> EmailSuppression {
    EmailSuppression {
        id: row.try_get("id").unwrap_or_default(),
        email: row.try_get("email").unwrap_or_default(),
        reason: row.try_get("reason").unwrap_or_default(),
        source: row.try_get("source").ok().flatten(),
        notes: row.try_get("notes").ok().flatten(),
        created_at: required_timestamp(row, "created_at"),
    }
}

fn template_variables(row: &DbRow) -> Vec<String> {
    if let Ok(Some(value)) = row.try_get::<Option<serde_json::Value>, _>("variables") {
        return serde_json::from_value(value).unwrap_or_default();
    }
    row.try_get::<Option<String>, _>("variables")
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn template_from_row(row: &DbRow) -> EmailTemplate {
    EmailTemplate {
        id: row.try_get("id").unwrap_or_default(),
        code: row.try_get("code").unwrap_or_default(),
        name: row.try_get("name").unwrap_or_default(),
        subject: row.try_get("subject").unwrap_or_default(),
        body_html: row.try_get("body_html").unwrap_or_default(),
        body_text: row.try_get("body_text").ok().flatten(),
        variables: template_variables(row),
        locale: row
            .try_get::<String, _>("locale")
            .unwrap_or_else(|_| "en".to_string()),
        category: row
            .try_get::<String, _>("category")
            .unwrap_or_else(|_| "campaign".to_string()),
        is_active: get_bool(row, "is_active"),
        created_at: required_timestamp(row, "created_at"),
        updated_at: required_timestamp(row, "updated_at"),
    }
}

/// Column values for one `communication_consent_events` row.
pub struct ConsentEventValues<'a> {
    pub guest_id: i64,
    pub channel: &'a str,
    pub topic: &'a str,
    pub action: &'a str,
    pub source: &'a str,
    pub policy_version: Option<&'a str>,
    pub actor_type: &'a str,
    pub actor_user_id: Option<i64>,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
}

/// Column values for one queued outbound delivery.
pub struct DeliveryValues<'a> {
    pub campaign_id: Option<i64>,
    pub kind: &'a str,
    pub guest_id: i64,
    pub topic: &'a str,
    pub recipient_email: &'a str,
    pub subject: &'a str,
    pub body_html: &'a str,
    pub body_text: Option<&'a str>,
    pub voucher_id: Option<i64>,
    pub idempotency_key: &'a str,
}

/// Owned delivery payload for bulk `UNNEST` outbox inserts.
pub struct OwnedDeliveryValues {
    pub campaign_id: Option<i64>,
    pub kind: String,
    pub guest_id: i64,
    pub topic: String,
    pub recipient_email: String,
    pub subject: String,
    pub body_html: String,
    pub body_text: Option<String>,
    pub voucher_id: Option<i64>,
    pub idempotency_key: String,
}

/// Date-window and promotion inputs for the birthday audience query.
pub struct BirthdayTargetParams<'a> {
    pub month1: i32,
    pub day1: i32,
    pub month2: i32,
    pub day2: i32,
    pub source_reference: &'a str,
    pub promotion_id: i64,
    pub limit: i64,
}

pub struct CommunicationsRepository;

impl CommunicationsRepository {
    // ------------------------------------------------------------------
    // Subscriptions
    // ------------------------------------------------------------------

    pub async fn list_subscriptions_for_guest(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Vec<NotificationSubscription>, ApiError> {
        let sql =
            "SELECT {COLS} FROM notification_subscriptions WHERE guest_id = $1 ORDER BY topic"
                .replace("{COLS}", SUBSCRIPTION_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(guest_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(subscription_from_row).collect())
    }

    pub async fn upsert_subscription_tx(
        tx: &mut DbTransaction<'_>,
        guest_id: i64,
        channel: &str,
        topic: &str,
        subscribed: bool,
        source: Option<&str>,
        policy_version: Option<&str>,
    ) -> Result<(), ApiError> {
        query(
            r#"
                INSERT INTO notification_subscriptions
                    (guest_id, channel, topic, subscribed, source, policy_version)
                VALUES ($1, $2, $3, $4, $5, $6)
                ON CONFLICT (guest_id, channel, topic) DO UPDATE SET
                    subscribed = EXCLUDED.subscribed,
                    source = EXCLUDED.source,
                    policy_version = EXCLUDED.policy_version,
                    updated_at = CURRENT_TIMESTAMP
            "#,
        )
        .bind(guest_id)
        .bind(channel)
        .bind(topic)
        .bind(subscribed)
        .bind(source)
        .bind(policy_version)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Consent events
    // ------------------------------------------------------------------

    pub async fn insert_consent_event_tx(
        tx: &mut DbTransaction<'_>,
        values: ConsentEventValues<'_>,
    ) -> Result<(), ApiError> {
        let ConsentEventValues {
            guest_id,
            channel,
            topic,
            action,
            source,
            policy_version,
            actor_type,
            actor_user_id,
            ip_address,
            user_agent,
        } = values;
        query(
            r#"
                INSERT INTO notification_consent_events
                    (guest_id, channel, topic, action, source, policy_version,
                     actor_type, actor_user_id, ip_address, user_agent)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            "#,
        )
        .bind(guest_id)
        .bind(channel)
        .bind(topic)
        .bind(action)
        .bind(source)
        .bind(policy_version)
        .bind(actor_type)
        .bind(actor_user_id)
        .bind(ip_address)
        .bind(user_agent)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn list_consent_events_for_guest(
        pool: &DbPool,
        guest_id: i64,
        limit: i64,
    ) -> Result<Vec<ConsentEvent>, ApiError> {
        let sql = "SELECT {COLS} FROM notification_consent_events WHERE guest_id = $1 ORDER BY created_at DESC, id DESC LIMIT $2"
        .replace("{COLS}", CONSENT_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(guest_id)
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(consent_event_from_row).collect())
    }

    // ------------------------------------------------------------------
    // Suppressions
    // ------------------------------------------------------------------

    pub async fn is_email_suppressed(pool: &DbPool, email: &str) -> Result<bool, ApiError> {
        let exists: i64 =
            query_scalar("SELECT COUNT(*) FROM email_suppressions WHERE email = LOWER($1)")
                .bind(email)
                .fetch_one(pool)
                .await
                .map_err(ApiError::from)?;
        Ok(exists > 0)
    }

    pub async fn insert_suppression_tx(
        tx: &mut DbTransaction<'_>,
        draft: &SuppressionDraft,
        source: Option<&str>,
    ) -> Result<(), ApiError> {
        query(
            r#"
                INSERT INTO email_suppressions (email, reason, source, notes)
                VALUES (LOWER($1), $2, $3, $4)
                ON CONFLICT (email) DO UPDATE SET
                    reason = EXCLUDED.reason,
                    source = EXCLUDED.source,
                    notes = EXCLUDED.notes
            "#,
        )
        .bind(&draft.email)
        .bind(&draft.reason)
        .bind(source)
        .bind(&draft.notes)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn list_suppressions(
        pool: &DbPool,
        page: i64,
        page_size: i64,
    ) -> Result<(Vec<EmailSuppression>, i64), ApiError> {
        let page = page.clamp(1, 100_000);
        let page_size = page_size.clamp(1, 100);
        let total: i64 = query_scalar("SELECT COUNT(*) FROM email_suppressions")
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
        let sql = "SELECT {COLS} FROM email_suppressions ORDER BY created_at DESC, id DESC LIMIT $1 OFFSET $2"
        .replace("{COLS}", SUPPRESSION_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(page_size)
            .bind((page - 1).saturating_mul(page_size))
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((rows.iter().map(suppression_from_row).collect(), total))
    }

    pub async fn delete_suppression_tx(
        tx: &mut DbTransaction<'_>,
        email: &str,
    ) -> Result<bool, ApiError> {
        let result = query("DELETE FROM email_suppressions WHERE email = LOWER($1)")
            .bind(email)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(result.rows_affected() > 0)
    }

    // ------------------------------------------------------------------
    // Templates
    // ------------------------------------------------------------------

    pub async fn list_templates(
        pool: &DbPool,
        category: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Vec<EmailTemplate>, ApiError> {
        let sql = r#"
            SELECT {COLS}
            FROM email_templates
            WHERE ($1::text IS NULL OR category = $1)
              AND ($2::text IS NULL OR locale = $2)
            ORDER BY category, code, locale
        "#
        .replace("{COLS}", TEMPLATE_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(category)
            .bind(locale)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(template_from_row).collect())
    }

    pub async fn get_template(pool: &DbPool, id: i64) -> Result<Option<EmailTemplate>, ApiError> {
        let sql =
            "SELECT {COLS} FROM email_templates WHERE id = $1".replace("{COLS}", TEMPLATE_COLUMNS);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(template_from_row))
    }

    pub async fn get_template_by_code_and_locale(
        pool: &DbPool,
        code: &str,
        locale: &str,
    ) -> Result<Option<EmailTemplate>, ApiError> {
        let sql = "SELECT {COLS} FROM email_templates WHERE code = $1 AND locale = $2"
            .replace("{COLS}", TEMPLATE_COLUMNS);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(code)
            .bind(locale)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(template_from_row))
    }

    pub async fn get_active_transactional_template(
        pool: &DbPool,
        code: &str,
        locale: &str,
    ) -> Result<Option<EmailTemplate>, ApiError> {
        let sql = r#"
            SELECT {COLS}
            FROM email_templates
            WHERE code = $1
              AND locale = $2
              AND category = 'transactional'
              AND is_active = true
        "#
        .replace("{COLS}", TEMPLATE_COLUMNS);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(code)
            .bind(locale)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(template_from_row))
    }

    pub async fn insert_template_tx(
        tx: &mut DbTransaction<'_>,
        draft: &TemplateDraft,
    ) -> Result<i64, ApiError> {
        let variables_json =
            serde_json::to_string(&draft.variables).unwrap_or_else(|_| "[]".to_string());
        query_scalar(
            r#"
                INSERT INTO email_templates
                    (code, name, subject, body_html, body_text, variables, locale, category, is_active)
                VALUES ($1, $2, $3, $4, $5, CAST($6 AS JSONB), $7, $8, $9)
                RETURNING id
            "#,
        )
        .bind(&draft.code)
        .bind(&draft.name)
        .bind(&draft.subject)
        .bind(&draft.body_html)
        .bind(&draft.body_text)
        .bind(variables_json)
        .bind(&draft.locale)
        .bind(&draft.category)
        .bind(draft.is_active)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn update_template_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        draft: &TemplateDraft,
    ) -> Result<bool, ApiError> {
        let variables_json =
            serde_json::to_string(&draft.variables).unwrap_or_else(|_| "[]".to_string());
        let result = query(
            r#"
                UPDATE email_templates SET
                    code = $1, name = $2, subject = $3, body_html = $4,
                    body_text = $5, variables = CAST($6 AS JSONB),
                    locale = $7, category = $8, is_active = $9,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $10
            "#,
        )
        .bind(&draft.code)
        .bind(&draft.name)
        .bind(&draft.subject)
        .bind(&draft.body_html)
        .bind(&draft.body_text)
        .bind(variables_json)
        .bind(&draft.locale)
        .bind(&draft.category)
        .bind(draft.is_active)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn delete_transactional_override_tx(
        tx: &mut DbTransaction<'_>,
        code: &str,
        locale: &str,
    ) -> Result<Option<i64>, ApiError> {
        query_scalar(
            r#"
                DELETE FROM email_templates
                WHERE code = $1
                  AND locale = $2
                  AND category = 'transactional'
                RETURNING id
            "#,
        )
        .bind(code)
        .bind(locale)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn set_template_active_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        active: bool,
    ) -> Result<bool, ApiError> {
        let result = query("UPDATE email_templates SET is_active = $1, updated_at = CURRENT_TIMESTAMP WHERE id = $2")
        .bind(active)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() > 0)
    }

    // ------------------------------------------------------------------
    // Campaigns
    // ------------------------------------------------------------------

    pub async fn insert_campaign_tx(
        tx: &mut DbTransaction<'_>,
        draft: &CampaignDraft,
        created_by: i64,
    ) -> Result<i64, ApiError> {
        query_scalar(
            r#"
                INSERT INTO email_campaigns
                    (name, campaign_type, topic, status, subject, body_html,
                     body_text, template_id, promotion_id, segment_id, created_by)
                VALUES ($1, $2, $3, 'draft', $4, $5, $6, $7, $8, $9, $10)
                RETURNING id
            "#,
        )
        .bind(&draft.name)
        .bind(&draft.campaign_type)
        .bind(&draft.topic)
        .bind(&draft.subject)
        .bind(&draft.body_html)
        .bind(&draft.body_text)
        .bind(draft.template_id)
        .bind(draft.promotion_id)
        .bind(draft.segment_id)
        .bind(created_by)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn get_campaign(pool: &DbPool, id: i64) -> Result<Option<EmailCampaign>, ApiError> {
        let sql =
            "SELECT {COLS} FROM email_campaigns WHERE id = $1".replace("{COLS}", CAMPAIGN_COLUMNS);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(campaign_from_row))
    }

    pub async fn list_campaigns(
        pool: &DbPool,
        status: Option<String>,
        campaign_type: Option<String>,
        page: i64,
        page_size: i64,
    ) -> Result<(Vec<EmailCampaign>, i64), ApiError> {
        let total: i64 = query_scalar(
            r#"
                SELECT COUNT(*) FROM email_campaigns
                WHERE ($1 IS NULL OR status = $1)
                  AND ($2 IS NULL OR campaign_type = $2)
            "#,
        )
        .bind(&status)
        .bind(&campaign_type)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        let page = page.clamp(1, 100_000);
        let page_size = page_size.clamp(1, 100);
        let sql = r#"
                SELECT {COLS} FROM email_campaigns
                WHERE ($1 IS NULL OR status = $1)
                  AND ($2 IS NULL OR campaign_type = $2)
                ORDER BY created_at DESC, id DESC
                LIMIT $3 OFFSET $4
            "#
        .replace("{COLS}", CAMPAIGN_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(&status)
            .bind(&campaign_type)
            .bind(page_size)
            .bind((page - 1).saturating_mul(page_size))
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((rows.iter().map(campaign_from_row).collect(), total))
    }

    pub async fn update_campaign_draft_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        draft: &CampaignDraft,
    ) -> Result<bool, ApiError> {
        let result = query(
            r#"
                UPDATE email_campaigns SET
                    name = $1, campaign_type = $2, topic = $3, subject = $4,
                    body_html = $5, body_text = $6, template_id = $7,
                    promotion_id = $8, segment_id = $9, updated_at = CURRENT_TIMESTAMP
                WHERE id = $10 AND status = 'draft'
            "#,
        )
        .bind(&draft.name)
        .bind(&draft.campaign_type)
        .bind(&draft.topic)
        .bind(&draft.subject)
        .bind(&draft.body_html)
        .bind(&draft.body_text)
        .bind(draft.template_id)
        .bind(draft.promotion_id)
        .bind(draft.segment_id)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn schedule_campaign_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        scheduled_at: DateTime<Utc>,
    ) -> Result<bool, ApiError> {
        let result = query(
            r#"
                UPDATE email_campaigns
                SET status = 'scheduled', scheduled_at = $1, updated_at = CURRENT_TIMESTAMP
                WHERE id = $2 AND status = 'draft'
            "#,
        )
        .bind(scheduled_at)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn cancel_campaign_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        cancelled_by: i64,
    ) -> Result<bool, ApiError> {
        let result = query(
            r#"
                UPDATE email_campaigns
                SET status = 'cancelled', cancelled_at = CURRENT_TIMESTAMP,
                    cancelled_by = $1, updated_at = CURRENT_TIMESTAMP
                WHERE id = $2 AND status IN ('scheduled', 'running')
            "#,
        )
        .bind(cancelled_by)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn add_campaign_counts_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        sent_delta: i32,
        failed_delta: i32,
    ) -> Result<(), ApiError> {
        query(
            r#"
                UPDATE email_campaigns
                SET sent_count = sent_count + $1, failed_count = failed_count + $2,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $3
            "#,
        )
        .bind(sent_delta)
        .bind(failed_delta)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Deliveries (outbox)
    // ------------------------------------------------------------------

    /// Enqueues one delivery. Returns `None` when a row with the same
    /// idempotency key already exists (duplicate suppressed).
    pub async fn insert_delivery_tx(
        tx: &mut DbTransaction<'_>,
        values: DeliveryValues<'_>,
    ) -> Result<Option<i64>, ApiError> {
        let DeliveryValues {
            campaign_id,
            kind,
            guest_id,
            topic,
            recipient_email,
            subject,
            body_html,
            body_text,
            voucher_id,
            idempotency_key,
        } = values;
        query_scalar(
            r#"
                INSERT INTO email_deliveries
                    (campaign_id, kind, guest_id, topic, recipient_email, subject,
                     body_html, body_text, voucher_id, idempotency_key)
                VALUES ($1, $2, $3, $4, LOWER($5), $6, $7, $8, $9, $10)
                ON CONFLICT (idempotency_key) DO NOTHING
                RETURNING id
            "#,
        )
        .bind(campaign_id)
        .bind(kind)
        .bind(guest_id)
        .bind(topic)
        .bind(recipient_email)
        .bind(subject)
        .bind(body_html)
        .bind(body_text)
        .bind(voucher_id)
        .bind(idempotency_key)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    /// Bulk-enqueues a batch of campaign deliveries in a single statement.
    pub async fn insert_deliveries_batch_tx(
        tx: &mut DbTransaction<'_>,
        rows: &[OwnedDeliveryValues],
    ) -> Result<usize, ApiError> {
        if rows.is_empty() {
            return Ok(0);
        }
        let mut campaign_ids: Vec<Option<i64>> = Vec::with_capacity(rows.len());
        let mut kinds: Vec<&str> = Vec::with_capacity(rows.len());
        let mut guest_ids: Vec<i64> = Vec::with_capacity(rows.len());
        let mut topics: Vec<&str> = Vec::with_capacity(rows.len());
        let mut recipient_emails: Vec<String> = Vec::with_capacity(rows.len());
        let mut subjects: Vec<&str> = Vec::with_capacity(rows.len());
        let mut body_htmls: Vec<&str> = Vec::with_capacity(rows.len());
        let mut body_texts: Vec<Option<&str>> = Vec::with_capacity(rows.len());
        let mut voucher_ids: Vec<Option<i64>> = Vec::with_capacity(rows.len());
        let mut idempotency_keys: Vec<&str> = Vec::with_capacity(rows.len());

        for row in rows {
            campaign_ids.push(row.campaign_id);
            kinds.push(row.kind.as_str());
            guest_ids.push(row.guest_id);
            topics.push(row.topic.as_str());
            recipient_emails.push(row.recipient_email.to_lowercase());
            subjects.push(row.subject.as_str());
            body_htmls.push(row.body_html.as_str());
            body_texts.push(row.body_text.as_deref());
            voucher_ids.push(row.voucher_id);
            idempotency_keys.push(row.idempotency_key.as_str());
        }

        let result = query(
            r#"
                INSERT INTO email_deliveries
                    (campaign_id, kind, guest_id, topic, recipient_email, subject,
                     body_html, body_text, voucher_id, idempotency_key)
                SELECT * FROM UNNEST(
                    $1::bigint[], $2::text[], $3::bigint[], $4::text[], $5::text[],
                    $6::text[], $7::text[], $8::text[], $9::bigint[], $10::text[]
                )
                ON CONFLICT (idempotency_key) DO NOTHING
            "#,
        )
        .bind(&campaign_ids)
        .bind(&kinds)
        .bind(&guest_ids)
        .bind(&topics)
        .bind(&recipient_emails)
        .bind(&subjects)
        .bind(&body_htmls)
        .bind(&body_texts)
        .bind(&voucher_ids)
        .bind(&idempotency_keys)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() as usize)
    }

    pub async fn list_deliveries_for_campaign(
        pool: &DbPool,
        campaign_id: i64,
        page: i64,
        page_size: i64,
    ) -> Result<(Vec<EmailDelivery>, i64), ApiError> {
        let page = page.clamp(1, 100_000);
        let page_size = page_size.clamp(1, 100);
        let total: i64 =
            query_scalar("SELECT COUNT(*) FROM email_deliveries WHERE campaign_id = $1")
                .bind(campaign_id)
                .fetch_one(pool)
                .await
                .map_err(ApiError::from)?;
        let sql = "SELECT {COLS} FROM email_deliveries WHERE campaign_id = $1 ORDER BY id DESC LIMIT $2 OFFSET $3"
        .replace("{COLS}", DELIVERY_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(campaign_id)
            .bind(page_size)
            .bind((page - 1).saturating_mul(page_size))
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((rows.iter().map(delivery_from_row).collect(), total))
    }

    // ------------------------------------------------------------------
    // Scheduler: campaign fan-out + birthday selection
    // ------------------------------------------------------------------

    /// Bookings arriving inside the pre-arrival window that have not been
    /// reminded yet. The `NOT EXISTS` against the delivery idempotency key
    /// makes the selection restart-safe: a queued/sent/failed row all count as
    /// "already handled".
    pub async fn due_pre_arrival_bookings(
        pool: &DbPool,
        today: chrono::NaiveDate,
        window_days: i64,
    ) -> Result<Vec<PreArrivalBooking>, ApiError> {
        let rows = query(
            r#"
            SELECT b.id,
                   g.id AS guest_id,
                   b.booking_number,
                   g.nick_name AS guest_name,
                   g.email AS guest_email,
                   b.check_in_date,
                   b.check_out_date,
                   r.room_number,
                   rt.name AS room_type_name,
                   g.language_preference
            FROM bookings b
            JOIN guests g ON g.id = b.guest_id
            LEFT JOIN rooms r ON r.id = b.room_id
            LEFT JOIN room_types rt ON rt.id = r.room_type_id
            WHERE b.status IN ('confirmed', 'pending')
              AND b.check_in_date >= $1
              AND b.check_in_date <= $2
              AND COALESCE(g.email, '') <> ''
              AND NOT EXISTS (
                  SELECT 1 FROM email_deliveries ed
                  WHERE ed.idempotency_key = 'pre-arrival:' || b.id::text
              )
            ORDER BY b.check_in_date
            LIMIT 500
            "#,
        )
        .bind(today)
        .bind(today + chrono::Duration::days(window_days))
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        Ok(rows
            .iter()
            .map(|row| PreArrivalBooking {
                id: row.get::<i64, _>("id"),
                guest_id: row.get::<i64, _>("guest_id"),
                booking_number: row
                    .try_get::<Option<String>, _>("booking_number")
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
                guest_name: row.try_get("guest_name").unwrap_or_default(),
                guest_email: row.try_get("guest_email").unwrap_or_default(),
                check_in_date: row.get("check_in_date"),
                check_out_date: row.get("check_out_date"),
                room_number: row
                    .try_get::<Option<String>, _>("room_number")
                    .ok()
                    .flatten(),
                room_type_name: row
                    .try_get::<Option<String>, _>("room_type_name")
                    .ok()
                    .flatten(),
                language_preference: row.try_get("language_preference").ok().flatten(),
            })
            .collect())
    }

    /// `guests.language_preference` for a single recipient — the first hop of
    /// the mail-locale chain for senders that only hold a `guest_id`.
    pub async fn guest_language_preference(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Option<String>, ApiError> {
        sqlx::query_scalar("SELECT language_preference FROM guests WHERE id = $1")
            .bind(guest_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)
            .map(|row| row.flatten())
    }

    /// Paged, campaign-independent delivery feed for the admin notification
    /// center. An empty `kinds` slice means "no kind filter"; `status` pins an
    /// exact delivery status when present. Returns the page, the filtered
    /// total, and a global queued+sending count for the bell badge.
    pub async fn list_deliveries_page(
        pool: &DbPool,
        kinds: &[&str],
        status: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<EmailDelivery>, i64, i64), ApiError> {
        // Both filter clauses are ALWAYS present so placeholder numbering stays
        // contiguous regardless of which filters are active.
        let count_sql = r#"
            SELECT COUNT(*) FROM email_deliveries
            WHERE (cardinality($1::text[]) = 0 OR kind = ANY($1))
              AND ($2::text IS NULL OR status = $2)
        "#;
        let total: i64 = query_scalar(count_sql)
            .bind(kinds)
            .bind(status)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

        let unread: i64 = query_scalar(
            "SELECT COUNT(*) FROM email_deliveries WHERE status IN ('queued', 'sending')",
        )
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        const DELIVERY_LIST_COLUMNS: &str = r#"
            id, campaign_id, kind, guest_id, topic, recipient_email, subject,
            ''::text AS body_html, NULL::text AS body_text, voucher_id, status,
            attempts, max_attempts, next_attempt_at, lease_owner, lease_expires_at,
            provider_message_id, idempotency_key, last_error, sent_at, created_at, updated_at
        "#;
        let page_sql = format!(
            "SELECT {DELIVERY_LIST_COLUMNS} FROM email_deliveries WHERE (cardinality($1::text[]) = 0 OR kind = ANY($1)) AND ($2::text IS NULL OR status = $2) ORDER BY id DESC LIMIT $3 OFFSET $4"
        );
        let rows = query(sqlx::AssertSqlSafe(&*page_sql))
            .bind(kinds)
            .bind(status)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        Ok((rows.iter().map(delivery_from_row).collect(), total, unread))
    }

    pub async fn due_scheduled_campaigns(pool: &DbPool) -> Result<Vec<EmailCampaign>, ApiError> {
        let sql = "SELECT {COLS} FROM email_campaigns WHERE status = 'scheduled' AND scheduled_at <= CURRENT_TIMESTAMP ORDER BY scheduled_at"
        .replace("{COLS}", CAMPAIGN_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(campaign_from_row).collect())
    }

    /// Campaigns stuck `running` past the point any live leader could still
    /// be expanding them — the leader died mid-expansion. Re-expanding is
    /// safe: `audience_batch` excludes guests that already have a delivery row.
    pub async fn stale_running_campaigns(pool: &DbPool) -> Result<Vec<EmailCampaign>, ApiError> {
        let sql = "SELECT {COLS} FROM email_campaigns WHERE status = 'running' AND started_at < CURRENT_TIMESTAMP - interval '15 minutes' ORDER BY started_at"
            .replace("{COLS}", CAMPAIGN_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(campaign_from_row).collect())
    }

    pub async fn mark_campaign_running(pool: &DbPool, id: i64) -> Result<bool, ApiError> {
        let result = query("UPDATE email_campaigns SET status = 'running', started_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP WHERE id = $1 AND status = 'scheduled'")
        .bind(id)
        .execute(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn refresh_campaign_total(pool: &DbPool, id: i64) -> Result<(), ApiError> {
        query("UPDATE email_campaigns SET total_recipients = (SELECT COUNT(*) FROM email_deliveries WHERE campaign_id = $1), updated_at = CURRENT_TIMESTAMP WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    /// Next batch of eligible recipients for a campaign that have no delivery
    /// row yet. Eligibility mirrors `count_audience`. `scope` intersects the
    /// campaign's segment rules: `Empty` fails closed, matching nobody.
    ///
    /// Segment rule params occupy `$4..` (topic, campaign_id, limit are
    /// `$1..$3`); sqlx binds positionally, so the clause binds are applied
    /// after the three fixed ones.
    pub async fn audience_batch(
        pool: &DbPool,
        topic: &str,
        campaign_id: i64,
        scope: &SegmentScope,
        limit: i64,
    ) -> Result<Vec<AudienceGuest>, ApiError> {
        let (segment_sql, clause) = match scope {
            SegmentScope::Unrestricted => (String::new(), None),
            SegmentScope::Empty => (" AND false".to_string(), None),
            SegmentScope::Rules(rules) => {
                let clause = segment_rules::compile_rules(rules, 4)?;
                (format!(" AND {}", clause.sql), Some(clause))
            }
        };
        let sql = format!(
            r#"
                SELECT g.id, g.email, g.first_name, g.nick_name, g.language_preference FROM guests g
                WHERE g.is_active IS TRUE
                  AND g.email IS NOT NULL AND length(trim(g.email)) > 0
                  AND EXISTS (SELECT 1 FROM notification_subscriptions ns
                              WHERE ns.guest_id = g.id AND ns.channel = 'email'
                                AND ns.topic = $1 AND ns.subscribed IS TRUE)
                  AND NOT EXISTS (SELECT 1 FROM email_suppressions es
                                  WHERE es.email = LOWER(g.email))
                  AND NOT EXISTS (SELECT 1 FROM email_deliveries d
                                  WHERE d.campaign_id = $2 AND d.guest_id = g.id){segment_sql}
                ORDER BY g.id
                LIMIT $3
            "#
        );
        let q = query(sqlx::AssertSqlSafe(&*sql))
            .bind(topic)
            .bind(campaign_id)
            .bind(limit);
        let q = match &clause {
            Some(clause) => segment_rules::apply_binds(q, &clause.binds),
            None => q,
        };
        let rows = q.fetch_all(pool).await.map_err(ApiError::from)?;
        Ok(rows.iter().map(audience_guest_from_row).collect())
    }

    /// Guests whose birthday (month, day) matches either provided pair, are
    /// eligible for the birthday topic, and have neither a voucher issued for
    /// `source_reference` nor a voucher from `promotion_id`. The latter guard
    /// keeps a prior-year promotion voucher from being selected repeatedly
    /// when the voucher insert's `(promotion_id, guest_id)` uniqueness guard
    /// rejects it. The second pair covers the Feb-29→Feb-28 policy; pass the
    /// same pair twice when unused.
    pub async fn birthday_targets(
        pool: &DbPool,
        params: BirthdayTargetParams<'_>,
    ) -> Result<Vec<AudienceGuest>, ApiError> {
        let BirthdayTargetParams {
            month1,
            day1,
            month2,
            day2,
            source_reference,
            promotion_id,
            limit,
        } = params;
        let rows = query(r#"
                SELECT g.id, g.email, g.first_name, g.nick_name, g.language_preference FROM guests g
                WHERE g.is_active IS TRUE
                  AND g.email IS NOT NULL AND length(trim(g.email)) > 0
                  AND g.date_of_birth IS NOT NULL
                  AND (
                      (EXTRACT(MONTH FROM g.date_of_birth) = $1 AND EXTRACT(DAY FROM g.date_of_birth) = $2)
                      OR (EXTRACT(MONTH FROM g.date_of_birth) = $3 AND EXTRACT(DAY FROM g.date_of_birth) = $4)
                  )
                  AND EXISTS (SELECT 1 FROM notification_subscriptions ns
                              WHERE ns.guest_id = g.id AND ns.channel = 'email'
                                AND ns.topic = 'birthday_voucher' AND ns.subscribed IS TRUE)
                  AND NOT EXISTS (SELECT 1 FROM email_suppressions es
                                  WHERE es.email = LOWER(g.email))
                  AND NOT EXISTS (SELECT 1 FROM vouchers v
                                  WHERE v.guest_id = g.id AND v.source_reference = $5)
                  AND NOT EXISTS (SELECT 1 FROM vouchers v
                                  WHERE v.guest_id = g.id AND v.promotion_id = $6)
                ORDER BY g.id
                LIMIT $7
            "#)
        .bind(month1)
        .bind(day1)
        .bind(month2)
        .bind(day2)
        .bind(source_reference)
        .bind(promotion_id)
        .bind(limit)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(rows.iter().map(audience_guest_from_row).collect())
    }

    /// Issues a birthday voucher. Conflict-tolerant on BOTH unique guards
    /// (one per promotion+guest, one per guest+source_reference): any
    /// conflict returns None and nothing is inserted.
    pub async fn insert_birthday_voucher_tx(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        guest_id: i64,
        code: &str,
        expires_at: DateTime<Utc>,
        source_reference: &str,
    ) -> Result<Option<i64>, ApiError> {
        query_scalar(
            r#"
                INSERT INTO vouchers
                    (promotion_id, guest_id, code, status, source, expires_at, source_reference)
                VALUES ($1, $2, $3, 'available', 'admin_issue', $4, $5)
                ON CONFLICT DO NOTHING
                RETURNING id
            "#,
        )
        .bind(promotion_id)
        .bind(guest_id)
        .bind(code)
        .bind(expires_at)
        .bind(source_reference)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn promotion_name(pool: &DbPool, id: i64) -> Result<Option<String>, ApiError> {
        query_scalar("SELECT name FROM promotions WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)
    }

    /// "Today" in the hotel's configured timezone (Postgres session timezone;
    pub async fn hotel_local_date(pool: &DbPool) -> Result<chrono::NaiveDate, ApiError> {
        let raw: String = query_scalar("SELECT to_char(LOCALTIMESTAMP, 'YYYY-MM-DD')")
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
        raw.parse()
            .map_err(|_| ApiError::Internal("Unparseable hotel-local date".to_string()))
    }

    // ------------------------------------------------------------------
    // Outbox worker
    // ------------------------------------------------------------------

    /// Atomically leases up to `batch` due deliveries for this worker:
    /// queued rows whose retry time has arrived, plus rows whose previous
    /// lease expired (crash recovery). Claiming increments `attempts`.
    pub async fn claim_due_deliveries(
        pool: &DbPool,
        worker_id: &str,
        batch: i64,
    ) -> Result<Vec<EmailDelivery>, ApiError> {
        let sql = r#"
                UPDATE email_deliveries SET
                    status = 'sending',
                    lease_owner = $1,
                    lease_expires_at = CURRENT_TIMESTAMP + INTERVAL '5 minutes',
                    attempts = attempts + 1,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id IN (
                    SELECT id FROM email_deliveries
                    WHERE (status = 'queued' AND next_attempt_at <= CURRENT_TIMESTAMP)
                       OR (status = 'sending' AND lease_expires_at < CURRENT_TIMESTAMP)
                    ORDER BY next_attempt_at
                    LIMIT $2
                    FOR UPDATE SKIP LOCKED
                )
                RETURNING {COLS}
            "#
        .replace("{COLS}", DELIVERY_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(worker_id)
            .bind(batch)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(delivery_from_row).collect())
    }

    /// Last-moment eligibility recheck: the guest must still exist, be
    /// active, and hold a live subscription for the topic.
    pub async fn is_guest_deliverable(
        pool: &DbPool,
        guest_id: i64,
        topic: &str,
    ) -> Result<bool, ApiError> {
        let count: i64 = query_scalar(
            r#"
                SELECT COUNT(*) FROM guests g
                WHERE g.id = $1 AND g.is_active IS TRUE
                  AND EXISTS (SELECT 1 FROM notification_subscriptions ns
                              WHERE ns.guest_id = g.id AND ns.channel = 'email'
                                AND ns.topic = $2 AND ns.subscribed IS TRUE)
            "#,
        )
        .bind(guest_id)
        .bind(topic)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(count > 0)
    }

    /// Existence + activity check for transactional deliveries, which do not
    /// require any `notification_subscriptions` row (see
    /// [`crate::modules::communications::validation::TRANSACTIONAL_KINDS`]).
    pub async fn is_guest_active(pool: &DbPool, guest_id: i64) -> Result<bool, ApiError> {
        let count: i64 =
            query_scalar("SELECT COUNT(*) FROM guests g WHERE g.id = $1 AND g.is_active IS TRUE")
                .bind(guest_id)
                .fetch_one(pool)
                .await
                .map_err(ApiError::from)?;
        Ok(count > 0)
    }

    /// Outcome UPDATEs are lease-guarded: `lease_owner` + `status='sending'`
    /// must still match the claiming worker. A send that outlived its
    /// 5-minute lease was re-claimed by another worker — the stale outcome
    /// then affects 0 rows instead of clobbering the successor's result or
    /// re-queueing an already-sent row.
    pub async fn mark_delivery_sent_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        worker_id: &str,
        provider_message_id: Option<&str>,
    ) -> Result<u64, ApiError> {
        query(
            r#"
                UPDATE email_deliveries SET
                    status = 'sent', sent_at = CURRENT_TIMESTAMP,
                    provider_message_id = $1, last_error = NULL,
                    lease_owner = NULL, lease_expires_at = NULL,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $2 AND lease_owner = $3 AND status = 'sending'
            "#,
        )
        .bind(provider_message_id)
        .bind(id)
        .bind(worker_id)
        .execute(&mut **tx)
        .await
        .map(|result| result.rows_affected())
        .map_err(ApiError::from)
    }

    /// `retry_at = Some(..)` requeues for retry; `None` marks terminally failed.
    pub async fn mark_delivery_failed_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        worker_id: &str,
        error: &str,
        retry_at: Option<DateTime<Utc>>,
    ) -> Result<u64, ApiError> {
        match retry_at {
            Some(retry_at) => query(
                r#"
                    UPDATE email_deliveries SET
                        status = 'queued', next_attempt_at = $1, last_error = $2,
                        lease_owner = NULL, lease_expires_at = NULL,
                        updated_at = CURRENT_TIMESTAMP
                    WHERE id = $3 AND lease_owner = $4 AND status = 'sending'
                "#,
            )
            .bind(retry_at)
            .bind(error)
            .bind(id)
            .bind(worker_id)
            .execute(&mut **tx)
            .await
            .map(|result| result.rows_affected())
            .map_err(ApiError::from),
            None => query(
                r#"
                    UPDATE email_deliveries SET
                        status = 'failed', last_error = $1,
                        lease_owner = NULL, lease_expires_at = NULL,
                        updated_at = CURRENT_TIMESTAMP
                    WHERE id = $2 AND lease_owner = $3 AND status = 'sending'
                "#,
            )
            .bind(error)
            .bind(id)
            .bind(worker_id)
            .execute(&mut **tx)
            .await
            .map(|result| result.rows_affected())
            .map_err(ApiError::from),
        }
    }

    /// Terminal skip without sending: `status` is 'suppressed' (consent or
    /// suppression-list recheck failed) or 'cancelled' (campaign cancelled).
    pub async fn mark_delivery_skipped_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        worker_id: &str,
        status: &str,
        reason: &str,
    ) -> Result<u64, ApiError> {
        query(
            r#"
                UPDATE email_deliveries SET
                    status = $1, last_error = $2,
                    lease_owner = NULL, lease_expires_at = NULL,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $3 AND lease_owner = $4 AND status = 'sending'
            "#,
        )
        .bind(status)
        .bind(reason)
        .bind(id)
        .bind(worker_id)
        .execute(&mut **tx)
        .await
        .map(|result| result.rows_affected())
        .map_err(ApiError::from)
    }

    /// Completes a running campaign once no deliveries remain in flight.
    pub async fn complete_campaign_if_done(
        pool: &DbPool,
        campaign_id: i64,
    ) -> Result<bool, ApiError> {
        let result = query(
            r#"
                UPDATE email_campaigns SET
                    status = 'completed', completed_at = CURRENT_TIMESTAMP,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $1 AND status = 'running'
                  AND NOT EXISTS (SELECT 1 FROM email_deliveries
                                  WHERE campaign_id = $1 AND status IN ('queued', 'sending'))
            "#,
        )
        .bind(campaign_id)
        .execute(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() > 0)
    }

    // ------------------------------------------------------------------
    // Cross-domain lookups
    // ------------------------------------------------------------------

    pub async fn promotion_status(
        pool: &DbPool,
        promotion_id: i64,
    ) -> Result<Option<String>, ApiError> {
        query_scalar("SELECT status FROM promotions WHERE id = $1")
            .bind(promotion_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)
    }

    /// Returns Some(email) for an existing guest (None email allowed), or
    /// Err(NotFound) when the guest does not exist.
    pub async fn get_guest_email(pool: &DbPool, guest_id: i64) -> Result<Option<String>, ApiError> {
        let row = query("SELECT email FROM guests WHERE id = $1")
            .bind(guest_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::NotFound("Guest not found".to_string()))?;
        Ok(row.try_get::<Option<String>, _>("email").ok().flatten())
    }

    // ------------------------------------------------------------------
    // Audience
    // ------------------------------------------------------------------

    /// Server-side audience counts for a topic, intersected with the
    /// campaign's segment scope. Never returns recipients. Segment rule params
    /// occupy `$2..` after `topic` ($1); `excluded_segment` counts
    /// otherwise-eligible guests the segment rules reject (`Empty` scope makes
    /// eligible 0 and excluded_segment the full otherwise-eligible count).
    pub async fn count_audience(
        pool: &DbPool,
        topic: &str,
        scope: &SegmentScope,
    ) -> Result<AudienceCount, ApiError> {
        // `eligible_sql`/`outside_sql` are injected into the two subselects.
        let (eligible_sql, outside_sql, clause) = match scope {
            SegmentScope::Unrestricted => (String::new(), " AND false".to_string(), None),
            SegmentScope::Empty => (" AND false".to_string(), String::new(), None),
            SegmentScope::Rules(rules) => {
                let clause = segment_rules::compile_rules(rules, 2)?;
                (
                    format!(" AND {}", clause.sql),
                    format!(" AND NOT COALESCE(({}), false)", clause.sql),
                    Some(clause),
                )
            }
        };
        let sql = format!(
            r#"
                SELECT
                    (SELECT COUNT(*) FROM guests g
                     WHERE g.is_active IS TRUE
                       AND g.email IS NOT NULL AND length(trim(g.email)) > 0
                       AND EXISTS (SELECT 1 FROM notification_subscriptions ns
                                   WHERE ns.guest_id = g.id AND ns.channel = 'email'
                                     AND ns.topic = $1 AND ns.subscribed IS TRUE)
                       AND NOT EXISTS (SELECT 1 FROM email_suppressions es
                                       WHERE es.email = LOWER(g.email)){eligible_sql}) AS eligible,
                    (SELECT COUNT(*) FROM guests g
                     WHERE g.is_active IS TRUE
                       AND (g.email IS NULL OR length(trim(g.email)) = 0)) AS excluded_no_email,
                    (SELECT COUNT(*) FROM guests g
                     WHERE g.is_active IS NOT TRUE) AS excluded_inactive,
                    (SELECT COUNT(*) FROM guests g
                     WHERE g.is_active IS TRUE
                       AND g.email IS NOT NULL AND length(trim(g.email)) > 0
                       AND NOT EXISTS (SELECT 1 FROM notification_subscriptions ns
                                       WHERE ns.guest_id = g.id AND ns.channel = 'email'
                                         AND ns.topic = $1 AND ns.subscribed IS TRUE)) AS excluded_unsubscribed,
                    (SELECT COUNT(*) FROM guests g
                     WHERE g.is_active IS TRUE
                       AND g.email IS NOT NULL AND length(trim(g.email)) > 0
                       AND EXISTS (SELECT 1 FROM notification_subscriptions ns
                                   WHERE ns.guest_id = g.id AND ns.channel = 'email'
                                     AND ns.topic = $1 AND ns.subscribed IS TRUE)
                       AND EXISTS (SELECT 1 FROM email_suppressions es
                                   WHERE es.email = LOWER(g.email))) AS excluded_suppressed,
                    (SELECT COUNT(*) FROM guests g
                     WHERE g.is_active IS TRUE
                       AND g.email IS NOT NULL AND length(trim(g.email)) > 0
                       AND EXISTS (SELECT 1 FROM notification_subscriptions ns
                                   WHERE ns.guest_id = g.id AND ns.channel = 'email'
                                     AND ns.topic = $1 AND ns.subscribed IS TRUE)
                       AND NOT EXISTS (SELECT 1 FROM email_suppressions es
                                       WHERE es.email = LOWER(g.email)){outside_sql}) AS excluded_segment
            "#
        );
        let q = query(sqlx::AssertSqlSafe(&*sql)).bind(topic);
        let q = match &clause {
            // Both subselects reuse the same $2.. params — the clause binds
            // are bound once.
            Some(clause) => segment_rules::apply_binds(q, &clause.binds),
            None => q,
        };
        let row = q.fetch_one(pool).await.map_err(ApiError::from)?;
        Ok(AudienceCount {
            eligible: row.try_get("eligible").unwrap_or_default(),
            excluded_no_email: row.try_get("excluded_no_email").unwrap_or_default(),
            excluded_inactive: row.try_get("excluded_inactive").unwrap_or_default(),
            excluded_unsubscribed: row.try_get("excluded_unsubscribed").unwrap_or_default(),
            excluded_suppressed: row.try_get("excluded_suppressed").unwrap_or_default(),
            excluded_segment: row.try_get("excluded_segment").unwrap_or_default(),
        })
    }
}
