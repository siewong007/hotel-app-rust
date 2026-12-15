use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::Row;

use super::models::{WaitlistEntry, WaitlistListQuery, WaitlistMatch};
use crate::core::db::{DbPool, DbRow, DbTransaction, opt_decimal_to_db};
use crate::core::error::ApiError;
use crate::core::sql_compat::current_timestamp;
use crate::models::row_mappers::get_opt_decimal;
use crate::param;
use crate::utils::sanitization::Sanitizer;

const ACTIVE_BOOKING_STATUSES: &str = "'confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary'";

const WAITLIST_SELECT: &str = r#"
    SELECT w.id, w.guest_id, w.guest_name, w.guest_email, w.guest_phone,
           w.room_type_id, rt.name AS room_type_name, rt.code AS room_type_code,
           w.check_in_date, w.check_out_date, w.adults, w.children,
           w.max_rate, w.priority, w.status, w.notes, w.converted_booking_id,
           w.notified_at, w.created_by, w.created_at, w.updated_at
    FROM booking_waitlist w
    JOIN room_types rt ON rt.id = w.room_type_id
"#;

fn opt_ts(row: &DbRow, col: &str) -> Option<DateTime<Utc>> {
    row.try_get::<Option<DateTime<Utc>>, _>(col).ok().flatten()
}

fn req_ts(row: &DbRow, col: &str) -> DateTime<Utc> {
    row.try_get(col).unwrap_or_else(|_| Utc::now())
}

fn entry_from_row(row: &DbRow) -> WaitlistEntry {
    WaitlistEntry {
        id: row.try_get("id").unwrap_or_default(),
        guest_id: row.try_get("guest_id").ok().flatten(),
        guest_name: row.try_get("guest_name").unwrap_or_default(),
        guest_email: row.try_get("guest_email").ok().flatten(),
        guest_phone: row.try_get("guest_phone").ok().flatten(),
        room_type_id: row.try_get("room_type_id").unwrap_or_default(),
        room_type_name: row.try_get("room_type_name").ok().flatten(),
        room_type_code: row.try_get("room_type_code").ok().flatten(),
        check_in_date: row
            .try_get("check_in_date")
            .unwrap_or_else(|_| Utc::now().date_naive()),
        check_out_date: row
            .try_get("check_out_date")
            .unwrap_or_else(|_| Utc::now().date_naive()),
        adults: row.try_get("adults").unwrap_or(1),
        children: row.try_get("children").unwrap_or(0),
        max_rate: get_opt_decimal(row, "max_rate"),
        priority: row.try_get("priority").unwrap_or(0),
        status: row.try_get("status").unwrap_or_default(),
        notes: row.try_get("notes").ok().flatten(),
        converted_booking_id: row.try_get("converted_booking_id").ok().flatten(),
        notified_at: opt_ts(row, "notified_at"),
        created_by: row.try_get("created_by").ok().flatten(),
        created_at: req_ts(row, "created_at"),
        updated_at: req_ts(row, "updated_at"),
    }
}

pub struct InsertWaitlistParams<'a> {
    pub guest_id: Option<i64>,
    pub guest_name: &'a str,
    pub guest_email: Option<&'a str>,
    pub guest_phone: Option<&'a str>,
    pub room_type_id: i64,
    pub check_in_date: NaiveDate,
    pub check_out_date: NaiveDate,
    pub adults: i32,
    pub children: i32,
    pub max_rate: Option<Decimal>,
    pub priority: i32,
    pub notes: Option<&'a str>,
    pub created_by: i64,
}

pub struct UpdateWaitlistParams<'a> {
    pub guest_name: &'a str,
    pub guest_email: Option<&'a str>,
    pub guest_phone: Option<&'a str>,
    pub room_type_id: i64,
    pub check_in_date: NaiveDate,
    pub check_out_date: NaiveDate,
    pub adults: i32,
    pub children: i32,
    pub max_rate: Option<Decimal>,
    pub priority: i32,
    pub status: &'a str,
    pub notes: Option<&'a str>,
}

pub struct WaitlistRepository;

impl WaitlistRepository {
    pub async fn room_type_exists(pool: &DbPool, room_type_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM room_types WHERE id = $1)")
            .bind(room_type_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn guest_exists(pool: &DbPool, guest_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM guests WHERE id = $1)")
            .bind(guest_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn booking_exists(pool: &DbPool, booking_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM bookings WHERE id = $1)")
            .bind(booking_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn list(
        pool: &DbPool,
        query: &WaitlistListQuery,
    ) -> Result<Vec<WaitlistEntry>, ApiError> {
        let search_like = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", Sanitizer::escape_like_pattern(s)));

        let sql = format!(
            "{WAITLIST_SELECT}
             WHERE ({p1}::text IS NULL OR w.status = {p1})
               AND ({p2}::bigint IS NULL OR w.room_type_id = {p2})
               AND ({p3}::date IS NULL OR w.check_in_date >= {p3})
               AND ({p4}::date IS NULL OR w.check_in_date <= {p4})
               AND ({p5}::text IS NULL OR w.guest_name ILIKE {p5} ESCAPE '\\' OR COALESCE(w.guest_email, '') ILIKE {p5} ESCAPE '\\')
             ORDER BY w.priority DESC, w.created_at ASC, w.id ASC",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
            p5 = param!(5),
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(query.status.as_deref())
            .bind(query.room_type_id)
            .bind(query.check_in_from)
            .bind(query.check_in_to)
            .bind(search_like.as_deref())
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(entry_from_row).collect())
    }

    pub async fn find_by_id(pool: &DbPool, id: i64) -> Result<Option<WaitlistEntry>, ApiError> {
        let sql = format!("{WAITLIST_SELECT} WHERE w.id = {}", param!(1));
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(entry_from_row))
    }

    pub async fn insert_tx(
        tx: &mut DbTransaction<'_>,
        params: InsertWaitlistParams<'_>,
    ) -> Result<i64, ApiError> {
        let sql = format!(
            "INSERT INTO booking_waitlist
                (guest_id, guest_name, guest_email, guest_phone, room_type_id,
                 check_in_date, check_out_date, adults, children, max_rate, priority,
                 status, notes, created_by)
             VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, 'waiting', {}, {})
             RETURNING id",
            param!(1),
            param!(2),
            param!(3),
            param!(4),
            param!(5),
            param!(6),
            param!(7),
            param!(8),
            param!(9),
            param!(10),
            param!(11),
            param!(12),
            param!(13),
        );
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*sql))
            .bind(params.guest_id)
            .bind(params.guest_name)
            .bind(params.guest_email)
            .bind(params.guest_phone)
            .bind(params.room_type_id)
            .bind(params.check_in_date)
            .bind(params.check_out_date)
            .bind(params.adults)
            .bind(params.children)
            .bind(opt_decimal_to_db(params.max_rate))
            .bind(params.priority)
            .bind(params.notes)
            .bind(params.created_by)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn update_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        params: UpdateWaitlistParams<'_>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE booking_waitlist
             SET guest_name = {}, guest_email = {}, guest_phone = {}, room_type_id = {},
                 check_in_date = {}, check_out_date = {}, adults = {}, children = {},
                 max_rate = {}, priority = {}, status = {}, notes = {}, updated_at = {}
             WHERE id = {}",
            param!(1),
            param!(2),
            param!(3),
            param!(4),
            param!(5),
            param!(6),
            param!(7),
            param!(8),
            param!(9),
            param!(10),
            param!(11),
            param!(12),
            current_timestamp(),
            param!(13),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(params.guest_name)
            .bind(params.guest_email)
            .bind(params.guest_phone)
            .bind(params.room_type_id)
            .bind(params.check_in_date)
            .bind(params.check_out_date)
            .bind(params.adults)
            .bind(params.children)
            .bind(opt_decimal_to_db(params.max_rate))
            .bind(params.priority)
            .bind(params.status)
            .bind(params.notes)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let sql = format!("DELETE FROM booking_waitlist WHERE id = {}", param!(1));
        let res = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn mark_notified_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        notes: Option<&str>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE booking_waitlist
             SET status = 'notified',
                 notified_at = {ts},
                 notes = COALESCE({p1}, notes),
                 updated_at = {ts}
             WHERE id = {p2}",
            ts = current_timestamp(),
            p1 = param!(1),
            p2 = param!(2),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(notes)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn mark_converted_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        converted_booking_id: Option<i64>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE booking_waitlist
             SET status = 'converted',
                 converted_booking_id = COALESCE({p1}, converted_booking_id),
                 updated_at = {ts}
             WHERE id = {p2}",
            ts = current_timestamp(),
            p1 = param!(1),
            p2 = param!(2),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(converted_booking_id)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    /// Finds `'waiting'` waitlist entries whose requested room_type and stay
    /// dates now have > 0 physical rooms free of active bookings and active `room_blocks`.
    pub async fn list_matches(pool: &DbPool) -> Result<Vec<WaitlistMatch>, ApiError> {
        let sql = format!(
            "SELECT w.id, w.guest_id, w.guest_name, w.guest_email, w.guest_phone,
                    w.room_type_id, rt.name AS room_type_name, rt.code AS room_type_code,
                    w.check_in_date, w.check_out_date, w.adults, w.children,
                    w.max_rate, w.priority, w.status, w.notes, w.converted_booking_id,
                    w.notified_at, w.created_by, w.created_at, w.updated_at,
                    avail.available_rooms
             FROM booking_waitlist w
             JOIN room_types rt ON rt.id = w.room_type_id
             CROSS JOIN LATERAL (
                 SELECT COUNT(r.id)::bigint AS available_rooms
                 FROM rooms r
                 WHERE r.room_type_id = w.room_type_id
                   AND r.is_active = true
                   AND COALESCE(r.status, 'available') NOT IN ('maintenance', 'out_of_order')
                   AND NOT EXISTS (
                       SELECT 1 FROM bookings b
                       WHERE b.room_id = r.id
                         AND b.status IN ({ACTIVE_BOOKING_STATUSES})
                         AND daterange(b.check_in_date, GREATEST(b.check_out_date, b.check_in_date + 1), '[)')
                             && daterange(w.check_in_date, w.check_out_date, '[)')
                   )
                   AND NOT EXISTS (
                       SELECT 1 FROM room_blocks rb
                       WHERE rb.room_id = r.id
                         AND rb.status = 'active'
                         AND daterange(rb.start_date, rb.end_date + 1, '[)')
                             && daterange(w.check_in_date, w.check_out_date, '[)')
                   )
             ) avail
             WHERE w.status = 'waiting'
               AND avail.available_rooms > 0
             ORDER BY w.priority DESC, w.check_in_date ASC, w.created_at ASC, w.id ASC"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        Ok(rows
            .iter()
            .map(|row| WaitlistMatch {
                entry: entry_from_row(row),
                available_rooms: row.try_get("available_rooms").unwrap_or(0),
            })
            .collect())
    }
}
