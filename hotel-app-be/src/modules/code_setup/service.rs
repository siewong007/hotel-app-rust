//! Service layer for master code setup (`code_groups` & `code_items`).

use super::models::{
    CodeGroup, CodeGroupSummary, CodeItem, CreateCodeGroupInput, CreateCodeItemInput,
    PublicCodeItemDto, PublicCodesMap, ReorderCodeItemsInput, UpdateCodeGroupInput,
    UpdateCodeItemInput,
};
use super::repository::CodeSetupRepository;
use super::validation;
use crate::core::code_setup_cache;
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::core::middleware::check_permission;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;
use chrono::NaiveDate;
use std::collections::HashSet;

const RESTRICTED_FINANCIAL_GROUPS: &[&str] =
    &["PAYMENT_METHOD", "DEPARTMENT_CODE", "TRANSACTION_CODE"];

async fn ensure_item_write_allowed(
    pool: &DbPool,
    user_id: i64,
    group: &CodeGroup,
) -> Result<(), ApiError> {
    if (group.is_system && !group.allow_custom_items)
        || RESTRICTED_FINANCIAL_GROUPS.contains(&group.group_code.as_str())
    {
        check_permission(pool, user_id, "settings:manage").await
    } else {
        check_permission(pool, user_id, "settings:update").await
    }
}

pub async fn get_public_codes(
    pool: &DbPool,
    locale: Option<&str>,
) -> Result<PublicCodesMap, ApiError> {
    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    let items = CodeSetupRepository::list_public_items_raw(pool, today).await?;
    let mut grouped = PublicCodesMap::new();
    for item in items {
        let resolved_label = validation::resolve_localized_label(&item.labels, &item.label, locale);
        let dto = PublicCodeItemDto {
            id: item.id,
            code: item.code,
            label: item.label,
            resolved_label,
            short_code: item.short_code,
            parent_item_id: item.parent_item_id,
            sort_order: item.sort_order,
            is_default: item.is_default,
            metadata: item.metadata,
        };
        grouped.entry(item.group_code).or_default().push(dto);
    }
    Ok(grouped)
}

pub async fn list_groups(pool: &DbPool) -> Result<Vec<CodeGroupSummary>, ApiError> {
    CodeSetupRepository::list_groups(pool).await
}

pub async fn create_group(
    pool: &DbPool,
    input: CreateCodeGroupInput,
    user_id: i64,
) -> Result<CodeGroup, ApiError> {
    let group_code = validation::validate_group_code(&input.group_code)?;
    let name = validation::validate_required_label(&input.name, "name", 120)?;
    let description =
        validation::validate_optional_text(input.description.as_deref(), "description", 1000)?;
    let parent_group_code = match input.parent_group_code.as_deref() {
        Some(raw) if !raw.trim().is_empty() => Some(validation::validate_group_code(raw)?),
        _ => None,
    };
    let is_public = input.is_public.unwrap_or(false);
    let allow_custom_items = input.allow_custom_items.unwrap_or(true);
    let metadata_schema =
        validation::validate_json_object(input.metadata_schema.as_ref(), "metadata_schema")?;

    if let Some(ref parent) = parent_group_code
        && CodeSetupRepository::find_group(pool, parent)
            .await?
            .is_none()
    {
        return Err(ApiError::BadRequest(format!(
            "Parent group '{parent}' does not exist"
        )));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let created = CodeSetupRepository::create_group_tx(
        &mut tx,
        &group_code,
        &name,
        description.as_deref(),
        parent_group_code.as_deref(),
        is_public,
        allow_custom_items,
        &metadata_schema,
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "create",
            resource_type: "code_group",
            resource_id: None,
            details: Some(serde_json::json!({
                "group_code": created.group_code,
                "name": created.name,
                "is_public": created.is_public,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;
    code_setup_cache::invalidate_group(pool, &created.group_code).await;
    Ok(created)
}

pub async fn update_group(
    pool: &DbPool,
    group_code_raw: &str,
    input: UpdateCodeGroupInput,
    user_id: i64,
) -> Result<CodeGroup, ApiError> {
    let group_code = validation::validate_group_code(group_code_raw)?;
    let existing = CodeSetupRepository::find_group(pool, &group_code)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Code group '{group_code}' not found")))?;

    let name = match input.name {
        Some(raw) => validation::validate_required_label(&raw, "name", 120)?,
        None => existing.name.clone(),
    };
    let description = match input.description {
        Some(opt) => validation::validate_optional_text(opt.as_deref(), "description", 1000)?,
        None => existing.description.clone(),
    };
    let is_public = input.is_public.unwrap_or(existing.is_public);
    let allow_custom_items = input
        .allow_custom_items
        .unwrap_or(existing.allow_custom_items);
    let metadata_schema = match input.metadata_schema {
        Some(val) => validation::validate_json_object(Some(&val), "metadata_schema")?,
        None => existing.metadata_schema.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let updated = CodeSetupRepository::update_group_tx(
        &mut tx,
        &group_code,
        &name,
        description.as_deref(),
        is_public,
        allow_custom_items,
        &metadata_schema,
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "update",
            resource_type: "code_group",
            resource_id: None,
            details: Some(serde_json::json!({
                "group_code": updated.group_code,
                "version": updated.version,
                "is_public": updated.is_public,
                "allow_custom_items": updated.allow_custom_items,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;
    code_setup_cache::invalidate_group(pool, &group_code).await;
    Ok(updated)
}

pub async fn list_items(
    pool: &DbPool,
    group_code_raw: &str,
    include_inactive: bool,
    as_of: Option<NaiveDate>,
) -> Result<Vec<CodeItem>, ApiError> {
    let group_code = validation::validate_group_code(group_code_raw)?;
    if CodeSetupRepository::find_group(pool, &group_code)
        .await?
        .is_none()
    {
        return Err(ApiError::NotFound(format!(
            "Code group '{group_code}' not found"
        )));
    }
    CodeSetupRepository::list_items(pool, &group_code, include_inactive, as_of).await
}

pub async fn create_item(
    pool: &DbPool,
    group_code_raw: &str,
    input: CreateCodeItemInput,
    user_id: i64,
) -> Result<CodeItem, ApiError> {
    let group_code = validation::validate_group_code(group_code_raw)?;
    let group = CodeSetupRepository::find_group(pool, &group_code)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Code group '{group_code}' not found")))?;
    ensure_item_write_allowed(pool, user_id, &group).await?;

    let code = validation::validate_code(&input.code)?;
    let label = validation::validate_required_label(&input.label, "label", 160)?;
    let labels = validation::validate_labels(input.labels.as_ref(), &label)?;
    let short_code =
        validation::validate_optional_text(input.short_code.as_deref(), "short_code", 16)?;
    let metadata = validation::validate_json_object(input.metadata.as_ref(), "metadata")?;
    validation::validate_effective_window(input.effective_from, input.effective_to)?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if let Some(parent_item_id) = input.parent_item_id {
        let Some(ref expected_parent_group) = group.parent_group_code else {
            return Err(ApiError::BadRequest(format!(
                "Group '{group_code}' does not define a parent_group_code"
            )));
        };
        if !CodeSetupRepository::parent_item_belongs_to_group(
            &mut tx,
            parent_item_id,
            expected_parent_group,
        )
        .await?
        {
            return Err(ApiError::BadRequest(format!(
                "parent_item_id {parent_item_id} does not belong to parent group '{expected_parent_group}'"
            )));
        }
    }

    let sort_order = match input.sort_order {
        Some(order) => order,
        None => CodeSetupRepository::next_sort_order_tx(&mut tx, &group_code).await?,
    };
    let is_active = input.is_active.unwrap_or(true);
    let is_default = input.is_default.unwrap_or(false);

    let created = CodeSetupRepository::create_item_tx(
        &mut tx,
        &group_code,
        &code,
        &label,
        &labels,
        short_code.as_deref(),
        input.parent_item_id,
        sort_order,
        is_default,
        is_active,
        input.effective_from,
        input.effective_to,
        &metadata,
        user_id,
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "create",
            resource_type: "code_item",
            resource_id: Some(created.id),
            details: Some(serde_json::json!({
                "group_code": created.group_code,
                "code": created.code,
                "label": created.label,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;
    code_setup_cache::invalidate_group(pool, &group_code).await;
    Ok(created)
}

pub async fn update_item(
    pool: &DbPool,
    group_code_raw: &str,
    id: i64,
    input: UpdateCodeItemInput,
    user_id: i64,
) -> Result<CodeItem, ApiError> {
    let group_code = validation::validate_group_code(group_code_raw)?;
    let group = CodeSetupRepository::find_group(pool, &group_code)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Code group '{group_code}' not found")))?;
    ensure_item_write_allowed(pool, user_id, &group).await?;

    let existing = CodeSetupRepository::find_item_by_id(pool, &group_code, id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Code item {id} not found in '{group_code}'")))?;

    let code = match input.code {
        Some(raw) => {
            let next_code = validation::validate_code(&raw)?;
            if next_code != existing.code {
                if existing.is_system {
                    return Err(ApiError::Conflict(
                        "System code identifier cannot be renamed".to_string(),
                    ));
                }
                let refs = CodeSetupRepository::count_domain_references(
                    pool,
                    &group_code,
                    &existing.code,
                    existing.id,
                )
                .await?;
                if refs > 0 {
                    return Err(ApiError::Conflict(
                        "Referenced code identifier cannot be renamed; update label or soft-retire instead"
                            .to_string(),
                    ));
                }
            }
            next_code
        }
        None => existing.code.clone(),
    };

    let label = match input.label {
        Some(raw) => validation::validate_required_label(&raw, "label", 160)?,
        None => existing.label.clone(),
    };
    let labels = match input.labels {
        Some(val) => validation::validate_labels(Some(&val), &label)?,
        None => existing.labels.clone(),
    };
    let short_code = match input.short_code {
        Some(opt) => validation::validate_optional_text(opt.as_deref(), "short_code", 16)?,
        None => existing.short_code.clone(),
    };
    let parent_item_id = match input.parent_item_id {
        Some(opt) => opt,
        None => existing.parent_item_id,
    };
    let sort_order = input.sort_order.unwrap_or(existing.sort_order);
    let is_active = input.is_active.unwrap_or(existing.is_active);
    let is_default = input.is_default.unwrap_or(existing.is_default);
    let effective_from = match input.effective_from {
        Some(opt) => opt,
        None => existing.effective_from,
    };
    let effective_to = match input.effective_to {
        Some(opt) => opt,
        None => existing.effective_to,
    };
    validation::validate_effective_window(effective_from, effective_to)?;
    let metadata = match input.metadata {
        Some(val) => validation::validate_json_object(Some(&val), "metadata")?,
        None => existing.metadata.clone(),
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if let Some(pid) = parent_item_id {
        if pid == existing.id {
            return Err(ApiError::BadRequest(
                "Code item cannot be its own parent".to_string(),
            ));
        }
        let Some(ref expected_parent_group) = group.parent_group_code else {
            return Err(ApiError::BadRequest(format!(
                "Group '{group_code}' does not define a parent_group_code"
            )));
        };
        if !CodeSetupRepository::parent_item_belongs_to_group(&mut tx, pid, expected_parent_group)
            .await?
        {
            return Err(ApiError::BadRequest(format!(
                "parent_item_id {pid} does not belong to parent group '{expected_parent_group}'"
            )));
        }
    }

    let updated = CodeSetupRepository::update_item_tx(
        &mut tx,
        id,
        &group_code,
        &code,
        &label,
        &labels,
        short_code.as_deref(),
        parent_item_id,
        sort_order,
        is_default,
        is_active,
        effective_from,
        effective_to,
        &metadata,
        user_id,
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "update",
            resource_type: "code_item",
            resource_id: Some(updated.id),
            details: Some(serde_json::json!({
                "group_code": updated.group_code,
                "code": updated.code,
                "is_active": updated.is_active,
                "is_default": updated.is_default,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;
    code_setup_cache::invalidate_group(pool, &group_code).await;
    Ok(updated)
}

pub async fn reorder_items(
    pool: &DbPool,
    group_code_raw: &str,
    input: ReorderCodeItemsInput,
    user_id: i64,
) -> Result<Vec<CodeItem>, ApiError> {
    let group_code = validation::validate_group_code(group_code_raw)?;
    let group = CodeSetupRepository::find_group(pool, &group_code)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Code group '{group_code}' not found")))?;
    ensure_item_write_allowed(pool, user_id, &group).await?;

    if input.item_ids.is_empty() {
        return Err(ApiError::BadRequest(
            "item_ids must contain at least one ID".to_string(),
        ));
    }
    let unique: HashSet<i64> = input.item_ids.iter().copied().collect();
    if unique.len() != input.item_ids.len() {
        return Err(ApiError::BadRequest(
            "item_ids must not contain duplicates".to_string(),
        ));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let items =
        CodeSetupRepository::reorder_items_tx(&mut tx, &group_code, &input.item_ids, user_id)
            .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "update",
            resource_type: "code_group",
            resource_id: None,
            details: Some(serde_json::json!({
                "group_code": group_code,
                "reordered_count": items.len(),
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;
    code_setup_cache::invalidate_group(pool, &group_code).await;
    Ok(items)
}

pub async fn delete_item(
    pool: &DbPool,
    group_code_raw: &str,
    id: i64,
    user_id: i64,
) -> Result<(), ApiError> {
    let group_code = validation::validate_group_code(group_code_raw)?;
    let existing = CodeSetupRepository::find_item_by_id(pool, &group_code, id)
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Code item {id} not found in '{group_code}'")))?;

    if existing.is_system {
        return Err(ApiError::Conflict(
            "System code items cannot be deleted; deactivate via is_active = false instead"
                .to_string(),
        ));
    }
    let refs = CodeSetupRepository::count_domain_references(
        pool,
        &group_code,
        &existing.code,
        existing.id,
    )
    .await?;
    if refs > 0 {
        return Err(ApiError::Conflict(format!(
            "Code item '{}' is referenced by {refs} existing record(s); soft-retire via is_active = false instead",
            existing.code
        )));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    CodeSetupRepository::delete_item_tx(&mut tx, &group_code, id).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(user_id),
            action: "delete",
            resource_type: "code_item",
            resource_id: Some(id),
            details: Some(serde_json::json!({
                "group_code": existing.group_code,
                "code": existing.code,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;
    code_setup_cache::invalidate_group(pool, &group_code).await;
    Ok(())
}
