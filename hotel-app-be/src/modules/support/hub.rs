use axum::extract::ws::{Message, WebSocket};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use tokio::sync::broadcast;

use crate::core::db::DbPool;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportEvent {
    pub event_id: String,
    pub event_type: String,
    #[serde(skip_serializing)]
    pub guest_id: i64,
    pub conversation_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SupportFanoutWire {
    event_id: String,
    event_type: String,
    guest_id: i64,
    conversation_id: i64,
}

static SUPPORT_FANOUT: OnceLock<broadcast::Sender<SupportEvent>> = OnceLock::new();

pub fn fanout_sender() -> Option<broadcast::Sender<SupportEvent>> {
    SUPPORT_FANOUT.get().cloned()
}

pub fn publish_remote_json(raw: &str) {
    if let Ok(wire) = serde_json::from_str::<SupportFanoutWire>(raw)
        && let Some(tx) = fanout_sender()
    {
        let _ = tx.send(SupportEvent {
            event_id: wire.event_id,
            event_type: wire.event_type,
            guest_id: wire.guest_id,
            conversation_id: wire.conversation_id,
        });
    }
}

impl SupportEvent {
    pub fn conversation_changed(guest_id: i64, conversation_id: i64) -> Self {
        Self {
            event_id: uuid::Uuid::new_v4().to_string(),
            event_type: "conversation_changed".to_string(),
            guest_id,
            conversation_id,
        }
    }
}

/// Fan-out hub for guest support updates. A single broadcast channel is
/// shared by every connected guest socket; `serve_socket` filters events down
/// to the connecting guest's own `guest_id` so one guest's socket never
/// observes another guest's conversation activity.
#[derive(Debug, Clone)]
pub struct SupportHub {
    sender: broadcast::Sender<SupportEvent>,
    pool: Option<DbPool>,
}

impl Default for SupportHub {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(256);
        let _ = SUPPORT_FANOUT.set(sender.clone());
        Self { sender, pool: None }
    }
}

impl SupportHub {
    pub fn new(pool: DbPool) -> Self {
        let hub = Self::default();
        Self {
            sender: hub.sender,
            pool: Some(pool),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SupportEvent> {
        self.sender.subscribe()
    }

    pub fn publish(&self, event: SupportEvent) {
        let _ = self.sender.send(event.clone());
        if let Some(pool) = &self.pool {
            let wire = SupportFanoutWire {
                event_id: event.event_id,
                event_type: event.event_type,
                guest_id: event.guest_id,
                conversation_id: event.conversation_id,
            };
            if let Ok(json) = serde_json::to_string(&wire) {
                let pool = pool.clone();
                let payload = format!(
                    "{}:hub:support:{json}",
                    crate::core::cache_bus::instance_id()
                );
                tokio::spawn(async move {
                    let _ = sqlx::query("SELECT pg_notify($1, $2)")
                        .bind(crate::core::cache_bus::DATA_CHANNEL)
                        .bind(payload)
                        .execute(&pool)
                        .await
                        .inspect_err(|e| log::warn!("support hub notify failed: {e}"));
                });
            }
        }
    }
}

pub async fn serve_socket(
    mut socket: WebSocket,
    hub: SupportHub,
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
                        log::warn!("guest support websocket session check failed: {error}");
                    }
                }
            }
            event = events.recv() => {
                match event {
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
                        log::warn!("guest support websocket lagged; skipped {skipped} events");
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            message = socket.recv() => {
                if !crate::modules::realtime::hub::handle_push_only_ws_message(&mut socket, message).await {
                    break;
                }
            }
        }
    }
}
