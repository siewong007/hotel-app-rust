//! Small TTL cache for effective-dated `tax_rate_schedules`.
//!
//! Converges across replicas over `hotel_cache` `LISTEN`/`NOTIFY` with `"tax_schedules"`,
//! falling back to `settings_cache` when no active schedule covers a date.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use chrono::{Duration as ChronoDuration, NaiveDate};
use rust_decimal::Decimal;

use super::{cache_bus, config, db::DbPool, settings_cache};
use crate::modules::tax_schedules::models::{TaxPreviewNight, TaxRateSchedule};
use crate::modules::tax_schedules::repository::TaxScheduleRepository;
use crate::modules::tax_schedules::validation::{
    TAX_CODE_SERVICE, TAX_CODE_TOURISM, legacy_setting_key,
};

static CACHE: LazyLock<TaxScheduleCache> = LazyLock::new(TaxScheduleCache::new);

struct CachedSchedules {
    loaded_at: Instant,
    rows: Vec<TaxRateSchedule>,
}

struct TaxScheduleCache {
    entry: Mutex<Option<CachedSchedules>>,
    ttl: Duration,
    epoch: AtomicU64,
}

impl TaxScheduleCache {
    fn new() -> Self {
        let ttl_secs = config::try_get()
            .map(|cfg| cfg.settings_cache_ttl_secs)
            .unwrap_or(30);
        Self {
            entry: Mutex::new(None),
            ttl: Duration::from_secs(ttl_secs),
            epoch: AtomicU64::new(0),
        }
    }

    fn current_epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    fn get(&self) -> Option<Vec<TaxRateSchedule>> {
        let guard = self.entry.lock().unwrap_or_else(|e| e.into_inner());
        let cached = guard.as_ref()?;
        if cached.loaded_at.elapsed() < self.ttl {
            Some(cached.rows.clone())
        } else {
            None
        }
    }

    fn store(&self, expected_epoch: u64, rows: Vec<TaxRateSchedule>) {
        if self.epoch.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        let mut guard = self.entry.lock().unwrap_or_else(|e| e.into_inner());
        if self.epoch.load(Ordering::Acquire) != expected_epoch {
            return;
        }
        *guard = Some(CachedSchedules {
            loaded_at: Instant::now(),
            rows,
        });
    }
}

pub fn resolve_rate_from_slice(
    schedules: &[TaxRateSchedule],
    tax_code: &str,
    as_of: NaiveDate,
) -> Option<Decimal> {
    schedules
        .iter()
        .find(|s| {
            s.is_active
                && s.tax_code == tax_code
                && s.effective_from <= as_of
                && s.effective_to.is_none_or(|to| as_of <= to)
        })
        .map(|s| s.rate)
}

pub fn resolve_service_tax_rate_from_slice(
    schedules: &[TaxRateSchedule],
    as_of: NaiveDate,
    fallback: Decimal,
) -> Decimal {
    resolve_rate_from_slice(schedules, TAX_CODE_SERVICE, as_of).unwrap_or(fallback)
}

pub fn resolve_tourism_tax_rate_from_slice(
    schedules: &[TaxRateSchedule],
    as_of: NaiveDate,
    fallback: Decimal,
) -> Decimal {
    resolve_rate_from_slice(schedules, TAX_CODE_TOURISM, as_of).unwrap_or(fallback)
}

pub fn nightly_tourism_tax_for_date(
    schedules: &[TaxRateSchedule],
    fallback: Decimal,
    check_in: NaiveDate,
    check_out: NaiveDate,
    total_tourism_tax: Decimal,
    target_date: NaiveDate,
) -> Decimal {
    if total_tourism_tax <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    if check_in >= check_out {
        return if target_date == check_in {
            total_tourism_tax.round_dp(2)
        } else {
            Decimal::ZERO
        };
    }
    if target_date < check_in || target_date >= check_out {
        return Decimal::ZERO;
    }
    let last_night = check_out - ChronoDuration::days(1);
    let mut remaining = total_tourism_tax;
    let mut day = check_in;
    while day < last_night {
        let night = resolve_tourism_tax_rate_from_slice(schedules, day, fallback)
            .min(remaining)
            .max(Decimal::ZERO)
            .round_dp(2);
        if day == target_date {
            return night;
        }
        remaining = (remaining - night).max(Decimal::ZERO);
        day += ChronoDuration::days(1);
    }
    if target_date == last_night {
        remaining.max(Decimal::ZERO).round_dp(2)
    } else {
        Decimal::ZERO
    }
}

pub async fn load_active_schedules(pool: &DbPool) -> Vec<TaxRateSchedule> {
    if let Some(rows) = CACHE.get() {
        return rows;
    }
    let epoch = CACHE.current_epoch();
    match TaxScheduleRepository::list_active_for_cache(pool).await {
        Ok(rows) => {
            CACHE.store(epoch, rows.clone());
            rows
        }
        Err(err) => {
            log::warn!("Failed to load active tax_rate_schedules: {err}");
            Vec::new()
        }
    }
}

fn default_fallback(tax_code: &str) -> Decimal {
    if tax_code == TAX_CODE_SERVICE {
        Decimal::new(8, 0)
    } else if tax_code == TAX_CODE_TOURISM {
        Decimal::from(10)
    } else {
        Decimal::ZERO
    }
}

pub async fn resolve_tax_rate_for_date(pool: &DbPool, tax_code: &str, as_of: NaiveDate) -> Decimal {
    let schedules = load_active_schedules(pool).await;
    if let Some(rate) = resolve_rate_from_slice(&schedules, tax_code, as_of) {
        return rate;
    }
    let fallback = default_fallback(tax_code);
    match legacy_setting_key(tax_code) {
        Some(key) => settings_cache::get_non_negative_decimal(pool, key, fallback).await,
        None => fallback,
    }
}

pub async fn resolve_service_tax_rate_for_date(pool: &DbPool, as_of: NaiveDate) -> Decimal {
    resolve_tax_rate_for_date(pool, TAX_CODE_SERVICE, as_of).await
}

pub async fn calculate_tourism_tax_for_stay(
    pool: &DbPool,
    check_in: NaiveDate,
    check_out: NaiveDate,
) -> Decimal {
    let schedules = load_active_schedules(pool).await;
    let fallback =
        settings_cache::get_non_negative_decimal(pool, "tourism_tax_rate", Decimal::from(10)).await;
    let nights = (check_out - check_in).num_days().max(1);
    let mut total = Decimal::ZERO;
    for offset in 0..nights {
        let night = check_in + ChronoDuration::days(offset);
        let rate = resolve_rate_from_slice(&schedules, TAX_CODE_TOURISM, night).unwrap_or(fallback);
        total += rate;
    }
    total.round_dp(2)
}

pub async fn preview_stay_taxes(
    pool: &DbPool,
    check_in: NaiveDate,
    check_out: NaiveDate,
) -> Vec<TaxPreviewNight> {
    let schedules = load_active_schedules(pool).await;
    let fallback_svc =
        settings_cache::get_non_negative_decimal(pool, "service_tax_rate", Decimal::new(8, 0))
            .await;
    let fallback_ttx =
        settings_cache::get_non_negative_decimal(pool, "tourism_tax_rate", Decimal::from(10)).await;
    let nights = (check_out - check_in).num_days().max(1);
    (0..nights)
        .map(|offset| {
            let date = check_in + ChronoDuration::days(offset);
            let service_tax_rate =
                resolve_rate_from_slice(&schedules, TAX_CODE_SERVICE, date).unwrap_or(fallback_svc);
            let tourism_tax = resolve_rate_from_slice(&schedules, TAX_CODE_TOURISM, date)
                .unwrap_or(fallback_ttx)
                .round_dp(2);
            TaxPreviewNight {
                date,
                service_tax_rate,
                tourism_tax,
            }
        })
        .collect()
}

pub fn clear_all() {
    let mut guard = CACHE.entry.lock().unwrap_or_else(|e| e.into_inner());
    CACHE.epoch.fetch_add(1, Ordering::AcqRel);
    *guard = None;
}

pub async fn invalidate_all(pool: &DbPool) {
    clear_all();
    cache_bus::publish(pool, "tax_schedules").await;
}
