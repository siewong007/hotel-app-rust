//! Small TTL cache for `system_settings` reads used in request hot paths.
//!
//! Settings are hotel-facing runtime values, so they live in the database. This
//! cache keeps repeated reads like login limits and tax rates from issuing SQL
//! on every request while still allowing admin changes to take effect quickly.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use rust_decimal::Decimal;
use sha2::{Digest, Sha256};

use super::{config, db::DbPool};

static CACHE: LazyLock<SettingsCache> = LazyLock::new(SettingsCache::new);
static PUBLIC_SETTINGS_CACHE: LazyLock<Mutex<Option<CachedPublicSettings>>> =
    LazyLock::new(|| Mutex::new(None));

struct CachedPublicSettings {
    loaded_at: Instant,
    json: Bytes,
    etag: String,
}

struct CachedSetting {
    loaded_at: Instant,
    value: Option<String>,
}

struct SettingsCache {
    entries: Mutex<HashMap<String, CachedSetting>>,
    ttl: Duration,
    epoch: AtomicU64,
}

impl SettingsCache {
    fn new() -> Self {
        let ttl_secs = config::try_get()
            .map(|config| config.settings_cache_ttl_secs)
            .unwrap_or(30);

        Self {
            entries: Mutex::new(HashMap::new()),
            ttl: Duration::from_secs(ttl_secs),
            epoch: AtomicU64::new(0),
        }
    }

    fn current_epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    fn get(&self, key: &str) -> Option<Option<String>> {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.get(key)?;
        if entry.loaded_at.elapsed() < self.ttl {
            Some(entry.value.clone())
        } else {
            None
        }
    }

    fn store(&self, expected_epoch: u64, key: &str, value: Option<String>) {
        if self.epoch.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if self.epoch.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        map.insert(
            key.to_string(),
            CachedSetting {
                loaded_at: Instant::now(),
                value,
            },
        );
    }
}

/// Raw stored value, `None` when the row is absent or NULL.
pub async fn get_optional_string(pool: &DbPool, key: &str) -> Option<String> {
    if let Some(cached) = CACHE.get(key) {
        return cached;
    }
    let epoch = CACHE.current_epoch();

    match sqlx::query_scalar::<_, Option<String>>(
        "SELECT value FROM system_settings WHERE key = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    {
        Ok(opt) => {
            let value = opt.flatten();
            CACHE.store(epoch, key, value.clone());
            value
        }
        Err(e) => {
            log::warn!("Failed to load system_settings key '{key}': {e}");
            None
        }
    }
}

pub async fn get_string(pool: &DbPool, key: &str, default: &str) -> String {
    get_optional_string(pool, key)
        .await
        .and_then(|value| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        })
        .unwrap_or_else(|| default.to_string())
}

/// Name an external authenticator shows for this hotel — the override stored
/// under `key` when an administrator set one, otherwise the hotel's own name.
///
/// Both call sites used to default to the product label "Hotel Management
/// System", which is what every staff member's authenticator app ended up
/// displaying. `hotel_name` is the name the hotel already maintains (it brands
/// outbound email the same way), so following it keeps the two in step with no
/// second field to remember.
pub async fn get_hotel_display_name(pool: &DbPool, key: &str) -> String {
    let hotel_name = get_string(pool, "hotel_name", "Hotel").await;
    get_string(pool, key, &hotel_name).await
}

pub async fn get_i32(pool: &DbPool, key: &str, default: i32) -> i32 {
    get_optional_string(pool, key)
        .await
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(default)
}

pub async fn get_decimal(pool: &DbPool, key: &str, default: Decimal) -> Decimal {
    get_optional_string(pool, key)
        .await
        .and_then(|value| value.parse::<Decimal>().ok())
        .unwrap_or(default)
}

pub async fn get_positive_i32(pool: &DbPool, key: &str, default: i32) -> i32 {
    let value = get_i32(pool, key, default).await;
    if value > 0 { value } else { default }
}

pub async fn get_positive_decimal(pool: &DbPool, key: &str, default: Decimal) -> Decimal {
    let value = get_decimal(pool, key, default).await;
    if value > Decimal::ZERO {
        value
    } else {
        default
    }
}

pub async fn get_non_negative_decimal(pool: &DbPool, key: &str, default: Decimal) -> Decimal {
    let value = get_decimal(pool, key, default).await;
    if value >= Decimal::ZERO {
        value
    } else {
        default
    }
}

/// Drop a cached key locally and on every replica, via NOTIFY.
pub async fn invalidate_key(pool: &DbPool, key: &str) {
    clear_key(key);
    crate::core::cache_bus::publish(pool, &format!("settings:{key}")).await;
}

/// Local-process clear. Mutation handlers call [`invalidate_key`] so every
/// replica converges; the cache-bus listener calls this on remote
/// notifications, and tests use it to reset fixtures locally.
pub fn clear_key(key: &str) {
    let mut map = CACHE.entries.lock().unwrap_or_else(|e| e.into_inner());
    CACHE.epoch.fetch_add(1, Ordering::AcqRel);
    map.remove(key);
    drop(map);
    clear_public_settings_cache();
}

/// Drop every cached key locally and on every replica, via NOTIFY. Bulk
/// writers (data-transfer restore) use this when the touched key set is
/// unknowable.
pub async fn invalidate_all(pool: &DbPool) {
    clear_all();
    crate::core::cache_bus::publish(pool, "settings:*").await;
}

/// Local-process clear of the whole cache. Callers broadcast via
/// [`invalidate_all`]; the listener calls this on a `settings:*` payload.
pub fn clear_all() {
    let mut map = CACHE.entries.lock().unwrap_or_else(|e| e.into_inner());
    CACHE.epoch.fetch_add(1, Ordering::AcqRel);
    map.clear();
    drop(map);
    clear_public_settings_cache();
}

pub fn get_public_settings_cached() -> Option<(Bytes, String)> {
    let guard = PUBLIC_SETTINGS_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let entry = guard.as_ref()?;
    if entry.loaded_at.elapsed() < CACHE.ttl {
        Some((entry.json.clone(), entry.etag.clone()))
    } else {
        None
    }
}

pub fn store_public_settings_cached(json: Bytes) -> String {
    let etag = compute_public_settings_etag(&json);
    let mut guard = PUBLIC_SETTINGS_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *guard = Some(CachedPublicSettings {
        loaded_at: Instant::now(),
        json,
        etag: etag.clone(),
    });
    etag
}

pub fn clear_public_settings_cache() {
    *PUBLIC_SETTINGS_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
}

fn compute_public_settings_etag(json: &[u8]) -> String {
    let digest = Sha256::digest(json);
    let prefix = hex::encode(&digest[..8]);
    format!("W/\"{prefix}\"")
}

/// Returns `true` when an `If-None-Match` header value matches `current_etag`.
/// Accepts wildcard `*`, comma-separated ETag lists, and weak (`W/"..."`) vs
/// strong (`"..."`) equivalence per RFC 9110 §13.1.2.
pub fn etag_matches_if_none_match(header_value: &str, current_etag: &str) -> bool {
    let current_opaque = current_etag.strip_prefix("W/").unwrap_or(current_etag);
    header_value.split(',').any(|candidate| {
        let trimmed = candidate.trim();
        if trimmed == "*" {
            return true;
        }
        let candidate_opaque = trimmed.strip_prefix("W/").unwrap_or(trimmed);
        candidate_opaque == current_opaque
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etag_matching_handles_weak_strong_lists_and_wildcard() {
        let etag = compute_public_settings_etag(b"{\"ok\":true}");
        assert!(etag.starts_with("W/\""));
        assert!(etag_matches_if_none_match(&etag, &etag));
        let strong = etag.strip_prefix("W/").unwrap_or(&etag);
        assert!(etag_matches_if_none_match(strong, &etag));
        assert!(etag_matches_if_none_match("*", &etag));
        let list = format!("W/\"deadbeef\", {etag}, \"other\"");
        assert!(etag_matches_if_none_match(&list, &etag));
        assert!(!etag_matches_if_none_match("W/\"deadbeef\"", &etag));
    }
}
