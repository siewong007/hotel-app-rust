//! Live-PostgreSQL integration tests for Notifications v2:
//! - Transactional template strict `(code, locale)` override resolution & isolation
//! - Transactional template variable escaping vs plain-text subject rendering
//! - Override reset restoring compiled localized defaults immediately
//! - Operational alert webhook test endpoint failure behavior when unconfigured
//!
//! Skipped cleanly when `DATABASE_URL` is unset.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;

use axum::extract::State;
use hotel_app_be::core::error::ApiError;
use hotel_app_be::core::i18n::Locale;
use hotel_app_be::modules::communications::email_layout;
use hotel_app_be::modules::communications::models::TemplateInput;
use hotel_app_be::modules::communications::service as comms_service;
use hotel_app_be::modules::communications::transactional_templates::{self, OverrideCta};
use hotel_app_be::modules::system::handlers as system_handlers;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

const ACTOR_ID: i64 = 981_001;

fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => url,
        _ => return None,
    };
    let guard = pg_serial_lock().lock_owned().await;
    let pool = PgPoolOptions::new()
        .max_connections(3)
        .connect(&database_url)
        .await
        .expect("failed to connect to PostgreSQL test database");
    Some((pool, guard))
}

async fn seed_staff_with_permissions(pool: &PgPool, actor_id: i64, perms: &[&str]) {
    sqlx::query(
        "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) \
         OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 'staff', true, true) \
         ON CONFLICT (id) DO UPDATE SET username = EXCLUDED.username, is_active = true",
    )
    .bind(actor_id)
    .bind(format!("notif_actor_{actor_id}"))
    .bind(format!("notif-actor-{actor_id}@hotel.local"))
    .bind("Notifications V2 Actor")
    .execute(pool)
    .await
    .unwrap();

    let role_name = format!("notif_v2_role_{actor_id}");
    sqlx::query(
        "INSERT INTO roles (name, display_name, description, is_system_role, priority) \
         VALUES ($1, $1, 'notifications v2 test role', false, 50) \
         ON CONFLICT (name) DO NOTHING",
    )
    .bind(&role_name)
    .execute(pool)
    .await
    .unwrap();

    let role_id: i64 = sqlx::query_scalar("SELECT id FROM roles WHERE name = $1")
        .bind(&role_name)
        .fetch_one(pool)
        .await
        .unwrap();

    for perm in perms {
        let perm_id: Option<i64> = sqlx::query_scalar("SELECT id FROM permissions WHERE name = $1")
            .bind(perm)
            .fetch_optional(pool)
            .await
            .unwrap();
        let perm_id = match perm_id {
            Some(id) => id,
            None => sqlx::query_scalar(
                "INSERT INTO permissions (name, resource, action, description) \
                 VALUES ($1, 'system', 'manage', $1) RETURNING id",
            )
            .bind(perm)
            .fetch_one(pool)
            .await
            .unwrap(),
        };
        sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(role_id)
        .bind(perm_id)
        .execute(pool)
        .await
        .unwrap();
    }

    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(actor_id)
        .bind(role_id)
        .execute(pool)
        .await
        .unwrap();
}

async fn cleanup_room_assigned_overrides(pool: &PgPool) {
    sqlx::query(
        "DELETE FROM email_templates WHERE code = 'room_assigned' AND category = 'transactional'",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn transactional_override_respects_strict_locale_isolation_and_reset() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    seed_staff_with_permissions(
        &pool,
        ACTOR_ID,
        &[
            "communications:read",
            "communications:compose",
            "communications:manage",
        ],
    )
    .await;
    cleanup_room_assigned_overrides(&pool).await;

    // 1. Create an active English override ONLY.
    let created = comms_service::create_template(
        &pool,
        ACTOR_ID,
        TemplateInput {
            code: "room_assigned".into(),
            name: "Room Ready EN Custom".into(),
            subject: "Custom EN Subject for {{guest_name}}".into(),
            body_html: "<p>Welcome {{guest_name}} to room {{room_number}}</p>".into(),
            body_text: Some("Plain EN welcome {{guest_name}} room {{room_number}}".into()),
            variables: Some(vec!["guest_name".into(), "room_number".into()]),
            locale: Some("en".into()),
            category: Some("transactional".into()),
            is_active: Some(true),
        },
        None,
        None,
    )
    .await
    .expect("create_template must succeed");
    assert_eq!(created.locale, "en");
    assert_eq!(created.category, "transactional");

    let vars = HashMap::from([
        ("guest_name".to_string(), "Amina & Co <VIP>".to_string()),
        ("room_number".to_string(), "508".to_string()),
    ]);
    let portal = email_layout::absolute_url("/portal");

    // 2. English lookup uses DB override with HTML-escaped HTML body & plain subject.
    let (en_subj, en_html, en_text) = transactional_templates::resolve_override_or_default(
        &pool,
        "room_assigned",
        Locale::default_locale(),
        &vars,
        "Pre",
        "Heading",
        Some(OverrideCta {
            label: "Open",
            url: &portal,
        }),
        || {
            (
                "COMPILED_EN_FALLBACK".to_string(),
                "<p>COMPILED_EN_FALLBACK</p>".to_string(),
                "COMPILED_EN_FALLBACK".to_string(),
            )
        },
    )
    .await;
    assert_eq!(en_subj, "Custom EN Subject for Amina & Co <VIP>");
    assert!(en_html.contains("Amina &amp; Co &lt;VIP&gt; to room 508"));
    assert!(!en_html.contains("<VIP>"));
    assert!(en_text.contains("Plain EN welcome Amina & Co <VIP> room 508"));

    // 3. Malay lookup MUST NOT fall back to the English DB override! It must invoke fallback.
    let ms_locale = Locale::parse("ms").unwrap();
    let (ms_subj, ms_html, ms_text) = transactional_templates::resolve_override_or_default(
        &pool,
        "room_assigned",
        ms_locale,
        &vars,
        "PreMS",
        "HeadingMS",
        Some(OverrideCta {
            label: "Lihat",
            url: &portal,
        }),
        || {
            (
                "COMPILED_MS_DEFAULT".to_string(),
                "<p>COMPILED_MS_DEFAULT</p>".to_string(),
                "COMPILED_MS_DEFAULT".to_string(),
            )
        },
    )
    .await;
    assert_eq!(ms_subj, "COMPILED_MS_DEFAULT");
    assert_eq!(ms_html, "<p>COMPILED_MS_DEFAULT</p>");
    assert_eq!(ms_text, "COMPILED_MS_DEFAULT");

    // 4. Add a Malay override -> now `ms` gets the Malay override while `en` keeps its own.
    comms_service::create_template(
        &pool,
        ACTOR_ID,
        TemplateInput {
            code: "room_assigned".into(),
            name: "Room Ready MS Custom".into(),
            subject: "Subjek Khas {{room_number}}".into(),
            body_html: "<p>Bilik {{room_number}} sedia untuk {{guest_name}}</p>".into(),
            body_text: Some("Bilik {{room_number}} sedia".into()),
            variables: None,
            locale: Some("ms".into()),
            category: Some("transactional".into()),
            is_active: Some(true),
        },
        None,
        None,
    )
    .await
    .expect("ms override creation must succeed");

    let (ms_subj2, ms_html2, _) = transactional_templates::resolve_override_or_default(
        &pool,
        "room_assigned",
        ms_locale,
        &vars,
        "PreMS",
        "HeadingMS",
        None,
        || {
            (
                "COMPILED_MS_DEFAULT".to_string(),
                "<p>COMPILED_MS_DEFAULT</p>".to_string(),
                "COMPILED_MS_DEFAULT".to_string(),
            )
        },
    )
    .await;
    assert_eq!(ms_subj2, "Subjek Khas 508");
    assert!(ms_html2.contains("Bilik 508 sedia untuk Amina &amp; Co &lt;VIP&gt;"));

    // 5. Reset the English override -> English immediately reverts to compiled default while MS stays.
    comms_service::reset_transactional_override(&pool, ACTOR_ID, "room_assigned", "en", None, None)
        .await
        .expect("reset override must succeed");

    let (en_subj_after, _, _) = transactional_templates::resolve_override_or_default(
        &pool,
        "room_assigned",
        Locale::default_locale(),
        &vars,
        "Pre",
        "Heading",
        None,
        || {
            (
                "COMPILED_EN_FALLBACK".to_string(),
                "<p>COMPILED_EN_FALLBACK</p>".to_string(),
                "COMPILED_EN_FALLBACK".to_string(),
            )
        },
    )
    .await;
    assert_eq!(en_subj_after, "COMPILED_EN_FALLBACK");

    cleanup_room_assigned_overrides(&pool).await;
}

#[tokio::test]
async fn system_test_alert_handler_returns_bad_request_when_unconfigured() {
    let Some((pool, _guard)) = setup_pg_pool().await else {
        return;
    };
    seed_staff_with_permissions(&pool, ACTOR_ID, &["settings:manage"]).await;

    let result = system_handlers::send_test_alert_handler(State(pool), ACTOR_ID, None, None).await;

    assert!(
        matches!(result, Err(ApiError::BadRequest(_))),
        "expected BadRequest when ALERT_WEBHOOK_URL is not configured, got {result:?}"
    );
}
