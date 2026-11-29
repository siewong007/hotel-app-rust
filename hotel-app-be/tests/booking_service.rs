//! Integration tests for `services::booking`
//!
//! Pure unit tests run without a database; PostgreSQL workflow tests use
//! `DATABASE_URL` when it is available.

#![allow(clippy::unwrap_used)]

use hotel_app_be::modules::bookings::helpers as booking;

// The PostgreSQL workflow tests share a single database and exercise DDL on the
// `audit_logs` table (installing/dropping failure triggers). Run in parallel
// they deadlock — a trigger's AccessExclusiveLock races other tests' inserts.
// This process-global async mutex serializes them; each test holds the guard
// for its whole body via the value returned from `setup_pg_pool`.
fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

// ---------------------------------------------------------------------------
// Unit tests — no database needed
// ---------------------------------------------------------------------------

#[test]
fn booking_number_has_correct_format() {
    let n = booking::generate_booking_number();

    // Expected: "BK-YYYYMMDD-XXXXXXXX"
    let parts: Vec<&str> = n.splitn(3, '-').collect();
    assert_eq!(
        parts.len(),
        3,
        "number should have 3 dash-separated segments: {n}"
    );
    assert_eq!(parts[0], "BK");
    assert_eq!(
        parts[1].len(),
        8,
        "date segment should be 8 digits (YYYYMMDD): {n}"
    );
    assert!(
        parts[1].chars().all(|c| c.is_ascii_digit()),
        "date segment must be all digits: {n}"
    );
    assert_eq!(parts[2].len(), 8, "UUID suffix should be 8 hex chars: {n}");
    assert!(
        parts[2].chars().all(|c| c.is_ascii_hexdigit() || c == '-'),
        "UUID suffix should be hex: {n}"
    );
}

#[test]
fn booking_numbers_are_unique() {
    let numbers: std::collections::HashSet<String> = (0..200)
        .map(|_| booking::generate_booking_number())
        .collect();
    assert_eq!(
        numbers.len(),
        200,
        "Generated duplicate booking numbers within 200 samples"
    );
}

mod postgres_tests {
    use hotel_app_be::core::error::ApiError;
    use hotel_app_be::modules::bookings::service as bookings;
    use rust_decimal::Decimal;
    use sqlx::{PgPool, Row, postgres::PgPoolOptions};

    async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!("Skipping PostgreSQL workflow test because DATABASE_URL is not set");
                return None;
            }
        };

        /// Initialize process config exactly once for suites whose flows now touch
        /// config-dependent side effects (checkout receipt footer).
        fn core_config_init_in_tests() {
            if std::env::var("SETTINGS_CACHE_TTL_SECS").is_err() {
                // SAFETY: single-test binary; no concurrent environment readers.
                unsafe { std::env::set_var("SETTINGS_CACHE_TTL_SECS", "0") };
            }
            if std::env::var("JWT_SECRET").is_err() {
                // SAFETY: single-test binary; no concurrent environment readers.
                unsafe { std::env::set_var("JWT_SECRET", "test-secret-test-secret-test-secret") };
            }
            hotel_app_be::core::config::init_from_env().expect("test config initialises from env");
        }

        // Serialize against the other PostgreSQL workflow tests (shared DB + DDL).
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

        // Checkout now queues a transactional receipt email whose footer reads
        // process config (public base URL + token secret). Production always
        // initializes config at startup; mirror that here.
        core_config_init_in_tests();

        Some((pool, guard))
    }

    async fn ensure_admin_actor(pool: &PgPool, actor_id: i64) {
        sqlx::query(
            "INSERT INTO roles (name, display_name, description, is_system_role, priority) \
             VALUES ('admin', 'Administrator', 'Test admin role', true, 100) \
             ON CONFLICT (name) DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO permissions (name, resource, action, description, is_system_permission) VALUES \
             ('bookings:update', 'bookings', 'update', 'Update bookings', true), \
             ('bookings:delete', 'bookings', 'delete', 'Delete bookings', true), \
             ('bookings:manage', 'bookings', 'manage', 'Manage bookings', true) \
             ON CONFLICT (name) DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id) \
             SELECT r.id, p.id FROM roles r CROSS JOIN permissions p \
             WHERE r.name = 'admin' AND p.name IN ('bookings:update', 'bookings:delete', 'bookings:manage') \
             ON CONFLICT DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();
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
        .bind(format!("pg_void_actor_{actor_id}"))
        .bind(format!("pg-void-actor-{actor_id}@hotel.local"))
        .bind(format!("PG Void Actor {actor_id}"))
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

    async fn cleanup_pg_fixture(
        pool: &PgPool,
        actor_id: i64,
        room_type_id: i64,
        room_ids: &[i64],
        guest_ids: &[i64],
        booking_ids: &[i64],
    ) {
        for booking_id in booking_ids {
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
            sqlx::query(
                "DELETE FROM audit_logs WHERE resource_type = 'booking' AND resource_id = $1",
            )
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

        for guest_id in guest_ids {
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

        for room_id in room_ids {
            sqlx::query("DELETE FROM room_status_change_log WHERE room_id = $1")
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
        sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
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

    /// Fixture ids and flags for a seeded PostgreSQL booking.
    ///
    /// Deliberately no `Default`: every field must be stated at the call site
    /// so a forgotten id cannot silently become 0.
    struct BookingFixture<'a> {
        actor_id: i64,
        booking_id: i64,
        guest_id: i64,
        room_id: i64,
        room_type_id: i64,
        status: &'a str,
        is_complimentary: bool,
    }

    async fn seed_pg_booking(pool: &PgPool, fixture: BookingFixture<'_>) {
        let BookingFixture {
            actor_id,
            booking_id,
            guest_id,
            room_id,
            room_type_id,
            status,
            is_complimentary,
        } = fixture;
        ensure_admin_actor(pool, actor_id).await;
        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 150.00, 2) \
             ON CONFLICT (id) DO UPDATE SET code = EXCLUDED.code, name = EXCLUDED.name, base_price = EXCLUDED.base_price",
        )
        .bind(room_type_id)
        .bind(format!("PGRT{room_type_id}"))
        .bind(format!("PG Test Room Type {room_type_id}"))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'reserved') \
             ON CONFLICT (id) DO UPDATE SET room_number = EXCLUDED.room_number, room_type_id = EXCLUDED.room_type_id, status = EXCLUDED.status",
        )
        .bind(room_id)
        .bind(format!("PG{room_id}"))
        .bind(room_type_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name, email) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, 'Postgres', $3, $4) \
             ON CONFLICT (id) DO UPDATE SET nick_name = EXCLUDED.nick_name, email = EXCLUDED.email",
        )
        .bind(guest_id)
        .bind(format!("Postgres Guest {guest_id}"))
        .bind(format!("Guest{guest_id}"))
        .bind(format!("pg-guest-{guest_id}@hotel.local"))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO bookings (
                id, booking_number, guest_id, guest_name, guest_email, room_id,
                check_in_date, check_out_date, adults, children,
                room_rate, subtotal, total_amount, status, payment_status,
                is_complimentary, created_by
             )
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6, '2031-01-10', '2031-01-12', 1, 0,
                     150.00, 300.00, 300.00, $7, 'partial', $8, $9)",
        )
        .bind(booking_id)
        .bind(format!("BK-PG-{booking_id}"))
        .bind(guest_id)
        .bind(format!("Postgres Guest {guest_id}"))
        .bind(format!("pg-guest-{guest_id}@hotel.local"))
        .bind(room_id)
        .bind(status)
        .bind(is_complimentary)
        .bind(actor_id)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn insert_pg_completed_payment(pool: &PgPool, booking_id: i64, actor_id: i64) {
        sqlx::query(
            "INSERT INTO payments (booking_id, amount, payment_method, payment_type, status, created_by, processed_by) \
             VALUES ($1, $2, 'cash', 'booking', 'completed', $3, $3)",
        )
        .bind(booking_id)
        .bind(Decimal::new(10_000, 2))
        .bind(actor_id)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn count_pg_rows(pool: &PgPool, table: &str, booking_id: i64) -> i64 {
        let query = format!("SELECT COUNT(*) FROM {table} WHERE booking_id = $1");
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*query))
            .bind(booking_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn postgres_void_booking_updates_workflow_side_effects() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 930_001;
        let booking_id = 930_101;
        let guest_id = 930_201;
        let room_id = 930_301;
        let room_type_id = 930_401;
        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
        seed_pg_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                room_type_id,
                status: "confirmed",
                is_complimentary: false,
            },
        )
        .await;
        insert_pg_completed_payment(&pool, booking_id, actor_id).await;

        let result =
            bookings::void_booking(&pool, actor_id, booking_id, Some("PG void".to_string()))
                .await
                .expect("postgres booking should void");

        let booking = sqlx::query("SELECT status, payment_status FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let room_status: String = sqlx::query_scalar("SELECT status FROM rooms WHERE id = $1")
            .bind(room_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let payment_status: String =
            sqlx::query_scalar("SELECT status FROM payments WHERE booking_id = $1")
                .bind(booking_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs WHERE resource_type = 'booking' AND resource_id = $1 AND action = 'booking_voided'",
        )
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(result["booking_id"].as_i64(), Some(booking_id));
        assert_eq!(booking.get::<String, _>("status"), "voided");
        assert_eq!(booking.get::<String, _>("payment_status"), "void");
        assert_eq!(room_status, "available");
        assert_eq!(payment_status, "void");
        assert_eq!(count_pg_rows(&pool, "booking_history", booking_id).await, 1);
        assert_eq!(
            count_pg_rows(&pool, "booking_modifications", booking_id).await,
            1
        );
        assert_eq!(audit_count, 1);

        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
    }

    #[tokio::test]
    async fn postgres_concurrent_void_allows_only_one_success() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 930_002;
        let booking_id = 930_102;
        let guest_id = 930_202;
        let room_id = 930_302;
        let room_type_id = 930_402;
        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
        seed_pg_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                room_type_id,
                status: "confirmed",
                is_complimentary: false,
            },
        )
        .await;

        let pool_a = pool.clone();
        let pool_b = pool.clone();
        let (first, second) = tokio::join!(
            bookings::void_booking(&pool_a, actor_id, booking_id, None),
            bookings::void_booking(&pool_b, actor_id, booking_id, None)
        );

        let success_count = usize::from(first.is_ok()) + usize::from(second.is_ok());
        assert_eq!(
            success_count, 1,
            "exactly one concurrent void should succeed: first={first:?}, second={second:?}"
        );
        let failed = if first.is_ok() { second } else { first };
        assert!(
            matches!(failed, Err(ApiError::BadRequest(_))),
            "second void should return a controlled state error"
        );
        assert_eq!(count_pg_rows(&pool, "booking_history", booking_id).await, 1);
        assert_eq!(
            count_pg_rows(&pool, "booking_modifications", booking_id).await,
            1
        );

        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
    }

    #[tokio::test]
    async fn postgres_reactivation_rejects_room_date_conflict() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 930_003;
        let voided_booking_id = 930_103;
        let conflicting_booking_id = 930_104;
        let voided_guest_id = 930_203;
        let conflicting_guest_id = 930_204;
        let room_id = 930_303;
        let room_type_id = 930_403;
        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[voided_guest_id, conflicting_guest_id],
            &[voided_booking_id, conflicting_booking_id],
        )
        .await;
        seed_pg_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id: voided_booking_id,
                guest_id: voided_guest_id,
                room_id,
                room_type_id,
                status: "voided",
                is_complimentary: false,
            },
        )
        .await;
        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name, email) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, 'Conflict', $3, $4)",
        )
        .bind(conflicting_guest_id)
        .bind(format!("Conflict Guest {conflicting_guest_id}"))
        .bind(format!("Guest{conflicting_guest_id}"))
        .bind(format!("pg-conflict-{conflicting_guest_id}@hotel.local"))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO bookings (
                id, booking_number, guest_id, guest_name, guest_email, room_id,
                check_in_date, check_out_date, adults, children,
                room_rate, subtotal, total_amount, status, payment_status, created_by
             )
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6, '2031-01-11', '2031-01-13', 1, 0,
                     150.00, 300.00, 300.00, 'confirmed', 'partial', $7)",
        )
        .bind(conflicting_booking_id)
        .bind(format!("BK-PG-{conflicting_booking_id}"))
        .bind(conflicting_guest_id)
        .bind(format!("Conflict Guest {conflicting_guest_id}"))
        .bind(format!("pg-conflict-{conflicting_guest_id}@hotel.local"))
        .bind(room_id)
        .bind(actor_id)
        .execute(&pool)
        .await
        .unwrap();

        let result = bookings::reactivate_booking(&pool, actor_id, voided_booking_id).await;

        assert!(
            matches!(result, Err(ApiError::BadRequest(ref message)) if message.contains("already booked")),
            "expected conflict rejection, got: {result:?}"
        );
        let status: String = sqlx::query_scalar("SELECT status FROM bookings WHERE id = $1")
            .bind(voided_booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "voided");

        // A same-day hourly stay occupies its arrival calendar date. When that
        // date is exactly this booking's checkout, the two normalized ranges
        // are adjacent and reactivation must not report a conflict.
        sqlx::query(
            "UPDATE bookings SET check_in_date = '2031-01-12', check_out_date = '2031-01-12' WHERE id = $1",
        )
        .bind(conflicting_booking_id)
        .execute(&pool)
        .await
        .unwrap();
        let adjacent_result =
            bookings::reactivate_booking(&pool, actor_id, voided_booking_id).await;
        assert!(
            adjacent_result.is_ok(),
            "a back-to-back same-day stay must not block reactivation: {adjacent_result:?}"
        );
        let reactivated_status: String =
            sqlx::query_scalar("SELECT status FROM bookings WHERE id = $1")
                .bind(voided_booking_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(reactivated_status, "confirmed");

        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[voided_guest_id, conflicting_guest_id],
            &[voided_booking_id, conflicting_booking_id],
        )
        .await;
    }

    #[tokio::test]
    async fn postgres_void_restores_complimentary_credits() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 930_004;
        let booking_id = 930_105;
        let guest_id = 930_205;
        let room_id = 930_305;
        let room_type_id = 930_405;
        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
        seed_pg_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                room_type_id,
                status: "confirmed",
                is_complimentary: true,
            },
        )
        .await;

        let result = bookings::void_booking(&pool, actor_id, booking_id, None)
            .await
            .expect("complimentary postgres booking should void");

        let credits: i32 = sqlx::query_scalar(
            "SELECT nights_available FROM guest_complimentary_credits WHERE guest_id = $1 AND room_type_id = $2",
        )
        .bind(guest_id)
        .bind(room_type_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(result["complimentary_nights_credited"].as_i64(), Some(2));
        assert_eq!(credits, 2);

        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
    }

    async fn install_audit_failure_trigger(pool: &PgPool, booking_id: i64) {
        let function_name = format!("fail_void_audit_{booking_id}");
        let trigger_name = format!("trg_fail_void_audit_{booking_id}");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP TRIGGER IF EXISTS {trigger_name} ON audit_logs"
        )))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP FUNCTION IF EXISTS {function_name}()"
        )))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"
            CREATE FUNCTION {function_name}() RETURNS trigger AS $$
            BEGIN
                IF NEW.action = 'booking_voided'
                   AND NEW.resource_type = 'booking'
                   AND NEW.resource_id = {booking_id} THEN
                    RAISE EXCEPTION 'forced audit failure for booking {booking_id}';
                END IF;
                RETURN NEW;
            END;
            $$ LANGUAGE plpgsql
            "#
        )))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TRIGGER {trigger_name} BEFORE INSERT ON audit_logs \
             FOR EACH ROW EXECUTE FUNCTION {function_name}()"
        )))
        .execute(pool)
        .await
        .unwrap();
    }

    async fn drop_audit_failure_trigger(pool: &PgPool, booking_id: i64) {
        let function_name = format!("fail_void_audit_{booking_id}");
        let trigger_name = format!("trg_fail_void_audit_{booking_id}");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP TRIGGER IF EXISTS {trigger_name} ON audit_logs"
        )))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP FUNCTION IF EXISTS {function_name}()"
        )))
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn postgres_void_rolls_back_when_late_audit_insert_fails() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 930_005;
        let booking_id = 930_106;
        let guest_id = 930_206;
        let room_id = 930_306;
        let room_type_id = 930_406;
        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
        seed_pg_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                room_type_id,
                status: "confirmed",
                is_complimentary: true,
            },
        )
        .await;
        insert_pg_completed_payment(&pool, booking_id, actor_id).await;
        install_audit_failure_trigger(&pool, booking_id).await;

        let result = bookings::void_booking(&pool, actor_id, booking_id, None).await;
        drop_audit_failure_trigger(&pool, booking_id).await;

        assert!(
            matches!(result, Err(ApiError::Database(_))),
            "expected forced audit failure, got: {result:?}"
        );

        let booking = sqlx::query(
            "SELECT status, payment_status, cancelled_at IS NULL AS no_cancelled_at, cancelled_by IS NULL AS no_cancelled_by \
             FROM bookings WHERE id = $1",
        )
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let room_status: String = sqlx::query_scalar("SELECT status FROM rooms WHERE id = $1")
            .bind(room_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let payment_status: String =
            sqlx::query_scalar("SELECT status FROM payments WHERE booking_id = $1")
                .bind(booking_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        let credits_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM guest_complimentary_credits WHERE guest_id = $1 AND room_type_id = $2",
        )
        .bind(guest_id)
        .bind(room_type_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(booking.get::<String, _>("status"), "confirmed");
        assert_eq!(booking.get::<String, _>("payment_status"), "partial");
        assert!(booking.get::<bool, _>("no_cancelled_at"));
        assert!(booking.get::<bool, _>("no_cancelled_by"));
        // The fixture stay is in 2031, so the room was never held; the rolled
        // back void leaves it as it was.
        assert_eq!(room_status, "available");
        assert_eq!(payment_status, "completed");
        assert_eq!(count_pg_rows(&pool, "booking_history", booking_id).await, 0);
        assert_eq!(
            count_pg_rows(&pool, "booking_modifications", booking_id).await,
            0
        );
        assert_eq!(credits_count, 0);

        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
    }

    // -----------------------------------------------------------------------
    // Manual check-in (PostgreSQL)
    // -----------------------------------------------------------------------

    async fn install_checkin_audit_failure_trigger(pool: &PgPool, booking_id: i64) {
        let function_name = format!("fail_checkin_audit_{booking_id}");
        let trigger_name = format!("trg_fail_checkin_audit_{booking_id}");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP TRIGGER IF EXISTS {trigger_name} ON audit_logs"
        )))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP FUNCTION IF EXISTS {function_name}()"
        )))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"
            CREATE FUNCTION {function_name}() RETURNS trigger AS $$
            BEGIN
                IF NEW.action = 'booking_checkin'
                   AND NEW.resource_type = 'booking'
                   AND NEW.resource_id = {booking_id} THEN
                    RAISE EXCEPTION 'forced audit failure for booking {booking_id}';
                END IF;
                RETURN NEW;
            END;
            $$ LANGUAGE plpgsql
            "#
        )))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TRIGGER {trigger_name} BEFORE INSERT ON audit_logs \
             FOR EACH ROW EXECUTE FUNCTION {function_name}()"
        )))
        .execute(pool)
        .await
        .unwrap();
    }

    async fn drop_checkin_audit_failure_trigger(pool: &PgPool, booking_id: i64) {
        let function_name = format!("fail_checkin_audit_{booking_id}");
        let trigger_name = format!("trg_fail_checkin_audit_{booking_id}");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP TRIGGER IF EXISTS {trigger_name} ON audit_logs"
        )))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP FUNCTION IF EXISTS {function_name}()"
        )))
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn postgres_checkin_updates_workflow_side_effects() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_001;
        let booking_id = 940_101;
        let guest_id = 940_201;
        let room_id = 940_301;
        let room_type_id = 940_401;
        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
        seed_pg_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                room_type_id,
                status: "confirmed",
                is_complimentary: false,
            },
        )
        .await;
        // Check-in now requires an IC/passport on file (see
        // `checkin_booking_flow_for_booking`); `seed_pg_booking` doesn't set one.
        sqlx::query("UPDATE guests SET ic_number = $1 WHERE id = $2")
            .bind(format!("PG-IC-{guest_id}"))
            .bind(guest_id)
            .execute(&pool)
            .await
            .unwrap();

        let checkin: hotel_app_be::models::CheckInRequest =
            serde_json::from_value(serde_json::json!({
                "payment_record": {"amount": 150.0, "payment_method": "cash", "payment_type": "booking", "notes": "pg full"}
            }))
            .unwrap();
        let booking = bookings::manual_checkin(&pool, actor_id, booking_id, Some(checkin))
            .await
            .expect("postgres booking should check in");
        assert_eq!(booking.status, "checked_in");

        let row = sqlx::query(
            "SELECT status, actual_check_in IS NOT NULL AS has_actual FROM bookings WHERE id = $1",
        )
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let room_status: String = sqlx::query_scalar("SELECT status FROM rooms WHERE id = $1")
            .bind(room_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs WHERE resource_type = 'booking' AND resource_id = $1 AND action = 'booking_checkin'",
        )
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(row.get::<String, _>("status"), "checked_in");
        assert!(row.get::<bool, _>("has_actual"));
        assert_eq!(room_status, "occupied");
        assert_eq!(count_pg_rows(&pool, "payments", booking_id).await, 1);
        assert_eq!(count_pg_rows(&pool, "booking_history", booking_id).await, 1);
        assert_eq!(
            count_pg_rows(&pool, "booking_modifications", booking_id).await,
            1
        );
        assert_eq!(audit_count, 1);

        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
    }

    #[tokio::test]
    async fn postgres_concurrent_checkin_allows_only_one_success() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_002;
        let booking_id = 940_102;
        let guest_id = 940_202;
        let room_id = 940_302;
        let room_type_id = 940_402;
        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
        seed_pg_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                room_type_id,
                status: "confirmed",
                is_complimentary: false,
            },
        )
        .await;
        sqlx::query("UPDATE guests SET ic_number = $1 WHERE id = $2")
            .bind(format!("PG-IC-{guest_id}"))
            .bind(guest_id)
            .execute(&pool)
            .await
            .unwrap();

        let pool_a = pool.clone();
        let pool_b = pool.clone();
        let (first, second) = tokio::join!(
            bookings::manual_checkin(&pool_a, actor_id, booking_id, None),
            bookings::manual_checkin(&pool_b, actor_id, booking_id, None)
        );

        let success_count = usize::from(first.is_ok()) + usize::from(second.is_ok());
        assert_eq!(
            success_count, 1,
            "exactly one concurrent check-in should succeed: first={first:?}, second={second:?}"
        );
        let failed = if first.is_ok() { second } else { first };
        assert!(
            matches!(failed, Err(ApiError::BadRequest(_))),
            "the losing check-in should return a controlled state error, got: {failed:?}"
        );
        assert_eq!(count_pg_rows(&pool, "booking_history", booking_id).await, 1);
        assert_eq!(
            count_pg_rows(&pool, "booking_modifications", booking_id).await,
            1
        );

        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
    }

    #[tokio::test]
    async fn postgres_checkin_rolls_back_when_late_audit_insert_fails() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_003;
        let booking_id = 940_103;
        let guest_id = 940_203;
        let room_id = 940_303;
        let room_type_id = 940_403;
        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
        seed_pg_booking(
            &pool,
            BookingFixture {
                actor_id,
                booking_id,
                guest_id,
                room_id,
                room_type_id,
                status: "confirmed",
                is_complimentary: false,
            },
        )
        .await;
        sqlx::query("UPDATE guests SET ic_number = $1 WHERE id = $2")
            .bind(format!("PG-IC-{guest_id}"))
            .bind(guest_id)
            .execute(&pool)
            .await
            .unwrap();
        install_checkin_audit_failure_trigger(&pool, booking_id).await;

        let checkin: hotel_app_be::models::CheckInRequest =
            serde_json::from_value(serde_json::json!({
                "payment_record": {"amount": 75.0, "payment_method": "cash", "payment_type": "booking"}
            }))
            .unwrap();
        let result = bookings::manual_checkin(&pool, actor_id, booking_id, Some(checkin)).await;
        drop_checkin_audit_failure_trigger(&pool, booking_id).await;

        assert!(
            matches!(result, Err(ApiError::Database(_))),
            "expected forced audit failure, got: {result:?}"
        );

        let row = sqlx::query(
            "SELECT status, actual_check_in IS NULL AS no_actual FROM bookings WHERE id = $1",
        )
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let room_status: String = sqlx::query_scalar("SELECT status FROM rooms WHERE id = $1")
            .bind(room_id)
            .fetch_one(&pool)
            .await
            .unwrap();

        // The whole check-in unwinds: status, timestamp, room, payment, and the
        // history/modification writes all roll back together.
        assert_eq!(row.get::<String, _>("status"), "confirmed");
        assert!(row.get::<bool, _>("no_actual"));
        // The fixture stay is in 2031, so the room is not held before the
        // check-in (which rolled back).
        assert_eq!(room_status, "available");
        assert_eq!(count_pg_rows(&pool, "payments", booking_id).await, 0);
        assert_eq!(count_pg_rows(&pool, "booking_history", booking_id).await, 0);
        assert_eq!(
            count_pg_rows(&pool, "booking_modifications", booking_id).await,
            0
        );

        cleanup_pg_fixture(
            &pool,
            actor_id,
            room_type_id,
            &[room_id],
            &[guest_id],
            &[booking_id],
        )
        .await;
    }
}

mod postgres_reactivation_tests {
    use axum::Json;
    use axum::extract::{Extension, Path, State};
    use chrono::NaiveDate;
    use hotel_app_be::core::error::ApiError;
    use hotel_app_be::modules::bookings::models::BookingUpdateInput;
    use hotel_app_be::modules::bookings::service as bookings;
    use sqlx::postgres::PgPoolOptions;
    use sqlx::{PgPool, Row};
    use std::time::Duration;

    async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!("skipping PostgreSQL booking workflow test; DATABASE_URL is not set");
                return None;
            }
        };

        // Serialize against the other PostgreSQL workflow tests (shared DB + DDL).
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
            .expect("connect to PostgreSQL test database");
        Some((pool, guard))
    }

    async fn cleanup_pg_fixture(
        pool: &PgPool,
        actor_id: i64,
        role_name: &str,
        room_type_id: i64,
        room_id: i64,
        guest_id: i64,
        booking_id: i64,
    ) {
        sqlx::query("DELETE FROM audit_logs WHERE resource_type = 'booking' AND resource_id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .ok();
        sqlx::query("DELETE FROM booking_modifications WHERE booking_id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .ok();
        sqlx::query("DELETE FROM booking_history WHERE booking_id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .ok();
        sqlx::query("DELETE FROM bookings WHERE id = $1")
            .bind(booking_id)
            .execute(pool)
            .await
            .ok();
        // The room-status sync trigger logs to room_status_change_log (FK on
        // room_id, no cascade) during reactivation; without this delete the
        // rooms/room_types deletes below are FK-blocked and reruns collide.
        sqlx::query("DELETE FROM room_status_change_log WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .ok();
        sqlx::query("DELETE FROM rooms WHERE id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .ok();
        sqlx::query("DELETE FROM room_types WHERE id = $1")
            .bind(room_type_id)
            .execute(pool)
            .await
            .ok();
        sqlx::query("DELETE FROM guests WHERE id = $1")
            .bind(guest_id)
            .execute(pool)
            .await
            .ok();
        sqlx::query(
            "DELETE FROM user_roles WHERE user_id = $1 OR role_id IN (SELECT id FROM roles WHERE name = $2)",
        )
        .bind(actor_id)
        .bind(role_name)
        .execute(pool)
        .await
        .ok();
        sqlx::query(
            "DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE name = $1)",
        )
        .bind(role_name)
        .execute(pool)
        .await
        .ok();
        sqlx::query("DELETE FROM roles WHERE name = $1")
            .bind(role_name)
            .execute(pool)
            .await
            .ok();
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(actor_id)
            .execute(pool)
            .await
            .ok();
    }

    async fn seed_pg_reactivation_fixture(
        pool: &PgPool,
        actor_id: i64,
        role_name: &str,
        room_type_id: i64,
        room_id: i64,
        guest_id: i64,
        booking_id: i64,
    ) {
        // Every fixed-id insert below is an upsert that RESETS the row to its
        // pre-test state, so a rerun against the same database starts from a
        // 'voided' booking even when cleanup was FK-blocked by leftover rows.
        sqlx::query(
            "INSERT INTO users (id, username, email, full_name, is_active, is_verified) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'Reactivation Actor', true, true) \
             ON CONFLICT (id) DO UPDATE SET \
                 username = EXCLUDED.username, \
                 email = EXCLUDED.email, \
                 is_active = true, \
                 is_verified = true",
        )
        .bind(actor_id)
        .bind(format!("reactivation_actor_{actor_id}"))
        .bind(format!("reactivation_actor_{actor_id}@example.com"))
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO permissions (name, resource, action, description, is_system_permission) \
             VALUES ('bookings:update', 'bookings', 'update', 'Update bookings', true) \
             ON CONFLICT (name) DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();

        // DO UPDATE (not DO NOTHING) so RETURNING still yields the id when the
        // role survived a previous run.
        let role_id: i64 = sqlx::query_scalar(
            "INSERT INTO roles (name, display_name, is_system_role) \
             VALUES ($1, 'Reactivation Test Role', false) \
             ON CONFLICT (name) DO UPDATE SET display_name = EXCLUDED.display_name \
             RETURNING id",
        )
        .bind(role_name)
        .fetch_one(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id) \
             SELECT $1, id FROM permissions WHERE name = 'bookings:update' \
             ON CONFLICT DO NOTHING",
        )
        .bind(role_id)
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2) \
             ON CONFLICT DO NOTHING",
        )
        .bind(actor_id)
        .bind(role_id)
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO guests (id, nick_name) OVERRIDING SYSTEM VALUE VALUES ($1, 'Reactivation Guest') \
             ON CONFLICT (id) DO UPDATE SET nick_name = EXCLUDED.nick_name",
        )
        .bind(guest_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price) OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 100.00) \
             ON CONFLICT (id) DO UPDATE SET code = EXCLUDED.code, name = EXCLUDED.name, base_price = EXCLUDED.base_price",
        )
        .bind(room_type_id)
        .bind(format!("RCT{room_type_id}"))
        .bind(format!("Reactivation Room Type {room_type_id}"))
        .execute(pool)
        .await
        .unwrap();
        // Room reset to 'available' must run before the booking upsert below:
        // re-voiding the booking only leaves the room untouched when the room
        // is not still 'reserved' from a previous run.
        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status) OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'available') \
             ON CONFLICT (id) DO UPDATE SET room_number = EXCLUDED.room_number, room_type_id = EXCLUDED.room_type_id, status = EXCLUDED.status",
        )
        .bind(room_id)
        .bind(format!("RCT-{room_id}"))
        .bind(room_type_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO bookings (
                id, booking_number, guest_id, room_id, check_in_date, check_out_date,
                room_rate, subtotal, total_amount, status, payment_status
             )
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, CURRENT_DATE + 30, CURRENT_DATE + 32, 100.00, 200.00, 200.00, 'voided', 'void')
             ON CONFLICT (id) DO UPDATE SET
                 booking_number = EXCLUDED.booking_number,
                 guest_id = EXCLUDED.guest_id,
                 room_id = EXCLUDED.room_id,
                 check_in_date = EXCLUDED.check_in_date,
                 check_out_date = EXCLUDED.check_out_date,
                 room_rate = EXCLUDED.room_rate,
                 subtotal = EXCLUDED.subtotal,
                 total_amount = EXCLUDED.total_amount,
                 status = EXCLUDED.status,
                 payment_status = EXCLUDED.payment_status",
        )
        .bind(booking_id)
        .bind(format!("BK-RCT-{booking_id}"))
        .bind(guest_id)
        .bind(room_id)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn postgres_booking_edit_allows_adjacent_hourly_stay_and_rejects_overlap() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_011;
        let role_name = "booking_edit_test_role_940011";
        let room_type_id = 940_111;
        let room_id = 940_211;
        let guest_id = 940_311;
        let booking_id = 940_411;

        cleanup_pg_fixture(
            &pool,
            actor_id,
            role_name,
            room_type_id,
            room_id,
            guest_id,
            booking_id,
        )
        .await;
        seed_pg_reactivation_fixture(
            &pool,
            actor_id,
            role_name,
            room_type_id,
            room_id,
            guest_id,
            booking_id,
        )
        .await;
        sqlx::query(
            "UPDATE bookings SET status = 'confirmed', payment_status = 'unpaid', \
             check_in_date = '2031-01-10', check_out_date = '2031-01-11' WHERE id = $1",
        )
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();
        let hourly_id: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
                 room_rate, subtotal, total_amount, status, payment_status) \
             VALUES ($1, $2, $3, '2031-01-12', '2031-01-12', 100.00, 100.00, 100.00, 'confirmed', 'unpaid') \
             RETURNING id",
        )
        .bind(format!("BK-EDIT-HOURLY-{booking_id}"))
        .bind(guest_id)
        .bind(room_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        let adjacent = bookings::update_booking_handler(
            State(pool.clone()),
            Extension(actor_id),
            Path(booking_id),
            Json(BookingUpdateInput {
                check_out_date: Some("2031-01-12".to_string()),
                ..Default::default()
            }),
        )
        .await;

        // Put both rows back on adjacent ranges, then create a genuine overlap
        // for the same edit request so the conflict guard remains effective.
        sqlx::query(
            "UPDATE bookings SET check_out_date = '2031-01-11', subtotal = 100.00, total_amount = 100.00 WHERE id = $1",
        )
            .bind(booking_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE bookings SET check_in_date = '2031-01-11', check_out_date = '2031-01-11' WHERE id = $1",
        )
        .bind(hourly_id)
        .execute(&pool)
        .await
        .unwrap();
        let overlap = bookings::update_booking_handler(
            State(pool.clone()),
            Extension(actor_id),
            Path(booking_id),
            Json(BookingUpdateInput {
                check_out_date: Some("2031-01-12".to_string()),
                ..Default::default()
            }),
        )
        .await;
        let saved_checkout: NaiveDate =
            sqlx::query_scalar("SELECT check_out_date FROM bookings WHERE id = $1")
                .bind(booking_id)
                .fetch_one(&pool)
                .await
                .unwrap();

        sqlx::query("DELETE FROM bookings WHERE id = $1")
            .bind(hourly_id)
            .execute(&pool)
            .await
            .ok();
        cleanup_pg_fixture(
            &pool,
            actor_id,
            role_name,
            room_type_id,
            room_id,
            guest_id,
            booking_id,
        )
        .await;

        assert!(
            adjacent.is_ok(),
            "date edit adjacent to the hourly booking should succeed: {adjacent:?}"
        );
        assert!(
            matches!(overlap, Err(ApiError::BadRequest(ref message)) if message.contains("already booked")),
            "date edit overlapping the hourly booking should be a controlled conflict: {overlap:?}"
        );
        assert_eq!(
            saved_checkout,
            NaiveDate::from_ymd_opt(2031, 1, 11).unwrap()
        );
    }

    #[tokio::test]
    async fn postgres_booking_edit_locked_recheck_catches_new_hourly_overlap() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_012;
        let role_name = "booking_edit_test_role_940012";
        let room_type_id = 940_112;
        let room_id = 940_212;
        let guest_id = 940_312;
        let booking_id = 940_412;

        cleanup_pg_fixture(
            &pool,
            actor_id,
            role_name,
            room_type_id,
            room_id,
            guest_id,
            booking_id,
        )
        .await;
        seed_pg_reactivation_fixture(
            &pool,
            actor_id,
            role_name,
            room_type_id,
            room_id,
            guest_id,
            booking_id,
        )
        .await;
        sqlx::query(
            "UPDATE bookings SET status = 'confirmed', payment_status = 'unpaid', \
             check_in_date = '2031-01-10', check_out_date = '2031-01-12' WHERE id = $1",
        )
        .bind(booking_id)
        .execute(&pool)
        .await
        .unwrap();

        // Hold the target row after the handler's optimistic preflight. The
        // test waits until its transaction reaches the locked recheck, then
        // inserts an adjacent hourly stay that overlaps only the requested
        // extension. The recheck must report a controlled conflict.
        let mut blocker = pool.begin().await.unwrap();
        let _: i64 = sqlx::query_scalar("SELECT id FROM bookings WHERE id = $1 FOR UPDATE")
            .bind(booking_id)
            .fetch_one(&mut *blocker)
            .await
            .unwrap();
        let handler_pool = pool.clone();
        let handler = tokio::spawn(async move {
            bookings::update_booking_handler(
                State(handler_pool),
                Extension(actor_id),
                Path(booking_id),
                Json(BookingUpdateInput {
                    check_out_date: Some("2031-01-13".to_string()),
                    ..Default::default()
                }),
            )
            .await
        });
        let mut waiting = false;
        for _ in 0..500 {
            waiting = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                 WHERE wait_event_type = 'Lock' AND query ILIKE '%SELECT status, booking_group_id FROM bookings%')",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if !waiting {
            blocker.rollback().await.unwrap();
            let _ = tokio::time::timeout(Duration::from_secs(10), handler).await;
            cleanup_pg_fixture(
                &pool,
                actor_id,
                role_name,
                room_type_id,
                room_id,
                guest_id,
                booking_id,
            )
            .await;
            panic!("edit handler did not reach its locked recheck");
        }

        let hourly_id: i64 = sqlx::query_scalar(
            "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
                 room_rate, subtotal, total_amount, status, payment_status) \
             VALUES ($1, $2, $3, '2031-01-12', '2031-01-12', 100.00, 100.00, 100.00, 'confirmed', 'unpaid') \
             RETURNING id",
        )
        .bind(format!("BK-EDIT-LOCKED-HOURLY-{booking_id}"))
        .bind(guest_id)
        .bind(room_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        blocker.commit().await.unwrap();

        let result = tokio::time::timeout(Duration::from_secs(10), handler)
            .await
            .expect("edit handler timed out")
            .expect("edit handler task panicked");
        let saved_checkout: NaiveDate =
            sqlx::query_scalar("SELECT check_out_date FROM bookings WHERE id = $1")
                .bind(booking_id)
                .fetch_one(&pool)
                .await
                .unwrap();

        sqlx::query("DELETE FROM bookings WHERE id = $1")
            .bind(hourly_id)
            .execute(&pool)
            .await
            .ok();
        cleanup_pg_fixture(
            &pool,
            actor_id,
            role_name,
            room_type_id,
            room_id,
            guest_id,
            booking_id,
        )
        .await;

        assert!(
            matches!(result, Err(ApiError::BadRequest(ref message)) if message.contains("already booked")),
            "locked edit recheck should return a controlled overlap conflict: {result:?}"
        );
        assert_eq!(
            saved_checkout,
            NaiveDate::from_ymd_opt(2031, 1, 12).unwrap()
        );
    }

    #[tokio::test]
    async fn postgres_concurrent_reactivation_allows_only_one_success() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 940_001;
        let role_name = "reactivation_test_role_940001";
        let room_type_id = 940_101;
        let room_id = 940_201;
        let guest_id = 940_301;
        let booking_id = 940_401;

        cleanup_pg_fixture(
            &pool,
            actor_id,
            role_name,
            room_type_id,
            room_id,
            guest_id,
            booking_id,
        )
        .await;
        seed_pg_reactivation_fixture(
            &pool,
            actor_id,
            role_name,
            room_type_id,
            room_id,
            guest_id,
            booking_id,
        )
        .await;

        let first = bookings::reactivate_booking_handler(
            State(pool.clone()),
            Extension(actor_id),
            Path(booking_id),
        );
        let second = bookings::reactivate_booking_handler(
            State(pool.clone()),
            Extension(actor_id),
            Path(booking_id),
        );
        let (first_result, second_result) = tokio::join!(first, second);

        let successes = [first_result.as_ref(), second_result.as_ref()]
            .iter()
            .filter(|result| result.is_ok())
            .count();
        assert_eq!(
            successes, 1,
            "exactly one concurrent reactivation should succeed"
        );

        let failures = [first_result, second_result]
            .into_iter()
            .filter_map(Result::err)
            .collect::<Vec<_>>();
        assert_eq!(failures.len(), 1);
        assert!(
            matches!(failures[0], ApiError::BadRequest(_)),
            "repeated reactivation should return a controlled bad request: {:?}",
            failures[0]
        );

        let booking = sqlx::query("SELECT status FROM bookings WHERE id = $1")
            .bind(booking_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(booking.get::<String, _>("status"), "confirmed");

        let room_status: String = sqlx::query_scalar("SELECT status FROM rooms WHERE id = $1")
            .bind(room_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        // The stay starts in 30 days: reactivating it must not hold the room
        // before its arrival day.
        assert_eq!(room_status, "available");

        let history_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM booking_history WHERE booking_id = $1")
                .bind(booking_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        let modification_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM booking_modifications WHERE booking_id = $1")
                .bind(booking_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs WHERE resource_type = 'booking' AND resource_id = $1 AND action = 'booking_reactivated'",
        )
        .bind(booking_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(history_count, 1);
        assert_eq!(modification_count, 1);
        assert_eq!(audit_count, 1);

        cleanup_pg_fixture(
            &pool,
            actor_id,
            role_name,
            room_type_id,
            room_id,
            guest_id,
            booking_id,
        )
        .await;
    }
}

mod postgres_creation_tests {
    use axum::Json;
    use axum::extract::{Extension, State};
    use hotel_app_be::core::error::ApiError;
    use hotel_app_be::models::BookingInput;
    use hotel_app_be::modules::bookings::create_booking_handler;
    use sqlx::PgPool;
    use sqlx::postgres::PgPoolOptions;

    async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => return None,
        };
        if database_url.is_empty() {
            return None;
        }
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

    async fn cleanup(pool: &PgPool, room_id: i64, guest_id: i64, actor_id: i64) {
        sqlx::query("DELETE FROM booking_modifications WHERE booking_id IN (SELECT id FROM bookings WHERE room_id = $1)").bind(room_id).execute(pool).await.unwrap();
        sqlx::query("DELETE FROM booking_history WHERE booking_id IN (SELECT id FROM bookings WHERE room_id = $1)").bind(room_id).execute(pool).await.unwrap();
        sqlx::query(
            "DELETE FROM payments WHERE booking_id IN (SELECT id FROM bookings WHERE room_id = $1)",
        )
        .bind(room_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM audit_logs WHERE resource_type = 'booking' AND resource_id IN (SELECT id FROM bookings WHERE room_id = $1)").bind(room_id).execute(pool).await.unwrap();
        sqlx::query("DELETE FROM bookings WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM guests WHERE id = $1")
            .bind(guest_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_status_change_log WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM rooms WHERE id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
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

    async fn seed_data(pool: &PgPool, room_id: i64, guest_id: i64, actor_id: i64) {
        sqlx::query("INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, 'staff', true, true) ON CONFLICT DO NOTHING")
            .bind(actor_id).bind(format!("pg_creation_actor_{actor_id}")).bind(format!("pg-create-{actor_id}@hotel.local")).bind(format!("Actor {actor_id}")).execute(pool).await.unwrap();

        sqlx::query("INSERT INTO guests (id, first_name, last_name, nick_name) OVERRIDING SYSTEM VALUE VALUES ($1, 'Create', 'Guest', 'Create Guest') ON CONFLICT DO NOTHING")
            .bind(guest_id).execute(pool).await.unwrap();

        sqlx::query("INSERT INTO room_types (id, name, code, base_price) OVERRIDING SYSTEM VALUE VALUES (1, 'Base', 'BASE', 100.0) ON CONFLICT DO NOTHING")
            .execute(pool).await.unwrap();

        sqlx::query("INSERT INTO rooms (id, room_number, room_type_id, status, is_active) OVERRIDING SYSTEM VALUE VALUES ($1, $2, 1, 'available', true) ON CONFLICT DO NOTHING")
            .bind(room_id).bind(format!("R{room_id}")).execute(pool).await.unwrap();
    }

    #[tokio::test]
    async fn postgres_concurrent_creation_allows_only_one_success() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 960_001;
        let guest_id = 960_201;
        let room_id = 960_301;

        cleanup(&pool, room_id, guest_id, actor_id).await;
        seed_data(&pool, room_id, guest_id, actor_id).await;

        let input = BookingInput {
            rate_plan_id: None,
            commission_type_override: None,
            commission_value_override: None,
            commission_scope_override: None,
            guest_id,
            room_id,
            check_in_date: "2027-03-01".to_string(),
            check_out_date: "2027-03-05".to_string(),
            post_type: None,
            rate_code: None,
            booking_remarks: None,
            is_tourist: None,
            tourism_tax_amount: None,
            extra_bed_count: None,
            extra_bed_charge: None,
            late_checkout_penalty: None,
            payment_method: None,
            payment_status: None,
            amount_paid: None,
            source: None,
            booking_channel_id: None,
            ota_reference: None,
            booking_number: None,
            deposit_paid: None,
            deposit_amount: None,
            deposit_payment_method: None,
            room_rate_override: None,
            special_requests: None,
            daily_rates: None,
            cleaning_preference: None,
            company_id: None,
            company_name: None,
        };

        let pool_a = pool.clone();
        let pool_b = pool.clone();
        let input_a = Json(
            serde_json::from_str::<BookingInput>(&serde_json::to_string(&input).unwrap()).unwrap(),
        );
        let input_b = Json(
            serde_json::from_str::<BookingInput>(&serde_json::to_string(&input).unwrap()).unwrap(),
        );

        let (first, second) = tokio::join!(
            create_booking_handler(State(pool_a), Extension(actor_id), input_a),
            create_booking_handler(State(pool_b), Extension(actor_id), input_b)
        );

        let success_count = usize::from(first.is_ok()) + usize::from(second.is_ok());
        assert_eq!(
            success_count, 1,
            "exactly one concurrent creation should succeed: first={first:?}, second={second:?}"
        );

        cleanup(&pool, room_id, guest_id, actor_id).await;
    }

    #[tokio::test]
    async fn postgres_creation_is_idempotent_with_booking_number() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 960_002;
        let guest_id = 960_202;
        let room_id = 960_302;

        cleanup(&pool, room_id, guest_id, actor_id).await;
        seed_data(&pool, room_id, guest_id, actor_id).await;

        let booking_number = "BK-IDEMPOTENT-TEST-960".to_string();
        sqlx::query("DELETE FROM bookings WHERE booking_number = $1")
            .bind(&booking_number)
            .execute(&pool)
            .await
            .unwrap();

        let input = BookingInput {
            rate_plan_id: None,
            commission_type_override: None,
            commission_value_override: None,
            commission_scope_override: None,
            guest_id,
            room_id,
            check_in_date: "2027-04-01".to_string(),
            check_out_date: "2027-04-05".to_string(),
            post_type: None,
            rate_code: None,
            booking_remarks: None,
            is_tourist: None,
            tourism_tax_amount: None,
            extra_bed_count: None,
            extra_bed_charge: None,
            late_checkout_penalty: None,
            payment_method: None,
            payment_status: None,
            amount_paid: None,
            source: None,
            booking_channel_id: None,
            ota_reference: None,
            booking_number: Some(booking_number.clone()),
            deposit_paid: None,
            deposit_amount: None,
            deposit_payment_method: None,
            room_rate_override: None,
            special_requests: None,
            daily_rates: None,
            cleaning_preference: None,
            company_id: None,
            company_name: None,
        };

        let input_a = Json(
            serde_json::from_str::<BookingInput>(&serde_json::to_string(&input).unwrap()).unwrap(),
        );
        let input_b = Json(
            serde_json::from_str::<BookingInput>(&serde_json::to_string(&input).unwrap()).unwrap(),
        );

        let first = create_booking_handler(State(pool.clone()), Extension(actor_id), input_a).await;
        assert!(first.is_ok(), "first creation should succeed");

        let second =
            create_booking_handler(State(pool.clone()), Extension(actor_id), input_b).await;
        assert!(
            matches!(
                second,
                Err(ApiError::Database(_)) | Err(ApiError::BadRequest(_))
            ),
            "second creation with same booking number should be rejected (unique booking number or room overlap): {:?}",
            second
        );

        cleanup(&pool, room_id, guest_id, actor_id).await;
    }

    /// The desk picks the deposit's tender at booking time — `deposit_payment_method`
    /// lands on the deposit row, not the booking-level bill `payment_method`.
    /// A blank/absent deposit method falls back to the bill's method.
    #[tokio::test]
    async fn postgres_creation_records_deposit_tender_separately() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 960_003;
        let guest_id = 960_203;
        let room_id = 960_303;

        cleanup(&pool, room_id, guest_id, actor_id).await;
        seed_data(&pool, room_id, guest_id, actor_id).await;

        let make_input = |check_in: &str,
                          check_out: &str,
                          booking_number: &str,
                          deposit_method: Option<&str>| BookingInput {
            rate_plan_id: None,
            commission_type_override: None,
            commission_value_override: None,
            commission_scope_override: None,
            guest_id,
            room_id,
            check_in_date: check_in.to_string(),
            check_out_date: check_out.to_string(),
            post_type: None,
            rate_code: None,
            booking_remarks: None,
            is_tourist: None,
            tourism_tax_amount: None,
            extra_bed_count: None,
            extra_bed_charge: None,
            late_checkout_penalty: None,
            payment_method: Some("Debit Card".to_string()),
            payment_status: None,
            amount_paid: Some(50.0),
            source: None,
            booking_channel_id: None,
            ota_reference: None,
            booking_number: Some(booking_number.to_string()),
            deposit_paid: None,
            deposit_amount: None,
            deposit_payment_method: deposit_method.map(str::to_string),
            room_rate_override: None,
            special_requests: None,
            daily_rates: None,
            cleaning_preference: None,
            company_id: None,
            company_name: None,
        };

        let _ = create_booking_handler(
            State(pool.clone()),
            Extension(actor_id),
            Json(make_input(
                "2027-05-01",
                "2027-05-03",
                "BK-DPM-A-BLANK-960",
                Some("   "),
            )),
        )
        .await
        .expect("blank deposit-method booking should be created");
        let _ = create_booking_handler(
            State(pool.clone()),
            Extension(actor_id),
            Json(make_input(
                "2027-06-01",
                "2027-06-03",
                "BK-DPM-B-EXPLICIT-960",
                Some("E-Wallet"),
            )),
        )
        .await
        .expect("explicit deposit-method booking should be created");

        let methods: Vec<String> = sqlx::query_scalar(
            "SELECT p.payment_method FROM payments p \
             JOIN bookings b ON b.id = p.booking_id \
             WHERE b.room_id = $1 AND p.payment_type = 'deposit' \
             ORDER BY b.booking_number",
        )
        .bind(room_id)
        .fetch_all(&pool)
        .await
        .unwrap();

        assert_eq!(
            methods,
            vec!["Debit Card".to_string(), "E-Wallet".to_string()],
            "deposit rows carry the desk-chosen tender, falling back to the bill method when blank"
        );

        cleanup(&pool, room_id, guest_id, actor_id).await;
    }

    /// A channel-attributed booking freezes its economics at write time:
    /// commission amount, net revenue, and the pricing snapshot persist on the
    /// row so later rule edits cannot rewrite history.
    #[tokio::test]
    async fn postgres_creation_snapshots_channel_economics() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 960_004;
        let guest_id = 960_204;
        let room_id = 960_304;

        cleanup(&pool, room_id, guest_id, actor_id).await;
        seed_data(&pool, room_id, guest_id, actor_id).await;

        // The seeded catalog owns room_type id=1 (Standard Room @150); this
        // test needs a deterministic 100/night source rate, so give the room
        // its own type instead of inheriting whatever id=1 happens to be.
        sqlx::query("INSERT INTO room_types (id, name, code, base_price) OVERRIDING SYSTEM VALUE VALUES ($1, 'Channel Snapshot', 'CHSNAP', 100.0) ON CONFLICT DO NOTHING")
            .bind(room_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE rooms SET room_type_id = $1 WHERE id = $1")
            .bind(room_id)
            .execute(&pool)
            .await
            .unwrap();

        let channel_id: i64 = sqlx::query_scalar(
            "INSERT INTO booking_channels (name, channel_type, default_commission_type, default_commission_value, default_commission_scope, is_active) \
             VALUES ('Snapshot Test OTA', 'ota', 'percentage', 15.00, 'per_booking', true) RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        let input = BookingInput {
            rate_plan_id: None,
            commission_type_override: None,
            commission_value_override: None,
            commission_scope_override: None,
            guest_id,
            room_id,
            check_in_date: "2027-07-01".to_string(),
            check_out_date: "2027-07-05".to_string(),
            post_type: None,
            rate_code: None,
            booking_remarks: None,
            is_tourist: None,
            tourism_tax_amount: None,
            extra_bed_count: None,
            extra_bed_charge: None,
            late_checkout_penalty: None,
            payment_method: None,
            payment_status: None,
            amount_paid: None,
            source: Some("online".to_string()),
            booking_channel_id: Some(channel_id),
            ota_reference: None,
            booking_number: None,
            deposit_paid: None,
            deposit_amount: None,
            deposit_payment_method: None,
            room_rate_override: None,
            special_requests: None,
            daily_rates: None,
            cleaning_preference: None,
            company_id: None,
            company_name: None,
        };

        let booking = create_booking_handler(State(pool.clone()), Extension(actor_id), Json(input))
            .await
            .expect("channel-attributed booking should be created")
            .0;

        // Room revenue is 4 nights × base 100 = 400; 15% per-booking
        // commission snapshots to 60 and net revenue to 340.
        assert_eq!(booking.booking_channel_id, Some(channel_id));
        assert_eq!(
            booking.commission_amount.map(|v| v.round_dp(2)),
            Some(rust_decimal::Decimal::new(6000, 2)),
            "commission snapshot should be 15% of room revenue"
        );
        assert_eq!(
            booking.net_revenue.map(|v| v.round_dp(2)),
            Some(rust_decimal::Decimal::new(34000, 2)),
            "net revenue snapshot should be room revenue minus commission"
        );
        assert!(
            booking.channel_pricing_snapshot.is_some(),
            "channel pricing snapshot should be written at booking time"
        );

        // Editing the channel default afterwards must not move the stored row.
        sqlx::query("UPDATE booking_channels SET default_commission_value = 90.00 WHERE id = $1")
            .bind(channel_id)
            .execute(&pool)
            .await
            .unwrap();
        let stored: (Option<rust_decimal::Decimal>, Option<rust_decimal::Decimal>) =
            sqlx::query_as(
                "SELECT commission_amount, net_revenue FROM bookings WHERE room_id = $1",
            )
            .bind(room_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            stored.0.map(|v| v.round_dp(2)),
            Some(rust_decimal::Decimal::new(6000, 2)),
            "stored commission must survive later channel edits"
        );
        assert_eq!(
            stored.1.map(|v| v.round_dp(2)),
            Some(rust_decimal::Decimal::new(34000, 2))
        );

        cleanup(&pool, room_id, guest_id, actor_id).await;
        sqlx::query("DELETE FROM booking_channels WHERE id = $1")
            .bind(channel_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_types WHERE id = $1")
            .bind(room_id)
            .execute(&pool)
            .await
            .unwrap();
    }

    /// Bookings and their payments follow the hotel's configured currency
    /// (`system_settings.currency`), never a hard-coded USD column default
    /// (patch 0030). Uses a non-default code so a stale 'USD'/'MYR' literal
    /// cannot pass by accident; the original setting is restored afterwards.
    #[tokio::test]
    async fn postgres_creation_uses_configured_hotel_currency() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let actor_id = 960_005;
        let guest_id = 960_205;
        let room_id = 960_305;

        cleanup(&pool, room_id, guest_id, actor_id).await;
        sqlx::query("INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'Currency Actor', 'staff', true, true) ON CONFLICT DO NOTHING")
            .bind(actor_id).bind(format!("pg_currency_actor_{actor_id}")).bind(format!("pg-currency-{actor_id}@example.com")).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO guests (id, first_name, last_name, nick_name) OVERRIDING SYSTEM VALUE VALUES ($1, 'Currency', 'Guest', 'Currency Guest') ON CONFLICT DO NOTHING")
            .bind(guest_id).execute(&pool).await.unwrap();
        // Own room type (identity id), so the shared CI database's room_types
        // sequence is not left colliding with a fixed id.
        let room_type_id: i64 = sqlx::query_scalar(
            "INSERT INTO room_types (name, code, base_price) VALUES ('Currency Type', 'CUR960', 100.0) RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO rooms (id, room_number, room_type_id, status, is_active) OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'available', true)")
            .bind(room_id).bind(format!("R{room_id}")).bind(room_type_id).execute(&pool).await.unwrap();

        let original: Option<String> =
            sqlx::query_scalar("SELECT value FROM system_settings WHERE key = 'currency'")
                .fetch_optional(&pool)
                .await
                .unwrap();
        sqlx::query(
            "INSERT INTO system_settings (key, value) VALUES ('currency', ' sgd ') \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .execute(&pool)
        .await
        .unwrap();
        hotel_app_be::core::settings_cache::clear_key("currency");

        let configured = hotel_app_be::modules::settings::service::hotel_currency(&pool).await;
        let db_configured: String = sqlx::query_scalar("SELECT public.hotel_currency()::text")
            .fetch_one(&pool)
            .await
            .unwrap();

        let input = BookingInput {
            rate_plan_id: None,
            commission_type_override: None,
            commission_value_override: None,
            commission_scope_override: None,
            guest_id,
            room_id,
            check_in_date: "2027-07-01".to_string(),
            check_out_date: "2027-07-03".to_string(),
            post_type: None,
            rate_code: None,
            booking_remarks: None,
            is_tourist: None,
            tourism_tax_amount: None,
            extra_bed_count: None,
            extra_bed_charge: None,
            late_checkout_penalty: None,
            payment_method: Some("Cash".to_string()),
            payment_status: None,
            amount_paid: Some(50.0),
            source: Some("walk_in".to_string()),
            booking_channel_id: None,
            ota_reference: None,
            booking_number: Some("BK-CURRENCY-960".to_string()),
            deposit_paid: None,
            deposit_amount: None,
            deposit_payment_method: None,
            room_rate_override: None,
            special_requests: None,
            daily_rates: None,
            cleaning_preference: None,
            company_id: None,
            company_name: None,
        };
        let created = create_booking_handler(State(pool.clone()), Extension(actor_id), Json(input))
            .await
            .map(|Json(b)| b);

        // A payment written without a currency (desk top-up path) takes its
        // booking's currency, even after the hotel setting changes.
        let mut later_payment: Option<String> = None;
        if let Ok(booking) = &created {
            sqlx::query("UPDATE system_settings SET value = 'MYR' WHERE key = 'currency'")
                .execute(&pool)
                .await
                .unwrap();
            hotel_app_be::core::settings_cache::clear_key("currency");
            later_payment = sqlx::query_scalar(
                "INSERT INTO payments (uuid, booking_id, amount, payment_method, payment_type, status) \
                 VALUES (gen_random_uuid(), $1, 10, 'Cash', 'booking', 'completed') \
                 RETURNING currency",
            )
            .bind(booking.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        }

        let booking_currency: Option<String> = sqlx::query_scalar(
            "SELECT currency FROM bookings WHERE booking_number = 'BK-CURRENCY-960'",
        )
        .fetch_optional(&pool)
        .await
        .unwrap()
        .flatten();
        let payment_currencies: Vec<Option<String>> = sqlx::query_scalar(
            "SELECT p.currency FROM payments p JOIN bookings b ON b.id = p.booking_id \
             WHERE b.room_id = $1 ORDER BY p.id",
        )
        .bind(room_id)
        .fetch_all(&pool)
        .await
        .unwrap();
        let usd_defaults: Vec<String> = sqlx::query_scalar(
            "SELECT table_name::text FROM information_schema.columns \
             WHERE table_schema = 'public' AND column_name = 'currency' \
               AND column_default ILIKE '%USD%'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();

        match original {
            Some(value) => {
                sqlx::query("UPDATE system_settings SET value = $1 WHERE key = 'currency'")
                    .bind(value)
                    .execute(&pool)
                    .await
                    .unwrap()
            }
            None => sqlx::query("DELETE FROM system_settings WHERE key = 'currency'")
                .execute(&pool)
                .await
                .unwrap(),
        };
        hotel_app_be::core::settings_cache::clear_key("currency");
        cleanup(&pool, room_id, guest_id, actor_id).await;
        sqlx::query("DELETE FROM room_types WHERE id = $1")
            .bind(room_type_id)
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(configured, "SGD");
        assert_eq!(db_configured, "SGD");
        created.expect("staff booking should be created");
        assert_eq!(booking_currency.as_deref(), Some("SGD"));
        assert!(payment_currencies.len() >= 2, "{payment_currencies:?}");
        assert!(
            payment_currencies
                .iter()
                .all(|c| c.as_deref() == Some("SGD")),
            "payments follow their booking's currency: {payment_currencies:?}"
        );
        assert_eq!(later_payment.as_deref(), Some("SGD"));
        assert!(
            usd_defaults.is_empty(),
            "USD column defaults remain: {usd_defaults:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Guest-portal concurrent booking race — proves two guests cannot double-book
// the same room for overlapping dates through the online-booking creation
// path (docs/ongoing-dev.md P2 gap).
// ---------------------------------------------------------------------------

mod postgres_guest_portal_race_tests {
    use chrono::{Duration, NaiveDate};
    use hotel_app_be::core::error::ApiError;
    use hotel_app_be::modules::consent::models::{ConsentAcceptance, ConsentDocument};
    use hotel_app_be::modules::guest_booking::availability::AvailabilityHub;
    use hotel_app_be::modules::guest_booking::models::{
        BookingQuoteRequest, CreateGuestBookingRequest,
    };
    use hotel_app_be::modules::guest_booking::service;
    use sqlx::PgPool;
    use sqlx::postgres::PgPoolOptions;

    async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => return None,
        };
        if database_url.is_empty() {
            return None;
        }
        // Shares the process-wide serialization lock with the other
        // `postgres_*` mods in this file: our AuditLog::log_event_tx insert
        // into `audit_logs` would otherwise deadlock against those mods'
        // install/drop of `audit_logs` failure triggers if the two ran
        // concurrently within this test binary.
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

    async fn cleanup(pool: &PgPool, room_type_id: i64, room_id: i64, guest_ids: &[i64]) {
        sqlx::query("DELETE FROM email_deliveries WHERE guest_id = ANY($1)")
            .bind(guest_ids)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "DELETE FROM booking_modifications WHERE booking_id IN (SELECT id FROM bookings WHERE room_id = $1)",
        )
        .bind(room_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "DELETE FROM booking_history WHERE booking_id IN (SELECT id FROM bookings WHERE room_id = $1)",
        )
        .bind(room_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "DELETE FROM payments WHERE booking_id IN (SELECT id FROM bookings WHERE room_id = $1)",
        )
        .bind(room_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "DELETE FROM audit_logs WHERE resource_type = 'booking' AND resource_id IN (SELECT id FROM bookings WHERE room_id = $1)",
        )
        .bind(room_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM bookings WHERE room_id = $1")
            .bind(room_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM guests WHERE id = ANY($1)")
            .bind(guest_ids)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM room_status_change_log WHERE room_id = $1")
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
    }

    async fn seed(pool: &PgPool, room_type_id: i64, room_id: i64, guest_ids: &[i64]) {
        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 200.00, 2) \
             ON CONFLICT (id) DO UPDATE SET code = EXCLUDED.code, name = EXCLUDED.name, \
                 base_price = EXCLUDED.base_price, max_occupancy = EXCLUDED.max_occupancy, is_active = true",
        )
        .bind(room_type_id)
        .bind(format!("GPRT{room_type_id}"))
        .bind(format!("Guest Portal Race Room Type {room_type_id}"))
        .execute(pool)
        .await
        .unwrap();
        // Exactly one physical room of this type — the two concurrent portal
        // bookings below are contesting the SAME single room.
        sqlx::query(
            "INSERT INTO rooms (id, room_number, room_type_id, status, is_active) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, 'available', true) \
             ON CONFLICT (id) DO UPDATE SET room_number = EXCLUDED.room_number, \
                 room_type_id = EXCLUDED.room_type_id, status = 'available', is_active = true",
        )
        .bind(room_id)
        .bind(format!("GPR{room_id}"))
        .bind(room_type_id)
        .execute(pool)
        .await
        .unwrap();
        for guest_id in guest_ids {
            sqlx::query(
                "INSERT INTO guests (id, first_name, last_name, nick_name, email, phone) \
                 OVERRIDING SYSTEM VALUE VALUES ($1, 'Portal', 'Guest', $2, $3, $4) \
                 ON CONFLICT (id) DO UPDATE SET nick_name = EXCLUDED.nick_name, \
                     email = EXCLUDED.email, phone = EXCLUDED.phone",
            )
            .bind(guest_id)
            .bind(format!("Portal Guest {guest_id}"))
            .bind(format!("portal-race-{guest_id}@hotel.test"))
            .bind(format!("+1555010{guest_id}"))
            .execute(pool)
            .await
            .unwrap();
        }
    }

    #[tokio::test]
    async fn postgres_concurrent_portal_booking_allows_only_one_success() {
        let Some((pool, _serial_guard)) = setup_pg_pool().await else {
            return;
        };
        let room_type_id = 975_401;
        let room_id = 975_301;
        let guest_a = 975_201;
        let guest_b = 975_202;
        let guest_ids = [guest_a, guest_b];

        cleanup(&pool, room_type_id, room_id, &guest_ids).await;
        seed(&pool, room_type_id, room_id, &guest_ids).await;

        let today: NaiveDate = sqlx::query_scalar("SELECT CURRENT_DATE")
            .fetch_one(&pool)
            .await
            .unwrap();
        let check_in = today + Duration::days(10);
        let check_out = check_in + Duration::days(2);
        let check_in_date = check_in.format("%Y-%m-%d").to_string();
        let check_out_date = check_out.format("%Y-%m-%d").to_string();

        // Compute the canonical quote once so both concurrent requests carry
        // a matching `expected_total` (the same value each call independently
        // recomputes internally from static room-type pricing).
        let quote = service::quote(
            &pool,
            Some(guest_a),
            BookingQuoteRequest {
                room_type_id,
                check_in_date: check_in_date.clone(),
                check_out_date: check_out_date.clone(),
                adults: Some(1),
                children: Some(0),
                voucher_id: None,
                complimentary_dates: None,
                tourism_type: None,
            },
        )
        .await
        .expect("quote should succeed with one available room");

        let granted = |document: ConsentDocument| ConsentAcceptance {
            document,
            version: document.current_version().to_string(),
            granted: true,
            locale: "en".to_string(),
        };
        let build_request = |client_request_id: &str| CreateGuestBookingRequest {
            client_request_id: client_request_id.to_string(),
            room_type_id,
            check_in_date: check_in_date.clone(),
            check_out_date: check_out_date.clone(),
            adults: Some(1),
            children: Some(0),
            voucher_id: None,
            complimentary_dates: None,
            expected_total: quote.total_amount,
            special_requests: None,
            cleaning_preference: None,
            smoking_preference: None,
            consents: vec![
                granted(ConsentDocument::TermsOfService),
                granted(ConsentDocument::PrivacyNotice),
            ],
        };

        let hub = AvailabilityHub::default();
        let pool_a = pool.clone();
        let pool_b = pool.clone();
        let (first, second) = tokio::join!(
            service::create(&pool_a, &hub, guest_a, build_request("race-a"), None, None),
            service::create(&pool_b, &hub, guest_b, build_request("race-b"), None, None)
        );

        let success_count = usize::from(first.is_ok()) + usize::from(second.is_ok());
        assert_eq!(
            success_count, 1,
            "exactly one concurrent guest-portal booking for the same room should succeed: first={first:?}, second={second:?}"
        );
        let failed = if first.is_ok() { &second } else { &first };
        assert!(
            matches!(failed, Err(ApiError::Conflict(_))),
            "the losing concurrent booking should return a conflict-class error, got: {failed:?}"
        );

        let booking_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM bookings WHERE room_id = $1")
                .bind(room_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            booking_count, 1,
            "exactly one booking row should exist for the contested room"
        );

        cleanup(&pool, room_type_id, room_id, &guest_ids).await;
    }
}
