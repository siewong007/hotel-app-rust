//! Core infrastructure modules
//!
//! This module contains foundational components used across the application:
//! - `auth`: Authentication service (JWT, password hashing, 2FA, refresh tokens)
//! - `db`: Database connection pool
//! - `error`: Unified API error types
//! - `i18n`: Locale negotiation and the server-side message catalog
//! - `middleware`: Request authentication and authorization middleware
//! - `metrics`: In-process counters for operational alerting
//! - `schema_catalog`: Startup check that every compiled-in schema patch is applied
//! - `sql_compat`: PostgreSQL SQL helpers

pub mod alerting;
pub mod auth;
pub mod cache_bus;
pub mod code_setup_cache;
pub mod config;
pub mod db;
pub mod error;
pub mod i18n;
pub mod job_runs;
pub mod leader;
pub mod metrics;
pub mod middleware;
pub mod rate_limiter;
pub mod rbac_cache;
pub mod schema_catalog;
pub mod settings_cache;
pub mod sorting;
pub mod sql_compat;
pub mod tax_schedule_cache;

// Re-export commonly used types. `main.rs` re-declares every module, so the bin
// recompiles this crate without ever going through these re-exports; the lib
// target (and `tests/`, which link it) are the real consumers, which is why the
// bin compile reports several of them unused.
#[allow(unused_imports)]
pub use auth::{AuthService, Claims};
pub use config::AppConfig;
pub use db::create_pool;
#[allow(unused_imports)]
pub use error::ApiError;
#[allow(unused_imports)]
pub use middleware::{
    ensure_super_admin, require_any_permission_helper, require_auth, require_permission_helper,
};
