//! Input validation and template rendering for the communications module.

use std::collections::HashMap;

use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;

use super::models::{CampaignInput, SuppressionInput, TemplateInput};

pub const TOPICS: [&str; 3] = ["announcement", "promotion", "birthday_voucher"];
pub const CAMPAIGN_TYPES: [&str; 2] = ["announcement", "promotion"];
pub const SUPPRESSION_REASONS: [&str; 4] = ["unsubscribe", "bounce", "complaint", "manual"];

/// Delivery kinds that are part of the service (booking lifecycle) rather than
/// marketing. The worker lets these bypass the per-topic subscription gate —
/// no `notification_subscriptions` row can even exist for their topics — while
/// hard suppressions (bounce/complaint/manual) still apply.
pub const TRANSACTIONAL_KINDS: [&str; 6] = [
    "booking_confirmation",
    "online_room_assignment",
    "payment_receipt_request",
    "payment_rejected",
    "checkout_receipt",
    "pre_arrival_reminder",
];

/// Whether the worker must hold a live per-topic subscription before sending.
pub fn requires_topic_subscription(kind: &str) -> bool {
    !TRANSACTIONAL_KINDS.contains(&kind)
}

/// Marketing kinds are the complement of the transactional set within the
/// kinds the schema allows (see `email_deliveries_kind_check`).
pub const MARKETING_KINDS: [&str; 2] = ["campaign", "birthday_voucher"];

/// Priority tier label for a delivery kind: transactional service mail vs
/// marketing. Unknown kinds default to marketing (non-urgent).
pub fn delivery_tier(kind: &str) -> &'static str {
    if TRANSACTIONAL_KINDS.contains(&kind) {
        "transactional"
    } else {
        "marketing"
    }
}

const MAX_BODY_CHARS: usize = 200_000;

#[derive(Debug, Clone)]
pub struct CampaignDraft {
    pub name: String,
    pub campaign_type: String,
    pub topic: String,
    pub subject: String,
    pub body_html: String,
    pub body_text: Option<String>,
    pub template_id: Option<i64>,
    pub promotion_id: Option<i64>,
    pub segment_id: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct TemplateDraft {
    pub code: String,
    pub name: String,
    pub subject: String,
    pub body_html: String,
    pub body_text: Option<String>,
    pub variables: Vec<String>,
    pub locale: String,
    pub category: String,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct SuppressionDraft {
    pub email: String,
    pub reason: String,
    pub notes: Option<String>,
}

pub(super) fn sanitize_required_header_line(
    value: &str,
    field: &str,
    min: usize,
    max: usize,
) -> Result<String, ApiError> {
    let value = Sanitizer::sanitize_header_line(value);
    let len = value.chars().count();
    if len < min || len > max {
        return Err(ApiError::BadRequest(format!(
            "{field} must be between {min} and {max} characters"
        )));
    }
    Ok(value)
}

fn sanitize_required_text(
    value: &str,
    field: &str,
    min: usize,
    max: usize,
) -> Result<String, ApiError> {
    let value = Sanitizer::sanitize_notes(value).trim().to_string();
    let len = value.chars().count();
    if len < min || len > max {
        return Err(ApiError::BadRequest(format!(
            "{field} must be between {min} and {max} characters"
        )));
    }
    Ok(value)
}

fn sanitize_optional_text(
    value: Option<String>,
    field: &str,
    max: usize,
) -> Result<Option<String>, ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = Sanitizer::sanitize_notes(&value).trim().to_string();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > max {
        return Err(ApiError::BadRequest(format!(
            "{field} cannot exceed {max} characters"
        )));
    }
    Ok(Some(value))
}

/// Standard email template variables allowed on persisted templates.
pub const ALLOWED_TEMPLATE_VARIABLES: &[&str] = &[
    "first_name",
    "full_name",
    "email",
    "guest_name",
    "hotel_name",
    "booking_number",
    "check_in_date",
    "check_out_date",
    "room_number",
    "unsubscribe_url",
];

/// Sanitize email body HTML using an explicit email-safe allowlist of tags,
/// attributes, and URL schemes (no `<script>`, `<iframe>`, `on*` handlers,
/// `javascript:`, or `data:` URLs).
pub fn sanitize_email_html(html: &str) -> String {
    ammonia::Builder::default()
        .tags(std::collections::HashSet::from([
            "a",
            "b",
            "blockquote",
            "br",
            "caption",
            "code",
            "div",
            "em",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "hr",
            "i",
            "img",
            "li",
            "ol",
            "p",
            "pre",
            "small",
            "span",
            "strong",
            "table",
            "tbody",
            "td",
            "tfoot",
            "th",
            "thead",
            "tr",
            "u",
            "ul",
        ]))
        .generic_attributes(std::collections::HashSet::from([
            "align", "bgcolor", "title", "width", "height",
        ]))
        .tag_attributes(std::collections::HashMap::from([
            ("a", std::collections::HashSet::from(["href", "target"])),
            ("img", std::collections::HashSet::from(["src", "alt"])),
            (
                "table",
                std::collections::HashSet::from(["border", "cellpadding", "cellspacing"]),
            ),
            (
                "td",
                std::collections::HashSet::from(["colspan", "rowspan", "valign"]),
            ),
            (
                "th",
                std::collections::HashSet::from(["colspan", "rowspan", "valign"]),
            ),
        ]))
        .url_schemes(std::collections::HashSet::from(["http", "https", "mailto"]))
        .clean(html)
        .to_string()
}

pub(super) fn validate_body_without_header_drop(value: &str) -> Result<String, ApiError> {
    validate_body(value, "body_html")
}

fn validate_body(value: &str, field: &str) -> Result<String, ApiError> {
    let sanitized = sanitize_email_html(value).trim().to_string();
    if sanitized.is_empty() {
        return Err(ApiError::BadRequest(format!("{field} is required")));
    }
    if sanitized.chars().count() > MAX_BODY_CHARS {
        return Err(ApiError::BadRequest(format!(
            "{field} cannot exceed {MAX_BODY_CHARS} characters"
        )));
    }
    Ok(sanitized)
}

fn is_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Delivery statuses allowed by `email_deliveries_status_check`.
pub const DELIVERY_STATUSES: [&str; 6] = [
    "queued",
    "sending",
    "sent",
    "failed",
    "suppressed",
    "cancelled",
];

pub fn validate_delivery_status(status: &str) -> Result<String, ApiError> {
    if DELIVERY_STATUSES.contains(&status) {
        Ok(status.to_string())
    } else {
        Err(ApiError::BadRequest(format!(
            "Unknown delivery status '{status}'."
        )))
    }
}

pub fn validate_topic(topic: &str) -> Result<String, ApiError> {
    let topic = topic.trim().to_ascii_lowercase();
    if TOPICS.contains(&topic.as_str()) {
        Ok(topic)
    } else {
        Err(ApiError::BadRequest(
            "Unsupported notification topic".to_string(),
        ))
    }
}

pub fn validate_email(value: &str) -> Result<String, ApiError> {
    let email = value.trim().to_ascii_lowercase();
    let len = email.chars().count();
    let shape_ok = (3..=255).contains(&len)
        && !email.contains(char::is_whitespace)
        && email
            .split_once('@')
            .is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.'));
    if shape_ok {
        Ok(email)
    } else {
        Err(ApiError::BadRequest("Invalid email address".to_string()))
    }
}

pub fn validate_campaign_input(input: CampaignInput) -> Result<CampaignDraft, ApiError> {
    let campaign_type = input.campaign_type.trim().to_ascii_lowercase();
    if !CAMPAIGN_TYPES.contains(&campaign_type.as_str()) {
        return Err(ApiError::BadRequest(
            "Unsupported campaign type".to_string(),
        ));
    }
    let promotion_id = match (campaign_type.as_str(), input.promotion_id) {
        ("promotion", Some(promotion_id)) if promotion_id > 0 => Some(promotion_id),
        ("promotion", _) => {
            return Err(ApiError::BadRequest(
                "Promotion campaigns require a valid promotion".to_string(),
            ));
        }
        _ => None,
    };
    let segment_id = match input.segment_id {
        Some(id) if id > 0 => Some(id),
        Some(_) => {
            return Err(ApiError::BadRequest("Invalid segment".to_string()));
        }
        None => None,
    };
    Ok(CampaignDraft {
        name: sanitize_required_text(&input.name, "name", 1, 160)?,
        topic: campaign_type.clone(),
        campaign_type,
        subject: sanitize_required_header_line(&input.subject, "subject", 1, 255)?,
        body_html: validate_body(&input.body_html, "body_html")?,
        body_text: sanitize_optional_text(input.body_text, "body_text", MAX_BODY_CHARS)?,
        template_id: input.template_id,
        promotion_id,
        segment_id,
    })
}

pub const TEMPLATE_CATEGORIES: [&str; 2] = ["campaign", "transactional"];

pub fn validate_template_category(raw: Option<&str>) -> Result<String, ApiError> {
    let category = raw.unwrap_or("campaign").trim().to_ascii_lowercase();
    if TEMPLATE_CATEGORIES.contains(&category.as_str()) {
        Ok(category)
    } else {
        Err(ApiError::BadRequest(format!(
            "Unsupported template category '{category}'; expected 'campaign' or 'transactional'"
        )))
    }
}

pub fn validate_template_input(input: TemplateInput) -> Result<TemplateDraft, ApiError> {
    let code = input.code.trim().to_ascii_lowercase();
    if code.is_empty() || code.chars().count() > 50 || !is_identifier(&code) {
        return Err(ApiError::BadRequest(
            "Template code must be lowercase letters, digits, or underscores (max 50)".to_string(),
        ));
    }
    let category = validate_template_category(input.category.as_deref())?;
    let locale =
        super::transactional_templates::validate_supported_locale(input.locale.as_deref())?
            .as_str()
            .to_string();

    let variables = if category == "transactional" {
        let catalog_allowed = super::transactional_templates::allowed_variables_for(&code)
            .ok_or_else(|| {
                ApiError::BadRequest(format!("Unknown transactional template code '{code}'"))
            })?;
        match input.variables {
            Some(list) => {
                for variable in &list {
                    if !catalog_allowed.contains(variable) {
                        return Err(ApiError::BadRequest(format!(
                            "Variable '{variable}' is not allowed for transactional template '{code}'"
                        )));
                    }
                }
                if list.is_empty() {
                    catalog_allowed
                } else {
                    list
                }
            }
            None => catalog_allowed,
        }
    } else {
        let list = input.variables.unwrap_or_default();
        for variable in &list {
            if !is_identifier(variable)
                || variable.chars().count() > 50
                || !ALLOWED_TEMPLATE_VARIABLES.contains(&variable.as_str())
            {
                return Err(ApiError::BadRequest(format!(
                    "Invalid or unsupported template variable name: {variable}"
                )));
            }
        }
        list
    };

    let subject = sanitize_required_header_line(&input.subject, "subject", 1, 255)?;
    let body_html = validate_body(&input.body_html, "body_html")?;
    let body_text = sanitize_optional_text(input.body_text, "body_text", MAX_BODY_CHARS)?;

    let validation_allowed: Vec<String> = if category == "transactional" || !variables.is_empty() {
        variables.clone()
    } else {
        ALLOWED_TEMPLATE_VARIABLES
            .iter()
            .map(|v| (*v).to_string())
            .collect()
    };
    validate_placeholder_tokens(&subject, &validation_allowed)?;
    validate_placeholder_tokens(&body_html, &validation_allowed)?;
    if let Some(text) = body_text.as_deref() {
        validate_placeholder_tokens(text, &validation_allowed)?;
    }

    Ok(TemplateDraft {
        code,
        name: sanitize_required_text(&input.name, "name", 1, 100)?,
        subject,
        body_html,
        body_text,
        variables,
        locale,
        category,
        is_active: input.is_active.unwrap_or(true),
    })
}

fn validate_placeholder_tokens(text: &str, allowed: &[String]) -> Result<(), ApiError> {
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            return Err(ApiError::BadRequest(
                "Unterminated template variable".to_string(),
            ));
        };
        let name = after[..end].trim();
        if !allowed.iter().any(|item| item == name) {
            return Err(ApiError::BadRequest(format!(
                "Unknown template variable: {name}"
            )));
        }
        rest = &after[end + 2..];
    }
    Ok(())
}

pub fn validate_suppression_input(input: SuppressionInput) -> Result<SuppressionDraft, ApiError> {
    let reason = input.reason.trim().to_ascii_lowercase();
    if !SUPPRESSION_REASONS.contains(&reason.as_str()) {
        return Err(ApiError::BadRequest(
            "Unsupported suppression reason".to_string(),
        ));
    }
    Ok(SuppressionDraft {
        email: validate_email(&input.email)?,
        reason,
        notes: sanitize_optional_text(input.notes, "notes", 1000)?,
    })
}

pub fn html_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

/// Substitutes `{{variable}}` tokens in `body`. Every referenced variable must
/// be in `allowed` and have a value in `vars`; values are HTML-escaped so a
/// substituted value can never inject markup.
pub fn render_template(
    body: &str,
    vars: &HashMap<String, String>,
    allowed: &[String],
) -> Result<String, ApiError> {
    render_template_with(body, vars, allowed, true)
}

/// Substitutes `{{variable}}` tokens in plain-text subjects and `body_text`
/// without HTML-escaping `&`, `<`, `'`, etc.
pub fn render_template_plain(
    text: &str,
    vars: &HashMap<String, String>,
    allowed: &[String],
) -> Result<String, ApiError> {
    render_template_with(text, vars, allowed, false)
}

fn render_template_with(
    body: &str,
    vars: &HashMap<String, String>,
    allowed: &[String],
    escape_values: bool,
) -> Result<String, ApiError> {
    let mut rendered = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find("{{") {
        rendered.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            return Err(ApiError::BadRequest(
                "Unterminated template variable".to_string(),
            ));
        };
        let name = after[..end].trim();
        if !allowed.iter().any(|a| a == name) {
            return Err(ApiError::BadRequest(format!(
                "Unknown template variable: {name}"
            )));
        }
        let Some(value) = vars.get(name) else {
            return Err(ApiError::BadRequest(format!(
                "Missing value for template variable: {name}"
            )));
        };
        if escape_values {
            rendered.push_str(&html_escape(value));
        } else {
            rendered.push_str(value);
        }
        rest = &after[end + 2..];
    }
    rendered.push_str(rest);
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transactional_kinds_bypass_topic_subscriptions() {
        for kind in TRANSACTIONAL_KINDS {
            assert!(
                !requires_topic_subscription(kind),
                "{kind} is transactional and must not require a subscription"
            );
        }
        // Marketing kinds keep the full consent gate.
        assert!(requires_topic_subscription("campaign"));
        assert!(requires_topic_subscription("birthday_voucher"));
        // Unknown kinds fail closed: they keep the stricter gate.
        assert!(requires_topic_subscription("something_new"));
    }

    fn campaign_input(campaign_type: &str, promotion_id: Option<i64>) -> CampaignInput {
        CampaignInput {
            name: "Guest update".to_string(),
            campaign_type: campaign_type.to_string(),
            subject: "Your upcoming stay".to_string(),
            body_html: "<p>Welcome</p>".to_string(),
            body_text: None,
            template_id: None,
            promotion_id,
            segment_id: None,
        }
    }

    #[test]
    fn announcement_discards_an_irrelevant_promotion_id() {
        let draft = validate_campaign_input(campaign_input("announcement", Some(999))).unwrap();

        assert_eq!(draft.campaign_type, "announcement");
        assert_eq!(draft.promotion_id, None);
    }

    #[test]
    fn promotion_requires_a_positive_promotion_id() {
        for promotion_id in [None, Some(0), Some(-1)] {
            assert!(validate_campaign_input(campaign_input("promotion", promotion_id)).is_err());
        }
        assert_eq!(
            validate_campaign_input(campaign_input("promotion", Some(4)))
                .unwrap()
                .promotion_id,
            Some(4)
        );
    }

    #[test]
    fn render_substitutes_and_escapes() {
        let vars = HashMap::from([("name".to_string(), "<b>Amy & Co</b>".to_string())]);
        let allowed = vec!["name".to_string()];
        let out = render_template("Hi {{name}}!", &vars, &allowed).unwrap();
        assert_eq!(out, "Hi &lt;b&gt;Amy &amp; Co&lt;/b&gt;!");
    }

    #[test]
    fn render_rejects_unknown_variable() {
        let vars = HashMap::new();
        assert!(render_template("{{evil}}", &vars, &[]).is_err());
    }

    #[test]
    fn render_rejects_unterminated_token() {
        let vars = HashMap::new();
        assert!(render_template("Hi {{name", &vars, &["name".to_string()]).is_err());
    }

    #[test]
    fn email_validation_normalizes() {
        assert_eq!(
            validate_email(" Jane@Example.COM ").unwrap(),
            "jane@example.com"
        );
        assert!(validate_email("nope").is_err());
        assert!(validate_email("a b@x.com").is_err());
    }
}
