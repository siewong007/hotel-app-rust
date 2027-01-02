use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::Row;

use super::models::{
    AllocatedRoom, BookingInsert, GuestBookingConfirmation, GuestContact,
    OnlineInventoryAllocation, RoomTypeInventory, SmokingPreference, VoucherPricing,
};
use super::validation::ValidatedAnonymousGuest;
use crate::core::db::{DbPool, DbRow, DbTransaction, decimal_to_db, opt_decimal_to_db};
use crate::core::error::ApiError;
use crate::models::row_mappers::{get_bool, get_decimal, get_opt_decimal};

const ACTIVE_BOOKING_STATUSES: &str = "'confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary'";

fn room_block_not_exists_sql(check_in_param: &str, check_out_param: &str) -> String {
    format!(
        "NOT EXISTS (SELECT 1 FROM room_blocks rb \
         WHERE rb.room_id = r.id AND rb.status = 'active' \
         AND daterange(rb.start_date, GREATEST(rb.end_date, rb.start_date + 1), '[)') \
             && daterange({check_in_param}::date, GREATEST({check_out_param}::date, {check_in_param}::date + 1), '[)'))"
    )
}

fn json_string_list(row: &DbRow, column: &str) -> Vec<String> {
    if let Ok(Some(value)) = row.try_get::<Option<serde_json::Value>, _>(column) {
        return serde_json::from_value(value).unwrap_or_default();
    }
    row.try_get::<Option<String>, _>(column)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_default()
}

fn inventory_from_row(row: &DbRow) -> RoomTypeInventory {
    RoomTypeInventory {
        id: row.try_get("id").unwrap_or_default(),
        code: row.try_get("code").unwrap_or_default(),
        name: row.try_get("name").unwrap_or_default(),
        description: row.try_get("description").ok().flatten(),
        base_price: get_decimal(row, "base_price"),
        weekday_rate: get_opt_decimal(row, "weekday_rate"),
        weekend_rate: get_opt_decimal(row, "weekend_rate"),
        max_occupancy: row.try_get("max_occupancy").unwrap_or(2),
        bed_type: row.try_get("bed_type").ok().flatten(),
        bed_count: row.try_get("bed_count").ok().flatten(),
        images: json_string_list(row, "images"),
        features: json_string_list(row, "features"),
        available_rooms: row.try_get("available_rooms").unwrap_or_default(),
    }
}

fn confirmation_from_row(row: &DbRow) -> GuestBookingConfirmation {
    GuestBookingConfirmation {
        booking_id: row.try_get("id").unwrap_or_default(),
        booking_number: row.try_get("booking_number").unwrap_or_default(),
        room_type_name: row.try_get("room_type_name").unwrap_or_default(),
        check_in_date: row
            .try_get("check_in_date")
            .unwrap_or_else(|_| Utc::now().date_naive()),
        check_out_date: row
            .try_get("check_out_date")
            .unwrap_or_else(|_| Utc::now().date_naive()),
        status: row.try_get("status").unwrap_or_default(),
        payment_status: row.try_get("payment_status").unwrap_or_default(),
        currency: row
            .try_get("currency")
            .unwrap_or_else(|_| "MYR".to_string()),
        subtotal: get_decimal(row, "subtotal"),
        discount_amount: get_decimal(row, "discount_amount"),
        tax_amount: get_decimal(row, "tourism_tax_amount"),
        total_amount: get_decimal(row, "total_amount")
            + get_decimal(row, "tourism_tax_amount")
            + get_decimal(row, "extra_bed_charge"),
        created_at: row.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        smoking_preference: row
            .try_get::<Option<String>, _>("smoking_preference")
            .ok()
            .flatten(),
        access_token: None,
        access_token_expires_at: row
            .try_get::<Option<chrono::DateTime<Utc>>, _>("pre_checkin_token_expires_at")
            .ok()
            .flatten(),
    }
}

/// Stay/pricing context used to test voucher eligibility.
pub struct VoucherEligibilityQuery<'a> {
    pub guest_id: i64,
    pub room_type_id: i64,
    pub check_in: NaiveDate,
    pub check_out: NaiveDate,
    pub nights: i64,
    pub subtotal: Decimal,
    pub currency: &'a str,
    /// The channel the booking would land on. A promotion with a non-empty
    /// `promotion_channels` set only redeems when the channel is in the set;
    /// `None` (channel unresolved) therefore fails closed for targeted
    /// campaigns and passes for untargeted ones.
    pub booking_channel_id: Option<i64>,
}

/// One night's share of a redemption. `discount_amount` combines the
/// complimentary-credit share and the voucher share so allocations always
/// reconcile with the parent `voucher_redemptions` row.
pub struct VoucherRedemptionAllocation {
    pub stay_date: NaiveDate,
    pub gross_amount: Decimal,
    pub discount_amount: Decimal,
    pub net_amount: Decimal,
}

/// Amounts recorded when a voucher is redeemed against a booking.
pub struct VoucherRedemptionValues<'a> {
    pub voucher: &'a VoucherPricing,
    pub booking_id: i64,
    pub guest_id: i64,
    pub actor_user_id: Option<i64>,
    pub subtotal: Decimal,
    pub discount_amount: Decimal,
    pub total_amount: Decimal,
    /// Per-night split of `discount_amount`/`total_amount`; one row per stay
    /// night, persisted to `voucher_redemption_allocations`.
    pub allocations: Vec<VoucherRedemptionAllocation>,
}

pub struct GuestBookingRepository;

impl GuestBookingRepository {
    pub async fn online_allocations_for_stay_batch(
        pool: &DbPool,
        room_type_ids: &[i64],
        check_in: NaiveDate,
        check_out: NaiveDate,
    ) -> Result<HashMap<i64, (i64, bool)>, ApiError> {
        if room_type_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = sqlx::query(
            "SELECT room_type_id, \
                    COALESCE(MAX(walk_in_reserved_rooms), 0)::bigint AS reserved, \
                    COALESCE(BOOL_AND(online_booking_enabled), true) AS enabled \
             FROM online_inventory_allocations \
             WHERE room_type_id = ANY($1) AND stay_date >= $2 AND stay_date < $3 \
             GROUP BY room_type_id",
        )
        .bind(room_type_ids)
        .bind(check_in)
        .bind(check_out)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        let mut map = HashMap::with_capacity(rows.len());
        for row in rows {
            let room_type_id: i64 = row.try_get("room_type_id").unwrap_or_default();
            let reserved: i64 = row.try_get("reserved").unwrap_or_default();
            let enabled: bool = row.try_get("enabled").unwrap_or(true);
            map.insert(room_type_id, (reserved, enabled));
        }
        Ok(map)
    }

    pub async fn online_allocation_for_stay(
        pool: &DbPool,
        room_type_id: i64,
        check_in: NaiveDate,
        check_out: NaiveDate,
    ) -> Result<(i64, bool), ApiError> {
        let row = sqlx::query("SELECT COALESCE(MAX(walk_in_reserved_rooms), 0)::bigint AS reserved, COALESCE(BOOL_AND(online_booking_enabled), true) AS enabled FROM online_inventory_allocations WHERE room_type_id = $1 AND stay_date >= $2 AND stay_date < $3")
        .bind(room_type_id)
        .bind(check_in)
        .bind(check_out)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;
        Ok((
            row.try_get("reserved").unwrap_or_default(),
            row.try_get("enabled").unwrap_or(true),
        ))
    }

    pub async fn list_online_inventory(
        pool: &DbPool,
        stay_date: NaiveDate,
    ) -> Result<Vec<OnlineInventoryAllocation>, ApiError> {
        Self::list_online_inventory_range(pool, stay_date, stay_date).await
    }

    /// One row per active room type per date in `[from, to]` (inclusive).
    /// `standard_price` resolves the nightly rate a guest pays without a custom
    /// override — weekday/weekend rate, then base price — mirroring
    /// `nightly_rates` precedence in the service. Rate plans are a staff-side
    /// tool and never feed public pricing.
    pub async fn list_online_inventory_range(
        pool: &DbPool,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<OnlineInventoryAllocation>, ApiError> {
        let rows = sqlx::query(r#"
                WITH dates AS (
                    SELECT generate_series($1::date, $2::date, interval '1 day')::date AS stay_date
                ),
                phys AS (
                    SELECT r.room_type_id, COUNT(*)::bigint AS cnt
                    FROM rooms r
                    WHERE r.is_active = true
                      AND COALESCE(r.status, 'available') NOT IN ('maintenance', 'out_of_order')
                    GROUP BY r.room_type_id
                ),
                blocked_or_occupied AS (
                    SELECT r.room_type_id, gs::date AS stay_date, r.id AS room_id
                    FROM bookings b
                    JOIN rooms r ON r.id = b.room_id
                    CROSS JOIN LATERAL generate_series(
                        GREATEST(b.check_in_date, $1::date),
                        LEAST(GREATEST(b.check_out_date, b.check_in_date + 1) - 1, $2::date),
                        interval '1 day'
                    ) AS gs
                    WHERE r.is_active = true
                      AND COALESCE(r.status, 'available') NOT IN ('maintenance', 'out_of_order')
                      AND b.status IN ('confirmed', 'checked_in', 'auto_checked_in', 'late_checkout', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary')
                      AND b.check_in_date <= $2::date
                      AND GREATEST(b.check_out_date, b.check_in_date + 1) > $1::date
                    UNION
                    SELECT r.room_type_id, gs::date AS stay_date, r.id AS room_id
                    FROM room_blocks rb
                    JOIN rooms r ON r.id = rb.room_id
                    CROSS JOIN LATERAL generate_series(
                        GREATEST(rb.start_date, $1::date),
                        LEAST(GREATEST(rb.end_date, rb.start_date + 1) - 1, $2::date),
                        interval '1 day'
                    ) AS gs
                    WHERE r.is_active = true
                      AND COALESCE(r.status, 'available') NOT IN ('maintenance', 'out_of_order')
                      AND rb.status = 'active'
                      AND rb.start_date <= $2::date
                      AND GREATEST(rb.end_date, rb.start_date + 1) > $1::date
                ),
                occupied AS (
                    SELECT room_type_id, stay_date, COUNT(DISTINCT room_id)::bigint AS cnt
                    FROM blocked_or_occupied
                    GROUP BY room_type_id, stay_date
                )
                SELECT rt.id AS room_type_id, rt.code AS room_type_code, rt.name AS room_type_name,
                       d.stay_date,
                       GREATEST(COALESCE(p.cnt, 0) - COALESCE(o.cnt, 0), 0)::bigint AS physical_available_rooms,
                       COALESCE(a.walk_in_reserved_rooms, 0) AS walk_in_reserved_rooms,
                       COALESCE(a.online_booking_enabled, true) AS online_booking_enabled,
                       a.custom_price::text AS custom_price,
                       (a.room_type_id IS NOT NULL) AS is_override,
                       a.updated_at,
                       COALESCE(
                           CASE WHEN extract(isodow FROM d.stay_date) IN (6, 7)
                                THEN rt.weekend_rate ELSE rt.weekday_rate END,
                           rt.base_price)::text AS standard_price
                FROM room_types rt
                CROSS JOIN dates d
                LEFT JOIN phys p ON p.room_type_id = rt.id
                LEFT JOIN occupied o ON o.room_type_id = rt.id AND o.stay_date = d.stay_date
                LEFT JOIN online_inventory_allocations a ON a.room_type_id = rt.id AND a.stay_date = d.stay_date
                WHERE rt.is_active = true
                ORDER BY rt.name, d.stay_date
            "#)
        .bind(from)
        .bind(to)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let stay_date: NaiveDate = row.try_get("stay_date").unwrap_or(from);
                let physical: i64 = row.try_get("physical_available_rooms").unwrap_or_default();
                let reserved: i32 = row.try_get("walk_in_reserved_rooms").unwrap_or_default();
                let enabled: bool = row.try_get("online_booking_enabled").unwrap_or(true);
                OnlineInventoryAllocation {
                    room_type_id: row.try_get("room_type_id").unwrap_or_default(),
                    room_type_code: row.try_get("room_type_code").unwrap_or_default(),
                    room_type_name: row.try_get("room_type_name").unwrap_or_default(),
                    stay_date,
                    physical_available_rooms: physical,
                    walk_in_reserved_rooms: reserved,
                    online_booking_enabled: enabled,
                    custom_price: get_opt_decimal(&row, "custom_price"),
                    standard_price: get_decimal(&row, "standard_price"),
                    is_override: row.try_get("is_override").unwrap_or(false),
                    online_available_rooms: if enabled {
                        (physical - i64::from(reserved)).max(0)
                    } else {
                        0
                    },
                    updated_at: row.try_get("updated_at").unwrap_or(None),
                }
            })
            .collect())
    }

    /// Upserts one allocation cell inside an existing transaction. Locks the
    /// room type row first so a concurrent room-type delete can't orphan the
    /// allocation — repeated locks within one tx are cheap no-ops.
    pub async fn upsert_online_inventory_tx(
        tx: &mut DbTransaction<'_>,
        room_type_id: i64,
        stay_date: NaiveDate,
        reserved: i32,
        enabled: bool,
        custom_price: Option<Decimal>,
        updated_by: Option<i64>,
    ) -> Result<(), ApiError> {
        Self::lock_room_type_tx(tx, room_type_id).await?;
        sqlx::query("INSERT INTO online_inventory_allocations (room_type_id, stay_date, walk_in_reserved_rooms, online_booking_enabled, custom_price, updated_by) VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (room_type_id, stay_date) DO UPDATE SET walk_in_reserved_rooms = EXCLUDED.walk_in_reserved_rooms, online_booking_enabled = EXCLUDED.online_booking_enabled, custom_price = EXCLUDED.custom_price, updated_by = EXCLUDED.updated_by, updated_at = CURRENT_TIMESTAMP")
        .bind(room_type_id).bind(stay_date).bind(reserved).bind(enabled)
        .bind(opt_decimal_to_db(custom_price)).bind(updated_by)
        .execute(&mut **tx).await.map_err(ApiError::from)?;
        Ok(())
    }

    /// Deletes one allocation cell inside an existing transaction, returning the
    /// cell to defaults (open, zero hold, standard rate).
    pub async fn delete_online_inventory_tx(
        tx: &mut DbTransaction<'_>,
        room_type_id: i64,
        stay_date: NaiveDate,
    ) -> Result<(), ApiError> {
        Self::lock_room_type_tx(tx, room_type_id).await?;
        sqlx::query(
            "DELETE FROM online_inventory_allocations WHERE room_type_id = $1 AND stay_date = $2",
        )
        .bind(room_type_id)
        .bind(stay_date)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    /// Creates a cell only if no row exists yet — the client saw no stored
    /// row, so a row another admin created meanwhile is a conflict. Returns
    /// `false` (writing nothing) when the row already exists.
    #[allow(clippy::too_many_arguments)]
    pub async fn insert_online_inventory_if_absent_tx(
        tx: &mut DbTransaction<'_>,
        room_type_id: i64,
        stay_date: NaiveDate,
        reserved: i32,
        enabled: bool,
        custom_price: Option<Decimal>,
        updated_by: Option<i64>,
    ) -> Result<bool, ApiError> {
        Self::lock_room_type_tx(tx, room_type_id).await?;
        let inserted = sqlx::query_scalar::<_, i64>(
            "INSERT INTO online_inventory_allocations \
             (room_type_id, stay_date, walk_in_reserved_rooms, online_booking_enabled, custom_price, updated_by) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (room_type_id, stay_date) DO NOTHING \
             RETURNING room_type_id",
        )
        .bind(room_type_id)
        .bind(stay_date)
        .bind(reserved)
        .bind(enabled)
        .bind(opt_decimal_to_db(custom_price))
        .bind(updated_by)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(inserted.is_some())
    }

    /// Updates a cell only if its row still carries `expected_updated_at`.
    /// Under READ COMMITTED a concurrent writer's committed change makes the
    /// re-evaluated WHERE fail, so a stale save updates nothing and returns
    /// `false`. A row deleted meanwhile is also `false`.
    #[allow(clippy::too_many_arguments)]
    pub async fn update_online_inventory_if_unchanged_tx(
        tx: &mut DbTransaction<'_>,
        room_type_id: i64,
        stay_date: NaiveDate,
        reserved: i32,
        enabled: bool,
        custom_price: Option<Decimal>,
        updated_by: Option<i64>,
        expected_updated_at: DateTime<Utc>,
    ) -> Result<bool, ApiError> {
        Self::lock_room_type_tx(tx, room_type_id).await?;
        let result = sqlx::query(
            "UPDATE online_inventory_allocations \
             SET walk_in_reserved_rooms = $3, online_booking_enabled = $4, custom_price = $5, \
                 updated_by = $6, updated_at = clock_timestamp() \
             WHERE room_type_id = $1 AND stay_date = $2 AND updated_at = $7",
        )
        .bind(room_type_id)
        .bind(stay_date)
        .bind(reserved)
        .bind(enabled)
        .bind(opt_decimal_to_db(custom_price))
        .bind(updated_by)
        .bind(expected_updated_at)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() == 1)
    }

    /// Deletes a cell only if it is still in the state the client read:
    /// `Some(ts)` — the row still carries that `updated_at`; `None` — the
    /// client saw no row, so any row found now is a conflict. Returns `false`
    /// (deleting nothing) on a mismatch.
    pub async fn delete_online_inventory_if_unchanged_tx(
        tx: &mut DbTransaction<'_>,
        room_type_id: i64,
        stay_date: NaiveDate,
        expected_updated_at: Option<DateTime<Utc>>,
    ) -> Result<bool, ApiError> {
        Self::lock_room_type_tx(tx, room_type_id).await?;
        match expected_updated_at {
            Some(expected) => {
                let result = sqlx::query(
                    "DELETE FROM online_inventory_allocations \
                     WHERE room_type_id = $1 AND stay_date = $2 AND updated_at = $3",
                )
                .bind(room_type_id)
                .bind(stay_date)
                .bind(expected)
                .execute(&mut **tx)
                .await
                .map_err(ApiError::from)?;
                Ok(result.rows_affected() == 1)
            }
            None => {
                let exists = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM online_inventory_allocations \
                     WHERE room_type_id = $1 AND stay_date = $2)",
                )
                .bind(room_type_id)
                .bind(stay_date)
                .fetch_one(&mut **tx)
                .await
                .map_err(ApiError::from)?;
                Ok(!exists)
            }
        }
    }

    pub async fn online_custom_prices_for_stay_batch(
        pool: &DbPool,
        room_type_ids: &[i64],
        check_in: NaiveDate,
        check_out: NaiveDate,
    ) -> Result<HashMap<i64, HashMap<NaiveDate, Decimal>>, ApiError> {
        if room_type_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = sqlx::query(
            "SELECT room_type_id, stay_date, custom_price::text AS custom_price \
             FROM online_inventory_allocations \
             WHERE room_type_id = ANY($1) \
               AND stay_date >= $2 AND stay_date < $3 \
               AND custom_price IS NOT NULL",
        )
        .bind(room_type_ids)
        .bind(check_in)
        .bind(check_out)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        let mut grouped: HashMap<i64, HashMap<NaiveDate, Decimal>> =
            HashMap::with_capacity(room_type_ids.len());
        for row in rows {
            let room_type_id: i64 = row.try_get("room_type_id").unwrap_or_default();
            let stay_date: NaiveDate = row.try_get("stay_date").unwrap_or(check_in);
            let custom_price = get_decimal(&row, "custom_price");
            grouped
                .entry(room_type_id)
                .or_default()
                .insert(stay_date, custom_price);
        }
        Ok(grouped)
    }

    pub async fn online_custom_prices_for_stay(
        pool: &DbPool,
        room_type_id: i64,
        check_in: NaiveDate,
        check_out: NaiveDate,
    ) -> Result<HashMap<NaiveDate, Decimal>, ApiError> {
        let rows = sqlx::query("SELECT stay_date, custom_price::text AS custom_price FROM online_inventory_allocations WHERE room_type_id = $1 AND stay_date >= $2 AND stay_date < $3 AND custom_price IS NOT NULL")
        .bind(room_type_id)
        .bind(check_in)
        .bind(check_out)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        Ok(rows
            .into_iter()
            .map(|row| {
                (
                    row.try_get("stay_date").unwrap_or(check_in),
                    get_decimal(&row, "custom_price"),
                )
            })
            .collect())
    }

    async fn lock_room_type_tx(
        tx: &mut DbTransaction<'_>,
        room_type_id: i64,
    ) -> Result<(), ApiError> {
        let id = sqlx::query_scalar::<_, i64>("SELECT id FROM room_types WHERE id = $1 FOR UPDATE")
            .bind(room_type_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        id.ok_or_else(|| ApiError::NotFound("Room type not found".to_string()))?;
        Ok(())
    }

    pub async fn ensure_online_room_available_tx(
        tx: &mut DbTransaction<'_>,
        room_type_id: i64,
        check_in: NaiveDate,
        check_out: NaiveDate,
    ) -> Result<(), ApiError> {
        Self::lock_room_type_tx(tx, room_type_id).await?;
        let allocation = sqlx::query("SELECT COALESCE(MAX(walk_in_reserved_rooms), 0)::bigint AS reserved, COALESCE(BOOL_AND(online_booking_enabled), true) AS enabled FROM online_inventory_allocations WHERE room_type_id = $1 AND stay_date >= $2 AND stay_date < $3")
        .bind(room_type_id)
        .bind(check_in)
        .bind(check_out)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        let reserved: i64 = allocation.try_get("reserved").unwrap_or_default();
        let enabled: bool = allocation.try_get("enabled").unwrap_or(true);
        if !enabled {
            return Err(ApiError::Conflict(
                "Online booking was closed for one or more selected dates. Please review the refreshed availability."
                    .to_string(),
            ));
        }

        let block_guard = room_block_not_exists_sql("$2", "$3");
        let available: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT COUNT(*)::bigint FROM rooms r WHERE r.room_type_id = $1 AND r.is_active = true AND COALESCE(r.status, 'available') NOT IN ('maintenance', 'out_of_order') AND NOT EXISTS (SELECT 1 FROM bookings b WHERE b.room_id = r.id AND b.status IN ({ACTIVE_BOOKING_STATUSES}) AND daterange(b.check_in_date, GREATEST(b.check_out_date, b.check_in_date + 1), '[)') && daterange($2::date, GREATEST($3::date, $2::date + 1), '[)')) AND {block_guard}"
            )))
        .bind(room_type_id)
        .bind(check_in)
        .bind(check_out)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        if available <= reserved {
            return Err(ApiError::Conflict(
                "Online room availability changed. Please review the refreshed options before confirming."
                    .to_string(),
            ));
        }
        Ok(())
    }
    pub async fn guest_contact(pool: &DbPool, guest_id: i64) -> Result<GuestContact, ApiError> {
        let row = sqlx::query(
            r#"
                SELECT g.nick_name, g.email, g.language_preference,
                       (SELECT u.id FROM users u
                        WHERE u.guest_id = g.id AND u.user_type::text = 'guest'
                        ORDER BY u.id LIMIT 1) AS actor_user_id
                FROM guests g WHERE g.id = $1
            "#,
        )
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(GuestContact {
            actor_user_id: row.try_get("actor_user_id").ok().flatten(),
            nick_name: row.try_get("nick_name").unwrap_or_default(),
            email: row.try_get("email").ok().flatten(),
            language_preference: row.try_get("language_preference").ok().flatten(),
        })
    }

    pub async fn list_inventory(
        pool: &DbPool,
        check_in: NaiveDate,
        check_out: NaiveDate,
        occupancy: i32,
    ) -> Result<Vec<RoomTypeInventory>, ApiError> {
        let block_guard = room_block_not_exists_sql("$1", "$2");
        let sql = format!(
            r#"
                SELECT rt.id, rt.code, rt.name, rt.description,
                       rt.base_price::text AS base_price,
                       rt.weekday_rate::text AS weekday_rate,
                       rt.weekend_rate::text AS weekend_rate,
                       rt.max_occupancy, rt.bed_type, rt.bed_count,
                       rt.images, rt.features,
                       COUNT(r.id)::bigint AS available_rooms
                FROM room_types rt
                JOIN rooms r ON r.room_type_id = rt.id
                WHERE rt.is_active = true
                  AND rt.max_occupancy >= $3
                  AND r.is_active = true
                  AND COALESCE(r.status, 'available') NOT IN ('maintenance', 'out_of_order')
                  AND NOT EXISTS (
                    SELECT 1 FROM bookings b
                    WHERE b.room_id = r.id
                      AND b.status IN ({ACTIVE_BOOKING_STATUSES})
                      AND daterange(
                          b.check_in_date,
                          GREATEST(b.check_out_date, b.check_in_date + 1),
                          '[)'
                      ) && daterange(
                          $1::date,
                          GREATEST($2::date, $1::date + 1),
                          '[)'
                      )
                  )
                  AND {block_guard}
                GROUP BY rt.id, rt.code, rt.name, rt.description, rt.base_price,
                         rt.weekday_rate, rt.weekend_rate, rt.max_occupancy,
                         rt.bed_type, rt.bed_count, rt.images, rt.features, rt.sort_order
                ORDER BY rt.sort_order, rt.name
                "#
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(check_in)
            .bind(check_out)
            .bind(occupancy)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(inventory_from_row).collect())
    }

    /// Active room types for the public site — names, codes and photos only;
    /// no pricing or availability (those come from the offers/quote endpoints).
    pub async fn list_public_room_types(
        pool: &DbPool,
    ) -> Result<Vec<super::models::PublicRoomType>, ApiError> {
        let rows = sqlx::query(
            "SELECT id, name, code, description, images, sort_order FROM room_types WHERE is_active = true ORDER BY sort_order, name",
        )
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(rows
            .iter()
            .map(|row| super::models::PublicRoomType {
                id: row.get("id"),
                name: row.get("name"),
                code: row.get("code"),
                description: row.try_get("description").ok().flatten(),
                images: json_string_list(row, "images"),
                sort_order: row.try_get("sort_order").unwrap_or(0),
            })
            .collect())
    }

    pub async fn find_inventory(
        pool: &DbPool,
        room_type_id: i64,
        check_in: NaiveDate,
        check_out: NaiveDate,
        occupancy: i32,
    ) -> Result<RoomTypeInventory, ApiError> {
        if let Some(found) = Self::list_inventory(pool, check_in, check_out, occupancy)
            .await?
            .into_iter()
            .find(|room_type| room_type.id == room_type_id)
        {
            return Ok(found);
        }
        // Not listed: tell a room that is too small for the party apart from
        // one that is sold out, so the guest knows to pick a bigger room.
        let max_occupancy: Option<i32> = sqlx::query_scalar(
            "SELECT max_occupancy FROM room_types WHERE id = $1 AND is_active = true",
        )
        .bind(room_type_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;
        Err(room_unavailable_error(max_occupancy, occupancy))
    }

    pub async fn eligible_voucher(
        pool: &DbPool,
        voucher_id: i64,
        query: VoucherEligibilityQuery<'_>,
    ) -> Result<VoucherPricing, ApiError> {
        let VoucherEligibilityQuery {
            guest_id,
            room_type_id,
            check_in,
            check_out,
            nights,
            subtotal,
            currency,
            booking_channel_id,
        } = query;
        let today = crate::core::db::hotel_today(pool)
            .await
            .map_err(ApiError::from)?;
        let row = sqlx::query(r#"
                SELECT v.id AS voucher_id, p.id AS promotion_id, p.name AS promotion_name,
                       p.discount_type, p.discount_value::text AS discount_value,
                       p.max_discount_amount::text AS max_discount_amount,
                       p.is_cancellable
                FROM vouchers v JOIN promotions p ON p.id = v.promotion_id
                WHERE v.id = $1 AND v.guest_id = $2 AND v.status = 'available'
                  AND v.uses_count < v.max_uses
                  AND (v.expires_at IS NULL OR v.expires_at > CURRENT_TIMESTAMP)
                  AND p.status = 'published'
                  AND (p.budget_cap IS NULL OR p.budget_spent < p.budget_cap)
                  AND (p.stay_starts_on IS NULL OR p.stay_starts_on <= $4)
                  AND (p.stay_ends_on IS NULL OR p.stay_ends_on >= $5)
                  AND (p.min_nights IS NULL OR p.min_nights <= $6)
                  AND (p.max_nights IS NULL OR p.max_nights >= $6)
                  AND p.min_subtotal <= $7
                  AND p.currency = $8
                  AND (p.advance_booking_min_days IS NULL OR ($4::date - $10::date) >= p.advance_booking_min_days)
                  AND (p.advance_booking_max_days IS NULL OR ($4::date - $10::date) <= p.advance_booking_max_days)
                  AND (p.allowed_checkin_days IS NULL OR cardinality(p.allowed_checkin_days) = 0
                    OR EXTRACT(ISODOW FROM $4::date)::smallint = ANY(p.allowed_checkin_days))
                  AND (p.allowed_stay_days IS NULL OR cardinality(p.allowed_stay_days) = 0
                    OR NOT EXISTS (
                        SELECT 1 FROM generate_series($4::date, ($5::date - INTERVAL '1 day')::date, INTERVAL '1 day') AS d(stay_date)
                        WHERE NOT (EXTRACT(ISODOW FROM d.stay_date)::smallint = ANY(p.allowed_stay_days))
                    ))
                  AND (NOT EXISTS (SELECT 1 FROM promotion_room_types pr0 WHERE pr0.promotion_id = p.id)
                    OR EXISTS (SELECT 1 FROM promotion_room_types pr WHERE pr.promotion_id = p.id AND pr.room_type_id = $3))
                  AND (NOT EXISTS (SELECT 1 FROM promotion_channels pc0 WHERE pc0.promotion_id = p.id)
                    OR EXISTS (SELECT 1 FROM promotion_channels pc WHERE pc.promotion_id = p.id AND pc.booking_channel_id = $9))
                  AND (NOT EXISTS (SELECT 1 FROM promotion_loyalty_tiers plt0 WHERE plt0.promotion_id = p.id)
                    OR EXISTS (
                        SELECT 1 FROM promotion_loyalty_tiers plt
                        JOIN loyalty_accounts la ON la.current_tier_id = plt.loyalty_tier_id
                        JOIN loyalty_members lm ON lm.id = la.member_id
                        WHERE plt.promotion_id = p.id AND lm.guest_id = $2 AND lm.status = 'active'
                    ))
            "#)
        .bind(voucher_id)
        .bind(guest_id)
        .bind(room_type_id)
        .bind(check_in)
        .bind(check_out)
        .bind(nights)
        .bind(decimal_to_db(subtotal))
        .bind(currency)
        .bind(booking_channel_id)
        .bind(today)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::Conflict("This voucher is not eligible for the selected stay".to_string())
        })?;
        Ok(VoucherPricing {
            voucher_id: row.try_get("voucher_id").unwrap_or_default(),
            promotion_id: row.try_get("promotion_id").unwrap_or_default(),
            promotion_name: row.try_get("promotion_name").unwrap_or_default(),
            discount_type: row.try_get("discount_type").unwrap_or_default(),
            discount_value: get_decimal(&row, "discount_value"),
            max_discount_amount: get_opt_decimal(&row, "max_discount_amount"),
            is_cancellable: get_bool(&row, "is_cancellable"),
        })
    }

    pub async fn eligible_voucher_ids(
        pool: &DbPool,
        query: VoucherEligibilityQuery<'_>,
    ) -> Result<Vec<i64>, ApiError> {
        let VoucherEligibilityQuery {
            guest_id,
            room_type_id,
            check_in,
            check_out,
            nights,
            subtotal,
            currency,
            booking_channel_id,
        } = query;
        let today = crate::core::db::hotel_today(pool)
            .await
            .map_err(ApiError::from)?;
        sqlx::query_scalar(r#"
                SELECT v.id
                FROM vouchers v JOIN promotions p ON p.id = v.promotion_id
                WHERE v.guest_id = $1 AND v.status = 'available'
                  AND v.uses_count < v.max_uses
                  AND (v.expires_at IS NULL OR v.expires_at > CURRENT_TIMESTAMP)
                  AND p.status = 'published'
                  AND (p.budget_cap IS NULL OR p.budget_spent < p.budget_cap)
                  AND (p.stay_starts_on IS NULL OR p.stay_starts_on <= $3)
                  AND (p.stay_ends_on IS NULL OR p.stay_ends_on >= $4)
                  AND (p.min_nights IS NULL OR p.min_nights <= $5)
                  AND (p.max_nights IS NULL OR p.max_nights >= $5)
                  AND p.min_subtotal <= $6
                  AND p.currency = $7
                  AND (p.advance_booking_min_days IS NULL OR ($3::date - $9::date) >= p.advance_booking_min_days)
                  AND (p.advance_booking_max_days IS NULL OR ($3::date - $9::date) <= p.advance_booking_max_days)
                  AND (p.allowed_checkin_days IS NULL OR cardinality(p.allowed_checkin_days) = 0
                    OR EXTRACT(ISODOW FROM $3::date)::smallint = ANY(p.allowed_checkin_days))
                  AND (p.allowed_stay_days IS NULL OR cardinality(p.allowed_stay_days) = 0
                    OR NOT EXISTS (
                        SELECT 1 FROM generate_series($3::date, ($4::date - INTERVAL '1 day')::date, INTERVAL '1 day') AS d(stay_date)
                        WHERE NOT (EXTRACT(ISODOW FROM d.stay_date)::smallint = ANY(p.allowed_stay_days))
                    ))
                  AND (NOT EXISTS (SELECT 1 FROM promotion_room_types pr0 WHERE pr0.promotion_id = p.id)
                    OR EXISTS (SELECT 1 FROM promotion_room_types pr WHERE pr.promotion_id = p.id AND pr.room_type_id = $2))
                  AND (NOT EXISTS (SELECT 1 FROM promotion_channels pc0 WHERE pc0.promotion_id = p.id)
                    OR EXISTS (SELECT 1 FROM promotion_channels pc WHERE pc.promotion_id = p.id AND pc.booking_channel_id = $8))
                  AND (NOT EXISTS (SELECT 1 FROM promotion_loyalty_tiers plt0 WHERE plt0.promotion_id = p.id)
                    OR EXISTS (
                        SELECT 1 FROM promotion_loyalty_tiers plt
                        JOIN loyalty_accounts la ON la.current_tier_id = plt.loyalty_tier_id
                        JOIN loyalty_members lm ON lm.id = la.member_id
                        WHERE plt.promotion_id = p.id AND lm.guest_id = $1 AND lm.status = 'active'
                    ))
                ORDER BY v.id
            "#)
        .bind(guest_id)
        .bind(room_type_id)
        .bind(check_in)
        .bind(check_out)
        .bind(nights)
        .bind(decimal_to_db(subtotal))
        .bind(currency)
        .bind(booking_channel_id)
        .bind(today)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn find_by_request_id(
        pool: &DbPool,
        guest_id: i64,
        request_id: &str,
    ) -> Result<Option<GuestBookingConfirmation>, ApiError> {
        let row = sqlx::query(
            r#"
                SELECT b.id, b.booking_number, rt.name AS room_type_name,
                       b.check_in_date, b.check_out_date, b.status, b.payment_status,
                       b.currency, b.subtotal::text AS subtotal,
                       b.discount_amount::text AS discount_amount,
                       b.tax_amount::text AS tax_amount, b.total_amount::text AS total_amount,
                       COALESCE(b.tourism_tax_amount, 0)::text AS tourism_tax_amount,
                       COALESCE(b.extra_bed_charge, 0)::text AS extra_bed_charge,
                       b.created_at, b.smoking_preference
                FROM bookings b
                JOIN rooms r ON r.id = b.room_id
                JOIN room_types rt ON rt.id = r.room_type_id
                WHERE b.guest_id = $1 AND b.portal_request_id = $2
            "#,
        )
        .bind(guest_id)
        .bind(request_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(row.as_ref().map(confirmation_from_row))
    }

    pub async fn direct_booking_channel(pool: &DbPool) -> Result<Option<i64>, ApiError> {
        sqlx::query_scalar(r#"
                SELECT id FROM booking_channels
                WHERE is_active = true AND (LOWER(name) IN ('website', 'direct website', 'direct')
                  OR channel_type = 'direct')
                ORDER BY CASE LOWER(name) WHEN 'direct website' THEN 0 WHEN 'website' THEN 1 ELSE 2 END, id
                LIMIT 1
            "#)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)
    }

    /// Pick and lock one free room of `room_type_id` for the stay.
    ///
    /// Rooms matching the guest's smoking preference sort first; with no
    /// preference, non-smoking rooms sort first so smoking rooms stay free for
    /// guests who ask for them. The preference is soft: when no matching room
    /// is free the next free room is still allocated (the caller notes the
    /// mismatch for staff). Ties break on `r.id`, as before. Availability
    /// counts and the walk-in hold are untouched — only the order changes.
    pub async fn allocate_room_tx(
        tx: &mut DbTransaction<'_>,
        room_type_id: i64,
        check_in: NaiveDate,
        check_out: NaiveDate,
        smoking_preference: Option<SmokingPreference>,
    ) -> Result<AllocatedRoom, ApiError> {
        let block_guard = room_block_not_exists_sql("$2", "$3");
        let sql = format!(
            r#"
                SELECT r.id, COALESCE(r.is_smoking, false) AS is_smoking FROM rooms r
                WHERE r.room_type_id = $1 AND r.is_active = true
                  AND COALESCE(r.status, 'available') NOT IN ('maintenance', 'out_of_order')
                  AND NOT EXISTS (
                    SELECT 1 FROM bookings b
                    WHERE b.room_id = r.id AND b.status IN ({ACTIVE_BOOKING_STATUSES})
                      AND daterange(
                          b.check_in_date,
                          GREATEST(b.check_out_date, b.check_in_date + 1),
                          '[)'
                      ) && daterange(
                          $2::date,
                          GREATEST($3::date, $2::date + 1),
                          '[)'
                      )
                  )
                  AND {block_guard}
                ORDER BY (COALESCE(r.is_smoking, false) = $4) DESC, r.id
                FOR UPDATE SKIP LOCKED LIMIT 1
                "#
        );
        let wants_smoking = smoking_preference.is_some_and(SmokingPreference::wants_smoking);
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(room_type_id)
            .bind(check_in)
            .bind(check_out)
            .bind(wants_smoking)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| {
                ApiError::Conflict("The selected room type was just booked".to_string())
            })?;
        Ok(AllocatedRoom {
            room_id: row.try_get("id").map_err(ApiError::from)?,
            is_smoking: row.try_get("is_smoking").map_err(ApiError::from)?,
        })
    }

    pub async fn insert_booking_tx(
        tx: &mut DbTransaction<'_>,
        input: &BookingInsert,
    ) -> Result<i64, ApiError> {
        let nightly_rates = &input.nightly_rates;
        // A stay fully covered by credits has a zero balance, so sending it
        // through pending_payment/unpaid would strand the guest on a payment
        // step for nothing. This mirrors the staff book-with-credits flow.
        let (status, payment_status) = if input.settled_by_credits {
            ("confirmed", "paid")
        } else {
            ("pending_payment", "unpaid")
        };

        sqlx::query_scalar(
            r#"
                INSERT INTO bookings (
                    portal_request_id, booking_number, guest_id, room_id,
                    check_in_date, check_out_date, adults, children,
                    room_rate, subtotal, tax_amount, discount_amount, total_amount,
                    currency, status, payment_status, source, booking_channel_id,
                    special_requests, cleaning_preference, daily_rates, created_by,
                    is_complimentary, complimentary_reason, is_tourist, tourism_tax_amount,
                    commission_amount, net_revenue, channel_pricing_snapshot,
                    smoking_preference, internal_notes, complimentary_nights
                ) VALUES (
                    $1, $2, $3, $4, $5, $6, $7, $8,
                    $9, $10, 0, $11, $12, $13, $14, $15,
                    'website', $16, $17, $18, $19, $20,
                    $21, $22, $23, $24, $25, $26, $27,
                    $28, $29, $30
                ) RETURNING id
            "#,
        )
        .bind(&input.portal_request_id)
        .bind(&input.booking_number)
        .bind(input.guest_id)
        .bind(input.room_id)
        .bind(input.check_in_date)
        .bind(input.check_out_date)
        .bind(input.adults)
        .bind(input.children)
        .bind(decimal_to_db(input.room_rate))
        .bind(decimal_to_db(input.subtotal))
        .bind(decimal_to_db(input.discount_amount))
        .bind(decimal_to_db(input.total_amount))
        .bind(&input.currency)
        .bind(status)
        .bind(payment_status)
        .bind(input.booking_channel_id)
        .bind(input.special_requests.as_deref())
        .bind(input.cleaning_preference)
        .bind(nightly_rates)
        .bind(input.actor_user_id)
        .bind(input.complimentary_reason.is_some())
        .bind(input.complimentary_reason.as_deref())
        .bind(input.is_tourist)
        .bind(decimal_to_db(input.tourism_tax_amount))
        .bind(input.commission_amount.map(decimal_to_db))
        .bind(input.net_revenue.map(decimal_to_db))
        .bind(&input.channel_pricing_snapshot)
        .bind(input.smoking_preference.map(SmokingPreference::as_str))
        .bind(input.internal_notes.as_deref())
        .bind((input.complimentary_nights > 0).then_some(input.complimentary_nights))
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    /// Complimentary nights this guest holds for one room type (0 when none).
    pub async fn complimentary_credits_available(
        pool: &DbPool,
        guest_id: i64,
        room_type_id: i64,
    ) -> Result<i32, ApiError> {
        sqlx::query_scalar(
            "SELECT nights_available FROM guest_complimentary_credits \
             WHERE guest_id = $1 AND room_type_id = $2",
        )
        .bind(guest_id)
        .bind(room_type_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)
        .map(|nights| nights.unwrap_or(0))
    }

    /// Spend `nights` of the guest's credits for one room type.
    ///
    /// The balance check lives in the `WHERE` clause so two concurrent bookings
    /// cannot both pass a read-then-write check and overdraw: whichever
    /// statement runs second matches no row and is rejected. The quote-time
    /// check is only there to fail early with a friendlier message.
    pub async fn redeem_complimentary_credits_tx(
        tx: &mut DbTransaction<'_>,
        guest_id: i64,
        room_type_id: i64,
        nights: i32,
    ) -> Result<(), ApiError> {
        let updated = sqlx::query(
            "UPDATE guest_complimentary_credits \
             SET nights_available = nights_available - $1, updated_at = CURRENT_TIMESTAMP \
             WHERE guest_id = $2 AND room_type_id = $3 AND nights_available >= $1",
        )
        .bind(nights)
        .bind(guest_id)
        .bind(room_type_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .rows_affected();
        if updated != 1 {
            return Err(ApiError::Conflict(
                "Your complimentary nights for this room type are no longer available".to_string(),
            ));
        }
        Ok(())
    }

    pub async fn redeem_voucher_tx(
        tx: &mut DbTransaction<'_>,
        values: VoucherRedemptionValues<'_>,
    ) -> Result<(), ApiError> {
        let VoucherRedemptionValues {
            voucher,
            booking_id,
            guest_id,
            actor_user_id,
            subtotal,
            discount_amount,
            total_amount,
            allocations,
        } = values;
        let updated = sqlx::query(
            "UPDATE vouchers v \
             SET status = 'redeemed', redeemed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP \
             FROM promotions p \
             WHERE v.id = $1 AND v.guest_id = $2 AND v.status = 'available' \
               AND (v.expires_at IS NULL OR v.expires_at > CURRENT_TIMESTAMP) \
               AND p.id = v.promotion_id AND p.status = 'published'",
        )
        .bind(voucher.voucher_id)
        .bind(guest_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?
        .rows_affected();
        if updated != 1 {
            return Err(ApiError::Conflict(
                "This voucher was already used".to_string(),
            ));
        }

        let redemption_id: i64 = sqlx::query_scalar(
            r#"
                INSERT INTO voucher_redemptions (
                    voucher_id, promotion_id, booking_id, guest_id, status,
                    gross_subtotal, discount_type, discount_value,
                    discount_amount, net_total, applied_by
                ) VALUES ($1, $2, $3, $4, 'applied', $5, $6, $7, $8, $9, $10)
                RETURNING id
            "#,
        )
        .bind(voucher.voucher_id)
        .bind(voucher.promotion_id)
        .bind(booking_id)
        .bind(guest_id)
        .bind(decimal_to_db(subtotal))
        .bind(&voucher.discount_type)
        .bind(decimal_to_db(voucher.discount_value))
        .bind(decimal_to_db(discount_amount))
        .bind(decimal_to_db(total_amount))
        .bind(actor_user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;

        if !allocations.is_empty() {
            let mut builder = sqlx::QueryBuilder::new(
                "INSERT INTO voucher_redemption_allocations \
                 (redemption_id, booking_id, stay_date, gross_amount, \
                  discount_amount, net_amount) ",
            );
            builder.push_values(allocations.iter(), |mut row, allocation| {
                row.push_bind(redemption_id)
                    .push_bind(booking_id)
                    .push_bind(allocation.stay_date)
                    .push_bind(decimal_to_db(allocation.gross_amount))
                    .push_bind(decimal_to_db(allocation.discount_amount))
                    .push_bind(decimal_to_db(allocation.net_amount));
            });
            builder
                .build()
                .execute(&mut **tx)
                .await
                .map_err(ApiError::from)?;
        }
        Ok(())
    }

    /// Hold the room for a website booking — from its arrival day only. A
    /// future stay leaves the room alone (it shows on the staff timeline), and
    /// an occupied room is never overwritten.
    pub async fn mark_room_reserved_tx(
        tx: &mut DbTransaction<'_>,
        room_id: i64,
    ) -> Result<(), ApiError> {
        crate::modules::rooms::queries::reconcile_room_holds(&mut **tx, Some(room_id)).await?;
        Ok(())
    }

    pub async fn confirmation_by_id(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<GuestBookingConfirmation, ApiError> {
        let row = sqlx::query(
            r#"
                SELECT b.id, b.booking_number, rt.name AS room_type_name,
                       b.check_in_date, b.check_out_date, b.status, b.payment_status,
                       b.currency, b.subtotal::text AS subtotal,
                       b.discount_amount::text AS discount_amount,
                       b.tax_amount::text AS tax_amount, b.total_amount::text AS total_amount,
                       COALESCE(b.tourism_tax_amount, 0)::text AS tourism_tax_amount,
                       COALESCE(b.extra_bed_charge, 0)::text AS extra_bed_charge,
                       b.created_at, b.smoking_preference
                FROM bookings b JOIN rooms r ON r.id = b.room_id
                JOIN room_types rt ON rt.id = r.room_type_id WHERE b.id = $1
            "#,
        )
        .bind(booking_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(confirmation_from_row(&row))
    }

    pub async fn available_count(
        pool: &DbPool,
        room_type_id: i64,
        check_in: NaiveDate,
        check_out: NaiveDate,
    ) -> Result<i64, ApiError> {
        Ok(Self::list_inventory(pool, check_in, check_out, 1)
            .await?
            .into_iter()
            .find(|room_type| room_type.id == room_type_id)
            .map(|room_type| room_type.available_rooms)
            .unwrap_or(0))
    }

    /// Replay lookup for an anonymous booking.
    ///
    /// The authenticated path keys idempotency on `(guest_id, portal_request_id)`,
    /// but an anonymous booking mints a fresh profile every time, so there is no
    /// stable guest id to key on. Matching the client request id together with
    /// the email that created the booking keeps a retry idempotent without
    /// letting a guessed request id read somebody else's confirmation.
    pub async fn find_anonymous_by_request_id(
        pool: &DbPool,
        request_id: &str,
        email: &str,
    ) -> Result<Option<GuestBookingConfirmation>, ApiError> {
        let row = sqlx::query(
            r#"
                SELECT b.id, b.booking_number, rt.name AS room_type_name,
                       b.check_in_date, b.check_out_date, b.status, b.payment_status,
                       b.currency, b.subtotal::text AS subtotal,
                       b.discount_amount::text AS discount_amount,
                       b.tax_amount::text AS tax_amount, b.total_amount::text AS total_amount,
                       COALESCE(b.tourism_tax_amount, 0)::text AS tourism_tax_amount,
                       COALESCE(b.extra_bed_charge, 0)::text AS extra_bed_charge,
                       b.created_at, b.pre_checkin_token_expires_at, b.smoking_preference
                FROM bookings b
                JOIN rooms r ON r.id = b.room_id
                JOIN room_types rt ON rt.id = r.room_type_id
                JOIN guests g ON g.id = b.guest_id
                WHERE b.portal_request_id = $1
                  AND b.created_by IS NULL
                  AND b.status IN ('pending', 'pending_payment')
                  AND COALESCE(b.payment_status::text, 'unpaid') IN ('unpaid', 'unpaid_deposit')
                  AND (b.pre_checkin_token_expires_at IS NULL OR b.pre_checkin_token_expires_at > CURRENT_TIMESTAMP)
                  AND LOWER(TRIM(g.email)) = LOWER(TRIM($2))
                  AND g.deleted_at IS NULL
            "#,
        )
        .bind(request_id)
        .bind(email)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(row.as_ref().map(confirmation_from_row))
    }

    pub async fn guest_tourism_type(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Option<String>, ApiError> {
        let tourism_type: Option<String> =
            sqlx::query_scalar("SELECT tourism_type::text FROM guests WHERE id = $1")
                .bind(guest_id)
                .fetch_optional(pool)
                .await
                .map_err(ApiError::from)?
                .flatten();
        Ok(tourism_type)
    }

    pub async fn ensure_guest_not_blacklisted(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<(), ApiError> {
        let row = sqlx::query(
            "SELECT COALESCE(is_blacklisted, false) AS is_blacklisted, blacklist_reason \
             FROM guests WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(guest_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("Guest profile not found".to_string()))?;

        let is_blacklisted: bool = row.try_get("is_blacklisted").unwrap_or(false);
        if is_blacklisted {
            let reason: Option<String> = row.try_get("blacklist_reason").unwrap_or(None);
            return Err(crate::modules::bookings::helpers::guest_blacklisted_error(
                reason.as_deref(),
            ));
        }
        Ok(())
    }

    pub async fn ensure_anonymous_not_blacklisted(
        pool: &DbPool,
        email: &str,
        nick_name: &str,
        phone: Option<&str>,
    ) -> Result<(), ApiError> {
        let row = sqlx::query(
            "SELECT blacklist_reason FROM guests \
             WHERE deleted_at IS NULL AND COALESCE(is_blacklisted, false) = true \
               AND ( \
                 (NULLIF(BTRIM($1), '') IS NOT NULL AND LOWER(BTRIM(email)) = LOWER(BTRIM($1))) \
                 OR (NULLIF(BTRIM($2), '') IS NOT NULL AND LOWER(BTRIM(nick_name)) = LOWER(BTRIM($2))) \
                 OR (NULLIF(BTRIM($3), '') IS NOT NULL AND BTRIM(COALESCE(phone, '')) = BTRIM($3)) \
               ) \
             LIMIT 1",
        )
        .bind(email)
        .bind(nick_name)
        .bind(phone.unwrap_or(""))
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;

        if let Some(row) = row {
            let reason: Option<String> = row.try_get("blacklist_reason").unwrap_or(None);
            return Err(crate::modules::bookings::helpers::guest_blacklisted_error(
                reason.as_deref(),
            ));
        }
        Ok(())
    }

    /// Create a profile for a booker who has no account.
    ///
    /// `created_by` is left NULL: nobody on staff created this row. `guest_type`
    /// keeps its `non_member` default, which is what withholds member pricing
    /// from an anonymous booking.
    ///
    /// Name uniqueness is enforced, not rewritten: a taken nickname fails the
    /// booking. The SAVEPOINT keeps a unique-violation from aborting the rest
    /// of the booking transaction so the caller can return `GuestNameTaken`.
    pub async fn insert_anonymous_guest_tx(
        tx: &mut DbTransaction<'_>,
        details: &ValidatedAnonymousGuest,
        language_preference: &str,
    ) -> Result<i64, ApiError> {
        sqlx::query("SAVEPOINT anon_guest_name")
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        match sqlx::query_scalar(
            r#"
                    INSERT INTO guests (nick_name, first_name, last_name, email, phone, tourism_type, language_preference)
                    VALUES ($1, $2, $3, $4, $5, $6::public.tourism_type, $7)
                    RETURNING id
                "#,
        )
        .bind(&details.nick_name)
        .bind(details.first_name.as_str())
        .bind(details.last_name.as_deref())
        .bind(details.email.as_str())
        .bind(details.phone.as_deref())
        .bind(details.tourism_type.as_str())
        .bind(language_preference)
        .fetch_one(&mut **tx)
        .await
        {
            Ok(guest_id) => {
                sqlx::query("RELEASE SAVEPOINT anon_guest_name")
                    .execute(&mut **tx)
                    .await
                    .map_err(ApiError::from)?;
                Ok(guest_id)
            }
            Err(error) if crate::modules::auth::repository::is_guest_name_unique_violation(&error) => {
                sqlx::query("ROLLBACK TO SAVEPOINT anon_guest_name")
                    .execute(&mut **tx)
                    .await
                    .map_err(ApiError::from)?;
                Err(ApiError::GuestNameTaken)
            }
            Err(error) => {
                let _ = sqlx::query("ROLLBACK TO SAVEPOINT anon_guest_name")
                    .execute(&mut **tx)
                    .await;
                Err(ApiError::from(error))
            }
        }
    }

    pub async fn ensure_unpaid_hold_cap_tx(
        tx: &mut DbTransaction<'_>,
        guest_id: i64,
        adding_rooms: i64,
    ) -> Result<(), ApiError> {
        const MAX_ACTIVE_UNPAID_HOLDS_PER_GUEST: i64 = 5;
        if adding_rooms <= 0 {
            return Ok(());
        }
        sqlx::query("SELECT id FROM guests WHERE id = $1 FOR UPDATE")
            .bind(guest_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        let active_holds: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM bookings \
             WHERE guest_id = $1 \
               AND (created_by IS NULL OR LOWER(BTRIM(COALESCE(source, ''))) IN ('website', 'online')) \
               AND status IN ('pending', 'pending_payment') \
               AND COALESCE(payment_status::text, 'unpaid') IN ('unpaid', 'unpaid_deposit') \
               AND (pre_checkin_token_expires_at IS NULL OR pre_checkin_token_expires_at > CURRENT_TIMESTAMP)",
        )
        .bind(guest_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        if active_holds + adding_rooms > MAX_ACTIVE_UNPAID_HOLDS_PER_GUEST {
            return Err(ApiError::TooManyRequests(
                "You have too many unpaid reservation holds. Please complete payment or cancel an existing hold first.".to_string(),
            ));
        }
        Ok(())
    }

    /// Attach a booking-scoped access token so an anonymous booker can pay and
    /// track this one booking. Stores a prefixed SHA-256 in the same
    /// `pre_checkin_token` columns `/guest-portal/booking/{token}/*` already
    /// read, so no new token surface is introduced.
    pub async fn issue_access_token_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        token: &str,
        expires_at: chrono::DateTime<Utc>,
    ) -> Result<(), ApiError> {
        sqlx::query(
            r#"
                UPDATE bookings
                SET pre_checkin_token = $1, pre_checkin_token_expires_at = $2
                WHERE id = $3
            "#,
        )
        .bind(crate::modules::guest_portal::service::persist_booking_access_token(token))
        .bind(expires_at)
        .bind(booking_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }
}

/// Why a room type is missing from the inventory for a stay: too small for
/// the party (`max_occupancy < occupancy`) or simply no longer available.
pub fn room_unavailable_error(max_occupancy: Option<i32>, occupancy: i32) -> ApiError {
    match max_occupancy {
        Some(max) if max < occupancy => ApiError::BadRequest(format!(
            "This room is too small for {occupancy} guests: it fits at most {max}. \
             Choose a larger room or add another room."
        )),
        _ => ApiError::Conflict("This room type is no longer available".to_string()),
    }
}

#[cfg(test)]
mod room_unavailable_error_tests {
    use super::*;

    #[test]
    fn too_small_room_says_so() {
        match room_unavailable_error(Some(2), 4) {
            ApiError::BadRequest(message) => {
                assert!(message.contains("too small for 4 guests"), "{message}");
                assert!(message.contains("at most 2"), "{message}");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn sold_out_or_unknown_room_stays_unavailable() {
        for (max, occupancy) in [(Some(4), 2), (Some(2), 2), (None, 3)] {
            match room_unavailable_error(max, occupancy) {
                ApiError::Conflict(message) => {
                    assert_eq!(message, "This room type is no longer available")
                }
                other => panic!("unexpected {other:?}"),
            }
        }
    }
}
