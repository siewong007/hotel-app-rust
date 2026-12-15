//! Live-PostgreSQL integration tests for Wave 1 Services, Trust, Guest Portal,
//! and PayPal Webhook Reconciliation.
//!
//! Fixture IDs live in the unused `952_000..952_999` band and are cleaned up
//! before and after each test. Skips cleanly when `DATABASE_URL` is unset.

#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header};
use chrono::NaiveDate;
use hotel_app_be::core;
use hotel_app_be::modules::payments::receipt_pdf::{
    FolioPdf, FolioServiceLine, render_folio_pdf, render_folio_pdf_with_services,
};
use hotel_app_be::modules::webhooks::handlers::record_reconciliation_alert;
use hotel_app_be::{AuthService, routes};
use serde_json::{Value, json};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use tower::ServiceExt;

static OWNED_FIXTURE_LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
    std::sync::OnceLock::new();

const TEST_JWT_SECRET: &str = "hotel-app-be-wave1-services-trust-32c!";
const PEER: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 242, 0, 1)), 42_000);

const MANAGER_ID: i64 = 952_001;
const RECEPTIONIST_ID: i64 = 952_002;
const ROOM_TYPE_ID: i64 = 952_101;
const ROOM_A_ID: i64 = 952_201;
const ROOM_B_ID: i64 = 952_202;
const ROOM_C_ID: i64 = 952_203;
const GUEST_CLEAN_ID: i64 = 952_301;
const GUEST_BLACKLISTED_ID: i64 = 952_302;
const GUEST_VIP_ID: i64 = 952_303;
const GUEST_OTHER_ID: i64 = 952_304;
const BOOKING_FOLIO_ID: i64 = 952_401;
const BOOKING_CHECKIN_DNR_ID: i64 = 952_402;
const BOOKING_PORTAL_CONFIRMED_ID: i64 = 952_403;
const BOOKING_PORTAL_CHECKEDOUT_ID: i64 = 952_404;

const GUEST_CLEAN_TOKEN: &str = "wave1_guest_clean_session_token_952301";
const GUEST_BLACKLISTED_TOKEN: &str = "wave1_guest_blacklisted_token_952302";

struct TestEnv {
    pool: PgPool,
    app: axum::Router,
    staff_tokens: HashMap<i64, String>,
    _guard: tokio::sync::OwnedMutexGuard<()>,
}

impl TestEnv {
    async fn setup() -> Option<Self> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!("Skipping wave1_services_trust tests: DATABASE_URL is not set");
                return None;
            }
        };
        let guard = OWNED_FIXTURE_LOCK
            .get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
            .clone()
            .lock_owned()
            .await;

        unsafe {
            std::env::set_var("JWT_SECRET", TEST_JWT_SECRET);
        }
        core::config::init_from_env().expect("test config must initialize");
        AuthService::init_jwt_secret(TEST_JWT_SECRET).expect("test JWT secret must initialize");

        let pool = PgPoolOptions::new()
            .max_connections(5)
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
            .expect("test DB connection");

        Self::cleanup(&pool).await;

        let mut staff_tokens = HashMap::new();
        for (uid, username, role) in [
            (MANAGER_ID, "w1_manager_952", "manager"),
            (RECEPTIONIST_ID, "w1_receptionist_952", "receptionist"),
        ] {
            sqlx::query(
                "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified, is_locked, is_super_admin) \
                 OVERRIDING SYSTEM VALUE \
                 VALUES ($1, $2, $3, 'Wave1 Actor', 'staff', true, true, false, false) \
                 ON CONFLICT (id) DO UPDATE SET username = EXCLUDED.username, is_active = true, is_verified = true",
            )
            .bind(uid)
            .bind(username)
            .bind(format!("{username}@hotel.local"))
            .execute(&pool)
            .await
            .unwrap();

            sqlx::query(
                "INSERT INTO user_roles (user_id, role_id) \
                 SELECT $1, id FROM roles WHERE name = $2 \
                 ON CONFLICT (user_id, role_id) DO NOTHING",
            )
            .bind(uid)
            .bind(role)
            .execute(&pool)
            .await
            .unwrap();

            let refresh = AuthService::generate_refresh_token();
            let sid = AuthService::store_refresh_token(
                &pool,
                uid,
                &refresh,
                1,
                Some("127.0.0.1"),
                Some("wave1-test"),
                None,
            )
            .await
            .unwrap();
            let jwt = AuthService::generate_session_jwt(
                uid,
                username.to_string(),
                vec![role.to_string()],
                sid,
            )
            .unwrap();
            staff_tokens.insert(uid, format!("Bearer {jwt}"));
        }
        core::rbac_cache::clear_all();

        sqlx::query(
            "INSERT INTO room_types (id, name, code, base_price, max_occupancy, is_active) \
             OVERRIDING SYSTEM VALUE \
             VALUES ($1, 'Wave1 Suite 952', 'W1S952', 200.00, 3, true)",
        )
        .bind(ROOM_TYPE_ID)
        .execute(&pool)
        .await
        .unwrap();

        for (rid, num) in [
            (ROOM_A_ID, "W1-952A"),
            (ROOM_B_ID, "W1-952B"),
            (ROOM_C_ID, "W1-952C"),
        ] {
            sqlx::query(
                "INSERT INTO rooms (id, room_number, room_type_id, status, is_active, is_smoking) \
                 OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'available', true, false)",
            )
            .bind(rid)
            .bind(num)
            .bind(ROOM_TYPE_ID)
            .execute(&pool)
            .await
            .unwrap();
        }

        // Clean guest, Blacklisted guest, VIP guest, Other guest
        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name, email, phone, ic_number, tourism_type, is_blacklisted, blacklist_reason, vip_status) \
             OVERRIDING SYSTEM VALUE VALUES \
             ($1, 'W1 Clean Guest', 'Clean', 'Guest', 'w1clean952@hotel.local', '+601110009521', '900101-14-9521', 'local', false, NULL, NULL), \
             ($2, 'W1 DNR Guest', 'Blocked', 'Guest', 'w1dnr952@hotel.local', '+601110009522', '900101-14-9522', 'local', true, 'Unpaid damages on prior stay', NULL), \
             ($3, 'W1 VIP Guest', 'Vip', 'Guest', 'w1vip952@hotel.local', '+601110009523', '900101-14-9523', 'local', false, NULL, 'platinum'), \
             ($4, 'W1 Other Guest', 'Other', 'Guest', 'w1other952@hotel.local', '+601110009524', '900101-14-9524', 'local', false, NULL, NULL)",
        )
        .bind(GUEST_CLEAN_ID)
        .bind(GUEST_BLACKLISTED_ID)
        .bind(GUEST_VIP_ID)
        .bind(GUEST_OTHER_ID)
        .execute(&pool)
        .await
        .unwrap();

        // Guest portal sessions
        for (gid, tok) in [
            (GUEST_CLEAN_ID, GUEST_CLEAN_TOKEN),
            (GUEST_BLACKLISTED_ID, GUEST_BLACKLISTED_TOKEN),
        ] {
            sqlx::query(
                "INSERT INTO guest_portal_sessions (guest_id, token_hash, expires_at) \
                 VALUES ($1, encode(sha256($2::bytea), 'hex'), now() + interval '2 hours')",
            )
            .bind(gid)
            .bind(tok)
            .execute(&pool)
            .await
            .unwrap();
        }

        // Seed fixture bookings in far future so dates never conflict with live data
        let d1 = NaiveDate::from_ymd_opt(2037, 4, 1).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2037, 4, 3).unwrap();
        let d3 = NaiveDate::from_ymd_opt(2037, 4, 5).unwrap();
        let d4 = NaiveDate::from_ymd_opt(2037, 4, 7).unwrap();
        let d5 = NaiveDate::from_ymd_opt(2037, 4, 9).unwrap();

        for (bid, bnum, gid, rid, ci, co, status) in [
            (
                BOOKING_FOLIO_ID,
                "BK-W1-952401",
                GUEST_CLEAN_ID,
                ROOM_A_ID,
                d1,
                d2,
                "checked_in",
            ),
            (
                BOOKING_CHECKIN_DNR_ID,
                "BK-W1-952402",
                GUEST_BLACKLISTED_ID,
                ROOM_C_ID,
                d2,
                d3,
                "confirmed",
            ),
            (
                BOOKING_PORTAL_CONFIRMED_ID,
                "BK-W1-952403",
                GUEST_CLEAN_ID,
                ROOM_B_ID,
                d3,
                d4,
                "confirmed",
            ),
            (
                BOOKING_PORTAL_CHECKEDOUT_ID,
                "BK-W1-952404",
                GUEST_CLEAN_ID,
                ROOM_B_ID,
                d4,
                d5,
                "checked_out",
            ),
        ] {
            sqlx::query(
                "INSERT INTO bookings (id, booking_number, guest_id, room_id, check_in_date, check_out_date, room_rate, subtotal, total_amount, status, payment_status, created_by) \
                 OVERRIDING SYSTEM VALUE \
                 VALUES ($1, $2, $3, $4, $5, $6, 200.00, 400.00, 400.00, $7, 'unpaid', $8)",
            )
            .bind(bid)
            .bind(bnum)
            .bind(gid)
            .bind(rid)
            .bind(ci)
            .bind(co)
            .bind(status)
            .bind(MANAGER_ID)
            .execute(&pool)
            .await
            .unwrap();
        }

        Some(Self {
            app: routes::create_router(pool.clone()),
            pool,
            staff_tokens,
            _guard: guard,
        })
    }

    async fn cleanup(pool: &PgPool) {
        let booking_ids = [
            BOOKING_FOLIO_ID,
            BOOKING_CHECKIN_DNR_ID,
            BOOKING_PORTAL_CONFIRMED_ID,
            BOOKING_PORTAL_CHECKEDOUT_ID,
        ];
        let guest_ids = [
            GUEST_CLEAN_ID,
            GUEST_BLACKLISTED_ID,
            GUEST_VIP_ID,
            GUEST_OTHER_ID,
        ];
        let room_ids = [ROOM_A_ID, ROOM_B_ID, ROOM_C_ID];
        let user_ids = [MANAGER_ID, RECEPTIONIST_ID];

        sqlx::query("DELETE FROM booking_services WHERE booking_id = ANY($1) OR booking_id IN (SELECT id FROM bookings WHERE guest_id = ANY($2))")
            .bind(&booking_ids[..])
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM services WHERE code LIKE 'W1-%' OR name LIKE 'W1 %'")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM guest_reviews WHERE guest_id = ANY($1)")
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM staff_notifications WHERE subject LIKE 'review:%' OR subject LIKE 'paypal:W1-%'")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM guest_complimentary_credits WHERE guest_id = ANY($1)")
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_blocks WHERE room_id = ANY($1)")
            .bind(&room_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM guest_portal_sessions WHERE guest_id = ANY($1)")
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM consent_records WHERE guest_id = ANY($1)")
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM payments WHERE booking_id = ANY($1) OR booking_id IN (SELECT id FROM bookings WHERE guest_id = ANY($2))")
            .bind(&booking_ids[..])
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM invoices WHERE booking_id = ANY($1) OR booking_id IN (SELECT id FROM bookings WHERE guest_id = ANY($2))")
            .bind(&booking_ids[..])
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM booking_history WHERE booking_id = ANY($1) OR booking_id IN (SELECT id FROM bookings WHERE guest_id = ANY($2))")
            .bind(&booking_ids[..])
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM booking_modifications WHERE booking_id = ANY($1) OR booking_id IN (SELECT id FROM bookings WHERE guest_id = ANY($2))")
            .bind(&booking_ids[..])
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_history WHERE room_id = ANY($1)")
            .bind(&room_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_status_change_log WHERE room_id = ANY($1)")
            .bind(&room_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_events WHERE room_id = ANY($1)")
            .bind(&room_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "DELETE FROM bookings WHERE id = ANY($1) OR guest_id = ANY($2) OR room_id = ANY($3)",
        )
        .bind(&booking_ids[..])
        .bind(&guest_ids[..])
        .bind(&room_ids[..])
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM guests WHERE id = ANY($1) OR email = 'w1dnr952@hotel.local'")
            .bind(&guest_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM rooms WHERE id = ANY($1)")
            .bind(&room_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_types WHERE id = $1 OR code = 'W1S952'")
            .bind(ROOM_TYPE_ID)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM refresh_tokens WHERE user_id = ANY($1)")
            .bind(&user_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM user_roles WHERE user_id = ANY($1)")
            .bind(&user_ids[..])
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM users WHERE id = ANY($1)")
            .bind(&user_ids[..])
            .execute(pool)
            .await
            .unwrap();
    }

    async fn call(
        &self,
        method: Method,
        uri: &str,
        bearer: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .extension(ConnectInfo(PEER));
        if let Some(auth) = bearer {
            builder = builder.header(header::AUTHORIZATION, auth);
        }
        let req = match body {
            Some(v) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&v).unwrap()))
                .unwrap(),
            None => builder.body(Body::empty()).unwrap(),
        };
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 10 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec();
        (status, bytes)
    }

    async fn call_json(
        &self,
        method: Method,
        uri: &str,
        bearer: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let (status, bytes) = self.call(method, uri, bearer, body).await;
        let val = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes).to_string() }));
        (status, val)
    }
}

#[tokio::test]
async fn services_catalog_folio_windows_void_and_receipt_pdf() {
    let Some(env) = TestEnv::setup().await else {
        return;
    };
    let manager = env.staff_tokens[&MANAGER_ID].as_str();
    let receptionist = env.staff_tokens[&RECEPTIONIST_ID].as_str();

    // Receptionist lacks bookings:manage -> 403 on catalog create
    let (st, _) = env
        .call_json(
            Method::POST,
            "/api/services",
            Some(receptionist),
            Some(json!({
                "name": "W1 Unauth Service",
                "category": "extras",
                "unit_price": 10.00
            })),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Manager creates two services: one guest-selectable taxable, one internal non-taxable
    let (st, svc_guest) = env
        .call_json(
            Method::POST,
            "/api/services",
            Some(manager),
            Some(json!({
                "code": "W1-SPA",
                "name": "W1 Spa Massage",
                "category": "wellness",
                "department_code": "spa",
                "unit_price": 100.00,
                "tax_rate": 8.00,
                "is_taxable": true,
                "is_guest_selectable": true,
                "sort_order": 5
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "create service: {svc_guest}");
    let spa_id = svc_guest["id"].as_i64().unwrap();

    let (st, svc_unused) = env
        .call_json(
            Method::POST,
            "/api/services",
            Some(manager),
            Some(json!({
                "code": "W1-MINIBAR",
                "name": "W1 Unused Minibar",
                "category": "minibar",
                "unit_price": 25.00,
                "is_taxable": false,
                "is_guest_selectable": false
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let unused_id = svc_unused["id"].as_i64().unwrap();

    // Public catalog lists active guest-selectable services only
    let (st, public_list) = env
        .call_json(Method::GET, "/api/booking/services", None, None)
        .await;
    assert_eq!(st, StatusCode::OK);
    let public_arr = public_list.as_array().unwrap();
    assert!(public_arr.iter().any(|item| item["id"] == spa_id));
    assert!(!public_arr.iter().any(|item| item["id"] == unused_id));

    // Delete unreferenced service actually deletes
    let (st, del_unused) = env
        .call_json(
            Method::DELETE,
            &format!("/api/services/{unused_id}"),
            Some(manager),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(del_unused["deleted"], json!(true));

    // Add guest-window and company-window charges to BOOKING_FOLIO_ID
    let (st, guest_item) = env
        .call_json(
            Method::POST,
            &format!("/api/bookings/{BOOKING_FOLIO_ID}/services"),
            Some(receptionist),
            Some(json!({
                "service_id": spa_id,
                "quantity": 2,
                "folio_window": "guest",
                "notes": "Evening slot\u{0007}"
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "add guest service: {guest_item}");
    assert_eq!(guest_item["tax_amount"], json!("16.00"));
    assert_eq!(guest_item["total_price"], json!("216.00"));
    let guest_item_id = guest_item["id"].as_str().unwrap().to_string();

    let (st, company_item) = env
        .call_json(
            Method::POST,
            &format!("/api/bookings/{BOOKING_FOLIO_ID}/services"),
            Some(receptionist),
            Some(json!({
                "service_id": spa_id,
                "quantity": 1,
                "folio_window": "company"
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let company_item_id = company_item["id"].as_str().unwrap().to_string();

    // Update guest item quantity -> tax/total recalculate
    let (st, patched) = env
        .call_json(
            Method::PATCH,
            &format!("/api/bookings/{BOOKING_FOLIO_ID}/services/{guest_item_id}"),
            Some(receptionist),
            Some(json!({ "quantity": 3, "status": "completed" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(patched["tax_amount"], json!("24.00"));
    assert_eq!(patched["total_price"], json!("324.00"));

    // Void company item without reason -> 400; with reason -> voided
    let (st, _) = env
        .call_json(
            Method::POST,
            &format!("/api/bookings/{BOOKING_FOLIO_ID}/services/{company_item_id}/void"),
            Some(receptionist),
            Some(json!({ "void_reason": "   " })),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, voided) = env
        .call_json(
            Method::POST,
            &format!("/api/bookings/{BOOKING_FOLIO_ID}/services/{company_item_id}/void"),
            Some(receptionist),
            Some(json!({ "void_reason": "Billed in error" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(voided["status"], json!("void"));
    assert_eq!(voided["void_reason"], json!("Billed in error"));

    // Totals exclude voided item
    let (st, folio_resp) = env
        .call_json(
            Method::GET,
            &format!("/api/bookings/{BOOKING_FOLIO_ID}/services"),
            Some(receptionist),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(folio_resp["totals"]["guest_subtotal"], json!("300.00"));
    assert_eq!(folio_resp["totals"]["guest_tax"], json!("24.00"));
    assert_eq!(folio_resp["totals"]["company_subtotal"], json!("0"));
    assert_eq!(folio_resp["totals"]["grand_total"], json!("324.00"));

    // Delete referenced service soft-deactivates instead of failing FK
    let (st, del_spa) = env
        .call_json(
            Method::DELETE,
            &format!("/api/services/{spa_id}"),
            Some(manager),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(del_spa["deleted"], json!(false));
    assert_eq!(del_spa["deactivated"], json!(true));
    assert_eq!(del_spa["service"]["is_active"], json!(false));

    // Receipt PDF rendering preserves 0-service baseline and renders service lines
    let folio = FolioPdf {
        hotel: "Salim Inn".to_string(),
        heading: "Invoice INV-W1-952".to_string(),
        subtitle: "Clean Guest".to_string(),
        rows: vec![("Total".to_string(), "MYR 400.00".to_string())],
        qr_payload: None,
    };
    assert_eq!(
        render_folio_pdf(&folio).unwrap(),
        render_folio_pdf_with_services(&folio, &[]).unwrap()
    );
    let with_svc_pdf = render_folio_pdf_with_services(
        &folio,
        &[FolioServiceLine {
            label: "W1 Spa Massage x3 (guest)".to_string(),
            amount: "MYR 324.00".to_string(),
        }],
    )
    .unwrap();
    assert!(with_svc_pdf.starts_with(b"%PDF"));

    TestEnv::cleanup(&env.pool).await;
}

#[tokio::test]
async fn dnr_blacklist_vip_advisory_credits_audit_and_room_blocks() {
    let Some(env) = TestEnv::setup().await else {
        return;
    };
    let manager = env.staff_tokens[&MANAGER_ID].as_str();
    let receptionist = env.staff_tokens[&RECEPTIONIST_ID].as_str();

    // 1. Check-in advisory surfaces blacklisted & VIP flags
    let (st, dnr_adv) = env
        .call_json(
            Method::GET,
            &format!("/api/bookings/checkin-advisory?guest_id={GUEST_BLACKLISTED_ID}"),
            Some(receptionist),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(dnr_adv["is_blacklisted"], json!(true));
    assert_eq!(
        dnr_adv["blacklist_reason"],
        json!("Unpaid damages on prior stay")
    );
    assert_eq!(dnr_adv["reason"], json!("guest_blacklisted"));

    let (st, vip_adv) = env
        .call_json(
            Method::GET,
            &format!("/api/bookings/checkin-advisory?guest_id={GUEST_VIP_ID}"),
            Some(receptionist),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(vip_adv["is_blacklisted"], json!(false));
    assert_eq!(vip_adv["vip_status"], json!("platinum"));
    assert_eq!(vip_adv["reason"], json!("vip_guest"));

    // 2. Staff booking create for blacklisted guest:
    //    - receptionist without bookings:manage -> 403 guest_blacklisted even with reason
    let (st, err_body) = env
        .call_json(
            Method::POST,
            "/api/bookings",
            Some(receptionist),
            Some(json!({
                "guest_id": GUEST_BLACKLISTED_ID,
                "room_id": ROOM_A_ID,
                "check_in_date": "2037-05-01",
                "check_out_date": "2037-05-03",
                "dnr_override_reason": "Tried by desk clerk"
            })),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(err_body["code"], json!("guest_blacklisted"));
    assert!(
        err_body["error"]
            .as_str()
            .unwrap()
            .contains("Unpaid damages on prior stay")
    );

    //    - manager with blank override reason -> 403 guest_blacklisted
    let (st, err_mgr) = env
        .call_json(
            Method::POST,
            "/api/bookings",
            Some(manager),
            Some(json!({
                "guest_id": GUEST_BLACKLISTED_ID,
                "room_id": ROOM_A_ID,
                "check_in_date": "2037-05-01",
                "check_out_date": "2037-05-03",
                "dnr_override_reason": "   "
            })),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(err_mgr["code"], json!("guest_blacklisted"));

    //    - manager with valid dnr_override_reason -> succeeds, persists override + AuditLog
    let (st, created) = env
        .call_json(
            Method::POST,
            "/api/bookings",
            Some(manager),
            Some(json!({
                "guest_id": GUEST_BLACKLISTED_ID,
                "room_id": ROOM_A_ID,
                "check_in_date": "2037-05-01",
                "check_out_date": "2037-05-03",
                "dnr_override_reason": "GM approved with security deposit\u{0007}"
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "manager override create: {created}");
    let created_id = created["id"].as_i64().unwrap();
    let row =
        sqlx::query("SELECT dnr_override_by, dnr_override_reason FROM bookings WHERE id = $1")
            .bind(created_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        row.get::<Option<i64>, _>("dnr_override_by"),
        Some(MANAGER_ID)
    );
    assert_eq!(
        row.get::<Option<String>, _>("dnr_override_reason")
            .as_deref(),
        Some("GM approved with security deposit")
    );

    // 3. Check-in of BOOKING_CHECKIN_DNR_ID: receptionist rejected, manager with reason succeeds
    let (st, checkin_err) = env
        .call_json(
            Method::POST,
            &format!("/api/bookings/{BOOKING_CHECKIN_DNR_ID}/checkin"),
            Some(receptionist),
            Some(json!({ "dnr_override_reason": "Desk override" })),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(checkin_err["code"], json!("guest_blacklisted"));

    let (st, checked_in) = env
        .call_json(
            Method::POST,
            &format!("/api/bookings/{BOOKING_CHECKIN_DNR_ID}/checkin"),
            Some(manager),
            Some(json!({ "dnr_override_reason": "Manager cleared at arrival" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "manager override checkin: {checked_in}");
    assert_eq!(checked_in["status"], json!("checked_in"));

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE action = 'booking_dnr_override' AND user_id = $1 AND resource_id = ANY($2)",
    )
    .bind(MANAGER_ID)
    .bind(&[created_id, BOOKING_CHECKIN_DNR_ID][..])
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(audit_count, 2);

    // 4. Guest credits PATCH & DELETE audit with acting user_id + sanitized notes
    let (st, _) = env
        .call_json(
            Method::POST,
            "/api/guests/credits",
            Some(manager),
            Some(json!({
                "guest_id": GUEST_CLEAN_ID,
                "room_type_id": ROOM_TYPE_ID,
                "nights": 3,
                "reason": "VIP recovery"
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let (st, upd_cred) = env
        .call_json(
            Method::PATCH,
            &format!("/api/guests/{GUEST_CLEAN_ID}/credits/{ROOM_TYPE_ID}"),
            Some(manager),
            Some(json!({ "nights_available": 2, "notes": "Adjusted\u{0007} note" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(upd_cred["credit"]["notes"], json!("Adjusted note"));

    let (st, _) = env
        .call_json(
            Method::DELETE,
            &format!("/api/guests/{GUEST_CLEAN_ID}/credits/{ROOM_TYPE_ID}"),
            Some(manager),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);

    let credit_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE user_id = $1 AND resource_id = $2 \
         AND action IN ('guest_complimentary_credits_updated', 'guest_complimentary_credits_deleted')",
    )
    .bind(MANAGER_ID)
    .bind(GUEST_CLEAN_ID)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(credit_audits, 2);

    // 5. Online & anonymous guest_booking rejects blacklisted guests cleanly
    let blk_bearer = format!("Bearer {GUEST_BLACKLISTED_TOKEN}");
    let (st, portal_blk) = env
        .call_json(
            Method::POST,
            "/api/guest-portal/me/bookings",
            Some(&blk_bearer),
            Some(json!({
                "client_request_id": "w1-dnr-portal-952",
                "room_type_id": ROOM_TYPE_ID,
                "check_in_date": "2037-06-01",
                "check_out_date": "2037-06-03",
                "adults": 1,
                "children": 0,
                "expected_total": "400.00",
                "consents": [
                    { "document": "terms_of_service", "version": "2026-11-18", "locale": "en", "granted": true },
                    { "document": "privacy_notice", "version": "2026-11-18", "locale": "en", "granted": true }
                ]
            })),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "portal_blk: {portal_blk}");
    assert_eq!(portal_blk["code"], json!("guest_blacklisted"));

    let (st, anon_blk) = env
        .call_json(
            Method::POST,
            "/api/booking/reservations",
            None,
            Some(json!({
                "client_request_id": "w1-dnr-anon-952-request-0001",
                "room_type_id": ROOM_TYPE_ID,
                "check_in_date": "2037-06-01",
                "check_out_date": "2037-06-03",
                "adults": 1,
                "children": 0,
                "expected_total": "400.00",
                "guest": {
                    "first_name": "Anon",
                    "last_name": "Blocked",
                    "email": "w1dnr952@hotel.local",
                    "phone": "+601110009529",
                    "tourism_type": "local"
                },
                "consents": [
                    { "document": "terms_of_service", "version": "2026-11-18", "locale": "en", "granted": true },
                    { "document": "privacy_notice", "version": "2026-11-18", "locale": "en", "granted": true }
                ]
            })),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "anon_blk: {anon_blk}");
    assert_eq!(anon_blk["code"], json!("guest_blacklisted"));

    // 6. Active room_blocks remove OOO/OOS rooms from guest_booking availability
    let block_start = NaiveDate::from_ymd_opt(2037, 7, 10).unwrap();
    let block_end = NaiveDate::from_ymd_opt(2037, 7, 13).unwrap();
    let before_cnt =
        hotel_app_be::modules::guest_booking::repository::GuestBookingRepository::available_count(
            &env.pool,
            ROOM_TYPE_ID,
            block_start,
            block_end,
        )
        .await
        .unwrap();
    assert_eq!(before_cnt, 3);

    sqlx::query(
        "INSERT INTO room_blocks (room_id, block_type, start_date, end_date, reason, status) \
         VALUES ($1, 'out_of_order', $2, $3, 'Plumbing', 'active')",
    )
    .bind(ROOM_B_ID)
    .bind(block_start)
    .bind(block_end)
    .execute(&env.pool)
    .await
    .unwrap();

    let after_cnt =
        hotel_app_be::modules::guest_booking::repository::GuestBookingRepository::available_count(
            &env.pool,
            ROOM_TYPE_ID,
            block_start,
            block_end,
        )
        .await
        .unwrap();
    assert_eq!(after_cnt, 2);

    TestEnv::cleanup(&env.pool).await;
}

#[tokio::test]
async fn guest_portal_review_invoice_pdf_and_requests() {
    let Some(env) = TestEnv::setup().await else {
        return;
    };
    let clean_bearer = format!("Bearer {GUEST_CLEAN_TOKEN}");
    let other_bearer = format!("Bearer {GUEST_BLACKLISTED_TOKEN}");

    // 1. Pre-arrival booking cannot be reviewed (400), non-owner gets 403
    let (st, _) = env
        .call_json(
            Method::POST,
            &format!("/api/guest-portal/me/bookings/{BOOKING_PORTAL_CONFIRMED_ID}/review"),
            Some(&clean_bearer),
            Some(json!({ "overall_rating": 5.0 })),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _) = env
        .call_json(
            Method::POST,
            &format!("/api/guest-portal/me/bookings/{BOOKING_PORTAL_CHECKEDOUT_ID}/review"),
            Some(&other_bearer),
            Some(json!({ "overall_rating": 5.0 })),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 2. Low rating (<= 2) creates guest_review, sets review_submitted_at, emits AuditLog + staff_notifications
    let (st, rev) = env
        .call_json(
            Method::POST,
            &format!("/api/guest-portal/me/bookings/{BOOKING_PORTAL_CHECKEDOUT_ID}/review"),
            Some(&clean_bearer),
            Some(json!({
                "overall_rating": 2.0,
                "cleanliness_rating": 2.0,
                "title": "AC was noisy",
                "content": "Room felt warm overnight"
            })),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "submit review: {rev}");
    let review_id = rev["id"].as_i64().unwrap();

    // Duplicate review blocked with 409 Conflict
    let (st, _) = env
        .call_json(
            Method::POST,
            &format!("/api/guest-portal/me/bookings/{BOOKING_PORTAL_CHECKEDOUT_ID}/review"),
            Some(&clean_bearer),
            Some(json!({ "overall_rating": 4.0 })),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);

    let notif_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM staff_notifications WHERE kind = 'low_guest_review' AND subject = $1",
    )
    .bind(format!("review:{review_id}"))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(notif_count, 1);

    // 3. Invoice PDF endpoint: non-owner gets 403, owner gets application/pdf bytes
    let (st, _) = env
        .call(
            Method::GET,
            &format!("/api/guest-portal/me/bookings/{BOOKING_PORTAL_CHECKEDOUT_ID}/invoice.pdf"),
            Some(&other_bearer),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, pdf_bytes) = env
        .call(
            Method::GET,
            &format!("/api/guest-portal/me/bookings/{BOOKING_PORTAL_CHECKEDOUT_ID}/invoice.pdf"),
            Some(&clean_bearer),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(pdf_bytes.starts_with(b"%PDF"));

    // 4. PATCH stay requests: updates special_requests, expected_arrival_time, smoking_preference
    let (st, req_upd) = env
        .call_json(
            Method::PATCH,
            &format!("/api/guest-portal/me/bookings/{BOOKING_PORTAL_CONFIRMED_ID}/requests"),
            Some(&clean_bearer),
            Some(json!({
                "special_requests": "High floor near lift\u{0007}",
                "expected_arrival_time": "17:30",
                "smoking_preference": "non_smoking"
            })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "update requests: {req_upd}");
    assert_eq!(req_upd["special_requests"], json!("High floor near lift"));
    assert_eq!(req_upd["expected_arrival_time"], json!("17:30"));
    assert_eq!(req_upd["smoking_preference"], json!("non_smoking"));

    // Checked-out booking rejects stay request edits
    let (st, _) = env
        .call_json(
            Method::PATCH,
            &format!("/api/guest-portal/me/bookings/{BOOKING_PORTAL_CHECKEDOUT_ID}/requests"),
            Some(&clean_bearer),
            Some(json!({ "expected_arrival_time": "18:00" })),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);

    TestEnv::cleanup(&env.pool).await;
}

#[tokio::test]
async fn paypal_webhook_refund_and_dispute_record_audit_and_deduped_staff_alert() {
    let Some(env) = TestEnv::setup().await else {
        return;
    };

    let event = json!({
        "id": "WH-W1-REFUND-952",
        "event_type": "PAYMENT.CAPTURE.REFUNDED",
        "resource": {
            "id": "W1-CAP-REFUND-952",
            "custom_id": format!("{BOOKING_FOLIO_ID}:952999"),
            "amount": { "value": "125.00", "currency_code": "MYR" }
        }
    });

    record_reconciliation_alert(
        &env.pool,
        IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10)),
        "WH-W1-REFUND-952",
        "PAYMENT.CAPTURE.REFUNDED",
        &event,
    )
    .await
    .unwrap();

    // Redelivery with same resource ID dedupes staff_notifications within 6h
    record_reconciliation_alert(
        &env.pool,
        IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10)),
        "WH-W1-REFUND-952-RETRY",
        "PAYMENT.CAPTURE.REFUNDED",
        &event,
    )
    .await
    .unwrap();

    let notif_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM staff_notifications \
         WHERE kind = 'paypal_webhook_conflict' AND subject = 'paypal:W1-CAP-REFUND-952'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(notif_count, 1);

    let meta = hotel_app_be::modules::system::notifications::derive_meta(
        "payments:read",
        "paypal_webhook_conflict",
        Some("paypal:W1-CAP-REFUND-952"),
        "PayPal capture refunded — reconcile payment",
    );
    assert_eq!(meta.priority, "urgent");
    assert_eq!(meta.action_url.as_deref(), Some("/payment-approvals"));

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs \
         WHERE action = 'paypal_webhook_reconciliation_alert' AND resource_id = 952999",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(audit_count, 2);

    TestEnv::cleanup(&env.pool).await;
}
