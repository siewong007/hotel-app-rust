//! Characterization tests for the five previously-uncovered ledger mutation
//! functions: `void_ledger`, `create_ledger_reversal`, `update_ledger_payment`,
//! `delete_ledger_payment`, `update_customer_ledger`.
//!
//! Business logic lives in `src/repositories/ledger.rs`; `src/services/ledgers.rs`
//! is a thin passthrough that additionally sanitizes free text and writes an
//! `audit_logs` row per mutation. All tests here call through the SERVICE
//! layer (not the repository directly) so both of those get exercised.
//!
//! Requires `DATABASE_URL` (PostgreSQL); tests skip gracefully without it,
//! the same convention as `tests/ledger_service.rs` / `tests/booking_service.rs`.
//!
//! Fixture IDs: this file's exclusive block is 940_100-940_199. The only
//! fixed ids created are `users` rows (one actor per test fn, never reused -
//! checked with `grep -n "940_1" tests/*.rs` before writing this file).
//! `customer_ledgers`/`customer_ledger_payments` rows are always
//! auto-generated (IDENTITY columns) and scoped for cleanup by a
//! test-specific `company_name` (e.g. "Lgr940 Void Co"), mirroring
//! `cleanup_ledgers_by_company` in `tests/ledger_service.rs`. Receipt numbers
//! are prefixed `LGR940-RCT-` so they cannot collide with any other test
//! file's rows in the shared, persistent dev database, and stale rows from a
//! prior run of THIS file are removed by the same company-scoped cleanup
//! that runs at the start of every test (proving idempotency on rerun).
//!
//! Summary regressions distinguish signed charges from collected payments:
//! reversal rows carry synthetic paid amounts, not additional cash receipts.

#![allow(clippy::unwrap_used)]

fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

mod postgres_tests {
    use chrono::Utc;
    use hotel_app_be::core::error::ApiError;
    use hotel_app_be::models::{
        CustomerLedgerCreateRequest, CustomerLedgerPaymentRequest, CustomerLedgerUpdateRequest,
        LedgerReversalRequest, LedgerVoidRequest, UpdateLedgerPaymentRequest,
    };
    use hotel_app_be::modules::ledgers::service as ledgers;
    use rust_decimal::Decimal;
    use sqlx::{PgPool, postgres::PgPoolOptions};
    use std::str::FromStr;

    async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!(
                    "Skipping PostgreSQL ledger-characterization test because DATABASE_URL is not set"
                );
                return None;
            }
        };
        let guard = super::pg_serial_lock().lock_owned().await;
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
        Some((pool, guard))
    }

    /// Upserts a single test actor `users` row (FK target for
    /// `created_by`/`updated_by`/`void_by`/`processed_by`). `services::ledgers`
    /// does not itself call `check_permission` (RBAC for this domain is
    /// gated at the routes layer only - see `src/routes/ledgers.rs`), so no
    /// roles/permissions need to be granted to exercise the service functions
    /// directly.
    async fn ensure_test_actor(pool: &PgPool, actor_id: i64) {
        sqlx::query(
            "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 'staff', true, true) \
             ON CONFLICT (id) DO UPDATE SET \
                 username = EXCLUDED.username, email = EXCLUDED.email, full_name = EXCLUDED.full_name, \
                 is_active = true, is_verified = true",
        )
        .bind(actor_id)
        .bind(format!("lgr940_actor_{actor_id}"))
        .bind(format!("lgr940-actor-{actor_id}@hotel.local"))
        .bind(format!("Ledger Char Test Actor {actor_id}"))
        .execute(pool)
        .await
        .unwrap();
    }

    /// Deletes every `customer_ledger_payments`/`audit_logs`/`customer_ledgers`
    /// row for a given `company_name` (children before parents; audit rows
    /// before the ledger row they reference is deleted). Safe to call whether
    /// or not any rows exist - used both to reset state at the start of a
    /// test (idempotency on rerun) and to clean up at the end.
    async fn cleanup_ledger_fixture(pool: &PgPool, company_name: &str) {
        sqlx::query(
            "DELETE FROM customer_ledger_payments WHERE ledger_id IN \
             (SELECT id FROM customer_ledgers WHERE company_name = $1)",
        )
        .bind(company_name)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "DELETE FROM audit_logs WHERE resource_type = 'customer_ledger' AND resource_id IN \
             (SELECT id FROM customer_ledgers WHERE company_name = $1)",
        )
        .bind(company_name)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM customer_ledgers WHERE company_name = $1")
            .bind(company_name)
            .execute(pool)
            .await
            .unwrap();
    }

    /// Deletes the single fixture `users` row created by `ensure_test_actor`.
    /// Must run only AFTER every `customer_ledgers` row that references it
    /// (`created_by`/`updated_by`/`void_by`) has already been deleted by
    /// `cleanup_ledger_fixture` for every company name the test used, or the
    /// delete is a silent no-op against a still-referenced row. Uses `.ok()`
    /// (not `.unwrap()`, mirroring `tests/payment_characterization.rs`'s
    /// `cleanup`) so a residual reference never turns fixture teardown into a
    /// test failure.
    async fn cleanup_actor(pool: &PgPool, actor_id: i64) {
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(actor_id)
            .execute(pool)
            .await
            .ok();
    }

    async fn count_audit_logs(pool: &PgPool, action: &str, resource_id: i64) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs \
             WHERE action = $1 AND resource_type = 'customer_ledger' AND resource_id = $2",
        )
        .bind(action)
        .bind(resource_id)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    /// A standalone (no booking/guest) customer-ledger create request with
    /// every optional field `None` except the three the caller supplies.
    /// `due_date` is a fixed future date so `create_customer_ledger` does not
    /// need to look up `companies.payment_terms_days` / `hotel_today`.
    fn standalone_ledger_request(
        company_name: &str,
        description: &str,
        amount: f64,
    ) -> CustomerLedgerCreateRequest {
        CustomerLedgerCreateRequest {
            company_name: company_name.to_string(),
            company_registration_number: None,
            contact_person: None,
            contact_email: None,
            contact_phone: None,
            billing_address_line1: None,
            billing_city: None,
            billing_state: None,
            billing_postal_code: None,
            billing_country: None,
            description: description.to_string(),
            expense_type: "miscellaneous".to_string(),
            amount,
            currency: None,
            booking_id: None,
            guest_id: None,
            invoice_date: None,
            due_date: Some("2031-01-01".to_string()),
            notes: None,
            internal_notes: None,
            folio_type: None,
            transaction_type: None,
            post_type: None,
            department_code: None,
            transaction_code: None,
            room_number: None,
            posting_date: None,
            transaction_date: None,
            reference_number: None,
            tax_amount: None,
            service_charge: None,
        }
    }

    fn payment_request(amount: f64, receipt_number: &str) -> CustomerLedgerPaymentRequest {
        CustomerLedgerPaymentRequest {
            payment_amount: amount,
            payment_method: "cash".to_string(),
            payment_reference: None,
            receipt_number: Some(receipt_number.to_string()),
            receipt_file_url: None,
            notes: None,
            payment_date: None,
            idempotency_key: format!("ledger-characterization-{receipt_number}"),
        }
    }

    /// All-`None` `CustomerLedgerUpdateRequest`, so each test only spells out
    /// the fields it actually changes via `..empty_ledger_update()`.
    fn empty_ledger_update() -> CustomerLedgerUpdateRequest {
        CustomerLedgerUpdateRequest {
            company_name: None,
            company_registration_number: None,
            contact_person: None,
            contact_email: None,
            contact_phone: None,
            billing_address_line1: None,
            billing_city: None,
            billing_state: None,
            billing_postal_code: None,
            billing_country: None,
            description: None,
            expense_type: None,
            amount: None,
            currency: None,
            status: None,
            invoice_date: None,
            due_date: None,
            notes: None,
            internal_notes: None,
            post_type: None,
            department_code: None,
            transaction_code: None,
            room_number: None,
            reference_number: None,
            tax_amount: None,
            service_charge: None,
        }
    }

    // -----------------------------------------------------------------
    // create_ledger_payment: status recompute boundaries
    // (pending -> partial -> paid, including the `new_total_paid >= total`
    // boundary case) plus the `customer_ledger_created`/`ledger_payment_created`
    // audit rows.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_ledger_lifecycle_status_recompute_boundaries() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_100;
        let company_name = "Lgr940 Lifecycle Co";

        ensure_test_actor(&pool, actor_id).await;
        cleanup_ledger_fixture(&pool, company_name).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 lifecycle charge", 500.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        assert_eq!(ledger.amount, Decimal::new(50_000, 2));
        assert_eq!(ledger.paid_amount, Decimal::ZERO);
        assert_eq!(ledger.balance_due, Decimal::new(50_000, 2));
        assert_eq!(ledger.status, "pending");
        assert_eq!(
            count_audit_logs(&pool, "customer_ledger_created", ledger.id).await,
            1,
            "create_customer_ledger should write one audit_logs row"
        );

        ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(200.0, "LGR940-RCT-100-1"),
        )
        .await
        .expect("first partial payment should succeed");

        let mid = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .unwrap();
        assert_eq!(mid.paid_amount, Decimal::new(20_000, 2));
        assert_eq!(mid.balance_due, Decimal::new(30_000, 2));
        assert_eq!(mid.status, "partial", "partial boundary: 0 < paid < total");

        ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(300.0, "LGR940-RCT-100-2"),
        )
        .await
        .expect("final payment exactly settling the ledger should succeed");

        let settled = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .unwrap();
        assert_eq!(settled.paid_amount, Decimal::new(50_000, 2));
        assert_eq!(settled.balance_due, Decimal::ZERO);
        assert_eq!(
            settled.status, "paid",
            "paid boundary: new_total_paid >= total_amount exactly"
        );

        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_created", ledger.id).await,
            2,
            "create_ledger_payment should write one audit_logs row per call"
        );

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // -----------------------------------------------------------------
    // update_ledger_payment: changing an existing payment's amount re-syncs
    // the parent ledger's paid_amount/status, both downward-into-partial and
    // back up to the exact paid boundary.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_update_ledger_payment_resyncs_parent_ledger() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_101;
        let company_name = "Lgr940 UpdatePayment Co";

        ensure_test_actor(&pool, actor_id).await;
        cleanup_ledger_fixture(&pool, company_name).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 update-payment charge", 500.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        let payment1 = ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(200.0, "LGR940-RCT-101-1"),
        )
        .await
        .expect("first payment should succeed");
        let payment2 = ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(100.0, "LGR940-RCT-101-2"),
        )
        .await
        .expect("second payment should succeed");
        // Model two historical payments created before idempotency metadata existed.
        sqlx::query(
            "UPDATE customer_ledger_payments SET idempotency_key = NULL, \
             idempotency_fingerprint = NULL WHERE id IN ($1, $2)",
        )
        .bind(payment1.id)
        .bind(payment2.id)
        .execute(&pool)
        .await
        .unwrap();

        let before = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .unwrap();
        assert_eq!(before.paid_amount, Decimal::new(30_000, 2));
        assert_eq!(before.status, "partial");

        // Raise payment1 200 -> 350: new total paid = 350 + 100 = 450 (still < 500).
        let updated1 = ledgers::update_ledger_payment(
            &pool,
            ledger.id,
            payment1.id,
            actor_id,
            UpdateLedgerPaymentRequest {
                payment_date: "2031-02-01".to_string(),
                payment_amount: Some(350.0),
                payment_method: None,
                payment_reference: None,
                notes: None,
            },
        )
        .await
        .expect("raising a payment amount within the outstanding balance should succeed");
        assert_eq!(updated1.payment_amount, Decimal::new(35_000, 2));

        let mid = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .unwrap();
        assert_eq!(mid.paid_amount, Decimal::new(45_000, 2));
        assert_eq!(mid.status, "partial", "450 < 500 stays partial");

        // Raise payment2 100 -> 150: new total paid = 350 + 150 = 500 exactly.
        ledgers::update_ledger_payment(
            &pool,
            ledger.id,
            payment2.id,
            actor_id,
            UpdateLedgerPaymentRequest {
                payment_date: "2031-02-01".to_string(),
                payment_amount: Some(150.0),
                payment_method: None,
                payment_reference: None,
                notes: None,
            },
        )
        .await
        .expect("raising a payment to exactly settle the ledger should succeed");

        let after = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .unwrap();
        assert_eq!(after.paid_amount, Decimal::new(50_000, 2));
        assert_eq!(
            after.status, "paid",
            "paid boundary reached via a payment update"
        );

        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_updated", ledger.id).await,
            2,
            "update_ledger_payment should write one audit_logs row per call"
        );

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // -----------------------------------------------------------------
    // delete_ledger_payment: removing a payment re-syncs the parent ledger
    // downward, including all the way back to "pending" at zero.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_delete_ledger_payment_resyncs_parent_downward() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_102;
        let company_name = "Lgr940 DeletePayment Co";

        ensure_test_actor(&pool, actor_id).await;
        cleanup_ledger_fixture(&pool, company_name).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 delete-payment charge", 500.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        let payment1 = ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(300.0, "LGR940-RCT-102-1"),
        )
        .await
        .expect("first payment should succeed");
        let payment2 = ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(200.0, "LGR940-RCT-102-2"),
        )
        .await
        .expect("second payment should succeed");
        // Model two historical payments created before idempotency metadata existed.
        sqlx::query(
            "UPDATE customer_ledger_payments SET idempotency_key = NULL, \
             idempotency_fingerprint = NULL WHERE id IN ($1, $2)",
        )
        .bind(payment1.id)
        .bind(payment2.id)
        .execute(&pool)
        .await
        .unwrap();

        let fully_paid = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .unwrap();
        assert_eq!(fully_paid.status, "paid");

        ledgers::delete_ledger_payment(&pool, ledger.id, payment2.id, actor_id)
            .await
            .expect("deleting a payment should succeed");

        let partial = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .unwrap();
        assert_eq!(partial.paid_amount, Decimal::new(30_000, 2));
        assert_eq!(partial.status, "partial", "300 < 500 drops back to partial");

        ledgers::delete_ledger_payment(&pool, ledger.id, payment1.id, actor_id)
            .await
            .expect("deleting the last remaining payment should succeed");

        let empty = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .unwrap();
        assert_eq!(empty.paid_amount, Decimal::ZERO);
        assert_eq!(
            empty.status, "pending",
            "zero paid boundary drops back to pending"
        );

        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_deleted", ledger.id).await,
            2,
            "delete_ledger_payment should write one audit_logs row per call"
        );

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // -----------------------------------------------------------------
    // create_ledger_reversal: inserts an opposite-transaction-type sibling
    // with the original_transaction_id back-pointer and the "REVERSAL: "
    // description prefix, and refuses to reverse a reversal.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_create_ledger_reversal_sibling_and_double_reversal_refusal() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_103;
        let company_name = "Lgr940 Reversal Co";

        ensure_test_actor(&pool, actor_id).await;
        cleanup_ledger_fixture(&pool, company_name).await;

        let original = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 reversal original charge", 400.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");
        // transaction_type was not supplied -> repository default is 'debit'.
        assert_eq!(original.transaction_type.as_deref(), Some("debit"));
        assert_eq!(original.is_reversal, Some(false));

        let reversal = ledgers::create_ledger_reversal(
            &pool,
            original.id,
            actor_id,
            LedgerReversalRequest {
                reason: "Lgr940 test reversal reason".to_string(),
                notes: None,
            },
        )
        .await
        .expect("reversing a non-reversal ledger entry should succeed");

        assert_eq!(
            reversal.transaction_type.as_deref(),
            Some("credit"),
            "reversal must carry the opposite transaction_type of the original"
        );
        assert_eq!(reversal.original_transaction_id, Some(original.id));
        assert_eq!(reversal.is_reversal, Some(true));
        assert_eq!(
            reversal.description,
            format!("REVERSAL: {}", original.description)
        );
        assert_eq!(reversal.amount, original.amount);
        // Reversal settlement is synthetic and must not count as collected cash.
        assert_eq!(reversal.paid_amount, original.amount);
        assert_eq!(reversal.status, "paid");
        assert_eq!(
            reversal.reversal_reason.as_deref(),
            Some("Lgr940 test reversal reason")
        );

        assert_eq!(
            count_audit_logs(&pool, "customer_ledger_reversed", original.id).await,
            1,
            "create_ledger_reversal should write one audit_logs row against the ORIGINAL ledger id"
        );

        let double_reversal = ledgers::create_ledger_reversal(
            &pool,
            reversal.id,
            actor_id,
            LedgerReversalRequest {
                reason: "Lgr940 attempted double reversal".to_string(),
                notes: None,
            },
        )
        .await;
        assert!(
            double_reversal.is_err(),
            "reversing an already-reversal entry must be refused"
        );
        assert!(
            double_reversal
                .unwrap_err()
                .to_string()
                .contains("Cannot reverse a reversal"),
            "error message should explain why the reversal was refused"
        );

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // -----------------------------------------------------------------
    // Reversing an unpaid charge cancels it without inventing collected cash.
    // Compare deltas because the summary covers the entire database.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_create_ledger_reversal_nets_to_zero_in_summary() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_108;
        let company_name = "Lgr940 ReversalNet Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;

        let baseline = ledgers::get_ledger_summary(&pool)
            .await
            .expect("get_ledger_summary should succeed");
        let baseline_amount =
            Decimal::from_str(baseline["total_amount"].as_str().unwrap()).unwrap();
        let baseline_paid = Decimal::from_str(baseline["total_paid"].as_str().unwrap()).unwrap();
        let baseline_outstanding =
            Decimal::from_str(baseline["total_outstanding"].as_str().unwrap()).unwrap();

        let original = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 reversal-net original charge", 400.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        ledgers::create_ledger_reversal(
            &pool,
            original.id,
            actor_id,
            LedgerReversalRequest {
                reason: "Lgr940 reversal-net test reason".to_string(),
                notes: None,
            },
        )
        .await
        .expect("reversing a non-reversal ledger entry should succeed");

        let after = ledgers::get_ledger_summary(&pool)
            .await
            .expect("get_ledger_summary should succeed");
        let after_amount = Decimal::from_str(after["total_amount"].as_str().unwrap()).unwrap();
        let after_paid = Decimal::from_str(after["total_paid"].as_str().unwrap()).unwrap();
        let after_outstanding =
            Decimal::from_str(after["total_outstanding"].as_str().unwrap()).unwrap();

        // Tear down before assertions so a failure does not leak fixture rows.
        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;

        assert_eq!(
            after_amount, baseline_amount,
            "a fully reversed charge must not change total_amount: baseline {baseline_amount}, got {after_amount}"
        );
        assert_eq!(
            after_paid, baseline_paid,
            "a self-paid reversal must not invent collected cash: baseline {baseline_paid}, got {after_paid}"
        );
        assert_eq!(
            after_outstanding, baseline_outstanding,
            "a fully reversed charge must leave outstanding balance unchanged: baseline {baseline_outstanding}, got {after_outstanding}"
        );
    }

    #[tokio::test]
    async fn postgres_summary_distinguishes_signed_charges_and_real_collections() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_120;
        let company_name = "Lgr940 SignedSummary Co";
        cleanup_ledger_fixture(&pool, company_name).await;
        ensure_test_actor(&pool, actor_id).await;
        // Each independent 400-unit charge uses hand-derived expected totals.
        for (index, (transaction_type, payment, reverse, expected)) in [
            ("debit", 150.0, false, [400, 150, 250]),
            ("debit", 150.0, true, [0, 150, -150]),
            ("debit", 400.0, true, [0, 400, -400]),
            ("credit", 0.0, false, [-400, 0, -400]),
            ("credit", 0.0, true, [0, 0, 0]),
        ]
        .into_iter()
        .enumerate()
        {
            let baseline = ledgers::get_ledger_summary(&pool).await.unwrap();
            let mut request = standalone_ledger_request(company_name, "Summary charge", 400.0);
            request.transaction_type = Some(transaction_type.into());
            let ledger = ledgers::create_customer_ledger(&pool, actor_id, request)
                .await
                .unwrap();
            if payment > 0.0 {
                ledgers::create_ledger_payment(
                    &pool,
                    ledger.id,
                    actor_id,
                    payment_request(payment, &format!("LGR940-RCT-SIGNED-SUMMARY-{index}")),
                )
                .await
                .unwrap();
            }
            if reverse {
                ledgers::create_ledger_reversal(
                    &pool,
                    ledger.id,
                    actor_id,
                    LedgerReversalRequest {
                        reason: "Cancel charge, retain actual receipt".into(),
                        notes: None,
                    },
                )
                .await
                .unwrap();
            }
            let after = ledgers::get_ledger_summary(&pool).await.unwrap();
            cleanup_ledger_fixture(&pool, company_name).await;
            for (field, delta) in ["total_amount", "total_paid", "total_outstanding"]
                .into_iter()
                .zip(expected)
            {
                assert_eq!(
                    Decimal::from_str(after[field].as_str().unwrap()).unwrap()
                        - Decimal::from_str(baseline[field].as_str().unwrap()).unwrap(),
                    Decimal::from(delta),
                    "case {index}: {field}"
                );
            }
        }
        cleanup_actor(&pool, actor_id).await;
    }

    // -----------------------------------------------------------------
    // void_ledger: stamps void_at/void_by/void_reason and refuses a double
    // void, on a ledger with zero payments collected (correct, unambiguous
    // behavior today; the paid_amount > 0 case is covered separately below).
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_void_ledger_stamps_fields_and_refuses_double_void() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_104;
        let company_name = "Lgr940 Void Co";

        ensure_test_actor(&pool, actor_id).await;
        cleanup_ledger_fixture(&pool, company_name).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 void charge", 250.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");
        assert_eq!(ledger.paid_amount, Decimal::ZERO);

        let before_void = Utc::now();
        let voided = ledgers::void_ledger(
            &pool,
            ledger.id,
            actor_id,
            LedgerVoidRequest {
                reason: "Lgr940 void test reason".to_string(),
            },
        )
        .await
        .expect("voiding an unpaid, non-voided ledger should succeed");

        assert_eq!(voided.status, "void");
        assert_eq!(voided.void_by, Some(actor_id));
        assert_eq!(
            voided.void_reason.as_deref(),
            Some("Lgr940 void test reason")
        );
        let void_at = voided.void_at.expect("void_at should be stamped");
        let after_void = Utc::now();
        let clock_tolerance = chrono::Duration::seconds(1);
        assert!(
            void_at >= before_void - clock_tolerance && void_at <= after_void + clock_tolerance,
            "void_at should decode as a sane, recent UTC instant; before={before_void:?}, void_at={void_at:?}, after={after_void:?}"
        );

        assert_eq!(
            count_audit_logs(&pool, "customer_ledger_voided", ledger.id).await,
            1,
            "void_ledger should write one audit_logs row"
        );

        let double_void = ledgers::void_ledger(
            &pool,
            ledger.id,
            actor_id,
            LedgerVoidRequest {
                reason: "Lgr940 attempted double void".to_string(),
            },
        )
        .await;
        assert!(
            double_void.is_err(),
            "voiding an already-voided ledger must be refused"
        );
        assert!(
            double_void
                .unwrap_err()
                .to_string()
                .contains("already voided"),
            "error message should explain why the void was refused"
        );

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // -----------------------------------------------------------------
    // update_customer_ledger: ordinary field edits apply, updated_by is
    // stamped, and a request with no fields set is rejected.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_update_customer_ledger_ordinary_field_edits() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_105;
        let original_company_name = "Lgr940 Update Co";
        let renamed_company_name = "Lgr940 Update Co Renamed";

        ensure_test_actor(&pool, actor_id).await;
        cleanup_ledger_fixture(&pool, original_company_name).await;
        cleanup_ledger_fixture(&pool, renamed_company_name).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(original_company_name, "Lgr940 original desc", 100.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        let updated = ledgers::update_customer_ledger(
            &pool,
            ledger.id,
            actor_id,
            CustomerLedgerUpdateRequest {
                company_name: Some(renamed_company_name.to_string()),
                description: Some("Lgr940 updated desc".to_string()),
                notes: Some("Lgr940 updated notes".to_string()),
                amount: Some(150.0),
                ..empty_ledger_update()
            },
        )
        .await
        .expect("an ordinary field-edit update should succeed");

        assert_eq!(updated.company_name, renamed_company_name);
        assert_eq!(updated.description, "Lgr940 updated desc");
        assert_eq!(updated.notes.as_deref(), Some("Lgr940 updated notes"));
        assert_eq!(updated.amount, Decimal::new(15_000, 2));
        assert_eq!(updated.updated_by, Some(actor_id));
        assert_eq!(
            updated.status, "pending",
            "editing unrelated fields must not change status"
        );

        assert_eq!(
            count_audit_logs(&pool, "customer_ledger_updated", ledger.id).await,
            1,
            "update_customer_ledger should write one audit_logs row"
        );

        cleanup_ledger_fixture(&pool, original_company_name).await;
        cleanup_ledger_fixture(&pool, renamed_company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // -----------------------------------------------------------------
    // update_customer_ledger: an all-`None` request must be refused without
    // touching audit fields or writing an audit-log entry.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_update_customer_ledger_refuses_an_empty_request() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_110;
        let company_name = "Lgr940 EmptyUpdate Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 empty-update charge", 100.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        let empty_update =
            ledgers::update_customer_ledger(&pool, ledger.id, actor_id, empty_ledger_update())
                .await;
        let audit_rows = count_audit_logs(&pool, "customer_ledger_updated", ledger.id).await;

        // Clean up before asserting so a regression cannot leak fixtures into
        // the shared, persistent dev database.
        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;

        let err = empty_update.expect_err(
            "an update request with every field None must be refused, not silently applied",
        );
        assert!(
            err.to_string().contains("No fields to update"),
            "the rejection should say no fields were supplied, got: {err}"
        );
        assert_eq!(
            audit_rows, 0,
            "a refused empty update must not write an audit_logs row"
        );
    }

    // -----------------------------------------------------------------
    // update_customer_ledger: the ledger accounting fields must actually
    // persist. Every one of these was accepted by the API and then silently
    // discarded — no SET clause, no bind, no error — so a client PATCHing
    // tax_amount got a 200 and an unchanged row (silent money loss).
    //
    // Also pins the derived `net_amount`: it is populated only by the
    // `generate_folio_number` BEFORE INSERT trigger, so without an explicit
    // recompute in the UPDATE it keeps its creation-time value and drifts away
    // from amount/tax_amount/service_charge.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_update_customer_ledger_persists_accounting_fields() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_109;
        let company_name = "Lgr940 AccountingFields Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            CustomerLedgerCreateRequest {
                tax_amount: Some(10.0),
                service_charge: Some(5.0),
                ..standalone_ledger_request(company_name, "Lgr940 accounting charge", 200.0)
            },
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        // Every service call runs FIRST and its result is captured as plain
        // data; cleanup happens before any assertion, because the accounting
        // assertions below are expected to panic until the fix lands and a
        // panic must not leak fixtures into the shared, persistent dev DB.
        let baseline_net_amount = ledger.net_amount;

        let updated = ledgers::update_customer_ledger(
            &pool,
            ledger.id,
            actor_id,
            CustomerLedgerUpdateRequest {
                post_type: Some("laundry".to_string()),
                department_code: Some("HK".to_string()),
                transaction_code: Some("TXN-940-109".to_string()),
                room_number: Some("1204".to_string()),
                reference_number: Some("REF-940-109".to_string()),
                tax_amount: Some(20.0),
                service_charge: Some(8.0),
                ..empty_ledger_update()
            },
        )
        .await
        .expect("updating the ledger accounting fields should succeed");

        // Changing ONLY `amount` must also recompute net_amount, using the
        // tax/service values already stored on the row (20 and 8). This is the
        // case where the derived clause reads the untouched columns' old
        // values rather than a bound parameter.
        let reamounted = ledgers::update_customer_ledger(
            &pool,
            ledger.id,
            actor_id,
            CustomerLedgerUpdateRequest {
                amount: Some(300.0),
                ..empty_ledger_update()
            },
        )
        .await
        .expect("updating only the amount should succeed");

        // An unrelated edit must NOT disturb the derived total.
        let renamed = ledgers::update_customer_ledger(
            &pool,
            ledger.id,
            actor_id,
            CustomerLedgerUpdateRequest {
                notes: Some("Lgr940 accounting notes".to_string()),
                ..empty_ledger_update()
            },
        )
        .await
        .expect("editing notes should succeed");

        // `post_type` is constrained by the `valid_post_type` CHECK; an unknown
        // value must be a 400 from the service layer, not a database 500.
        let bad_post_type = ledgers::update_customer_ledger(
            &pool,
            ledger.id,
            actor_id,
            CustomerLedgerUpdateRequest {
                post_type: Some("not_a_real_post_type".to_string()),
                ..empty_ledger_update()
            },
        )
        .await;

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;

        // Baseline: the BEFORE INSERT trigger computed net_amount = 200 - 10 - 5.
        assert_eq!(
            baseline_net_amount,
            Some(Decimal::new(18_500, 2)),
            "the BEFORE INSERT trigger should seed net_amount from amount/tax/service"
        );

        // These mutable accounting fields must all persist rather than being
        // accepted and silently discarded.
        assert_eq!(updated.post_type.as_deref(), Some("laundry"));
        assert_eq!(updated.department_code.as_deref(), Some("HK"));
        assert_eq!(updated.transaction_code.as_deref(), Some("TXN-940-109"));
        assert_eq!(updated.room_number.as_deref(), Some("1204"));
        assert_eq!(updated.reference_number.as_deref(), Some("REF-940-109"));
        assert_eq!(
            updated.tax_amount,
            Some(Decimal::new(2_000, 2)),
            "tax_amount is a money field and must not be silently discarded"
        );
        assert_eq!(
            updated.service_charge,
            Some(Decimal::new(800, 2)),
            "service_charge is a money field and must not be silently discarded"
        );
        assert_eq!(
            updated.net_amount,
            Some(Decimal::new(17_200, 2)),
            "net_amount must be recomputed as 200 - 20 - 8 when tax/service change"
        );

        assert_eq!(reamounted.amount, Decimal::new(30_000, 2));
        assert_eq!(
            reamounted.tax_amount,
            Some(Decimal::new(2_000, 2)),
            "an amount-only update must leave tax_amount untouched"
        );
        assert_eq!(
            reamounted.net_amount,
            Some(Decimal::new(27_200, 2)),
            "net_amount must be recomputed as 300 - 20 - 8 when only amount changes"
        );

        assert_eq!(
            renamed.net_amount,
            Some(Decimal::new(27_200, 2)),
            "an edit that touches none of amount/tax/service must leave net_amount alone"
        );

        let err = bad_post_type
            .expect_err("an unknown post_type must be rejected rather than hitting the CHECK");
        assert!(
            matches!(err, ApiError::BadRequest(_)),
            "an unknown post_type should be a 400 BadRequest, got: {err:?}"
        );
    }

    // -----------------------------------------------------------------
    // DECIDED-CORRECT, NOT YET IMPLEMENTED: void_ledger must refuse to void
    // a ledger that has collected payments (paid_amount > 0), because
    // get_ledger_summary excludes void rows entirely and the collected money
    // would otherwise vanish from all outstanding/collected totals.
    // Currently void_ledger (repositories/ledger.rs:935) does not check
    // paid_amount at all and will happily void a partially/fully paid ledger
    // -- do not assert that as correct. See docs/ongoing-dev.md task #19
    // "Block voiding a ledger that has collected payments".
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_void_ledger_refuses_when_paid_amount_positive() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_106;
        let company_name = "Lgr940 VoidPaid Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 void-paid charge", 500.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(100.0, "LGR940-RCT-106-1"),
        )
        .await
        .expect("partial payment should succeed");

        let result = ledgers::void_ledger(
            &pool,
            ledger.id,
            actor_id,
            LedgerVoidRequest {
                reason: "Lgr940 attempted void of a paid ledger".to_string(),
            },
        )
        .await;

        // Clean up before asserting so a regression cannot leak fixtures into
        // the shared, persistent database.
        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;

        let err = result.expect_err(
            "voiding a ledger with paid_amount > 0 must be refused so collected money \
             cannot disappear from get_ledger_summary",
        );
        assert!(
            err.to_string().to_lowercase().contains("paid"),
            "error message should explain the void was refused because payments were already collected: {err}"
        );
    }

    // -----------------------------------------------------------------
    // DECIDED-CORRECT, NOT YET IMPLEMENTED: update_customer_ledger (gated at
    // the route layer by `ledgers:update`, not `ledgers:void`) must refuse a
    // request that sets status = 'void', because that path never stamps
    // void_at/void_by/void_reason. Currently
    // update_customer_ledger (repositories/ledger.rs:479) applies status
    // unconditionally -- do not assert that as correct. See
    // docs/ongoing-dev.md task #11 "Stop update_customer_ledger from voiding
    // without the void permission".
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_update_customer_ledger_refuses_status_void() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_107;
        let company_name = "Lgr940 UpdateVoid Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 update-void charge", 300.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        let result = ledgers::update_customer_ledger(
            &pool,
            ledger.id,
            actor_id,
            CustomerLedgerUpdateRequest {
                status: Some("void".to_string()),
                ..empty_ledger_update()
            },
        )
        .await;

        // Clean up before asserting so a regression cannot leak fixtures into
        // the shared, persistent database.
        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;

        assert!(
            result.is_err(),
            "update_customer_ledger must refuse status='void' - only void_ledger may void, \
             and only after stamping void_at/void_by/void_reason"
        );
    }

    // -----------------------------------------------------------------
    // update_customer_ledger writes the `status` column alone: it inserts no
    // customer_ledger_payments row and never touches paid_amount. A hand-set
    // 'paid' therefore left balance_due positive while the stored column made
    // delete_customer_ledger refuse the row forever and reported it settled to
    // anything filtering on raw `status`. 'paid' must be earned by a payment.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_update_customer_ledger_refuses_status_paid_while_balance_outstanding() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_111;
        let company_name = "Lgr940 UpdatePaid Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 update-paid charge", 400.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        // Partially paid: 100 of 400, so 300 is still outstanding.
        ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(100.0, "LGR940-RCT-111-1"),
        )
        .await
        .expect("partial payment should succeed");

        let result = ledgers::update_customer_ledger(
            &pool,
            ledger.id,
            actor_id,
            CustomerLedgerUpdateRequest {
                status: Some("paid".to_string()),
                ..empty_ledger_update()
            },
        )
        .await;

        let after = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .expect("ledger should still be readable after the refused update");

        // Clean up before asserting so a regression cannot leak fixtures into
        // the shared, persistent database.
        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;

        let err = result.expect_err(
            "update_customer_ledger must refuse status='paid' while a balance is outstanding - \
             it records no payment and no payment date, so 'paid' would be a bare label",
        );
        assert!(
            err.to_string().to_lowercase().contains("outstanding"),
            "error message should name the outstanding balance as the reason: {err}"
        );
        assert_eq!(
            after.status, "partial",
            "the refused update must leave the derived status untouched"
        );
        assert_eq!(
            after.balance_due,
            Decimal::new(30_000, 2),
            "the refused update must not move paid_amount/balance_due"
        );
    }

    // -----------------------------------------------------------------
    // The guard above blocks only the unearned transition. Once payments cover
    // the full amount, create_ledger_payment has already derived 'paid', and
    // an update echoing that value back (e.g. while editing notes) must pass.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_update_customer_ledger_allows_status_paid_once_fully_settled() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_112;
        let company_name = "Lgr940 UpdatePaidOk Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;

        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 update-paid-ok charge", 400.0),
        )
        .await
        .expect("creating a standalone customer ledger should succeed");

        ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(400.0, "LGR940-RCT-112-1"),
        )
        .await
        .expect("full payment should succeed");

        let result = ledgers::update_customer_ledger(
            &pool,
            ledger.id,
            actor_id,
            CustomerLedgerUpdateRequest {
                status: Some("paid".to_string()),
                notes: Some("settled in full".to_string()),
                ..empty_ledger_update()
            },
        )
        .await;

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;

        let updated = result.expect(
            "update_customer_ledger must accept status='paid' once payments cover the amount",
        );
        assert_eq!(updated.status, "paid");
        assert_eq!(updated.balance_due, Decimal::ZERO);
    }

    fn company_payment_request(
        ledger_ids: Vec<i64>,
        payment_amount: f64,
        idempotency_key: &str,
    ) -> hotel_app_be::models::CompanyLedgerPaymentRequest {
        hotel_app_be::models::CompanyLedgerPaymentRequest {
            ledger_ids,
            payment_amount,
            payment_method: "bank_transfer".to_string(),
            payment_reference: Some("LGR940-BATCH-REF".to_string()),
            receipt_number: Some("LGR940-BATCH-RCT".to_string()),
            notes: Some("batch settlement".to_string()),
            payment_date: Some("2032-02-03".to_string()),
            idempotency_key: idempotency_key.to_string(),
        }
    }

    async fn payment_count(pool: &PgPool, ledger_id: i64) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM customer_ledger_payments WHERE ledger_id = $1")
            .bind(ledger_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn install_ledger_payment_insert_delay(pool: &PgPool) {
        remove_ledger_payment_insert_delay(pool).await;
        sqlx::query(
            r#"
            CREATE FUNCTION ledger_characterization_delay_insert()
            RETURNS trigger
            LANGUAGE plpgsql
            AS $$
            BEGIN
                PERFORM pg_sleep(0.25);
                RETURN NEW;
            END;
            $$
            "#,
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TRIGGER ledger_characterization_delay_insert \
             BEFORE INSERT ON customer_ledger_payments FOR EACH ROW \
             EXECUTE FUNCTION ledger_characterization_delay_insert()",
        )
        .execute(pool)
        .await
        .unwrap();
    }

    async fn remove_ledger_payment_insert_delay(pool: &PgPool) {
        sqlx::query("DROP TRIGGER IF EXISTS ledger_characterization_delay_insert ON customer_ledger_payments")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DROP FUNCTION IF EXISTS ledger_characterization_delay_insert()")
            .execute(pool)
            .await
            .unwrap();
    }

    async fn install_fail_second_batch_insert(
        pool: &PgPool,
        first_ledger_id: i64,
        second_ledger_id: i64,
    ) {
        remove_fail_second_batch_insert(pool).await;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"
            CREATE FUNCTION ledger_characterization_fail_second_batch_insert()
            RETURNS trigger
            LANGUAGE plpgsql
            AS $$
            BEGIN
                IF (SELECT COUNT(*) FROM customer_ledger_payments
                    WHERE ledger_id IN ({first_ledger_id}, {second_ledger_id})) > 0 THEN
                    RAISE EXCEPTION 'forced task-4 batch insert failure';
                END IF;
                RETURN NEW;
            END;
            $$
            "#,
        )))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TRIGGER ledger_characterization_fail_second_batch_insert \
             BEFORE INSERT ON customer_ledger_payments FOR EACH ROW \
             EXECUTE FUNCTION ledger_characterization_fail_second_batch_insert()",
        )
        .execute(pool)
        .await
        .unwrap();
    }

    async fn remove_fail_second_batch_insert(pool: &PgPool) {
        sqlx::query("DROP TRIGGER IF EXISTS ledger_characterization_fail_second_batch_insert ON customer_ledger_payments")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DROP FUNCTION IF EXISTS ledger_characterization_fail_second_batch_insert()")
            .execute(pool)
            .await
            .unwrap();
    }

    // -----------------------------------------------------------------
    // Task 4: the ledger parent lock must serialize retries, while a persisted
    // key/fingerprint distinguishes an exact retry from each material change.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_ledger_payment_replays_exact_retries_conflicts_on_every_material_change_and_allows_installments()
     {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_113;
        let company_name = "Lgr940 Payment Replay Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;
        let concurrent_ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 concurrent retry", 500.0),
        )
        .await
        .unwrap();
        let concurrent_request = || CustomerLedgerPaymentRequest {
            payment_amount: 200.0,
            payment_method: "cash".to_string(),
            payment_reference: Some("LGR940-REF-A".to_string()),
            receipt_number: Some("LGR940-RCT-113-A".to_string()),
            receipt_file_url: Some("https://example.invalid/113-a.pdf".to_string()),
            notes: Some("first installment".to_string()),
            payment_date: Some("2032-02-01".to_string()),
            idempotency_key: "lgr940-concurrent-retry".to_string(),
        };

        install_ledger_payment_insert_delay(&pool).await;
        let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let first_pool = pool.clone();
        let first_barrier = barrier.clone();
        let first_request = concurrent_request();
        let first = tokio::spawn(async move {
            first_barrier.wait().await;
            ledgers::create_ledger_payment(
                &first_pool,
                concurrent_ledger.id,
                actor_id,
                first_request,
            )
            .await
        });
        let second_pool = pool.clone();
        let second_barrier = barrier.clone();
        let second_request = concurrent_request();
        let second = tokio::spawn(async move {
            second_barrier.wait().await;
            ledgers::create_ledger_payment(
                &second_pool,
                concurrent_ledger.id,
                actor_id,
                second_request,
            )
            .await
        });
        let first = first.await.unwrap();
        let second = second.await.unwrap();
        remove_ledger_payment_insert_delay(&pool).await;

        let first = first.expect("first same-key request should succeed");
        let second = second.expect("exact retry should replay successfully");
        assert_eq!(
            first.id, second.id,
            "same key and full payload must return one payment"
        );
        assert_eq!(payment_count(&pool, concurrent_ledger.id).await, 1);
        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_created", concurrent_ledger.id).await,
            1
        );

        let installment_ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 fingerprint changes", 600.0),
        )
        .await
        .unwrap();
        let baseline = || CustomerLedgerPaymentRequest {
            payment_amount: 200.0,
            payment_method: "cash".to_string(),
            payment_reference: Some("LGR940-REF-A".to_string()),
            receipt_number: Some("LGR940-RCT-113-B".to_string()),
            receipt_file_url: Some("https://example.invalid/113-a.pdf".to_string()),
            notes: Some("first installment".to_string()),
            payment_date: Some("2032-02-01".to_string()),
            idempotency_key: "lgr940-material-fields".to_string(),
        };
        ledgers::create_ledger_payment(&pool, installment_ledger.id, actor_id, baseline())
            .await
            .unwrap();
        let changed_requests = vec![
            CustomerLedgerPaymentRequest {
                payment_amount: 201.0,
                ..baseline()
            },
            CustomerLedgerPaymentRequest {
                payment_method: "card".to_string(),
                ..baseline()
            },
            CustomerLedgerPaymentRequest {
                payment_reference: Some("LGR940-REF-B".to_string()),
                ..baseline()
            },
            CustomerLedgerPaymentRequest {
                receipt_number: Some("LGR940-RCT-113-C".to_string()),
                ..baseline()
            },
            CustomerLedgerPaymentRequest {
                receipt_file_url: Some("https://example.invalid/113-b.pdf".to_string()),
                ..baseline()
            },
            CustomerLedgerPaymentRequest {
                notes: Some("changed notes".to_string()),
                ..baseline()
            },
            CustomerLedgerPaymentRequest {
                payment_date: Some("2032-02-02".to_string()),
                ..baseline()
            },
        ];
        for changed in changed_requests {
            assert!(
                matches!(
                    ledgers::create_ledger_payment(&pool, installment_ledger.id, actor_id, changed)
                        .await,
                    Err(ApiError::Conflict(_))
                ),
                "each changed material field must conflict instead of creating a second payment"
            );
        }

        let second_installment = CustomerLedgerPaymentRequest {
            payment_amount: 200.0,
            receipt_number: Some("LGR940-RCT-113-D".to_string()),
            idempotency_key: "lgr940-material-fields-second".to_string(),
            ..baseline()
        };
        ledgers::create_ledger_payment(&pool, installment_ledger.id, actor_id, second_installment)
            .await
            .expect("a different key must allow a legitimate second installment");
        assert_eq!(payment_count(&pool, installment_ledger.id).await, 2);

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // -----------------------------------------------------------------
    // Task 4: the company endpoint must allocate in caller order, be atomic,
    // and make batch keys globally replayable even when membership changes.
    // -----------------------------------------------------------------
    #[tokio::test]
    async fn postgres_company_ledger_payment_is_atomic_replay_safe_and_validates_batch_membership()
    {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_114;
        let company_name = "Lgr940 Company Batch Co";
        let other_company_name = "Lgr940 Other Batch Co";

        for company in [company_name, other_company_name] {
            cleanup_ledger_fixture(&pool, company).await;
        }
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;

        let small = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 batch small", 200.0),
        )
        .await
        .unwrap();
        let large = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 batch large", 500.0),
        )
        .await
        .unwrap();
        let voided = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 batch void", 50.0),
        )
        .await
        .unwrap();
        let other_company = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(other_company_name, "Lgr940 other company", 100.0),
        )
        .await
        .unwrap();
        let concurrent_left = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 concurrent batch left", 40.0),
        )
        .await
        .unwrap();
        let concurrent_right = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 concurrent batch right", 60.0),
        )
        .await
        .unwrap();
        let long_key_ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 long batch key", 10.0),
        )
        .await
        .unwrap();
        ledgers::void_ledger(
            &pool,
            voided.id,
            actor_id,
            LedgerVoidRequest {
                reason: "task-4 test".to_string(),
            },
        )
        .await
        .unwrap();

        let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let left_pool = pool.clone();
        let left_barrier = barrier.clone();
        let left = tokio::spawn(async move {
            left_barrier.wait().await;
            ledgers::create_company_ledger_payment(
                &left_pool,
                actor_id,
                company_payment_request(
                    vec![concurrent_left.id],
                    40.0,
                    "lgr940-concurrent-disjoint",
                ),
            )
            .await
        });
        let right_pool = pool.clone();
        let right_barrier = barrier.clone();
        let right = tokio::spawn(async move {
            right_barrier.wait().await;
            ledgers::create_company_ledger_payment(
                &right_pool,
                actor_id,
                company_payment_request(
                    vec![concurrent_right.id],
                    60.0,
                    "lgr940-concurrent-disjoint",
                ),
            )
            .await
        });
        let concurrent_results = [left.await.unwrap(), right.await.unwrap()];
        assert_eq!(
            concurrent_results
                .iter()
                .filter(|result| result.is_ok())
                .count(),
            1,
            "the advisory key lock must admit only one first use of a raw batch key",
        );
        assert_eq!(
            concurrent_results
                .iter()
                .filter(|result| matches!(result, Err(ApiError::Conflict(_))))
                .count(),
            1,
            "the concurrent disjoint membership must observe the first batch and conflict",
        );

        let longest_valid_key = "k".repeat(160);
        ledgers::create_company_ledger_payment(
            &pool,
            actor_id,
            company_payment_request(vec![long_key_ledger.id], 10.0, &longest_valid_key),
        )
        .await
        .expect("a 160-character raw batch key must fit through the fixed-size internal key");

        for invalid in [
            company_payment_request(vec![large.id, large.id], 500.0, "lgr940-duplicate"),
            company_payment_request(vec![large.id, other_company.id], 600.0, "lgr940-mixed"),
            company_payment_request(vec![large.id, voided.id], 550.0, "lgr940-void"),
            company_payment_request(vec![large.id, small.id], 701.0, "lgr940-over-limit"),
        ] {
            assert!(
                matches!(
                    ledgers::create_company_ledger_payment(&pool, actor_id, invalid).await,
                    Err(ApiError::BadRequest(_))
                ),
                "invalid batch must be refused before any payment mutation"
            );
        }
        assert_eq!(payment_count(&pool, large.id).await, 0);
        assert_eq!(payment_count(&pool, small.id).await, 0);

        install_fail_second_batch_insert(&pool, small.id, large.id).await;
        let rollback = ledgers::create_company_ledger_payment(
            &pool,
            actor_id,
            company_payment_request(vec![large.id, small.id], 700.0, "lgr940-rollback"),
        )
        .await;
        remove_fail_second_batch_insert(&pool).await;
        assert!(
            matches!(rollback, Err(ApiError::Database(_))),
            "the injected second insert failure must surface"
        );
        assert_eq!(
            payment_count(&pool, large.id).await,
            0,
            "rollback leaves no first allocation"
        );
        assert_eq!(
            payment_count(&pool, small.id).await,
            0,
            "rollback leaves no second allocation"
        );
        assert_eq!(
            ledgers::get_customer_ledger(&pool, large.id)
                .await
                .unwrap()
                .paid_amount,
            Decimal::ZERO
        );
        assert_eq!(
            ledgers::get_customer_ledger(&pool, small.id)
                .await
                .unwrap()
                .paid_amount,
            Decimal::ZERO
        );

        let created = ledgers::create_company_ledger_payment(
            &pool,
            actor_id,
            company_payment_request(vec![large.id, small.id], 700.0, "lgr940-batch-replay"),
        )
        .await
        .expect("one batch should allocate 500 then 200 in caller order");
        assert_eq!(created.payments.len(), 2);
        assert_eq!(created.payments[0].ledger_id, large.id);
        assert_eq!(created.payments[0].payment_amount, Decimal::new(50_000, 2));
        assert_eq!(created.payments[1].ledger_id, small.id);
        assert_eq!(created.payments[1].payment_amount, Decimal::new(20_000, 2));
        let first_ids: Vec<_> = created.payments.iter().map(|payment| payment.id).collect();
        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_created", large.id).await,
            1
        );
        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_created", small.id).await,
            1
        );
        assert_eq!(
            count_audit_logs(&pool, "company_ledger_payment_created", large.id).await,
            1
        );

        let replay = ledgers::create_company_ledger_payment(
            &pool,
            actor_id,
            company_payment_request(vec![large.id, small.id], 700.0, "lgr940-batch-replay"),
        )
        .await
        .expect("exact batch retry should replay its payment ids");
        assert_eq!(
            replay
                .payments
                .iter()
                .map(|payment| payment.id)
                .collect::<Vec<_>>(),
            first_ids
        );
        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_created", large.id).await,
            1
        );
        assert_eq!(
            count_audit_logs(&pool, "company_ledger_payment_created", large.id).await,
            1
        );

        let changed_payload =
            company_payment_request(vec![large.id, small.id], 699.0, "lgr940-batch-replay");
        let changed_membership =
            company_payment_request(vec![large.id], 500.0, "lgr940-batch-replay");
        let changed_order =
            company_payment_request(vec![small.id, large.id], 700.0, "lgr940-batch-replay");
        let disjoint = company_payment_request(vec![voided.id], 50.0, "lgr940-batch-replay");
        let mut changed_method =
            company_payment_request(vec![large.id, small.id], 700.0, "lgr940-batch-replay");
        changed_method.payment_method = "cash".to_string();
        let mut changed_reference =
            company_payment_request(vec![large.id, small.id], 700.0, "lgr940-batch-replay");
        changed_reference.payment_reference = Some("LGR940-BATCH-REF-CHANGED".to_string());
        let mut changed_receipt =
            company_payment_request(vec![large.id, small.id], 700.0, "lgr940-batch-replay");
        changed_receipt.receipt_number = Some("LGR940-BATCH-RCT-CHANGED".to_string());
        let mut changed_notes =
            company_payment_request(vec![large.id, small.id], 700.0, "lgr940-batch-replay");
        changed_notes.notes = Some("changed batch notes".to_string());
        let mut changed_date =
            company_payment_request(vec![large.id, small.id], 700.0, "lgr940-batch-replay");
        changed_date.payment_date = Some("2032-02-04".to_string());
        for changed in [
            changed_payload,
            changed_membership,
            changed_order,
            disjoint,
            changed_method,
            changed_reference,
            changed_receipt,
            changed_notes,
            changed_date,
        ] {
            assert!(
                matches!(
                    ledgers::create_company_ledger_payment(&pool, actor_id, changed).await,
                    Err(ApiError::Conflict(_))
                ),
                "reuse of a batch key with changed data, order, membership, or disjoint membership must conflict"
            );
        }

        for company in [company_name, other_company_name] {
            cleanup_ledger_fixture(&pool, company).await;
        }
        cleanup_actor(&pool, actor_id).await;
    }

    #[tokio::test]
    async fn postgres_company_payment_preserves_partial_caller_order_and_replays_full_membership() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_116;
        let company_name = "Lgr940 Partial Company Batch Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;
        let first = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 partial first", 500.0),
        )
        .await
        .unwrap();
        let second = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 partial second", 500.0),
        )
        .await
        .unwrap();

        let created = ledgers::create_company_ledger_payment(
            &pool,
            actor_id,
            company_payment_request(vec![first.id, second.id], 200.0, "lgr940-partial-batch"),
        )
        .await
        .expect("a company payment may partially settle the first selected ledger");
        assert_eq!(created.payments.len(), 1);
        assert_eq!(created.payments[0].ledger_id, first.id);
        assert_eq!(created.payments[0].payment_amount, Decimal::new(20_000, 2));
        let payment_id = created.payments[0].id;
        assert_eq!(
            ledgers::get_customer_ledger(&pool, second.id)
                .await
                .unwrap()
                .paid_amount,
            Decimal::ZERO,
            "the unallocated later ledger remains untouched"
        );

        let replay = ledgers::create_company_ledger_payment(
            &pool,
            actor_id,
            company_payment_request(vec![first.id, second.id], 200.0, "lgr940-partial-batch"),
        )
        .await
        .expect("the partial batch must replay before reduced balances are recomputed");
        assert_eq!(replay.payments.len(), 1);
        assert_eq!(replay.payments[0].id, payment_id);
        assert_eq!(replay.payment_amount, Decimal::new(20_000, 2));
        for changed in [
            company_payment_request(vec![first.id], 200.0, "lgr940-partial-batch"),
            company_payment_request(vec![second.id, first.id], 200.0, "lgr940-partial-batch"),
        ] {
            assert!(matches!(
                ledgers::create_company_ledger_payment(&pool, actor_id, changed).await,
                Err(ApiError::Conflict(_))
            ));
        }

        let cents = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 partial exact cents", 500.0),
        )
        .await
        .unwrap();
        let cents_request =
            || company_payment_request(vec![cents.id], 100.15, "lgr940-partial-exact-cents");
        let cents_created =
            ledgers::create_company_ledger_payment(&pool, actor_id, cents_request())
                .await
                .unwrap();
        let cents_replay = ledgers::create_company_ledger_payment(&pool, actor_id, cents_request())
            .await
            .expect("a two-decimal company amount must replay exactly");
        assert_eq!(cents_replay.payment_amount, Decimal::new(10_015, 2));
        assert_eq!(cents_replay.payments[0].id, cents_created.payments[0].id);

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    #[tokio::test]
    async fn postgres_idempotent_single_payment_is_immutable_but_legacy_unkeyed_payment_is_mutable()
    {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_117;
        let company_name = "Lgr940 Immutable Single Payment Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;
        let ledger = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 immutable single", 300.0),
        )
        .await
        .unwrap();
        let keyed = ledgers::create_ledger_payment(
            &pool,
            ledger.id,
            actor_id,
            payment_request(100.0, "LGR940-RCT-117-KEYED"),
        )
        .await
        .unwrap();

        let edit = ledgers::update_ledger_payment(
            &pool,
            ledger.id,
            keyed.id,
            actor_id,
            UpdateLedgerPaymentRequest {
                payment_date: "2032-04-01".to_string(),
                payment_amount: Some(90.0),
                payment_method: None,
                payment_reference: None,
                notes: Some("must not be applied".to_string()),
            },
        )
        .await;
        let malformed_edit = ledgers::update_ledger_payment(
            &pool,
            ledger.id,
            keyed.id,
            actor_id,
            UpdateLedgerPaymentRequest {
                payment_date: "not-a-date".to_string(),
                payment_amount: None,
                payment_method: None,
                payment_reference: None,
                notes: None,
            },
        )
        .await;
        let delete = ledgers::delete_ledger_payment(&pool, ledger.id, keyed.id, actor_id).await;
        assert!(matches!(edit, Err(ApiError::Conflict(_))));
        assert!(matches!(malformed_edit, Err(ApiError::Conflict(_))));
        assert!(matches!(delete, Err(ApiError::Conflict(_))));
        let after_keyed_attempts = ledgers::get_customer_ledger(&pool, ledger.id)
            .await
            .unwrap();
        assert_eq!(after_keyed_attempts.paid_amount, Decimal::new(10_000, 2));
        assert_eq!(after_keyed_attempts.status, "partial");
        let keyed_after = ledgers::get_ledger_payments(&pool, ledger.id)
            .await
            .unwrap()
            .into_iter()
            .find(|payment| payment.id == keyed.id)
            .expect("the keyed payment must still exist");
        assert_eq!(keyed_after.payment_amount, Decimal::new(10_000, 2));
        assert_eq!(keyed_after.notes, None);
        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_updated", ledger.id).await,
            0
        );
        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_deleted", ledger.id).await,
            0
        );

        // Historical rows with null or blank idempotency metadata remain mutable.
        for (suffix, idempotency_key) in [
            ("NULL", None),
            ("EMPTY", Some("")),
            ("WHITESPACE", Some("   ")),
        ] {
            let legacy_payment_id: i64 = sqlx::query_scalar(
                "INSERT INTO customer_ledger_payments \
                 (ledger_id, payment_amount, payment_method, payment_date, receipt_number, \
                  processed_by, idempotency_key) \
                 VALUES ($1, 50, 'cash', CURRENT_TIMESTAMP, $2, $3, $4) RETURNING id",
            )
            .bind(ledger.id)
            .bind(format!("LGR940-RCT-117-LEGACY-{suffix}"))
            .bind(actor_id)
            .bind(idempotency_key)
            .fetch_one(&pool)
            .await
            .unwrap();
            ledgers::update_ledger_payment(
                &pool,
                ledger.id,
                legacy_payment_id,
                actor_id,
                UpdateLedgerPaymentRequest {
                    payment_date: "2032-04-02".to_string(),
                    payment_amount: Some(60.0),
                    payment_method: None,
                    payment_reference: None,
                    notes: Some("legacy edit".to_string()),
                },
            )
            .await
            .expect("a null or blank-key legacy payment remains editable");
            assert_eq!(
                ledgers::get_customer_ledger(&pool, ledger.id)
                    .await
                    .unwrap()
                    .paid_amount,
                Decimal::new(16_000, 2)
            );
            ledgers::delete_ledger_payment(&pool, ledger.id, legacy_payment_id, actor_id)
                .await
                .expect("a null or blank-key legacy payment remains deletable");
            assert_eq!(
                ledgers::get_customer_ledger(&pool, ledger.id)
                    .await
                    .unwrap()
                    .paid_amount,
                Decimal::new(10_000, 2)
            );
        }
        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_updated", ledger.id).await,
            3
        );
        assert_eq!(
            count_audit_logs(&pool, "ledger_payment_deleted", ledger.id).await,
            3
        );

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    #[tokio::test]
    async fn postgres_idempotent_company_allocations_are_immutable_without_parent_or_audit_changes()
    {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_118;
        let company_name = "Lgr940 Immutable Company Allocations Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;
        let first = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 immutable batch first", 500.0),
        )
        .await
        .unwrap();
        let second = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 immutable batch second", 500.0),
        )
        .await
        .unwrap();
        let batch = ledgers::create_company_ledger_payment(
            &pool,
            actor_id,
            company_payment_request(vec![first.id, second.id], 700.0, "lgr940-immutable-batch"),
        )
        .await
        .unwrap();

        for payment in &batch.payments {
            let edit = ledgers::update_ledger_payment(
                &pool,
                payment.ledger_id,
                payment.id,
                actor_id,
                UpdateLedgerPaymentRequest {
                    payment_date: "2032-04-03".to_string(),
                    payment_amount: Some(1.0),
                    payment_method: None,
                    payment_reference: None,
                    notes: None,
                },
            )
            .await;
            let delete =
                ledgers::delete_ledger_payment(&pool, payment.ledger_id, payment.id, actor_id)
                    .await;
            assert!(matches!(edit, Err(ApiError::Conflict(_))));
            assert!(matches!(delete, Err(ApiError::Conflict(_))));
            assert_eq!(
                count_audit_logs(&pool, "ledger_payment_updated", payment.ledger_id).await,
                0
            );
            assert_eq!(
                count_audit_logs(&pool, "ledger_payment_deleted", payment.ledger_id).await,
                0
            );
        }
        assert_eq!(
            ledgers::get_customer_ledger(&pool, first.id)
                .await
                .unwrap()
                .paid_amount,
            Decimal::new(50_000, 2)
        );
        assert_eq!(
            ledgers::get_customer_ledger(&pool, second.id)
                .await
                .unwrap()
                .paid_amount,
            Decimal::new(20_000, 2)
        );
        assert_eq!(payment_count(&pool, first.id).await, 1);
        assert_eq!(payment_count(&pool, second.id).await, 1);

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }

    #[tokio::test]
    async fn postgres_company_replay_rejects_corrupt_amounts_and_missing_allocations() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_119;
        let partial_company = "Lgr940 Corrupt Partial Batch Co";
        let subset_company = "Lgr940 Corrupt Subset Batch Co";

        for company in [partial_company, subset_company] {
            cleanup_ledger_fixture(&pool, company).await;
        }
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;
        let partial_first = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(partial_company, "Lgr940 corrupt partial first", 500.0),
        )
        .await
        .unwrap();
        let partial_second = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(partial_company, "Lgr940 corrupt partial second", 500.0),
        )
        .await
        .unwrap();
        let partial_request = company_payment_request(
            vec![partial_first.id, partial_second.id],
            200.0,
            "lgr940-corrupt-partial",
        );
        let partial = ledgers::create_company_ledger_payment(
            &pool,
            actor_id,
            company_payment_request(
                vec![partial_first.id, partial_second.id],
                200.0,
                "lgr940-corrupt-partial",
            ),
        )
        .await
        .unwrap();
        let partial_ids: Vec<_> = partial.payments.iter().map(|payment| payment.id).collect();
        let replay = ledgers::create_company_ledger_payment(&pool, actor_id, partial_request)
            .await
            .expect("an intact partial allocation set must replay");
        assert_eq!(
            replay
                .payments
                .iter()
                .map(|payment| payment.id)
                .collect::<Vec<_>>(),
            partial_ids
        );
        assert_eq!(replay.payment_amount, Decimal::new(20_000, 2));

        sqlx::query("UPDATE customer_ledger_payments SET notes = 'corrupted notes' WHERE id = $1")
            .bind(partial_ids[0])
            .execute(&pool)
            .await
            .unwrap();
        assert!(matches!(
            ledgers::create_company_ledger_payment(
                &pool,
                actor_id,
                company_payment_request(
                    vec![partial_first.id, partial_second.id],
                    200.0,
                    "lgr940-corrupt-partial",
                ),
            )
            .await,
            Err(ApiError::Conflict(_))
        ));
        sqlx::query("UPDATE customer_ledger_payments SET notes = 'batch settlement' WHERE id = $1")
            .bind(partial_ids[0])
            .execute(&pool)
            .await
            .unwrap();

        // Seed a historically corrupted keyed row without using a supported mutation API.
        sqlx::query("UPDATE customer_ledger_payments SET payment_amount = 199 WHERE id = $1")
            .bind(partial_ids[0])
            .execute(&pool)
            .await
            .unwrap();
        assert!(matches!(
            ledgers::create_company_ledger_payment(
                &pool,
                actor_id,
                company_payment_request(
                    vec![partial_first.id, partial_second.id],
                    200.0,
                    "lgr940-corrupt-partial",
                ),
            )
            .await,
            Err(ApiError::Conflict(_))
        ));

        let subset_first = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(subset_company, "Lgr940 corrupt subset first", 500.0),
        )
        .await
        .unwrap();
        let subset_second = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(subset_company, "Lgr940 corrupt subset second", 500.0),
        )
        .await
        .unwrap();
        let full = ledgers::create_company_ledger_payment(
            &pool,
            actor_id,
            company_payment_request(
                vec![subset_first.id, subset_second.id],
                700.0,
                "lgr940-corrupt-subset",
            ),
        )
        .await
        .unwrap();
        assert_eq!(full.payments.len(), 2);
        sqlx::query(
            "UPDATE customer_ledger_payments SET payment_amount = CASE id \
             WHEN $1 THEN 400 ELSE 300 END WHERE id IN ($1, $2)",
        )
        .bind(full.payments[0].id)
        .bind(full.payments[1].id)
        .execute(&pool)
        .await
        .unwrap();
        assert!(matches!(
            ledgers::create_company_ledger_payment(
                &pool,
                actor_id,
                company_payment_request(
                    vec![subset_first.id, subset_second.id],
                    700.0,
                    "lgr940-corrupt-subset",
                ),
            )
            .await,
            Err(ApiError::Conflict(_))
        ));
        sqlx::query(
            "UPDATE customer_ledger_payments SET payment_amount = CASE id \
             WHEN $1 THEN 500 ELSE 200 END WHERE id IN ($1, $2)",
        )
        .bind(full.payments[0].id)
        .bind(full.payments[1].id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM customer_ledger_payments WHERE id = $1")
            .bind(full.payments[1].id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(matches!(
            ledgers::create_company_ledger_payment(
                &pool,
                actor_id,
                company_payment_request(
                    vec![subset_first.id, subset_second.id],
                    700.0,
                    "lgr940-corrupt-subset",
                ),
            )
            .await,
            Err(ApiError::Conflict(_))
        ));

        for company in [partial_company, subset_company] {
            cleanup_ledger_fixture(&pool, company).await;
        }
        cleanup_actor(&pool, actor_id).await;
    }

    #[tokio::test]
    async fn postgres_same_receipt_is_reusable_on_different_ledgers() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_115;
        let company_name = "Lgr940 Receipt Scope Co";

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
        ensure_test_actor(&pool, actor_id).await;
        let first = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 receipt first", 100.0),
        )
        .await
        .unwrap();
        let second = ledgers::create_customer_ledger(
            &pool,
            actor_id,
            standalone_ledger_request(company_name, "Lgr940 receipt second", 100.0),
        )
        .await
        .unwrap();
        let receipt = "LGR940-SHARED-RECEIPT";
        ledgers::create_ledger_payment(&pool, first.id, actor_id, payment_request(100.0, receipt))
            .await
            .unwrap();
        ledgers::create_ledger_payment(&pool, second.id, actor_id, payment_request(100.0, receipt))
            .await
            .expect("receipt uniqueness is ledger-scoped, so another ledger may reuse it");

        cleanup_ledger_fixture(&pool, company_name).await;
        cleanup_actor(&pool, actor_id).await;
    }
}
