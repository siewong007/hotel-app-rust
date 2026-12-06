use super::*;

/// Initialize PostgreSQL data directory using initdb
pub(super) async fn init_postgres_data_dir(
    app_handle: &AppHandle,
    expected_version: &PostgresBuildVersion,
) -> Result<(), PostgresError> {
    if is_pgdata_initialized() {
        ensure_pgdata_version_compatible(expected_version)?;
        log::info!("PostgreSQL data directory already initialized");
        return Ok(());
    }

    log::info!("Initializing PostgreSQL data directory...");

    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let initdb_path = pgsql_bin.join(format!("initdb{}", EXE_SUFFIX));

    if !initdb_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            initdb_path.to_string_lossy().to_string(),
        ));
    }

    let pgdata = get_pgdata_dir();
    let _postgres_password = read_or_create_postgres_password()?;
    let password_file = postgres_password_file_path();

    // Get current PATH and prepend pgsql/bin so initdb can find postgres.exe
    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );

    let mut cmd = tokio::process::Command::new(&initdb_path);
    cmd.args([
        "-D",
        &pgdata.to_string_lossy(),
        "-U",
        POSTGRES_USER,
        "-E",
        "UTF8",
        "--locale=C",
        "--pwfile",
        &password_file.to_string_lossy(),
        "--auth-host=scram-sha-256",
        "--auth-local=scram-sha-256",
    ])
    .env("PATH", &new_path)
    .current_dir(&pgsql_bin)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await?;

    if !output.status.success() {
        let details = command_output_details("initdb", &output);
        log::error!(
            "Failed to initialize PostgreSQL data directory: {}",
            details
        );
        return Err(PostgresError::InitDbFailed(details));
    }

    // Configure PostgreSQL for local-only access
    configure_postgres_for_desktop(&pgdata)?;
    write_pgdata_build_identity(&expected_version.build_identity)?;

    log::info!(
        "PostgreSQL data directory initialized successfully for build {}",
        expected_version.build_identity
    );
    Ok(())
}

/// Configure PostgreSQL for desktop use (localhost-only, password-authenticated).
pub(super) fn configure_postgres_for_desktop(pgdata: &Path) -> Result<(), std::io::Error> {
    // Modify postgresql.conf
    let conf_path = pgdata.join("postgresql.conf");
    let mut conf_content = std::fs::read_to_string(&conf_path)?;

    // Add custom configuration
    conf_content.push_str(&format!(
        r#"
# Hotel Desktop App Configuration
port = {}
listen_addresses = 'localhost'
unix_socket_directories = ''
max_connections = 20
shared_buffers = 128MB
password_encryption = 'scram-sha-256'
log_destination = 'stderr'
logging_collector = on
log_directory = 'log'
log_filename = 'postgresql-%Y-%m-%d.log'
"#,
        POSTGRES_PORT
    ));

    std::fs::write(&conf_path, conf_content)?;
    write_pg_hba_for_desktop(pgdata)?;

    Ok(())
}

pub(super) fn write_pg_hba_for_desktop(pgdata: &Path) -> Result<(), std::io::Error> {
    let hba_path = pgdata.join("pg_hba.conf");
    let hba_content = r#"
# Hotel Desktop App - Local connections only
# TYPE  DATABASE        USER            ADDRESS                 METHOD
local   all             all                                     scram-sha-256
host    all             all             127.0.0.1/32            scram-sha-256
host    all             all             ::1/128                 scram-sha-256
"#;
    std::fs::write(&hba_path, hba_content)?;

    Ok(())
}

/// Start the PostgreSQL server
pub(super) async fn start_postgres(
    app_handle: &AppHandle,
    expected_version: &PostgresBuildVersion,
) -> Result<(), PostgresError> {
    log::info!("Starting PostgreSQL server...");

    ensure_pgdata_version_compatible(expected_version)?;

    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let pg_ctl_path = pgsql_bin.join(format!("pg_ctl{}", EXE_SUFFIX));

    if !pg_ctl_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            pg_ctl_path.to_string_lossy().to_string(),
        ));
    }

    let pgdata = get_pgdata_dir();
    let log_file = pgdata.join("log").join("startup.log");

    // Ensure log directory exists
    std::fs::create_dir_all(pgdata.join("log"))?;

    // Get current PATH and prepend pgsql/bin
    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );

    // Start PostgreSQL without waiting (-w flag causes issues with CREATE_NO_WINDOW on Windows)
    // Use Stdio::null() to prevent child process from blocking on pipe
    let mut cmd = tokio::process::Command::new(&pg_ctl_path);
    cmd.args([
        "start",
        "-D",
        &pgdata.to_string_lossy(),
        "-l",
        &log_file.to_string_lossy(),
    ])
    .env("PATH", &new_path)
    .current_dir(&pgsql_bin)
    .stdout(Stdio::null())
    .stderr(Stdio::null());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let status = cmd.status().await?;

    if !status.success() {
        let details = format!(
            "pg_ctl start exited with code {:?}\n{}",
            status.code(),
            postgres_startup_log_details(&log_file)
        );
        log::error!("Failed to start PostgreSQL server: {}", details);
        return Err(PostgresError::StartFailed(details));
    }

    // Wait for PostgreSQL to be ready by polling pg_isready with adaptive backoff
    log::info!("Waiting for PostgreSQL to be ready...");
    let started_at = std::time::Instant::now();
    let deadline = started_at + Duration::from_secs(MAX_STARTUP_WAIT_SECS);
    let backoff_steps = [50_u64, 100, 150, 200];
    let mut attempt = 0_usize;
    loop {
        if is_postgres_running(app_handle).await {
            log::info!(
                "PostgreSQL server started successfully after {} ms",
                started_at.elapsed().as_millis()
            );
            return Ok(());
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            break;
        }
        let step_ms = *backoff_steps.get(attempt).unwrap_or(&250);
        attempt = attempt.saturating_add(1);
        let delay = Duration::from_millis(step_ms).min(deadline.saturating_duration_since(now));
        sleep(delay).await;
    }

    let details = postgres_startup_log_details(&log_file);
    log::error!(
        "PostgreSQL server failed to become ready within {} seconds: {}",
        MAX_STARTUP_WAIT_SECS,
        details
    );
    Err(PostgresError::StartupTimeout {
        seconds: MAX_STARTUP_WAIT_SECS,
        details,
    })
}

pub(super) async fn reload_postgres_config(app_handle: &AppHandle) -> Result<(), PostgresError> {
    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let pg_ctl_path = pgsql_bin.join(format!("pg_ctl{}", EXE_SUFFIX));

    if !pg_ctl_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            pg_ctl_path.to_string_lossy().to_string(),
        ));
    }

    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );
    let pgdata = get_pgdata_dir();

    let mut cmd = tokio::process::Command::new(&pg_ctl_path);
    cmd.args(["reload", "-D", &pgdata.to_string_lossy()])
        .env("PATH", &new_path)
        .current_dir(&pgsql_bin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await?;
    if !output.status.success() {
        let details = command_output_details("pg_ctl reload", &output);
        log::error!("Failed to reload PostgreSQL config: {}", details);
        return Err(PostgresError::MigrationFailed(format!(
            "Failed to reload PostgreSQL config: {}",
            details
        )));
    }

    Ok(())
}

pub(super) async fn ensure_postgres_password_auth(
    app_handle: &AppHandle,
) -> Result<(), PostgresError> {
    let password = read_or_create_postgres_password()?;
    let sql = format!(
        "SET password_encryption = 'scram-sha-256';\nALTER ROLE {} WITH PASSWORD {};\n",
        POSTGRES_USER,
        sql_string_literal(&password)
    );

    run_psql_stdin_sql_in_database(
        app_handle,
        "postgres",
        "psql set desktop role password",
        &sql,
        Some(&password),
    )
    .await?;
    write_pg_hba_for_desktop(&get_pgdata_dir())?;
    reload_postgres_config(app_handle).await?;

    log::info!("PostgreSQL desktop role requires SCRAM authentication");
    Ok(())
}

/// Stop the PostgreSQL server
pub async fn stop_postgres(app_handle: &AppHandle) -> Result<(), PostgresError> {
    log::info!("Stopping PostgreSQL server...");

    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let pg_ctl_path = pgsql_bin.join(format!("pg_ctl{}", EXE_SUFFIX));

    if !pg_ctl_path.exists() {
        log::warn!("pg_ctl not found, PostgreSQL may not be installed");
        return Ok(());
    }

    let pgdata = get_pgdata_dir();

    // Get current PATH and prepend pgsql/bin
    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );

    let mut cmd = tokio::process::Command::new(&pg_ctl_path);
    cmd.args([
        "stop",
        "-D",
        &pgdata.to_string_lossy(),
        "-m",
        "fast", // Fast shutdown mode
    ])
    .env("PATH", &new_path)
    .current_dir(&pgsql_bin)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await?;

    if !output.status.success() {
        log::warn!(
            "Failed to stop PostgreSQL (may already be stopped): {}",
            command_output_details("pg_ctl stop", &output)
        );
    } else {
        log::info!("PostgreSQL server stopped successfully");
    }

    Ok(())
}

/// Check if PostgreSQL is running and accepting connections
pub async fn is_postgres_running(app_handle: &AppHandle) -> bool {
    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let pg_isready_path = pgsql_bin.join(format!("pg_isready{}", EXE_SUFFIX));

    if !pg_isready_path.exists() {
        return false;
    }

    // Get current PATH and prepend pgsql/bin
    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );

    let mut cmd = tokio::process::Command::new(&pg_isready_path);
    cmd.args(["-h", "localhost", "-p", &POSTGRES_PORT.to_string()])
        .env("PATH", &new_path)
        .current_dir(&pgsql_bin)
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.status().await;

    matches!(output, Ok(status) if status.success())
}

/// True when the app's own data directory owns the server listening on
/// [`POSTGRES_PORT`].
///
/// A running PostgreSQL writes `postmaster.pid` into its data directory with
/// a fixed layout: line 1 is the PID, lines 2–3 the data directory and start
/// time, and line 4 the listening port. A live pidfile in OUR pgdata naming
/// our port proves the listener on 5433 is ours. A pidfile naming another
/// port, or one whose process is dead (stale file after an unclean
/// shutdown), means the port — if anything answers there at all — belongs to
/// someone else.
pub(super) async fn data_dir_owns_running_server(app_handle: &AppHandle) -> bool {
    let pgdata = get_pgdata_dir();
    let Some((_pid, port)) = read_postmaster_pid(pgdata.join("postmaster.pid")) else {
        return false;
    };
    if port != POSTGRES_PORT {
        return false;
    }
    let pg_ctl_path = get_pgsql_bin_dir(app_handle).join(format!("pg_ctl{}", EXE_SUFFIX));
    if !pg_ctl_path.exists() {
        return false;
    }
    let mut cmd = tokio::process::Command::new(&pg_ctl_path);
    cmd.arg("status")
        .arg("-D")
        .arg(&pgdata)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    matches!(cmd.status().await, Ok(status) if status.success())
}

/// Parse `(pid, port)` from a postmaster.pid file; `None` when missing or
/// malformed.
pub(super) fn read_postmaster_pid(path: std::path::PathBuf) -> Option<(u32, u16)> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut lines = content.lines();
    let pid = lines.next()?.trim().parse::<u32>().ok()?;
    // Lines: 1 pid, 2 datadir, 3 start time, 4 port.
    let port = lines.nth(2)?.trim().parse::<u16>().ok()?;
    Some((pid, port))
}

/// Ensure PostgreSQL is running, starting it if necessary
pub async fn ensure_postgres_running(app_handle: &AppHandle) -> Result<(), PostgresError> {
    let bundled_postgres_version = detect_bundled_postgres_version(app_handle).await?;

    refuse_if_pgdata_version_mismatch(&bundled_postgres_version).await?;

    // Check if already running
    if is_postgres_running(app_handle).await {
        // `pg_isready` on POSTGRES_PORT cannot tell our sidecar from any
        // other PostgreSQL that happens to listen there. Adopting a foreign
        // server made every later step fail with an opaque "password
        // authentication failed"; a live postmaster.pid in OUR pgdata is the
        // ownership proof.
        if data_dir_owns_running_server(app_handle).await {
            log::info!("PostgreSQL is already running");
            ensure_postgres_password_auth(app_handle).await?;
            return Ok(());
        }
        return Err(PostgresError::ForeignServerOnPort {
            port: POSTGRES_PORT,
        });
    }

    // Initialize if needed
    init_postgres_data_dir(app_handle, &bundled_postgres_version).await?;

    // Start the server (this now includes waiting for ready)
    start_postgres(app_handle, &bundled_postgres_version).await?;
    ensure_postgres_password_auth(app_handle).await
}
