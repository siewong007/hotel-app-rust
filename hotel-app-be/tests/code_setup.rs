//! Integration tests for ADR 018 Phase 1 master code setup (`code_groups`,
//! `code_items`, `validate_support_conversation_category`, and legacy
//! `system_settings` compatibility shim).
//!
//! Skips cleanly when `DATABASE_URL` is unset. Fixture IDs live in `991_xxx`
//! and string codes use `tst991_*` / `TST991_*` prefixes.

#![allow(clippy::unwrap_used)]

mod postgres_tests {
    use chrono::{Duration, Utc};
    use hotel_app_be::core::error::ApiError;
    use hotel_app_be::modules::code_setup::models::{
        CreateCodeGroupInput, CreateCodeItemInput, ReorderCodeItemsInput, UpdateCodeItemInput,
    };
    use hotel_app_be::modules::code_setup::service as code_service;
    use hotel_app_be::modules::settings::models::SystemSettingUpdate;
    use hotel_app_be::modules::settings::service as settings_service;
    use sqlx::{PgPool, postgres::PgPoolOptions};

    fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
        static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
            std::sync::OnceLock::new();
        LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!("Skipping PostgreSQL code_setup tests because DATABASE_URL is not set");
                return None;
            }
        };
        let guard = pg_serial_lock().lock_owned().await;
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .connect(&database_url)
            .await
            .expect("failed to connect to PostgreSQL test database");
        Some((pool, guard))
    }

    static STAFF_READY: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

    async fn ensure_staff_users(pool: &PgPool) {
        STAFF_READY
            .get_or_init(|| async {
                sqlx::query(
                    "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) \
                     OVERRIDING SYSTEM VALUE VALUES \
                       (998101, 'tst998_admin', 'tst998-admin@example.invalid', 'Test 998 Admin', 'staff', true, true), \
                       (998102, 'tst998_editor', 'tst998-editor@example.invalid', 'Test 998 Editor', 'staff', true, true) \
                     ON CONFLICT DO NOTHING",
                )
                .execute(pool)
                .await
                .unwrap();

                sqlx::query(
                    "INSERT INTO roles (name, display_name, description, is_system_role) \
                     VALUES ('tst991_code_editor', 'Test Code Editor', 'Test settings editor role', false) \
                     ON CONFLICT (name) DO NOTHING",
                )
                .execute(pool)
                .await
                .unwrap();

                sqlx::query(
                    "INSERT INTO role_permissions (role_id, permission_id) \
                     SELECT r.id, p.id FROM roles r, permissions p \
                     WHERE r.name = 'tst991_code_editor' AND p.name IN ('settings:update', 'settings:read') \
                     ON CONFLICT DO NOTHING",
                )
                .execute(pool)
                .await
                .unwrap();

                sqlx::query(
                    "INSERT INTO user_roles (user_id, role_id, assigned_by) \
                     SELECT 998101, r.id, 998101 FROM roles r WHERE r.name = 'admin' \
                     ON CONFLICT DO NOTHING",
                )
                .execute(pool)
                .await
                .unwrap();

                sqlx::query(
                    "INSERT INTO user_roles (user_id, role_id, assigned_by) \
                     SELECT 998102, r.id, 998101 FROM roles r WHERE r.name = 'tst991_code_editor' \
                     ON CONFLICT DO NOTHING",
                )
                .execute(pool)
                .await
                .unwrap();

                hotel_app_be::core::rbac_cache::clear_all();
            })
            .await;
    }

    async fn cleanup(pool: &PgPool) {
        let _ = sqlx::query("DELETE FROM support_conversations WHERE guest_id = 991201")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM bookings WHERE id = 991101 OR cancellation_reason = 'tst991_referenced_reason'")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM guests WHERE id = 991201")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM rooms WHERE id = 991301")
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM room_types WHERE id = 991401")
            .execute(pool)
            .await;
        let _ = sqlx::query(
            "DELETE FROM code_items WHERE group_code = 'TST991_GROUP' OR code LIKE 'tst991_%' OR code LIKE 'TST991_%'",
        )
        .execute(pool)
        .await;
        let _ = sqlx::query("DELETE FROM code_groups WHERE group_code = 'TST991_GROUP'")
            .execute(pool)
            .await;
        let _ = sqlx::query(
            "UPDATE system_settings SET updated_by = NULL WHERE updated_by IN (991001, 998101, 998102)",
        )
        .execute(pool)
        .await;
    }

    #[tokio::test]
    async fn code_setup_crud_public_effective_and_rbac_work() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        ensure_staff_users(&pool).await;
        cleanup(&pool).await;

        let admin_id = 998101;
        let editor_id = 998102;

        // Public codes endpoint filters to is_public groups & active effective window + resolves locale
        let public = code_service::get_public_codes(&pool, Some("en"))
            .await
            .unwrap();
        assert!(public.contains_key("PAYMENT_METHOD"));
        assert!(!public.contains_key("RATE_CODE"));

        // Non-manage editor cannot write to restricted financial group PAYMENT_METHOD
        let err = code_service::create_item(
            &pool,
            "PAYMENT_METHOD",
            CreateCodeItemInput {
                code: "tst991_pay".to_string(),
                label: "Blocked Pay".to_string(),
                labels: None,
                short_code: None,
                parent_item_id: None,
                sort_order: None,
                is_default: None,
                is_active: None,
                effective_from: None,
                effective_to: None,
                metadata: None,
            },
            editor_id,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ApiError::Forbidden(_)));

        // Create custom public group & items (including expired + future + localized item)
        let group = code_service::create_group(
            &pool,
            CreateCodeGroupInput {
                group_code: "TST991_GROUP".to_string(),
                name: "Test Custom Group".to_string(),
                description: Some("Integration test group".to_string()),
                parent_group_code: None,
                is_public: Some(true),
                allow_custom_items: Some(true),
                metadata_schema: None,
            },
            admin_id,
        )
        .await
        .unwrap();
        assert_eq!(group.group_code, "TST991_GROUP");

        let today = Utc::now().date_naive();
        let active_item = code_service::create_item(
            &pool,
            "TST991_GROUP",
            CreateCodeItemInput {
                code: "tst991_active".to_string(),
                label: "Active Choice".to_string(),
                labels: Some(serde_json::json!({ "en": "Active Choice", "ms": "Pilihan Aktif" })),
                short_code: Some("AC".to_string()),
                parent_item_id: None,
                sort_order: Some(10),
                is_default: Some(true),
                is_active: Some(true),
                effective_from: Some(today - Duration::days(1)),
                effective_to: Some(today + Duration::days(5)),
                metadata: None,
            },
            editor_id,
        )
        .await
        .unwrap();

        let _expired_item = code_service::create_item(
            &pool,
            "TST991_GROUP",
            CreateCodeItemInput {
                code: "tst991_expired".to_string(),
                label: "Expired Choice".to_string(),
                labels: None,
                short_code: None,
                parent_item_id: None,
                sort_order: Some(20),
                is_default: Some(false),
                is_active: Some(true),
                effective_from: Some(today - Duration::days(10)),
                effective_to: Some(today - Duration::days(2)),
                metadata: None,
            },
            editor_id,
        )
        .await
        .unwrap();

        // Duplicate code -> Conflict
        let dup_err = code_service::create_item(
            &pool,
            "TST991_GROUP",
            CreateCodeItemInput {
                code: "tst991_active".to_string(),
                label: "Dup".to_string(),
                labels: None,
                short_code: None,
                parent_item_id: None,
                sort_order: None,
                is_default: None,
                is_active: None,
                effective_from: None,
                effective_to: None,
                metadata: None,
            },
            editor_id,
        )
        .await
        .unwrap_err();
        assert!(matches!(dup_err, ApiError::Conflict(_)));

        // Reorder and check public projection skips expired item and resolves ms locale
        let second_item = code_service::create_item(
            &pool,
            "TST991_GROUP",
            CreateCodeItemInput {
                code: "tst991_second".to_string(),
                label: "Second Choice".to_string(),
                labels: None,
                short_code: None,
                parent_item_id: None,
                sort_order: Some(30),
                is_default: Some(true), // swaps default away from active_item
                is_active: Some(true),
                effective_from: None,
                effective_to: None,
                metadata: None,
            },
            editor_id,
        )
        .await
        .unwrap();
        assert!(second_item.is_default);

        let reordered = code_service::reorder_items(
            &pool,
            "TST991_GROUP",
            ReorderCodeItemsInput {
                item_ids: vec![second_item.id, active_item.id, _expired_item.id],
            },
            editor_id,
        )
        .await
        .unwrap();
        assert_eq!(reordered[0].code, "tst991_second");

        let public_ms = code_service::get_public_codes(&pool, Some("ms"))
            .await
            .unwrap();
        let group_public = public_ms.get("TST991_GROUP").unwrap();
        assert_eq!(group_public.len(), 2);
        assert_eq!(group_public[0].code, "tst991_second");
        assert_eq!(group_public[1].resolved_label, "Pilihan Aktif");

        // System item cannot be hard deleted
        let sys_items = code_service::list_items(&pool, "RATE_CODE", false, None)
            .await
            .unwrap();
        let rack = sys_items.iter().find(|i| i.code == "RACK").unwrap();
        let sys_del_err = code_service::delete_item(&pool, "RATE_CODE", rack.id, admin_id)
            .await
            .unwrap_err();
        assert!(matches!(sys_del_err, ApiError::Conflict(_)));

        // Deleting unreferenced custom item succeeds
        code_service::delete_item(&pool, "TST991_GROUP", second_item.id, admin_id)
            .await
            .unwrap();

        cleanup(&pool).await;
    }

    #[tokio::test]
    async fn support_trigger_and_settings_shim_stay_in_sync() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        ensure_staff_users(&pool).await;
        cleanup(&pool).await;
        let admin_id = 998101;

        // Add custom SUPPORT_CATEGORY item and confirm support_conversations trigger allows it
        let custom_cat = code_service::create_item(
            &pool,
            "SUPPORT_CATEGORY",
            CreateCodeItemInput {
                code: "tst991_shuttle".to_string(),
                label: "Airport Shuttle".to_string(),
                labels: None,
                short_code: None,
                parent_item_id: None,
                sort_order: Some(99),
                is_default: Some(false),
                is_active: Some(true),
                effective_from: None,
                effective_to: None,
                metadata: None,
            },
            admin_id,
        )
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO guests (id, nick_name) OVERRIDING SYSTEM VALUE VALUES (991201, 'TST991 Guest') ON CONFLICT DO NOTHING",
        )
        .execute(&pool)
        .await
        .unwrap();

        let inserted = sqlx::query(
            "INSERT INTO support_conversations (conversation_number, guest_id, subject, category) VALUES ('SUP-TST-991-01', 991201, 'Need shuttle', 'tst991_shuttle')",
        )
        .execute(&pool)
        .await;
        assert!(
            inserted.is_ok(),
            "custom active SUPPORT_CATEGORY must be accepted: {:?}",
            inserted.err()
        );

        // Unknown/invalid support category rejected by DB trigger
        let bad = sqlx::query(
            "INSERT INTO support_conversations (conversation_number, guest_id, subject, category) VALUES ('SUP-TST-991-02', 991201, 'Invalid cat', 'tst991_nonexistent')",
        )
        .execute(&pool)
        .await;
        assert!(bad.is_err(), "unknown SUPPORT_CATEGORY must be rejected");

        // Referenced item cannot be hard deleted, but can be deactivated
        let del_ref_err =
            code_service::delete_item(&pool, "SUPPORT_CATEGORY", custom_cat.id, admin_id)
                .await
                .unwrap_err();
        assert!(matches!(del_ref_err, ApiError::Conflict(_)));

        let deactivated = code_service::update_item(
            &pool,
            "SUPPORT_CATEGORY",
            custom_cat.id,
            UpdateCodeItemInput {
                code: None,
                label: None,
                labels: None,
                short_code: None,
                parent_item_id: None,
                sort_order: None,
                is_default: None,
                is_active: Some(false),
                effective_from: None,
                effective_to: None,
                metadata: None,
            },
            admin_id,
        )
        .await
        .unwrap();
        assert!(!deactivated.is_active);

        // Compatibility shim: settings reads reflect code_items and legacy update syncs into code_items
        let orig_rate_codes = settings_service::get_rate_codes(&pool).await.unwrap();
        let mut next = orig_rate_codes.rate_codes.clone();
        next.push("TST991_PKG".to_string());
        let json = serde_json::to_string(&next).unwrap();
        settings_service::update_system_setting(
            &pool,
            "rate_codes",
            SystemSettingUpdate { value: json },
            admin_id,
        )
        .await
        .unwrap();

        let after_update = settings_service::get_rate_codes(&pool).await.unwrap();
        assert!(after_update.rate_codes.contains(&"TST991_PKG".to_string()));

        let rate_items = code_service::list_items(&pool, "RATE_CODE", false, None)
            .await
            .unwrap();
        assert!(rate_items.iter().any(|item| item.code == "TST991_PKG"));

        // Restore original rate_codes cleanly
        let orig_json = serde_json::to_string(&orig_rate_codes.rate_codes).unwrap();
        settings_service::update_system_setting(
            &pool,
            "rate_codes",
            SystemSettingUpdate { value: orig_json },
            admin_id,
        )
        .await
        .unwrap();

        cleanup(&pool).await;
    }
}
