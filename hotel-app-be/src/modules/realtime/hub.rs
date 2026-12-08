use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use axum::extract::ws::{Message, WebSocket};
use serde::Serialize;
use tokio::sync::broadcast;

use crate::core::db::DbPool;
use crate::core::error::ApiError;

pub const WS_MAX_MESSAGE_BYTES: usize = 4096;
pub const WS_MAX_FRAME_BYTES: usize = 4096;
pub const WS_SCOPE_STAFF: u8 = 1;
pub const WS_SCOPE_GUEST: u8 = 2;
const MAX_WS_PER_ACTOR: usize = 10;
const MAX_WS_GLOBAL: usize = 1000;

#[derive(Default)]
struct WsLimiterState {
    global: usize,
    per_actor: HashMap<(u8, i64), usize>,
}

/// Bounds concurrent server-push WebSocket connections per actor and process-wide.
pub struct WsConnectionLimiter {
    max_per_actor: usize,
    max_global: usize,
    state: Mutex<WsLimiterState>,
}

impl WsConnectionLimiter {
    pub fn new(max_per_actor: usize, max_global: usize) -> Self {
        Self {
            max_per_actor,
            max_global,
            state: Mutex::new(WsLimiterState::default()),
        }
    }

    pub fn try_acquire(
        self: &Arc<Self>,
        scope: u8,
        actor_id: i64,
    ) -> Result<WsConnectionGuard, ApiError> {
        let key = (scope, actor_id);
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let actor_count = state.per_actor.get(&key).copied().unwrap_or(0);
        if actor_count >= self.max_per_actor || state.global >= self.max_global {
            return Err(ApiError::TooManyRequests(
                "Too many active real-time connections. Please try again later.".to_string(),
            ));
        }
        state.global += 1;
        state.per_actor.insert(key, actor_count + 1);
        Ok(WsConnectionGuard {
            limiter: Arc::clone(self),
            key,
        })
    }
}

/// Releases one acquired WebSocket slot when the upgraded task finishes or drops.
pub struct WsConnectionGuard {
    limiter: Arc<WsConnectionLimiter>,
    key: (u8, i64),
}

impl Drop for WsConnectionGuard {
    fn drop(&mut self) {
        let mut state = self
            .limiter
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.global = state.global.saturating_sub(1);
        if let Some(count) = state.per_actor.get_mut(&self.key) {
            if *count <= 1 {
                state.per_actor.remove(&self.key);
            } else {
                *count -= 1;
            }
        }
    }
}

static GLOBAL_WS_LIMITER: LazyLock<Arc<WsConnectionLimiter>> =
    LazyLock::new(|| Arc::new(WsConnectionLimiter::new(MAX_WS_PER_ACTOR, MAX_WS_GLOBAL)));

/// Acquires a bounded concurrent WebSocket connection slot for an authenticated actor.
pub fn try_acquire_ws_slot(scope: u8, actor_id: i64) -> Result<WsConnectionGuard, ApiError> {
    GLOBAL_WS_LIMITER.try_acquire(scope, actor_id)
}

/// Applies pre-auth per-IP rate limiting on WebSocket handshakes when `RateLimiters` and `ConnectInfo` are available.
pub(crate) async fn check_ws_ip_rate_limit(
    limiters: Option<&crate::core::rate_limiter::RateLimiters>,
    headers: &axum::http::HeaderMap,
    peer_addr: Option<std::net::SocketAddr>,
) -> Result<(), ApiError> {
    if let (Some(limiters), Some(peer)) = (limiters, peer_addr) {
        let ip = crate::routes::extract_client_ip(headers, peer);
        let (allowed, retry_after) = limiters.ws_connect_ip.check_with_retry(ip).await;
        if !allowed {
            return Err(ApiError::TooManyRequestsRetryAfter(
                format!(
                    "Too many real-time connection attempts. Please try again in {retry_after} seconds."
                ),
                retry_after,
            ));
        }
    }
    Ok(())
}

/// Applies per-user rate limiting on staff WebSocket handshakes when `RateLimiters` is mounted.
pub(crate) async fn check_staff_ws_rate_limit(
    limiters: Option<&crate::core::rate_limiter::RateLimiters>,
    user_id: i64,
) -> Result<(), ApiError> {
    if let Some(limiters) = limiters {
        let (allowed, retry_after) = limiters
            .admin_read
            .check_with_retry(format!("ws_staff:{user_id}"))
            .await;
        if !allowed {
            return Err(ApiError::TooManyRequestsRetryAfter(
                format!("Too many requests. Please try again in {retry_after} seconds."),
                retry_after,
            ));
        }
    }
    Ok(())
}

/// Handles an inbound frame on a server-push-only WebSocket; unexpected client data closes the socket.
pub(crate) async fn handle_push_only_ws_message(
    socket: &mut WebSocket,
    message: Option<Result<Message, axum::Error>>,
) -> bool {
    match message {
        Some(Ok(Message::Ping(payload))) => {
            socket.send(Message::Pong(payload.clone())).await.is_ok()
        }
        Some(Ok(Message::Pong(_))) => true,
        Some(Ok(Message::Text(_))) | Some(Ok(Message::Binary(_))) => {
            let _ = socket.send(Message::Close(None)).await;
            false
        }
        Some(Ok(Message::Close(_))) | None | Some(Err(_)) => false,
    }
}

/// Broadcast when any client's mutation lands so other staff sessions can
/// refresh the affected data domain. Carries only the domain name — clients
/// refetch the data themselves through their own authenticated queries.
#[derive(Debug, Clone, Serialize)]
pub struct DataChangeEvent {
    pub event_type: &'static str,
    pub domain: Cow<'static, str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin_client_id: Option<String>,
}

/// One sender per process, registered by the first hub built. The cache-bus
/// listener uses it to rebroadcast remote `hotel_data_changed`
/// notifications into this replica's connected sockets.
static FANOUT: OnceLock<broadcast::Sender<DataChangeEvent>> = OnceLock::new();

/// The broadcast sender remote events are rebroadcast through, once a hub
/// exists. `None` before router construction (e.g. listener tests).
pub fn fanout_sender() -> Option<broadcast::Sender<DataChangeEvent>> {
    FANOUT.get().cloned()
}

#[derive(Debug, Clone)]
pub struct DataChangeHub {
    sender: broadcast::Sender<DataChangeEvent>,
    /// `None` in tests (`Default`); `Some` in production so publishes also
    /// NOTIFY the other replicas.
    pool: Option<DbPool>,
}

impl Default for DataChangeHub {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(256);
        let _ = FANOUT.set(sender.clone());
        Self { sender, pool: None }
    }
}

impl DataChangeHub {
    pub fn new(pool: DbPool) -> Self {
        let hub = Self::default();
        Self {
            sender: hub.sender,
            pool: Some(pool),
        }
    }

    /// A hub over the registered fan-out sender, for publishers outside the
    /// router (e.g. a data-transfer restore) that must reach this replica's
    /// connected sockets as well as remote ones. `None` before router
    /// construction — `new()` would publish into a channel nobody listens to.
    pub fn for_fanout(pool: DbPool) -> Option<Self> {
        Some(Self {
            sender: fanout_sender()?,
            pool: Some(pool),
        })
    }

    /// Notify this replica's sockets and — when a pool is attached — every
    /// other replica via `hotel_data_changed`, stamped with this instance's
    /// id so the echo is dropped on arrival.
    pub fn publish_data_changed(&self, domain: &'static str) {
        self.publish_data_changed_with_origin(domain, None);
    }

    pub fn publish_data_changed_with_origin(
        &self,
        domain: &'static str,
        origin_client_id: Option<String>,
    ) {
        let _ = self.sender.send(DataChangeEvent {
            event_type: "data_changed",
            domain: Cow::Borrowed(domain),
            origin_client_id,
        });
        if let Some(pool) = &self.pool {
            let pool = pool.clone();
            let payload = format!("{}:{domain}", crate::core::cache_bus::instance_id());
            tokio::spawn(async move {
                let _ = sqlx::query("SELECT pg_notify($1, $2)")
                    .bind(crate::core::cache_bus::DATA_CHANNEL)
                    .bind(payload)
                    .execute(&pool)
                    .await
                    .inspect_err(|e| log::warn!("data-change notify failed: {e}"));
            });
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DataChangeEvent> {
        self.sender.subscribe()
    }
}

pub async fn serve_socket(
    mut socket: WebSocket,
    hub: DataChangeHub,
    pool: DbPool,
    user_id: i64,
    session_id: String,
    token_exp: i64,
) {
    let mut events = hub.subscribe();
    let mut session_check = tokio::time::interval(std::time::Duration::from_secs(30));
    session_check.tick().await;
    loop {
        tokio::select! {
            _ = session_check.tick() => {
                if chrono::Utc::now().timestamp() >= token_exp {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
                match crate::core::auth::AuthService::is_session_active(&pool, user_id, &session_id).await {
                    Ok(true) => {
                        if crate::core::middleware::reject_guest_only(&pool, user_id)
                            .await
                            .is_err()
                        {
                            let _ = socket.send(Message::Close(None)).await;
                            break;
                        }
                    }
                    Ok(false) => {
                        let _ = socket.send(Message::Close(None)).await;
                        break;
                    }
                    Err(error) => {
                        log::warn!("updates websocket session check failed: {error}");
                    }
                }
            }
            event = events.recv() => match event {
                Ok(event) => {
                    let Ok(payload) = serde_json::to_string(&event) else { continue; };
                    if socket.send(Message::Text(payload.into())).await.is_err() { break; }
                }
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    log::warn!("updates websocket lagged; skipped {skipped} events");
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            message = socket.recv() => {
                if !handle_push_only_ws_message(&mut socket, message).await {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{WS_SCOPE_GUEST, WS_SCOPE_STAFF, WsConnectionLimiter};
    use crate::core::error::ApiError;
    use std::sync::Arc;

    #[test]
    fn ws_connection_limiter_enforces_actor_and_global_bounds_with_raii_release() {
        let limiter = Arc::new(WsConnectionLimiter::new(2, 3));

        let g1 = limiter.try_acquire(WS_SCOPE_STAFF, 10).expect("slot 1");
        let _g2 = limiter.try_acquire(WS_SCOPE_STAFF, 10).expect("slot 2");

        let over_actor = limiter.try_acquire(WS_SCOPE_STAFF, 10);
        assert!(matches!(over_actor, Err(ApiError::TooManyRequests(_))));

        // Same numeric id in a different scope gets its own actor bucket until global cap hits.
        let _g3 = limiter
            .try_acquire(WS_SCOPE_GUEST, 10)
            .expect("guest scope slot 3");
        let over_global = limiter.try_acquire(WS_SCOPE_STAFF, 20);
        assert!(matches!(over_global, Err(ApiError::TooManyRequests(_))));

        drop(g1);
        let _g4 = limiter
            .try_acquire(WS_SCOPE_STAFF, 10)
            .expect("slot released on drop");
    }

    #[test]
    fn data_change_event_serializes_origin_client_id_only_when_present() {
        let without_origin = super::DataChangeEvent {
            event_type: "data_changed",
            domain: std::borrow::Cow::Borrowed("bookings"),
            origin_client_id: None,
        };
        let json_without = serde_json::to_string(&without_origin).expect("serialize");
        assert!(!json_without.contains("origin_client_id"));

        let with_origin = super::DataChangeEvent {
            event_type: "data_changed",
            domain: std::borrow::Cow::Borrowed("bookings"),
            origin_client_id: Some("tab-1".to_string()),
        };
        let json_with = serde_json::to_string(&with_origin).expect("serialize");
        assert!(json_with.contains("\"origin_client_id\":\"tab-1\""));
    }
}
