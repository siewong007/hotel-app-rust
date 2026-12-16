//! Persistence for promotion campaigns and guest vouchers.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::{QueryBuilder, Row, query, query_scalar};

use super::models::{
    Promotion, PublicPromotion, Voucher, VoucherBatch, VoucherSummary, VoucherSummaryDiscount,
};
use super::validation::{PromotionDraft, PromotionRuleExtras};
use crate::core::db::{DbPool, DbRow, DbTransaction, decimal_to_db, opt_decimal_to_db};
use crate::core::error::ApiError;
use crate::models::row_mappers::{get_bool, get_decimal, get_opt_decimal};

const PROMOTION_COLUMNS: &str = r#"
    p.id,
    p.slug,
    p.name,
    p.description,
    p.terms,
    p.status,
    p.promotion_kind,
    p.discount_type,
    p.discount_value,
    p.max_discount_amount,
    p.currency,
    p.claim_starts_at,
    p.claim_ends_at,
    p.stay_starts_on,
    p.stay_ends_on,
    p.min_nights,
    p.max_nights,
    p.min_subtotal,
    CAST(p.claim_limit AS BIGINT) AS claim_limit,
    CAST(p.claimed_count AS BIGINT) AS claimed_count,
    p.per_guest_limit,
    p.is_public,
    p.is_cancellable,
    p.internal_code,
    p.objective,
    p.budget_cap,
    p.budget_spent,
    p.auto_pause_on_budget,
    p.stacking_mode,
    p.exclusion_group,
    p.advance_booking_min_days,
    p.advance_booking_max_days,
    p.allowed_checkin_days,
    p.allowed_stay_days,
    p.cloned_from_id,
    rt_ids.ids AS room_type_ids,
    ch_ids.ids AS booking_channel_ids,
    lt_ids.ids AS loyalty_tier_ids,
    rp_ids.ids AS rate_plan_ids,
    ex_ids.ids AS excluded_promotion_ids,
    CAST(p.version AS BIGINT) AS version,
    p.created_by,
    p.updated_by,
    p.created_at,
    p.updated_at
"#;

/// FROM clause for staff-facing promotion reads. The lateral joins fold the
/// targeting and exclusion sets into the row so list endpoints don't pay a
/// query per promotion per join table.
const PROMOTION_ADMIN_FROM: &str = r#"
    FROM promotions p
    LEFT JOIN LATERAL (
        SELECT array_agg(room_type_id ORDER BY room_type_id) AS ids
        FROM promotion_room_types t WHERE t.promotion_id = p.id
    ) rt_ids ON true
    LEFT JOIN LATERAL (
        SELECT array_agg(booking_channel_id ORDER BY booking_channel_id) AS ids
        FROM promotion_channels t WHERE t.promotion_id = p.id
    ) ch_ids ON true
    LEFT JOIN LATERAL (
        SELECT array_agg(loyalty_tier_id ORDER BY loyalty_tier_id) AS ids
        FROM promotion_loyalty_tiers t WHERE t.promotion_id = p.id
    ) lt_ids ON true
    LEFT JOIN LATERAL (
        SELECT array_agg(rate_plan_id ORDER BY rate_plan_id) AS ids
        FROM promotion_rate_plans t WHERE t.promotion_id = p.id
    ) rp_ids ON true
    LEFT JOIN LATERAL (
        SELECT array_agg(excluded_promotion_id ORDER BY excluded_promotion_id) AS ids
        FROM promotion_exclusions t WHERE t.promotion_id = p.id
    ) ex_ids ON true
"#;

/// Same projection as [`PROMOTION_COLUMNS`] but WITHOUT the staff-only
/// `created_by`/`updated_by` actor columns. Guest-facing and public catalogue
/// LIST queries use this projection directly. A few guest-facing branches
/// (e.g. the loyalty slug lookup) still fetch the full row for internal
/// checks — those must convert to `PublicPromotion` before serializing, which
/// is the enforced JSON boundary: `PublicPromotion` has no actor fields.
const PROMOTION_COLUMNS_PUBLIC: &str = r#"
    p.id,
    p.slug,
    p.name,
    p.description,
    p.terms,
    p.status,
    p.promotion_kind,
    p.discount_type,
    p.discount_value,
    p.max_discount_amount,
    p.currency,
    p.claim_starts_at,
    p.claim_ends_at,
    p.stay_starts_on,
    p.stay_ends_on,
    p.min_nights,
    p.max_nights,
    p.min_subtotal,
    CAST(p.claim_limit AS BIGINT) AS claim_limit,
    CAST(p.claimed_count AS BIGINT) AS claimed_count,
    p.per_guest_limit,
    p.is_public,
    p.is_cancellable,
    rt_ids.ids AS room_type_ids,
    CAST(p.version AS BIGINT) AS version,
    p.created_at,
    p.updated_at
"#;

/// Public catalogue reads only need room-type targeting — channel and tier
/// sets are staff-only detail.
const PROMOTION_PUBLIC_FROM: &str = r#"
    FROM promotions p
    LEFT JOIN LATERAL (
        SELECT array_agg(room_type_id ORDER BY room_type_id) AS ids
        FROM promotion_room_types t WHERE t.promotion_id = p.id
    ) rt_ids ON true
"#;

const VOUCHER_COLUMNS: &str = r#"
    v.id,
    v.promotion_id,
    v.guest_id,
    v.batch_id,
    p.name AS promotion_name,
    p.slug AS promotion_slug,
    p.is_cancellable,
    v.code,
    v.status,
    v.source,
    v.voucher_kind,
    v.initial_value,
    v.remaining_balance,
    v.currency,
    v.max_uses,
    v.uses_count,
    v.expires_at,
    v.claimed_at,
    v.redeemed_at,
    v.revoked_at,
    v.created_at
"#;

/// Admin projection: everything in [`VOUCHER_COLUMNS`] plus the owning guest's
/// display name and the revocation reason.
const VOUCHER_COLUMNS_ADMIN: &str = r#"
    v.id,
    v.promotion_id,
    v.guest_id,
    v.batch_id,
    p.name AS promotion_name,
    p.slug AS promotion_slug,
    p.is_cancellable,
    v.code,
    v.status,
    v.source,
    v.voucher_kind,
    v.initial_value,
    v.remaining_balance,
    v.currency,
    v.max_uses,
    v.uses_count,
    v.expires_at,
    v.claimed_at,
    v.redeemed_at,
    v.revoked_at,
    v.revocation_reason,
    v.created_at,
    g.nick_name AS guest_name
"#;

/// FROM clause for staff-facing voucher reads — adds the guests join needed
/// for `guest_name`. Guest-facing queries keep the promotions-only join.
const VOUCHER_ADMIN_FROM: &str = "FROM vouchers v JOIN promotions p ON p.id = v.promotion_id LEFT JOIN guests g ON g.id = v.guest_id";

fn decimal_to_f64(value: rust_decimal::Decimal) -> f64 {
    value.to_string().parse::<f64>().unwrap_or(0.0)
}

/// Whether `error` is the integrity violation raised by `constraint`. Same
/// dual-check convention as the guest/user repositories: match on the PG
/// `SQLSTATE` (or the SQLite wording the harness once produced) plus the
/// constraint name, which always appears in the server message.
fn is_constraint_violation(error: &sqlx::Error, pg_code: &str, constraint: &str) -> bool {
    let Some(database_error) = error.as_database_error() else {
        return false;
    };
    let matches_code = database_error.code().as_deref() == Some(pg_code)
        || database_error.message().contains("constraint failed");
    matches_code
        && (database_error.constraint() == Some(constraint)
            || database_error.message().contains(constraint))
}

fn id_list(row: &DbRow, column: &str) -> Vec<i64> {
    row.try_get::<Option<Vec<i64>>, _>(column)
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn day_list(row: &DbRow, column: &str) -> Vec<i16> {
    row.try_get::<Option<Vec<i16>>, _>(column)
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn promotion_from_row(row: &DbRow) -> Promotion {
    let status: String = row.try_get("status").unwrap_or_default();
    let claim_starts_at: Option<DateTime<Utc>> = row.try_get("claim_starts_at").ok().flatten();
    let claim_ends_at: Option<DateTime<Utc>> = row.try_get("claim_ends_at").ok().flatten();
    Promotion {
        id: row.try_get("id").unwrap_or_default(),
        slug: row.try_get("slug").unwrap_or_default(),
        name: row.try_get("name").unwrap_or_default(),
        description: row
            .try_get::<Option<String>, _>("description")
            .ok()
            .flatten(),
        terms: row.try_get::<Option<String>, _>("terms").ok().flatten(),
        lifecycle: super::lifecycle::lifecycle_for(
            &status,
            claim_starts_at,
            claim_ends_at,
            Utc::now(),
        )
        .to_string(),
        status,
        promotion_kind: row.try_get("promotion_kind").unwrap_or_default(),
        discount_type: row.try_get("discount_type").unwrap_or_default(),
        discount_value: decimal_to_f64(get_decimal(row, "discount_value")),
        max_discount_amount: get_opt_decimal(row, "max_discount_amount").map(decimal_to_f64),
        currency: row
            .try_get("currency")
            .unwrap_or_else(|_| crate::modules::settings::service::FALLBACK_CURRENCY.to_string()),
        claim_starts_at,
        claim_ends_at,
        stay_starts_on: row
            .try_get::<Option<NaiveDate>, _>("stay_starts_on")
            .ok()
            .flatten(),
        stay_ends_on: row
            .try_get::<Option<NaiveDate>, _>("stay_ends_on")
            .ok()
            .flatten(),
        min_nights: row.try_get::<Option<i32>, _>("min_nights").ok().flatten(),
        max_nights: row.try_get::<Option<i32>, _>("max_nights").ok().flatten(),
        min_subtotal: get_opt_decimal(row, "min_subtotal").map(decimal_to_f64),
        claim_limit: row.try_get::<Option<i64>, _>("claim_limit").ok().flatten(),
        claimed_count: row.try_get("claimed_count").unwrap_or_default(),
        per_guest_limit: row.try_get("per_guest_limit").unwrap_or(1),
        is_public: get_bool(row, "is_public"),
        is_cancellable: get_bool(row, "is_cancellable"),
        internal_code: row
            .try_get::<Option<String>, _>("internal_code")
            .ok()
            .flatten(),
        objective: row.try_get::<Option<String>, _>("objective").ok().flatten(),
        room_type_ids: id_list(row, "room_type_ids"),
        booking_channel_ids: id_list(row, "booking_channel_ids"),
        loyalty_tier_ids: id_list(row, "loyalty_tier_ids"),
        budget_cap: get_opt_decimal(row, "budget_cap").map(decimal_to_f64),
        budget_spent: decimal_to_f64(get_decimal(row, "budget_spent")),
        auto_pause_on_budget: get_bool(row, "auto_pause_on_budget"),
        stacking_mode: row
            .try_get::<Option<String>, _>("stacking_mode")
            .ok()
            .flatten()
            .unwrap_or_else(|| "exclusive".to_string()),
        exclusion_group: row
            .try_get::<Option<String>, _>("exclusion_group")
            .ok()
            .flatten(),
        advance_booking_min_days: row
            .try_get::<Option<i32>, _>("advance_booking_min_days")
            .ok()
            .flatten(),
        advance_booking_max_days: row
            .try_get::<Option<i32>, _>("advance_booking_max_days")
            .ok()
            .flatten(),
        allowed_checkin_days: day_list(row, "allowed_checkin_days"),
        allowed_stay_days: day_list(row, "allowed_stay_days"),
        cloned_from_id: row
            .try_get::<Option<i64>, _>("cloned_from_id")
            .ok()
            .flatten(),
        rate_plan_ids: id_list(row, "rate_plan_ids"),
        excluded_promotion_ids: id_list(row, "excluded_promotion_ids"),
        version: row.try_get("version").unwrap_or(1),
        created_by: row.try_get::<Option<i64>, _>("created_by").ok().flatten(),
        updated_by: row.try_get::<Option<i64>, _>("updated_by").ok().flatten(),
        created_at: row.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: row.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

/// Row mapper for [`PROMOTION_COLUMNS_PUBLIC`] — the row never contains
/// `created_by`/`updated_by`, so there is no field to accidentally read here.
fn public_promotion_from_row(row: &DbRow) -> PublicPromotion {
    PublicPromotion {
        id: row.try_get("id").unwrap_or_default(),
        slug: row.try_get("slug").unwrap_or_default(),
        name: row.try_get("name").unwrap_or_default(),
        description: row
            .try_get::<Option<String>, _>("description")
            .ok()
            .flatten(),
        terms: row.try_get::<Option<String>, _>("terms").ok().flatten(),
        status: row.try_get("status").unwrap_or_default(),
        promotion_kind: row.try_get("promotion_kind").unwrap_or_default(),
        discount_type: row.try_get("discount_type").unwrap_or_default(),
        discount_value: decimal_to_f64(get_decimal(row, "discount_value")),
        max_discount_amount: get_opt_decimal(row, "max_discount_amount").map(decimal_to_f64),
        currency: row
            .try_get("currency")
            .unwrap_or_else(|_| crate::modules::settings::service::FALLBACK_CURRENCY.to_string()),
        claim_starts_at: row
            .try_get::<Option<DateTime<Utc>>, _>("claim_starts_at")
            .ok()
            .flatten(),
        claim_ends_at: row
            .try_get::<Option<DateTime<Utc>>, _>("claim_ends_at")
            .ok()
            .flatten(),
        stay_starts_on: row
            .try_get::<Option<NaiveDate>, _>("stay_starts_on")
            .ok()
            .flatten(),
        stay_ends_on: row
            .try_get::<Option<NaiveDate>, _>("stay_ends_on")
            .ok()
            .flatten(),
        min_nights: row.try_get::<Option<i32>, _>("min_nights").ok().flatten(),
        max_nights: row.try_get::<Option<i32>, _>("max_nights").ok().flatten(),
        min_subtotal: get_opt_decimal(row, "min_subtotal").map(decimal_to_f64),
        claim_limit: row.try_get::<Option<i64>, _>("claim_limit").ok().flatten(),
        claimed_count: row.try_get("claimed_count").unwrap_or_default(),
        per_guest_limit: row.try_get("per_guest_limit").unwrap_or(1),
        is_public: get_bool(row, "is_public"),
        is_cancellable: get_bool(row, "is_cancellable"),
        room_type_ids: id_list(row, "room_type_ids"),
        version: row.try_get("version").unwrap_or(1),
        created_at: row.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: row.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn mask_voucher_code(code: &str) -> String {
    let suffix = code.chars().rev().take(4).collect::<Vec<_>>();
    let suffix = suffix.into_iter().rev().collect::<String>();
    if suffix.is_empty() {
        "••••".to_string()
    } else {
        format!("••••{suffix}")
    }
}

fn voucher_from_row(row: &DbRow, include_code: bool) -> Voucher {
    let raw_code = row.try_get::<String, _>("code").unwrap_or_default();
    Voucher {
        id: row.try_get("id").unwrap_or_default(),
        promotion_id: row.try_get("promotion_id").unwrap_or_default(),
        guest_id: row.try_get::<Option<i64>, _>("guest_id").ok().flatten(),
        batch_id: row.try_get::<Option<i64>, _>("batch_id").ok().flatten(),
        promotion_name: row.try_get("promotion_name").unwrap_or_default(),
        promotion_slug: row.try_get("promotion_slug").unwrap_or_default(),
        code: include_code.then_some(raw_code.clone()),
        code_masked: mask_voucher_code(&raw_code),
        status: row.try_get("status").unwrap_or_default(),
        source: row.try_get("source").unwrap_or_default(),
        voucher_kind: row
            .try_get::<Option<String>, _>("voucher_kind")
            .ok()
            .flatten()
            .unwrap_or_else(|| "promo".to_string()),
        initial_value: get_opt_decimal(row, "initial_value").map(decimal_to_f64),
        remaining_balance: get_opt_decimal(row, "remaining_balance").map(decimal_to_f64),
        currency: row.try_get::<Option<String>, _>("currency").ok().flatten(),
        max_uses: row
            .try_get::<Option<i32>, _>("max_uses")
            .ok()
            .flatten()
            .unwrap_or(1),
        uses_count: row
            .try_get::<Option<i32>, _>("uses_count")
            .ok()
            .flatten()
            .unwrap_or(0),
        is_cancellable: get_bool(row, "is_cancellable"),
        guest_name: row
            .try_get::<Option<String>, _>("guest_name")
            .ok()
            .flatten(),
        revocation_reason: row
            .try_get::<Option<String>, _>("revocation_reason")
            .ok()
            .flatten(),
        expires_at: row
            .try_get::<Option<DateTime<Utc>>, _>("expires_at")
            .ok()
            .flatten(),
        claimed_at: row
            .try_get::<Option<DateTime<Utc>>, _>("claimed_at")
            .ok()
            .flatten(),
        redeemed_at: row
            .try_get::<Option<DateTime<Utc>>, _>("redeemed_at")
            .ok()
            .flatten(),
        revoked_at: row
            .try_get::<Option<DateTime<Utc>>, _>("revoked_at")
            .ok()
            .flatten(),
        created_at: row.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn batch_from_row(row: &DbRow) -> VoucherBatch {
    VoucherBatch {
        id: row.try_get("id").unwrap_or_default(),
        promotion_id: row.try_get("promotion_id").unwrap_or_default(),
        promotion_name: row.try_get("promotion_name").unwrap_or_default(),
        promotion_slug: row.try_get("promotion_slug").unwrap_or_default(),
        batch_code: row.try_get("batch_code").unwrap_or_default(),
        prefix: row.try_get("prefix").unwrap_or_default(),
        quantity: row.try_get("quantity").unwrap_or_default(),
        voucher_kind: row.try_get("voucher_kind").unwrap_or_default(),
        initial_value: get_opt_decimal(row, "initial_value").map(decimal_to_f64),
        currency: row
            .try_get("currency")
            .unwrap_or_else(|_| crate::modules::settings::service::FALLBACK_CURRENCY.to_string()),
        max_uses: row.try_get("max_uses").unwrap_or(1),
        expires_at: row
            .try_get::<Option<DateTime<Utc>>, _>("expires_at")
            .ok()
            .flatten(),
        notes: row.try_get::<Option<String>, _>("notes").ok().flatten(),
        created_by: row.try_get::<Option<i64>, _>("created_by").ok().flatten(),
        created_at: row.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        issued_count: row.try_get("issued_count").unwrap_or_default(),
        available_count: row.try_get("available_count").unwrap_or_default(),
        redeemed_count: row.try_get("redeemed_count").unwrap_or_default(),
        revoked_count: row.try_get("revoked_count").unwrap_or_default(),
        expired_count: row.try_get("expired_count").unwrap_or_default(),
    }
}

pub struct PromotionRepository;

impl PromotionRepository {
    pub async fn list_public(
        pool: &DbPool,
        page_size: i64,
        offset: i64,
    ) -> Result<(i64, Vec<PublicPromotion>), ApiError> {
        let count_sql = r#"
                SELECT COUNT(*)
                FROM promotions p
                WHERE p.status = 'published'
                  AND p.is_public = true
                  AND (p.claim_starts_at IS NULL OR p.claim_starts_at <= CURRENT_TIMESTAMP)
                  AND (p.claim_ends_at IS NULL OR p.claim_ends_at >= CURRENT_TIMESTAMP)
                  AND (p.claim_limit IS NULL OR p.claimed_count < p.claim_limit)
                  AND (p.budget_cap IS NULL OR p.budget_spent < p.budget_cap)
            "#;
        let total = query_scalar::<_, i64>(count_sql)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
        let sql = r#"
                    SELECT {PROMOTION_COLUMNS}
                    {PROMOTION_PUBLIC_FROM}
                    WHERE p.status = 'published'
                      AND p.is_public = true
                      AND (p.claim_starts_at IS NULL OR p.claim_starts_at <= CURRENT_TIMESTAMP)
                      AND (p.claim_ends_at IS NULL OR p.claim_ends_at >= CURRENT_TIMESTAMP)
                      AND (p.claim_limit IS NULL OR p.claimed_count < p.claim_limit)
                      AND (p.budget_cap IS NULL OR p.budget_spent < p.budget_cap)
                    ORDER BY p.claim_ends_at NULLS LAST, p.created_at DESC
                    LIMIT $1 OFFSET $2
                "#
        .replace("{PROMOTION_COLUMNS}", PROMOTION_COLUMNS_PUBLIC)
        .replace("{PROMOTION_PUBLIC_FROM}", PROMOTION_PUBLIC_FROM);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(page_size)
            .bind(offset)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((total, rows.iter().map(public_promotion_from_row).collect()))
    }

    /// `lifecycle_filter` is a validated lifecycle name; the clause it maps to
    /// is a fixed literal selected by [`lifecycle::lifecycle_clause`], so no
    /// user input reaches the SQL text.
    pub async fn list_admin(
        pool: &DbPool,
        lifecycle_filter: Option<&str>,
        search: Option<&str>,
        page_size: i64,
        offset: i64,
    ) -> Result<(i64, Vec<Promotion>), ApiError> {
        let clause = lifecycle_filter
            .and_then(super::lifecycle::lifecycle_clause)
            .unwrap_or("true");
        let like_search = search.map(|s| {
            format!(
                "%{}%",
                crate::utils::sanitization::Sanitizer::escape_like_pattern(s)
            )
        });
        let count_sql = format!(
            r#"
                SELECT COUNT(*)
                {PROMOTION_ADMIN_FROM}
                WHERE ({clause})
                  AND ($1::text IS NULL OR LOWER(p.name) LIKE LOWER($1) ESCAPE '\' OR LOWER(p.slug) LIKE LOWER($1) ESCAPE '\')
            "#,
        );
        let total = query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*count_sql))
            .bind(like_search.as_deref())
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
        let sql = format!(
            r#"
                    SELECT {{PROMOTION_COLUMNS}}
                    {{PROMOTION_ADMIN_FROM}}
                    WHERE ({clause})
                      AND ($1::text IS NULL OR LOWER(p.name) LIKE LOWER($1) ESCAPE '\' OR LOWER(p.slug) LIKE LOWER($1) ESCAPE '\')
                    ORDER BY p.updated_at DESC
                    LIMIT $2 OFFSET $3
                "#
        )
        .replace("{PROMOTION_COLUMNS}", PROMOTION_COLUMNS)
        .replace("{PROMOTION_ADMIN_FROM}", PROMOTION_ADMIN_FROM);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(like_search.as_deref())
            .bind(page_size)
            .bind(offset)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((total, rows.iter().map(promotion_from_row).collect()))
    }

    pub async fn find_by_id(
        pool: &DbPool,
        promotion_id: i64,
    ) -> Result<Option<Promotion>, ApiError> {
        let sql = "SELECT {PROMOTION_COLUMNS} {PROMOTION_ADMIN_FROM} WHERE p.id = $1"
            .replace("{PROMOTION_COLUMNS}", PROMOTION_COLUMNS)
            .replace("{PROMOTION_ADMIN_FROM}", PROMOTION_ADMIN_FROM);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(promotion_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(promotion_from_row))
    }

    pub async fn find_by_slug(pool: &DbPool, slug: &str) -> Result<Option<Promotion>, ApiError> {
        let sql = "SELECT {PROMOTION_COLUMNS} {PROMOTION_ADMIN_FROM} WHERE p.slug = $1"
            .replace("{PROMOTION_COLUMNS}", PROMOTION_COLUMNS)
            .replace("{PROMOTION_ADMIN_FROM}", PROMOTION_ADMIN_FROM);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(slug)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(promotion_from_row))
    }

    pub async fn find_public_by_slug(
        pool: &DbPool,
        slug: &str,
    ) -> Result<Option<PublicPromotion>, ApiError> {
        // Same visibility predicate as the public catalogue list — a promotion
        // hidden there (full, out of window, private, unpublished) must not be
        // fetchable by guessing its slug.
        let sql = r#"
                    SELECT {PROMOTION_COLUMNS}
                    {PROMOTION_PUBLIC_FROM}
                    WHERE p.slug = $1
                      AND p.status = 'published'
                      AND p.is_public = true
                      AND (p.claim_starts_at IS NULL OR p.claim_starts_at <= CURRENT_TIMESTAMP)
                      AND (p.claim_ends_at IS NULL OR p.claim_ends_at >= CURRENT_TIMESTAMP)
                      AND (p.claim_limit IS NULL OR p.claimed_count < p.claim_limit)
                      AND (p.budget_cap IS NULL OR p.budget_spent < p.budget_cap)
                "#
        .replace("{PROMOTION_COLUMNS}", PROMOTION_COLUMNS_PUBLIC)
        .replace("{PROMOTION_PUBLIC_FROM}", PROMOTION_PUBLIC_FROM);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(slug)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(public_promotion_from_row))
    }

    /// Same projection as the pool reads, including targeting sets — claim and
    /// issue paths enforce targeting inside the transaction.
    pub async fn find_by_id_tx(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
    ) -> Result<Option<Promotion>, ApiError> {
        let sql = "SELECT {PROMOTION_COLUMNS} {PROMOTION_ADMIN_FROM} WHERE p.id = $1"
            .replace("{PROMOTION_COLUMNS}", PROMOTION_COLUMNS)
            .replace("{PROMOTION_ADMIN_FROM}", PROMOTION_ADMIN_FROM);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(promotion_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(promotion_from_row))
    }

    pub async fn find_by_id_for_update_tx(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
    ) -> Result<Option<Promotion>, ApiError> {
        query("SELECT id FROM promotions WHERE id = $1 FOR UPDATE")
            .bind(promotion_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Self::find_by_id_tx(tx, promotion_id).await
    }

    pub async fn list_live_admin(pool: &DbPool) -> Result<Vec<Promotion>, ApiError> {
        let sql = r#"
            SELECT {PROMOTION_COLUMNS}
            {PROMOTION_ADMIN_FROM}
            WHERE p.status = 'published'
              AND (p.claim_starts_at IS NULL OR p.claim_starts_at <= CURRENT_TIMESTAMP)
              AND (p.claim_ends_at IS NULL OR p.claim_ends_at >= CURRENT_TIMESTAMP)
            ORDER BY p.id ASC
        "#
        .replace("{PROMOTION_COLUMNS}", PROMOTION_COLUMNS)
        .replace("{PROMOTION_ADMIN_FROM}", PROMOTION_ADMIN_FROM);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(promotion_from_row).collect())
    }

    pub async fn insert_promotion(
        tx: &mut DbTransaction<'_>,
        draft: &PromotionDraft,
        actor_id: i64,
    ) -> Result<i64, ApiError> {
        query_scalar(
            r#"
                INSERT INTO promotions (
                    slug, name, description, terms, promotion_kind, discount_type,
                    discount_value, max_discount_amount, currency, claim_starts_at,
                    claim_ends_at, stay_starts_on, stay_ends_on, min_nights, max_nights,
                    min_subtotal, claim_limit, per_guest_limit, is_public, is_cancellable,
                    internal_code, objective, created_by, updated_by
                ) VALUES (
                    $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
                    $15, $16, $17, $18, $19, $20, $21, $22, $23, $24
                ) RETURNING id
            "#,
        )
        .bind(&draft.slug)
        .bind(&draft.name)
        .bind(&draft.description)
        .bind(&draft.terms)
        .bind(&draft.promotion_kind)
        .bind(&draft.discount_type)
        .bind(decimal_to_db(draft.discount_value))
        .bind(opt_decimal_to_db(draft.max_discount_amount))
        .bind(&draft.currency)
        .bind(draft.claim_starts_at)
        .bind(draft.claim_ends_at)
        .bind(draft.stay_starts_on)
        .bind(draft.stay_ends_on)
        .bind(draft.min_nights)
        .bind(draft.max_nights)
        .bind(opt_decimal_to_db(draft.min_subtotal))
        .bind(draft.claim_limit)
        .bind(draft.per_guest_limit)
        .bind(draft.is_public)
        .bind(draft.is_cancellable)
        .bind(&draft.internal_code)
        .bind(&draft.objective)
        .bind(actor_id)
        .bind(actor_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn update_promotion(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        expected_version: Option<i64>,
        draft: &PromotionDraft,
        actor_id: i64,
    ) -> Result<Option<i64>, ApiError> {
        query_scalar(
            r#"
                UPDATE promotions SET
                    slug = $1, name = $2, description = $3, terms = $4,
                    promotion_kind = $5, discount_type = $6, discount_value = $7,
                    max_discount_amount = $8, currency = $9, claim_starts_at = $10,
                    claim_ends_at = $11, stay_starts_on = $12, stay_ends_on = $13,
                    min_nights = $14, max_nights = $15, min_subtotal = $16,
                    claim_limit = $17, per_guest_limit = $18, is_public = $19,
                    is_cancellable = $20, internal_code = $21, objective = $22,
                    updated_by = $23, updated_at = CURRENT_TIMESTAMP, version = version + 1
                WHERE id = $24
                  AND ($25::bigint IS NULL OR version::bigint = $25)
                  AND status IN ('draft', 'paused')
                RETURNING id
            "#,
        )
        .bind(&draft.slug)
        .bind(&draft.name)
        .bind(&draft.description)
        .bind(&draft.terms)
        .bind(&draft.promotion_kind)
        .bind(&draft.discount_type)
        .bind(decimal_to_db(draft.discount_value))
        .bind(opt_decimal_to_db(draft.max_discount_amount))
        .bind(&draft.currency)
        .bind(draft.claim_starts_at)
        .bind(draft.claim_ends_at)
        .bind(draft.stay_starts_on)
        .bind(draft.stay_ends_on)
        .bind(draft.min_nights)
        .bind(draft.max_nights)
        .bind(opt_decimal_to_db(draft.min_subtotal))
        .bind(draft.claim_limit)
        .bind(draft.per_guest_limit)
        .bind(draft.is_public)
        .bind(draft.is_cancellable)
        .bind(&draft.internal_code)
        .bind(&draft.objective)
        .bind(actor_id)
        .bind(promotion_id)
        .bind(expected_version)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn replace_room_type_targets(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        room_type_ids: &[i64],
    ) -> Result<(), ApiError> {
        query("DELETE FROM promotion_room_types WHERE promotion_id = $1")
            .bind(promotion_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        if !room_type_ids.is_empty() {
            query("INSERT INTO promotion_room_types (promotion_id, room_type_id) SELECT $1, x FROM UNNEST($2::bigint[]) AS x ON CONFLICT DO NOTHING")
                .bind(promotion_id)
                .bind(room_type_ids)
                .execute(&mut **tx)
                .await
                .map_err(ApiError::from)?;
        }
        Ok(())
    }

    pub async fn replace_channel_targets(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        booking_channel_ids: &[i64],
    ) -> Result<(), ApiError> {
        query("DELETE FROM promotion_channels WHERE promotion_id = $1")
            .bind(promotion_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        if !booking_channel_ids.is_empty() {
            query("INSERT INTO promotion_channels (promotion_id, booking_channel_id) SELECT $1, x FROM UNNEST($2::bigint[]) AS x ON CONFLICT DO NOTHING")
                .bind(promotion_id)
                .bind(booking_channel_ids)
                .execute(&mut **tx)
                .await
                .map_err(ApiError::from)?;
        }
        Ok(())
    }

    pub async fn replace_tier_targets(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        loyalty_tier_ids: &[i64],
    ) -> Result<(), ApiError> {
        query("DELETE FROM promotion_loyalty_tiers WHERE promotion_id = $1")
            .bind(promotion_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        if !loyalty_tier_ids.is_empty() {
            query("INSERT INTO promotion_loyalty_tiers (promotion_id, loyalty_tier_id) SELECT $1, x FROM UNNEST($2::bigint[]) AS x ON CONFLICT DO NOTHING")
                .bind(promotion_id)
                .bind(loyalty_tier_ids)
                .execute(&mut **tx)
                .await
                .map_err(ApiError::from)?;
        }
        Ok(())
    }

    pub async fn replace_rate_plan_targets(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        rate_plan_ids: &[i64],
    ) -> Result<(), ApiError> {
        query("DELETE FROM promotion_rate_plans WHERE promotion_id = $1")
            .bind(promotion_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        if !rate_plan_ids.is_empty() {
            query("INSERT INTO promotion_rate_plans (promotion_id, rate_plan_id) SELECT $1, x FROM UNNEST($2::bigint[]) AS x ON CONFLICT DO NOTHING")
                .bind(promotion_id)
                .bind(rate_plan_ids)
                .execute(&mut **tx)
                .await
                .map_err(|error| {
                    if is_constraint_violation(&error, "23503", "promotion_rate_plans_rate_plan_id_fkey") {
                        return ApiError::BadRequest("One or more rate plans were not found".to_string());
                    }
                    ApiError::from(error)
                })?;
        }
        Ok(())
    }

    pub async fn replace_exclusion_targets(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        excluded_promotion_ids: &[i64],
    ) -> Result<(), ApiError> {
        if excluded_promotion_ids.contains(&promotion_id) {
            return Err(ApiError::BadRequest(
                "A promotion cannot exclude itself".to_string(),
            ));
        }
        query("DELETE FROM promotion_exclusions WHERE promotion_id = $1")
            .bind(promotion_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        if !excluded_promotion_ids.is_empty() {
            query("INSERT INTO promotion_exclusions (promotion_id, excluded_promotion_id) SELECT $1, x FROM UNNEST($2::bigint[]) AS x ON CONFLICT DO NOTHING")
                .bind(promotion_id)
                .bind(excluded_promotion_ids)
                .execute(&mut **tx)
                .await
                .map_err(|error| {
                    if is_constraint_violation(&error, "23503", "promotion_exclusions_excluded_promotion_id_fkey") {
                        return ApiError::BadRequest("One or more excluded promotions were not found".to_string());
                    }
                    ApiError::from(error)
                })?;
        }
        Ok(())
    }

    pub async fn save_promotion_extras_tx(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        extras: &PromotionRuleExtras,
    ) -> Result<(), ApiError> {
        let checkin_days = (!extras.allowed_checkin_days.is_empty())
            .then_some(extras.allowed_checkin_days.as_slice());
        let stay_days =
            (!extras.allowed_stay_days.is_empty()).then_some(extras.allowed_stay_days.as_slice());
        query(
            r#"
            UPDATE promotions SET
                budget_cap = $2,
                auto_pause_on_budget = $3,
                stacking_mode = $4,
                exclusion_group = $5,
                advance_booking_min_days = $6,
                advance_booking_max_days = $7,
                allowed_checkin_days = $8::smallint[],
                allowed_stay_days = $9::smallint[],
                cloned_from_id = COALESCE($10, cloned_from_id)
            WHERE id = $1
            "#,
        )
        .bind(promotion_id)
        .bind(opt_decimal_to_db(extras.budget_cap))
        .bind(extras.auto_pause_on_budget)
        .bind(&extras.stacking_mode)
        .bind(&extras.exclusion_group)
        .bind(extras.advance_booking_min_days)
        .bind(extras.advance_booking_max_days)
        .bind(checkin_days)
        .bind(stay_days)
        .bind(extras.cloned_from_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            if is_constraint_violation(&error, "23503", "promotions_cloned_from_id_fkey") {
                return ApiError::BadRequest(
                    "Source promotion for cloned_from_id was not found".to_string(),
                );
            }
            ApiError::from(error)
        })?;
        Self::replace_rate_plan_targets(tx, promotion_id, &extras.rate_plan_ids).await?;
        Self::replace_exclusion_targets(tx, promotion_id, &extras.excluded_promotion_ids).await?;
        Ok(())
    }

    pub async fn slug_exists_tx(tx: &mut DbTransaction<'_>, slug: &str) -> Result<bool, ApiError> {
        query_scalar("SELECT EXISTS(SELECT 1 FROM promotions WHERE slug = $1)")
            .bind(slug)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn clone_promotion_tx(
        tx: &mut DbTransaction<'_>,
        source_id: i64,
        new_slug: &str,
        new_name: &str,
        actor_id: i64,
    ) -> Result<i64, ApiError> {
        let cloned_id: i64 = query_scalar(
            r#"
            INSERT INTO promotions (
                slug, name, description, terms, status, promotion_kind, discount_type,
                discount_value, max_discount_amount, currency, claim_starts_at, claim_ends_at,
                stay_starts_on, stay_ends_on, min_nights, max_nights, min_subtotal,
                claim_limit, claimed_count, per_guest_limit, is_public, is_cancellable,
                internal_code, objective, budget_cap, budget_spent, auto_pause_on_budget,
                stacking_mode, exclusion_group, advance_booking_min_days,
                advance_booking_max_days, allowed_checkin_days, allowed_stay_days,
                cloned_from_id, version, created_by, updated_by
            )
            SELECT
                $2, $3, description, terms, 'draft', promotion_kind, discount_type,
                discount_value, max_discount_amount, currency, claim_starts_at, claim_ends_at,
                stay_starts_on, stay_ends_on, min_nights, max_nights, min_subtotal,
                claim_limit, 0, per_guest_limit, is_public, is_cancellable,
                internal_code, objective, budget_cap, 0, auto_pause_on_budget,
                stacking_mode, exclusion_group, advance_booking_min_days,
                advance_booking_max_days, allowed_checkin_days, allowed_stay_days,
                id, 1, $4, $4
            FROM promotions
            WHERE id = $1
            RETURNING id
            "#,
        )
        .bind(source_id)
        .bind(new_slug)
        .bind(new_name)
        .bind(actor_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|error| {
            if is_constraint_violation(&error, "23505", "promotions_slug_key") {
                return ApiError::Conflict("Promotion slug already exists".to_string());
            }
            ApiError::from(error)
        })?;

        query("INSERT INTO promotion_room_types (promotion_id, room_type_id) SELECT $1, room_type_id FROM promotion_room_types WHERE promotion_id = $2 ON CONFLICT DO NOTHING")
            .bind(cloned_id)
            .bind(source_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        query("INSERT INTO promotion_channels (promotion_id, booking_channel_id) SELECT $1, booking_channel_id FROM promotion_channels WHERE promotion_id = $2 ON CONFLICT DO NOTHING")
            .bind(cloned_id)
            .bind(source_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        query("INSERT INTO promotion_loyalty_tiers (promotion_id, loyalty_tier_id) SELECT $1, loyalty_tier_id FROM promotion_loyalty_tiers WHERE promotion_id = $2 ON CONFLICT DO NOTHING")
            .bind(cloned_id)
            .bind(source_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        query("INSERT INTO promotion_rate_plans (promotion_id, rate_plan_id) SELECT $1, rate_plan_id FROM promotion_rate_plans WHERE promotion_id = $2 ON CONFLICT DO NOTHING")
            .bind(cloned_id)
            .bind(source_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        query("INSERT INTO promotion_exclusions (promotion_id, excluded_promotion_id) SELECT $1, excluded_promotion_id FROM promotion_exclusions WHERE promotion_id = $2 AND excluded_promotion_id <> $1 ON CONFLICT DO NOTHING")
            .bind(cloned_id)
            .bind(source_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;

        Ok(cloned_id)
    }

    pub async fn guest_active_loyalty_tier_id(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Option<i64>, ApiError> {
        query_scalar(
            r#"
            SELECT la.current_tier_id
            FROM loyalty_members lm
            JOIN loyalty_accounts la ON la.member_id = lm.id
            WHERE lm.guest_id = $1 AND lm.status = 'active'
            LIMIT 1
            "#,
        )
        .bind(guest_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)
        .map(|opt: Option<Option<i64>>| opt.flatten())
    }

    /// True when the guest holds an active loyalty membership at one of
    /// `tier_ids`. Callers skip this entirely when the set is empty.
    pub async fn guest_in_loyalty_tiers(
        pool: &DbPool,
        guest_id: i64,
        tier_ids: &[i64],
    ) -> Result<bool, ApiError> {
        query_scalar(
            r#"SELECT EXISTS(
                SELECT 1 FROM loyalty_members lm
                JOIN loyalty_accounts la ON la.member_id = lm.id
                WHERE lm.guest_id = $1 AND lm.status = 'active'
                  AND la.current_tier_id = ANY($2)
            )"#,
        )
        .bind(guest_id)
        .bind(tier_ids)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn set_status(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        status: &str,
        expected_version: Option<i64>,
        actor_id: i64,
    ) -> Result<Option<i64>, ApiError> {
        query_scalar(r#"
                UPDATE promotions
                SET status = $1, updated_by = $2, updated_at = CURRENT_TIMESTAMP, version = version + 1
                WHERE id = $3 AND ($4::bigint IS NULL OR version::bigint = $4)
                RETURNING id
            "#)
        .bind(status)
        .bind(actor_id)
        .bind(promotion_id)
        .bind(expected_version)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn guest_has_voucher(
        pool: &DbPool,
        promotion_id: i64,
        guest_id: i64,
    ) -> Result<bool, ApiError> {
        query_scalar(
            "SELECT EXISTS(SELECT 1 FROM vouchers WHERE promotion_id = $1 AND guest_id = $2)",
        )
        .bind(promotion_id)
        .bind(guest_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn list_guest_vouchers(
        pool: &DbPool,
        guest_id: i64,
        page_size: i64,
        offset: i64,
    ) -> Result<(i64, Vec<Voucher>), ApiError> {
        let total = query_scalar::<_, i64>("SELECT COUNT(*) FROM vouchers WHERE guest_id = $1")
            .bind(guest_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
        let sql = r#"
                    SELECT {VOUCHER_COLUMNS}
                    FROM vouchers v JOIN promotions p ON p.id = v.promotion_id
                    WHERE v.guest_id = $1
                    ORDER BY CASE v.status WHEN 'available' THEN 0 WHEN 'redeemed' THEN 1 ELSE 2 END,
                             v.expires_at NULLS LAST, v.created_at DESC
                    LIMIT $2 OFFSET $3
                "#
        .replace("{VOUCHER_COLUMNS}", VOUCHER_COLUMNS);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(guest_id)
            .bind(page_size)
            .bind(offset)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((
            total,
            rows.iter().map(|row| voucher_from_row(row, true)).collect(),
        ))
    }

    /// `status` accepts the persisted vocabulary plus the query aliases
    /// `expired` (available, past `expires_at`) and `expiring_soon`
    /// (available, expiring within 7 days).
    pub async fn list_admin_vouchers(
        pool: &DbPool,
        status: Option<&str>,
        search: Option<&str>,
        promotion_id: Option<i64>,
        page_size: i64,
        offset: i64,
    ) -> Result<(i64, Vec<Voucher>), ApiError> {
        Self::list_admin_vouchers_filtered(
            pool,
            status,
            search,
            promotion_id,
            None,
            None,
            Some(page_size),
            Some(offset),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn list_admin_vouchers_filtered(
        pool: &DbPool,
        status: Option<&str>,
        search: Option<&str>,
        promotion_id: Option<i64>,
        batch_id: Option<i64>,
        voucher_kind: Option<&str>,
        limit: Option<i64>,
        offset: Option<i64>,
    ) -> Result<(i64, Vec<Voucher>), ApiError> {
        let like_search = search.map(|s| {
            format!(
                "%{}%",
                crate::utils::sanitization::Sanitizer::escape_like_pattern(s)
            )
        });
        let count_sql = r#"
                SELECT COUNT(*) FROM vouchers v
                JOIN promotions p ON p.id = v.promotion_id
                WHERE (
                    $1::text IS NULL
                    OR ($1 = 'expired' AND v.status = 'available' AND v.expires_at < CURRENT_TIMESTAMP)
                    OR ($1 = 'expiring_soon' AND v.status = 'available'
                        AND v.expires_at >= CURRENT_TIMESTAMP
                        AND v.expires_at < CURRENT_TIMESTAMP + INTERVAL '7 days')
                    OR ($1 <> 'expired' AND $1 <> 'expiring_soon' AND v.status = $1)
                )
                  AND ($2::text IS NULL OR LOWER(p.name) LIKE LOWER($6) ESCAPE '\' OR LOWER(v.code) = LOWER($2))
                  AND ($3::bigint IS NULL OR v.promotion_id = $3)
                  AND ($4::bigint IS NULL OR v.batch_id = $4)
                  AND ($5::text IS NULL OR v.voucher_kind = $5)
            "#;
        let total = query_scalar::<_, i64>(count_sql)
            .bind(status)
            .bind(search)
            .bind(promotion_id)
            .bind(batch_id)
            .bind(voucher_kind)
            .bind(like_search.as_deref())
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
        let sql = r#"
                    SELECT {VOUCHER_COLUMNS}
                    {VOUCHER_ADMIN_FROM}
                    WHERE (
                        $1::text IS NULL
                        OR ($1 = 'expired' AND v.status = 'available' AND v.expires_at < CURRENT_TIMESTAMP)
                        OR ($1 = 'expiring_soon' AND v.status = 'available'
                            AND v.expires_at >= CURRENT_TIMESTAMP
                            AND v.expires_at < CURRENT_TIMESTAMP + INTERVAL '7 days')
                        OR ($1 <> 'expired' AND $1 <> 'expiring_soon' AND v.status = $1)
                    )
                      -- Raw codes are masked in staff responses. Only allow an exact
                      -- code lookup so substring searches cannot become a code oracle.
                      AND ($2::text IS NULL OR LOWER(p.name) LIKE LOWER($6) ESCAPE '\' OR LOWER(v.code) = LOWER($2))
                      AND ($3::bigint IS NULL OR v.promotion_id = $3)
                      AND ($4::bigint IS NULL OR v.batch_id = $4)
                      AND ($5::text IS NULL OR v.voucher_kind = $5)
                    ORDER BY v.created_at DESC, v.id DESC
                    LIMIT $7 OFFSET COALESCE($8, 0)
                "#
        .replace("{VOUCHER_COLUMNS}", VOUCHER_COLUMNS_ADMIN)
        .replace("{VOUCHER_ADMIN_FROM}", VOUCHER_ADMIN_FROM);
        let rows = query(sqlx::AssertSqlSafe(&*sql))
            .bind(status)
            .bind(search)
            .bind(promotion_id)
            .bind(batch_id)
            .bind(voucher_kind)
            .bind(like_search.as_deref())
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok((
            total,
            rows.iter()
                .map(|row| voucher_from_row(row, false))
                .collect(),
        ))
    }

    pub async fn find_voucher_for_guest(
        pool: &DbPool,
        voucher_id: i64,
        guest_id: i64,
    ) -> Result<Option<Voucher>, ApiError> {
        let sql = "SELECT {VOUCHER_COLUMNS} FROM vouchers v JOIN promotions p ON p.id = v.promotion_id WHERE v.id = $1 AND v.guest_id = $2"
        .replace("{VOUCHER_COLUMNS}", VOUCHER_COLUMNS);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(voucher_id)
            .bind(guest_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(|row| voucher_from_row(row, true)))
    }

    pub async fn find_voucher_by_promotion_guest(
        pool: &DbPool,
        promotion_id: i64,
        guest_id: i64,
        include_code: bool,
    ) -> Result<Option<Voucher>, ApiError> {
        let sql = "SELECT {VOUCHER_COLUMNS} FROM vouchers v JOIN promotions p ON p.id = v.promotion_id WHERE v.promotion_id = $1 AND v.guest_id = $2"
        .replace("{VOUCHER_COLUMNS}", VOUCHER_COLUMNS);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(promotion_id)
            .bind(guest_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(|row| voucher_from_row(row, include_code)))
    }

    pub async fn find_voucher_admin(
        pool: &DbPool,
        voucher_id: i64,
    ) -> Result<Option<Voucher>, ApiError> {
        let sql = "SELECT {VOUCHER_COLUMNS} {VOUCHER_ADMIN_FROM} WHERE v.id = $1"
            .replace("{VOUCHER_COLUMNS}", VOUCHER_COLUMNS_ADMIN)
            .replace("{VOUCHER_ADMIN_FROM}", VOUCHER_ADMIN_FROM);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(voucher_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(|row| voucher_from_row(row, false)))
    }

    pub async fn find_voucher_with_code_admin(
        pool: &DbPool,
        voucher_id: i64,
    ) -> Result<Option<Voucher>, ApiError> {
        let sql = "SELECT {VOUCHER_COLUMNS} {VOUCHER_ADMIN_FROM} WHERE v.id = $1"
            .replace("{VOUCHER_COLUMNS}", VOUCHER_COLUMNS_ADMIN)
            .replace("{VOUCHER_ADMIN_FROM}", VOUCHER_ADMIN_FROM);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(voucher_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(|row| voucher_from_row(row, true)))
    }

    pub async fn find_voucher_by_code(
        pool: &DbPool,
        code: &str,
    ) -> Result<Option<Voucher>, ApiError> {
        let sql = "SELECT {VOUCHER_COLUMNS} {VOUCHER_ADMIN_FROM} WHERE UPPER(v.code) = UPPER($1)"
            .replace("{VOUCHER_COLUMNS}", VOUCHER_COLUMNS_ADMIN)
            .replace("{VOUCHER_ADMIN_FROM}", VOUCHER_ADMIN_FROM);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(code)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(|row| voucher_from_row(row, false)))
    }

    pub async fn lock_voucher_by_id_tx(
        tx: &mut DbTransaction<'_>,
        voucher_id: i64,
    ) -> Result<Option<Voucher>, ApiError> {
        let sql = "SELECT {VOUCHER_COLUMNS} {VOUCHER_ADMIN_FROM} WHERE v.id = $1 FOR UPDATE OF v"
            .replace("{VOUCHER_COLUMNS}", VOUCHER_COLUMNS_ADMIN)
            .replace("{VOUCHER_ADMIN_FROM}", VOUCHER_ADMIN_FROM);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(voucher_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(|row| voucher_from_row(row, false)))
    }

    pub async fn lock_voucher_by_code_tx(
        tx: &mut DbTransaction<'_>,
        code: &str,
    ) -> Result<Option<Voucher>, ApiError> {
        let sql = "SELECT {VOUCHER_COLUMNS} {VOUCHER_ADMIN_FROM} WHERE UPPER(v.code) = UPPER($1) FOR UPDATE OF v"
            .replace("{VOUCHER_COLUMNS}", VOUCHER_COLUMNS_ADMIN)
            .replace("{VOUCHER_ADMIN_FROM}", VOUCHER_ADMIN_FROM);
        let row = query(sqlx::AssertSqlSafe(&*sql))
            .bind(code)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(|row| voucher_from_row(row, false)))
    }

    pub async fn insert_voucher_if_new(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        guest_id: i64,
        code: &str,
        source: &str,
        expires_at: Option<DateTime<Utc>>,
        issued_by: Option<i64>,
    ) -> Result<Option<i64>, ApiError> {
        query_scalar(r#"
                INSERT INTO vouchers (promotion_id, guest_id, code, status, source, expires_at, issued_by, claimed_at)
                VALUES ($1, $2, $3, 'available', $4, $5, $6, CURRENT_TIMESTAMP)
                ON CONFLICT (promotion_id, guest_id) WHERE guest_id IS NOT NULL AND batch_id IS NULL DO NOTHING
                RETURNING id
            "#)
        .bind(promotion_id)
        .bind(guest_id)
        .bind(code)
        .bind(source)
        .bind(expires_at)
        .bind(issued_by)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            // The (promotion, guest) pair conflict is already filtered by
            // ON CONFLICT .. DO NOTHING; what remains is the code uniqueness
            // guard and the guest/promotion FKs, both client mistakes.
            if is_constraint_violation(&error, "23505", "vouchers_code_key") {
                return ApiError::Conflict(
                    "That voucher code is already in use".to_string(),
                );
            }
            if is_constraint_violation(&error, "23503", "vouchers_guest_id_fkey") {
                return ApiError::NotFound("Guest not found".to_string());
            }
            ApiError::from(error)
        })
    }

    pub async fn reserve_claim_capacity(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
    ) -> Result<bool, ApiError> {
        Self::reserve_claim_capacity_n(tx, promotion_id, 1).await
    }

    pub async fn reserve_claim_capacity_n(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        count: i64,
    ) -> Result<bool, ApiError> {
        let result = query(
            r#"
                UPDATE promotions
                SET claimed_count = claimed_count + $2, updated_at = CURRENT_TIMESTAMP
                WHERE id = $1
                  AND status = 'published'
                  AND (claim_starts_at IS NULL OR claim_starts_at <= CURRENT_TIMESTAMP)
                  AND (claim_ends_at IS NULL OR claim_ends_at >= CURRENT_TIMESTAMP)
                  AND (claim_limit IS NULL OR claimed_count + $2 <= claim_limit)
                  AND (budget_cap IS NULL OR budget_spent < budget_cap)
            "#,
        )
        .bind(promotion_id)
        .bind(count)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn revoke_voucher(
        tx: &mut DbTransaction<'_>,
        voucher_id: i64,
        actor_id: i64,
        reason: Option<&str>,
    ) -> Result<Option<i64>, ApiError> {
        query_scalar(
            r#"
                UPDATE vouchers
                SET status = 'revoked', revoked_at = CURRENT_TIMESTAMP, revoked_by = $1,
                    revocation_reason = $2, updated_at = CURRENT_TIMESTAMP
                WHERE id = $3 AND status = 'available'
                RETURNING id
            "#,
        )
        .bind(actor_id)
        .bind(reason)
        .bind(voucher_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn voucher_admin_summary(pool: &DbPool) -> Result<VoucherSummary, ApiError> {
        let status_row = query(
            r#"
                SELECT
                    COUNT(*) AS total,
                    COUNT(*) FILTER (WHERE status = 'available') AS available,
                    COUNT(*) FILTER (WHERE status = 'redeemed') AS redeemed,
                    COUNT(*) FILTER (WHERE status = 'revoked') AS revoked,
                    COUNT(*) FILTER (
                        WHERE status = 'available' AND expires_at < CURRENT_TIMESTAMP
                    ) AS expired,
                    COUNT(*) FILTER (
                        WHERE status = 'available'
                          AND expires_at >= CURRENT_TIMESTAMP
                          AND expires_at < CURRENT_TIMESTAMP + INTERVAL '7 days'
                    ) AS expiring_soon
                FROM vouchers
            "#,
        )
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        let redemption_count = query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM voucher_redemptions WHERE status = 'applied'",
        )
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        let discount_rows = query(
            r#"
                SELECT p.currency AS currency, COALESCE(SUM(r.discount_amount), 0) AS amount
                FROM voucher_redemptions r
                JOIN promotions p ON p.id = r.promotion_id
                WHERE r.status = 'applied'
                GROUP BY p.currency
                ORDER BY p.currency
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        Ok(VoucherSummary {
            total: status_row.try_get("total").unwrap_or_default(),
            available: status_row.try_get("available").unwrap_or_default(),
            redeemed: status_row.try_get("redeemed").unwrap_or_default(),
            revoked: status_row.try_get("revoked").unwrap_or_default(),
            expired: status_row.try_get("expired").unwrap_or_default(),
            expiring_soon: status_row.try_get("expiring_soon").unwrap_or_default(),
            redemption_count,
            discount_given: discount_rows
                .iter()
                .map(|row| VoucherSummaryDiscount {
                    currency: row.try_get("currency").unwrap_or_else(|_| {
                        crate::modules::settings::service::FALLBACK_CURRENCY.to_string()
                    }),
                    amount: decimal_to_f64(get_decimal(row, "amount")),
                })
                .collect(),
        })
    }

    pub async fn targeting_options(
        pool: &DbPool,
    ) -> Result<(Vec<DbRow>, Vec<DbRow>, Vec<DbRow>), ApiError> {
        let channels = query(
            "SELECT id, name, channel_type FROM booking_channels WHERE is_active = true ORDER BY name",
        )
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        let tiers = query(
            "SELECT id, code, name FROM loyalty_tiers WHERE is_active = true ORDER BY sort_order, name",
        )
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        let rate_plans = query(
            "SELECT id, code, name, plan_type FROM rate_plans WHERE is_active = true ORDER BY name",
        )
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;
        Ok((channels, tiers, rate_plans))
    }

    /// Claim funnel: one row per voucher status/source counter for the
    /// campaign's issued vouchers.
    pub async fn campaign_voucher_funnel(
        pool: &DbPool,
        promotion_id: i64,
    ) -> Result<DbRow, ApiError> {
        query(r#"
                SELECT COUNT(*) AS total,
                       COUNT(*) FILTER (WHERE status = 'available') AS available,
                       COUNT(*) FILTER (WHERE status = 'redeemed') AS redeemed,
                       COUNT(*) FILTER (WHERE status = 'revoked') AS revoked,
                       COUNT(*) FILTER (WHERE status = 'available' AND expires_at < CURRENT_TIMESTAMP) AS expired,
                       COUNT(*) FILTER (WHERE source = 'guest_claim') AS guest_claims,
                       COUNT(*) FILTER (WHERE source = 'admin_issue') AS admin_issues
                FROM vouchers
                WHERE promotion_id = $1
            "#)
        .bind(promotion_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    /// Redemption totals over applied rows — reversed rows count separately so
    /// operators see both sides of the ledger.
    pub async fn campaign_redemption_totals(
        pool: &DbPool,
        promotion_id: i64,
    ) -> Result<DbRow, ApiError> {
        query(r#"
                SELECT COUNT(*) FILTER (WHERE status = 'applied') AS applied,
                       COUNT(*) FILTER (WHERE status = 'reversed') AS reversed,
                       COALESCE(SUM(gross_subtotal) FILTER (WHERE status = 'applied'), 0)::text AS gross_subtotal,
                       COALESCE(SUM(discount_amount) FILTER (WHERE status = 'applied'), 0)::text AS discount_amount,
                       COALESCE(SUM(net_total) FILTER (WHERE status = 'applied'), 0)::text AS net_total,
                       COUNT(DISTINCT booking_id) FILTER (WHERE status = 'applied') AS bookings,
                       COUNT(DISTINCT guest_id) FILTER (WHERE status = 'applied') AS guests
                FROM voucher_redemptions
                WHERE promotion_id = $1
            "#)
        .bind(promotion_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    /// Stay-night attribution — one row per night the campaign discounted.
    pub async fn campaign_per_night_totals(
        pool: &DbPool,
        promotion_id: i64,
    ) -> Result<DbRow, ApiError> {
        query(
            r#"
                SELECT COUNT(*) AS nights,
                       COALESCE(SUM(a.gross_amount), 0)::text AS gross_amount,
                       COALESCE(SUM(a.discount_amount), 0)::text AS discount_amount,
                       COALESCE(SUM(a.net_amount), 0)::text AS net_amount
                FROM voucher_redemption_allocations a
                JOIN voucher_redemptions r ON r.id = a.redemption_id
                WHERE r.promotion_id = $1 AND r.status = 'applied'
            "#,
        )
        .bind(promotion_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)
    }

    /// Channel mix of the bookings the campaign's vouchers redeemed against.
    pub async fn campaign_channel_mix(
        pool: &DbPool,
        promotion_id: i64,
    ) -> Result<Vec<DbRow>, ApiError> {
        query(
            r#"
                SELECT b.booking_channel_id AS channel_id,
                       bc.name,
                       bc.channel_type,
                       COUNT(*) AS redemptions,
                       COALESCE(SUM(r.net_total), 0)::text AS net_total
                FROM voucher_redemptions r
                JOIN bookings b ON b.id = r.booking_id
                LEFT JOIN booking_channels bc ON bc.id = b.booking_channel_id
                WHERE r.promotion_id = $1 AND r.status = 'applied'
                GROUP BY b.booking_channel_id, bc.name, bc.channel_type
                ORDER BY redemptions DESC, bc.name
            "#,
        )
        .bind(promotion_id)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn campaign_daily_series(
        pool: &DbPool,
        promotion_id: i64,
    ) -> Result<Vec<DbRow>, ApiError> {
        query(
            r#"
                SELECT r.applied_at::date AS date,
                       COUNT(*) AS redemptions,
                       COALESCE(SUM(r.discount_amount), 0)::text AS discount_total,
                       COALESCE(SUM(r.gross_subtotal), 0)::text AS gross_revenue,
                       COALESCE(SUM(r.net_total), 0)::text AS net_revenue
                FROM voucher_redemptions r
                WHERE r.promotion_id = $1 AND r.status = 'applied'
                GROUP BY r.applied_at::date
                ORDER BY r.applied_at::date ASC
            "#,
        )
        .bind(promotion_id)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_voucher_batch_tx(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        batch_code: &str,
        prefix: &str,
        quantity: i32,
        voucher_kind: &str,
        initial_value: Option<Decimal>,
        max_uses: i32,
        expires_at: Option<DateTime<Utc>>,
        notes: Option<&str>,
        created_by: i64,
    ) -> Result<i64, ApiError> {
        query_scalar(
            r#"
                INSERT INTO voucher_batches (
                    promotion_id, batch_code, prefix, quantity, voucher_kind,
                    initial_value, max_uses, expires_at, notes, created_by
                ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                RETURNING id
            "#,
        )
        .bind(promotion_id)
        .bind(batch_code)
        .bind(prefix)
        .bind(quantity)
        .bind(voucher_kind)
        .bind(opt_decimal_to_db(initial_value))
        .bind(max_uses)
        .bind(expires_at)
        .bind(notes)
        .bind(created_by)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn bulk_insert_batch_vouchers_tx(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        batch_id: i64,
        codes: &[String],
        voucher_kind: &str,
        initial_value: Option<Decimal>,
        currency: &str,
        max_uses: i32,
        expires_at: Option<DateTime<Utc>>,
        issued_by: i64,
    ) -> Result<Vec<(i64, String)>, ApiError> {
        if codes.is_empty() {
            return Ok(Vec::new());
        }
        let mut builder = QueryBuilder::new(
            "INSERT INTO vouchers (promotion_id, guest_id, batch_id, code, status, source, voucher_kind, initial_value, remaining_balance, currency, max_uses, uses_count, expires_at, issued_by, claimed_at) ",
        );
        builder.push_values(codes.iter(), |mut row, code| {
            row.push_bind(promotion_id)
                .push_bind(None::<i64>)
                .push_bind(batch_id)
                .push_bind(code)
                .push_bind("available")
                .push_bind("admin_issue")
                .push_bind(voucher_kind)
                .push_bind(opt_decimal_to_db(initial_value))
                .push_bind(opt_decimal_to_db(initial_value))
                .push_bind(currency)
                .push_bind(max_uses)
                .push_bind(0_i32)
                .push_bind(expires_at)
                .push_bind(issued_by)
                .push("CURRENT_TIMESTAMP");
        });
        builder.push(" RETURNING id, code");
        let rows = builder
            .build()
            .fetch_all(&mut **tx)
            .await
            .map_err(|error| {
                if is_constraint_violation(&error, "23505", "vouchers_code_key") {
                    return ApiError::Conflict("Duplicate voucher code generated".to_string());
                }
                ApiError::from(error)
            })?;
        Ok(rows
            .iter()
            .map(|row| {
                (
                    row.try_get::<i64, _>("id").unwrap_or_default(),
                    row.try_get::<String, _>("code").unwrap_or_default(),
                )
            })
            .collect())
    }

    pub async fn find_voucher_batch(
        pool: &DbPool,
        batch_id: i64,
    ) -> Result<Option<VoucherBatch>, ApiError> {
        let row = query(
            r#"
                SELECT vb.id, vb.promotion_id, p.name AS promotion_name, p.slug AS promotion_slug,
                       vb.batch_code, vb.prefix, vb.quantity, vb.voucher_kind, vb.initial_value,
                       p.currency, vb.max_uses, vb.expires_at, vb.notes, vb.created_by, vb.created_at,
                       COUNT(v.id) AS issued_count,
                       COUNT(v.id) FILTER (WHERE v.status = 'available') AS available_count,
                       COUNT(v.id) FILTER (WHERE v.status = 'redeemed') AS redeemed_count,
                       COUNT(v.id) FILTER (WHERE v.status = 'revoked') AS revoked_count,
                       COUNT(v.id) FILTER (WHERE v.status = 'available' AND v.expires_at < CURRENT_TIMESTAMP) AS expired_count
                FROM voucher_batches vb
                JOIN promotions p ON p.id = vb.promotion_id
                LEFT JOIN vouchers v ON v.batch_id = vb.id
                WHERE vb.id = $1
                GROUP BY vb.id, p.name, p.slug, p.currency
            "#,
        )
        .bind(batch_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;
        Ok(row.as_ref().map(batch_from_row))
    }

    pub async fn list_voucher_batches(
        pool: &DbPool,
        promotion_id: Option<i64>,
        search: Option<&str>,
        page_size: i64,
        offset: i64,
    ) -> Result<(i64, Vec<VoucherBatch>), ApiError> {
        let like_search = search.map(|s| {
            format!(
                "%{}%",
                crate::utils::sanitization::Sanitizer::escape_like_pattern(s)
            )
        });
        let total = query_scalar::<_, i64>(
            r#"
                SELECT COUNT(*)
                FROM voucher_batches vb
                JOIN promotions p ON p.id = vb.promotion_id
                WHERE ($1::bigint IS NULL OR vb.promotion_id = $1)
                  AND ($2::text IS NULL OR LOWER(vb.batch_code) LIKE LOWER($2) ESCAPE '\' OR LOWER(p.name) LIKE LOWER($2) ESCAPE '\')
            "#,
        )
        .bind(promotion_id)
        .bind(like_search.as_deref())
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

        let rows = query(
            r#"
                SELECT vb.id, vb.promotion_id, p.name AS promotion_name, p.slug AS promotion_slug,
                       vb.batch_code, vb.prefix, vb.quantity, vb.voucher_kind, vb.initial_value,
                       p.currency, vb.max_uses, vb.expires_at, vb.notes, vb.created_by, vb.created_at,
                       COUNT(v.id) AS issued_count,
                       COUNT(v.id) FILTER (WHERE v.status = 'available') AS available_count,
                       COUNT(v.id) FILTER (WHERE v.status = 'redeemed') AS redeemed_count,
                       COUNT(v.id) FILTER (WHERE v.status = 'revoked') AS revoked_count,
                       COUNT(v.id) FILTER (WHERE v.status = 'available' AND v.expires_at < CURRENT_TIMESTAMP) AS expired_count
                FROM voucher_batches vb
                JOIN promotions p ON p.id = vb.promotion_id
                LEFT JOIN vouchers v ON v.batch_id = vb.id
                WHERE ($1::bigint IS NULL OR vb.promotion_id = $1)
                  AND ($2::text IS NULL OR LOWER(vb.batch_code) LIKE LOWER($2) ESCAPE '\' OR LOWER(p.name) LIKE LOWER($2) ESCAPE '\')
                GROUP BY vb.id, p.name, p.slug, p.currency
                ORDER BY vb.created_at DESC, vb.id DESC
                LIMIT $3 OFFSET $4
            "#,
        )
        .bind(promotion_id)
        .bind(like_search.as_deref())
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        Ok((total, rows.iter().map(batch_from_row).collect()))
    }

    pub async fn list_voucher_redemptions(
        pool: &DbPool,
        voucher_id: i64,
    ) -> Result<(Vec<DbRow>, Vec<DbRow>), ApiError> {
        let rows = query(
            r#"
                SELECT vr.id, vr.voucher_id, vr.promotion_id, vr.booking_id,
                       b.booking_number, vr.guest_id, g.nick_name AS guest_name,
                       vr.status, vr.gross_subtotal, vr.discount_type, vr.discount_value,
                       vr.discount_amount, vr.net_total, vr.balance_before, vr.balance_after,
                       vr.applied_by,
                       COALESCE(NULLIF(TRIM(u_app.full_name), ''), u_app.username) AS applied_by_name,
                       vr.applied_at, vr.reversed_by,
                       COALESCE(NULLIF(TRIM(u_rev.full_name), ''), u_rev.username) AS reversed_by_name,
                       vr.reversed_at, vr.reversal_reason
                FROM voucher_redemptions vr
                JOIN bookings b ON b.id = vr.booking_id
                LEFT JOIN guests g ON g.id = vr.guest_id
                LEFT JOIN users u_app ON u_app.id = vr.applied_by
                LEFT JOIN users u_rev ON u_rev.id = vr.reversed_by
                WHERE vr.voucher_id = $1
                ORDER BY vr.applied_at DESC, vr.id DESC
            "#,
        )
        .bind(voucher_id)
        .fetch_all(pool)
        .await
        .map_err(ApiError::from)?;

        let redemption_ids: Vec<i64> = rows
            .iter()
            .map(|r| r.try_get::<i64, _>("id").unwrap_or_default())
            .collect();
        let allocations = if redemption_ids.is_empty() {
            Vec::new()
        } else {
            query(
                r#"
                    SELECT id, redemption_id, stay_date, gross_amount, discount_amount, net_amount
                    FROM voucher_redemption_allocations
                    WHERE redemption_id = ANY($1)
                    ORDER BY stay_date ASC, id ASC
                "#,
            )
            .bind(&redemption_ids)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?
        };

        Ok((rows, allocations))
    }

    pub async fn find_booking_for_validate(
        pool: &DbPool,
        booking_id: i64,
    ) -> Result<Option<DbRow>, ApiError> {
        query(
            r#"
                SELECT b.id, b.booking_number, b.guest_id, r.room_type_id,
                       b.rate_plan_id, b.booking_channel_id, b.check_in_date,
                       b.check_out_date, b.room_rate, b.daily_rates,
                       b.subtotal, b.discount_amount, b.total_amount,
                       b.currency, b.status
                FROM bookings b
                JOIN rooms r ON r.id = b.room_id
                WHERE b.id = $1
            "#,
        )
        .bind(booking_id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)
    }

    pub async fn lock_booking_for_redeem_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<Option<DbRow>, ApiError> {
        query(
            r#"
                SELECT b.id, b.booking_number, b.guest_id, r.room_type_id,
                       b.rate_plan_id, b.booking_channel_id, b.check_in_date,
                       b.check_out_date, b.room_rate, b.daily_rates,
                       b.subtotal, b.discount_amount, b.total_amount,
                       b.currency, b.status
                FROM bookings b
                JOIN rooms r ON r.id = b.room_id
                WHERE b.id = $1
                FOR UPDATE OF b
            "#,
        )
        .bind(booking_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn list_applied_booking_promotions<'e, E>(
        executor: E,
        booking_id: i64,
    ) -> Result<Vec<DbRow>, ApiError>
    where
        E: sqlx::PgExecutor<'e>,
    {
        query(
            r#"
                SELECT vr.id AS redemption_id, vr.voucher_id, vr.promotion_id,
                       p.stacking_mode, p.exclusion_group
                FROM voucher_redemptions vr
                JOIN promotions p ON p.id = vr.promotion_id
                WHERE vr.booking_id = $1 AND vr.status = 'applied'
            "#,
        )
        .bind(booking_id)
        .fetch_all(executor)
        .await
        .map_err(ApiError::from)
    }

    pub async fn promotion_excludes_any<'e, E>(
        executor: E,
        promotion_id: i64,
        other_promotion_ids: &[i64],
    ) -> Result<bool, ApiError>
    where
        E: sqlx::PgExecutor<'e>,
    {
        if other_promotion_ids.is_empty() {
            return Ok(false);
        }
        query_scalar(
            r#"
                SELECT EXISTS(
                    SELECT 1 FROM promotion_exclusions
                    WHERE (promotion_id = $1 AND excluded_promotion_id = ANY($2))
                       OR (excluded_promotion_id = $1 AND promotion_id = ANY($2))
                )
            "#,
        )
        .bind(promotion_id)
        .bind(other_promotion_ids)
        .fetch_one(executor)
        .await
        .map_err(ApiError::from)
    }

    pub async fn existing_allocations_by_date_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
    ) -> Result<std::collections::HashMap<NaiveDate, Decimal>, ApiError> {
        let rows = query(
            r#"
                SELECT vra.stay_date, COALESCE(SUM(vra.discount_amount), 0) AS discounted
                FROM voucher_redemption_allocations vra
                JOIN voucher_redemptions vr ON vr.id = vra.redemption_id
                WHERE vra.booking_id = $1 AND vr.status = 'applied'
                GROUP BY vra.stay_date
            "#,
        )
        .bind(booking_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        let mut map = std::collections::HashMap::new();
        for row in rows {
            if let Ok(date) = row.try_get::<NaiveDate, _>("stay_date") {
                map.insert(date, get_decimal(&row, "discounted"));
            }
        }
        Ok(map)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_redemption_and_allocations_tx(
        tx: &mut DbTransaction<'_>,
        voucher_id: i64,
        promotion_id: i64,
        booking_id: i64,
        guest_id: i64,
        gross_subtotal: Decimal,
        discount_type: &str,
        discount_value: Decimal,
        discount_amount: Decimal,
        net_total: Decimal,
        balance_before: Option<Decimal>,
        balance_after: Option<Decimal>,
        applied_by: i64,
        allocations: &[(NaiveDate, Decimal, Decimal, Decimal)],
    ) -> Result<i64, ApiError> {
        let redemption_id: i64 = query_scalar(
            r#"
                INSERT INTO voucher_redemptions (
                    voucher_id, promotion_id, booking_id, guest_id, status,
                    gross_subtotal, discount_type, discount_value, discount_amount,
                    net_total, applied_by, balance_before, balance_after
                ) VALUES ($1, $2, $3, $4, 'applied', $5, $6, $7, $8, $9, $10, $11, $12)
                RETURNING id
            "#,
        )
        .bind(voucher_id)
        .bind(promotion_id)
        .bind(booking_id)
        .bind(guest_id)
        .bind(decimal_to_db(gross_subtotal))
        .bind(discount_type)
        .bind(decimal_to_db(discount_value))
        .bind(decimal_to_db(discount_amount))
        .bind(decimal_to_db(net_total))
        .bind(applied_by)
        .bind(opt_decimal_to_db(balance_before))
        .bind(opt_decimal_to_db(balance_after))
        .fetch_one(&mut **tx)
        .await
        .map_err(|error| {
            if is_constraint_violation(&error, "23505", "uq_voucher_redemptions_active_voucher") {
                return ApiError::Conflict("This voucher has already been redeemed".to_string());
            }
            ApiError::from(error)
        })?;

        if !allocations.is_empty() {
            let mut builder = QueryBuilder::new(
                "INSERT INTO voucher_redemption_allocations (redemption_id, booking_id, stay_date, gross_amount, discount_amount, net_amount) ",
            );
            builder.push_values(allocations.iter(), |mut row, (date, gross, disc, net)| {
                row.push_bind(redemption_id)
                    .push_bind(booking_id)
                    .push_bind(*date)
                    .push_bind(decimal_to_db(*gross))
                    .push_bind(decimal_to_db(*disc))
                    .push_bind(decimal_to_db(*net));
            });
            builder
                .build()
                .execute(&mut **tx)
                .await
                .map_err(ApiError::from)?;
        }
        Ok(redemption_id)
    }

    pub async fn update_voucher_after_redemption_tx(
        tx: &mut DbTransaction<'_>,
        voucher_id: i64,
        new_status: &str,
        new_uses_count: i32,
        new_remaining_balance: Option<Decimal>,
        mark_redeemed_now: bool,
    ) -> Result<(), ApiError> {
        query(
            r#"
                UPDATE vouchers
                SET status = $2,
                    uses_count = $3,
                    remaining_balance = $4,
                    redeemed_at = CASE WHEN $5 THEN COALESCE(redeemed_at, CURRENT_TIMESTAMP) ELSE redeemed_at END,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $1
            "#,
        )
        .bind(voucher_id)
        .bind(new_status)
        .bind(new_uses_count)
        .bind(opt_decimal_to_db(new_remaining_balance))
        .bind(mark_redeemed_now)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn update_booking_after_redemption_tx(
        tx: &mut DbTransaction<'_>,
        booking_id: i64,
        new_discount_amount: Decimal,
        new_total_amount: Decimal,
    ) -> Result<(), ApiError> {
        query(
            r#"
                UPDATE bookings
                SET discount_amount = $2,
                    total_amount = $3,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $1
            "#,
        )
        .bind(booking_id)
        .bind(decimal_to_db(new_discount_amount))
        .bind(decimal_to_db(new_total_amount))
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn record_budget_spend_tx(
        tx: &mut DbTransaction<'_>,
        promotion_id: i64,
        discount_amount: Decimal,
    ) -> Result<bool, ApiError> {
        let row = query(
            r#"
                UPDATE promotions
                SET budget_spent = budget_spent + $2,
                    status = CASE
                        WHEN auto_pause_on_budget
                             AND budget_cap IS NOT NULL
                             AND (budget_spent + $2) >= budget_cap
                        THEN 'paused'
                        ELSE status
                    END,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $1
                RETURNING status
            "#,
        )
        .bind(promotion_id)
        .bind(decimal_to_db(discount_amount))
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        let status: String = row.try_get("status").unwrap_or_default();
        Ok(status == "paused")
    }

    pub async fn update_voucher_expiry_tx(
        tx: &mut DbTransaction<'_>,
        voucher_id: i64,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<Option<i64>, ApiError> {
        query_scalar(
            r#"
                UPDATE vouchers
                SET expires_at = $2, updated_at = CURRENT_TIMESTAMP
                WHERE id = $1 AND status = 'available'
                RETURNING id
            "#,
        )
        .bind(voucher_id)
        .bind(expires_at)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn bulk_revoke_vouchers_tx(
        tx: &mut DbTransaction<'_>,
        actor_id: i64,
        voucher_ids: &[i64],
        reason: Option<&str>,
    ) -> Result<Vec<i64>, ApiError> {
        query_scalar(
            r#"
                UPDATE vouchers
                SET status = 'revoked',
                    revoked_at = CURRENT_TIMESTAMP,
                    revoked_by = $1,
                    revocation_reason = $2,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = ANY($3) AND status = 'available'
                RETURNING id
            "#,
        )
        .bind(actor_id)
        .bind(reason)
        .bind(voucher_ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(ApiError::from)
    }

    pub async fn bulk_extend_vouchers_tx(
        tx: &mut DbTransaction<'_>,
        voucher_ids: &[i64],
        expires_at: Option<DateTime<Utc>>,
        extend_days: Option<i64>,
    ) -> Result<Vec<i64>, ApiError> {
        if let Some(target_dt) = expires_at {
            query_scalar(
                r#"
                    UPDATE vouchers
                    SET expires_at = $2,
                        updated_at = CURRENT_TIMESTAMP
                    WHERE id = ANY($1) AND status = 'available'
                    RETURNING id
                "#,
            )
            .bind(voucher_ids)
            .bind(target_dt)
            .fetch_all(&mut **tx)
            .await
            .map_err(ApiError::from)
        } else {
            let days = extend_days.unwrap_or(0) as i32;
            query_scalar(
                r#"
                    UPDATE vouchers
                    SET expires_at = COALESCE(expires_at, CURRENT_TIMESTAMP) + make_interval(days => $2),
                        updated_at = CURRENT_TIMESTAMP
                    WHERE id = ANY($1) AND status = 'available'
                    RETURNING id
                "#,
            )
            .bind(voucher_ids)
            .bind(days)
            .fetch_all(&mut **tx)
            .await
            .map_err(ApiError::from)
        }
    }
}
