use axum::extract::ws::{Message, WebSocket};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use tokio::sync::broadcast;

use crate::core::db::DbPool;

#[derive(Debug, Clone, Serialize)]
pub struct AvailabilityEvent {
    pub event_id: String,
    pub event_type: &'static str,
    pub reason: &'static str,
    pub room_type_id: Option<i64>,
    pub check_in_date: Option<NaiveDate>,
    pub check_out_date: Option<NaiveDate>,
    pub remaining_rooms: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct AvailabilityWire {
    event_id: String,
    event_type: String,
    reason: String,
    room_type_id: Option<i64>,
    check_in_date: Option<NaiveDate>,
    check_out_date: Option<NaiveDate>,
    remaining_rooms: Option<i64>,
}

static AVAILABILITY_FANOUT: OnceLock<broadcast::Sender<AvailabilityEvent>> = OnceLock::new();

pub fn fanout_sender() -> Option<broadcast::Sender<AvailabilityEvent>> {
    AVAILABILITY_FANOUT.get().cloned()
}

pub fn publish_remote_json(raw: &str) {
    if let Ok(wire) = serde_json::from_str::<AvailabilityWire>(raw)
        && let Some(tx) = fanout_sender()
    {
        let event_type = match wire.event_type.as_str() {
            "availability_changed" => "availability_changed",
            _ => return,
        };
        let reason = match wire.reason.as_str() {
            "booking_created" => "booking_created",
            "online_inventory_changed" => "online_inventory_changed",
            _ => "room_inventory_changed",
        };
        let _ = tx.send(AvailabilityEvent {
            event_id: wire.event_id,
            event_type,
            reason,
            room_type_id: wire.room_type_id,
            check_in_date: wire.check_in_date,
            check_out_date: wire.check_out_date,
            remaining_rooms: wire.remaining_rooms,
        });
    }
}

impl AvailabilityEvent {
    pub fn room_inventory_changed() -> Self {
        Self {
            event_id: uuid::Uuid::new_v4().to_string(),
            event_type: "availability_changed",
            reason: "room_inventory_changed",
            room_type_id: None,
            check_in_date: None,
            check_out_date: None,
            remaining_rooms: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AvailabilityHub {
    sender: broadcast::Sender<AvailabilityEvent>,
    pool: Option<DbPool>,
}

impl Default for AvailabilityHub {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(256);
        let _ = AVAILABILITY_FANOUT.set(sender.clone());
        Self { sender, pool: None }
    }
}

impl AvailabilityHub {
    pub fn new(pool: DbPool) -> Self {
        let hub = Self::default();
        Self {
            sender: hub.sender,
            pool: Some(pool),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AvailabilityEvent> {
        self.sender.subscribe()
    }

    pub fn publish(&self, event: AvailabilityEvent) {
        let _ = self.sender.send(event.clone());
        if let Some(pool) = &self.pool
            && let Ok(json) = serde_json::to_string(&event)
        {
            let pool = pool.clone();
            let payload = format!(
                "{}:hub:availability:{json}",
                crate::core::cache_bus::instance_id()
            );
            tokio::spawn(async move {
                let _ = sqlx::query("SELECT pg_notify($1, $2)")
                    .bind(crate::core::cache_bus::DATA_CHANNEL)
                    .bind(payload)
                    .execute(&pool)
                    .await
                    .inspect_err(|e| log::warn!("availability hub notify failed: {e}"));
            });
        }
    }
}

pub async fn serve_socket(
    mut socket: WebSocket,
    hub: AvailabilityHub,
    pool: crate::core::db::DbPool,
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
                        log::warn!("guest availability websocket session check failed: {error}");
                    }
                }
            }
            event = events.recv() => {
                match event {
                    Ok(event) => {
                        let Ok(payload) = serde_json::to_string(&event) else {
                            continue;
                        };
                        if socket.send(Message::Text(payload.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        log::warn!("guest availability websocket lagged; skipped {skipped} events");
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
