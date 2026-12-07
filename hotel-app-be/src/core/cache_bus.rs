//! Cross-instance cache invalidation and realtime fan-out over
//! `LISTEN`/`NOTIFY`.
//!
//! Local caches keep their 30s TTL as the correctness floor; notifications
//! are a best-effort fast path so a mutation on one replica invalidates the
//! others immediately instead of after TTL expiry. The same listener carries
//! `hotel_data_changed` so staff websockets on every replica learn about
//! mutations no matter which replica served the write.

use std::sync::LazyLock;
use std::time::Duration;

use sqlx::Executor;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::db::DbPool;

/// Channel for cache-invalidation payloads (`rbac`, `settings:<key>`).
pub const CACHE_CHANNEL: &str = "hotel_cache";
/// Channel for realtime data-change fan-out (`<instance_uuid>:<domain>`).
pub const DATA_CHANNEL: &str = "hotel_data_changed";

static INSTANCE_ID: LazyLock<Uuid> = LazyLock::new(Uuid::new_v4);

/// Stable per-process identifier stamped on `hotel_data_changed` payloads so
/// the origin replica can skip its own echo.
pub fn instance_id() -> Uuid {
    *INSTANCE_ID
}

/// Fire-and-log a cache-invalidation payload. Best-effort: the TTL bounds a
/// missed notification, so a transient failure only delays convergence.
pub async fn publish(pool: &DbPool, payload: &str) {
    let _ = sqlx::query("SELECT pg_notify($1, $2)")
        .bind(CACHE_CHANNEL)
        .bind(payload)
        .execute(pool)
        .await
        .inspect_err(|e| log::warn!("cache notify failed: {e}"));
}

/// Spawn the reconnecting LISTEN loop over a dedicated non-pooled PostgreSQL
/// connection so request-pool slots are never pinned for process lifetime.
pub fn spawn_listener_url(database_url: String) {
    tokio::spawn(async move {
        loop {
            match sqlx::postgres::PgListener::connect(&database_url).await {
                Ok(mut listener) => {
                    run_listener_loop(&mut listener).await;
                }
                Err(e) => log::warn!("cache listener connect failed: {e}"),
            }
            sleep(Duration::from_secs(5)).await;
        }
    });
}

async fn run_listener_loop(listener: &mut sqlx::postgres::PgListener) {
    let ready =
        listener.listen(CACHE_CHANNEL).await.is_ok() && listener.listen(DATA_CHANNEL).await.is_ok();
    if ready {
        // Any NOTIFY fired before LISTEN registered or while the socket was
        // down was missed; flush all local caches immediately on connect and
        // every reconnect so no stale state outlives the outage.
        flush_all_local_caches();
        // `recv` alone cannot distinguish silence from a
        // half-open connection (no traffic looks identical to
        // a dead peer until TCP gives up, ~hours by default).
        // Probe quiet connections; reconnect only when the
        // probe itself fails or stalls.
        loop {
            match timeout(Duration::from_secs(60), listener.recv()).await {
                Ok(Ok(note)) => dispatch(note.channel(), note.payload()),
                Ok(Err(_)) => {
                    // Release the LISTEN registrations before
                    // any pooled connection returns to the pool.
                    let _ = timeout(Duration::from_secs(2), listener.execute("UNLISTEN *")).await;
                    break;
                }
                Err(_) => {
                    let alive = timeout(Duration::from_secs(5), listener.execute("SELECT 1"))
                        .await
                        .map(|result| result.is_ok())
                        .unwrap_or(false);
                    if !alive {
                        log::warn!("cache listener connection dead; reconnecting");
                        break;
                    }
                }
            }
        }
    }
}

fn dispatch(channel: &str, payload: &str) {
    match channel {
        CACHE_CHANNEL => {
            if payload == "rbac" {
                crate::core::rbac_cache::clear_all();
            } else if let Some(key) = payload.strip_prefix("settings:") {
                if key == "*" {
                    crate::core::settings_cache::clear_all();
                    crate::core::db::clear_timezone_cache();
                } else {
                    crate::core::settings_cache::clear_key(key);
                    if key == "timezone" {
                        crate::core::db::clear_timezone_cache();
                    }
                }
            } else if payload == "sessions:*" {
                crate::core::auth::AuthService::clear_session_cache();
            } else if let Some(uid_str) = payload.strip_prefix("sessions:u:") {
                if let Ok(user_id) = uid_str.parse::<i64>() {
                    crate::core::auth::AuthService::clear_session_cache_for_user(user_id);
                }
            } else if let Some(sid) = payload.strip_prefix("sessions:s:") {
                crate::core::auth::AuthService::clear_session_cache_for_session(sid);
            } else if payload == "codes:*" {
                crate::core::code_setup_cache::clear_all();
            } else if let Some(group) = payload.strip_prefix("codes:") {
                crate::core::code_setup_cache::clear_group(group);
            } else if payload == "tax_schedules" {
                crate::core::tax_schedule_cache::clear_all();
            }
        }
        DATA_CHANNEL => {
            if let Some((origin, rest)) = payload.split_once(':')
                && origin != instance_id().to_string()
            {
                if let Some(json) = rest.strip_prefix("hub:support:") {
                    crate::modules::support::hub::publish_remote_json(json);
                } else if let Some(json) = rest.strip_prefix("hub:loyalty:") {
                    crate::modules::loyalty::hub::publish_remote_json(json);
                } else if let Some(json) = rest.strip_prefix("hub:availability:") {
                    crate::modules::guest_booking::availability::publish_remote_json(json);
                } else if let Some(tx) = crate::modules::realtime::hub::fanout_sender() {
                    let _ = tx.send(crate::modules::realtime::hub::DataChangeEvent {
                        event_type: "data_changed",
                        domain: std::borrow::Cow::Owned(rest.to_string()),
                        origin_client_id: None,
                    });
                }
            }
        }
        _ => {}
    }
}

fn flush_all_local_caches() {
    crate::core::auth::AuthService::clear_session_cache();
    crate::core::rbac_cache::clear_all();
    crate::core::settings_cache::clear_all();
    crate::core::db::clear_timezone_cache();
    crate::core::code_setup_cache::clear_all();
    crate::core::tax_schedule_cache::clear_all();
}
