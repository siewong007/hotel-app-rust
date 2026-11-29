//! Live-PostgreSQL coverage for the online-inventory range read and the
//! tx-scoped bulk write helpers. Skipped without `DATABASE_URL` — the row
//! mapping touches date/numeric columns, so per the repo rules it needs one
//! test that actually fetches from a real database.

use chrono::NaiveDate;
use hotel_app_be::modules::guest_booking::repository::GuestBookingRepository;
use hotel_app_be::modules::rooms::queries::search_rooms_with_dates;
use rust_decimal::Decimal;
use sqlx::PgPool;

const FROM: NaiveDate = match NaiveDate::from_ymd_opt(2036, 1, 5) {
    Some(d) => d,
    None => panic!("bad fixture date"),
};
const TO: NaiveDate = match NaiveDate::from_ymd_opt(2036, 1, 11) {
    Some(d) => d,
    None => panic!("bad fixture date"),
};

#[tokio::test]
async fn range_lists_every_room_type_for_every_date_and_bulk_round_trips() {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("Skipping online inventory range test because DATABASE_URL is not set");
            return;
        }
    };
    let pool = PgPool::connect(&database_url)
        .await
        .expect("connect to test database");

    let room_type_id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM room_types WHERE is_active = true ORDER BY id LIMIT 1")
            .fetch_optional(&pool)
            .await
            .expect("room type query");
    let Some(room_type_id) = room_type_id else {
        eprintln!("Skipping: no active room type seeded");
        return;
    };

    let rows = GuestBookingRepository::list_online_inventory_range(&pool, FROM, TO)
        .await
        .expect("range read");
    assert!(!rows.is_empty());
    let per_type = rows
        .iter()
        .filter(|r| r.room_type_id == room_type_id)
        .count();
    assert_eq!(per_type, 7, "one row per date for the room type");
    assert!(
        rows.iter().all(|r| r.standard_price > Decimal::ZERO),
        "every cell resolves a positive standard rate"
    );
    assert!(
        rows.iter()
            .all(|r| r.stay_date >= FROM && r.stay_date <= TO)
    );

    // Upsert one cell, then reset it — verifies both tx helpers against the
    // real CHECK constraints and leaves no residue behind.
    let mut tx = pool.begin().await.expect("begin");
    GuestBookingRepository::upsert_online_inventory_tx(
        &mut tx,
        room_type_id,
        FROM,
        1,
        true,
        Some(Decimal::new(19995, 2)),
        None,
    )
    .await
    .expect("upsert");
    tx.commit().await.expect("commit upsert");

    let after_upsert = GuestBookingRepository::list_online_inventory_range(&pool, FROM, FROM)
        .await
        .expect("refetch")
        .into_iter()
        .find(|r| r.room_type_id == room_type_id)
        .expect("row exists");
    assert!(after_upsert.is_override);
    assert_eq!(after_upsert.custom_price, Some(Decimal::new(19995, 2)));
    assert_eq!(after_upsert.walk_in_reserved_rooms, 1);

    let mut tx = pool.begin().await.expect("begin delete");
    GuestBookingRepository::delete_online_inventory_tx(&mut tx, room_type_id, FROM)
        .await
        .expect("delete");
    tx.commit().await.expect("commit delete");

    let after_reset = GuestBookingRepository::list_online_inventory_range(&pool, FROM, FROM)
        .await
        .expect("refetch after reset")
        .into_iter()
        .find(|r| r.room_type_id == room_type_id)
        .expect("row still listed");
    assert!(!after_reset.is_override);
    assert_eq!(after_reset.custom_price, None);
    assert_eq!(after_reset.walk_in_reserved_rooms, 0);
}

#[tokio::test]
async fn same_day_booking_blocks_all_room_availability_paths() {
    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("Skipping same-day availability test because DATABASE_URL is not set");
            return;
        }
    };
    let pool = PgPool::connect(&database_url)
        .await
        .expect("connect to test database");
    let suffix = chrono::Utc::now().timestamp_micros();
    let room_type_id: i64 = sqlx::query_scalar(
        "INSERT INTO room_types (code, name, base_price, max_occupancy) \
         VALUES ($1, $2, 100.00, 2) RETURNING id",
    )
    .bind(format!("OH{suffix}"))
    .bind(format!("Overlap Hourly {suffix}"))
    .fetch_one(&pool)
    .await
    .expect("insert room type");
    let room_id: i64 = sqlx::query_scalar(
        "INSERT INTO rooms (room_number, room_type_id, status, is_active) \
         VALUES ($1, $2, 'available', true) RETURNING id",
    )
    .bind(format!("OH-{suffix}"))
    .bind(room_type_id)
    .fetch_one(&pool)
    .await
    .expect("insert room");
    let guest_id: i64 = sqlx::query_scalar(
        "INSERT INTO guests (nick_name, email, ic_number) VALUES ($1, $2, 'A1234567') RETURNING id",
    )
    .bind(format!("Overlap Hourly {suffix}"))
    .bind(format!("overlap-hourly-{suffix}@example.com"))
    .fetch_one(&pool)
    .await
    .expect("insert guest");
    let booking_id: i64 = sqlx::query_scalar(
        "INSERT INTO bookings (booking_number, guest_id, room_id, check_in_date, check_out_date, \
             room_rate, subtotal, total_amount, status, payment_status, currency) \
         VALUES ($1, $2, $3, $4, $4, 100.00, 100.00, 100.00, 'confirmed', 'unpaid', 'MYR') \
         RETURNING id",
    )
    .bind(format!("OH-BK-{suffix}"))
    .bind(guest_id)
    .bind(room_id)
    .bind(FROM)
    .fetch_one(&pool)
    .await
    .expect("insert same-day booking");

    let online = GuestBookingRepository::list_online_inventory_range(&pool, FROM, FROM)
        .await
        .expect("read online availability")
        .into_iter()
        .find(|row| row.room_type_id == room_type_id)
        .expect("room type is listed");
    let guest_inventory = GuestBookingRepository::list_inventory(&pool, FROM, TO, 1)
        .await
        .expect("read guest inventory");
    let staff_rooms = search_rooms_with_dates(&pool, FROM, TO, None, None, None)
        .await
        .expect("read staff room availability");

    let mut reserve_tx = pool
        .begin()
        .await
        .expect("begin availability reservation check");
    let reserve_result = GuestBookingRepository::ensure_online_room_available_tx(
        &mut reserve_tx,
        room_type_id,
        FROM,
        TO,
    )
    .await;
    reserve_tx
        .rollback()
        .await
        .expect("rollback reservation check");

    let mut allocate_tx = pool.begin().await.expect("begin room allocation check");
    let allocation_result =
        GuestBookingRepository::allocate_room_tx(&mut allocate_tx, room_type_id, FROM, TO, None)
            .await;
    allocate_tx
        .rollback()
        .await
        .expect("rollback room allocation check");

    sqlx::query("DELETE FROM bookings WHERE id = $1")
        .bind(booking_id)
        .execute(&pool)
        .await
        .expect("delete synthetic booking");
    sqlx::query("DELETE FROM room_status_change_log WHERE room_id = $1")
        .bind(room_id)
        .execute(&pool)
        .await
        .ok();
    sqlx::query("DELETE FROM rooms WHERE id = $1")
        .bind(room_id)
        .execute(&pool)
        .await
        .expect("delete synthetic room");
    sqlx::query("DELETE FROM guests WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await
        .expect("delete synthetic guest");
    sqlx::query("DELETE FROM room_types WHERE id = $1")
        .bind(room_type_id)
        .execute(&pool)
        .await
        .expect("delete synthetic room type");

    assert_eq!(online.physical_available_rooms, 0);
    assert!(
        !guest_inventory.iter().any(|row| row.id == room_type_id),
        "sold-out room type should not be listed for the stay"
    );
    assert!(
        !staff_rooms.iter().any(|room| room.id == room_id),
        "staff room search should not report a same-day occupied room as available"
    );
    assert!(
        reserve_result.is_err(),
        "online reservation preflight must see overlap"
    );
    assert!(
        allocation_result.is_err(),
        "room allocator must see overlap"
    );
}
