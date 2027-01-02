//! Integration tests for audit logging, analytics report queries, night
//! audit, system settings, global search, and booking channels.
//!
//! All six domains had zero integration coverage before this file (see
//! the 2026-07-26 backend coverage audit, Part A/E — retired from the tree;
//! `git show a004183b6:.claude/reports/be-test-coverage-2026-07-26.md`). The analytics
//! company-ledger-statement report in particular shipped a runtime decode
//! panic for four days because nothing ever fetched it end-to-end (theme 4 of
//! `.claude/rules/lessons.md`, root-caused to what is now
//! `modules/analytics/repository.rs` around the `customer_ledgers` /
//! `customer_ledger_payments` reads inside `generate_company_ledger_statement`)
//! -- `analytics_company_ledger_statement_decodes_ledger_and_payment_timestamps`
//! below is a regression guard for exactly that path.
//!
//! Tests exercise the service/repository layer directly (not HTTP) against a
//! live PostgreSQL database, gracefully skipping when `DATABASE_URL` is
//! unset. Fixture id ranges (never touched by any other test file):
//!   - users:               990_0xx
//!   - bookings:            990_1xx
//!   - guests:              990_2xx
//!   - rooms:               990_3xx
//!   - room_types:          990_4xx
//!   - ledgers / misc:      990_5xx
//!
//! String-keyed fixtures (booking channels, system settings, audit log
//! resource types/actions) are prefixed `aud990`/`AUD990` instead.

#![allow(clippy::unwrap_used)]

mod postgres_tests {
    use chrono::{Duration, NaiveDate, Utc};
    use hotel_app_be::core::error::ApiError;
    use hotel_app_be::models::{
        AuditEvent, AuditLogQuery, BookingChannelInput, BookingChannelUpdate, ReportQuery,
        RunNightAuditRequest,
    };
    use hotel_app_be::modules::analytics::repository as analytics_repo;
    use hotel_app_be::modules::booking_channels::service as booking_channels_service;
    use hotel_app_be::modules::night_audit::repository as night_audit_repo;
    use hotel_app_be::modules::night_audit::service as night_audit_service;
    use hotel_app_be::modules::search::repository::SearchRepository;
    use hotel_app_be::modules::settings::models::SystemSettingUpdate;
    use hotel_app_be::modules::settings::repository::SettingsRepository;
    use hotel_app_be::modules::settings::service as settings_service;
    use hotel_app_be::repositories::audit::{AuditLogPage, AuditRepository};
    use hotel_app_be::services::audit as audit_service;
    use hotel_app_be::services::audit::AuditLog;
    use rust_decimal::Decimal;
    use sqlx::{PgPool, postgres::PgPoolOptions};

    async fn setup_pg_pool() -> Option<PgPool> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!(
                    "Skipping PostgreSQL audit/analytics/settings test because DATABASE_URL is not set"
                );
                return None;
            }
        };

        let pool = PgPoolOptions::new()
            .max_connections(5)
            // The baseline's append-only trigger on audit_logs forbids the fixture
            // cleanups below; test pools opt out session-locally.
            .after_connect(|conn, _| {
                Box::pin(async move {
                    sqlx::query("SET app.allow_audit_mutation = 'on'")
                        .execute(conn)
                        .await
                        .map(|_| ())
                })
            })
            .connect(&database_url)
            .await
            .expect("failed to connect to PostgreSQL test database");
        Some(pool)
    }

    /// Extract a `rust_decimal::Decimal` out of a `serde_json::Value` produced
    /// by embedding a `Decimal` directly in a `serde_json::json!` call.
    /// Handles both plain-string and (arbitrary-precision) numeric
    /// representations so the assertion doesn't depend on which serde mode
    /// `rust_decimal`'s optional feature set resolves to in this workspace.
    fn json_decimal(value: &serde_json::Value) -> Decimal {
        match value {
            serde_json::Value::String(s) => s
                .parse()
                .unwrap_or_else(|e| panic!("'{s}' is not decimal-shaped: {e}")),
            serde_json::Value::Number(n) => n
                .to_string()
                .parse()
                .unwrap_or_else(|e| panic!("'{n}' is not decimal-shaped: {e}")),
            other => panic!("expected a decimal-like JSON value, got {other:?}"),
        }
    }

    async fn upsert_actor(pool: &PgPool, user_id: i64, prefix: &str) {
        sqlx::query(
            "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 'staff', true, true) \
             ON CONFLICT (id) DO UPDATE SET \
                username = EXCLUDED.username, \
                email = EXCLUDED.email, \
                full_name = EXCLUDED.full_name, \
                is_active = true, \
                is_verified = true",
        )
        .bind(user_id)
        .bind(format!("{prefix}_{user_id}"))
        .bind(format!("{prefix}-{user_id}@hotel.local"))
        .bind(format!("Aud990 Actor {user_id}"))
        .execute(pool)
        .await
        .expect("seeding the actor user must succeed");
    }

    async fn cleanup_ledger_fixture(pool: &PgPool, ledger_id: i64) {
        sqlx::query("DELETE FROM customer_ledger_payments WHERE ledger_id = $1")
            .bind(ledger_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM customer_ledgers WHERE id = $1")
            .bind(ledger_id)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn cleanup_booking_fixture(
        pool: &PgPool,
        booking_id: i64,
        guest_id: i64,
        room_id: i64,
        room_type_id: i64,
    ) {
        sqlx::query("DELETE FROM bookings WHERE id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .unwrap();
        // The `trg_sync_room_status_booking` AFTER INSERT trigger writes a
        // room_status_change_log row for our fixture room (no ON DELETE
        // CASCADE on that FK) -- must be cleared before the room itself.
        sqlx::query("DELETE FROM room_status_change_log WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_events WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM rooms WHERE id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_types WHERE id = $1")
            .bind(room_type_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM guests WHERE id = $1")
            .bind(guest_id)
            .execute(pool)
            .await
            .unwrap();
    }

    // -----------------------------------------------------------------
    // Regression: audit rows carrying a non-null `ip_address` must be
    // readable. `audit_logs.ip_address` is `inet`; the INSERT casts
    // (`$6::inet`) but both SELECTs used to read it back bare into
    // `Option<String>`, which sqlx cannot decode from INET without the
    // `ipnetwork` feature. Every row written so far had a NULL ip, so the
    // audit viewer worked -- until the PayPal webhook handler started
    // writing a real address, at which point the list and the CSV export
    // both 500 for good. Fixture ids use the `991_xxx` block.
    // -----------------------------------------------------------------
    // -----------------------------------------------------------------
    // list_logs skips the COUNT(*) when the page comes back short. The
    // total must still be exact on every page, including an empty page
    // past the end (which has to fall back to counting).
    #[tokio::test]
    async fn audit_list_total_is_exact_on_full_short_and_empty_pages() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let user_id = 993_001;
        let resource_type = "aud993_paging_resource";

        async fn cleanup(pool: &PgPool, user_id: i64, resource_type: &str) {
            sqlx::query("DELETE FROM audit_logs WHERE resource_type = $1 AND user_id = $2")
                .bind(resource_type)
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(&pool, user_id, resource_type).await;
        upsert_actor(&pool, user_id, "aud993_paging_actor").await;
        for n in 0..5 {
            AuditLog::log_event(
                &pool,
                AuditEvent {
                    user_id: Some(user_id),
                    action: "aud993_paged",
                    resource_type,
                    resource_id: Some(n),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        }

        let params = AuditLogQuery {
            user_id: Some(user_id),
            resource_type: Some(resource_type.to_string()),
            ..Default::default()
        };
        // (offset, expected rows on that page)
        for (offset, expected_rows) in [(0, 2), (2, 2), (4, 1), (6, 0), (100, 0)] {
            let (total, rows) = AuditRepository::list_logs(
                &pool,
                &params,
                None,
                false,
                AuditLogPage {
                    sort_column: "created_at",
                    sort_direction: "DESC",
                    page_size: 2,
                    offset,
                },
            )
            .await
            .unwrap();
            assert_eq!(total, 5, "total must be exact at offset {offset}");
            assert_eq!(rows.len(), expected_rows, "rows at offset {offset}");
        }

        // A page size larger than the match set: one short first page.
        let (total, rows) = AuditRepository::list_logs(
            &pool,
            &params,
            None,
            false,
            AuditLogPage {
                sort_column: "created_at",
                sort_direction: "DESC",
                page_size: 25,
                offset: 0,
            },
        )
        .await
        .unwrap();
        assert_eq!((total, rows.len()), (5, 5));

        // No matches at all: total 0 without counting.
        let none = AuditLogQuery {
            user_id: Some(user_id),
            resource_type: Some("aud993_no_such_resource".to_string()),
            ..Default::default()
        };
        let (total, rows) = AuditRepository::list_logs(
            &pool,
            &none,
            None,
            false,
            AuditLogPage {
                sort_column: "created_at",
                sort_direction: "DESC",
                page_size: 25,
                offset: 0,
            },
        )
        .await
        .unwrap();
        assert_eq!((total, rows.len()), (0, 0));

        cleanup(&pool, user_id, resource_type).await;
    }

    #[tokio::test]
    async fn audit_rows_with_a_non_null_ip_address_are_readable() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let user_id = 991_001;
        let resource_type = "aud991_inet_resource";

        async fn cleanup(pool: &PgPool, user_id: i64, resource_type: &str) {
            sqlx::query("DELETE FROM audit_logs WHERE resource_type = $1 AND user_id = $2")
                .bind(resource_type)
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(&pool, user_id, resource_type).await;
        upsert_actor(&pool, user_id, "aud991_inet_actor").await;

        AuditLog::log_event(
            &pool,
            AuditEvent {
                user_id: Some(user_id),
                action: "aud991_with_ip",
                resource_type,
                resource_id: Some(user_id),
                ip_address: Some("203.0.113.42".to_string()),
                user_agent: Some("regression-test/1.0".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect("writing an audit row with an ip_address must succeed");

        let params = AuditLogQuery {
            user_id: Some(user_id),
            ..Default::default()
        };

        // The list path: this is what `GET /api/audit-logs` runs.
        let (total, rows) = AuditRepository::list_logs(
            &pool,
            &params,
            None,
            false,
            AuditLogPage {
                sort_column: "created_at",
                sort_direction: "DESC",
                page_size: 50,
                offset: 0,
            },
        )
        .await
        .expect("listing audit logs with a non-null inet row must not fail to decode");
        assert!(total >= 1, "the seeded row must be counted, got {total}");
        let row = rows
            .iter()
            .find(|r| r.action == "aud991_with_ip")
            .expect("the seeded row must come back from list_logs");
        assert_eq!(
            row.ip_address.as_deref(),
            Some("203.0.113.42"),
            "host() must render the inet as a bare address, unchanged in shape"
        );

        // The export path: same SELECT, separate function, same bug class.
        let exported = AuditRepository::list_logs_for_export(&pool, &params, None, false)
            .await
            .expect("exporting audit logs with a non-null inet row must not fail to decode");
        assert!(
            exported.iter().any(|r| r.action == "aud991_with_ip"),
            "the seeded row must appear in the CSV export query"
        );

        cleanup(&pool, user_id, resource_type).await;
    }

    // -----------------------------------------------------------------
    // Recent-events-by-actions: the narrow read behind
    // GET /admin/payments/paypal-conflicts. The action set is caller-pinned,
    // results are newest-first, `total` is the untruncated count while rows
    // honor `limit`, and unrelated actions stay out.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn recent_events_by_actions_filters_sorts_and_truncates() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let user_id = 992_001;
        let resource_type = "aud992_recent_resource";

        async fn cleanup(pool: &PgPool, user_id: i64, resource_type: &str) {
            sqlx::query("DELETE FROM audit_logs WHERE resource_type = $1 AND user_id = $2")
                .bind(resource_type)
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(&pool, user_id, resource_type).await;
        upsert_actor(&pool, user_id, "aud992_recent_actor").await;

        for (action, detail) in [
            ("aud992_conflict_a", "first"),
            ("aud992_unrelated", "noise"),
            ("aud992_conflict_b", "second"),
        ] {
            AuditLog::log_event(
                &pool,
                AuditEvent {
                    user_id: Some(user_id),
                    action,
                    resource_type,
                    resource_id: Some(user_id),
                    details: Some(serde_json::json!({"marker": detail})),
                    ..Default::default()
                },
            )
            .await
            .expect("seeding an audit row must succeed");
        }

        let (events, total) = audit_service::get_recent_events_by_actions(
            &pool,
            &["aud992_conflict_a", "aud992_conflict_b"],
            30,
            50,
        )
        .await
        .expect("recent-events query must succeed");

        let ours: Vec<_> = events
            .iter()
            .filter(|e| e.resource_type == resource_type && e.user_id == Some(user_id))
            .collect();
        assert_eq!(ours.len(), 2, "only the two pinned actions match");
        assert_eq!(
            ours[0].action, "aud992_conflict_b",
            "newest row (inserted last) must sort first"
        );
        assert_eq!(ours[1].action, "aud992_conflict_a");
        assert!(
            total >= 2,
            "total is the untruncated match count, got {total}"
        );

        let (capped, capped_total) = audit_service::get_recent_events_by_actions(
            &pool,
            &["aud992_conflict_a", "aud992_conflict_b"],
            30,
            1,
        )
        .await
        .expect("capped query must succeed");
        assert_eq!(capped.len(), 1, "limit truncates the row set");
        assert_eq!(
            capped_total, total,
            "limit must not shrink the reported total"
        );

        cleanup(&pool, user_id, resource_type).await;
    }

    // -----------------------------------------------------------------
    // 1. Audit logging: log_event persistence + action-only vs
    //    field-change classification + user/resource/date filtering.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn audit_log_event_persists_and_classifies_action_only_vs_field_change() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let user_id = 990_001;
        let resource_type = "aud990_test_resource";

        async fn cleanup(pool: &PgPool, user_id: i64, resource_type: &str) {
            sqlx::query("DELETE FROM audit_logs WHERE resource_type = $1 AND user_id = $2")
                .bind(resource_type)
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(&pool, user_id, resource_type).await;
        upsert_actor(&pool, user_id, "aud990_audit_actor").await;

        AuditLog::log_event(
            &pool,
            AuditEvent {
                user_id: Some(user_id),
                action: "aud990_action_only",
                resource_type,
                resource_id: Some(user_id),
                details: None,
                ..Default::default()
            },
        )
        .await
        .expect("action-only log_event must not error");

        AuditLog::log_event(
            &pool,
            AuditEvent {
                user_id: Some(user_id),
                action: "aud990_field_change",
                resource_type,
                resource_id: Some(user_id),
                details: Some(serde_json::json!({"old_value": "A", "new_value": "B"})),
                ..Default::default()
            },
        )
        .await
        .expect("field-change log_event must not error");

        let start_date = (Utc::now() - Duration::hours(1)).to_rfc3339();
        let end_date = (Utc::now() + Duration::hours(1)).to_rfc3339();

        let response = audit_service::get_audit_logs(
            &pool,
            AuditLogQuery {
                user_id: Some(user_id),
                action: None,
                resource_type: Some(resource_type.to_string()),
                category: None,
                resource_id: None,
                start_date: Some(start_date),
                end_date: Some(end_date),
                search: None,
                page: None,
                page_size: None,
                sort_by: Some("id".to_string()),
                sort_order: Some("asc".to_string()),
                sort: None,
            },
        )
        .await
        .expect("get_audit_logs must succeed");

        assert_eq!(
            response.data.len(),
            2,
            "expected exactly the two seeded rows scoped by user_id + resource_type + date range: {:?}",
            response.data
        );

        let action_only = response
            .data
            .iter()
            .find(|entry| entry.action == "aud990_action_only")
            .expect("action-only row must be present");
        assert!(!action_only.has_changes);
        assert_eq!(action_only.change_kind, "action_only");
        assert_eq!(action_only.category, "other");

        let field_change = response
            .data
            .iter()
            .find(|entry| entry.action == "aud990_field_change")
            .expect("field-change row must be present");
        assert!(field_change.has_changes);
        assert_eq!(field_change.change_kind, "field_change");

        cleanup(&pool, user_id, resource_type).await;
    }

    // -----------------------------------------------------------------
    // 2. Analytics REGRESSION guard: company_ledger_statement reads
    //    customer_ledgers / customer_ledger_payments timestamptz columns.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn analytics_company_ledger_statement_decodes_ledger_and_payment_timestamps() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let ledger_id: i64 = 990_501;
        let payment_id: i64 = 990_502;
        let company_name = "AUD990 Analytics Co";
        let invoice_number = "aud990-inv-501";
        // customer_ledgers.valid_status allows 'void' (not 'voided'); this row
        // must be EXCLUDED from both report shapes, or its 150.00 balance
        // corrupts every aggregate asserted below.
        let void_ledger_id: i64 = 990_503;
        let void_invoice_number = "aud990-inv-503-void";
        let standalone_ledger_id: i64 = 990_504;
        let standalone_invoice_number = "aud990-inv-504-standalone";
        let booking_id: i64 = 990_104;
        let guest_id: i64 = 990_204;
        let room_id: i64 = 990_304;
        let room_type_id: i64 = 990_404;
        let check_in = NaiveDate::from_ymd_opt(2031, 5, 10).unwrap();
        let check_out = NaiveDate::from_ymd_opt(2031, 5, 12).unwrap();

        cleanup_ledger_fixture(&pool, ledger_id).await;
        cleanup_ledger_fixture(&pool, void_ledger_id).await;
        cleanup_ledger_fixture(&pool, standalone_ledger_id).await;
        cleanup_booking_fixture(&pool, booking_id, guest_id, room_id, room_type_id).await;

        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 2) \
             ON CONFLICT (id) DO UPDATE SET code = EXCLUDED.code, name = EXCLUDED.name, base_price = EXCLUDED.base_price",
        )
        .bind(room_type_id)
        .bind("AUD990LEDGERRT")
        .bind("AUD990 Ledger Room Type")
        .bind(Decimal::new(10_000, 2))
        .execute(&pool)
        .await
        .expect("seeding the ledger report room type must succeed");

        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'available') \
             ON CONFLICT (id) DO UPDATE SET room_number = EXCLUDED.room_number, room_type_id = EXCLUDED.room_type_id, status = 'available'",
        )
        .bind(room_id)
        .bind("AUD990L")
        .bind(room_type_id)
        .execute(&pool)
        .await
        .expect("seeding the ledger report room must succeed");

        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, 'Aud990', 'Ledger Guest') \
             ON CONFLICT (id) DO UPDATE SET nick_name = EXCLUDED.nick_name",
        )
        .bind(guest_id)
        .bind("Aud990 Ledger Guest")
        .execute(&pool)
        .await
        .expect("seeding the ledger report guest must succeed");

        sqlx::query(
            "INSERT INTO bookings ( \
                id, booking_number, guest_id, guest_name, room_id, \
                check_in_date, check_out_date, adults, children, \
                room_rate, subtotal, total_amount, status, payment_status \
             ) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6, $7, 1, 0, $8, $8, $8, 'confirmed', 'unpaid') \
             ON CONFLICT (id) DO UPDATE SET \
                check_in_date = EXCLUDED.check_in_date, \
                check_out_date = EXCLUDED.check_out_date, \
                status = EXCLUDED.status, \
                payment_status = EXCLUDED.payment_status",
        )
        .bind(booking_id)
        .bind(format!("BK-AUD990-LEDGER-{booking_id}"))
        .bind(guest_id)
        .bind("Aud990 Ledger Guest")
        .bind(room_id)
        .bind(check_in)
        .bind(check_out)
        .bind(Decimal::new(20_000, 2))
        .execute(&pool)
        .await
        .expect("seeding the ledger report booking must succeed");

        sqlx::query(
            "INSERT INTO customer_ledgers \
                (id, company_name, description, expense_type, amount, status, paid_amount, invoice_number, booking_id) \
             OVERRIDING SYSTEM VALUE \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT (id) DO UPDATE SET \
                company_name = EXCLUDED.company_name, \
                description = EXCLUDED.description, \
                expense_type = EXCLUDED.expense_type, \
                amount = EXCLUDED.amount, \
                status = EXCLUDED.status, \
                paid_amount = EXCLUDED.paid_amount, \
                invoice_number = EXCLUDED.invoice_number, \
                booking_id = EXCLUDED.booking_id",
        )
        .bind(ledger_id)
        .bind(company_name)
        .bind("aud990 analytics regression fixture")
        .bind("aud990_expense")
        .bind(Decimal::new(50_000, 2)) // 500.00
        .bind("partial")
        .bind(Decimal::new(20_000, 2)) // 200.00
        .bind(invoice_number)
        .bind(booking_id)
        .execute(&pool)
        .await
        .expect("seeding customer_ledgers must succeed");

        sqlx::query(
            "INSERT INTO customer_ledger_payments (id, ledger_id, payment_amount, payment_method) \
             OVERRIDING SYSTEM VALUE \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (id) DO UPDATE SET \
                ledger_id = EXCLUDED.ledger_id, \
                payment_amount = EXCLUDED.payment_amount, \
                payment_method = EXCLUDED.payment_method",
        )
        .bind(payment_id)
        .bind(ledger_id)
        .bind(Decimal::new(20_000, 2)) // 200.00
        .bind("cash")
        .execute(&pool)
        .await
        .expect("seeding customer_ledger_payments must succeed");

        sqlx::query(
            "INSERT INTO customer_ledgers \
                (id, company_name, description, expense_type, amount, status, paid_amount, invoice_number) \
             OVERRIDING SYSTEM VALUE \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (id) DO UPDATE SET \
                company_name = EXCLUDED.company_name, \
                description = EXCLUDED.description, \
                expense_type = EXCLUDED.expense_type, \
                amount = EXCLUDED.amount, \
                status = EXCLUDED.status, \
                paid_amount = EXCLUDED.paid_amount, \
                invoice_number = EXCLUDED.invoice_number, \
                booking_id = NULL",
        )
        .bind(standalone_ledger_id)
        .bind(company_name)
        .bind("aud990 standalone ledger row")
        .bind("aud990_expense")
        .bind(Decimal::new(100, 2))
        .bind("paid")
        .bind(Decimal::new(100, 2))
        .bind(standalone_invoice_number)
        .execute(&pool)
        .await
        .expect("seeding the standalone customer_ledgers row must succeed");

        sqlx::query(
            "INSERT INTO customer_ledgers \
                (id, company_name, description, expense_type, amount, status, paid_amount, \
                 invoice_number, void_at, void_reason) \
             OVERRIDING SYSTEM VALUE \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, CURRENT_TIMESTAMP, 'aud990 void fixture') \
             ON CONFLICT (id) DO UPDATE SET \
                company_name = EXCLUDED.company_name, \
                description = EXCLUDED.description, \
                expense_type = EXCLUDED.expense_type, \
                amount = EXCLUDED.amount, \
                status = EXCLUDED.status, \
                paid_amount = EXCLUDED.paid_amount, \
                invoice_number = EXCLUDED.invoice_number, \
                void_at = EXCLUDED.void_at, \
                void_reason = EXCLUDED.void_reason",
        )
        .bind(void_ledger_id)
        .bind(company_name)
        .bind("aud990 void ledger row -- must be excluded from statements")
        .bind("aud990_expense")
        .bind(Decimal::new(15_000, 2)) // 150.00 open balance if wrongly included
        .bind("void")
        .bind(Decimal::ZERO)
        .bind(void_invoice_number)
        .execute(&pool)
        .await
        .expect("seeding the void customer_ledgers row must succeed");

        // Hotel business day from the pool's session timezone, not server OS time.
        let today: String = sqlx::query_scalar("SELECT CURRENT_DATE::text")
            .fetch_one(&pool)
            .await
            .expect("today lookup must succeed");

        // `_start_date` is unused by this report branch and `company_name:
        // None` selects the "list all companies" shape.
        let list_report = analytics_repo::generate_report(
            &pool,
            ReportQuery {
                report_type: "company_ledger_statement".to_string(),
                start_date: today.clone(),
                end_date: today.clone(),
                shift: None,
                drawer: None,
                company_name: None,
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await
        .expect(
            "company_ledger_statement (company list) must decode without panicking -- \
             regression guard for lesson 2026-07-26d",
        );

        assert_eq!(list_report["type"].as_str(), Some("company_list"));
        let companies = list_report["companies"]
            .as_array()
            .expect("companies must be a JSON array");
        let my_company = companies
            .iter()
            .find(|c| c["company_name"].as_str() == Some(company_name))
            .expect("the seeded company must appear in the company list");
        assert_eq!(
            my_company["entry_count"].as_i64(),
            Some(2),
            "the status='void' row must be excluded from the company list \
             (filter must use 'void' -- 'voided' is not in valid_status and never matches)"
        );
        assert_eq!(
            json_decimal(&my_company["total_balance"]),
            Decimal::new(30_000, 2)
        );

        let statement_report = analytics_repo::generate_report(
            &pool,
            ReportQuery {
                report_type: "company_ledger_statement".to_string(),
                start_date: today.clone(),
                end_date: today,
                shift: None,
                drawer: None,
                company_name: Some(company_name.to_string()),
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await
        .expect(
            "company_ledger_statement (single company) must decode customer_ledgers / \
             customer_ledger_payments TIMESTAMPTZ columns without panicking",
        );

        assert_eq!(statement_report["type"].as_str(), Some("company_statement"));
        assert_eq!(
            statement_report["company"]["name"].as_str(),
            Some(company_name)
        );
        assert_eq!(
            json_decimal(&statement_report["balance_due"]),
            Decimal::new(30_000, 2)
        );
        assert_eq!(
            json_decimal(&statement_report["totals"]["original_amount"]),
            Decimal::new(50_100, 2)
        );
        assert_eq!(
            json_decimal(&statement_report["totals"]["payments_received"]),
            Decimal::new(20_100, 2)
        );
        assert_eq!(
            json_decimal(&statement_report["totals"]["open_amount"]),
            Decimal::new(30_000, 2)
        );

        let transactions = statement_report["transactions"]
            .as_array()
            .expect("transactions must be a JSON array");
        assert_eq!(
            transactions.len(),
            2,
            "the status='void' ledger row must be excluded from the statement transactions"
        );
        let linked_transaction = transactions
            .iter()
            .find(|transaction| transaction["invoice"].as_str() == Some(invoice_number))
            .expect("the linked ledger transaction must appear in the statement");
        assert_eq!(
            linked_transaction["check_in_date"].as_str(),
            Some("10/05/31")
        );
        assert_eq!(
            linked_transaction["check_out_date"].as_str(),
            Some("12/05/31")
        );
        let standalone_transaction = transactions
            .iter()
            .find(|transaction| transaction["invoice"].as_str() == Some(standalone_invoice_number))
            .expect("the standalone ledger transaction must appear in the statement");
        assert!(standalone_transaction["check_in_date"].is_null());
        assert!(standalone_transaction["check_out_date"].is_null());
        assert!(
            transactions
                .iter()
                .all(|t| t["invoice"].as_str() != Some(void_invoice_number)),
            "the void row's invoice must not appear in the company statement"
        );
        assert_eq!(
            json_decimal(&linked_transaction["original_amount"]),
            Decimal::new(50_000, 2)
        );

        assert_eq!(
            json_decimal(&statement_report["last_payment"]["amount"]),
            Decimal::new(20_000, 2)
        );
        assert!(
            statement_report["last_payment"]["date"].is_string(),
            "last_payment.date must decode customer_ledger_payments.payment_date (TIMESTAMPTZ) \
             successfully, got: {:?}",
            statement_report["last_payment"]["date"]
        );

        cleanup_ledger_fixture(&pool, ledger_id).await;
        cleanup_ledger_fixture(&pool, void_ledger_id).await;
        cleanup_ledger_fixture(&pool, standalone_ledger_id).await;
        cleanup_booking_fixture(&pool, booking_id, guest_id, room_id, room_type_id).await;
    }

    // -----------------------------------------------------------------
    // 3. Analytics: revenue report allocates a seeded booking across stay dates.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn analytics_revenue_report_allocates_gross_across_stay_nights_and_clips_window() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let guest_id: i64 = 990_201;
        let room_type_id: i64 = 990_401;
        let room_id: i64 = 990_301;
        let booking_id: i64 = 990_101;
        // Far enough in the future that no real dev-seeded data can share this
        // exact check_in_date, so the date-scoped aggregates below are exact.
        let check_in = NaiveDate::from_ymd_opt(2093, 8, 17).unwrap();
        let check_out = NaiveDate::from_ymd_opt(2093, 8, 20).unwrap();
        let total_amount = Decimal::new(10_001, 2); // 100.01 over three nights
        let room_type_name = "AUD990 Room Type";

        cleanup_booking_fixture(&pool, booking_id, guest_id, room_id, room_type_id).await;

        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 2) \
             ON CONFLICT (id) DO UPDATE SET code = EXCLUDED.code, name = EXCLUDED.name, base_price = EXCLUDED.base_price",
        )
        .bind(room_type_id)
        .bind("AUD990RT")
        .bind(room_type_name)
        .bind(Decimal::new(15_000, 2))
        .execute(&pool)
        .await
        .expect("seeding room_types must succeed");

        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'available') \
             ON CONFLICT (id) DO UPDATE SET room_number = EXCLUDED.room_number, room_type_id = EXCLUDED.room_type_id",
        )
        .bind(room_id)
        .bind(format!("AUD{room_id}"))
        .bind(room_type_id)
        .execute(&pool)
        .await
        .expect("seeding rooms must succeed");

        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, 'Aud990', 'Guest') \
             ON CONFLICT (id) DO UPDATE SET nick_name = EXCLUDED.nick_name",
        )
        .bind(guest_id)
        .bind("Aud990 Guest")
        .execute(&pool)
        .await
        .expect("seeding guests must succeed");

        sqlx::query(
            "INSERT INTO bookings ( \
                id, booking_number, guest_id, guest_name, room_id, \
                check_in_date, check_out_date, adults, children, \
                room_rate, subtotal, total_amount, status, payment_status \
             ) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6, $7, 1, 0, $8, $8, $8, 'confirmed', 'unpaid') \
             ON CONFLICT (id) DO UPDATE SET \
                check_in_date = EXCLUDED.check_in_date, \
                check_out_date = EXCLUDED.check_out_date, \
                total_amount = EXCLUDED.total_amount, \
                status = EXCLUDED.status, \
                payment_status = EXCLUDED.payment_status",
        )
        .bind(booking_id)
        .bind(format!("BK-AUD990-{booking_id}"))
        .bind(guest_id)
        .bind("Aud990 Guest")
        .bind(room_id)
        .bind(check_in)
        .bind(check_out)
        .bind(total_amount)
        .execute(&pool)
        .await
        .expect("seeding bookings must succeed");

        let report = analytics_repo::generate_report(
            &pool,
            ReportQuery {
                report_type: "revenue".to_string(),
                start_date: check_in.to_string(),
                end_date: (check_out - Duration::days(1)).to_string(),
                shift: None,
                drawer: None,
                company_name: None,
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await
        .expect("revenue report must succeed");

        assert_eq!(report["total_revenue"].as_f64(), Some(100.01));

        let by_room_type = report["by_room_type"]
            .as_array()
            .expect("by_room_type must be a JSON array");
        assert_eq!(
            by_room_type.len(),
            1,
            "expected exactly the one seeded booking in this scoped window: {by_room_type:?}"
        );
        assert_eq!(by_room_type[0]["room_type"].as_str(), Some(room_type_name));
        assert_eq!(by_room_type[0]["bookings"].as_i64(), Some(1));
        assert_eq!(by_room_type[0]["revenue"].as_f64(), Some(100.01));

        let by_source = report["by_source"]
            .as_array()
            .expect("by_source must be a JSON array");
        assert_eq!(by_source.len(), 1);
        assert_eq!(by_source[0]["source"].as_str(), Some("direct"));
        assert_eq!(by_source[0]["revenue"].as_f64(), Some(100.01));

        let by_payment_status = report["by_payment_status"]
            .as_array()
            .expect("by_payment_status must be a JSON array");
        assert_eq!(by_payment_status.len(), 1);
        assert_eq!(
            by_payment_status[0]["payment_status"].as_str(),
            Some("unpaid")
        );
        assert_eq!(by_payment_status[0]["revenue"].as_f64(), Some(100.01));

        let daily = report["daily"]
            .as_array()
            .expect("daily must be a JSON array");
        assert_eq!(daily.len(), 3);
        assert_eq!(
            daily[0]["date"].as_str(),
            Some(check_in.to_string().as_str())
        );
        assert_eq!(daily[0]["revenue"].as_f64(), Some(33.34));
        assert_eq!(
            daily[1]["date"].as_str(),
            Some((check_out - Duration::days(2)).to_string().as_str())
        );
        assert_eq!(daily[1]["revenue"].as_f64(), Some(33.33));
        assert_eq!(
            daily[2]["date"].as_str(),
            Some((check_out - Duration::days(1)).to_string().as_str())
        );
        assert_eq!(daily[2]["revenue"].as_f64(), Some(33.34));

        // A window containing only the second night still includes that night
        // and only its allocated share of the booking's gross total.
        let second_night = (check_out - Duration::days(2)).to_string();
        let clipped = analytics_repo::generate_report(
            &pool,
            ReportQuery {
                report_type: "revenue".to_string(),
                start_date: second_night.clone(),
                end_date: second_night.clone(),
                shift: None,
                drawer: None,
                company_name: None,
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await
        .expect("clipped stay-date revenue report must succeed");
        assert_eq!(clipped["total_revenue"].as_f64(), Some(33.33));
        assert_eq!(clipped["daily"].as_array().unwrap().len(), 1);
        assert_eq!(
            clipped["daily"][0]["date"].as_str(),
            Some(second_night.as_str())
        );
        assert_eq!(clipped["daily"][0]["revenue"].as_f64(), Some(33.33));

        // Same-day hourly bookings produce one date row and conserve the full
        // gross total without creating a zero-night division.
        sqlx::query("UPDATE bookings SET check_out_date = check_in_date WHERE id = $1")
            .bind(booking_id)
            .execute(&pool)
            .await
            .expect("convert fixture to same-day hourly stay");
        let same_day = check_in.to_string();
        let hourly = analytics_repo::generate_report(
            &pool,
            ReportQuery {
                report_type: "revenue".to_string(),
                start_date: same_day.clone(),
                end_date: same_day.clone(),
                shift: None,
                drawer: None,
                company_name: None,
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await
        .expect("same-day hourly revenue report must succeed");
        assert_eq!(hourly["total_revenue"].as_f64(), Some(100.01));
        assert_eq!(hourly["daily"].as_array().unwrap().len(), 1);
        assert_eq!(hourly["daily"][0]["revenue"].as_f64(), Some(100.01));

        cleanup_booking_fixture(&pool, booking_id, guest_id, room_id, room_type_id).await;
    }

    // -----------------------------------------------------------------
    // 4. Night audit: run closes a business date; a non-forced rerun is
    //    rejected, a forced rerun cleanly resets and reposts.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn night_audit_run_rejects_rerun_without_force_and_force_reruns_cleanly() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let user_id = 990_002;
        // Far enough in the future to guarantee no overlapping real bookings
        // and no pre-existing completed audit run for this date.
        let audit_date = NaiveDate::from_ymd_opt(2094, 2, 2).unwrap();

        async fn cleanup(pool: &PgPool, user_id: i64, audit_date: NaiveDate) {
            let _ = night_audit_service::reset_audit(pool, audit_date).await;
            sqlx::query(
                "DELETE FROM audit_logs WHERE resource_type = 'night_audit' AND user_id = $1",
            )
            .bind(user_id)
            .execute(pool)
            .await
            .unwrap();
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(&pool, user_id, audit_date).await;
        upsert_actor(&pool, user_id, "aud990_night_audit_actor").await;

        // run_night_audit() ends with a WHERE-less `UPDATE rooms SET
        // last_posted_status = status, last_posted_date = p_audit_date`, and
        // reset_audit() never undoes it — snapshot every room's last_posted_*
        // pair now so this test can restore the shared dev DB afterwards
        // instead of leaving the fictitious 2094 date stamped table-wide
        // (adversarial-review finding, 2026-07-26).
        let prior_room_postings: Vec<(i64, Option<String>, Option<NaiveDate>)> =
            sqlx::query_as("SELECT id, last_posted_status, last_posted_date FROM rooms")
                .fetch_all(&pool)
                .await
                .unwrap();

        let preview_before = night_audit_service::preview(&pool, audit_date)
            .await
            .expect("preview must succeed before any run exists for this date");
        assert!(preview_before.can_run);
        assert!(!preview_before.already_run);

        let first = night_audit_service::run(
            &pool,
            user_id,
            RunNightAuditRequest {
                audit_date: audit_date.to_string(),
                notes: Some("aud990 first run".to_string()),
                force: false,
                force_reason: None,
                sweep_no_shows: false,
            },
        )
        .await
        .expect("the first run for a fresh, unposted date must succeed");
        assert!(first.success);
        assert_eq!(first.audit_run.audit_date, audit_date);
        assert_eq!(first.audit_run.status, "completed");

        assert!(
            night_audit_service::is_audit_completed(&pool, audit_date).await,
            "the audit date must be marked completed after a successful run"
        );

        let second = night_audit_service::run(
            &pool,
            user_id,
            RunNightAuditRequest {
                audit_date: audit_date.to_string(),
                notes: None,
                force: false,
                force_reason: None,
                sweep_no_shows: false,
            },
        )
        .await;
        match second {
            Err(ApiError::BadRequest(message)) => {
                assert!(
                    message.to_lowercase().contains("already completed"),
                    "unexpected rejection message: {message}"
                );
            }
            other => {
                panic!("expected a BadRequest rejection for a repeat non-forced run, got {other:?}")
            }
        }

        let third = night_audit_service::run(
            &pool,
            user_id,
            RunNightAuditRequest {
                audit_date: audit_date.to_string(),
                notes: Some("aud990 forced rerun".to_string()),
                force: true,
                force_reason: None,
                sweep_no_shows: false,
            },
        )
        .await
        .expect("a forced rerun must reset the prior run and repost cleanly");
        assert!(third.success);
        assert_eq!(third.audit_run.status, "completed");

        // Restore the pre-test last_posted_* values captured above.
        for (room_id, status, date) in prior_room_postings {
            sqlx::query(
                "UPDATE rooms SET last_posted_status = $1, last_posted_date = $2 WHERE id = $3",
            )
            .bind(status)
            .bind(date)
            .bind(room_id)
            .execute(&pool)
            .await
            .unwrap();
        }

        cleanup(&pool, user_id, audit_date).await;
    }

    // -----------------------------------------------------------------
    // Regression: a deposit must appear in the night audit journal exactly
    // once, under a line that says it is a deposit.
    //
    // Deposits live in `payments` (payment_type='deposit') AND are mirrored
    // onto `bookings.deposit_amount`. The journal read both sources without
    // knowing they were the same money: the payment surfaced inside the
    // tender's section (a bare "Cash" line, indistinguishable from a bill
    // settlement) and the mirror surfaced again as a `Deposit` entry on the
    // arrival night -- debiting one deposit twice. Measured on 2026-08-19 in
    // dev: RM400 of keycard deposits counted twice across 8 bookings.
    //
    // The mirror is now a fallback that only fires when the booking has no
    // completed deposit payment at all, which is the whole pre-2026-09-12
    // population (2,290 bookings on production carry a mirror with no payment
    // row behind it -- blanking those would erase the deposit line from every
    // reprinted historical report). Fixture ids use the free `990_x07/x08`
    // slots in this file's documented ranges.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn night_audit_journal_labels_deposits_and_never_debits_one_twice() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let guest_id: i64 = 990_207;
        let room_type_id: i64 = 990_407;
        let paid_room_id: i64 = 990_307;
        let mirror_room_id: i64 = 990_308;
        let paid_booking_id: i64 = 990_107;
        let mirror_booking_id: i64 = 990_108;
        // Far enough in the future that no real dev-seeded booking or audit
        // run can share this date, so the entries below are the only ones
        // these two bookings contribute.
        let audit_date = NaiveDate::from_ymd_opt(2093, 9, 15).unwrap();
        let check_out = NaiveDate::from_ymd_opt(2093, 9, 17).unwrap();
        let paid_deposit = Decimal::new(5_000, 2); // 50.00, backed by a payment
        let mirror_deposit = Decimal::new(7_500, 2); // 75.00, mirror only
        let paid_booking_number = format!("BK-AUD990-{paid_booking_id}");
        let mirror_booking_number = format!("BK-AUD990-{mirror_booking_id}");

        async fn cleanup(
            pool: &PgPool,
            bookings: [i64; 2],
            guest_id: i64,
            rooms: [i64; 2],
            room_type_id: i64,
        ) {
            for booking_id in bookings {
                sqlx::query("DELETE FROM night_audit_posted_nights WHERE booking_id = $1")
                    .bind(booking_id)
                    .execute(pool)
                    .await
                    .unwrap();
                sqlx::query("DELETE FROM payments WHERE booking_id = $1")
                    .bind(booking_id)
                    .execute(pool)
                    .await
                    .unwrap();
            }
            // Not `cleanup_booking_fixture`: that helper owns one room per
            // room_type per guest, and these two bookings share both, so it
            // would drop the room_type while the second room still points at
            // it. Delete the whole set in FK order instead.
            for booking_id in bookings {
                sqlx::query("DELETE FROM bookings WHERE id = $1")
                    .bind(booking_id)
                    .execute(pool)
                    .await
                    .unwrap();
            }
            for room_id in rooms {
                // `trg_sync_room_status_booking` writes these behind the test's
                // back and neither FK cascades.
                sqlx::query("DELETE FROM room_status_change_log WHERE room_id = $1")
                    .bind(room_id)
                    .execute(pool)
                    .await
                    .unwrap();
                sqlx::query("DELETE FROM room_events WHERE room_id = $1")
                    .bind(room_id)
                    .execute(pool)
                    .await
                    .unwrap();
                sqlx::query("DELETE FROM rooms WHERE id = $1")
                    .bind(room_id)
                    .execute(pool)
                    .await
                    .unwrap();
            }
            sqlx::query("DELETE FROM room_types WHERE id = $1")
                .bind(room_type_id)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("DELETE FROM guests WHERE id = $1")
                .bind(guest_id)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(
            &pool,
            [paid_booking_id, mirror_booking_id],
            guest_id,
            [paid_room_id, mirror_room_id],
            room_type_id,
        )
        .await;

        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) \
             OVERRIDING SYSTEM VALUE VALUES ($1, 'AUD990DP', 'AUD990 Deposit Room Type', $2, 2) \
             ON CONFLICT (id) DO UPDATE SET base_price = EXCLUDED.base_price",
        )
        .bind(room_type_id)
        .bind(Decimal::new(10_000, 2))
        .execute(&pool)
        .await
        .expect("seeding room_types must succeed");

        for room_id in [paid_room_id, mirror_room_id] {
            sqlx::query(
                "INSERT INTO rooms (id, room_number, room_type_id, status) \
                 OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'occupied') \
                 ON CONFLICT (id) DO UPDATE SET room_type_id = EXCLUDED.room_type_id",
            )
            .bind(room_id)
            .bind(format!("AUD{room_id}"))
            .bind(room_type_id)
            .execute(&pool)
            .await
            .expect("seeding rooms must succeed");
        }

        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name) \
             OVERRIDING SYSTEM VALUE VALUES ($1, 'Aud990 Deposit Guest', 'Aud990', 'Guest') \
             ON CONFLICT (id) DO UPDATE SET nick_name = EXCLUDED.nick_name",
        )
        .bind(guest_id)
        .execute(&pool)
        .await
        .expect("seeding guests must succeed");

        for (booking_id, room_id, deposit) in [
            (paid_booking_id, paid_room_id, paid_deposit),
            (mirror_booking_id, mirror_room_id, mirror_deposit),
        ] {
            sqlx::query(
                "INSERT INTO bookings ( \
                    id, booking_number, guest_id, guest_name, room_id, \
                    check_in_date, check_out_date, adults, children, \
                    room_rate, subtotal, total_amount, status, payment_status, \
                    payment_method, deposit_paid, deposit_amount \
                 ) \
                 OVERRIDING SYSTEM VALUE \
                 VALUES ($1, $2, $3, 'Aud990 Guest', $4, $5, $6, 1, 0, $7, $7, $7, \
                         'checked_in', 'unpaid', 'cash', true, $8) \
                 ON CONFLICT (id) DO UPDATE SET \
                    check_in_date = EXCLUDED.check_in_date, \
                    check_out_date = EXCLUDED.check_out_date, \
                    status = EXCLUDED.status, \
                    deposit_amount = EXCLUDED.deposit_amount",
            )
            .bind(booking_id)
            .bind(format!("BK-AUD990-{booking_id}"))
            .bind(guest_id)
            .bind(room_id)
            .bind(audit_date)
            .bind(check_out)
            .bind(Decimal::new(10_000, 2))
            .bind(deposit)
            .execute(&pool)
            .await
            .expect("seeding bookings must succeed");
        }

        // Only the first booking gets a real deposit payment. `created_at` is
        // pinned to noon of the audit date IN THE HOTEL'S TIMEZONE, because
        // the journal buckets payments by `(created_at AT TIME ZONE <hotel
        // tz>)::date` and this suite must not depend on the box's own zone.
        sqlx::query(
            "INSERT INTO payments \
                (booking_id, amount, payment_method, payment_type, status, notes, created_at) \
             VALUES ($1, $2, 'cash', 'deposit', 'completed', 'Keycard deposit', \
                     (($3::date + time '12:00') AT TIME ZONE \
                      COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC')))",
        )
        .bind(paid_booking_id)
        .bind(paid_deposit)
        .bind(audit_date)
        .execute(&pool)
        .await
        .expect("seeding the deposit payment must succeed");

        // Asserted against BOTH journal sources: the pending preview reads
        // live bookings, the posted report reads night_audit_posted_nights.
        // The fix had to land in both or one of the two views keeps
        // double-counting.
        fn assert_deposits_are_labeled_and_counted_once(
            sections: &[hotel_app_be::models::JournalSection],
            paid_booking_number: &str,
            mirror_booking_number: &str,
            paid_deposit: Decimal,
            mirror_deposit: Decimal,
            view: &str,
        ) {
            let entries_for = |booking: &str| -> Vec<(String, Decimal, Decimal)> {
                sections
                    .iter()
                    .flat_map(|s| {
                        s.entries
                            .iter()
                            .filter(|e| e.booking_number == booking)
                            .map(|e| (s.display_name.clone(), e.debit, e.credit))
                    })
                    .collect()
            };

            let paid = entries_for(paid_booking_number);
            let paid_debits: Vec<&(String, Decimal, Decimal)> = paid
                .iter()
                .filter(|(_, debit, _)| *debit > Decimal::ZERO)
                .collect();
            assert_eq!(
                paid_debits.len(),
                1,
                "[{view}] a payment-backed deposit must be debited exactly once, got {paid_debits:?}"
            );
            assert_eq!(
                paid_debits[0].0, "Deposit (Cash)",
                "[{view}] the deposit line must name itself a deposit, not just the tender"
            );
            assert_eq!(
                paid_debits[0].1, paid_deposit,
                "[{view}] wrong deposit amount"
            );

            let mirror = entries_for(mirror_booking_number);
            let mirror_debits: Vec<&(String, Decimal, Decimal)> = mirror
                .iter()
                .filter(|(_, debit, _)| *debit > Decimal::ZERO)
                .collect();
            assert_eq!(
                mirror_debits.len(),
                1,
                "[{view}] a legacy mirror-only deposit must still be reported once, got {mirror_debits:?}"
            );
            assert_eq!(
                mirror_debits[0].0, "Deposit",
                "[{view}] the mirror fallback keeps the plain Deposit section"
            );
            assert_eq!(
                mirror_debits[0].1, mirror_deposit,
                "[{view}] wrong fallback deposit amount"
            );
        }

        let preview = night_audit_repo::generate_journal_sections(&pool, audit_date, false).await;
        assert_deposits_are_labeled_and_counted_once(
            &preview,
            &paid_booking_number,
            &mirror_booking_number,
            paid_deposit,
            mirror_deposit,
            "preview",
        );

        for (booking_id, room_rate) in [
            (paid_booking_id, Decimal::new(10_000, 2)),
            (mirror_booking_id, Decimal::new(10_000, 2)),
        ] {
            sqlx::query(
                "INSERT INTO night_audit_posted_nights \
                    (booking_id, audit_date, room_rate, room_charge, service_tax, total_posted) \
                 VALUES ($1, $2, $3, $3, 0, $3)",
            )
            .bind(booking_id)
            .bind(audit_date)
            .bind(room_rate)
            .execute(&pool)
            .await
            .expect("seeding posted nights must succeed");
        }

        let posted = night_audit_repo::generate_journal_sections(&pool, audit_date, true).await;
        assert_deposits_are_labeled_and_counted_once(
            &posted,
            &paid_booking_number,
            &mirror_booking_number,
            paid_deposit,
            mirror_deposit,
            "posted",
        );

        cleanup(
            &pool,
            [paid_booking_id, mirror_booking_id],
            guest_id,
            [paid_room_id, mirror_room_id],
            room_type_id,
        )
        .await;
    }

    // -----------------------------------------------------------------
    // 5. System settings: create a scratch key, update it through the
    //    service, read back, then remove the scratch key entirely.
    //    Deliberately never touches a real/pre-existing setting (esp. not
    //    `timezone`).
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn system_setting_round_trips_through_the_service_and_is_cleaned_up() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let user_id = 990_003;
        let key = "aud990_test_setting";

        async fn cleanup(pool: &PgPool, user_id: i64, key: &str) {
            sqlx::query("DELETE FROM system_settings WHERE key = $1")
                .bind(key)
                .execute(pool)
                .await
                .unwrap();
            // `update_system_setting` now writes an audit row. The FK is
            // ON DELETE SET NULL, so deleting the actor would orphan it rather
            // than block -- scope by user_id first, while it is still set, so a
            // real `system_setting` entry is never touched.
            sqlx::query(
                "DELETE FROM audit_logs WHERE user_id = $1 AND resource_type = 'system_setting'",
            )
            .bind(user_id)
            .execute(pool)
            .await
            .unwrap();
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(&pool, user_id, key).await;
        upsert_actor(&pool, user_id, "aud990_settings_actor").await;

        SettingsRepository::upsert(
            &pool,
            key,
            "original-value",
            Some("aud990 scratch setting -- safe to delete"),
            Some("aud990"),
        )
        .await
        .expect("creating the scratch setting must succeed");

        let updated = settings_service::update_system_setting(
            &pool,
            key,
            SystemSettingUpdate {
                value: "updated-value".to_string(),
            },
            user_id,
        )
        .await
        .expect("updating an existing setting through the service must succeed");
        assert_eq!(updated.key, key);
        assert_eq!(updated.value, "updated-value");

        let read_back = settings_service::get_setting_value(&pool, key)
            .await
            .expect("reading the setting back must succeed");
        assert_eq!(read_back, "updated-value");

        // A settings change is a privileged mutation, and `system_settings`
        // records only `updated_by`/`updated_at` -- without this row there is no
        // record of what the value used to be.
        let (action, resource_id, details) =
            sqlx::query_as::<_, (String, Option<i64>, serde_json::Value)>(
                "SELECT action, resource_id, details FROM audit_logs \
             WHERE user_id = $1 AND resource_type = 'system_setting' \
             ORDER BY created_at DESC LIMIT 1",
            )
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("updating a setting must write exactly one system_setting audit row");

        assert_eq!(action, "settings_changed");
        assert_eq!(resource_id, Some(updated.id));
        assert_eq!(details["key"], key);
        assert_eq!(details["old_value"], "original-value");
        assert_eq!(details["new_value"], "updated-value");

        cleanup(&pool, user_id, key).await;

        let after_cleanup = SettingsRepository::find_by_key(&pool, key)
            .await
            .expect("find_by_key must not error for a missing key");
        assert!(
            after_cleanup.is_none(),
            "the scratch setting must not outlive the test"
        );
    }

    // -----------------------------------------------------------------
    // 5b. Settings reset restores the recorded default and the `security`
    //     category requires settings:manage over plain settings:update.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn settings_reset_and_security_category_guard() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let user_id = 990_004;
        let scratch_key = "aud990_reset_setting";
        let security_key = "aud990_security_setting";

        async fn cleanup(pool: &PgPool, user_id: i64) {
            sqlx::query(
                "DELETE FROM system_settings WHERE key IN \
                 ('aud990_reset_setting', 'aud990_security_setting')",
            )
            .execute(pool)
            .await
            .unwrap();
            sqlx::query(
                "DELETE FROM audit_logs WHERE user_id = $1 AND resource_type = 'system_setting'",
            )
            .bind(user_id)
            .execute(pool)
            .await
            .unwrap();
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(user_id)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(&pool, user_id).await;
        upsert_actor(&pool, user_id, "aud990_reset_actor").await;
        SettingsRepository::upsert(
            &pool,
            scratch_key,
            "current-value",
            Some("aud990 scratch reset setting -- safe to delete"),
            Some("aud990"),
        )
        .await
        .expect("creating the scratch setting must succeed");
        SettingsRepository::upsert(
            &pool,
            security_key,
            "5",
            Some("aud990 scratch security-category setting -- safe to delete"),
            Some("security"),
        )
        .await
        .expect("creating the security scratch setting must succeed");

        // The full projection now includes metadata columns.
        let loaded = SettingsRepository::find_by_key(&pool, scratch_key)
            .await
            .expect("find_by_key must succeed")
            .expect("the scratch setting must exist");
        assert_eq!(loaded.value_type.as_deref(), Some("string"));
        assert!(!loaded.is_public);

        // Reset of a missing key is a NotFound, not a silent no-op.
        let missing =
            settings_service::reset_system_setting(&pool, "aud990_missing", user_id).await;
        assert!(matches!(missing, Err(ApiError::NotFound(_))));

        // `security` keys require settings:manage; this actor holds nothing, so
        // the category check alone must deny. Non-security keys only need the
        // route-level settings:update the service does not re-check.
        let denied = settings_service::update_system_setting(
            &pool,
            security_key,
            SystemSettingUpdate {
                value: "9".to_string(),
            },
            user_id,
        )
        .await;
        assert!(matches!(denied, Err(ApiError::Forbidden(_))));
        let denied_reset =
            settings_service::reset_system_setting(&pool, security_key, user_id).await;
        assert!(matches!(denied_reset, Err(ApiError::Forbidden(_))));

        // Happy path depends on whether this database has default_value
        // (baseline-only change until its patch is registered). Both branches
        // are the honest contract: reset restores the default, or refuses
        // cleanly when no default was recorded.
        let has_default_column: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM information_schema.columns \
             WHERE table_name = 'system_settings' AND column_name = 'default_value')",
        )
        .fetch_one(&pool)
        .await
        .expect("the column check must succeed");
        if has_default_column {
            sqlx::query(
                "UPDATE system_settings SET default_value = 'seeded-default' WHERE key = $1",
            )
            .bind(scratch_key)
            .execute(&pool)
            .await
            .unwrap();
            settings_service::update_system_setting(
                &pool,
                scratch_key,
                SystemSettingUpdate {
                    value: "changed-again".to_string(),
                },
                user_id,
            )
            .await
            .expect("updating a non-security setting must succeed");

            let reset = settings_service::reset_system_setting(&pool, scratch_key, user_id)
                .await
                .expect("resetting a key with a recorded default must succeed");
            assert_eq!(reset.value, "seeded-default");

            let action: String = sqlx::query_scalar(
                "SELECT action FROM audit_logs WHERE user_id = $1 \
                 AND resource_type = 'system_setting' ORDER BY created_at DESC LIMIT 1",
            )
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .expect("a reset must write an audit row");
            assert_eq!(action, "settings_reset");
        } else {
            let refused = settings_service::reset_system_setting(&pool, scratch_key, user_id).await;
            assert!(matches!(refused, Err(ApiError::BadRequest(_))));
        }

        cleanup(&pool, user_id).await;
    }

    // -----------------------------------------------------------------
    // 6. Global search: a seeded invoice is returned by the ledger search
    //    repository with the expected title/subtitle shape.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn global_search_ledgers_returns_seeded_invoice_hit() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let ledger_id: i64 = 990_511;
        let company_name = "AUD990 Search Co";
        let invoice_number = "aud990-inv-search-511";

        cleanup_ledger_fixture(&pool, ledger_id).await;

        sqlx::query(
            "INSERT INTO customer_ledgers (id, company_name, description, expense_type, amount, invoice_number) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (id) DO UPDATE SET \
                company_name = EXCLUDED.company_name, \
                description = EXCLUDED.description, \
                expense_type = EXCLUDED.expense_type, \
                amount = EXCLUDED.amount, \
                invoice_number = EXCLUDED.invoice_number",
        )
        .bind(ledger_id)
        .bind(company_name)
        .bind("aud990 search fixture")
        .bind("aud990_expense")
        .bind(Decimal::new(10_000, 2))
        .bind(invoice_number)
        .execute(&pool)
        .await
        .expect("seeding the search ledger fixture must succeed");

        let pattern = format!("%{invoice_number}%");
        let hits = SearchRepository::search_ledgers(&pool, &pattern, 10)
            .await
            .expect("search_ledgers must succeed");

        let hit = hits
            .iter()
            .find(|hit| hit.id == ledger_id)
            .unwrap_or_else(|| {
                panic!("the seeded ledger must appear in the search results: {hits:?}")
            });
        assert_eq!(hit.title, invoice_number);
        assert!(
            hit.subtitle.contains(company_name),
            "subtitle should mention the company name, got: {}",
            hit.subtitle
        );
        assert!(hit.route.contains(&ledger_id.to_string()));

        cleanup_ledger_fixture(&pool, ledger_id).await;
    }

    // -----------------------------------------------------------------
    // 7. Booking channels: create / update / deactivate round trip.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn booking_channel_create_update_deactivate_round_trip() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let name = "AUD990 Test Channel";
        // Any real user id satisfies the audit-log FK; fall back to 0 (the
        // audit write is non-fatal if it cannot be attributed).
        let user_id: i64 = sqlx::query_scalar("SELECT id FROM users ORDER BY id LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap_or(0);

        async fn cleanup(pool: &PgPool, name: &str) {
            sqlx::query("DELETE FROM booking_channels WHERE name = $1")
                .bind(name)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(&pool, name).await;

        let created = booking_channels_service::create(
            &pool,
            user_id,
            BookingChannelInput {
                name: name.to_string(),
                channel_type: Some("ota".to_string()),
                default_commission_type: Some("percentage".to_string()),
                default_commission_value: Some(Decimal::new(1_000, 2)), // 10.00%
                default_commission_scope: Some("per_booking".to_string()),
                is_active: Some(true),
                abbreviation: Some("OTA".to_string()),
                code: Some("ota-x".to_string()),
                integration_mode: Some("manual".to_string()),
            },
        )
        .await
        .expect("creating a booking channel must succeed");
        assert_eq!(created.name, name);
        assert_eq!(created.channel_type, "ota");
        assert_eq!(created.default_commission_value, Decimal::new(1_000, 2));
        assert!(created.is_active);

        let updated = booking_channels_service::update(
            &pool,
            created.id,
            user_id,
            BookingChannelUpdate {
                name: None,
                channel_type: None,
                default_commission_type: None,
                default_commission_value: Some(Decimal::new(1_500, 2)), // 15.00%
                default_commission_scope: None,
                is_active: None,
                abbreviation: None,
                code: None,
                integration_mode: None,
            },
        )
        .await
        .expect("updating the booking channel must succeed");
        assert_eq!(updated.default_commission_value, Decimal::new(1_500, 2));
        assert_eq!(
            updated.channel_type, "ota",
            "fields left unspecified in the update must be preserved from the current row"
        );

        let deactivated = booking_channels_service::deactivate(&pool, created.id, user_id)
            .await
            .expect("deactivating the booking channel must succeed");
        assert!(!deactivated.is_active);
        assert_eq!(
            deactivated.default_commission_value,
            Decimal::new(1_500, 2),
            "deactivate must only flip is_active, not reset other fields"
        );

        cleanup(&pool, name).await;
    }

    // City-ledger receipts (bank transfer / cash) must journal under the
    // tender account, with a same-day City Ledger AR credit, and must show
    // up in shift collections + live payment-status (not stale "unpaid").
    #[tokio::test]
    async fn ledger_receipts_journal_under_tender_and_feed_live_reports() {
        let Some(pool) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 990_012;
        let booking_id = 990_112;
        let guest_id = 990_212;
        let room_id = 990_312;
        let room_type_id = 990_412;
        let ledger_id = 990_520;
        let payment_id = 990_521;
        let company_name = "Aud990 Tender Co";
        let invoice_number = "INV-AUD990-TENDER";
        let payment_ref = "MYIT-AUD990-1";
        let check_in = NaiveDate::from_ymd_opt(2031, 6, 10).unwrap();
        let check_out = NaiveDate::from_ymd_opt(2031, 6, 11).unwrap();
        let payment_day = NaiveDate::from_ymd_opt(2031, 6, 15).unwrap();
        let amount = Decimal::new(209_000, 2); // 2,090.00

        async fn cleanup(
            pool: &PgPool,
            actor_id: i64,
            booking_id: i64,
            guest_id: i64,
            room_id: i64,
            room_type_id: i64,
            ledger_id: i64,
        ) {
            sqlx::query("DELETE FROM customer_ledger_payments WHERE ledger_id = $1")
                .bind(ledger_id)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("DELETE FROM customer_ledgers WHERE id = $1")
                .bind(ledger_id)
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("DELETE FROM invoices WHERE booking_id = $1 OR invoice_number = 'INV-AUD990-TENDER'")
                .bind(booking_id)
                .execute(pool)
                .await
                .unwrap();
            cleanup_booking_fixture(pool, booking_id, guest_id, room_id, room_type_id).await;
            sqlx::query("DELETE FROM users WHERE id = $1")
                .bind(actor_id)
                .execute(pool)
                .await
                .unwrap();
        }

        cleanup(
            &pool,
            actor_id,
            booking_id,
            guest_id,
            room_id,
            room_type_id,
            ledger_id,
        )
        .await;
        upsert_actor(&pool, actor_id, "aud990_tender").await;

        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 2) \
             ON CONFLICT (id) DO UPDATE SET code = EXCLUDED.code, name = EXCLUDED.name, base_price = EXCLUDED.base_price",
        )
        .bind(room_type_id)
        .bind("AUD990T")
        .bind("Aud990 Tender Type")
        .bind(amount)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'available') \
             ON CONFLICT (id) DO UPDATE SET room_number = EXCLUDED.room_number, room_type_id = EXCLUDED.room_type_id, status = 'available'",
        )
        .bind(room_id)
        .bind("AUD990T")
        .bind(room_type_id)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, 'Aud990', 'Tender Guest') \
             ON CONFLICT (id) DO UPDATE SET nick_name = EXCLUDED.nick_name",
        )
        .bind(guest_id)
        .bind("Aud990 Tender Guest")
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO bookings ( \
                id, booking_number, guest_id, guest_name, room_id, \
                check_in_date, check_out_date, adults, children, \
                room_rate, subtotal, total_amount, status, payment_status, payment_method, company_name \
             ) \
             OVERRIDING SYSTEM VALUE VALUES \
             ($1, $2, $3, $4, $5, $6, $7, 1, 0, $8, $8, $8, 'checked_out', 'unpaid', 'Cash', $9) \
             ON CONFLICT (id) DO UPDATE SET \
                check_in_date = EXCLUDED.check_in_date, \
                check_out_date = EXCLUDED.check_out_date, \
                status = EXCLUDED.status, \
                payment_status = 'unpaid', \
                payment_method = 'Cash', \
                total_amount = EXCLUDED.total_amount, \
                company_name = EXCLUDED.company_name",
        )
        .bind(booking_id)
        .bind(format!("BK-AUD990-TENDER-{booking_id}"))
        .bind(guest_id)
        .bind("Aud990 Tender Guest")
        .bind(room_id)
        .bind(check_in)
        .bind(check_out)
        .bind(amount)
        .bind(company_name)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO customer_ledgers \
                (id, company_name, description, expense_type, amount, status, paid_amount, \
                 invoice_number, booking_id, post_type, folio_type, payment_method, room_number) \
             OVERRIDING SYSTEM VALUE \
             VALUES ($1, $2, $3, $4, $5, 'paid', $5, $6, $7, 'room_charge', 'city_ledger', 'bank_transfer', 'AUD990T') \
             ON CONFLICT (id) DO UPDATE SET \
                company_name = EXCLUDED.company_name, \
                amount = EXCLUDED.amount, \
                status = 'paid', \
                paid_amount = EXCLUDED.paid_amount, \
                invoice_number = EXCLUDED.invoice_number, \
                booking_id = EXCLUDED.booking_id, \
                post_type = 'room_charge', \
                folio_type = 'city_ledger', \
                payment_method = 'bank_transfer', \
                void_at = NULL",
        )
        .bind(ledger_id)
        .bind(company_name)
        .bind("aud990 tender journal fixture")
        .bind("aud990_expense")
        .bind(amount)
        .bind(invoice_number)
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO customer_ledger_payments \
                (id, ledger_id, payment_amount, payment_method, payment_reference, payment_date) \
             OVERRIDING SYSTEM VALUE \
             VALUES ( \
                $1, $2, $3, 'bank_transfer', $4, \
                ($5::date + time '12:00') AT TIME ZONE COALESCE( \
                    (SELECT NULLIF(BTRIM(value), '') FROM system_settings WHERE key = 'timezone'), \
                    'UTC' \
                ) \
             ) \
             ON CONFLICT (id) DO UPDATE SET \
                ledger_id = EXCLUDED.ledger_id, \
                payment_amount = EXCLUDED.payment_amount, \
                payment_method = EXCLUDED.payment_method, \
                payment_reference = EXCLUDED.payment_reference, \
                payment_date = EXCLUDED.payment_date",
        )
        .bind(payment_id)
        .bind(ledger_id)
        .bind(amount)
        .bind(payment_ref)
        .bind(payment_day)
        .execute(&pool)
        .await
        .unwrap();

        let journal = night_audit_repo::generate_journal_sections(&pool, payment_day, false).await;
        let bank = journal
            .iter()
            .find(|section| section.display_name == "Bank Transfer")
            .unwrap_or_else(|| panic!("expected a Bank Transfer section, got {journal:?}"));
        assert_eq!(bank.total_debit, amount);
        assert_eq!(bank.total_credit, Decimal::ZERO);
        let bank_entry = bank
            .entries
            .iter()
            .find(|entry| entry.booking_number == company_name)
            .expect("bank transfer line must name the company");
        let memo = bank_entry.description.as_deref().unwrap_or("");
        assert!(memo.contains(company_name), "memo {memo:?}");
        assert!(memo.contains(invoice_number), "memo {memo:?}");
        assert!(memo.contains(payment_ref), "memo {memo:?}");

        let city = journal
            .iter()
            .find(|section| section.entry_type == "city_ledger")
            .unwrap_or_else(|| panic!("expected a City Ledger AR credit section, got {journal:?}"));
        assert_eq!(city.total_credit, amount);
        assert_eq!(city.total_debit, Decimal::ZERO);
        assert!(
            city.entries
                .iter()
                .all(|entry| entry.debit == Decimal::ZERO),
            "ledger receipts must not debit the City Ledger collection bucket"
        );

        let payment_day_s = payment_day.to_string();
        let check_in_s = check_in.to_string();

        let shift_pay = analytics_repo::generate_report(
            &pool,
            ReportQuery {
                report_type: "shift_report".to_string(),
                start_date: payment_day_s.clone(),
                end_date: payment_day_s.clone(),
                shift: None,
                drawer: None,
                company_name: None,
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await
        .expect("shift report on the payment date must succeed");
        let collections = shift_pay["collections"]
            .as_array()
            .or_else(|| shift_pay["by_payment_method"].as_array())
            .expect("shift report must include collections");
        let bank_collection = collections.iter().find(|row| {
            row["method"].as_str() == Some("Bank Transfer")
                && json_decimal(&row["amount"]) == amount
        });
        assert!(
            bank_collection.is_some(),
            "26-Nov-style bank receipt must appear in payment-day collections, got {collections:?}"
        );

        let shift_stay = analytics_repo::generate_report(
            &pool,
            ReportQuery {
                report_type: "shift_report".to_string(),
                start_date: check_in_s.clone(),
                end_date: check_in_s.clone(),
                shift: None,
                drawer: None,
                company_name: None,
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await
        .expect("shift report on the stay date must succeed");
        let stays = shift_stay["payments"].as_array().expect("stay list");
        let stay = stays
            .iter()
            .find(|row| {
                row["booking_number"].as_str() == Some(&format!("BK-AUD990-TENDER-{booking_id}"))
            })
            .expect("company stay must still list on the check-in date");
        assert_eq!(stay["payment_status"].as_str(), Some("paid"));
        let method = stay["payment_method"].as_str().unwrap_or_default();
        assert!(
            method.eq_ignore_ascii_case("bank_transfer"),
            "stay list must show the ledger tender, got {method:?}"
        );

        let status_report = analytics_repo::generate_report(
            &pool,
            ReportQuery {
                report_type: "payment_status".to_string(),
                start_date: check_in_s.clone(),
                end_date: check_in_s,
                shift: None,
                drawer: None,
                company_name: None,
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await
        .expect("payment status report must succeed");
        let by_status = status_report["by_status"].as_array().expect("by_status");
        let unpaid = by_status.iter().find(|row| {
            row["payment_status"].as_str() == Some("unpaid")
                && row["count"].as_i64().unwrap_or(0) > 0
        });
        // This fixture must be counted as paid, not leftover unpaid.
        let paid_row = by_status
            .iter()
            .find(|row| row["payment_status"].as_str() == Some("paid"))
            .expect("paid bucket must exist for the settled ledger stay");
        assert!(paid_row["count"].as_i64().unwrap_or(0) >= 1);
        let _ = unpaid;

        let journal_report = analytics_repo::generate_report(
            &pool,
            ReportQuery {
                report_type: "general_journal".to_string(),
                start_date: payment_day_s.clone(),
                end_date: payment_day_s,
                shift: None,
                drawer: None,
                company_name: None,
                booking_channel_id: None,
                booking_channel: None,
                platform_name: None,
                booking_status: None,
                posted_status: None,
                room_type: None,
            },
        )
        .await
        .expect("general journal must succeed");
        let sections = journal_report["sections"]
            .as_array()
            .expect("general journal sections");
        let city_section = sections
            .iter()
            .find(|section| section["name"].as_str() == Some("City Ledger"))
            .expect("City Ledger section");
        assert_eq!(json_decimal(&city_section["total_debit"]), amount);
        assert_eq!(json_decimal(&city_section["total_credit"]), amount);

        cleanup(
            &pool,
            actor_id,
            booking_id,
            guest_id,
            room_id,
            room_type_id,
            ledger_id,
        )
        .await;
    }
}
