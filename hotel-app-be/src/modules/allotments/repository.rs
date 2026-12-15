use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::Row;

use super::models::{AllotmentListQuery, AllotmentSummary, RoomAllotment};
use crate::core::db::{DbPool, DbRow, DbTransaction, opt_decimal_to_db};
use crate::core::error::ApiError;
use crate::core::sql_compat::current_timestamp;
use crate::models::row_mappers::get_opt_decimal;
use crate::param;
use crate::utils::sanitization::Sanitizer;

const ALLOTMENT_SELECT: &str = r#"
    SELECT a.id, a.allotment_code, a.name, a.company_id, c.company_name,
           a.room_type_id, rt.name AS room_type_name, rt.code AS room_type_code,
           a.start_date, a.end_date, a.rooms_blocked, a.rooms_picked_up,
           GREATEST(a.rooms_blocked - a.rooms_picked_up, 0) AS rooms_remaining,
           a.cutoff_date, a.negotiated_rate, a.status, a.contact_name,
           a.contact_email, a.notes, a.created_by, a.created_at, a.updated_at
    FROM room_allotments a
    JOIN room_types rt ON rt.id = a.room_type_id
    LEFT JOIN companies c ON c.id = a.company_id
"#;

fn req_ts(row: &DbRow, col: &str) -> DateTime<Utc> {
    row.try_get(col).unwrap_or_else(|_| Utc::now())
}

fn allotment_from_row(row: &DbRow) -> RoomAllotment {
    RoomAllotment {
        id: row.try_get("id").unwrap_or_default(),
        allotment_code: row.try_get("allotment_code").unwrap_or_default(),
        name: row.try_get("name").unwrap_or_default(),
        company_id: row.try_get("company_id").ok().flatten(),
        company_name: row.try_get("company_name").ok().flatten(),
        room_type_id: row.try_get("room_type_id").unwrap_or_default(),
        room_type_name: row.try_get("room_type_name").ok().flatten(),
        room_type_code: row.try_get("room_type_code").ok().flatten(),
        start_date: row
            .try_get("start_date")
            .unwrap_or_else(|_| Utc::now().date_naive()),
        end_date: row
            .try_get("end_date")
            .unwrap_or_else(|_| Utc::now().date_naive()),
        rooms_blocked: row.try_get("rooms_blocked").unwrap_or(0),
        rooms_picked_up: row.try_get("rooms_picked_up").unwrap_or(0),
        rooms_remaining: row.try_get("rooms_remaining").unwrap_or(0),
        cutoff_date: row
            .try_get("cutoff_date")
            .unwrap_or_else(|_| Utc::now().date_naive()),
        negotiated_rate: get_opt_decimal(row, "negotiated_rate"),
        status: row.try_get("status").unwrap_or_default(),
        contact_name: row.try_get("contact_name").ok().flatten(),
        contact_email: row.try_get("contact_email").ok().flatten(),
        notes: row.try_get("notes").ok().flatten(),
        created_by: row.try_get("created_by").ok().flatten(),
        created_at: req_ts(row, "created_at"),
        updated_at: req_ts(row, "updated_at"),
    }
}

pub struct InsertAllotmentParams<'a> {
    pub allotment_code: &'a str,
    pub name: &'a str,
    pub company_id: Option<i64>,
    pub room_type_id: i64,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub rooms_blocked: i32,
    pub cutoff_date: NaiveDate,
    pub negotiated_rate: Option<Decimal>,
    pub contact_name: Option<&'a str>,
    pub contact_email: Option<&'a str>,
    pub notes: Option<&'a str>,
    pub created_by: i64,
}

pub struct UpdateAllotmentParams<'a> {
    pub name: &'a str,
    pub company_id: Option<i64>,
    pub room_type_id: i64,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub rooms_blocked: i32,
    pub cutoff_date: NaiveDate,
    pub negotiated_rate: Option<Decimal>,
    pub status: &'a str,
    pub contact_name: Option<&'a str>,
    pub contact_email: Option<&'a str>,
    pub notes: Option<&'a str>,
}

pub struct AllotmentsRepository;

impl AllotmentsRepository {
    pub async fn room_type_exists(pool: &DbPool, room_type_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM room_types WHERE id = $1)")
            .bind(room_type_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn company_exists(pool: &DbPool, company_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM companies WHERE id = $1)")
            .bind(company_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn code_exists(pool: &DbPool, code: &str) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM room_allotments WHERE allotment_code = $1)",
        )
        .bind(code)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn list(
        pool: &DbPool,
        query: &AllotmentListQuery,
    ) -> Result<Vec<RoomAllotment>, ApiError> {
        let search_like = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", Sanitizer::escape_like_pattern(s)));

        let sql = format!(
            "{ALLOTMENT_SELECT}
             WHERE ({p1}::text IS NULL OR a.status = {p1})
               AND ({p2}::bigint IS NULL OR a.company_id = {p2})
               AND ({p3}::bigint IS NULL OR a.room_type_id = {p3})
               AND ({p4}::text IS NULL OR a.allotment_code ILIKE {p4} ESCAPE '\\' OR a.name ILIKE {p4} ESCAPE '\\')
             ORDER BY a.start_date ASC, a.id DESC",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(query.status.as_deref())
            .bind(query.company_id)
            .bind(query.room_type_id)
            .bind(search_like.as_deref())
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(allotment_from_row).collect())
    }

    pub async fn summary(pool: &DbPool, today: NaiveDate) -> Result<AllotmentSummary, ApiError> {
        let cutoff_horizon = today + chrono::Duration::days(7);
        let sql = format!(
            "SELECT COUNT(*)::bigint AS total_allotments,
                    COUNT(*) FILTER (WHERE status = 'active')::bigint AS active_allotments,
                    COUNT(*) FILTER (WHERE status = 'released')::bigint AS released_allotments,
                    COALESCE(SUM(rooms_blocked) FILTER (WHERE status = 'active'), 0)::bigint AS total_rooms_blocked,
                    COALESCE(SUM(rooms_picked_up) FILTER (WHERE status = 'active'), 0)::bigint AS total_rooms_picked_up,
                    COALESCE(SUM(GREATEST(rooms_blocked - rooms_picked_up, 0)) FILTER (WHERE status = 'active'), 0)::bigint AS total_rooms_remaining,
                    COUNT(*) FILTER (WHERE status = 'active' AND cutoff_date >= {p1} AND cutoff_date <= {p2})::bigint AS upcoming_cutoffs
             FROM room_allotments",
            p1 = param!(1),
            p2 = param!(2),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(today)
            .bind(cutoff_horizon)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

        Ok(AllotmentSummary {
            total_allotments: row.try_get("total_allotments").unwrap_or(0),
            active_allotments: row.try_get("active_allotments").unwrap_or(0),
            released_allotments: row.try_get("released_allotments").unwrap_or(0),
            total_rooms_blocked: row.try_get("total_rooms_blocked").unwrap_or(0),
            total_rooms_picked_up: row.try_get("total_rooms_picked_up").unwrap_or(0),
            total_rooms_remaining: row.try_get("total_rooms_remaining").unwrap_or(0),
            upcoming_cutoffs: row.try_get("upcoming_cutoffs").unwrap_or(0),
        })
    }

    pub async fn find_by_id(pool: &DbPool, id: i64) -> Result<Option<RoomAllotment>, ApiError> {
        let sql = format!("{ALLOTMENT_SELECT} WHERE a.id = {}", param!(1));
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(allotment_from_row))
    }

    pub async fn insert_tx(
        tx: &mut DbTransaction<'_>,
        params: InsertAllotmentParams<'_>,
    ) -> Result<i64, ApiError> {
        let sql = format!(
            "INSERT INTO room_allotments
                (allotment_code, name, company_id, room_type_id, start_date, end_date,
                 rooms_blocked, rooms_picked_up, cutoff_date, negotiated_rate, status,
                 contact_name, contact_email, notes, created_by)
             VALUES ({}, {}, {}, {}, {}, {}, {}, 0, {}, {}, 'active', {}, {}, {}, {})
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
            .bind(params.allotment_code)
            .bind(params.name)
            .bind(params.company_id)
            .bind(params.room_type_id)
            .bind(params.start_date)
            .bind(params.end_date)
            .bind(params.rooms_blocked)
            .bind(params.cutoff_date)
            .bind(opt_decimal_to_db(params.negotiated_rate))
            .bind(params.contact_name)
            .bind(params.contact_email)
            .bind(params.notes)
            .bind(params.created_by)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn update_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        params: UpdateAllotmentParams<'_>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE room_allotments
             SET name = {}, company_id = {}, room_type_id = {}, start_date = {}, end_date = {},
                 rooms_blocked = {}, cutoff_date = {}, negotiated_rate = {}, status = {},
                 contact_name = {}, contact_email = {}, notes = {}, updated_at = {}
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
            .bind(params.name)
            .bind(params.company_id)
            .bind(params.room_type_id)
            .bind(params.start_date)
            .bind(params.end_date)
            .bind(params.rooms_blocked)
            .bind(params.cutoff_date)
            .bind(opt_decimal_to_db(params.negotiated_rate))
            .bind(params.status)
            .bind(params.contact_name)
            .bind(params.contact_email)
            .bind(params.notes)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    /// Atomically increments `rooms_picked_up` only while `status = 'active'`
    /// and `rooms_picked_up + delta <= rooms_blocked`.
    pub async fn pickup_atomic_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        delta: i32,
    ) -> Result<Option<(i32, i32)>, ApiError> {
        let sql = format!(
            "UPDATE room_allotments
             SET rooms_picked_up = rooms_picked_up + {p2},
                 updated_at = {ts}
             WHERE id = {p1}
               AND status = 'active'
               AND rooms_picked_up + {p2} <= rooms_blocked
             RETURNING rooms_picked_up, rooms_blocked",
            ts = current_timestamp(),
            p1 = param!(1),
            p2 = param!(2),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .bind(delta)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(row.map(|r| (r.get("rooms_picked_up"), r.get("rooms_blocked"))))
    }

    pub async fn release_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE room_allotments
             SET status = 'released', updated_at = {}
             WHERE id = {}",
            current_timestamp(),
            param!(1),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let sql = format!("DELETE FROM room_allotments WHERE id = {}", param!(1));
        let res = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }
}
