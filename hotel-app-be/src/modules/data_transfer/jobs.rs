//! Backup-import pipeline: staged uploads, preview, and the background
//! import-job registry behind `upload → preview → execute → poll`.
//!
//! Uploads stream to `<private_uploads>/data-transfer/upload-<uuid>.json`
//! through a `.part` temp file, so a preview or job never opens a half-written
//! body. `private_uploads` resolves relative to the process working directory
//! — the same convention eKYC and payment receipts use (`/app` in the
//! container, bind-mounted from the host, never publicly served).
//!
//! An execute spawns a `tokio` job rather than holding the request open: the
//! registry in [`IMPORT_JOBS`] is process-local state the status endpoint and
//! the upload lifecycle guards read; finished jobs expire after one hour.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use axum::body::Body;
use futures_core::Stream;
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use sqlx::Connection;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use super::crypto::{DecryptingReader, ENVELOPE_MAGIC, is_encrypted_backup};
use super::repository::{
    DataTransferRepository, ForeignKeyRef, PkLookup, QualifiedTable, TransferTable, transfer_order,
};
use super::service::{
    AUDIT_USER_FK_COLUMNS, EXCLUDED_TABLES, TransferTier, backup_environment,
    current_schema_revision, expand_full_overwrite_tables, is_identity_checked,
    is_never_imported_key, is_transferable_key, protected_table_keys, table_is_sensitive,
};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::{
    AuditEvent, BackupFile, BackupImportMode, ConflictPolicy, ImportEntityOutcome,
    ImportExecuteRequest, ImportExecuteResponse, ImportJobReport, ImportJobResult, ImportJobState,
    ImportJobStatus, ImportPreview, ImportPreviewEntity, ImportRelationshipProblem, JobProgress,
    UploadResponse,
};

/// Staging root for in-flight backup uploads — `private_uploads` resolves
/// relative to the working directory exactly like
/// `ekyc::validation::EKYC_UPLOAD_DIR` (`/app/private_uploads` in the
/// container, bind-mounted from the host).
pub const DATA_TRANSFER_UPLOAD_DIR: &str = "private_uploads/data-transfer";

/// Hard cap enforced while the body streams — the route-level
/// `DefaultBodyLimit` only governs buffering extractors, so the upload loop
/// counts bytes itself and aborts past this.
const MAX_UPLOAD_BYTES: u64 = 256 * 1024 * 1024;

/// Bytes sniffed for `detectedFormat` on upload and for format detection
/// inside preview/execute. Every writer this service emits puts the format
/// markers well inside 4 KB.
const SNIFF_PREFIX_BYTES: usize = 4096;
/// Prefix of the parse error for retired export formats.
const RETIRED_FORMAT_ERROR: &str = "the file uses a retired export format";

/// Staged files abandoned past this age are swept on startup and per upload.
const STAGED_UPLOAD_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// Finished jobs stay queryable for this long, then drop out of the registry.
const FINISHED_JOB_TTL: Duration = Duration::from_secs(60 * 60);

/// How often the job writes progress mid-entity (every entity boundary is an
/// update too — these cover entities with thousands of rows).
const PROGRESS_UPDATE_EVERY: u64 = 5_000;

/// `WHERE pk = ANY($1)` chunk size for the preview's new/existing diff.
const PK_LOOKUP_BATCH: usize = 5_000;

// ---------------------------------------------------------------------------
// Staged uploads
// ---------------------------------------------------------------------------

/// The directory uploads stage into. Exposed so `main.rs` can sweep at
/// startup without re-encoding the path.
pub fn staged_upload_dir() -> PathBuf {
    PathBuf::from(DATA_TRANSFER_UPLOAD_DIR)
}

fn staged_part_path(dir: &Path, upload_id: Uuid) -> PathBuf {
    dir.join(format!("upload-{upload_id}.part"))
}

fn staged_json_path(dir: &Path, upload_id: Uuid) -> PathBuf {
    dir.join(format!("upload-{upload_id}.json"))
}

fn staged_upload_path(upload_id: Uuid) -> PathBuf {
    staged_json_path(&staged_upload_dir(), upload_id)
}

/// Delete `upload-*.{part,json}` files older than [`STAGED_UPLOAD_TTL`].
/// Best-effort: called at startup and on every upload, so individual failures
/// only log. A live job's file is always younger than its own lifetime, so
/// the sweep can never delete a file a job still needs.
pub fn sweep_staged_uploads(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let cutoff = SystemTime::now() - STAGED_UPLOAD_TTL;
    let mut removed = 0_u32;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with("upload-") || !(name.ends_with(".json") || name.ends_with(".part")) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .map(|modified| modified < cutoff)
            .unwrap_or(false);
        if stale && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    if removed > 0 {
        log::info!("swept {removed} stale staged data-transfer upload(s)");
    }
}

/// Why an upload never became a staged file. `PayloadTooLarge` maps to a 413
/// response the [`ApiError`] enum has no variant for, so the handler
/// translates this enum itself.
#[derive(Debug)]
pub enum StageUploadError {
    PayloadTooLarge,
    BadRequest(String),
    Internal(ApiError),
}

fn stage_internal(context: &str, error: impl std::fmt::Display) -> StageUploadError {
    log::error!("data-transfer upload staging failed ({context}): {error}");
    StageUploadError::Internal(ApiError::Internal(
        "could not store the uploaded backup".to_string(),
    ))
}

static UPLOAD_OWNERS: OnceLock<Mutex<HashMap<Uuid, i64>>> = OnceLock::new();

fn upload_owners() -> &'static Mutex<HashMap<Uuid, i64>> {
    UPLOAD_OWNERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_upload_owners() -> std::sync::MutexGuard<'static, HashMap<Uuid, i64>> {
    upload_owners()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn record_upload_owner(upload_id: Uuid, owner_user_id: i64) {
    let mut owners = lock_upload_owners();
    owners.retain(|id, _| *id == upload_id || staged_upload_path(*id).exists());
    owners.insert(upload_id, owner_user_id);
}

fn remove_upload_owner(upload_id: Uuid) {
    lock_upload_owners().remove(&upload_id);
}

fn upload_owner(upload_id: Uuid) -> Option<i64> {
    lock_upload_owners().get(&upload_id).copied()
}

/// Ensures an HTTP caller owns `upload_id` or holds `super_admin` before any
/// inspection, execution, or deletion touches the staged upload on disk.
pub async fn ensure_upload_owner_or_super_admin(
    pool: &DbPool,
    actor_user_id: i64,
    upload_id: Uuid,
) -> Result<(), ApiError> {
    if upload_owner(upload_id) == Some(actor_user_id) {
        return Ok(());
    }
    crate::core::middleware::ensure_super_admin(pool, actor_user_id).await
}

/// Stream the request body to `<staging>/upload-<uuid>.part`, rename to
/// `.json` once complete, and report the sniffed format. The `.part` file is
/// deleted whenever the upload aborts — incomplete bodies never reach the
/// staging set the sweep and the endpoints look at.
pub async fn stage_backup_upload(body: Body) -> Result<UploadResponse, StageUploadError> {
    let dir = staged_upload_dir();
    stage_backup_upload_to(body, &dir, MAX_UPLOAD_BYTES).await
}

const MAX_STAGED_UPLOADS_PER_USER: usize = 3;
const MAX_TOTAL_STAGED_BYTES: u64 = 1024 * 1024 * 1024;

fn total_staged_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            if name.starts_with("upload-") && (name.ends_with(".json") || name.ends_with(".part")) {
                entry.metadata().ok().map(|meta| meta.len())
            } else {
                None
            }
        })
        .sum()
}

/// Stage an HTTP upload and bind its UUID to `owner_user_id` so other staff
/// users cannot preview, execute, or discard another operator's staged file.
pub async fn stage_backup_upload_for_user(
    owner_user_id: i64,
    body: Body,
) -> Result<UploadResponse, StageUploadError> {
    let dir = staged_upload_dir();
    let dir_for_sweep = dir.clone();
    let _ = tokio::task::spawn_blocking(move || sweep_staged_uploads(&dir_for_sweep)).await;
    {
        let mut owners = lock_upload_owners();
        owners.retain(|id, _| staged_upload_path(*id).exists());
        let user_count = owners
            .values()
            .filter(|&&owner| owner == owner_user_id)
            .count();
        if user_count >= MAX_STAGED_UPLOADS_PER_USER {
            return Err(StageUploadError::BadRequest(
                "Too many pending backup uploads. Please discard or finish existing uploads before staging another."
                    .to_string(),
            ));
        }
    }
    let dir_for_bytes = dir.clone();
    let staged_total = tokio::task::spawn_blocking(move || total_staged_bytes(&dir_for_bytes))
        .await
        .unwrap_or(0);
    if staged_total >= MAX_TOTAL_STAGED_BYTES {
        return Err(StageUploadError::BadRequest(
            "Backup upload staging capacity is full. Please try again after existing uploads are processed or cleared."
                .to_string(),
        ));
    }
    let response = stage_backup_upload_to(body, &dir, MAX_UPLOAD_BYTES).await?;
    record_upload_owner(response.upload_id, owner_user_id);
    Ok(response)
}

/// The staging loop with its target directory and byte cap parameterized —
/// tests exercise the cap through this without buffering a real 256 MB body.
pub async fn stage_backup_upload_to(
    body: Body,
    dir: &Path,
    max_bytes: u64,
) -> Result<UploadResponse, StageUploadError> {
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|error| stage_internal("create staging dir", error))?;
    let dir_for_sweep = dir.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || sweep_staged_uploads(&dir_for_sweep)).await;

    let upload_id = Uuid::new_v4();
    let part_path = staged_part_path(dir, upload_id);
    let json_path = staged_json_path(dir, upload_id);

    let mut file = tokio::fs::File::create(&part_path)
        .await
        .map_err(|error| stage_internal("create temp file", error))?;
    let mut stream = std::pin::pin!(body.into_data_stream());
    let mut sniff = Vec::with_capacity(SNIFF_PREFIX_BYTES);
    let mut total = 0_u64;
    // The file must be either a JSON backup object (`{...}`) or a sealed
    // `ENVELOPE_MAGIC` binary envelope (magic right at byte 0). Buffer only
    // long enough to distinguish the magic header across small chunks, while
    // counting every byte (including leading whitespace) against `max_bytes`.
    enum UploadPrefixState {
        Pending { buf: Vec<u8>, saw_whitespace: bool },
        Active,
    }
    let mut prefix_state = UploadPrefixState::Pending {
        buf: Vec::new(),
        saw_whitespace: false,
    };

    let outcome: Result<u64, StageUploadError> = async {
        while let Some(chunk) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            let bytes = chunk.map_err(|error| stage_internal("read body", error))?;
            // Every received byte counts toward the cap BEFORE any prefix
            // trimming — an unbounded whitespace prefix must not bypass the
            // mid-stream limit.
            total += bytes.len() as u64;
            if total > max_bytes {
                return Err(StageUploadError::PayloadTooLarge);
            }
            if bytes.is_empty() {
                continue;
            }

            let slice_to_write: std::borrow::Cow<'_, [u8]> = match &mut prefix_state {
                UploadPrefixState::Pending {
                    buf,
                    saw_whitespace,
                } => {
                    if *saw_whitespace {
                        match bytes.iter().position(|byte| !byte.is_ascii_whitespace()) {
                            None => continue,
                            Some(pos) if bytes[pos] == b'{' => {
                                prefix_state = UploadPrefixState::Active;
                                std::borrow::Cow::Borrowed(&bytes[pos..])
                            }
                            Some(_) => {
                                return Err(StageUploadError::BadRequest(
                                    "the uploaded file must be a JSON document or an encrypted backup".to_string(),
                                ));
                            }
                        }
                    } else {
                        buf.extend_from_slice(&bytes);
                        if buf.starts_with(ENVELOPE_MAGIC) {
                            let owned = std::mem::take(buf);
                            prefix_state = UploadPrefixState::Active;
                            std::borrow::Cow::Owned(owned)
                        } else if ENVELOPE_MAGIC.starts_with(buf) {
                            continue;
                        } else {
                            match buf.iter().position(|byte| !byte.is_ascii_whitespace()) {
                                None => {
                                    *saw_whitespace = true;
                                    buf.clear();
                                    continue;
                                }
                                Some(pos) if buf[pos] == b'{' => {
                                    let owned = buf.split_off(pos);
                                    buf.clear();
                                    prefix_state = UploadPrefixState::Active;
                                    std::borrow::Cow::Owned(owned)
                                }
                                Some(_) => {
                                    return Err(StageUploadError::BadRequest(
                                        "the uploaded file must be a JSON document or an encrypted backup".to_string(),
                                    ));
                                }
                            }
                        }
                    }
                }
                UploadPrefixState::Active => std::borrow::Cow::Borrowed(&bytes),
            };

            if sniff.len() < SNIFF_PREFIX_BYTES {
                let take = (SNIFF_PREFIX_BYTES - sniff.len()).min(slice_to_write.len());
                sniff.extend_from_slice(&slice_to_write[..take]);
            }
            file.write_all(&slice_to_write)
                .await
                .map_err(|error| stage_internal("write temp file", error))?;
        }
        match prefix_state {
            UploadPrefixState::Pending {
                buf,
                saw_whitespace,
            } => {
                if saw_whitespace || buf.is_empty() {
                    return Err(StageUploadError::BadRequest(
                        "the request body is empty".to_string(),
                    ));
                }
                return Err(StageUploadError::BadRequest(
                    "the uploaded file must be a JSON document or an encrypted backup"
                        .to_string(),
                ));
            }
            UploadPrefixState::Active => {}
        }
        file.flush()
            .await
            .map_err(|error| stage_internal("flush temp file", error))?;
        Ok(total)
    }
    .await;

    drop(file);

    let bytes = match outcome {
        Ok(bytes) => bytes,
        Err(error) => {
            if let Err(remove_error) = tokio::fs::remove_file(&part_path).await {
                log::warn!("could not remove aborted upload staging file: {remove_error}");
            }
            return Err(error);
        }
    };

    if let Err(error) = tokio::fs::rename(&part_path, &json_path).await {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(stage_internal("rename staged upload", error));
    }

    Ok(UploadResponse {
        upload_id,
        bytes,
        detected_format: detect_backup_format(&sniff).to_string(),
    })
}

/// Discard a staged upload. A file a running job still needs answers 409 —
/// deleting it mid-import would orphan the job's input on filesystems where
/// an unlink does not keep an open file readable. The registry check and the
/// unlink share one lock scope so `start_import_job`'s registration cannot
/// slip between them.
pub async fn delete_staged_upload(upload_id: Uuid) -> Result<(), ApiError> {
    tokio::task::spawn_blocking(move || {
        let path = staged_upload_path(upload_id);
        let mut jobs = lock_registry();
        prune_finished_jobs(&mut jobs);
        if upload_has_running_job(&jobs, upload_id) {
            return Err(ApiError::Conflict(
                "a running import job is still reading this upload".to_string(),
            ));
        }
        match fs::remove_file(&path) {
            Ok(()) => {
                remove_upload_owner(upload_id);
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(ApiError::NotFound(
                "staged upload not found or already consumed".to_string(),
            )),
            Err(error) => {
                log::error!("could not delete staged upload {upload_id}: {error}");
                Err(ApiError::Internal(
                    "could not delete the staged upload".to_string(),
                ))
            }
        }
    })
    .await
    .map_err(|error| ApiError::Internal(format!("delete staged upload task failed: {error}")))?
}

/// Owner-scoped discard used by `DELETE /data-transfer/import/uploads/{uploadId}`.
pub async fn delete_staged_upload_for_user(
    pool: &DbPool,
    actor_user_id: i64,
    upload_id: Uuid,
) -> Result<(), ApiError> {
    ensure_upload_owner_or_super_admin(pool, actor_user_id, upload_id).await?;
    delete_staged_upload(upload_id).await
}

/// Classify a staged backup from its first bytes. This is a sniff — upload
/// reports it as `detectedFormat`, while preview and execute re-parse fully
/// and trust the parse, not this verdict. Retired export shapes (the legacy
/// v1/v2 documents and earlier `hotel-backup` versions) get the `"legacy"`
/// label only so the parse error can name what was uploaded.
pub fn detect_backup_format(prefix: &[u8]) -> &'static str {
    // An encrypted envelope is opaque past its magic — nothing about the
    // document inside is knowable until a passphrase opens it, so the sniff
    // reports the container and preview does the rest.
    if is_encrypted_backup(prefix) {
        return "encrypted";
    }
    let text = String::from_utf8_lossy(prefix);
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("\"format\":\"hotel-backup\"") {
        // The retired v3 shape shares the format marker — flag it here so the
        // parse error can say "retired" instead of the generic version gate.
        // Anything else (missing/unknown versions) parses and the version
        // check names what it found.
        if compact.contains("\"version\":3") || compact.contains("\"version\":2") {
            "legacy"
        } else {
            "v1"
        }
    } else if (compact.contains("\"version\":\"2.0\"") && compact.contains("\"tables\":"))
        || compact.contains("\"version\":\"1.")
        || compact.contains("\"guests\":")
        || compact.contains("\"bookings\":")
        || compact.contains("\"companies\":")
    {
        "legacy"
    } else {
        "unknown"
    }
}

// ---------------------------------------------------------------------------
// Staged-file parsing
// ---------------------------------------------------------------------------

fn parse_reader<T: serde::de::DeserializeOwned>(
    path: &Path,
    passphrase: Option<&str>,
) -> Result<T, String> {
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(file);
    let mut prefix = [0u8; ENVELOPE_SNIFF_BYTES];
    let read = read_prefix(&mut reader, &mut prefix)?;
    reader = reopen(path)?;
    if is_encrypted_backup(&prefix[..read]) {
        let passphrase = passphrase.ok_or_else(|| {
            "the upload is encrypted — supply the backup passphrase to read it".to_string()
        })?;
        let decrypting = DecryptingReader::new(reader, passphrase)?;
        return serde_json::from_reader(BufReader::new(decrypting))
            .map_err(|error| error.to_string());
    }
    serde_json::from_reader(reader).map_err(|error| error.to_string())
}

/// Bytes sniffed to decide whether a staged file is an encrypted envelope.
const ENVELOPE_SNIFF_BYTES: usize = 32;

fn read_prefix<R: Read>(reader: &mut R, buffer: &mut [u8]) -> Result<usize, String> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(filled)
}

fn reopen(path: &Path) -> Result<BufReader<fs::File>, String> {
    fs::File::open(path)
        .map(BufReader::new)
        .map_err(|error| error.to_string())
}

/// Parse a staged upload as the only supported document — a `hotel-backup`
/// file. Retired shapes get a named error; anything else fails the parse.
/// Runs inside `spawn_blocking`: a 256 MB parse must not sit on a runtime
/// worker.
fn parse_staged_file(path: &Path, passphrase: Option<&str>) -> Result<BackupFile, String> {
    let mut file = fs::File::open(path).map_err(|error| error.to_string())?;
    let mut prefix = Vec::new();
    file.by_ref()
        .take(SNIFF_PREFIX_BYTES as u64)
        .read_to_end(&mut prefix)
        .map_err(|error| error.to_string())?;
    let encrypted = is_encrypted_backup(&prefix);
    if !encrypted && detect_backup_format(&prefix) == "legacy" {
        return Err(format!(
            "{RETIRED_FORMAT_ERROR} (legacy v1/v2 or hotel-backup v3) — export a fresh backup from the source system and import that instead"
        ));
    }
    parse_reader::<BackupFile>(path, passphrase).map_err(|error| {
        // A decryption failure names a fixable cause (wrong passphrase, or a
        // damaged file); collapsing it into the generic "not a backup" text
        // would send an operator looking for the wrong problem.
        if encrypted {
            error
        } else {
            "the file is not a recognized hotel backup (expected a hotel-backup v1 document)"
                .to_string()
        }
    })
}

async fn read_staged_backup(
    upload_id: Uuid,
    passphrase: Option<String>,
) -> Result<BackupFile, ApiError> {
    let path = staged_upload_path(upload_id);
    if !path.exists() {
        return Err(ApiError::NotFound(
            "staged upload not found — the file may have expired or been consumed".to_string(),
        ));
    }
    tokio::task::spawn_blocking(move || parse_staged_file(&path, passphrase.as_deref()))
        .await
        .map_err(|error| ApiError::Internal(format!("backup parse task failed: {error}")))?
        .map_err(|error| {
            ApiError::BadRequest(format!("the staged upload could not be parsed: {error}"))
        })
}

/// Convert each raw row to a JSON object, one at a time — the laziness is
/// load-bearing: the file keeps rows as raw text (~1x file size) and only
/// the row currently being inspected or inserted ever becomes a `Map`.
fn rows_into_objects(
    rows: Vec<Box<RawValue>>,
    entity: &str,
) -> Box<dyn Iterator<Item = Result<Map<String, Value>, ApiError>> + Send> {
    let entity = entity.to_string();
    Box::new(rows.into_iter().enumerate().map(move |(index, raw)| {
        serde_json::from_str::<Map<String, Value>>(raw.get()).map_err(|error| {
            ApiError::BadRequest(format!(
                "{entity} row {} is not a JSON object: {error}",
                index + 1
            ))
        })
    }))
}

/// Which fate a row value on a dangling-reference column gets.
enum RefDecision {
    /// The reference resolves — leave the value alone.
    Keep,
    /// Rewrite to the importing admin (audit columns on `users` references) or
    /// to NULL (anything nullable).
    Remap(Value),
    /// A required, non-audit reference to a missing parent — the row cannot
    /// be applied and counts as skipped.
    Skip,
}

// ---------------------------------------------------------------------------
// Missing-reference policy (references to non-transferable parents)
// ---------------------------------------------------------------------------

/// One foreign-key column on a transferable table whose parent sits outside
/// the transferable set (`users`, `roles`, `ekyc_verifications`, …). A backup
/// can carry ids the destination never had.
struct DanglingRef {
    column: String,
    parent_key: String,
    /// `NOT NULL` on the child column — a dangling value cannot be nulled out.
    required: bool,
    /// Audit column on a `users` reference — remap to the importing admin so
    /// attribution survives the missing account.
    audit_remap: bool,
}

/// Precomputed scan context: which columns can dangle, and the values that
/// actually exist on each non-transferable parent.
struct MissingRefScan {
    /// Transferable child key -> columns to check per row.
    refs: HashMap<String, Vec<DanglingRef>>,
    /// Parent key -> existing key values in canonical text form.
    existing: HashMap<String, HashSet<String>>,
    /// The importing admin — remap target for missing audit-user references.
    fallback_user_id: i64,
}

/// Raw scalar text for a JSON value — verbatim strings, unlike
/// [`ref_value_key`] which normalizes for cross-type comparison. The
/// single-column PK diff stores raw keys because the *schema* picks the
/// binding type: a `varchar` key column must compare `"007"` as `"007"`.
fn ref_value_raw(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => Some(text.clone()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

/// Canonical text form for comparing a JSON key value against `::text` output
/// — integers and uuids normalize, anything else scalar compares verbatim.
fn ref_value_key(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => {
            if let Ok(int) = text.parse::<i64>() {
                Some(int.to_string())
            } else if let Ok(uuid) = Uuid::parse_str(text) {
                Some(uuid.to_string())
            } else {
                Some(text.clone())
            }
        }
        Value::Bool(value) => Some(value.to_string()),
        // Null is handled before this; arrays/objects are malformed values the
        // insert itself will reject with a real type error.
        _ => None,
    }
}

impl MissingRefScan {
    /// Build the scan context for `children`. Also returns the foreign-key
    /// edges whose parents ARE transferable — the preview resolves those
    /// against the file's own rows and the destination so a key present in
    /// neither surfaces as a warning instead of only failing at commit; the
    /// job ignores them (they would have to fail that check anyway).
    async fn build(
        pool: &DbPool,
        children: &[QualifiedTable],
        fallback_user_id: i64,
        tier: TransferTier,
    ) -> Result<(Self, Vec<ForeignKeyRef>), ApiError> {
        let foreign_keys = DataTransferRepository::foreign_key_refs(pool, children).await?;
        let bare_names: Vec<&str> = children
            .iter()
            .filter(|child| child.schema == "public")
            .map(|child| child.name.as_str())
            .collect();
        let required_columns = DataTransferRepository::required_columns(pool, &bare_names).await?;

        let mut refs: HashMap<String, Vec<DanglingRef>> = HashMap::new();
        let mut parents: HashMap<String, (QualifiedTable, String)> = HashMap::new();
        let mut transferable_edges: Vec<ForeignKeyRef> = Vec::new();
        for fk in foreign_keys {
            // References between transferable tables are import ordering's
            // problem, not this scan's — those rows come with the file or
            // fail the deferred constraint check.
            if is_transferable_key(&fk.parent.key(), tier) {
                transferable_edges.push(fk);
                continue;
            }
            let ForeignKeyRef {
                child,
                column,
                parent,
                parent_column,
            } = fk;
            let parent_key = parent.key();
            parents
                .entry(parent_key.clone())
                .or_insert((parent, parent_column));
            let required = required_columns
                .get(&child.name)
                .is_some_and(|columns| columns.contains(&column));
            let audit_remap =
                parent_key == "public.users" && AUDIT_USER_FK_COLUMNS.contains(&column.as_str());
            refs.entry(child.key()).or_default().push(DanglingRef {
                column,
                parent_key,
                required,
                audit_remap,
            });
        }

        let mut existing = HashMap::new();
        for (key, (parent, column)) in parents {
            existing.insert(
                key,
                DataTransferRepository::existing_key_values(pool, &parent, &column).await?,
            );
        }

        Ok((
            Self {
                refs,
                existing,
                fallback_user_id,
            },
            transferable_edges,
        ))
    }

    fn column_decision(&self, reference: &DanglingRef, value: &Value) -> RefDecision {
        let Some(key) = ref_value_key(value) else {
            return RefDecision::Keep;
        };
        if self
            .existing
            .get(&reference.parent_key)
            .is_some_and(|values| values.contains(&key))
        {
            return RefDecision::Keep;
        }
        if reference.audit_remap {
            RefDecision::Remap(Value::Number(self.fallback_user_id.into()))
        } else if reference.required {
            RefDecision::Skip
        } else {
            RefDecision::Remap(Value::Null)
        }
    }

    /// Apply the missing-reference policy in place: rewrite audit references
    /// to the importing admin, null the nullable rest, and report the
    /// `(column, parent)` that forces the row to be skipped, if any.
    fn apply(&self, table_key: &str, row: &mut Map<String, Value>) -> Option<(String, String)> {
        let references = self.refs.get(table_key)?;
        for reference in references {
            let Some(value) = row.get(&reference.column) else {
                continue;
            };
            if value.is_null() {
                continue;
            }
            match self.column_decision(reference, value) {
                RefDecision::Keep => {}
                RefDecision::Remap(new_value) => {
                    row.insert(reference.column.clone(), new_value);
                }
                RefDecision::Skip => {
                    return Some((reference.column.clone(), reference.parent_key.clone()));
                }
            }
        }
        None
    }

    /// Non-mutating preview counterpart of [`Self::apply`]: `(reason the row
    /// would be skipped, references that would be rewritten)`.
    fn assess(&self, table_key: &str, row: &Map<String, Value>) -> (Option<(String, String)>, u64) {
        let Some(references) = self.refs.get(table_key) else {
            return (None, 0);
        };
        let mut rewrites = 0_u64;
        for reference in references {
            let Some(value) = row.get(&reference.column) else {
                continue;
            };
            if value.is_null() {
                continue;
            }
            match self.column_decision(reference, value) {
                RefDecision::Keep => {}
                RefDecision::Remap(_) => rewrites += 1,
                RefDecision::Skip => {
                    return (
                        Some((reference.column.clone(), reference.parent_key.clone())),
                        rewrites,
                    );
                }
            }
        }
        (None, rewrites)
    }
}

fn relationship_problem_reason(column: &str, parent_key: &str) -> String {
    format!("{column} references {parent_key} rows not present in this database")
}

/// Reason text for a reference into a *transferable* parent whose key is in
/// neither the file nor the destination — the row inserts fine and the whole
/// job dies at the deferred-constraint check, so the preview must say so.
fn dangling_reference_reason(column: &str, parent_key: &str) -> String {
    format!(
        "{column} references {parent_key} keys that are in neither the file nor this database — the affected rows will fail at commit"
    )
}

/// Aggregated row count for one (entity, reason) reference problem — the
/// reason text already carries the column and parent.
type ProblemCounts = HashMap<(String, String), u64>;

/// Which [`PkLookup`] variant a single-column primary key binds as — decided
/// by the column's declared `udt_name`, never inferred from the file's value
/// shapes (a `varchar` key column holding all-numeric ids must still bind
/// `text[]`, or the `pk = ANY($1)` probe errors on the type mismatch).
enum PkBinding {
    Int,
    Uuid,
    Text,
}

impl PkBinding {
    fn for_udt(udt_name: Option<&str>) -> Self {
        match udt_name {
            Some("int2") | Some("int4") | Some("int8") => Self::Int,
            Some("uuid") => Self::Uuid,
            _ => Self::Text,
        }
    }

    /// Canonical text form matching what `existing_pk_values` returns for
    /// this binding — `None` drops keys that can never match (for example a
    /// non-numeric value against an `int8` key column counts as new).
    fn canonical(&self, raw: &str) -> Option<String> {
        match self {
            Self::Int => raw.parse::<i64>().ok().map(|value| value.to_string()),
            Self::Uuid => Uuid::parse_str(raw).ok().map(|value| value.to_string()),
            Self::Text => Some(raw.to_string()),
        }
    }

    fn lookup(&self, keys: &[String]) -> PkLookup {
        match self {
            Self::Int => PkLookup::Int(
                keys.iter()
                    .filter_map(|key| key.parse::<i64>().ok())
                    .collect(),
            ),
            Self::Uuid => PkLookup::Uuid(
                keys.iter()
                    .filter_map(|key| Uuid::parse_str(key).ok())
                    .collect(),
            ),
            Self::Text => PkLookup::Text(keys.to_vec()),
        }
    }
}

// ---------------------------------------------------------------------------
// Record identity (same id, different record)
// ---------------------------------------------------------------------------

/// How many conflicting ids an error message names before summarizing.
const IDENTITY_IDS_SHOWN: usize = 5;

/// Whether `table` gets the `uuid` identity check: allowlisted, a single
/// primary-key column, and a `uuid` column in this database's schema.
fn identity_check_applies(table: &TransferTable) -> bool {
    is_identity_checked(&table.table)
        && table.primary_key_columns.len() == 1
        && table.columns.contains("uuid")
}

/// The raw primary-key text and parsed `uuid` of one row — `None` when either
/// is absent or unparseable, since such a row cannot be compared.
fn identity_pair(object: &Map<String, Value>, pk_column: &str) -> Option<(String, Uuid)> {
    let key = object.get(pk_column).and_then(ref_value_raw)?;
    let uuid = object
        .get("uuid")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())?;
    Some((key, uuid))
}

/// The destination ids among `pairs` (raw key text, file uuid) that already
/// name a different record. Batched like the preview's PK diff.
async fn identity_mismatches(
    connection: &mut sqlx::PgConnection,
    table: &TransferTable,
    pairs: &[(String, Uuid)],
) -> Result<Vec<String>, ApiError> {
    let Some(column) = table.primary_key_columns.first() else {
        return Ok(Vec::new());
    };
    let binding = PkBinding::for_udt(
        DataTransferRepository::column_udt_name(&mut *connection, &table.table, column)
            .await?
            .as_deref(),
    );
    // Canonical keys always re-parse under their binding, so `lookup` keeps
    // the same length and order as `uuids`.
    let canonical: Vec<(String, Uuid)> = pairs
        .iter()
        .filter_map(|(key, uuid)| binding.canonical(key).map(|key| (key, *uuid)))
        .collect();
    let mut mismatched = Vec::new();
    for chunk in canonical.chunks(PK_LOOKUP_BATCH) {
        let keys: Vec<String> = chunk.iter().map(|(key, _)| key.clone()).collect();
        let uuids: Vec<Uuid> = chunk.iter().map(|(_, uuid)| *uuid).collect();
        mismatched.extend(
            DataTransferRepository::identity_mismatches(
                &mut *connection,
                table,
                &binding.lookup(&keys),
                &uuids,
            )
            .await?,
        );
    }
    Ok(mismatched)
}

fn identity_conflict_summary(entity: &str, ids: &[String]) -> String {
    let shown = ids
        .iter()
        .take(IDENTITY_IDS_SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let more = if ids.len() > IDENTITY_IDS_SHOWN {
        format!(" and {} more", ids.len() - IDENTITY_IDS_SHOWN)
    } else {
        String::new()
    };
    format!(
        "{entity}: {} row(s) reuse an id this database already gives to a different record (uuid differs; id {shown}{more})",
        ids.len()
    )
}

// ---------------------------------------------------------------------------
// Preview
// ---------------------------------------------------------------------------

/// What a staged backup would do — the pre-flight diff behind
/// `POST /data-transfer/import/preview`.
pub async fn preview_import(
    pool: &DbPool,
    upload_id: Uuid,
    passphrase: Option<String>,
) -> Result<ImportPreview, ApiError> {
    let file = read_staged_backup(upload_id, passphrase).await?;
    let classification = classify_backup_file(&file);
    preview_structured(pool, upload_id, file, classification).await
}

/// Authorized pre-flight diff enforcing super-admin access on System-tier
/// backups and returning a metadata-only preview when the caller lacks
/// `data_transfer:import_sensitive` or `settings:manage`, preventing any
/// destination DB primary-key or record-existence probing.
pub async fn preview_import_for_user(
    pool: &DbPool,
    user_id: i64,
    upload_id: Uuid,
    passphrase: Option<String>,
) -> Result<ImportPreview, ApiError> {
    ensure_upload_owner_or_super_admin(pool, user_id, upload_id).await?;
    let file = read_staged_backup(upload_id, passphrase).await?;
    let classification = classify_backup_file(&file);
    if classification.tier == TransferTier::System {
        crate::core::middleware::ensure_super_admin(pool, user_id).await?;
    }
    let has_import_sensitive = if classification.sensitive {
        crate::core::middleware::check_permission(pool, user_id, "data_transfer:import_sensitive")
            .await
            .is_ok()
    } else {
        true
    };
    let has_settings_manage = if classification.touches_system_settings {
        crate::core::middleware::check_permission(pool, user_id, "settings:manage")
            .await
            .is_ok()
    } else {
        true
    };
    if !has_import_sensitive || !has_settings_manage {
        return Ok(metadata_only_preview(upload_id, file, classification));
    }
    preview_structured(pool, upload_id, file, classification).await
}

fn metadata_only_preview(
    upload_id: Uuid,
    file: BackupFile,
    classification: BackupClassification,
) -> ImportPreview {
    let manifest_names: HashSet<&str> = file
        .manifest
        .entities
        .iter()
        .map(|entity| entity.name.as_str())
        .collect();
    let mut warnings = Vec::new();
    for key in file.tables.keys() {
        if !manifest_names.contains(key.as_str()) {
            warnings.push(format!(
                "{key} is present in the file but absent from its manifest"
            ));
        }
    }
    let declared_rows: u64 = file.integrity.entity_rows.values().sum();
    let actual_rows: u64 = file.tables.values().map(|rows| rows.len() as u64).sum();
    if declared_rows != actual_rows {
        warnings.push(format!(
            "the integrity trailer declares {declared_rows} rows but the file carries {actual_rows} — the file may be truncated or modified"
        ));
    }

    let mut validation_errors = Vec::new();
    if file.format != "hotel-backup" {
        validation_errors.push(format!("unsupported backup format '{}'", file.format));
    }
    if file.version != 1 {
        validation_errors.push(format!(
            "unsupported hotel-backup version {} — this build understands version 1",
            file.version
        ));
    }
    if file.kind != "business-data" && file.kind != "full-system" {
        validation_errors.push(format!("unsupported backup kind '{}'", file.kind));
    }
    if file.includes_secrets == Some(true) && file.kind != "full-system" {
        warnings.push(
            "the file declares it may contain secrets but is not a full-system backup — no legitimate export does this; inspect it before importing"
                .to_string(),
        );
    }
    if classification.tier == TransferTier::System {
        warnings.push(
            "this is a full-system backup: importing it replaces user accounts, passwords, RBAC grants and eKYC records in this database"
                .to_string(),
        );
    }

    let mut entities = Vec::with_capacity(file.tables.len());
    for (key, rows) in file.tables {
        let count = rows.len() as u64;
        entities.push(ImportPreviewEntity {
            name: key,
            rows: count,
            new: Some(count),
            existing: Some(0),
            skipped: Some(0),
        });
    }

    let mut requires_permissions = Vec::new();
    if classification.sensitive {
        requires_permissions.push("data_transfer:import_sensitive".to_string());
    }
    if classification.touches_system_settings {
        requires_permissions.push("settings:manage".to_string());
    }

    ImportPreview {
        upload_id,
        format: "v1".to_string(),
        version: Some(file.version),
        export_type: file.export_type,
        sensitive: classification.sensitive,
        requires_permissions,
        exported_at: Some(file.exported_at),
        source_environment: Some(file.source.environment),
        application_version: Some(file.application_version),
        entities,
        unsupported_entities: Vec::new(),
        validation_errors,
        relationship_problems: Vec::new(),
        warnings,
        total_rows: actual_rows,
    }
}

/// Diff the staged `hotel-backup` file against the destination.
async fn preview_structured(
    pool: &DbPool,
    upload_id: Uuid,
    file: BackupFile,
    classification: BackupClassification,
) -> Result<ImportPreview, ApiError> {
    let tier = classification.tier;
    // The manifest and integrity trailer exist precisely so this check can
    // run: a file whose row counts disagree with its own trailer was
    // truncated or modified after the export completed.
    let manifest_names: HashSet<&str> = file
        .manifest
        .entities
        .iter()
        .map(|entity| entity.name.as_str())
        .collect();
    let mut trailer_warnings = Vec::new();
    for key in file.tables.keys() {
        if !manifest_names.contains(key.as_str()) {
            trailer_warnings.push(format!(
                "{key} is present in the file but absent from its manifest"
            ));
        }
    }
    let declared_rows: u64 = file.integrity.entity_rows.values().sum();
    let actual_rows: u64 = file.tables.values().map(|rows| rows.len() as u64).sum();
    if declared_rows != actual_rows {
        trailer_warnings.push(format!(
            "the integrity trailer declares {declared_rows} rows but the file carries {actual_rows} — the file may be truncated or modified"
        ));
    }

    // Sensitivity is computed from the entity names actually present — the
    // declared flag can only ever RAISE it (a crafted file cannot downgrade
    // itself by writing `includesSensitiveData: false`).
    let sensitive = file.includes_sensitive_data == Some(true)
        || file.tables.keys().any(|key| table_is_sensitive(key));
    let export_type = file.export_type.clone();
    let file_revision = file.source.schema_revision;
    let mut preview = preview_table_map(
        pool,
        upload_id,
        FileHeader {
            format: "v1",
            version: Some(file.version),
            export_type,
            sensitive,
            touches_system_settings: classification.touches_system_settings,
            exported_at: Some(file.exported_at.clone()),
            source_environment: Some(file.source.environment.clone()),
            application_version: Some(file.application_version.clone()),
        },
        file.tables,
        tier,
    )
    .await?;
    preview.warnings.extend(trailer_warnings);

    // `applicationVersion` stays the same across many deploys, so it cannot
    // tell a desktop install on an old patch level from the cloud on a newer
    // one — the patch catalog position can.
    let this_revision = current_schema_revision(pool).await?;
    match (file_revision, this_revision) {
        (Some(file_revision), Some(this_revision)) if file_revision > this_revision => {
            preview.warnings.push(format!(
                "the backup was exported from schema revision {file_revision}, newer than this database's {this_revision} — update this app before importing; columns this database lacks block the import"
            ));
        }
        (Some(file_revision), Some(this_revision)) if file_revision < this_revision => {
            preview.warnings.push(format!(
                "the backup was exported from schema revision {file_revision}, older than this database's {this_revision} — columns added since then take their defaults"
            ));
        }
        (None, _) => preview.warnings.push(
            "the backup does not record its source schema revision (exported by an older build) — compare versions before importing".to_string(),
        ),
        _ => {}
    }

    if file.format != "hotel-backup" {
        preview
            .validation_errors
            .push(format!("unsupported backup format '{}'", file.format));
    }
    if file.version != 1 {
        preview.validation_errors.push(format!(
            "unsupported hotel-backup version {} — this build understands version 1",
            file.version
        ));
    }
    if file.kind != "business-data" && file.kind != "full-system" {
        preview
            .validation_errors
            .push(format!("unsupported backup kind '{}'", file.kind));
    }
    // `includesSecrets` is expected on a full-system document and suspicious
    // on anything else, where no legitimate producer sets it.
    if file.includes_secrets == Some(true) && file.kind != "full-system" {
        preview.warnings.push(
            "the file declares it may contain secrets but is not a full-system backup — no legitimate export does this; inspect it before importing"
                .to_string(),
        );
    }
    if tier == TransferTier::System {
        preview.warnings.push(
            "this is a full-system backup: importing it replaces user accounts, passwords, RBAC grants and eKYC records in this database"
                .to_string(),
        );
    }
    Ok(preview)
}

/// Mutable accumulators the per-entity diff writes into — bundled so the
/// function signature stays readable.
struct PreviewAccum<'a> {
    /// `(entity, reason)` -> affected rows; the reason text carries the
    /// column and parent.
    relationship_problems: &'a mut ProblemCounts,
    /// References that would be rewritten (admin-remap or NULL).
    rewritten_refs: &'a mut u64,
    validation_errors: &'a mut Vec<String>,
    warnings: &'a mut Vec<String>,
    /// Entity key -> file columns whose values feed the parent-key pool.
    parent_columns: &'a HashMap<String, HashSet<String>>,
    /// Entity key -> its foreign keys whose parents are transferable.
    child_edges: &'a HashMap<String, Vec<ForeignKeyRef>>,
    /// `(parent entity, parent column)` -> key values the file itself
    /// provides across all of that entity's rows.
    file_parent_keys: &'a mut HashMap<(String, String), HashSet<String>>,
    /// `(child, column, parent, parent column)` -> referenced value -> rows.
    outgoing_refs: &'a mut HashMap<(String, String, String, String), HashMap<String, u64>>,
}

/// `new`/`existing`/`skipped` for one entity: collect each row's normalized
/// primary-key value, batch-match against the destination, and count rows
/// whose key is absent (or missing — a keyless row always inserts as new).
/// The missing-reference assessment and the parent-key/reference harvest
/// ride the same single pass.
async fn diff_entity_rows(
    pool: &DbPool,
    descriptor: &TransferTable,
    key: &str,
    rows: Vec<Box<RawValue>>,
    scan: &MissingRefScan,
    entity: &mut ImportPreviewEntity,
    accum: &mut PreviewAccum<'_>,
) -> Result<(), ApiError> {
    let pk_columns = &descriptor.primary_key_columns;
    let mut malformed = 0_u64;
    let mut skipped = 0_u64;
    // Columns the destination schema lacks fail the execute at the first row
    // that carries one (`insert_transfer_row`) — report them here instead, so
    // a file from a newer schema is refused before anything is attempted.
    let mut unknown_columns: std::collections::BTreeSet<String> = Default::default();
    let check_identity = identity_check_applies(descriptor);
    let mut identity_pairs: Vec<(String, Uuid)> = Vec::new();

    // One pass: assess the row and lift its primary-key value(s). Composite
    // keys keep per-row EXISTS lookups — the batched ANY() path only pays off
    // for the single-column keys every large table uses.
    let mut single_keys: Vec<Option<String>> = Vec::new();
    let mut composite_keys: Vec<Option<Vec<(String, String)>>> = Vec::new();
    for object in rows_into_objects(rows, key) {
        let object = match object {
            Ok(object) => object,
            Err(_) => {
                malformed += 1;
                single_keys.push(None);
                composite_keys.push(None);
                continue;
            }
        };
        unknown_columns.extend(
            object
                .keys()
                .filter(|column| !descriptor.columns.contains(*column))
                .cloned(),
        );
        if check_identity && let Some(pair) = identity_pair(&object, &pk_columns[0]) {
            identity_pairs.push(pair);
        }
        let (skip_reason, rewrites) = scan.assess(key, &object);
        *accum.rewritten_refs += rewrites;
        if let Some((column, parent)) = skip_reason {
            skipped += 1;
            *accum
                .relationship_problems
                .entry((
                    key.to_string(),
                    relationship_problem_reason(&column, &parent),
                ))
                .or_default() += 1;
        }
        // Harvest the key values this entity provides as a transferable
        // parent, and the references it makes into transferable parents —
        // resolved against the destination after every entity is scanned.
        if let Some(columns) = accum.parent_columns.get(key) {
            for column in columns {
                if let Some(value) = object.get(column).and_then(ref_value_key) {
                    accum
                        .file_parent_keys
                        .entry((key.to_string(), column.clone()))
                        .or_default()
                        .insert(value);
                }
            }
        }
        if let Some(edges) = accum.child_edges.get(key) {
            for edge in edges {
                if let Some(value) = object.get(&edge.column).and_then(ref_value_key) {
                    *accum
                        .outgoing_refs
                        .entry((
                            key.to_string(),
                            edge.column.clone(),
                            edge.parent.key(),
                            edge.parent_column.clone(),
                        ))
                        .or_default()
                        .entry(value)
                        .or_default() += 1;
                }
            }
        }
        match pk_columns.as_slice() {
            // Raw scalar text — the schema picks the binding type below, so
            // "007" on a varchar key column must not collapse to "7" here.
            [column] => single_keys.push(object.get(column).and_then(ref_value_raw)),
            _ if !pk_columns.is_empty() => composite_keys.push(
                pk_columns
                    .iter()
                    .map(|column| {
                        object
                            .get(column)
                            .and_then(ref_value_key)
                            .map(|value| (column.clone(), value))
                    })
                    .collect(),
            ),
            _ => {}
        }
    }

    if malformed > 0 {
        accum.validation_errors.push(format!(
            "{key}: {malformed} row(s) are not JSON objects and cannot be imported"
        ));
    }
    if !unknown_columns.is_empty() {
        accum.validation_errors.push(format!(
            "{key}: column(s) {} do not exist in this database's schema — the file was exported from a newer schema; update this app before importing it",
            unknown_columns.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    if !identity_pairs.is_empty() {
        let mut connection = pool.acquire().await.map_err(ApiError::from)?;
        let mismatched = identity_mismatches(&mut connection, descriptor, &identity_pairs).await?;
        if !mismatched.is_empty() {
            accum.warnings.push(format!(
                "{} — a merge would drop or overwrite them and is refused; use restore, or merge only into a copy of the file's source database",
                identity_conflict_summary(key, &mismatched)
            ));
        }
    }
    entity.skipped = Some(skipped);

    if pk_columns.is_empty() {
        // No primary key — nothing to diff against; every row inserts as new.
        entity.existing = Some(0);
        entity.new = Some(entity.rows);
        return Ok(());
    }

    let mut existing = 0_u64;
    if let [column] = pk_columns.as_slice() {
        // The binding type comes from the column's declared type — a varchar
        // primary key holding all-numeric ids must still bind `text[]`, or
        // the ANY() probe errors on the type mismatch.
        let binding = PkBinding::for_udt(
            DataTransferRepository::column_udt_name(pool, &descriptor.table, column)
                .await?
                .as_deref(),
        );
        let keys: Vec<String> = single_keys
            .iter()
            .flatten()
            .filter_map(|key| binding.canonical(key))
            .collect();
        let mut found: HashSet<String> = HashSet::new();
        for chunk in keys.chunks(PK_LOOKUP_BATCH) {
            found.extend(
                DataTransferRepository::existing_pk_values(
                    pool,
                    descriptor,
                    &binding.lookup(chunk),
                )
                .await?,
            );
        }
        existing = keys.iter().filter(|key| found.contains(*key)).count() as u64;
    } else {
        for keys in &composite_keys {
            if let Some(keys) = keys
                && DataTransferRepository::row_exists_by_columns(pool, descriptor, keys).await?
            {
                existing += 1;
            }
        }
    }

    entity.existing = Some(existing);
    entity.new = Some(entity.rows - existing);
    Ok(())
}

/// File-level header fields a `hotel-backup` document carries.
struct FileHeader<'a> {
    format: &'a str,
    version: Option<u32>,
    /// The export's declared breadth (`standard`/`full`/`backup`).
    export_type: Option<String>,
    /// Whether the file carries sensitive entities — computed from the
    /// parsed entity names (never trusting the declared flag alone).
    sensitive: bool,
    /// Whether the file touches `public.system_settings`, requiring `settings:manage`.
    touches_system_settings: bool,
    exported_at: Option<String>,
    source_environment: Option<String>,
    application_version: Option<String>,
}

/// The preview engine: classify each entity, diff the transferable ones, and
/// aggregate warnings, problems and totals.
async fn preview_table_map(
    pool: &DbPool,
    upload_id: Uuid,
    header: FileHeader<'_>,
    tables: BTreeMap<String, Vec<Box<RawValue>>>,
    tier: TransferTier,
) -> Result<ImportPreview, ApiError> {
    let descriptors = DataTransferRepository::transfer_tables(pool).await?;
    let descriptor_by_name: HashMap<String, TransferTable> = descriptors
        .into_iter()
        .map(|descriptor| (descriptor.table.key(), descriptor))
        .collect();
    let excluded_names: HashSet<&str> = EXCLUDED_TABLES.iter().map(|(name, _)| *name).collect();

    // Split the file's entity list up front so the reference scan only
    // inspects tables that will actually import.
    let mut transferable: Vec<(String, Vec<Box<RawValue>>)> = Vec::new();
    let mut unsupported_entities = Vec::new();
    let mut warnings = Vec::new();
    let mut validation_errors = Vec::new();
    let mut total_rows = 0_u64;
    for (key, rows) in tables {
        total_rows += rows.len() as u64;
        if QualifiedTable::parse(&key).is_err() {
            validation_errors.push(format!(
                "'{key}' is not a valid schema-qualified entity name"
            ));
            continue;
        }
        if is_never_imported_key(&key) {
            // Carried by the document for forensics, never applied. Reported
            // rather than dropped silently so the preview's row totals and
            // the operator's expectations still line up.
            warnings.push(format!(
                "'{key}' is present in the file and will not be imported — it records which schema patches the SOURCE database had applied, and restoring it here would make this database misreport its own schema"
            ));
            continue;
        }
        if is_transferable_key(&key, tier) {
            if descriptor_by_name.contains_key(&key) {
                transferable.push((key, rows));
            } else {
                // Cannot happen while the catalog mirrors the transferable
                // list, but never silently drop an entity.
                unsupported_entities.push(key);
            }
        } else if excluded_names.contains(key.as_str()) {
            warnings.push(format!(
                "{key} is excluded from data transfers and will not be imported"
            ));
        } else if descriptor_by_name.contains_key(&key) {
            unsupported_entities.push(key);
        } else {
            validation_errors.push(format!("{key} does not exist in this database's schema"));
        }
    }

    let children: Vec<QualifiedTable> = transferable
        .iter()
        .filter_map(|(key, _)| QualifiedTable::parse(key).ok())
        .collect();
    let (scan, transferable_edges) = MissingRefScan::build(pool, &children, 0, tier).await?;

    // References between transferable tables resolve against the file's own
    // rows first and the destination second — a referenced key present in
    // neither survives every insert and detonates at the job's deferred
    // foreign-key check, so the preview must report it while the file can
    // still be fixed.
    let mut child_edges: HashMap<String, Vec<ForeignKeyRef>> = HashMap::new();
    let mut parent_columns: HashMap<String, HashSet<String>> = HashMap::new();
    for edge in transferable_edges {
        parent_columns
            .entry(edge.parent.key())
            .or_default()
            .insert(edge.parent_column.clone());
        child_edges.entry(edge.child.key()).or_default().push(edge);
    }

    let mut entities = Vec::new();
    let mut relationship_problems: ProblemCounts = HashMap::new();
    let mut rewritten_refs = 0_u64;
    let mut file_parent_keys: HashMap<(String, String), HashSet<String>> = HashMap::new();
    let mut outgoing_refs: HashMap<(String, String, String, String), HashMap<String, u64>> =
        HashMap::new();
    for (key, rows) in transferable {
        let Some(descriptor) = descriptor_by_name.get(&key) else {
            return Err(ApiError::Internal(format!(
                "Transferable entity {key} missing from catalog descriptor map"
            )));
        };
        let mut entity = ImportPreviewEntity {
            name: key.clone(),
            rows: rows.len() as u64,
            new: None,
            existing: None,
            skipped: Some(0),
        };
        let mut accum = PreviewAccum {
            relationship_problems: &mut relationship_problems,
            rewritten_refs: &mut rewritten_refs,
            validation_errors: &mut validation_errors,
            warnings: &mut warnings,
            parent_columns: &parent_columns,
            child_edges: &child_edges,
            file_parent_keys: &mut file_parent_keys,
            outgoing_refs: &mut outgoing_refs,
        };
        diff_entity_rows(pool, descriptor, &key, rows, &scan, &mut entity, &mut accum).await?;
        entities.push(entity);
    }

    // Every entity's keys are harvested now — resolve the transferable-parent
    // references collected above against file-then-database, and report the
    // rows that would fail at commit.
    let mut unresolved_ref_rows = 0_u64;
    for (child_key, edges) in &child_edges {
        for edge in edges {
            let Some(counts) = outgoing_refs.get(&(
                child_key.clone(),
                edge.column.clone(),
                edge.parent.key(),
                edge.parent_column.clone(),
            )) else {
                continue;
            };
            let provided = file_parent_keys.get(&(edge.parent.key(), edge.parent_column.clone()));
            let candidates: Vec<String> = counts
                .keys()
                .filter(|value| !provided.is_some_and(|keys| keys.contains(*value)))
                .cloned()
                .collect();
            if candidates.is_empty() {
                continue;
            }
            // Composite foreign keys are checked column-wise — that can
            // under-report (two columns satisfied by different parent rows),
            // but never invents a problem; the commit-time check stays the
            // backstop either way.
            let mut dangling_rows = 0_u64;
            for chunk in candidates.chunks(PK_LOOKUP_BATCH) {
                let found = DataTransferRepository::existing_values_any(
                    pool,
                    &edge.parent,
                    &edge.parent_column,
                    chunk,
                )
                .await?;
                for value in chunk {
                    if !found.contains(value) {
                        dangling_rows += counts[value];
                    }
                }
            }
            if dangling_rows > 0 {
                unresolved_ref_rows += dangling_rows;
                *relationship_problems
                    .entry((
                        child_key.clone(),
                        dangling_reference_reason(&edge.column, &edge.parent.key()),
                    ))
                    .or_default() += dangling_rows;
            }
        }
    }
    if unresolved_ref_rows > 0 {
        warnings.push(format!(
            "{unresolved_ref_rows} row(s) reference keys that are in neither the file nor this database — the import will fail at commit"
        ));
    }

    if let Some(environment) = &header.source_environment
        && environment != &backup_environment()
    {
        warnings.push(format!(
            "the backup was exported from a different environment ('{environment}' vs this '{this}')",
            this = backup_environment()
        ));
    }
    if let Some(version_seen) = &header.application_version
        && version_seen != env!("CARGO_PKG_VERSION")
    {
        warnings.push(format!(
            "the backup was exported by application version {version_seen} (this server runs {})",
            env!("CARGO_PKG_VERSION")
        ));
    }
    if rewritten_refs > 0 {
        warnings.push(format!(
            "{rewritten_refs} reference(s) to users or roles absent from this database will be reassigned to the importing user or cleared"
        ));
    }
    if !unsupported_entities.is_empty() {
        warnings.push(format!(
            "{} entity/entities in the file are not part of the transferable set and will be skipped",
            unsupported_entities.len()
        ));
    }

    let mut relationship_problems: Vec<ImportRelationshipProblem> = relationship_problems
        .into_iter()
        .map(|((entity, reason), rows)| ImportRelationshipProblem {
            entity,
            rows,
            reason,
        })
        .collect();
    relationship_problems.sort_by(|left, right| {
        left.entity
            .cmp(&right.entity)
            .then(left.reason.cmp(&right.reason))
    });

    let mut requires_permissions = Vec::new();
    if header.sensitive {
        requires_permissions.push("data_transfer:import_sensitive".to_string());
    }
    if header.touches_system_settings {
        requires_permissions.push("settings:manage".to_string());
    }

    Ok(ImportPreview {
        upload_id,
        format: header.format.to_string(),
        version: header.version,
        export_type: header.export_type,
        sensitive: header.sensitive,
        requires_permissions,
        exported_at: header.exported_at,
        source_environment: header.source_environment,
        application_version: header.application_version,
        entities,
        unsupported_entities,
        validation_errors,
        relationship_problems,
        warnings,
        total_rows,
    })
}

// ---------------------------------------------------------------------------
// Job registry
// ---------------------------------------------------------------------------

/// One registered import job. Process-local by design — a restart abandons
/// the staged file to the sweep, which is also what happens when the caller
/// never executes.
struct ImportJobEntry {
    upload_id: Uuid,
    owner_user_id: i64,
    status: ImportJobState,
    progress: JobProgress,
    result: Option<ImportJobResult>,
    error: Option<String>,
    finished_at: Option<Instant>,
}

static IMPORT_JOBS: OnceLock<Mutex<HashMap<Uuid, ImportJobEntry>>> = OnceLock::new();

fn registry() -> &'static Mutex<HashMap<Uuid, ImportJobEntry>> {
    IMPORT_JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_registry() -> std::sync::MutexGuard<'static, HashMap<Uuid, ImportJobEntry>> {
    registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Drop finished jobs past [`FINISHED_JOB_TTL`]. Called under the lock on
/// every read/write path so a burst of imports cannot grow the map without
/// bound.
fn prune_finished_jobs(jobs: &mut HashMap<Uuid, ImportJobEntry>) {
    let Some(cutoff) = Instant::now().checked_sub(FINISHED_JOB_TTL) else {
        return;
    };
    jobs.retain(|_, job| job.finished_at.is_none_or(|finished| finished > cutoff));
}

fn upload_has_running_job(jobs: &HashMap<Uuid, ImportJobEntry>, upload_id: Uuid) -> bool {
    jobs.values()
        .any(|job| job.upload_id == upload_id && job.status == ImportJobState::Running)
}

/// Why an upload could not be claimed for a new job.
enum RegisterJobError {
    /// A running job already claims this upload.
    Busy,
    /// No staged file exists for this upload id.
    Missing,
}

/// Atomically verify the staged file exists and no running job claims the
/// upload, then register the new job — all inside ONE lock acquisition.
/// Two concurrent `execute` calls on the same upload can no longer each
/// observe "not running" before the other's insert, and a `DELETE` can no
/// longer unlink the file between the existence check and the registration
/// because `delete_staged_upload` holds this same lock while it unlinks.
fn try_register_job(upload_id: Uuid, owner_user_id: i64) -> Result<Uuid, RegisterJobError> {
    let mut jobs = lock_registry();
    prune_finished_jobs(&mut jobs);
    if upload_has_running_job(&jobs, upload_id) {
        return Err(RegisterJobError::Busy);
    }
    if !staged_upload_path(upload_id).exists() {
        return Err(RegisterJobError::Missing);
    }
    let job_id = Uuid::new_v4();
    jobs.insert(
        job_id,
        ImportJobEntry {
            upload_id,
            owner_user_id,
            status: ImportJobState::Running,
            progress: JobProgress {
                entity: None,
                rows_applied: 0,
                total_rows: 0,
            },
            result: None,
            error: None,
            finished_at: None,
        },
    );
    Ok(job_id)
}

fn set_job_progress(job_id: Uuid, entity: Option<String>, rows_applied: u64, total_rows: u64) {
    let mut jobs = lock_registry();
    if let Some(job) = jobs.get_mut(&job_id) {
        job.progress = JobProgress {
            entity,
            rows_applied,
            total_rows,
        };
    }
}

fn finish_job(job_id: Uuid, result: ImportJobResult) {
    let mut jobs = lock_registry();
    if let Some(job) = jobs.get_mut(&job_id) {
        job.status = ImportJobState::Succeeded;
        job.progress.rows_applied = job.progress.total_rows;
        job.result = Some(result);
        job.finished_at = Some(Instant::now());
    }
}

fn fail_job(job_id: Uuid, error: String) {
    let mut jobs = lock_registry();
    if let Some(job) = jobs.get_mut(&job_id) {
        job.status = ImportJobState::Failed;
        job.error = Some(error);
        job.finished_at = Some(Instant::now());
    }
}

/// The `GET /data-transfer/import/jobs/{jobId}` payload — `None` for unknown
/// or expired jobs (finished entries drop out after an hour).
pub fn import_job_status(job_id: Uuid) -> Option<ImportJobStatus> {
    let mut jobs = lock_registry();
    prune_finished_jobs(&mut jobs);
    jobs.get(&job_id).map(|job| ImportJobStatus {
        status: job.status,
        progress: job.progress.clone(),
        result: job.result.clone(),
        error: job.error.clone(),
    })
}

/// Owner-scoped job status lookup enforcing caller ownership or `super_admin`.
pub async fn import_job_status_for_user(
    pool: &DbPool,
    actor_user_id: i64,
    job_id: Uuid,
) -> Result<Option<ImportJobStatus>, ApiError> {
    let entry = {
        let mut jobs = lock_registry();
        prune_finished_jobs(&mut jobs);
        jobs.get(&job_id).map(|job| {
            (
                job.owner_user_id,
                ImportJobStatus {
                    status: job.status,
                    progress: job.progress.clone(),
                    result: job.result.clone(),
                    error: job.error.clone(),
                },
            )
        })
    };
    let Some((owner_user_id, status)) = entry else {
        return Ok(None);
    };
    if owner_user_id != actor_user_id {
        crate::core::middleware::ensure_super_admin(pool, actor_user_id).await?;
    }
    Ok(Some(status))
}

// ---------------------------------------------------------------------------
// Execute + job runner
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct BackupClassification {
    sensitive: bool,
    tier: TransferTier,
    touches_system_settings: bool,
}

fn classify_backup_file(file: &BackupFile) -> BackupClassification {
    let touches_system_settings = file
        .tables
        .keys()
        .any(|key| key.rsplit('.').next() == Some("system_settings"));
    let tier = if file.format != "hotel-backup"
        || file.version != 1
        || protected_table_keys()
            .iter()
            .any(|key| file.tables.contains_key(key))
    {
        TransferTier::System
    } else {
        TransferTier::Business
    };
    let sensitive = file.format != "hotel-backup"
        || file.version != 1
        || file.includes_sensitive_data == Some(true)
        || file.tables.keys().any(|key| table_is_sensitive(key));
    BackupClassification {
        sensitive,
        tier,
        touches_system_settings,
    }
}

fn classification_from_parse_result(
    parse_result: &Result<BackupFile, String>,
) -> BackupClassification {
    match parse_result {
        Ok(file) => classify_backup_file(file),
        // A plaintext retired-format file is rejected by the job itself and
        // never imports anything, so it only needs the business tier (it is
        // still gated as sensitive). Everything else unreadable fails closed.
        Err(error) if error.starts_with(RETIRED_FORMAT_ERROR) => BackupClassification {
            sensitive: true,
            tier: TransferTier::Business,
            touches_system_settings: false,
        },
        Err(_) => BackupClassification {
            sensitive: true,
            tier: TransferTier::System,
            touches_system_settings: true,
        },
    }
}

#[cfg(test)]
fn classify_staged_file_sync(path: &Path, passphrase: Option<&str>) -> BackupClassification {
    classification_from_parse_result(&parse_staged_file(path, passphrase))
}

async fn load_and_classify_staged_file(
    upload_id: Uuid,
    passphrase: Option<String>,
) -> (BackupClassification, Option<BackupFile>) {
    let path = staged_upload_path(upload_id);
    if !path.exists() {
        // Missing uploads fail closed; execute reports NotFound separately.
        return (
            BackupClassification {
                sensitive: true,
                tier: TransferTier::System,
                touches_system_settings: true,
            },
            None,
        );
    }
    match tokio::task::spawn_blocking(move || parse_staged_file(&path, passphrase.as_deref())).await
    {
        Ok(result) => {
            let classification = classification_from_parse_result(&result);
            (classification, result.ok())
        }
        Err(_) => (
            BackupClassification {
                sensitive: true,
                tier: TransferTier::System,
                touches_system_settings: true,
            },
            None,
        ),
    }
}

#[cfg(test)]
fn staged_file_is_sensitive_sync(path: &Path, passphrase: Option<&str>) -> bool {
    classify_staged_file_sync(path, passphrase).sensitive
}

#[cfg(test)]
fn staged_file_tier_sync(path: &Path, passphrase: Option<&str>) -> TransferTier {
    classify_staged_file_sync(path, passphrase).tier
}

async fn staged_file_tier(upload_id: Uuid, passphrase: Option<String>) -> TransferTier {
    load_and_classify_staged_file(upload_id, passphrase)
        .await
        .0
        .tier
}

/// The permission checks that depend on the file and the requested mode —
/// layered on top of the route's `data_transfer:import` guard:
///
/// - sensitive file contents → `data_transfer:import_sensitive`
/// - `system_settings` changes → `settings:manage` and fresh step-up token
/// - `onConflict: "update"` → `data_transfer:override`
/// - `mode: "restore"` → `data_transfer:restore` **and** a fresh step-up token
///
/// Every denial is a 403 naming the missing permission, except step-up which
/// is a 401 — the standard "re-authenticate" signal.
pub async fn enforce_import_permissions(
    pool: &DbPool,
    user_id: i64,
    headers: &axum::http::HeaderMap,
    request: &ImportExecuteRequest,
) -> Result<TransferTier, ApiError> {
    enforce_import_permissions_and_load(pool, user_id, headers, request)
        .await
        .map(|(tier, _)| tier)
}

pub(super) async fn enforce_import_permissions_and_load(
    pool: &DbPool,
    user_id: i64,
    headers: &axum::http::HeaderMap,
    request: &ImportExecuteRequest,
) -> Result<(TransferTier, Option<BackupFile>), ApiError> {
    let (classification, parsed_file) =
        load_and_classify_staged_file(request.upload_id, request.passphrase.clone()).await;
    if classification.sensitive {
        crate::core::middleware::check_permission(pool, user_id, "data_transfer:import_sensitive")
            .await?;
    }
    // A file carrying the protected set can rewrite who can log in and what
    // they may do, so it clears the same bar as producing one: super admin
    // plus step-up re-authentication, on top of the import permissions.
    if classification.tier == TransferTier::System {
        crate::core::middleware::ensure_super_admin(pool, user_id).await?;
        let claims = crate::core::middleware::extract_claims(headers).await?;
        super::step_up::require_step_up(headers, &claims)?;
    }
    if classification.touches_system_settings {
        if !crate::core::middleware::is_super_admin(pool, user_id).await? {
            crate::core::middleware::check_permission(pool, user_id, "settings:manage").await?;
        }
        let claims = crate::core::middleware::extract_claims(headers).await?;
        super::step_up::require_step_up(headers, &claims)?;
    }
    if request.on_conflict == Some(ConflictPolicy::Update) {
        crate::core::middleware::check_permission(pool, user_id, "data_transfer:override").await?;
    }
    if request.mode == BackupImportMode::Restore {
        crate::core::middleware::check_permission(pool, user_id, "data_transfer:restore").await?;
        let claims = crate::core::middleware::extract_claims(headers).await?;
        super::step_up::require_step_up(headers, &claims)?;

        // Restore expands selected tables to all dependent child tables and clears them before
        // inserting, so a caller whose staged file only lists a parent table (e.g. `public.rooms`)
        // would otherwise wipe sensitive child tables without holding the corresponding rights.
        let file_keys = parsed_file
            .as_ref()
            .map(|file| file.tables.keys().cloned().collect::<HashSet<String>>());
        if let Some(file_keys) = file_keys {
            let mut selected: HashSet<String> = if request.tables.is_empty() {
                file_keys
                    .into_iter()
                    .filter(|key| {
                        !is_never_imported_key(key) && is_transferable_key(key, classification.tier)
                    })
                    .collect()
            } else {
                request
                    .tables
                    .iter()
                    .filter(|key| {
                        file_keys.contains(key.as_str())
                            && !is_never_imported_key(key)
                            && is_transferable_key(key, classification.tier)
                    })
                    .cloned()
                    .collect()
            };
            if !selected.is_empty() {
                let descriptors = DataTransferRepository::transfer_tables(pool).await?;
                let dependencies: HashMap<String, HashSet<String>> = descriptors
                    .iter()
                    .map(|descriptor| (descriptor.table.key(), descriptor.dependencies.clone()))
                    .collect();
                expand_full_overwrite_tables(&mut selected, &dependencies, classification.tier);
                if !classification.sensitive && selected.iter().any(|key| table_is_sensitive(key)) {
                    crate::core::middleware::check_permission(
                        pool,
                        user_id,
                        "data_transfer:import_sensitive",
                    )
                    .await?;
                }
                if !classification.touches_system_settings
                    && selected
                        .iter()
                        .any(|key| key.rsplit('.').next() == Some("system_settings"))
                    && !crate::core::middleware::is_super_admin(pool, user_id).await?
                {
                    crate::core::middleware::check_permission(pool, user_id, "settings:manage")
                        .await?;
                }
            }
        }
    }
    Ok((classification.tier, parsed_file))
}

pub async fn start_import_job(
    pool: &DbPool,
    import_user_id: i64,
    request: ImportExecuteRequest,
) -> Result<ImportExecuteResponse, ApiError> {
    let connection = DataTransferRepository::try_import_connection(pool).await?;
    start_import_job_with_connection(pool, import_user_id, request, connection, None, None).await
}

pub(super) async fn start_import_job_with_connection(
    pool: &DbPool,
    import_user_id: i64,
    request: ImportExecuteRequest,
    connection: sqlx::PgConnection,
    precomputed_tier: Option<TransferTier>,
    preloaded_file: Option<BackupFile>,
) -> Result<ImportExecuteResponse, ApiError> {
    if !request.confirm {
        return Err(ApiError::BadRequest(
            "confirm must be true to run an import — the operation is destructive".to_string(),
        ));
    }
    // Resolved from the file's own contents, then reused for the job — the
    // permission gate in `enforce_import_permissions` ran against the same
    // classification, so the two cannot disagree.
    let tier = match precomputed_tier {
        Some(tier) => tier,
        None => match preloaded_file.as_ref() {
            Some(file) => classify_backup_file(file).tier,
            None => staged_file_tier(request.upload_id, request.passphrase.clone()).await,
        },
    };
    for table in &request.tables {
        QualifiedTable::parse(table)?;
        if is_never_imported_key(table) {
            return Err(ApiError::BadRequest(format!(
                "Transfer table '{table}' cannot be imported: it records which schema patches the source database had applied, and restoring it would make this database misreport its own schema"
            )));
        }
        if !is_transferable_key(table, tier) {
            return Err(ApiError::BadRequest(format!(
                "Transfer table '{table}' is not permitted for this file's table set"
            )));
        }
    }

    let path = staged_upload_path(request.upload_id);
    let job_id = match try_register_job(request.upload_id, import_user_id) {
        Ok(job_id) => job_id,
        Err(RegisterJobError::Busy) => {
            return Err(ApiError::Conflict(
                "an import job is already running for this upload".to_string(),
            ));
        }
        Err(RegisterJobError::Missing) => {
            return Err(ApiError::NotFound(
                "staged upload not found — the file may have expired or been consumed".to_string(),
            ));
        }
    };

    let job_pool = pool.clone();
    let job_path = path.clone();
    let job_request = request;
    tokio::spawn(async move {
        run_import_job(
            job_pool,
            connection,
            job_id,
            job_path,
            job_request,
            import_user_id,
            tier,
            preloaded_file,
        )
        .await;
    });

    Ok(ImportExecuteResponse { job_id })
}

/// Job body: parse the staged file, run the import, then delete the file
/// regardless of outcome — the sweep only covers uploads that never reach a
/// job.
#[allow(clippy::too_many_arguments)]
async fn run_import_job(
    pool: DbPool,
    mut connection: sqlx::PgConnection,
    job_id: Uuid,
    path: PathBuf,
    request: ImportExecuteRequest,
    import_user_id: i64,
    tier: TransferTier,
    preloaded_file: Option<BackupFile>,
) {
    let started = Instant::now();
    audit_import_event(&pool, import_user_id, job_id, &request, "start", None, None).await;

    let outcome = execute_staged_import(
        &pool,
        &mut connection,
        job_id,
        &path,
        &request,
        import_user_id,
        tier,
        preloaded_file,
    )
    .await;

    if let Err(error) = tokio::fs::remove_file(&path).await {
        log::warn!("import job {job_id}: could not remove staged file: {error}");
    }
    remove_upload_owner(request.upload_id);

    match &outcome {
        Ok(result) => {
            audit_import_event(
                &pool,
                import_user_id,
                job_id,
                &request,
                "completed",
                Some(result),
                None,
            )
            .await;
            let detail = serde_json::json!({
                "job_id": job_id.to_string(),
                "inserted": result.inserted,
                "updated": result.updated,
                "skipped": result.skipped,
            });
            crate::core::job_runs::record(
                &pool,
                "data_transfer_import",
                Some(detail),
                None,
                started.elapsed(),
            )
            .await;
            log::info!("import job {job_id} completed: {result:?}");
        }
        Err(error) => {
            let message = job_error_message(error);
            log::error!("import job {job_id} failed: {error}");
            audit_import_event(
                &pool,
                import_user_id,
                job_id,
                &request,
                "failed",
                None,
                Some(&message),
            )
            .await;
            crate::core::job_runs::record(
                &pool,
                "data_transfer_import",
                None,
                Some(message),
                started.elapsed(),
            )
            .await;
        }
    }
    // Close before publishing a terminal status, so polling clients can retry
    // immediately. Cancellation/panic also closes the detached connection.
    if let Err(error) = connection.close().await {
        log::warn!("import job {job_id}: could not close admission connection: {error}");
    }
    match outcome {
        Ok(result) => finish_job(job_id, result),
        Err(error) => fail_job(job_id, job_error_message(&error)),
    }
}

/// Job-visible error text: messages written for clients pass through; raw
/// database/internal detail stays in the server log.
fn job_error_message(error: &ApiError) -> String {
    match error {
        ApiError::BadRequest(message) | ApiError::Conflict(message) => message.clone(),
        ApiError::NotFound(message) => message.clone(),
        _ => {
            "the import failed with an internal error — the transaction was rolled back".to_string()
        }
    }
}

async fn audit_import_event(
    pool: &DbPool,
    import_user_id: i64,
    job_id: Uuid,
    request: &ImportExecuteRequest,
    phase: &str,
    result: Option<&ImportJobResult>,
    error: Option<&str>,
) {
    let mut details = serde_json::json!({
        "job_id": job_id.to_string(),
        "phase": phase,
        "mode": serde_json::to_value(request.mode).unwrap_or(Value::Null),
        "on_conflict": request
            .on_conflict
            .and_then(|policy| serde_json::to_value(policy).ok())
            .unwrap_or(Value::Null),
    });
    if let Some(result) = result {
        details["inserted"] = result.inserted.into();
        details["updated"] = result.updated.into();
        details["skipped"] = result.skipped.into();
        details["entities"] = serde_json::to_value(&result.report.entities).unwrap_or(Value::Null);
    }
    if let Some(error) = error {
        details["error"] = error.into();
    }
    let _ = crate::services::audit::AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(import_user_id),
            action: "data_import",
            resource_type: "data_transfer",
            details: Some(details),
            ..Default::default()
        },
    )
    .await;
}

/// Parse the staged file inside the job, validate the `hotel-backup` header,
/// then hand the raw row maps to the import engine with the execute-time
/// mode and conflict policy.
#[allow(clippy::too_many_arguments)]
async fn execute_staged_import(
    pool: &DbPool,
    connection: &mut sqlx::PgConnection,
    job_id: Uuid,
    path: &Path,
    request: &ImportExecuteRequest,
    import_user_id: i64,
    tier: TransferTier,
    preloaded_file: Option<BackupFile>,
) -> Result<ImportJobResult, ApiError> {
    let file = match preloaded_file {
        Some(file) => file,
        None => {
            let file_path = path.to_path_buf();
            let passphrase = request.passphrase.clone();
            tokio::task::spawn_blocking(move || {
                parse_staged_file(&file_path, passphrase.as_deref())
            })
            .await
            .map_err(|error| ApiError::Internal(format!("backup parse task failed: {error}")))?
            .map_err(ApiError::BadRequest)?
        }
    };

    if file.format != "hotel-backup" {
        return Err(ApiError::BadRequest(format!(
            "unsupported backup format '{}'",
            file.format
        )));
    }
    if file.version != 1 {
        return Err(ApiError::BadRequest(format!(
            "unsupported hotel-backup version {} — this build understands version 1",
            file.version
        )));
    }
    if file.kind != "business-data" && file.kind != "full-system" {
        return Err(ApiError::BadRequest(format!(
            "unsupported backup kind '{}'",
            file.kind
        )));
    }
    import_structured_backup(
        pool,
        connection,
        job_id,
        import_user_id,
        tier,
        request,
        file.tables,
    )
    .await
}

/// The import engine: clear (restore) then insert every selected entity in
/// FK-safe order inside one transaction, with the execute-time conflict
/// policy and the missing-reference policy applied per row.
async fn import_structured_backup(
    pool: &DbPool,
    connection: &mut sqlx::PgConnection,
    job_id: Uuid,
    import_user_id: i64,
    tier: TransferTier,
    request: &ImportExecuteRequest,
    file_tables: BTreeMap<String, Vec<Box<RawValue>>>,
) -> Result<ImportJobResult, ApiError> {
    let descriptors = DataTransferRepository::transfer_tables(pool).await?;
    let descriptor_by_name: HashMap<String, TransferTable> = descriptors
        .into_iter()
        .map(|descriptor| (descriptor.table.key(), descriptor))
        .collect();
    let dependencies: HashMap<String, HashSet<String>> = descriptor_by_name
        .iter()
        .map(|(name, descriptor)| (name.clone(), descriptor.dependencies.clone()))
        .collect();

    // The file decides what can import; anything else in `tables` is carried
    // into the report so nothing is silently dropped.
    let mut importable: BTreeMap<String, Vec<Box<RawValue>>> = BTreeMap::new();
    let mut unsupported_entities = Vec::new();
    for (key, rows) in file_tables {
        let known = QualifiedTable::parse(&key)
            .map(|_| {
                !is_never_imported_key(&key)
                    && is_transferable_key(&key, tier)
                    && descriptor_by_name.contains_key(&key)
            })
            .unwrap_or(false);
        if known {
            importable.insert(key, rows);
        } else {
            unsupported_entities.push(key);
        }
    }

    let mut selected: HashSet<String> = if request.tables.is_empty() {
        importable.keys().cloned().collect()
    } else {
        request.tables.iter().cloned().collect()
    };
    for table in &selected {
        QualifiedTable::parse(table)?;
        if !is_transferable_key(table, tier) {
            return Err(ApiError::BadRequest(format!(
                "Transfer table '{table}' is not permitted for this file's table set"
            )));
        }
        if !importable.contains_key(table) {
            return Err(ApiError::BadRequest(format!(
                "Selected transfer table '{table}' is missing from the import file"
            )));
        }
    }
    if request.mode == BackupImportMode::Restore {
        expand_full_overwrite_tables(&mut selected, &dependencies, tier);
    }
    let selected_names: Vec<String> = selected.into_iter().collect();
    let order = transfer_order(&selected_names, &dependencies)?;
    let ordered_tables: Vec<TransferTable> = order
        .iter()
        .map(|name| {
            descriptor_by_name
                .get(name)
                .cloned()
                .expect("selected tables were validated against catalog")
        })
        .collect();

    // Transferable-parent edges are the preview's concern — here a truly
    // dangling one fails the deferred-constraint check below, which is the
    // correct outcome for the job.
    let (scan, _transferable_edges) = MissingRefScan::build(
        pool,
        &ordered_tables
            .iter()
            .map(|table| table.table.clone())
            .collect::<Vec<_>>(),
        import_user_id,
        tier,
    )
    .await?;

    let on_conflict = request.on_conflict.unwrap_or(ConflictPolicy::Skip);
    let total_rows: u64 = ordered_tables
        .iter()
        .filter_map(|table| importable.get(&table.table.key()))
        .map(|rows| rows.len() as u64)
        .sum();
    set_job_progress(job_id, None, 0, total_rows);

    let mut tx = connection.begin().await.map_err(ApiError::from)?;
    sqlx::query("SET LOCAL statement_timeout = '120s'")
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    // The clear and the insert both walk a foreign-key cycle (`users` <->
    // `guests`), which no ordering can satisfy while the constraints are
    // checked per statement -- deleting `users` first strands
    // `guests.created_by`, and inserting it first strands `users.guest_id`.
    // Deferring to COMMIT is what makes either direction possible. This must
    // happen before the clear, not just before the inserts.
    let relaxed = DataTransferRepository::relax_foreign_keys(&mut tx, &ordered_tables).await?;
    DataTransferRepository::set_transfer_triggers(&mut tx, &ordered_tables, false).await?;

    // Every ALTER TABLE above has to happen before anything queues a deferred
    // trigger event, because PostgreSQL refuses to alter a table that has any
    // pending. Deferring only after the schema is settled keeps the clear and
    // the inserts inside the window where ordering does not matter.
    sqlx::query("SET CONSTRAINTS ALL DEFERRED")
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    let mut problems: ProblemCounts = HashMap::new();
    let mut preserve_tables: HashSet<String> = HashSet::new();

    if request.mode == BackupImportMode::Restore {
        let (external_fks, all_fks) =
            DataTransferRepository::referencing_fks_for_restore(&mut tx, &ordered_tables).await?;
        for table in &ordered_tables {
            let key = table.table.key();
            if external_fks.contains_key(&key) && table.primary_key_columns.len() == 1 {
                preserve_tables.insert(key);
            }
        }
        // Upward transitive closure: any parent of a preserved table must also
        // be preserved so clear_transfer_tables never deletes a parent out from
        // under retained rows.
        loop {
            let mut added = false;
            for table in &ordered_tables {
                let key = table.table.key();
                if table.primary_key_columns.len() == 1
                    && !preserve_tables.contains(&key)
                    && all_fks.get(&key).is_some_and(|fks| {
                        fks.iter().any(|fk| {
                            preserve_tables
                                .contains(&format!("{}.{}", fk.child_schema, fk.child_table))
                        })
                    })
                {
                    preserve_tables.insert(key);
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
        let reverse_tables: Vec<_> = ordered_tables.iter().rev().cloned().collect();
        let clearable_tables: Vec<_> = reverse_tables
            .iter()
            .filter(|t| !preserve_tables.contains(&t.table.key()))
            .cloned()
            .collect();
        DataTransferRepository::clear_transfer_tables(&mut tx, &clearable_tables).await?;

        for table in reverse_tables
            .iter()
            .filter(|t| preserve_tables.contains(&t.table.key()))
        {
            let key = table.table.key();
            let pk_column = &table.primary_key_columns[0];
            let keep_pks: Vec<String> = importable
                .get(&key)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|raw| {
                            serde_json::from_str::<Map<String, Value>>(raw.get()).ok()
                        })
                        .filter_map(|obj| match obj.get(pk_column) {
                            Some(Value::String(s)) => Some(s.clone()),
                            Some(Value::Number(n)) => Some(n.to_string()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            if key == "public.users" {
                let deactivated =
                    DataTransferRepository::deactivate_retained_stale_users(&mut tx, &keep_pks)
                        .await?;
                if deactivated > 0 {
                    *problems
                        .entry((
                            key,
                            "deactivated stale users retained by append-only audit_logs"
                                .to_string(),
                        ))
                        .or_default() += deactivated;
                }
            } else {
                let blocking = all_fks.get(&key).map(Vec::as_slice).unwrap_or(&[]);
                let retained = DataTransferRepository::prune_unreferenced_rows(
                    &mut tx, table, pk_column, &keep_pks, blocking,
                )
                .await?;
                if retained > 0 {
                    *problems
                        .entry((
                            key,
                            "retained existing rows still referenced outside the restore selection"
                                .to_string(),
                        ))
                        .or_default() += retained;
                }
            }
        }
    } else {
        // A merge keeps the file's ids. Where an id already names a different
        // record here, every conflict policy is wrong — skip drops the file's
        // record and lets its children attach to ours, update overwrites ours
        // — so refuse the whole file before writing anything.
        let mut conflicts = Vec::new();
        for table in ordered_tables
            .iter()
            .filter(|table| identity_check_applies(table))
        {
            let name = table.table.key();
            let Some(rows) = importable.get(&name) else {
                continue;
            };
            let pk_column = &table.primary_key_columns[0];
            let pairs: Vec<(String, Uuid)> = rows
                .iter()
                .filter_map(|raw| serde_json::from_str::<Map<String, Value>>(raw.get()).ok())
                .filter_map(|object| identity_pair(&object, pk_column))
                .collect();
            let mismatched = identity_mismatches(&mut tx, table, &pairs).await?;
            if !mismatched.is_empty() {
                conflicts.push(identity_conflict_summary(&name, &mismatched));
            }
        }
        if !conflicts.is_empty() {
            let _ = tx.rollback().await;
            return Err(ApiError::BadRequest(format!(
                "Merge refused: {}. Merging would drop or overwrite those records. Use restore, or merge only into a copy of the file's source database. No changes were saved.",
                conflicts.join("; ")
            )));
        }
    }

    let mut report = ImportJobReport {
        entities: Vec::new(),
        relationship_problems: Vec::new(),
        unsupported_entities,
    };
    let mut rows_applied = 0_u64;

    for table in &ordered_tables {
        let name = table.table.key();
        set_job_progress(job_id, Some(name.clone()), rows_applied, total_rows);
        let mut outcome = ImportEntityOutcome {
            entity: name.clone(),
            inserted: 0,
            updated: 0,
            skipped: 0,
        };
        // `remove` so the row loop owns the storage — selected tables that are
        // absent from the file (restore expands the selection to dependents)
        // still get a report row: they were cleared.
        let Some(rows) = importable.remove(&name) else {
            report.entities.push(outcome);
            continue;
        };

        let row_conflict = if table.table.schema == "public" && table.table.name == "audit_logs" {
            ConflictPolicy::Skip
        } else if request.mode == BackupImportMode::Restore && preserve_tables.contains(&name) {
            ConflictPolicy::Update
        } else {
            on_conflict
        };
        let mut pending: Vec<(usize, serde_json::Map<String, Value>)> = Vec::with_capacity(500);

        for (index, object) in rows_into_objects(rows, &name).enumerate() {
            let mut object = object.map_err(|error| row_error(&name, index, &error))?;
            if let Some((column, parent)) = scan.apply(&name, &mut object) {
                if !pending.is_empty() {
                    let first_idx = pending[0].0;
                    let batch: Vec<_> = pending.drain(..).map(|(_, row)| row).collect();
                    match DataTransferRepository::insert_transfer_rows_batch(
                        &mut tx,
                        table,
                        &batch,
                        row_conflict,
                    )
                    .await
                    {
                        Ok((ins, upd, skp)) => {
                            outcome.inserted += ins;
                            outcome.updated += upd;
                            outcome.skipped += skp;
                        }
                        Err(error) => {
                            let _ = tx.rollback().await;
                            return Err(row_error(&name, first_idx, &error));
                        }
                    }
                }
                outcome.skipped += 1;
                *problems
                    .entry((name.clone(), relationship_problem_reason(&column, &parent)))
                    .or_default() += 1;
            } else {
                pending.push((index, object));
                if pending.len() >= 500 {
                    let first_idx = pending[0].0;
                    let batch: Vec<_> = pending.drain(..).map(|(_, row)| row).collect();
                    match DataTransferRepository::insert_transfer_rows_batch(
                        &mut tx,
                        table,
                        &batch,
                        row_conflict,
                    )
                    .await
                    {
                        Ok((ins, upd, skp)) => {
                            outcome.inserted += ins;
                            outcome.updated += upd;
                            outcome.skipped += skp;
                        }
                        Err(error) => {
                            let _ = tx.rollback().await;
                            return Err(row_error(&name, first_idx, &error));
                        }
                    }
                }
            }
            rows_applied += 1;
            if rows_applied.is_multiple_of(PROGRESS_UPDATE_EVERY) {
                set_job_progress(job_id, Some(name.clone()), rows_applied, total_rows);
            }
        }
        if !pending.is_empty() {
            let first_idx = pending[0].0;
            let batch: Vec<_> = pending.drain(..).map(|(_, row)| row).collect();
            match DataTransferRepository::insert_transfer_rows_batch(
                &mut tx,
                table,
                &batch,
                row_conflict,
            )
            .await
            {
                Ok((ins, upd, skp)) => {
                    outcome.inserted += ins;
                    outcome.updated += upd;
                    outcome.skipped += skp;
                }
                Err(error) => {
                    let _ = tx.rollback().await;
                    return Err(row_error(&name, first_idx, &error));
                }
            }
        }
        report.entities.push(outcome);
        set_job_progress(job_id, Some(name.clone()), rows_applied, total_rows);
    }

    // Deferred checks fire on COMMIT — validate them while the transaction is
    // still open so a violation reports as a clearable import error instead of
    // a bare COMMIT failure.
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            log::error!("Data transfer import deferred constraint check failed: {error}");
            ApiError::BadRequest(
                "Import failed a deferred foreign-key or check constraint. No changes were saved."
                    .to_string(),
            )
        })?;

    DataTransferRepository::set_transfer_triggers(&mut tx, &ordered_tables, true).await?;
    DataTransferRepository::restore_foreign_keys(&mut tx, &relaxed).await?;
    DataTransferRepository::reset_transfer_sequences(&mut tx, &ordered_tables).await?;
    tx.commit().await.map_err(ApiError::from)?;

    // A restore can rewrite RBAC grants and settings rows wholesale; converge
    // every replica's caches now rather than leaving them stale for the TTL.
    crate::core::rbac_cache::invalidate_all(pool).await;
    crate::core::settings_cache::invalidate_all(pool).await;
    crate::core::code_setup_cache::invalidate_all(pool).await;
    crate::core::tax_schedule_cache::invalidate_all(pool).await;
    crate::core::db::clear_timezone_cache();
    crate::core::auth::AuthService::invalidate_all_session_caches(pool).await;
    // Same for staff UI: the restore bypasses domain_for_path (no per-route
    // mutation fired), so fan every domain out or other replicas' clients
    // keep stale TanStack views until some unrelated mutation lands.
    if let Some(hub) = crate::modules::realtime::hub::DataChangeHub::for_fanout(pool.clone()) {
        for domain in [
            "bookings",
            "guests",
            "rooms",
            "ledgers",
            "housekeeping",
            "night-audit",
        ] {
            hub.publish_data_changed(domain);
        }
    }

    report.relationship_problems = problems
        .into_iter()
        .map(|((entity, reason), rows)| ImportRelationshipProblem {
            entity,
            rows,
            reason,
        })
        .collect();
    report.relationship_problems.sort_by(|left, right| {
        left.entity
            .cmp(&right.entity)
            .then(left.reason.cmp(&right.reason))
    });

    Ok(ImportJobResult {
        inserted: report.entities.iter().map(|entity| entity.inserted).sum(),
        updated: report.entities.iter().map(|entity| entity.updated).sum(),
        skipped: report.entities.iter().map(|entity| entity.skipped).sum(),
        report,
    })
}

/// Attach the entity and row position to an insert/parse failure — a bare
/// constraint name means nothing against a 256 MB file.
fn row_error(entity: &str, index: usize, error: &ApiError) -> ApiError {
    ApiError::BadRequest(format!(
        "Import failed for {entity} row {}: {}. No changes were saved.",
        index + 1,
        super::service::import_error_detail(error)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniff_classifies_each_backup_shape() {
        assert_eq!(
            detect_backup_format(br#"{"format":"hotel-backup","version":1,"kind":"business-data""#),
            "v1"
        );
        // Whitespace/formatting must not change the verdict.
        assert_eq!(
            detect_backup_format(b"{ \"format\": \"hotel-backup\", \"version\": 1 }"),
            "v1"
        );
        // Retired shapes are flagged as legacy so the parse error can name
        // them: schema-driven "2.0" exports, the flat booking export, and the
        // retired hotel-backup v3 document all land here.
        assert_eq!(
            detect_backup_format(br#"{"format":"hotel-backup","version":3,"kind":"business-data""#),
            "legacy"
        );
        assert_eq!(
            detect_backup_format(br#"{"version":"2.0","exported_at":"x","tables":{}}"#),
            "legacy"
        );
        assert_eq!(
            detect_backup_format(br#"{"version":"1.0","guests":[]}"#),
            "legacy"
        );
        // A legacy v1-shaped body with no version still detects by its table
        // fields.
        assert_eq!(detect_backup_format(br#"{"bookings":[]}"#), "legacy");
        // "public.guests" in a tables map must not trip the legacy `"guests"`
        // sniff — but it is still a "2.0" export, hence legacy.
        assert_eq!(
            detect_backup_format(br#"{"version":"2.0","tables":{"public.guests":[]}}"#),
            "legacy"
        );
        assert_eq!(detect_backup_format(br#"{"hello":"world"}"#), "unknown");
        assert_eq!(detect_backup_format(b""), "unknown");
    }

    fn scan_with(refs: Vec<DanglingRef>, existing: HashSet<String>) -> MissingRefScan {
        MissingRefScan {
            refs: HashMap::from([("public.child".to_string(), refs)]),
            existing: HashMap::from([("public.users".to_string(), existing)]),
            fallback_user_id: 42,
        }
    }

    #[test]
    fn missing_audit_user_remaps_to_importing_admin() {
        let scan = scan_with(
            vec![DanglingRef {
                column: "created_by".to_string(),
                parent_key: "public.users".to_string(),
                required: true,
                audit_remap: true,
            }],
            HashSet::from(["7".to_string()]),
        );
        let mut row = Map::from_iter([("created_by".to_string(), Value::Number(999.into()))]);
        assert_eq!(scan.apply("public.child", &mut row), None);
        assert_eq!(row["created_by"], Value::Number(42.into()));
    }

    #[test]
    fn missing_nullable_ref_becomes_null() {
        let scan = scan_with(
            vec![DanglingRef {
                column: "approver_id".to_string(),
                parent_key: "public.users".to_string(),
                required: false,
                audit_remap: false,
            }],
            HashSet::new(),
        );
        let mut row = Map::from_iter([("approver_id".to_string(), Value::Number(999.into()))]);
        assert_eq!(scan.apply("public.child", &mut row), None);
        assert_eq!(row["approver_id"], Value::Null);
    }

    #[test]
    fn missing_required_ref_skips_the_row() {
        let scan = scan_with(
            vec![DanglingRef {
                column: "role_id".to_string(),
                parent_key: "public.users".to_string(),
                required: true,
                audit_remap: false,
            }],
            HashSet::new(),
        );
        let mut row = Map::from_iter([("role_id".to_string(), Value::Number(999.into()))]);
        let skipped = scan.apply("public.child", &mut row);
        assert_eq!(
            skipped,
            Some(("role_id".to_string(), "public.users".to_string()))
        );
        // The preview's non-mutating pass reports the same fate.
        let (reason, rewrites) = scan.assess("public.child", &row);
        assert_eq!(
            reason,
            Some(("role_id".to_string(), "public.users".to_string()))
        );
        assert_eq!(rewrites, 0);
    }

    #[test]
    fn present_ref_is_left_alone() {
        let scan = scan_with(
            vec![DanglingRef {
                column: "created_by".to_string(),
                parent_key: "public.users".to_string(),
                required: true,
                audit_remap: false,
            }],
            HashSet::from(["9".to_string()]),
        );
        let mut row = Map::from_iter([("created_by".to_string(), Value::Number(9.into()))]);
        assert_eq!(scan.apply("public.child", &mut row), None);
        assert_eq!(row["created_by"], Value::Number(9.into()));
    }

    fn permission_test_document(tables: &str, flag: &str) -> String {
        format!(
            r#"{{
            "format":"hotel-backup","version":1,"kind":"business-data",
            "exportId":"11111111-1111-1111-1111-111111111111",
            "exportedAt":"x","applicationVersion":"0",
            "source":{{"environment":"test","databaseProvider":"postgresql"}},
            "manifest":{{"entities":[],"exclusions":[]}},
            {flag},"tables":{{{tables}}},
            "integrity":{{"entities":0,"rows":0,"entityRows":{{}},"completedAt":"x"}}
        }}"#
        )
    }

    #[test]
    fn import_permissions_decode_json_keys() {
        let path = std::env::temp_dir().join(format!("backup-permissions-{}.json", Uuid::new_v4()));
        for (tables, flag, sensitive, tier) in [
            (
                r#""public.rooms":[]"#,
                r#""includesSensitiveData":false"#,
                false,
                TransferTier::Business,
            ),
            (
                r#""public.guests":[]"#,
                r#""includesSensitiveData":false"#,
                true,
                TransferTier::Business,
            ),
            (
                r#""public.\u0067uests":[]"#,
                r#""includesSensitiveData":false"#,
                true,
                TransferTier::Business,
            ),
            (
                r#""\u0070ublic.users":[]"#,
                r#""includesSensitiveData":false"#,
                false,
                TransferTier::System,
            ),
            (
                r#""public.\u0075sers":[]"#,
                r#""includesSensitiveData":false"#,
                false,
                TransferTier::System,
            ),
            (
                "",
                r#""includesSensitive\u0044ata":true"#,
                true,
                TransferTier::Business,
            ),
        ] {
            fs::write(&path, permission_test_document(tables, flag)).unwrap();
            // Confirm the importer accepts the same document being classified.
            parse_staged_file(&path, None).unwrap();
            assert_eq!(
                staged_file_is_sensitive_sync(&path, None),
                sensitive,
                "{tables} {flag}"
            );
            assert_eq!(staged_file_tier_sync(&path, None), tier, "{tables} {flag}");
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn import_permissions_decode_encrypted_backup_keys() {
        use super::super::crypto::BackupEncryptor;

        let path = std::env::temp_dir().join(format!("backup-permissions-{}.json", Uuid::new_v4()));
        let passphrase = "test-backup-passphrase";
        let document = permission_test_document(
            r#""public.\u0067uests":[],"public.\u0075sers":[]"#,
            r#""includesSensitiveData":false"#,
        );
        let mut encryptor = BackupEncryptor::new(passphrase).unwrap();
        let mut encrypted = encryptor.push(document.as_bytes()).unwrap();
        encrypted.extend(encryptor.finish().unwrap());
        fs::write(&path, encrypted).unwrap();
        parse_staged_file(&path, Some(passphrase)).unwrap();
        assert!(staged_file_is_sensitive_sync(&path, Some(passphrase)));
        assert_eq!(
            staged_file_tier_sync(&path, Some(passphrase)),
            TransferTier::System
        );
        assert!(staged_file_is_sensitive_sync(&path, None));
        assert_eq!(
            staged_file_tier_sync(&path, Some("wrong-password")),
            TransferTier::System
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn import_permissions_fail_closed_for_invalid_files() {
        let path = std::env::temp_dir().join(format!("backup-permissions-{}.json", Uuid::new_v4()));
        for document in [
            r#"{"format":"hotel-backup","version":1,"tables":{}}"#,
            "not json",
        ] {
            fs::write(&path, document).unwrap();
            assert!(staged_file_is_sensitive_sync(&path, None));
            assert_eq!(staged_file_tier_sync(&path, None), TransferTier::System);
        }
        fs::remove_file(&path).unwrap();
        assert!(staged_file_is_sensitive_sync(&path, None));
        assert_eq!(staged_file_tier_sync(&path, None), TransferTier::System);
    }

    #[test]
    fn staged_file_parse_accepts_a_v1_document_and_tolerates_unknown_fields() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("data-transfer-parse-test-{}.json", Uuid::new_v4()));
        // A document carrying fields this build does not know (like the stray
        // `guests` key) must still parse — forward compatibility means newer
        // fields never block an import.
        let document = br#"{
            "format":"hotel-backup","version":1,"kind":"business-data",
            "exportId":"11111111-1111-1111-1111-111111111111",
            "exportedAt":"x","applicationVersion":"0","guests":[],
            "source":{"environment":"test","databaseProvider":"postgresql"},
            "manifest":{"entities":[],"exclusions":[]},
            "tables":{},
            "integrity":{"entities":0,"rows":0,"entityRows":{},"completedAt":"x"}
        }"#;
        fs::write(&path, document).expect("fixture writes");
        let parsed = parse_staged_file(&path, None).expect("v1 document parses");
        assert_eq!(parsed.version, 1);
        fs::remove_file(&path).ok();
    }

    #[test]
    fn staged_file_parse_rejects_a_legacy_document_with_a_named_error() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("data-transfer-parse-test-{}.json", Uuid::new_v4()));
        fs::write(&path, br#"{"version":"2.0","exported_at":"x","tables":{}}"#)
            .expect("fixture writes");
        let error = parse_staged_file(&path, None).expect_err("legacy files must be rejected");
        assert!(
            error.contains("retired export format"),
            "the error must name the legacy format: {error}"
        );
        fs::remove_file(&path).ok();
    }

    #[test]
    fn pk_binding_comes_from_the_column_type() {
        // The binding is chosen by the declared udt_name, never by the file's
        // value shapes — an all-numeric id set on a varchar key column still
        // binds text[] (a bigint[] bind fails the ANY() probe).
        assert!(matches!(PkBinding::for_udt(Some("int2")), PkBinding::Int));
        assert!(matches!(PkBinding::for_udt(Some("int4")), PkBinding::Int));
        assert!(matches!(PkBinding::for_udt(Some("int8")), PkBinding::Int));
        assert!(matches!(PkBinding::for_udt(Some("uuid")), PkBinding::Uuid));
        assert!(matches!(
            PkBinding::for_udt(Some("varchar")),
            PkBinding::Text
        ));
        assert!(matches!(PkBinding::for_udt(Some("text")), PkBinding::Text));
        assert!(matches!(PkBinding::for_udt(None), PkBinding::Text));
        // Canonical form: ints normalize ("007" -> 7), text compares verbatim.
        assert_eq!(PkBinding::Int.canonical("007").as_deref(), Some("7"));
        assert_eq!(PkBinding::Text.canonical("007").as_deref(), Some("007"));
        assert_eq!(PkBinding::Int.canonical("abc"), None);
    }

    #[test]
    fn upload_cap_is_256_mib() {
        // The documented backup ceiling — `DefaultBodyLimit::max(...)` on the
        // route and every "how large can a backup be" answer agree on this
        // number. Pinned as a bare literal so changing the constant forces
        // this test to be edited deliberately.
        assert_eq!(MAX_UPLOAD_BYTES, 268_435_456);
    }

    #[tokio::test]
    async fn oversize_mid_stream_is_rejected_and_leaves_no_files() {
        let dir = std::env::temp_dir().join(format!("dt-cap-mid-{}", Uuid::new_v4()));
        // A body that only crosses the cap in its second chunk — the running
        // byte count must trip mid-stream, not just on a Content-Length or a
        // single oversized first chunk.
        let stream = async_stream::stream! {
            yield Ok::<_, std::io::Error>(vec![b' '; 768]);
            yield Ok::<_, std::io::Error>(vec![b' '; 768]);
        };
        let rejected = stage_backup_upload_to(Body::from_stream(stream), &dir, 1024).await;
        assert!(matches!(rejected, Err(StageUploadError::PayloadTooLarge)));
        // The aborted `.part` file is removed — nothing partial stays behind
        // for the sweep to find.
        let leftovers = fs::read_dir(&dir)
            .map(|mut d| d.next().is_some())
            .unwrap_or(false);
        assert!(!leftovers, "an aborted upload must not leave staging files");
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn encrypted_envelope_stages_across_arbitrary_chunk_boundaries() {
        use super::super::crypto::BackupEncryptor;

        let dir = std::env::temp_dir().join(format!("dt-enc-stage-{}", Uuid::new_v4()));
        let document =
            permission_test_document(r#""public.guests":[]"#, r#""includesSensitiveData":false"#);
        let mut encryptor = BackupEncryptor::new("test-passphrase").unwrap();
        let mut encrypted = encryptor.push(document.as_bytes()).unwrap();
        encrypted.extend(encryptor.finish().unwrap());

        // Split right through ENVELOPE_MAGIC so prefix accumulation across chunks is exercised.
        let part_a = encrypted[..5].to_vec();
        let part_b = encrypted[5..20].to_vec();
        let part_c = encrypted[20..].to_vec();
        let stream = async_stream::stream! {
            yield Ok::<_, std::io::Error>(part_a);
            yield Ok::<_, std::io::Error>(part_b);
            yield Ok::<_, std::io::Error>(part_c);
        };

        let staged = stage_backup_upload_to(Body::from_stream(stream), &dir, MAX_UPLOAD_BYTES)
            .await
            .expect("encrypted backup envelope must stage");
        assert_eq!(staged.detected_format, "encrypted");

        let parsed = parse_staged_file(
            &staged_json_path(&dir, staged.upload_id),
            Some("test-passphrase"),
        )
        .expect("staged encrypted upload must decrypt and parse");
        assert_eq!(parsed.version, 1);

        let truncated_magic = ENVELOPE_MAGIC[..8].to_vec();
        let truncated =
            stage_backup_upload_to(Body::from(truncated_magic), &dir, MAX_UPLOAD_BYTES).await;
        assert!(matches!(truncated, Err(StageUploadError::BadRequest(_))));

        let garbage =
            stage_backup_upload_to(Body::from(b"[1,2,3]".to_vec()), &dir, MAX_UPLOAD_BYTES).await;
        assert!(matches!(garbage, Err(StageUploadError::BadRequest(_))));

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn whitespace_prefix_still_counts_against_the_upload_cap() {
        let dir = std::env::temp_dir().join(format!("dt-cap-test-{}", Uuid::new_v4()));
        // 4 KiB of pure whitespace against a 1 KiB cap: all-whitespace chunks
        // used to `continue` before their bytes were counted, so an unbounded
        // whitespace prefix bypassed the mid-stream limit entirely.
        let rejected = stage_backup_upload_to(Body::from(vec![b' '; 4096]), &dir, 1024).await;
        assert!(matches!(rejected, Err(StageUploadError::PayloadTooLarge)));

        // Whitespace inside the cap is measured, not rejected — a small
        // whitespace-prefixed document still stages and sniffs.
        let mut document = vec![b' '; 512];
        document.extend_from_slice(br#"{"bookings":[]}"#);
        let staged = stage_backup_upload_to(Body::from(document), &dir, 1024)
            .await
            .expect("a small whitespace-prefixed JSON document still stages");
        assert_eq!(staged.detected_format, "legacy");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn staged_file_parse_rejects_unrecognized_documents() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("data-transfer-parse-test-{}.json", Uuid::new_v4()));
        fs::write(&path, b"[1,2,3]").expect("fixture writes");
        assert!(parse_staged_file(&path, None).is_err());
        fs::remove_file(&path).ok();
    }
}
