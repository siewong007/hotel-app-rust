//! SQL persistence for Lost & Found items.

use chrono::NaiveDate;
use sqlx::{Postgres, QueryBuilder, Row};

use super::models::{
    ListLostAndFoundQuery, LostAndFoundItem, LostAndFoundPatch, LostAndFoundSummary,
};
use crate::core::db::{DbPool, DbRow, DbTransaction};
use crate::core::error::ApiError;
use crate::utils::pagination::Pagination;
use crate::utils::sanitization::Sanitizer;

const ITEM_SELECT: &str = r#"
    SELECT
        lf.id,
        lf.item_code,
        lf.title,
        lf.category,
        lf.description,
        lf.found_location,
        lf.room_id,
        r.room_number,
        lf.booking_id,
        b.booking_number,
        lf.guest_id,
        COALESCE(NULLIF(BTRIM(g.nick_name), ''), NULLIF(BTRIM(CONCAT_WS(' ', g.first_name, g.last_name)), '')) AS guest_name,
        lf.found_date,
        lf.found_by_name,
        lf.storage_location,
        lf.status,
        lf.claimed_by_name,
        lf.claimed_id_number,
        lf.claimed_at,
        lf.shipping_tracking,
        lf.disposal_notes,
        lf.disposed_at,
        lf.photo_url,
        lf.notes,
        lf.created_by,
        lf.updated_by,
        lf.created_at,
        lf.updated_at
    FROM lost_and_found_items lf
    LEFT JOIN rooms r ON r.id = lf.room_id
    LEFT JOIN bookings b ON b.id = lf.booking_id
    LEFT JOIN guests g ON g.id = lf.guest_id
"#;

fn row_to_item(row: &DbRow) -> LostAndFoundItem {
    LostAndFoundItem {
        id: row.get("id"),
        item_code: row.get("item_code"),
        title: row.get("title"),
        category: row.get("category"),
        description: row.get("description"),
        found_location: row.get("found_location"),
        room_id: row.get("room_id"),
        room_number: row.get("room_number"),
        booking_id: row.get("booking_id"),
        booking_number: row.get("booking_number"),
        guest_id: row.get("guest_id"),
        guest_name: row.get("guest_name"),
        found_date: row.get("found_date"),
        found_by_name: row.get("found_by_name"),
        storage_location: row.get("storage_location"),
        status: row.get("status"),
        claimed_by_name: row.get("claimed_by_name"),
        claimed_id_number: row.get("claimed_id_number"),
        claimed_at: row.get("claimed_at"),
        shipping_tracking: row.get("shipping_tracking"),
        disposal_notes: row.get("disposal_notes"),
        disposed_at: row.get("disposed_at"),
        photo_url: row.get("photo_url"),
        notes: row.get("notes"),
        created_by: row.get("created_by"),
        updated_by: row.get("updated_by"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

fn push_filters(qb: &mut QueryBuilder<Postgres>, query: &ListLostAndFoundQuery) {
    qb.push(" WHERE 1=1");
    if let Some(status) = query.status.as_deref() {
        qb.push(" AND lf.status = ");
        qb.push_bind(status.to_string());
    }
    if let Some(category) = query.category.as_deref() {
        qb.push(" AND LOWER(lf.category) = LOWER(");
        qb.push_bind(category.to_string());
        qb.push(")");
    }
    if let Some(room_id) = query.room_id {
        qb.push(" AND lf.room_id = ");
        qb.push_bind(room_id);
    }
    if let Some(booking_id) = query.booking_id {
        qb.push(" AND lf.booking_id = ");
        qb.push_bind(booking_id);
    }
    if let Some(guest_id) = query.guest_id {
        qb.push(" AND lf.guest_id = ");
        qb.push_bind(guest_id);
    }
    if let Some(from_date) = query.from_date {
        qb.push(" AND lf.found_date >= ");
        qb.push_bind(from_date);
    }
    if let Some(to_date) = query.to_date {
        qb.push(" AND lf.found_date <= ");
        qb.push_bind(to_date);
    }
    if let Some(search) = query.search.as_deref() {
        let trimmed = search.trim();
        if !trimmed.is_empty() {
            let escaped = format!("%{}%", Sanitizer::escape_like_pattern(trimmed));
            qb.push(" AND (lf.item_code ILIKE ");
            qb.push_bind(escaped.clone());
            qb.push(r" ESCAPE '\' OR lf.title ILIKE ");
            qb.push_bind(escaped.clone());
            qb.push(r" ESCAPE '\' OR lf.found_location ILIKE ");
            qb.push_bind(escaped.clone());
            qb.push(r" ESCAPE '\' OR COALESCE(lf.description, '') ILIKE ");
            qb.push_bind(escaped);
            qb.push(r" ESCAPE '\')");
        }
    }
}

pub struct LostAndFoundRepository;

impl LostAndFoundRepository {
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

    pub async fn guest_exists(pool: &DbPool, guest_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM guests WHERE id = $1)")
            .bind(guest_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn list(
        pool: &DbPool,
        query: &ListLostAndFoundQuery,
        pagination: Pagination,
    ) -> Result<(Vec<LostAndFoundItem>, i64), ApiError> {
        let mut count_qb: QueryBuilder<Postgres> =
            QueryBuilder::new("SELECT COUNT(*)::bigint FROM lost_and_found_items lf");
        push_filters(&mut count_qb, query);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

        let mut list_qb: QueryBuilder<Postgres> = QueryBuilder::new(ITEM_SELECT);
        push_filters(&mut list_qb, query);
        list_qb.push(" ORDER BY lf.found_date DESC, lf.created_at DESC, lf.id DESC LIMIT ");
        list_qb.push_bind(pagination.page_size);
        list_qb.push(" OFFSET ");
        list_qb.push_bind(pagination.offset);

        let rows = list_qb
            .build()
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((rows.iter().map(row_to_item).collect(), total))
    }

    pub async fn summary(pool: &DbPool, today: NaiveDate) -> Result<LostAndFoundSummary, ApiError> {
        let cutoff = today - chrono::Duration::days(30);
        let row = sqlx::query(
            "SELECT
                COUNT(*)::bigint AS total,
                COUNT(*) FILTER (WHERE status = 'stored')::bigint AS stored,
                COUNT(*) FILTER (WHERE status = 'matched')::bigint AS matched,
                COUNT(*) FILTER (WHERE status = 'claimed')::bigint AS claimed,
                COUNT(*) FILTER (WHERE status = 'shipped')::bigint AS shipped,
                COUNT(*) FILTER (WHERE status = 'disposed')::bigint AS disposed,
                COUNT(*) FILTER (WHERE status IN ('stored', 'matched'))::bigint AS active_unclaimed,
                COUNT(*) FILTER (WHERE status IN ('stored', 'matched') AND found_date < $1)::bigint AS older_than_30_days
             FROM lost_and_found_items",
        )
        .bind(cutoff)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        Ok(LostAndFoundSummary {
            total: row.get("total"),
            stored: row.get("stored"),
            matched: row.get("matched"),
            claimed: row.get("claimed"),
            shipped: row.get("shipped"),
            disposed: row.get("disposed"),
            active_unclaimed: row.get("active_unclaimed"),
            older_than_30_days: row.get("older_than_30_days"),
        })
    }

    pub async fn find_by_id(pool: &DbPool, id: i64) -> Result<Option<LostAndFoundItem>, ApiError> {
        let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(ITEM_SELECT);
        qb.push(" WHERE lf.id = ");
        qb.push_bind(id);
        let row = qb
            .build()
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(row_to_item))
    }

    /// Generate a unique `LF-YYYYMMDD-XXXX` item code inside the active transaction.
    pub async fn next_item_code_tx(
        tx: &mut DbTransaction<'_>,
        found_date: NaiveDate,
    ) -> Result<String, ApiError> {
        let date_str = found_date.format("%Y%m%d").to_string();
        let lock_key = format!("lost_and_found:{date_str}");
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(&lock_key)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;

        let prefix = format!("LF-{date_str}-");
        let like_pattern = format!("{prefix}%");
        let existing_max: Option<i64> = sqlx::query_scalar(
            "SELECT MAX(SUBSTRING(item_code FROM 13)::bigint)
             FROM lost_and_found_items
             WHERE item_code LIKE $1
               AND SUBSTRING(item_code FROM 13) ~ '^[0-9]+$'",
        )
        .bind(&like_pattern)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        let mut next_seq = existing_max.unwrap_or(0) + 1;
        loop {
            let candidate = format!("{prefix}{next_seq:04}");
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM lost_and_found_items WHERE item_code = $1)",
            )
            .bind(&candidate)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)?;
            if !taken {
                return Ok(candidate);
            }
            next_seq += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_tx(
        tx: &mut DbTransaction<'_>,
        item_code: &str,
        title: &str,
        category: &str,
        description: Option<&str>,
        found_location: &str,
        room_id: Option<i64>,
        booking_id: Option<i64>,
        guest_id: Option<i64>,
        found_date: NaiveDate,
        found_by_name: Option<&str>,
        storage_location: Option<&str>,
        status: &str,
        photo_url: Option<&str>,
        notes: Option<&str>,
        actor_user_id: i64,
    ) -> Result<i64, ApiError> {
        sqlx::query_scalar::<_, i64>(
            "INSERT INTO lost_and_found_items (
                item_code, title, category, description, found_location,
                room_id, booking_id, guest_id, found_date, found_by_name,
                storage_location, status, photo_url, notes, created_by, updated_by
             ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10,
                $11, $12, $13, $14, $15, $15
             )
             RETURNING id",
        )
        .bind(item_code)
        .bind(title)
        .bind(category)
        .bind(description)
        .bind(found_location)
        .bind(room_id)
        .bind(booking_id)
        .bind(guest_id)
        .bind(found_date)
        .bind(found_by_name)
        .bind(storage_location)
        .bind(status)
        .bind(photo_url)
        .bind(notes)
        .bind(actor_user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn lock_status_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
    ) -> Result<Option<(String, String)>, ApiError> {
        let row = sqlx::query(
            "SELECT item_code, status FROM lost_and_found_items WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(row.map(|r| (r.get("item_code"), r.get("status"))))
    }

    pub async fn update_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        patch: &LostAndFoundPatch,
        actor_user_id: i64,
    ) -> Result<bool, ApiError> {
        let rows = sqlx::query(
            "UPDATE lost_and_found_items SET
                title = COALESCE($2, title),
                category = COALESCE($3, category),
                description = COALESCE($4, description),
                found_location = COALESCE($5, found_location),
                room_id = CASE WHEN $6 THEN NULL ELSE COALESCE($7, room_id) END,
                booking_id = CASE WHEN $8 THEN NULL ELSE COALESCE($9, booking_id) END,
                guest_id = CASE WHEN $10 THEN NULL ELSE COALESCE($11, guest_id) END,
                found_date = COALESCE($12, found_date),
                found_by_name = COALESCE($13, found_by_name),
                storage_location = COALESCE($14, storage_location),
                status = COALESCE($15, status),
                photo_url = COALESCE($16, photo_url),
                notes = COALESCE($17, notes),
                updated_by = $18,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(&patch.title)
        .bind(&patch.category)
        .bind(&patch.description)
        .bind(&patch.found_location)
        .bind(patch.clear_room)
        .bind(patch.room_id)
        .bind(patch.clear_booking)
        .bind(patch.booking_id)
        .bind(patch.clear_guest)
        .bind(patch.guest_id)
        .bind(patch.found_date)
        .bind(&patch.found_by_name)
        .bind(&patch.storage_location)
        .bind(&patch.status)
        .bind(&patch.photo_url)
        .bind(&patch.notes)
        .bind(actor_user_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .rows_affected();
        Ok(rows > 0)
    }

    pub async fn mark_claimed_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        claimed_by_name: &str,
        claimed_id_number: Option<&str>,
        notes: Option<&str>,
        actor_user_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE lost_and_found_items SET
                status = 'claimed',
                claimed_by_name = $2,
                claimed_id_number = COALESCE($3, claimed_id_number),
                claimed_at = CURRENT_TIMESTAMP,
                notes = COALESCE($4, notes),
                updated_by = $5,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(claimed_by_name)
        .bind(claimed_id_number)
        .bind(notes)
        .bind(actor_user_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn mark_shipped_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        shipping_tracking: &str,
        claimed_by_name: Option<&str>,
        notes: Option<&str>,
        actor_user_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE lost_and_found_items SET
                status = 'shipped',
                shipping_tracking = $2,
                claimed_by_name = COALESCE($3, claimed_by_name),
                claimed_at = COALESCE(claimed_at, CURRENT_TIMESTAMP),
                notes = COALESCE($4, notes),
                updated_by = $5,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(shipping_tracking)
        .bind(claimed_by_name)
        .bind(notes)
        .bind(actor_user_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn mark_disposed_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        disposal_notes: Option<&str>,
        actor_user_id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE lost_and_found_items SET
                status = 'disposed',
                disposal_notes = COALESCE($2, disposal_notes),
                disposed_at = CURRENT_TIMESTAMP,
                updated_by = $3,
                updated_at = CURRENT_TIMESTAMP
             WHERE id = $1",
        )
        .bind(id)
        .bind(disposal_notes)
        .bind(actor_user_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let rows = sqlx::query("DELETE FROM lost_and_found_items WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .rows_affected();
        Ok(rows > 0)
    }
}
