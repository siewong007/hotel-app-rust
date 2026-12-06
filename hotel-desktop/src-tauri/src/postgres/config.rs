use super::*;

/// Get the path to PostgreSQL binaries
pub(super) fn get_pgsql_bin_dir(app_handle: &AppHandle) -> PathBuf {
    let resource_dir = app_handle
        .path()
        .resource_dir()
        .unwrap_or_else(|_| PathBuf::from("."));

    // Strip the \\?\ extended-length path prefix on Windows as PostgreSQL can't handle it
    let path_str = resource_dir.to_string_lossy();
    let clean_path = if let Some(stripped) = path_str.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        resource_dir
    };

    clean_path.join("pgsql").join("bin")
}

/// Get the PostgreSQL data directory
pub(super) fn get_pgdata_dir() -> PathBuf {
    get_data_directory().join("pgdata")
}

/// Check if PostgreSQL data directory is initialized
pub(super) fn is_pgdata_initialized() -> bool {
    get_pgdata_dir().join("PG_VERSION").exists()
}

pub(super) fn read_pgdata_version() -> Result<Option<String>, std::io::Error> {
    let version_path = get_pgdata_dir().join("PG_VERSION");
    if !version_path.exists() {
        return Ok(None);
    }

    Ok(Some(
        std::fs::read_to_string(version_path)?.trim().to_string(),
    ))
}

pub(super) fn pgdata_build_identity_path() -> PathBuf {
    get_pgdata_dir().join(POSTGRES_BUILD_IDENTITY_FILE)
}

pub(super) fn read_pgdata_build_identity() -> Result<Option<String>, std::io::Error> {
    let marker_path = pgdata_build_identity_path();
    if !marker_path.exists() {
        return Ok(None);
    }

    Ok(Some(
        std::fs::read_to_string(marker_path)?
            .trim()
            .to_ascii_lowercase(),
    ))
}

pub(super) fn write_pgdata_build_identity(build_identity: &str) -> Result<(), std::io::Error> {
    std::fs::write(
        pgdata_build_identity_path(),
        format!("{}\n", build_identity.to_ascii_lowercase()),
    )
}

pub(super) fn extract_postgres_build_version(version_text: &str) -> Option<PostgresBuildVersion> {
    version_text.split_whitespace().find_map(|part| {
        let version_token = part
            .trim_matches(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '.'))
            .to_ascii_lowercase();
        let major: String = version_token
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .collect();

        if major.is_empty() {
            return None;
        }

        // PostgreSQL 10+ GA minor releases are data-directory compatible, so
        // 19.1 normalizes to 19. Pre-release builds are not guaranteed to be
        // compatible and therefore retain their exact beta/RC/devel identity.
        let build_identity = if version_token.contains("beta")
            || version_token.contains("rc")
            || version_token.contains("devel")
        {
            version_token
        } else {
            major.clone()
        };

        Some(PostgresBuildVersion {
            major,
            build_identity,
        })
    })
}

pub(super) fn classify_pgdata_compatibility(
    data_major: Option<&str>,
    data_build_identity: Option<&str>,
    expected: &PostgresBuildVersion,
) -> DataDirectoryCompatibility {
    let Some(data_major) = data_major else {
        return DataDirectoryCompatibility::Compatible;
    };

    if data_major != expected.major {
        return DataDirectoryCompatibility::Incompatible {
            found: data_major.to_string(),
        };
    }

    if let Some(data_build_identity) = data_build_identity {
        if data_build_identity.eq_ignore_ascii_case(&expected.build_identity) {
            return DataDirectoryCompatibility::Compatible;
        }

        let found = if data_build_identity.is_empty() {
            format!("{} (empty desktop build marker)", data_major)
        } else {
            data_build_identity.to_string()
        };
        return DataDirectoryCompatibility::Incompatible { found };
    }

    if data_major == CONFIGURED_POSTGRES_MAJOR_VERSION {
        if expected.build_identity == LEGACY_UNMARKED_POSTGRES_BUILD_IDENTITY {
            return DataDirectoryCompatibility::CompatibleLegacyMarkerMissing;
        }

        return DataDirectoryCompatibility::Incompatible {
            found: format!(
                "{} (legacy unmarked desktop cluster, inferred {})",
                data_major, LEGACY_UNMARKED_POSTGRES_BUILD_IDENTITY
            ),
        };
    }

    DataDirectoryCompatibility::Incompatible {
        found: format!("{} (desktop build identity unknown)", data_major),
    }
}

pub(super) async fn bundled_binary_version(
    app_handle: &AppHandle,
    binary_name: &str,
) -> Result<(PostgresBuildVersion, String, PathBuf), PostgresError> {
    let pgsql_bin = get_pgsql_bin_dir(app_handle);
    let binary_path = pgsql_bin.join(format!("{}{}", binary_name, EXE_SUFFIX));

    if !binary_path.exists() {
        return Err(PostgresError::BinaryNotFound(
            binary_path.to_string_lossy().to_string(),
        ));
    }

    let current_path = std::env::var("PATH").unwrap_or_default();
    let new_path = format!(
        "{}{}{}",
        pgsql_bin.to_string_lossy(),
        PATH_SEP,
        current_path
    );

    let mut cmd = tokio::process::Command::new(&binary_path);
    cmd.arg("--version")
        .env("PATH", &new_path)
        .current_dir(&pgsql_bin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await?;

    if !output.status.success() {
        let details = command_output_details(&format!("{} --version", binary_name), &output);
        log::error!(
            "Failed to detect bundled PostgreSQL version from {:?}: {}",
            binary_path,
            details
        );
        return Err(PostgresError::VersionDetectionFailed(details));
    }

    let stdout = trimmed_lossy(&output.stdout);
    let stderr = trimmed_lossy(&output.stderr);
    let version_text = if stdout == "<empty>" { stderr } else { stdout };
    let Some(version) = extract_postgres_build_version(&version_text) else {
        let details = format!(
            "could not parse build version from {:?} output: {}",
            binary_path, version_text
        );
        log::error!("{}", details);
        return Err(PostgresError::VersionDetectionFailed(details));
    };

    Ok((version, version_text, binary_path))
}

pub(super) async fn detect_bundled_postgres_version(
    app_handle: &AppHandle,
) -> Result<PostgresBuildVersion, PostgresError> {
    let (postgres_build, postgres_version, postgres_path) =
        bundled_binary_version(app_handle, "postgres").await?;
    let (initdb_build, initdb_version, initdb_path) =
        bundled_binary_version(app_handle, "initdb").await?;
    let (pg_ctl_build, pg_ctl_version, pg_ctl_path) =
        bundled_binary_version(app_handle, "pg_ctl").await?;

    log::info!(
        "Bundled PostgreSQL binary {:?} reports: {}",
        postgres_path,
        postgres_version
    );
    log::info!(
        "Bundled initdb binary {:?} reports: {}",
        initdb_path,
        initdb_version
    );
    log::info!(
        "Bundled pg_ctl binary {:?} reports: {}",
        pg_ctl_path,
        pg_ctl_version
    );

    if postgres_build != initdb_build || postgres_build != pg_ctl_build {
        let details = format!(
            "bundled PostgreSQL binaries are inconsistent: {:?} reports {}, {:?} reports {}, and {:?} reports {}",
            postgres_path,
            postgres_build.build_identity,
            initdb_path,
            initdb_build.build_identity,
            pg_ctl_path,
            pg_ctl_build.build_identity
        );
        log::error!("{}", details);
        return Err(PostgresError::VersionDetectionFailed(details));
    }

    if postgres_build.major != CONFIGURED_POSTGRES_MAJOR_VERSION
        || postgres_build.build_identity != CONFIGURED_POSTGRES_BUILD_IDENTITY
    {
        let details = format!(
            "bundled PostgreSQL build {} (major {}) does not match configured resource build {} (major {})",
            postgres_build.build_identity,
            postgres_build.major,
            CONFIGURED_POSTGRES_BUILD_IDENTITY,
            CONFIGURED_POSTGRES_MAJOR_VERSION
        );
        log::error!("{}", details);
        return Err(PostgresError::VersionDetectionFailed(details));
    }

    let _ = BUNDLED_POSTGRES_VERSION.set(postgres_build.clone());
    Ok(postgres_build)
}

pub(super) fn cached_bundled_postgres_version() -> PostgresBuildVersion {
    BUNDLED_POSTGRES_VERSION
        .get()
        .cloned()
        .unwrap_or_else(|| PostgresBuildVersion {
            major: CONFIGURED_POSTGRES_MAJOR_VERSION.to_string(),
            build_identity: CONFIGURED_POSTGRES_BUILD_IDENTITY.to_string(),
        })
}

pub(super) fn ensure_pgdata_version_compatible(
    expected: &PostgresBuildVersion,
) -> Result<(), PostgresError> {
    let data_major = read_pgdata_version()?;
    let data_build_identity = read_pgdata_build_identity()?;

    match classify_pgdata_compatibility(
        data_major.as_deref(),
        data_build_identity.as_deref(),
        expected,
    ) {
        DataDirectoryCompatibility::Compatible => Ok(()),
        DataDirectoryCompatibility::CompatibleLegacyMarkerMissing => {
            write_pgdata_build_identity(&expected.build_identity)?;
            log::info!(
                "Recorded PostgreSQL desktop build identity {} for legacy unmarked data directory {:?}",
                expected.build_identity,
                get_pgdata_dir()
            );
            Ok(())
        }
        DataDirectoryCompatibility::Incompatible { found } => {
            log::error!(
                "PostgreSQL data directory build {} is incompatible with bundled PostgreSQL {} at {:?}",
                found,
                expected.build_identity,
                get_pgdata_dir()
            );
            Err(PostgresError::IncompatibleDataDirectory {
                found,
                expected: expected.build_identity.clone(),
            })
        }
    }
}

pub(super) async fn refuse_if_pgdata_version_mismatch(
    expected: &PostgresBuildVersion,
) -> Result<(), PostgresError> {
    ensure_pgdata_version_compatible(expected)
}

pub(super) fn trimmed_lossy(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).trim().to_string();
    if text.is_empty() {
        "<empty>".to_string()
    } else {
        text
    }
}

pub(super) fn command_output_details(command_name: &str, output: &Output) -> String {
    format!(
        "{} exited with code {:?}\nstdout:\n{}\nstderr:\n{}",
        command_name,
        output.status.code(),
        trimmed_lossy(&output.stdout),
        trimmed_lossy(&output.stderr)
    )
}

pub(super) fn tail_text(path: &Path, max_lines: usize) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut lines: Vec<&str> = content.lines().rev().take(max_lines).collect();
    lines.reverse();

    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

pub(super) fn postgres_startup_log_details(log_file: &Path) -> String {
    match tail_text(log_file, 120) {
        Some(tail) => format!("startup log {}:\n{}", log_file.display(), tail),
        None => format!("startup log {} is missing or empty", log_file.display()),
    }
}

pub(super) fn generate_postgres_password() -> String {
    let bytes: [u8; 32] = rand::rng().random();
    hex::encode(bytes)
}

pub(super) fn postgres_password_file_path() -> PathBuf {
    get_data_directory().join(POSTGRES_PASSWORD_FILE)
}

pub(super) fn tighten_secret_file_permissions(path: &Path) -> Result<(), std::io::Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }

    #[cfg(not(unix))]
    let _ = path;

    Ok(())
}

pub(super) fn read_postgres_password_at(path: &Path) -> Result<Option<String>, PostgresError> {
    if !path.exists() {
        return Ok(None);
    }

    tighten_secret_file_permissions(path)?;
    let password = std::fs::read_to_string(path)?.trim().to_string();
    if password.is_empty() {
        return Ok(None);
    }

    Ok(Some(password))
}

pub(super) fn read_postgres_password_file() -> Result<Option<String>, PostgresError> {
    read_postgres_password_at(&postgres_password_file_path())
}

pub(super) fn write_postgres_password_at(path: &Path, password: &str) -> Result<(), PostgresError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    match options.open(path) {
        Ok(mut file) => {
            file.write_all(password.as_bytes())?;
            file.write_all(b"\n")?;
            file.flush()?;
            tighten_secret_file_permissions(path)?;
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            tighten_secret_file_permissions(path)?;
            let existing = std::fs::read_to_string(path).unwrap_or_default();
            if !existing.trim().is_empty() {
                return Ok(());
            }
            // Recover cleanly if a previous crash left an empty 0-byte credential file.
            let parent = path.parent().unwrap_or_else(|| Path::new("."));
            let tmp_name = format!(".postgres-password.tmp.{}", std::process::id());
            let tmp_path = parent.join(tmp_name);
            let _ = std::fs::remove_file(&tmp_path);
            let mut tmp_opts = OpenOptions::new();
            tmp_opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                tmp_opts.mode(0o600);
            }
            let mut tmp_file = tmp_opts.open(&tmp_path)?;
            tmp_file.write_all(password.as_bytes())?;
            tmp_file.write_all(b"\n")?;
            tmp_file.flush()?;
            drop(tmp_file);
            std::fs::rename(&tmp_path, path)?;
            tighten_secret_file_permissions(path)?;
            Ok(())
        }
        Err(err) => Err(err.into()),
    }
}

pub(super) fn write_postgres_password_file(password: &str) -> Result<(), PostgresError> {
    write_postgres_password_at(&postgres_password_file_path(), password)
}

pub(super) fn read_or_create_postgres_password() -> Result<String, PostgresError> {
    if let Some(password) = read_postgres_password_file()? {
        return Ok(password);
    }

    let password = generate_postgres_password();
    write_postgres_password_file(&password)?;
    log::info!(
        "Generated local PostgreSQL credential at {:?}",
        postgres_password_file_path()
    );
    read_postgres_password_file()?.ok_or_else(|| {
        PostgresError::MigrationFailed("Failed to persist PostgreSQL credential".to_string())
    })
}

pub(super) fn totp_encryption_key_file_path() -> PathBuf {
    get_data_directory().join(TOTP_ENCRYPTION_KEY_FILE)
}

pub fn read_or_create_totp_encryption_key() -> Result<String, PostgresError> {
    let path = totp_encryption_key_file_path();
    if let Some(key) = read_postgres_password_at(&path)? {
        return Ok(key);
    }

    let key = generate_postgres_password();
    write_postgres_password_at(&path, &key)?;
    log::info!("Generated local TOTP encryption key at {:?}", path);
    read_postgres_password_at(&path)?.ok_or_else(|| {
        PostgresError::MigrationFailed("Failed to persist TOTP encryption key".to_string())
    })
}
