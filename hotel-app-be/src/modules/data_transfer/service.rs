//! Data-transfer workflows

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::body::{Body, Bytes};
use uuid::Uuid;

use super::repository::{DataTransferRepository, QualifiedTable, TransferTable};
use crate::core::config::Environment;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::{
    BackupEntityDescriptor, BackupExclusion, BackupIntegrity, BackupManifest, BackupRelationship,
    BackupSchemaRevision, BackupSource, ExportPreview, ExportScope, TransferTablePreview,
};

/// Every transferable table in foreign-key-safe **insert** order (parents
/// before children). Clearing for restore walks this in reverse. This is the
/// single source of truth — the export entity set, the import allowlist, and
/// column introspection all derive from it; the import's actual order comes
/// from `transfer_order` over live FK metadata.
pub const TABLE_INSERT_ORDER: &[&str] = &[
    // configuration / roots
    "amenities",
    "booking_channels",
    "code_groups",
    "code_items",
    "number_sequences",
    "number_sequence_counters",
    "tax_rate_schedules",
    "companies",
    "corporate_accounts",
    "corporate_account_contacts",
    "email_templates",
    "guests",
    // guest-derived configuration, consent and notification state — all of
    // these reference `guests` (or nothing transferable) and the notification
    // tables' only other parent, `users`, is excluded.
    "guest_segments",
    "email_suppressions",
    "notification_subscriptions",
    "notification_consent_events",
    "staff_notifications",
    "staff_notification_reads",
    "promotions",
    "promotion_exclusions",
    "voucher_batches",
    "vouchers",
    "promotion_channels",
    // campaigns reference `promotions` and `guest_segments` (RESTRICT) plus
    // `email_templates`, so it cannot sit any earlier.
    "email_campaigns",
    "guest_documents",
    "guest_notes",
    "guest_preferences",
    "loyalty_programs",
    "loyalty_program_rules",
    "loyalty_tiers",
    "promotion_loyalty_tiers",
    "loyalty_memberships",
    "loyalty_members",
    "loyalty_accounts",
    "loyalty_rewards",
    "night_audit_runs",
    "night_audit_details",
    "points_transactions",
    "rate_plans",
    "rate_plan_restrictions",
    "reward_catalog",
    "room_status_transitions",
    "room_types",
    "promotion_rate_plans",
    "promotion_room_types",
    "online_inventory_allocations",
    "guest_complimentary_credits",
    "room_rates",
    // channel pricing config: parents booking_channels / room_types /
    // rate_plans all precede this point.
    "channel_pricing_rules",
    "channel_commission_rules",
    "channel_room_type_mappings",
    "channel_rate_plan_mappings",
    "room_type_amenities",
    "rooms",
    "room_amenities",
    "room_events",
    "utility_tariffs",
    "utility_meters",
    "utility_meter_readings",
    "utility_bills",
    "utility_bill_meters",
    "ical_feeds",
    // room allotments may be referenced by bookings (`bookings.allotment_id`).
    "room_allotments",
    // multi-room parent; member bookings reference it.
    "booking_groups",
    "bookings",
    "booking_waitlist",
    "ical_external_events",
    "voucher_redemptions",
    "voucher_redemption_allocations",
    "booking_guests",
    "booking_history",
    "booking_modifications",
    // support threads reference `guests` (RESTRICT) and `bookings`;
    // consent_records reference `guests`/`bookings`/`users`.
    "support_conversations",
    "support_messages",
    "support_events",
    "consent_records",
    "customer_ledgers",
    "customer_ledger_payments",
    "event_venues",
    "hotel_events",
    "event_line_items",
    "event_tasks",
    "guest_reviews",
    "housekeeping_tasks",
    "invoices",
    "maintenance_tickets",
    "room_blocks",
    "lost_and_found_items",
    "shift_handovers",
    "cashier_shifts",
    "guest_service_requests",
    "wakeup_calls",
    "sms_deliveries",
    "night_audit_posted_nights",
    "payments",
    "payment_receipt_requests",
    "loyalty_transactions",
    "reward_redemptions",
    "loyalty_redemptions",
    "room_changes",
    "room_history",
    "room_status_change_log",
    "self_checkin_events",
    "services",
    "booking_services",
    "system_settings",
    "seasonal_theme_schedules",
];

/// Transferable tables carrying sensitive business data — guest PII,
/// financial movements, staff records, and operational history. Everything
/// in [`TABLE_INSERT_ORDER`] not listed here is configuration/reference data
/// that a `standard` export may emit; anything listed here requires the
/// `full`/`backup` scopes (and `data_transfer:export_sensitive`).
///
/// The list is deliberately explicit rather than derived from name prefixes:
/// classification is a per-table decision, and an explicit list fails loudly
/// (via the subset test) when a new transferable table is added without a
/// sensitivity call being made.
pub const SENSITIVE_TABLES: &[&str] = &[
    // guest identity, contact, and derived state
    "guests",
    "guest_segments",
    "guest_documents",
    "guest_notes",
    "guest_preferences",
    "guest_complimentary_credits",
    "guest_reviews",
    "email_suppressions",
    "consent_records",
    // corporate billing accounts and their contacts
    "companies",
    "corporate_accounts",
    "corporate_account_contacts",
    // bookings and everything hanging off them
    "booking_groups",
    "bookings",
    "booking_guests",
    "booking_history",
    "booking_modifications",
    "booking_services",
    "booking_waitlist",
    "self_checkin_events",
    "guest_service_requests",
    "wakeup_calls",
    "room_allotments",
    "ical_feeds",
    "ical_external_events",
    // payments, ledgers, invoicing
    "payments",
    "payment_receipt_requests",
    "invoices",
    "customer_ledgers",
    "customer_ledger_payments",
    "vouchers",
    "voucher_batches",
    "voucher_redemptions",
    "voucher_redemption_allocations",
    // loyalty accounts and movement history
    "loyalty_memberships",
    "loyalty_members",
    "loyalty_accounts",
    "loyalty_transactions",
    "loyalty_redemptions",
    "reward_redemptions",
    "points_transactions",
    // operational history and staff-linked records
    "housekeeping_tasks",
    "maintenance_tickets",
    "room_blocks",
    "lost_and_found_items",
    "shift_handovers",
    "cashier_shifts",
    "night_audit_runs",
    "night_audit_details",
    "night_audit_posted_nights",
    "room_events",
    "room_changes",
    "room_history",
    "room_status_change_log",
    "support_conversations",
    "support_messages",
    "support_events",
    // notification and marketing send state tied to people
    "notification_subscriptions",
    "notification_consent_events",
    "staff_notifications",
    "staff_notification_reads",
    "email_campaigns",
    "sms_deliveries",
    "online_inventory_allocations",
    // utility readings/bills & events
    "utility_meter_readings",
    "utility_bills",
    "utility_bill_meters",
    "hotel_events",
    "event_line_items",
    "event_tasks",
    // system configuration (gated behind sensitive/settings checks)
    "system_settings",
    "seasonal_theme_schedules",
];

/// Whether a qualified (`public.guests`) or bare (`guests`) table name is in
/// [`SENSITIVE_TABLES`].
pub fn table_is_sensitive(name_or_key: &str) -> bool {
    let bare = name_or_key.rsplit('.').next().unwrap_or(name_or_key);
    SENSITIVE_TABLES.contains(&bare)
}

/// Schema tables outside the business-data set, as `name → reason` pairs.
///
/// These are excluded from `standard`, `full` and `backup` documents and
/// listed in those manifests' `exclusions`. [`ExportScope::System`] is the
/// exception: it carries them, which is what makes a restore able to rebuild
/// logins, RBAC grants and audit history. Every table `transfer_tables()` can
/// see that is not in [`TABLE_INSERT_ORDER`] must appear here — nothing is
/// silently omitted from either the document or the manifest.
///
/// Reason codes:
/// - `credentials_and_auth_state` — password hashes, TOTP seeds, RBAC grants.
/// - `session_or_token_material` — live sessions and token/challenge state.
/// - `sensitive_ekyc_pii` — identity documents and biometric evidence.
/// - `ephemeral_queue_state` — live send/request queues; re-import replays them.
/// - `internal_system_table` — platform bookkeeping, not business data.
pub const EXCLUDED_TABLES: &[(&str, &str)] = &[
    ("public.users", "credentials_and_auth_state"),
    ("public.roles", "credentials_and_auth_state"),
    ("public.permissions", "credentials_and_auth_state"),
    ("public.role_permissions", "credentials_and_auth_state"),
    ("public.user_roles", "credentials_and_auth_state"),
    ("public.user_permissions", "credentials_and_auth_state"),
    ("public.route_access_policies", "credentials_and_auth_state"),
    ("public.teams", "credentials_and_auth_state"),
    ("public.team_members", "credentials_and_auth_state"),
    ("public.team_roles", "credentials_and_auth_state"),
    ("public.user_guests", "credentials_and_auth_state"),
    ("public.refresh_tokens", "session_or_token_material"),
    ("public.refresh_token_history", "session_or_token_material"),
    ("public.user_sessions", "session_or_token_material"),
    ("public.passkeys", "session_or_token_material"),
    ("public.passkey_challenges", "session_or_token_material"),
    ("public.two_factor_challenges", "session_or_token_material"),
    ("public.consumed_oauth_tokens", "session_or_token_material"),
    ("public.guest_portal_sessions", "session_or_token_material"),
    (
        "public.payment_retry_capabilities",
        "session_or_token_material",
    ),
    ("public.ekyc_verifications", "sensitive_ekyc_pii"),
    ("public.ekyc_decision_history", "sensitive_ekyc_pii"),
    ("public.ekyc_access_events", "sensitive_ekyc_pii"),
    ("public.ekyc_sensitive_reveals", "sensitive_ekyc_pii"),
    ("public.ekyc_idempotency_keys", "sensitive_ekyc_pii"),
    ("public.ekyc_notes", "sensitive_ekyc_pii"),
    ("public.ekyc_reason_codes", "sensitive_ekyc_pii"),
    ("public.email_deliveries", "ephemeral_queue_state"),
    (
        "public.support_action_idempotency_keys",
        "ephemeral_queue_state",
    ),
    (
        "public.support_guest_request_idempotency_keys",
        "ephemeral_queue_state",
    ),
    ("public.grpc_idempotency_keys", "ephemeral_queue_state"),
    ("public.job_runs", "internal_system_table"),
    ("public.hotel_schema_revisions", "internal_system_table"),
    ("public.rate_limit_buckets", "internal_system_table"),
    ("app.invalid_data_quarantine", "internal_system_table"),
    ("public.audit_logs", "internal_system_table"),
    ("public.audit_logs_default", "internal_system_table"),
];

/// The protected tables in foreign-key-safe **insert** order, appended after
/// [`TABLE_INSERT_ORDER`] when the scope is [`ExportScope::System`]. Ordered
/// from the live FK graph: `roles`/`permissions`/`route_access_policies`/
/// `ekyc_reason_codes` and the standalone system tables have no protected
/// parent, `users` follows them, and everything else hangs off `users` or an
/// `ekyc_verifications` row.
///
/// `users` also sits on the `users` ↔ `guests` cycle that predates this
/// change; the importer already breaks it by deferring constraints, so the
/// static position here is not load-bearing for correctness.
///
/// `public.audit_logs_default` is deliberately absent: it is the DEFAULT
/// PARTITION of `public.audit_logs`, and `transfer_tables()` skips partition
/// children by design. Its rows travel with the partitioned parent, so the
/// audit history is carried in full without naming the child.
pub const PROTECTED_TABLE_ORDER: &[&str] = &[
    // authorization roots
    "roles",
    "permissions",
    "route_access_policies",
    "ekyc_reason_codes",
    // standalone system bookkeeping
    "job_runs",
    "hotel_schema_revisions",
    "rate_limit_buckets",
    "audit_logs",
    "invalid_data_quarantine",
    // identity, then everything keyed by it
    "users",
    "role_permissions",
    "user_roles",
    "user_permissions",
    "teams",
    "team_members",
    "team_roles",
    "user_guests",
    "refresh_tokens",
    "user_sessions",
    "passkeys",
    "passkey_challenges",
    "two_factor_challenges",
    "guest_portal_sessions",
    "payment_retry_capabilities",
    "ekyc_verifications",
    "ekyc_decision_history",
    "ekyc_access_events",
    "ekyc_sensitive_reveals",
    "ekyc_idempotency_keys",
    "ekyc_notes",
    "email_deliveries",
    "support_action_idempotency_keys",
    "support_guest_request_idempotency_keys",
    "grpc_idempotency_keys",
];

/// [`PROTECTED_TABLE_ORDER`] as schema-qualified keys. Kept separate because
/// the quarantine table lives in `app`, not `public` — the business set is
/// uniformly `public`, so the transferable check cannot assume a schema once
/// the protected set is in play.
pub fn protected_table_keys() -> Vec<String> {
    PROTECTED_TABLE_ORDER
        .iter()
        .map(|name| {
            if *name == "invalid_data_quarantine" {
                format!("app.{name}")
            } else {
                format!("public.{name}")
            }
        })
        .collect()
}

/// Protected tables the importer must never write, whatever a file declares.
///
/// `hotel_schema_revisions` is the patch catalog's lineage record:
/// `patches/_begin.sql` reads it to decide which patches a database still
/// needs. Restoring a row captured at a different patch level makes the
/// destination claim a schema it does not have, so the next patch run either
/// skips real work or aborts on the baseline-checksum guard — and desktop
/// treats a patch failure as fatal, so the app never starts. It rides the
/// document so an operator can read what the source was running, and is
/// dropped on the way in.
pub const NEVER_IMPORTED_TABLES: &[&str] = &["hotel_schema_revisions"];

/// Which table set a transfer may touch. Threaded through the import so the
/// protected set is unreachable unless the file actually carries it *and* the
/// caller cleared the super-admin and step-up gates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferTier {
    /// Business data only — the historical boundary, and the default.
    Business,
    /// Business data plus the protected credential, session, eKYC and system
    /// tables.
    System,
}

impl TransferTier {
    /// The tier a scope exports at.
    pub fn for_scope(scope: ExportScope) -> Self {
        if scope.includes_protected() {
            TransferTier::System
        } else {
            TransferTier::Business
        }
    }
}

/// Every reason code [`EXCLUDED_TABLES`] may use — keeps the manifest's
/// vocabulary fixed instead of drifting per entry. The manifest builder
/// validates each entry against this list so a typo fails the export instead
/// of shipping an undocumented reason.
const KNOWN_EXCLUSION_REASONS: &[&str] = &[
    "credentials_and_auth_state",
    "session_or_token_material",
    "sensitive_ekyc_pii",
    "ephemeral_queue_state",
    "internal_system_table",
];

/// Columns inside transferable tables that still carry live credential
/// material and must never leave the database. `bookings.pre_checkin_token`
/// is the guest portal's bearer token — the API model deliberately never
/// serializes it, so it cannot ride a backup either: a leaked file would hand
/// out working pre-check-in links (the token alone authenticates the portal
/// lookup). The export cursor projects [`export_columns`], so the values —
/// not just the names — stay out of the file. The same registry is enforced
/// on import in the repository (`NEVER_TRANSFERRED_COLUMNS`) so a crafted
/// file cannot write them either.
const EXCLUDED_EXPORT_COLUMNS: &[(&str, &str)] = super::repository::NEVER_TRANSFERRED_COLUMNS;

/// The columns of `table` the export emits — `ordered_columns` (schema
/// `ordinal_position` order, matching the emitted row key order) minus
/// [`EXCLUDED_EXPORT_COLUMNS`].
pub fn export_columns(table: &TransferTable) -> Vec<String> {
    table
        .ordered_columns
        .iter()
        .filter(|column| {
            !EXCLUDED_EXPORT_COLUMNS.contains(&(table.table.name.as_str(), column.as_str()))
        })
        .cloned()
        .collect()
}

const ALL_IMPORT_TABLES: &[&str] = TABLE_INSERT_ORDER;

/// True when a `schema.name` transfer-table key may cross the export/import
/// boundary. Only `public` business-data tables may move: `users`, `roles`,
/// `refresh_tokens`, session and audit tables carry credentials and grant
/// state, so exporting them would hand a `data_transfer:export_sensitive`
/// holder every password hash and TOTP seed, and importing them could plant a
/// forged `is_super_admin` account.
pub(crate) fn is_transferable_key(key: &str, tier: TransferTier) -> bool {
    let Ok(table) = QualifiedTable::parse(key) else {
        return false;
    };
    if table.schema == "public" && ALL_IMPORT_TABLES.contains(&table.name.as_str()) {
        return true;
    }
    tier == TransferTier::System && protected_table_keys().iter().any(|known| known == key)
}

/// Whether a qualified key names a table the importer refuses to write even
/// inside a `system` document. See [`NEVER_IMPORTED_TABLES`].
pub(crate) fn is_never_imported_key(key: &str) -> bool {
    QualifiedTable::parse(key)
        .map(|table| NEVER_IMPORTED_TABLES.contains(&table.name.as_str()))
        .unwrap_or(false)
}

/// Transferable tables whose rows carry a stable `uuid` identity next to the
/// local identity-column `id`. Two databases that both took writes hand out
/// the same `id` to different records, and a merge keeps the file's ids —
/// so a merge row whose `id` exists here with a different `uuid` is a
/// different record, and skipping or overwriting it would lose it or attach
/// its children (payments, ledgers) to the wrong booking/guest.
///
/// `teams` also has a `uuid` but is deliberately absent: `seed.sql` inserts
/// the same three teams on every install with random uuids, so every
/// cross-install merge would report them. `users`/`ekyc_verifications` are
/// protected tables and never merged through this path's business tier.
pub const IDENTITY_CHECKED_TABLES: &[&str] = &[
    "booking_groups",
    "bookings",
    "guests",
    "invoices",
    "payments",
];

pub(crate) fn is_identity_checked(table: &QualifiedTable) -> bool {
    table.schema == "public" && IDENTITY_CHECKED_TABLES.contains(&table.name.as_str())
}

/// The highest patch-catalog revision this database records — stamped on
/// every export as `source.schemaRevision` and compared at import preview.
pub(crate) async fn current_schema_revision(
    pool: &DbPool,
) -> Result<Option<BackupSchemaRevision>, ApiError> {
    let recorded = crate::core::schema_catalog::recorded_revisions(pool)
        .await
        .map_err(ApiError::from)?;
    Ok(recorded
        .into_iter()
        .map(|revision| BackupSchemaRevision {
            generation: revision.generation,
            version: revision.version,
        })
        .max())
}

/// User-FK columns that record *who caused* a row rather than *what the row
/// belongs to*. On import, a missing user in one of these remaps to the
/// importing admin instead of nulling or dropping the row — the attribution
/// survives the fact that the original account cannot.
pub(crate) const AUDIT_USER_FK_COLUMNS: &[&str] = &[
    "created_by",
    "updated_by",
    "cancelled_by",
    "posted_by",
    "modified_by",
    "run_by",
    "changed_by",
    "processed_by",
    "cashier_id",
    "void_by",
    "delivered_by",
    "inspected_by",
    "assigned_to",
    "reported_by",
    "linked_by",
    "verified_by",
    "response_by",
    // The newer tables use the `*_user_id` audit spelling or their own verb —
    // same "who caused it" semantics, same remap.
    "actor_user_id",
    "author_user_id",
    "assigned_to_user_id",
    "requested_by",
    "added_by",
    "granted_by",
    "reviewed_by",
    "issued_by",
    "revoked_by",
    "applied_by",
    "reversed_by",
];

pub async fn preview_export_counts(
    pool: &DbPool,
    scope: ExportScope,
) -> Result<ExportPreview, ApiError> {
    let tables = transferable_export_tables(pool, scope).await?;
    let manifest = build_backup_manifest(&tables, scope)?;

    let mut counts = HashMap::new();
    let mut total_records = 0_i64;
    let mut previews = Vec::new();

    for table in &tables {
        let count = DataTransferRepository::count_transfer_table(pool, table).await?;
        let name = table.table.key();
        counts.insert(name.clone(), count);
        total_records += count;
        let mut dependencies: Vec<String> = table.dependencies.iter().cloned().collect();
        dependencies.sort();
        previews.push(TransferTablePreview {
            name,
            count,
            dependencies,
        });
    }

    Ok(ExportPreview {
        generated_at: chrono::Utc::now().to_rfc3339(),
        counts,
        total_records,
        tables: previews,
        entities: manifest.entities,
        exclusions: manifest.exclusions,
    })
}

/// Rows pulled per `FETCH FORWARD` while streaming a full export. Bounds the
/// export's memory to a few hundred wide rows at a time; each batch is written
/// to the body before the next fetch.
const EXPORT_CURSOR_BATCH: i64 = 500;

/// The transferable tables in the order the backup document emits them —
/// alphabetical by schema-qualified key, matching the previous `BTreeMap`
/// serialization order. `ExportScope::Standard` drops every
/// [`SENSITIVE_TABLES`] entry; `full` and `backup` emit the complete set.
async fn transferable_export_tables(
    pool: &DbPool,
    scope: ExportScope,
) -> Result<Vec<TransferTable>, ApiError> {
    let mut tables: Vec<TransferTable> = DataTransferRepository::transfer_tables(pool)
        .await?
        .into_iter()
        .filter(|table| is_transferable_key(&table.table.key(), TransferTier::for_scope(scope)))
        .filter(|table| scope.includes_sensitive() || !table_is_sensitive(&table.table.name))
        .collect();
    tables.sort_by_key(|table| table.table.key());
    Ok(tables)
}

/// The lowercased `config::Environment` for `source.environment`, falling
/// back to `"development"` when config was never initialized (unit tests and
/// bare export calls must not panic on `config::get()`).
pub(crate) fn backup_environment() -> String {
    crate::core::config::try_get()
        .map_or("development", |config| environment_name(config.environment))
        .to_string()
}

fn environment_name(environment: Environment) -> &'static str {
    match environment {
        Environment::Development => "development",
        Environment::Staging => "staging",
        Environment::Production => "production",
    }
}

/// The `manifest` block of an export: one entity descriptor per emitted
/// table (name, primary key, exported columns — no row counts; those land in
/// `integrity`) plus every [`EXCLUDED_TABLES`] entry so nothing is silently
/// omitted. `tables` must be the export's sorted list so the manifest order
/// matches the `tables` payload order.
///
/// Standard exports additionally record `omitted` — the sensitive entity
/// names left out (names only, never rows). `backup` exports also record
/// `relationships`, but that needs the schema so the header builder fills it
/// in — this function stays synchronous for tests.
fn build_backup_manifest(
    tables: &[TransferTable],
    scope: ExportScope,
) -> Result<BackupManifest, ApiError> {
    let entities = tables
        .iter()
        .map(|table| BackupEntityDescriptor {
            name: table.table.key(),
            primary_key: table.primary_key_columns.clone(),
            columns: export_columns(table),
        })
        .collect();

    // A `system` document carries the protected set, so its manifest must not
    // claim otherwise — the exclusions list is what an operator reads to know
    // what a restore will and will not rebuild. The reason-code validation
    // still runs at every scope so a typo fails the export rather than
    // shipping an undocumented reason.
    let emitted_keys: HashSet<String> = tables.iter().map(|table| table.table.key()).collect();
    let mut exclusions = Vec::with_capacity(EXCLUDED_TABLES.len());
    for (name, reason) in EXCLUDED_TABLES {
        if !KNOWN_EXCLUSION_REASONS.contains(reason) {
            return Err(ApiError::Internal(format!(
                "excluded table '{name}' uses unknown reason '{reason}'"
            )));
        }
        if emitted_keys.contains(*name) {
            continue;
        }
        exclusions.push(BackupExclusion {
            name: (*name).to_string(),
            reason: (*reason).to_string(),
        });
    }

    let omitted = if scope.includes_sensitive() {
        None
    } else {
        // Name-only record of the sensitive entities a standard export skips —
        // catalog names, so the file explains its own coverage without
        // leaking row data.
        let emitted: HashSet<&str> = tables
            .iter()
            .map(|table| table.table.name.as_str())
            .collect();
        Some(
            SENSITIVE_TABLES
                .iter()
                .filter(|name| !emitted.contains(**name))
                .map(|name| format!("public.{name}"))
                .collect(),
        )
    };

    Ok(BackupManifest {
        entities,
        exclusions,
        omitted,
        relationships: None,
    })
}

/// Column-level FK edges between emitted entities — `backup` scope only.
/// References to excluded parents (users, ekyc_*) are an import-time concern,
/// not something a backup file should map.
async fn backup_relationships(
    pool: &DbPool,
    tables: &[TransferTable],
) -> Result<Vec<BackupRelationship>, ApiError> {
    let children: Vec<QualifiedTable> = tables.iter().map(|table| table.table.clone()).collect();
    let emitted_keys: HashSet<String> = tables.iter().map(|table| table.table.key()).collect();
    let edges = DataTransferRepository::foreign_key_refs(pool, &children).await?;
    Ok(edges
        .into_iter()
        .filter(|edge| emitted_keys.contains(&edge.parent.key()))
        .map(|edge| BackupRelationship {
            table: edge.child.key(),
            column: edge.column,
            references_table: edge.parent.key(),
            references_column: edge.parent_column,
        })
        .collect())
}

/// Everything a backup document emits before the streamed `tables` payload.
/// `export_id` identifies this exact file — it also lands on the audit row so
/// a download can be tied to its event. `export_type` and
/// `includes_sensitive_data` and `includes_protected` describe the tier: the
/// second is true only for [`ExportScope::System`], the one scope whose
/// document carries credential, session and eKYC material.
struct ExportHeader {
    export_id: Uuid,
    exported_at: String,
    export_type: &'static str,
    includes_sensitive_data: bool,
    includes_protected: bool,
    source: BackupSource,
    manifest: BackupManifest,
}

fn build_export_header_inner(
    tables: &[TransferTable],
    scope: ExportScope,
) -> Result<ExportHeader, ApiError> {
    Ok(ExportHeader {
        export_id: Uuid::new_v4(),
        exported_at: chrono::Utc::now().to_rfc3339(),
        export_type: scope.label(),
        includes_sensitive_data: scope.includes_sensitive(),
        includes_protected: scope.includes_protected(),
        source: BackupSource {
            environment: backup_environment(),
            database_provider: "postgresql".to_string(),
            schema_revision: None,
        },
        manifest: build_backup_manifest(tables, scope)?,
    })
}

async fn build_export_header(
    pool: &DbPool,
    tables: &[TransferTable],
    scope: ExportScope,
) -> Result<ExportHeader, ApiError> {
    let mut header = build_export_header_inner(tables, scope)?;
    header.source.schema_revision = current_schema_revision(pool).await?;
    if scope == ExportScope::Backup {
        header.manifest.relationships = Some(backup_relationships(pool, tables).await?);
    }
    Ok(header)
}

/// `{"format":"hotel-backup",…,"tables":{` — the document through the opening
/// brace of the streamed tables object, in the spec's exact key order.
fn export_doc_prefix(header: &ExportHeader) -> Result<String, ApiError> {
    // Each interpolated piece goes through serde_json so strings stay escaped
    // and struct field order (source, manifest) follows the model definitions.
    let export_id = serde_json::to_string(&header.export_id)
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    let exported_at = serde_json::to_string(&header.exported_at)
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    let application_version = serde_json::to_string(env!("CARGO_PKG_VERSION"))
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    let source = serde_json::to_string(&header.source)
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    let manifest = serde_json::to_string(&header.manifest)
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    // `kind` and `includesSecrets` follow the scope: a `system` document is
    // the one shape that really does carry credential material, and it has to
    // say so — the import path reads both to decide what it is looking at.
    let (kind, includes_secrets) = if header.includes_protected {
        ("full-system", true)
    } else {
        ("business-data", false)
    };
    Ok(format!(
        "{{\"format\":\"hotel-backup\",\"version\":1,\"kind\":\"{kind}\",\"exportType\":{},\"includesSensitiveData\":{},\"includesSecrets\":{includes_secrets},\"exportId\":{export_id},\"exportedAt\":{exported_at},\"applicationVersion\":{application_version},\"source\":{source},\"manifest\":{manifest},\"tables\":{{",
        serde_json::to_string(header.export_type)
            .map_err(|error| ApiError::Internal(error.to_string()))?,
        header.includes_sensitive_data,
    ))
}

/// `},"integrity":{…}}` — closes the tables object, writes the trailer, and
/// closes the document.
fn export_doc_suffix(integrity: &BackupIntegrity) -> Result<String, ApiError> {
    let integrity =
        serde_json::to_string(integrity).map_err(|error| ApiError::Internal(error.to_string()))?;
    Ok(format!("}},\"integrity\":{integrity}}}"))
}

/// The shared export generator: emits the `hotel-backup` document as a
/// bounded byte stream — header and manifest first, then each table's rows
/// through a SQL cursor, then the `integrity` trailer with the counts
/// actually written.
///
/// One read transaction holds every cursor, so the export is a single
/// consistent snapshot. `audit_user_id` is `Some` only on the HTTP path: the
/// audit row is written once the body was fully produced — the largest
/// exfiltration channel in the product gets a record, the counts describe
/// what actually left, and a client disconnect drops the transaction and
/// skips the audit.
fn stream_export(
    pool: DbPool,
    tables: Vec<TransferTable>,
    scope: ExportScope,
    audit_user_id: Option<i64>,
) -> futures_core::stream::BoxStream<'static, Result<Bytes, ApiError>> {
    Box::pin(async_stream::try_stream! {
        let header = build_export_header(&pool, &tables, scope).await?;
        if let Some(user_id) = audit_user_id {
            crate::repositories::audit::AuditRepository::insert_event(
                &pool,
                crate::models::AuditEvent {
                    user_id: Some(user_id),
                    action: "data_export_started",
                    resource_type: "data_transfer",
                    details: Some(serde_json::json!({
                        "export_id": header.export_id.to_string(),
                        "export_type": header.export_type,
                        "includes_sensitive_data": header.includes_sensitive_data,
                        "table_count": tables.len(),
                    })),
                    ..Default::default()
                },
                chrono::Utc::now(),
            )
            .await
            .map_err(|e| {
                ApiError::Database(format!("Failed to record export start audit: {e}"))
            })?;
        }
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        sqlx::query("SET LOCAL statement_timeout = '120s'")
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        yield Bytes::from(export_doc_prefix(&header)?);

        let mut entity_rows: BTreeMap<String, u64> = BTreeMap::new();
        let mut record_count: u64 = 0;
        for (index, table) in tables.iter().enumerate() {
            if index > 0 {
                yield Bytes::from_static(b",");
            }
            let key = serde_json::to_string(&table.table.key())
                .map_err(|error| ApiError::Internal(error.to_string()))?;
            yield Bytes::from(format!("{key}:["));
            let columns = export_columns(table);

            DataTransferRepository::declare_export_cursor(&mut tx, table, &columns).await?;
            let mut table_rows: u64 = 0;
            let mut first_row = true;
            loop {
                let rows =
                    DataTransferRepository::fetch_export_cursor(&mut tx, EXPORT_CURSOR_BATCH)
                        .await?;
                if rows.is_empty() {
                    break;
                }
                table_rows += rows.len() as u64;
                let mut batch = Vec::new();
                for row in rows {
                    if !first_row {
                        batch.push(b',');
                    }
                    first_row = false;
                    batch.extend_from_slice(row.as_bytes());
                }
                yield Bytes::from(batch);
            }
            DataTransferRepository::close_export_cursor(&mut tx).await?;
            record_count += table_rows;
            entity_rows.insert(table.table.key(), table_rows);
            yield Bytes::from_static(b"]");
        }

        tx.commit().await.map_err(ApiError::from)?;
        let integrity = BackupIntegrity {
            entities: entity_rows.len() as u64,
            rows: record_count,
            entity_rows,
            completed_at: chrono::Utc::now().to_rfc3339(),
        };
        yield Bytes::from(export_doc_suffix(&integrity)?);

        if let Some(user_id) = audit_user_id {
            let _ = crate::services::audit::AuditLog::log_event(
                &pool,
                crate::models::AuditEvent {
                    user_id: Some(user_id),
                    action: "data_export",
                    resource_type: "data_transfer",
                    details: Some(serde_json::json!({
                        "export_id": header.export_id.to_string(),
                        "export_type": header.export_type,
                        "includes_sensitive_data": header.includes_sensitive_data,
                        "table_count": tables.len(),
                        "record_count": record_count,
                    })),
                    ..Default::default()
                },
            )
            .await;
        }
    })
}

/// Wrap a plaintext export stream in the encrypted envelope, preserving the
/// streaming property: each 1 MiB of document is sealed and released as it is
/// produced, so neither side ever holds the whole file.
///
/// Key derivation is deliberately the one blocking step — PBKDF2 at 600k
/// iterations costs about half a second, which must not run on a runtime
/// worker. Sealing each frame afterwards is AES-NI work measured in
/// microseconds and stays inline.
fn encrypt_stream(
    inner: futures_core::stream::BoxStream<'static, Result<Bytes, ApiError>>,
    passphrase: String,
) -> futures_core::stream::BoxStream<'static, Result<Bytes, ApiError>> {
    Box::pin(async_stream::try_stream! {
        let mut encryptor = tokio::task::spawn_blocking(move || {
            super::crypto::BackupEncryptor::new(&passphrase)
        })
        .await
        .map_err(|error| ApiError::Internal(format!("backup key derivation failed: {error}")))??;

        for await chunk in inner {
            let chunk = chunk?;
            let sealed = encryptor.push(&chunk)?;
            if !sealed.is_empty() {
                yield Bytes::from(sealed);
            }
        }

        // Always emitted: the closing frame carries the `final` marker that
        // makes a truncated download detectable.
        yield Bytes::from(encryptor.finish()?);
    })
}

/// Build the full-database export as a streamed response body.
///
/// The pre-cursor export loaded every transferable table into memory and
/// serialized it in one shot — behind Cloudflare the request produced no
/// bytes for the duration of the dump, so large exports surfaced as "the
/// origin returned an invalid or incomplete response", and peak RSS scaled
/// with database size. [`stream_export`] emits the `hotel-backup`
/// document: the header and manifest go out immediately, then each table's
/// rows are pulled through a SQL cursor and written in bounded batches, and
/// the `integrity` trailer closes the document so a truncated download is
/// detectable.
pub async fn export_booking_data_body(
    pool: &DbPool,
    user_id: i64,
    scope: ExportScope,
    passphrase: Option<String>,
) -> Result<Body, ApiError> {
    // Checked before a single row is read: a `system` document without a
    // passphrase must never begin streaming, or a client disconnect could
    // still have spilled protected rows over the wire.
    let passphrase = match (scope.requires_encryption(), passphrase) {
        (true, None) => {
            return Err(ApiError::BadRequest(
                "a system backup carries credentials and eKYC evidence and must be encrypted — supply a passphrase in the X-Backup-Passphrase header".to_string(),
            ));
        }
        (_, Some(passphrase)) => {
            super::crypto::validate_passphrase(&passphrase)?;
            Some(passphrase)
        }
        (false, None) => None,
    };

    let tables = transferable_export_tables(pool, scope).await?;
    let stream = stream_export(pool.clone(), tables, scope, Some(user_id));
    Ok(Body::from_stream(match passphrase {
        Some(passphrase) => encrypt_stream(stream, passphrase),
        None => stream,
    }))
}

/// Collect a full export into one in-memory document.
///
/// Test-only counterpart to [`export_booking_data_body`]: it buffers the
/// output of the same [`stream_export`] generator, so the streamed and
/// materialized shapes can never drift — the equivalence test scrubs the
/// per-run fields (`exportId`, `exportedAt`, `completedAt`) and compares the
/// rest byte for byte. Never wire this to a handler: buffering is exactly
/// what the streamed path exists to avoid.
#[allow(dead_code)] // used by tests/data_transfer_export.rs
pub async fn export_booking_data(pool: &DbPool, scope: ExportScope) -> Result<String, ApiError> {
    let tables = transferable_export_tables(pool, scope).await?;
    let body = Body::from_stream(stream_export(pool.clone(), tables, scope, None));
    let bytes = axum::body::to_bytes(body, usize::MAX)
        .await
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    String::from_utf8(bytes.to_vec()).map_err(|error| ApiError::Internal(error.to_string()))
}

pub(crate) fn expand_full_overwrite_tables(
    selected: &mut HashSet<String>,
    dependencies: &HashMap<String, HashSet<String>>,
    tier: TransferTier,
) {
    let mut changed = true;
    while changed {
        changed = false;
        for (child, parents) in dependencies {
            if parents.iter().any(|parent| selected.contains(parent))
                && is_transferable_key(child, tier)
                && selected.insert(child.clone())
            {
                changed = true;
            }
        }
    }
}

pub(crate) fn import_error_detail(error: &ApiError) -> String {
    match error {
        ApiError::BadRequest(message) | ApiError::Conflict(message) => message.clone(),
        ApiError::Database(message) => {
            log::error!("Data transfer import database error: {message}");
            "a database error occurred while applying the backup".to_string()
        }
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ALL_IMPORT_TABLES, EXCLUDED_TABLES, Environment, KNOWN_EXCLUSION_REASONS,
        PROTECTED_TABLE_ORDER, QualifiedTable, SENSITIVE_TABLES, TABLE_INSERT_ORDER, TransferTable,
        TransferTier, backup_environment, build_backup_manifest, build_export_header_inner,
        environment_name, export_columns, export_doc_prefix, export_doc_suffix,
        is_never_imported_key, is_transferable_key, protected_table_keys, table_is_sensitive,
    };
    use crate::models::{BackupIntegrity, ExportScope};
    use std::collections::{BTreeMap, HashSet};

    #[test]
    fn table_insert_order_is_unique_and_covers_known_tables() {
        let unique: HashSet<_> = TABLE_INSERT_ORDER.iter().collect();
        assert_eq!(
            unique.len(),
            TABLE_INSERT_ORDER.len(),
            "TABLE_INSERT_ORDER must not contain duplicates"
        );
        // The business-data set the API exports/imports — 107 tables outside the
        // RBAC/credential/identity protected set (see `PROTECTED_TABLE_ORDER`).
        assert_eq!(TABLE_INSERT_ORDER.len(), 107);
        // Introspection list and the canonical order must stay in lock-step.
        assert_eq!(ALL_IMPORT_TABLES, TABLE_INSERT_ORDER);
    }

    #[test]
    fn ddl_capability_allowlist_matches_transfer_tables() {
        let postgres_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("database/postgres");
        let patches_dir = postgres_dir.join("patches");
        let manifest = std::fs::read_to_string(patches_dir.join("manifest.tsv"))
            .expect("patch manifest must be readable");
        let sql = manifest
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
            .filter_map(|line| line.split('\t').nth(4))
            .filter_map(|file| std::fs::read_to_string(patches_dir.join(file)).ok())
            .rfind(|src| src.contains("CREATE OR REPLACE FUNCTION public.transfer_import_ddl"))
            .or_else(|| {
                std::fs::read_to_string(postgres_dir.join("migrations/0001_v1_baseline.sql")).ok()
            })
            .expect("baseline or patch must define transfer_import_ddl");
        let fn_body = sql
            .rsplit_once("CREATE OR REPLACE FUNCTION public.transfer_import_ddl")
            .expect("baseline or patch must contain CREATE OR REPLACE FUNCTION public.transfer_import_ddl")
            .1;
        let allowlist = fn_body
            .split_once("p_schema || '.' || p_table = ANY(ARRAY[")
            .expect("DDL capability table allowlist must be present")
            .1
            .split_once("])) THEN")
            .expect("DDL capability table allowlist must be closed")
            .0
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with('\''))
            .map(|line| line.trim_end_matches(',').trim_matches('\'').to_owned())
            .collect::<HashSet<_>>();

        let mut expected = TABLE_INSERT_ORDER
            .iter()
            .map(|name| format!("public.{name}"))
            .collect::<HashSet<_>>();
        expected.extend(PROTECTED_TABLE_ORDER.iter().filter_map(|name| match *name {
            "hotel_schema_revisions" => None,
            "invalid_data_quarantine" => Some(format!("app.{name}")),
            _ => Some(format!("public.{name}")),
        }));

        assert_eq!(allowlist, expected, "SQL capability allowlist drifted");
    }

    #[test]
    fn excluded_tables_are_qualified_unique_and_reasoned() {
        let mut names = HashSet::new();
        for (name, reason) in EXCLUDED_TABLES {
            assert!(
                name.split_once('.').is_some(),
                "excluded table '{name}' must be schema-qualified"
            );
            assert!(!reason.is_empty(), "excluded table '{name}' needs a reason");
            assert!(
                KNOWN_EXCLUSION_REASONS.contains(reason),
                "excluded table '{name}' uses unknown reason '{reason}'"
            );
            assert!(names.insert(*name), "duplicate exclusion '{name}'");
            let qualified = QualifiedTable::parse(name)
                .unwrap_or_else(|_| panic!("excluded table '{name}' must parse"));
            assert!(
                !ALL_IMPORT_TABLES.contains(&qualified.name.as_str()),
                "'{name}' is both transferable and excluded"
            );
        }
        // The 37 tables outside the business-data set.
        assert_eq!(EXCLUDED_TABLES.len(), 37);
    }

    #[test]
    fn protected_order_is_unique_and_disjoint_from_the_business_set() {
        let unique: HashSet<_> = PROTECTED_TABLE_ORDER.iter().collect();
        assert_eq!(
            unique.len(),
            PROTECTED_TABLE_ORDER.len(),
            "PROTECTED_TABLE_ORDER must not contain duplicates"
        );
        for name in PROTECTED_TABLE_ORDER {
            assert!(
                !TABLE_INSERT_ORDER.contains(name),
                "'{name}' is in both the business and protected sets"
            );
        }
    }

    /// The whole point of the `system` scope: every table the business scopes
    /// exclude has to be carried, or a "full system backup" silently is not
    /// one. `audit_logs_default` is the single deliberate absence — it is the
    /// DEFAULT PARTITION of `audit_logs`, invisible to `transfer_tables()`,
    /// and its rows travel with the partitioned parent.
    #[test]
    fn the_system_tier_carries_every_excluded_table() {
        let carried: HashSet<String> = protected_table_keys().into_iter().collect();
        let mut uncarried: Vec<&str> = EXCLUDED_TABLES
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| !carried.contains(*name))
            .collect();
        uncarried.sort_unstable();
        assert_eq!(
            uncarried,
            vec![
                "public.audit_logs_default",
                "public.consumed_oauth_tokens",
                "public.refresh_token_history",
            ],
            "the system scope must carry every excluded table except ephemeral replay-detection tables and the audit partition child"
        );
        assert_eq!(carried.len(), EXCLUDED_TABLES.len() - 3);
    }

    #[test]
    fn protected_keys_are_transferable_only_at_the_system_tier() {
        for key in protected_table_keys() {
            assert!(
                !is_transferable_key(&key, TransferTier::Business),
                "'{key}' must stay out of a business-tier transfer"
            );
            assert!(
                is_transferable_key(&key, TransferTier::System),
                "'{key}' must be transferable at the system tier"
            );
        }
        // The business set stays transferable at both tiers.
        assert!(is_transferable_key(
            "public.bookings",
            TransferTier::Business
        ));
        assert!(is_transferable_key("public.bookings", TransferTier::System));
    }

    /// The quarantine table is the one protected entry outside `public`, so a
    /// schema-blind check would drop it from a system backup.
    #[test]
    fn the_system_tier_reaches_outside_the_public_schema() {
        assert!(
            protected_table_keys().contains(&"app.invalid_data_quarantine".to_string()),
            "the quarantine table must be carried under its real schema"
        );
        assert!(is_transferable_key(
            "app.invalid_data_quarantine",
            TransferTier::System
        ));
        assert!(!is_transferable_key(
            "app.invalid_data_quarantine",
            TransferTier::Business
        ));
    }

    /// Restoring the source database's patch lineage would make this database
    /// misreport its own schema, and the next patch run would abort — on
    /// desktop that is a fatal startup failure. It ships in the document and
    /// is refused on the way in, at every tier.
    #[test]
    fn the_schema_lineage_table_is_never_importable() {
        assert!(is_never_imported_key("public.hotel_schema_revisions"));
        assert!(!is_never_imported_key("public.users"));
        assert!(
            protected_table_keys().contains(&"public.hotel_schema_revisions".to_string()),
            "it still travels in the file, for forensics"
        );
    }

    #[test]
    fn only_the_system_scope_is_protected_and_must_be_encrypted() {
        for scope in [
            ExportScope::Standard,
            ExportScope::Full,
            ExportScope::Backup,
        ] {
            assert!(
                !scope.includes_protected(),
                "{scope:?} must not be protected"
            );
            assert!(!scope.requires_encryption());
            assert_eq!(TransferTier::for_scope(scope), TransferTier::Business);
        }
        assert!(ExportScope::System.includes_protected());
        assert!(ExportScope::System.includes_sensitive());
        assert!(ExportScope::System.requires_encryption());
        assert_eq!(
            TransferTier::for_scope(ExportScope::System),
            TransferTier::System
        );
        assert_eq!(ExportScope::System.label(), "system");
    }

    #[test]
    fn promotion_tables_follow_foreign_key_safe_insert_order() {
        let position = |table: &str| {
            TABLE_INSERT_ORDER
                .iter()
                .position(|candidate| *candidate == table)
                .unwrap_or_else(|| panic!("{table} should be transferable"))
        };

        for (parent, child) in [
            ("promotions", "vouchers"),
            ("promotions", "promotion_room_types"),
            ("room_types", "promotion_room_types"),
            ("bookings", "voucher_redemptions"),
            ("vouchers", "voucher_redemptions"),
            ("voucher_redemptions", "voucher_redemption_allocations"),
        ] {
            assert!(
                position(parent) < position(child),
                "{parent} must be inserted before {child}"
            );
        }
    }

    fn transfer_table(name: &str, columns: &[&str], primary_key: &[&str]) -> TransferTable {
        let ordered_columns: Vec<String> =
            columns.iter().map(|column| (*column).to_string()).collect();
        TransferTable {
            table: QualifiedTable {
                schema: "public".to_string(),
                name: name.to_string(),
            },
            is_partitioned: false,
            columns: ordered_columns.iter().cloned().collect(),
            ordered_columns,
            generated_columns: HashSet::new(),
            primary_key_columns: primary_key
                .iter()
                .map(|column| (*column).to_string())
                .collect(),
            dependencies: HashSet::new(),
        }
    }

    #[test]
    fn sensitive_tables_partition_the_transferable_set() {
        // Every sensitive name must be a real transferable table — a stale
        // entry here means a new table got classified without being added to
        // the catalog, or the catalog shrank under the registry.
        for name in SENSITIVE_TABLES {
            assert!(
                TABLE_INSERT_ORDER.contains(name),
                "'{name}' is marked sensitive but is not in TABLE_INSERT_ORDER"
            );
        }
        // And nothing excluded can also be sensitive — excluded tables never
        // reach either side of the tiered export.
        for (excluded, _) in EXCLUDED_TABLES {
            assert!(
                !table_is_sensitive(excluded),
                "'{excluded}' is both excluded and sensitive"
            );
        }
        // Standard scope emits exactly the non-sensitive remainder.
        let standard_count = TABLE_INSERT_ORDER
            .iter()
            .filter(|name| !table_is_sensitive(name))
            .count();
        assert_eq!(
            standard_count + SENSITIVE_TABLES.len(),
            TABLE_INSERT_ORDER.len(),
            "sensitive + standard must partition the transferable set"
        );
    }

    #[test]
    fn manifest_builder_lists_every_exclusion_with_its_reason() {
        let manifest =
            build_backup_manifest(&[], ExportScope::Full).expect("manifest should build");

        assert!(manifest.entities.is_empty());
        assert_eq!(manifest.exclusions.len(), EXCLUDED_TABLES.len());
        for (exclusion, (name, reason)) in manifest.exclusions.iter().zip(EXCLUDED_TABLES) {
            assert_eq!(exclusion.name, *name);
            assert_eq!(exclusion.reason, *reason);
        }
    }

    #[test]
    fn manifest_entities_report_exported_columns_without_credentials() {
        let table = transfer_table(
            "bookings",
            &[
                "id",
                "pre_checkin_token",
                "pre_checkin_token_expires_at",
                "status",
            ],
            &["id"],
        );

        let manifest =
            build_backup_manifest(&[table], ExportScope::Full).expect("manifest should build");
        let entity = &manifest.entities[0];

        assert_eq!(entity.name, "public.bookings");
        assert_eq!(entity.primary_key, vec!["id".to_string()]);
        // The guest-portal bearer token stays out of the manifest and (via the
        // same `export_columns` projection) out of the emitted rows.
        assert_eq!(entity.columns, vec!["id".to_string(), "status".to_string()]);
    }

    #[test]
    fn export_columns_preserve_schema_order() {
        let table = transfer_table("rooms", &["room_number", "id", "status"], &["id"]);

        // Ordinal order is kept — the manifest describes the emitted row shape.
        assert_eq!(
            export_columns(&table),
            vec![
                "room_number".to_string(),
                "id".to_string(),
                "status".to_string()
            ]
        );
    }

    #[test]
    fn export_header_emits_spec_key_order() {
        let header = build_export_header_inner(
            &[transfer_table("amenities", &["id", "name"], &["id"])],
            ExportScope::Full,
        )
        .expect("header should build");
        let prefix = export_doc_prefix(&header).expect("prefix should render");

        assert!(
            prefix.starts_with(
                "{\"format\":\"hotel-backup\",\"version\":1,\"kind\":\"business-data\",\"exportType\":\"full\",\"includesSensitiveData\":true,\"includesSecrets\":false,\"exportId\":\""
            ),
            "prefix must open with the v1 header: {prefix}"
        );
        let mut cursor = 0;
        for key in [
            "\"exportId\"",
            "\"exportedAt\"",
            "\"applicationVersion\"",
            "\"source\"",
            "\"manifest\"",
            "\"tables\":{",
        ] {
            let position = prefix[cursor..]
                .find(key)
                .map(|found| found + cursor)
                .unwrap_or_else(|| panic!("'{key}' missing after offset {cursor}: {prefix}"));
            cursor = position + key.len();
        }
        assert!(prefix.ends_with("\"tables\":{"));
        assert!(prefix.contains(&format!("\"exportId\":\"{}\"", header.export_id)));
        assert!(prefix.contains("\"databaseProvider\":\"postgresql\""));
    }

    #[test]
    fn backup_environment_is_a_lowercase_known_name() {
        for (environment, name) in [
            (Environment::Development, "development"),
            (Environment::Staging, "staging"),
            (Environment::Production, "production"),
        ] {
            assert_eq!(environment_name(environment), name);
        }
        // Whether or not a sibling test initialized the global config, the
        // field must come back as a known lowercase name — never a
        // `config::get()` panic.
        assert!(["development", "staging", "production"].contains(&backup_environment().as_str()));
    }

    #[test]
    fn empty_export_document_is_valid_v1_json() {
        let header =
            build_export_header_inner(&[], ExportScope::Full).expect("header should build");
        let prefix = export_doc_prefix(&header).expect("prefix should render");
        let suffix = export_doc_suffix(&BackupIntegrity {
            entities: 0,
            rows: 0,
            entity_rows: BTreeMap::new(),
            completed_at: chrono::Utc::now().to_rfc3339(),
        })
        .expect("suffix should render");

        let parsed: crate::models::BackupFile = serde_json::from_str(&format!("{prefix}{suffix}"))
            .expect("an empty export must parse as a v1 document");
        assert_eq!(parsed.format, "hotel-backup");
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.kind, "business-data");
        assert_eq!(parsed.export_id, header.export_id);
        assert_eq!(parsed.application_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(parsed.source.database_provider, "postgresql");
        assert_eq!(parsed.manifest.exclusions.len(), EXCLUDED_TABLES.len());
        assert!(parsed.tables.is_empty());
        assert_eq!(parsed.integrity.rows, 0);
    }
}
