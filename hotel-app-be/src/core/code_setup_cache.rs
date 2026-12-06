//! Small TTL cache for `code_items` lookups (`code_setup`).
//!
//! Mirrors `core::settings_cache`, converging across replicas over `hotel_cache`
//! `LISTEN`/`NOTIFY` with `"codes:<GROUP_CODE>"` and `"codes:*"`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use chrono::NaiveDate;

use super::{
    config,
    db::{DbPool, hotel_today},
};
use crate::core::error::ApiError;
use crate::modules::code_setup::models::CodeItem;
use crate::modules::code_setup::repository::CodeSetupRepository;

static CACHE: LazyLock<CodeSetupCache> = LazyLock::new(CodeSetupCache::new);

struct CachedGroup {
    loaded_at: Instant,
    items: Vec<CodeItem>,
}

struct CodeSetupCache {
    entries: Mutex<HashMap<String, CachedGroup>>,
    ttl: Duration,
}

impl CodeSetupCache {
    fn new() -> Self {
        let ttl_secs = config::try_get()
            .map(|cfg| cfg.settings_cache_ttl_secs)
            .unwrap_or(30);
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl: Duration::from_secs(ttl_secs),
        }
    }

    fn get(&self, group_code: &str) -> Option<Vec<CodeItem>> {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.get(group_code)?;
        if entry.loaded_at.elapsed() < self.ttl {
            Some(entry.items.clone())
        } else {
            None
        }
    }

    fn store(&self, group_code: &str, items: Vec<CodeItem>) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(
            group_code.to_string(),
            CachedGroup {
                loaded_at: Instant::now(),
                items,
            },
        );
    }
}

fn is_effective_on(item: &CodeItem, as_of: NaiveDate) -> bool {
    item.effective_from.is_none_or(|d| d <= as_of) && item.effective_to.is_none_or(|d| d >= as_of)
}

async fn load_active_items(pool: &DbPool, group_code: &str) -> Result<Vec<CodeItem>, ApiError> {
    if let Some(cached) = CACHE.get(group_code) {
        return Ok(cached);
    }
    let items = CodeSetupRepository::list_active_unwindowed_for_cache(pool, group_code).await?;
    CACHE.store(group_code, items.clone());
    Ok(items)
}

/// Active, currently effective items in `group_code` ordered by `(sort_order, code)`.
pub async fn get_active_codes(pool: &DbPool, group_code: &str) -> Result<Vec<CodeItem>, ApiError> {
    let items = load_active_items(pool, group_code).await?;
    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    Ok(items
        .into_iter()
        .filter(|item| item.is_active && is_effective_on(item, today))
        .collect())
}

/// True when `code` exists in `group_code`, is active, and is effective on `as_of`.
pub async fn is_active_code(
    pool: &DbPool,
    group_code: &str,
    code: &str,
    as_of: NaiveDate,
) -> Result<bool, ApiError> {
    let items = load_active_items(pool, group_code).await?;
    Ok(items
        .iter()
        .any(|item| item.is_active && item.code == code && is_effective_on(item, as_of)))
}

/// Drop one cached group locally and notify peers.
pub async fn invalidate_group(pool: &DbPool, group_code: &str) {
    clear_group(group_code);
    crate::core::cache_bus::publish(pool, &format!("codes:{group_code}")).await;
}

/// Drop every cached code group locally and notify peers.
pub async fn invalidate_all(pool: &DbPool) {
    clear_all();
    crate::core::cache_bus::publish(pool, "codes:*").await;
}

pub fn clear_group(group_code: &str) {
    CACHE
        .entries
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(group_code);
}

pub fn clear_all() {
    CACHE
        .entries
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}
