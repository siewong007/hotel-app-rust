//! Integration tests for rooms (status machine + sync), housekeeping tasks,
//! and maintenance requests against PostgreSQL.
//!
//! This area previously shipped two live 500s (see `.claude/rules/lessons.md`
//! 2026-07-10b): a missing `room_events` table, and a `let _ = sqlx::query(...)`
//! inside a transaction that swallowed a failure and let it poison a later
//! statement. Both are fixed in the current code
//! (`services::rooms::complete_housekeeping_cleaning_tx` now uses
//! `insert_room_status_event_best_effort_tx`, which wraps the best-effort
//! insert in a SAVEPOINT), but there was zero regression coverage for any of
//! rooms/housekeeping/maintenance until this file.
//!
//! All tests share one process-global serialization lock. `sync_all_room_statuses`
//! (scenario 4) scans and reconciles *every* active room in `available` /
//! `occupied` / `reserved` status, not just this file's fixture rooms; running
//! it concurrently with another test in this file that manually parks a fixture
//! room in one of those same statuses (e.g. the scenario-3 manual-status test)
//! could race and have the sync silently "correct" the other test's room out
//! from under it. Serializing avoids that without weakening either test.

#![allow(clippy::unwrap_used)]

use chrono::{Duration, Utc};
use hotel_app_be::{AuthService, Claims};
use jsonwebtoken::{EncodingKey, Header, encode};

/// Distinct per-binary JWT secret (each integration test file is its own
/// process, so `AuthService`'s `OnceLock` is independent of every other test
/// file) -- mirrors the pattern in `tests/auth_session.rs`.
const TEST_JWT_SECRET: &str = "hotel-app-be-rooms-housekeeping-test-secret-32chars-minimum";

fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

fn ensure_jwt_secret() {
    let _ = AuthService::init_jwt_secret(TEST_JWT_SECRET);
}

/// Mints a valid bearer-token `HeaderMap` for `user_id`, for calling the
/// `services::rooms` handlers that (unlike `services::housekeeping` /
/// `services::maintenance`) authenticate via `HeaderMap` + `require_permission_helper`
/// directly rather than via an `Extension<i64>` populated by router middleware.
fn auth_headers(user_id: i64) -> axum::http::HeaderMap {
    ensure_jwt_secret();
    let claims = Claims {
        sub: user_id.to_string(),
        username: format!("rm980_actor_{user_id}"),
        iss: "hotel-app-be".to_string(),
        aud: "hotel-web".to_string(),
        exp: Some((Utc::now() + Duration::minutes(30)).timestamp() as usize),
        iat: Utc::now().timestamp() as usize,
        roles: vec!["staff".to_string()],
        sid: None,
    };
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(TEST_JWT_SECRET.as_bytes())
            .expect("test JWT secret is non-empty"),
    )
    .expect("encoding a test JWT must succeed");

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {token}")
            .parse()
            .expect("bearer header value must be valid"),
    );
    headers
}

mod postgres_tests {
    use super::{auth_headers, pg_serial_lock};
    use axum::extract::{Path, State};
    use axum::http::HeaderMap;
    use chrono::{Duration, NaiveDate, Utc};
    use hotel_app_be::core::error::ApiError;
    use hotel_app_be::models::{
        CreateHousekeepingTaskRequest, CreateMaintenanceTicketRequest, ListHousekeepingTasksQuery,
        RoomStatusUpdateInput, UpdateHousekeepingTaskRequest, UpdateMaintenanceTicketRequest,
    };
    use hotel_app_be::modules::bookings::service as bookings;
    use hotel_app_be::modules::housekeeping::service as housekeeping;
    use hotel_app_be::modules::maintenance::service as maintenance;
    use hotel_app_be::modules::rooms::queries as rq;
    use hotel_app_be::modules::rooms::service as rooms;
    use sqlx::{PgPool, postgres::PgPoolOptions};

    async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!(
                    "Skipping PostgreSQL rooms/housekeeping test because DATABASE_URL is not set"
                );
                return None;
            }
        };

        let guard = pg_serial_lock().lock_owned().await;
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

    // -----------------------------------------------------------------
    // Fixture helpers -- fixed ids in the 980_xxx block, never overlapping
    // with any other test file. Rooms/room_types/users/guests/bookings are
    // all seeded with `OVERRIDING SYSTEM VALUE` + `ON CONFLICT (id) DO
    // UPDATE` (upsert-reset), so reruns against a persistent dev DB are
    // deterministic. `housekeeping_tasks` / `maintenance_tickets` rows are
    // created through the real service functions under test
    // (`housekeeping::create_task` / `maintenance::create_ticket`), which
    // insert through an auto-generated IDENTITY column and do not accept an
    // explicit id -- those rows are tracked by the id the service returns
    // and cleaned up by `room_id` instead of a fixed literal.
    // -----------------------------------------------------------------

    async fn seed_actor(pool: &PgPool, actor_id: i64) {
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
        .bind(actor_id)
        .bind(format!("rm980_actor_{actor_id}"))
        .bind(format!("rm980-actor-{actor_id}@hotel.local"))
        .bind(format!("RM980 Actor {actor_id}"))
        .execute(pool)
        .await
        .unwrap();
    }

    /// Grants `permission` (e.g. `"rooms:update"`) to `actor_id` via a
    /// shared `admin` test role -- needed for `services::rooms` handlers
    /// (which call `require_permission_helper`/`check_permission`
    /// themselves) and for `services::bookings::void_booking` (which checks
    /// `bookings:update`/`bookings:delete`/`bookings:manage` or booking
    /// ownership). `services::housekeeping` / `services::maintenance` do
    /// NOT check permission internally (that happens at router middleware,
    /// which direct service calls bypass), so tests that only touch those
    /// domains don't need this at all.
    async fn grant_permission(pool: &PgPool, actor_id: i64, permission: &str) {
        let (resource, action) = permission
            .split_once(':')
            .expect("permission must be \"resource:action\"");
        sqlx::query(
            "INSERT INTO roles (name, display_name, description, is_system_role, priority) \
             VALUES ('admin', 'Administrator', 'Test admin role', true, 100) \
             ON CONFLICT (name) DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO permissions (name, resource, action, description, is_system_permission) \
             VALUES ($1, $2, $3, $1, true) \
             ON CONFLICT (name) DO NOTHING",
        )
        .bind(permission)
        .bind(resource)
        .bind(action)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id) \
             SELECT r.id, p.id FROM roles r CROSS JOIN permissions p \
             WHERE r.name = 'admin' AND p.name = $1 \
             ON CONFLICT DO NOTHING",
        )
        .bind(permission)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO user_roles (user_id, role_id) \
             SELECT $1, id FROM roles WHERE name = 'admin' \
             ON CONFLICT DO NOTHING",
        )
        .bind(actor_id)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Grants `permissions` to `actor_id` through a role named `role_name`
    /// that only this actor joins.
    ///
    /// `grant_permission` above routes every actor through one shared `admin`
    /// role, which is fine while tests only ever ADD permissions — but useless
    /// for asserting that an actor does NOT hold one: the actor would inherit
    /// everything any other test in this binary granted to that same role.
    /// A per-test role is the only way to pin a negative.
    async fn grant_scoped_permission(
        pool: &PgPool,
        actor_id: i64,
        role_name: &str,
        permissions: &[&str],
    ) {
        sqlx::query(
            "INSERT INTO roles (name, display_name, description, is_system_role, priority) \
             VALUES ($1, $1, 'Scoped rooms test role', false, 10) \
             ON CONFLICT (name) DO NOTHING",
        )
        .bind(role_name)
        .execute(pool)
        .await
        .unwrap();
        for permission in permissions {
            let (resource, action) = permission
                .split_once(':')
                .expect("permission must be \"resource:action\"");
            sqlx::query(
                "INSERT INTO permissions (name, resource, action, description, is_system_permission) \
                 VALUES ($1, $2, $3, $1, true) \
                 ON CONFLICT (name) DO NOTHING",
            )
            .bind(permission)
            .bind(resource)
            .bind(action)
            .execute(pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO role_permissions (role_id, permission_id) \
                 SELECT r.id, p.id FROM roles r CROSS JOIN permissions p \
                 WHERE r.name = $1 AND p.name = $2 \
                 ON CONFLICT DO NOTHING",
            )
            .bind(role_name)
            .bind(permission)
            .execute(pool)
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO user_roles (user_id, role_id) \
             SELECT $1, id FROM roles WHERE name = $2 \
             ON CONFLICT DO NOTHING",
        )
        .bind(actor_id)
        .bind(role_name)
        .execute(pool)
        .await
        .unwrap();
    }

    /// `role_permissions` and `user_roles` both cascade from `roles`, but the
    /// role row itself would otherwise accumulate in the persistent dev DB.
    async fn cleanup_scoped_role(pool: &PgPool, role_name: &str) {
        sqlx::query("DELETE FROM roles WHERE name = $1 AND is_system_role = false")
            .bind(role_name)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn cleanup_actor(pool: &PgPool, actor_id: i64) {
        // The housekeeping/maintenance services audit-log under this actor;
        // their resource ids are IDENTITY-generated (fresh every run), so
        // cleanup keys on user_id to avoid accumulating orphan audit rows in
        // the persistent dev DB (adversarial-review finding, 2026-07-26).
        sqlx::query(
            "DELETE FROM audit_logs WHERE user_id = $1 AND resource_type IN ('housekeeping', 'maintenance')",
        )
        .bind(actor_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
            .bind(actor_id)
            .execute(pool)
            .await
            .unwrap();
        // `room_history.room_id` cascades from `rooms`, but `changed_by` does
        // NOT cascade from `users` (`room_history_changed_by_fkey`), so
        // `cleanup_room` cannot cover every row this actor wrote:
        // `sync_all_room_statuses` scans EVERY active room and passes the
        // actor through to `update_room_status`, which writes a history row
        // per reconciled room. Drifted rooms outside the fixture set therefore
        // pin the actor and block the delete below -- permanently, since
        // nothing else keys on `changed_by`. Must precede `DELETE FROM users`.
        sqlx::query("DELETE FROM room_history WHERE changed_by = $1")
            .bind(actor_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(actor_id)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn seed_room_type(pool: &PgPool, room_type_id: i64) {
        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 150.00, 2) \
             ON CONFLICT (id) DO UPDATE SET \
                code = EXCLUDED.code, name = EXCLUDED.name, base_price = EXCLUDED.base_price",
        )
        .bind(room_type_id)
        .bind(format!("RM980{room_type_id}"))
        .bind(format!("RM980 Room Type {room_type_id}"))
        .execute(pool)
        .await
        .unwrap();
    }

    async fn cleanup_room_type(pool: &PgPool, room_type_id: i64) {
        sqlx::query("DELETE FROM room_types WHERE id = $1")
            .bind(room_type_id)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn seed_room(pool: &PgPool, room_id: i64, room_type_id: i64, status: &str) {
        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4) \
             ON CONFLICT (id) DO UPDATE SET \
                room_number = EXCLUDED.room_number, \
                room_type_id = EXCLUDED.room_type_id, \
                status = EXCLUDED.status, \
                last_cleaned_at = NULL",
        )
        .bind(room_id)
        .bind(format!("R980-{room_id}"))
        .bind(room_type_id)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Deletes every row this domain can attach to a room, in FK-safe order.
    /// `room_status_change_log` has NO cascade on `room_id` (lesson
    /// 2026-07-26e / the room_events/room_history 2026-07-10b fix both apply
    /// here) so it MUST be deleted before the room; `room_events`,
    /// `room_history`, and `housekeeping_tasks` do cascade, and
    /// `maintenance_tickets.room_id` is `ON DELETE SET NULL`, but all four
    /// are deleted explicitly anyway so reruns don't accumulate orphan rows.
    ///
    /// The task audit rows are deleted by task resource id, and each delete
    /// MUST precede the delete of the task rows it selects from. Keying on the
    /// resource id rather than on `user_id` (which `cleanup_actor` already
    /// does) is what makes this cleanup total: `audit_logs_user_id_fkey1` is
    /// `ON DELETE SET NULL`, so any audit row whose actor is deleted before it
    /// is orphaned to `user_id IS NULL` and becomes permanently unreachable to
    /// every user_id-keyed delete. That is how the pre-2026-07-26 runs left
    /// residue behind, and a recycled low-valued IDENTITY task id later made
    /// that residue read as a duplicate audit write.
    async fn cleanup_room(pool: &PgPool, room_id: i64) {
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
        sqlx::query("DELETE FROM room_history WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "DELETE FROM audit_logs \
             WHERE resource_type = 'housekeeping' \
               AND resource_id IN (SELECT id FROM housekeeping_tasks WHERE room_id = $1)",
        )
        .bind(room_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM housekeeping_tasks WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "DELETE FROM audit_logs \
             WHERE resource_type = 'maintenance' \
               AND resource_id IN (SELECT id FROM maintenance_tickets WHERE room_id = $1)",
        )
        .bind(room_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM maintenance_tickets WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM audit_logs WHERE resource_type = 'room' AND resource_id = $1")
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

    async fn seed_guest(pool: &PgPool, guest_id: i64) {
        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name, email) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, 'RM980', $3, $4) \
             ON CONFLICT (id) DO UPDATE SET \
                nick_name = EXCLUDED.nick_name, email = EXCLUDED.email, ic_number = NULL",
        )
        .bind(guest_id)
        .bind(format!("RM980 Guest {guest_id}"))
        .bind(format!("Guest{guest_id}"))
        .bind(format!("rm980-guest-{guest_id}@hotel.local"))
        .execute(pool)
        .await
        .unwrap();
    }

    async fn cleanup_guest(pool: &PgPool, guest_id: i64) {
        sqlx::query("DELETE FROM guest_complimentary_credits WHERE guest_id = $1")
            .bind(guest_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM user_guests WHERE guest_id = $1")
            .bind(guest_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM guests WHERE id = $1")
            .bind(guest_id)
            .execute(pool)
            .await
            .unwrap();
    }

    /// Fixture ids and stay details for a seeded booking.
    ///
    /// Deliberately no `Default`: every field must be stated at the call site
    /// so a forgotten id cannot silently become 0.
    struct BookingFixture<'a> {
        actor_id: i64,
        booking_id: i64,
        guest_id: i64,
        room_id: i64,
        status: &'a str,
        check_in: NaiveDate,
        check_out: NaiveDate,
    }

    async fn seed_booking(pool: &PgPool, fixture: BookingFixture<'_>) {
        let BookingFixture {
            actor_id,
            booking_id,
            guest_id,
            room_id,
            status,
            check_in,
            check_out,
        } = fixture;
        sqlx::query(
            "INSERT INTO bookings (
                id, booking_number, guest_id, guest_name, guest_email, room_id,
                check_in_date, check_out_date, adults, children,
                room_rate, subtotal, total_amount, status, payment_status,
                is_complimentary, created_by
             )
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 1, 0,
                     150.00, 300.00, 300.00, $9, 'partial', false, $10)
             ON CONFLICT (id) DO UPDATE SET
                guest_id = EXCLUDED.guest_id,
                room_id = EXCLUDED.room_id,
                check_in_date = EXCLUDED.check_in_date,
                check_out_date = EXCLUDED.check_out_date,
                status = EXCLUDED.status,
                payment_status = 'partial',
                is_complimentary = false,
                actual_check_in = NULL,
                actual_check_out = NULL",
        )
        .bind(booking_id)
        .bind(format!("BK-RM980-{booking_id}"))
        .bind(guest_id)
        .bind(format!("RM980 Guest {guest_id}"))
        .bind(format!("rm980-guest-{guest_id}@hotel.local"))
        .bind(room_id)
        .bind(check_in)
        .bind(check_out)
        .bind(status)
        .bind(actor_id)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn cleanup_booking(pool: &PgPool, booking_id: i64) {
        sqlx::query("DELETE FROM payments WHERE booking_id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM booking_history WHERE booking_id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM booking_modifications WHERE booking_id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM audit_logs WHERE resource_type = 'booking' AND resource_id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM bookings WHERE id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn room_status_of(pool: &PgPool, room_id: i64) -> String {
        sqlx::query_scalar("SELECT status FROM rooms WHERE id = $1")
            .bind(room_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn count_room_rows(pool: &PgPool, table: &str, room_id: i64) -> i64 {
        let query = format!("SELECT COUNT(*) FROM {table} WHERE room_id = $1");
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*query))
            .bind(room_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    // ===================================================================
    // Scenario 1 + 2: booking check-in / check-out / void room-status side
    // effects (the actual application-level room state machine).
    // ===================================================================

    /// Check-in via the real `services::bookings::manual_checkin` workflow
    /// flips the room to `occupied`. There is no application-level
    /// "check-out" service (`repositories::booking::BookingRepository::check_out`
    /// exists but is never called from any handler/service -- verified via
    /// `grep -rn "::check_out(" src/`), so the actual check-out path a real
    /// booking update takes is a direct `bookings.status` write, which fires
    /// the `trg_sync_room_status_booking` trigger. This test exercises that
    /// exact trigger path directly to document its real behavior: checkout
    /// parks the room in `dirty` (needs cleaning), not `available`.
    #[tokio::test]
    async fn postgres_checkin_and_checkout_transition_room_status() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_001;
        let booking_id = 980_101;
        let guest_id = 980_201;
        let room_id = 980_301;
        let room_type_id = 980_401;

        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, room_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "reserved").await;
        seed_guest(&pool, guest_id).await;
        seed_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                status: "confirmed",
                check_in: NaiveDate::from_ymd_opt(2031, 1, 10).unwrap(),
                check_out: NaiveDate::from_ymd_opt(2031, 1, 12).unwrap(),
            },
        )
        .await;
        // Check-in requires an IC/passport on file (see
        // `checkin_booking_flow_for_booking`); `seed_booking` doesn't set one.
        sqlx::query("UPDATE guests SET ic_number = $1 WHERE id = $2")
            .bind(format!("RM980-IC-{guest_id}"))
            .bind(guest_id)
            .execute(&pool)
            .await
            .unwrap();

        let checkin: hotel_app_be::models::CheckInRequest =
            serde_json::from_value(serde_json::json!({
                "payment_record": {"amount": 150.0, "payment_method": "cash", "payment_type": "booking", "notes": "rm980 full"}
            }))
            .unwrap();
        let booking = bookings::manual_checkin(&pool, actor_id, booking_id, Some(checkin))
            .await
            .expect("booking should check in");
        assert_eq!(booking.status, "checked_in");
        assert_eq!(
            room_status_of(&pool, room_id).await,
            "occupied",
            "check-in must flip the room to occupied"
        );

        // No service performs checkout; the real transition a booking update
        // takes is a direct status write that fires the sync trigger.
        sqlx::query(
            "UPDATE bookings SET status = 'checked_out', actual_check_out = CURRENT_TIMESTAMP \
             WHERE id = $1",
        )
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            room_status_of(&pool, room_id).await,
            "dirty",
            "checkout must park the room dirty (needs cleaning), not available"
        );

        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, room_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    /// `services::bookings::void_booking` releases the room to `available`
    /// (distinct from checkout's `dirty`) -- both the explicit
    /// `release_room_tx` call and the sync trigger agree on this target.
    #[tokio::test]
    async fn postgres_void_booking_transitions_room_to_available() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_002;
        let booking_id = 980_102;
        let guest_id = 980_202;
        let room_id = 980_302;
        let room_type_id = 980_402;

        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, room_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        grant_permission(&pool, actor_id, "bookings:update").await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "reserved").await;
        seed_guest(&pool, guest_id).await;
        seed_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                status: "confirmed",
                check_in: NaiveDate::from_ymd_opt(2031, 2, 10).unwrap(),
                check_out: NaiveDate::from_ymd_opt(2031, 2, 12).unwrap(),
            },
        )
        .await;

        let result =
            bookings::void_booking(&pool, actor_id, booking_id, Some("rm980 void".to_string()))
                .await
                .expect("booking should void");
        assert_eq!(result["booking_id"].as_i64(), Some(booking_id));
        assert_eq!(
            room_status_of(&pool, room_id).await,
            "available",
            "voiding a booking must release the room to available"
        );

        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, room_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    /// A reservation holds its room from its arrival day only. A stay that
    /// starts later leaves the room `available` (or `dirty` after a checkout),
    /// today's arrival reserves it, a booking never displaces an in-house
    /// guest, and moving the stay to today promotes the room in one step.
    #[tokio::test]
    async fn postgres_room_holds_start_on_the_arrival_day() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_060;
        let guest_id = 980_260;
        let room_type_id = 980_460;
        let future_room = 980_360;
        let arrival_room = 980_361;
        let occupied_room = 980_362;
        let checkout_room = 980_363;
        let rooms_under_test = [future_room, arrival_room, occupied_room, checkout_room];
        let bookings_under_test = [980_160, 980_161, 980_162, 980_163, 980_164, 980_165];

        for booking_id in bookings_under_test {
            cleanup_booking(&pool, booking_id).await;
        }
        for room_id in rooms_under_test {
            cleanup_room(&pool, room_id).await;
        }
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        let today: NaiveDate = sqlx::query_scalar("SELECT CURRENT_DATE")
            .fetch_one(&pool)
            .await
            .unwrap();
        let day = |offset: i64| today + Duration::days(offset);

        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, future_room, room_type_id, "available").await;
        seed_room(&pool, arrival_room, room_type_id, "available").await;
        seed_room(&pool, occupied_room, room_type_id, "occupied").await;
        seed_room(&pool, checkout_room, room_type_id, "occupied").await;
        seed_guest(&pool, guest_id).await;
        let booking = |booking_id, room_id, status, check_in, check_out| BookingFixture {
            actor_id,
            booking_id,
            guest_id,
            room_id,
            status,
            check_in,
            check_out,
        };

        // A stay that starts in five days does not hold the room today.
        seed_booking(
            &pool,
            booking(980_160, future_room, "confirmed", day(5), day(7)),
        )
        .await;
        assert_eq!(room_status_of(&pool, future_room).await, "available");
        // An unpaid website hold arriving today does.
        seed_booking(
            &pool,
            booking(980_161, arrival_room, "pending_payment", today, day(2)),
        )
        .await;
        assert_eq!(room_status_of(&pool, arrival_room).await, "reserved");

        // Today's arrival on a room whose in-house guest leaves today keeps
        // the room occupied until that guest checks out.
        seed_booking(
            &pool,
            booking(980_162, occupied_room, "checked_in", day(-2), today),
        )
        .await;
        seed_booking(
            &pool,
            booking(980_163, occupied_room, "confirmed", today, day(1)),
        )
        .await;
        assert_eq!(room_status_of(&pool, occupied_room).await, "occupied");

        // Checking out a room whose next stay is in three days leaves it dirty.
        seed_booking(
            &pool,
            booking(980_164, checkout_room, "checked_in", day(-2), today),
        )
        .await;
        seed_booking(
            &pool,
            booking(980_165, checkout_room, "confirmed", day(3), day(4)),
        )
        .await;
        assert_eq!(room_status_of(&pool, checkout_room).await, "occupied");
        sqlx::query("UPDATE bookings SET status = 'checked_out' WHERE id = $1")
            .bind(980_164_i64)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(room_status_of(&pool, checkout_room).await, "dirty");

        // Nothing is out of date, so a sweep of these rooms changes nothing.
        for room_id in rooms_under_test {
            let changes = rq::reconcile_room_holds(&pool, Some(room_id))
                .await
                .unwrap();
            assert!(changes.is_empty(), "room {room_id} drifted: {changes:?}");
        }

        // Moving the next stay to today promotes the dirty room to
        // reserved_dirty, and moving it back releases the hold again.
        sqlx::query("UPDATE bookings SET check_in_date = $2 WHERE id = $1")
            .bind(980_165_i64)
            .bind(today)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(room_status_of(&pool, checkout_room).await, "reserved_dirty");
        sqlx::query("UPDATE bookings SET check_in_date = $2 WHERE id = $1")
            .bind(980_165_i64)
            .bind(day(3))
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(room_status_of(&pool, checkout_room).await, "dirty");

        // A stale hold left behind (as before the fix) is released by the
        // arrival-day sweep, which reports exactly what it changed.
        sqlx::query("UPDATE rooms SET status = 'reserved' WHERE id = $1")
            .bind(future_room)
            .execute(&pool)
            .await
            .unwrap();
        let changes = rq::reconcile_room_holds(&pool, Some(future_room))
            .await
            .unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].room_id, future_room);
        assert_eq!(changes[0].old_status, "reserved");
        assert_eq!(changes[0].new_status, "available");
        assert_eq!(room_status_of(&pool, future_room).await, "available");
        assert!(
            rq::reconcile_room_holds(&pool, Some(future_room))
                .await
                .unwrap()
                .is_empty(),
            "the sweep must be idempotent"
        );

        for booking_id in bookings_under_test {
            cleanup_booking(&pool, booking_id).await;
        }
        for room_id in rooms_under_test {
            cleanup_room(&pool, room_id).await;
        }
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // ===================================================================
    // Scenario 3: manual room-status-update service (`update_room_status_handler`)
    // -- validates a real caller (JWT + `rooms:update` permission) and
    // asserts what it writes to `room_history` / `room_events`.
    // ===================================================================

    /// `room_history` rows are only written for guest-facing transitions
    /// (into/out of `occupied`); every transition writes a `room_events`
    /// row unconditionally. Since 2026-07-26 the manual handler also matches
    /// the booking-trigger path's `update_room_status()` SQL semantics:
    /// it enforces `validate_room_status_transition()` (undefined/disallowed
    /// transitions are rejected as 400s before any write) and auto-creates a
    /// pending `housekeeping_tasks` cleaning row when a room is flipped
    /// `dirty`/`reserved_dirty` -- deduplicated against an existing open
    /// cleaning task, which the SQL path's no-op ON CONFLICT does not do.
    #[tokio::test]
    async fn postgres_manual_room_status_update_writes_history_and_events() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_003;
        let room_id = 980_303;
        let room_type_id = 980_403;

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        grant_permission(&pool, actor_id, "rooms:update").await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "available").await;

        let headers: HeaderMap = auth_headers(actor_id);

        // available -> occupied: a guest-facing transition (is_checkin).
        let input: RoomStatusUpdateInput = serde_json::from_value(serde_json::json!({
            "status": "occupied"
        }))
        .unwrap();
        let room = rooms::update_room_status_handler(
            State(pool.clone()),
            Path(room_id),
            headers.clone(),
            axum::Json(input),
        )
        .await
        .expect("available -> occupied must be accepted");
        assert_eq!(room.status.as_deref(), Some("occupied"));
        assert_eq!(count_room_rows(&pool, "room_history", room_id).await, 1);
        assert_eq!(count_room_rows(&pool, "room_events", room_id).await, 1);

        // occupied -> dirty: also guest-facing (is_checkout).
        let input: RoomStatusUpdateInput = serde_json::from_value(serde_json::json!({
            "status": "dirty"
        }))
        .unwrap();
        let room = rooms::update_room_status_handler(
            State(pool.clone()),
            Path(room_id),
            headers.clone(),
            axum::Json(input),
        )
        .await
        .expect("occupied -> dirty must be accepted");
        assert_eq!(room.status.as_deref(), Some("dirty"));
        assert_eq!(count_room_rows(&pool, "room_history", room_id).await, 2);
        assert_eq!(count_room_rows(&pool, "room_events", room_id).await, 2);

        // Flipping to dirty must auto-create a pending cleaning task, like
        // the SQL update_room_status() path does for the booking trigger.
        assert_eq!(
            count_room_rows(&pool, "housekeeping_tasks", room_id).await,
            1,
            "dirty flip must auto-create a housekeeping task"
        );
        let (task_type, task_status): (String, String) =
            sqlx::query_as("SELECT task_type, status FROM housekeeping_tasks WHERE room_id = $1")
                .bind(room_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(task_type, "cleaning");
        assert_eq!(task_status, "pending");

        // dirty -> maintenance: every transition now writes a room_history row
        // alongside the unconditional room_events row.
        let input: RoomStatusUpdateInput = serde_json::from_value(serde_json::json!({
            "status": "maintenance"
        }))
        .unwrap();
        let room = rooms::update_room_status_handler(
            State(pool.clone()),
            Path(room_id),
            headers.clone(),
            axum::Json(input),
        )
        .await
        .expect("dirty -> maintenance must be accepted");
        assert_eq!(room.status.as_deref(), Some("maintenance"));
        assert_eq!(
            count_room_rows(&pool, "room_history", room_id).await,
            3,
            "every status transition must add a room_history row"
        );
        assert_eq!(count_room_rows(&pool, "room_events", room_id).await, 3);

        // maintenance -> occupied is not defined in room_status_transitions:
        // validate_room_status_transition() must now reject it as a 400
        // before any write happens.
        let input: RoomStatusUpdateInput = serde_json::from_value(serde_json::json!({
            "status": "occupied"
        }))
        .unwrap();
        let err = rooms::update_room_status_handler(
            State(pool.clone()),
            Path(room_id),
            headers.clone(),
            axum::Json(input),
        )
        .await
        .expect_err("maintenance -> occupied must be rejected by the state machine");
        match err {
            ApiError::BadRequest(msg) => assert!(
                msg.contains("is not defined") || msg.contains("is not allowed"),
                "unexpected rejection message: {msg}"
            ),
            other => panic!("expected BadRequest, got {other:?}"),
        }
        assert_eq!(
            room_status_of(&pool, room_id).await,
            "maintenance",
            "a rejected transition must not change the room status"
        );
        assert_eq!(
            count_room_rows(&pool, "room_events", room_id).await,
            3,
            "a rejected transition must not write a room_events row"
        );

        // maintenance -> dirty is allowed; the earlier cleaning task is still
        // open (pending), so no duplicate task may be created.
        let input: RoomStatusUpdateInput = serde_json::from_value(serde_json::json!({
            "status": "dirty"
        }))
        .unwrap();
        let room = rooms::update_room_status_handler(
            State(pool.clone()),
            Path(room_id),
            headers.clone(),
            axum::Json(input),
        )
        .await
        .expect("maintenance -> dirty must be accepted");
        assert_eq!(room.status.as_deref(), Some("dirty"));
        assert_eq!(
            count_room_rows(&pool, "housekeeping_tasks", room_id).await,
            1,
            "an open cleaning task must not be duplicated by a second dirty flip"
        );

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // ===================================================================
    // Scenario 4: sync_all_room_statuses() -- bulk reconciliation, and its
    // "never override housekeeping/maintenance states" policy.
    // ===================================================================

    #[tokio::test]
    async fn postgres_sync_all_room_statuses_respects_housekeeping_states() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_004;
        let booking_id = 980_104;
        let guest_id = 980_204;
        let room_type_id = 980_404;
        // room A: a real, currently-active checked-in booking, but the room
        // row itself is drifted to "reserved" (should be corrected to occupied).
        let room_a = 980_304;
        // room D: no booking at all, but drifted to "occupied" (should be
        // corrected to available).
        let room_d = 980_305;
        // room B / C: housekeeping/maintenance states must never be touched,
        // regardless of any drift, because they're outside the function's
        // `status IN ('available','occupied','reserved')` scan.
        let room_b = 980_306;
        let room_c = 980_307;

        cleanup_booking(&pool, booking_id).await;
        for room_id in [room_a, room_d, room_b, room_c] {
            cleanup_room(&pool, room_id).await;
        }
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_guest(&pool, guest_id).await;

        seed_room(&pool, room_a, room_type_id, "available").await;
        let today = Utc::now().date_naive();
        seed_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id: room_a,
                status: "checked_in",
                check_in: today - Duration::days(1),
                check_out: today + Duration::days(1),
            },
        )
        .await;
        // The trigger just set room_a to "occupied" (correct); force it back
        // to a drifted value directly on the rooms table (no trigger there).
        sqlx::query("UPDATE rooms SET status = 'reserved' WHERE id = $1")
            .bind(room_a)
            .execute(&pool)
            .await
            .unwrap();

        seed_room(&pool, room_d, room_type_id, "occupied").await;
        seed_room(&pool, room_b, room_type_id, "dirty").await;
        seed_room(&pool, room_c, room_type_id, "maintenance").await;

        let changes = rq::sync_all_room_statuses(&pool, actor_id)
            .await
            .expect("sync_all_room_statuses must succeed");
        let by_room: std::collections::HashMap<i64, &rq::RoomStatusSyncChange> =
            changes.iter().map(|c| (c.room_id, c)).collect();

        let change_a = by_room
            .get(&room_a)
            .expect("drifted active-booking room must be reconciled");
        assert_eq!(change_a.old_status, "reserved");
        assert_eq!(change_a.new_status, "occupied");

        let change_d = by_room
            .get(&room_d)
            .expect("drifted unbooked room must be reconciled");
        assert_eq!(change_d.old_status, "occupied");
        assert_eq!(change_d.new_status, "available");

        assert!(
            !by_room.contains_key(&room_b),
            "a dirty room must never appear in the sync results"
        );
        assert!(
            !by_room.contains_key(&room_c),
            "a maintenance room must never appear in the sync results"
        );
        assert_eq!(room_status_of(&pool, room_a).await, "occupied");
        assert_eq!(room_status_of(&pool, room_d).await, "available");
        assert_eq!(
            room_status_of(&pool, room_b).await,
            "dirty",
            "sync must never override a dirty room"
        );
        assert_eq!(
            room_status_of(&pool, room_c).await,
            "maintenance",
            "sync must never override a maintenance room"
        );

        cleanup_booking(&pool, booking_id).await;
        for room_id in [room_a, room_d, room_b, room_c] {
            cleanup_room(&pool, room_id).await;
        }
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // ===================================================================
    // Scenario 5: housekeeping task create + PATCH lifecycle -- the exact
    // path that produced a live 500 in lesson 2026-07-10b (missing table +
    // a swallowed-error transaction abort). Now backed by real tables and a
    // SAVEPOINT-wrapped best-effort event insert; this asserts it actually
    // commits cleanly end to end.
    // ===================================================================

    #[tokio::test]
    async fn postgres_housekeeping_task_create_and_complete_cleans_room() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_005;
        let room_id = 980_308;
        let room_type_id = 980_405;

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "dirty").await;

        let create_input: CreateHousekeepingTaskRequest =
            serde_json::from_value(serde_json::json!({
                "room_id": room_id,
                "notes": "Guest checked out, needs full clean"
            }))
            .unwrap();
        let task = housekeeping::create_task(&pool, actor_id, create_input)
            .await
            .expect("housekeeping task creation must succeed");
        assert_eq!(task.status, "pending");
        assert_eq!(task.task_type, "cleaning");
        assert_eq!(task.room_id, room_id);

        let start_input: UpdateHousekeepingTaskRequest =
            serde_json::from_value(serde_json::json!({"status": "in_progress"})).unwrap();
        let task = housekeeping::update_task(&pool, actor_id, task.id, start_input)
            .await
            .expect("pending -> in_progress must be a valid transition");
        assert_eq!(task.status, "in_progress");
        assert!(task.started_at.is_some());

        let complete_input: UpdateHousekeepingTaskRequest =
            serde_json::from_value(serde_json::json!({"status": "completed", "notes": "All done"}))
                .unwrap();
        let task = housekeeping::update_task(&pool, actor_id, task.id, complete_input)
            .await
            .expect(
                "completing a cleaning task must commit the whole transaction \
                 (this is the exact path that 500'd in lessons.md 2026-07-10b)",
            );
        assert_eq!(task.status, "completed");
        assert!(task.completed_at.is_some());

        assert_eq!(
            room_status_of(&pool, room_id).await,
            "available",
            "completing the cleaning must release the room"
        );
        let last_cleaned_at: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar("SELECT last_cleaned_at FROM rooms WHERE id = $1")
                .bind(room_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(last_cleaned_at.is_some());
        assert!(count_room_rows(&pool, "room_events", room_id).await >= 1);

        let completed_audit_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs \
             WHERE resource_type = 'housekeeping' AND resource_id = $1 \
               AND action = 'housekeeping_task_completed'",
        )
        .bind(task.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(completed_audit_count, 1);

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // ===================================================================
    // Scenario 6: maintenance ticket create/update/resolve basics.
    // ===================================================================

    #[tokio::test]
    async fn postgres_maintenance_ticket_lifecycle() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_006;
        let room_id = 980_309;
        let room_type_id = 980_406;

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "available").await;

        let create_input: CreateMaintenanceTicketRequest =
            serde_json::from_value(serde_json::json!({
                "room_id": room_id,
                "title": "Leaky faucet",
                "description": "Bathroom sink drips constantly",
                "category": "plumbing"
            }))
            .unwrap();
        let ticket = maintenance::create_ticket(&pool, actor_id, create_input)
            .await
            .expect("maintenance ticket creation must succeed");
        assert_eq!(ticket.status, "open");
        assert_eq!(ticket.category, "plumbing");
        assert_eq!(ticket.room_id, Some(room_id));
        assert!(ticket.ticket_number.starts_with("MT-"));

        let start_input: UpdateMaintenanceTicketRequest =
            serde_json::from_value(serde_json::json!({"status": "in_progress"})).unwrap();
        let ticket = maintenance::update_ticket(&pool, actor_id, ticket.id, start_input)
            .await
            .expect("open -> in_progress must be a valid transition");
        assert_eq!(ticket.status, "in_progress");
        assert!(ticket.started_at.is_some());

        let resolve_input: UpdateMaintenanceTicketRequest = serde_json::from_value(
            serde_json::json!({"status": "resolved", "resolution_notes": "Replaced the washer"}),
        )
        .unwrap();
        let ticket = maintenance::update_ticket(&pool, actor_id, ticket.id, resolve_input)
            .await
            .expect("in_progress -> resolved must be a valid transition");
        assert_eq!(ticket.status, "resolved");
        assert_eq!(
            ticket.resolution_notes.as_deref(),
            Some("Replaced the washer")
        );
        assert!(ticket.resolved_at.is_some());

        let close_input: UpdateMaintenanceTicketRequest =
            serde_json::from_value(serde_json::json!({"status": "closed"})).unwrap();
        let ticket = maintenance::update_ticket(&pool, actor_id, ticket.id, close_input)
            .await
            .expect("resolved -> closed must be a valid transition");
        assert_eq!(ticket.status, "closed");

        // Scope the count to THIS actor as well as this ticket. `maintenance_tickets.id`
        // is a low-valued IDENTITY, and the persistent dev DB carries orphaned
        // `resource_type = 'maintenance'` audit rows at ids 1..n from runs that predate
        // the 2026-07-26 cleanup fix: `audit_logs_user_id_fkey1` is ON DELETE SET NULL,
        // so deleting the fixture user NULLed their `user_id` and the user_id-keyed
        // cleanup in `cleanup_actor` can never reach them again. Whenever a fresh ticket
        // id recycles onto one of those ids (a reseeded DB, a reset identity sequence),
        // an unscoped count picks up the stale rows and reports 6 instead of 3 --
        // a test-fixture collision, not a duplicate audit write.
        let updated_audit_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs \
             WHERE resource_type = 'maintenance' AND resource_id = $1 \
               AND user_id = $2 \
               AND action = 'maintenance_ticket_updated'",
        )
        .bind(ticket.id)
        .bind(actor_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(updated_audit_count, 3);

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // ===================================================================
    // Scenario 7: fixture hygiene -- cleanup_room must reclaim task audit
    // rows that no user_id-keyed delete can reach.
    //
    // `audit_logs_user_id_fkey1` is ON DELETE SET NULL, so an audit row whose
    // actor is deleted before it is orphaned to `user_id IS NULL` forever.
    // Runs predating the 2026-07-26 cleanup fix left exactly that residue in
    // the shared dev database, and because `maintenance_tickets.id` is a
    // low-valued IDENTITY, a later run recycling onto one of those ids summed
    // stale rows into its own audit count and read as a duplicate audit write.
    // This test orphans its own rows on purpose and requires cleanup_room to
    // reclaim them anyway; it fails (4 rows surviving) without the
    // resource-id-keyed deletes in cleanup_room.
    // ===================================================================

    #[tokio::test]
    async fn postgres_room_cleanup_reclaims_orphaned_task_audit_rows() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_007;
        let room_id = 980_310;
        let room_type_id = 980_407;

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "dirty").await;

        let hk_input: CreateHousekeepingTaskRequest = serde_json::from_value(serde_json::json!({
            "room_id": room_id,
            "notes": "probe clean"
        }))
        .unwrap();
        let task = housekeeping::create_task(&pool, actor_id, hk_input)
            .await
            .expect("housekeeping task creation must succeed");
        let hk_start: UpdateHousekeepingTaskRequest =
            serde_json::from_value(serde_json::json!({"status": "in_progress"})).unwrap();
        housekeeping::update_task(&pool, actor_id, task.id, hk_start)
            .await
            .expect("pending -> in_progress must be a valid transition");

        let mt_input: CreateMaintenanceTicketRequest = serde_json::from_value(serde_json::json!({
            "room_id": room_id,
            "title": "probe faucet",
            "description": "probe description",
            "category": "plumbing"
        }))
        .unwrap();
        let ticket = maintenance::create_ticket(&pool, actor_id, mt_input)
            .await
            .expect("maintenance ticket creation must succeed");
        let mt_start: UpdateMaintenanceTicketRequest =
            serde_json::from_value(serde_json::json!({"status": "in_progress"})).unwrap();
        maintenance::update_ticket(&pool, actor_id, ticket.id, mt_start)
            .await
            .expect("open -> in_progress must be a valid transition");

        // Reproduce the historical orphaning exactly: the FK sets user_id NULL.
        let orphaned = sqlx::query(
            "UPDATE audit_logs SET user_id = NULL \
             WHERE resource_type IN ('housekeeping', 'maintenance') AND user_id = $1",
        )
        .bind(actor_id)
        .execute(&pool)
        .await
        .unwrap()
        .rows_affected();
        assert!(
            orphaned >= 4,
            "probe must orphan the rows it is about to test, got {orphaned}"
        );

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        let leftover: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs \
             WHERE (resource_type = 'housekeeping' AND resource_id = $1) \
                OR (resource_type = 'maintenance' AND resource_id = $2)",
        )
        .bind(task.id)
        .bind(ticket.id)
        .fetch_one(&pool)
        .await
        .unwrap();

        // Unconditional residue cleanup so a failing run cannot poison the dev DB.
        sqlx::query(
            "DELETE FROM audit_logs \
             WHERE (resource_type = 'housekeeping' AND resource_id = $1) \
                OR (resource_type = 'maintenance' AND resource_id = $2)",
        )
        .bind(task.id)
        .bind(ticket.id)
        .execute(&pool)
        .await
        .unwrap();

        assert_eq!(
            leftover, 0,
            "orphaned housekeeping/maintenance audit rows must not survive cleanup_room"
        );
    }

    /// Regression for security-eval H6: the seven room READ endpoints were
    /// login-only (`let _user_id = require_auth`), so any login could read
    /// guest names, emails and full financial state for every room. The
    /// detailed/history endpoints now demand `ROOM_OPERATIONS_READ`
    /// (`bookings:read` OR `housekeeping:read`); occupancy endpoints demand
    /// `rooms:read`. A caller holding no role at all must still be denied —
    /// that is what this test pins.
    ///
    /// The `housekeeping:read`-only half of the floor, and the booking
    /// redaction that goes with it, are pinned separately by
    /// `postgres_room_reads_admit_housekeeping_without_exposing_bookings`.
    #[tokio::test]
    async fn postgres_room_read_endpoints_enforce_permission_boundaries() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_010;
        let room_type_id = 980_410;

        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;

        // No roles at all: every guarded read must deny.
        let headers = auth_headers(actor_id);
        let err =
            rooms::get_room_history_handler(State(pool.clone()), Path(980_301), headers.clone())
                .await
                .expect_err("room history without a room-operations permission must be denied");
        assert!(matches!(err, ApiError::Forbidden(_)), "got {err:?}");

        let err = rooms::get_hotel_occupancy_summary_handler(State(pool.clone()), headers.clone())
            .await
            .expect_err("occupancy summary without rooms:read must be denied");
        assert!(matches!(err, ApiError::Forbidden(_)), "got {err:?}");

        // Grant both permissions through the shared admin test role; the RBAC
        // cache must be invalidated or the denial above stays cached.
        grant_permission(&pool, actor_id, "rooms:read").await;
        grant_permission(&pool, actor_id, "bookings:read").await;
        hotel_app_be::core::rbac_cache::clear_all();

        rooms::get_hotel_occupancy_summary_handler(State(pool.clone()), headers.clone())
            .await
            .map(drop)
            .expect("occupancy summary with rooms:read must succeed");

        rooms::get_room_history_handler(State(pool.clone()), Path(980_301), headers)
            .await
            .map(drop)
            .expect("room history with bookings:read must succeed");

        cleanup_actor(&pool, actor_id).await;
        cleanup_room_type(&pool, room_type_id).await;
    }

    /// Regression for the housekeeping 403 introduced alongside H6.
    ///
    /// The seeded `housekeeping` role is granted `navigation_room_management:read`
    /// — it is meant to work the Room Management page — but deliberately holds
    /// no bookings permission. Gating `/rooms/{id}/detailed` and
    /// `/rooms/{id}/history` on `bookings:read` alone 403'd the whole role:
    /// "Show History" and the room event dialog both failed for every
    /// housekeeper.
    ///
    /// Both halves must hold at once, so this test pins both:
    ///   1. `housekeeping:read` alone gets a 200 from both endpoints;
    ///   2. it still sees no booking payload — `current_booking`/`next_booking`
    ///      are omitted — while a `bookings:read` caller sees them, against the
    ///      SAME live booking.
    #[tokio::test]
    async fn postgres_room_reads_admit_housekeeping_without_exposing_bookings() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let housekeeper_id = 980_011;
        let front_desk_id = 980_012;
        let room_type_id = 980_411;
        let room_id = 980_311;
        let guest_id = 980_205;
        let booking_id = 980_105;
        let housekeeper_role = "rm980_housekeeping_only";
        let front_desk_role = "rm980_front_desk_only";

        // Fixtures are torn down before AND after: a crashed earlier run leaves
        // this file's fixed ids populated, and the booking below would then
        // collide on the room/date EXCLUDE constraint.
        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, room_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, housekeeper_id).await;
        cleanup_actor(&pool, front_desk_id).await;
        cleanup_scoped_role(&pool, housekeeper_role).await;
        cleanup_scoped_role(&pool, front_desk_role).await;

        seed_actor(&pool, housekeeper_id).await;
        seed_actor(&pool, front_desk_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "occupied").await;
        seed_guest(&pool, guest_id).await;

        // Yesterday..tomorrow puts the stay strictly inside
        // `check_in_date <= CURRENT_DATE AND check_out_date > CURRENT_DATE`
        // under either the UTC or the hotel-local reading of "today", so the
        // window cannot flip on a midnight-adjacent run.
        let today = Utc::now().date_naive();
        seed_booking(
            &pool,
            BookingFixture {
                actor_id: front_desk_id,
                booking_id,
                guest_id,
                room_id,
                status: "checked_in",
                check_in: today - Duration::days(1),
                check_out: today + Duration::days(1),
            },
        )
        .await;

        grant_scoped_permission(
            &pool,
            housekeeper_id,
            housekeeper_role,
            &["rooms:read", "rooms:update", "housekeeping:read"],
        )
        .await;
        grant_scoped_permission(&pool, front_desk_id, front_desk_role, &["bookings:read"]).await;
        hotel_app_be::core::rbac_cache::clear_all();

        let housekeeper_headers = auth_headers(housekeeper_id);
        let front_desk_headers = auth_headers(front_desk_id);

        // 1. Both endpoints must admit a housekeeping-only caller.
        rooms::get_room_history_handler(
            State(pool.clone()),
            Path(room_id),
            housekeeper_headers.clone(),
        )
        .await
        .map(drop)
        .expect("room history with housekeeping:read must succeed");

        let housekeeper_view = rooms::get_room_detailed_status_handler(
            State(pool.clone()),
            Path(room_id),
            housekeeper_headers,
        )
        .await
        .expect("room detailed status with housekeeping:read must succeed");

        // 2. And must still withhold the booking payload from it.
        let front_desk_view = rooms::get_room_detailed_status_handler(
            State(pool.clone()),
            Path(room_id),
            front_desk_headers,
        )
        .await
        .expect("room detailed status with bookings:read must succeed");

        // Clean up before the assertions, which can panic (lesson: theme 7).
        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, room_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, housekeeper_id).await;
        cleanup_actor(&pool, front_desk_id).await;
        cleanup_scoped_role(&pool, housekeeper_role).await;
        cleanup_scoped_role(&pool, front_desk_role).await;

        // Non-vacuous: the booking really is visible to a bookings:read caller,
        // so `None` below is redaction and not an empty fixture.
        let seen = front_desk_view
            .0
            .current_booking
            .as_ref()
            .expect("the seeded stay must be the room's current booking");
        assert_eq!(seen.id, booking_id);
        assert_eq!(seen.guest_name, format!("RM980 Guest {guest_id}"));

        assert!(
            housekeeper_view.0.current_booking.is_none(),
            "housekeeping:read must not receive current_booking (guest name, email, financials)"
        );
        assert!(
            housekeeper_view.0.next_booking.is_none(),
            "housekeeping:read must not receive next_booking"
        );
        // The room itself still has to arrive, or the endpoint is useless to
        // the role it was just re-opened for.
        assert_eq!(housekeeper_view.0.id, room_id);
        assert_eq!(housekeeper_view.0.status, "occupied");
    }

    // ===================================================================
    // Scenario 9: explicit unassign + the task_type/unassigned list filters.
    //
    // `assigned_to` patches are COALESCE-based, so a JSON `null` binds NULL
    // and keeps the old value — `clear_assignee` is the only unassign path.
    // This pins both directions: an unrelated patch must preserve the
    // assignee, and the flag must actually NULL the column.
    // ===================================================================

    #[tokio::test]
    async fn postgres_housekeeping_task_clear_assignee_and_list_filters() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_013;
        let room_id = 980_312;
        let room_type_id = 980_412;

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "dirty").await;

        // Task A gets an assignee; task B stays unassigned with a distinct type.
        let task_a = housekeeping::create_task(
            &pool,
            actor_id,
            serde_json::from_value(serde_json::json!({"room_id": room_id})).unwrap(),
        )
        .await
        .expect("task A creation must succeed");
        let task_a = housekeeping::update_task(
            &pool,
            actor_id,
            task_a.id,
            serde_json::from_value(serde_json::json!({"assigned_to": actor_id})).unwrap(),
        )
        .await
        .expect("assigning task A must succeed");
        assert_eq!(task_a.assigned_to, Some(actor_id));

        let task_b = housekeeping::create_task(
            &pool,
            actor_id,
            serde_json::from_value(
                serde_json::json!({"room_id": room_id, "task_type": "inspection"}),
            )
            .unwrap(),
        )
        .await
        .expect("task B creation must succeed");
        assert_eq!(task_b.task_type, "inspection");
        assert_eq!(task_b.assigned_to, None);

        // An unrelated patch must NOT clear the assignee (COALESCE contract).
        let task_a = housekeeping::update_task(
            &pool,
            actor_id,
            task_a.id,
            serde_json::from_value(serde_json::json!({"priority": "high"})).unwrap(),
        )
        .await
        .expect("priority patch must succeed");
        assert_eq!(
            task_a.assigned_to,
            Some(actor_id),
            "a patch without clear_assignee must preserve assigned_to"
        );

        // List filters, scoped to the fixture room so real DB rows can't leak in.
        let unassigned = housekeeping::list_tasks(
            &pool,
            serde_json::from_value::<ListHousekeepingTasksQuery>(
                serde_json::json!({"room_id": room_id, "unassigned": true}),
            )
            .unwrap(),
        )
        .await
        .expect("unassigned filter must succeed");
        assert!(unassigned.items.iter().any(|t| t.id == task_b.id));
        assert!(!unassigned.items.iter().any(|t| t.id == task_a.id));

        let assigned = housekeeping::list_tasks(
            &pool,
            serde_json::from_value::<ListHousekeepingTasksQuery>(
                serde_json::json!({"room_id": room_id, "unassigned": false}),
            )
            .unwrap(),
        )
        .await
        .expect("assigned filter must succeed");
        assert!(assigned.items.iter().any(|t| t.id == task_a.id));
        assert!(!assigned.items.iter().any(|t| t.id == task_b.id));

        let inspections = housekeeping::list_tasks(
            &pool,
            serde_json::from_value::<ListHousekeepingTasksQuery>(
                serde_json::json!({"room_id": room_id, "task_type": "inspection"}),
            )
            .unwrap(),
        )
        .await
        .expect("task_type filter must succeed");
        assert!(inspections.items.iter().any(|t| t.id == task_b.id));
        assert!(!inspections.items.iter().any(|t| t.id == task_a.id));

        // The explicit unassign path: flag clears, and the task re-joins the
        // unassigned set.
        let task_a = housekeeping::update_task(
            &pool,
            actor_id,
            task_a.id,
            serde_json::from_value(serde_json::json!({"clear_assignee": true})).unwrap(),
        )
        .await
        .expect("clear_assignee patch must succeed");
        assert_eq!(task_a.assigned_to, None);

        let unassigned = housekeeping::list_tasks(
            &pool,
            serde_json::from_value::<ListHousekeepingTasksQuery>(
                serde_json::json!({"room_id": room_id, "unassigned": true}),
            )
            .unwrap(),
        )
        .await
        .expect("unassigned filter must succeed after unassign");
        assert!(unassigned.items.iter().any(|t| t.id == task_a.id));
        assert!(unassigned.items.iter().any(|t| t.id == task_b.id));

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // ===================================================================
    // Scenario 10: maintenance tickets get the same explicit unassign path.
    // ===================================================================

    #[tokio::test]
    async fn postgres_maintenance_ticket_clear_assignee() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_014;
        let room_id = 980_313;
        let room_type_id = 980_413;

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "maintenance").await;

        let ticket = maintenance::create_ticket(
            &pool,
            actor_id,
            serde_json::from_value::<CreateMaintenanceTicketRequest>(serde_json::json!({
                "room_id": room_id,
                "title": "Broken hinge",
                "category": "furniture"
            }))
            .unwrap(),
        )
        .await
        .expect("ticket creation must succeed");

        let ticket = maintenance::update_ticket(
            &pool,
            actor_id,
            ticket.id,
            serde_json::from_value(serde_json::json!({"assigned_to": actor_id})).unwrap(),
        )
        .await
        .expect("assigning the ticket must succeed");
        assert_eq!(ticket.assigned_to, Some(actor_id));

        // Preserve-on-unrelated-patch, then clear — same contract as tasks.
        let ticket = maintenance::update_ticket(
            &pool,
            actor_id,
            ticket.id,
            serde_json::from_value(serde_json::json!({"priority": "high"})).unwrap(),
        )
        .await
        .expect("priority patch must succeed");
        assert_eq!(ticket.assigned_to, Some(actor_id));

        let ticket = maintenance::update_ticket(
            &pool,
            actor_id,
            ticket.id,
            serde_json::from_value(serde_json::json!({"clear_assignee": true})).unwrap(),
        )
        .await
        .expect("clear_assignee patch must succeed");
        assert_eq!(ticket.assigned_to, None);

        cleanup_room(&pool, room_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    // ===================================================================
    // Scenario 11: assignable_staff resolves the scope allowlist against
    // effective roles, and must not offer inactive or unscoped users.
    //
    // The query enumerates every active user in the DB, so assertions are
    // membership/non-membership of fixture users — the seeded admin and any
    // real staff legitimately appear in the lists.
    // ===================================================================

    #[tokio::test]
    async fn postgres_assignable_staff_resolves_scope_allowlist() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let hk_staff_id = 980_015;
        let maint_staff_id = 980_016;
        let inactive_hk_id = 980_017;
        let unrelated_id = 980_018;
        let hk_role = "rm980_assignable_hk";
        let maint_role = "rm980_assignable_maint";
        let unrelated_role = "rm980_assignable_rooms";

        for actor_id in [hk_staff_id, maint_staff_id, inactive_hk_id, unrelated_id] {
            cleanup_actor(&pool, actor_id).await;
        }
        for role in [hk_role, maint_role, unrelated_role] {
            cleanup_scoped_role(&pool, role).await;
        }

        for actor_id in [hk_staff_id, maint_staff_id, inactive_hk_id, unrelated_id] {
            seed_actor(&pool, actor_id).await;
        }
        grant_scoped_permission(&pool, hk_staff_id, hk_role, &["housekeeping:update"]).await;
        grant_scoped_permission(&pool, maint_staff_id, maint_role, &["maintenance:write"]).await;
        grant_scoped_permission(&pool, inactive_hk_id, hk_role, &["housekeeping:update"]).await;
        grant_scoped_permission(&pool, unrelated_id, unrelated_role, &["rooms:read"]).await;
        // Former staff member: the permission is still granted but the account
        // is deactivated — must not be assignable.
        sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
            .bind(inactive_hk_id)
            .execute(&pool)
            .await
            .unwrap();

        let hk_staff = housekeeping::assignable_staff(&pool, Some("housekeeping"))
            .await
            .expect("housekeeping scope must resolve");
        let hk_ids: Vec<i64> = hk_staff.iter().map(|m| m.id).collect();
        assert!(
            hk_ids.contains(&hk_staff_id),
            "housekeeping:update holder must be assignable to housekeeping tasks"
        );
        assert!(
            !hk_ids.contains(&maint_staff_id),
            "maintenance-only staff must not appear in the housekeeping scope"
        );
        assert!(
            !hk_ids.contains(&inactive_hk_id),
            "a deactivated account must never be offered for assignment"
        );
        assert!(
            !hk_ids.contains(&unrelated_id),
            "rooms:read alone must not make a user assignable"
        );

        let maint_staff = housekeeping::assignable_staff(&pool, Some("maintenance"))
            .await
            .expect("maintenance scope must resolve");
        let maint_ids: Vec<i64> = maint_staff.iter().map(|m| m.id).collect();
        assert!(maint_ids.contains(&maint_staff_id));
        assert!(!maint_ids.contains(&hk_staff_id));

        // Default scope is housekeeping; an unknown scope is a client error,
        // never an arbitrary permission lookup.
        let default_staff = housekeeping::assignable_staff(&pool, None)
            .await
            .expect("default scope must resolve");
        assert!(default_staff.iter().any(|m| m.id == hk_staff_id));

        let err = housekeeping::assignable_staff(&pool, Some("users:read"))
            .await
            .expect_err("a scope outside the allowlist must be rejected");
        assert!(matches!(err, ApiError::BadRequest(_)));

        // Clean up before assertions above could leave residue on a rerun;
        // fixture ids are reused, so teardown order mirrors setup order.
        for actor_id in [hk_staff_id, maint_staff_id, inactive_hk_id, unrelated_id] {
            cleanup_actor(&pool, actor_id).await;
        }
        for role in [hk_role, maint_role, unrelated_role] {
            cleanup_scoped_role(&pool, role).await;
        }
    }

    /// Regression: `execute_room_change_tx` referenced a
    /// `bookings.room_rate_override` column that has never existed in any
    /// schema version, so every execute-change call 500'd in production
    /// (`column "room_rate_override" does not exist`). The override is an
    /// input-only value: a re-price lands on `room_rate` + the
    /// weekday/weekend override columns with `subtotal`/`total_amount`
    /// prorated from `max(hotel_today, check_in_date)` forward so past nights
    /// stay at their prior rate; an omitted override preserves all four.
    #[tokio::test]
    async fn postgres_execute_room_change_reassigns_and_reprices() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_019;
        let booking_id = 980_103;
        let guest_id = 980_203;
        let room_type_id = 980_404;
        let (source_id, target_id, second_target_id) = (980_314, 980_315, 980_316);

        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, source_id).await;
        cleanup_room(&pool, target_id).await;
        cleanup_room(&pool, second_target_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        grant_permission(&pool, actor_id, "bookings:update").await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, source_id, room_type_id, "occupied").await;
        seed_room(&pool, target_id, room_type_id, "available").await;
        seed_room(&pool, second_target_id, room_type_id, "available").await;
        seed_guest(&pool, guest_id).await;

        // A checked-in booking spanning hotel_today: check_in yesterday,
        // check_out in two days — three nights total (1 past at 150.00,
        // 2 from hotel_today forward).
        let today = hotel_app_be::core::db::hotel_today(&pool).await.unwrap();
        let check_in = today - Duration::days(1);
        let check_out = check_in + Duration::days(3);
        seed_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id: source_id,
                status: "checked_in",
                check_in,
                check_out,
            },
        )
        .await;

        let _ = rooms::execute_room_change_handler(
            State(pool.clone()),
            Path(source_id),
            auth_headers(actor_id),
            axum::Json(serde_json::json!({
                "target_room_id": target_id,
                "room_rate_override": 200.0,
            })),
        )
        .await
        .expect("room change with a rate override must succeed");

        let (moved_to, rate, weekday, weekend, subtotal, total): (
            i64,
            String,
            String,
            String,
            String,
            String,
        ) = sqlx::query_as(
            "SELECT room_id, room_rate::text, rate_override_weekday::text, \
                    rate_override_weekend::text, subtotal::text, total_amount::text \
             FROM bookings WHERE id = $1",
        )
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            moved_to, target_id,
            "the booking must move to the target room"
        );
        assert_eq!(rate, "200.00", "the override lands on room_rate");
        assert_eq!(weekday, "200.00");
        assert_eq!(weekend, "200.00");
        assert_eq!(
            subtotal, "550.00",
            "subtotal = 1 past night * 150 + 2 forward nights * 200"
        );
        assert_eq!(total, "550.00");
        assert_eq!(room_status_of(&pool, source_id).await, "dirty");
        assert_eq!(room_status_of(&pool, target_id).await, "occupied");

        // A second change without an override keeps every re-priced value —
        // the COALESCE path must not blank the rate columns.
        let _ = rooms::execute_room_change_handler(
            State(pool.clone()),
            Path(target_id),
            auth_headers(actor_id),
            axum::Json(serde_json::json!({"target_room_id": second_target_id})),
        )
        .await
        .expect("room change without an override must succeed");

        let (moved_to, rate, subtotal): (i64, String, String) = sqlx::query_as(
            "SELECT room_id, room_rate::text, subtotal::text FROM bookings WHERE id = $1",
        )
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(moved_to, second_target_id);
        assert_eq!(rate, "200.00", "an omitted override preserves the rate");
        assert_eq!(subtotal, "550.00");
        assert_eq!(room_status_of(&pool, second_target_id).await, "occupied");

        // `room_changes.from_room_id`/`to_room_id` carry no cascade — delete
        // by booking before the room/booking teardowns hit those FKs.
        sqlx::query("DELETE FROM room_changes WHERE booking_id = $1")
            .bind(booking_id)
            .execute(&pool)
            .await
            .unwrap();
        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, source_id).await;
        cleanup_room(&pool, target_id).await;
        cleanup_room(&pool, second_target_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }

    #[tokio::test]
    async fn postgres_fetch_room_reviews_joins_via_bookings_and_filters_published() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 980_010;
        let room_type_id = 980_420;
        let room_id = 980_320;
        let guest_id = 980_520;
        let booking_id = 980_620;

        sqlx::query("DELETE FROM guest_reviews WHERE guest_id = $1 OR booking_id = $2")
            .bind(guest_id)
            .bind(booking_id)
            .execute(&pool)
            .await
            .unwrap();
        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, room_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;

        seed_actor(&pool, actor_id).await;
        seed_room_type(&pool, room_type_id).await;
        seed_room(&pool, room_id, room_type_id, "available").await;
        seed_guest(&pool, guest_id).await;
        let today = hotel_app_be::core::db::hotel_today(&pool).await.unwrap();
        seed_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                status: "checked_out",
                check_in: today - Duration::days(2),
                check_out: today,
            },
        )
        .await;

        let rt_name: String = sqlx::query_scalar("SELECT name FROM room_types WHERE id = $1")
            .bind(room_type_id)
            .fetch_one(&pool)
            .await
            .unwrap();

        sqlx::query(
            "INSERT INTO guest_reviews (guest_id, booking_id, overall_rating, title, content, is_published) \
             VALUES ($1, $2, 4.5, 'Published Review', 'Very clean room', true), \
                    ($1, $2, 2.0, 'Unpublished Draft', 'Hidden', false)",
        )
        .bind(guest_id)
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();

        let reviews = hotel_app_be::modules::rooms::queries::fetch_room_reviews(&pool, &rt_name)
            .await
            .expect("fetch_room_reviews must succeed without unknown room_type_id column error");
        assert_eq!(
            reviews.len(),
            1,
            "only published reviews should be returned"
        );
        assert_eq!(reviews[0].title.as_deref(), Some("Published Review"));
        assert_eq!(reviews[0].room_type_id, Some(room_type_id));

        sqlx::query("DELETE FROM guest_reviews WHERE guest_id = $1 OR booking_id = $2")
            .bind(guest_id)
            .bind(booking_id)
            .execute(&pool)
            .await
            .unwrap();
        cleanup_booking(&pool, booking_id).await;
        cleanup_room(&pool, room_id).await;
        cleanup_guest(&pool, guest_id).await;
        cleanup_room_type(&pool, room_type_id).await;
        cleanup_actor(&pool, actor_id).await;
    }
}
