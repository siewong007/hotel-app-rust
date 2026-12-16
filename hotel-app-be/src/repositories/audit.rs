//! Audit log data access

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::core::db::{DbPool, DbTransaction};
use crate::core::error::ApiError;
use crate::models::{
    AuditEvent, AuditLogQuery, AuditLogRow, AuditResourceTypeCount, AuditUserOption,
};

type AuditQueryAs<'q, O> = sqlx::query::QueryAs<'q, sqlx::Postgres, O, sqlx::postgres::PgArguments>;

pub struct AuditRepository;

/// Ordering and paging for one audit-log list page. `sort_column` and
/// `sort_direction` must already be whitelisted by the caller; they are
/// interpolated into the SQL.
#[derive(Debug, Clone, Copy)]
pub struct AuditLogPage<'a> {
    pub sort_column: &'a str,
    pub sort_direction: &'a str,
    pub page_size: i64,
    pub offset: i64,
}

/// The total match count implied by a page that came back short, if any.
///
/// A page with fewer rows than `page_size` is the last page, so the total is
/// `offset + rows`. An empty page past the start says nothing (the offset may
/// overshoot the end), so the caller must still count.
pub fn total_from_short_page(rows: usize, page_size: i64, offset: i64) -> Option<i64> {
    let rows = i64::try_from(rows).ok()?;
    if page_size <= 0 || rows >= page_size {
        return None;
    }
    if rows == 0 && offset > 0 {
        return None;
    }
    Some(offset + rows)
}

impl AuditRepository {
    pub async fn insert_event(
        pool: &DbPool,
        event: AuditEvent<'_>,
        created_at: DateTime<Utc>,
    ) -> Result<(), sqlx::Error> {
        let AuditEvent {
            user_id,
            action,
            resource_type,
            resource_id,
            details,
            ip_address,
            user_agent,
        } = event;
        sqlx::query(
            r#"
            INSERT INTO audit_logs
            (user_id, action, resource_type, resource_id, details, ip_address, user_agent, created_at)
            VALUES ($1, $2, $3, $4, $5, $6::inet, $7, $8)
            "#,
        )
        .bind(user_id)
        .bind(action)
        .bind(resource_type)
        .bind(resource_id)
        .bind(details)
        .bind(ip_address)
        .bind(user_agent)
        .bind(created_at)
        .execute(pool)
        .await?;

        Ok(())
    }

    pub async fn insert_event_tx(
        tx: &mut DbTransaction<'_>,
        event: AuditEvent<'_>,
        created_at: DateTime<Utc>,
    ) -> Result<(), sqlx::Error> {
        let AuditEvent {
            user_id,
            action,
            resource_type,
            resource_id,
            details,
            ip_address,
            user_agent,
        } = event;
        {
            sqlx::query(
                r#"
                INSERT INTO audit_logs
                (user_id, action, resource_type, resource_id, details, ip_address, user_agent, created_at)
                VALUES ($1, $2, $3, $4, $5, $6::inet, $7, $8)
                "#,
            )
            .bind(user_id)
            .bind(action)
            .bind(resource_type)
            .bind(resource_id)
            .bind(details)
            .bind(ip_address)
            .bind(user_agent)
            .bind(created_at)
            .execute(&mut **tx)
            .await?;
        }

        Ok(())
    }

    /// One page of the audit log screen plus the total match count.
    ///
    /// The page is fetched first. When it comes back short (fewer rows than
    /// `page.page_size`), it is the last page, so the total is simply
    /// `offset + rows` and the `COUNT(*)` is skipped. The count is the
    /// expensive half: on prod a filtered count reads every matching row
    /// across all monthly partitions (~180-210 ms) while the page itself is
    /// a sub-millisecond index scan. Filtered views and late pages almost
    /// always fit in one short page, so they now cost one cheap query.
    pub async fn list_logs(
        pool: &DbPool,
        params: &AuditLogQuery,
        category_types: Option<&[String]>,
        invert_category: bool,
        page: AuditLogPage<'_>,
    ) -> Result<(i64, Vec<AuditLogRow>), ApiError> {
        let order_by = format!("a.{} {}", page.sort_column, page.sort_direction);
        Self::list_logs_ordered(
            pool,
            params,
            category_types,
            invert_category,
            &order_by,
            page.page_size,
            page.offset,
        )
        .await
    }

    pub async fn list_logs_ordered(
        pool: &DbPool,
        params: &AuditLogQuery,
        category_types: Option<&[String]>,
        invert_category: bool,
        order_by: &str,
        page_size: i64,
        offset: i64,
    ) -> Result<(i64, Vec<AuditLogRow>), ApiError> {
        let (where_clause, bind_index) =
            build_log_where_clause(params, category_types, invert_category, true);

        let data_query = format!(
            r#"
            SELECT a.id, a.user_id, u.username, a.action, a.resource_type, a.resource_id,
                   a.details, host(a.ip_address) AS ip_address, a.user_agent, a.created_at
            FROM audit_logs a
            LEFT JOIN users u ON a.user_id = u.id
            {}
            ORDER BY {}
            LIMIT ${} OFFSET ${}
            "#,
            where_clause,
            order_by,
            bind_index,
            bind_index + 1
        );

        let rows = bind_log_filters(
            sqlx::query_as::<_, AuditLogRow>(sqlx::AssertSqlSafe(&*data_query)),
            params,
            category_types,
            invert_category,
        )
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch audit logs: {}", e)))?;

        if let Some(total) = total_from_short_page(rows.len(), page_size, offset) {
            return Ok((total, rows));
        }

        let count_query = format!(
            r#"
            SELECT COUNT(*) as count
            FROM audit_logs a
            LEFT JOIN users u ON a.user_id = u.id
            {}
            "#,
            where_clause
        );

        let (total,) = bind_log_filters(
            sqlx::query_as::<_, (i64,)>(sqlx::AssertSqlSafe(&*count_query)),
            params,
            category_types,
            invert_category,
        )
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to count audit logs: {}", e)))?;

        Ok((total, rows))
    }

    /// Recent audit rows matching any of a small fixed action set, newest
    /// first. Powers purpose-built views (e.g. the PayPal conflict banner)
    /// that must not require the full `audit:read` grant — the caller pins
    /// the action list, so this never becomes an open-ended audit read.
    ///
    /// Returns `(total, rows)` where `rows` is capped at `limit` and `total`
    /// is the untruncated match count.
    pub async fn list_recent_logs_by_actions(
        pool: &DbPool,
        actions: &[&str],
        lookback_days: i64,
        limit: i64,
    ) -> Result<(i64, Vec<AuditLogRow>), ApiError> {
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs \
             WHERE action = ANY($1) AND created_at >= CURRENT_TIMESTAMP - $2 * interval '1 day'",
        )
        .bind(actions)
        .bind(lookback_days)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to count recent audit logs: {}", e)))?;

        let rows = sqlx::query_as::<_, AuditLogRow>(
            r#"
            SELECT a.id, a.user_id, u.username, a.action, a.resource_type, a.resource_id,
                   a.details, host(a.ip_address) AS ip_address, a.user_agent, a.created_at
            FROM audit_logs a
            LEFT JOIN users u ON a.user_id = u.id
            WHERE a.action = ANY($1)
              AND a.created_at >= CURRENT_TIMESTAMP - $2 * interval '1 day'
            ORDER BY a.created_at DESC
            LIMIT $3
            "#,
        )
        .bind(actions)
        .bind(lookback_days)
        .bind(limit)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch recent audit logs: {}", e)))?;

        Ok((total, rows))
    }

    /// When the user's current recovery-code set was issued.
    ///
    /// Both enabling 2FA and regenerating the codes mint a fresh set, so the
    /// later of those two events is the answer. Read from the audit trail
    /// rather than a new column on `users`: the events are already recorded,
    /// so every account that enrolled before this feature existed gets a real
    /// date instead of a backfilled guess.
    ///
    /// `audit_logs` is RANGE-partitioned by month and old partitions may be
    /// pruned, so an enrolment older than the retained window reads as `None`.
    /// That degrades to "date unknown" in the UI, never to a wrong date.
    pub async fn latest_backup_code_issue(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<Option<DateTime<Utc>>, ApiError> {
        // `created_at` is `timestamp with time zone`; decoding it as
        // NaiveDateTime would panic at runtime rather than fail to compile.
        sqlx::query_scalar::<_, DateTime<Utc>>(
            r#"
            SELECT created_at
            FROM audit_logs
            WHERE user_id = $1
              AND action IN ('two_factor_enabled', 'two_factor_backup_codes_regenerated')
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        )
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to read backup code history: {}", e)))
    }

    pub async fn list_actions(pool: &DbPool) -> Result<Vec<String>, ApiError> {
        sqlx::query_scalar::<_, String>(
            "SELECT DISTINCT action FROM audit_logs \
             WHERE created_at >= CURRENT_TIMESTAMP - interval '180 days' \
             ORDER BY action",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch actions: {}", e)))
    }

    pub async fn list_resource_types(pool: &DbPool) -> Result<Vec<String>, ApiError> {
        sqlx::query_scalar::<_, String>(
            "SELECT DISTINCT resource_type FROM audit_logs \
             WHERE created_at >= CURRENT_TIMESTAMP - interval '180 days' \
             ORDER BY resource_type",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch resource types: {}", e)))
    }

    pub async fn list_logs_for_export(
        pool: &DbPool,
        params: &AuditLogQuery,
        category_types: Option<&[String]>,
        invert_category: bool,
    ) -> Result<Vec<AuditLogRow>, ApiError> {
        // search_details=true: export must return the same rows the screen
        // shows for the same search term — list_logs searches details too.
        let (where_clause, _) =
            build_log_where_clause(params, category_types, invert_category, true);

        let query = format!(
            r#"
            SELECT a.id, a.user_id, u.username, a.action, a.resource_type, a.resource_id,
                   a.details, host(a.ip_address) AS ip_address, a.user_agent, a.created_at
            FROM audit_logs a
            LEFT JOIN users u ON a.user_id = u.id
            {}
            ORDER BY a.created_at DESC
            LIMIT 10000
            "#,
            where_clause
        );

        bind_log_filters(
            sqlx::query_as::<_, AuditLogRow>(sqlx::AssertSqlSafe(&*query)),
            params,
            category_types,
            invert_category,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch audit logs: {}", e)))
    }

    pub async fn username_by_id(pool: &DbPool, user_id: i64) -> Result<Option<String>, ApiError> {
        sqlx::query_scalar::<_, String>("SELECT username FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::Database(format!("Failed to read exporter username: {}", e)))
    }

    pub async fn list_users(pool: &DbPool) -> Result<Vec<AuditUserOption>, ApiError> {
        sqlx::query_as::<_, AuditUserOption>(
            r#"
            SELECT u.id, u.username
            FROM users u
            WHERE EXISTS (SELECT 1 FROM audit_logs a WHERE a.user_id = u.id)
            ORDER BY u.username
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch users: {}", e)))
    }

    pub async fn count_by_resource_type(
        pool: &DbPool,
        params: &AuditLogQuery,
    ) -> Result<Vec<AuditResourceTypeCount>, ApiError> {
        let (where_clause, _) = build_category_count_where_clause(params);
        let query = format!(
            r#"
            SELECT a.resource_type AS resource_type, COUNT(*) AS count
            FROM audit_logs a
            LEFT JOIN users u ON a.user_id = u.id
            {}
            GROUP BY a.resource_type
            "#,
            where_clause
        );

        let mut query = sqlx::query_as::<_, AuditResourceTypeCount>(sqlx::AssertSqlSafe(&*query));
        if let Some(ref start_date) = params.start_date {
            query = query.bind(start_date);
        }
        if let Some(ref end_date) = params.end_date {
            query = query.bind(end_date);
        }
        if let Some(ref search) = params.search {
            query = query.bind(format!(
                "%{}%",
                crate::utils::sanitization::Sanitizer::escape_like_pattern(search)
            ));
        }

        query
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::Database(format!("Failed to count audit categories: {}", e)))
    }

    /// Pre-create `audit_logs` partitions for the current month and next two
    /// through the restricted runtime capability. Idempotent; intended to run
    /// daily so writes never fall back into `audit_logs_default` after the
    /// install-time window.
    pub async fn ensure_upcoming_partitions(pool: &DbPool) -> Result<(), ApiError> {
        sqlx::query(
            "SELECT public.maintain_audit_partition(month_start::date) \
             FROM generate_series( \
                 date_trunc('month', CURRENT_DATE)::date, \
                 (date_trunc('month', CURRENT_DATE) + interval '2 months')::date, \
                 interval '1 month') AS month_start",
        )
        .execute(pool)
        .await
        .or_else(|e| {
            // Two overlapping leaders can both pass the function's
            // IF NOT EXISTS check; the loser's CREATE raises 42P07 —
            // the partition exists either way, so the race is benign.
            let raced = e
                .as_database_error()
                .is_some_and(|d| d.code().as_deref() == Some("42P07"));
            if raced {
                Ok(sqlx::postgres::PgQueryResult::default())
            } else {
                Err(e)
            }
        })
        .map_err(|e| ApiError::Database(e.to_string()))?;
        // maintain_audit_partition installs per-partition TRUNCATE guards
        // inside its SECURITY DEFINER capability; hotel_app has no DDL rights.
        Ok(())
    }

    pub async fn list_db_statements(pool: &DbPool, limit: i64) -> Result<Vec<Value>, sqlx::Error> {
        use sqlx::Row;

        let rows = sqlx::query(
            "SELECT query, calls, total_exec_time, mean_exec_time, rows \
             FROM pg_stat_statements \
             WHERE dbid = (SELECT oid FROM pg_database WHERE datname = current_database()) \
             ORDER BY total_exec_time DESC \
             LIMIT $1",
        )
        .bind(limit.clamp(1, 100))
        .fetch_all(pool)
        .await?;

        Ok(rows
            .iter()
            .map(|row| {
                serde_json::json!({
                    "query": row.try_get::<String, _>("query").unwrap_or_default(),
                    "calls": row.try_get::<i64, _>("calls").unwrap_or_default(),
                    "total_exec_time_ms": row.try_get::<f64, _>("total_exec_time").unwrap_or_default(),
                    "mean_exec_time_ms": row.try_get::<f64, _>("mean_exec_time").unwrap_or_default(),
                    "rows": row.try_get::<i64, _>("rows").unwrap_or_default(),
                })
            })
            .collect())
    }
}

fn build_log_where_clause(
    params: &AuditLogQuery,
    category_types: Option<&[String]>,
    invert_category: bool,
    search_details: bool,
) -> (String, i32) {
    let mut where_clauses = Vec::new();
    let mut bind_index = 1;

    if params.user_id.is_some() {
        where_clauses.push(format!("a.user_id = ${}", bind_index));
        bind_index += 1;
    }
    if params.action.is_some() {
        where_clauses.push(format!("a.action = ${}", bind_index));
        bind_index += 1;
    }
    if params.resource_type.is_some() {
        where_clauses.push(format!("a.resource_type = ${}", bind_index));
        bind_index += 1;
    }
    if params.resource_id.is_some() {
        where_clauses.push(format!("a.resource_id = ${}", bind_index));
        bind_index += 1;
    }
    if params.start_date.is_some() {
        where_clauses.push(format!("a.created_at >= ${}::timestamptz", bind_index));
        bind_index += 1;
    }
    if params.end_date.is_some() {
        where_clauses.push(format!("a.created_at <= ${}::timestamptz", bind_index));
        bind_index += 1;
    }
    if let Some(search) = params.search.as_deref() {
        let details_filter = if search_details {
            format!(" OR a.details::text ILIKE ${} ESCAPE '\\'", bind_index)
        } else {
            String::new()
        };
        let id_filter = if search.parse::<i64>().is_ok() {
            format!(" OR a.resource_id = ${}", bind_index + 1)
        } else {
            String::new()
        };
        where_clauses.push(format!(
            "(a.action ILIKE ${0} ESCAPE '\\' OR a.resource_type ILIKE ${0} ESCAPE '\\' OR u.username ILIKE ${0} ESCAPE '\\'{1}{2})",
            bind_index, details_filter, id_filter
        ));
        bind_index += 1;
        if search.parse::<i64>().is_ok() {
            bind_index += 1;
        }
    }
    if let Some(types) = category_types {
        if types.is_empty() {
            where_clauses.push("1 = 0".to_string());
        } else if invert_category {
            where_clauses.push(format!("NOT (a.resource_type = ANY(${}))", bind_index));
            bind_index += 1;
        } else {
            where_clauses.push(format!("a.resource_type = ANY(${})", bind_index));
            bind_index += 1;
        }
    }

    let where_clause = if where_clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", where_clauses.join(" AND "))
    };

    (where_clause, bind_index)
}

fn build_category_count_where_clause(params: &AuditLogQuery) -> (String, i32) {
    let mut where_clauses = Vec::new();
    let mut bind_index = 1;

    if params.start_date.is_some() {
        where_clauses.push(format!("a.created_at >= ${}::timestamptz", bind_index));
        bind_index += 1;
    }
    if params.end_date.is_some() {
        where_clauses.push(format!("a.created_at <= ${}::timestamptz", bind_index));
        bind_index += 1;
    }
    if params.search.is_some() {
        where_clauses.push(format!(
            "(a.action ILIKE ${0} ESCAPE '\\' OR a.resource_type ILIKE ${0} ESCAPE '\\' OR u.username ILIKE ${0} ESCAPE '\\' OR a.details::text ILIKE ${0} ESCAPE '\\')",
            bind_index
        ));
    }

    let where_clause = if where_clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", where_clauses.join(" AND "))
    };

    (where_clause, bind_index)
}

fn bind_log_filters<'q, O>(
    mut query: AuditQueryAs<'q, O>,
    params: &AuditLogQuery,
    category_types: Option<&[String]>,
    _invert_category: bool,
) -> AuditQueryAs<'q, O> {
    if let Some(user_id) = params.user_id {
        query = query.bind(user_id);
    }
    if let Some(ref action) = params.action {
        query = query.bind(action.clone());
    }
    if let Some(ref resource_type) = params.resource_type {
        query = query.bind(resource_type.clone());
    }
    if let Some(resource_id) = params.resource_id {
        query = query.bind(resource_id);
    }
    if let Some(ref start_date) = params.start_date {
        query = query.bind(start_date.clone());
    }
    if let Some(ref end_date) = params.end_date {
        query = query.bind(end_date.clone());
    }
    if let Some(ref search) = params.search {
        query = query.bind(format!(
            "%{}%",
            crate::utils::sanitization::Sanitizer::escape_like_pattern(search)
        ));
        if let Ok(id) = search.parse::<i64>() {
            query = query.bind(id);
        }
    }
    if let Some(types) = category_types
        && !types.is_empty()
    {
        query = query.bind(types.to_vec());
    }

    query
}

#[cfg(test)]
mod tests {
    use super::total_from_short_page;

    #[test]
    fn short_page_gives_the_total_without_counting() {
        assert_eq!(total_from_short_page(0, 25, 0), Some(0));
        assert_eq!(total_from_short_page(7, 25, 0), Some(7));
        assert_eq!(total_from_short_page(3, 25, 50), Some(53));
    }

    #[test]
    fn full_or_overshooting_pages_still_need_a_count() {
        assert_eq!(total_from_short_page(25, 25, 0), None);
        assert_eq!(total_from_short_page(25, 25, 75), None);
        assert_eq!(total_from_short_page(0, 25, 100), None);
        assert_eq!(total_from_short_page(0, 0, 0), None);
    }
}
