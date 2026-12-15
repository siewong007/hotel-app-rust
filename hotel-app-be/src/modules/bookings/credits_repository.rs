//! Parameterized PostgreSQL queries for `guest_complimentary_credits` and credit-funded bookings.

use crate::core::db::{DbPool, DbRow, DbRowExt, DbTransaction};
use crate::core::error::ApiError;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::Row;

pub struct CreditRoomInfo {
    pub room_type_id: i64,
    pub room_rate: Decimal,
    pub room_type_name: String,
    pub max_occupancy: i32,
}

pub struct CreditRecordSummary {
    pub guest_id: i64,
    pub guest_name: String,
    pub email: Option<String>,
    pub room_type_id: i64,
    pub room_type_name: String,
    pub room_type_code: Option<String>,
    pub nights_available: i32,
    pub notes: Option<String>,
}

pub struct DeletedCreditInfo {
    pub nights_available: i32,
    pub guest_name: String,
    pub room_type_name: String,
}

fn row_to_credit_summary(row: &DbRow) -> Result<CreditRecordSummary, ApiError> {
    Ok(CreditRecordSummary {
        guest_id: row.try_get("guest_id").map_err(ApiError::from)?,
        guest_name: row.try_get("guest_name").map_err(ApiError::from)?,
        email: row.try_get("email").map_err(ApiError::from)?,
        room_type_id: row.try_get("room_type_id").map_err(ApiError::from)?,
        room_type_name: row.try_get("room_type_name").map_err(ApiError::from)?,
        room_type_code: row.try_get("room_type_code").map_err(ApiError::from)?,
        nights_available: row.try_get("nights_available").map_err(ApiError::from)?,
        notes: row.try_get("notes").map_err(ApiError::from)?,
    })
}

pub async fn fetch_guest_blacklist_status_tx(
    tx: &mut DbTransaction<'_>,
    guest_id: i64,
) -> Result<Option<bool>, ApiError> {
    sqlx::query_scalar(
        "SELECT COALESCE(is_blacklisted, false) FROM guests WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(guest_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))
}

pub async fn fetch_room_info_for_credit_booking_tx(
    tx: &mut DbTransaction<'_>,
    room_id: i64,
) -> Result<Option<CreditRoomInfo>, ApiError> {
    let row = sqlx::query(
        r#"
        SELECT rt.id, COALESCE(r.custom_price, rt.base_price) AS room_rate, rt.name, rt.max_occupancy
        FROM rooms r
        INNER JOIN room_types rt ON r.room_type_id = rt.id
        WHERE r.id = $1
          AND r.is_active = true
          AND rt.is_active = true
          AND COALESCE(r.status, 'available') NOT IN ('maintenance', 'out_of_order')
        FOR UPDATE OF r
        "#,
    )
    .bind(room_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(row.map(|r| CreditRoomInfo {
        room_type_id: r.get(0),
        room_rate: r.get_decimal(1),
        room_type_name: r.get(2),
        max_occupancy: r.get(3),
    }))
}

pub async fn is_room_available_tx(
    tx: &mut DbTransaction<'_>,
    room_id: i64,
    check_in: NaiveDate,
    check_out: NaiveDate,
) -> Result<bool, ApiError> {
    sqlx::query_scalar(
        r#"
        SELECT NOT EXISTS(
            SELECT 1 FROM bookings
            WHERE room_id = $1
              AND status NOT IN ('checked_out', 'completed', 'voided', 'no_show', 'comp_void')
              AND check_in_date < $3
              AND check_out_date > $2
        )
        AND NOT EXISTS(
            SELECT 1 FROM room_blocks
            WHERE room_id = $1
              AND status = 'active'
              AND daterange(start_date, GREATEST(end_date, start_date + 1), '[)')
                  && daterange($2::date, GREATEST($3::date, $2::date + 1), '[)')
        )
        "#,
    )
    .bind(room_id)
    .bind(check_in)
    .bind(check_out)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))
}

pub async fn deduct_complimentary_credits_tx(
    tx: &mut DbTransaction<'_>,
    guest_id: i64,
    room_type_id: i64,
    nights: i32,
) -> Result<Option<i32>, ApiError> {
    sqlx::query_scalar::<_, i32>(
        "UPDATE guest_complimentary_credits \
         SET nights_available = nights_available - $1, updated_at = CURRENT_TIMESTAMP \
         WHERE guest_id = $2 AND room_type_id = $3 AND nights_available >= $1 \
         RETURNING nights_available",
    )
    .bind(nights)
    .bind(guest_id)
    .bind(room_type_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))
}

pub async fn get_available_credits_tx(
    tx: &mut DbTransaction<'_>,
    guest_id: i64,
    room_type_id: i64,
) -> Result<i32, ApiError> {
    let available: Option<i32> = sqlx::query_scalar(
        "SELECT COALESCE(nights_available, 0) FROM guest_complimentary_credits \
         WHERE guest_id = $1 AND room_type_id = $2",
    )
    .bind(guest_id)
    .bind(room_type_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    Ok(available.unwrap_or(0))
}

pub struct NewCreditBooking<'a> {
    pub booking_number: &'a str,
    pub guest_id: i64,
    pub room_id: i64,
    pub check_in: NaiveDate,
    pub check_out: NaiveDate,
    pub room_rate: Decimal,
    pub subtotal: Decimal,
    pub tax_amount: Decimal,
    pub total_amount: Decimal,
    pub payment_status: &'a str,
    pub adults: i32,
    pub children: i32,
    pub special_requests: Option<&'a str>,
    pub complimentary_reason: &'a str,
    pub complimentary_nights: i32,
    pub created_by: i64,
    pub is_tourist: bool,
    pub tourism_tax_amount: Decimal,
}

pub async fn insert_credit_booking_tx(
    tx: &mut DbTransaction<'_>,
    new_booking: &NewCreditBooking<'_>,
) -> Result<i64, ApiError> {
    sqlx::query_scalar(
        r#"
        INSERT INTO bookings (
            booking_number, guest_id, room_id, check_in_date, check_out_date,
            room_rate, subtotal, tax_amount, discount_amount, total_amount,
            status, payment_status, adults, children, special_requests,
            source, is_complimentary, complimentary_reason, complimentary_nights,
            created_by, is_tourist, tourism_tax_amount
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 0, $9, 'confirmed', $10, $11, $12, $13,
                'complimentary_credits', true, $14, $15, $16, $17, $18)
        RETURNING id
        "#,
    )
    .bind(new_booking.booking_number)
    .bind(new_booking.guest_id)
    .bind(new_booking.room_id)
    .bind(new_booking.check_in)
    .bind(new_booking.check_out)
    .bind(crate::core::db::decimal_to_db(new_booking.room_rate))
    .bind(crate::core::db::decimal_to_db(new_booking.subtotal))
    .bind(crate::core::db::decimal_to_db(new_booking.tax_amount))
    .bind(crate::core::db::decimal_to_db(new_booking.total_amount))
    .bind(new_booking.payment_status)
    .bind(new_booking.adults)
    .bind(new_booking.children)
    .bind(new_booking.special_requests)
    .bind(new_booking.complimentary_reason)
    .bind(new_booking.complimentary_nights)
    .bind(new_booking.created_by)
    .bind(new_booking.is_tourist)
    .bind(crate::core::db::decimal_to_db(
        new_booking.tourism_tax_amount,
    ))
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        if let sqlx::Error::Database(db_err) = &e
            && db_err.code().as_deref() == Some("23P01")
        {
            return ApiError::BadRequest(
                "Room is not available for the selected dates".to_string(),
            );
        }
        ApiError::Database(e.to_string())
    })
}

pub async fn list_guests_with_credits(pool: &DbPool) -> Result<Vec<CreditRecordSummary>, ApiError> {
    let rows = sqlx::query(
        r#"
        SELECT gc.guest_id, g.nick_name AS guest_name, g.email,
               gc.room_type_id, rt.name AS room_type_name, rt.code AS room_type_code,
               gc.nights_available, gc.notes
        FROM guest_complimentary_credits gc
        INNER JOIN guests g ON gc.guest_id = g.id
        INNER JOIN room_types rt ON gc.room_type_id = rt.id
        WHERE gc.nights_available > 0
        ORDER BY g.nick_name, rt.name
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    rows.iter().map(row_to_credit_summary).collect()
}

pub async fn guest_exists(pool: &DbPool, guest_id: i64) -> Result<bool, ApiError> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM guests WHERE id = $1)")
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
}

pub async fn room_type_exists(pool: &DbPool, room_type_id: i64) -> Result<bool, ApiError> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM room_types WHERE id = $1)")
        .bind(room_type_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
}

pub async fn upsert_guest_credits(
    pool: &DbPool,
    guest_id: i64,
    room_type_id: i64,
    nights: i32,
    reason: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"
        INSERT INTO guest_complimentary_credits (guest_id, room_type_id, nights_available, notes, created_at, updated_at)
        VALUES ($1, $2, $3, $4, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
        ON CONFLICT (guest_id, room_type_id)
        DO UPDATE SET nights_available = guest_complimentary_credits.nights_available + $3,
                      notes = $4,
                      updated_at = CURRENT_TIMESTAMP
        "#,
    )
    .bind(guest_id)
    .bind(room_type_id)
    .bind(nights)
    .bind(reason)
    .execute(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    Ok(())
}

pub async fn find_credit_detail(
    pool: &DbPool,
    guest_id: i64,
    room_type_id: i64,
) -> Result<CreditRecordSummary, ApiError> {
    let row = sqlx::query(
        r#"
        SELECT gc.guest_id, g.nick_name AS guest_name, g.email,
               gc.room_type_id, rt.name AS room_type_name, rt.code AS room_type_code,
               gc.nights_available, gc.notes
        FROM guest_complimentary_credits gc
        INNER JOIN guests g ON gc.guest_id = g.id
        INNER JOIN room_types rt ON gc.room_type_id = rt.id
        WHERE gc.guest_id = $1 AND gc.room_type_id = $2
        "#,
    )
    .bind(guest_id)
    .bind(room_type_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .ok_or_else(|| {
        ApiError::NotFound(format!(
            "Credit record not found for guest {} and room type {}",
            guest_id, room_type_id
        ))
    })?;

    row_to_credit_summary(&row)
}

pub async fn credit_record_exists(
    pool: &DbPool,
    guest_id: i64,
    room_type_id: i64,
) -> Result<bool, ApiError> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM guest_complimentary_credits WHERE guest_id = $1 AND room_type_id = $2)",
    )
    .bind(guest_id)
    .bind(room_type_id)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))
}

pub async fn update_guest_credits(
    pool: &DbPool,
    guest_id: i64,
    room_type_id: i64,
    nights_available: Option<i32>,
    sanitized_notes: Option<&str>,
) -> Result<(), ApiError> {
    let mut updates = Vec::new();
    let mut param_count = 0;

    if nights_available.is_some() {
        param_count += 1;
        updates.push(format!("nights_available = ${param_count}"));
    }
    if sanitized_notes.is_some() {
        param_count += 1;
        updates.push(format!("notes = ${param_count}"));
    }

    if updates.is_empty() {
        return Err(ApiError::BadRequest("No fields to update".to_string()));
    }

    updates.push("updated_at = CURRENT_TIMESTAMP".to_string());

    let query = format!(
        "UPDATE guest_complimentary_credits SET {} WHERE guest_id = ${} AND room_type_id = ${}",
        updates.join(", "),
        param_count + 1,
        param_count + 2
    );

    let mut q = sqlx::query(sqlx::AssertSqlSafe(&*query));
    if let Some(nights) = nights_available {
        q = q.bind(nights);
    }
    if let Some(notes) = sanitized_notes {
        q = q.bind(notes);
    }
    q = q.bind(guest_id).bind(room_type_id);

    q.execute(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    Ok(())
}

pub async fn find_credit_for_delete(
    pool: &DbPool,
    guest_id: i64,
    room_type_id: i64,
) -> Result<Option<DeletedCreditInfo>, ApiError> {
    let row = sqlx::query(
        r#"
        SELECT gc.nights_available, g.nick_name AS guest_name, rt.name AS room_type_name
        FROM guest_complimentary_credits gc
        INNER JOIN guests g ON gc.guest_id = g.id
        INNER JOIN room_types rt ON gc.room_type_id = rt.id
        WHERE gc.guest_id = $1 AND gc.room_type_id = $2
        "#,
    )
    .bind(guest_id)
    .bind(room_type_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(row.map(|r| DeletedCreditInfo {
        nights_available: r.get("nights_available"),
        guest_name: r.get("guest_name"),
        room_type_name: r.get("room_type_name"),
    }))
}

pub async fn delete_guest_credits(
    pool: &DbPool,
    guest_id: i64,
    room_type_id: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        "DELETE FROM guest_complimentary_credits WHERE guest_id = $1 AND room_type_id = $2",
    )
    .bind(guest_id)
    .bind(room_type_id)
    .execute(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    Ok(())
}
