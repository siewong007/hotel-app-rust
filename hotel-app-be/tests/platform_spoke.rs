//! Contract, fail-closed auth, and live-PG tests for the `vps-core` spoke endpoints.

#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt as _;

use hotel_app_be::core::error::ApiError;
use hotel_app_be::modules::platform::handlers::verify_platform_token_with;
use hotel_app_be::modules::platform::models::{
    PLATFORM_TOKEN_HEADER, PlatformActionItem, PlatformActionSeverity, PlatformHealthReport,
    PlatformHealthStatus, PlatformKpiMetric, PlatformSummaryReport,
};
use hotel_app_be::modules::platform::service::{build_health, build_manifest, build_summary};
use hotel_app_be::routes::create_router;

#[test]
fn verify_platform_token_fails_closed_when_unconfigured_or_mismatched() {
    let mut headers = HeaderMap::new();

    // Missing/blank server token -> 503 ServiceUnavailable
    assert!(matches!(
        verify_platform_token_with(&headers, None),
        Err(ApiError::ServiceUnavailable(_))
    ));
    assert!(matches!(
        verify_platform_token_with(&headers, Some("   ")),
        Err(ApiError::ServiceUnavailable(_))
    ));

    // Missing header -> 401 Unauthorized
    assert!(matches!(
        verify_platform_token_with(&headers, Some("spoke-secret")),
        Err(ApiError::Unauthorized(_))
    ));

    // Wrong header -> 401 Unauthorized
    headers.insert(PLATFORM_TOKEN_HEADER, HeaderValue::from_static("wrong"));
    assert!(matches!(
        verify_platform_token_with(&headers, Some("spoke-secret")),
        Err(ApiError::Unauthorized(_))
    ));

    // Exact match -> Ok
    headers.insert(
        PLATFORM_TOKEN_HEADER,
        HeaderValue::from_static("spoke-secret"),
    );
    assert!(verify_platform_token_with(&headers, Some("spoke-secret")).is_ok());
}

#[test]
fn wire_dtos_serialize_matching_vps_contracts_v1() {
    let manifest_val = serde_json::to_value(build_manifest()).unwrap();
    assert_eq!(manifest_val["protocol_version"], "1.0");
    assert_eq!(manifest_val["service_id"], "saliminn");
    assert!(
        manifest_val["links"]
            .as_array()
            .is_some_and(|l| !l.is_empty())
    );

    let health_val = serde_json::to_value(PlatformHealthReport {
        status: PlatformHealthStatus::Ok,
        db_ok: true,
        uptime_secs: Some(42),
        last_backup_at: None,
        message: None,
    })
    .unwrap();
    assert_eq!(health_val["status"], "ok");
    assert_eq!(health_val["db_ok"], true);

    let summary_val = serde_json::to_value(PlatformSummaryReport {
        period_label: "Today (2026-12-15)".into(),
        generated_at: "2026-12-15T12:00:00Z".into(),
        kpis: vec![PlatformKpiMetric {
            key: "occupancy".into(),
            label: "Occupancy".into(),
            value: "84.0".into(),
            unit: Some("%".into()),
            delta_pct: None,
        }],
        pending_actions: vec![PlatformActionItem {
            id: "bank_transfer_approvals".into(),
            title: "Pending Bank-Transfer Approvals".into(),
            count: 2,
            severity: PlatformActionSeverity::High,
            deep_link: "/payment-approvals".into(),
        }],
    })
    .unwrap();
    assert_eq!(summary_val["kpis"][0]["key"], "occupancy");
    assert_eq!(summary_val["pending_actions"][0]["severity"], "high");
}

#[tokio::test]
async fn router_manifest_returns_503_when_token_not_configured() {
    if hotel_app_be::core::config::try_get().is_none() {
        // SAFETY: `platform_spoke` runs as an isolated integration test binary;
        // `init_from_env()` only reads these before spawning worker tasks.
        unsafe {
            if std::env::var_os("DATABASE_URL").is_none() {
                std::env::set_var(
                    "DATABASE_URL",
                    "postgres://hotel_app:pass@127.0.0.1:5432/hotel_management",
                );
            }
            if std::env::var_os("JWT_SECRET").is_none() {
                std::env::set_var("JWT_SECRET", "hotel-app-be-platform-spoke-test-secret-32c");
            }
        }
        hotel_app_be::core::config::init_from_env()
            .expect("test app configuration must initialize");
    }

    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://hotel_app:pass@127.0.0.1:5432/hotel_management")
        .unwrap();
    let app = create_router(pool);

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/platform/manifest")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Assuming PLATFORM_HUB_TOKEN is unset in the test environment, endpoint fails closed.
    if std::env::var("PLATFORM_HUB_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .is_none()
    {
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    } else {
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn live_pg_health_and_summary_builders_succeed() {
    let Ok(database_url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&database_url)
        .await
        .unwrap();

    let health = build_health(&pool).await;
    assert_eq!(health.status, PlatformHealthStatus::Ok);
    assert!(health.db_ok);

    let summary = build_summary(&pool).await.unwrap();
    assert_eq!(summary.kpis.len(), 4);
}
