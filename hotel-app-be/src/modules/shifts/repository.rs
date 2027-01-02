//! SQL persistence for shift handovers and cashier shifts.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::{Postgres, QueryBuilder, Row};

use super::models::{
    CashierShift, ExpectedShiftTotals, HandoverPatch, ListCashierShiftsQuery, ListHandoversQuery,
    ShiftHandover,
};
use super::validation::classify_payment_method;
use crate::core::db::{DbPool, DbRow, DbTransaction, decimal_to_db};
use crate::core::error::ApiError;
use crate::models::row_mappers::{get_decimal, get_opt_decimal};
use crate::utils::pagination::Pagination;

const HANDOVER_SELECT: &str = r#"
    SELECT
        sh.id,
        sh.shift_date,
        sh.shift_name,
        sh.category,
        sh.priority,
        sh.title,
        sh.body,
        sh.room_id,
        r.room_number,
        sh.booking_id,
        b.booking_number,
        sh.is_pinned,
        sh.status,
        sh.created_by,
        COALESCE(NULLIF(BTRIM(uc.full_name), ''), uc.username) AS created_by_name,
        sh.acknowledged_by,
        COALESCE(NULLIF(BTRIM(ua.full_name), ''), ua.username) AS acknowledged_by_name,
        sh.acknowledged_at,
        sh.resolved_by,
        COALESCE(NULLIF(BTRIM(ur.full_name), ''), ur.username) AS resolved_by_name,
        sh.resolved_at,
        sh.created_at,
        sh.updated_at
    FROM shift_handovers sh
    LEFT JOIN rooms r ON r.id = sh.room_id
    LEFT JOIN bookings b ON b.id = sh.booking_id
    LEFT JOIN users uc ON uc.id = sh.created_by
    LEFT JOIN users ua ON ua.id = sh.acknowledged_by
    LEFT JOIN users ur ON ur.id = sh.resolved_by
"#;

const CASHIER_SHIFT_SELECT: &str = r#"
    SELECT
        cs.id,
        cs.shift_date,
        cs.shift_name,
        cs.drawer_code,
        cs.cashier_user_id,
        COALESCE(NULLIF(BTRIM(uc.full_name), ''), uc.username) AS cashier_name,
        cs.status,
        cs.opening_float,
        cs.expected_cash,
        cs.expected_card,
        cs.expected_bank_transfer,
        cs.expected_other,
        cs.counted_cash,
        cs.cash_variance,
        cs.closing_notes,
        cs.opened_at,
        cs.closed_at,
        cs.verified_by,
        COALESCE(NULLIF(BTRIM(uv.full_name), ''), uv.username) AS verified_by_name,
        cs.verified_at,
        cs.created_at,
        cs.updated_at
    FROM cashier_shifts cs
    LEFT JOIN users uc ON uc.id = cs.cashier_user_id
    LEFT JOIN users uv ON uv.id = cs.verified_by
"#;

fn row_to_handover(row: &DbRow) -> ShiftHandover {
    ShiftHandover {
        id: row.get("id"),
        shift_date: row.get("shift_date"),
        shift_name: row.get("shift_name"),
        category: row.get("category"),
        priority: row.get("priority"),
        title: row.get("title"),
        body: row.get("body"),
        room_id: row.get("room_id"),
        room_number: row.get("room_number"),
        booking_id: row.get("booking_id"),
        booking_number: row.get("booking_number"),
        is_pinned: row.get("is_pinned"),
        status: row.get("status"),
        created_by: row.get("created_by"),
        created_by_name: row.get("created_by_name"),
        acknowledged_by: row.get("acknowledged_by"),
        acknowledged_by_name: row.get("acknowledged_by_name"),
        acknowledged_at: row.get("acknowledged_at"),
        resolved_by: row.get("resolved_by"),
        resolved_by_name: row.get("resolved_by_name"),
        resolved_at: row.get("resolved_at"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

fn row_to_cashier_shift(row: &DbRow) -> CashierShift {
    CashierShift {
        id: row.get("id"),
        shift_date: row.get("shift_date"),
        shift_name: row.get("shift_name"),
        drawer_code: row.get("drawer_code"),
        cashier_user_id: row.get("cashier_user_id"),
        cashier_name: row.get("cashier_name"),
        status: row.get("status"),
        opening_float: get_decimal(row, "opening_float"),
        expected_cash: get_decimal(row, "expected_cash"),
        expected_card: get_decimal(row, "expected_card"),
        expected_bank_transfer: get_decimal(row, "expected_bank_transfer"),
        expected_other: get_decimal(row, "expected_other"),
        counted_cash: get_opt_decimal(row, "counted_cash"),
        cash_variance: get_opt_decimal(row, "cash_variance"),
        closing_notes: row.get("closing_notes"),
        opened_at: row.get("opened_at"),
        closed_at: row.get("closed_at"),
        verified_by: row.get("verified_by"),
        verified_by_name: row.get("verified_by_name"),
        verified_at: row.get("verified_at"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

fn push_handover_filters(qb: &mut QueryBuilder<Postgres>, query: &ListHandoversQuery) {
    qb.push(" WHERE 1=1");
    if let Some(shift_date) = query.shift_date {
        qb.push(" AND sh.shift_date = ");
        qb.push_bind(shift_date);
    }
    if let Some(shift_name) = query.shift_name.as_deref() {
        qb.push(" AND sh.shift_name = ");
        qb.push_bind(shift_name.to_string());
    }
    if let Some(status) = query.status.as_deref() {
        qb.push(" AND sh.status = ");
        qb.push_bind(status.to_string());
    }
    if let Some(category) = query.category.as_deref() {
        qb.push(" AND sh.category = ");
        qb.push_bind(category.to_string());
    }
    if query.pinned_only.unwrap_or(false) {
        qb.push(" AND sh.is_pinned = true");
    }
}

fn push_cashier_filters(qb: &mut QueryBuilder<Postgres>, query: &ListCashierShiftsQuery) {
    qb.push(" WHERE 1=1");
    if let Some(shift_date) = query.shift_date {
        qb.push(" AND cs.shift_date = ");
        qb.push_bind(shift_date);
    }
    if let Some(shift_name) = query.shift_name.as_deref() {
        qb.push(" AND cs.shift_name = ");
        qb.push_bind(shift_name.to_string());
    }
    if let Some(drawer_code) = query.drawer_code.as_deref() {
        qb.push(" AND UPPER(cs.drawer_code) = UPPER(");
        qb.push_bind(drawer_code.to_string());
        qb.push(")");
    }
    if let Some(status) = query.status.as_deref() {
        qb.push(" AND cs.status = ");
        qb.push_bind(status.to_string());
    }
    if let Some(cashier_user_id) = query.cashier_user_id {
        qb.push(" AND cs.cashier_user_id = ");
        qb.push_bind(cashier_user_id);
    }
}

pub struct ShiftRepository;

impl ShiftRepository {
    pub async fn room_exists(pool: &DbPool, room_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM rooms WHERE id = $1)")
            .bind(room_id)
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

    pub async fn list_handovers(
        pool: &DbPool,
        query: &ListHandoversQuery,
        pagination: Pagination,
    ) -> Result<(Vec<ShiftHandover>, i64), ApiError> {
        let mut count_qb: QueryBuilder<Postgres> =
            QueryBuilder::new("SELECT COUNT(*)::bigint FROM shift_handovers sh");
        push_handover_filters(&mut count_qb, query);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

        let mut list_qb: QueryBuilder<Postgres> = QueryBuilder::new(HANDOVER_SELECT);
        push_handover_filters(&mut list_qb, query);
        list_qb.push(" ORDER BY sh.is_pinned DESC, sh.shift_date DESC, sh.created_at DESC, sh.id DESC LIMIT ");
        list_qb.push_bind(pagination.page_size);
        list_qb.push(" OFFSET ");
        list_qb.push_bind(pagination.offset);

        let rows = list_qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((rows.iter().map(row_to_handover).collect(), total))
    }

    pub async fn find_handover_by_id(
        pool: &DbPool,
        id: i64,
    ) -> Result<Option<ShiftHandover>, ApiError> {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(HANDOVER_SELECT);
        qb.push(" WHERE sh.id = ");
        qb.push_bind(id);
        let row = qb
            .build()
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(row_to_handover))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_handover_tx(
        tx: &mut DbTransaction<'_>,
        shift_date: NaiveDate,
        shift_name: &str,
        category: &str,
        priority: &str,
        title: &str,
        body: &str,
        room_id: Option<i64>,
        booking_id: Option<i64>,
        is_pinned: bool,
        created_by: i64,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO shift_handovers (
                shift_date, shift_name, category, priority, title, body,
                room_id, booking_id, is_pinned, status, created_by
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'open', $10)
             RETURNING id",
        )
        .bind(shift_date)
        .bind(shift_name)
        .bind(category)
        .bind(priority)
        .bind(title)
        .bind(body)
        .bind(room_id)
        .bind(booking_id)
        .bind(is_pinned)
        .bind(created_by)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn update_handover_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        patch: &HandoverPatch,
    ) -> Result<bool, ApiError> {
        let rows = sqlx::query(
            "UPDATE shift_handovers SET
                shift_date = COALESCE($2, shift_date),
                shift_name = COALESCE($3, shift_name),
                category = COALESCE($4, category),
                priority = COALESCE($5, priority),
                title = COALESCE($6, title),
                body = COALESCE($7, body),
                room_id = CASE WHEN $8 THEN NULL ELSE COALESCE($9, room_id) END,
                booking_id = CASE WHEN $10 THEN NULL ELSE COALESCE($11, booking_id) END,
                is_pinned = COALESCE($12, is_pinned),
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(patch.shift_date)
        .bind(&patch.shift_name)
        .bind(&patch.category)
        .bind(&patch.priority)
        .bind(&patch.title)
        .bind(&patch.body)
        .bind(patch.clear_room)
        .bind(patch.room_id)
        .bind(patch.clear_booking)
        .bind(patch.booking_id)
        .bind(patch.is_pinned)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .rows_affected();
        Ok(rows > 0)
    }

    pub async fn find_handover_status_for_update(
        tx: &mut DbTransaction<'_>,
        id: i64,
    ) -> Result<Option<String>, ApiError> {
        sqlx::query_scalar::<_, String>(
            "SELECT status FROM shift_handovers WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn acknowledge_handover_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        user_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE shift_handovers SET
                status = 'acknowledged',
                acknowledged_by = $2,
                acknowledged_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn resolve_handover_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        user_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE shift_handovers SET
                status = 'resolved',
                resolved_by = $2,
                resolved_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_handover_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let rows = sqlx::query("DELETE FROM shift_handovers WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .rows_affected();
        Ok(rows > 0)
    }

    pub async fn list_cashier_shifts(
        pool: &DbPool,
        query: &ListCashierShiftsQuery,
        pagination: Pagination,
    ) -> Result<(Vec<CashierShift>, i64), ApiError> {
        let mut count_qb: QueryBuilder<Postgres> =
            QueryBuilder::new("SELECT COUNT(*)::bigint FROM cashier_shifts cs");
        push_cashier_filters(&mut count_qb, query);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

        let mut list_qb: QueryBuilder<Postgres> = QueryBuilder::new(CASHIER_SHIFT_SELECT);
        push_cashier_filters(&mut list_qb, query);
        list_qb.push(" ORDER BY cs.opened_at DESC, cs.id DESC LIMIT ");
        list_qb.push_bind(pagination.page_size);
        list_qb.push(" OFFSET ");
        list_qb.push_bind(pagination.offset);

        let rows = list_qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((rows.iter().map(row_to_cashier_shift).collect(), total))
    }

    pub async fn list_open_cashier_shifts(
        pool: &DbPool,
        drawer_code: Option<&str>,
        actor_user_id: i64,
    ) -> Result<Vec<CashierShift>, ApiError> {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(CASHIER_SHIFT_SELECT);
        qb.push(" WHERE cs.status = 'open'");
        if let Some(drawer) = drawer_code {
            qb.push(" AND UPPER(cs.drawer_code) = UPPER(");
            qb.push_bind(drawer.to_string());
            qb.push(")");
        }
        qb.push(" ORDER BY (cs.cashier_user_id = ");
        qb.push_bind(actor_user_id);
        qb.push(") DESC, cs.opened_at DESC, cs.id DESC");

        let rows = qb.build().fetch_all(pool).await.map_err(ApiError::from)?;
        Ok(rows.iter().map(row_to_cashier_shift).collect())
    }

    pub async fn find_cashier_shift_by_id(
        pool: &DbPool,
        id: i64,
    ) -> Result<Option<CashierShift>, ApiError> {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(CASHIER_SHIFT_SELECT);
        qb.push(" WHERE cs.id = ");
        qb.push_bind(id);
        let row = qb
            .build()
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(row_to_cashier_shift))
    }

    pub async fn has_open_drawer_tx(
        tx: &mut DbTransaction<'_>,
        drawer_code: &str,
    ) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                SELECT 1 FROM cashier_shifts
                WHERE UPPER(drawer_code) = UPPER($1) AND status = 'open'
            )",
        )
        .bind(drawer_code)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn insert_cashier_shift_tx(
        tx: &mut DbTransaction<'_>,
        shift_date: NaiveDate,
        shift_name: &str,
        drawer_code: &str,
        cashier_user_id: i64,
        opening_float: Decimal,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO cashier_shifts (
                shift_date, shift_name, drawer_code, cashier_user_id, status, opening_float
             ) VALUES ($1, $2, $3, $4, 'open', $5)
             RETURNING id",
        )
        .bind(shift_date)
        .bind(shift_name)
        .bind(drawer_code)
        .bind(cashier_user_id)
        .bind(decimal_to_db(opening_float))
        .fetch_one(&mut **tx)
        .await
        .map_err(|err| {
            if let sqlx::Error::Database(db_err) = &err
                && db_err.code().as_deref() == Some("23505")
            {
                return ApiError::Conflict(format!(
                    "Drawer '{drawer_code}' already has an open cashier shift"
                ));
            }
            ApiError::from(err)
        })
    }

    /// Lock a cashier shift row inside an open transaction and return
    /// `(status, opened_at, opening_float)`.
    pub async fn lock_cashier_shift_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
    ) -> Result<Option<(String, DateTime<Utc>, Decimal)>, ApiError> {
        let row = sqlx::query(
            "SELECT status, opened_at, opening_float
             FROM cashier_shifts
             WHERE id = $1
             FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        Ok(row.map(|r| {
            (
                r.get::<String, _>("status"),
                r.get::<DateTime<Utc>, _>("opened_at"),
                get_decimal(&r, "opening_float"),
            )
        }))
    }

    /// Aggregate completed non-void payments recorded since `opened_at` up to
    /// `CURRENT_TIMESTAMP`, grouped by payment method into the four drawer buckets.
    pub async fn compute_expected_shift_totals_tx(
        tx: &mut DbTransaction<'_>,
        opened_at: DateTime<Utc>,
    ) -> Result<ExpectedShiftTotals, ApiError> {
        let rows = sqlx::query(
            "SELECT
                LOWER(COALESCE(NULLIF(BTRIM(p.payment_method), ''), 'other')) AS method,
                COALESCE(SUM(p.amount), 0) AS total
             FROM payments p
             WHERE p.status = 'completed'
               AND COALESCE(p.payment_type, 'booking') <> 'refund'
               AND p.created_at >= $1
               AND p.created_at <= CURRENT_TIMESTAMP
             GROUP BY 1",
        )
        .bind(opened_at)
        .fetch_all(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        let mut totals = ExpectedShiftTotals::default();
        for row in &rows {
            let method: String = row.get("method");
            let amount = get_decimal(row, "total");
            match classify_payment_method(&method) {
                "cash" => totals.expected_cash += amount,
                "card" => totals.expected_card += amount,
                "bank_transfer" => totals.expected_bank_transfer += amount,
                _ => totals.expected_other += amount,
            }
        }
        totals.expected_cash = totals.expected_cash.round_dp(2);
        totals.expected_card = totals.expected_card.round_dp(2);
        totals.expected_bank_transfer = totals.expected_bank_transfer.round_dp(2);
        totals.expected_other = totals.expected_other.round_dp(2);
        Ok(totals)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn close_cashier_shift_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        totals: &ExpectedShiftTotals,
        counted_cash: Decimal,
        cash_variance: Decimal,
        closing_notes: Option<&str>,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE cashier_shifts SET
                status = 'closed',
                expected_cash = $2,
                expected_card = $3,
                expected_bank_transfer = $4,
                expected_other = $5,
                counted_cash = $6,
                cash_variance = $7,
                closing_notes = $8,
                closed_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(decimal_to_db(totals.expected_cash))
        .bind(decimal_to_db(totals.expected_card))
        .bind(decimal_to_db(totals.expected_bank_transfer))
        .bind(decimal_to_db(totals.expected_other))
        .bind(decimal_to_db(counted_cash))
        .bind(decimal_to_db(cash_variance))
        .bind(closing_notes)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn verify_cashier_shift_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        verified_by: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE cashier_shifts SET
                status = 'verified',
                verified_by = $2,
                verified_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(verified_by)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }
}
