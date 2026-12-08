//! Guest repository for database operations

use crate::core::db::{DbPool, DbRow, DbTransaction};
use crate::core::error::ApiError;
use crate::models::row_mappers;
use crate::models::{
    CompleteGuestProfileRequest, Guest, GuestBookingRow, GuestCreateValues, GuestCreditRow,
    GuestPaginationParams, GuestPortalProfileUpdate, GuestProfileBooking, GuestRoomCreditRow,
    GuestSensitiveProfile, GuestSummary, GuestTourismTaxSignal, GuestUpdateState,
    GuestUpdateValues, LinkGuestInput, LinkedGuestCreditRow,
};
use crate::modules::auth::repository::is_guest_name_unique_violation;
use crate::utils::pagination::Pagination;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::Row;
use std::collections::HashMap;

pub struct GuestRepository;

#[derive(Debug, Clone, Copy)]
pub struct GuestPortalAccountTransfer {
    pub user_id: i64,
    pub previous_guest_id: Option<i64>,
}

fn unique_violation_matches(error: &sqlx::Error, constraint_name: &str) -> bool {
    let Some(database_error) = error.as_database_error() else {
        return false;
    };

    let is_unique_violation = database_error.code().as_deref() == Some("23505")
        || database_error
            .message()
            .contains("UNIQUE constraint failed");

    is_unique_violation && database_error.message().contains(constraint_name)
}

impl GuestRepository {
    /// Find guest by ID
    ///
    /// Selects the CRM columns (`vip_status`, `tags`, `notes`, …) that the
    /// narrower `find_paginated` list payload deliberately omits — the model
    /// fields are `#[sqlx(default)]`, so each SELECT chooses which set it
    /// populates. Sensitive identifier columns (`id_*`, `date_of_birth`) stay
    /// off `Guest` entirely; they are fetched separately through
    /// [`Self::sensitive_profile`] under the `guests:reveal` permission.
    pub async fn find_by_id(pool: &DbPool, id: i64) -> Result<Option<Guest>, ApiError> {
        let query = r#"
                SELECT id, nick_name, first_name, last_name, email, phone, ic_number, nationality,
                       address_line_1 as address_line1, city, state as state_province,
                       postal_code, country, title, alt_phone, true as is_active,
                       guest_type, tourism_type,
                       COALESCE(discount_percentage, 0) as discount_percentage,
                       company_name,
                       COALESCE(complimentary_nights_credit, 0) as complimentary_nights_credit,
                       created_at, updated_at,
                       vip_status, tags, job_title, notes, special_requests,
                       marketing_opt_in, communication_preference, language_preference,
                       is_blacklisted, blacklist_reason,
                       NULL::BIGINT as bookings_count,
                       NULL::DATE as last_stay_date
                FROM guests
                WHERE id = $1 AND deleted_at IS NULL
            "#;

        sqlx::query_as::<_, Guest>(query)
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))
    }

    /// Sensitive identifier columns, fetched only for callers holding
    /// `guests:reveal`. Kept off `Guest` so no shared SELECT can leak them.
    pub async fn sensitive_profile(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Option<GuestSensitiveProfile>, ApiError> {
        sqlx::query_as::<_, GuestSensitiveProfile>(
            r#"
            SELECT date_of_birth, id_type::TEXT as id_type, id_number, id_expiry, id_country
            FROM guests
            WHERE id = $1 AND deleted_at IS NULL
            "#,
        )
        .bind(guest_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)
    }

    /// The contact fields the Google-guest profile-completion check cares
    /// about: `(first_name, last_name, phone)`. Falls back to all-`None` when
    /// the guest row is missing (there is no FK from `users.guest_id` to
    /// `guests.id`), so callers never have to special-case a not-found guest.
    pub async fn completion_fields(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<(Option<String>, Option<String>, Option<String>), ApiError> {
        let row = sqlx::query_as::<_, (Option<String>, Option<String>, Option<String>)>(
            "SELECT first_name, last_name, phone FROM guests WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(guest_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

        Ok(row.unwrap_or((None, None, None)))
    }

    /// Check if guest exists
    pub async fn exists(pool: &DbPool, id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM guests WHERE id = $1 AND deleted_at IS NULL)",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    }

    pub async fn find_paginated(
        pool: &DbPool,
        params: &GuestPaginationParams,
        pagination: Pagination,
    ) -> Result<(i64, Vec<Guest>), ApiError> {
        let search = params.search.as_deref().filter(|s| !s.trim().is_empty());
        let filter_clause = list_filter_clause(params);

        let like_op = "ILIKE";

        let select_cols = r#"p.id, p.nick_name, p.first_name, p.last_name, p.email, p.phone, p.ic_number, p.nationality,
            p.address_line_1 as address_line1, p.city, p.state as state_province,
            p.postal_code, p.country, p.title, p.alt_phone, true as is_active,
            p.guest_type, p.tourism_type, p.vip_status, p.is_blacklisted,
            COALESCE(p.discount_percentage, 0) as discount_percentage, p.company_name,
            COALESCE(p.complimentary_nights_credit, 0) as complimentary_nights_credit,
            p.created_at, p.updated_at,
            gu.username AS account_username,
            gu.is_active AS account_is_active,
            COALESCE(gb.bookings_count, 0) AS bookings_count,
            gb.last_stay_date,
            (os.guest_id IS NOT NULL) AS has_open_support"#;

        let enrich_ctes = r#"guest_users AS (
                SELECT DISTINCT ON (u.guest_id) u.guest_id, u.username, u.is_active
                FROM users u
                WHERE u.guest_id IN (SELECT id FROM paged)
                  AND u.deleted_at IS NULL
                ORDER BY u.guest_id, u.is_active DESC, u.id
            ),
            guest_bookings AS (
                SELECT b.guest_id,
                       COUNT(*) FILTER (WHERE b.status != 'voided') AS bookings_count,
                       MAX(b.check_in_date) FILTER (
                           WHERE b.status IN ('checked_in', 'auto_checked_in', 'checked_out', 'completed')
                       ) AS last_stay_date
                FROM bookings b
                WHERE b.guest_id IN (SELECT id FROM paged)
                GROUP BY b.guest_id
            ),
            open_support AS (
                SELECT DISTINCT sc.guest_id
                FROM support_conversations sc
                WHERE sc.guest_id IN (SELECT id FROM paged)
                  AND sc.status <> 'closed'
            )"#;

        let paged_cols = "id, nick_name, first_name, last_name, email, phone, ic_number, nationality, \
            address_line_1, city, state, postal_code, country, title, alt_phone, \
            guest_type, tourism_type, vip_status, is_blacklisted, \
            discount_percentage, company_name, complimentary_nights_credit, \
            created_at, updated_at";

        if let Some(q) = search {
            let pattern = format!(
                "%{}%",
                crate::utils::sanitization::Sanitizer::escape_like_pattern(q.trim())
            );

            let (p_search, p_limit, p_offset) = ("$1", "$2", "$3");

            let search_clause = format!(
                "(CAST(id AS TEXT) {like_op} {p_search} ESCAPE '\\' \
                 OR nick_name {like_op} {p_search} ESCAPE '\\' \
                 OR first_name {like_op} {p_search} ESCAPE '\\' \
                 OR last_name {like_op} {p_search} ESCAPE '\\' \
                 OR TRIM(COALESCE(first_name, '') || ' ' || COALESCE(last_name, '')) {like_op} {p_search} ESCAPE '\\' \
                 OR email {like_op} {p_search} ESCAPE '\\' \
                 OR phone {like_op} {p_search} ESCAPE '\\' \
                 OR ic_number {like_op} {p_search} ESCAPE '\\' \
                 OR company_name {like_op} {p_search} ESCAPE '\\' \
                 OR EXISTS (SELECT 1 FROM users u \
                            WHERE u.guest_id = guests.id \
                              AND u.deleted_at IS NULL \
                              AND u.is_active = true \
                              AND u.username {like_op} {p_search} ESCAPE '\\'))"
            );

            let count_sql = format!(
                "SELECT COUNT(*) FROM guests WHERE deleted_at IS NULL{filter_clause} AND {search_clause}"
            );
            let data_sql = format!(
                "WITH paged AS ( \
                    SELECT {paged_cols} FROM guests \
                    WHERE deleted_at IS NULL{filter_clause} AND {search_clause} \
                    ORDER BY nick_name LIMIT {p_limit} OFFSET {p_offset} \
                 ), {enrich_ctes} \
                 SELECT {select_cols} FROM paged p \
                 LEFT JOIN guest_users gu ON gu.guest_id = p.id \
                 LEFT JOIN guest_bookings gb ON gb.guest_id = p.id \
                 LEFT JOIN open_support os ON os.guest_id = p.id \
                 ORDER BY p.nick_name"
            );

            let total = sqlx::query_scalar(sqlx::AssertSqlSafe(&*count_sql))
                .bind(&pattern)
                .fetch_one(pool)
                .await
                .map_err(ApiError::from)?;

            let guests = sqlx::query_as::<_, Guest>(sqlx::AssertSqlSafe(&*data_sql))
                .bind(&pattern)
                .bind(pagination.page_size)
                .bind(pagination.offset)
                .fetch_all(pool)
                .await
                .map_err(ApiError::from)?;

            Ok((total, guests))
        } else {
            let count_sql =
                format!("SELECT COUNT(*) FROM guests WHERE deleted_at IS NULL{filter_clause}");
            let (p_limit, p_offset) = ("$1", "$2");
            let data_sql = format!(
                "WITH paged AS ( \
                    SELECT {paged_cols} FROM guests \
                    WHERE deleted_at IS NULL{filter_clause} \
                    ORDER BY nick_name LIMIT {p_limit} OFFSET {p_offset} \
                 ), {enrich_ctes} \
                 SELECT {select_cols} FROM paged p \
                 LEFT JOIN guest_users gu ON gu.guest_id = p.id \
                 LEFT JOIN guest_bookings gb ON gb.guest_id = p.id \
                 LEFT JOIN open_support os ON os.guest_id = p.id \
                 ORDER BY p.nick_name"
            );

            let total = sqlx::query_scalar(sqlx::AssertSqlSafe(&*count_sql))
                .fetch_one(pool)
                .await
                .map_err(ApiError::from)?;

            let guests = sqlx::query_as::<_, Guest>(sqlx::AssertSqlSafe(&*data_sql))
                .bind(pagination.page_size)
                .bind(pagination.offset)
                .fetch_all(pool)
                .await
                .map_err(ApiError::from)?;

            Ok((total, guests))
        }
    }

    pub async fn nick_name_conflict_id(
        pool: &DbPool,
        nick_name: &str,
        exclude_guest_id: Option<i64>,
    ) -> Result<Option<i64>, ApiError> {
        let id: Option<i64> = if let Some(exclude_guest_id) = exclude_guest_id {
            let query = "SELECT id FROM guests WHERE LOWER(TRIM(nick_name)) = LOWER(TRIM($1)) AND deleted_at IS NULL AND id != $2 LIMIT 1";

            sqlx::query_scalar(query)
                .bind(nick_name)
                .bind(exclude_guest_id)
                .fetch_optional(pool)
                .await
                .map_err(ApiError::from)?
        } else {
            let query = "SELECT id FROM guests WHERE LOWER(TRIM(nick_name)) = LOWER(TRIM($1)) AND deleted_at IS NULL LIMIT 1";

            sqlx::query_scalar(query)
                .bind(nick_name)
                .fetch_optional(pool)
                .await
                .map_err(ApiError::from)?
        };

        Ok(id)
    }

    pub async fn create_detailed(
        pool: &DbPool,
        values: GuestCreateValues<'_>,
    ) -> Result<Guest, ApiError> {
        for attempt in 0..2 {
            let mut tx = pool.begin().await.map_err(ApiError::from)?;

            if let Some(conflicting_guest_id) =
                Self::nick_name_conflict_id_tx(&mut tx, values.nick_name, None).await?
            {
                tx.rollback().await.map_err(ApiError::from)?;
                return Err(Self::duplicate_guest_create_error(
                    values.nick_name,
                    Some(conflicting_guest_id),
                ));
            }

            match Self::insert_detailed_tx(&mut tx, &values).await {
                Ok(guest) => {
                    tx.commit().await.map_err(ApiError::from)?;
                    return Ok(guest);
                }
                Err(error) => {
                    let is_name_conflict =
                        unique_violation_matches(&error, "idx_guests_nick_name_unique");
                    let is_sequence_conflict = unique_violation_matches(&error, "guests_pkey");
                    let _ = tx.rollback().await;

                    if is_name_conflict {
                        let conflict_id =
                            Self::nick_name_conflict_id(pool, values.nick_name, None).await?;
                        return Err(Self::duplicate_guest_create_error(
                            values.nick_name,
                            conflict_id,
                        ));
                    }

                    if is_sequence_conflict && attempt == 0 {
                        Self::repair_guest_id_sequence(pool).await?;
                        continue;
                    }

                    return Err(ApiError::from(error));
                }
            }
        }

        Err(ApiError::Internal(
            "Guest creation retry loop exited unexpectedly".to_string(),
        ))
    }

    async fn nick_name_conflict_id_tx(
        tx: &mut DbTransaction<'_>,
        nick_name: &str,
        exclude_guest_id: Option<i64>,
    ) -> Result<Option<i64>, ApiError> {
        let id: Option<i64> = if let Some(exclude_guest_id) = exclude_guest_id {
            let query = "SELECT id FROM guests WHERE LOWER(TRIM(nick_name)) = LOWER(TRIM($1)) AND deleted_at IS NULL AND id != $2 LIMIT 1";

            sqlx::query_scalar(query)
                .bind(nick_name)
                .bind(exclude_guest_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(ApiError::from)?
        } else {
            let query = "SELECT id FROM guests WHERE LOWER(TRIM(nick_name)) = LOWER(TRIM($1)) AND deleted_at IS NULL LIMIT 1";

            sqlx::query_scalar(query)
                .bind(nick_name)
                .fetch_optional(&mut **tx)
                .await
                .map_err(ApiError::from)?
        };

        Ok(id)
    }

    async fn insert_detailed_tx(
        tx: &mut DbTransaction<'_>,
        values: &GuestCreateValues<'_>,
    ) -> Result<Guest, sqlx::Error> {
        let query = r#"
                INSERT INTO guests (nick_name, first_name, last_name, email, phone, ic_number, nationality, address_line_1, city, state, postal_code, country, guest_type, tourism_type, discount_percentage, company_name, created_by)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
                RETURNING id, nick_name, first_name, last_name, email, phone, ic_number, nationality,
                          address_line_1 as address_line1, city, state as state_province,
                          postal_code, country, title, alt_phone, true as is_active,
                          guest_type, tourism_type,
                          COALESCE(discount_percentage, 0) as discount_percentage,
                          company_name,
                          COALESCE(complimentary_nights_credit, 0) as complimentary_nights_credit,
                          created_at, updated_at,
                          NULL::BIGINT as bookings_count,
                          NULL::DATE as last_stay_date
            "#;

        sqlx::query_as::<_, Guest>(query)
            .bind(values.nick_name)
            .bind(values.first_name)
            .bind(values.last_name)
            .bind(values.email)
            .bind(values.phone.as_deref())
            .bind(values.ic_number.as_deref())
            .bind(values.nationality.as_deref())
            .bind(values.address_line1.as_deref())
            .bind(values.city.as_deref())
            .bind(values.state_province.as_deref())
            .bind(values.postal_code.as_deref())
            .bind(values.country.as_deref())
            .bind(values.guest_type)
            .bind(values.tourism_type)
            .bind(values.discount_percentage)
            .bind(values.company_name.as_deref())
            .bind(values.created_by)
            .fetch_one(&mut **tx)
            .await
    }

    async fn repair_guest_id_sequence(pool: &DbPool) -> Result<(), ApiError> {
        {
            let mut tx = pool.begin().await.map_err(ApiError::from)?;

            sqlx::query("LOCK TABLE guests IN SHARE ROW EXCLUSIVE MODE")
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;

            sqlx::query(
                r#"
                WITH bounds AS (
                    SELECT COALESCE(MAX(id), 0) AS max_id FROM guests
                ),
                seq AS (
                    SELECT last_value, is_called FROM guests_id_seq
                )
                SELECT CASE
                    WHEN bounds.max_id = 0 AND NOT seq.is_called THEN setval('guests_id_seq', 1, false)
                    ELSE setval('guests_id_seq', GREATEST(seq.last_value, bounds.max_id), true)
                END
                FROM bounds, seq
                "#,
            )
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;

            tx.commit().await.map_err(ApiError::from)?;
        }

        Ok(())
    }

    fn duplicate_guest_create_error(nick_name: &str, conflict_id: Option<i64>) -> ApiError {
        let id_text = conflict_id
            .map(|id| format!(" (Guest ID #{})", id))
            .unwrap_or_default();

        ApiError::BadRequest(format!(
            "A guest with the name '{}' already exists{}. Please select the existing guest instead of creating a new one.",
            nick_name, id_text
        ))
    }

    pub async fn update_state(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Option<GuestUpdateState>, ApiError> {
        sqlx::query_as::<_, GuestUpdateState>(
            r#"
            SELECT COALESCE(first_name, '') AS first_name, COALESCE(last_name, '') AS last_name,
                   email, phone, ic_number, nationality,
                   address_line_1 as address_line1, city, state as state_province,
                   postal_code, country, title, alt_phone, company_name,
                   guest_type, tourism_type, COALESCE(discount_percentage, 0) as discount_percentage,
                   vip_status, tags, job_title, notes, special_requests,
                   marketing_opt_in, communication_preference, language_preference,
                   is_blacklisted, blacklist_reason,
                   date_of_birth, id_type::TEXT as id_type, id_number, id_expiry, id_country
            FROM guests
            WHERE id = $1 AND deleted_at IS NULL
            "#,
        )
        .bind(guest_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn update_detailed(
        pool: &DbPool,
        guest_id: i64,
        values: &GuestUpdateValues,
    ) -> Result<Guest, ApiError> {
        sqlx::query_as::<_, Guest>(
            r#"
            UPDATE guests
            SET nick_name = $1,
                -- A name that was never set stays NULL when the edit leaves it
                -- blank (partial updates read NULL as '').
                first_name = CASE WHEN first_name IS NULL AND $2 = '' THEN NULL ELSE $2 END,
                last_name = CASE WHEN last_name IS NULL AND $3 = '' THEN NULL ELSE $3 END,
                email = $4,
                phone = $5,
                ic_number = $6,
                nationality = $7,
                address_line_1 = $8,
                city = $9,
                state = $10,
                postal_code = $11,
                country = $12,
                title = $13,
                alt_phone = $14,
                guest_type = $15,
                tourism_type = $16,
                discount_percentage = $17,
                company_name = $18,
                vip_status = $19,
                tags = $20,
                job_title = $21,
                notes = $22,
                special_requests = $23,
                marketing_opt_in = $24,
                communication_preference = $25,
                language_preference = $26,
                is_blacklisted = $27,
                blacklist_reason = $28,
                date_of_birth = $29,
                id_type = $30::identificationtype,
                id_number = $31,
                id_expiry = $32,
                id_country = $33,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $34
            RETURNING id, nick_name, first_name, last_name, email, phone, ic_number, nationality, address_line_1 as address_line1, city, state as state_province, postal_code, country, title, alt_phone, true as is_active, guest_type, tourism_type, COALESCE(discount_percentage, 0) as discount_percentage, company_name, COALESCE(complimentary_nights_credit, 0) as complimentary_nights_credit, created_at, updated_at, vip_status, tags, job_title, notes, special_requests, marketing_opt_in, communication_preference, language_preference, is_blacklisted, blacklist_reason, NULL::BIGINT as bookings_count, NULL::DATE as last_stay_date
            "#
        )
        .bind(&values.nick_name)
        .bind(&values.first_name)
        .bind(&values.last_name)
        .bind(&values.email)
        .bind(&values.phone)
        .bind(&values.ic_number)
        .bind(&values.nationality)
        .bind(&values.address_line1)
        .bind(&values.city)
        .bind(&values.state_province)
        .bind(&values.postal_code)
        .bind(&values.country)
        .bind(&values.title)
        .bind(&values.alt_phone)
        .bind(&values.guest_type)
        .bind(&values.tourism_type)
        .bind(values.discount_percentage)
        .bind(&values.company_name)
        .bind(&values.vip_status)
        .bind(&values.tags)
        .bind(&values.job_title)
        .bind(&values.notes)
        .bind(&values.special_requests)
        .bind(values.marketing_opt_in)
        .bind(&values.communication_preference)
        .bind(&values.language_preference)
        .bind(values.is_blacklisted)
        .bind(&values.blacklist_reason)
        .bind(values.date_of_birth)
        .bind(&values.id_type)
        .bind(&values.id_number)
        .bind(values.id_expiry)
        .bind(&values.id_country)
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    /// Writes the guest-supplied contact details for the Google-guest
    /// profile-completion flow (`POST /profile/complete`). Updates both
    /// `guests` (the source of truth for contact fields) and `users` (whose
    /// denormalized `full_name`/`phone` back the JWT claims and profile
    /// display) in one transaction so the two never disagree.
    pub async fn complete_profile(
        pool: &DbPool,
        guest_id: i64,
        user_id: i64,
        input: &CompleteGuestProfileRequest,
    ) -> Result<(), ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let full_name = format!("{} {}", input.first_name, input.last_name);

        sqlx::query(
            r#"
            UPDATE guests
            SET first_name = $1,
                last_name = $2,
                nick_name = $3,
                phone = $4,
                address_line_1 = COALESCE($5, address_line_1),
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $6
            "#,
        )
        .bind(&input.first_name)
        .bind(&input.last_name)
        .bind(&full_name)
        .bind(&input.phone)
        .bind(&input.address_line1)
        .bind(guest_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            if is_guest_name_unique_violation(&error) {
                ApiError::Conflict(
                    "A guest profile with this name already exists. Please sign in with your existing account or contact the hotel for help."
                        .to_string(),
                )
            } else {
                ApiError::from(error)
            }
        })?;

        sqlx::query(
            "UPDATE users SET full_name = $1, phone = $2, updated_at = CURRENT_TIMESTAMP WHERE id = $3",
        )
        .bind(&full_name)
        .bind(&input.phone)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        tx.commit().await.map_err(ApiError::from)?;

        Ok(())
    }

    /// Updates the contact details a guest maintains through the portal.
    ///
    /// Mirrors `complete_profile`'s two-table write: `guests` holds the profile,
    /// but `users.full_name`/`users.phone` must move with it or the login
    /// identity drifts from the guest record. `completion_for_guest` reads only
    /// the guest columns and has no `users` fallback, so a one-table update here
    /// would leave the two disagreeing.
    pub async fn update_contact_profile(
        pool: &DbPool,
        guest_id: i64,
        input: &GuestPortalProfileUpdate,
    ) -> Result<(), ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let nick_name = input.nick_name();

        sqlx::query(
            r#"
            UPDATE guests
            SET first_name = $1,
                last_name = $2,
                nick_name = $3,
                phone = $4,
                alt_phone = $5,
                title = $6,
                nationality = $7,
                address_line_1 = $8,
                city = $9,
                state = $10,
                postal_code = $11,
                country = $12,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $13
            "#,
        )
        .bind(&input.first_name)
        .bind(&input.last_name)
        .bind(&nick_name)
        .bind(&input.phone)
        .bind(&input.alt_phone)
        .bind(&input.title)
        .bind(&input.nationality)
        .bind(&input.address_line1)
        .bind(&input.city)
        .bind(&input.state_province)
        .bind(&input.postal_code)
        .bind(&input.country)
        .bind(guest_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            if is_guest_name_unique_violation(&error) {
                ApiError::Conflict(
                    "Another guest profile already uses this name. Please contact the hotel for help."
                        .to_string(),
                )
            } else {
                ApiError::from(error)
            }
        })?;

        // Keyed on the guest, not a user id: the portal session resolves only a
        // guest. A guest with no linked login updates zero rows, which is correct.
        sqlx::query(
            "UPDATE users SET full_name = $1, phone = $2, updated_at = CURRENT_TIMESTAMP WHERE guest_id = $3",
        )
        .bind(&nick_name)
        .bind(&input.phone)
        .bind(guest_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        tx.commit().await.map_err(ApiError::from)?;

        Ok(())
    }

    pub async fn set_tourism_type(
        pool: &DbPool,
        guest_id: i64,
        tourism_type: &crate::constants::TourismType,
    ) -> Result<Guest, ApiError> {
        let tourism_type_text = match tourism_type {
            crate::constants::TourismType::Local => "local",
            crate::constants::TourismType::Foreign => "foreign",
        };

        let query = r#"
                UPDATE guests
                SET tourism_type = $1::tourism_type,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $2 AND deleted_at IS NULL
                RETURNING id, nick_name, first_name, last_name, email, phone, ic_number, nationality,
                          address_line_1 as address_line1, city, state as state_province,
                          postal_code, country, title, alt_phone, true as is_active,
                          guest_type, tourism_type,
                          COALESCE(discount_percentage, 0) as discount_percentage,
                          company_name,
                          COALESCE(complimentary_nights_credit, 0) as complimentary_nights_credit,
                          created_at, updated_at,
                          NULL::BIGINT as bookings_count,
                          NULL::DATE as last_stay_date
            "#;

        sqlx::query_as::<_, Guest>(query)
            .bind(tourism_type_text)
            .bind(guest_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::NotFound("Guest not found".to_string()))
    }

    pub async fn last_check_in_tourism_tax_signal(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Option<GuestTourismTaxSignal>, ApiError> {
        let query = r#"
                WITH payment_totals AS (
                    SELECT
                        p.booking_id,
                        GREATEST(
                            COALESCE(SUM(CASE
                                WHEN p.status = 'completed'
                                  AND COALESCE(p.payment_type, 'booking') <> 'refund'
                                THEN p.amount - COALESCE(p.refund_amount, 0) ELSE 0
                            END), 0)
                            - GREATEST(
                                COALESCE(SUM(CASE
                                    WHEN COALESCE(p.payment_type, 'booking') = 'refund' AND p.status <> 'void'
                                    THEN p.amount ELSE 0
                                END), 0)
                                - COALESCE(SUM(CASE
                                    WHEN p.status = 'refunded'
                                      AND COALESCE(p.payment_type, 'booking') <> 'refund'
                                    THEN GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0) ELSE 0
                                END), 0),
                                0
                            ),
                            0
                        ) AS net_paid_amount
                    FROM payments p
                    JOIN bookings b_scope ON b_scope.id = p.booking_id
                    WHERE b_scope.guest_id = $1
                    GROUP BY p.booking_id
                )
                SELECT
                    b.id AS booking_id,
                    b.booking_number,
                    b.check_in_date,
                    b.check_out_date,
                    COALESCE(b.tourism_tax_amount, 0) AS tourism_tax_amount,
                    GREATEST(COALESCE(p.net_paid_amount, 0), 0) AS net_paid_amount
                FROM bookings b
                LEFT JOIN payment_totals p ON p.booking_id = b.id
                WHERE b.guest_id = $1
                  AND b.status IN ('checked_in', 'auto_checked_in', 'checked_out', 'completed')
                ORDER BY
                    COALESCE(b.actual_check_in, b.created_at) DESC,
                    b.check_in_date DESC,
                    b.id DESC
                LIMIT 1
            "#;

        let row = sqlx::query(query)
            .bind(guest_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;

        row.map(|row| {
            Ok(GuestTourismTaxSignal {
                booking_id: row.get("booking_id"),
                booking_number: row.try_get("booking_number").ok(),
                check_in_date: get_required_date(&row, "check_in_date")?,
                check_out_date: get_required_date(&row, "check_out_date")?,
                tourism_tax_amount: row_mappers::get_decimal(&row, "tourism_tax_amount"),
                net_paid_amount: row_mappers::get_decimal(&row, "net_paid_amount"),
            })
        })
        .transpose()
    }

    pub async fn exists_any(pool: &DbPool, guest_id: i64) -> Result<bool, ApiError> {
        let id: Option<i64> = sqlx::query_scalar("SELECT id FROM guests WHERE id = $1")
            .bind(guest_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(id.is_some())
    }

    pub async fn has_checked_in_booking(pool: &DbPool, guest_id: i64) -> Result<bool, ApiError> {
        let id: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM bookings WHERE guest_id = $1 AND status IN ('checked_in', 'auto_checked_in', 'late_checkout') LIMIT 1",
        )
        .bind(guest_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(id.is_some())
    }

    pub async fn hard_delete(pool: &DbPool, guest_id: i64) -> Result<(), ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let active: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM bookings WHERE guest_id = $1 AND status IN ('checked_in', 'auto_checked_in', 'late_checkout') LIMIT 1 FOR UPDATE",
        )
        .bind(guest_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if active.is_some() {
            return Err(ApiError::BadRequest(
                "Cannot delete guest who is currently checked in. Please complete the checkout first."
                    .to_string(),
            ));
        }
        sqlx::query("DELETE FROM guests WHERE id = $1")
            .bind(guest_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        tx.commit().await.map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn guest_bookings(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Vec<GuestBookingRow>, ApiError> {
        let query = r#"
            SELECT
                b.id,
                b.booking_number,
                b.check_in_date,
                b.check_out_date,
                (b.check_out_date - b.check_in_date) as nights,
                b.status,
                b.total_amount,
                b.created_at,
                r.room_number,
                rt.name as room_type
            FROM bookings b
            JOIN rooms r ON b.room_id = r.id
            LEFT JOIN room_types rt ON r.room_type_id = rt.id
            WHERE b.guest_id = $1
            ORDER BY
                CASE
                    WHEN b.status IN ('checked_out', 'completed') THEN 0
                    WHEN b.status IN ('voided', 'comp_void') THEN 1
                    ELSE 2
                END,
                b.check_in_date ASC,
                b.check_out_date ASC,
                b.id ASC
            "#;
        let rows = sqlx::query(query)
            .bind(guest_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        Ok(rows
            .iter()
            .map(|row| GuestBookingRow {
                id: row.get("id"),
                booking_number: row.try_get("booking_number").ok(),
                check_in_date: row.get("check_in_date"),
                check_out_date: row.get("check_out_date"),
                nights: row.try_get("nights").ok(),
                status: row.get("status"),
                total_amount: row_mappers::get_decimal(row, "total_amount"),
                created_at: row.get("created_at"),
                room_number: row.get("room_number"),
                room_type: row.try_get("room_type").unwrap_or_default(),
            })
            .collect())
    }

    pub async fn guest_summary(pool: &DbPool, guest_id: i64) -> Result<GuestSummary, ApiError> {
        let query = r#"
                WITH payment_totals AS (
                    SELECT
                        p.booking_id,
                        COALESCE(SUM(CASE
                            WHEN p.status = 'completed'
                              AND COALESCE(p.payment_type, 'booking') <> 'refund'
                            THEN p.amount ELSE 0
                        END), 0) AS total_paid,
                        (
                            COALESCE(SUM(CASE
                                WHEN p.status = 'completed'
                                  AND COALESCE(p.payment_type, 'booking') <> 'refund'
                                THEN COALESCE(p.refund_amount, 0) ELSE 0
                            END), 0)
                            + GREATEST(
                                COALESCE(SUM(CASE
                                    WHEN COALESCE(p.payment_type, 'booking') = 'refund' AND p.status <> 'void'
                                    THEN p.amount ELSE 0
                                END), 0)
                                - COALESCE(SUM(CASE
                                    WHEN p.status = 'refunded'
                                      AND COALESCE(p.payment_type, 'booking') <> 'refund'
                                    THEN GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0) ELSE 0
                                END), 0),
                                0
                            )
                        ) AS total_refunded
                    FROM payments p
                    JOIN bookings b_scope ON b_scope.id = p.booking_id
                    WHERE b_scope.guest_id = $1
                    GROUP BY p.booking_id
                ),
                guest_bookings AS (
                    SELECT
                        b.*,
                        COALESCE(p.total_paid, 0) AS total_paid,
                        COALESCE(p.total_refunded, 0) AS total_refunded
                    FROM bookings b
                    LEFT JOIN payment_totals p ON p.booking_id = b.id
                    WHERE b.guest_id = $1 AND b.status NOT IN ('voided', 'comp_void')
                )
                SELECT
                    COALESCE(SUM(CASE WHEN status IN ('checked_out', 'completed') THEN 1 ELSE 0 END), 0)::BIGINT AS completed_stays,
                    COALESCE(SUM(CASE WHEN status IN ('checked_out', 'completed') THEN nights ELSE 0 END), 0)::BIGINT AS total_nights,
                    COALESCE(SUM(CASE WHEN status IN ('checked_out', 'completed') THEN total_amount ELSE 0 END), 0) AS total_room_revenue,
                    MAX(CASE WHEN status IN ('checked_out', 'completed') THEN check_out_date END) AS last_stay_at,
                    MIN(CASE WHEN check_in_date >= CURRENT_DATE THEN check_in_date END) AS next_stay_at,
                    COALESCE(SUM(GREATEST(total_amount - total_paid + total_refunded, 0)), 0) AS outstanding_balance,
                    COUNT(*)::BIGINT AS total_bookings,
                    (
                        SELECT id FROM bookings
                        WHERE guest_id = $1 AND status IN ('checked_in', 'auto_checked_in')
                        ORDER BY check_in_date DESC, id DESC
                        LIMIT 1
                    ) AS active_booking_id,
                    (
                        SELECT booking_number FROM bookings
                        WHERE guest_id = $1 AND status IN ('checked_in', 'auto_checked_in')
                        ORDER BY check_in_date DESC, id DESC
                        LIMIT 1
                    ) AS active_booking_number
                FROM guest_bookings
            "#;

        let row = sqlx::query(query)
            .bind(guest_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

        Ok(GuestSummary {
            completed_stays: row.try_get("completed_stays").unwrap_or(0),
            total_nights: row.try_get("total_nights").unwrap_or(0),
            total_room_revenue: row_mappers::get_decimal(&row, "total_room_revenue"),
            last_stay_at: get_optional_date(&row, "last_stay_at"),
            next_stay_at: get_optional_date(&row, "next_stay_at"),
            outstanding_balance: row_mappers::get_decimal(&row, "outstanding_balance"),
            total_bookings: row.try_get("total_bookings").unwrap_or(0),
            active_booking_id: row.try_get("active_booking_id").ok(),
            active_booking_number: row.try_get("active_booking_number").ok(),
        })
    }

    pub async fn guest_profile_bookings(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Vec<GuestProfileBooking>, ApiError> {
        let query = r#"
                WITH payment_totals AS (
                    SELECT
                        p.booking_id,
                        COALESCE(SUM(CASE
                            WHEN p.status = 'completed'
                              AND COALESCE(p.payment_type, 'booking') <> 'refund'
                            THEN p.amount ELSE 0
                        END), 0) AS total_paid,
                        (
                            COALESCE(SUM(CASE
                                WHEN p.status = 'completed'
                                  AND COALESCE(p.payment_type, 'booking') <> 'refund'
                                THEN COALESCE(p.refund_amount, 0) ELSE 0
                            END), 0)
                            + GREATEST(
                                COALESCE(SUM(CASE
                                    WHEN COALESCE(p.payment_type, 'booking') = 'refund' AND p.status <> 'void'
                                    THEN p.amount ELSE 0
                                END), 0)
                                - COALESCE(SUM(CASE
                                    WHEN p.status = 'refunded'
                                      AND COALESCE(p.payment_type, 'booking') <> 'refund'
                                    THEN GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0) ELSE 0
                                END), 0),
                                0
                            )
                        ) AS total_refunded
                    FROM payments p
                    JOIN bookings b_scope ON b_scope.id = p.booking_id
                    WHERE b_scope.guest_id = $1
                    GROUP BY p.booking_id
                )
                SELECT
                    b.id,
                    b.booking_number,
                    b.check_in_date,
                    b.check_out_date,
                    b.nights::BIGINT AS nights,
                    b.status,
                    b.payment_status,
                    b.total_amount,
                    COALESCE(p.total_paid, 0) AS total_paid,
                    GREATEST(b.total_amount - COALESCE(p.total_paid, 0) + COALESCE(p.total_refunded, 0), 0) AS balance_due,
                    b.created_at,
                    r.room_number,
                    COALESCE(rt.name, '') AS room_type,
                    b.special_requests,
                    b.source
                FROM bookings b
                JOIN rooms r ON b.room_id = r.id
                LEFT JOIN room_types rt ON r.room_type_id = rt.id
                LEFT JOIN payment_totals p ON p.booking_id = b.id
                WHERE b.guest_id = $1 AND b.status NOT IN ('voided', 'comp_void')
                ORDER BY b.check_in_date DESC, b.created_at DESC
                LIMIT 50
            "#;

        let rows = sqlx::query(query)
            .bind(guest_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        rows.iter()
            .map(|row| {
                Ok(GuestProfileBooking {
                    id: row.get("id"),
                    booking_number: row.try_get("booking_number").ok(),
                    check_in_date: get_required_date(row, "check_in_date")?,
                    check_out_date: get_required_date(row, "check_out_date")?,
                    nights: row.try_get("nights").unwrap_or(0),
                    status: row.get("status"),
                    payment_status: row.try_get("payment_status").ok(),
                    total_amount: row_mappers::get_decimal(row, "total_amount"),
                    total_paid: row_mappers::get_decimal(row, "total_paid"),
                    balance_due: row_mappers::get_decimal(row, "balance_due"),
                    created_at: get_datetime(row, "created_at"),
                    room_number: row.get("room_number"),
                    room_type: row.try_get("room_type").unwrap_or_default(),
                    special_requests: row.try_get("special_requests").ok(),
                    source: row.try_get("source").ok(),
                })
            })
            .collect()
    }

    pub async fn duplicate_candidate_pool(
        pool: &DbPool,
        guest_id: i64,
        email: Option<&str>,
        phone_digits: Option<&str>,
        identity_document: Option<&str>,
        nick_name: &str,
        name_pattern: &str,
    ) -> Result<Vec<Guest>, ApiError> {
        let query = r#"
                SELECT id, nick_name, first_name, last_name, email, phone, ic_number, nationality,
                       address_line_1 as address_line1, city, state as state_province,
                       postal_code, country, title, alt_phone, true as is_active,
                       guest_type, tourism_type,
                       COALESCE(discount_percentage, 0) as discount_percentage,
                       company_name,
                       COALESCE(complimentary_nights_credit, 0) as complimentary_nights_credit,
                       created_at, updated_at,
                       NULL::BIGINT as bookings_count,
                       NULL::DATE as last_stay_date
                FROM guests
                WHERE id != $1
                  AND deleted_at IS NULL
                  AND (
                    ($2::TEXT IS NOT NULL AND LOWER(TRIM(email)) = LOWER(TRIM($2)))
                    OR ($3::TEXT IS NOT NULL AND regexp_replace(COALESCE(phone, ''), '[^0-9]', '', 'g') = $3)
                    OR ($4::TEXT IS NOT NULL AND LOWER(TRIM(ic_number)) = LOWER(TRIM($4)))
                    OR LOWER(TRIM(nick_name)) = LOWER(TRIM($5))
                    OR LOWER(nick_name) LIKE LOWER($6) ESCAPE '\'
                  )
                ORDER BY updated_at DESC
                LIMIT 100
            "#;

        sqlx::query_as::<_, Guest>(query)
            .bind(guest_id)
            .bind(email)
            .bind(phone_digits)
            .bind(identity_document)
            .bind(nick_name)
            .bind(name_pattern)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn upsert_link(
        pool: &DbPool,
        user_id: i64,
        input: LinkGuestInput,
    ) -> Result<(), ApiError> {
        sqlx::query(
            r#"
            INSERT INTO user_guests (user_id, guest_id, relationship_type, can_book_for, can_view_bookings, can_modify, notes, linked_by)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            ON CONFLICT (user_id, guest_id) DO UPDATE SET
                relationship_type = EXCLUDED.relationship_type,
                can_book_for = EXCLUDED.can_book_for,
                can_view_bookings = EXCLUDED.can_view_bookings,
                can_modify = EXCLUDED.can_modify,
                notes = EXCLUDED.notes
            "#,
        )
        .bind(user_id)
        .bind(input.guest_id)
        .bind(input.relationship_type.unwrap_or_else(|| "owner".to_string()))
        .bind(input.can_book_for.unwrap_or(true))
        .bind(input.can_view_bookings.unwrap_or(true))
        .bind(input.can_modify.unwrap_or(true))
        .bind(input.notes)
        .bind(user_id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(ApiError::from)
    }

    pub async fn unlink(pool: &DbPool, user_id: i64, guest_id: i64) -> Result<bool, ApiError> {
        let result = sqlx::query("DELETE FROM user_guests WHERE user_id = $1 AND guest_id = $2")
            .bind(user_id)
            .bind(guest_id)
            .execute(pool)
            .await
            .map_err(ApiError::from)?;

        Ok(result.rows_affected() > 0)
    }

    pub async fn linked_guests(pool: &DbPool, user_id: i64) -> Result<Vec<Guest>, ApiError> {
        sqlx::query_as::<_, Guest>(
            r#"
            SELECT DISTINCT g.id, g.nick_name, g.first_name, g.last_name, g.email, g.phone, g.ic_number, g.nationality,
                   g.address_line_1 as address_line1, g.city, g.state as state_province, g.postal_code, g.country, g.title, g.alt_phone,
                   true as is_active,
                   g.guest_type,
                   g.tourism_type,
                   COALESCE(g.discount_percentage, 0) as discount_percentage,
                   g.company_name,
                   COALESCE(g.complimentary_nights_credit, 0) as complimentary_nights_credit,
                   g.created_at, g.updated_at,
                   NULL::BIGINT as bookings_count,
                   NULL::DATE as last_stay_date
            FROM guests g
            INNER JOIN user_guests ug ON g.id = ug.guest_id
            WHERE ug.user_id = $1 AND g.deleted_at IS NULL
            ORDER BY g.nick_name
            "#,
        )
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn has_modifiable_relationship(
        pool: &DbPool,
        user_id: i64,
        guest_id: i64,
    ) -> Result<bool, ApiError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM user_guests WHERE user_id = $1 AND guest_id = $2 AND can_modify = true)"
        )
        .bind(user_id)
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn upgrade_guest_to_user(
        pool: &DbPool,
        guest_id: i64,
        username: &str,
        password_hash: &str,
        role: &str,
    ) -> Result<i64, ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;

        let guest_row = sqlx::query(
            r#"
            SELECT id, email, phone, nick_name, first_name, last_name
            FROM guests
            WHERE id = $1 AND deleted_at IS NULL
            FOR UPDATE
            "#,
        )
        .bind(guest_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("Guest not found or deleted".to_string()))?;

        let email: Option<String> = guest_row.try_get("email").ok().flatten();
        let email = email
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .ok_or_else(|| {
                ApiError::BadRequest("Guest must have an email address to upgrade".to_string())
            })?
            .to_string();

        let existing_link: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM users WHERE guest_id = $1 AND deleted_at IS NULL LIMIT 1",
        )
        .bind(guest_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if existing_link.is_some() {
            return Err(ApiError::BadRequest(
                "Guest already has a linked user account".to_string(),
            ));
        }

        let duplicate: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM users WHERE (LOWER(username) = LOWER($1) OR LOWER(email) = LOWER($2)) AND deleted_at IS NULL LIMIT 1",
        )
        .bind(username.trim())
        .bind(&email)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if duplicate.is_some() {
            return Err(ApiError::BadRequest(
                "User with this username or email already exists".to_string(),
            ));
        }

        let first_name: Option<String> = guest_row.try_get("first_name").ok().flatten();
        let last_name: Option<String> = guest_row.try_get("last_name").ok().flatten();
        let nick_name: String = guest_row.try_get("nick_name").unwrap_or_default();
        let phone: Option<String> = guest_row.try_get("phone").ok().flatten();
        let full_name = match (
            first_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            last_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        ) {
            (Some(f), Some(l)) => format!("{f} {l}"),
            (Some(f), None) => f.to_string(),
            _ if !nick_name.trim().is_empty() => nick_name.trim().to_string(),
            _ => username.trim().to_string(),
        };

        let new_user_id: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO users (
                uuid, username, email, password_hash, full_name, phone,
                user_type, guest_id, is_active, is_verified, created_at
            )
            VALUES ($1::uuid, $2, $3, $4, $5, $6, 'guest', $7, true, true, CURRENT_TIMESTAMP)
            RETURNING id
            "#,
        )
        .bind(crate::core::db::generate_uuid())
        .bind(username.trim())
        .bind(&email)
        .bind(password_hash)
        .bind(&full_name)
        .bind(phone)
        .bind(guest_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| {
            if let sqlx::Error::Database(db_err) = &e
                && db_err.code().as_deref() == Some("23505")
            {
                ApiError::BadRequest("User with this email already exists".to_string())
            } else {
                ApiError::from(e)
            }
        })?;

        let role_id: Option<i64> =
            sqlx::query_scalar("SELECT id FROM roles WHERE LOWER(name) = LOWER($1) LIMIT 1")
                .bind(role)
                .fetch_optional(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        if let Some(role_id) = role_id {
            sqlx::query(
                "INSERT INTO user_roles (user_id, role_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
            )
            .bind(new_user_id)
            .bind(role_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        }

        sqlx::query(
            "INSERT INTO user_guests (user_id, guest_id, relationship_type, can_book_for, can_view_bookings, can_modify) \
             VALUES ($1, $2, 'self', true, true, true) \
             ON CONFLICT (user_id, guest_id) DO NOTHING",
        )
        .bind(new_user_id)
        .bind(guest_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        tx.commit().await.map_err(ApiError::from)?;
        Ok(new_user_id)
    }

    pub async fn transfer_portal_account(
        pool: &DbPool,
        target_guest_id: i64,
        username: &str,
    ) -> Result<GuestPortalAccountTransfer, ApiError> {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;

        let target_is_active: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM guests WHERE id = $1 AND deleted_at IS NULL AND is_active = true",
        )
        .bind(target_guest_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if target_is_active.is_none() {
            return Err(ApiError::BadRequest(
                "Guest portal accounts can only be assigned to an active guest".to_string(),
            ));
        }

        let account: Option<(i64, Option<i64>)> = sqlx::query_as(
            "SELECT id, guest_id FROM users \
             WHERE username = $1 AND user_type = 'guest' AND is_active = true AND deleted_at IS NULL",
        )
        .bind(username)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        let Some((user_id, previous_guest_id)) = account else {
            return Err(ApiError::NotFound(
                "Active guest portal account not found".to_string(),
            ));
        };

        let existing_target_account: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM users \
             WHERE guest_id = $1 AND id <> $2 AND user_type = 'guest' \
               AND is_active = true AND deleted_at IS NULL \
             ORDER BY id LIMIT 1",
        )
        .bind(target_guest_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if existing_target_account.is_some() {
            return Err(ApiError::Conflict(
                "This guest already has an active guest portal account".to_string(),
            ));
        }

        // Portal bearer sessions and linked user sessions/tokens belong to the
        // previous identity binding. Revoke all active sessions/tokens and
        // replace the guest link atomically so a transfer cannot leave stale
        // access to either the old guest profile or the portal login user.
        if let Some(previous_guest_id) = previous_guest_id {
            sqlx::query("DELETE FROM guest_portal_sessions WHERE guest_id = $1")
                .bind(previous_guest_id)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;
            sqlx::query("DELETE FROM user_guests WHERE user_id = $1 AND guest_id = $2")
                .bind(user_id)
                .bind(previous_guest_id)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        }

        sqlx::query(
            "UPDATE refresh_tokens SET is_revoked = true, revoked_at = CURRENT_TIMESTAMP WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        sqlx::query(
            "UPDATE user_sessions SET is_active = false WHERE user_id = $1 AND is_active = true",
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        sqlx::query("UPDATE users SET guest_id = $1, updated_at = CURRENT_TIMESTAMP WHERE id = $2")
            .bind(target_guest_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;

        sqlx::query(
            "INSERT INTO user_guests (user_id, guest_id, relationship_type, can_book_for, can_view_bookings, can_modify) \
             VALUES ($1, $2, 'self', true, true, true) \
             ON CONFLICT (user_id, guest_id) DO UPDATE SET \
                 relationship_type = 'self', \
                 can_book_for = true, \
                 can_view_bookings = true, \
                 can_modify = true, \
                 updated_at = CURRENT_TIMESTAMP",
        )
        .bind(user_id)
        .bind(target_guest_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        tx.commit().await.map_err(ApiError::from)?;

        Ok(GuestPortalAccountTransfer {
            user_id,
            previous_guest_id,
        })
    }

    pub async fn has_link(pool: &DbPool, user_id: i64, guest_id: i64) -> Result<bool, ApiError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM user_guests WHERE user_id = $1 AND guest_id = $2)",
        )
        .bind(user_id)
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn guest_info(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Option<(i64, String)>, ApiError> {
        sqlx::query_as("SELECT id, nick_name FROM guests WHERE id = $1 AND deleted_at IS NULL")
            .bind(guest_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn guest_credits(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Vec<GuestCreditRow>, ApiError> {
        sqlx::query_as::<_, GuestCreditRow>(
            r#"
            SELECT
                gcc.id,
                gcc.guest_id,
                gcc.room_type_id,
                rt.name as room_type_name,
                rt.code as room_type_code,
                gcc.nights_available,
                COALESCE(gcc.created_at, CURRENT_TIMESTAMP) AS created_at,
                COALESCE(gcc.updated_at, CURRENT_TIMESTAMP) AS updated_at
            FROM guest_complimentary_credits gcc
            INNER JOIN room_types rt ON gcc.room_type_id = rt.id
            WHERE gcc.guest_id = $1 AND gcc.nights_available > 0
            ORDER BY rt.name
            "#,
        )
        .bind(guest_id)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn legacy_credit_total(pool: &DbPool, guest_id: i64) -> i32 {
        sqlx::query_scalar(
            "SELECT COALESCE(complimentary_nights_credit, 0) FROM guests WHERE id = $1",
        )
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .unwrap_or(0)
    }

    pub async fn linked_guest_credit_rows(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<Vec<LinkedGuestCreditRow>, ApiError> {
        let query = r#"
                SELECT DISTINCT g.id, g.nick_name, g.email, COALESCE(g.complimentary_nights_credit, 0) as legacy_credits
                FROM guests g
                INNER JOIN user_guests ug ON g.id = ug.guest_id
                WHERE ug.user_id = $1 AND g.deleted_at IS NULL
                ORDER BY g.nick_name
            "#;

        sqlx::query_as::<_, LinkedGuestCreditRow>(query)
            .bind(user_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn all_guest_credit_rows(
        pool: &DbPool,
    ) -> Result<Vec<LinkedGuestCreditRow>, ApiError> {
        let query = r#"
                SELECT DISTINCT g.id, g.nick_name, g.email, COALESCE(g.complimentary_nights_credit, 0) as legacy_credits
                FROM guests g
                WHERE g.deleted_at IS NULL
                  AND EXISTS (
                      SELECT 1
                      FROM guest_complimentary_credits gcc
                      WHERE gcc.guest_id = g.id AND gcc.nights_available > 0
                  )
                ORDER BY g.nick_name
            "#;

        sqlx::query_as::<_, LinkedGuestCreditRow>(query)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn room_credits_by_guest(pool: &DbPool, guest_id: i64) -> Vec<GuestRoomCreditRow> {
        Self::room_credits_by_guests(pool, &[guest_id])
            .await
            .remove(&guest_id)
            .unwrap_or_default()
    }

    pub async fn room_credits_by_guests(
        pool: &DbPool,
        guest_ids: &[i64],
    ) -> HashMap<i64, Vec<GuestRoomCreditRow>> {
        if guest_ids.is_empty() {
            return HashMap::new();
        }
        let rows = sqlx::query(
            r#"
            SELECT
                gcc.guest_id,
                gcc.room_type_id,
                rt.name as room_type_name,
                rt.code as room_type_code,
                gcc.nights_available
            FROM guest_complimentary_credits gcc
            INNER JOIN room_types rt ON gcc.room_type_id = rt.id
            WHERE gcc.guest_id = ANY($1) AND gcc.nights_available > 0
            ORDER BY gcc.guest_id, rt.name
            "#,
        )
        .bind(guest_ids)
        .fetch_all(pool)
        .await
        .unwrap_or_default();

        let mut grouped: HashMap<i64, Vec<GuestRoomCreditRow>> =
            HashMap::with_capacity(guest_ids.len());
        for row in rows {
            let Ok(guest_id) = row.try_get::<i64, _>("guest_id") else {
                continue;
            };
            let item = GuestRoomCreditRow {
                room_type_id: row.try_get("room_type_id").unwrap_or_default(),
                room_type_name: row.try_get("room_type_name").unwrap_or_default(),
                room_type_code: row.try_get("room_type_code").unwrap_or_default(),
                nights_available: row.try_get("nights_available").unwrap_or_default(),
            };
            grouped.entry(guest_id).or_default().push(item);
        }
        grouped
    }
}

/// WHERE-clause fragment shared by the count and data queries in
/// `find_paginated`. Literal-only — user-controlled values stay bound
/// parameters in the caller (`search`), so nothing here needs escaping.
fn list_filter_clause(params: &GuestPaginationParams) -> String {
    let guest_type_filter = params
        .guest_type
        .as_deref()
        .filter(|s| !s.trim().is_empty());
    let tourism_type_filter = params
        .tourism_type
        .as_deref()
        .filter(|s| !s.trim().is_empty());

    let mut filter_clause = String::new();
    match guest_type_filter {
        Some("member") => filter_clause.push_str(" AND guest_type = 'member'"),
        Some("non_member") => {
            filter_clause.push_str(" AND (guest_type = 'non_member' OR guest_type IS NULL)");
        }
        _ => {}
    }
    match tourism_type_filter {
        Some("local") => filter_clause.push_str(" AND tourism_type = 'local'"),
        Some("foreign") => filter_clause.push_str(" AND tourism_type = 'foreign'"),
        _ => {}
    }
    if params.missing_tourism.unwrap_or(false) {
        filter_clause.push_str(" AND tourism_type IS NULL");
    }
    if params.missing_info.unwrap_or(false) {
        filter_clause.push_str(
            " AND ((NULLIF(TRIM(COALESCE(email, '')), '') IS NULL \
             AND NULLIF(TRIM(COALESCE(phone, '')), '') IS NULL) \
             OR NULLIF(TRIM(COALESCE(ic_number, '')), '') IS NULL)",
        );
    }
    if params.vip.unwrap_or(false) {
        filter_clause.push_str(" AND vip_status IS NOT NULL AND vip_status <> ''");
    }
    if params.blacklisted.unwrap_or(false) {
        filter_clause.push_str(" AND is_blacklisted = true");
    }
    if params.has_open_support.unwrap_or(false) {
        // "Open" follows the staff inbox definition (`queue_metrics`
        // total_open / unassigned / mine queues): every status but 'closed'.
        // A 'resolved' conversation is still reopenable, so it stays open
        // until staff closes it.
        filter_clause.push_str(
            " AND EXISTS (SELECT 1 FROM support_conversations sc \
             WHERE sc.guest_id = guests.id AND sc.status <> 'closed')",
        );
    }
    match params.segment.as_deref() {
        Some("returning") => filter_clause.push_str(
            " AND guests.id IN (SELECT b.guest_id FROM bookings b \
             WHERE b.status IN ('checked_out', 'completed') \
             GROUP BY b.guest_id HAVING COUNT(*) >= 2)",
        ),
        Some("in_house") => filter_clause.push_str(
            " AND EXISTS (SELECT 1 FROM bookings b \
             WHERE b.guest_id = guests.id \
               AND b.status IN ('checked_in', 'auto_checked_in'))",
        ),
        Some("upcoming") => filter_clause.push_str(
            " AND EXISTS (SELECT 1 FROM bookings b \
             WHERE b.guest_id = guests.id \
               AND b.status IN ('confirmed', 'pending_confirmation') \
               AND b.check_in_date >= CURRENT_DATE)",
        ),
        Some("inactive") => filter_clause.push_str(
            " AND NOT EXISTS (SELECT 1 FROM bookings b \
             WHERE b.guest_id = guests.id \
               AND b.status IN ('checked_out', 'completed') \
               AND b.check_out_date >= CURRENT_DATE - INTERVAL '365 days')",
        ),
        _ => {}
    }
    filter_clause
}

fn get_optional_date(row: &DbRow, col: &str) -> Option<NaiveDate> {
    row.try_get::<Option<NaiveDate>, _>(col).ok().flatten()
}

fn get_required_date(row: &DbRow, col: &str) -> Result<NaiveDate, ApiError> {
    row.try_get::<NaiveDate, _>(col)
        .map_err(|e| ApiError::Database(e.to_string()))
}

fn get_datetime(row: &DbRow, col: &str) -> DateTime<Utc> {
    row.try_get(col).unwrap_or_else(|_| Utc::now())
}

#[cfg(test)]
mod list_filter_clause_tests {
    use super::list_filter_clause;
    use crate::models::GuestPaginationParams;

    fn params() -> GuestPaginationParams {
        GuestPaginationParams {
            page: None,
            page_size: None,
            search: None,
            guest_type: None,
            tourism_type: None,
            missing_tourism: None,
            missing_info: None,
            vip: None,
            blacklisted: None,
            has_open_support: None,
            segment: None,
        }
    }

    #[test]
    fn empty_params_produce_no_filter() {
        assert_eq!(list_filter_clause(&params()), "");
    }

    #[test]
    fn false_flags_produce_no_filter() {
        let mut p = params();
        p.vip = Some(false);
        p.blacklisted = Some(false);
        p.has_open_support = Some(false);
        assert_eq!(list_filter_clause(&p), "");
    }

    #[test]
    fn vip_filters_on_non_empty_vip_status() {
        let mut p = params();
        p.vip = Some(true);
        assert_eq!(
            list_filter_clause(&p),
            " AND vip_status IS NOT NULL AND vip_status <> ''"
        );
    }

    #[test]
    fn blacklisted_filters_on_strict_true() {
        let mut p = params();
        p.blacklisted = Some(true);
        assert_eq!(list_filter_clause(&p), " AND is_blacklisted = true");
    }

    #[test]
    fn has_open_support_matches_inbox_open_definition() {
        let mut p = params();
        p.has_open_support = Some(true);
        assert_eq!(
            list_filter_clause(&p),
            " AND EXISTS (SELECT 1 FROM support_conversations sc \
             WHERE sc.guest_id = guests.id AND sc.status <> 'closed')"
        );
    }

    #[test]
    fn segment_returning_adds_two_completed_stays_clause() {
        let mut p = params();
        p.segment = Some("returning".into());
        let clause = list_filter_clause(&p);
        assert!(clause.contains("checked_out"));
        assert!(clause.contains("completed"));
        assert!(clause.contains(">= 2") || clause.contains(">=2"));
    }

    #[test]
    fn segment_in_house_uses_checked_in_statuses() {
        let mut p = params();
        p.segment = Some("in_house".into());
        let clause = list_filter_clause(&p);
        assert!(clause.contains("checked_in"));
    }

    #[test]
    fn segment_unknown_value_is_ignored() {
        let mut p = params();
        p.segment = Some("nonsense".into());
        assert_eq!(list_filter_clause(&p), "");
    }

    #[test]
    fn filters_compose_in_stable_order() {
        let mut p = params();
        p.guest_type = Some("member".to_string());
        p.missing_info = Some(true);
        p.vip = Some(true);
        p.blacklisted = Some(true);
        p.has_open_support = Some(true);
        assert_eq!(
            list_filter_clause(&p),
            " AND guest_type = 'member' \
             AND ((NULLIF(TRIM(COALESCE(email, '')), '') IS NULL \
             AND NULLIF(TRIM(COALESCE(phone, '')), '') IS NULL) \
             OR NULLIF(TRIM(COALESCE(ic_number, '')), '') IS NULL) \
             AND vip_status IS NOT NULL AND vip_status <> '' \
             AND is_blacklisted = true \
             AND EXISTS (SELECT 1 FROM support_conversations sc \
             WHERE sc.guest_id = guests.id AND sc.status <> 'closed')"
        );
    }
}
