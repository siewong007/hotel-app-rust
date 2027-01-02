//! Regression tests for the persisted status vocabulary.

#![allow(clippy::unwrap_used)]

const POSTGRES_SCHEMA: &str = include_str!("../database/postgres/migrations/0001_v1_baseline.sql");
const POSTGRES_SEED: &str = include_str!("../database/postgres/seed.sql");

#[tokio::test]
async fn payment_idempotency_schema() {
    postgres_smoke::assert_payment_idempotency_schema().await;
}

fn status_check_blocks(sql: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    let mut paren_depth = 0i32;

    for line in sql.lines() {
        let trimmed = line.trim();
        if current.is_none() && trimmed.contains("CHECK") && trimmed.contains("status") {
            paren_depth = trimmed.matches('(').count() as i32 - trimmed.matches(')').count() as i32;
            current = Some(format!("{trimmed}\n"));
            if paren_depth <= 0 {
                blocks.push(current.take().unwrap());
            }
            continue;
        }

        if let Some(block) = current.as_mut() {
            paren_depth += trimmed.matches('(').count() as i32;
            paren_depth -= trimmed.matches(')').count() as i32;
            block.push_str(trimmed);
            block.push('\n');
            if paren_depth <= 0 {
                blocks.push(current.take().unwrap());
            }
        }
    }

    blocks
}

fn is_non_reservation_lifecycle_status(block: &str) -> bool {
    // Campaigns, promotions, and operational sub-domain workflows (waitlist,
    // allotments, guest service requests, wakeup calls, events, utility bills)
    // expose deliberate `cancelled` terminal states. Their `cancelled` states
    // are not the legacy reservation/payment values this guard removes.
    block.contains("email_campaigns_status_check")
        || block.contains("email_deliveries_status_check")
        || block.contains("promotions_status_check")
        || block.contains("booking_waitlist_status_check")
        || block.contains("guest_service_requests_status_check")
        || block.contains("room_allotments_status_check")
        || block.contains("wakeup_calls_status_check")
        || block.contains("hotel_events_status_check")
        || block.contains("event_tasks_status_check")
        || block.contains("utility_bills_status_check")
}

#[test]
fn active_postgres_status_constraints_do_not_accept_cancelled() {
    let blocks = status_check_blocks(POSTGRES_SCHEMA);
    assert!(
        !blocks.is_empty(),
        "schema guard should find status check constraints"
    );

    for block in blocks {
        assert!(
            is_non_reservation_lifecycle_status(&block)
                || (!block.contains("cancelled") && !block.contains("comp_cancelled")),
            "active status constraint still accepts legacy cancelled status:\n{block}"
        );
    }
}

#[test]
fn postgres_schema_requires_pg19_and_uses_native_uuidv7() {
    assert!(
        POSTGRES_SCHEMA.contains("server_version_num < 190000"),
        "schema must reject PostgreSQL versions older than 19"
    );
    assert!(
        POSTGRES_SCHEMA.contains("AS $$SELECT pg_catalog.uuidv7()$$;"),
        "gen_uuidv7() must delegate to PostgreSQL 19's native UUIDv7 function"
    );
    assert!(
        POSTGRES_SCHEMA.contains("id uuid DEFAULT public.gen_uuidv7() NOT NULL")
            && POSTGRES_SCHEMA.contains("uuid uuid DEFAULT public.gen_uuidv7() NOT NULL"),
        "UUID defaults must use the project's native UUIDv7 wrapper"
    );
}

#[test]
fn postgres_schema_uses_identity_columns_not_serial_sequences() {
    assert!(
        !POSTGRES_SCHEMA.contains("CREATE SEQUENCE"),
        "baseline must declare identity columns, not standalone serial sequences"
    );
    assert!(
        !POSTGRES_SCHEMA.contains("DEFAULT nextval"),
        "baseline must not use serial-style nextval defaults"
    );
    assert!(
        POSTGRES_SCHEMA
            .matches("ADD GENERATED ALWAYS AS IDENTITY")
            .count()
            >= 70,
        "every bigint surrogate key must be a GENERATED ALWAYS identity column"
    );
    assert!(
        !POSTGRES_SCHEMA.contains("timestamp without time zone"),
        "all persisted timestamps must be timestamptz"
    );
    assert!(
        !POSTGRES_SCHEMA.contains(" STORED"),
        "generated columns are virtual in the PostgreSQL 19 baseline"
    );
}

#[test]
fn postgres_schema_omits_the_reverted_sql_pgq_property_graph() {
    // PostgreSQL 19 Beta 4 reverted SQL/PGQ, and the revert carries into the
    // release candidate and GA: a baseline using it cannot install there.
    // Patch 0015 drops the graph from databases installed earlier.
    for pgq in ["PROPERTY GRAPH", "GRAPH_TABLE"] {
        assert!(
            !POSTGRES_SCHEMA.contains(pgq),
            "baseline must not use SQL/PGQ ({pgq}); PostgreSQL 19 Beta 4 and later reject it"
        );
    }
}

#[test]
fn postgres_schema_guards_every_audit_partition() {
    // A statement fires only the triggers of the table it names, so the
    // append-only guard on audit_logs also needs a row trigger PostgreSQL
    // clones onto every partition, and a TRUNCATE trigger on each partition
    // (patch 0022).
    for statement in [
        "CREATE TRIGGER trg_audit_logs_append_only BEFORE UPDATE OR DELETE OR TRUNCATE ON public.audit_logs FOR EACH STATEMENT EXECUTE FUNCTION public.prevent_audit_log_mutation();",
        "CREATE TRIGGER trg_audit_logs_append_only_row BEFORE DELETE OR UPDATE ON public.audit_logs FOR EACH ROW EXECUTE FUNCTION public.prevent_audit_log_mutation();",
        "CREATE TRIGGER trg_audit_logs_no_truncate BEFORE TRUNCATE ON public.audit_logs_default FOR EACH STATEMENT EXECUTE FUNCTION public.prevent_audit_log_mutation();",
        "CREATE FUNCTION public.ensure_audit_logs_truncate_guards() RETURNS integer",
        "    PERFORM public.ensure_audit_logs_truncate_guards();",
    ] {
        assert!(
            POSTGRES_SCHEMA.contains(statement),
            "the audit_logs append-only guard needs: {statement}"
        );
    }
    // A BEFORE ROW trigger that returns NULL silently skips its row, which
    // would turn the app.allow_audit_mutation escape hatch into a no-op.
    assert!(
        POSTGRES_SCHEMA.contains(
            "    IF TG_LEVEL = 'ROW' THEN\n        IF TG_OP = 'DELETE' THEN\n            RETURN OLD;\n        END IF;\n        RETURN NEW;\n    END IF;"
        ),
        "prevent_audit_log_mutation() must hand the row back when it runs per row"
    );
}

#[test]
fn postgres_schema_rebuilds_late_audit_partitions_and_drops_redundant_indexes() {
    // PostgreSQL 19 Beta 4 reverted SPLIT PARTITION, and RC and GA follow;
    // folded patch 0021 detaches/reattaches audit_logs_default and moves late
    // rows instead of dropping/rebuilding the DEFAULT partition.
    assert!(
        !POSTGRES_SCHEMA.contains("SPLIT PARTITION audit_logs_default"),
        "late audit partitions must not use SPLIT PARTITION; PostgreSQL 19 Beta 4 and later reject it"
    );
    for statement in [
        "EXECUTE 'ALTER TABLE public.audit_logs DETACH PARTITION public.audit_logs_default';",
        "EXECUTE 'ALTER TABLE public.audit_logs ATTACH PARTITION public.audit_logs_default DEFAULT';",
        "INSERT INTO public.audit_logs OVERRIDING SYSTEM VALUE",
        "'CREATE TABLE public.%I PARTITION OF public.audit_logs FOR VALUES FROM (%L) TO (%L)'",
    ] {
        assert!(
            POSTGRES_SCHEMA.contains(statement),
            "partition DDL must stay in public when the function pins pg_catalog first: {statement}"
        );
    }
    assert!(
        POSTGRES_SCHEMA.contains("CREATE INDEX idx_audit_logs_details_trgm")
            && POSTGRES_SCHEMA.contains(
                "ON ONLY public.audit_logs USING gin (((details)::text) public.gin_trgm_ops)"
            ),
        "audit detail substring search needs a matching trigram expression index"
    );

    for index_name in [
        "idx_users_uuid",
        "idx_passkeys_credential_id",
        "idx_user_sessions_session_id",
        "idx_system_settings_key",
        "idx_email_templates_code",
        "idx_night_audit_runs_audit_date",
        "idx_guests_uuid",
        "idx_corporate_accounts_registration",
        "idx_loyalty_memberships_member_number",
        "idx_bookings_number",
        "idx_bookings_uuid",
        "idx_invoices_number",
        "idx_customer_ledgers_invoice",
        "idx_loyalty_members_guest",
        "idx_loyalty_members_number",
    ] {
        assert!(
            !POSTGRES_SCHEMA.lines().any(|line| {
                let line = line.trim();
                line.starts_with("CREATE") && line.contains("INDEX") && line.contains(index_name)
            }),
            "schema must not recreate redundant index {index_name}"
        );
    }
}

#[test]
fn postgres_permission_constraint_accepts_seeded_refund_action() {
    assert!(
        POSTGRES_SEED.contains("'void', 'refund',"),
        "seed data action constraint must accept the payments:refund permission"
    );

    let validation_blocks = POSTGRES_SEED
        .split("p.action NOT IN (")
        .skip(1)
        .map(|sql| sql.split(')').next().expect("action allowlist must close"))
        .collect::<Vec<_>>();
    assert!(
        !validation_blocks.is_empty(),
        "seed data must validate system permission actions"
    );
    for block in validation_blocks {
        assert!(
            block.contains("'refund'"),
            "system permission validation must accept the seeded refund action: {block}"
        );
    }
}

#[test]
fn postgres_initialization_has_baseline_seed_and_ordered_patches() {
    let postgres_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("database/postgres");
    assert!(
        postgres_dir
            .join("migrations/0001_v1_baseline.sql")
            .is_file()
    );
    assert!(postgres_dir.join("seed.sql").is_file());
    assert!(postgres_dir.join("patches").is_dir());
    assert!(!postgres_dir.join("data.sql").exists());
    assert!(!postgres_dir.join("upgrade").exists());
}

mod postgres_smoke {
    use super::{POSTGRES_SCHEMA, POSTGRES_SEED};
    use sqlx::{Connection, Executor, PgConnection, PgPool};

    fn quote_ident(identifier: &str) -> String {
        format!("\"{}\"", identifier.replace('"', "\"\""))
    }

    fn disposable_database_urls(database_url: &str) -> Option<(String, String, String)> {
        let scheme_end = database_url.find("://")? + 3;
        let path_start = database_url[scheme_end..].find('/')? + scheme_end;
        let prefix = &database_url[..=path_start];
        let suffix_start = database_url[path_start + 1..]
            .find(['?', '#'])
            .map(|idx| path_start + 1 + idx)
            .unwrap_or(database_url.len());
        let suffix = &database_url[suffix_start..];
        let db_name = format!("hotel_schema_smoke_{}", uuid::Uuid::new_v4().simple());
        let admin_url = format!("{prefix}postgres{suffix}");
        let temp_url = format!("{prefix}{db_name}{suffix}");
        Some((admin_url, temp_url, db_name))
    }

    fn psql_script_for_sqlx(script: &str) -> String {
        script
            .lines()
            .filter(|line| !line.trim_start().starts_with('\\'))
            .collect::<Vec<_>>()
            .join("\n")
    }

    async fn column_exists(pool: &PgPool, table_name: &str, column_name: &str) -> bool {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_schema = 'public' AND table_name = $1 AND column_name = $2)",
        )
        .bind(table_name)
        .bind(column_name)
        .fetch_one(pool)
        .await
        .expect("query schema columns")
    }

    async fn index_is_unique(pool: &PgPool, index_name: &str) -> bool {
        let index_definition: Option<String> = sqlx::query_scalar(
            "SELECT indexdef FROM pg_indexes WHERE schemaname = 'public' AND indexname = $1",
        )
        .bind(index_name)
        .fetch_optional(pool)
        .await
        .expect("query schema indexes");

        index_definition.is_some_and(|definition| definition.starts_with("CREATE UNIQUE INDEX"))
    }

    fn is_unique_violation(error: &sqlx::Error) -> bool {
        error
            .as_database_error()
            .and_then(|database_error| database_error.code())
            .is_some_and(|code| code == "23505")
    }

    async fn insert_booking_payment(pool: &PgPool, booking_id: i64, idempotency_key: &str) {
        sqlx::query(
            "INSERT INTO payments (booking_id, amount, payment_method, idempotency_key) VALUES ($1, 1, 'cash', $2)",
        )
        .bind(booking_id)
        .bind(idempotency_key)
        .execute(pool)
        .await
        .expect("insert disposable booking payment");
    }

    async fn insert_ledger_payment(pool: &PgPool, ledger_id: i64, idempotency_key: &str) {
        sqlx::query(
            "INSERT INTO customer_ledger_payments (ledger_id, payment_amount, payment_method, idempotency_key) VALUES ($1, 1, 'cash', $2)",
        )
        .bind(ledger_id)
        .bind(idempotency_key)
        .execute(pool)
        .await
        .expect("insert disposable ledger payment");
    }

    pub(super) async fn assert_payment_idempotency_schema() {
        if std::env::var("HOTEL_RUN_PG_SCHEMA_SMOKE").ok().as_deref() != Some("1") {
            eprintln!("skipping PostgreSQL schema smoke; set HOTEL_RUN_PG_SCHEMA_SMOKE=1");
            return;
        }

        let database_url = std::env::var("DATABASE_URL")
            .expect("DATABASE_URL is required when HOTEL_RUN_PG_SCHEMA_SMOKE=1");
        let (admin_url, temp_url, db_name) = disposable_database_urls(&database_url)
            .expect("DATABASE_URL must include a database path");
        let db_ident = quote_ident(&db_name);
        let mut admin = PgConnection::connect(&admin_url)
            .await
            .expect("connect to postgres admin database");

        let _ = admin
            .execute(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {db_ident} WITH (FORCE)"
            )))
            .await;
        admin
            .execute(sqlx::AssertSqlSafe(format!("CREATE DATABASE {db_ident}")))
            .await
            .expect("create disposable schema smoke database");

        let result = async {
            let pool = PgPool::connect(&temp_url).await?;
            for script in [POSTGRES_SCHEMA, POSTGRES_SEED] {
                sqlx::raw_sql(sqlx::AssertSqlSafe(&*psql_script_for_sqlx(script)))
                    .execute(&pool)
                    .await?;
            }

            assert!(column_exists(&pool, "payments", "idempotency_key").await);
            assert!(column_exists(&pool, "payments", "idempotency_fingerprint").await);
            assert!(column_exists(&pool, "customer_ledger_payments", "idempotency_key").await);
            assert!(
                column_exists(&pool, "customer_ledger_payments", "idempotency_fingerprint").await
            );
            assert!(index_is_unique(&pool, "uq_payments_booking_idempotency").await);
            assert!(index_is_unique(&pool, "uq_ledger_payments_ledger_idempotency").await);

            sqlx::raw_sql(
                "ALTER TABLE payments DISABLE TRIGGER ALL; ALTER TABLE customer_ledger_payments DISABLE TRIGGER ALL;",
            )
            .execute(&pool)
            .await?;

            insert_booking_payment(&pool, 1, "booking-key").await;
            let booking_duplicate = sqlx::query(
                "INSERT INTO payments (booking_id, amount, payment_method, idempotency_key) VALUES ($1, 1, 'cash', $2)",
            )
            .bind(1_i64)
            .bind("booking-key")
            .execute(&pool)
            .await
            .expect_err("duplicate booking payment key must be rejected");
            assert!(is_unique_violation(&booking_duplicate));
            insert_booking_payment(&pool, 2, "booking-key").await;
            insert_booking_payment(&pool, 3, "").await;
            insert_booking_payment(&pool, 3, "").await;
            insert_booking_payment(&pool, 3, "   ").await;
            insert_booking_payment(&pool, 3, "   ").await;

            insert_ledger_payment(&pool, 1, "ledger-key").await;
            let ledger_duplicate = sqlx::query(
                "INSERT INTO customer_ledger_payments (ledger_id, payment_amount, payment_method, idempotency_key) VALUES ($1, 1, 'cash', $2)",
            )
            .bind(1_i64)
            .bind("ledger-key")
            .execute(&pool)
            .await
            .expect_err("duplicate ledger payment key must be rejected");
            assert!(is_unique_violation(&ledger_duplicate));
            insert_ledger_payment(&pool, 2, "ledger-key").await;
            insert_ledger_payment(&pool, 3, "").await;
            insert_ledger_payment(&pool, 3, "").await;
            insert_ledger_payment(&pool, 3, "   ").await;
            insert_ledger_payment(&pool, 3, "   ").await;

            pool.close().await;
            Ok::<(), sqlx::Error>(())
        }
        .await;

        admin
            .execute(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {db_ident} WITH (FORCE)"
            )))
            .await
            .expect("drop disposable schema smoke database");

        result.expect("V1 schema should persist payment idempotency metadata");
    }

    #[tokio::test]
    async fn postgres_v1_lifecycle_builds_the_final_schema() {
        if std::env::var("HOTEL_RUN_PG_SCHEMA_SMOKE").ok().as_deref() != Some("1") {
            eprintln!("skipping PostgreSQL schema smoke; set HOTEL_RUN_PG_SCHEMA_SMOKE=1");
            return;
        }

        let database_url = std::env::var("DATABASE_URL")
            .expect("DATABASE_URL is required when HOTEL_RUN_PG_SCHEMA_SMOKE=1");
        let (admin_url, temp_url, db_name) = disposable_database_urls(&database_url)
            .expect("DATABASE_URL must include a database path");
        let db_ident = quote_ident(&db_name);
        let mut admin = PgConnection::connect(&admin_url)
            .await
            .expect("connect to postgres admin database");

        let _ = admin
            .execute(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {db_ident} WITH (FORCE)"
            )))
            .await;
        admin
            .execute(sqlx::AssertSqlSafe(format!("CREATE DATABASE {db_ident}")))
            .await
            .expect("create disposable schema smoke database");

        let result = async {
            let pool = PgPool::connect(&temp_url).await?;
            let server_version_num: i32 =
                sqlx::query_scalar("SELECT current_setting('server_version_num')::integer")
                    .fetch_one(&pool)
                    .await?;
            assert!(
                server_version_num >= 190000,
                "schema smoke requires PostgreSQL 19+, got server_version_num={server_version_num}"
            );

            // The simple-query protocol does not understand psql meta-commands.
            for script in [POSTGRES_SCHEMA, POSTGRES_SEED] {
                sqlx::raw_sql(sqlx::AssertSqlSafe(&*psql_script_for_sqlx(script)))
                    .execute(&pool)
                    .await?;
            }

            let revision_checksum: String = sqlx::query_scalar(
                "SELECT checksum FROM hotel_schema_revisions WHERE generation = 1 AND version = 1",
            )
            .fetch_one(&pool)
            .await?;
            assert_eq!(
                revision_checksum,
                "sha256:1149266ee7cc6ae8a0733098a15e1ee0377568eea3aed65254709afe992d1e1d"
            );

            let cancellable_column_exists: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_schema = 'public' AND table_name = 'promotions' AND column_name = 'is_cancellable')",
            )
            .fetch_one(&pool)
            .await?;
            assert!(cancellable_column_exists);

            let redundant_indexes: i64 = sqlx::query_scalar(
                r#"
                SELECT COUNT(*)
                FROM pg_indexes
                WHERE schemaname = 'public'
                  AND indexname IN (
                      'idx_users_uuid',
                      'idx_passkeys_credential_id',
                      'idx_user_sessions_session_id',
                      'idx_system_settings_key',
                      'idx_email_templates_code',
                      'idx_night_audit_runs_audit_date',
                      'idx_guests_uuid',
                      'idx_corporate_accounts_registration',
                      'idx_loyalty_memberships_member_number',
                      'idx_bookings_number',
                      'idx_bookings_uuid',
                      'idx_invoices_number',
                      'idx_customer_ledgers_invoice',
                      'idx_loyalty_members_guest',
                      'idx_loyalty_members_number'
                  )
                "#,
            )
            .fetch_one(&pool)
            .await?;
            assert_eq!(redundant_indexes, 0);

            let audit_details_trgm_exists: bool = sqlx::query_scalar(
                "SELECT to_regclass('public.idx_audit_logs_details_trgm') IS NOT NULL",
            )
            .fetch_one(&pool)
            .await?;
            assert!(
                audit_details_trgm_exists,
                "pg_trgm-backed audit detail index should exist in the PostgreSQL smoke image"
            );

            sqlx::query(
                r#"
                INSERT INTO audit_logs (action, resource_type, details, created_at)
                VALUES ('pg19_partition_test', 'schema_smoke', '{"source":"default"}', '2099-07-15T12:00:00Z'),
                       ('pg19_partition_keep', 'schema_smoke', '{"source":"default"}', '2099-09-15T12:00:00Z')
                "#,
            )
            .execute(&pool)
            .await?;

            let (before_split, moved_id): (String, i64) = sqlx::query_as(
                r#"
                SELECT tableoid::regclass::text, id
                FROM audit_logs
                WHERE action = 'pg19_partition_test'
                "#,
            )
            .fetch_one(&pool)
            .await?;
            assert_eq!(before_split, "audit_logs_default");

            sqlx::query("SELECT ensure_audit_logs_partition(DATE '2099-07-01')")
                .execute(&pool)
                .await?;
            // A second call verifies that the helper remains idempotent after
            // the late month rebuilt and recreated the DEFAULT partition.
            sqlx::query("SELECT ensure_audit_logs_partition(DATE '2099-07-01')")
                .execute(&pool)
                .await?;

            let (after_split, id_after_split): (String, i64) = sqlx::query_as(
                r#"
                SELECT tableoid::regclass::text, id
                FROM audit_logs
                WHERE action = 'pg19_partition_test'
                "#,
            )
            .fetch_one(&pool)
            .await?;
            assert_eq!(after_split, "audit_logs_2099_07");
            assert_eq!(
                id_after_split, moved_id,
                "a re-routed audit row must keep its id"
            );
            let kept: String = sqlx::query_scalar(
                r#"
                SELECT tableoid::regclass::text
                FROM audit_logs
                WHERE action = 'pg19_partition_keep'
                "#,
            )
            .fetch_one(&pool)
            .await?;
            assert_eq!(
                kept, "audit_logs_default",
                "rows for other months must stay in the DEFAULT partition"
            );

            // Both partitions the late month produced carry the cloned row
            // guard, and partition upkeep adds their TRUNCATE guards, so a
            // statement that names either one is still refused.
            sqlx::query("SELECT ensure_audit_logs_truncate_guards()")
                .execute(&pool)
                .await?;
            let guards: Vec<(String, String)> = sqlx::query_as(
                r#"
                SELECT tgrelid::regclass::text, tgname::text
                FROM pg_trigger
                WHERE tgrelid IN ('audit_logs_2099_07'::regclass, 'audit_logs_default'::regclass)
                  AND NOT tgisinternal
                ORDER BY 1, 2
                "#,
            )
            .fetch_all(&pool)
            .await?;
            assert_eq!(
                guards,
                [
                    ("audit_logs_2099_07", "trg_audit_logs_append_only_row"),
                    ("audit_logs_2099_07", "trg_audit_logs_no_truncate"),
                    ("audit_logs_default", "trg_audit_logs_append_only_row"),
                    ("audit_logs_default", "trg_audit_logs_no_truncate"),
                ]
                .map(|(table, trigger)| (table.to_owned(), trigger.to_owned()))
                .to_vec()
            );
            for statement in [
                "DELETE FROM audit_logs_2099_07 WHERE action = 'pg19_partition_test'",
                "TRUNCATE audit_logs_default",
            ] {
                let refused = sqlx::query(statement)
                    .execute(&pool)
                    .await
                    .expect_err("a statement naming an audit partition must be refused");
                assert!(
                    refused.to_string().contains("audit_logs is append-only"),
                    "{statement}: {refused}"
                );
            }

            pool.close().await;
            Ok::<(), sqlx::Error>(())
        }
        .await;

        admin
            .execute(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {db_ident} WITH (FORCE)"
            )))
            .await
            .expect("drop disposable schema smoke database");

        result.expect("V1 migration, data, and seed should build the final schema");
    }
}
