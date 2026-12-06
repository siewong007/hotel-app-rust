//! Integration tests for ADR 018 Phase 2:
//! - Atomic rollback-safe document number sequences (`number_sequences` / `number_sequence_counters`)
//! - Effective-dated tax schedules (`tax_rate_schedules`, `resolve_tax_rate`, `calculate_tourism_tax_for_stay`)
//! - Bidirectional `system_settings` compatibility bridge
//! - Non-overlap GiST exclusion guards on `room_rates`, `channel_pricing_rules`, `channel_commission_rules`
//!
//! Skips cleanly when `DATABASE_URL` is unset. Fixture IDs live in `999_1xx..999_5xx`.

#![allow(clippy::unwrap_used)]

mod postgres_tests {
    use chrono::{Duration, NaiveDate};
    use hotel_app_be::core::db::hotel_today;
    use hotel_app_be::core::error::ApiError;
    use hotel_app_be::core::{settings_cache, tax_schedule_cache};
    use hotel_app_be::models::RoomRateCreateValues;
    use hotel_app_be::modules::booking_channels::models::{
        ChannelCommissionRuleValues, ChannelPricingRuleValues,
    };
    use hotel_app_be::modules::booking_channels::repository as channel_repo;
    use hotel_app_be::modules::number_sequences::models::UpdateNumberSequenceInput;
    use hotel_app_be::modules::number_sequences::service as seq_service;
    use hotel_app_be::modules::rates::repository::RateRepository;
    use hotel_app_be::modules::settings::models::SystemSettingUpdate;
    use hotel_app_be::modules::settings::service as settings_service;
    use hotel_app_be::modules::tax_schedules::models::CreateTaxScheduleInput;
    use hotel_app_be::modules::tax_schedules::service as tax_service;
    use rust_decimal::Decimal;
    use sqlx::{PgPool, postgres::PgPoolOptions};
    use std::collections::HashSet;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid date")
    }

    fn serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
        static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
            std::sync::OnceLock::new();
        LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!(
                    "Skipping ADR 018 Phase 2 PostgreSQL tests because DATABASE_URL is not set"
                );
                return None;
            }
        };
        let guard = serial_lock().lock_owned().await;
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .connect(&database_url)
            .await
            .expect("failed to connect to PostgreSQL test database");
        Some((pool, guard))
    }

    static STAFF_READY: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

    async fn ensure_admin_actor(pool: &PgPool) {
        STAFF_READY
            .get_or_init(|| async {
                sqlx::query(
                    "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) \
                     OVERRIDING SYSTEM VALUE VALUES \
                       (999101, 'tst999_admin', 'tst999-admin@example.invalid', 'Test 999 Admin', 'staff', true, true) \
                     ON CONFLICT DO NOTHING",
                )
                .execute(pool)
                .await
                .unwrap();

                sqlx::query(
                    "INSERT INTO user_roles (user_id, role_id, assigned_by) \
                     SELECT 999101, r.id, 999101 FROM roles r WHERE r.name = 'admin' \
                     ON CONFLICT DO NOTHING",
                )
                .execute(pool)
                .await
                .unwrap();

                hotel_app_be::core::rbac_cache::clear_all();
            })
            .await;
    }

    async fn cleanup_sequences(pool: &PgPool) {
        let _ = sqlx::query(
            "DELETE FROM number_sequence_counters WHERE seq_code = 'INVOICE' AND period_key IN ('203506', '203507')",
        )
        .execute(pool)
        .await;
        let _ = sqlx::query("DELETE FROM number_sequence_counters WHERE seq_code = 'TST999_SEQ'")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM number_sequences WHERE seq_code = 'TST999_SEQ'")
            .execute(pool)
            .await;
    }

    #[tokio::test]
    async fn number_sequences_concurrent_allocation_and_rollback_safety() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        ensure_admin_actor(&pool).await;
        cleanup_sequences(&pool).await;

        let target_date = d(2035, 6, 15);
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let pool = pool.clone();
                tokio::spawn(async move {
                    sqlx::query_scalar::<_, String>(
                        "SELECT public.next_document_number('INVOICE', $1)",
                    )
                    .bind(target_date)
                    .fetch_one(&pool)
                    .await
                    .unwrap()
                })
            })
            .collect();

        let mut allocated = Vec::with_capacity(8);
        for handle in handles {
            allocated.push(handle.await.unwrap());
        }
        let unique: HashSet<&String> = allocated.iter().collect();
        assert_eq!(
            unique.len(),
            8,
            "concurrent calls must never collide: {allocated:?}"
        );
        for num in &allocated {
            assert!(
                num.starts_with("INV-203506-"),
                "unexpected format for allocated number: {num}"
            );
        }

        // Rolled-back allocation must not consume a sequence number.
        let mut tx = pool.begin().await.unwrap();
        let rolled_back_num: String =
            sqlx::query_scalar("SELECT public.next_document_number('INVOICE', $1)")
                .bind(target_date)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(rolled_back_num, "INV-203506-0009");
        tx.rollback().await.unwrap();

        let next_committed: String =
            sqlx::query_scalar("SELECT public.next_document_number('INVOICE', $1)")
                .bind(target_date)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(next_committed, "INV-203506-0009");

        // Service list & update + validation rejecting next_start_value below active counter.
        sqlx::query(
            "INSERT INTO number_sequences (seq_code, name, prefix, separator, date_format, reset_period, pad_length, next_start_value, is_active) \
             VALUES ('TST999_SEQ', 'Test 999 Seq', 'T9', '-', 'YYYYMM', 'monthly', 4, 1, true)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let today = hotel_today(&pool).await.unwrap();
        for _ in 0..3 {
            let _: String =
                sqlx::query_scalar("SELECT public.next_document_number('TST999_SEQ', $1)")
                    .bind(today)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
        }

        let listed = seq_service::list_sequences(&pool).await.unwrap();
        let tst = listed
            .iter()
            .find(|s| s.seq_code == "TST999_SEQ")
            .expect("TST999_SEQ should appear in list_sequences");
        assert_eq!(tst.current_counter, 3);
        assert!(tst.sample_next.ends_with("-0004"));

        let err = seq_service::update_sequence(
            &pool,
            "TST999_SEQ",
            UpdateNumberSequenceInput {
                name: None,
                prefix: None,
                separator: None,
                date_format: None,
                reset_period: None,
                pad_length: None,
                next_start_value: Some(2),
                is_active: None,
            },
            999101,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ApiError::BadRequest(_)));

        let updated = seq_service::update_sequence(
            &pool,
            "TST999_SEQ",
            UpdateNumberSequenceInput {
                name: Some("Updated Test Seq".to_string()),
                prefix: Some("TSX".to_string()),
                separator: None,
                date_format: None,
                reset_period: None,
                pad_length: Some(5),
                next_start_value: Some(10),
                is_active: None,
            },
            999101,
        )
        .await
        .unwrap();
        assert!(updated.sample_next.starts_with("TSX-"));
        assert!(updated.sample_next.ends_with("-00010"));

        cleanup_sequences(&pool).await;
    }

    async fn restore_baseline_tax_schedules(pool: &PgPool) {
        let _ = sqlx::query("DELETE FROM night_audit_details WHERE booking_id IN (999201, 999202)")
            .execute(pool)
            .await;
        let _ = sqlx::query(
            "DELETE FROM night_audit_posted_nights WHERE booking_id IN (999201, 999202)",
        )
        .execute(pool)
        .await;
        let _ = sqlx::query("DELETE FROM night_audit_runs WHERE audit_date = DATE '2032-12-31'")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM bookings WHERE id IN (999201, 999202)")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM room_status_change_log WHERE room_id = 999203")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM rooms WHERE id = 999203")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM room_types WHERE id = 999204")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM guests WHERE id = 999205")
            .execute(pool)
            .await;

        let _ = sqlx::query("DELETE FROM tax_rate_schedules")
            .execute(pool)
            .await;
        let _ = sqlx::query(
            "INSERT INTO tax_rate_schedules (tax_code, name, rate, rate_type, effective_from, effective_to, is_active, notes) VALUES \
             ('SERVICE_TAX', 'Standard Service Tax', 8.0000, 'percentage', DATE '2000-01-01', NULL, true, 'Restored test baseline'), \
             ('TOURISM_TAX', 'Standard Tourism Tax', 10.0000, 'fixed_per_night', DATE '2000-01-01', NULL, true, 'Restored test baseline')",
        )
        .execute(pool)
        .await;
        let _ =
            sqlx::query("UPDATE system_settings SET value = '8' WHERE key = 'service_tax_rate'")
                .execute(pool)
                .await;
        let _ =
            sqlx::query("UPDATE system_settings SET value = '10' WHERE key = 'tourism_tax_rate'")
                .execute(pool)
                .await;
        let _ =
            sqlx::query("UPDATE system_settings SET updated_by = NULL WHERE updated_by = 999101")
                .execute(pool)
                .await;
        settings_cache::clear_all();
        tax_schedule_cache::clear_all();
    }

    #[tokio::test]
    async fn tax_schedules_per_night_bridge_night_audit_and_overlap_work() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        ensure_admin_actor(&pool).await;
        restore_baseline_tax_schedules(&pool).await;

        // Close TOURISM_TAX on 2032-12-31 and add a 15.00 schedule starting 2033-01-01.
        let ttx_base_id: i64 = sqlx::query_scalar(
            "UPDATE tax_rate_schedules SET effective_to = DATE '2032-12-31' \
             WHERE tax_code = 'TOURISM_TAX' AND is_active RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(ttx_base_id > 0);

        let created_future_ttx = tax_service::create_schedule(
            &pool,
            CreateTaxScheduleInput {
                tax_code: "TOURISM_TAX".to_string(),
                name: "2033 Tourism Tax Hike".to_string(),
                rate: Decimal::from(15),
                rate_type: None,
                effective_from: d(2033, 1, 1),
                effective_to: None,
                is_active: Some(true),
                notes: Some("Cross-boundary test".to_string()),
            },
            999101,
        )
        .await
        .unwrap();
        assert_eq!(created_future_ttx.rate, Decimal::new(150000, 4));

        // Overlapping TOURISM_TAX schedule must be rejected with 409 Conflict (SQLSTATE 23P01).
        let overlap_err = tax_service::create_schedule(
            &pool,
            CreateTaxScheduleInput {
                tax_code: "TOURISM_TAX".to_string(),
                name: "Conflicting Schedule".to_string(),
                rate: Decimal::from(12),
                rate_type: None,
                effective_from: d(2032, 12, 31),
                effective_to: Some(d(2033, 1, 2)),
                is_active: Some(true),
                notes: None,
            },
            999101,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(overlap_err, ApiError::Conflict(_)),
            "expected Conflict on overlapping tax schedule, got {overlap_err:?}"
        );

        // Cross-boundary stay: Dec 30, Dec 31 (10 each) + Jan 1 (15) = 35.00.
        let stay_tax: Decimal =
            sqlx::query_scalar("SELECT public.calculate_tourism_tax_for_stay($1, $2)")
                .bind(d(2032, 12, 30))
                .bind(d(2033, 1, 2))
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stay_tax, Decimal::new(3500, 2));

        let preview = tax_service::preview_stay(&pool, d(2032, 12, 30), d(2033, 1, 2))
            .await
            .unwrap();
        assert_eq!(preview.nights, 3);
        assert_eq!(preview.total_tourism_tax, Decimal::new(3500, 2));

        // Day-use stay on Dec 31: 1 night = 10.00.
        let day_use_tax: Decimal =
            sqlx::query_scalar("SELECT public.calculate_tourism_tax_for_stay($1, $2)")
                .bind(d(2032, 12, 31))
                .bind(d(2032, 12, 31))
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(day_use_tax, Decimal::new(1000, 2));

        // Trigger parity & historical run_night_audit resolution.
        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) OVERRIDING SYSTEM VALUE \
             VALUES (999204, 'RT999', 'Test 999 Room Type', 100.00, 2)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status) OVERRIDING SYSTEM VALUE \
             VALUES (999203, 'R999', 999204, 'available')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name, email, tourism_type) OVERRIDING SYSTEM VALUE \
             VALUES (999205, 'Foreign 999', 'Test', 'Tourist', 't999@example.invalid', 'foreign')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO bookings (id, booking_number, guest_id, guest_name, guest_email, room_id, \
             check_in_date, check_out_date, adults, children, room_rate, subtotal, total_amount, \
             status, payment_status, created_by) OVERRIDING SYSTEM VALUE \
             VALUES (999201, 'BK-999201', 999205, 'Test Tourist', 't999@example.invalid', 999203, \
             DATE '2032-12-30', DATE '2033-01-02', 1, 0, 108.00, 324.00, 324.00, 'checked_in', 'unpaid', 999101)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let stored_ttx: Decimal =
            sqlx::query_scalar("SELECT tourism_tax_amount FROM bookings WHERE id = 999201")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored_ttx, Decimal::new(3500, 2));

        // Close SERVICE_TAX on 2032-12-30 and introduce 10% starting 2032-12-31; verify run_night_audit(2032-12-31) uses 10%.
        sqlx::query(
            "UPDATE tax_rate_schedules SET effective_to = DATE '2032-12-30' \
             WHERE tax_code = 'SERVICE_TAX' AND is_active",
        )
        .execute(&pool)
        .await
        .unwrap();
        tax_service::create_schedule(
            &pool,
            CreateTaxScheduleInput {
                tax_code: "SERVICE_TAX".to_string(),
                name: "10% Service Tax from Dec 31 2032".to_string(),
                rate: Decimal::from(10),
                rate_type: None,
                effective_from: d(2032, 12, 31),
                effective_to: None,
                is_active: Some(true),
                notes: None,
            },
            999101,
        )
        .await
        .unwrap();

        // run_night_audit with night_rate = 110.00 -> room_charge = 100.00, service_tax = 10.00 (at 10%).
        sqlx::query("UPDATE bookings SET room_rate = 110.00, subtotal = 330.00, total_amount = 330.00 WHERE id = 999201")
            .execute(&pool)
            .await
            .unwrap();
        let audit_run_id: i64 =
            sqlx::query_scalar("SELECT public.run_night_audit(DATE '2032-12-31', 999101)")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(audit_run_id > 0);

        let posted_service_tax: Decimal = sqlx::query_scalar(
            "SELECT service_tax FROM night_audit_posted_nights \
             WHERE booking_id = 999201 AND audit_date = DATE '2032-12-31'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(posted_service_tax, Decimal::new(1000, 2));

        // Legacy settings bridge: updating `service_tax_rate` via settings_service splits at hotel_today(),
        // preserving yesterday's historical rate.
        restore_baseline_tax_schedules(&pool).await;
        let today = hotel_today(&pool).await.unwrap();
        let yesterday = today - Duration::days(1);

        settings_service::update_system_setting(
            &pool,
            "service_tax_rate",
            SystemSettingUpdate {
                value: "12".to_string(),
            },
            999101,
        )
        .await
        .unwrap();

        let rate_yesterday =
            tax_schedule_cache::resolve_service_tax_rate_for_date(&pool, yesterday).await;
        let rate_today = tax_schedule_cache::resolve_service_tax_rate_for_date(&pool, today).await;
        assert_eq!(rate_yesterday.normalize(), Decimal::from(8));
        assert_eq!(rate_today.normalize(), Decimal::from(12));

        restore_baseline_tax_schedules(&pool).await;
    }

    #[tokio::test]
    async fn gist_non_overlap_guards_enforce_rate_and_channel_rules() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        ensure_admin_actor(&pool).await;

        let _ = sqlx::query("DELETE FROM room_rates WHERE rate_plan_id = 999301")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM rate_plans WHERE id = 999301")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM room_types WHERE id = 999302")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM channel_pricing_rules WHERE channel_id = 999303")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM channel_commission_rules WHERE channel_id = 999303")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM booking_channels WHERE id = 999303")
            .execute(&pool)
            .await;

        sqlx::query(
            "INSERT INTO rate_plans (id, name, code, plan_type, is_active, priority, created_by) OVERRIDING SYSTEM VALUE \
             VALUES (999301, 'Test 999 Plan', 'RP999', 'standard', true, 10, 999101)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) OVERRIDING SYSTEM VALUE \
             VALUES (999302, 'GR999', 'Guard 999 Room Type', 200.00, 2)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO booking_channels (id, name, channel_type, default_commission_type, default_commission_value, default_commission_scope, is_active) OVERRIDING SYSTEM VALUE \
             VALUES (999303, 'Test 999 Channel', 'ota', 'percentage', 15.00, 'per_booking', true)",
        )
        .execute(&pool)
        .await
        .unwrap();

        // 1. room_rates: non-overlapping succeeds, overlapping fails with 409 Conflict.
        RateRepository::create_room_rate(
            &pool,
            &RoomRateCreateValues {
                rate_plan_id: 999301,
                room_type_id: 999302,
                price: Decimal::from(210),
                effective_from: d(2034, 1, 1),
                effective_to: Some(d(2034, 1, 15)),
            },
        )
        .await
        .unwrap();

        let rr_conflict = RateRepository::create_room_rate(
            &pool,
            &RoomRateCreateValues {
                rate_plan_id: 999301,
                room_type_id: 999302,
                price: Decimal::from(220),
                effective_from: d(2034, 1, 15),
                effective_to: Some(d(2034, 1, 20)),
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(rr_conflict, ApiError::Conflict(_)));

        // 2. channel_pricing_rules: different priority overlap ALLOWED, same priority overlap REJECTED (409).
        channel_repo::insert_pricing_rule(
            &pool,
            999303,
            999101,
            &ChannelPricingRuleValues {
                room_type_id: Some(999302),
                rate_plan_id: Some(999301),
                rule_type: "markup_percent".to_string(),
                value: Decimal::from(10),
                effective_from: d(2034, 2, 1),
                effective_to: Some(d(2034, 2, 28)),
                min_price: None,
                max_price: None,
                priority: 10,
                is_active: true,
                reason: None,
            },
        )
        .await
        .unwrap();

        channel_repo::insert_pricing_rule(
            &pool,
            999303,
            999101,
            &ChannelPricingRuleValues {
                room_type_id: Some(999302),
                rate_plan_id: Some(999301),
                rule_type: "markup_percent".to_string(),
                value: Decimal::from(20),
                effective_from: d(2034, 2, 10),
                effective_to: Some(d(2034, 2, 20)),
                min_price: None,
                max_price: None,
                priority: 20,
                is_active: true,
                reason: None,
            },
        )
        .await
        .unwrap();

        let cpr_conflict = channel_repo::insert_pricing_rule(
            &pool,
            999303,
            999101,
            &ChannelPricingRuleValues {
                room_type_id: Some(999302),
                rate_plan_id: Some(999301),
                rule_type: "markup_percent".to_string(),
                value: Decimal::from(12),
                effective_from: d(2034, 2, 5),
                effective_to: Some(d(2034, 2, 12)),
                min_price: None,
                max_price: None,
                priority: 10,
                is_active: true,
                reason: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(cpr_conflict, ApiError::Conflict(_)));

        // 3. channel_commission_rules: different priority overlap ALLOWED, same priority overlap REJECTED (409).
        channel_repo::insert_commission_rule(
            &pool,
            999303,
            999101,
            &ChannelCommissionRuleValues {
                commission_type: "percentage".to_string(),
                value: Decimal::from(15),
                scope: "per_booking".to_string(),
                effective_from: d(2034, 3, 1),
                effective_to: Some(d(2034, 3, 31)),
                priority: 5,
                is_active: true,
                reason: None,
            },
        )
        .await
        .unwrap();

        channel_repo::insert_commission_rule(
            &pool,
            999303,
            999101,
            &ChannelCommissionRuleValues {
                commission_type: "percentage".to_string(),
                value: Decimal::from(18),
                scope: "per_booking".to_string(),
                effective_from: d(2034, 3, 10),
                effective_to: Some(d(2034, 3, 20)),
                priority: 15,
                is_active: true,
                reason: None,
            },
        )
        .await
        .unwrap();

        let ccr_conflict = channel_repo::insert_commission_rule(
            &pool,
            999303,
            999101,
            &ChannelCommissionRuleValues {
                commission_type: "percentage".to_string(),
                value: Decimal::from(16),
                scope: "per_booking".to_string(),
                effective_from: d(2034, 3, 15),
                effective_to: Some(d(2034, 3, 25)),
                priority: 5,
                is_active: true,
                reason: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(ccr_conflict, ApiError::Conflict(_)));

        let _ = sqlx::query("DELETE FROM room_rates WHERE rate_plan_id = 999301")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM rate_plans WHERE id = 999301")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM room_types WHERE id = 999302")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM channel_pricing_rules WHERE channel_id = 999303")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM channel_commission_rules WHERE channel_id = 999303")
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM booking_channels WHERE id = 999303")
            .execute(&pool)
            .await;
    }
}
