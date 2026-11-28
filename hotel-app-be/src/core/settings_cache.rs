//! Small TTL cache for `system_settings` reads used in request hot paths.
//!
//! Settings are hotel-facing runtime values, so they live in the database. This
//! cache keeps repeated reads like login limits and tax rates from issuing SQL
//! on every request while still allowing admin changes to take effect quickly.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use rust_decimal::Decimal;

use super::{config, db::DbPool};

static CACHE: LazyLock<SettingsCache> = LazyLock::new(SettingsCache::new);

struct CachedSetting {
    loaded_at: Instant,
    value: Option<String>,
}

struct SettingsCache {
    entries: Mutex<HashMap<String, CachedSetting>>,
    ttl: Duration,
}

impl SettingsCache {
    fn new() -> Self {
        let ttl_secs = config::try_get()
            .map(|config| config.settings_cache_ttl_secs)
            .unwrap_or(30);

        Self {
            entries: Mutex::new(HashMap::new()),
            ttl: Duration::from_secs(ttl_secs),
        }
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

    fn store(&self, key: &str, value: Option<String>) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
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

    match sqlx::query_scalar::<_, Option<String>>(
        "SELECT value FROM system_settings WHERE key = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    {
        Ok(opt) => {
            let value = opt.flatten();
            CACHE.store(key, value.clone());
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

/// Drop a cached key locally and on every replica, via NOTIFY.
pub async fn invalidate_key(pool: &DbPool, key: &str) {
    clear_key(key);
    crate::core::cache_bus::publish(pool, &format!("settings:{key}")).await;
}

/// Local-process clear. Mutation handlers call [`invalidate_key`] so every
/// replica converges; the cache-bus listener calls this on remote
/// notifications, and tests use it to reset fixtures locally.
pub fn clear_key(key: &str) {
    CACHE
        .entries
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(key);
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
    CACHE
        .entries
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}
