//! Small TTL cache for `code_items` lookups (`code_setup`).
//!
//! Mirrors `core::settings_cache`, converging across replicas over `hotel_cache`
//! `LISTEN`/`NOTIFY` with `"codes:<GROUP_CODE>"` and `"codes:*"`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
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
    items: Arc<[CodeItem]>,
}

struct CodeSetupCache {
    entries: Mutex<HashMap<String, CachedGroup>>,
    ttl: Duration,
    epoch: AtomicU64,
}

impl CodeSetupCache {
    fn new() -> Self {
        let ttl_secs = config::try_get()
            .map(|cfg| cfg.settings_cache_ttl_secs)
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

    fn get(&self, group_code: &str) -> Option<Arc<[CodeItem]>> {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.get(group_code)?;
        if entry.loaded_at.elapsed() < self.ttl {
            Some(Arc::clone(&entry.items))
        } else {
            None
        }
    }

    fn store(&self, expected_epoch: u64, group_code: &str, items: Arc<[CodeItem]>) {
        if self.epoch.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if self.epoch.load(Ordering::Acquire) != expected_epoch {
            return;
        }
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

async fn load_active_items(pool: &DbPool, group_code: &str) -> Result<Arc<[CodeItem]>, ApiError> {
    if let Some(cached) = CACHE.get(group_code) {
        return Ok(cached);
    }
    let epoch = CACHE.current_epoch();
    let items: Arc<[CodeItem]> =
        Arc::from(CodeSetupRepository::list_active_unwindowed_for_cache(pool, group_code).await?);
    CACHE.store(epoch, group_code, Arc::clone(&items));
    Ok(items)
}

/// Active, currently effective items in `group_code` ordered by `(sort_order, code)`.
pub async fn get_active_codes(pool: &DbPool, group_code: &str) -> Result<Vec<CodeItem>, ApiError> {
    let items = load_active_items(pool, group_code).await?;
    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    Ok(items
        .iter()
        .filter(|item| item.is_active && is_effective_on(item, today))
        .cloned()
        .collect())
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
    let mut map = CACHE.entries.lock().unwrap_or_else(|e| e.into_inner());
    CACHE.epoch.fetch_add(1, Ordering::AcqRel);
    map.remove(group_code);
    drop(map);
    crate::core::settings_cache::clear_public_settings_cache();
}

pub fn clear_all() {
    let mut map = CACHE.entries.lock().unwrap_or_else(|e| e.into_inner());
    CACHE.epoch.fetch_add(1, Ordering::AcqRel);
    map.clear();
    drop(map);
    crate::core::settings_cache::clear_public_settings_cache();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_group_shares_arc_slice_without_cloning_items() {
        let cache = CodeSetupCache::new();
        let items: Arc<[CodeItem]> = Arc::from(Vec::<CodeItem>::new());
        let epoch = cache.current_epoch();
        cache.store(epoch, "RATE_CODE", Arc::clone(&items));
        let first = cache.get("RATE_CODE").expect("first hit");
        let second = cache.get("RATE_CODE").expect("second hit");
        assert!(Arc::ptr_eq(&first, &second));
    }
}
