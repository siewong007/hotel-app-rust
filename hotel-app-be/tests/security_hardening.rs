//! Live-PostgreSQL regression suite covering the Phase 2 security hardening
//! fixes across auth refresh token replay detection, RBAC/teams boundaries,
//! booking/voucher invariants, guest portal session caps, settings typing and
//! permission elevation, and eKYC sensitive search gating.
//!
//! Opt-in via `DATABASE_URL` (`postgres:19` in local/CI runs). Judge real DB
//! coverage by wall-clock duration (>0.00s) and per-test execution.

#![allow(clippy::unwrap_used)]

use chrono::{Duration, Utc};
use hotel_app_be::AuthService;
use hotel_app_be::core::error::ApiError;
use hotel_app_be::modules::bookings as bookings_repo;
use hotel_app_be::modules::bookings::service as bookings_service;
use hotel_app_be::modules::ekyc::models::EkycListQuery;
use hotel_app_be::modules::ekyc::repository::EkycRepository;
use hotel_app_be::modules::guest_booking::models::VoucherPricing;
use hotel_app_be::modules::guest_booking::repository::{
    GuestBookingRepository, VoucherRedemptionValues,
};
use hotel_app_be::modules::guest_portal::session_repository::GuestPortalSessionRepository;
use hotel_app_be::modules::rbac::models::{AssignRoleInput, RouteAccessPolicyInput};
use hotel_app_be::modules::rbac::repository::RbacRepository;
use hotel_app_be::modules::rbac::service as rbac_service;
use hotel_app_be::modules::settings::models::SystemSettingUpdate;
use hotel_app_be::modules::settings::service as settings_service;
use hotel_app_be::modules::teams::models::TeamMemberInput;
use hotel_app_be::modules::teams::service as teams_service;
use rust_decimal::Decimal;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::sync::Mutex;

static SEQ: AtomicU64 = AtomicU64::new(1);

fn uniq_tag() -> String {
    format!(
        "sh_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

fn pg_serial_lock() -> Arc<Mutex<()>> {
    static LOCK: OnceLock<Arc<Mutex<()>>> = OnceLock::new();
    LOCK.get_or_init(|| Arc::new(Mutex::new(()))).clone()
}

async fn setup_pg() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("Skipping security_hardening test because DATABASE_URL is not set");
            return None;
        }
    };
    let guard = pg_serial_lock().lock_owned().await;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET app.allow_audit_mutation = 'on'")
                    .execute(conn)
                    .await
                    .map(|_| ())
            })
        })
        .connect(&url)
        .await
        .expect("connect PG");
    Some((pool, guard))
}

#[test]
fn password_validation_rejects_bcrypt_truncation_lengths() {
    let exactly_72 = format!("A1!{}", "a".repeat(69));
    let over_72 = format!("A1!{}", "a".repeat(70));
    assert!(AuthService::validate_password(&exactly_72).is_ok());
    assert!(AuthService::validate_password(&over_72).is_err());
}

#[tokio::test]
async fn refresh_rotation_writes_history_and_reuse_revokes_session() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();
    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, NULL, 'Refresh Security', 'staff', true, true) RETURNING id",
    )
    .bind(format!("ref_{tag}"))
    .bind(format!("ref-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let t1 = format!("t1-{tag}");
    let t2 = format!("t2-{tag}");

    let session_id = AuthService::store_refresh_token(&pool, user_id, &t1, 7, None, None, None)
        .await
        .unwrap();

    assert!(
        AuthService::is_session_active(&pool, user_id, &session_id)
            .await
            .unwrap()
    );
    assert!(
        !AuthService::is_session_active(&pool, user_id, "not-a-uuid")
            .await
            .unwrap()
    );

    let rotated = AuthService::rotate_refresh_token(&pool, &session_id, &t1, &t2, 7)
        .await
        .unwrap();
    assert!(rotated);

    // Replaying t1 must detect reuse via refresh_token_history and revoke the session family.
    let reused = AuthService::revoke_session_if_reused_refresh_token(&pool, &t1)
        .await
        .unwrap();
    assert_eq!(reused, Some((user_id, session_id.clone())));
    assert!(
        !AuthService::is_session_active(&pool, user_id, &session_id)
            .await
            .unwrap()
    );
    assert!(
        AuthService::validate_refresh_token(&pool, &t2)
            .await
            .unwrap()
            .is_none()
    );

    let _ = sqlx::query("DELETE FROM refresh_token_history WHERE user_id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn rbac_and_teams_block_guest_accounts_and_super_admin_exclusion() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let actor_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, is_super_admin) \
         VALUES ($1, $2, NULL, 'Super Actor', 'staff', true, true, true) RETURNING id",
    )
    .bind(format!("sup_{tag}"))
    .bind(format!("sup-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id) SELECT $1, id FROM roles WHERE name = 'super_admin'",
    )
    .bind(actor_id)
    .execute(&pool)
    .await
    .unwrap();
    hotel_app_be::core::rbac_cache::invalidate_all(&pool).await;

    let guest_user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, NULL, 'Guest Target', 'guest', true, true) RETURNING id",
    )
    .bind(format!("gst_{tag}"))
    .bind(format!("gst-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let role_id: i64 = sqlx::query_scalar(
        "SELECT id FROM roles WHERE name = 'staff' OR name = 'front_desk' ORDER BY id LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let role_err = rbac_service::assign_role_to_user(
        &pool,
        actor_id,
        AssignRoleInput {
            user_id: guest_user_id,
            role_id,
            expires_at: None,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(role_err, ApiError::BadRequest(_)));

    let lookup_err = RbacRepository::user_with_roles_permissions(&pool, guest_user_id)
        .await
        .unwrap_err();
    assert!(matches!(lookup_err, ApiError::NotFound(_)));

    let team_id: i64 = sqlx::query_scalar(
        "INSERT INTO teams (code, name, is_active) VALUES ($1, $2, true) RETURNING id",
    )
    .bind(format!("t_{tag}"))
    .bind(format!("Team {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let team_err = teams_service::add_member(
        &pool,
        actor_id,
        team_id,
        TeamMemberInput {
            user_id: guest_user_id,
            is_lead: false,
            expires_at: None,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(team_err, ApiError::BadRequest(_)));

    let policy_err = rbac_service::update_route_policy(
        &pool,
        actor_id,
        "rbac".to_string(),
        RouteAccessPolicyInput {
            nav_label: Some("Access Control".to_string()),
            nav_group: Some("Administration".to_string()),
            required_permissions: vec!["rbac:view".to_string()],
            required_roles: vec![],
            excluded_roles: vec!["super_admin".to_string()],
            nav_permissions: vec![],
            nav_roles: vec![],
            nav_excluded_roles: vec![],
            is_navigation: true,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(policy_err, ApiError::BadRequest(_)));

    let _ = sqlx::query("DELETE FROM teams WHERE id = $1")
        .bind(team_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id IN ($1, $2)")
        .bind(actor_id)
        .bind(guest_user_id)
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn team_lead_cannot_mint_lead_or_self_extend_horizon() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let lead_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, NULL, 'Temp Lead', 'staff', true, true) RETURNING id",
    )
    .bind(format!("lead_{tag}"))
    .bind(format!("lead-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let peer_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, NULL, 'Peer Staff', 'staff', true, true) RETURNING id",
    )
    .bind(format!("peer_{tag}"))
    .bind(format!("peer-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let team_id: i64 = sqlx::query_scalar(
        "INSERT INTO teams (code, name, is_active) VALUES ($1, $2, true) RETURNING id",
    )
    .bind(format!("l_{tag}"))
    .bind(format!("LeadTeam {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let lead_exp = Utc::now() + Duration::days(2);
    sqlx::query(
        "INSERT INTO team_members (team_id, user_id, is_lead, expires_at) VALUES ($1, $2, true, $3)",
    )
    .bind(team_id)
    .bind(lead_id)
    .bind(lead_exp)
    .execute(&pool)
    .await
    .unwrap();

    // Even on a zero-role team, a lead cannot grant `is_lead = true`.
    let mint_err = teams_service::add_member(
        &pool,
        lead_id,
        team_id,
        TeamMemberInput {
            user_id: peer_id,
            is_lead: true,
            expires_at: Some(lead_exp - Duration::hours(1)),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(mint_err, ApiError::Forbidden(_)));

    // And a temporary lead cannot add a permanent member on a zero-role team.
    let perm_err = teams_service::add_member(
        &pool,
        lead_id,
        team_id,
        TeamMemberInput {
            user_id: peer_id,
            is_lead: false,
            expires_at: None,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(perm_err, ApiError::Forbidden(_)));

    // Adding a normal member within the lead's horizon succeeds.
    teams_service::add_member(
        &pool,
        lead_id,
        team_id,
        TeamMemberInput {
            user_id: peer_id,
            is_lead: false,
            expires_at: Some(lead_exp - Duration::hours(1)),
        },
    )
    .await
    .unwrap();

    // And the temporary lead cannot self-extend via `add_member`.
    let extend_err = teams_service::add_member(
        &pool,
        lead_id,
        team_id,
        TeamMemberInput {
            user_id: lead_id,
            is_lead: false,
            expires_at: None,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(extend_err, ApiError::Forbidden(_)));

    let _ = sqlx::query("DELETE FROM team_members WHERE team_id = $1")
        .bind(team_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM teams WHERE id = $1")
        .bind(team_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id IN ($1, $2)")
        .bind(lead_id)
        .bind(peer_id)
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn comp_void_and_checked_out_do_not_recredit_complimentary_nights() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let staff_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, is_super_admin) \
         VALUES ($1, $2, NULL, 'Void Admin', 'staff', true, true, true) RETURNING id",
    )
    .bind(format!("va_{tag}"))
    .bind(format!("va-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id) SELECT $1, id FROM roles WHERE name = 'super_admin'",
    )
    .bind(staff_id)
    .execute(&pool)
    .await
    .unwrap();
    hotel_app_be::core::rbac_cache::invalidate_all(&pool).await;

    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, first_name, last_name, email) VALUES ($1, 'Comp', $2, $3) RETURNING id",
    )
    .bind(format!("comp-{tag}"))
    .bind(&tag)
    .bind(format!("comp-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (name, code, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(format!("RT Comp {tag}"))
    .bind(format!("RTC{}", SEQ.fetch_add(1, Ordering::Relaxed)))
    .fetch_one(&pool)
    .await
    .unwrap();

    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(format!("C{}", SEQ.fetch_add(1, Ordering::Relaxed)))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let comp_void_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, discount_amount, total_amount, status, payment_status, is_complimentary, complimentary_nights) \
         VALUES ($1, $2, $3, '2032-05-01', '2032-05-03', 100.00, 200.00, 200.00, 0.00, 'comp_void', 'paid', true, 2) RETURNING id",
    )
    .bind(format!("BKCV-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let revoid_err = bookings_service::void_booking(&pool, staff_id, comp_void_id, None)
        .await
        .unwrap_err();
    assert!(matches!(revoid_err, ApiError::BadRequest(_)));

    let checked_out_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, discount_amount, total_amount, status, payment_status, is_complimentary, complimentary_nights) \
         VALUES ($1, $2, $3, '2032-05-05', '2032-05-07', 100.00, 200.00, 200.00, 0.00, 'checked_out', 'paid', true, 2) RETURNING id",
    )
    .bind(format!("BKCO-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let co_booking: hotel_app_be::models::Booking =
        sqlx::query_as("SELECT * FROM bookings WHERE id = $1")
            .bind(checked_out_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let credited = bookings_repo::restore_complimentary_credits_tx(&mut tx, &co_booking)
        .await
        .unwrap();
    assert_eq!(credited, 0);
    tx.rollback().await.unwrap();

    let _ = sqlx::query("DELETE FROM bookings WHERE id IN ($1, $2)")
        .bind(comp_void_id)
        .bind(checked_out_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id = $1")
        .bind(room_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(rt_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(staff_id)
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn redeem_voucher_tx_enforces_expiry_and_published_promotion() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, first_name, last_name, email) VALUES ($1, 'Voucher', $2, $3) RETURNING id",
    )
    .bind(format!("vch-{tag}"))
    .bind(&tag)
    .bind(format!("vch-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let rt_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (name, code, base_price, max_occupancy) VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(format!("RT Vch {tag}"))
    .bind(format!("RTV{}", SEQ.fetch_add(1, Ordering::Relaxed)))
    .fetch_one(&pool)
    .await
    .unwrap();

    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(format!("V{}", SEQ.fetch_add(1, Ordering::Relaxed)))
    .bind(rt_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let booking_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, discount_amount, total_amount, status, payment_status) \
         VALUES ($1, $2, $3, '2032-06-01', '2032-06-02', 100.00, 100.00, 0.00, 100.00, 'pending_payment', 'unpaid') RETURNING id",
    )
    .bind(format!("BKV-{tag}"))
    .bind(guest_id)
    .bind(room_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let pub_promo: i64 = sqlx::query_scalar(
        "INSERT INTO promotions (slug, name, status, promotion_kind, discount_type, discount_value) \
         VALUES ($1, $2, 'published', 'voucher', 'fixed_amount', 10.00) RETURNING id",
    )
    .bind(format!("pp-{tag}"))
    .bind(format!("Pub {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let expired_voucher: i64 = sqlx::query_scalar(
        "INSERT INTO vouchers (promotion_id, guest_id, code, status, source, expires_at) \
         VALUES ($1, $2, $3, 'available', 'admin_issue', CURRENT_TIMESTAMP - INTERVAL '1 hour') RETURNING id",
    )
    .bind(pub_promo)
    .bind(guest_id)
    .bind(format!("EXP-{tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let paused_promo: i64 = sqlx::query_scalar(
        "INSERT INTO promotions (slug, name, status, promotion_kind, discount_type, discount_value) \
         VALUES ($1, $2, 'paused', 'voucher', 'fixed_amount', 10.00) RETURNING id",
    )
    .bind(format!("ps-{tag}"))
    .bind(format!("Paused {tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let paused_voucher: i64 = sqlx::query_scalar(
        "INSERT INTO vouchers (promotion_id, guest_id, code, status, source, expires_at) \
         VALUES ($1, $2, $3, 'available', 'admin_issue', CURRENT_TIMESTAMP + INTERVAL '1 day') RETURNING id",
    )
    .bind(paused_promo)
    .bind(guest_id)
    .bind(format!("PAU-{tag}"))
    .fetch_one(&pool)
    .await
    .unwrap();

    for (vid, pid) in [(expired_voucher, pub_promo), (paused_voucher, paused_promo)] {
        let mut tx = pool.begin().await.unwrap();
        let pricing = VoucherPricing {
            voucher_id: vid,
            promotion_id: pid,
            promotion_name: "Test".to_string(),
            discount_type: "fixed_amount".to_string(),
            discount_value: Decimal::from(10),
            max_discount_amount: None,
            is_cancellable: true,
        };
        let res = GuestBookingRepository::redeem_voucher_tx(
            &mut tx,
            VoucherRedemptionValues {
                voucher: &pricing,
                booking_id,
                guest_id,
                actor_user_id: None,
                subtotal: Decimal::from(100),
                discount_amount: Decimal::from(10),
                total_amount: Decimal::from(90),
                allocations: Vec::new(),
            },
        )
        .await;
        assert!(matches!(res, Err(ApiError::Conflict(_))));
        tx.rollback().await.unwrap();
    }

    let _ = sqlx::query("DELETE FROM vouchers WHERE id IN ($1, $2)")
        .bind(expired_voucher)
        .bind(paused_voucher)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM promotions WHERE id IN ($1, $2)")
        .bind(pub_promo)
        .bind(paused_promo)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM bookings WHERE id = $1")
        .bind(booking_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM rooms WHERE id = $1")
        .bind(room_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(rt_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn guest_portal_sessions_capped_and_locked_guest_rejected() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, first_name, last_name, email) VALUES ($1, 'Sess', $2, $3) RETURNING id",
    )
    .bind(format!("sess-{tag}"))
    .bind(&tag)
    .bind(format!("sess-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let locked_user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, guest_id, is_active, is_verified, is_locked) \
         VALUES ($1, $2, NULL, 'Locked Guest', 'guest', $3, true, true, true) RETURNING id",
    )
    .bind(format!("lg_{tag}"))
    .bind(format!("lg-{tag}@example.test"))
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(
        GuestPortalSessionRepository::find_guest_id_for_authenticated_user(&pool, locked_user_id)
            .await
            .unwrap(),
        None
    );

    let future = Utc::now() + Duration::hours(12);
    for idx in 0..13 {
        let hash = format!("sha256:sess-{tag}-{idx}");
        GuestPortalSessionRepository::create_session(&pool, guest_id, &hash, future)
            .await
            .unwrap();
    }

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM guest_portal_sessions WHERE guest_id = $1 AND expires_at > CURRENT_TIMESTAMP",
    )
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 10);

    let _ = sqlx::query("DELETE FROM guest_portal_sessions WHERE guest_id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(locked_user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn settings_service_protects_elevated_keys_and_validates_types() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let limited_admin: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, NULL, 'Limited Settings', 'staff', true, true) RETURNING id",
    )
    .bind(format!("slim_{tag}"))
    .bind(format!("slim-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let super_admin: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified, is_super_admin) \
         VALUES ($1, $2, NULL, 'Super Settings', 'staff', true, true, true) RETURNING id",
    )
    .bind(format!("ssup_{tag}"))
    .bind(format!("ssup-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id) SELECT $1, id FROM roles WHERE name = 'super_admin'",
    )
    .bind(super_admin)
    .execute(&pool)
    .await
    .unwrap();
    hotel_app_be::core::rbac_cache::invalidate_all(&pool).await;

    for key in ["service_tax_rate", "auto_checkin_requires_ekyc"] {
        let err = settings_service::update_system_setting(
            &pool,
            key,
            SystemSettingUpdate {
                value: if key == "service_tax_rate" {
                    "9".to_string()
                } else {
                    "true".to_string()
                },
            },
            limited_admin,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ApiError::Forbidden(_)));
    }

    let bad_bool = settings_service::update_system_setting(
        &pool,
        "auto_checkin_requires_ekyc",
        SystemSettingUpdate {
            value: "not-a-bool".to_string(),
        },
        super_admin,
    )
    .await
    .unwrap_err();
    assert!(matches!(bad_bool, ApiError::BadRequest(_)));

    let bad_tax = settings_service::update_system_setting(
        &pool,
        "service_tax_rate",
        SystemSettingUpdate {
            value: "150".to_string(),
        },
        super_admin,
    )
    .await
    .unwrap_err();
    assert!(matches!(bad_tax, ApiError::BadRequest(_)));

    let _ = sqlx::query("DELETE FROM users WHERE id IN ($1, $2)")
        .bind(limited_admin)
        .bind(super_admin)
        .execute(&pool)
        .await;
}

#[tokio::test]
async fn ekyc_search_gates_email_and_phone_on_reveal_permission() {
    let Some((pool, _guard)) = setup_pg().await else {
        return;
    };
    let tag = uniq_tag();

    let guest_user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, full_name, user_type, is_active, is_verified) \
         VALUES ($1, $2, NULL, 'EKYC Subject', 'guest', true, true) RETURNING id",
    )
    .bind(format!("ekg_{tag}"))
    .bind(format!("ekg-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, first_name, last_name, email) VALUES ($1, 'Ekyc', $2, $3) RETURNING id",
    )
    .bind(format!("ekyc-{tag}"))
    .bind(&tag)
    .bind(format!("ekyc-{tag}@example.test"))
    .fetch_one(&pool)
    .await
    .unwrap();

    let secret_email = format!("secret-ekyc-{tag}@example.test");
    let app_id: i64 = sqlx::query_scalar(
        "INSERT INTO ekyc_verifications (user_id, guest_id, status, full_name, email, phone, risk_level) \
         VALUES ($1, $2, 'pending', 'Visible Name', $3, '999888777', 'low') RETURNING id",
    )
    .bind(guest_user_id)
    .bind(guest_id)
    .bind(&secret_email)
    .fetch_one(&pool)
    .await
    .unwrap();

    let query = EkycListQuery {
        status: None,
        submission_from: None,
        submission_to: None,
        risk_level: None,
        verification_method: None,
        assigned_reviewer_id: None,
        nationality: None,
        country: None,
        document_type: None,
        provider_result: None,
        manual_review_required: None,
        search: Some(format!("secret-ekyc-{tag}")),
        sort_by: None,
        sort_order: None,
        sort: None,
        page: Some(1),
        page_size: Some(20),
    };

    let (count_without_reveal, _) =
        EkycRepository::list_admin(&pool, &query, "e.submitted_at", "DESC", 20, 0, false)
            .await
            .unwrap();
    assert_eq!(count_without_reveal, 0);

    let (count_with_reveal, _) =
        EkycRepository::list_admin(&pool, &query, "e.submitted_at", "DESC", 20, 0, true)
            .await
            .unwrap();
    assert_eq!(count_with_reveal, 1);

    let _ = sqlx::query("DELETE FROM ekyc_verifications WHERE id = $1")
        .bind(app_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(guest_user_id)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await;
}
