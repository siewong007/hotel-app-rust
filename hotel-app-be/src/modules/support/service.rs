//! Guest support workflow rules.

use chrono::{Duration, Utc};
use serde_json::json;
use uuid::Uuid;

use super::hub::{SupportEvent, SupportHub};
use super::models::{
    CreateGuestSupportConversationRequest, CreateStaffConversationRequest,
    GuestSupportConversation, GuestSupportConversationDetail, GuestSupportConversationListResponse,
    GuestSupportMessageRequest, SupportActionInput, SupportConversationDetail,
    SupportConversationListResponse, SupportListQuery, SupportMessageRequest,
};
use super::repository::{
    ConversationFilters, ConversationMutation, NewConversation, SupportEventValues,
    SupportRepository,
};
use super::validation;
use crate::core::code_setup_cache;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::middleware::check_permission;
use crate::core::settings_cache;
use crate::models::AuditEvent;
use crate::modules::guests::repository::GuestRepository;
use crate::services::audit::AuditLog;
use crate::utils::pagination::normalize_pagination;

const DEFAULT_REOPEN_WINDOW_DAYS: i64 = 7;
// Mirrors the seeded `support_categories` system setting (patch
// `0019_guest_relations.sql`); keep in sync with
// `validation::SUPPORT_CATEGORIES` and the DB CHECK constraint.
const DEFAULT_SUPPORT_CATEGORIES: &[&str] = &[
    "booking",
    "stay",
    "billing",
    "loyalty",
    "technical",
    "other",
    "service_request",
    "complaint",
];

fn request_id_is_valid(value: Option<&str>) -> Result<(), ApiError> {
    if value.is_some_and(|value| value.trim().is_empty() || value.chars().count() > 128) {
        return Err(ApiError::BadRequest(
            "Invalid client request identifier".to_string(),
        ));
    }
    Ok(())
}

fn subject_for_category(category: &str) -> String {
    format!(
        "{} support request",
        category
            .split('_')
            .map(|word| {
                let mut characters = word.chars();
                match characters.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), characters.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    )
}

fn conversation_number() -> String {
    let suffix = Uuid::new_v4().simple().to_string();
    format!(
        "SUP-{}-{}",
        Utc::now().format("%Y%m%d"),
        suffix[..8].to_ascii_uppercase()
    )
}

async fn support_enabled(pool: &DbPool) -> bool {
    matches!(
        settings_cache::get_string(pool, "support_enabled", "true")
            .await
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "true" | "1" | "yes" | "on"
    )
}

async fn enabled_support_categories(pool: &DbPool) -> Vec<String> {
    if let Ok(items) = code_setup_cache::get_active_codes(pool, "SUPPORT_CATEGORY").await
        && !items.is_empty()
    {
        let mut codes: Vec<String> = items.into_iter().map(|item| item.code).collect();
        codes.sort();
        codes.dedup();
        return codes;
    }

    let raw = settings_cache::get_string(
        pool,
        "support_categories",
        r#"["booking","stay","billing","loyalty","technical","other","service_request","complaint"]"#,
    )
    .await;
    let mut categories = serde_json::from_str::<Vec<String>>(&raw)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|value| validation::validate_category(&value).ok())
        .collect::<Vec<_>>();
    categories.sort();
    categories.dedup();
    if categories.is_empty() {
        DEFAULT_SUPPORT_CATEGORIES
            .iter()
            .map(|category| (*category).to_string())
            .collect()
    } else {
        categories
    }
}

async fn validate_enabled_support_category(pool: &DbPool, value: &str) -> Result<String, ApiError> {
    let normalized = validation::normalized_choice(value);
    let enabled = enabled_support_categories(pool).await;
    if enabled.iter().any(|item| item == &normalized) {
        return Ok(normalized);
    }
    if let Ok(items) = code_setup_cache::get_active_codes(pool, "SUPPORT_CATEGORY").await
        && !items.is_empty()
    {
        if let Some(exact) = items
            .into_iter()
            .find(|item| item.code == value.trim() || item.code == normalized)
        {
            return Ok(exact.code);
        }
        return Err(ApiError::BadRequest(
            "This support category is currently unavailable".to_string(),
        ));
    }

    let category = validation::validate_category(value)?;
    if enabled.iter().any(|item| item == &category) {
        Ok(category)
    } else {
        Err(ApiError::BadRequest(
            "This support category is currently unavailable".to_string(),
        ))
    }
}

async fn reopen_window_days(pool: &DbPool) -> i64 {
    settings_cache::get_positive_i32(
        pool,
        "support_reopen_window_days",
        DEFAULT_REOPEN_WINDOW_DAYS as i32,
    )
    .await as i64
}

async fn priority_sla(pool: &DbPool, priority: &str) -> (Duration, Duration) {
    let (first_default, resolution_default) = match priority {
        "urgent" => (5, 30),
        "high" => (15, 120),
        "low" => (240, 1_440),
        _ => (60, 480),
    };
    let first = settings_cache::get_positive_i32(
        pool,
        &format!("support_first_response_{priority}_minutes"),
        first_default,
    )
    .await;
    let resolution = settings_cache::get_positive_i32(
        pool,
        &format!("support_resolution_{priority}_minutes"),
        resolution_default,
    )
    .await;
    (
        Duration::minutes(i64::from(first)),
        Duration::minutes(i64::from(resolution)),
    )
}

fn rebase_sla_due_at(
    due_at: Option<chrono::DateTime<Utc>>,
    previous_sla: Duration,
    next_sla: Duration,
) -> Option<chrono::DateTime<Utc>> {
    due_at.map(|due_at| due_at - previous_sla + next_sla)
}

fn is_active_status(status: &str) -> bool {
    matches!(status, "waiting_for_staff" | "waiting_for_guest")
}

async fn can_manage(pool: &DbPool, user_id: i64) -> Result<bool, ApiError> {
    match check_permission(pool, user_id, "support:manage").await {
        Ok(()) => Ok(true),
        Err(ApiError::Forbidden(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

async fn require_action_permission(
    pool: &DbPool,
    user_id: i64,
    action: &str,
) -> Result<(), ApiError> {
    let permission = match action {
        "claim" | "assign" | "release" => "support:assign",
        "escalate" => "support:escalate",
        "set_priority" | "close" | "reopen" => "support:manage",
        "resolve" | "add_internal_note" => "support:write",
        _ => {
            return Err(ApiError::BadRequest(
                "Unsupported support action".to_string(),
            ));
        }
    };
    check_permission(pool, user_id, permission).await
}

fn ensure_owner_or_manager(
    assigned_to_user_id: Option<i64>,
    actor_id: i64,
    is_manager: bool,
) -> Result<(), ApiError> {
    if is_manager || assigned_to_user_id == Some(actor_id) {
        return Ok(());
    }
    if assigned_to_user_id.is_none() {
        return Err(ApiError::Conflict(
            "Claim this conversation before taking that action".to_string(),
        ));
    }
    Err(ApiError::Forbidden(
        "This conversation is assigned to another staff member".to_string(),
    ))
}

fn reopen_allowed(resolved_at: Option<chrono::DateTime<Utc>>, window_days: i64) -> bool {
    resolved_at.is_some_and(|resolved_at| resolved_at >= Utc::now() - Duration::days(window_days))
}

fn guest_view(
    conversation: &super::models::SupportConversation,
    window_days: i64,
) -> GuestSupportConversation {
    let summary = &conversation.summary;
    GuestSupportConversation {
        id: summary.id,
        category: summary.category.clone(),
        status: summary.status.clone(),
        assigned_team: "Hotel support team".to_string(),
        booking_id: summary.booking_id,
        subject: conversation.subject.clone(),
        created_at: conversation.created_at,
        updated_at: conversation.updated_at,
        last_activity_at: summary.last_activity_at,
        first_response_at: summary.first_response_at,
        resolved_at: summary.resolved_at,
        closed_at: summary.closed_at,
        resolution_summary: conversation.resolution_summary.clone(),
        can_reopen: summary.status == "resolved"
            && reopen_allowed(summary.resolved_at, window_days),
        version: summary.version,
    }
}

async fn staff_detail(
    pool: &DbPool,
    conversation_id: i64,
) -> Result<SupportConversationDetail, ApiError> {
    let conversation = SupportRepository::find_conversation(pool, conversation_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Support conversation not found".to_string()))?;
    let messages = SupportRepository::list_messages(pool, conversation_id).await?;
    let events = SupportRepository::list_events(pool, conversation_id).await?;
    Ok(SupportConversationDetail {
        conversation,
        messages,
        events,
    })
}

/// List staff queue entries with server-side filters and SLA metrics.
pub async fn list_staff_conversations(
    pool: &DbPool,
    actor_id: i64,
    query: SupportListQuery,
) -> Result<SupportConversationListResponse, ApiError> {
    if let Some(status) = query.status.as_deref() {
        validation::validate_status(status)?;
    }
    if let Some(priority) = query.priority.as_deref() {
        validation::validate_priority(priority)?;
    }
    if let Some(queue) = query.queue.as_deref() {
        let queue = validation::normalized_choice(queue);
        if ![
            "unassigned",
            "mine",
            "waiting_for_staff",
            "waiting_for_guest",
            "at_risk",
            "resolved",
            "closed",
        ]
        .contains(&queue.as_str())
        {
            return Err(ApiError::BadRequest(
                "Unsupported support queue".to_string(),
            ));
        }
    }

    let normalized_queue = query.queue.as_deref().map(validation::normalized_choice);
    let normalized_status = query.status.as_deref().map(validation::normalized_choice);
    let normalized_priority = query.priority.as_deref().map(validation::normalized_choice);
    let pagination = normalize_pagination(query.page, query.page_size, 20, 100);
    let (total, items) = SupportRepository::list_conversations(
        pool,
        ConversationFilters {
            viewer_id: actor_id,
            queue: normalized_queue.as_deref(),
            status: normalized_status.as_deref(),
            priority: normalized_priority.as_deref(),
            assigned_to_user_id: query.assigned_to_user_id,
            search: query.search.as_deref(),
            page_size: pagination.page_size,
            offset: pagination.offset,
        },
    )
    .await?;
    let metrics = SupportRepository::queue_metrics(pool).await?;
    Ok(SupportConversationListResponse {
        items,
        total,
        page: pagination.page,
        page_size: pagination.page_size,
        metrics,
    })
}

pub async fn get_staff_conversation(
    pool: &DbPool,
    conversation_id: i64,
) -> Result<SupportConversationDetail, ApiError> {
    staff_detail(pool, conversation_id).await
}

pub async fn list_support_agents(
    pool: &DbPool,
) -> Result<Vec<super::models::SupportAgent>, ApiError> {
    SupportRepository::list_agents(pool).await
}

/// File a support conversation on a guest's behalf (walk-in, phone call,
/// complaint desk). The conversation lands in the staff queue as
/// `waiting_for_staff` with the opening message authored by the staff member.
///
/// Category validation mirrors the guest-create path exactly — the static
/// allowlist plus the enabled `support_categories` setting. `support_enabled`
/// is deliberately not consulted: that toggle gates the guest portal, not
/// staff work on a guest's behalf.
pub async fn create_staff_conversation(
    pool: &DbPool,
    hub: &SupportHub,
    actor_id: i64,
    request: CreateStaffConversationRequest,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<SupportConversationDetail, ApiError> {
    if !GuestRepository::exists(pool, request.guest_id).await? {
        return Err(ApiError::NotFound("Guest not found".to_string()));
    }
    let category = validate_enabled_support_category(pool, &request.category).await?;
    let message = validation::sanitize_required_message(&request.message)?;
    let subject = validation::sanitize_optional_subject(request.subject)?
        .unwrap_or_else(|| subject_for_category(&category));
    if let Some(booking_id) = request.booking_id
        && !SupportRepository::booking_belongs_to_guest(pool, booking_id, request.guest_id).await?
    {
        return Err(ApiError::NotFound("Booking not found".to_string()));
    }
    let priority = match request.priority.as_deref() {
        Some(value) => validation::validate_priority(value)?,
        None => "normal".to_string(),
    };
    // Assigning on create is the same privilege as the `assign` action, so it
    // keeps the action's permission and active-agent checks.
    if let Some(assignee_id) = request.assignee_id {
        check_permission(pool, actor_id, "support:assign").await?;
        if !SupportRepository::is_active_support_agent(pool, assignee_id).await? {
            return Err(ApiError::BadRequest(
                "Selected user is not an active support agent".to_string(),
            ));
        }
    }
    let (first_sla, resolution_sla) = priority_sla(pool, &priority).await;
    let now = Utc::now();
    let number = conversation_number();
    let new_conversation = NewConversation {
        conversation_number: &number,
        guest_id: request.guest_id,
        booking_id: request.booking_id,
        subject: &subject,
        category: &category,
        priority: &priority,
        first_response_due_at: now + first_sla,
        resolution_due_at: now + resolution_sla,
    };
    let mut transaction = pool.begin().await.map_err(ApiError::from)?;
    let conversation_id =
        SupportRepository::insert_conversation(&mut *transaction, &new_conversation).await?;
    SupportRepository::insert_message(
        &mut *transaction,
        conversation_id,
        "staff",
        None,
        Some(actor_id),
        &message,
        None,
    )
    .await?;
    SupportRepository::insert_event(
        &mut *transaction,
        SupportEventValues {
            conversation_id,
            actor_guest_id: None,
            actor_user_id: Some(actor_id),
            event_type: "created",
            from_status: None,
            to_status: Some("waiting_for_staff"),
            details: Some(json!({"category": category, "created_by": "staff"})),
        },
    )
    .await?;
    if let Some(assignee_id) = request.assignee_id {
        // `NewConversation` carries no assignee column, so apply the assign
        // action's update + event pair inside the same transaction. The row
        // was just inserted at version 1 with the column defaults.
        let mutation = ConversationMutation {
            status: "waiting_for_staff".to_string(),
            priority: priority.clone(),
            assigned_team: "front_desk".to_string(),
            assigned_to_user_id: Some(assignee_id),
            escalation_level: 0,
            escalated_at: None,
            first_response_due_at: Some(now + first_sla),
            resolution_due_at: Some(now + resolution_sla),
            first_response_at: None,
            resolved_at: None,
            closed_at: None,
            resolution_code: None,
            resolution_summary: None,
            reopen_count: 0,
            expected_version: Some(1),
        };
        if !SupportRepository::update_conversation(&mut *transaction, conversation_id, &mutation)
            .await?
        {
            return Err(ApiError::Conflict(
                "This conversation changed. Refresh it before taking another action".to_string(),
            ));
        }
        SupportRepository::insert_event(
            &mut *transaction,
            SupportEventValues {
                conversation_id,
                actor_guest_id: None,
                actor_user_id: Some(actor_id),
                event_type: "assigned",
                from_status: Some("waiting_for_staff"),
                to_status: Some("waiting_for_staff"),
                details: Some(json!({"assignee_id": assignee_id})),
            },
        )
        .await?;
    }
    transaction.commit().await.map_err(ApiError::from)?;
    hub.publish(SupportEvent::conversation_changed(
        request.guest_id,
        conversation_id,
    ));

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_id),
            action: "staff_support_conversation_created",
            resource_type: "support_conversation",
            resource_id: Some(conversation_id),
            details: Some(json!({
                "guest_id": request.guest_id,
                "category": category,
                "booking_id": request.booking_id,
                "priority": priority,
                "assignee_id": request.assignee_id,
            })),
            ip_address,
            user_agent,
        },
    )
    .await;
    staff_detail(pool, conversation_id).await
}

pub async fn send_staff_message(
    pool: &DbPool,
    hub: &SupportHub,
    actor_id: i64,
    conversation_id: i64,
    request: SupportMessageRequest,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<SupportConversationDetail, ApiError> {
    check_permission(pool, actor_id, "support:write").await?;
    check_permission(pool, actor_id, "support:read").await?;
    request_id_is_valid(request.client_message_id.as_deref())?;
    let expected_version = request.expected_version.ok_or_else(|| {
        ApiError::BadRequest("A conversation version is required for support replies".to_string())
    })?;
    let body = validation::sanitize_required_message(&request.message)?;
    let current = SupportRepository::find_conversation(pool, conversation_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Support conversation not found".to_string()))?;
    if let Some(client_message_id) = request.client_message_id.as_deref() {
        match SupportRepository::staff_client_message_belongs_to_actor(
            pool,
            conversation_id,
            actor_id,
            client_message_id,
        )
        .await?
        {
            Some(true) => {
                // A message retry returns the full staff detail. Require the
                // same read access that is needed to inspect that detail so a
                // write-only account cannot use a known retry key as a read
                // endpoint after assignment changes.
                check_permission(pool, actor_id, "support:read").await?;
                return staff_detail(pool, conversation_id).await;
            }
            Some(false) => {
                return Err(ApiError::Conflict(
                    "This message idempotency key belongs to another staff member".to_string(),
                ));
            }
            None => {}
        }
    }
    if current.summary.status == "closed" || current.summary.status == "resolved" {
        return Err(ApiError::Conflict(
            "Reopen this conversation before sending another reply".to_string(),
        ));
    }
    let is_manager = can_manage(pool, actor_id).await?;
    if let Some(assignee) = current.summary.assigned_to_user_id {
        ensure_owner_or_manager(Some(assignee), actor_id, is_manager)?;
    }
    if expected_version != current.summary.version {
        return Err(ApiError::Conflict(
            "This conversation changed. Refresh it before replying".to_string(),
        ));
    }

    let mut mutation = ConversationMutation::from(&current);
    mutation.status = "waiting_for_guest".to_string();
    if mutation.assigned_to_user_id.is_none() {
        check_permission(pool, actor_id, "support:assign").await?;
        mutation.assigned_to_user_id = Some(actor_id);
    }
    if mutation.first_response_at.is_none() {
        mutation.first_response_at = Some(Utc::now());
    }
    mutation.expected_version = Some(expected_version);

    let mut transaction = pool.begin().await.map_err(ApiError::from)?;
    if !SupportRepository::update_conversation(&mut *transaction, conversation_id, &mutation)
        .await?
    {
        return Err(ApiError::Conflict(
            "This conversation changed. Refresh it before replying".to_string(),
        ));
    }
    SupportRepository::insert_message(
        &mut *transaction,
        conversation_id,
        "staff",
        None,
        Some(actor_id),
        &body,
        request.client_message_id.as_deref(),
    )
    .await?;
    SupportRepository::insert_event(
        &mut *transaction,
        SupportEventValues {
            conversation_id,
            actor_guest_id: None,
            actor_user_id: Some(actor_id),
            event_type: "staff_replied",
            from_status: Some(&current.summary.status),
            to_status: Some("waiting_for_guest"),
            details: None,
        },
    )
    .await?;
    transaction.commit().await.map_err(ApiError::from)?;
    hub.publish(SupportEvent::conversation_changed(
        current.summary.guest_id,
        conversation_id,
    ));
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "support");

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_id),
            action: "support.message_sent",
            resource_type: "support_conversation",
            resource_id: Some(conversation_id),
            details: Some(json!({"author_type": "staff"})),
            ip_address,
            user_agent,
        },
    )
    .await;
    staff_detail(pool, conversation_id).await
}

pub async fn apply_staff_action(
    pool: &DbPool,
    hub: &SupportHub,
    actor_id: i64,
    conversation_id: i64,
    input: SupportActionInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<SupportConversationDetail, ApiError> {
    let action = validation::validate_action(&input.action)?;
    check_permission(pool, actor_id, "support:read").await?;
    require_action_permission(pool, actor_id, &action).await?;
    request_id_is_valid(input.client_action_id.as_deref())?;
    let current = SupportRepository::find_conversation(pool, conversation_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Support conversation not found".to_string()))?;
    if let Some(key) = input.client_action_id.as_deref()
        && let Some(stored_action) =
            SupportRepository::find_action_key_action(pool, conversation_id, actor_id, key).await?
    {
        if stored_action != action {
            return Err(ApiError::Conflict(
                "This action idempotency key was already used for a different action".to_string(),
            ));
        }

        // As with message retries, returning the current full detail is
        // only safe for a staff member who can normally read it. This
        // preserves a lost-response retry (including release) for the UI
        // while preventing an action-only account from turning a stale
        // key into a detail read after a handoff.
        check_permission(pool, actor_id, "support:read").await?;
        return staff_detail(pool, conversation_id).await;
    }
    let expected_version = input.expected_version.ok_or_else(|| {
        ApiError::BadRequest("A conversation version is required for support actions".to_string())
    })?;
    if expected_version != current.summary.version {
        return Err(ApiError::Conflict(
            "This conversation changed. Refresh it before taking another action".to_string(),
        ));
    }

    let is_manager = can_manage(pool, actor_id).await?;
    let reason = validation::sanitize_optional_reason(input.reason)?;
    let mut mutation = ConversationMutation::from(&current);
    mutation.expected_version = Some(expected_version);
    let event_type: String;
    let mut event_details = json!({});

    match action.as_str() {
        "claim" => {
            if !is_active_status(&current.summary.status) {
                return Err(ApiError::Conflict(
                    "Only active conversations can be claimed".to_string(),
                ));
            }
            if let Some(assignee) = current.summary.assigned_to_user_id {
                if assignee == actor_id {
                    return staff_detail(pool, conversation_id).await;
                }
                return Err(ApiError::Conflict(
                    "Another staff member already claimed this conversation".to_string(),
                ));
            }
            mutation.assigned_to_user_id = Some(actor_id);
            event_type = "claimed".to_string();
        }
        "assign" => {
            if !is_active_status(&current.summary.status) {
                return Err(ApiError::Conflict(
                    "Only active conversations can be assigned".to_string(),
                ));
            }
            if let Some(assignee_id) = input.assignee_id
                && !SupportRepository::is_active_support_agent(pool, assignee_id).await?
            {
                return Err(ApiError::BadRequest(
                    "Selected user is not an active support agent".to_string(),
                ));
            }
            mutation.assigned_to_user_id = input.assignee_id;
            event_type = if input.assignee_id.is_some() {
                "assigned".to_string()
            } else {
                "returned_to_queue".to_string()
            };
            event_details = json!({"assignee_id": input.assignee_id, "reason": reason});
        }
        "release" => {
            if !is_active_status(&current.summary.status) {
                return Err(ApiError::Conflict(
                    "Only active conversations can be returned to the queue".to_string(),
                ));
            }
            ensure_owner_or_manager(current.summary.assigned_to_user_id, actor_id, is_manager)?;
            mutation.assigned_to_user_id = None;
            event_type = "returned_to_queue".to_string();
            event_details = json!({"reason": reason});
        }
        "set_priority" => {
            if !is_active_status(&current.summary.status) {
                return Err(ApiError::Conflict(
                    "Only active conversations can be reprioritized".to_string(),
                ));
            }
            let priority = input.priority.as_deref().ok_or_else(|| {
                ApiError::BadRequest("A support priority is required".to_string())
            })?;
            let next_priority = validation::validate_priority(priority)?;
            let (previous_first_sla, previous_resolution_sla) =
                priority_sla(pool, &current.summary.priority).await;
            let (next_first_sla, next_resolution_sla) = priority_sla(pool, &next_priority).await;
            mutation.priority = next_priority;
            if current.summary.first_response_at.is_none()
                && current.summary.status == "waiting_for_staff"
            {
                mutation.first_response_due_at = rebase_sla_due_at(
                    current.summary.first_response_due_at,
                    previous_first_sla,
                    next_first_sla,
                )
                .or(Some(Utc::now() + next_first_sla));
            }
            if current.summary.resolved_at.is_none() {
                mutation.resolution_due_at = rebase_sla_due_at(
                    current.summary.resolution_due_at,
                    previous_resolution_sla,
                    next_resolution_sla,
                )
                .or(Some(Utc::now() + next_resolution_sla));
            }
            event_type = "priority_changed".to_string();
            event_details = json!({"from": current.summary.priority, "to": mutation.priority, "reason": reason});
        }
        "escalate" => {
            let reason = reason.ok_or_else(|| {
                ApiError::BadRequest("An escalation reason is required".to_string())
            })?;
            if !is_active_status(&current.summary.status) {
                return Err(ApiError::Conflict(
                    "Only active conversations can be escalated".to_string(),
                ));
            }
            mutation.assigned_team = "duty_manager".to_string();
            mutation.assigned_to_user_id = None;
            mutation.escalation_level = (mutation.escalation_level + 1).min(3);
            mutation.escalated_at = Some(Utc::now());
            event_type = "escalated".to_string();
            event_details = json!({"reason": reason, "level": mutation.escalation_level});
        }
        "resolve" => {
            ensure_owner_or_manager(current.summary.assigned_to_user_id, actor_id, is_manager)?;
            if !["waiting_for_staff", "waiting_for_guest"]
                .contains(&current.summary.status.as_str())
            {
                return Err(ApiError::Conflict(
                    "Only active conversations can be resolved".to_string(),
                ));
            }
            let resolution_code = validation::sanitize_resolution_code(input.resolution_code)?
                .ok_or_else(|| ApiError::BadRequest("A resolution code is required".to_string()))?;
            let resolution_summary =
                validation::sanitize_optional_reason(input.resolution_summary)?.ok_or_else(
                    || ApiError::BadRequest("A public resolution summary is required".to_string()),
                )?;
            mutation.status = "resolved".to_string();
            mutation.resolved_at = Some(Utc::now());
            mutation.closed_at = None;
            if mutation.first_response_at.is_none() {
                mutation.first_response_at = Some(Utc::now());
            }
            mutation.resolution_code = Some(resolution_code);
            mutation.resolution_summary = Some(resolution_summary);
            event_type = "resolved".to_string();
            event_details = json!({"resolution_code": mutation.resolution_code});
        }
        "close" => {
            if current.summary.status != "resolved" {
                return Err(ApiError::Conflict(
                    "Resolve this conversation before closing it".to_string(),
                ));
            }
            let reason = reason
                .ok_or_else(|| ApiError::BadRequest("A closure reason is required".to_string()))?;
            mutation.status = "closed".to_string();
            mutation.closed_at = Some(Utc::now());
            event_type = "closed".to_string();
            event_details = json!({"reason": reason});
        }
        "reopen" => {
            if !["resolved", "closed"].contains(&current.summary.status.as_str()) {
                return Err(ApiError::Conflict(
                    "Only resolved or closed conversations can be reopened".to_string(),
                ));
            }
            let (_, resolution_sla) = priority_sla(pool, &current.summary.priority).await;
            mutation.status = "waiting_for_staff".to_string();
            mutation.resolved_at = None;
            mutation.closed_at = None;
            mutation.resolution_code = None;
            mutation.resolution_summary = None;
            mutation.resolution_due_at = Some(Utc::now() + resolution_sla);
            mutation.reopen_count += 1;
            event_type = "reopened".to_string();
            event_details = json!({"reason": reason});
        }
        "add_internal_note" => {
            if !is_active_status(&current.summary.status) {
                return Err(ApiError::Conflict(
                    "Only active conversations can receive internal notes".to_string(),
                ));
            }
            ensure_owner_or_manager(current.summary.assigned_to_user_id, actor_id, is_manager)?;
            let note = reason
                .ok_or_else(|| ApiError::BadRequest("An internal note is required".to_string()))?;
            event_type = "internal_note".to_string();
            event_details = json!({"body": note});
        }
        _ => {
            return Err(ApiError::BadRequest(
                "Unsupported support action".to_string(),
            ));
        }
    }

    let mut transaction = pool.begin().await.map_err(ApiError::from)?;
    if !SupportRepository::update_conversation(&mut *transaction, conversation_id, &mutation)
        .await?
    {
        return Err(ApiError::Conflict(
            "This conversation changed. Refresh it before taking another action".to_string(),
        ));
    }
    SupportRepository::insert_event(
        &mut *transaction,
        SupportEventValues {
            conversation_id,
            actor_guest_id: None,
            actor_user_id: Some(actor_id),
            event_type: &event_type,
            from_status: Some(&current.summary.status),
            to_status: Some(&mutation.status),
            details: (!event_details
                .as_object()
                .is_some_and(|object| object.is_empty()))
            .then_some(event_details),
        },
    )
    .await?;
    if let Some(key) = input.client_action_id.as_deref() {
        SupportRepository::insert_action_key(
            &mut *transaction,
            conversation_id,
            actor_id,
            key,
            &action,
        )
        .await?;
    }
    transaction.commit().await.map_err(ApiError::from)?;
    hub.publish(SupportEvent::conversation_changed(
        current.summary.guest_id,
        conversation_id,
    ));
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "support");

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_id),
            action: &format!("support.{event_type}"),
            resource_type: "support_conversation",
            resource_id: Some(conversation_id),
            details: Some(json!({"from_status": current.summary.status, "to_status": mutation.status, "action": action})),
            ip_address,
            user_agent,
        },
    )
    .await;
    staff_detail(pool, conversation_id).await
}

pub async fn list_guest_conversations(
    pool: &DbPool,
    guest_id: i64,
    page: Option<i64>,
    page_size: Option<i64>,
) -> Result<GuestSupportConversationListResponse, ApiError> {
    let pagination = normalize_pagination(page, page_size, 20, 100);
    let window_days = reopen_window_days(pool).await;
    let (total, items) = SupportRepository::list_guest_conversations(
        pool,
        guest_id,
        pagination.page_size,
        pagination.offset,
        window_days,
    )
    .await?;
    Ok(GuestSupportConversationListResponse {
        items,
        categories: enabled_support_categories(pool).await,
        enabled: support_enabled(pool).await,
        total,
        page: pagination.page,
        page_size: pagination.page_size,
    })
}

pub async fn get_guest_conversation(
    pool: &DbPool,
    guest_id: i64,
    conversation_id: i64,
) -> Result<GuestSupportConversationDetail, ApiError> {
    let conversation = SupportRepository::find_guest_conversation(pool, guest_id, conversation_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Support conversation not found".to_string()))?;
    let window_days = reopen_window_days(pool).await;
    let messages = SupportRepository::list_messages(pool, conversation_id)
        .await?
        .into_iter()
        .map(Into::into)
        .collect();
    Ok(GuestSupportConversationDetail {
        conversation: guest_view(&conversation, window_days),
        messages,
    })
}

/// Staff bell for guest support. Addressed to `support:read`, which the
/// support desk already holds. `support:manage` sees it too, via the same
/// audience rule that lets `payments:manage` see a `payments:read` bell.
/// No guest email, and no new permission.
///
/// `subject` is stable for the event. A request that inserts the same bell
/// twice (the opening writes a conversation and its first message; a retry
/// can race the insert) keeps a single row.
async fn notify_guest_support_tx(
    tx: &mut crate::core::db::DbTransaction<'_>,
    kind: &str,
    subject: &str,
    title: &str,
    body: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO staff_notifications (audience_permission, kind, subject, title, body)
         SELECT 'support:read', $1, $2, $3, $4
         WHERE NOT EXISTS (
             SELECT 1 FROM staff_notifications
             WHERE kind = $1 AND subject = $2
         )",
    )
    .bind(kind)
    .bind(subject)
    .bind(title)
    .bind(body)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    Ok(())
}

pub async fn create_guest_conversation(
    pool: &DbPool,
    hub: &SupportHub,
    guest_id: i64,
    request: CreateGuestSupportConversationRequest,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<GuestSupportConversationDetail, ApiError> {
    request_id_is_valid(Some(&request.client_request_id))?;
    if let Some(conversation_id) = SupportRepository::find_guest_request_conversation(
        pool,
        guest_id,
        &request.client_request_id,
    )
    .await?
    {
        return get_guest_conversation(pool, guest_id, conversation_id).await;
    }
    if !support_enabled(pool).await {
        return Err(ApiError::Forbidden(
            "Guest support is currently unavailable".to_string(),
        ));
    }
    let category = validate_enabled_support_category(pool, &request.category).await?;
    let message = validation::sanitize_required_message(&request.message)?;
    if let Some(booking_id) = request.booking_id
        && !SupportRepository::booking_belongs_to_guest(pool, booking_id, guest_id).await?
    {
        return Err(ApiError::NotFound("Booking not found".to_string()));
    }
    let priority = "normal";
    let (first_sla, resolution_sla) = priority_sla(pool, priority).await;
    let now = Utc::now();
    let number = conversation_number();
    let subject = subject_for_category(&category);
    let new_conversation = NewConversation {
        conversation_number: &number,
        guest_id,
        booking_id: request.booking_id,
        subject: &subject,
        category: &category,
        priority,
        first_response_due_at: now + first_sla,
        resolution_due_at: now + resolution_sla,
    };
    let mut transaction = pool.begin().await.map_err(ApiError::from)?;
    let conversation_id =
        SupportRepository::insert_conversation(&mut *transaction, &new_conversation).await?;
    if !SupportRepository::insert_guest_request_key(
        &mut *transaction,
        guest_id,
        &request.client_request_id,
        conversation_id,
    )
    .await?
    {
        transaction.rollback().await.map_err(ApiError::from)?;
        let existing_conversation_id = SupportRepository::find_guest_request_conversation(
            pool,
            guest_id,
            &request.client_request_id,
        )
        .await?
        .ok_or_else(|| {
            ApiError::Conflict("This support request is already being processed".to_string())
        })?;
        return get_guest_conversation(pool, guest_id, existing_conversation_id).await;
    }
    SupportRepository::insert_message(
        &mut *transaction,
        conversation_id,
        "guest",
        Some(guest_id),
        None,
        &message,
        Some(&request.client_request_id),
    )
    .await?;
    SupportRepository::insert_event(
        &mut *transaction,
        SupportEventValues {
            conversation_id,
            actor_guest_id: Some(guest_id),
            actor_user_id: None,
            event_type: "created",
            from_status: None,
            to_status: Some("waiting_for_staff"),
            details: Some(json!({"category": category})),
        },
    )
    .await?;
    // The first guest message is part of this request. One bell for the new
    // conversation; send_guest_message raises the next one. Staff replies do
    // not come through here.
    notify_guest_support_tx(
        &mut transaction,
        "guest_support_conversation",
        &number,
        "Guest support request",
        &format!("A guest opened support conversation {number}."),
    )
    .await?;
    transaction.commit().await.map_err(ApiError::from)?;
    hub.publish(SupportEvent::conversation_changed(
        guest_id,
        conversation_id,
    ));
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "support");

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "guest_portal.support_conversation_created",
            resource_type: "support_conversation",
            resource_id: Some(conversation_id),
            details: Some(json!({"guest_id": guest_id, "category": category})),
            ip_address,
            user_agent,
        },
    )
    .await;
    get_guest_conversation(pool, guest_id, conversation_id).await
}

/// Everything needed to file a paid-booking cancellation request.
pub struct CancellationRequest<'a> {
    pub guest_id: i64,
    pub booking_id: i64,
    pub booking_number: &'a str,
    pub check_in_date: chrono::NaiveDate,
    pub check_out_date: chrono::NaiveDate,
    pub reason: Option<String>,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    /// Set when the guest cancelled a whole multi-room booking: every room
    /// still gets its own request (the per-room review staff already use), and
    /// each one names the group and its rooms so staff review them together.
    pub group: Option<CancellationGroup<'a>>,
}

/// The multi-room booking a batched cancellation request belongs to.
pub struct CancellationGroup<'a> {
    pub group_number: &'a str,
    pub booking_numbers: &'a [String],
    /// Ring the desk bell for this request. A batch rings it once (first room)
    /// instead of once per room.
    pub notify: bool,
}

/// Open a cancellation request in the support queue for a paid booking.
///
/// Paid bookings are never voided by the guest directly: the booking stays
/// intact and the request lands in the staff inbox, where the call the booking
/// terms leave to the hotel — refund in full, or keep the first night's charge
/// on short notice — is actually made. Returns `(conversation_id, number)`; a
/// repeat request on the same booking returns the open conversation instead of
/// filing a second one.
///
/// Deliberately bypasses `support_enabled` and the enabled-category list: this
/// is the cancellation workflow surfaced through the inbox, not the guest-chat
/// feature those settings switch off.
pub async fn open_cancellation_request(
    pool: &DbPool,
    hub: &SupportHub,
    request: CancellationRequest<'_>,
) -> Result<(i64, String), ApiError> {
    let CancellationRequest {
        guest_id,
        booking_id,
        booking_number,
        check_in_date,
        check_out_date,
        reason,
        ip_address,
        user_agent,
        group,
    } = request;
    if let Some(existing) =
        SupportRepository::find_open_cancellation_request(pool, booking_id, guest_id).await?
    {
        return Ok(existing);
    }
    let reason = validation::sanitize_optional_reason(reason)?;
    let priority = "high";
    let (first_sla, resolution_sla) = priority_sla(pool, priority).await;
    let now = Utc::now();
    let number = conversation_number();
    let subject = format!("Cancellation request — {booking_number}");
    let mut body = format!(
        "Please cancel booking {booking_number} ({check_in_date} to {check_out_date}). \
         The stay is paid — please review against the cancellation policy and advise on the refund."
    );
    if let Some(group) = group.as_ref() {
        body.push_str(&format!(
            "\n\nThis is part of a request to cancel the whole multi-room booking {} (rooms: {}). \
             Please review the rooms together.",
            group.group_number,
            group.booking_numbers.join(", ")
        ));
    }
    if let Some(reason) = reason.as_deref() {
        body.push_str(&format!("\n\nGuest's reason: {reason}"));
    }
    let new_conversation = NewConversation {
        conversation_number: &number,
        guest_id,
        booking_id: Some(booking_id),
        subject: &subject,
        category: "booking",
        priority,
        first_response_due_at: now + first_sla,
        resolution_due_at: now + resolution_sla,
    };
    let mut transaction = pool.begin().await.map_err(ApiError::from)?;
    let conversation_id =
        SupportRepository::insert_conversation(&mut *transaction, &new_conversation).await?;
    SupportRepository::insert_message(
        &mut *transaction,
        conversation_id,
        "guest",
        Some(guest_id),
        None,
        &body,
        None,
    )
    .await?;
    SupportRepository::insert_event(
        &mut *transaction,
        SupportEventValues {
            conversation_id,
            actor_guest_id: Some(guest_id),
            actor_user_id: None,
            event_type: "created",
            from_status: None,
            to_status: Some("waiting_for_staff"),
            details: Some(json!({
                "kind": "cancellation_request",
                "category": "booking",
                "booking_id": booking_id,
                "group_number": group.as_ref().map(|group| group.group_number),
            })),
        },
    )
    .await?;
    // This path does not call create_guest_conversation, so the desk bell is
    // written here. A repeat request returns the open conversation above and
    // does not insert a second row. The opening message is the same request.
    if group.as_ref().is_none_or(|group| group.notify) {
        let message = match group.as_ref() {
            Some(group) => format!(
                "A guest asked to cancel multi-room booking {} ({} rooms). Support conversation {number}.",
                group.group_number,
                group.booking_numbers.len()
            ),
            None => format!(
                "A guest asked to cancel booking {booking_number}. Support conversation {number}."
            ),
        };
        notify_guest_support_tx(
            &mut transaction,
            "guest_support_conversation",
            &number,
            "Cancellation request",
            &message,
        )
        .await?;
    }
    transaction.commit().await.map_err(ApiError::from)?;
    hub.publish(SupportEvent::conversation_changed(
        guest_id,
        conversation_id,
    ));
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "support");
    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "guest_portal.cancellation_requested",
            resource_type: "support_conversation",
            resource_id: Some(conversation_id),
            details: Some(json!({"guest_id": guest_id, "booking_id": booking_id})),
            ip_address,
            user_agent,
        },
    )
    .await;
    Ok((conversation_id, number))
}

pub async fn send_guest_message(
    pool: &DbPool,
    hub: &SupportHub,
    guest_id: i64,
    conversation_id: i64,
    request: GuestSupportMessageRequest,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<GuestSupportConversationDetail, ApiError> {
    request_id_is_valid(request.client_message_id.as_deref())?;
    let expected_version = request.expected_version.ok_or_else(|| {
        ApiError::BadRequest("A conversation version is required for support messages".to_string())
    })?;
    let body = validation::sanitize_required_message(&request.message)?;
    let current = SupportRepository::find_guest_conversation(pool, guest_id, conversation_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Support conversation not found".to_string()))?;
    if let Some(client_message_id) = request.client_message_id.as_deref()
        && SupportRepository::guest_client_message_exists(
            pool,
            conversation_id,
            guest_id,
            client_message_id,
        )
        .await?
    {
        return get_guest_conversation(pool, guest_id, conversation_id).await;
    }
    if current.summary.status == "closed" {
        return Err(ApiError::Conflict(
            "This conversation is closed. Please start a new conversation".to_string(),
        ));
    }
    if expected_version != current.summary.version {
        return Err(ApiError::Conflict(
            "This conversation changed. Refresh it before sending another message".to_string(),
        ));
    }

    let mut mutation = ConversationMutation::from(&current);
    mutation.expected_version = Some(expected_version);
    let mut event_type = "guest_replied";
    let from_status = current.summary.status.clone();
    if current.summary.status == "resolved" {
        let window_days = reopen_window_days(pool).await;
        if !reopen_allowed(current.summary.resolved_at, window_days) {
            return Err(ApiError::Conflict(
                "This resolved conversation can no longer be reopened".to_string(),
            ));
        }
        let (_, resolution_sla) = priority_sla(pool, &current.summary.priority).await;
        mutation.status = "waiting_for_staff".to_string();
        mutation.resolved_at = None;
        mutation.closed_at = None;
        mutation.resolution_code = None;
        mutation.resolution_summary = None;
        mutation.resolution_due_at = Some(Utc::now() + resolution_sla);
        mutation.reopen_count += 1;
        event_type = "reopened_by_guest";
    } else {
        mutation.status = "waiting_for_staff".to_string();
        if current.summary.status == "waiting_for_guest"
            && let Some(resolution_due_at) = current.summary.resolution_due_at
        {
            let paused_for = Utc::now() - current.summary.last_activity_at;
            mutation.resolution_due_at = Some(resolution_due_at + paused_for.max(Duration::zero()));
        }
    }

    let mut transaction = pool.begin().await.map_err(ApiError::from)?;
    if !SupportRepository::update_conversation(&mut *transaction, conversation_id, &mutation)
        .await?
    {
        return Err(ApiError::Conflict(
            "This conversation changed. Refresh it before sending another message".to_string(),
        ));
    }
    let message_id = SupportRepository::insert_message(
        &mut *transaction,
        conversation_id,
        "guest",
        Some(guest_id),
        None,
        &body,
        request.client_message_id.as_deref(),
    )
    .await?;
    SupportRepository::insert_event(
        &mut *transaction,
        SupportEventValues {
            conversation_id,
            actor_guest_id: Some(guest_id),
            actor_user_id: None,
            event_type,
            from_status: Some(&from_status),
            to_status: Some(&mutation.status),
            details: None,
        },
    )
    .await?;
    let conversation_number = current.summary.conversation_number.as_str();
    let message_subject = match request.client_message_id.as_deref() {
        Some(client_message_id) => format!("{conversation_number}:{client_message_id}"),
        None => format!("{conversation_number}:message:{message_id}"),
    };
    notify_guest_support_tx(
        &mut transaction,
        "guest_support_message",
        &message_subject,
        "New guest support message",
        &format!("A guest sent a message in support conversation {conversation_number}."),
    )
    .await?;
    transaction.commit().await.map_err(ApiError::from)?;
    hub.publish(SupportEvent::conversation_changed(
        guest_id,
        conversation_id,
    ));
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "support");

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "guest_portal.support_message_sent",
            resource_type: "support_conversation",
            resource_id: Some(conversation_id),
            details: Some(json!({"guest_id": guest_id, "event": event_type})),
            ip_address,
            user_agent,
        },
    )
    .await;
    get_guest_conversation(pool, guest_id, conversation_id).await
}

pub async fn reopen_guest_conversation(
    pool: &DbPool,
    hub: &SupportHub,
    guest_id: i64,
    conversation_id: i64,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<GuestSupportConversationDetail, ApiError> {
    let current = SupportRepository::find_guest_conversation(pool, guest_id, conversation_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Support conversation not found".to_string()))?;
    if current.summary.status == "waiting_for_staff" {
        return get_guest_conversation(pool, guest_id, conversation_id).await;
    }
    let window_days = reopen_window_days(pool).await;
    if current.summary.status != "resolved"
        || !reopen_allowed(current.summary.resolved_at, window_days)
    {
        return Err(ApiError::Conflict(
            "This conversation can no longer be reopened. Please start a new one".to_string(),
        ));
    }
    let (_, resolution_sla) = priority_sla(pool, &current.summary.priority).await;
    let mut mutation = ConversationMutation::from(&current);
    mutation.status = "waiting_for_staff".to_string();
    mutation.resolved_at = None;
    mutation.closed_at = None;
    mutation.resolution_code = None;
    mutation.resolution_summary = None;
    mutation.resolution_due_at = Some(Utc::now() + resolution_sla);
    mutation.reopen_count += 1;
    mutation.expected_version = Some(current.summary.version);

    let mut transaction = pool.begin().await.map_err(ApiError::from)?;
    if !SupportRepository::update_conversation(&mut *transaction, conversation_id, &mutation)
        .await?
    {
        return Err(ApiError::Conflict(
            "This conversation changed. Refresh it before reopening it".to_string(),
        ));
    }
    SupportRepository::insert_event(
        &mut *transaction,
        SupportEventValues {
            conversation_id,
            actor_guest_id: Some(guest_id),
            actor_user_id: None,
            event_type: "reopened_by_guest",
            from_status: Some("resolved"),
            to_status: Some("waiting_for_staff"),
            details: None,
        },
    )
    .await?;
    transaction.commit().await.map_err(ApiError::from)?;
    hub.publish(SupportEvent::conversation_changed(
        guest_id,
        conversation_id,
    ));
    crate::modules::system::notifications::publish_notifications_changed(pool);
    crate::modules::system::notifications::publish_domain_changed(pool, "support");

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "guest_portal.support_reopened",
            resource_type: "support_conversation",
            resource_id: Some(conversation_id),
            details: Some(json!({"guest_id": guest_id})),
            ip_address,
            user_agent,
        },
    )
    .await;
    get_guest_conversation(pool, guest_id, conversation_id).await
}
