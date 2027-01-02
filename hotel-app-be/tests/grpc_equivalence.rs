//! REST↔gRPC equivalence tests for the Phase 2 pilot services.
//!
//! The gRPC adapters call the same service functions the REST handlers call,
//! so these tests assert the *adapter layer* preserves behavior: identical
//! rows come back, route-equivalent permission checks deny identically, and
//! resource names / Money / dates / pagination convert correctly. They drive
//! the tonic service traits in-process (`RoomGrpc::list_rooms(...)`), which
//! exercises every line of adapter code short of the HTTP/2 framing itself.
//!
//! Auth parity is tested at the same depth REST enforces it:
//! `enforce_active_session` requires a session-bound JWT (`sid` claim) whose
//! refresh session is still live — the tests mint real sessions through
//! `AuthService::store_refresh_token` + `generate_session_jwt`, and assert
//! sid-less and revoked-session tokens are rejected.
//!
//! Fixture ids live in the 981_xxx block (rooms_housekeeping.rs owns 980_xxx).
//! All tests share the process-global serial lock because the housekeeping
//! board and room-status surfaces read every active room.

#![allow(clippy::unwrap_used)]

use chrono::{Duration, Utc};
use hotel_app_be::{AuthService, Claims};
use jsonwebtoken::{EncodingKey, Header, encode};
use tonic::Request;

/// Mirrors the per-binary secret pattern in tests/rooms_housekeeping.rs.
const TEST_JWT_SECRET: &str = "hotel-app-be-grpc-equivalence-test-secret-32chars-min";

fn pg_serial_lock() -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCK: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

fn ensure_jwt_secret() {
    let _ = AuthService::init_jwt_secret(TEST_JWT_SECRET);
}

/// A JWT with NO `sid` — valid signature, but not session-bound. REST's
/// `enforce_active_session` rejects these on every staff endpoint; the gRPC
/// `authenticate` helper must reject them identically.
fn sid_less_token(user_id: i64) -> String {
    ensure_jwt_secret();
    let claims = Claims {
        sub: user_id.to_string(),
        username: format!("rm981_actor_{user_id}"),
        iss: "hotel-app-be".to_string(),
        aud: "hotel-web".to_string(),
        exp: Some((Utc::now() + Duration::minutes(30)).timestamp() as usize),
        iat: Utc::now().timestamp() as usize,
        roles: vec!["staff".to_string()],
        sid: None,
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(TEST_JWT_SECRET.as_bytes())
            .expect("test JWT secret is non-empty"),
    )
    .expect("encoding a test JWT must succeed")
}

fn request_with_token<T>(msg: T, token: &str) -> Request<T> {
    let mut req = Request::new(msg);
    req.metadata_mut().insert(
        "authorization",
        format!("Bearer {token}")
            .parse()
            .expect("bearer metadata value must be valid"),
    );
    req
}

mod postgres_tests {
    use super::{ensure_jwt_secret, pg_serial_lock, request_with_token, sid_less_token};
    use axum::extract::State;
    use hotel_app_be::AuthService;
    use hotel_app_be::grpc::pb::hotel::bookings::v1 as bkpb;
    use hotel_app_be::grpc::pb::hotel::bookings::v1::booking_service_server::BookingService;
    use hotel_app_be::grpc::pb::hotel::guests::v1 as gpb;
    use hotel_app_be::grpc::pb::hotel::guests::v1::guest_service_server::GuestService;
    use hotel_app_be::grpc::pb::hotel::housekeeping::v1 as hkpb;
    use hotel_app_be::grpc::pb::hotel::housekeeping::v1::housekeeping_service_server::HousekeepingService;
    use hotel_app_be::grpc::pb::hotel::housekeeping::v1::maintenance_service_server::MaintenanceService;
    use hotel_app_be::grpc::pb::hotel::ledgers::v1 as lgpb;
    use hotel_app_be::grpc::pb::hotel::ledgers::v1::ledger_service_server::LedgerService;
    use hotel_app_be::grpc::pb::hotel::payments::v1 as pmpb;
    use hotel_app_be::grpc::pb::hotel::payments::v1::payment_service_server::PaymentService;
    use hotel_app_be::grpc::pb::hotel::rooms::v1 as rmpb;
    use hotel_app_be::grpc::pb::hotel::rooms::v1::room_service_server::RoomService;
    use hotel_app_be::grpc::pb::hotel::rooms::v1::room_type_service_server::RoomTypeService;
    use hotel_app_be::grpc::{
        BookingGrpc, GuestGrpc, HousekeepingGrpc, LedgerGrpc, MaintenanceGrpc, PaymentGrpc,
        RoomGrpc, RoomTypeGrpc, grpc_router,
    };
    use hotel_app_be::models::{
        CreateHousekeepingTaskRequest, CreateMaintenanceTicketRequest, GuestPaginationParams,
        GuestUpdateInput, ListHousekeepingTasksQuery, ListMaintenanceTicketsQuery,
    };
    use hotel_app_be::modules::guests::service as guest_service;
    use hotel_app_be::modules::housekeeping::service as hk_service;
    use hotel_app_be::modules::maintenance::service as mt_service;
    use hotel_app_be::modules::rooms::service as room_service;
    use rust_decimal::prelude::ToPrimitive;
    use sqlx::{PgPool, postgres::PgPoolOptions};
    use tonic::{Code, Request};

    const ACTOR: i64 = 981_001;
    const NO_PERMS_ACTOR: i64 = 981_002;
    const ROOM_TYPE: i64 = 981_010;
    const ROOM_A: i64 = 981_020;
    const ROOM_B: i64 = 981_021;
    const GUEST_A: i64 = 981_030;
    const GUEST_B: i64 = 981_031;

    async fn setup_pg_pool() -> Option<(PgPool, tokio::sync::OwnedMutexGuard<()>)> {
        let database_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!("Skipping gRPC equivalence test because DATABASE_URL is not set");
                return None;
            }
        };
        let guard = pg_serial_lock().lock_owned().await;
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
            .expect("failed to connect to PostgreSQL test database");
        Some((pool, guard))
    }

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
        .bind(format!("rm981_actor_{actor_id}"))
        .bind(format!("rm981-actor-{actor_id}@hotel.local"))
        .bind(format!("RM981 Actor {actor_id}"))
        .execute(pool)
        .await
        .unwrap();
    }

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

    async fn seed_room_type(pool: &PgPool) {
        sqlx::query(
            "INSERT INTO room_types (id, code, name, base_price, max_occupancy) \
             OVERRIDING SYSTEM VALUE VALUES ($1, 'RM981T', 'RM981 Type', 150.00, 2) \
             ON CONFLICT (id) DO UPDATE SET \
                code = EXCLUDED.code, name = EXCLUDED.name, base_price = EXCLUDED.base_price",
        )
        .bind(ROOM_TYPE)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn seed_room(pool: &PgPool, room_id: i64, status: &str) {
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
        .bind(format!("R981-{room_id}"))
        .bind(ROOM_TYPE)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
    }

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
        // last_name carries the id: update_guest recomputes nick_name from
        // first+last and enforces uniqueness, so the two fixtures must not
        // share a name on a fresh database.
        sqlx::query(
            "INSERT INTO guests (id, nick_name, first_name, last_name, email, guest_type, \
             tourism_type, discount_percentage, company_name, vip_status, created_by) \
             OVERRIDING SYSTEM VALUE VALUES ($1, $2, 'Riley', $3, $4, 'member', \
             'foreign', 15, 'RM981 Co', 'vip-gold', $5) \
             ON CONFLICT (id) DO UPDATE SET \
                nick_name = EXCLUDED.nick_name, \
                first_name = EXCLUDED.first_name, \
                last_name = EXCLUDED.last_name, \
                email = EXCLUDED.email, \
                company_name = EXCLUDED.company_name",
        )
        .bind(guest_id)
        .bind(format!("RM981 Guest {guest_id}"))
        .bind(format!("Nine{guest_id}"))
        .bind(format!("rm981-guest-{guest_id}@hotel.local"))
        .bind(ACTOR)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn cleanup_guest(pool: &PgPool, guest_id: i64) {
        sqlx::query("DELETE FROM audit_logs WHERE resource_type = 'guest' AND resource_id = $1")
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

    async fn cleanup_actor(pool: &PgPool, actor_id: i64) {
        sqlx::query(
            "DELETE FROM audit_logs WHERE user_id = $1 AND resource_type IN ('housekeeping', 'maintenance')",
        )
        .bind(actor_id).execute(pool).await.unwrap();
        sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
            .bind(actor_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
            .bind(actor_id)
            .execute(pool)
            .await
            .unwrap();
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

    /// Mints a *session-bound* staff token: persists a refresh session and
    /// returns a JWT whose `sid` points at it — the exact credential shape
    /// `enforce_active_session` requires.
    async fn session_token(pool: &PgPool, user_id: i64) -> String {
        ensure_jwt_secret();
        let session_id = AuthService::store_refresh_token(
            pool,
            user_id,
            &format!(
                "rm981-rt-{user_id}-{}",
                hotel_app_be::core::db::generate_uuid()
            ),
            1,
            None,
            None,
            None,
        )
        .await
        .expect("storing a refresh session must succeed");
        AuthService::generate_session_jwt(
            user_id,
            format!("rm981_actor_{user_id}"),
            vec!["staff".to_string()],
            session_id,
        )
        .expect("session JWT must mint")
    }

    async fn fixtures(pool: &PgPool) -> String {
        seed_actor(pool, ACTOR).await;
        for perm in [
            "rooms:read",
            "rooms:write",
            "rooms:update",
            "rooms:manage",
            "housekeeping:read",
            "housekeeping:create",
            "housekeeping:update",
            "maintenance:read",
            "maintenance:write",
            "guests:read",
            "guests:create",
            "guests:update",
            "guests:delete",
            "bookings:read",
            "bookings:create",
            "bookings:update",
            "payments:read",
            "payments:create",
            "payments:update",
            "payments:delete",
            "payments:refund",
            "payments:manage",
            "payments:approve",
            "ledgers:read",
            "ledgers:create",
            "ledgers:update",
            "ledgers:void",
            "ledgers:manage",
        ] {
            grant_permission(pool, ACTOR, perm).await;
        }
        seed_room_type(pool).await;
        seed_room(pool, ROOM_A, "available").await;
        seed_room(pool, ROOM_B, "occupied").await;
        seed_guest(pool, GUEST_A).await;
        seed_guest(pool, GUEST_B).await;
        session_token(pool, ACTOR).await
    }

    async fn teardown(pool: &PgPool) {
        sqlx::query(
            "DELETE FROM customer_ledger_payments WHERE processed_by IN ($1, $2) \
             OR ledger_id IN (SELECT id FROM customer_ledgers WHERE created_by IN ($1, $2) OR company_name LIKE 'RM981%')",
        )
        .bind(ACTOR)
        .bind(NO_PERMS_ACTOR)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "DELETE FROM customer_ledgers WHERE created_by IN ($1, $2) OR original_transaction_id IS NOT NULL AND company_name LIKE 'RM981%'",
        )
        .bind(ACTOR)
        .bind(NO_PERMS_ACTOR)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM customer_ledgers WHERE company_name LIKE 'RM981%'")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "DELETE FROM payments WHERE booking_id IN (SELECT id FROM bookings WHERE guest_id IN ($1, $2) OR room_id IN ($3, $4))",
        )
        .bind(GUEST_A)
        .bind(GUEST_B)
        .bind(ROOM_A)
        .bind(ROOM_B)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM bookings WHERE guest_id IN ($1, $2) OR room_id IN ($3, $4)")
            .bind(GUEST_A)
            .bind(GUEST_B)
            .bind(ROOM_A)
            .bind(ROOM_B)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM audit_logs WHERE user_id IN ($1, $2)")
            .bind(ACTOR)
            .bind(NO_PERMS_ACTOR)
            .execute(pool)
            .await
            .unwrap();
        cleanup_room(pool, ROOM_A).await;
        cleanup_room(pool, ROOM_B).await;
        sqlx::query("DELETE FROM room_types WHERE id = $1")
            .bind(ROOM_TYPE)
            .execute(pool)
            .await
            .unwrap();
        cleanup_guest(pool, GUEST_A).await;
        cleanup_guest(pool, GUEST_B).await;
        cleanup_actor(pool, ACTOR).await;
        cleanup_actor(pool, NO_PERMS_ACTOR).await;
    }

    /// REST `GET /api/rooms` vs `RoomService/ListRooms`: same rooms, same
    /// order, name/money/status conversions correct.
    #[tokio::test]
    async fn list_rooms_matches_rest() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;

        let rest = room_service::get_rooms_handler(State(pool.clone()))
            .await
            .expect("REST list_rooms")
            .0;
        let grpc = RoomGrpc::new(pool.clone())
            .list_rooms(request_with_token(
                rmpb::ListRoomsRequest {
                    page_size: 0,
                    page_token: String::new(),
                },
                &token,
            ))
            .await
            .expect("gRPC list_rooms")
            .into_inner();

        assert_eq!(grpc.total_size, rest.len() as i64);
        assert_eq!(grpc.rooms.len(), rest.len());
        for (g, r) in grpc.rooms.iter().zip(rest.iter()) {
            assert_eq!(g.name, format!("rooms/{}", r.id));
            assert_eq!(g.room_number, r.room_number);
            let expected_minor = (r.price_per_night * rust_decimal::Decimal::from(100))
                .round()
                .to_i64()
                .expect("room price must fit i64 minor units");
            assert_eq!(
                g.price_per_night.as_ref().map(|m| m.amount_minor),
                Some(expected_minor),
                "Money conversion must carry the REST price into minor units"
            );
            assert_ne!(
                g.status,
                rmpb::RoomStatus::Unspecified as i32,
                "room {} status must map to a real enum",
                r.id
            );
        }

        teardown(&pool).await;
    }

    /// AIP pagination: `page_size` bounds the page, `next_page_token` resumes
    /// where the first page stopped, pages are disjoint and cover the set.
    #[tokio::test]
    async fn list_rooms_paginates() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        let svc = RoomGrpc::new(pool.clone());

        let page1 = svc
            .list_rooms(request_with_token(
                rmpb::ListRoomsRequest {
                    page_size: 1,
                    page_token: String::new(),
                },
                &token,
            ))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(page1.rooms.len(), 1);
        assert!(
            !page1.next_page_token.is_empty(),
            "full table must yield a token"
        );

        let page2 = svc
            .list_rooms(request_with_token(
                rmpb::ListRoomsRequest {
                    page_size: 1,
                    page_token: page1.next_page_token.clone(),
                },
                &token,
            ))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(page2.rooms.len(), 1);
        assert_ne!(
            page1.rooms[0].name, page2.rooms[0].name,
            "pages must be disjoint"
        );
        assert_eq!(page1.total_size, page2.total_size);

        teardown(&pool).await;
    }

    /// REST `GET /api/housekeeping/tasks` vs `ListHousekeepingTasks` —
    /// including a task created through the REST service path.
    #[tokio::test]
    async fn housekeeping_tasks_match_rest() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;

        let created = hk_service::create_task(
            &pool,
            ACTOR,
            CreateHousekeepingTaskRequest {
                room_id: ROOM_A,
                task_type: Some("cleaning".to_string()),
                priority: Some("high".to_string()),
                assigned_to: None,
                scheduled_date: None,
                notes: Some("rm981 equivalence task".to_string()),
                inspection_notes: None,
                items_used: None,
                checklist_json: None,
            },
        )
        .await
        .expect("REST create_task");

        let rest = hk_service::list_tasks(
            &pool,
            ListHousekeepingTasksQuery {
                status: None,
                task_type: None,
                room_id: Some(ROOM_A),
                assigned_to: None,
                unassigned: None,
                scheduled_date: None,
                page: None,
                page_size: None,
            },
        )
        .await
        .expect("REST list_tasks");

        let grpc = HousekeepingGrpc::new(pool.clone())
            .list_housekeeping_tasks(request_with_token(
                hkpb::ListHousekeepingTasksRequest {
                    status: 0,
                    task_type: 0,
                    room: format!("rooms/{ROOM_A}"),
                    assigned_to: String::new(),
                    unassigned: None,
                    scheduled_date: None,
                    page_size: 0,
                    page_token: String::new(),
                },
                &token,
            ))
            .await
            .expect("gRPC list_housekeeping_tasks")
            .into_inner();

        assert_eq!(grpc.total_size, rest.total);
        assert_eq!(grpc.tasks.len(), rest.items.len());
        let g = grpc
            .tasks
            .iter()
            .find(|t| t.name == format!("housekeepingTasks/{}", created.id))
            .expect("created task must appear in gRPC listing");
        assert_eq!(g.room, format!("rooms/{ROOM_A}"));
        assert_eq!(g.notes, "rm981 equivalence task");
        assert_eq!(g.status, hkpb::HousekeepingTaskStatus::Pending as i32);

        teardown(&pool).await;
    }

    /// REST `GET /api/housekeeping/board` vs `GetHousekeepingBoard`.
    #[tokio::test]
    async fn housekeeping_board_matches_rest() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;

        let rest = hk_service::board(&pool).await.expect("REST board");
        let grpc = HousekeepingGrpc::new(pool.clone())
            .get_housekeeping_board(request_with_token(
                hkpb::GetHousekeepingBoardRequest {},
                &token,
            ))
            .await
            .expect("gRPC board")
            .into_inner();

        assert_eq!(grpc.rooms.len(), rest.rooms.len());
        for (g, r) in grpc.rooms.iter().zip(rest.rooms.iter()) {
            assert_eq!(g.room, format!("rooms/{}", r.id));
            assert_eq!(
                g.open_task.is_some(),
                r.open_task.is_some(),
                "open-task presence must match for room {}",
                r.id
            );
        }

        teardown(&pool).await;
    }

    /// REST `GET /api/maintenance/tickets` vs `ListMaintenanceTickets`.
    #[tokio::test]
    async fn maintenance_tickets_match_rest() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;

        let created = mt_service::create_ticket(
            &pool,
            ACTOR,
            CreateMaintenanceTicketRequest {
                room_id: Some(ROOM_A),
                title: "rm981 equivalence ticket".to_string(),
                description: Some("dripping tap".to_string()),
                category: Some("plumbing".to_string()),
                priority: Some("high".to_string()),
                assigned_to: None,
                estimated_cost: None,
                estimated_hours: None,
                scheduled_date: None,
                images: None,
            },
        )
        .await
        .expect("REST create_ticket");

        let rest = mt_service::list_tickets(
            &pool,
            ListMaintenanceTicketsQuery {
                status: None,
                room_id: Some(ROOM_A),
                assigned_to: None,
                category: None,
                priority: None,
                page: None,
                page_size: None,
            },
        )
        .await
        .expect("REST list_tickets");

        let grpc = MaintenanceGrpc::new(pool.clone())
            .list_maintenance_tickets(request_with_token(
                hkpb::ListMaintenanceTicketsRequest {
                    status: 0,
                    room: format!("rooms/{ROOM_A}"),
                    assigned_to: String::new(),
                    category: 0,
                    priority: 0,
                    page_size: 0,
                    page_token: String::new(),
                },
                &token,
            ))
            .await
            .expect("gRPC list_maintenance_tickets")
            .into_inner();

        assert_eq!(grpc.total_size, rest.total);
        let g = grpc
            .tickets
            .iter()
            .find(|t| t.name == format!("maintenanceTickets/{}", created.id))
            .expect("created ticket must appear in gRPC listing");
        assert_eq!(g.title, "rm981 equivalence ticket");
        assert_eq!(g.room, format!("rooms/{ROOM_A}"));
        assert_eq!(g.status, hkpb::MaintenanceStatus::Open as i32);

        teardown(&pool).await;
    }

    /// Auth parity with `enforce_active_session`: no token, a sid-less JWT,
    /// and a revoked session must all map to UNAUTHENTICATED — the same
    /// requests REST turns away with 401.
    #[tokio::test]
    async fn unauthenticated_variants() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        let svc = RoomGrpc::new(pool.clone());
        let msg = || rmpb::ListRoomsRequest {
            page_size: 0,
            page_token: String::new(),
        };

        let no_auth = svc.list_rooms(Request::new(msg())).await.unwrap_err();
        assert_eq!(no_auth.code(), Code::Unauthenticated);

        let sid_less = svc
            .list_rooms(request_with_token(msg(), &sid_less_token(ACTOR)))
            .await
            .unwrap_err();
        assert_eq!(sid_less.code(), Code::Unauthenticated);
        assert!(
            sid_less.message().contains("Session-bound"),
            "sid-less rejection should mirror the REST message, got: {}",
            sid_less.message()
        );

        // Revoking the session row invalidates the still-valid JWT.
        AuthService::revoke_all_user_tokens(&pool, ACTOR)
            .await
            .unwrap();
        let revoked = svc
            .list_rooms(request_with_token(msg(), &token))
            .await
            .unwrap_err();
        assert_eq!(revoked.code(), Code::Unauthenticated);

        teardown(&pool).await;
    }

    /// An authenticated user without `rooms:read` gets PERMISSION_DENIED —
    /// the gRPC twin of REST's 403.
    #[tokio::test]
    async fn permission_denied() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let _token = fixtures(&pool).await;
        seed_actor(&pool, NO_PERMS_ACTOR).await;
        let weak_token = session_token(&pool, NO_PERMS_ACTOR).await;

        let err = RoomGrpc::new(pool.clone())
            .list_rooms(request_with_token(
                rmpb::ListRoomsRequest {
                    page_size: 0,
                    page_token: String::new(),
                },
                &weak_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(err.code(), Code::PermissionDenied);

        teardown(&pool).await;
    }

    /// Malformed and wrong-collection resource names reject with
    /// INVALID_ARGUMENT before touching the service layer.
    #[tokio::test]
    async fn bad_resource_name_is_invalid_argument() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        let svc = RoomGrpc::new(pool.clone());

        for bad in ["rooms/abc", "guests/1", "", "rooms"] {
            let err = svc
                .get_room(request_with_token(
                    rmpb::GetRoomRequest {
                        name: bad.to_string(),
                    },
                    &token,
                ))
                .await
                .unwrap_err();
            assert_eq!(
                err.code(),
                Code::InvalidArgument,
                "name {bad:?} must be INVALID_ARGUMENT"
            );
        }

        teardown(&pool).await;
    }

    /// A repeated mutating call with the same `request_id` replays the first
    /// response — no second task row is written.
    #[tokio::test]
    async fn idempotent_create_replays() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        let svc = HousekeepingGrpc::new(pool.clone());

        let make_req = || hkpb::CreateHousekeepingTaskRequest {
            task: Some(hkpb::HousekeepingTask {
                room: format!("rooms/{ROOM_B}"),
                task_type: hkpb::HousekeepingTaskType::Cleaning as i32,
                priority: hkpb::HousekeepingPriority::Normal as i32,
                notes: "rm981 idempotent".to_string(),
                ..Default::default()
            }),
            request_id: "rm981-idem-1".to_string(),
        };

        let first = svc
            .create_housekeeping_task(request_with_token(make_req(), &token))
            .await
            .expect("first create")
            .into_inner();
        let second = svc
            .create_housekeeping_task(request_with_token(make_req(), &token))
            .await
            .expect("replayed create")
            .into_inner();

        assert_eq!(
            first.task.as_ref().map(|t| t.name.as_str()),
            second.task.as_ref().map(|t| t.name.as_str()),
            "replay must return the originally created resource"
        );

        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM housekeeping_tasks WHERE room_id = $1 AND notes = 'rm981 idempotent'",
        )
        .bind(ROOM_B)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 1, "idempotent replay must not double-insert");

        teardown(&pool).await;
    }

    /// REST `GET /api/guests?search=` vs `GuestService/ListGuests`: same
    /// filtered page, resource names and enum mapping correct.
    #[tokio::test]
    async fn list_guests_matches_rest() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        let search = format!("rm981-guest-{GUEST_A}@hotel.local");

        let rest = guest_service::list_guests(
            &pool,
            ACTOR,
            GuestPaginationParams {
                page: None,
                page_size: None,
                search: Some(search.clone()),
                guest_type: None,
                tourism_type: None,
                missing_tourism: None,
                missing_info: None,
                vip: None,
                blacklisted: None,
                has_open_support: None,
                segment: None,
            },
        )
        .await
        .expect("REST list_guests");

        let grpc = GuestGrpc::new(pool.clone())
            .list_guests(request_with_token(
                gpb::ListGuestsRequest {
                    page: 0,
                    page_size: 0,
                    search,
                    guest_type: gpb::GuestType::Unspecified as i32,
                    tourism_type: gpb::TourismType::Unspecified as i32,
                    missing_tourism: None,
                    missing_info: None,
                    vip: None,
                    blacklisted: None,
                    has_open_support: None,
                    segment: gpb::GuestSegment::Unspecified as i32,
                },
                &token,
            ))
            .await
            .expect("gRPC list_guests")
            .into_inner();

        assert_eq!(grpc.total, rest.total);
        assert_eq!(grpc.page, rest.page);
        assert_eq!(grpc.page_size, rest.page_size);
        assert_eq!(grpc.guests.len(), rest.data.len());
        for (g, r) in grpc.guests.iter().zip(rest.data.iter()) {
            assert_eq!(g.name, format!("guests/{}", r.id));
            assert_eq!(g.nick_name, r.nick_name);
            assert_eq!(g.guest_type, gpb::GuestType::Member as i32);
            assert_eq!(g.tourism_type, Some(gpb::TourismType::Foreign as i32));
            assert_eq!(g.discount_percentage, Some(15));
            assert!(g.ekyc_summary.is_some(), "ekyc_summary must be present");
        }

        teardown(&pool).await;
    }

    /// REST `GET /api/guests/{id}` vs `GetGuest`: every mapped field equal.
    #[tokio::test]
    async fn get_guest_maps_fields() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;

        let rest = guest_service::get_guest(&pool, GUEST_A)
            .await
            .expect("REST get_guest");
        let grpc = GuestGrpc::new(pool.clone())
            .get_guest(request_with_token(
                gpb::GetGuestRequest {
                    name: format!("guests/{GUEST_A}"),
                },
                &token,
            ))
            .await
            .expect("gRPC get_guest")
            .into_inner();
        let g = grpc.guest.expect("guest payload");

        assert_eq!(g.name, format!("guests/{}", rest.id));
        assert_eq!(g.nick_name, rest.nick_name);
        assert_eq!(g.first_name, rest.first_name);
        assert_eq!(g.last_name, rest.last_name);
        assert_eq!(g.email, rest.email);
        assert_eq!(g.guest_type, gpb::GuestType::Member as i32);
        assert_eq!(g.tourism_type, Some(gpb::TourismType::Foreign as i32));
        assert_eq!(g.discount_percentage, Some(rest.discount_percentage));
        assert_eq!(g.company_name, rest.company_name);
        assert_eq!(g.vip_status, rest.vip_status);
        let ekyc = g.ekyc_summary.expect("ekyc_summary present");
        assert_eq!(ekyc.guest, format!("guests/{}", rest.id));
        assert_eq!(ekyc.status, rest.ekyc_summary.status);

        teardown(&pool).await;
    }

    /// `CreateGuest` drives the same service function REST POST uses: the
    /// response maps every field and the row persists identically.
    #[tokio::test]
    async fn create_guest_via_rpc_matches_service() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;

        let res = GuestGrpc::new(pool.clone())
            .create_guest(request_with_token(
                gpb::CreateGuestRequest {
                    guest: Some(gpb::Guest {
                        first_name: Some("Grpc".to_string()),
                        last_name: Some("Guest".to_string()),
                        email: Some("rm981-created@hotel.local".to_string()),
                        guest_type: gpb::GuestType::Member as i32,
                        tourism_type: Some(gpb::TourismType::Local as i32),
                        discount_percentage: Some(20),
                        company_name: Some("RM981 Created Co".to_string()),
                        ..Default::default()
                    }),
                    request_id: String::new(),
                },
                &token,
            ))
            .await
            .expect("gRPC create_guest")
            .into_inner();
        let g = res.guest.expect("created guest");

        let created_id: i64 = g
            .name
            .strip_prefix("guests/")
            .expect("resource name must be guests/{id}")
            .parse()
            .expect("numeric id");
        let persisted = guest_service::get_guest(&pool, created_id)
            .await
            .expect("created guest must persist");
        assert_eq!(persisted.first_name.as_deref(), Some("Grpc"));
        assert_eq!(persisted.last_name.as_deref(), Some("Guest"));
        assert_eq!(
            persisted.email.as_deref(),
            Some("rm981-created@hotel.local")
        );
        assert_eq!(
            persisted.tourism_type,
            Some(hotel_app_be::constants::TourismType::Local)
        );
        assert_eq!(persisted.discount_percentage, 20);
        assert_eq!(persisted.company_name.as_deref(), Some("RM981 Created Co"));
        assert_eq!(g.first_name.as_deref(), Some("Grpc"));
        assert_eq!(g.guest_type, gpb::GuestType::Member as i32);
        assert_eq!(g.discount_percentage, Some(20));

        cleanup_guest(&pool, created_id).await;
        teardown(&pool).await;
    }

    /// `UpdateGuest` with a field mask produces the same service result as
    /// REST PATCH on an identical guest — updated fields land, untouched
    /// fields are preserved.
    #[tokio::test]
    async fn update_guest_via_mask_matches_rest() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;

        // REST PATCH path on GUEST_A.
        let rest = guest_service::update_guest(
            &pool,
            ACTOR,
            GUEST_A,
            GuestUpdateInput {
                email: Some("rm981-updated@hotel.local".to_string()),
                vip_status: Some("vip-platinum".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect("REST update_guest");

        // Same mutation through gRPC on GUEST_B.
        let res = GuestGrpc::new(pool.clone())
            .update_guest(request_with_token(
                gpb::UpdateGuestRequest {
                    guest: Some(gpb::Guest {
                        name: format!("guests/{GUEST_B}"),
                        email: Some("rm981-updated@hotel.local".to_string()),
                        vip_status: Some("vip-platinum".to_string()),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["email".to_string(), "vip_status".to_string()],
                    }),
                    request_id: String::new(),
                },
                &token,
            ))
            .await
            .expect("gRPC update_guest")
            .into_inner();
        let g = res.guest.expect("updated guest");

        assert_eq!(g.email, rest.email);
        assert_eq!(g.vip_status, rest.vip_status);
        // Untouched fields must survive — same as REST unwrap_or(existing).
        assert_eq!(g.company_name, rest.company_name);
        assert_eq!(
            g.nick_name,
            rest.nick_name
                .replace(GUEST_A.to_string().as_str(), GUEST_B.to_string().as_str())
        );

        teardown(&pool).await;
    }

    /// `guests:read`-gated RPCs reject a no-permission caller with
    /// PERMISSION_DENIED; the bare-auth list returns an empty page instead
    /// (mirroring REST, where the service decides access).
    #[tokio::test]
    async fn guest_permission_denied() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let _token = fixtures(&pool).await;
        seed_actor(&pool, NO_PERMS_ACTOR).await;
        let weak_token = session_token(&pool, NO_PERMS_ACTOR).await;
        let svc = GuestGrpc::new(pool.clone());

        let err = svc
            .get_guest(request_with_token(
                gpb::GetGuestRequest {
                    name: format!("guests/{GUEST_A}"),
                },
                &weak_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(err.code(), Code::PermissionDenied);

        let list = svc
            .list_guests(request_with_token(
                gpb::ListGuestsRequest {
                    page: 0,
                    page_size: 0,
                    search: String::new(),
                    guest_type: gpb::GuestType::Unspecified as i32,
                    tourism_type: gpb::TourismType::Unspecified as i32,
                    missing_tourism: None,
                    missing_info: None,
                    vip: None,
                    blacklisted: None,
                    has_open_support: None,
                    segment: gpb::GuestSegment::Unspecified as i32,
                },
                &weak_token,
            ))
            .await
            .expect("bare-auth list succeeds without guests:read")
            .into_inner();
        assert_eq!(list.total, 0, "no-perm list must be the REST empty page");
        assert!(list.guests.is_empty());

        teardown(&pool).await;
    }

    /// Malformed and wrong-collection resource names reject with
    /// INVALID_ARGUMENT before touching the service layer.
    #[tokio::test]
    async fn guest_bad_resource_name_is_invalid_argument() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        let svc = GuestGrpc::new(pool.clone());

        for bad in ["guests/abc", "rooms/1", "", "guests"] {
            let err = svc
                .get_guest(request_with_token(
                    gpb::GetGuestRequest {
                        name: bad.to_string(),
                    },
                    &token,
                ))
                .await
                .unwrap_err();
            assert_eq!(
                err.code(),
                Code::InvalidArgument,
                "name {bad:?} must be INVALID_ARGUMENT"
            );
        }

        teardown(&pool).await;
    }

    /// `RoomTypeService` CRUD + permission checks match REST.
    #[tokio::test]
    async fn room_type_service_crud_and_permissions() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        seed_actor(&pool, NO_PERMS_ACTOR).await;
        let weak_token = session_token(&pool, NO_PERMS_ACTOR).await;
        let svc = RoomTypeGrpc::new(pool.clone());

        let listed = svc
            .list_room_types(request_with_token(
                rmpb::ListRoomTypesRequest {
                    include_inactive: true,
                    page_size: 0,
                    page_token: String::new(),
                },
                &token,
            ))
            .await
            .expect("gRPC list_room_types")
            .into_inner();
        assert!(
            listed
                .room_types
                .iter()
                .any(|rt| rt.name == format!("roomTypes/{ROOM_TYPE}")),
            "seeded room type must appear in gRPC listing"
        );

        let got = svc
            .get_room_type(request_with_token(
                rmpb::GetRoomTypeRequest {
                    name: format!("roomTypes/{ROOM_TYPE}"),
                },
                &token,
            ))
            .await
            .expect("gRPC get_room_type")
            .into_inner()
            .room_type
            .expect("room_type");
        assert_eq!(got.code, "RM981T");

        let created = svc
            .create_room_type(request_with_token(
                rmpb::CreateRoomTypeRequest {
                    room_type: Some(rmpb::RoomType {
                        display_name: "RM981 Created Type".to_string(),
                        code: "RM981C".to_string(),
                        description: "Created via gRPC".to_string(),
                        base_price: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                            amount_minor: 22500,
                            currency_code: "MYR".to_string(),
                        }),
                        max_occupancy: 3,
                        allows_extra_bed: true,
                        max_extra_beds: 1,
                        ..Default::default()
                    }),
                    request_id: "rm981-rt-create-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("gRPC create_room_type")
            .into_inner()
            .room_type
            .expect("created room_type");
        let created_id: i64 = created
            .name
            .strip_prefix("roomTypes/")
            .expect("roomTypes/{id}")
            .parse()
            .expect("numeric room type id");
        assert_eq!(created.code, "RM981C");
        assert_eq!(
            created.base_price.as_ref().map(|m| m.amount_minor),
            Some(22500)
        );

        let updated = svc
            .update_room_type(request_with_token(
                rmpb::UpdateRoomTypeRequest {
                    room_type: Some(rmpb::RoomType {
                        name: created.name.clone(),
                        display_name: "RM981 Updated Type".to_string(),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["display_name".to_string()],
                    }),
                    request_id: "rm981-rt-update-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("gRPC update_room_type")
            .into_inner()
            .room_type
            .expect("updated room_type");
        assert_eq!(updated.display_name, "RM981 Updated Type");

        let denied = svc
            .create_room_type(request_with_token(
                rmpb::CreateRoomTypeRequest {
                    room_type: Some(rmpb::RoomType {
                        display_name: "Should Fail".to_string(),
                        code: "FAIL".to_string(),
                        base_price: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                            amount_minor: 10000,
                            currency_code: "MYR".to_string(),
                        }),
                        ..Default::default()
                    }),
                    request_id: String::new(),
                },
                &weak_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(denied.code(), Code::PermissionDenied);

        svc.delete_room_type(request_with_token(
            rmpb::DeleteRoomTypeRequest {
                name: created.name,
                request_id: String::new(),
            },
            &token,
        ))
        .await
        .expect("gRPC delete_room_type");

        sqlx::query(
            "DELETE FROM audit_logs WHERE resource_type = 'room_type' AND resource_id = $1",
        )
        .bind(created_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM room_types WHERE id = $1")
            .bind(created_id)
            .execute(&pool)
            .await
            .unwrap();
        teardown(&pool).await;
    }

    /// `MaintenanceService` create & update via RPC match service state.
    #[tokio::test]
    async fn maintenance_create_and_update_via_rpc() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        let svc = MaintenanceGrpc::new(pool.clone());

        let created = svc
            .create_maintenance_ticket(request_with_token(
                hkpb::CreateMaintenanceTicketRequest {
                    ticket: Some(hkpb::MaintenanceTicket {
                        room: format!("rooms/{ROOM_A}"),
                        title: "rm981 rpc ticket".to_string(),
                        description: "flickering sconce".to_string(),
                        category: hkpb::MaintenanceCategory::Electrical as i32,
                        priority: hkpb::MaintenancePriority::High as i32,
                        ..Default::default()
                    }),
                    request_id: "rm981-mt-create-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("gRPC create_maintenance_ticket")
            .into_inner()
            .ticket
            .expect("ticket");
        assert_eq!(created.title, "rm981 rpc ticket");
        assert_eq!(created.status, hkpb::MaintenanceStatus::Open as i32);

        let updated = svc
            .update_maintenance_ticket(request_with_token(
                hkpb::UpdateMaintenanceTicketRequest {
                    ticket: Some(hkpb::MaintenanceTicket {
                        name: created.name.clone(),
                        status: hkpb::MaintenanceStatus::InProgress as i32,
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["status".to_string()],
                    }),
                    clear_assignee: false,
                    request_id: "rm981-mt-update-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("gRPC update_maintenance_ticket")
            .into_inner()
            .ticket
            .expect("updated ticket");
        assert_eq!(updated.status, hkpb::MaintenanceStatus::InProgress as i32);

        teardown(&pool).await;
    }

    /// `RoomService::update_room_status` updates the room and records history.
    #[tokio::test]
    async fn room_update_status_via_rpc() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        let svc = RoomGrpc::new(pool.clone());

        let res = svc
            .update_room_status(request_with_token(
                rmpb::UpdateRoomStatusRequest {
                    name: format!("rooms/{ROOM_A}"),
                    status: rmpb::RoomStatus::Dirty as i32,
                    reason: "rm981 inspection".to_string(),
                    notes: "test status change".to_string(),
                    request_id: "rm981-room-status-1".to_string(),
                    ..Default::default()
                },
                &token,
            ))
            .await
            .expect("gRPC update_room_status")
            .into_inner()
            .room
            .expect("updated room");
        assert_eq!(res.status, rmpb::RoomStatus::Dirty as i32);

        let persisted_status: Option<String> =
            sqlx::query_scalar("SELECT status FROM rooms WHERE id = $1")
                .bind(ROOM_A)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(persisted_status.as_deref(), Some("dirty"));

        teardown(&pool).await;
    }

    /// HTTP-layer `GrpcWebLayer` test: sends a real 5-byte gRPC-Web framed POST
    /// through the Axum router (`grpc_router`), checking `grpc-status: 0` trailers
    /// on success and `grpc-status: 16` (`Unauthenticated`) without a token.
    #[tokio::test]
    async fn grpc_web_http_layer_round_trip_and_rate_limit_framing() {
        use axum::body::{Body, to_bytes};
        use axum::http::{Request as HttpRequest, StatusCode};
        use std::net::SocketAddr;
        use tower::ServiceExt;

        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        unsafe {
            std::env::set_var("JWT_SECRET", super::TEST_JWT_SECRET);
        }
        let _ = hotel_app_be::core::config::init_from_env();

        let data_change_hub =
            hotel_app_be::modules::realtime::hub::DataChangeHub::new(pool.clone());
        let availability_hub =
            hotel_app_be::modules::guest_booking::availability::AvailabilityHub::default();
        let rate_limiters = hotel_app_be::core::rate_limiter::RateLimiters::new(pool.clone());
        let app = grpc_router(pool.clone(), data_change_hub, availability_hub)
            .layer(axum::Extension(rate_limiters))
            .layer(axum::Extension(axum::extract::ConnectInfo(
                SocketAddr::from(([127, 0, 0, 1], 44444)),
            )));

        // ListRoomsRequest{page_size: 200} framed for gRPC-Web.
        let frame: Vec<u8> = vec![0x00, 0x00, 0x00, 0x00, 0x03, 0x08, 0xc8, 0x01];

        let ok_req = HttpRequest::builder()
            .method("POST")
            .uri("/hotel.rooms.v1.RoomService/ListRooms")
            .header("content-type", "application/grpc-web+proto")
            .header("x-grpc-web", "1")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(frame.clone()))
            .unwrap();
        let ok_res = app.clone().oneshot(ok_req).await.unwrap();
        assert_eq!(ok_res.status(), StatusCode::OK);
        let ok_ct = ok_res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(
            ok_ct.starts_with("application/grpc-web"),
            "expected gRPC-Web response content-type, got {ok_ct:?}"
        );
        let ok_bytes = to_bytes(ok_res.into_body(), 1024 * 1024).await.unwrap();
        let ok_text = String::from_utf8_lossy(&ok_bytes);
        assert!(
            ok_text.contains("grpc-status:0") || ok_text.contains("grpc-status: 0"),
            "gRPC-Web response trailers must contain grpc-status:0, got bytes len={}",
            ok_bytes.len()
        );

        // Missing auth must return HTTP 200 with grpc-status:16 (tonic-web puts
        // trailers-only errors in response headers, or trailer frame in body).
        let unauth_req = HttpRequest::builder()
            .method("POST")
            .uri("/hotel.rooms.v1.RoomService/ListRooms")
            .header("content-type", "application/grpc-web+proto")
            .header("x-grpc-web", "1")
            .body(Body::from(frame))
            .unwrap();
        let unauth_res = app.clone().oneshot(unauth_req).await.unwrap();
        assert_eq!(unauth_res.status(), StatusCode::OK);
        let unauth_header_status = unauth_res
            .headers()
            .get("grpc-status")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let unauth_bytes = to_bytes(unauth_res.into_body(), 1024 * 1024).await.unwrap();
        let unauth_text = String::from_utf8_lossy(&unauth_bytes);
        assert!(
            unauth_header_status.as_deref() == Some("16")
                || unauth_text.contains("grpc-status:16")
                || unauth_text.contains("grpc-status: 16"),
            "unauthenticated gRPC-Web response must carry grpc-status:16 in headers ({unauth_header_status:?}) or body ({unauth_text:?})"
        );

        // Verify the Wave 2 services are mounted and enforce auth through grpc_router.
        let empty_frame: Vec<u8> = vec![0x00, 0x00, 0x00, 0x00, 0x00];
        for path in [
            "/hotel.ledgers.v1.LedgerService/GetLedgerSummary",
            "/hotel.payments.v1.PaymentService/ListPendingPayments",
            "/hotel.bookings.v1.BookingService/GetBookingBoardSummary",
        ] {
            let auth_req = HttpRequest::builder()
                .method("POST")
                .uri(path)
                .header("content-type", "application/grpc-web+proto")
                .header("x-grpc-web", "1")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(empty_frame.clone()))
                .unwrap();
            let auth_res = app.clone().oneshot(auth_req).await.unwrap();
            assert_eq!(auth_res.status(), StatusCode::OK);
            let auth_bytes = to_bytes(auth_res.into_body(), 1024 * 1024).await.unwrap();
            let auth_text = String::from_utf8_lossy(&auth_bytes);
            assert!(
                auth_text.contains("grpc-status:0") || auth_text.contains("grpc-status: 0"),
                "{path} authorized gRPC-Web call must succeed (grpc-status:0)"
            );

            let anon_req = HttpRequest::builder()
                .method("POST")
                .uri(path)
                .header("content-type", "application/grpc-web+proto")
                .header("x-grpc-web", "1")
                .body(Body::from(empty_frame.clone()))
                .unwrap();
            let anon_res = app.clone().oneshot(anon_req).await.unwrap();
            assert_eq!(anon_res.status(), StatusCode::OK);
            let hdr_status = anon_res
                .headers()
                .get("grpc-status")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let anon_bytes = to_bytes(anon_res.into_body(), 1024 * 1024).await.unwrap();
            let anon_text = String::from_utf8_lossy(&anon_bytes);
            assert!(
                hdr_status.as_deref() == Some("16")
                    || anon_text.contains("grpc-status:16")
                    || anon_text.contains("grpc-status: 16"),
                "{path} unauthenticated gRPC-Web call must carry grpc-status:16"
            );
        }

        teardown(&pool).await;
    }

    #[tokio::test]
    async fn ledger_service_crud_payments_void_reverse_and_permissions() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        seed_actor(&pool, NO_PERMS_ACTOR).await;
        let denied_token = session_token(&pool, NO_PERMS_ACTOR).await;

        let svc = LedgerGrpc::new(pool.clone());
        let create_req = lgpb::CreateLedgerRequest {
            ledger: Some(lgpb::CustomerLedger {
                company_name: "RM981 Ledger Corp".to_string(),
                description: "gRPC equivalence stay".to_string(),
                expense_type: "corporate_billing".to_string(),
                amount: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                    amount_minor: 50_000,
                    currency_code: "MYR".to_string(),
                }),
                transaction_type: Some(lgpb::TransactionType::Debit.into()),
                ..Default::default()
            }),
            request_id: "rm981-ledger-create-1".to_string(),
        };

        let created = svc
            .create_ledger(request_with_token(create_req.clone(), &token))
            .await
            .expect("create_ledger must succeed")
            .into_inner()
            .ledger
            .unwrap();
        assert_eq!(created.company_name, "RM981 Ledger Corp");
        assert_eq!(created.amount.as_ref().unwrap().amount_minor, 50_000);

        // Request-id replay returns identical ledger without duplicating rows.
        let replayed = svc
            .create_ledger(request_with_token(create_req, &token))
            .await
            .expect("replayed create_ledger must succeed")
            .into_inner()
            .ledger
            .unwrap();
        assert_eq!(replayed.name, created.name);

        let fetched = svc
            .get_ledger(request_with_token(
                lgpb::GetLedgerRequest {
                    name: created.name.clone(),
                },
                &token,
            ))
            .await
            .expect("get_ledger")
            .into_inner()
            .ledger
            .unwrap();
        assert_eq!(fetched.name, created.name);

        let updated = svc
            .update_ledger(request_with_token(
                lgpb::UpdateLedgerRequest {
                    ledger: Some(lgpb::CustomerLedger {
                        name: created.name.clone(),
                        notes: Some("Updated via gRPC".to_string()),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["notes".to_string()],
                    }),
                    request_id: "rm981-ledger-upd-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("update_ledger")
            .into_inner()
            .ledger
            .unwrap();
        assert_eq!(updated.notes.as_deref(), Some("Updated via gRPC"));

        let listed = svc
            .list_ledgers(request_with_token(
                lgpb::ListLedgersRequest {
                    company_name: Some("RM981 Ledger Corp".to_string()),
                    page: Some(1),
                    page_size: Some(20),
                    ..Default::default()
                },
                &token,
            ))
            .await
            .expect("list_ledgers")
            .into_inner();
        assert!(listed.ledgers.iter().any(|l| l.name == created.name));

        let pay = svc
            .create_ledger_payment(request_with_token(
                lgpb::CreateLedgerPaymentRequest {
                    ledger: created.name.clone(),
                    payment_amount: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                        amount_minor: 20_000,
                        currency_code: "MYR".to_string(),
                    }),
                    payment_method: "bank_transfer".to_string(),
                    payment_reference: Some("REF-981".to_string()),
                    notes: Some("Partial settlement".to_string()),
                    idempotency_key: "pay-1".to_string(),
                    ..Default::default()
                },
                &token,
            ))
            .await
            .expect("create_ledger_payment")
            .into_inner()
            .payment
            .unwrap();
        assert_eq!(pay.ledger, created.name);

        // Idempotent DB replay on identical idempotency_key returns same payment id.
        let pay_replay = svc
            .create_ledger_payment(request_with_token(
                lgpb::CreateLedgerPaymentRequest {
                    ledger: created.name.clone(),
                    payment_amount: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                        amount_minor: 20_000,
                        currency_code: "MYR".to_string(),
                    }),
                    payment_method: "bank_transfer".to_string(),
                    payment_reference: Some("REF-981".to_string()),
                    notes: Some("Partial settlement".to_string()),
                    idempotency_key: "pay-1".to_string(),
                    ..Default::default()
                },
                &token,
            ))
            .await
            .expect("replayed create_ledger_payment")
            .into_inner()
            .payment
            .unwrap();
        assert_eq!(pay_replay.name, pay.name);

        let batch = svc
            .get_ledger_payments_batch(request_with_token(
                lgpb::GetLedgerPaymentsBatchRequest {
                    ledgers: vec![created.name.clone()],
                },
                &token,
            ))
            .await
            .expect("get_ledger_payments_batch")
            .into_inner();
        assert_eq!(batch.groups.len(), 1);
        assert_eq!(batch.groups[0].payments.len(), 1);

        let with_payments = svc
            .get_ledger_with_payments(request_with_token(
                lgpb::GetLedgerWithPaymentsRequest {
                    name: created.name.clone(),
                },
                &token,
            ))
            .await
            .expect("get_ledger_with_payments")
            .into_inner();
        assert_eq!(with_payments.payments.len(), 1);

        let summary = svc
            .get_ledger_summary(request_with_token(lgpb::GetLedgerSummaryRequest {}, &token))
            .await
            .expect("get_ledger_summary")
            .into_inner()
            .summary
            .unwrap();
        assert!(summary.total_entries >= 1);

        let reversed = svc
            .reverse_ledger(request_with_token(
                lgpb::ReverseLedgerRequest {
                    name: created.name.clone(),
                    reason: "Correction".to_string(),
                    notes: None,
                    request_id: "rm981-ledger-rev-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("reverse_ledger")
            .into_inner()
            .ledger
            .unwrap();
        assert_eq!(reversed.is_reversal, Some(true));

        let void_paid_err = svc
            .void_ledger(request_with_token(
                lgpb::VoidLedgerRequest {
                    name: created.name.clone(),
                    reason: "Void test".to_string(),
                    request_id: "rm981-ledger-void-paid-1".to_string(),
                },
                &token,
            ))
            .await
            .unwrap_err();
        assert_eq!(void_paid_err.code(), Code::InvalidArgument);

        let void_target = svc
            .create_ledger(request_with_token(
                lgpb::CreateLedgerRequest {
                    ledger: Some(lgpb::CustomerLedger {
                        company_name: "RM981 Void Corp".to_string(),
                        description: "Unpaid void target".to_string(),
                        expense_type: "corporate_billing".to_string(),
                        amount: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                            amount_minor: 15_000,
                            currency_code: "MYR".to_string(),
                        }),
                        transaction_type: Some(lgpb::TransactionType::Debit.into()),
                        ..Default::default()
                    }),
                    request_id: "rm981-ledger-void-target-create-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("create unpaid ledger for void")
            .into_inner()
            .ledger
            .unwrap();

        let voided = svc
            .void_ledger(request_with_token(
                lgpb::VoidLedgerRequest {
                    name: void_target.name.clone(),
                    reason: "Void test".to_string(),
                    request_id: "rm981-ledger-void-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("void_ledger")
            .into_inner()
            .ledger
            .unwrap();
        assert_eq!(voided.status, lgpb::LedgerStatus::Void as i32);

        let denied = svc
            .get_ledger_summary(request_with_token(
                lgpb::GetLedgerSummaryRequest {},
                &denied_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(denied.code(), Code::PermissionDenied);

        teardown(&pool).await;
    }

    #[tokio::test]
    async fn payment_service_summary_record_update_void_and_approvals() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        seed_actor(&pool, NO_PERMS_ACTOR).await;
        let denied_token = session_token(&pool, NO_PERMS_ACTOR).await;

        let booking_svc = BookingGrpc::new(pool.clone());
        let payment_svc = PaymentGrpc::new(pool.clone());

        let today = chrono::Utc::now().date_naive();
        let check_in = (today + chrono::Duration::days(10))
            .format("%Y-%m-%d")
            .to_string();
        let check_out = (today + chrono::Duration::days(12))
            .format("%Y-%m-%d")
            .to_string();

        let booking = booking_svc
            .create_booking(request_with_token(
                bkpb::CreateBookingRequest {
                    input: Some(bkpb::BookingCreateInput {
                        guest: format!("guests/{GUEST_A}"),
                        room: format!("rooms/{ROOM_A}"),
                        check_in_date: check_in,
                        check_out_date: check_out,
                        payment_method: Some("cash".to_string()),
                        payment_status: Some("unpaid".to_string()),
                        ..Default::default()
                    }),
                    request_id: "rm981-pay-booking-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("create_booking for payment test")
            .into_inner()
            .booking
            .unwrap();

        let calc = payment_svc
            .get_payment_calculation(request_with_token(
                pmpb::GetPaymentCalculationRequest {
                    booking: booking.name.clone(),
                },
                &token,
            ))
            .await
            .expect("get_payment_calculation")
            .into_inner()
            .summary
            .unwrap();
        assert!(calc.total_amount.unwrap().amount_minor > 0);

        let recorded = payment_svc
            .record_payment(request_with_token(
                pmpb::RecordPaymentRequest {
                    booking: booking.name.clone(),
                    amount: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                        amount_minor: 10_000,
                        currency_code: "MYR".to_string(),
                    }),
                    payment_method: "cash".to_string(),
                    payment_type: Some("booking".to_string()),
                    transaction_reference: Some("RCPT-981".to_string()),
                    notes: Some("Counter payment".to_string()),
                    payment_date: None,
                    idempotency_key: "pay-2".to_string(),
                },
                &token,
            ))
            .await
            .expect("record_payment")
            .into_inner()
            .payment
            .unwrap();
        assert_eq!(recorded.booking, booking.name);

        let wf = payment_svc
            .get_payment_workflow_summary(request_with_token(
                pmpb::GetPaymentWorkflowSummaryRequest {
                    booking: booking.name.clone(),
                },
                &token,
            ))
            .await
            .expect("get_payment_workflow_summary")
            .into_inner()
            .summary
            .unwrap();
        assert_eq!(wf.total_paid.unwrap().amount_minor, 10_000);

        let entries = payment_svc
            .list_booking_payments(request_with_token(
                pmpb::ListBookingPaymentsRequest {
                    booking: booking.name.clone(),
                },
                &token,
            ))
            .await
            .expect("list_booking_payments")
            .into_inner()
            .payments;
        assert!(entries.iter().any(|p| p.name == recorded.name));

        let updated = payment_svc
            .update_payment(request_with_token(
                pmpb::UpdatePaymentRequest {
                    name: recorded.name.clone(),
                    notes: Some("Updated note".to_string()),
                    ..Default::default()
                },
                &token,
            ))
            .await
            .expect("update_payment")
            .into_inner()
            .payment
            .unwrap();
        assert_eq!(updated.notes.as_deref(), Some("Updated note"));

        let preview = payment_svc
            .get_payment_void_preview(request_with_token(
                pmpb::GetPaymentVoidPreviewRequest {
                    name: recorded.name.clone(),
                },
                &token,
            ))
            .await
            .expect("get_payment_void_preview")
            .into_inner()
            .preview
            .unwrap();
        assert_eq!(preview.payment, recorded.name);

        let voided = payment_svc
            .void_payment(request_with_token(
                pmpb::VoidPaymentRequest {
                    name: recorded.name.clone(),
                    reason: "Void test payment".to_string(),
                    request_id: "rm981-pay-void-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("void_payment")
            .into_inner();
        assert!(voided.success);

        let _pending = payment_svc
            .list_pending_payments(request_with_token(
                pmpb::ListPendingPaymentsRequest {
                    page: 1,
                    per_page: 10,
                },
                &token,
            ))
            .await
            .expect("list_pending_payments");

        let denied = payment_svc
            .get_payment_workflow_summary(request_with_token(
                pmpb::GetPaymentWorkflowSummaryRequest {
                    booking: booking.name.clone(),
                },
                &denied_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(denied.code(), Code::PermissionDenied);

        teardown(&pool).await;
    }

    #[tokio::test]
    async fn booking_service_lifecycle_board_timeline_advisory_and_permissions() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;
        seed_actor(&pool, NO_PERMS_ACTOR).await;
        let denied_token = session_token(&pool, NO_PERMS_ACTOR).await;

        let svc = BookingGrpc::new(pool.clone());
        let today = chrono::Utc::now().date_naive();
        let check_in = today.format("%Y-%m-%d").to_string();
        let check_out = (today + chrono::Duration::days(2))
            .format("%Y-%m-%d")
            .to_string();

        let create_req = bkpb::CreateBookingRequest {
            input: Some(bkpb::BookingCreateInput {
                guest: format!("guests/{GUEST_A}"),
                room: format!("rooms/{ROOM_A}"),
                check_in_date: check_in,
                check_out_date: check_out,
                special_requests: Some("Quiet floor".to_string()),
                ..Default::default()
            }),
            request_id: "rm981-bk-create-1".to_string(),
        };

        let created = svc
            .create_booking(request_with_token(create_req.clone(), &token))
            .await
            .expect("create_booking")
            .into_inner()
            .booking
            .unwrap();
        assert_eq!(created.guest, format!("guests/{GUEST_A}"));
        assert_eq!(created.room, format!("rooms/{ROOM_A}"));

        // request_id replay returns the exact same booking without room double-booking conflict.
        let replayed = svc
            .create_booking(request_with_token(create_req, &token))
            .await
            .expect("replayed create_booking")
            .into_inner()
            .booking
            .unwrap();
        assert_eq!(replayed.name, created.name);

        let fetched = svc
            .get_booking(request_with_token(
                bkpb::GetBookingRequest {
                    name: created.name.clone(),
                },
                &token,
            ))
            .await
            .expect("get_booking")
            .into_inner()
            .booking
            .unwrap();
        assert_eq!(fetched.name, created.name);

        let listed = svc
            .list_bookings(request_with_token(
                bkpb::ListBookingsRequest {
                    page: Some(1),
                    page_size: Some(25),
                    room_number: Some(format!("R981-{ROOM_A}")),
                    ..Default::default()
                },
                &token,
            ))
            .await
            .expect("list_bookings")
            .into_inner();
        assert!(listed.bookings.iter().any(|b| b.name == created.name));

        let board = svc
            .get_booking_board_summary(request_with_token(
                bkpb::GetBookingBoardSummaryRequest {},
                &token,
            ))
            .await
            .expect("get_booking_board_summary")
            .into_inner()
            .summary
            .unwrap();
        assert!(board.in_house >= 0);

        let stats = svc
            .get_booking_stats(request_with_token(bkpb::GetBookingStatsRequest {}, &token))
            .await
            .expect("get_booking_stats")
            .into_inner()
            .stats
            .unwrap();
        assert!(stats.total >= 1);

        let _new_res = svc
            .list_new_reservations(request_with_token(
                bkpb::ListNewReservationsRequest {},
                &token,
            ))
            .await
            .expect("list_new_reservations")
            .into_inner();

        let _advisory = svc
            .get_check_in_advisory(request_with_token(
                bkpb::GetCheckInAdvisoryRequest {
                    name: created.name.clone(),
                },
                &token,
            ))
            .await
            .expect("get_check_in_advisory")
            .into_inner();

        let _guest_advisory = svc
            .get_guest_check_in_advisory(request_with_token(
                bkpb::GetGuestCheckInAdvisoryRequest {
                    guest: format!("guests/{GUEST_A}"),
                },
                &token,
            ))
            .await
            .expect("get_guest_check_in_advisory")
            .into_inner();

        let _elig = svc
            .get_auto_check_in_eligibility(request_with_token(
                bkpb::GetAutoCheckInEligibilityRequest {
                    name: created.name.clone(),
                },
                &token,
            ))
            .await
            .expect("get_auto_check_in_eligibility")
            .into_inner();

        let updated = svc
            .update_booking(request_with_token(
                bkpb::UpdateBookingRequest {
                    name: created.name.clone(),
                    patch: Some(bkpb::BookingUpdatePatch {
                        remarks: Some("Updated via gRPC".to_string()),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask {
                        paths: vec!["remarks".to_string()],
                    }),
                    request_id: "rm981-bk-upd-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("update_booking")
            .into_inner()
            .booking
            .unwrap();
        assert_eq!(updated.remarks.as_deref(), Some("Updated via gRPC"));

        let checked_in = svc
            .check_in_booking(request_with_token(
                bkpb::CheckInBookingRequest {
                    name: created.name.clone(),
                    guest_update: Some(gpb::Guest {
                        ic_number: Some("A98100001".to_string()),
                        ..Default::default()
                    }),
                    guest_update_mask: Some(prost_types::FieldMask {
                        paths: vec!["ic_number".to_string()],
                    }),
                    request_id: "rm981-bk-checkin-1".to_string(),
                    ..Default::default()
                },
                &token,
            ))
            .await
            .expect("check_in_booking")
            .into_inner()
            .booking
            .unwrap();
        assert_eq!(checked_in.status, "checked_in");

        let timeline = svc
            .list_booking_timeline(request_with_token(
                bkpb::ListBookingTimelineRequest {
                    name: created.name.clone(),
                },
                &token,
            ))
            .await
            .expect("list_booking_timeline")
            .into_inner()
            .entries;
        assert!(!timeline.is_empty());

        let voided = svc
            .void_booking(request_with_token(
                bkpb::VoidBookingRequest {
                    name: created.name.clone(),
                    reason: Some("Equivalence void".to_string()),
                    request_id: "rm981-bk-void-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("void_booking")
            .into_inner();
        assert_eq!(voided.booking, created.name);

        let reactivated = svc
            .reactivate_booking(request_with_token(
                bkpb::ReactivateBookingRequest {
                    name: created.name.clone(),
                    request_id: "rm981-bk-react-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("reactivate_booking")
            .into_inner()
            .booking
            .unwrap();
        assert_ne!(reactivated.status, "voided");

        let denied = svc
            .get_booking_board_summary(request_with_token(
                bkpb::GetBookingBoardSummaryRequest {},
                &denied_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(denied.code(), Code::PermissionDenied);

        teardown(&pool).await;
    }

    #[tokio::test]
    async fn grpc_negative_rbac_currency_room_not_found_and_refund_defaults() {
        let Some((pool, _guard)) = setup_pg_pool().await else {
            return;
        };
        let token = fixtures(&pool).await;

        let guest_actor_id: i64 = 981_009;
        sqlx::query(
            "INSERT INTO users (id, username, email, full_name, user_type, is_active, is_verified) \
             OVERRIDING SYSTEM VALUE VALUES ($1, 'rm981_guest_only', 'rm981-guest-only@hotel.local', 'RM981 Guest Actor', 'guest', true, true) \
             ON CONFLICT (id) DO UPDATE SET user_type = 'guest', is_active = true, is_verified = true",
        )
        .bind(guest_actor_id)
        .execute(&pool)
        .await
        .unwrap();
        let guest_token = session_token(&pool, guest_actor_id).await;

        let room_svc = RoomGrpc::new(pool.clone());
        let room_type_svc = RoomTypeGrpc::new(pool.clone());
        let booking_svc = BookingGrpc::new(pool.clone());
        let ledger_svc = LedgerGrpc::new(pool.clone());
        let payment_svc = PaymentGrpc::new(pool.clone());

        // 1. Negative RBAC: guest token denied on staff RPCs across domains.
        let r_denied = room_svc
            .list_rooms(request_with_token(
                rmpb::ListRoomsRequest::default(),
                &guest_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(r_denied.code(), Code::PermissionDenied);

        let b_denied = booking_svc
            .list_bookings(request_with_token(
                bkpb::ListBookingsRequest::default(),
                &guest_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(b_denied.code(), Code::PermissionDenied);

        let l_denied = ledger_svc
            .list_ledgers(request_with_token(
                lgpb::ListLedgersRequest::default(),
                &guest_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(l_denied.code(), Code::PermissionDenied);

        let p_denied = payment_svc
            .get_payment_calculation(request_with_token(
                pmpb::GetPaymentCalculationRequest {
                    booking: "bookings/1".to_string(),
                },
                &guest_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(p_denied.code(), Code::PermissionDenied);

        // 2. GetRoom on missing and soft-deleted room returns NotFound.
        let missing_room = room_svc
            .get_room(request_with_token(
                rmpb::GetRoomRequest {
                    name: "rooms/99999999".to_string(),
                },
                &token,
            ))
            .await
            .unwrap_err();
        assert_eq!(missing_room.code(), Code::NotFound);

        sqlx::query("UPDATE rooms SET is_active = false WHERE id = $1")
            .bind(ROOM_B)
            .execute(&pool)
            .await
            .unwrap();
        let inactive_room = room_svc
            .get_room(request_with_token(
                rmpb::GetRoomRequest {
                    name: format!("rooms/{ROOM_B}"),
                },
                &token,
            ))
            .await
            .unwrap_err();
        assert_eq!(inactive_room.code(), Code::NotFound);
        sqlx::query("UPDATE rooms SET is_active = true WHERE id = $1")
            .bind(ROOM_B)
            .execute(&pool)
            .await
            .unwrap();

        // 3. Mismatched Money.currency_code rejected with InvalidArgument.
        let bad_cur = room_type_svc
            .create_room_type(request_with_token(
                rmpb::CreateRoomTypeRequest {
                    room_type: Some(rmpb::RoomType {
                        code: "BADCUR981".to_string(),
                        name: "Bad Currency".to_string(),
                        base_price: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                            amount_minor: 10_000,
                            currency_code: "USD".to_string(),
                        }),
                        max_occupancy: 2,
                        ..Default::default()
                    }),
                    request_id: "rm981-bad-cur-1".to_string(),
                },
                &token,
            ))
            .await
            .unwrap_err();
        assert_eq!(bad_cur.code(), Code::InvalidArgument);

        // 4. Empty update_mask rejected with InvalidArgument + RefundDeposit defaults empty method to "cash".
        let today = chrono::Utc::now().date_naive();
        let check_in = (today + chrono::Duration::days(20))
            .format("%Y-%m-%d")
            .to_string();
        let check_out = (today + chrono::Duration::days(22))
            .format("%Y-%m-%d")
            .to_string();
        let booking = booking_svc
            .create_booking(request_with_token(
                bkpb::CreateBookingRequest {
                    input: Some(bkpb::BookingCreateInput {
                        guest: format!("guests/{GUEST_A}"),
                        room: format!("rooms/{ROOM_A}"),
                        check_in_date: check_in,
                        check_out_date: check_out,
                        payment_method: Some("cash".to_string()),
                        payment_status: Some("unpaid".to_string()),
                        deposit_paid: Some(true),
                        deposit_amount: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                            amount_minor: 5_000,
                            currency_code: "MYR".to_string(),
                        }),
                        deposit_payment_method: Some("cash".to_string()),
                        ..Default::default()
                    }),
                    request_id: "rm981-neg-bk-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("create booking for negative & refund_deposit test")
            .into_inner()
            .booking
            .unwrap();

        let empty_mask = booking_svc
            .update_booking(request_with_token(
                bkpb::UpdateBookingRequest {
                    name: booking.name.clone(),
                    patch: Some(bkpb::BookingUpdatePatch {
                        remarks: Some("ignored".to_string()),
                        ..Default::default()
                    }),
                    update_mask: Some(prost_types::FieldMask { paths: vec![] }),
                    request_id: "rm981-empty-mask-1".to_string(),
                },
                &token,
            ))
            .await
            .unwrap_err();
        assert_eq!(empty_mask.code(), Code::InvalidArgument);

        payment_svc
            .record_payment(request_with_token(
                pmpb::RecordPaymentRequest {
                    booking: booking.name.clone(),
                    amount: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                        amount_minor: 5_000,
                        currency_code: "MYR".to_string(),
                    }),
                    payment_method: "cash".to_string(),
                    payment_type: Some("deposit".to_string()),
                    transaction_reference: Some("DEP-981-DEFAULT".to_string()),
                    notes: Some("Deposit held for refund default test".to_string()),
                    payment_date: None,
                    idempotency_key: "rm981-dep-rec-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("record deposit payment");

        let refund_resp = payment_svc
            .refund_deposit(request_with_token(
                pmpb::RefundDepositRequest {
                    booking: booking.name.clone(),
                    amount: Some(hotel_app_be::grpc::pb::hotel::common::v1::Money {
                        amount_minor: 5_000,
                        currency_code: "MYR".to_string(),
                    }),
                    payment_method: String::new(),
                    transaction_reference: None,
                    note: "Empty method defaults to cash".to_string(),
                    request_id: "rm981-refund-default-1".to_string(),
                },
                &token,
            ))
            .await
            .expect("refund_deposit with empty payment_method should default to cash")
            .into_inner();
        let refunded_entry = refund_resp.payment.expect("refund payment entry");
        assert_eq!(refunded_entry.payment_method, "cash");

        cleanup_actor(&pool, guest_actor_id).await;
        teardown(&pool).await;
    }
}
