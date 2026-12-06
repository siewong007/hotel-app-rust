use super::config::DatabaseConfig;
use sqlx::Row;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, RwLock};
use std::time::{Duration, Instant};

pub type DbPool = sqlx::PgPool;
pub type DbRow = sqlx::postgres::PgRow;
pub type DbDatabase = sqlx::Postgres;
pub type DbTransaction<'c> = sqlx::Transaction<'c, DbDatabase>;

const TIMEZONE_CACHE_TTL: Duration = Duration::from_secs(30);
static TIMEZONE_CACHE: LazyLock<RwLock<Option<(Instant, String)>>> =
    LazyLock::new(|| RwLock::new(None));
static TIMEZONE_CHANGED_AT: LazyLock<RwLock<Option<Instant>>> = LazyLock::new(|| RwLock::new(None));
static TIMEZONE_EPOCH: AtomicU64 = AtomicU64::new(0);
static HOTEL_TODAY_CACHE: LazyLock<RwLock<Option<(u64, chrono::NaiveDate, Instant)>>> =
    LazyLock::new(|| RwLock::new(None));

/// Clear the process-local cached hotel timezone so newly opened and existing
/// pooled connections converge onto the updated `system_settings.timezone`.
/// Called on timezone setting mutations and cross-replica `cache_bus` notifications.
pub fn clear_timezone_cache() {
    TIMEZONE_EPOCH.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut guard) = HOTEL_TODAY_CACHE.write() {
        *guard = None;
    }
    if let Ok(mut guard) = TIMEZONE_CACHE.write() {
        *guard = None;
    }
    if let Ok(mut guard) = TIMEZONE_CHANGED_AT.write() {
        *guard = Some(Instant::now());
    }
}

fn compute_hotel_today_ttl(secs_until_midnight: i64, max_ttl: Duration) -> Option<Duration> {
    if secs_until_midnight <= 1 {
        return None;
    }
    let bounded = ((secs_until_midnight - 1) as u64).min(max_ttl.as_secs());
    (bounded > 0).then(|| Duration::from_secs(bounded))
}

fn read_cached_hotel_today(epoch: u64, now: Instant) -> Option<chrono::NaiveDate> {
    let guard = HOTEL_TODAY_CACHE.read().ok()?;
    let (cached_epoch, date, expires_at) = (*guard)?;
    (cached_epoch == epoch && now < expires_at).then_some(date)
}

fn store_cached_hotel_today(epoch: u64, date: chrono::NaiveDate, expires_at: Instant) {
    if TIMEZONE_EPOCH.load(Ordering::Acquire) != epoch {
        return;
    }
    if let Ok(mut guard) = HOTEL_TODAY_CACHE.write()
        && TIMEZONE_EPOCH.load(Ordering::Acquire) == epoch
    {
        *guard = Some((epoch, date, expires_at));
    }
}

fn cached_timezone() -> Option<String> {
    let guard = TIMEZONE_CACHE.read().ok()?;
    let (loaded_at, tz) = guard.as_ref()?;
    (loaded_at.elapsed() < TIMEZONE_CACHE_TTL).then(|| tz.clone())
}

fn store_cached_timezone(tz: String) {
    if let Ok(mut guard) = TIMEZONE_CACHE.write() {
        *guard = Some((Instant::now(), tz));
    }
}

/// Create the application's PostgreSQL connection pool.
pub async fn create_pool(config: &DatabaseConfig) -> Result<DbPool, sqlx::Error> {
    use sqlx::ConnectOptions;
    use sqlx::Executor;
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use std::str::FromStr;

    log::info!("Connecting to PostgreSQL database");

    let connect_opts = PgConnectOptions::from_str(&config.url)?
        .application_name("hotel-app-be")
        .statement_cache_capacity(512)
        .options([
            ("lock_timeout", "10s"),
            ("idle_in_transaction_session_timeout", "300s"),
            ("statement_timeout", "30s"),
        ])
        .log_slow_statements(
            log::LevelFilter::Warn,
            Duration::from_millis(config.slow_statement_ms),
        );

    PgPoolOptions::new()
        .max_connections(config.max_connections)
        .min_connections(config.min_connections)
        .acquire_timeout(Duration::from_secs(config.acquire_timeout_secs))
        .idle_timeout(Duration::from_secs(config.idle_timeout_secs))
        .max_lifetime(Duration::from_secs(config.max_lifetime_secs))
        .test_before_acquire(false)
        .before_acquire(|_conn, meta| {
            Box::pin(async move {
                // Recycle any pooled connection created before the latest
                // timezone mutation so stale session `TimeZone` values never leak
                // across requests after settings changes.
                let predates_change = TIMEZONE_CHANGED_AT
                    .read()
                    .ok()
                    .and_then(|guard| *guard)
                    .is_some_and(|changed_at| meta.age > changed_at.elapsed());
                Ok(!predates_change)
            })
        })
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                let tz = match cached_timezone() {
                    Some(tz) => tz,
                    None => {
                        let loaded: Option<String> = sqlx::query_scalar(
                            "SELECT value FROM system_settings WHERE key = 'timezone'",
                        )
                        .fetch_optional(&mut *conn)
                        .await?;
                        let normalized = loaded
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("UTC")
                            .to_string();
                        store_cached_timezone(normalized.clone());
                        normalized
                    }
                };
                if !tz
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '/' || c == '_' || c == '+' || c == '-')
                {
                    log::warn!("Invalid timezone value in system_settings: {}", tz);
                    conn.execute("SET timezone = 'UTC'").await?;
                } else if let Err(err) = sqlx::query("SELECT set_config('TimeZone', $1, false)")
                    .bind(&tz)
                    .execute(&mut *conn)
                    .await
                {
                    log::error!(
                        "Failed to apply PostgreSQL timezone '{}': {}; falling back to UTC",
                        tz,
                        err
                    );
                    conn.execute("SET timezone = 'UTC'").await?;
                }
                Ok(())
            })
        })
        .connect_with(connect_opts)
        .await
}

/// Today's business date as the database sees it.
///
/// Every pooled connection has its `timezone` set from `system_settings.timezone`
/// (see `create_pool`), so `CURRENT_DATE` is the hotel's business day rather than
/// the server OS's local day. Use this for any date math that ends up stored or
/// compared against `bookings`/`customer_ledgers` dates — never
/// `chrono::Local::now().date_naive()`.
///
/// Pass the pool (`&pool`) outside a transaction, or the transaction itself
/// (`&mut *tx`) inside one, so the date matches the rest of that unit of work.
pub async fn hotel_today<'e, E>(executor: E) -> Result<chrono::NaiveDate, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = DbDatabase>,
{
    let cache_eligible = cached_timezone().is_some();
    let epoch = TIMEZONE_EPOCH.load(Ordering::Acquire);
    if cache_eligible && let Some(today) = read_cached_hotel_today(epoch, Instant::now()) {
        return Ok(today);
    }

    if cache_eligible {
        let row = sqlx::query(
            "SELECT CURRENT_DATE, \
                    GREATEST( \
                        EXTRACT(EPOCH FROM (((CURRENT_DATE + 1)::timestamp AT TIME ZONE current_setting('TimeZone')) - NOW()))::bigint, \
                        0 \
                    )",
        )
        .fetch_one(executor)
        .await?;
        let today: chrono::NaiveDate = row.try_get(0)?;
        let secs_until_midnight: i64 = row.try_get(1)?;
        if let Some(ttl) = compute_hotel_today_ttl(secs_until_midnight, TIMEZONE_CACHE_TTL)
            && cached_timezone().is_some()
        {
            store_cached_hotel_today(epoch, today, Instant::now() + ttl);
        }
        Ok(today)
    } else {
        sqlx::query_scalar("SELECT CURRENT_DATE")
            .fetch_one(executor)
            .await
    }
}

/// Generate a time-ordered UUIDv7 string for application-generated identifiers.
pub fn generate_uuid() -> String {
    uuid::Uuid::now_v7().to_string()
}

pub fn decimal_to_db(d: rust_decimal::Decimal) -> rust_decimal::Decimal {
    d
}

pub fn opt_decimal_to_db(d: Option<rust_decimal::Decimal>) -> Option<rust_decimal::Decimal> {
    d
}

pub trait DbRowExt {
    fn get_decimal(&self, index: usize) -> rust_decimal::Decimal;
    fn get_opt_decimal(&self, index: usize) -> Option<rust_decimal::Decimal>;
}

impl DbRowExt for DbRow {
    fn get_decimal(&self, index: usize) -> rust_decimal::Decimal {
        self.get::<rust_decimal::Decimal, _>(index)
    }

    fn get_opt_decimal(&self, index: usize) -> Option<rust_decimal::Decimal> {
        self.get::<Option<rust_decimal::Decimal>, _>(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_uuid_returns_parseable_uuid_string() {
        assert!(uuid::Uuid::parse_str(&generate_uuid()).is_ok());
    }

    #[test]
    fn hotel_today_ttl_never_crosses_midnight_and_caps_at_max() {
        assert_eq!(compute_hotel_today_ttl(0, TIMEZONE_CACHE_TTL), None);
        assert_eq!(compute_hotel_today_ttl(1, TIMEZONE_CACHE_TTL), None);
        assert_eq!(
            compute_hotel_today_ttl(2, TIMEZONE_CACHE_TTL),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            compute_hotel_today_ttl(10, TIMEZONE_CACHE_TTL),
            Some(Duration::from_secs(9))
        );
        assert_eq!(
            compute_hotel_today_ttl(86_400, TIMEZONE_CACHE_TTL),
            Some(TIMEZONE_CACHE_TTL)
        );
    }

    #[test]
    fn clear_timezone_cache_invalidates_hotel_today_and_rejects_stale_epoch() {
        clear_timezone_cache();
        let epoch = TIMEZONE_EPOCH.load(Ordering::Acquire);
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 6).expect("valid date");
        let expires = Instant::now() + Duration::from_secs(10);

        store_cached_hotel_today(epoch, date, expires);
        assert_eq!(read_cached_hotel_today(epoch, Instant::now()), Some(date));

        clear_timezone_cache();
        let next_epoch = TIMEZONE_EPOCH.load(Ordering::Acquire);
        assert_eq!(read_cached_hotel_today(next_epoch, Instant::now()), None);
        assert_eq!(read_cached_hotel_today(epoch, Instant::now()), None);

        store_cached_hotel_today(epoch, date, Instant::now() + Duration::from_secs(10));
        assert_eq!(read_cached_hotel_today(next_epoch, Instant::now()), None);
        assert_eq!(read_cached_hotel_today(epoch, Instant::now()), None);
    }
}
