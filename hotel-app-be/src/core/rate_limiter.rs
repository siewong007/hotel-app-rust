//! Rate limiter for API endpoints
//!
//! Fixed-window counters stored in PostgreSQL (`rate_limit_buckets`), so all
//! replicas share one budget and one clock. Buckets are namespaced
//! `{category}:{key}`; the check is a single atomic
//! `INSERT … ON CONFLICT … DO UPDATE … RETURNING count` — allowed when the
//! returned count is within `max_requests`, with `Retry-After` computed from
//! the shared window end.
//!
//! Deployment boundary (SEC-05): a process restart no longer resets counters
//! and N replicas no longer multiply limits. Stale bucket rows are pruned by
//! the leader-gated maintenance loop in `main.rs`.
//!
//! Categories (see [`RateLimiters::new`]):
//! - `auth`, `register`: login and account creation (strict)
//! - `sensitive`: password changes, 2FA ops, token refresh (moderate)
//! - `guest_portal_*`, `public_booking_*`: public portal and booking endpoints
//! - `webhook`: inbound payment webhooks
//! - `admin_read`, `admin_write`: staff administration (`/users`, `/rbac`),
//!   per signed-in staff member — see [`limit_staff_admin`]

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

use axum::{
    extract::{Extension, Request},
    http::Method,
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::core::db::DbPool;
use crate::core::error::ApiError;

/// Configuration for a rate limit rule
#[derive(Clone)]
pub struct RateLimitConfig {
    /// Maximum number of requests in the window
    pub max_requests: u32,
    /// Window duration
    pub window: Duration,
}

impl RateLimitConfig {
    pub fn new(max_requests: u32, window_secs: u64) -> Self {
        Self {
            max_requests,
            window: Duration::from_secs(window_secs),
        }
    }
}

/// Entry tracking requests from a single key (memory backend only)
struct RateLimitEntry {
    /// Timestamps of recent requests within the window
    timestamps: Vec<Instant>,
}

impl RateLimitEntry {
    fn new() -> Self {
        Self {
            timestamps: Vec::new(),
        }
    }

    /// Prune expired timestamps and check if a new request is allowed.
    /// Returns (allowed, seconds_until_next_slot) so callers can set Retry-After.
    fn check_and_record(&mut self, config: &RateLimitConfig) -> (bool, u64) {
        let now = Instant::now();
        // `Instant - Duration` panics on underflow — a host up for less than
        // `window` would crash the request path instead of simply keeping
        // every timestamp.
        let cutoff = now.checked_sub(config.window).unwrap_or(now);

        // Remove expired entries
        self.timestamps.retain(|t| *t > cutoff);

        if (self.timestamps.len() as u32) < config.max_requests {
            self.timestamps.push(now);
            (true, 0)
        } else {
            // Calculate how long until the oldest entry expires. Defensive
            // against a degenerate max_requests = 0 configuration, where this
            // branch is reached with an empty list and the old
            // .first().unwrap() panicked on the very first request.
            let retry_after = match self.timestamps.first() {
                Some(oldest) => {
                    let elapsed = now.duration_since(*oldest).as_secs();
                    config.window.as_secs().saturating_sub(elapsed)
                }
                None => 0,
            };
            (false, retry_after.max(1))
        }
    }
}

/// Where a limiter keeps its counters.
#[derive(Clone)]
enum Backend {
    /// Process-local buckets — the `new` constructors, kept for unit tests
    /// that run without DATABASE_URL. Only tests construct it; the bin
    /// always uses Postgres.
    #[allow(dead_code)]
    Memory(Arc<Mutex<HashMap<String, RateLimitEntry>>>),
    /// Shared fixed-window counters in `rate_limit_buckets`.
    Postgres {
        pool: DbPool,
        category: &'static str,
    },
}

async fn add_postgres_count(
    pool: &DbPool,
    bucket: &str,
    config: &RateLimitConfig,
    increment: i32,
) -> (bool, u64, u32) {
    let window_secs = config.window.as_secs().max(1) as f64;
    let inc = increment.max(1);
    let result = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO rate_limit_buckets (bucket, window_start, count) \
         VALUES ({p1}, date_bin(make_interval(secs => {p2}), {now}, 'epoch'), {p3}) \
         ON CONFLICT (bucket, window_start) DO UPDATE \
         SET count = rate_limit_buckets.count + {p3} \
         RETURNING count, window_start",
        p1 = crate::param!(1),
        p2 = crate::param!(2),
        p3 = crate::param!(3),
        now = crate::core::sql_compat::current_timestamp(),
    )))
    .bind(bucket)
    .bind(window_secs)
    .bind(inc)
    .fetch_one(pool)
    .await;

    match result {
        Ok(row) => {
            use sqlx::Row;
            let count: i32 = row.get("count");
            let count_u32 = count.max(0) as u32;
            let window_start: chrono::DateTime<chrono::Utc> = row.get("window_start");
            if count_u32 <= config.max_requests {
                (true, 0, count_u32)
            } else {
                let window_end =
                    window_start + chrono::Duration::from_std(config.window).unwrap_or_default();
                let secs = (window_end - chrono::Utc::now()).num_seconds().max(1) as u64;
                (false, secs, count_u32)
            }
        }
        Err(error) => {
            log::warn!("rate limit check failed, allowing request: {error}");
            (true, 0, 0)
        }
    }
}

/// One atomic upsert against `rate_limit_buckets`. The window is computed in
/// the database (`date_bin`) so replicas share one clock. Fails open on a
/// database error: a dead database already fails authenticated work, and the
/// limiter must not make the outage worse.
async fn check_postgres(pool: &DbPool, bucket: &str, config: &RateLimitConfig) -> (bool, u64) {
    let (allowed, retry_after, _) = add_postgres_count(pool, bucket, config, 1).await;
    (allowed, retry_after)
}

struct GrpcCoalesceEntry {
    pending: u32,
    last_known_count: u32,
    window_started: Instant,
    last_checked: Instant,
}

static GRPC_COALESCE: LazyLock<std::sync::Mutex<HashMap<i64, GrpcCoalesceEntry>>> =
    LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));

/// Enforces the per-user gRPC RPC budget (300/60s) against Postgres `rate_limit_buckets`.
///
/// Coalesces per-replica increments over a short local batching window (1s or 10 RPCs,
/// flushing immediately when near the 300-request cap) to eliminate a Postgres upsert
/// on every gRPC read while keeping cross-replica state converged within 1 second.
pub async fn check_grpc_user_limit(pool: &DbPool, user_id: i64) -> (bool, u64) {
    const MAX_REQUESTS: u32 = 300;
    const COALESCE_WINDOW: Duration = Duration::from_secs(1);
    const COALESCE_BATCH: u32 = 10;
    const NEAR_LIMIT_MARGIN: u32 = 10;

    let delta = {
        let mut map = GRPC_COALESCE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let now = Instant::now();
        if map.len() > 2048 {
            map.retain(|_, entry| {
                now.duration_since(entry.last_checked) < Duration::from_secs(120)
            });
        }
        let entry = map.entry(user_id).or_insert_with(|| GrpcCoalesceEntry {
            pending: 0,
            last_known_count: 0,
            window_started: now,
            last_checked: now,
        });
        entry.last_checked = now;
        entry.pending = entry.pending.saturating_add(1);

        let window_elapsed = now.duration_since(entry.last_checked.min(entry.window_started))
            >= COALESCE_WINDOW
            || now.duration_since(entry.window_started) >= COALESCE_WINDOW;
        let projected = entry.last_known_count.saturating_add(entry.pending);
        let should_flush = entry.pending >= COALESCE_BATCH
            || projected >= MAX_REQUESTS.saturating_sub(NEAR_LIMIT_MARGIN)
            || window_elapsed
            || entry.last_known_count == 0;

        if !should_flush {
            return (true, 0);
        }
        let take = entry.pending;
        entry.pending = 0;
        entry.window_started = now;
        take
    };

    let config = RateLimitConfig::new(MAX_REQUESTS, 60);
    let (allowed, retry_after, count) =
        add_postgres_count(pool, &format!("grpc_user:{user_id}"), &config, delta as i32).await;

    {
        let mut map = GRPC_COALESCE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(entry) = map.get_mut(&user_id) {
            entry.last_known_count = count;
        }
    }

    if !allowed {
        crate::core::metrics::incr(&crate::core::metrics::RATE_LIMIT_REJECTIONS);
    }
    (allowed, retry_after)
}

/// Thread-safe rate limiter
#[derive(Clone)]
pub struct RateLimiter {
    backend: Backend,
    config: RateLimitConfig,
}

impl RateLimiter {
    /// In-memory backend — for unit tests without a database.
    #[allow(dead_code)] // constructed only by tests; the bin uses `postgres`
    pub fn new(config: RateLimitConfig) -> Self {
        Self {
            backend: Backend::Memory(Arc::new(Mutex::new(HashMap::new()))),
            config,
        }
    }

    /// Postgres backend — the production constructor. `category` namespaces
    /// this limiter's buckets inside `rate_limit_buckets`.
    pub fn postgres(category: &'static str, config: RateLimitConfig, pool: DbPool) -> Self {
        Self {
            backend: Backend::Postgres { pool, category },
            config,
        }
    }

    /// Check if a request from this IP is allowed. Returns true if allowed.
    /// Production callers that only need the boolean use this (e.g. the
    /// guest-portal guards); unit tests use it too.
    #[allow(dead_code)]
    pub async fn check(&self, ip: IpAddr) -> bool {
        self.check_inner(ip.to_string()).await.0
    }

    /// Check if a request is allowed, returning (allowed, retry_after_secs).
    pub async fn check_with_retry(&self, ip: IpAddr) -> (bool, u64) {
        self.check_inner(ip.to_string()).await
    }

    async fn check_inner(&self, key: String) -> (bool, u64) {
        // Instrumented here rather than at the ~45 call sites: every per-IP
        // limiter funnels through this method, so one increment covers them
        // all — including the boolean-only `check()` callers.
        let outcome = match &self.backend {
            Backend::Memory(entries) => {
                let mut entries = entries.lock().await;
                let entry = entries.entry(key).or_insert_with(RateLimitEntry::new);
                entry.check_and_record(&self.config)
            }
            Backend::Postgres { pool, category } => {
                check_postgres(pool, &format!("{category}:{key}"), &self.config).await
            }
        };
        if !outcome.0 {
            crate::core::metrics::incr(&crate::core::metrics::RATE_LIMIT_REJECTIONS);
        }
        outcome
    }
}

/// Thread-safe rate limiter keyed by caller-provided text identifiers.
#[derive(Clone)]
pub struct KeyedRateLimiter {
    backend: Backend,
    config: RateLimitConfig,
}

impl KeyedRateLimiter {
    /// In-memory backend — for unit tests without a database.
    #[allow(dead_code)] // constructed only by tests; the bin uses `postgres`
    pub fn new(config: RateLimitConfig) -> Self {
        Self {
            backend: Backend::Memory(Arc::new(Mutex::new(HashMap::new()))),
            config,
        }
    }

    /// Postgres backend — the production constructor.
    pub fn postgres(category: &'static str, config: RateLimitConfig, pool: DbPool) -> Self {
        Self {
            backend: Backend::Postgres { pool, category },
            config,
        }
    }

    /// Check if a request for this key is allowed, returning (allowed, retry_after_secs).
    pub async fn check_with_retry(&self, key: impl Into<String>) -> (bool, u64) {
        let key = key.into();
        let outcome = match &self.backend {
            Backend::Memory(entries) => {
                let mut entries = entries.lock().await;
                let entry = entries.entry(key).or_insert_with(RateLimitEntry::new);
                entry.check_and_record(&self.config)
            }
            Backend::Postgres { pool, category } => {
                check_postgres(pool, &format!("{category}:{key}"), &self.config).await
            }
        };
        if !outcome.0 {
            crate::core::metrics::incr(&crate::core::metrics::RATE_LIMIT_REJECTIONS);
        }
        outcome
    }
}

/// Global rate limiters for different endpoint categories
#[derive(Clone)]
pub struct RateLimiters {
    /// Login attempts: 5 per minute per IP (strict - brute force protection)
    pub auth: RateLimiter,
    /// Registration: 10 per 10 minutes per IP (strict - spam prevention)
    pub register: RateLimiter,
    /// Sensitive operations: 10 per 5 minutes per IP (password change, 2FA, refresh)
    pub sensitive: RateLimiter,
    /// Guest portal verification: 10 attempts per 5 minutes per IP
    pub guest_portal_verify: RateLimiter,
    /// Shared ceiling for unauthenticated token-gated requests from one
    /// origin IP (booking read, pre-check-in submit, auto check-in). The
    /// per-token keyed budgets below only bound repeats of the SAME key, so
    /// without this ceiling a flood of distinct garbage keys allocates a map
    /// entry per request and is never throttled.
    pub guest_portal_token_ip: RateLimiter,
    /// Anonymous booking search and quote from one origin IP. These are the
    /// only unauthenticated endpoints that price live inventory, so they carry
    /// their own ceiling instead of sharing a token-gated budget: there is no
    /// account or token to key on, and the IP is the only identity available.
    /// Sized for real browsing (a search plus a quote per room type considered)
    /// while still bounding a scraper.
    pub public_booking_read_ip: RateLimiter,
    /// Anonymous booking creation from one origin IP. Deliberately tighter than
    /// the read budget: each success allocates a real room and a guest profile.
    pub public_booking_create_ip: RateLimiter,
    /// Guest portal verification: 5 attempts per 15 minutes per booking number
    pub guest_portal_booking: KeyedRateLimiter,
    /// Guest portal token-gated MUTATIONS (pre-checkin submit, auto-checkin):
    /// 5 attempts per 15 minutes per token (mirrors guest_portal_booking's keying)
    pub guest_portal_token: KeyedRateLimiter,
    /// Guest portal token-gated payment writes. This has its own more generous
    /// budget so checkout retries do not consume the pre-check-in budget.
    pub guest_portal_token_payment: KeyedRateLimiter,
    /// Guest portal token-gated READS (get booking, dashboard tabs, support
    /// conversations, socket handshakes): 120 per 15 minutes per token. This
    /// budget is now shared across ~11 read endpoints plus the guest support
    /// websocket handshake (one hit at connect, then free). Reads are not a
    /// brute-force surface (the token is already known), so throttle only
    /// scripted hammering, not normal multi-tab/multi-page browsing.
    pub guest_portal_token_read: KeyedRateLimiter,
    /// Authenticated guest support mutations: enough headroom for a real chat
    /// while preventing a compromised portal session from flooding the queue.
    pub guest_portal_support_mutation: KeyedRateLimiter,
    /// Shared ceiling for guest support mutations from one origin IP.
    pub guest_portal_support_mutation_ip: RateLimiter,
    /// Authenticated guest payment-write attempts (session bank-transfer claim
    /// and PayPal create-order/capture), keyed by guest id. Mirrors the
    /// per-token payment limit (`guest_portal_token_payment`) used by the
    /// unauthenticated token payment routes: 100 attempts per 10 minutes.
    pub guest_portal_payment: KeyedRateLimiter,
    /// Authenticated direct-booking submissions, keyed by guest.
    pub guest_portal_booking_create: KeyedRateLimiter,
    /// Shared ceiling for direct-booking submissions from one origin IP.
    pub guest_portal_booking_create_ip: RateLimiter,
    /// Guest-portal eKYC writes (document upload + submission), keyed by guest.
    /// One shared budget covers both endpoints: a full submission is at most
    /// four documents plus one submit, so 20 per 15 minutes allows roughly four
    /// complete attempts — enough to re-take a blurry photo, not enough to use
    /// the endpoint as a file drop.
    pub guest_portal_ekyc: KeyedRateLimiter,
    /// Shared ceiling for eKYC writes from one origin IP. `/auth/register` is
    /// public and mints `user_type = 'guest'` accounts, so the per-guest budget
    /// alone does not bound how much an attacker can write to disk — they can
    /// simply register more guests. This is the limit that actually does.
    pub guest_portal_ekyc_ip: RateLimiter,
    /// Inbound webhooks (`/api/webhooks/*`): unauthenticated by design and
    /// each request can cost an upstream verification call, so keep the
    /// per-IP ceiling well below the general API limit while still clearing
    /// any realistic provider redelivery burst.
    pub webhook: RateLimiter,
    /// Staff administration reads (`GET` under `/users` and `/rbac`), keyed by
    /// the signed-in staff member: 300 per 5 minutes. The RBAC screen loads
    /// one snapshot and a few cached lists, so a person never comes close;
    /// a script looping over accounts does.
    pub admin_read: KeyedRateLimiter,
    /// Staff administration writes (every other method there: creating,
    /// inviting, suspending and deleting accounts, granting roles and
    /// permissions, revoking sessions), keyed by the signed-in staff member:
    /// 60 per 5 minutes. The screens send one request per save, so this only
    /// slows a stolen session scripting privilege changes or password hashes.
    pub admin_write: KeyedRateLimiter,
    /// Per-user step-up / re-authentication budget (password update, step-up,
    /// passkey registration, 2FA mutations): 10 attempts per 5 minutes.
    pub reauth_user: KeyedRateLimiter,
    /// Per-user gRPC RPC budget: 300 calls per minute.
    pub grpc_user: KeyedRateLimiter,
    /// Per-email resend-verification budget: 3 attempts per 15 minutes.
    pub resend_verification_email: KeyedRateLimiter,
    /// Per-user channel pricing preview budget: 60 calls per minute.
    /// Bounds runaway client loops or scripts without affecting normal editing.
    pub channel_preview: KeyedRateLimiter,
    /// Per-IP access-token refresh budget: 60 calls per 5 minutes.
    /// Kept separate from `sensitive` so normal multi-tab SPA restores and
    /// shared hotel NATs cannot exhaust email-unsubscribe or verification limits.
    pub refresh: RateLimiter,
    /// Per-IP gRPC/gRPC-Web request ceiling (pre-auth flood protection).
    pub grpc_ip: RateLimiter,
    /// Per-IP WebSocket handshake ceiling (pre-auth flood protection).
    pub ws_connect_ip: RateLimiter,
}

impl RateLimiters {
    pub fn new(pool: DbPool) -> Self {
        Self {
            auth: RateLimiter::postgres("auth", RateLimitConfig::new(5, 60), pool.clone()),
            register: RateLimiter::postgres(
                "register",
                RateLimitConfig::new(10, 600),
                pool.clone(),
            ),
            sensitive: RateLimiter::postgres(
                "sensitive",
                RateLimitConfig::new(10, 300),
                pool.clone(),
            ),
            guest_portal_verify: RateLimiter::postgres(
                "guest_portal_verify",
                RateLimitConfig::new(10, 300),
                pool.clone(),
            ),
            guest_portal_token_ip: RateLimiter::postgres(
                "guest_portal_token_ip",
                RateLimitConfig::new(240, 900),
                pool.clone(),
            ),
            public_booking_read_ip: RateLimiter::postgres(
                "public_booking_read_ip",
                RateLimitConfig::new(120, 900),
                pool.clone(),
            ),
            public_booking_create_ip: RateLimiter::postgres(
                "public_booking_create_ip",
                RateLimitConfig::new(10, 900),
                pool.clone(),
            ),
            guest_portal_booking: KeyedRateLimiter::postgres(
                "guest_portal_booking",
                RateLimitConfig::new(5, 900),
                pool.clone(),
            ),
            guest_portal_token: KeyedRateLimiter::postgres(
                "guest_portal_token",
                RateLimitConfig::new(5, 900),
                pool.clone(),
            ),
            guest_portal_token_payment: KeyedRateLimiter::postgres(
                "guest_portal_token_payment",
                RateLimitConfig::new(100, 600),
                pool.clone(),
            ),
            guest_portal_payment: KeyedRateLimiter::postgres(
                "guest_portal_payment",
                RateLimitConfig::new(100, 600),
                pool.clone(),
            ),
            guest_portal_token_read: KeyedRateLimiter::postgres(
                "guest_portal_token_read",
                RateLimitConfig::new(120, 900),
                pool.clone(),
            ),
            guest_portal_support_mutation: KeyedRateLimiter::postgres(
                "guest_portal_support_mutation",
                RateLimitConfig::new(30, 900),
                pool.clone(),
            ),
            guest_portal_support_mutation_ip: RateLimiter::postgres(
                "guest_portal_support_mutation_ip",
                RateLimitConfig::new(120, 900),
                pool.clone(),
            ),
            guest_portal_booking_create: KeyedRateLimiter::postgres(
                "guest_portal_booking_create",
                RateLimitConfig::new(10, 900),
                pool.clone(),
            ),
            guest_portal_booking_create_ip: RateLimiter::postgres(
                "guest_portal_booking_create_ip",
                RateLimitConfig::new(30, 900),
                pool.clone(),
            ),
            guest_portal_ekyc: KeyedRateLimiter::postgres(
                "guest_portal_ekyc",
                RateLimitConfig::new(20, 900),
                pool.clone(),
            ),
            guest_portal_ekyc_ip: RateLimiter::postgres(
                "guest_portal_ekyc_ip",
                RateLimitConfig::new(60, 900),
                pool.clone(),
            ),
            webhook: RateLimiter::postgres("webhook", RateLimitConfig::new(60, 60), pool.clone()),
            admin_read: KeyedRateLimiter::postgres(
                "admin_read",
                RateLimitConfig::new(300, 300),
                pool.clone(),
            ),
            admin_write: KeyedRateLimiter::postgres(
                "admin_write",
                RateLimitConfig::new(60, 300),
                pool.clone(),
            ),
            reauth_user: KeyedRateLimiter::postgres(
                "reauth_user",
                RateLimitConfig::new(10, 300),
                pool.clone(),
            ),
            grpc_user: KeyedRateLimiter::postgres(
                "grpc_user",
                RateLimitConfig::new(300, 60),
                pool.clone(),
            ),
            resend_verification_email: KeyedRateLimiter::postgres(
                "resend_verification_email",
                RateLimitConfig::new(3, 900),
                pool.clone(),
            ),
            channel_preview: KeyedRateLimiter::postgres(
                "channel_preview",
                RateLimitConfig::new(60, 60),
                pool.clone(),
            ),
            refresh: RateLimiter::postgres(
                "auth_refresh",
                RateLimitConfig::new(60, 300),
                pool.clone(),
            ),
            grpc_ip: RateLimiter::postgres("grpc_ip", RateLimitConfig::new(600, 60), pool.clone()),
            ws_connect_ip: RateLimiter::postgres(
                "ws_connect_ip",
                RateLimitConfig::new(120, 60),
                pool,
            ),
        }
    }
}

/// Rate limit for the staff administration routers (`/users`, `/rbac`),
/// applied with `route_layer` so every route they own, including any added
/// later, is covered without a per-handler check.
///
/// Keyed by the signed-in staff member rather than the IP: a hotel's front
/// desk shares one address, and the risk here is one session (a stolen one,
/// or a script) changing accounts and grants faster than anyone can notice.
/// Reads and writes have separate budgets, so browsing never spends what a
/// change needs. A request without a valid token passes through untouched:
/// the route's own permission check answers it with 401, and the session
/// middleware has already rejected a forged token before this runs.
pub async fn limit_staff_admin(
    Extension(limiters): Extension<RateLimiters>,
    request: Request,
    next: Next,
) -> Response {
    let Ok(user_id) = crate::core::middleware::require_auth(request.headers()).await else {
        return next.run(request).await;
    };
    let limiter = if matches!(*request.method(), Method::GET | Method::HEAD) {
        &limiters.admin_read
    } else {
        &limiters.admin_write
    };
    let (allowed, retry_after) = limiter.check_with_retry(user_id.to_string()).await;
    if !allowed {
        return ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many requests. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        )
        .into_response();
    }
    next.run(request).await
}

/// Rate limit for `POST /channel-pricing/preview`, keyed per signed-in user.
/// Bounds accidental client polling loops or scripts while leaving normal
/// booking edits and channel configuration unaffected.
pub async fn limit_channel_preview(
    Extension(limiters): Extension<RateLimiters>,
    request: Request,
    next: Next,
) -> Response {
    let Ok(user_id) = crate::core::middleware::require_auth(request.headers()).await else {
        return next.run(request).await;
    };
    let (allowed, retry_after) = limiters
        .channel_preview
        .check_with_retry(user_id.to_string())
        .await;
    if !allowed {
        return ApiError::TooManyRequestsRetryAfter(
            format!(
                "Too many requests. Please try again in {} seconds.",
                retry_after
            ),
            retry_after,
        )
        .into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    fn ip(last_octet: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(127, 0, 0, last_octet))
    }

    #[tokio::test]
    async fn rate_limiter_allows_requests_up_to_configured_limit() {
        let limiter = RateLimiter::new(RateLimitConfig::new(2, 60));

        assert_eq!(limiter.check_with_retry(ip(1)).await, (true, 0));
        assert_eq!(limiter.check_with_retry(ip(1)).await, (true, 0));

        let (allowed, retry_after) = limiter.check_with_retry(ip(1)).await;
        assert!(!allowed);
        assert!(retry_after > 0);
    }

    #[tokio::test]
    async fn rate_limiter_tracks_ips_independently() {
        let limiter = RateLimiter::new(RateLimitConfig::new(1, 60));

        assert!(limiter.check(ip(1)).await);
        assert!(!limiter.check(ip(1)).await);
        assert!(limiter.check(ip(2)).await);
    }

    #[tokio::test]
    async fn zero_limit_config_denies_without_panicking_on_first_request() {
        // Degenerate configuration guard: max_requests = 0 used to reach
        // .first().unwrap() on an empty list and panic the request task.
        let limiter = RateLimiter::new(RateLimitConfig::new(0, 60));
        let (allowed, retry_after) = limiter.check_with_retry(ip(1)).await;
        assert!(!allowed);
        assert!(retry_after >= 1);
    }

    #[tokio::test]
    async fn rate_limiter_reopens_slot_after_window_expires() {
        let limiter = RateLimiter::new(RateLimitConfig::new(1, 1));

        assert!(limiter.check(ip(1)).await);
        assert!(!limiter.check(ip(1)).await);

        tokio::time::sleep(Duration::from_millis(1_100)).await;

        assert!(limiter.check(ip(1)).await);
    }

    #[tokio::test]
    async fn keyed_rate_limiter_tracks_keys_independently() {
        let limiter = KeyedRateLimiter::new(RateLimitConfig::new(1, 60));

        assert_eq!(limiter.check_with_retry("booking-a").await, (true, 0));
        assert!(!limiter.check_with_retry("booking-a").await.0);
        assert_eq!(limiter.check_with_retry("booking-b").await, (true, 0));
    }

    #[tokio::test]
    async fn registration_limiter_allows_ten_attempts_per_window() {
        // Same rule the `register` field carries in production.
        let limiter = RateLimiter::new(RateLimitConfig::new(10, 600));

        for _ in 0..10 {
            assert_eq!(limiter.check_with_retry(ip(1)).await, (true, 0));
        }

        let (allowed, retry_after) = limiter.check_with_retry(ip(1)).await;
        assert!(!allowed);
        assert!(retry_after > 0);
    }

    fn test_limiters() -> RateLimiters {
        let pool = DbPool::connect_lazy("postgres://unused@127.0.0.1:1/unused")
            .expect("a lazy pool only parses its URL");
        RateLimiters::new(pool)
    }

    fn test_bearer(user_id: i64) -> String {
        let _ = crate::core::AuthService::init_jwt_secret(
            "rate-limiter-unit-test-secret-at-least-32-characters",
        );
        let token = crate::core::AuthService::generate_session_jwt(
            user_id,
            format!("staff{user_id}"),
            vec!["admin".to_string()],
            format!("session-{user_id}"),
        )
        .expect("a test token encodes");
        format!("Bearer {token}")
    }

    mod staff_admin {
        use super::*;
        use axum::{Router, body::Body, http::StatusCode, routing::get};
        use tower::ServiceExt;

        /// Production budgets with the admin pair swapped for small in-memory
        /// ones; the lazy pool is never connected, because nothing here
        /// reaches a Postgres-backed limiter.
        fn app(reads: u32, writes: u32) -> Router {
            let mut limiters = test_limiters();
            limiters.admin_read = KeyedRateLimiter::new(RateLimitConfig::new(reads, 300));
            limiters.admin_write = KeyedRateLimiter::new(RateLimitConfig::new(writes, 300));
            Router::new()
                .route("/users", get(|| async { "ok" }).post(|| async { "ok" }))
                .route_layer(axum::middleware::from_fn(limit_staff_admin))
                .layer(Extension(limiters))
        }

        async fn send(app: &Router, method: Method, auth: Option<&str>) -> Response {
            let mut request = Request::builder().method(method).uri("/users");
            if let Some(auth) = auth {
                request = request.header("authorization", auth);
            }
            app.clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap()
        }

        #[tokio::test]
        async fn reads_and_writes_spend_separate_budgets_per_staff_member() {
            let app = app(2, 1);
            let alice = test_bearer(910_001);
            let bob = test_bearer(910_002);

            for _ in 0..2 {
                assert_eq!(
                    send(&app, Method::GET, Some(&alice)).await.status(),
                    StatusCode::OK
                );
            }
            let refused = send(&app, Method::GET, Some(&alice)).await;
            assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
            assert!(
                refused.headers().contains_key("retry-after"),
                "a refusal must say when to come back"
            );

            // Reading did not spend the write budget.
            assert_eq!(
                send(&app, Method::POST, Some(&alice)).await.status(),
                StatusCode::OK
            );
            assert_eq!(
                send(&app, Method::POST, Some(&alice)).await.status(),
                StatusCode::TOO_MANY_REQUESTS
            );

            // Another staff member, perhaps at the same front desk, is untouched.
            assert_eq!(
                send(&app, Method::GET, Some(&bob)).await.status(),
                StatusCode::OK
            );
            assert_eq!(
                send(&app, Method::POST, Some(&bob)).await.status(),
                StatusCode::OK
            );
        }

        #[tokio::test]
        async fn a_request_without_a_token_is_left_to_the_route_to_refuse() {
            let app = app(0, 0);
            // Zero budgets would refuse anyone the layer could identify.
            assert_eq!(send(&app, Method::GET, None).await.status(), StatusCode::OK);
            assert_eq!(
                send(&app, Method::POST, None).await.status(),
                StatusCode::OK
            );
        }
    }

    mod channel_preview {
        use super::*;
        use axum::{Router, body::Body, http::StatusCode, routing::post};
        use tower::ServiceExt;

        fn app(limit: u32) -> Router {
            let mut limiters = test_limiters();
            limiters.channel_preview = KeyedRateLimiter::new(RateLimitConfig::new(limit, 60));
            Router::new()
                .route("/channel-pricing/preview", post(|| async { "ok" }))
                .route_layer(axum::middleware::from_fn(limit_channel_preview))
                .layer(Extension(limiters))
        }

        async fn send(app: &Router, auth: Option<&str>) -> Response {
            let mut request = Request::builder()
                .method(Method::POST)
                .uri("/channel-pricing/preview");
            if let Some(auth) = auth {
                request = request.header("authorization", auth);
            }
            app.clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap()
        }

        #[tokio::test]
        async fn enforces_budget_per_user_and_returns_retry_after() {
            let app = app(2);
            let alice = test_bearer(920_001);
            let bob = test_bearer(920_002);

            for _ in 0..2 {
                assert_eq!(send(&app, Some(&alice)).await.status(), StatusCode::OK);
            }
            let refused = send(&app, Some(&alice)).await;
            assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
            assert!(
                refused.headers().contains_key("retry-after"),
                "a refusal must say when to come back"
            );

            // A second user keeps an independent preview budget.
            assert_eq!(send(&app, Some(&bob)).await.status(), StatusCode::OK);
        }

        #[tokio::test]
        async fn passes_unauthenticated_requests_to_route_auth() {
            let app = app(0);
            assert_eq!(send(&app, None).await.status(), StatusCode::OK);
        }
    }

    mod refresh_limiter {
        use super::*;

        #[tokio::test]
        async fn refresh_budget_is_independent_from_sensitive_and_higher() {
            let mut limiters = test_limiters();
            limiters.refresh = RateLimiter::new(RateLimitConfig::new(3, 300));
            limiters.sensitive = RateLimiter::new(RateLimitConfig::new(1, 300));
            let ip: std::net::IpAddr = "127.0.0.1".parse().unwrap();

            assert!(limiters.sensitive.check_with_retry(ip).await.0);
            assert!(!limiters.sensitive.check_with_retry(ip).await.0);

            // Exhausting `sensitive` must not consume the dedicated `refresh` budget.
            for _ in 0..3 {
                assert!(limiters.refresh.check_with_retry(ip).await.0);
            }
            let (allowed, retry_after) = limiters.refresh.check_with_retry(ip).await;
            assert!(!allowed);
            assert!(retry_after > 0);
        }
    }
}
