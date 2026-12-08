use super::*;

/// Ensure a requested backup destination stays strictly inside `root_dir` as a
/// brand-new `.dump` file (no traversal, no symlinks escaping `root_dir`, and no
/// overwriting of existing files).
pub(super) fn resolve_new_dump_within_dir(
    root_dir: &Path,
    candidate: &Path,
) -> Result<PathBuf, PostgresError> {
    use std::path::Component;

    let reject =
        || PostgresError::InvalidBackupDestination(candidate.to_string_lossy().to_string());

    // Any `..` component is a traversal attempt; refuse outright.
    if candidate
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(reject());
    }

    // Require `.dump` extension.
    if candidate.extension().and_then(|ext| ext.to_str()) != Some("dump") {
        return Err(reject());
    }

    // Creating the allow-list directory lets us canonicalize it even on first run.
    std::fs::create_dir_all(root_dir)?;
    let root = std::fs::canonicalize(root_dir)?;

    // Canonicalize the longest existing prefix of `candidate` (resolving any
    // symlinks in it), then re-append the not-yet-created trailing components.
    let mut existing: &Path = candidate;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let base = loop {
        match std::fs::canonicalize(existing) {
            Ok(base) => break base,
            Err(_) => match existing.parent() {
                Some(parent) => {
                    if let Some(name) = existing.file_name() {
                        tail.push(name.to_os_string());
                    }
                    existing = parent;
                }
                // Walked to the top without finding an existing ancestor (e.g. a
                // relative path against an unknown CWD): treat as outside root.
                None => return Err(reject()),
            },
        }
    };

    let mut resolved = base;
    for name in tail.iter().rev() {
        resolved.push(name);
    }

    if !resolved.starts_with(&root) || resolved == root || resolved.exists() {
        return Err(reject());
    }

    Ok(resolved)
}

/// Restrict custom backup destinations strictly to the managed `backups/` directory.
pub(super) fn ensure_within_backups_dir(candidate: &Path) -> Result<PathBuf, PostgresError> {
    resolve_new_dump_within_dir(&backups_directory(), candidate)
}

/// Mutual exclusion for operations that dump or overwrite the live
/// database. A scheduled backup firing mid-restore would write a
/// valid-looking dump of a half-restored database — and its retention
/// pruning could even delete the dump being restored from. Manual backups,
/// restores, and guided upgrades therefore share this flag; whoever holds
/// it owns the database until the guard drops.
pub(super) static BACKUP_OR_RESTORE_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Proof that the holder owns [`BACKUP_OR_RESTORE_ACTIVE`]. Release is
/// automatic on drop, including panic paths.
pub struct BackupRestoreGuard {
    _private: (),
}

impl Drop for BackupRestoreGuard {
    fn drop(&mut self) {
        BACKUP_OR_RESTORE_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Try to begin a backup/restore critical section. Returns `None` while a
/// backup, restore, or upgrade is already in flight.
pub(crate) fn try_begin_backup_or_restore() -> Option<BackupRestoreGuard> {
    BACKUP_OR_RESTORE_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .ok()
        .map(|_| BackupRestoreGuard { _private: () })
}

/// Backup the bundled PostgreSQL database, refusing to run while a restore
/// or another backup holds [`BACKUP_OR_RESTORE_ACTIVE`].
pub async fn backup_database(
    app_handle: &AppHandle,
    destination: Option<String>,
) -> Result<PathBuf, PostgresError> {
    let _guard = try_begin_backup_or_restore().ok_or(PostgresError::OperationInProgress)?;
    backup_database_inner(app_handle, destination).await
}

/// The backup body, for callers that already hold the backup/restore guard
/// (the scheduled task, the restore safety dump).
pub(super) async fn backup_database_inner(
    app_handle: &AppHandle,
    destination: Option<String>,
) -> Result<PathBuf, PostgresError> {
    ensure_postgres_running(app_handle).await?;

    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let pg_dump_path = pgsql_bin.join(format!("pg_dump{}", EXE_SUFFIX));

    if !pg_dump_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            pg_dump_path.to_string_lossy().to_string(),
        ));
    }

    let backup_file_name = format!(
        "hotel-backup-{}.dump",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let destination_path = destination
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| get_data_directory().join("backups").join(&backup_file_name));
    let requested_path = if destination_path.exists() && destination_path.is_dir() {
        destination_path.join(&backup_file_name)
    } else {
        destination_path
    };

    // `destination` is untrusted (the command is reachable from any webview
    // script); keep the dump strictly inside the managed `backups/` directory.
    let backup_path = ensure_within_backups_dir(&requested_path)?;

    if let Some(parent) = backup_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if let Ok(meta) = std::fs::symlink_metadata(&backup_path)
        && meta.file_type().is_symlink()
    {
        return Err(PostgresError::InvalidBackupDestination(
            backup_path.to_string_lossy().to_string(),
        ));
    }
    {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.open(&backup_path)?;
    }

    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );
    let port = POSTGRES_PORT.to_string();

    let mut cmd = tokio::process::Command::new(&pg_dump_path);
    cmd.args([
        "-h",
        "localhost",
        "-p",
        &port,
        "-U",
        POSTGRES_USER,
        "-d",
        POSTGRES_DB,
        "-F",
        "c",
        "-f",
        &backup_path.to_string_lossy(),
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
        let details = command_output_details("pg_dump database backup", &output);
        log::error!("Database backup failed: {}", details);
        return Err(PostgresError::MigrationFailed(format!(
            "Database backup failed: {}",
            details
        )));
    }

    // A dump that pg_restore can't even enumerate is worthless — verify now,
    // at creation time, rather than discovering it during a recovery.
    verify_backup_dump(app_handle, &backup_path, true).await?;
    tighten_secret_file_permissions(&backup_path)?;

    // Uploads are user data the dump cannot cover (eKYC images, receipts,
    // room photos) — archive them alongside, sharing the timestamp stem.
    let stem = backup_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    tauri::async_runtime::spawn_blocking(move || backup_uploads(&stem))
        .await
        .map_err(|err| {
            PostgresError::MigrationFailed(format!("Uploads backup task failed: {}", err))
        })??;

    log::info!("Database backup written to {:?}", backup_path);
    Ok(backup_path)
}

/// `pg_restore --list` exits non-zero on a corrupt/unreadable dump.
///
/// `delete_on_failure` controls what happens to a dump that fails the check:
/// `true` on the creation path, where a corrupt artifact must not stay on
/// disk pretending to be a backup; `false` on the restore path, where the
/// file is the user's chosen recovery copy — possibly their only one — and
/// is left untouched.
pub(super) const ALLOWED_RESTORE_EXTENSIONS: &[&str] =
    &["btree_gist", "pg_stat_statements", "pg_trgm"];

const RESTORE_TEMP_ROLE: &str = "hotel_restore";

/// Scan schema DDL produced by `pg_restore --schema-only -f -` for dangerous
/// PostgreSQL primitives (shell execution, untrusted languages, superuser role
/// manipulation, server filesystem functions) before executing any restore SQL.
pub(super) fn find_unsafe_restore_ddl(sql: &str) -> Option<String> {
    const FORBIDDEN_PATTERNS: &[&str] = &[
        "FROM PROGRAM",
        "TO PROGRAM",
        "LANGUAGE C",
        "LANGUAGE 'C'",
        "LANGUAGE \"C\"",
        "LANGUAGE PLPYTHON",
        "LANGUAGE PLPERL",
        "LANGUAGE PLTCL",
        "LANGUAGE PLSH",
        "LANGUAGE UNTRUSTED",
        "ALTER SYSTEM",
        "SET ROLE",
        "SET SESSION AUTHORIZATION",
        "CREATE ROLE",
        "ALTER ROLE",
        "PG_READ_FILE",
        "PG_READ_BINARY_FILE",
        "PG_LS_DIR",
        "PG_EXECUTE_SERVER_PROGRAM",
        "LO_IMPORT",
        "LO_EXPORT",
        "DBLINK",
    ];
    for raw_line in sql.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("--") {
            continue;
        }
        let upper = trimmed.to_ascii_uppercase();
        for pattern in FORBIDDEN_PATTERNS {
            if upper.contains(pattern) {
                return Some(trimmed.chars().take(160).collect());
            }
        }
    }
    None
}

/// Filter `pg_restore --list` TOC output for non-superuser restore by removing
/// `EXTENSION` and `COMMENT - EXTENSION` items (allowlisted extensions are
/// pre-installed by the bootstrap superuser prior to running `pg_restore`).
pub(super) fn filter_restore_toc_list(toc: &str) -> String {
    let mut out = String::with_capacity(toc.len());
    for raw_line in toc.lines() {
        let trimmed = raw_line.trim();
        let mut drop_entry = false;
        if !trimmed.is_empty() && !trimmed.starts_with(';') {
            let mut parts = trimmed.split_whitespace();
            let _archive_id = parts.next();
            let _oid = parts.next();
            let _classoid = parts.next();
            let remainder: Vec<&str> = parts.collect();
            let upper = remainder.join(" ").to_ascii_uppercase();
            if upper.starts_with("EXTENSION ") || upper.starts_with("COMMENT - EXTENSION ") {
                drop_entry = true;
            }
        }
        if !drop_entry {
            out.push_str(raw_line);
            out.push('\n');
        }
    }
    out
}

pub(super) fn find_unsafe_restore_toc_entry(toc: &str) -> Option<String> {
    for raw_line in toc.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        // `pg_restore --list` lines start with `<archive_id>; <oid> <classoid> <DESC> ...`.
        let mut parts = line.split_whitespace();
        let _archive_id = parts.next()?;
        let _oid = parts.next()?;
        let _classoid = parts.next()?;
        let remainder: Vec<&str> = parts.collect();
        if remainder.is_empty() {
            continue;
        }
        let joined = remainder.join(" ");
        let upper = joined.to_ascii_uppercase();
        if upper.starts_with("EXTENSION ") {
            // Format: `EXTENSION - <name>` (or `EXTENSION <schema> <name>`).
            let ext_name = remainder.get(2).copied().unwrap_or("").trim();
            if !ALLOWED_RESTORE_EXTENSIONS.contains(&ext_name) {
                return Some(joined);
            }
            continue;
        }
        for forbidden in [
            "EVENT TRIGGER ",
            "FOREIGN DATA WRAPPER ",
            "FOREIGN SERVER ",
            "USER MAPPING ",
            "PROCEDURAL LANGUAGE ",
            "LANGUAGE ",
            "ACCESS METHOD ",
            "TRANSFORM ",
            "CAST ",
        ] {
            if upper.starts_with(forbidden) {
                return Some(joined);
            }
        }
    }
    None
}

pub(super) async fn verify_backup_dump(
    app_handle: &AppHandle,
    dump_path: &Path,
    delete_on_failure: bool,
) -> Result<(), PostgresError> {
    let pg_restore_path = get_pgsql_bin_dir(app_handle).join(format!("pg_restore{}", EXE_SUFFIX));
    if !pg_restore_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            pg_restore_path.to_string_lossy().to_string(),
        ));
    }

    let mut cmd = tokio::process::Command::new(&pg_restore_path);
    cmd.args(["--list", &dump_path.to_string_lossy()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await?;
    if !output.status.success() {
        let details = command_output_details("pg_restore --list backup verification", &output);
        let outcome_note = if delete_on_failure {
            if std::fs::remove_file(dump_path).is_ok() {
                "the unreadable dump was removed".to_string()
            } else {
                "the unreadable dump could not be removed; delete it manually".to_string()
            }
        } else {
            format!(
                "the dump was left in place at {}",
                dump_path.to_string_lossy()
            )
        };
        return Err(PostgresError::MigrationFailed(format!(
            "Backup verification failed: {}; {}",
            details, outcome_note
        )));
    }

    let toc = String::from_utf8_lossy(&output.stdout);
    if let Some(unsafe_entry) = find_unsafe_restore_toc_entry(&toc) {
        if delete_on_failure {
            let _ = std::fs::remove_file(dump_path);
        }
        return Err(PostgresError::MigrationFailed(format!(
            "Backup contains disallowed PostgreSQL restore object: {}",
            unsafe_entry
        )));
    }

    let mut ddl_cmd = tokio::process::Command::new(&pg_restore_path);
    ddl_cmd
        .args(["--schema-only", "-f", "-", &dump_path.to_string_lossy()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    ddl_cmd.creation_flags(CREATE_NO_WINDOW);
    let ddl_output = ddl_cmd.output().await?;
    if !ddl_output.status.success() {
        let details = command_output_details("pg_restore --schema-only inspection", &ddl_output);
        if delete_on_failure {
            let _ = std::fs::remove_file(dump_path);
        }
        return Err(PostgresError::MigrationFailed(format!(
            "Backup schema inspection failed: {}",
            details
        )));
    }
    let schema_ddl = String::from_utf8_lossy(&ddl_output.stdout);
    if let Some(unsafe_sql) = find_unsafe_restore_ddl(&schema_ddl) {
        if delete_on_failure {
            let _ = std::fs::remove_file(dump_path);
        }
        return Err(PostgresError::MigrationFailed(format!(
            "Backup contains disallowed PostgreSQL DDL: {}",
            unsafe_sql
        )));
    }

    Ok(())
}

/// Archive `uploads/` + `private_uploads/` into `<stem>-uploads.tar.gz` inside
/// the backups dir. Returns `None` when there is nothing worth archiving —
/// restore treats a missing tarball as "no files to restore", not an error.
pub(super) fn backup_uploads(stem: &str) -> Result<Option<PathBuf>, PostgresError> {
    let data_dir = get_data_directory();
    let roots = ["uploads", "private_uploads"]
        .iter()
        .map(|name| data_dir.join(name))
        .filter(|dir| {
            dir.is_dir()
                && dir
                    .read_dir()
                    .map(|mut d| d.next().is_some())
                    .unwrap_or(false)
        })
        .collect::<Vec<_>>();
    if roots.is_empty() {
        return Ok(None);
    }

    let out_path = backups_directory().join(format!("{}{}", stem, UPLOADS_FILE_SUFFIX));
    let written = (|| -> std::io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&out_path)?;
        let _ = tighten_secret_file_permissions(&out_path);
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        for dir in &roots {
            // Top-level entry name is the dir itself ("uploads", "private_uploads")
            // so extraction restores the layout verbatim.
            builder.append_dir_all(dir.file_name().unwrap_or_default(), dir)?;
        }
        builder.into_inner()?.finish()?;
        Ok(())
    })();
    if let Err(err) = written {
        // A truncated tarball must not stay behind pretending to be a backup.
        let _ = std::fs::remove_file(&out_path);
        return Err(err.into());
    }
    Ok(Some(out_path))
}

/// Prefix + suffixes identifying backup artifacts produced by this app.
/// A managed backup is a pair sharing the stem `hotel-backup-YYYYMMDD-HHMMSS`:
/// `<stem>.dump` plus `<stem>-uploads.tar.gz` when uploads existed at backup
/// time.
pub(super) const BACKUP_FILE_PREFIX: &str = "hotel-backup-";
pub(super) const BACKUP_FILE_SUFFIX: &str = ".dump";
pub(super) const UPLOADS_FILE_SUFFIX: &str = "-uploads.tar.gz";

/// Number of most-recent backups to retain when pruning.
pub(super) const BACKUP_RETENTION_COUNT: usize = 14;

pub(crate) fn backups_directory() -> PathBuf {
    get_data_directory().join("backups")
}

pub(super) fn is_managed_backup_name(name: &str) -> bool {
    name.starts_with(BACKUP_FILE_PREFIX) && name.ends_with(BACKUP_FILE_SUFFIX)
}

pub(super) fn is_managed_uploads_name(name: &str) -> bool {
    name.starts_with(BACKUP_FILE_PREFIX) && name.ends_with(UPLOADS_FILE_SUFFIX)
}

pub(super) fn is_managed_backup_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return false;
    }
    match path.file_name().and_then(|name| name.to_str()) {
        Some(name) => is_managed_backup_name(name),
        None => false,
    }
}

pub(super) fn is_managed_uploads_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return false;
    }
    match path.file_name().and_then(|name| name.to_str()) {
        Some(name) => is_managed_uploads_name(name),
        None => false,
    }
}

/// One managed backup: a verified pg_dump plus its uploads tarball (when any
/// uploaded files existed at backup time). The pair shares the timestamp stem
/// `hotel-backup-YYYYMMDD-HHMMSS`.
pub struct ManagedBackup {
    pub dump_path: PathBuf,
    pub uploads_path: Option<PathBuf>,
    /// RFC3339, from dump mtime.
    pub timestamp: String,
    /// Dump + uploads bytes.
    pub size_bytes: u64,
}

/// List managed backups (dump+uploads pairs) newest first by dump mtime.
/// A stray `-uploads.tar.gz` with no matching `.dump` is ignored — it cannot
/// be restored without its database half.
pub(super) fn list_managed_backups() -> Vec<ManagedBackup> {
    let dir = backups_directory();
    let mut dumps: Vec<(PathBuf, std::time::SystemTime)> = match std::fs::read_dir(&dir) {
        Ok(read_dir) => read_dir
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| is_managed_backup_file(path))
            .map(|path| {
                let mtime = path
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                (path, mtime)
            })
            .collect(),
        Err(_) => Vec::new(),
    };

    // Newest first.
    dumps.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    dumps
        .into_iter()
        .map(|(dump_path, mtime)| {
            let stem = dump_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .trim_end_matches(BACKUP_FILE_SUFFIX)
                .to_string();
            let uploads_path = {
                let candidate = dir.join(format!("{}{}", stem, UPLOADS_FILE_SUFFIX));
                is_managed_uploads_file(&candidate).then_some(candidate)
            };
            let size_bytes = [&dump_path]
                .into_iter()
                .chain(uploads_path.iter())
                .filter_map(|p| p.metadata().ok().map(|m| m.len()))
                .sum();
            let timestamp: chrono::DateTime<chrono::Utc> = mtime.into();
            ManagedBackup {
                dump_path,
                uploads_path,
                timestamp: timestamp.to_rfc3339(),
                size_bytes,
            }
        })
        .collect()
}

/// The newest managed backup pair, for the status and upgrade/restore paths.
pub(super) fn latest_backup_pair() -> Option<ManagedBackup> {
    list_managed_backups().into_iter().next()
}

/// Metadata about the most recent managed backup, surfaced to the frontend.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LatestBackup {
    pub path: String,
    pub filename: String,
    /// Backup timestamp as RFC3339 (from file mtime), local-agnostic; the FE
    /// renders it in local time.
    pub timestamp: String,
    /// Filename of the paired uploads tarball, when uploads existed at backup
    /// time.
    pub uploads_filename: Option<String>,
    /// Combined size of the dump plus its uploads tarball, in bytes.
    pub size_bytes: u64,
}

impl From<&ManagedBackup> for LatestBackup {
    fn from(backup: &ManagedBackup) -> Self {
        LatestBackup {
            path: backup.dump_path.to_string_lossy().to_string(),
            filename: backup
                .dump_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            timestamp: backup.timestamp.clone(),
            uploads_filename: backup
                .uploads_path
                .as_ref()
                .and_then(|path| path.file_name().map(|n| n.to_string_lossy().to_string())),
            size_bytes: backup.size_bytes,
        }
    }
}

/// Metadata about one managed backup, surfaced to the frontend by the
/// `list_backups` command. Filenames only — full paths stay internal.
#[derive(Debug, Clone, serde::Serialize)]
pub struct BackupInfo {
    pub filename: String,
    /// Backup timestamp as RFC3339 (from file mtime), local-agnostic; the FE
    /// renders it in local time.
    pub timestamp: String,
    /// Combined size of the dump plus its uploads tarball, in bytes.
    pub size_bytes: u64,
    /// Filename of the paired uploads tarball, when uploads existed at backup
    /// time.
    pub uploads_filename: Option<String>,
}

/// All managed backups (dump+uploads pairs) newest first, for the
/// backup/restore UI. Thin mapping over `list_managed_backups`.
pub fn managed_backup_infos() -> Vec<BackupInfo> {
    list_managed_backups()
        .into_iter()
        .map(|backup| BackupInfo {
            filename: backup
                .dump_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            timestamp: backup.timestamp,
            size_bytes: backup.size_bytes,
            uploads_filename: backup
                .uploads_path
                .and_then(|path| path.file_name().map(|n| n.to_string_lossy().to_string())),
        })
        .collect()
}

/// Delete all but the newest `BACKUP_RETENTION_COUNT` managed backups — both
/// the dump and its uploads partner. Only files matching the managed backup
/// patterns are ever removed.
pub(super) fn prune_old_backups() {
    let backups = list_managed_backups();
    if backups.len() <= BACKUP_RETENTION_COUNT {
        return;
    }

    for stale in backups.into_iter().skip(BACKUP_RETENTION_COUNT) {
        for path in [stale.dump_path].into_iter().chain(stale.uploads_path) {
            // Extra safety: never remove anything that is not a managed
            // artifact.
            if !(is_managed_backup_file(&path) || is_managed_uploads_file(&path)) {
                continue;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => log::info!("Pruned old backup artifact {:?}", path),
                Err(err) => log::warn!("Failed to prune backup {:?}: {}", path, err),
            }
        }
    }
}

/// Run a backup into the default backups directory and prune old dumps.
/// Used by the scheduled backup task; failures are returned to the caller,
/// which logs and continues without crashing the app. Returns `Ok(None)`
/// when another backup or restore holds [`BACKUP_OR_RESTORE_ACTIVE`] — the
/// scheduler skips that cycle rather than competing with it.
pub async fn run_scheduled_backup(
    app_handle: &AppHandle,
) -> Result<Option<PathBuf>, PostgresError> {
    let Some(_guard) = try_begin_backup_or_restore() else {
        return Ok(None);
    };
    let path = backup_database_inner(app_handle, None).await?;
    prune_old_backups();
    Ok(Some(path))
}

/// Summary returned to the frontend after a successful guided upgrade.
#[derive(Debug, Clone, serde::Serialize)]
pub struct UpgradeSummary {
    pub restored_backup: String,
    /// Uploads tarball filename restored alongside the dump, when the pair
    /// had one.
    pub restored_uploads: Option<String>,
    pub retired_data_dir: String,
    pub from_version: String,
    pub to_version: String,
}

/// Summary returned to the frontend after a same-version restore.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RestoreSummary {
    /// Managed dump filename that was restored.
    pub restored_backup: String,
    /// Uploads tarball filename restored alongside it, when the pair had one.
    pub restored_uploads: Option<String>,
    /// Filename of the safety dump taken immediately before the restore — the
    /// pre-restore state the user can roll back to from the backups list.
    pub safety_backup: String,
}

/// Restore a custom-format (`pg_dump -F c`) backup into the freshly-created
/// database using an unprivileged temporary PostgreSQL role (`hotel_restore`)
/// with pre-installed allowlisted extensions and filtered TOC list.
pub(super) async fn restore_backup_dump(
    app_handle: &AppHandle,
    backup_path: &Path,
) -> Result<(), PostgresError> {
    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let pg_restore_path = pgsql_bin.join(format!("pg_restore{}", EXE_SUFFIX));

    if !pg_restore_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            pg_restore_path.to_string_lossy().to_string(),
        ));
    }

    // Enumerate & filter the archive TOC (stripping EXTENSION entries that are
    // pre-installed as superuser before non-superuser restore).
    let mut list_cmd = tokio::process::Command::new(&pg_restore_path);
    list_cmd
        .args(["--list", &backup_path.to_string_lossy()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    list_cmd.creation_flags(CREATE_NO_WINDOW);
    let list_output = list_cmd.output().await?;
    if !list_output.status.success() {
        let details = command_output_details("pg_restore --list before restore", &list_output);
        return Err(PostgresError::MigrationFailed(format!(
            "Database restore TOC enumeration failed: {}",
            details
        )));
    }
    let toc = String::from_utf8_lossy(&list_output.stdout);
    if let Some(unsafe_entry) = find_unsafe_restore_toc_entry(&toc) {
        return Err(PostgresError::MigrationFailed(format!(
            "Backup contains disallowed PostgreSQL restore object: {}",
            unsafe_entry
        )));
    }

    let mut ddl_cmd = tokio::process::Command::new(&pg_restore_path);
    ddl_cmd
        .args(["--schema-only", "-f", "-", &backup_path.to_string_lossy()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    ddl_cmd.creation_flags(CREATE_NO_WINDOW);
    let ddl_output = ddl_cmd.output().await?;
    if !ddl_output.status.success() {
        let details =
            command_output_details("pg_restore --schema-only before restore", &ddl_output);
        return Err(PostgresError::MigrationFailed(format!(
            "Backup schema inspection failed: {}",
            details
        )));
    }
    let schema_ddl = String::from_utf8_lossy(&ddl_output.stdout);
    if let Some(unsafe_sql) = find_unsafe_restore_ddl(&schema_ddl) {
        return Err(PostgresError::MigrationFailed(format!(
            "Backup contains disallowed PostgreSQL DDL: {}",
            unsafe_sql
        )));
    }

    let filtered_toc = filter_restore_toc_list(&toc);

    std::fs::create_dir_all(backups_directory())?;
    let toc_list_path = backups_directory().join(format!(
        ".restore-toc-{}-{}.list",
        std::process::id(),
        chrono::Utc::now().timestamp_millis()
    ));
    {
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&toc_list_path)?;
        file.write_all(filtered_toc.as_bytes())?;
        file.flush()?;
    }

    // Create/refresh ephemeral NOSUPERUSER restore role with per-run password,
    // and ensure allowlisted extensions are pre-installed by the superuser so
    // non-superuser restore works on both fresh-reset and upgrade databases.
    let pw_bytes: [u8; 32] = rand::rng().random();
    let restore_password = hex::encode(pw_bytes);
    let ext_sql: String = ALLOWED_RESTORE_EXTENSIONS
        .iter()
        .map(|ext| format!("CREATE EXTENSION IF NOT EXISTS \"{ext}\";\n"))
        .collect();
    let setup_role_sql = format!(
        "{ext_sql}\
         DO $$\n\
         BEGIN\n\
           IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = {role_lit}) THEN\n\
             CREATE ROLE {role} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT PASSWORD {pw_lit};\n\
           ELSE\n\
             ALTER ROLE {role} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT PASSWORD {pw_lit};\n\
           END IF;\n\
         END $$;\n\
         GRANT ALL PRIVILEGES ON DATABASE {db} TO {role};\n\
         GRANT ALL ON SCHEMA public TO {role};\n",
        role = RESTORE_TEMP_ROLE,
        role_lit = sql_string_literal(RESTORE_TEMP_ROLE),
        pw_lit = sql_string_literal(&restore_password),
        db = POSTGRES_DB,
    );
    if let Err(err) = run_psql_stdin_sql_in_database(
        app_handle,
        POSTGRES_DB,
        "create non-superuser restore role",
        &setup_role_sql,
        None,
    )
    .await
    {
        let _ = std::fs::remove_file(&toc_list_path);
        return Err(err);
    }

    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );
    let port = POSTGRES_PORT.to_string();
    let toc_arg = format!("--use-list={}", toc_list_path.to_string_lossy());

    let mut cmd = tokio::process::Command::new(&pg_restore_path);
    cmd.args([
        "-h",
        "localhost",
        "-p",
        &port,
        "-U",
        RESTORE_TEMP_ROLE,
        "-d",
        POSTGRES_DB,
        &toc_arg,
        "--no-owner",
        "--no-privileges",
        "--exit-on-error",
        &backup_path.to_string_lossy(),
    ])
    .env("PGPASSWORD", &restore_password)
    .env("PGREQUIREAUTH", "scram-sha-256")
    .env("PATH", &new_path)
    .current_dir(&pgsql_bin)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await;
    let _ = std::fs::remove_file(&toc_list_path);

    let cleanup_sql = format!(
        "DO $$\n\
         BEGIN\n\
           IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = {role_lit}) THEN\n\
             REASSIGN OWNED BY {role} TO {owner};\n\
             DROP OWNED BY {role};\n\
             DROP ROLE {role};\n\
           END IF;\n\
         END $$;\n",
        role = RESTORE_TEMP_ROLE,
        role_lit = sql_string_literal(RESTORE_TEMP_ROLE),
        owner = POSTGRES_USER,
    );
    let cleanup_res = run_psql_stdin_sql_in_database(
        app_handle,
        POSTGRES_DB,
        "cleanup temporary restore role",
        &cleanup_sql,
        None,
    )
    .await;

    let output = output?;
    if !output.status.success() {
        let details = command_output_details("pg_restore database restore", &output);
        log::error!("Database restore failed: {}", details);
        return Err(PostgresError::MigrationFailed(format!(
            "Database restore failed: {}",
            details
        )));
    }
    cleanup_res?;

    Ok(())
}

/// Pure half of `resolve_managed_dump`: untrusted input must be a bare
/// `hotel-backup-*.dump` filename — no separators, no parent components.
/// `file_name()` returning the input unchanged proves the path is a single
/// component; anything with separators fails that check, and `..`/`/`
/// produce no file name at all.
pub(super) fn is_valid_restore_filename(filename: &str) -> bool {
    Path::new(filename)
        .file_name()
        .filter(|name| *name == std::ffi::OsStr::new(filename))
        .and_then(|name| name.to_str())
        .map(is_managed_backup_name)
        .unwrap_or(false)
}

/// Resolve a user-supplied backup filename to a managed dump inside the
/// backups dir. Bare filename only — no separators, must match the managed
/// pattern, must exist in the managed list (a file dropped there by hand
/// with a matching name is fine; anything else is refused).
pub(super) fn resolve_managed_dump(filename: &str) -> Result<PathBuf, PostgresError> {
    let reject = || PostgresError::InvalidBackupDestination(filename.to_string());
    if !is_valid_restore_filename(filename) {
        return Err(reject());
    }
    let candidate = backups_directory().join(filename);
    if !is_managed_backup_file(&candidate) {
        return Err(reject());
    }
    let Ok(backups_root) = backups_directory().canonicalize() else {
        return Err(reject());
    };
    let Ok(canonical_candidate) = candidate.canonicalize() else {
        return Err(reject());
    };
    if !canonical_candidate.starts_with(&backups_root) || canonical_candidate == backups_root {
        return Err(reject());
    }
    Ok(canonical_candidate)
}

/// Whether one uploads-archive entry is safe to restore. Only plain files
/// and directories rooted at `uploads/` or `private_uploads/` qualify:
/// `unpack` recreates symlink and hardlink entries with their archived
/// targets unchecked, so a crafted `uploads/x` -> absolute host path would
/// become a file-exfiltration primitive through the backend's ServeDir; and
/// without the top-level allowlist an archive could overwrite managed files
/// like `postgres-password.txt` or `pgdata/postgresql.conf`. Pure half of
/// `restore_uploads_tarball`'s pre-validation pass.
pub(super) fn uploads_entry_is_restorable(
    path: &Path,
    entry_type: tar::EntryType,
) -> Result<(), PostgresError> {
    if !matches!(
        entry_type,
        tar::EntryType::Regular | tar::EntryType::Directory
    ) {
        return Err(PostgresError::MigrationFailed(format!(
            "entry {:?} has unsupported type {:?}; only regular files and directories are restored",
            path, entry_type
        )));
    }
    if path.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        )
    }) {
        return Err(PostgresError::MigrationFailed(format!(
            "entry {:?} has an unsafe path",
            path
        )));
    }
    if !matches!(
        path.components().next(),
        Some(std::path::Component::Normal(name))
            if name == "uploads" || name == "private_uploads"
    ) {
        return Err(PostgresError::MigrationFailed(format!(
            "entry {:?} is not under uploads/ or private_uploads/",
            path
        )));
    }
    Ok(())
}

pub(super) const MAX_UPLOAD_RESTORE_ENTRIES: usize = 10_000;
pub(super) const MAX_UPLOAD_RESTORE_FILE_BYTES: u64 = 50 * 1024 * 1024;
pub(super) const MAX_UPLOAD_RESTORE_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

#[cfg(unix)]
pub(super) fn enforce_private_uploads_dir_modes(
    root: &Path,
    dir: &Path,
) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    let Ok(rel) = dir.strip_prefix(root) else {
        return Ok(());
    };
    let mut current = root.to_path_buf();
    for component in rel.components() {
        current.push(component);
        if current.exists() {
            std::fs::set_permissions(&current, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// Extract a `-uploads.tar.gz` into `data_dir` synchronously (meant to run under
/// `spawn_blocking`). Validates and copies each entry from one open archive
/// handle into a private staging directory (eliminating TOCTOU races), swaps
/// `uploads/` and `private_uploads/` with rollback on error, and ensures both
/// upload directories exist even if the tarball omitted one of them.
pub(super) fn restore_uploads_tarball_sync(
    data_dir: &Path,
    tarball_path: &Path,
) -> Result<(), PostgresError> {
    let file = std::fs::File::open(tarball_path)?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);

    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let staging_dir = data_dir.join(format!(".uploads-staging-{}", stamp));
    if staging_dir.exists() {
        std::fs::remove_dir_all(&staging_dir)?;
    }
    std::fs::create_dir_all(&staging_dir)?;

    let extract_result: Result<(), PostgresError> = (|| {
        let mut entry_count = 0usize;
        let mut total_bytes = 0u64;
        for entry in archive.entries()? {
            entry_count += 1;
            if entry_count > MAX_UPLOAD_RESTORE_ENTRIES {
                return Err(PostgresError::MigrationFailed(format!(
                    "Refusing uploads archive: exceeds {} entry limit",
                    MAX_UPLOAD_RESTORE_ENTRIES
                )));
            }
            let entry = entry?;
            let path = entry.path()?.into_owned();
            let entry_type = entry.header().entry_type();
            uploads_entry_is_restorable(&path, entry_type).map_err(|err| {
                PostgresError::MigrationFailed(format!("Refusing uploads archive: {}", err))
            })?;

            let is_private = matches!(
                path.components().next(),
                Some(std::path::Component::Normal(name)) if name == "private_uploads"
            );
            let dest = staging_dir.join(&path);
            match entry_type {
                tar::EntryType::Directory => {
                    std::fs::create_dir_all(&dest)?;
                    #[cfg(unix)]
                    if is_private {
                        enforce_private_uploads_dir_modes(&staging_dir, &dest)?;
                    }
                }
                tar::EntryType::Regular => {
                    let remaining_total =
                        MAX_UPLOAD_RESTORE_TOTAL_BYTES.saturating_sub(total_bytes);
                    let max_for_file = MAX_UPLOAD_RESTORE_FILE_BYTES.min(remaining_total);
                    if entry.header().size()? > max_for_file {
                        return Err(PostgresError::MigrationFailed(format!(
                            "Refusing uploads archive: entry {:?} exceeds size limits",
                            path
                        )));
                    }
                    if let Some(parent) = dest.parent() {
                        std::fs::create_dir_all(parent)?;
                        #[cfg(unix)]
                        if is_private {
                            enforce_private_uploads_dir_modes(&staging_dir, parent)?;
                        }
                    }
                    let mut opts = OpenOptions::new();
                    opts.write(true).create_new(true);
                    #[cfg(unix)]
                    if is_private {
                        use std::os::unix::fs::OpenOptionsExt;
                        opts.mode(0o600);
                    }
                    let mut out = opts.open(&dest)?;
                    let mut limited = entry.take(max_for_file + 1);
                    let written = std::io::copy(&mut limited, &mut out)?;
                    if written > max_for_file {
                        return Err(PostgresError::MigrationFailed(format!(
                            "Refusing uploads archive: entry {:?} exceeded size limit while reading",
                            path
                        )));
                    }
                    out.flush()?;
                    total_bytes += written;
                }
                _ => unreachable!("uploads_entry_is_restorable restricts to Regular/Directory"),
            }
        }
        Ok(())
    })();

    if let Err(err) = extract_result {
        let _ = std::fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    // Ensure both upload trees always exist after a restore, even when the
    // archive omitted an empty directory.
    for name in ["uploads", "private_uploads"] {
        let dir = staging_dir.join(name);
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        if name == "private_uploads" {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }

    let mut retired: Vec<(PathBuf, PathBuf)> = Vec::new();
    for name in ["uploads", "private_uploads"] {
        let live_dir = data_dir.join(name);
        if live_dir.exists() {
            let aside = data_dir.join(format!("{}.prerestore-{}", name, stamp));
            if let Err(err) = std::fs::rename(&live_dir, &aside) {
                for (moved_aside, orig) in retired {
                    let _ = std::fs::rename(&moved_aside, &orig);
                }
                let _ = std::fs::remove_dir_all(&staging_dir);
                return Err(err.into());
            }
            retired.push((aside, live_dir));
        }
    }

    let mut install_err: Option<std::io::Error> = None;
    for name in ["uploads", "private_uploads"] {
        let staged = staging_dir.join(name);
        let live_dir = data_dir.join(name);
        if let Err(err) = std::fs::rename(&staged, &live_dir) {
            install_err = Some(err);
            break;
        }
    }

    if let Some(err) = install_err {
        let mut stranded: Vec<PathBuf> = Vec::new();
        for (aside, original) in retired {
            let _ = std::fs::remove_dir_all(&original);
            if std::fs::rename(&aside, &original).is_err() && aside.exists() {
                stranded.push(aside);
            }
        }
        let _ = std::fs::remove_dir_all(&staging_dir);
        let rollback_note = if stranded.is_empty() {
            "the previous uploads directories were restored in place".to_string()
        } else {
            format!(
                "the previous uploads directories could not be moved back; they are preserved at {}",
                stranded
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        return Err(PostgresError::MigrationFailed(format!(
            "uploads restore failed: {}. {}",
            err, rollback_note
        )));
    }

    let _ = std::fs::remove_dir_all(&staging_dir);
    for (aside, _) in retired {
        let _ = std::fs::remove_dir_all(&aside);
    }
    Ok(())
}

pub(super) async fn restore_uploads_tarball(tarball_path: &Path) -> Result<(), PostgresError> {
    let data_dir = get_data_directory();
    let tarball = tarball_path.to_path_buf();
    tokio::task::spawn_blocking(move || restore_uploads_tarball_sync(&data_dir, &tarball))
        .await
        .map_err(|err| {
            PostgresError::MigrationFailed(format!("uploads restore task failed: {}", err))
        })?
}

/// A managed-restore request that has passed validation: the named dump is a
/// managed file that `pg_restore --list` can read, and its uploads partner
/// (when the pair has one) is located. Splitting this out lets the command
/// validate BEFORE stopping the backend sidecar — a bad filename or
/// unreadable dump must not bounce the app for nothing.
pub struct PreparedRestore {
    filename: String,
    dump_path: PathBuf,
    uploads_path: Option<PathBuf>,
}

/// Validate a managed-restore request without changing any state: resolve
/// the bare managed filename, verify the dump reads, locate the paired
/// uploads tarball. The selected dump is verified with
/// `delete_on_failure: false` — it may be the user's only recovery copy, so
/// a failed check never deletes it.
pub async fn prepare_restore(
    app_handle: &AppHandle,
    filename: &str,
) -> Result<PreparedRestore, PostgresError> {
    let dump_path = resolve_managed_dump(filename)?;
    verify_backup_dump(app_handle, &dump_path, false).await?;
    let uploads_path = {
        let stem = filename.trim_end_matches(BACKUP_FILE_SUFFIX);
        let candidate = backups_directory().join(format!("{}{}", stem, UPLOADS_FILE_SUFFIX));
        is_managed_uploads_file(&candidate).then_some(candidate)
    };
    Ok(PreparedRestore {
        filename: filename.to_string(),
        dump_path,
        uploads_path,
    })
}

/// The destructive half of a same-version restore: replace the live database
/// (and uploads) with the validated backup. The caller must hold the
/// [`BackupRestoreGuard`] (it is consumed here) and have stopped the backend
/// sidecar — that keeps a scheduled or manual backup from dumping a
/// half-restored database or pruning the restore source mid-flight.
///
/// A fresh safety dump is taken first — if the restore fails, the safety
/// dump is restored back automatically (best effort) and named in the error
/// either way. `pg_restore --clean` is not transactional, so a mid-restore
/// failure can leave a half-restored database; the safety dump is the
/// mitigation, which is why rollback is attempted immediately rather than
/// left to the user.
/// Recreate `hotel_management` from scratch before `pg_restore`, eliminating
/// `--clean` dependency failures when restoring a dump that predates newer
/// foreign-key-dependent tables.
pub(super) async fn reset_database_for_restore(
    app_handle: &AppHandle,
) -> Result<(), PostgresError> {
    let sql = format!(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = {db_lit} AND pid <> pg_backend_pid();\nDROP DATABASE IF EXISTS {db};\nCREATE DATABASE {db} ENCODING 'UTF8';\n",
        db = POSTGRES_DB,
        db_lit = sql_string_literal(POSTGRES_DB),
    );
    run_psql_stdin_sql_in_database(
        app_handle,
        "postgres",
        "psql reset desktop database",
        &sql,
        None,
    )
    .await?;

    let ext_sql: String = ALLOWED_RESTORE_EXTENSIONS
        .iter()
        .map(|ext| format!("CREATE EXTENSION IF NOT EXISTS \"{ext}\";\n"))
        .collect();
    run_psql_stdin_sql_in_database(
        app_handle,
        POSTGRES_DB,
        "preinstall allowlisted extensions before restore",
        &ext_sql,
        None,
    )
    .await?;
    Ok(())
}

pub(super) async fn restore_and_patch_database(
    app_handle: &AppHandle,
    dump_path: &Path,
) -> Result<(), PostgresError> {
    reset_database_for_restore(app_handle).await?;
    restore_backup_dump(app_handle, dump_path).await?;
    run_database_setup(app_handle).await
}

pub async fn restore_prepared(
    app_handle: &AppHandle,
    prepared: PreparedRestore,
    _guard: BackupRestoreGuard,
) -> Result<RestoreSummary, PostgresError> {
    // Safety net: a pre-restore dump the user can roll back to. Uses the same
    // managed naming so it lands in the list and prunes naturally.
    let safety_path = backup_database_inner(app_handle, None).await?;
    let safety_name = safety_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    if let Err(err) = restore_and_patch_database(app_handle, &prepared.dump_path).await {
        // Best-effort auto-rollback to the pre-restore state.
        let rollback_note = match restore_and_patch_database(app_handle, &safety_path).await {
            Ok(()) => format!(
                "The pre-restore state was rolled back automatically (safety backup: {}).",
                safety_name
            ),
            Err(rb) => format!(
                "Automatic rollback also failed ({}); restore {} manually to recover the pre-restore state.",
                rb, safety_name
            ),
        };
        return Err(PostgresError::MigrationFailed(format!(
            "Restore of {} failed: {}. {}",
            prepared.filename, err, rollback_note
        )));
    }

    if let Some(tarball) = &prepared.uploads_path {
        restore_uploads_tarball(tarball).await.map_err(|err| {
            PostgresError::MigrationFailed(format!(
                "Database restored but uploads restore failed: {}. Database state is from {}; uploaded files may be inconsistent.",
                err, prepared.filename
            ))
        })?;
    }

    Ok(RestoreSummary {
        restored_backup: prepared.filename,
        restored_uploads: prepared
            .uploads_path
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string())),
        safety_backup: safety_name,
    })
}

/// Guided PostgreSQL build upgrade: retire the incompatible data directory, create
/// a fresh cluster with the bundled version, and restore the latest backup.
///
/// Safety guarantees:
/// - The old data directory is NEVER deleted — it is renamed aside and left on disk.
/// - If ANY step fails, PostgreSQL is stopped, the half-built new cluster is
///   removed, the retired directory is renamed back to its original name, and a
///   descriptive error is returned so the system ends in the pre-upgrade state.
/// - If no backup exists, no destructive action is taken.
pub async fn upgrade_database_from_backup(
    app_handle: &AppHandle,
) -> Result<UpgradeSummary, PostgresError> {
    // Same exclusion as manual restores/backups: the upgrade rewrites the
    // database and the upload trees, and a second concurrent invocation
    // would double-rename the retired data directory.
    let _guard = try_begin_backup_or_restore().ok_or(PostgresError::OperationInProgress)?;

    let bundled_version = detect_bundled_postgres_version(app_handle).await?;

    // (a) Verify the mismatch state still holds.
    let Some(found_major) = read_pgdata_version()? else {
        return Err(PostgresError::MigrationFailed(
            "No PostgreSQL data directory present; nothing to upgrade.".to_string(),
        ));
    };
    let found_build_marker = read_pgdata_build_identity()?;
    let found_version = match classify_pgdata_compatibility(
        Some(&found_major),
        found_build_marker.as_deref(),
        &bundled_version,
    ) {
        DataDirectoryCompatibility::Incompatible { found } => found,
        DataDirectoryCompatibility::Compatible
        | DataDirectoryCompatibility::CompatibleLegacyMarkerMissing => {
            return Err(PostgresError::MigrationFailed(format!(
                "Data directory is already compatible with PostgreSQL {}; no upgrade needed.",
                bundled_version.build_identity
            )));
        }
    };

    // Require a backup before doing anything destructive.
    let Some(latest) = latest_backup_pair() else {
        return Err(PostgresError::MigrationFailed(format!(
            "No backup available to restore. The existing PostgreSQL {} data directory has been left untouched. To recover, install a desktop build matching PostgreSQL {} to read the existing data and create a logical backup before upgrading.",
            found_version, found_version
        )));
    };
    let backup_path = latest.dump_path;

    let pgdata = get_pgdata_dir();
    let retired_version_label: String = found_version
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    let retired_dir = pgdata.with_file_name(format!(
        "pgdata-pg{}-retired-{}",
        retired_version_label,
        chrono::Utc::now().format("%Y%m%dT%H%M%SZ")
    ));

    // Make sure nothing is holding the old cluster; ignore errors (it should not
    // be running because we refuse to start on mismatch).
    let _ = stop_postgres(app_handle).await;

    // (b) Rename the old data dir aside — NEVER delete it.
    log::info!(
        "Retiring incompatible PostgreSQL {} data directory {:?} -> {:?}",
        found_version,
        pgdata,
        retired_dir
    );
    std::fs::rename(&pgdata, &retired_dir).map_err(|err| {
        PostgresError::MigrationFailed(format!(
            "Failed to retire old data directory {:?}: {}. No changes were made.",
            pgdata, err
        ))
    })?;

    // From here on, any failure must roll back: remove the new cluster and
    // rename the retired directory back to the original name.
    let rollback = |context: String| -> PostgresError {
        log::error!(
            "Upgrade failed ({}); rolling back to pre-upgrade state",
            context
        );
        // Best-effort: remove a half-built new cluster if one exists.
        if pgdata.exists()
            && let Err(err) = std::fs::remove_dir_all(&pgdata)
        {
            log::error!(
                "Rollback: failed to remove half-built data directory {:?}: {}",
                pgdata,
                err
            );
        }
        // Restore the original data directory name.
        if let Err(err) = std::fs::rename(&retired_dir, &pgdata) {
            log::error!(
                "Rollback: failed to restore data directory {:?} -> {:?}: {}. The pre-upgrade data is preserved at {:?}.",
                retired_dir,
                pgdata,
                err,
                retired_dir
            );
            return PostgresError::MigrationFailed(format!(
                "{}. Additionally, automatic rollback could not restore the data directory; your original data is preserved at {:?} and must be renamed back to {:?} manually.",
                context, retired_dir, pgdata
            ));
        }
        PostgresError::MigrationFailed(format!(
            "{}. The system was rolled back to its pre-upgrade state; your original data is intact.",
            context
        ))
    };

    // (c) Create a fresh cluster with the bundled version.
    if let Err(err) = init_postgres_data_dir(app_handle, &bundled_version).await {
        return Err(rollback(format!("initdb of fresh cluster failed: {}", err)));
    }

    // (d) Start postgres.
    if let Err(err) = start_postgres(app_handle, &bundled_version).await {
        return Err(rollback(format!("starting fresh cluster failed: {}", err)));
    }
    if let Err(err) = ensure_postgres_password_auth(app_handle).await {
        let _ = stop_postgres(app_handle).await;
        return Err(rollback(format!("configuring role auth failed: {}", err)));
    }

    // Create the target database before restoring into it.
    if let Err(err) = create_database_if_needed(app_handle).await {
        let _ = stop_postgres(app_handle).await;
        return Err(rollback(format!("creating database failed: {}", err)));
    }

    // (e) Restore the latest backup dump.
    if let Err(err) = restore_backup_dump(app_handle, &backup_path).await {
        let _ = stop_postgres(app_handle).await;
        return Err(rollback(format!(
            "restore of backup {:?} failed: {}",
            backup_path, err
        )));
    }

    // (f) Run the migrations / schema bootstrap step (idempotent). This
    // must complete BEFORE the uploads restore: restore_uploads_tarball
    // deletes its retired-aside copies of the live upload trees on success,
    // so if setup failed after a successful uploads restore the rollback
    // would return the pre-upgrade database while uploads had already been
    // reset to backup state — losing files uploaded since that backup.
    if let Err(err) = run_database_setup(app_handle).await {
        let _ = stop_postgres(app_handle).await;
        return Err(rollback(format!(
            "post-restore database setup failed: {}",
            err
        )));
    }

    // (g) Restore uploaded files when the backup pair carries them. Runs
    // last so the live trees stay untouched until the database half has
    // committed; a failure here re-enters rollback() with the uploads dirs
    // already put back (or named as stranded asides) by
    // restore_uploads_tarball itself.
    if let Some(tarball) = &latest.uploads_path
        && let Err(err) = restore_uploads_tarball(tarball).await
    {
        let _ = stop_postgres(app_handle).await;
        return Err(rollback(format!(
            "uploads restore from {:?} failed: {}",
            tarball, err
        )));
    }

    // (h) Success.
    log::info!(
        "Guided upgrade complete: PostgreSQL {} -> {}, restored {:?}, retired old data at {:?}",
        found_version,
        bundled_version.build_identity,
        backup_path,
        retired_dir
    );
    Ok(UpgradeSummary {
        restored_backup: backup_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string(),
        restored_uploads: latest.uploads_path.and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
        }),
        retired_data_dir: retired_dir.to_string_lossy().to_string(),
        from_version: found_version,
        to_version: bundled_version.build_identity,
    })
}
