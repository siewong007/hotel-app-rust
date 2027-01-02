//! Loopback-only `vps-core` spoke adapter (`GET /platform/{manifest,health,summary}`).
//!
//! Intentionally routeless (no `routes.rs`): the three root endpoints are mounted
//! directly in `src/routes/mod.rs` so they never sit under `/api/*` and stay
//! outside public Caddy edge routing.

pub mod handlers;
pub mod models;
pub mod repository;
pub mod service;
