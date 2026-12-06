use axum::extract::ws::{Message, WebSocket};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use tokio::sync::broadcast;

use crate::core::db::DbPool;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoyaltyMemberUpdatedEvent {
    pub event_type: String,
    pub member_id: i64,
    pub guest_id: i64,
}

static LOYALTY_FANOUT: OnceLock<broadcast::Sender<LoyaltyMemberUpdatedEvent>> = OnceLock::new();

pub fn fanout_sender() -> Option<broadcast::Sender<LoyaltyMemberUpdatedEvent>> {
    LOYALTY_FANOUT.get().cloned()
}

pub fn publish_remote_json(raw: &str) {
    if let Ok(event) = serde_json::from_str::<LoyaltyMemberUpdatedEvent>(raw)
        && let Some(tx) = fanout_sender()
    {
        let _ = tx.send(event);
    }
}

#[derive(Debug, Clone)]
pub struct LoyaltyHub {
    sender: broadcast::Sender<LoyaltyMemberUpdatedEvent>,
    pool: Option<DbPool>,
}

impl Default for LoyaltyHub {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(256);
        let _ = LOYALTY_FANOUT.set(sender.clone());
        Self { sender, pool: None }
    }
}

impl LoyaltyHub {
    pub fn new(pool: DbPool) -> Self {
        let hub = Self::default();
        Self {
            sender: hub.sender,
            pool: Some(pool),
        }
    }

    pub fn publish_member_updated(&self, member_id: i64, guest_id: i64) {
        let event = LoyaltyMemberUpdatedEvent {
            event_type: "loyalty_member_updated".to_string(),
            member_id,
            guest_id,
        };
        let _ = self.sender.send(event.clone());
        if let Some(pool) = &self.pool
            && let Ok(json) = serde_json::to_string(&event)
        {
            let pool = pool.clone();
            let payload = format!(
                "{}:hub:loyalty:{json}",
                crate::core::cache_bus::instance_id()
            );
            tokio::spawn(async move {
                let _ = sqlx::query("SELECT pg_notify($1, $2)")
                    .bind(crate::core::cache_bus::DATA_CHANNEL)
                    .bind(payload)
                    .execute(&pool)
                    .await
                    .inspect_err(|e| log::warn!("loyalty hub notify failed: {e}"));
            });
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LoyaltyMemberUpdatedEvent> {
        self.sender.subscribe()
    }
}

pub async fn serve_guest_socket(
    mut socket: WebSocket,
    hub: LoyaltyHub,
    pool: crate::core::db::DbPool,
    guest_id: i64,
    token: String,
) {
    let mut events = hub.subscribe();
    let mut session_check = tokio::time::interval(std::time::Duration::from_secs(30));
    session_check.tick().await;
    loop {
        tokio::select! {
            _ = session_check.tick() => {
                match crate::modules::guest_portal::service::is_guest_session_token_active(&token, &pool).await {
                    Ok(true) => {}
                    Ok(false) => {
                        let _ = socket.send(Message::Close(None)).await;
                        break;
                    }
                    Err(error) => {
                        log::warn!("guest loyalty websocket session check failed: {error}");
                    }
                }
            }
            event = events.recv() => match event {
                Ok(event) => {
                    if event.guest_id != guest_id {
                        continue;
                    }
                    let Ok(payload) = serde_json::to_string(&event) else {
                        continue;
                    };
                    if socket.send(Message::Text(payload.into())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    log::warn!("guest loyalty websocket lagged; skipped {skipped} events");
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            message = socket.recv() => {
                if !crate::modules::realtime::hub::handle_push_only_ws_message(&mut socket, message).await {
                    break;
                }
            }
        }
    }
}

pub async fn serve_socket(
    mut socket: WebSocket,
    hub: LoyaltyHub,
    pool: crate::core::db::DbPool,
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
                        if crate::core::middleware::check_any_permission(
                            &pool,
                            user_id,
                            &["loyalty:read", "loyalty:manage", "analytics:read"],
                        )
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
                        log::warn!("loyalty websocket session check failed: {error}");
                    }
                }
            }
            event = events.recv() => match event {
                Ok(event) => {
                    let Ok(payload) = serde_json::to_string(&event) else { continue; };
                    if socket.send(Message::Text(payload.into())).await.is_err() { break; }
                }
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    log::warn!("loyalty websocket lagged; skipped {skipped} events");
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            message = socket.recv() => {
                if !crate::modules::realtime::hub::handle_push_only_ws_message(&mut socket, message).await {
                    break;
                }
            }
        }
    }
}
