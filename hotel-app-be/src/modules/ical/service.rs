use std::time::Duration;

use chrono::Utc;
use rand::RngExt;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::models::{
    CreateIcalFeedRequest, IcalConflictItem, IcalExternalEvent, IcalFeed, IcalFeedCreateResponse,
    IcalFeedListQuery, IcalSyncResult, UpdateIcalFeedRequest,
};
use super::parser::{
    allow_insecure_http_in_dev, parse_ics_events, render_ics_calendar,
    validate_outbound_url_runtime, validate_outbound_url_static,
};
use super::repository::{CreateFeedParams, IcalRepository as Repo, UpdateFeedParams};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::modules::system::notifications::{
    StaffNotificationDraft, notify_staff_tx, publish_notifications_changed,
};
use crate::services::audit::AuditLog;
use crate::utils::sanitization::Sanitizer;

const MAX_ICS_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

pub fn hash_export_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

fn generate_export_token() -> String {
    let mut rng = rand::rng();
    let bytes: [u8; 32] = rng.random();
    hex::encode(bytes)
}

fn sanitize_feed_name(raw: &str) -> Result<String, ApiError> {
    let clean = Sanitizer::sanitize_header_line(raw);
    let len = clean.chars().count();
    if len == 0 || len > 120 {
        return Err(ApiError::BadRequest(
            "Feed name must be between 1 and 120 characters".to_string(),
        ));
    }
    Ok(clean)
}

async fn validate_foreign_refs(
    pool: &DbPool,
    room_id: Option<i64>,
    room_type_id: Option<i64>,
    channel_id: Option<i64>,
) -> Result<(), ApiError> {
    if let Some(rid) = room_id
        && !Repo::room_exists(pool, rid).await?
    {
        return Err(ApiError::BadRequest(format!("Room {rid} not found")));
    }
    if let Some(rtid) = room_type_id
        && !Repo::room_type_exists(pool, rtid).await?
    {
        return Err(ApiError::BadRequest(format!("Room type {rtid} not found")));
    }
    if let Some(cid) = channel_id
        && !Repo::channel_exists(pool, cid).await?
    {
        return Err(ApiError::BadRequest(format!("Channel {cid} not found")));
    }
    Ok(())
}

pub async fn export_ics_by_token(pool: &DbPool, token: &str) -> Result<String, ApiError> {
    let trimmed = token.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(ApiError::NotFound("iCal feed not found".to_string()));
    }

    let token_hash = hash_export_token(trimmed);
    let feed = Repo::find_active_export_feed_by_hash(pool, &token_hash)
        .await?
        .ok_or_else(|| ApiError::NotFound("iCal feed not found".to_string()))?;

    let items = Repo::list_export_items(pool, feed.room_id, feed.room_type_id).await?;
    Ok(render_ics_calendar(&feed.name, &items))
}

pub async fn list_feeds(
    pool: &DbPool,
    query: IcalFeedListQuery,
) -> Result<Vec<IcalFeed>, ApiError> {
    if let Some(ref dir) = query.direction {
        let lower = dir.trim().to_ascii_lowercase();
        if !lower.is_empty() && lower != "export" && lower != "import" {
            return Err(ApiError::BadRequest(
                "direction must be 'export' or 'import'".to_string(),
            ));
        }
    }
    Repo::list_feeds(pool, &query).await
}

pub async fn create_feed(
    pool: &DbPool,
    actor_id: i64,
    input: CreateIcalFeedRequest,
) -> Result<IcalFeedCreateResponse, ApiError> {
    let name = sanitize_feed_name(&input.name)?;
    let direction = input.direction.trim().to_ascii_lowercase();
    if direction != "export" && direction != "import" {
        return Err(ApiError::BadRequest(
            "direction must be 'export' or 'import'".to_string(),
        ));
    }

    validate_foreign_refs(pool, input.room_id, input.room_type_id, input.channel_id).await?;

    let allow_dev_http = allow_insecure_http_in_dev();
    let (plain_token, token_hash, clean_external_url) = if direction == "export" {
        if input
            .external_url
            .as_deref()
            .is_some_and(|u| !u.trim().is_empty())
        {
            return Err(ApiError::BadRequest(
                "external_url is not allowed on export feeds".to_string(),
            ));
        }
        let token = generate_export_token();
        let hash = hash_export_token(&token);
        (Some(token), Some(hash), None)
    } else {
        let raw_url = input.external_url.as_deref().ok_or_else(|| {
            ApiError::BadRequest("external_url is required for import feeds".to_string())
        })?;
        let validated = validate_outbound_url_static(raw_url, allow_dev_http)?;
        (None, None, Some(validated.to_string()))
    };

    let is_active = input.is_active.unwrap_or(true);
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let feed_id = Repo::insert_feed_tx(
        &mut tx,
        CreateFeedParams {
            room_id: input.room_id,
            room_type_id: input.room_type_id,
            channel_id: input.channel_id,
            name: &name,
            direction: &direction,
            export_token_hash: token_hash.as_deref(),
            external_url: clean_external_url.as_deref(),
            is_active,
            created_by: actor_id,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "ical_feed.created",
            resource_type: "ical_feed",
            resource_id: Some(feed_id),
            details: Some(json!({
                "direction": direction,
                "room_id": input.room_id,
                "room_type_id": input.room_type_id,
                "channel_id": input.channel_id,
                "is_active": is_active,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    let feed = Repo::find_feed_by_id(pool, feed_id)
        .await?
        .ok_or_else(|| ApiError::Internal("Created iCal feed missing".to_string()))?;

    let export_url = plain_token.map(|t| format!("/api/ical/export/{t}"));
    Ok(IcalFeedCreateResponse { feed, export_url })
}

pub async fn update_feed(
    pool: &DbPool,
    actor_id: i64,
    id: i64,
    input: UpdateIcalFeedRequest,
) -> Result<IcalFeed, ApiError> {
    let existing = Repo::find_feed_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("iCal feed not found".to_string()))?;

    let name = match input.name {
        Some(ref raw) => sanitize_feed_name(raw)?,
        None => existing.name.clone(),
    };
    let room_id = input.room_id.or(existing.room_id);
    let room_type_id = input.room_type_id.or(existing.room_type_id);
    let channel_id = input.channel_id.or(existing.channel_id);
    let is_active = input.is_active.unwrap_or(existing.is_active);

    validate_foreign_refs(pool, room_id, room_type_id, channel_id).await?;

    let external_url = if let Some(ref raw_url) = input.external_url {
        if existing.direction == "export" {
            return Err(ApiError::BadRequest(
                "external_url cannot be set on an export feed".to_string(),
            ));
        }
        let validated = validate_outbound_url_static(raw_url, allow_insecure_http_in_dev())?;
        Some(validated.to_string())
    } else {
        existing.external_url.clone()
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    Repo::update_feed_tx(
        &mut tx,
        id,
        UpdateFeedParams {
            name: &name,
            room_id,
            room_type_id,
            channel_id,
            external_url: external_url.as_deref(),
            is_active,
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "ical_feed.updated",
            resource_type: "ical_feed",
            resource_id: Some(id),
            details: Some(json!({ "is_active": is_active })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Repo::find_feed_by_id(pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("iCal feed not found".to_string()))
}

pub async fn delete_feed(pool: &DbPool, actor_id: i64, id: i64) -> Result<(), ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let deleted = Repo::delete_feed_tx(&mut tx, id).await?;
    if !deleted {
        return Err(ApiError::NotFound("iCal feed not found".to_string()));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "ical_feed.deleted",
            resource_type: "ical_feed",
            resource_id: Some(id),
            details: None,
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(())
}

/// Fetches an external `.ics` feed after SSRF runtime validation and DNS pinning.
async fn fetch_external_ics(raw_url: &str) -> Result<String, ApiError> {
    let (parsed, host, pinned_addr) =
        validate_outbound_url_runtime(raw_url, allow_insecure_http_in_dev()).await?;

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .resolve(&host, pinned_addr)
        .build()
        .map_err(|_| ApiError::Internal("Failed to build iCal HTTP client".to_string()))?;

    let response = client
        .get(parsed)
        .header(reqwest::header::ACCEPT, "text/calendar, text/plain;q=0.8")
        .send()
        .await
        .map_err(|e| ApiError::BadRequest(format!("Failed to fetch external iCal feed: {e}")))?;

    if !response.status().is_success() {
        return Err(ApiError::BadRequest(format!(
            "External iCal feed returned HTTP {}",
            response.status().as_u16()
        )));
    }

    if let Some(len) = response.content_length()
        && len as usize > MAX_ICS_RESPONSE_BYTES
    {
        return Err(ApiError::BadRequest(
            "External iCal feed exceeds 2 MiB size limit".to_string(),
        ));
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|e| ApiError::BadRequest(format!("Failed reading external iCal body: {e}")))?;
    if bytes.len() > MAX_ICS_RESPONSE_BYTES {
        return Err(ApiError::BadRequest(
            "External iCal feed exceeds 2 MiB size limit".to_string(),
        ));
    }

    String::from_utf8(bytes.to_vec())
        .map_err(|_| ApiError::BadRequest("External iCal feed is not valid UTF-8".to_string()))
}

/// Parses and reconciles an `.ics` payload against active hotel bookings.
pub async fn sync_ics_payload(
    pool: &DbPool,
    actor_id: Option<i64>,
    feed: &IcalFeed,
    ics_raw: &str,
) -> Result<IcalSyncResult, ApiError> {
    let events = match parse_ics_events(ics_raw) {
        Ok(events) => events,
        Err(err) => {
            let msg = format!("{err:?}");
            let _ = Repo::record_feed_sync_error(pool, feed.id, &msg).await;
            return Err(err);
        }
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let mut conflicts_detected = 0usize;
    let mut conflict_booking_ids = Vec::new();
    let mut active_uids = Vec::with_capacity(events.len());

    for event in &events {
        active_uids.push(event.uid.clone());
        let is_cancelled = event
            .status
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("CANCELLED"));

        let conflict_booking_id = if is_cancelled {
            None
        } else {
            Repo::find_conflicting_booking_id_tx(
                &mut tx,
                feed.room_id,
                feed.room_type_id,
                event.start_date,
                event.end_date,
            )
            .await?
        };
        let has_conflict = conflict_booking_id.is_some();
        if let Some(booking_id) = conflict_booking_id {
            conflicts_detected += 1;
            conflict_booking_ids.push(booking_id);
        }

        Repo::upsert_external_event_tx(&mut tx, feed.id, event, has_conflict, conflict_booking_id)
            .await?;
    }

    Repo::prune_removed_events_tx(&mut tx, feed.id, &active_uids).await?;

    let sync_status = if conflicts_detected > 0 {
        "conflict"
    } else {
        "ok"
    };
    Repo::update_feed_sync_status_tx(&mut tx, feed.id, sync_status, None).await?;

    let mut notified = false;
    if conflicts_detected > 0 {
        let subject = format!("feed:{}", feed.id);
        let title = format!("iCal sync conflict on '{}'", feed.name);
        let body = format!(
            "{conflicts_detected} external event(s) overlap active bookings (booking IDs: {:?}).",
            conflict_booking_ids
        );
        notified = notify_staff_tx(
            &mut tx,
            StaffNotificationDraft {
                audience_permission: "channels:read",
                kind: "ical_sync_conflict",
                subject: Some(&subject),
                title: &title,
                body: Some(&body),
            },
        )
        .await?;
    }

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: actor_id,
            action: "ical_feed.synced",
            resource_type: "ical_feed",
            resource_id: Some(feed.id),
            details: Some(json!({
                "events_parsed": events.len(),
                "conflicts_detected": conflicts_detected,
                "status": sync_status,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    if notified {
        publish_notifications_changed(pool);
    }

    Ok(IcalSyncResult {
        feed_id: feed.id,
        events_parsed: events.len(),
        events_upserted: events.len(),
        conflicts_detected,
        synced_at: Utc::now(),
    })
}

pub async fn sync_feed(
    pool: &DbPool,
    actor_id: i64,
    feed_id: i64,
) -> Result<IcalSyncResult, ApiError> {
    let feed = Repo::find_feed_by_id(pool, feed_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("iCal feed not found".to_string()))?;

    if feed.direction != "import" {
        return Err(ApiError::BadRequest(
            "Only import feeds can be synced".to_string(),
        ));
    }
    if !feed.is_active {
        return Err(ApiError::BadRequest(
            "Inactive iCal feed cannot be synced".to_string(),
        ));
    }
    let url = feed
        .external_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::BadRequest("Import feed has no external_url".to_string()))?;

    let ics_raw = match fetch_external_ics(url).await {
        Ok(body) => body,
        Err(err) => {
            let _ = Repo::record_feed_sync_error(pool, feed.id, &format!("{err:?}")).await;
            return Err(err);
        }
    };

    sync_ics_payload(pool, Some(actor_id), &feed, &ics_raw).await
}

pub async fn list_feed_events(
    pool: &DbPool,
    feed_id: i64,
) -> Result<Vec<IcalExternalEvent>, ApiError> {
    if Repo::find_feed_by_id(pool, feed_id).await?.is_none() {
        return Err(ApiError::NotFound("iCal feed not found".to_string()));
    }
    Repo::list_feed_events(pool, feed_id).await
}

pub async fn list_conflicts(pool: &DbPool) -> Result<Vec<IcalConflictItem>, ApiError> {
    Repo::list_conflicts(pool).await
}
