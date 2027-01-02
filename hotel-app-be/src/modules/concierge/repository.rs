//! SQL persistence for concierge service requests and wake-up calls.

use chrono::{DateTime, Utc};
use sqlx::{Postgres, QueryBuilder, Row};

use super::models::{
    ConciergeSummary, GuestPortalServiceRequestsQuery, GuestPortalWakeupCallsQuery,
    GuestServiceRequest, ListServiceRequestsQuery, ListWakeupCallsQuery, ServiceRequestPatch,
    WakeupCall,
};
use crate::core::db::{DbPool, DbRow, DbTransaction};
use crate::core::error::ApiError;
use crate::utils::pagination::Pagination;

#[derive(Debug, Clone)]
pub struct BookingContext {
    pub id: i64,
    pub booking_number: String,
    pub room_id: i64,
    pub room_number: String,
    pub guest_id: i64,
    pub status: String,
}

const REQUEST_SELECT: &str = r#"
    SELECT
        gsr.id,
        gsr.booking_id,
        b.booking_number,
        gsr.room_id,
        r.room_number,
        gsr.guest_id,
        COALESCE(NULLIF(BTRIM(g.nick_name), ''), NULLIF(BTRIM(CONCAT_WS(' ', g.first_name, g.last_name)), '')) AS guest_name,
        gsr.request_type,
        gsr.priority,
        gsr.subject,
        gsr.details,
        gsr.requested_for,
        gsr.status,
        gsr.assigned_to,
        COALESCE(NULLIF(BTRIM(ua.full_name), ''), ua.username) AS assigned_to_name,
        gsr.sla_due_at,
        gsr.completed_at,
        gsr.staff_notes,
        gsr.source,
        gsr.created_at,
        gsr.updated_at
    FROM guest_service_requests gsr
    LEFT JOIN bookings b ON b.id = gsr.booking_id
    LEFT JOIN rooms r ON r.id = COALESCE(gsr.room_id, b.room_id)
    LEFT JOIN guests g ON g.id = COALESCE(gsr.guest_id, b.guest_id)
    LEFT JOIN users ua ON ua.id = gsr.assigned_to
"#;

const WAKEUP_SELECT: &str = r#"
    SELECT
        wc.id,
        wc.booking_id,
        b.booking_number,
        wc.room_id,
        r.room_number,
        wc.guest_id,
        COALESCE(NULLIF(BTRIM(g.nick_name), ''), NULLIF(BTRIM(CONCAT_WS(' ', g.first_name, g.last_name)), '')) AS guest_name,
        wc.scheduled_for,
        wc.status,
        wc.notes,
        wc.created_by,
        wc.completed_by,
        wc.completed_at,
        wc.created_at,
        wc.updated_at
    FROM wakeup_calls wc
    LEFT JOIN bookings b ON b.id = wc.booking_id
    LEFT JOIN rooms r ON r.id = COALESCE(wc.room_id, b.room_id)
    LEFT JOIN guests g ON g.id = COALESCE(wc.guest_id, b.guest_id)
"#;

fn row_to_request(row: &DbRow) -> GuestServiceRequest {
    GuestServiceRequest {
        id: row.get("id"),
        booking_id: row.get("booking_id"),
        booking_number: row.get("booking_number"),
        room_id: row.get("room_id"),
        room_number: row.get("room_number"),
        guest_id: row.get("guest_id"),
        guest_name: row.get("guest_name"),
        request_type: row.get("request_type"),
        priority: row.get("priority"),
        subject: row.get("subject"),
        details: row.get("details"),
        requested_for: row.get("requested_for"),
        status: row.get("status"),
        assigned_to: row.get("assigned_to"),
        assigned_to_name: row.get("assigned_to_name"),
        sla_due_at: row.get("sla_due_at"),
        completed_at: row.get("completed_at"),
        staff_notes: row.get("staff_notes"),
        source: row.get("source"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

fn row_to_wakeup(row: &DbRow) -> WakeupCall {
    WakeupCall {
        id: row.get("id"),
        booking_id: row.get("booking_id"),
        booking_number: row.get("booking_number"),
        room_id: row.get("room_id"),
        room_number: row.get("room_number"),
        guest_id: row.get("guest_id"),
        guest_name: row.get("guest_name"),
        scheduled_for: row.get("scheduled_for"),
        status: row.get("status"),
        notes: row.get("notes"),
        created_by: row.get("created_by"),
        completed_by: row.get("completed_by"),
        completed_at: row.get("completed_at"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

fn push_request_filters(qb: &mut QueryBuilder<Postgres>, query: &ListServiceRequestsQuery) {
    qb.push(" WHERE 1=1");
    if let Some(status) = query.status.as_deref() {
        qb.push(" AND gsr.status = ");
        qb.push_bind(status.to_string());
    }
    if let Some(request_type) = query.request_type.as_deref() {
        qb.push(" AND gsr.request_type = ");
        qb.push_bind(request_type.to_string());
    }
    if let Some(priority) = query.priority.as_deref() {
        qb.push(" AND gsr.priority = ");
        qb.push_bind(priority.to_string());
    }
    if let Some(booking_id) = query.booking_id {
        qb.push(" AND gsr.booking_id = ");
        qb.push_bind(booking_id);
    }
    if let Some(room_id) = query.room_id {
        qb.push(" AND gsr.room_id = ");
        qb.push_bind(room_id);
    }
    if let Some(assigned_to) = query.assigned_to {
        qb.push(" AND gsr.assigned_to = ");
        qb.push_bind(assigned_to);
    }
    if let Some(source) = query.source.as_deref() {
        qb.push(" AND gsr.source = ");
        qb.push_bind(source.to_string());
    }
    if query.overdue_only.unwrap_or(false) {
        qb.push(
            " AND gsr.status IN ('pending', 'acknowledged', 'in_progress') \
              AND gsr.sla_due_at IS NOT NULL \
              AND gsr.sla_due_at < CURRENT_TIMESTAMP",
        );
    }
}

fn push_wakeup_filters(qb: &mut QueryBuilder<Postgres>, query: &ListWakeupCallsQuery) {
    qb.push(" WHERE 1=1");
    if let Some(status) = query.status.as_deref() {
        qb.push(" AND wc.status = ");
        qb.push_bind(status.to_string());
    }
    if let Some(booking_id) = query.booking_id {
        qb.push(" AND wc.booking_id = ");
        qb.push_bind(booking_id);
    }
    if let Some(room_id) = query.room_id {
        qb.push(" AND wc.room_id = ");
        qb.push_bind(room_id);
    }
    if let Some(date) = query.date {
        qb.push(" AND wc.scheduled_for >= (");
        qb.push_bind(date);
        qb.push("::timestamp AT TIME ZONE current_setting('TimeZone')) AND wc.scheduled_for < ((");
        qb.push_bind(date);
        qb.push(" + 1)::timestamp AT TIME ZONE current_setting('TimeZone'))");
    }
}

pub struct ConciergeRepository;

impl ConciergeRepository {
    pub async fn find_booking_context(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<Option<BookingContext>, ApiError> {
        let row = sqlx::query(
            "SELECT b.id, b.booking_number, b.room_id, r.room_number, b.guest_id, b.status
             FROM bookings b
             JOIN rooms r ON r.id = b.room_id
             WHERE b.id = $1",
        )
        .bind(booking_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;

        Ok(row.map(|r| BookingContext {
            id: r.get("id"),
            booking_number: r.get("booking_number"),
            room_id: r.get("room_id"),
            room_number: r.get("room_number"),
            guest_id: r.get("guest_id"),
            status: r.get("status"),
        }))
    }

    pub async fn staff_user_exists(pool: &DbPool, user_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id = $1 AND deleted_at IS NULL)",
        )
        .bind(user_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn list_requests(
        pool: &DbPool,
        query: &ListServiceRequestsQuery,
        pagination: Pagination,
    ) -> Result<(Vec<GuestServiceRequest>, i64), ApiError> {
        let mut count_qb: QueryBuilder<Postgres> =
            QueryBuilder::new("SELECT COUNT(*)::bigint FROM guest_service_requests gsr");
        push_request_filters(&mut count_qb, query);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

        let mut list_qb: QueryBuilder<Postgres> = QueryBuilder::new(REQUEST_SELECT);
        push_request_filters(&mut list_qb, query);
        list_qb.push(
            " ORDER BY CASE gsr.status \
                WHEN 'pending' THEN 0 \
                WHEN 'acknowledged' THEN 1 \
                WHEN 'in_progress' THEN 2 \
                ELSE 3 END, \
              CASE gsr.priority \
                WHEN 'urgent' THEN 0 \
                WHEN 'high' THEN 1 \
                WHEN 'normal' THEN 2 \
                ELSE 3 END, \
              gsr.created_at DESC, gsr.id DESC LIMIT ",
        );
        list_qb.push_bind(pagination.page_size);
        list_qb.push(" OFFSET ");
        list_qb.push_bind(pagination.offset);

        let rows = list_qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((rows.iter().map(row_to_request).collect(), total))
    }

    pub async fn list_guest_requests(
        pool: &DbPool,
        guest_id: i64,
        query: &GuestPortalServiceRequestsQuery,
    ) -> Result<Vec<GuestServiceRequest>, ApiError> {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(REQUEST_SELECT);
        qb.push(" WHERE b.guest_id = ");
        qb.push_bind(guest_id);
        if let Some(booking_id) = query.booking_id {
            qb.push(" AND gsr.booking_id = ");
            qb.push_bind(booking_id);
        }
        if let Some(status) = query.status.as_deref() {
            qb.push(" AND gsr.status = ");
            qb.push_bind(status.to_string());
        }
        qb.push(" ORDER BY gsr.created_at DESC, gsr.id DESC");

        let rows = qb.build().fetch_all(pool).await.map_err(ApiError::from)?;
        Ok(rows.iter().map(row_to_request).collect())
    }

    pub async fn find_request_by_id(
        pool: &DbPool,
        id: i64,
    ) -> Result<Option<GuestServiceRequest>, ApiError> {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(REQUEST_SELECT);
        qb.push(" WHERE gsr.id = ");
        qb.push_bind(id);
        let row = qb
            .build()
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(row_to_request))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_request_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        room_id: Option<i64>,
        guest_id: Option<i64>,
        request_type: &str,
        priority: &str,
        subject: &str,
        details: Option<&str>,
        requested_for: Option<DateTime<Utc>>,
        assigned_to: Option<i64>,
        sla_due_at: DateTime<Utc>,
        staff_notes: Option<&str>,
        source: &str,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO guest_service_requests (
                booking_id, room_id, guest_id, request_type, priority,
                subject, details, requested_for, status, assigned_to,
                sla_due_at, staff_notes, source
             ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, 'pending', $9,
                $10, $11, $12
             )
             RETURNING id",
        )
        .bind(booking_id)
        .bind(room_id)
        .bind(guest_id)
        .bind(request_type)
        .bind(priority)
        .bind(subject)
        .bind(details)
        .bind(requested_for)
        .bind(assigned_to)
        .bind(sla_due_at)
        .bind(staff_notes)
        .bind(source)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn update_request_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        patch: &ServiceRequestPatch,
    ) -> Result<bool, ApiError> {
        let rows = sqlx::query(
            "UPDATE guest_service_requests SET
                priority = COALESCE($2, priority),
                status = COALESCE($3, status),
                assigned_to = CASE WHEN $4 THEN NULL ELSE COALESCE($5, assigned_to) END,
                staff_notes = COALESCE($6, staff_notes),
                requested_for = COALESCE($7, requested_for),
                completed_at = CASE WHEN $8 THEN COALESCE(completed_at, CURRENT_TIMESTAMP) ELSE completed_at END,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(&patch.priority)
        .bind(&patch.status)
        .bind(patch.clear_assignee)
        .bind(patch.assigned_to)
        .bind(&patch.staff_notes)
        .bind(patch.requested_for)
        .bind(patch.mark_completed)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .rows_affected();
        Ok(rows > 0)
    }

    pub async fn summary(pool: &DbPool) -> Result<ConciergeSummary, ApiError> {
        let req_row = sqlx::query(
            "SELECT
                COUNT(*) FILTER (WHERE status = 'pending')::bigint AS pending,
                COUNT(*) FILTER (WHERE status = 'acknowledged')::bigint AS acknowledged,
                COUNT(*) FILTER (WHERE status = 'in_progress')::bigint AS in_progress,
                COUNT(*) FILTER (WHERE status = 'completed')::bigint AS completed,
                COUNT(*) FILTER (WHERE status = 'cancelled')::bigint AS cancelled,
                COUNT(*) FILTER (WHERE status IN ('pending', 'acknowledged', 'in_progress'))::bigint AS open,
                COUNT(*) FILTER (
                    WHERE status IN ('pending', 'acknowledged', 'in_progress')
                      AND sla_due_at IS NOT NULL
                      AND sla_due_at < CURRENT_TIMESTAMP
                )::bigint AS overdue
             FROM guest_service_requests",
        )
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        let wc_row = sqlx::query(
            "SELECT
                COUNT(*) FILTER (WHERE status = 'scheduled')::bigint AS scheduled,
                COUNT(*) FILTER (WHERE status = 'triggered')::bigint AS triggered,
                COUNT(*) FILTER (WHERE status = 'snoozed')::bigint AS snoozed,
                COUNT(*) FILTER (WHERE status = 'answered')::bigint AS answered,
                COUNT(*) FILTER (WHERE status = 'missed')::bigint AS missed,
                COUNT(*) FILTER (
                    WHERE status IN ('scheduled', 'snoozed')
                      AND scheduled_for >= CURRENT_TIMESTAMP
                      AND scheduled_for <= CURRENT_TIMESTAMP + INTERVAL '1 hour'
                )::bigint AS due_next_hour
             FROM wakeup_calls",
        )
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        Ok(ConciergeSummary {
            requests_pending: req_row.get("pending"),
            requests_acknowledged: req_row.get("acknowledged"),
            requests_in_progress: req_row.get("in_progress"),
            requests_completed: req_row.get("completed"),
            requests_cancelled: req_row.get("cancelled"),
            requests_open: req_row.get("open"),
            requests_overdue: req_row.get("overdue"),
            wakeup_scheduled: wc_row.get("scheduled"),
            wakeup_triggered: wc_row.get("triggered"),
            wakeup_snoozed: wc_row.get("snoozed"),
            wakeup_answered: wc_row.get("answered"),
            wakeup_missed: wc_row.get("missed"),
            wakeup_due_next_hour: wc_row.get("due_next_hour"),
        })
    }

    pub async fn list_wakeup_calls(
        pool: &DbPool,
        query: &ListWakeupCallsQuery,
        pagination: Pagination,
    ) -> Result<(Vec<WakeupCall>, i64), ApiError> {
        let mut count_qb: QueryBuilder<Postgres> =
            QueryBuilder::new("SELECT COUNT(*)::bigint FROM wakeup_calls wc");
        push_wakeup_filters(&mut count_qb, query);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

        let mut list_qb: QueryBuilder<Postgres> = QueryBuilder::new(WAKEUP_SELECT);
        push_wakeup_filters(&mut list_qb, query);
        list_qb.push(" ORDER BY wc.scheduled_for ASC, wc.id ASC LIMIT ");
        list_qb.push_bind(pagination.page_size);
        list_qb.push(" OFFSET ");
        list_qb.push_bind(pagination.offset);

        let rows = list_qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((rows.iter().map(row_to_wakeup).collect(), total))
    }

    pub async fn list_guest_wakeup_calls(
        pool: &DbPool,
        guest_id: i64,
        query: &GuestPortalWakeupCallsQuery,
    ) -> Result<Vec<WakeupCall>, ApiError> {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(WAKEUP_SELECT);
        qb.push(" WHERE b.guest_id = ");
        qb.push_bind(guest_id);
        if let Some(booking_id) = query.booking_id {
            qb.push(" AND wc.booking_id = ");
            qb.push_bind(booking_id);
        }
        if !query.include_cancelled.unwrap_or(false) {
            qb.push(" AND wc.status <> 'cancelled'");
        }
        qb.push(" ORDER BY wc.scheduled_for ASC, wc.id ASC");

        let rows = qb.build().fetch_all(pool).await.map_err(ApiError::from)?;
        Ok(rows.iter().map(row_to_wakeup).collect())
    }

    pub async fn find_wakeup_by_id(pool: &DbPool, id: i64) -> Result<Option<WakeupCall>, ApiError> {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(WAKEUP_SELECT);
        qb.push(" WHERE wc.id = ");
        qb.push_bind(id);
        let row = qb
            .build()
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(row_to_wakeup))
    }

    pub async fn insert_wakeup_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        room_id: Option<i64>,
        guest_id: Option<i64>,
        scheduled_for: DateTime<Utc>,
        notes: Option<&str>,
        created_by: Option<i64>,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO wakeup_calls (
                booking_id, room_id, guest_id, scheduled_for, status, notes, created_by
             ) VALUES ($1, $2, $3, $4, 'scheduled', $5, $6)
             RETURNING id",
        )
        .bind(booking_id)
        .bind(room_id)
        .bind(guest_id)
        .bind(scheduled_for)
        .bind(notes)
        .bind(created_by)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn update_wakeup_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        scheduled_for: Option<DateTime<Utc>>,
        status: Option<&str>,
        notes: Option<&str>,
        completed_by: Option<i64>,
        mark_completed: bool,
    ) -> Result<bool, ApiError> {
        let rows = sqlx::query(
            "UPDATE wakeup_calls SET
                scheduled_for = COALESCE($2, scheduled_for),
                status = COALESCE($3, status),
                notes = COALESCE($4, notes),
                completed_by = CASE WHEN $5 THEN COALESCE(completed_by, $6) ELSE completed_by END,
                completed_at = CASE WHEN $5 THEN COALESCE(completed_at, CURRENT_TIMESTAMP) ELSE completed_at END,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(scheduled_for)
        .bind(status)
        .bind(notes)
        .bind(mark_completed)
        .bind(completed_by)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .rows_affected();
        Ok(rows > 0)
    }

    pub async fn lock_wakeup_for_guest_cancel_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
    ) -> Result<Option<(i64, i64, String)>, ApiError> {
        let row = sqlx::query(
            "SELECT wc.booking_id, b.guest_id, wc.status
             FROM wakeup_calls wc
             JOIN bookings b ON b.id = wc.booking_id
             WHERE wc.id = $1
             FOR UPDATE OF wc",
        )
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(row.map(|r| (r.get("booking_id"), r.get("guest_id"), r.get("status"))))
    }

    pub async fn cancel_wakeup_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE wakeup_calls SET
                status = 'cancelled',
                completed_at = COALESCE(completed_at, CURRENT_TIMESTAMP),
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }
}
