#![deny(unsafe_code)]

//! Hotel Management Backend API
//!
//! A comprehensive hotel management system built with Axum.

// The binary links the `hotel_app_be` library rather than re-declaring every
// module. Re-declaring them compiled the whole crate a second time.
//
// Measured 2026-09-19, A/B on the same leaf-file edit, median of 3 runs each:
// `cargo check --all-features` 8.75s -> 5.98s; incremental build+link after
// touching this file 22.8s -> 12.9s. (An earlier draft of this comment claimed
// "9.5s vs 4.0s" -- that compared against `--lib` alone and overstated the win,
// because the thin bin is still checked and linked against the lib's metadata.)
//
// Trade-off: `dead_code` no longer fires on a duplicated bin copy, because every
// lib module is `pub` and so externally reachable by construction. Taken after
// confirming plain clippy reported zero dead-code findings at the time. A
// qualified grep across `tests/` is now the only guard before deleting a
// suspected-dead item. See lessons.md theme 2.
use hotel_app_be::core::{self, AppConfig, AuthService, config, create_pool};
use hotel_app_be::routes::create_router;
use hotel_app_be::{modules, services};
use std::io::Write;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::path::PathBuf;

/// Check if we're running in desktop mode
/// Resolve the directory log files should be written to.
///
/// Order: `HOTEL_LOG_DIR` env override → desktop data dir (`HotelApp/logs/`) →
/// fallback `./logs/`. The desktop UI's `get_logs` Tauri command reads from
/// `<data_local>/HotelApp/logs/`, so writing there makes logs visible in-app.
fn resolve_log_dir(config: &AppConfig) -> PathBuf {
    if let Some(dir) = &config.hotel_log_dir {
        return dir.clone();
    }
    if config.desktop_mode
        && let Some(base) = dirs::data_local_dir()
    {
        return base.join("HotelApp").join("logs");
    }
    PathBuf::from("logs")
}

/// Initialize logging: stderr + a per-day rolling file under the log dir.
///
/// Falls back to stderr-only if the log dir / file can't be created so a
/// permission issue never prevents the process from starting.
fn init_logging(config: &AppConfig) {
    use simplelog::{
        ColorChoice, CombinedLogger, ConfigBuilder, LevelFilter, TermLogger, TerminalMode,
        WriteLogger,
    };

    let level = config.rust_log.as_level_filter();

    let logger_config = ConfigBuilder::new()
        .set_time_format_rfc3339()
        .set_target_level(LevelFilter::Error)
        .build();

    let term_logger: Box<dyn simplelog::SharedLogger> = TermLogger::new(
        level,
        logger_config.clone(),
        TerminalMode::Stderr,
        ColorChoice::Auto,
    );

    let log_dir = resolve_log_dir(config);
    let mut loggers: Vec<Box<dyn simplelog::SharedLogger>> = vec![term_logger];

    if let Err(e) = std::fs::create_dir_all(&log_dir) {
        eprintln!(
            "warning: could not create log dir {}: {} — logging stderr only",
            log_dir.display(),
            e
        );
    } else {
        // Fixed filename: the old code stamped the BOOT date into the name,
        // so a long-lived container appended to one ever-growing file whose
        // name lied about its age. Rotation belongs to the host logrotate
        // unit (/etc/logrotate.d/saliminn uses copytruncate on
        // /opt/saliminn/logs/*.log), which matches this name and keeps size
        // bounded regardless of container lifetime. On machines without that
        // unit (dev laptops), delete old files manually.
        let file_path = log_dir.join("backend.log");
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file_path)
        {
            Ok(file) => loggers.push(WriteLogger::new(level, logger_config, file)),
            Err(e) => eprintln!(
                "warning: could not open log file {}: {} — logging stderr only",
                file_path.display(),
                e
            ),
        }
    }

    if CombinedLogger::init(loggers).is_err() {
        // Logger already set (e.g. test harness). Not fatal.
        eprintln!("warning: logger already initialized");
    }

    log::info!("Logging initialized — file sink: {}", log_dir.display());
}

/// Find an available port, starting from the preferred port
fn find_available_port(preferred: u16) -> u16 {
    // Try the preferred port first
    if StdTcpListener::bind(format!("127.0.0.1:{}", preferred)).is_ok() {
        return preferred;
    }

    // Try ports in range
    for port in preferred.saturating_add(1)..=preferred.saturating_add(100) {
        if StdTcpListener::bind(format!("127.0.0.1:{}", port)).is_ok() {
            return port;
        }
    }

    // Fallback: let the OS choose
    StdTcpListener::bind("127.0.0.1:0")
        .map(|l| l.local_addr().map(|a| a.port()).unwrap_or(preferred))
        .unwrap_or(preferred)
}

#[tokio::main]
async fn main() {
    // Load environment variables from .env file
    dotenvy::dotenv().ok();

    let config = match config::init_from_env() {
        Ok(config) => config,
        Err(e) => {
            eprintln!("FATAL: Invalid configuration: {}", e);
            std::process::exit(1);
        }
    };

    let desktop_mode = config.desktop_mode;

    // Print immediately to stdout and stderr
    println!("=== Hotel Management Backend Starting ===");
    if desktop_mode {
        println!("Running in DESKTOP MODE");
    }
    eprintln!("=== Hotel Management Backend Starting ===");
    std::io::stdout().flush().ok();
    std::io::stderr().flush().ok();

    // Initialize logging — writes to stderr (captured by Tauri sidecar runner)
    // AND to a per-day file under the resolved log dir, so warn/error events
    // from swallowed Result paths (e.g. ensure_invoice_for_booking) survive
    // a process exit.
    init_logging(config);
    hotel_app_be::modules::system::service::mark_process_started();

    log::info!("Starting Hotel Management API server...");
    if desktop_mode {
        log::info!("Desktop mode enabled");
    }

    if let Err(e) = AuthService::init_jwt_secret(&config.jwt_secret) {
        log::error!("✗ Invalid JWT configuration: {}", e);
        eprintln!("FATAL: Invalid JWT configuration: {}", e);
        std::process::exit(1);
    }

    // Initialize database pool
    // Leader-locked schedulers multiplex onto 1 non-pooled connection and the
    // cache-bus LISTENER uses 1 non-pooled connection. Keep at least 4 pooled
    // connections so concurrent requests and schedulers never starve.
    if config.database.max_connections < 4 {
        log::error!(
            "✗ DATABASE_MAX_CONNECTIONS={} is too small to serve concurrent requests reliably",
            config.database.max_connections
        );
        eprintln!(
            "FATAL: DATABASE_MAX_CONNECTIONS={} cannot serve requests reliably — set at least 4",
            config.database.max_connections
        );
        std::process::exit(1);
    }

    let pool = match create_pool(&config.database).await {
        Ok(pool) => {
            log::info!("✓ Database connection established");
            pool
        }
        Err(e) => {
            log::error!("✗ Failed to create database pool: {}", e);
            log::error!("DATABASE_URL configured: true");
            eprintln!("FATAL: Database connection failed: {}", e);
            std::process::exit(1);
        }
    };

    // The current baseline stores customer-ledger timestamps as timestamptz.
    // Older schemas can degrade these reads silently, so refuse to start and
    // require a fresh rebuild. A missing column is left to the install flow.
    match sqlx::query_scalar::<_, String>(
        "SELECT data_type FROM information_schema.columns \
         WHERE table_schema = 'public' AND table_name = 'customer_ledgers' \
           AND column_name = 'payment_date'",
    )
    .fetch_optional(&pool)
    .await
    {
        Ok(Some(t)) if t != "timestamp with time zone" => {
            log::error!(
                "✗ customer_ledgers.payment_date is '{}': this database uses a legacy schema; export required data and rebuild from the current baseline and seed",
                t
            );
            eprintln!("FATAL: legacy database schema; a fresh rebuild is required");
            std::process::exit(1);
        }
        Ok(_) => {}
        Err(e) => log::warn!("Ledger schema-generation probe failed: {}", e),
    }

    // Permission resolution now UNIONs team-conferred roles, so `team_roles`
    // and `team_members` are read on EVERY authorization check. Against a
    // database that has `users` but not those tables, the join fails and every
    // permission check in the application returns an error — an app-wide
    // authorization outage, not a degraded feature. Refuse to start and
    // require a fresh rebuild. `users` absent means the schema is not installed
    // at all, which the normal install flow handles.
    match sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM information_schema.tables \
         WHERE table_schema = 'public' AND table_name IN ('users', 'team_roles', 'team_members')",
    )
    .fetch_one(&pool)
    .await
    {
        Ok(count) if (1..3).contains(&count) => {
            log::error!(
                "✗ this database has the users table but not team_roles/team_members: export required data and rebuild from the current baseline and seed"
            );
            eprintln!("FATAL: legacy database schema; a fresh rebuild is required");
            std::process::exit(1);
        }
        Ok(_) => {}
        Err(e) => log::warn!("Teams schema-generation probe failed: {}", e),
    }

    // The patch catalog is applied by deploy.sh, `make db-patch`, and the
    // desktop launcher — never here — so refuse to serve a database missing a
    // revision this build was compiled against (see core::schema_catalog). A
    // newer database is fine: rollbacks run older builds against it. A probe
    // error only warns, like the checks above; an unparsable compiled-in
    // manifest is a broken build.
    match core::schema_catalog::check(&pool).await {
        Ok(core::schema_catalog::CatalogCheck::Current {
            head,
            newer_recorded,
        }) => {
            match head {
                Some((generation, version)) => log::info!(
                    "✓ Schema catalog current through revision {}.{}",
                    generation,
                    version
                ),
                None => log::info!("✓ Schema catalog is empty; nothing to verify"),
            }
            if newer_recorded > 0 {
                log::info!(
                    "Database records {} schema revision(s) newer than this build (expected after a rollback)",
                    newer_recorded
                );
            }
        }
        Ok(core::schema_catalog::CatalogCheck::Behind(gaps)) => {
            let summary = gaps
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            // A missing revision is fixed by running the catalog; a checksum
            // mismatch is not — the executors refuse it too — because the
            // database was patched from a different catalog lineage.
            let remedy = if gaps.iter().any(|gap| {
                matches!(
                    gap,
                    core::schema_catalog::RevisionGap::ChecksumMismatch { .. }
                )
            }) {
                "the database was patched from a different catalog; follow the lineage reset in docs/guides/deployment.md"
            } else {
                "apply the patch catalog (make db-patch) and restart"
            };
            log::error!(
                "✗ database schema does not satisfy this build's patch catalog: {}. Remedy: {}. deploy.sh and the desktop launcher apply the catalog before starting the backend, so a desktop hitting this was bundled with a stale database mirror",
                summary,
                remedy
            );
            eprintln!("FATAL: database schema does not match this build ({summary}); {remedy}");
            std::process::exit(1);
        }
        Err(e @ core::schema_catalog::CheckError::Manifest(_)) => {
            log::error!("✗ {}", e);
            eprintln!("FATAL: {e}");
            std::process::exit(1);
        }
        Err(e @ core::schema_catalog::CheckError::Probe(_)) => {
            log::warn!("Schema catalog probe failed: {}", e)
        }
    }

    // One-shot backfill: ensure every booking has an invoice row.
    match services::invoice_numbers::backfill_missing_booking_invoices(&pool).await {
        Ok(0) => {}
        Ok(n) => log::info!("✓ Backfilled invoice numbers for {} booking(s)", n),
        Err(e) => log::warn!("Invoice backfill failed: {}", e),
    }

    // One-shot backfill: ensure every customer ledger has a due_date.
    match services::invoice_numbers::backfill_missing_ledger_due_dates(&pool).await {
        Ok(0) => {}
        Ok(n) => log::info!("✓ Backfilled due_date for {} ledger(s)", n),
        Err(e) => log::warn!("Ledger due_date backfill failed: {}", e),
    }

    // Background schedulers run under Postgres advisory locks so exactly one
    // replica drives each loop; session death releases the lock and the next
    // replica takes over. Single-instance deployments get the same behavior
    // (the one process always wins its locks).

    // Start the background night-audit scheduler. Inert unless the
    // `night_audit_auto_enabled` setting is turned on; runs for the process
    // lifetime and never blocks startup. Multiplexed over ONE dedicated
    // non-pooled advisory-lock connection so request pool capacity stays intact.
    let mut leader_tasks = vec![
        core::leader::LeaderTask::new(
            "night_audit",
            core::leader::LOCK_NIGHT_AUDIT,
            |p| async move { modules::night_audit::scheduler::run(p).await },
        ),
        core::leader::LeaderTask::new("receipts", core::leader::LOCK_RECEIPTS, |p| async move {
            modules::payments::receipt_scheduler::run(p).await
        }),
        // Releases stale unpaid ONLINE holds after `unpaid_hold_release_hours`
        // (ships at 24; 0 switches it off). Front-desk holds are never touched.
        // The same loop holds rooms for today's arrivals once a day at
        // `new_reservation_visible_time` (`rooms::arrival_holds`).
        core::leader::LeaderTask::new(
            "unpaid_hold",
            core::leader::LOCK_UNPAID_HOLD,
            |p| async move { modules::bookings::unpaid_hold_scheduler::run(p).await },
        ),
        // Start the communications scheduler: due-campaign fan-out into the
        // outbox and the daily birthday-voucher job (opt-in via settings).
        core::leader::LeaderTask::new(
            "comms_scheduler",
            core::leader::LOCK_COMMS_SCHED,
            |p| async move { modules::communications::scheduler::run(p).await },
        ),
        // Evaluate scheduled festive theme windows every 60 seconds and hot-swap
        // when a holiday window opens or closes.
        core::leader::LeaderTask::new(
            "seasonal_theme",
            core::leader::LOCK_SEASONAL_THEME,
            |p| async move {
                const EVAL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);
                loop {
                    let started = std::time::Instant::now();
                    let outcome =
                        modules::settings::seasonal_scheduler::evaluate_seasonal_schedules(&p)
                            .await
                            .map(|changed| serde_json::json!({ "changed": changed }));
                    core::job_runs::record_outcome(
                        &p,
                        "seasonal_theme",
                        &outcome,
                        started.elapsed(),
                    )
                    .await;
                    if let Err(err) = outcome {
                        log::warn!("seasonal theme scheduler tick failed: {err}");
                    }
                    tokio::time::sleep(EVAL_INTERVAL).await;
                }
            },
        ),
        // Housekeeping loop:
        // * prune stale rate-limit buckets every 10 minutes
        // * hourly session retention + expired auth challenges + idempotency keys + staged upload cleanup
        core::leader::LeaderTask::new(
            "maintenance",
            core::leader::LOCK_MAINTENANCE,
            |p| async move {
                const PRUNE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(600);
                let mut last_hourly_sweep: Option<std::time::Instant> = None;
                loop {
                    let started = std::time::Instant::now();
                    let mut errors: Vec<String> = Vec::new();
                    let mut rate_buckets_pruned: u64 = 0;
                    match sqlx::query(
                        "DELETE FROM rate_limit_buckets WHERE window_start < CURRENT_TIMESTAMP - interval '2 hours'",
                    )
                    .execute(&p)
                    .await
                    {
                        Ok(res) => rate_buckets_pruned = res.rows_affected(),
                        Err(e) => {
                            log::warn!("rate-limit bucket prune failed: {e}");
                            errors.push(format!("rate_limit_buckets: {e}"));
                        }
                    }
                    let mut ran_hourly_sweep = false;
                    if last_hourly_sweep.is_none_or(|at| {
                        at.elapsed() >= modules::auth::session_retention::PURGE_INTERVAL
                    }) {
                        ran_hourly_sweep = true;
                        modules::auth::session_retention::run_once(&p).await;
                        for (label, stmt) in [
                            ("passkey challenges", "SELECT cleanup_expired_challenges()"),
                            (
                                "two-factor challenges",
                                "DELETE FROM two_factor_challenges WHERE expires_at < CURRENT_TIMESTAMP",
                            ),
                            (
                                "ekyc idempotency keys",
                                "DELETE FROM ekyc_idempotency_keys WHERE created_at < CURRENT_TIMESTAMP - interval '30 days'",
                            ),
                            (
                                "support action idempotency keys",
                                "DELETE FROM support_action_idempotency_keys WHERE created_at < CURRENT_TIMESTAMP - interval '30 days'",
                            ),
                            (
                                "support guest request idempotency keys",
                                "DELETE FROM support_guest_request_idempotency_keys WHERE created_at < CURRENT_TIMESTAMP - interval '30 days'",
                            ),
                            (
                                "grpc idempotency keys",
                                "DELETE FROM grpc_idempotency_keys WHERE expires_at < CURRENT_TIMESTAMP",
                            ),
                        ] {
                            if let Err(e) = sqlx::query(stmt).execute(&p).await {
                                log::warn!("hourly cleanup ({label}) failed: {e}");
                                errors.push(format!("{label}: {e}"));
                            }
                        }
                        modules::data_transfer::jobs::sweep_staged_uploads(
                            &modules::data_transfer::jobs::staged_upload_dir(),
                        );
                        last_hourly_sweep = Some(std::time::Instant::now());
                    }
                    let err_summary = (!errors.is_empty()).then(|| errors.join("; "));
                    core::job_runs::record(
                        &p,
                        "maintenance",
                        Some(serde_json::json!({
                            "rate_buckets_pruned": rate_buckets_pruned,
                            "ran_hourly_sweep": ran_hourly_sweep,
                        })),
                        err_summary,
                        started.elapsed(),
                    )
                    .await;
                    tokio::time::sleep(PRUNE_INTERVAL).await;
                }
            },
        ),
        // Daily PDPA retention sweep (default OFF unless retention_* settings are > 0).
        core::leader::LeaderTask::new(
            "pdpa_data_retention",
            core::leader::LOCK_DATA_RETENTION,
            |p| async move { modules::system::retention::run(p).await },
        ),
    ];
    if modules::communications::transport::SmtpConfig::from_env().is_some() {
        // Start the durable email delivery worker only when SMTP_* env vars
        // are configured so idle installations do not poll the worker advisory lock.
        leader_tasks.push(core::leader::LeaderTask::new(
            "comms_worker",
            core::leader::LOCK_COMMS_WORKER,
            |p| async move { modules::communications::worker::run(p).await },
        ));
    }
    core::leader::spawn_exclusive_multiplexed(
        config.database.url.clone(),
        pool.clone(),
        leader_tasks,
    );

    // Drop staged backup uploads abandoned for >24h — crashed uploads and
    // files whose owner never ran the import. Finished jobs already delete
    // their own file; this only collects the leftovers.
    modules::data_transfer::jobs::sweep_staged_uploads(
        &modules::data_transfer::jobs::staged_upload_dir(),
    );

    // Create router with all routes and middleware — this also constructs the
    // DataChangeHub, which registers the fan-out sender the cache-bus
    // listener rebroadcasts remote events through.
    let app = create_router(pool.clone());

    // LISTEN for cross-replica cache invalidation and data-change fan-out on a
    // dedicated non-pooled connection so a mutation on another replica
    // converges local caches and staff websockets immediately without pinning
    // a request pool slot.
    core::cache_bus::spawn_listener_url(config.database.url.clone());

    // Determine bind address and port
    let preferred_port: u16 = config.backend_port;

    let (bind_address, port) = if desktop_mode {
        // When launched by the desktop shell with DESKTOP_INSTANCE_NONCE, bind
        // strictly to the port the desktop parent verified — drifting to
        // another port breaks nonce-checked readiness and lets another local
        // listener masquerade on the original port.
        let port = if std::env::var_os("DESKTOP_INSTANCE_NONCE").is_some() {
            preferred_port
        } else {
            find_available_port(preferred_port)
        };
        ("127.0.0.1", port)
    } else {
        // In server mode, bind to all interfaces
        ("0.0.0.0", preferred_port)
    };

    let bind_addr = format!("{}:{}", bind_address, port);
    log::info!(
        "Hotel Management API server starting on http://{}",
        bind_addr
    );
    println!(
        "Hotel Management API server starting on http://{}",
        bind_addr
    );

    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .unwrap_or_else(|e| {
            eprintln!("Failed to bind to {}: {}", bind_addr, e);
            std::process::exit(1);
        });

    // Serve with graceful shutdown
    if let Err(err) = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    {
        log::error!("HTTP server exited with error: {err}");
        eprintln!("HTTP server exited with error: {err}");
        std::process::exit(1);
    }

    log::info!("Server shutdown complete");
    println!("Server shutdown complete");
}

async fn shutdown_signal() {
    use tokio::signal;

    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            log::info!("Received Ctrl+C signal, shutting down gracefully...");
            println!("Received Ctrl+C signal, shutting down gracefully...");
        },
        _ = terminate => {
            log::info!("Received terminate signal, shutting down gracefully...");
            println!("Received terminate signal, shutting down gracefully...");
        },
    }
}
