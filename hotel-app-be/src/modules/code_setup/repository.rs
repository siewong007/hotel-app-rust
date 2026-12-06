//! Parameterized PostgreSQL queries for master code setup (`code_groups` & `code_items`).

use super::models::{CodeGroup, CodeGroupSummary, CodeItem};
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use chrono::NaiveDate;
use serde_json::Value;
use sqlx::{Postgres, Transaction};

const GROUP_COLUMNS: &str = "group_code, name, description, parent_group_code, is_public, is_system, \
    allow_custom_items, metadata_schema, version, created_at, updated_at";

const ITEM_COLUMNS: &str = "id, group_code, code, label, labels, short_code, parent_item_id, \
    sort_order, is_system, is_default, is_active, effective_from, effective_to, metadata, \
    created_by, updated_by, created_at, updated_at";

pub struct CodeSetupRepository;

fn map_db_error(err: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(ref db_err) = err {
        match db_err.code().as_deref() {
            Some("23505") => {
                return ApiError::Conflict(
                    "A code with this identifier already exists in this group".to_string(),
                );
            }
            Some("23503") => {
                return ApiError::BadRequest(
                    "Referenced parent group or item does not exist".to_string(),
                );
            }
            Some("23514") => {
                return ApiError::BadRequest(format!(
                    "Input violates constraint: {}",
                    db_err.message()
                ));
            }
            _ => {}
        }
    }
    ApiError::Database(err.to_string())
}

impl CodeSetupRepository {
    pub async fn list_groups(pool: &DbPool) -> Result<Vec<CodeGroupSummary>, ApiError> {
        sqlx::query_as::<_, CodeGroupSummary>(
            r#"
            SELECT
                cg.group_code,
                cg.name,
                cg.description,
                cg.parent_group_code,
                cg.is_public,
                cg.is_system,
                cg.allow_custom_items,
                cg.metadata_schema,
                cg.version,
                cg.created_at,
                cg.updated_at,
                COUNT(ci.id) FILTER (WHERE ci.is_active) AS active_count,
                COUNT(ci.id) AS total_count
            FROM public.code_groups cg
            LEFT JOIN public.code_items ci ON ci.group_code = cg.group_code
            GROUP BY cg.group_code
            ORDER BY cg.is_system DESC, cg.group_code ASC
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(map_db_error)
    }

    pub async fn list_public_items_raw(
        pool: &DbPool,
        as_of: NaiveDate,
    ) -> Result<Vec<CodeItem>, ApiError> {
        let sql = format!(
            "SELECT {} FROM public.code_items ci \
             JOIN public.code_groups cg ON cg.group_code = ci.group_code \
             WHERE cg.is_public = true \
               AND ci.is_active = true \
               AND (ci.effective_from IS NULL OR ci.effective_from <= $1) \
               AND (ci.effective_to IS NULL OR ci.effective_to >= $1) \
             ORDER BY ci.group_code ASC, ci.sort_order ASC, ci.code ASC",
            ITEM_COLUMNS
                .split(", ")
                .map(|c| format!("ci.{c}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        sqlx::query_as::<_, CodeItem>(sqlx::AssertSqlSafe(sql))
            .bind(as_of)
            .fetch_all(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn find_group(
        pool: &DbPool,
        group_code: &str,
    ) -> Result<Option<CodeGroup>, ApiError> {
        let sql = format!("SELECT {GROUP_COLUMNS} FROM public.code_groups WHERE group_code = $1");
        sqlx::query_as::<_, CodeGroup>(sqlx::AssertSqlSafe(sql))
            .bind(group_code)
            .fetch_optional(pool)
            .await
            .map_err(map_db_error)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_group_tx(
        tx: &mut Transaction<'_, Postgres>,
        group_code: &str,
        name: &str,
        description: Option<&str>,
        parent_group_code: Option<&str>,
        is_public: bool,
        allow_custom_items: bool,
        metadata_schema: &Value,
    ) -> Result<CodeGroup, ApiError> {
        let sql = format!(
            "INSERT INTO public.code_groups ( \
                group_code, name, description, parent_group_code, is_public, is_system, \
                allow_custom_items, metadata_schema \
             ) VALUES ($1, $2, $3, $4, $5, false, $6, $7) \
             RETURNING {GROUP_COLUMNS}"
        );
        sqlx::query_as::<_, CodeGroup>(sqlx::AssertSqlSafe(sql))
            .bind(group_code)
            .bind(name)
            .bind(description)
            .bind(parent_group_code)
            .bind(is_public)
            .bind(allow_custom_items)
            .bind(metadata_schema)
            .fetch_one(&mut **tx)
            .await
            .map_err(map_db_error)
    }

    pub async fn update_group_tx(
        tx: &mut Transaction<'_, Postgres>,
        group_code: &str,
        name: &str,
        description: Option<&str>,
        is_public: bool,
        allow_custom_items: bool,
        metadata_schema: &Value,
    ) -> Result<CodeGroup, ApiError> {
        let sql = format!(
            "UPDATE public.code_groups \
             SET name = $2, description = $3, is_public = $4, allow_custom_items = $5, \
                 metadata_schema = $6, version = version + 1, updated_at = CURRENT_TIMESTAMP \
             WHERE group_code = $1 \
             RETURNING {GROUP_COLUMNS}"
        );
        sqlx::query_as::<_, CodeGroup>(sqlx::AssertSqlSafe(sql))
            .bind(group_code)
            .bind(name)
            .bind(description)
            .bind(is_public)
            .bind(allow_custom_items)
            .bind(metadata_schema)
            .fetch_one(&mut **tx)
            .await
            .map_err(map_db_error)
    }

    pub async fn list_items(
        pool: &DbPool,
        group_code: &str,
        include_inactive: bool,
        as_of: Option<NaiveDate>,
    ) -> Result<Vec<CodeItem>, ApiError> {
        let sql = format!(
            "SELECT {ITEM_COLUMNS} FROM public.code_items \
             WHERE group_code = $1 \
               AND ($2::boolean OR is_active = true) \
               AND ($3::date IS NULL OR ( \
                   (effective_from IS NULL OR effective_from <= $3::date) \
                   AND (effective_to IS NULL OR effective_to >= $3::date) \
               )) \
             ORDER BY sort_order ASC, code ASC, id ASC"
        );
        sqlx::query_as::<_, CodeItem>(sqlx::AssertSqlSafe(sql))
            .bind(group_code)
            .bind(include_inactive)
            .bind(as_of)
            .fetch_all(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn list_active_unwindowed_for_cache(
        pool: &DbPool,
        group_code: &str,
    ) -> Result<Vec<CodeItem>, ApiError> {
        let sql = format!(
            "SELECT {ITEM_COLUMNS} FROM public.code_items \
             WHERE group_code = $1 AND is_active = true \
             ORDER BY sort_order ASC, code ASC, id ASC"
        );
        sqlx::query_as::<_, CodeItem>(sqlx::AssertSqlSafe(sql))
            .bind(group_code)
            .fetch_all(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn find_item_by_id(
        pool: &DbPool,
        group_code: &str,
        id: i64,
    ) -> Result<Option<CodeItem>, ApiError> {
        let sql = format!(
            "SELECT {ITEM_COLUMNS} FROM public.code_items WHERE group_code = $1 AND id = $2"
        );
        sqlx::query_as::<_, CodeItem>(sqlx::AssertSqlSafe(sql))
            .bind(group_code)
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn parent_item_belongs_to_group(
        tx: &mut Transaction<'_, Postgres>,
        parent_item_id: i64,
        expected_group_code: &str,
    ) -> Result<bool, ApiError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.code_items WHERE id = $1 AND group_code = $2)",
        )
        .bind(parent_item_id)
        .bind(expected_group_code)
        .fetch_one(&mut **tx)
        .await
        .map_err(map_db_error)
    }

    pub async fn next_sort_order_tx(
        tx: &mut Transaction<'_, Postgres>,
        group_code: &str,
    ) -> Result<i32, ApiError> {
        let max_order: Option<i32> = sqlx::query_scalar(
            "SELECT MAX(sort_order) FROM public.code_items WHERE group_code = $1",
        )
        .bind(group_code)
        .fetch_one(&mut **tx)
        .await
        .map_err(map_db_error)?;
        Ok(max_order.unwrap_or(0) + 10)
    }

    pub async fn clear_default_tx(
        tx: &mut Transaction<'_, Postgres>,
        group_code: &str,
        exclude_id: Option<i64>,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "UPDATE public.code_items \
             SET is_default = false, updated_at = CURRENT_TIMESTAMP \
             WHERE group_code = $1 AND is_default = true AND ($2::bigint IS NULL OR id <> $2)",
        )
        .bind(group_code)
        .bind(exclude_id)
        .execute(&mut **tx)
        .await
        .map_err(map_db_error)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_item_tx(
        tx: &mut Transaction<'_, Postgres>,
        group_code: &str,
        code: &str,
        label: &str,
        labels: &Value,
        short_code: Option<&str>,
        parent_item_id: Option<i64>,
        sort_order: i32,
        is_default: bool,
        is_active: bool,
        effective_from: Option<NaiveDate>,
        effective_to: Option<NaiveDate>,
        metadata: &Value,
        user_id: i64,
    ) -> Result<CodeItem, ApiError> {
        if is_default && is_active {
            Self::clear_default_tx(tx, group_code, None).await?;
        }
        let effective_default = is_default && is_active;
        let sql = format!(
            "INSERT INTO public.code_items ( \
                group_code, code, label, labels, short_code, parent_item_id, sort_order, \
                is_system, is_default, is_active, effective_from, effective_to, metadata, \
                created_by, updated_by \
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, false, $8, $9, $10, $11, $12, $13, $13) \
             RETURNING {ITEM_COLUMNS}"
        );
        sqlx::query_as::<_, CodeItem>(sqlx::AssertSqlSafe(sql))
            .bind(group_code)
            .bind(code)
            .bind(label)
            .bind(labels)
            .bind(short_code)
            .bind(parent_item_id)
            .bind(sort_order)
            .bind(effective_default)
            .bind(is_active)
            .bind(effective_from)
            .bind(effective_to)
            .bind(metadata)
            .bind(user_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(map_db_error)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_item_tx(
        tx: &mut Transaction<'_, Postgres>,
        id: i64,
        group_code: &str,
        code: &str,
        label: &str,
        labels: &Value,
        short_code: Option<&str>,
        parent_item_id: Option<i64>,
        sort_order: i32,
        is_default: bool,
        is_active: bool,
        effective_from: Option<NaiveDate>,
        effective_to: Option<NaiveDate>,
        metadata: &Value,
        user_id: i64,
    ) -> Result<CodeItem, ApiError> {
        let effective_default = is_default && is_active;
        if effective_default {
            Self::clear_default_tx(tx, group_code, Some(id)).await?;
        }
        let sql = format!(
            "UPDATE public.code_items \
             SET code = $3, label = $4, labels = $5, short_code = $6, parent_item_id = $7, \
                 sort_order = $8, is_default = $9, is_active = $10, effective_from = $11, \
                 effective_to = $12, metadata = $13, updated_by = $14, \
                 updated_at = CURRENT_TIMESTAMP \
             WHERE id = $1 AND group_code = $2 \
             RETURNING {ITEM_COLUMNS}"
        );
        sqlx::query_as::<_, CodeItem>(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .bind(group_code)
            .bind(code)
            .bind(label)
            .bind(labels)
            .bind(short_code)
            .bind(parent_item_id)
            .bind(sort_order)
            .bind(effective_default)
            .bind(is_active)
            .bind(effective_from)
            .bind(effective_to)
            .bind(metadata)
            .bind(user_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(map_db_error)
    }

    pub async fn reorder_items_tx(
        tx: &mut Transaction<'_, Postgres>,
        group_code: &str,
        item_ids: &[i64],
        user_id: i64,
    ) -> Result<Vec<CodeItem>, ApiError> {
        let owned_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM public.code_items WHERE group_code = $1 AND id = ANY($2)",
        )
        .bind(group_code)
        .bind(item_ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(map_db_error)?;
        if owned_ids.len() != item_ids.len() {
            return Err(ApiError::BadRequest(
                "item_ids must contain unique IDs belonging strictly to this group".to_string(),
            ));
        }

        for (idx, item_id) in item_ids.iter().enumerate() {
            let order = i32::try_from((idx + 1) * 10).unwrap_or(i32::MAX);
            sqlx::query(
                "UPDATE public.code_items \
                 SET sort_order = $3, updated_by = $4, updated_at = CURRENT_TIMESTAMP \
                 WHERE id = $1 AND group_code = $2",
            )
            .bind(*item_id)
            .bind(group_code)
            .bind(order)
            .bind(user_id)
            .execute(&mut **tx)
            .await
            .map_err(map_db_error)?;
        }

        let sql = format!(
            "SELECT {ITEM_COLUMNS} FROM public.code_items \
             WHERE group_code = $1 ORDER BY sort_order ASC, code ASC, id ASC"
        );
        sqlx::query_as::<_, CodeItem>(sqlx::AssertSqlSafe(sql))
            .bind(group_code)
            .fetch_all(&mut **tx)
            .await
            .map_err(map_db_error)
    }

    pub async fn count_domain_references(
        pool: &DbPool,
        group_code: &str,
        code: &str,
        item_id: i64,
    ) -> Result<i64, ApiError> {
        let child_refs: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM public.code_items WHERE parent_item_id = $1")
                .bind(item_id)
                .fetch_one(pool)
                .await
                .map_err(map_db_error)?;
        if child_refs > 0 {
            return Ok(child_refs);
        }

        let query = match group_code {
            "RATE_CODE" => Some("SELECT COUNT(*) FROM public.rate_plans WHERE code = $1"),
            "MARKET_CODE" => Some("SELECT COUNT(*) FROM public.bookings WHERE market_code = $1"),
            "PAYMENT_METHOD" => Some(
                "SELECT ( \
                    (SELECT COUNT(*) FROM public.bookings WHERE payment_method = $1) + \
                    (SELECT COUNT(*) FROM public.payments WHERE payment_method = $1) + \
                    (SELECT COUNT(*) FROM public.customer_ledgers WHERE payment_method = $1) + \
                    (SELECT COUNT(*) FROM public.booking_channels WHERE $1 = ANY(settlement_payment_methods)) \
                )",
            ),
            "GUEST_TITLE" => Some("SELECT COUNT(*) FROM public.guests WHERE title = $1"),
            "SUPPORT_CATEGORY" => {
                Some("SELECT COUNT(*) FROM public.support_conversations WHERE category = $1")
            }
            "DEPARTMENT_CODE" => {
                Some("SELECT COUNT(*) FROM public.customer_ledgers WHERE department_code = $1")
            }
            "TRANSACTION_CODE" => {
                Some("SELECT COUNT(*) FROM public.customer_ledgers WHERE transaction_code = $1")
            }
            "EXPENSE_TYPE" => {
                Some("SELECT COUNT(*) FROM public.customer_ledgers WHERE expense_type = $1")
            }
            "CANCELLATION_REASON" => {
                Some("SELECT COUNT(*) FROM public.bookings WHERE cancellation_reason = $1")
            }
            "COMPLIMENTARY_REASON" => {
                Some("SELECT COUNT(*) FROM public.bookings WHERE complimentary_reason = $1")
            }
            "VOID_REASON" => Some(
                "SELECT ( \
                    (SELECT COUNT(*) FROM public.customer_ledgers WHERE void_reason = $1) + \
                    (SELECT COUNT(*) FROM public.payments WHERE void_reason = $1) \
                )",
            ),
            "HOUSEKEEPING_TASK_TYPE" => {
                Some("SELECT COUNT(*) FROM public.housekeeping_tasks WHERE task_type = $1")
            }
            "MAINTENANCE_CATEGORY" => {
                Some("SELECT COUNT(*) FROM public.maintenance_tickets WHERE category = $1")
            }
            "SERVICE_CATEGORY" => Some("SELECT COUNT(*) FROM public.services WHERE category = $1"),
            "AMENITY_CATEGORY" => Some("SELECT COUNT(*) FROM public.amenities WHERE category = $1"),
            "ROOM_VIEW_TYPE" => Some("SELECT COUNT(*) FROM public.rooms WHERE view_type = $1"),
            "BED_TYPE" => Some("SELECT COUNT(*) FROM public.room_types WHERE bed_type = $1"),
            "VIP_LEVEL" => Some("SELECT COUNT(*) FROM public.guests WHERE vip_status = $1"),
            "NATIONALITY" => {
                Some("SELECT COUNT(*) FROM public.guests WHERE nationality = $1 OR country = $1")
            }
            _ => None,
        };

        let Some(sql) = query else {
            return Ok(0);
        };
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
            .bind(code)
            .fetch_one(pool)
            .await
            .map_err(map_db_error)
    }

    pub async fn delete_item_tx(
        tx: &mut Transaction<'_, Postgres>,
        group_code: &str,
        id: i64,
    ) -> Result<(), ApiError> {
        sqlx::query("DELETE FROM public.code_items WHERE id = $1 AND group_code = $2")
            .bind(id)
            .bind(group_code)
            .execute(&mut **tx)
            .await
            .map_err(map_db_error)?;
        Ok(())
    }

    /// Upsert legacy comma/array-style `system_settings` codes into `code_items`
    /// inside an existing settings transaction so both stores stay converged.
    pub async fn sync_legacy_codes_tx(
        tx: &mut Transaction<'_, Postgres>,
        group_code: &str,
        codes: &[String],
        user_id: i64,
    ) -> Result<(), ApiError> {
        for (idx, code) in codes.iter().enumerate() {
            let sort_order = i32::try_from((idx + 1) * 10).unwrap_or(i32::MAX);
            let default_label = if group_code == "SUPPORT_CATEGORY" {
                let mut out = String::new();
                for word in code.split('_').filter(|w| !w.is_empty()) {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    let mut chars = word.chars();
                    if let Some(first) = chars.next() {
                        out.extend(first.to_uppercase());
                        out.push_str(chars.as_str());
                    }
                }
                if out.is_empty() { code.clone() } else { out }
            } else {
                code.clone()
            };
            let labels = serde_json::json!({ "en": default_label });
            sqlx::query(
                "INSERT INTO public.code_items ( \
                    group_code, code, label, labels, sort_order, is_system, is_default, \
                    is_active, metadata, created_by, updated_by \
                 ) VALUES ($1, $2, $3, $4, $5, false, false, true, '{}'::jsonb, $6, $6) \
                 ON CONFLICT (group_code, code) DO UPDATE SET \
                    sort_order = EXCLUDED.sort_order, \
                    is_active = true, \
                    updated_by = EXCLUDED.updated_by, \
                    updated_at = CURRENT_TIMESTAMP",
            )
            .bind(group_code)
            .bind(code)
            .bind(&default_label)
            .bind(&labels)
            .bind(sort_order)
            .bind(user_id)
            .execute(&mut **tx)
            .await
            .map_err(map_db_error)?;
        }

        sqlx::query(
            "UPDATE public.code_items \
             SET is_active = false, is_default = false, updated_by = $3, \
                 updated_at = CURRENT_TIMESTAMP \
             WHERE group_code = $1 \
               AND is_system = false \
               AND NOT (code = ANY($2))",
        )
        .bind(group_code)
        .bind(codes)
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(map_db_error)?;

        Ok(())
    }
}
