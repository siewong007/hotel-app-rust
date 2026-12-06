//! Hotel Desktop Application Library
//!
//! This module provides the core functionality for the Hotel Management System
//! desktop application built with Tauri.

pub mod commands;
pub mod logging;
pub mod postgres;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager};

static INSTANCE_LOCK: OnceLock<std::fs::File> = OnceLock::new();

fn acquire_instance_lock() {
    let data_dir = get_data_directory();
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        log::error!(
            "Failed to prepare instance lock directory {:?}: {}",
            data_dir,
            e
        );
        std::process::exit(1);
    }
    let lock_path = data_dir.join(".desktop.lock");
    if let Ok(meta) = std::fs::symlink_metadata(&lock_path)
        && meta.file_type().is_symlink()
    {
        log::error!("Refusing symlink instance lock at {:?}", lock_path);
        std::process::exit(1);
    }
    let mut open_opts = std::fs::OpenOptions::new();
    open_opts
        .read(true)
        .write(true)
        .create(true)
        .truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open_opts.mode(0o600);
    }
    let file = match open_opts.open(&lock_path) {
        Ok(file) => file,
        Err(e) => {
            log::error!("Failed to open instance lock {:?}: {}", lock_path, e);
            std::process::exit(1);
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = file.set_permissions(std::fs::Permissions::from_mode(0o600)) {
            log::error!("Failed to secure instance lock {:?}: {}", lock_path, e);
            std::process::exit(1);
        }
    }
    match file.try_lock() {
        Ok(()) => {
            let _ = INSTANCE_LOCK.set(file);
        }
        Err(std::fs::TryLockError::WouldBlock) => {
            log::warn!(
                "Another Hotel Management Desktop instance is already running (lock: {:?}); exiting.",
                lock_path
            );
            std::process::exit(0);
        }
        Err(e) => {
            log::error!("Failed to acquire instance lock {:?}: {}", lock_path, e);
            std::process::exit(1);
        }
    }
}

/// Initialize and run the Tauri application
pub fn run() {
    if let Err(e) = init_data_directories() {
        eprintln!("Failed to initialize secure data directories: {}", e);
        std::process::exit(1);
    }
    logging::init_logging();
    log::info!("Starting Hotel Management Desktop Application");
    acquire_instance_lock();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        // Secure auto-update support. The updater verifies a minisign signature
        // against `plugins.updater.pubkey` in tauri.conf.json before applying any
        // downloaded artifact, so releases must be signed with the matching
        // private key (see docs/guides/desktop.md). Restarts go solely through
        // the permission-gated Rust `restart_app` command and `AppHandle::request_restart`
        // so RunEvent::Exit teardown always runs.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let app_handle = app.handle().clone();

            // Re-verify data directory permissions on setup.
            if let Err(e) = init_data_directories() {
                log::error!("Failed to initialize data directories: {}", e);
                return Err(Box::new(e));
            }

            // Start backend in background. A successful start_backend_sidecar
            // also kicks off the scheduled-backup loop (see commands.rs), so
            // recovery paths get the scheduler too.
            tauri::async_runtime::spawn(async move {
                match start_services(app_handle.clone()).await {
                    Ok(()) => {}
                    Err(e) => {
                        log::error!("Failed to start services: {}", e);
                        if let Some(window) = app_handle.get_webview_window("main") {
                            let _ = window.emit("desktop-services-error", e);
                        }
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::restart_backend,
            commands::backup_database,
            commands::upgrade_database_from_backup,
            commands::restore_database,
            commands::list_backups,
            commands::get_logs,
            commands::open_data_folder,
            commands::open_backups_folder,
            commands::open_logs_folder,
            commands::check_for_updates,
            commands::install_update,
            commands::restart_app,
            commands::set_window_theme,
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                // Closing the window must not orphan the sidecar/postgres:
                // a lingering hotel-app-be.exe locks the install dir and
                // blocks the NSIS installer from replacing it.
                log::info!("Application exiting; stopping backend services...");
                let handle = app_handle.clone();
                tauri::async_runtime::block_on(async move {
                    commands::stop_services_for_exit(&handle).await;
                });
            }
        });
}

/// Initialize required data directories
fn init_data_directories() -> Result<(), std::io::Error> {
    let data_dir = get_data_directory();

    let create_dir = |path: &std::path::Path, private: bool| -> Result<(), std::io::Error> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            let mode = if private { 0o700 } else { 0o755 };
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(mode)
                .create(path)?;
            if private {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
            }
            Ok(())
        }
        #[cfg(not(unix))]
        {
            let _ = private;
            std::fs::create_dir_all(path)
        }
    };

    // Create main and restricted subdirectories atomically with 0700 on Unix.
    let logs_dir = data_dir.join("logs");
    let backups_dir = data_dir.join("backups");
    let public_uploads_dir = data_dir.join("uploads");
    let private_uploads_dir = data_dir.join("private_uploads");
    create_dir(&data_dir, true)?;
    create_dir(&logs_dir, true)?;
    create_dir(&backups_dir, true)?;
    create_dir(&public_uploads_dir, false)?;
    create_dir(&private_uploads_dir, true)?;

    log::info!("Data directories initialized at: {:?}", data_dir);
    Ok(())
}

/// Get the application data directory
pub fn get_data_directory() -> std::path::PathBuf {
    dirs::data_local_dir()
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".local/share"))
        })
        .expect("Unable to determine user local data directory")
        .join("HotelApp")
}

/// Start backend services
async fn start_services(app_handle: tauri::AppHandle) -> Result<(), String> {
    log::info!("Starting services...");

    // First, ensure PostgreSQL is running
    log::info!("Starting PostgreSQL...");
    postgres::ensure_postgres_running(&app_handle)
        .await
        .map_err(|e| format!("Failed to start PostgreSQL: {}", e))?;

    // Run the consolidated schema and data scripts.
    log::info!("Running database setup...");
    postgres::run_database_setup(&app_handle)
        .await
        .map_err(|e| format!("Failed to run database setup: {}", e))?;

    // Start the backend sidecar
    commands::start_backend_sidecar(&app_handle)
        .await
        .map_err(|e| e.to_string())?;

    log::info!("All services started successfully");
    Ok(())
}

/// Delay before the first automatic backup after a successful startup.
const FIRST_BACKUP_DELAY_SECS: u64 = 120;
/// Interval between automatic backups thereafter.
const BACKUP_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// True once the scheduled-backup loop has been spawned. Every path that
/// brings the backend up — initial start, manual restart, restore, guided
/// upgrade, crash backoff — calls `spawn_scheduled_backups` afterwards; only
/// the first call spawns the loop, so the scheduler is neither lost on
/// recovery paths nor duplicated when more than one of them fires.
static SCHEDULER_SPAWNED: AtomicBool = AtomicBool::new(false);

/// Spawn a background task that runs a database backup shortly after startup and
/// then every 24 hours. Idempotent — safe to call after every successful
/// backend start. Backup failures are logged and never propagated, so this
/// task can neither crash nor block the application.
pub(crate) fn spawn_scheduled_backups(app_handle: tauri::AppHandle) {
    if SCHEDULER_SPAWNED.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(FIRST_BACKUP_DELAY_SECS)).await;

        loop {
            log::info!("Running scheduled database backup...");
            match postgres::run_scheduled_backup(&app_handle).await {
                Ok(Some(path)) => log::info!("Scheduled backup written to {:?}", path),
                // A manual backup or a restore is in flight — skip this
                // cycle rather than dump a half-restored database.
                Ok(None) => {
                    log::info!("Scheduled backup skipped: another backup or restore is in progress")
                }
                Err(e) => log::error!("Scheduled backup failed (continuing): {}", e),
            }

            tokio::time::sleep(std::time::Duration::from_secs(BACKUP_INTERVAL_SECS)).await;
        }
    });
}
