//! Guest portal data access

use chrono::{DateTime, Utc};
use sqlx::Row;

use crate::core::db::{DbPool, DbTransaction};
use crate::core::error::ApiError;
use crate::models::row_mappers;
use crate::models::{Booking, Guest, GuestUpdateInput};
use crate::param;

const BOOKING_SELECT: &str = "SELECT id, booking_number, guest_id, room_id, check_in_date, check_out_date, room_rate, subtotal, tax_amount, discount_amount, total_amount, currency, status, payment_status, adults, children, special_requests, remarks, source, market_code, discount_percentage, rate_override_weekday, rate_override_weekend, pre_checkin_completed, pre_checkin_completed_at, pre_checkin_token, pre_checkin_token_expires_at, created_by, created_at, updated_at FROM bookings";

pub struct GuestPortalRepository;

impl GuestPortalRepository {
    pub async fn find_eligible_booking_by_number(
        pool: &DbPool,
        booking_number: &str,
    ) -> Result<Option<Booking>, ApiError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{} WHERE booking_number = {} AND status IN ('confirmed', 'pending', 'pending_payment', 'pending_confirmation')",
            BOOKING_SELECT,
            param!(1)
        )))
        .bind(booking_number)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch booking: {}", e)))?;
        Ok(row.as_ref().map(row_mappers::row_to_booking))
    }

    pub async fn find_booking_by_token(
        pool: &DbPool,
        token: &str,
    ) -> Result<Option<Booking>, ApiError> {
        let hashed = super::service::persist_booking_access_token(token);
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{} WHERE pre_checkin_token = {} \
             OR (pre_checkin_token = {} AND pre_checkin_token NOT LIKE 'sha256:%')",
            BOOKING_SELECT,
            param!(1),
            param!(2)
        )))
        .bind(&hashed)
        .bind(token)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch booking: {}", e)))?;
        Ok(row.as_ref().map(row_mappers::row_to_booking))
    }

    /// Whether the guest already has a usable portal login: an active,
    /// non-deleted guest account with a password or a linked Google identity.
    /// The login-disabled anchor front-desk eKYC creates does not count, so
    /// it can still be claimed.
    pub async fn guest_has_account(pool: &DbPool, guest_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE guest_id = $1 \
             AND user_type::text = 'guest' AND is_active = true AND deleted_at IS NULL \
             AND (password_hash IS NOT NULL OR google_subject IS NOT NULL))",
        )
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    /// Whether any active login-capable account is bound to `guest_id`,
    /// covering legacy `users.guest_id`, multi-guest `user_guests` links,
    /// password credentials, and Google-linked identities.
    pub async fn guest_has_locked_ekyc_identity(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<bool, ApiError> {
        sqlx::query_scalar(
            "SELECT EXISTS ( \
                SELECT 1 FROM ekyc_verifications \
                WHERE guest_id = $1 \
                  AND status IN ( \
                      'submitted', 'pending', 'automated_review', 'pending_manual_review', \
                      'escalated', 'in_review', 'under_review', 'in_progress', 'approved', 'verified' \
                  ) \
             )",
        )
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn guest_has_active_account(pool: &DbPool, guest_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar(
            "SELECT EXISTS ( \
                SELECT 1 FROM users u \
                WHERE u.deleted_at IS NULL \
                  AND u.is_active = true \
                  AND (u.password_hash IS NOT NULL OR u.google_subject IS NOT NULL) \
                  AND ( \
                      u.guest_id = $1 \
                      OR EXISTS ( \
                          SELECT 1 FROM user_guests ug \
                          WHERE ug.user_id = u.id AND ug.guest_id = $1 \
                      ) \
                  ) \
             )",
        )
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    /// Outstanding receipt request for a token-authenticated booking.
    pub async fn find_booking_receipt_request(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<(Option<i64>, Option<String>, bool), ApiError> {
        let row = sqlx::query(
            r#"
                SELECT
                    (SELECT p.id FROM payments p
                        JOIN payment_receipt_requests pr ON pr.payment_id = p.id
                        WHERE p.booking_id = $1 AND p.status = 'pending'
                          AND p.payment_method = 'bank_transfer' AND pr.uploaded_at IS NULL
                        ORDER BY pr.requested_at DESC, p.id DESC LIMIT 1)
                        AS receipt_request_payment_id,
                    (SELECT pr.request_message FROM payments p
                        JOIN payment_receipt_requests pr ON pr.payment_id = p.id
                        WHERE p.booking_id = $1 AND p.status = 'pending' AND pr.uploaded_at IS NULL
                        ORDER BY pr.requested_at DESC LIMIT 1)
                        AS receipt_request_message,
                    EXISTS(
                        SELECT 1 FROM payments p
                        JOIN payment_receipt_requests pr ON pr.payment_id = p.id
                        WHERE p.booking_id = $1 AND p.status = 'pending'
                          AND pr.uploaded_at IS NOT NULL
                    ) AS receipt_uploaded
            "#,
        )
        .bind(booking_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch receipt request: {e}")))?;
        Ok((
            row.try_get::<Option<i64>, _>("receipt_request_payment_id")
                .ok()
                .flatten(),
            row.try_get::<Option<String>, _>("receipt_request_message")
                .ok()
                .flatten(),
            row.try_get::<bool, _>("receipt_uploaded").unwrap_or(false),
        ))
    }

    pub async fn find_booking_by_id(pool: &DbPool, booking_id: i64) -> Result<Booking, ApiError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{} WHERE id = {}",
            BOOKING_SELECT,
            param!(1)
        )))
        .bind(booking_id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to fetch updated booking: {}", e)))?;
        Ok(row_mappers::row_to_booking(&row))
    }

    pub async fn find_guest(pool: &DbPool, guest_id: i64) -> Result<Guest, ApiError> {
        let query = r#"
                SELECT id, nick_name, first_name, last_name, email, phone, ic_number, nationality,
                       address_line_1 as address_line1, city, state as state_province,
                       postal_code, country, title, alt_phone, is_active,
                       guest_type, tourism_type,
                       COALESCE(discount_percentage, 0) as discount_percentage,
                       company_name,
                       COALESCE(complimentary_nights_credit, 0) as complimentary_nights_credit,
                       created_at, updated_at,
                       NULL::BIGINT as bookings_count,
                       NULL::DATE as last_stay_date
                FROM guests
                WHERE id = $1
            "#;

        sqlx::query_as::<_, Guest>(query)
            .bind(guest_id)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::Database(format!("Failed to fetch guest: {}", e)))
    }

    pub async fn update_precheckin_token(
        pool: &DbPool,
        booking_id: i64,
        token: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE bookings SET pre_checkin_token = {}, pre_checkin_token_expires_at = {} WHERE id = {}",
            param!(1),
            param!(2),
            param!(3)
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(super::service::persist_booking_access_token(token))
            .bind(expires_at)
            .bind(booking_id)
            .execute(pool)
            .await
            .map_err(|e| ApiError::Database(format!("Failed to update token: {}", e)))?;

        Ok(())
    }

    /// Same token rotation inside a caller's transaction — the
    /// pre-arrival reminder writes it alongside the deduplicated delivery
    /// row so the emailed link can never be orphaned by an overlapping
    /// scheduler's later rotation.
    pub async fn update_precheckin_token_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        token: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE bookings SET pre_checkin_token = {}, pre_checkin_token_expires_at = {} WHERE id = {}",
            param!(1),
            param!(2),
            param!(3)
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(super::service::persist_booking_access_token(token))
            .bind(expires_at)
            .bind(booking_id)
            .execute(&mut **tx)
            .await
            .map_err(|e| ApiError::Database(format!("Failed to update token: {}", e)))?;

        Ok(())
    }

    pub async fn update_guest_precheckin(
        pool: &DbPool,
        guest_id: i64,
        guest_update: &GuestUpdateInput,
    ) -> Result<(), ApiError> {
        let mut query_parts = Vec::new();
        let mut values = Vec::new();

        push_update(
            &mut query_parts,
            &mut values,
            "first_name",
            &guest_update.first_name,
        );
        push_update(
            &mut query_parts,
            &mut values,
            "last_name",
            &guest_update.last_name,
        );
        if let Some(email) = &guest_update.email
            && !email.trim().is_empty()
        {
            push_update(&mut query_parts, &mut values, "email", &guest_update.email);
        }
        push_update(&mut query_parts, &mut values, "phone", &guest_update.phone);
        push_update(
            &mut query_parts,
            &mut values,
            "alt_phone",
            &guest_update.alt_phone,
        );
        push_update(
            &mut query_parts,
            &mut values,
            "nationality",
            &guest_update.nationality,
        );
        push_update(
            &mut query_parts,
            &mut values,
            "address_line_1",
            &guest_update.address_line1,
        );
        push_update(&mut query_parts, &mut values, "city", &guest_update.city);
        push_update(
            &mut query_parts,
            &mut values,
            "state",
            &guest_update.state_province,
        );
        push_update(
            &mut query_parts,
            &mut values,
            "postal_code",
            &guest_update.postal_code,
        );
        push_update(
            &mut query_parts,
            &mut values,
            "country",
            &guest_update.country,
        );
        push_update(&mut query_parts, &mut values, "title", &guest_update.title);
        push_update(
            &mut query_parts,
            &mut values,
            "ic_number",
            &guest_update.ic_number,
        );

        if query_parts.is_empty() {
            return Ok(());
        }

        let query = format!(
            "UPDATE guests SET {} WHERE id = {}",
            query_parts.join(", "),
            parameter(values.len() + 1)
        );

        let mut sqlx_query = sqlx::query(sqlx::AssertSqlSafe(&*query));
        for value in values {
            sqlx_query = sqlx_query.bind(value);
        }
        sqlx_query = sqlx_query.bind(guest_id);

        sqlx_query
            .execute(pool)
            .await
            .map(|_| ())
            .map_err(|e| ApiError::Database(format!("Failed to update guest: {}", e)))
    }

    /// Mark a booking pre-checked-in.
    ///
    /// `pre_checkin_completed_at` is written with the SQL clock, not a bound
    /// value: `values` is a homogeneous `Vec<String>`, so an RFC3339 timestamp
    /// pushed into it bound as `text` against a `timestamptz` column and the
    /// whole statement failed at runtime with "is of type timestamp with time
    /// zone but expression is of type text". Every connection carries the
    /// hotel's timezone (`core::db`), so CURRENT_TIMESTAMP is the business
    /// clock here.
    ///
    /// The booking access token is deliberately NOT cleared. The same token
    /// also authorizes payment, receipt upload and the account claim, and its
    /// own expiry already bounds it — revoking it here locked an anonymous
    /// guest out of paying for the booking they had just pre-checked into.
    pub async fn update_booking_precheckin(
        pool: &DbPool,
        booking_id: i64,
        market_code: Option<String>,
        special_requests: Option<String>,
    ) -> Result<(), ApiError> {
        let mut updates = Vec::new();
        let mut values = Vec::new();

        if let Some(market_code) = market_code {
            updates.push(format!("market_code = {}", parameter(values.len() + 1)));
            values.push(market_code);
        }
        if let Some(special_requests) = special_requests {
            updates.push(format!(
                "special_requests = {}",
                parameter(values.len() + 1)
            ));
            values.push(special_requests);
        }

        updates.push("pre_checkin_completed = true".to_string());
        updates.push(format!(
            "pre_checkin_completed_at = {}",
            crate::core::sql_compat::current_timestamp()
        ));

        let query = format!(
            "UPDATE bookings SET {} WHERE id = {}",
            updates.join(", "),
            parameter(values.len() + 1)
        );

        let mut sqlx_query = sqlx::query(sqlx::AssertSqlSafe(&*query));
        for value in values {
            sqlx_query = sqlx_query.bind(value);
        }
        sqlx_query = sqlx_query.bind(booking_id);

        sqlx_query
            .execute(pool)
            .await
            .map(|_| ())
            .map_err(|e| ApiError::Database(format!("Failed to update booking: {}", e)))
    }
}

fn push_update(
    query_parts: &mut Vec<String>,
    values: &mut Vec<String>,
    column: &str,
    value: &Option<String>,
) {
    if let Some(value) = value {
        query_parts.push(format!("{} = {}", column, parameter(values.len() + 1)));
        values.push(value.clone());
    }
}

fn parameter(index: usize) -> String {
    format!("{}{}", "$", index)
}
