use chrono::{DateTime, NaiveDate, Utc};
use sqlx::Row;

use super::models::{
    ExportCalendarItem, IcalConflictItem, IcalExternalEvent, IcalFeed, IcalFeedListQuery,
    ParsedIcsEvent,
};
use crate::core::db::{DbPool, DbRow, DbTransaction};
use crate::core::error::ApiError;
use crate::core::sql_compat::current_timestamp;
use crate::models::row_mappers::get_bool;
use crate::param;

const ACTIVE_BOOKING_STATUSES: &str = "'confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary'";

const FEED_SELECT: &str = r#"
    SELECT f.id, f.room_id, r.room_number, f.room_type_id, rt.name AS room_type_name,
           f.channel_id, bc.name AS channel_name, f.name, f.direction, f.external_url,
           f.is_active, f.last_synced_at, f.last_sync_status, f.last_sync_error,
           f.created_by, f.created_at, f.updated_at
    FROM ical_feeds f
    LEFT JOIN rooms r ON r.id = f.room_id
    LEFT JOIN room_types rt ON rt.id = f.room_type_id
    LEFT JOIN booking_channels bc ON bc.id = f.channel_id
"#;

fn opt_ts(row: &DbRow, col: &str) -> Option<DateTime<Utc>> {
    row.try_get::<Option<DateTime<Utc>>, _>(col).ok().flatten()
}

fn req_ts(row: &DbRow, col: &str) -> DateTime<Utc> {
    row.try_get(col).unwrap_or_else(|_| Utc::now())
}

fn feed_from_row(row: &DbRow) -> IcalFeed {
    IcalFeed {
        id: row.try_get("id").unwrap_or_default(),
        room_id: row.try_get("room_id").ok().flatten(),
        room_number: row.try_get("room_number").ok().flatten(),
        room_type_id: row.try_get("room_type_id").ok().flatten(),
        room_type_name: row.try_get("room_type_name").ok().flatten(),
        channel_id: row.try_get("channel_id").ok().flatten(),
        channel_name: row.try_get("channel_name").ok().flatten(),
        name: row.try_get("name").unwrap_or_default(),
        direction: row.try_get("direction").unwrap_or_default(),
        external_url: row.try_get("external_url").ok().flatten(),
        is_active: get_bool(row, "is_active"),
        last_synced_at: opt_ts(row, "last_synced_at"),
        last_sync_status: row.try_get("last_sync_status").ok().flatten(),
        last_sync_error: row.try_get("last_sync_error").ok().flatten(),
        created_by: row.try_get("created_by").ok().flatten(),
        created_at: req_ts(row, "created_at"),
        updated_at: req_ts(row, "updated_at"),
    }
}

fn event_from_row(row: &DbRow) -> IcalExternalEvent {
    IcalExternalEvent {
        id: row.try_get("id").unwrap_or_default(),
        feed_id: row.try_get("feed_id").unwrap_or_default(),
        external_uid: row.try_get("external_uid").unwrap_or_default(),
        summary: row.try_get("summary").ok().flatten(),
        start_date: row
            .try_get("start_date")
            .unwrap_or_else(|_| Utc::now().date_naive()),
        end_date: row
            .try_get("end_date")
            .unwrap_or_else(|_| Utc::now().date_naive()),
        has_conflict: get_bool(row, "has_conflict"),
        conflict_booking_id: row.try_get("conflict_booking_id").ok().flatten(),
        raw_status: row.try_get("raw_status").ok().flatten(),
        synced_at: req_ts(row, "synced_at"),
    }
}

pub struct CreateFeedParams<'a> {
    pub room_id: Option<i64>,
    pub room_type_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub name: &'a str,
    pub direction: &'a str,
    pub export_token_hash: Option<&'a str>,
    pub external_url: Option<&'a str>,
    pub is_active: bool,
    pub created_by: i64,
}

pub struct UpdateFeedParams<'a> {
    pub name: &'a str,
    pub room_id: Option<i64>,
    pub room_type_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub external_url: Option<&'a str>,
    pub is_active: bool,
}

pub struct IcalRepository;

impl IcalRepository {
    pub async fn room_exists(pool: &DbPool, room_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM rooms WHERE id = $1)")
            .bind(room_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn room_type_exists(pool: &DbPool, room_type_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM room_types WHERE id = $1)")
            .bind(room_type_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn channel_exists(pool: &DbPool, channel_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM booking_channels WHERE id = $1)")
            .bind(channel_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn list_feeds(
        pool: &DbPool,
        query: &IcalFeedListQuery,
    ) -> Result<Vec<IcalFeed>, ApiError> {
        let sql = format!(
            "{FEED_SELECT}
             WHERE ({p1}::text IS NULL OR f.direction = {p1})
               AND ({p2}::bigint IS NULL OR f.room_id = {p2})
               AND ({p3}::bigint IS NULL OR f.room_type_id = {p3})
               AND ({p4}::boolean IS NULL OR f.is_active = {p4})
             ORDER BY f.created_at DESC, f.id DESC",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(query.direction.as_deref())
            .bind(query.room_id)
            .bind(query.room_type_id)
            .bind(query.is_active)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(feed_from_row).collect())
    }

    pub async fn find_feed_by_id(pool: &DbPool, id: i64) -> Result<Option<IcalFeed>, ApiError> {
        let sql = format!("{FEED_SELECT} WHERE f.id = {}", param!(1));
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(feed_from_row))
    }

    pub async fn find_active_export_feed_by_hash(
        pool: &DbPool,
        token_hash: &str,
    ) -> Result<Option<IcalFeed>, ApiError> {
        let sql = format!(
            "{FEED_SELECT} WHERE f.export_token_hash = {} AND f.direction = 'export' AND f.is_active = true",
            param!(1)
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(token_hash)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(feed_from_row))
    }

    pub async fn insert_feed_tx(
        tx: &mut DbTransaction<'_>,
        params: CreateFeedParams<'_>,
    ) -> Result<i64, ApiError> {
        let sql = format!(
            "INSERT INTO ical_feeds
                (room_id, room_type_id, channel_id, name, direction, export_token_hash, external_url, is_active, created_by)
             VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {})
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
        );
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*sql))
            .bind(params.room_id)
            .bind(params.room_type_id)
            .bind(params.channel_id)
            .bind(params.name)
            .bind(params.direction)
            .bind(params.export_token_hash)
            .bind(params.external_url)
            .bind(params.is_active)
            .bind(params.created_by)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn update_feed_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        params: UpdateFeedParams<'_>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE ical_feeds
             SET name = {}, room_id = {}, room_type_id = {}, channel_id = {},
                 external_url = {}, is_active = {}, updated_at = {}
             WHERE id = {}",
            param!(1),
            param!(2),
            param!(3),
            param!(4),
            param!(5),
            param!(6),
            current_timestamp(),
            param!(7),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(params.name)
            .bind(params.room_id)
            .bind(params.room_type_id)
            .bind(params.channel_id)
            .bind(params.external_url)
            .bind(params.is_active)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_feed_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let sql = format!("DELETE FROM ical_feeds WHERE id = {}", param!(1));
        let res = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn list_export_items(
        pool: &DbPool,
        room_id: Option<i64>,
        room_type_id: Option<i64>,
    ) -> Result<Vec<ExportCalendarItem>, ApiError> {
        let bookings_sql = format!(
            "SELECT b.id, b.booking_number, b.check_in_date, b.check_out_date, r.room_number
             FROM bookings b
             JOIN rooms r ON r.id = b.room_id
             WHERE b.status IN ({ACTIVE_BOOKING_STATUSES})
               AND ({p1}::bigint IS NULL OR b.room_id = {p1})
               AND ({p1}::bigint IS NOT NULL OR {p2}::bigint IS NULL OR r.room_type_id = {p2})
             ORDER BY b.check_in_date ASC, b.id ASC",
            p1 = param!(1),
            p2 = param!(2),
        );
        let booking_rows = sqlx::query(sqlx::AssertSqlSafe(&*bookings_sql))
            .bind(room_id)
            .bind(room_type_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        let mut items = Vec::with_capacity(booking_rows.len());
        for row in booking_rows {
            let id: i64 = row.try_get("id").unwrap_or_default();
            let booking_number: String = row.try_get("booking_number").unwrap_or_default();
            let room_number: String = row.try_get("room_number").unwrap_or_default();
            let check_in: NaiveDate = row
                .try_get("check_in_date")
                .unwrap_or_else(|_| Utc::now().date_naive());
            let check_out: NaiveDate = row
                .try_get("check_out_date")
                .unwrap_or_else(|_| Utc::now().date_naive());
            items.push(ExportCalendarItem {
                uid: format!("booking-{id}@hotel-pms"),
                start_date: check_in,
                end_date: check_out,
                summary: format!("Reserved - Room {room_number} ({booking_number})"),
            });
        }

        let blocks_sql = format!(
            "SELECT rb.id, rb.block_type, rb.start_date, rb.end_date, r.room_number
             FROM room_blocks rb
             JOIN rooms r ON r.id = rb.room_id
             WHERE rb.status = 'active'
               AND ({p1}::bigint IS NULL OR rb.room_id = {p1})
               AND ({p1}::bigint IS NOT NULL OR {p2}::bigint IS NULL OR r.room_type_id = {p2})
             ORDER BY rb.start_date ASC, rb.id ASC",
            p1 = param!(1),
            p2 = param!(2),
        );
        let block_rows = sqlx::query(sqlx::AssertSqlSafe(&*blocks_sql))
            .bind(room_id)
            .bind(room_type_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        for row in block_rows {
            let id: i64 = row.try_get("id").unwrap_or_default();
            let block_type: String = row.try_get("block_type").unwrap_or_default();
            let room_number: String = row.try_get("room_number").unwrap_or_default();
            let start_date: NaiveDate = row
                .try_get("start_date")
                .unwrap_or_else(|_| Utc::now().date_naive());
            let end_date_inclusive: NaiveDate = row
                .try_get("end_date")
                .unwrap_or_else(|_| Utc::now().date_naive());
            // room_blocks.end_date is inclusive, while RFC 5545 DTEND;VALUE=DATE is exclusive.
            let exclusive_end = end_date_inclusive.succ_opt().unwrap_or(end_date_inclusive);
            items.push(ExportCalendarItem {
                uid: format!("room-block-{id}@hotel-pms"),
                start_date,
                end_date: exclusive_end,
                summary: format!("Blocked ({block_type}) - Room {room_number}"),
            });
        }

        Ok(items)
    }

    pub async fn find_conflicting_booking_id_tx(
        tx: &mut DbTransaction<'_>,
        room_id: Option<i64>,
        room_type_id: Option<i64>,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<Option<i64>, ApiError> {
        let sql = format!(
            "SELECT b.id
             FROM bookings b
             JOIN rooms r ON r.id = b.room_id
             WHERE b.status IN ({ACTIVE_BOOKING_STATUSES})
               AND ({p1}::bigint IS NULL OR b.room_id = {p1})
               AND ({p1}::bigint IS NOT NULL OR {p2}::bigint IS NULL OR r.room_type_id = {p2})
               AND daterange(b.check_in_date, GREATEST(b.check_out_date, b.check_in_date + 1), '[)')
                   && daterange({p3}::date, GREATEST({p4}::date, {p3}::date + 1), '[)')
             ORDER BY b.check_in_date ASC, b.id ASC
             LIMIT 1",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
        );
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*sql))
            .bind(room_id)
            .bind(room_type_id)
            .bind(start_date)
            .bind(end_date)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn upsert_external_event_tx(
        tx: &mut DbTransaction<'_>,
        feed_id: i64,
        event: &ParsedIcsEvent,
        has_conflict: bool,
        conflict_booking_id: Option<i64>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "INSERT INTO ical_external_events
                (feed_id, external_uid, summary, start_date, end_date, has_conflict, conflict_booking_id, raw_status, synced_at)
             VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {})
             ON CONFLICT (feed_id, external_uid) DO UPDATE SET
                summary = EXCLUDED.summary,
                start_date = EXCLUDED.start_date,
                end_date = EXCLUDED.end_date,
                has_conflict = EXCLUDED.has_conflict,
                conflict_booking_id = EXCLUDED.conflict_booking_id,
                raw_status = EXCLUDED.raw_status,
                synced_at = EXCLUDED.synced_at",
            param!(1),
            param!(2),
            param!(3),
            param!(4),
            param!(5),
            param!(6),
            param!(7),
            param!(8),
            current_timestamp(),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(feed_id)
            .bind(&event.uid)
            .bind(event.summary.as_deref())
            .bind(event.start_date)
            .bind(event.end_date)
            .bind(has_conflict)
            .bind(conflict_booking_id)
            .bind(event.status.as_deref())
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn prune_removed_events_tx(
        tx: &mut DbTransaction<'_>,
        feed_id: i64,
        active_uids: &[String],
    ) -> Result<(), ApiError> {
        if active_uids.is_empty() {
            let sql = format!(
                "DELETE FROM ical_external_events WHERE feed_id = {}",
                param!(1)
            );
            sqlx::query(sqlx::AssertSqlSafe(&*sql))
                .bind(feed_id)
                .execute(&mut **tx)
                .await
                .map_err(ApiError::from)?;
            return Ok(());
        }
        let sql = format!(
            "DELETE FROM ical_external_events WHERE feed_id = {} AND NOT (external_uid = ANY({}))",
            param!(1),
            param!(2)
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(feed_id)
            .bind(active_uids)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn update_feed_sync_status_tx(
        tx: &mut DbTransaction<'_>,
        feed_id: i64,
        status: &str,
        error: Option<&str>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE ical_feeds
             SET last_synced_at = {ts}, last_sync_status = {p1}, last_sync_error = {p2}, updated_at = {ts}
             WHERE id = {p3}",
            ts = current_timestamp(),
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(status)
            .bind(error)
            .bind(feed_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn record_feed_sync_error(
        pool: &DbPool,
        feed_id: i64,
        error: &str,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE ical_feeds
             SET last_synced_at = {ts}, last_sync_status = 'error', last_sync_error = {p1}, updated_at = {ts}
             WHERE id = {p2}",
            ts = current_timestamp(),
            p1 = param!(1),
            p2 = param!(2),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(error)
            .bind(feed_id)
            .execute(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn list_feed_events(
        pool: &DbPool,
        feed_id: i64,
    ) -> Result<Vec<IcalExternalEvent>, ApiError> {
        let sql = format!(
            "SELECT id, feed_id, external_uid, summary, start_date, end_date,
                    has_conflict, conflict_booking_id, raw_status, synced_at
             FROM ical_external_events
             WHERE feed_id = {}
             ORDER BY start_date ASC, id ASC",
            param!(1)
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(feed_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(event_from_row).collect())
    }

    pub async fn list_conflicts(pool: &DbPool) -> Result<Vec<IcalConflictItem>, ApiError> {
        let rows = sqlx::query(
            "SELECT e.id AS event_id, e.feed_id, f.name AS feed_name,
                    f.room_id, r.room_number, f.room_type_id,
                    e.external_uid, e.summary, e.start_date, e.end_date,
                    e.conflict_booking_id, b.booking_number AS conflict_booking_number,
                    e.synced_at
             FROM ical_external_events e
             JOIN ical_feeds f ON f.id = e.feed_id
             LEFT JOIN rooms r ON r.id = f.room_id
             LEFT JOIN bookings b ON b.id = e.conflict_booking_id
             WHERE e.has_conflict = true
             ORDER BY e.start_date ASC, e.id ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        Ok(rows
            .iter()
            .map(|row| IcalConflictItem {
                event_id: row.try_get("event_id").unwrap_or_default(),
                feed_id: row.try_get("feed_id").unwrap_or_default(),
                feed_name: row.try_get("feed_name").unwrap_or_default(),
                room_id: row.try_get("room_id").ok().flatten(),
                room_number: row.try_get("room_number").ok().flatten(),
                room_type_id: row.try_get("room_type_id").ok().flatten(),
                external_uid: row.try_get("external_uid").unwrap_or_default(),
                summary: row.try_get("summary").ok().flatten(),
                start_date: row
                    .try_get("start_date")
                    .unwrap_or_else(|_| Utc::now().date_naive()),
                end_date: row
                    .try_get("end_date")
                    .unwrap_or_else(|_| Utc::now().date_naive()),
                conflict_booking_id: row.try_get("conflict_booking_id").ok().flatten(),
                conflict_booking_number: row.try_get("conflict_booking_number").ok().flatten(),
                synced_at: req_ts(row, "synced_at"),
            })
            .collect())
    }
}
