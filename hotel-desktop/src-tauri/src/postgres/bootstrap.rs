use super::*;

/// Create the hotel_management database if it doesn't exist
pub async fn create_database_if_needed(app_handle: &AppHandle) -> Result<(), PostgresError> {
    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let psql_path = pgsql_bin.join(format!("psql{}", EXE_SUFFIX));

    if !psql_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            psql_path.to_string_lossy().to_string(),
        ));
    }

    // Get current PATH and prepend pgsql/bin
    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );

    // Check if database exists
    let mut check_cmd = tokio::process::Command::new(&psql_path);
    check_cmd
        .args([
            "-X",
            "-h",
            "localhost",
            "-p",
            &POSTGRES_PORT.to_string(),
            "-U",
            POSTGRES_USER,
            "-d",
            "postgres",
            "-tAc",
            &format!("SELECT 1 FROM pg_database WHERE datname='{}'", POSTGRES_DB),
        ])
        .env("PGPASSWORD", read_or_create_postgres_password()?)
        .env("PGREQUIREAUTH", "scram-sha-256")
        .env("PATH", &new_path)
        .current_dir(&pgsql_bin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    check_cmd.creation_flags(CREATE_NO_WINDOW);

    let check_output = check_cmd.output().await?;

    if !check_output.status.success() {
        let details = command_output_details("psql database existence check", &check_output);
        log::error!("Failed to check whether database exists: {}", details);
        return Err(PostgresError::MigrationFailed(format!(
            "Failed to check whether database exists: {}",
            details
        )));
    }

    let exists = String::from_utf8_lossy(&check_output.stdout)
        .trim()
        .contains('1');

    if exists {
        log::info!("Database '{}' already exists", POSTGRES_DB);
        return Ok(());
    }

    // Create database
    log::info!("Creating database '{}'...", POSTGRES_DB);
    let mut create_cmd = tokio::process::Command::new(&psql_path);
    create_cmd
        .args([
            "-X",
            "-h",
            "localhost",
            "-p",
            &POSTGRES_PORT.to_string(),
            "-U",
            POSTGRES_USER,
            "-d",
            "postgres",
            "-c",
            &format!("CREATE DATABASE {} ENCODING 'UTF8'", POSTGRES_DB),
        ])
        .env("PGPASSWORD", read_or_create_postgres_password()?)
        .env("PGREQUIREAUTH", "scram-sha-256")
        .env("PATH", &new_path)
        .current_dir(&pgsql_bin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    create_cmd.creation_flags(CREATE_NO_WINDOW);

    let create_output = create_cmd.output().await?;

    if !create_output.status.success() {
        let details = command_output_details("psql create database", &create_output);
        log::error!("Failed to create database: {}", details);
        return Err(PostgresError::MigrationFailed(format!(
            "Failed to create database: {}",
            details
        )));
    }

    log::info!("Database '{}' created successfully", POSTGRES_DB);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DatabaseSetupState {
    Fresh,
    Unversioned,
    V1,
}

/// Initialize an empty desktop database at V1.
///
/// `seed.sql` is part of first initialization only. Existing unversioned
/// schemas are not upgraded in place. Fresh and V1 databases receive every
/// verified, idempotent patch in the shared V1 catalog.
pub async fn run_database_setup(app_handle: &AppHandle) -> Result<(), PostgresError> {
    create_database_if_needed(app_handle).await?;
    let resource_dir = clean_resource_dir(app_handle);
    let setup_state = database_setup_state(app_handle).await?;

    match setup_state {
        DatabaseSetupState::Fresh => {
            log::info!("Initializing an empty desktop database with the V1 baseline...");
            run_sql_file(
                app_handle,
                &resource_dir.join("database/postgres/migrations/0001_v1_baseline.sql"),
            )
            .await?;

            log::info!("Installing V1 required/reference and bootstrap data...");
            run_sql_file(app_handle, &resource_dir.join("database/postgres/seed.sql")).await?;
        }
        DatabaseSetupState::Unversioned => {
            return Err(PostgresError::MigrationFailed(
                "This non-empty database does not match the current schema. Export any data that must be retained, then rebuild it from the bundled PostgreSQL baseline and seed."
                    .to_string(),
            ));
        }
        DatabaseSetupState::V1 => {}
    }

    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let psql_path = pgsql_bin.join(format!("psql{}", EXE_SUFFIX));
    let connection = patches::PsqlConnection::new(
        "localhost",
        POSTGRES_PORT,
        POSTGRES_USER,
        POSTGRES_DB,
        read_or_create_postgres_password()?,
    );
    patches::apply_catalog(
        &psql_path,
        &connection,
        &resource_dir.join("database/postgres/patches"),
    )
    .await?;

    if setup_state == DatabaseSetupState::Fresh {
        randomize_seed_passwords(app_handle).await?;
    }

    repair_bootstrap_password_hashes_if_needed(app_handle).await?;

    log::info!("Database setup completed successfully");
    Ok(())
}

pub(super) fn generate_bootstrap_password() -> String {
    let bytes: [u8; 18] = rand::rng().random();
    hex::encode(bytes)
}

pub(super) fn hash_bootstrap_password(password: &str) -> Result<String, PostgresError> {
    bcrypt::hash(password, bcrypt::DEFAULT_COST).map_err(|err| {
        PostgresError::MigrationFailed(format!("Failed to hash bootstrap password: {}", err))
    })
}

pub(super) fn sql_string_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub(super) async fn run_psql_scalar_sql(
    app_handle: &AppHandle,
    label: &str,
    sql: &str,
) -> Result<Output, PostgresError> {
    run_psql_scalar_sql_in_database(app_handle, POSTGRES_DB, label, sql).await
}

pub(super) fn redact_secret_text(text: &str, secret: Option<&str>) -> String {
    match secret.filter(|s| !s.is_empty()) {
        Some(secret) => text.replace(secret, "[REDACTED]"),
        None => text.to_string(),
    }
}

pub(super) async fn run_psql_stdin_sql_in_database(
    app_handle: &AppHandle,
    database: &str,
    label: &str,
    sql: &str,
    redact_secret: Option<&str>,
) -> Result<Output, PostgresError> {
    use tokio::io::AsyncWriteExt;

    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let psql_path = pgsql_bin.join(format!("psql{}", EXE_SUFFIX));

    if !psql_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            psql_path.to_string_lossy().to_string(),
        ));
    }

    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );
    let port = POSTGRES_PORT.to_string();

    let mut cmd = tokio::process::Command::new(&psql_path);
    cmd.args([
        "-X",
        "-h",
        "localhost",
        "-p",
        &port,
        "-U",
        POSTGRES_USER,
        "-d",
        database,
        "-v",
        "ON_ERROR_STOP=1",
        "-tA",
    ])
    .env("PGPASSWORD", read_or_create_postgres_password()?)
    .env("PGREQUIREAUTH", "scram-sha-256")
    .env("PATH", &new_path)
    .current_dir(&pgsql_bin)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(sql.as_bytes()).await;
        let _ = stdin.shutdown().await;
    }

    let output = child.wait_with_output().await?;
    if !output.status.success() {
        let details = redact_secret_text(&command_output_details(label, &output), redact_secret);
        log::error!("{} failed: {}", label, details);
        return Err(PostgresError::MigrationFailed(format!(
            "{} failed: {}",
            label, details
        )));
    }

    Ok(output)
}

pub(super) async fn run_psql_scalar_sql_in_database(
    app_handle: &AppHandle,
    database: &str,
    label: &str,
    sql: &str,
) -> Result<Output, PostgresError> {
    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let psql_path = pgsql_bin.join(format!("psql{}", EXE_SUFFIX));

    if !psql_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            psql_path.to_string_lossy().to_string(),
        ));
    }

    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );
    let port = POSTGRES_PORT.to_string();

    let mut cmd = tokio::process::Command::new(&psql_path);
    cmd.args([
        "-X",
        "-h",
        "localhost",
        "-p",
        &port,
        "-U",
        POSTGRES_USER,
        "-d",
        database,
        "-tAc",
        sql,
    ])
    .env("PGPASSWORD", read_or_create_postgres_password()?)
    .env("PGREQUIREAUTH", "scram-sha-256")
    .env("PATH", &new_path)
    .current_dir(&pgsql_bin)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await?;
    if !output.status.success() {
        let details = command_output_details(label, &output);
        log::error!("{} failed: {}", label, details);
        return Err(PostgresError::MigrationFailed(format!(
            "{} failed: {}",
            label, details
        )));
    }

    Ok(output)
}

pub(super) fn bootstrap_password_file_path() -> PathBuf {
    get_data_directory().join("initial-login-password.txt")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum BootstrapCredentials {
    PerAccount(BTreeMap<String, String>),
    LegacyShared(String),
}

pub(super) fn parse_bootstrap_password_content(content: &str) -> Option<BootstrapCredentials> {
    let mut per_account = BTreeMap::new();
    let mut legacy_password: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with("Initial desktop login password")
            || line.starts_with("Seeded usernames")
            || line.starts_with("Change ")
        {
            continue;
        }
        let item = line.strip_prefix("- ").map(str::trim).unwrap_or(line);
        if let Some((username, password)) = item.split_once(':') {
            let username = username.trim();
            let password = password.trim();
            if !username.is_empty()
                && !password.is_empty()
                && !username.contains(char::is_whitespace)
            {
                per_account.insert(username.to_string(), password.to_string());
                continue;
            }
        }
        if !line.starts_with('-') && legacy_password.is_none() {
            legacy_password = Some(line.to_string());
        }
    }

    if !per_account.is_empty() {
        Some(BootstrapCredentials::PerAccount(per_account))
    } else {
        legacy_password.map(BootstrapCredentials::LegacyShared)
    }
}

pub(super) fn bootstrap_credentials_fully_retired(
    creds: &BootstrapCredentials,
    active_users: &[(String, String)],
    placeholder_hash: &str,
) -> bool {
    if active_users.is_empty() {
        return false;
    }
    for (username, hash) in active_users {
        if hash.is_empty() || hash == placeholder_hash {
            return false;
        }
        match creds {
            BootstrapCredentials::PerAccount(map) => {
                if let Some(expected_pw) = map.get(username)
                    && !matches!(bcrypt::verify(expected_pw, hash), Ok(false))
                {
                    return false;
                }
            }
            BootstrapCredentials::LegacyShared(expected_pw) => {
                if !matches!(bcrypt::verify(expected_pw, hash), Ok(false)) {
                    return false;
                }
            }
        }
    }
    true
}

pub(super) fn read_bootstrap_credentials_file()
-> Result<Option<BootstrapCredentials>, PostgresError> {
    let password_file = bootstrap_password_file_path();

    if !password_file.exists() {
        return Ok(None);
    }

    let content = std::fs::read_to_string(&password_file)?;
    let parsed = parse_bootstrap_password_content(&content);
    if parsed.is_none() {
        log::warn!(
            "Initial login password file exists but no password could be parsed at {:?}",
            password_file
        );
    }
    Ok(parsed)
}

pub(super) async fn randomize_seed_passwords(app_handle: &AppHandle) -> Result<(), PostgresError> {
    let usernames_output = run_psql_scalar_sql(
        app_handle,
        "psql list seeded usernames",
        "SELECT COALESCE(string_agg(username, E'\n' ORDER BY username), '') FROM users;",
    )
    .await?;
    let usernames: Vec<String> = trimmed_lossy(&usernames_output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && *line != "<empty>")
        .map(str::to_string)
        .collect();
    if usernames.is_empty() {
        return Err(PostgresError::MigrationFailed(
            "No seeded user accounts found while initializing desktop bootstrap passwords"
                .to_string(),
        ));
    }

    let mut per_account = BTreeMap::new();
    let mut sql_updates = String::from("BEGIN;\n");
    for username in &usernames {
        let password = generate_bootstrap_password();
        let password_hash = hash_bootstrap_password(&password)?;
        sql_updates.push_str(&format!(
            "UPDATE users SET password_hash = {}, failed_login_attempts = 0, is_locked = false, locked_until = NULL WHERE username = {};\n",
            sql_string_literal(&password_hash),
            sql_string_literal(username),
        ));
        per_account.insert(username.clone(), password);
    }
    sql_updates.push_str("COMMIT;\n");
    run_psql_stdin_sql_in_database(
        app_handle,
        POSTGRES_DB,
        "psql randomize seed passwords",
        &sql_updates,
        None,
    )
    .await?;

    let account_lines = per_account
        .iter()
        .map(|(username, password)| format!("- {}: {}", username, password))
        .collect::<Vec<_>>()
        .join("\n");

    let password_file = bootstrap_password_file_path();
    let contents = format!(
        "Initial desktop login passwords for seeded accounts:\n{}\n\nChange all initial account passwords after first login.\n",
        account_lines
    );
    // 0600 like the postgres password file: this contains cleartext initial
    // credentials, and shared front-desk machines have multiple OS accounts.
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&password_file) {
        Ok(mut file) => {
            file.write_all(contents.as_bytes())?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let meta = std::fs::symlink_metadata(&password_file)?;
            if meta.file_type().is_symlink() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "Refusing to overwrite symlink bootstrap password file",
                )
                .into());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut permissions = meta.permissions();
                permissions.set_mode(0o600);
                std::fs::set_permissions(&password_file, permissions)?;
            }
            std::fs::write(&password_file, contents)?;
        }
        Err(error) => return Err(error.into()),
    }
    log::info!(
        "Seed account passwords randomized cleanly for {} account(s). Initial credentials written to {:?}",
        per_account.len(),
        password_file
    );

    Ok(())
}

pub(super) async fn repair_bootstrap_password_hashes_if_needed(
    app_handle: &AppHandle,
) -> Result<(), PostgresError> {
    let Some(creds) = read_bootstrap_credentials_file()? else {
        return Ok(());
    };

    let placeholder_check_sql = format!(
        "SELECT EXISTS(SELECT 1 FROM users WHERE password_hash = {});",
        sql_string_literal(SEED_PLACEHOLDER_PASSWORD_HASH)
    );
    let placeholder_check = run_psql_scalar_sql(
        app_handle,
        "psql check bootstrap placeholder hashes",
        &placeholder_check_sql,
    )
    .await?;

    if trimmed_lossy(&placeholder_check.stdout) == "t" {
        let creds_for_hash = creds.clone();
        let sql = tokio::task::spawn_blocking(move || match &creds_for_hash {
            BootstrapCredentials::PerAccount(map) => {
                if map.is_empty() {
                    return Ok::<Option<String>, PostgresError>(None);
                }
                let mut batch = String::from("WITH ");
                let mut count = 0usize;
                for (idx, (username, password)) in map.iter().enumerate() {
                    let password_hash = hash_bootstrap_password(password)?;
                    let cte = format!("u_{idx}");
                    if idx > 0 {
                        batch.push_str(",\n");
                    }
                    batch.push_str(&format!(
                        "{cte} AS (UPDATE users SET password_hash = {}, failed_login_attempts = 0, is_locked = false, locked_until = NULL WHERE username = {} AND password_hash = {} RETURNING 1)",
                        sql_string_literal(&password_hash),
                        sql_string_literal(username),
                        sql_string_literal(SEED_PLACEHOLDER_PASSWORD_HASH),
                    ));
                    count += 1;
                }
                batch.push_str("\nSELECT ");
                let terms: Vec<String> = (0..count)
                    .map(|idx| format!("(SELECT COUNT(*) FROM u_{idx})"))
                    .collect();
                batch.push_str(&terms.join(" + "));
                batch.push(';');
                Ok(Some(batch))
            }
            BootstrapCredentials::LegacyShared(password) => {
                let password_hash = hash_bootstrap_password(password)?;
                Ok(Some(format!(
                    r#"
WITH updated AS (
    UPDATE users
    SET password_hash = {},
        failed_login_attempts = 0,
        is_locked = false,
        locked_until = NULL
    WHERE password_hash = {}
    RETURNING 1
)
SELECT COUNT(*) FROM updated;
"#,
                    sql_string_literal(&password_hash),
                    sql_string_literal(SEED_PLACEHOLDER_PASSWORD_HASH)
                )))
            }
        })
        .await
        .map_err(|err| PostgresError::MigrationFailed(format!("bootstrap hash task failed: {err}")))??;

        let Some(sql) = sql else {
            return Ok(());
        };

        let output = run_psql_stdin_sql_in_database(
            app_handle,
            POSTGRES_DB,
            "psql repair bootstrap password hashes",
            &sql,
            None,
        )
        .await?;
        let updated_count = trimmed_lossy(&output.stdout);

        if updated_count != "0" && updated_count != "<empty>" {
            log::warn!(
                "Repaired {} desktop bootstrap password hash(es) using {:?}. Failed login counters were reset for repaired users.",
                updated_count,
                bootstrap_password_file_path()
            );
        }
    }

    // Remove initial-login-password.txt only once NO active user retains the
    // seed placeholder hash AND NO active user (including superadmin/admin)
    // still authenticates with a bootstrap password.
    let verify_sql = "SELECT COALESCE(string_agg(username || '|' || COALESCE(password_hash, ''), E'\n' ORDER BY username), '') FROM users WHERE deleted_at IS NULL;";
    let verify_output = run_psql_scalar_sql(
        app_handle,
        "psql check bootstrap password removal eligibility",
        verify_sql,
    )
    .await?;
    let active_users: Vec<(String, String)> = trimmed_lossy(&verify_output.stdout)
        .lines()
        .filter_map(|line| {
            let (u, h) = line.trim().split_once('|')?;
            Some((u.to_string(), h.to_string()))
        })
        .collect();
    let retired = tokio::task::spawn_blocking(move || {
        bootstrap_credentials_fully_retired(&creds, &active_users, SEED_PLACEHOLDER_PASSWORD_HASH)
    })
    .await
    .map_err(|err| {
        PostgresError::MigrationFailed(format!("bootstrap verify task failed: {err}"))
    })?;
    if retired {
        let password_file = bootstrap_password_file_path();
        if let Err(err) = std::fs::remove_file(&password_file) {
            if err.kind() != std::io::ErrorKind::NotFound {
                log::warn!(
                    "Failed to remove obsoleted bootstrap password file {:?}: {}",
                    password_file,
                    err
                );
            }
        } else {
            log::info!(
                "Removed initial bootstrap password file {:?} because all bootstrap credentials have been rotated.",
                password_file
            );
        }
    }

    Ok(())
}

pub(super) async fn database_setup_state(
    app_handle: &AppHandle,
) -> Result<DatabaseSetupState, PostgresError> {
    if has_v1_schema_revision(app_handle).await? {
        return Ok(DatabaseSetupState::V1);
    }

    let output = run_psql_scalar_sql(
        app_handle,
        "psql detect existing application objects",
        "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_class AS relation JOIN pg_catalog.pg_namespace AS namespace ON namespace.oid = relation.relnamespace WHERE namespace.nspname NOT IN ('pg_catalog', 'information_schema') AND relation.relkind IN ('r', 'p', 'v', 'm', 'S', 'f'));",
    )
    .await?;

    if trimmed_lossy(&output.stdout) == "t" {
        Ok(DatabaseSetupState::Unversioned)
    } else {
        Ok(DatabaseSetupState::Fresh)
    }
}

pub(super) async fn has_v1_schema_revision(app_handle: &AppHandle) -> Result<bool, PostgresError> {
    let table_exists = run_psql_scalar_sql(
        app_handle,
        "psql check schema revision table",
        "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_tables WHERE schemaname = 'public' AND tablename = 'hotel_schema_revisions');",
    )
    .await?;
    if trimmed_lossy(&table_exists.stdout) != "t" {
        return Ok(false);
    }

    let revision_checksum = run_psql_scalar_sql(
        app_handle,
        "psql check V1 schema revision",
        "SELECT checksum FROM public.hotel_schema_revisions WHERE generation = 1 AND version = 1;",
    )
    .await?;
    let revision_checksum = trimmed_lossy(&revision_checksum.stdout);
    if revision_checksum == "<empty>" {
        return Ok(false);
    }
    if revision_checksum != POSTGRES_V1_CHECKSUM {
        return Err(PostgresError::MigrationFailed(format!(
            "PostgreSQL V1 checksum mismatch: database records {}, desktop expects {}",
            revision_checksum, POSTGRES_V1_CHECKSUM
        )));
    }

    Ok(true)
}

pub(super) fn clean_resource_dir(app_handle: &AppHandle) -> PathBuf {
    let resource_dir = app_handle
        .path()
        .resource_dir()
        .unwrap_or_else(|_| PathBuf::from("."));

    // Strip the \\?\ extended-length path prefix on Windows
    let path_str = resource_dir.to_string_lossy();
    if let Some(stripped) = path_str.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        resource_dir
    }
}

pub(super) async fn run_sql_file(
    app_handle: &AppHandle,
    file_path: &Path,
) -> Result<(), PostgresError> {
    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let psql_path = pgsql_bin.join(format!("psql{}", EXE_SUFFIX));
    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );
    let port = POSTGRES_PORT.to_string();

    log::info!("Running SQL file: {:?}", file_path.file_name());

    let mut cmd = tokio::process::Command::new(&psql_path);
    cmd.arg("-X")
        .arg("-h")
        .arg("localhost")
        .arg("-p")
        .arg(&port)
        .arg("-U")
        .arg(POSTGRES_USER)
        .arg("-d")
        .arg(POSTGRES_DB)
        .arg("-v")
        .arg("ON_ERROR_STOP=1")
        .arg("-f")
        .arg(file_path)
        .env("PGPASSWORD", read_or_create_postgres_password()?)
        .env("PGREQUIREAUTH", "scram-sha-256")
        .env("PATH", &new_path)
        .current_dir(&pgsql_bin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await?;

    if !output.status.success() {
        let details = command_output_details("psql run SQL file", &output);
        log::error!(
            "Failed to run SQL file {:?}: {}",
            file_path.file_name(),
            details
        );
        return Err(PostgresError::MigrationFailed(format!(
            "Failed to run SQL file {:?}: {}",
            file_path.file_name(),
            details
        )));
    }

    Ok(())
}

/// Get the DATABASE_URL for the backend
pub fn get_database_url() -> Result<String, PostgresError> {
    let password = read_or_create_postgres_password()?;
    Ok(format!(
        "postgres://{}:{}@localhost:{}/{}",
        POSTGRES_USER, password, POSTGRES_PORT, POSTGRES_DB
    ))
}

/// Get PostgreSQL status information
pub async fn get_postgres_status(app_handle: &AppHandle) -> serde_json::Value {
    let running = is_postgres_running(app_handle).await;
    let pgdata = get_pgdata_dir();
    let initialized = is_pgdata_initialized();
    let bundled_version = cached_bundled_postgres_version();
    let data_version = read_pgdata_version()
        .map_err(|err| {
            log::warn!("Failed to read PostgreSQL data directory version: {}", err);
            err
        })
        .ok()
        .flatten();
    let (data_build_marker, marker_read_failed) = match read_pgdata_build_identity() {
        Ok(marker) => (marker, false),
        Err(err) => {
            log::warn!(
                "Failed to read PostgreSQL desktop build identity marker: {}",
                err
            );
            (None, true)
        }
    };
    let compatibility = if marker_read_failed && initialized {
        DataDirectoryCompatibility::Incompatible {
            found: format!(
                "{} (unreadable desktop build marker)",
                data_version.as_deref().unwrap_or("unknown")
            ),
        }
    } else {
        classify_pgdata_compatibility(
            data_version.as_deref(),
            data_build_marker.as_deref(),
            &bundled_version,
        )
    };
    let version_compatible = matches!(
        compatibility,
        DataDirectoryCompatibility::Compatible
            | DataDirectoryCompatibility::CompatibleLegacyMarkerMissing
    );
    let data_build_version = data_build_marker.clone().or_else(|| {
        data_version
            .as_deref()
            .filter(|major| *major == CONFIGURED_POSTGRES_MAJOR_VERSION)
            .map(|_| LEGACY_UNMARKED_POSTGRES_BUILD_IDENTITY.to_string())
    });

    // A major or pre-release build mismatch means we refuse to auto-start (see
    // refuse_if_pgdata_version_mismatch). Surface this as a machine-readable
    // state so the webview can offer a guided restore-from-backup upgrade.
    let needs_upgrade = data_version.is_some() && !version_compatible;
    let latest_backup = if needs_upgrade {
        latest_backup_pair().map(|pair| LatestBackup::from(&pair))
    } else {
        None
    };

    serde_json::json!({
        "running": running,
        "initialized": initialized,
        "data_version": data_version,
        "bundled_version": bundled_version.major,
        "configured_bundled_version": CONFIGURED_POSTGRES_MAJOR_VERSION,
        "data_build_version": data_build_version,
        "bundled_build_version": bundled_version.build_identity,
        "configured_bundled_build_version": CONFIGURED_POSTGRES_BUILD_IDENTITY,
        "version_compatible": version_compatible,
        "needs_upgrade": needs_upgrade,
        "data_dir_major": data_version,
        "bundled_major": bundled_version.major,
        "latest_backup": latest_backup,
        "port": POSTGRES_PORT,
        "user": POSTGRES_USER,
        "database": POSTGRES_DB,
        "password_auth": true,
        "data_directory": pgdata.to_string_lossy(),
    })
}
