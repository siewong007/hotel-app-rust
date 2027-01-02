//! Business rules for promotion publishing, claims, and voucher management.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

use super::models::{
    BulkExtendVouchersInput, BulkRevokeVouchersInput, BulkVoucherActionResponse,
    CampaignChannelMixRow, CampaignDailySeriesRow, CampaignPerNightTotals, CampaignPerformance,
    CampaignRedemptionTotals, CampaignVoucherFunnel, ClaimPromotionInput, ClonePromotionInput,
    CreateVoucherBatchInput, CreateVoucherBatchResponse, GuestPromotion,
    GuestPromotionListResponse, Promotion, PromotionActionInput, PromotionInput,
    PromotionListQuery, PromotionListResponse, PromotionSimulateInput, PromotionSimulateResponse,
    PromotionSimulationItem, PublicPromotion, PublicPromotionListResponse,
    RedeemBookingVoucherInput, RedeemBookingVoucherResponse, SimulationNightBreakdown,
    TargetingChannelOption, TargetingOptionsResponse, TargetingRatePlanOption, TargetingTierOption,
    Voucher, VoucherBatchCodeEntry, VoucherBatchListResponse, VoucherIssueInput,
    VoucherListResponse, VoucherRedemptionAllocationItem, VoucherRedemptionDetail,
    VoucherRedemptionsResponse, VoucherRevealInput, VoucherRevokeInput, VoucherSummary,
    VoucherUpdateExpiryInput, VoucherValidateInput, VoucherValidateResponse,
};
use super::pricing::{DiscountKind, PromotionDiscount, calculate_promotion_pricing};
use super::repository::PromotionRepository;
use super::validation;
use crate::core::db::{DbPool, DbTransaction, hotel_today};
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::models::row_mappers::{get_decimal, get_opt_decimal};
use crate::modules::loyalty::models::RedeemRewardInput;
use crate::modules::loyalty::repository::LoyaltyRepository;
use crate::modules::loyalty::service as loyalty_service;
use crate::services::audit::AuditLog;
use crate::utils::pagination::normalize_pagination;
use crate::utils::sanitization::csv_cell;

/// System-managed campaign used when a guest portal account is activated.
pub const WELCOME_DELUXE_PROMOTION_SLUG: &str = "welcome-deluxe-10";
pub const JULY_DELUXE_LOYALTY_PROMOTION_SLUG: &str = "july-deluxe-20-loyalty";
const JULY_DELUXE_LOYALTY_REWARD_NAME: &str = "July Deluxe Room 20% Voucher";

fn request_id_is_valid(value: Option<&str>) -> Result<(), ApiError> {
    if value.is_some_and(|value| value.trim().is_empty() || value.chars().count() > 128) {
        return Err(ApiError::BadRequest(
            "Invalid client request identifier".to_string(),
        ));
    }
    Ok(())
}

/// Allocates a unique voucher code from the ADR 018 `VOUCHER` document
/// number sequence inside the active transaction, optionally overriding the
/// prefix (e.g. `BDY` or a batch prefix), normalized consistently with
/// [`validation::normalize_voucher_code`].
pub async fn allocate_voucher_code_tx(
    tx: &mut DbTransaction<'_>,
    prefix_override: Option<&str>,
) -> Result<String, ApiError> {
    let today = hotel_today(&mut **tx).await.map_err(ApiError::from)?;
    let raw: String = sqlx::query_scalar("SELECT public.next_document_number('VOUCHER', $1)")
        .bind(today)
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    let combined = match prefix_override {
        Some(prefix) => {
            let clean_prefix = validation::normalize_voucher_prefix(prefix)?;
            let suffix = raw.split_once('-').map(|(_, rest)| rest).unwrap_or(&raw);
            format!("{clean_prefix}{suffix}")
        }
        None => raw,
    };
    validation::normalize_voucher_code(&combined)
}

fn decimal_from_f64_lossless(value: f64) -> Decimal {
    Decimal::from_f64_retain(value).unwrap_or(Decimal::ZERO)
}

fn decimal_to_f64(value: Decimal) -> f64 {
    value.to_string().parse::<f64>().unwrap_or(0.0)
}

fn normalized_filter(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let value = value.trim().to_string();
        (!value.is_empty()).then_some(value)
    })
}

fn promotion_is_within_claim_window(promotion: &Promotion) -> Result<(), ApiError> {
    let now = Utc::now();
    if promotion
        .claim_starts_at
        .is_some_and(|starts_at| starts_at > now)
    {
        return Err(ApiError::Conflict(
            "This promotion is not open for claims yet".to_string(),
        ));
    }
    if promotion.claim_ends_at.is_some_and(|ends_at| ends_at < now) {
        return Err(ApiError::Conflict(
            "This promotion is no longer available".to_string(),
        ));
    }
    if promotion
        .claim_limit
        .is_some_and(|limit| promotion.claimed_count >= limit)
    {
        return Err(ApiError::Conflict(
            "This promotion has reached its claim limit".to_string(),
        ));
    }
    if promotion
        .budget_cap
        .is_some_and(|cap| promotion.budget_spent >= cap)
    {
        return Err(ApiError::Conflict(
            "This promotion has reached its budget cap".to_string(),
        ));
    }
    Ok(())
}

fn ensure_guest_claimable(promotion: &Promotion) -> Result<(), ApiError> {
    if promotion.slug == JULY_DELUXE_LOYALTY_PROMOTION_SLUG {
        return Err(ApiError::Conflict(
            "Redeem loyalty points to claim this voucher.".to_string(),
        ));
    }
    if promotion.status != "published" || !promotion.is_public {
        return Err(ApiError::NotFound("Promotion not found".to_string()));
    }
    // `promotion_kind` is a campaign/display category. Every claim creates a
    // guest-bound voucher so both advertised deals and voucher campaigns share
    // the same safe redemption workflow.
    promotion_is_within_claim_window(promotion)
}

fn ensure_admin_issueable(promotion: &Promotion) -> Result<(), ApiError> {
    if promotion.status != "published" {
        return Err(ApiError::Conflict(
            "Only published promotions can issue vouchers".to_string(),
        ));
    }
    promotion_is_within_claim_window(promotion)
}

/// Loyalty-tier targeting gates acquisition: a guest outside the targeted
/// tiers can neither claim nor be issued the campaign's vouchers. An empty
/// tier set targets everyone.
async fn ensure_tier_targetable(
    pool: &DbPool,
    promotion: &Promotion,
    guest_id: i64,
) -> Result<(), ApiError> {
    if promotion.loyalty_tier_ids.is_empty() {
        return Ok(());
    }
    if PromotionRepository::guest_in_loyalty_tiers(pool, guest_id, &promotion.loyalty_tier_ids)
        .await?
    {
        Ok(())
    } else {
        Err(ApiError::Conflict(
            "This campaign is reserved for specific loyalty tiers".to_string(),
        ))
    }
}

/// Channel targeting gates the portal: every guest-portal claim resolves to
/// the direct booking channel, so a campaign whose channel set excludes it is
/// not claimable online. An empty channel set is reachable on every channel.
async fn ensure_portal_channel_targetable(
    pool: &DbPool,
    promotion: &Promotion,
) -> Result<(), ApiError> {
    if promotion.booking_channel_ids.is_empty() {
        return Ok(());
    }
    let direct =
        crate::modules::guest_booking::repository::GuestBookingRepository::direct_booking_channel(
            pool,
        )
        .await?;
    if direct.is_some_and(|id| promotion.booking_channel_ids.contains(&id)) {
        Ok(())
    } else {
        Err(ApiError::Conflict(
            "This campaign is not available for online booking".to_string(),
        ))
    }
}

fn pagination(query: &PromotionListQuery) -> (i64, i64, i64) {
    let pagination = normalize_pagination(query.page, query.page_size, 20, 100);
    (pagination.page, pagination.page_size, pagination.offset)
}

fn ensure_publishable(promotion: &Promotion) -> Result<(), ApiError> {
    if !matches!(promotion.status.as_str(), "draft" | "paused") {
        return Err(ApiError::Conflict(
            "Only draft or paused promotions can be published".to_string(),
        ));
    }
    if promotion
        .claim_limit
        .is_some_and(|limit| limit < promotion.claimed_count)
    {
        return Err(ApiError::BadRequest(
            "Claim limit cannot be below the number of existing claims".to_string(),
        ));
    }
    Ok(())
}

async fn updated_promotion(pool: &DbPool, promotion_id: i64) -> Result<Promotion, ApiError> {
    PromotionRepository::find_by_id(pool, promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))
}

/// Public, currently active campaigns. A public catalogue intentionally does
/// not return staff-only fields beyond the promotion terms themselves.
pub async fn list_public_promotions(
    pool: &DbPool,
    query: PromotionListQuery,
) -> Result<PublicPromotionListResponse, ApiError> {
    let (page, page_size, offset) = pagination(&query);
    let (total, items) = PromotionRepository::list_public(pool, page_size, offset).await?;
    Ok(PublicPromotionListResponse {
        items,
        total,
        page,
        page_size,
    })
}

pub async fn get_public_promotion(pool: &DbPool, slug: &str) -> Result<PublicPromotion, ApiError> {
    let slug = validation::normalize_slug(slug)?;
    PromotionRepository::find_public_by_slug(pool, &slug)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))
}

pub async fn list_guest_promotions(
    pool: &DbPool,
    guest_id: i64,
    query: PromotionListQuery,
) -> Result<GuestPromotionListResponse, ApiError> {
    let public = list_public_promotions(pool, query).await?;
    let mut items = Vec::with_capacity(public.items.len());
    for promotion in public.items {
        let has_voucher =
            PromotionRepository::guest_has_voucher(pool, promotion.id, guest_id).await?;
        let can_claim = !has_voucher;
        items.push(GuestPromotion {
            promotion,
            can_claim,
            has_voucher,
            claim_unavailable_reason: None,
            claim_unavailable_code: None,
            claim_unavailable_points: None,
        });
    }
    let mut has_loyalty_offer = false;
    if let Some(member) = LoyaltyRepository::member_by_guest(pool, guest_id).await?
        && member.status == "active"
        && let Some(promotion) =
            PromotionRepository::find_by_slug(pool, JULY_DELUXE_LOYALTY_PROMOTION_SLUG).await?
        && promotion_is_within_claim_window(&promotion).is_ok()
    {
        let has_voucher =
            PromotionRepository::guest_has_voucher(pool, promotion.id, guest_id).await?;
        let reward =
            LoyaltyRepository::find_active_reward_by_name(pool, JULY_DELUXE_LOYALTY_REWARD_NAME)
                .await?;
        let can_claim = reward
            .as_ref()
            .is_some_and(|reward| !has_voucher && member.available_points >= reward.points_cost);
        // `claim_unavailable_*` carries a stable code (+ points for
        // `insufficient_points`) so clients localize; `reason` stays as the
        // English fallback for older clients.
        let (claim_unavailable_reason, claim_unavailable_code, claim_unavailable_points) =
            if has_voucher {
                (None, None, None)
            } else if let Some(reward) = reward {
                if member.available_points < reward.points_cost {
                    (
                        Some(format!(
                            "You need {} loyalty points to redeem this voucher.",
                            reward.points_cost
                        )),
                        Some("insufficient_points".to_string()),
                        Some(i64::from(reward.points_cost)),
                    )
                } else {
                    (None, None, None)
                }
            } else {
                (
                    Some("This loyalty voucher is not configured.".to_string()),
                    Some("not_configured".to_string()),
                    None,
                )
            };
        items.push(GuestPromotion {
            promotion: PublicPromotion::from(promotion),
            can_claim,
            has_voucher,
            claim_unavailable_reason,
            claim_unavailable_code,
            claim_unavailable_points,
        });
        has_loyalty_offer = true;
    }
    Ok(GuestPromotionListResponse {
        items,
        total: public.total + i64::from(has_loyalty_offer),
        page: public.page,
        page_size: public.page_size,
    })
}

pub async fn list_guest_vouchers(
    pool: &DbPool,
    guest_id: i64,
    query: PromotionListQuery,
) -> Result<VoucherListResponse, ApiError> {
    let (page, page_size, offset) = pagination(&query);
    let (total, items) =
        PromotionRepository::list_guest_vouchers(pool, guest_id, page_size, offset).await?;
    Ok(VoucherListResponse {
        items,
        total,
        page,
        page_size,
    })
}

/// Issue the one-time welcome voucher for a newly activated guest portal
/// account. The database uniqueness constraint makes retries safe.
pub async fn issue_welcome_deluxe_voucher(
    pool: &DbPool,
    guest_id: i64,
) -> Result<Voucher, ApiError> {
    let promotion = PromotionRepository::find_by_slug(pool, WELCOME_DELUXE_PROMOTION_SLUG)
        .await?
        .ok_or_else(|| {
            ApiError::Internal("Welcome Deluxe promotion is not configured".to_string())
        })?;
    ensure_admin_issueable(&promotion)?;
    ensure_tier_targetable(pool, &promotion, guest_id).await?;

    if let Some(voucher) =
        PromotionRepository::find_voucher_by_promotion_guest(pool, promotion.id, guest_id, true)
            .await?
    {
        return Ok(voucher);
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let code = allocate_voucher_code_tx(&mut tx, None).await?;
    let voucher_id = PromotionRepository::insert_voucher_if_new(
        &mut tx,
        promotion.id,
        guest_id,
        &code,
        "admin_issue",
        None,
        None,
    )
    .await?;

    if let Some(voucher_id) = voucher_id {
        if !PromotionRepository::reserve_claim_capacity(&mut tx, promotion.id).await? {
            return Err(ApiError::Conflict(
                "The Welcome Deluxe promotion has reached its claim limit".to_string(),
            ));
        }
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: None,
                action: "voucher.welcome_issued",
                resource_type: "voucher",
                resource_id: Some(voucher_id),
                details: Some(json!({
                    "promotion_id": promotion.id,
                    "guest_id": guest_id,
                    "source": "guest_activation",
                })),
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;
        return PromotionRepository::find_voucher_for_guest(pool, voucher_id, guest_id)
            .await?
            .ok_or_else(|| ApiError::Internal("Issued welcome voucher was not found".to_string()));
    }

    tx.commit().await.map_err(ApiError::from)?;
    PromotionRepository::find_voucher_by_promotion_guest(pool, promotion.id, guest_id, true)
        .await?
        .ok_or_else(|| ApiError::Internal("Existing welcome voucher was not found".to_string()))
}

pub async fn claim_guest_promotion(
    pool: &DbPool,
    guest_id: i64,
    promotion_id: i64,
    input: ClaimPromotionInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Voucher, ApiError> {
    request_id_is_valid(input.client_request_id.as_deref())?;

    // A repeated claim is an idempotent read, even after the campaign reaches
    // its overall capacity or closes. The unique promotion/guest constraint
    // makes this safe without consuming an additional claim.
    if let Some(voucher) =
        PromotionRepository::find_voucher_by_promotion_guest(pool, promotion_id, guest_id, true)
            .await?
    {
        return Ok(voucher);
    }

    // Targeting gates run on a pool read before the transaction: pool queries
    // inside the tx would hold two connections per claim and can starve the
    // pool under concurrent claims.
    let promotion = PromotionRepository::find_by_id(pool, promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;
    if promotion.slug == JULY_DELUXE_LOYALTY_PROMOTION_SLUG {
        let reward =
            LoyaltyRepository::find_active_reward_by_name(pool, JULY_DELUXE_LOYALTY_REWARD_NAME)
                .await?
                .ok_or_else(|| {
                    ApiError::Internal("July Deluxe loyalty reward is not configured.".to_string())
                })?;
        loyalty_service::redeem_reward_for_guest(
            pool,
            guest_id,
            None,
            reward.id,
            RedeemRewardInput {
                booking_id: None,
                notes: None,
            },
        )
        .await?;
        return PromotionRepository::find_voucher_by_promotion_guest(
            pool,
            promotion_id,
            guest_id,
            true,
        )
        .await?
        .ok_or_else(|| ApiError::Internal("Redeemed loyalty voucher was not found.".to_string()));
    }
    ensure_guest_claimable(&promotion)?;
    ensure_tier_targetable(pool, &promotion, guest_id).await?;
    ensure_portal_channel_targetable(pool, &promotion).await?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    // Re-read inside the transaction: status or claim capacity may have moved
    // since the pre-check, so the mutation path validates current state.
    let promotion = PromotionRepository::find_by_id_tx(&mut tx, promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;
    ensure_guest_claimable(&promotion)?;

    let code = allocate_voucher_code_tx(&mut tx, None).await?;
    let voucher_id = PromotionRepository::insert_voucher_if_new(
        &mut tx,
        promotion_id,
        guest_id,
        &code,
        "guest_claim",
        None,
        None,
    )
    .await?;

    if let Some(voucher_id) = voucher_id {
        if !PromotionRepository::reserve_claim_capacity(&mut tx, promotion_id).await? {
            return Err(ApiError::Conflict(
                "This promotion has reached its claim limit".to_string(),
            ));
        }
        AuditLog::log_event_tx(
            &mut tx,
            AuditEvent {
                user_id: None,
                action: "promotion.claimed",
                resource_type: "voucher",
                resource_id: Some(voucher_id),
                details: Some(json!({
                    "promotion_id": promotion_id,
                    "guest_id": guest_id,
                    "source": "guest_portal",
                })),
                ip_address,
                user_agent,
            },
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;
        return PromotionRepository::find_voucher_for_guest(pool, voucher_id, guest_id)
            .await?
            .ok_or_else(|| ApiError::Internal("Claimed voucher was not found".to_string()));
    }

    tx.commit().await.map_err(ApiError::from)?;
    PromotionRepository::find_voucher_by_promotion_guest(pool, promotion_id, guest_id, true)
        .await?
        .ok_or_else(|| ApiError::Internal("Existing voucher was not found".to_string()))
}

pub async fn list_admin_promotions(
    pool: &DbPool,
    query: PromotionListQuery,
) -> Result<PromotionListResponse, ApiError> {
    let (page, page_size, offset) = pagination(&query);
    let lifecycle = normalized_filter(query.status);
    let lifecycle = lifecycle
        .as_deref()
        .map(validation::validate_lifecycle_filter)
        .transpose()?;
    let search = normalized_filter(query.search);
    let (total, items) = PromotionRepository::list_admin(
        pool,
        lifecycle.as_deref(),
        search.as_deref(),
        page_size,
        offset,
    )
    .await?;
    Ok(PromotionListResponse {
        items,
        total,
        page,
        page_size,
    })
}

pub async fn get_admin_promotion(pool: &DbPool, promotion_id: i64) -> Result<Promotion, ApiError> {
    updated_promotion(pool, promotion_id).await
}

/// A promotion saved without a currency takes the hotel's own currency
/// (`system_settings.currency`, MYR when unset), never a hard-coded USD:
/// vouchers only apply to stays priced in the promotion's currency.
async fn with_hotel_currency(pool: &DbPool, mut input: PromotionInput) -> PromotionInput {
    if input
        .currency
        .as_deref()
        .map(str::trim)
        .is_none_or(str::is_empty)
    {
        input.currency = Some(hotel_currency(pool).await);
    }
    input
}

async fn hotel_currency(pool: &DbPool) -> String {
    crate::modules::settings::service::hotel_currency(pool).await
}

pub async fn create_admin_promotion(
    pool: &DbPool,
    actor_id: i64,
    input: PromotionInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Promotion, ApiError> {
    let input = with_hotel_currency(pool, input).await;
    let (draft, extras) = validation::validate_promotion_input_full(input)?;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let promotion_id = PromotionRepository::insert_promotion(&mut tx, &draft, actor_id).await?;
    PromotionRepository::replace_room_type_targets(&mut tx, promotion_id, &draft.room_type_ids)
        .await?;
    PromotionRepository::replace_channel_targets(&mut tx, promotion_id, &draft.booking_channel_ids)
        .await?;
    PromotionRepository::replace_tier_targets(&mut tx, promotion_id, &draft.loyalty_tier_ids)
        .await?;
    PromotionRepository::save_promotion_extras_tx(&mut tx, promotion_id, &extras).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "promotion.created",
            resource_type: "promotion",
            resource_id: Some(promotion_id),
            details: Some(json!({"status": "draft", "promotion_kind": draft.promotion_kind})),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    updated_promotion(pool, promotion_id).await
}

pub async fn update_admin_promotion(
    pool: &DbPool,
    actor_id: i64,
    promotion_id: i64,
    input: PromotionInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Promotion, ApiError> {
    let expected_version = input.expected_version;
    let input = with_hotel_currency(pool, input).await;
    let (draft, extras) = validation::validate_promotion_input_full(input)?;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let existing = PromotionRepository::find_by_id_tx(&mut tx, promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;
    if !matches!(existing.status.as_str(), "draft" | "paused") {
        return Err(ApiError::Conflict(
            "Published or archived promotions cannot be edited. Pause and create a new version instead."
                .to_string(),
        ));
    }
    if PromotionRepository::update_promotion(
        &mut tx,
        promotion_id,
        expected_version,
        &draft,
        actor_id,
    )
    .await?
    .is_none()
    {
        return Err(ApiError::Conflict(
            "This promotion changed. Refresh it before saving.".to_string(),
        ));
    }
    PromotionRepository::replace_room_type_targets(&mut tx, promotion_id, &draft.room_type_ids)
        .await?;
    PromotionRepository::replace_channel_targets(&mut tx, promotion_id, &draft.booking_channel_ids)
        .await?;
    PromotionRepository::replace_tier_targets(&mut tx, promotion_id, &draft.loyalty_tier_ids)
        .await?;
    PromotionRepository::save_promotion_extras_tx(&mut tx, promotion_id, &extras).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "promotion.updated",
            resource_type: "promotion",
            resource_id: Some(promotion_id),
            details: Some(json!({"previous_version": existing.version})),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    updated_promotion(pool, promotion_id).await
}

fn truncate_str(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

pub async fn clone_admin_promotion(
    pool: &DbPool,
    actor_id: i64,
    promotion_id: i64,
    input: Option<ClonePromotionInput>,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Promotion, ApiError> {
    let input = input.unwrap_or(ClonePromotionInput {
        slug: None,
        name: None,
    });
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let source = PromotionRepository::find_by_id_tx(&mut tx, promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;

    let new_slug = if let Some(custom_slug) = input.slug {
        validation::normalize_slug(&custom_slug)?
    } else {
        let base_trimmed = truncate_str(&source.slug, 70);
        let base_trimmed = base_trimmed.trim_end_matches('-');
        let first = format!("{base_trimmed}-copy");
        if !PromotionRepository::slug_exists_tx(&mut tx, &first).await? {
            first
        } else {
            let mut chosen = None;
            for n in 2..=200 {
                let candidate = format!("{base_trimmed}-copy-{n}");
                if !PromotionRepository::slug_exists_tx(&mut tx, &candidate).await? {
                    chosen = Some(candidate);
                    break;
                }
            }
            chosen.ok_or_else(|| {
                ApiError::Conflict("Could not allocate a unique copy slug".to_string())
            })?
        }
    };

    let new_name = if let Some(custom_name) = input.name {
        let trimmed = crate::utils::sanitization::Sanitizer::sanitize_notes(&custom_name)
            .trim()
            .to_string();
        if trimmed.chars().count() < 2 || trimmed.chars().count() > 160 {
            return Err(ApiError::BadRequest(
                "Promotion name must be between 2 and 160 characters".to_string(),
            ));
        }
        trimmed
    } else {
        let suffix = " (Copy)";
        let max_base = 160 - suffix.chars().count();
        format!("{}{}", truncate_str(&source.name, max_base), suffix)
    };

    let cloned_id = PromotionRepository::clone_promotion_tx(
        &mut tx,
        promotion_id,
        &new_slug,
        &new_name,
        actor_id,
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "promotion.cloned",
            resource_type: "promotion",
            resource_id: Some(cloned_id),
            details: Some(json!({
                "source_promotion_id": promotion_id,
                "slug": new_slug,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    updated_promotion(pool, cloned_id).await
}

struct EligibilityContext<'a> {
    today: NaiveDate,
    check_in_date: NaiveDate,
    check_out_date: NaiveDate,
    room_type_id: i64,
    rate_plan_id: Option<i64>,
    booking_channel_id: Option<i64>,
    loyalty_tier_id: Option<i64>,
    subtotal: Decimal,
    currency: Option<&'a str>,
    check_claim_window: bool,
}

fn evaluate_promotion_rules(promotion: &Promotion, ctx: &EligibilityContext<'_>) -> Vec<String> {
    let mut reasons = Vec::new();
    let now = Utc::now();

    if promotion.status != "published" {
        reasons.push(format!(
            "Campaign status is '{}' (must be published)",
            promotion.status
        ));
    }
    if ctx.check_claim_window {
        if promotion.claim_starts_at.is_some_and(|s| s > now) {
            reasons.push("Campaign claim window has not started yet".to_string());
        }
        if promotion.claim_ends_at.is_some_and(|e| e < now) {
            reasons.push("Campaign claim window has ended".to_string());
        }
        if promotion
            .claim_limit
            .is_some_and(|limit| promotion.claimed_count >= limit)
        {
            reasons.push("Campaign has reached its claim limit".to_string());
        }
    }

    if let Some(cap) = promotion.budget_cap
        && promotion.budget_spent >= cap
    {
        reasons.push("Campaign budget cap has been reached".to_string());
    }

    if let Some(currency) = ctx.currency
        && !currency.eq_ignore_ascii_case(&promotion.currency)
    {
        reasons.push(format!(
            "Currency '{}' does not match campaign currency '{}'",
            currency, promotion.currency
        ));
    }

    if let Some(start) = promotion.stay_starts_on
        && ctx.check_in_date < start
    {
        reasons.push(format!(
            "Check-in date {} is before campaign stay start date {}",
            ctx.check_in_date, start
        ));
    }
    if let Some(end) = promotion.stay_ends_on
        && ctx.check_out_date > end
    {
        reasons.push(format!(
            "Check-out date {} is after campaign stay end date {}",
            ctx.check_out_date, end
        ));
    }

    let nights = (ctx.check_out_date - ctx.check_in_date).num_days();
    if let Some(min_n) = promotion.min_nights
        && nights < i64::from(min_n)
    {
        reasons.push(format!(
            "Stay length ({nights} nights) is below minimum {min_n} nights"
        ));
    }
    if let Some(max_n) = promotion.max_nights
        && nights > i64::from(max_n)
    {
        reasons.push(format!(
            "Stay length ({nights} nights) exceeds maximum {max_n} nights"
        ));
    }

    if let Some(min_sub) = promotion.min_subtotal {
        let min_sub_dec = decimal_from_f64_lossless(min_sub);
        if ctx.subtotal < min_sub_dec {
            reasons.push(format!(
                "Stay subtotal ({}) is below minimum subtotal ({:.2})",
                ctx.subtotal, min_sub
            ));
        }
    }

    let lead_days = (ctx.check_in_date - ctx.today).num_days();
    if let Some(min_lead) = promotion.advance_booking_min_days
        && lead_days < i64::from(min_lead)
    {
        reasons.push(format!(
            "Advance booking lead time ({lead_days} days) is below minimum {min_lead} days"
        ));
    }
    if let Some(max_lead) = promotion.advance_booking_max_days
        && lead_days > i64::from(max_lead)
    {
        reasons.push(format!(
            "Advance booking lead time ({lead_days} days) exceeds maximum {max_lead} days"
        ));
    }

    if !promotion.allowed_checkin_days.is_empty() {
        let checkin_dow = ctx.check_in_date.weekday().number_from_monday() as i16;
        if !promotion.allowed_checkin_days.contains(&checkin_dow) {
            reasons.push(format!(
                "Check-in day ({}) is not in allowed check-in days",
                ctx.check_in_date.weekday()
            ));
        }
    }

    if !promotion.allowed_stay_days.is_empty() && nights > 0 {
        let mut disallowed = Vec::new();
        for offset in 0..nights {
            let stay_date = ctx.check_in_date + Duration::days(offset);
            let dow = stay_date.weekday().number_from_monday() as i16;
            if !promotion.allowed_stay_days.contains(&dow) {
                disallowed.push(stay_date.weekday().to_string());
            }
        }
        if !disallowed.is_empty() {
            reasons.push(format!(
                "Stay includes disallowed day(s) of week: {}",
                disallowed.join(", ")
            ));
        }
    }

    if !promotion.room_type_ids.is_empty() && !promotion.room_type_ids.contains(&ctx.room_type_id) {
        reasons.push("Room type is not eligible for this campaign".to_string());
    }

    if !promotion.rate_plan_ids.is_empty() {
        match ctx.rate_plan_id {
            Some(rp_id) if promotion.rate_plan_ids.contains(&rp_id) => {}
            Some(_) => reasons.push("Rate plan is not eligible for this campaign".to_string()),
            None => reasons.push("Campaign requires an eligible rate plan".to_string()),
        }
    }

    if !promotion.booking_channel_ids.is_empty() {
        match ctx.booking_channel_id {
            Some(ch_id) if promotion.booking_channel_ids.contains(&ch_id) => {}
            Some(_) => {
                reasons.push("Booking channel is not eligible for this campaign".to_string())
            }
            None => reasons.push("Campaign requires an eligible booking channel".to_string()),
        }
    }

    if !promotion.loyalty_tier_ids.is_empty() {
        match ctx.loyalty_tier_id {
            Some(tier_id) if promotion.loyalty_tier_ids.contains(&tier_id) => {}
            Some(_) => {
                reasons.push("Guest loyalty tier is not eligible for this campaign".to_string())
            }
            None => reasons.push("Campaign requires an eligible loyalty tier".to_string()),
        }
    }

    reasons
}

fn promotion_discount_from_model(promotion: &Promotion) -> Result<PromotionDiscount, ApiError> {
    let discount_val = decimal_from_f64_lossless(promotion.discount_value);
    let cap = promotion.max_discount_amount.map(decimal_from_f64_lossless);
    Ok(match promotion.discount_type.as_str() {
        "percentage" => PromotionDiscount::percentage(discount_val, cap),
        _ => PromotionDiscount::fixed(discount_val, cap),
    })
}

pub async fn simulate_promotions(
    pool: &DbPool,
    input: PromotionSimulateInput,
) -> Result<PromotionSimulateResponse, ApiError> {
    if input.room_type_id <= 0 {
        return Err(ApiError::BadRequest("Invalid room_type_id".to_string()));
    }
    if input.check_out_date <= input.check_in_date {
        return Err(ApiError::BadRequest(
            "check_out_date must be after check_in_date".to_string(),
        ));
    }
    let nightly_rate = validation::decimal_from_f64(input.nightly_rate, "nightly_rate")?;
    if nightly_rate < Decimal::ZERO {
        return Err(ApiError::BadRequest(
            "nightly_rate cannot be negative".to_string(),
        ));
    }
    let nights = (input.check_out_date - input.check_in_date).num_days();
    if nights <= 0 || nights > 366 {
        return Err(ApiError::BadRequest(
            "Stay length must be between 1 and 366 nights".to_string(),
        ));
    }
    let nightly_gross = vec![nightly_rate; nights as usize];
    let subtotal = nightly_rate * Decimal::from(nights);
    let today = hotel_today(pool).await.map_err(ApiError::from)?;

    let effective_tier_id = if input.loyalty_tier_id.is_some() {
        input.loyalty_tier_id
    } else if let Some(guest_id) = input.guest_id {
        PromotionRepository::guest_active_loyalty_tier_id(pool, guest_id).await?
    } else {
        None
    };

    let single_mode = input.promotion_id.is_some();
    let promotions = if let Some(pid) = input.promotion_id {
        vec![
            PromotionRepository::find_by_id(pool, pid)
                .await?
                .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?,
        ]
    } else {
        PromotionRepository::list_live_admin(pool).await?
    };

    let ctx = EligibilityContext {
        today,
        check_in_date: input.check_in_date,
        check_out_date: input.check_out_date,
        room_type_id: input.room_type_id,
        rate_plan_id: input.rate_plan_id,
        booking_channel_id: input.booking_channel_id,
        loyalty_tier_id: effective_tier_id,
        subtotal,
        currency: None,
        check_claim_window: true,
    };

    let mut results = Vec::with_capacity(promotions.len());
    for promo in &promotions {
        let ineligible_reasons = evaluate_promotion_rules(promo, &ctx);
        let eligible = ineligible_reasons.is_empty();
        let discount_spec = promotion_discount_from_model(promo)?;
        let pricing =
            calculate_promotion_pricing(&nightly_gross, discount_spec, 2).map_err(|e| {
                ApiError::Internal(format!("Promotion pricing calculation failed: {e}"))
            })?;

        let nightly_breakdown = pricing
            .nights
            .iter()
            .enumerate()
            .map(|(idx, n)| SimulationNightBreakdown {
                stay_date: input.check_in_date + Duration::days(idx as i64),
                gross: decimal_to_f64(n.gross),
                discount: decimal_to_f64(n.discount),
                net: decimal_to_f64(n.net),
            })
            .collect();

        results.push(PromotionSimulationItem {
            promotion_id: promo.id,
            promotion_slug: promo.slug.clone(),
            promotion_name: promo.name.clone(),
            stacking_mode: promo.stacking_mode.clone(),
            exclusion_group: promo.exclusion_group.clone(),
            eligible,
            ineligible_reasons,
            gross: decimal_to_f64(pricing.gross),
            discount: decimal_to_f64(pricing.discount),
            net: decimal_to_f64(pricing.net),
            nightly_breakdown,
        });
    }

    if !single_mode {
        results.sort_by(|a, b| {
            b.eligible.cmp(&a.eligible).then_with(|| {
                b.discount
                    .partial_cmp(&a.discount)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        });
    }

    if let Some(first) = results.first()
        && (single_mode || first.eligible)
    {
        return Ok(PromotionSimulateResponse {
            eligible: first.eligible,
            ineligible_reasons: if single_mode {
                first.ineligible_reasons.clone()
            } else {
                Vec::new()
            },
            gross: first.gross,
            discount: first.discount,
            net: first.net,
            nightly_breakdown: first.nightly_breakdown.clone(),
            results,
        });
    }

    let undiscounted = calculate_promotion_pricing(
        &nightly_gross,
        PromotionDiscount {
            kind: DiscountKind::Fixed {
                amount: Decimal::ZERO,
            },
            cap: None,
        },
        2,
    )
    .map_err(|e| ApiError::Internal(format!("Pricing baseline failed: {e}")))?;
    let fallback_nights = undiscounted
        .nights
        .iter()
        .enumerate()
        .map(|(idx, n)| SimulationNightBreakdown {
            stay_date: input.check_in_date + Duration::days(idx as i64),
            gross: decimal_to_f64(n.gross),
            discount: 0.0,
            net: decimal_to_f64(n.net),
        })
        .collect();

    Ok(PromotionSimulateResponse {
        eligible: false,
        ineligible_reasons: if results.is_empty() {
            vec!["No live promotions matched".to_string()]
        } else {
            vec!["No live promotions are eligible for these stay parameters".to_string()]
        },
        gross: decimal_to_f64(undiscounted.gross),
        discount: 0.0,
        net: decimal_to_f64(undiscounted.net),
        nightly_breakdown: fallback_nights,
        results,
    })
}

#[allow(clippy::too_many_arguments)]
async fn transition_admin_promotion(
    pool: &DbPool,
    actor_id: i64,
    promotion_id: i64,
    next_status: &str,
    expected_version: Option<i64>,
    reason: Option<String>,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Promotion, ApiError> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let current = PromotionRepository::find_by_id_tx(&mut tx, promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;
    match next_status {
        "published" => ensure_publishable(&current)?,
        "paused" if current.status != "published" => {
            return Err(ApiError::Conflict(
                "Only published promotions can be paused".to_string(),
            ));
        }
        // Cancellation is terminal: the campaign stops claiming and its
        // outstanding vouchers freeze because redemption requires `published`.
        // It is intentionally irreversible — start a new campaign instead.
        "cancelled" if matches!(current.status.as_str(), "cancelled" | "archived") => {
            return Err(ApiError::Conflict(
                "A cancelled or archived campaign cannot be cancelled again".to_string(),
            ));
        }
        "archived" if current.status == "archived" => {
            return Err(ApiError::Conflict(
                "This promotion is already archived".to_string(),
            ));
        }
        "paused" | "cancelled" | "archived" => {}
        _ => {
            return Err(ApiError::BadRequest(
                "Unsupported promotion action".to_string(),
            ));
        }
    }
    if PromotionRepository::set_status(
        &mut tx,
        promotion_id,
        next_status,
        expected_version,
        actor_id,
    )
    .await?
    .is_none()
    {
        return Err(ApiError::Conflict(
            "This promotion changed. Refresh it before continuing.".to_string(),
        ));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: &format!("promotion.{next_status}"),
            resource_type: "promotion",
            resource_id: Some(promotion_id),
            details: Some(json!({
                "previous_status": current.status,
                "previous_version": current.version,
                "reason": reason,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    updated_promotion(pool, promotion_id).await
}

#[allow(clippy::too_many_arguments)]
async fn transition_wrapper(
    pool: &DbPool,
    actor_id: i64,
    promotion_id: i64,
    next_status: &str,
    input: PromotionActionInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Promotion, ApiError> {
    let reason = validation::sanitize_optional_reason(input.reason)?;
    transition_admin_promotion(
        pool,
        actor_id,
        promotion_id,
        next_status,
        input.expected_version,
        reason,
        ip_address,
        user_agent,
    )
    .await
}

pub async fn publish_admin_promotion(
    pool: &DbPool,
    actor_id: i64,
    promotion_id: i64,
    input: PromotionActionInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Promotion, ApiError> {
    transition_wrapper(
        pool,
        actor_id,
        promotion_id,
        "published",
        input,
        ip_address,
        user_agent,
    )
    .await
}

pub async fn pause_admin_promotion(
    pool: &DbPool,
    actor_id: i64,
    promotion_id: i64,
    input: PromotionActionInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Promotion, ApiError> {
    transition_wrapper(
        pool,
        actor_id,
        promotion_id,
        "paused",
        input,
        ip_address,
        user_agent,
    )
    .await
}

pub async fn cancel_admin_promotion(
    pool: &DbPool,
    actor_id: i64,
    promotion_id: i64,
    input: PromotionActionInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Promotion, ApiError> {
    transition_wrapper(
        pool,
        actor_id,
        promotion_id,
        "cancelled",
        input,
        ip_address,
        user_agent,
    )
    .await
}

pub async fn archive_admin_promotion(
    pool: &DbPool,
    actor_id: i64,
    promotion_id: i64,
    input: PromotionActionInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Promotion, ApiError> {
    transition_wrapper(
        pool,
        actor_id,
        promotion_id,
        "archived",
        input,
        ip_address,
        user_agent,
    )
    .await
}

/// Maps the admin voucher `status` query param to a repository filter. The
/// aliases `expired` / `expiring_soon` become date predicates in SQL — they
/// are never persisted statuses.
fn normalized_voucher_status_filter(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalized_filter(value) {
        None => Ok(None),
        Some(raw) => {
            let normalized = validation::normalized_choice(&raw);
            if normalized == "expired" || normalized == "expiring_soon" {
                return Ok(Some(normalized));
            }
            validation::validate_voucher_status(&normalized).map(Some)
        }
    }
}

pub async fn list_admin_vouchers(
    pool: &DbPool,
    query: PromotionListQuery,
) -> Result<VoucherListResponse, ApiError> {
    let (page, page_size, offset) = pagination(&query);
    let status = normalized_voucher_status_filter(query.status)?;
    let search = normalized_filter(query.search);
    let promotion_id = query.promotion_id.filter(|id| *id > 0);
    let batch_id = query.batch_id.filter(|id| *id > 0);
    let voucher_kind = normalized_filter(query.voucher_kind)
        .map(|k| validation::validate_voucher_kind(&k))
        .transpose()?;
    let (total, items) = PromotionRepository::list_admin_vouchers_filtered(
        pool,
        status.as_deref(),
        search.as_deref(),
        promotion_id,
        batch_id,
        voucher_kind.as_deref(),
        Some(page_size),
        Some(offset),
    )
    .await?;
    Ok(VoucherListResponse {
        items,
        total,
        page,
        page_size,
    })
}

pub async fn get_admin_voucher(pool: &DbPool, voucher_id: i64) -> Result<Voucher, ApiError> {
    PromotionRepository::find_voucher_admin(pool, voucher_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Voucher not found".to_string()))
}

pub async fn voucher_admin_summary(pool: &DbPool) -> Result<VoucherSummary, ApiError> {
    PromotionRepository::voucher_admin_summary(pool).await
}

pub async fn issue_admin_voucher(
    pool: &DbPool,
    actor_id: i64,
    input: VoucherIssueInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Voucher, ApiError> {
    if input.guest_id <= 0 || input.promotion_id <= 0 {
        return Err(ApiError::BadRequest(
            "Invalid guest or promotion".to_string(),
        ));
    }
    if input
        .expires_at
        .is_some_and(|expires_at| expires_at <= Utc::now())
    {
        return Err(ApiError::BadRequest(
            "Voucher expiry must be in the future".to_string(),
        ));
    }
    let custom_code = input
        .code
        .map(|code| validation::normalize_voucher_code(&code))
        .transpose()?;
    // Issueability and tier targeting are pool reads: running them inside the
    // transaction would hold two connections per request (pool starvation).
    let promotion = PromotionRepository::find_by_id(pool, input.promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;
    ensure_admin_issueable(&promotion)?;
    ensure_tier_targetable(pool, &promotion, input.guest_id).await?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let promotion = PromotionRepository::find_by_id_tx(&mut tx, input.promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;
    ensure_admin_issueable(&promotion)?;
    let code = match custom_code {
        Some(code) => code,
        None => allocate_voucher_code_tx(&mut tx, None).await?,
    };
    let voucher_id = PromotionRepository::insert_voucher_if_new(
        &mut tx,
        input.promotion_id,
        input.guest_id,
        &code,
        "admin_issue",
        input.expires_at,
        Some(actor_id),
    )
    .await?
    .ok_or_else(|| {
        ApiError::Conflict("This guest already has a voucher for this promotion".to_string())
    })?;
    if !PromotionRepository::reserve_claim_capacity(&mut tx, input.promotion_id).await? {
        return Err(ApiError::Conflict(
            "This promotion has reached its claim limit".to_string(),
        ));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "voucher.issued",
            resource_type: "voucher",
            resource_id: Some(voucher_id),
            details: Some(json!({
                "promotion_id": input.promotion_id,
                "guest_id": input.guest_id,
                "source": "admin_issue",
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    PromotionRepository::find_voucher_admin(pool, voucher_id)
        .await?
        .ok_or_else(|| ApiError::Internal("Issued voucher was not found".to_string()))
}

pub async fn revoke_admin_voucher(
    pool: &DbPool,
    actor_id: i64,
    voucher_id: i64,
    input: VoucherRevokeInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Voucher, ApiError> {
    let reason = validation::sanitize_optional_reason(input.reason)?;
    let existing = PromotionRepository::find_voucher_admin(pool, voucher_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Voucher not found".to_string()))?;
    if existing.status != "available" {
        return Err(ApiError::Conflict(
            "Only available vouchers can be revoked".to_string(),
        ));
    }
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if PromotionRepository::revoke_voucher(&mut tx, voucher_id, actor_id, reason.as_deref())
        .await?
        .is_none()
    {
        return Err(ApiError::Conflict(
            "This voucher changed. Refresh it before revoking.".to_string(),
        ));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "voucher.revoked",
            resource_type: "voucher",
            resource_id: Some(voucher_id),
            details: Some(json!({
                "promotion_id": existing.promotion_id,
                "guest_id": existing.guest_id,
                "reason": reason,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    PromotionRepository::find_voucher_admin(pool, voucher_id)
        .await?
        .ok_or_else(|| ApiError::Internal("Revoked voucher was not found".to_string()))
}

/// Pick lists for the campaign editor's targeting controls. Lives behind
/// `promotions:read` because the campaigns workspace needs it and the generic
/// `/api/booking-channels` list is gated on analytics/reports permissions.
pub async fn targeting_options(pool: &DbPool) -> Result<TargetingOptionsResponse, ApiError> {
    use sqlx::Row;
    let (channels, tiers, rate_plans) = PromotionRepository::targeting_options(pool).await?;
    Ok(TargetingOptionsResponse {
        channels: channels
            .iter()
            .map(|row| TargetingChannelOption {
                id: row.try_get("id").unwrap_or_default(),
                name: row.try_get("name").unwrap_or_default(),
                channel_type: row.try_get("channel_type").unwrap_or_default(),
            })
            .collect(),
        loyalty_tiers: tiers
            .iter()
            .map(|row| TargetingTierOption {
                id: row.try_get("id").unwrap_or_default(),
                code: row.try_get::<Option<String>, _>("code").ok().flatten(),
                name: row.try_get("name").unwrap_or_default(),
            })
            .collect(),
        rate_plans: rate_plans
            .iter()
            .map(|row| TargetingRatePlanOption {
                id: row.try_get("id").unwrap_or_default(),
                code: row.try_get("code").unwrap_or_default(),
                name: row.try_get("name").unwrap_or_default(),
                plan_type: row.try_get::<Option<String>, _>("plan_type").ok().flatten(),
            })
            .collect(),
    })
}

/// Per-campaign performance built entirely from voucher/redemption rows —
/// counts the claim funnel, applied vs reversed redemptions, stay-night
/// attribution, and the booking-channel mix. No impressions or clicks exist
/// to report on, so none are returned.
pub async fn campaign_performance(
    pool: &DbPool,
    promotion_id: i64,
) -> Result<CampaignPerformance, ApiError> {
    use sqlx::Row;
    let promotion = updated_promotion(pool, promotion_id).await?;
    let funnel = PromotionRepository::campaign_voucher_funnel(pool, promotion_id).await?;
    let totals = PromotionRepository::campaign_redemption_totals(pool, promotion_id).await?;
    let nights = PromotionRepository::campaign_per_night_totals(pool, promotion_id).await?;
    let mix = PromotionRepository::campaign_channel_mix(pool, promotion_id).await?;
    let daily = PromotionRepository::campaign_daily_series(pool, promotion_id).await?;

    let total_vouchers = funnel.try_get::<i64, _>("total").unwrap_or_default();
    let applied = totals.try_get::<i64, _>("applied").unwrap_or_default();
    let conversion_rate = (total_vouchers > 0).then(|| applied as f64 / total_vouchers as f64);
    let amount = |row: &crate::core::db::DbRow, column: &str| {
        get_decimal(row, column)
            .to_string()
            .parse::<f64>()
            .unwrap_or(0.0)
    };
    let budget_utilization_pct = promotion
        .budget_cap
        .filter(|cap| *cap > 0.0)
        .map(|cap| ((promotion.budget_spent / cap) * 10_000.0).round() / 100.0);

    Ok(CampaignPerformance {
        promotion_id,
        currency: promotion.currency,
        budget_cap: promotion.budget_cap,
        budget_spent: promotion.budget_spent,
        budget_utilization_pct,
        vouchers: CampaignVoucherFunnel {
            total: total_vouchers,
            available: funnel.try_get("available").unwrap_or_default(),
            redeemed: funnel.try_get("redeemed").unwrap_or_default(),
            revoked: funnel.try_get("revoked").unwrap_or_default(),
            expired: funnel.try_get("expired").unwrap_or_default(),
            guest_claims: funnel.try_get("guest_claims").unwrap_or_default(),
            admin_issues: funnel.try_get("admin_issues").unwrap_or_default(),
        },
        redemptions: CampaignRedemptionTotals {
            applied,
            reversed: totals.try_get("reversed").unwrap_or_default(),
            gross_subtotal: amount(&totals, "gross_subtotal"),
            discount_amount: amount(&totals, "discount_amount"),
            net_total: amount(&totals, "net_total"),
            bookings: totals.try_get("bookings").unwrap_or_default(),
            guests: totals.try_get("guests").unwrap_or_default(),
            conversion_rate,
        },
        per_night: CampaignPerNightTotals {
            nights: nights.try_get("nights").unwrap_or_default(),
            gross_amount: amount(&nights, "gross_amount"),
            discount_amount: amount(&nights, "discount_amount"),
            net_amount: amount(&nights, "net_amount"),
        },
        channel_mix: mix
            .iter()
            .map(|row| CampaignChannelMixRow {
                channel_id: row.try_get::<Option<i64>, _>("channel_id").ok().flatten(),
                name: row
                    .try_get::<Option<String>, _>("name")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| "Unassigned".to_string()),
                channel_type: row
                    .try_get::<Option<String>, _>("channel_type")
                    .ok()
                    .flatten(),
                redemptions: row.try_get("redemptions").unwrap_or_default(),
                net_total: amount(row, "net_total"),
            })
            .collect(),
        daily_series: daily
            .iter()
            .filter_map(|row| {
                let date = row.try_get::<NaiveDate, _>("date").ok()?;
                Some(CampaignDailySeriesRow {
                    date,
                    redemptions: row.try_get("redemptions").unwrap_or_default(),
                    discount_total: amount(row, "discount_total"),
                    gross_revenue: amount(row, "gross_revenue"),
                    net_revenue: amount(row, "net_revenue"),
                })
            })
            .collect(),
    })
}

pub async fn create_voucher_batch(
    pool: &DbPool,
    actor_id: i64,
    input: CreateVoucherBatchInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<CreateVoucherBatchResponse, ApiError> {
    if input.promotion_id <= 0 {
        return Err(ApiError::BadRequest("Invalid promotion_id".to_string()));
    }
    if !(1..=500).contains(&input.quantity) {
        return Err(ApiError::BadRequest(
            "Batch quantity must be between 1 and 500".to_string(),
        ));
    }
    let prefix = match input.prefix.as_deref() {
        Some(p) if !p.trim().is_empty() => validation::normalize_voucher_prefix(p)?,
        _ => "VCH".to_string(),
    };
    let voucher_kind = match input.voucher_kind.as_deref() {
        Some(k) if !k.trim().is_empty() => validation::validate_voucher_kind(k)?,
        _ => "promo".to_string(),
    };
    let initial_value = input
        .initial_value
        .map(|v| validation::decimal_from_f64(v, "initial_value"))
        .transpose()?;
    if matches!(voucher_kind.as_str(), "gift_card" | "stored_value") {
        if initial_value.is_none_or(|v| v <= Decimal::ZERO) {
            return Err(ApiError::BadRequest(
                "initial_value must be greater than zero for gift_card and stored_value vouchers"
                    .to_string(),
            ));
        }
    } else if initial_value.is_some() {
        return Err(ApiError::BadRequest(
            "initial_value is only valid for gift_card or stored_value vouchers".to_string(),
        ));
    }
    let max_uses = input.max_uses.unwrap_or(1);
    if max_uses <= 0 {
        return Err(ApiError::BadRequest(
            "max_uses must be greater than zero".to_string(),
        ));
    }
    if input
        .expires_at
        .is_some_and(|expires_at| expires_at <= Utc::now())
    {
        return Err(ApiError::BadRequest(
            "Voucher expiry must be in the future".to_string(),
        ));
    }
    let notes = validation::sanitize_optional_notes(input.notes)?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let promotion = PromotionRepository::find_by_id_tx(&mut tx, input.promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;
    ensure_admin_issueable(&promotion)?;

    if !PromotionRepository::reserve_claim_capacity_n(
        &mut tx,
        input.promotion_id,
        i64::from(input.quantity),
    )
    .await?
    {
        return Err(ApiError::Conflict(
            "Promotion does not have enough remaining claim capacity for this batch".to_string(),
        ));
    }

    let today = hotel_today(&mut *tx).await.map_err(ApiError::from)?;
    let random_suffix = Uuid::new_v4().simple().to_string()[..8].to_ascii_uppercase();
    let batch_code = format!("BCH-{}-{random_suffix}", today.format("%Y%m%d"));

    let mut codes = Vec::with_capacity(input.quantity as usize);
    for _ in 0..input.quantity {
        codes.push(allocate_voucher_code_tx(&mut tx, Some(&prefix)).await?);
    }

    let batch_id = PromotionRepository::create_voucher_batch_tx(
        &mut tx,
        input.promotion_id,
        &batch_code,
        &prefix,
        input.quantity,
        &voucher_kind,
        initial_value,
        max_uses,
        input.expires_at,
        notes.as_deref(),
        actor_id,
    )
    .await?;

    let inserted = PromotionRepository::bulk_insert_batch_vouchers_tx(
        &mut tx,
        input.promotion_id,
        batch_id,
        &codes,
        &voucher_kind,
        initial_value,
        &promotion.currency,
        max_uses,
        input.expires_at,
        actor_id,
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "voucher_batch.created",
            resource_type: "voucher_batch",
            resource_id: Some(batch_id),
            details: Some(json!({
                "promotion_id": input.promotion_id,
                "batch_code": batch_code,
                "prefix": prefix,
                "quantity": input.quantity,
                "voucher_kind": voucher_kind,
                "max_uses": max_uses,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    let batch = PromotionRepository::find_voucher_batch(pool, batch_id)
        .await?
        .ok_or_else(|| ApiError::Internal("Created voucher batch was not found".to_string()))?;
    let vouchers = inserted
        .iter()
        .map(|(id, code)| VoucherBatchCodeEntry {
            id: *id,
            code: code.clone(),
            code_masked: mask_code(code),
        })
        .collect();
    Ok(CreateVoucherBatchResponse {
        batch,
        codes,
        vouchers,
    })
}

fn mask_code(code: &str) -> String {
    let suffix = code
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<String>();
    if suffix.is_empty() {
        "••••".to_string()
    } else {
        format!("••••{suffix}")
    }
}

pub async fn list_voucher_batches(
    pool: &DbPool,
    query: PromotionListQuery,
) -> Result<VoucherBatchListResponse, ApiError> {
    let (page, page_size, offset) = pagination(&query);
    let promotion_id = query.promotion_id.filter(|id| *id > 0);
    let search = normalized_filter(query.search);
    let (total, items) = PromotionRepository::list_voucher_batches(
        pool,
        promotion_id,
        search.as_deref(),
        page_size,
        offset,
    )
    .await?;
    Ok(VoucherBatchListResponse {
        items,
        total,
        page,
        page_size,
    })
}

pub async fn list_voucher_redemptions(
    pool: &DbPool,
    voucher_id: i64,
) -> Result<VoucherRedemptionsResponse, ApiError> {
    use sqlx::Row;
    let _voucher = PromotionRepository::find_voucher_admin(pool, voucher_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Voucher not found".to_string()))?;
    let (rows, alloc_rows) =
        PromotionRepository::list_voucher_redemptions(pool, voucher_id).await?;
    let mut alloc_map: HashMap<i64, Vec<VoucherRedemptionAllocationItem>> = HashMap::new();
    for a in alloc_rows {
        let redemption_id: i64 = a.try_get("redemption_id").unwrap_or_default();
        let Ok(stay_date) = a.try_get::<NaiveDate, _>("stay_date") else {
            continue;
        };
        alloc_map
            .entry(redemption_id)
            .or_default()
            .push(VoucherRedemptionAllocationItem {
                id: a.try_get("id").unwrap_or_default(),
                stay_date,
                gross_amount: decimal_to_f64(get_decimal(&a, "gross_amount")),
                discount_amount: decimal_to_f64(get_decimal(&a, "discount_amount")),
                net_amount: decimal_to_f64(get_decimal(&a, "net_amount")),
            });
    }

    let items: Vec<VoucherRedemptionDetail> = rows
        .iter()
        .map(|r| {
            let id: i64 = r.try_get("id").unwrap_or_default();
            VoucherRedemptionDetail {
                id,
                voucher_id: r.try_get("voucher_id").unwrap_or_default(),
                promotion_id: r.try_get("promotion_id").unwrap_or_default(),
                booking_id: r.try_get("booking_id").unwrap_or_default(),
                booking_number: r.try_get("booking_number").unwrap_or_default(),
                guest_id: r.try_get("guest_id").unwrap_or_default(),
                guest_name: r.try_get::<Option<String>, _>("guest_name").ok().flatten(),
                status: r.try_get("status").unwrap_or_default(),
                gross_subtotal: decimal_to_f64(get_decimal(r, "gross_subtotal")),
                discount_type: r.try_get("discount_type").unwrap_or_default(),
                discount_value: decimal_to_f64(get_decimal(r, "discount_value")),
                discount_amount: decimal_to_f64(get_decimal(r, "discount_amount")),
                net_total: decimal_to_f64(get_decimal(r, "net_total")),
                balance_before: get_opt_decimal(r, "balance_before").map(decimal_to_f64),
                balance_after: get_opt_decimal(r, "balance_after").map(decimal_to_f64),
                applied_by: r.try_get::<Option<i64>, _>("applied_by").ok().flatten(),
                applied_by_name: r
                    .try_get::<Option<String>, _>("applied_by_name")
                    .ok()
                    .flatten(),
                applied_at: r.try_get("applied_at").unwrap_or_else(|_| Utc::now()),
                reversed_by: r.try_get::<Option<i64>, _>("reversed_by").ok().flatten(),
                reversed_by_name: r
                    .try_get::<Option<String>, _>("reversed_by_name")
                    .ok()
                    .flatten(),
                reversed_at: r
                    .try_get::<Option<chrono::DateTime<Utc>>, _>("reversed_at")
                    .ok()
                    .flatten(),
                reversal_reason: r
                    .try_get::<Option<String>, _>("reversal_reason")
                    .ok()
                    .flatten(),
                allocations: alloc_map.remove(&id).unwrap_or_default(),
            }
        })
        .collect();
    let total = items.len() as i64;
    Ok(VoucherRedemptionsResponse {
        voucher_id,
        items,
        total,
    })
}

fn booking_nightly_gross(
    row: &crate::core::db::DbRow,
    check_in: NaiveDate,
    check_out: NaiveDate,
) -> Vec<(NaiveDate, Decimal)> {
    use sqlx::Row;
    let nights = (check_out - check_in).num_days().max(0);
    let room_rate = get_decimal(row, "room_rate").max(Decimal::ZERO);
    let daily_rates = row
        .try_get::<Option<serde_json::Value>, _>("daily_rates")
        .ok()
        .flatten();
    let mut out = Vec::with_capacity(nights as usize);
    for offset in 0..nights {
        let date = check_in + Duration::days(offset);
        let from_map = daily_rates
            .as_ref()
            .and_then(|val| val.as_object())
            .and_then(|obj| obj.get(&date.to_string()))
            .and_then(|v| {
                if let Some(s) = v.as_str() {
                    s.parse::<Decimal>().ok()
                } else {
                    v.as_f64().and_then(Decimal::from_f64_retain)
                }
            });
        out.push((date, from_map.unwrap_or(room_rate).max(Decimal::ZERO)));
    }
    out
}

fn evaluate_booking_stacking_conflicts(
    existing: &[crate::core::db::DbRow],
    voucher_id: i64,
    promotion: &Promotion,
    excluded: bool,
) -> Vec<String> {
    use sqlx::Row;
    if existing.is_empty() {
        return Vec::new();
    }
    let mut reasons = Vec::new();
    for row in existing {
        let existing_voucher_id: i64 = row.try_get("voucher_id").unwrap_or_default();
        let existing_stacking: String = row
            .try_get::<Option<String>, _>("stacking_mode")
            .ok()
            .flatten()
            .unwrap_or_else(|| "exclusive".to_string());
        let existing_group: Option<String> = row
            .try_get::<Option<String>, _>("exclusion_group")
            .ok()
            .flatten();

        if existing_voucher_id == voucher_id {
            reasons.push("This voucher is already applied to the booking".to_string());
            continue;
        }
        if existing_stacking == "exclusive" || promotion.stacking_mode == "exclusive" {
            reasons.push(
                "Promotion cannot be combined with an exclusive promotion already applied to this booking"
                    .to_string(),
            );
        }
        if let (Some(g1), Some(g2)) = (&promotion.exclusion_group, &existing_group)
            && !g1.is_empty()
            && g1.eq_ignore_ascii_case(g2)
        {
            reasons.push(format!(
                "Conflicts with applied promotion in exclusion group '{g1}'"
            ));
        }
    }
    if excluded {
        reasons
            .push("Promotion is excluded by another promotion applied to this booking".to_string());
    }
    reasons
}

fn collect_other_promotion_ids(existing: &[crate::core::db::DbRow], voucher_id: i64) -> Vec<i64> {
    use sqlx::Row;
    existing
        .iter()
        .filter(|row| row.try_get::<i64, _>("voucher_id").unwrap_or_default() != voucher_id)
        .map(|row| row.try_get::<i64, _>("promotion_id").unwrap_or_default())
        .collect()
}

async fn check_booking_stacking_conflicts_pool(
    pool: &DbPool,
    booking_id: i64,
    voucher_id: i64,
    promotion: &Promotion,
) -> Result<Vec<String>, ApiError> {
    let existing = PromotionRepository::list_applied_booking_promotions(pool, booking_id).await?;
    if existing.is_empty() {
        return Ok(Vec::new());
    }
    let other_ids = collect_other_promotion_ids(&existing, voucher_id);
    let excluded =
        PromotionRepository::promotion_excludes_any(pool, promotion.id, &other_ids).await?;
    Ok(evaluate_booking_stacking_conflicts(
        &existing, voucher_id, promotion, excluded,
    ))
}

async fn check_booking_stacking_conflicts_tx(
    tx: &mut DbTransaction<'_>,
    booking_id: i64,
    voucher_id: i64,
    promotion: &Promotion,
) -> Result<Vec<String>, ApiError> {
    let existing =
        PromotionRepository::list_applied_booking_promotions(&mut **tx, booking_id).await?;
    if existing.is_empty() {
        return Ok(Vec::new());
    }
    let other_ids = collect_other_promotion_ids(&existing, voucher_id);
    let excluded =
        PromotionRepository::promotion_excludes_any(&mut **tx, promotion.id, &other_ids).await?;
    Ok(evaluate_booking_stacking_conflicts(
        &existing, voucher_id, promotion, excluded,
    ))
}

fn check_voucher_state_reasons(voucher: &Voucher, context_guest_id: Option<i64>) -> Vec<String> {
    let mut reasons = Vec::new();
    if voucher.status != "available" {
        reasons.push(format!(
            "Voucher status is '{}' (must be available)",
            voucher.status
        ));
    }
    if voucher.expires_at.is_some_and(|exp| exp <= Utc::now()) {
        reasons.push("Voucher has expired".to_string());
    }
    if voucher.uses_count >= voucher.max_uses {
        reasons.push(format!(
            "Voucher has reached its maximum uses ({}/{})",
            voucher.uses_count, voucher.max_uses
        ));
    }
    if matches!(voucher.voucher_kind.as_str(), "gift_card" | "stored_value")
        && voucher.remaining_balance.unwrap_or(0.0) <= 0.0
    {
        reasons.push("Stored-value voucher has zero remaining balance".to_string());
    }
    if let (Some(owner_id), Some(guest_id)) = (voucher.guest_id, context_guest_id)
        && owner_id != guest_id
    {
        reasons.push("Voucher is assigned to a different guest".to_string());
    }
    reasons
}

pub async fn validate_voucher(
    pool: &DbPool,
    input: VoucherValidateInput,
) -> Result<VoucherValidateResponse, ApiError> {
    use sqlx::Row;
    let code = validation::normalize_voucher_code(&input.code)?;
    let voucher = PromotionRepository::find_voucher_by_code(pool, &code)
        .await?
        .ok_or_else(|| ApiError::NotFound("Voucher not found".to_string()))?;
    let promotion = PromotionRepository::find_by_id(pool, voucher.promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;

    let booking_row = if let Some(bid) = input.booking_id {
        if bid <= 0 {
            return Err(ApiError::BadRequest("Invalid booking_id".to_string()));
        }
        Some(
            PromotionRepository::find_booking_for_validate(pool, bid)
                .await?
                .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?,
        )
    } else {
        None
    };

    let context_guest_id = input.guest_id.or_else(|| {
        booking_row
            .as_ref()
            .and_then(|r| r.try_get::<i64, _>("guest_id").ok())
    });
    let room_type_id = input.room_type_id.or_else(|| {
        booking_row
            .as_ref()
            .and_then(|r| r.try_get::<i64, _>("room_type_id").ok())
    });
    let rate_plan_id = input.rate_plan_id.or_else(|| {
        booking_row
            .as_ref()
            .and_then(|r| r.try_get::<Option<i64>, _>("rate_plan_id").ok().flatten())
    });
    let booking_channel_id = input.booking_channel_id.or_else(|| {
        booking_row.as_ref().and_then(|r| {
            r.try_get::<Option<i64>, _>("booking_channel_id")
                .ok()
                .flatten()
        })
    });
    let check_in = input.check_in_date.or_else(|| {
        booking_row
            .as_ref()
            .and_then(|r| r.try_get::<NaiveDate, _>("check_in_date").ok())
    });
    let check_out = input.check_out_date.or_else(|| {
        booking_row
            .as_ref()
            .and_then(|r| r.try_get::<NaiveDate, _>("check_out_date").ok())
    });
    let currency = input.currency.or_else(|| {
        booking_row
            .as_ref()
            .and_then(|r| r.try_get::<Option<String>, _>("currency").ok().flatten())
    });

    let mut reasons = check_voucher_state_reasons(&voucher, context_guest_id);

    if let Some(bid) = input.booking_id {
        let mut stack_reasons =
            check_booking_stacking_conflicts_pool(pool, bid, voucher.id, &promotion).await?;
        reasons.append(&mut stack_reasons);
    }

    let loyalty_tier_id = if let Some(gid) = context_guest_id {
        PromotionRepository::guest_active_loyalty_tier_id(pool, gid).await?
    } else {
        None
    };

    let mut nightly_gross_opt: Option<Vec<Decimal>> = None;
    let subtotal_dec = if let (Some(ci), Some(co)) = (check_in, check_out) {
        if co <= ci {
            return Err(ApiError::BadRequest(
                "check_out_date must be after check_in_date".to_string(),
            ));
        }
        let nights = (co - ci).num_days() as usize;
        if let Some(rate) = input.nightly_rate {
            let dec = validation::decimal_from_f64(rate, "nightly_rate")?;
            if dec < Decimal::ZERO {
                return Err(ApiError::BadRequest(
                    "nightly_rate cannot be negative".to_string(),
                ));
            }
            nightly_gross_opt = Some(vec![dec; nights]);
            dec * Decimal::from(nights as i64)
        } else if let Some(sub) = input.subtotal {
            let dec = validation::decimal_from_f64(sub, "subtotal")?;
            if dec < Decimal::ZERO {
                return Err(ApiError::BadRequest(
                    "subtotal cannot be negative".to_string(),
                ));
            }
            let per_night = (dec / Decimal::from(nights as i64)).round_dp(2);
            let mut vec_n = vec![per_night; nights];
            let sum_so_far = per_night * Decimal::from(nights as i64);
            if let Some(last) = vec_n.last_mut() {
                *last += dec - sum_so_far;
            }
            nightly_gross_opt = Some(vec_n);
            dec
        } else if let Some(ref b) = booking_row {
            let nightly = booking_nightly_gross(b, ci, co);
            let existing_disc = get_decimal(b, "discount_amount");
            let sub = get_decimal(b, "subtotal");
            let payable = (sub - existing_disc).max(Decimal::ZERO);
            let vec_n: Vec<Decimal> = nightly.into_iter().map(|(_, amt)| amt).collect();
            let raw_sum: Decimal = vec_n.iter().copied().sum();
            if raw_sum == payable {
                nightly_gross_opt = Some(vec_n);
            } else {
                let per_night = (payable / Decimal::from(nights as i64)).round_dp(2);
                let mut adj = vec![per_night; nights];
                let sum_so_far = per_night * Decimal::from(nights as i64);
                if let Some(last) = adj.last_mut() {
                    *last += payable - sum_so_far;
                }
                nightly_gross_opt = Some(adj);
            }
            sub
        } else {
            Decimal::ZERO
        }
    } else {
        input
            .subtotal
            .map(|s| validation::decimal_from_f64(s, "subtotal"))
            .transpose()?
            .unwrap_or(Decimal::ZERO)
    };

    if let (Some(ci), Some(co), Some(rt_id)) = (check_in, check_out, room_type_id) {
        let today = hotel_today(pool).await.map_err(ApiError::from)?;
        let ctx = EligibilityContext {
            today,
            check_in_date: ci,
            check_out_date: co,
            room_type_id: rt_id,
            rate_plan_id,
            booking_channel_id,
            loyalty_tier_id,
            subtotal: subtotal_dec,
            currency: currency.as_deref(),
            check_claim_window: false,
        };
        reasons.extend(evaluate_promotion_rules(&promotion, &ctx));
    } else {
        if promotion.status != "published" {
            reasons.push(format!(
                "Campaign status is '{}' (must be published)",
                promotion.status
            ));
        }
        if let Some(cap) = promotion.budget_cap
            && promotion.budget_spent >= cap
        {
            reasons.push("Campaign budget cap has been reached".to_string());
        }
    }

    let (estimated_discount, gross_subtotal, net_total, balance_before, balance_after) =
        if let Some(nightly) = nightly_gross_opt.filter(|n| !n.is_empty()) {
            let is_stored = matches!(voucher.voucher_kind.as_str(), "gift_card" | "stored_value");
            let discount_spec = if is_stored {
                let bal = voucher
                    .remaining_balance
                    .map(decimal_from_f64_lossless)
                    .unwrap_or(Decimal::ZERO);
                PromotionDiscount::fixed(bal.max(Decimal::ZERO), None)
            } else {
                promotion_discount_from_model(&promotion)?
            };
            let pricing = calculate_promotion_pricing(&nightly, discount_spec, 2)
                .map_err(|e| ApiError::Internal(format!("Voucher pricing failed: {e}")))?;
            if is_stored {
                let before = voucher.remaining_balance.unwrap_or(0.0);
                let disc_f64 = decimal_to_f64(pricing.discount);
                let after = (before - disc_f64).max(0.0);
                (
                    Some(disc_f64),
                    Some(decimal_to_f64(pricing.gross)),
                    Some(decimal_to_f64(pricing.net)),
                    Some(before),
                    Some(after),
                )
            } else {
                (
                    Some(decimal_to_f64(pricing.discount)),
                    Some(decimal_to_f64(pricing.gross)),
                    Some(decimal_to_f64(pricing.net)),
                    None,
                    None,
                )
            }
        } else {
            (
                None,
                None,
                None,
                voucher.remaining_balance,
                voucher.remaining_balance,
            )
        };

    let voucher_currency = voucher.currency.clone().unwrap_or(promotion.currency);
    Ok(VoucherValidateResponse {
        valid: reasons.is_empty(),
        ineligible_reasons: reasons,
        voucher_id: voucher.id,
        code_masked: voucher.code_masked,
        voucher_kind: voucher.voucher_kind,
        status: voucher.status,
        promotion_id: promotion.id,
        promotion_name: promotion.name,
        promotion_slug: promotion.slug,
        discount_type: promotion.discount_type,
        discount_value: promotion.discount_value,
        currency: voucher_currency,
        max_uses: voucher.max_uses,
        uses_count: voucher.uses_count,
        initial_value: voucher.initial_value,
        remaining_balance: voucher.remaining_balance,
        balance_before,
        balance_after,
        estimated_discount,
        gross_subtotal,
        net_total,
        expires_at: voucher.expires_at,
    })
}

pub async fn redeem_voucher_on_booking(
    pool: &DbPool,
    actor_id: i64,
    input: RedeemBookingVoucherInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<RedeemBookingVoucherResponse, ApiError> {
    use sqlx::Row;
    if input.booking_id <= 0 {
        return Err(ApiError::BadRequest("Invalid booking_id".to_string()));
    }
    let normalized_code = input
        .code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validation::normalize_voucher_code)
        .transpose()?;
    if normalized_code.is_none() && input.voucher_id.is_none_or(|id| id <= 0) {
        return Err(ApiError::BadRequest(
            "Either code or a valid voucher_id is required".to_string(),
        ));
    }
    let requested_amount = input
        .amount
        .map(|v| validation::decimal_from_f64(v, "amount"))
        .transpose()?;
    if requested_amount.is_some_and(|a| a <= Decimal::ZERO) {
        return Err(ApiError::BadRequest(
            "Redemption amount must be greater than zero".to_string(),
        ));
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let booking = PromotionRepository::lock_booking_for_redeem_tx(&mut tx, input.booking_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))?;
    let booking_status: String = booking.try_get("status").unwrap_or_default();
    if matches!(
        booking_status.as_str(),
        "cancelled" | "voided" | "no_show" | "checked_out"
    ) {
        return Err(ApiError::Conflict(format!(
            "Cannot apply voucher to a booking with status '{booking_status}'"
        )));
    }

    let voucher = if let Some(ref code) = normalized_code {
        PromotionRepository::lock_voucher_by_code_tx(&mut tx, code).await?
    } else {
        PromotionRepository::lock_voucher_by_id_tx(&mut tx, input.voucher_id.unwrap_or_default())
            .await?
    }
    .ok_or_else(|| ApiError::NotFound("Voucher not found".to_string()))?;

    let promotion = PromotionRepository::find_by_id_for_update_tx(&mut tx, voucher.promotion_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Promotion not found".to_string()))?;

    let booking_guest_id: i64 = booking.try_get("guest_id").unwrap_or_default();
    let booking_number: String = booking.try_get("booking_number").unwrap_or_default();
    let room_type_id: i64 = booking.try_get("room_type_id").unwrap_or_default();
    let rate_plan_id: Option<i64> = booking.try_get("rate_plan_id").ok().flatten();
    let booking_channel_id: Option<i64> = booking.try_get("booking_channel_id").ok().flatten();
    let check_in: NaiveDate = booking
        .try_get("check_in_date")
        .map_err(|e| ApiError::Internal(format!("Invalid booking check_in_date: {e}")))?;
    let check_out: NaiveDate = booking
        .try_get("check_out_date")
        .map_err(|e| ApiError::Internal(format!("Invalid booking check_out_date: {e}")))?;
    if check_out <= check_in {
        return Err(ApiError::Conflict(
            "Booking has invalid stay dates".to_string(),
        ));
    }
    let booking_currency: Option<String> = booking.try_get("currency").ok().flatten();
    let booking_subtotal = get_decimal(&booking, "subtotal");
    let booking_discount_before = get_decimal(&booking, "discount_amount");
    let booking_total_before = get_decimal(&booking, "total_amount");

    let mut reasons = check_voucher_state_reasons(&voucher, Some(booking_guest_id));
    let mut stack_reasons =
        check_booking_stacking_conflicts_tx(&mut tx, input.booking_id, voucher.id, &promotion)
            .await?;
    reasons.append(&mut stack_reasons);

    let loyalty_tier_id =
        PromotionRepository::guest_active_loyalty_tier_id(pool, booking_guest_id).await?;
    let today = hotel_today(&mut *tx).await.map_err(ApiError::from)?;
    let ctx = EligibilityContext {
        today,
        check_in_date: check_in,
        check_out_date: check_out,
        room_type_id,
        rate_plan_id,
        booking_channel_id,
        loyalty_tier_id,
        subtotal: booking_subtotal,
        currency: booking_currency.as_deref(),
        check_claim_window: false,
    };
    reasons.extend(evaluate_promotion_rules(&promotion, &ctx));
    if !reasons.is_empty() {
        return Err(ApiError::Conflict(reasons.join("; ")));
    }

    // Build remaining payable nightly breakdown (subtracting any previously
    // applied voucher allocations on this booking so stacked redemptions stay bounded).
    let existing_allocs =
        PromotionRepository::existing_allocations_by_date_tx(&mut tx, input.booking_id).await?;
    let raw_nightly = booking_nightly_gross(&booking, check_in, check_out);
    let mut payable_dates: Vec<NaiveDate> = Vec::with_capacity(raw_nightly.len());
    let mut payable_amounts: Vec<Decimal> = Vec::with_capacity(raw_nightly.len());
    for (date, gross) in &raw_nightly {
        let already = existing_allocs.get(date).copied().unwrap_or(Decimal::ZERO);
        payable_dates.push(*date);
        payable_amounts.push((*gross - already).max(Decimal::ZERO));
    }
    let payable_sum: Decimal = payable_amounts.iter().copied().sum();
    let max_remaining_payable = (booking_subtotal - booking_discount_before).max(Decimal::ZERO);
    if payable_sum > max_remaining_payable && !payable_amounts.is_empty() {
        let n = payable_amounts.len() as i64;
        let per_night = (max_remaining_payable / Decimal::from(n)).round_dp(2);
        payable_amounts.fill(per_night);
        let diff = max_remaining_payable - (per_night * Decimal::from(n));
        if let Some(last) = payable_amounts.last_mut() {
            *last += diff;
        }
    }
    if payable_amounts.is_empty() {
        return Err(ApiError::Conflict(
            "Booking has no stay nights to discount".to_string(),
        ));
    }

    let is_stored_value = matches!(voucher.voucher_kind.as_str(), "gift_card" | "stored_value");
    let (discount_spec, redemption_discount_type, redemption_discount_value, balance_before) =
        if is_stored_value {
            let bal = voucher
                .remaining_balance
                .map(decimal_from_f64_lossless)
                .unwrap_or(Decimal::ZERO);
            if bal <= Decimal::ZERO {
                return Err(ApiError::Conflict(
                    "Stored-value voucher has zero remaining balance".to_string(),
                ));
            }
            if let Some(req) = requested_amount
                && req > bal
            {
                return Err(ApiError::Conflict(
                    "Requested amount exceeds remaining voucher balance".to_string(),
                ));
            }
            let target_amount = requested_amount.unwrap_or(bal).min(bal);
            (
                PromotionDiscount::fixed(target_amount, None),
                "fixed_amount".to_string(),
                target_amount,
                Some(bal),
            )
        } else {
            if requested_amount.is_some() {
                return Err(ApiError::BadRequest(
                    "Partial amount is only supported for gift_card or stored_value vouchers"
                        .to_string(),
                ));
            }
            (
                promotion_discount_from_model(&promotion)?,
                promotion.discount_type.clone(),
                decimal_from_f64_lossless(promotion.discount_value),
                None,
            )
        };

    let pricing = calculate_promotion_pricing(&payable_amounts, discount_spec, 2)
        .map_err(|e| ApiError::Internal(format!("Voucher pricing calculation failed: {e}")))?;

    let final_discount_value = if is_stored_value {
        pricing.discount
    } else {
        redemption_discount_value
    };
    let balance_after = balance_before.map(|b| (b - pricing.discount).max(Decimal::ZERO));

    let allocations: Vec<(NaiveDate, Decimal, Decimal, Decimal)> = payable_dates
        .into_iter()
        .zip(pricing.nights.iter())
        .map(|(date, n)| (date, n.gross, n.discount, n.net))
        .collect();

    let redemption_id = PromotionRepository::insert_redemption_and_allocations_tx(
        &mut tx,
        voucher.id,
        promotion.id,
        input.booking_id,
        booking_guest_id,
        pricing.gross,
        &redemption_discount_type,
        final_discount_value,
        pricing.discount,
        pricing.net,
        balance_before,
        balance_after,
        actor_id,
        &allocations,
    )
    .await?;

    let new_uses_count = voucher.uses_count + 1;
    let exhausted =
        new_uses_count >= voucher.max_uses || balance_after.is_some_and(|bal| bal <= Decimal::ZERO);
    let new_voucher_status = if exhausted { "redeemed" } else { "available" };
    PromotionRepository::update_voucher_after_redemption_tx(
        &mut tx,
        voucher.id,
        new_voucher_status,
        new_uses_count,
        balance_after,
        exhausted,
    )
    .await?;

    let new_booking_discount = booking_discount_before + pricing.discount;
    let new_booking_total = (booking_total_before - pricing.discount).max(Decimal::ZERO);
    PromotionRepository::update_booking_after_redemption_tx(
        &mut tx,
        input.booking_id,
        new_booking_discount,
        new_booking_total,
    )
    .await?;

    let promotion_auto_paused =
        PromotionRepository::record_budget_spend_tx(&mut tx, promotion.id, pricing.discount)
            .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "voucher.redeemed",
            resource_type: "voucher",
            resource_id: Some(voucher.id),
            details: Some(json!({
                "redemption_id": redemption_id,
                "promotion_id": promotion.id,
                "booking_id": input.booking_id,
                "booking_number": booking_number,
                "discount_amount": decimal_to_f64(pricing.discount),
                "balance_before": balance_before.map(decimal_to_f64),
                "balance_after": balance_after.map(decimal_to_f64),
                "new_status": new_voucher_status,
                "promotion_auto_paused": promotion_auto_paused,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;

    let updated_voucher = PromotionRepository::find_voucher_admin(pool, voucher.id)
        .await?
        .ok_or_else(|| ApiError::Internal("Redeemed voucher was not found".to_string()))?;

    Ok(RedeemBookingVoucherResponse {
        redemption_id,
        voucher: updated_voucher,
        booking_id: input.booking_id,
        booking_number,
        gross_subtotal: decimal_to_f64(pricing.gross),
        discount_amount: decimal_to_f64(pricing.discount),
        net_total: decimal_to_f64(pricing.net),
        balance_before: balance_before.map(decimal_to_f64),
        balance_after: balance_after.map(decimal_to_f64),
        booking_discount_amount: decimal_to_f64(new_booking_discount),
        booking_total_amount: decimal_to_f64(new_booking_total),
        promotion_auto_paused,
    })
}

pub async fn reveal_admin_voucher(
    pool: &DbPool,
    actor_id: i64,
    voucher_id: i64,
    input: Option<VoucherRevealInput>,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Voucher, ApiError> {
    let reason = input
        .and_then(|i| i.reason)
        .map(|r| validation::sanitize_optional_reason(Some(r)))
        .transpose()?
        .flatten();
    let voucher = PromotionRepository::find_voucher_with_code_admin(pool, voucher_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Voucher not found".to_string()))?;

    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_id),
            action: "voucher.revealed",
            resource_type: "voucher",
            resource_id: Some(voucher_id),
            details: Some(json!({
                "promotion_id": voucher.promotion_id,
                "code_masked": voucher.code_masked,
                "reason": reason,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;

    Ok(voucher)
}

pub async fn export_admin_vouchers_csv(
    pool: &DbPool,
    actor_id: i64,
    query: PromotionListQuery,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<String, ApiError> {
    let status = normalized_voucher_status_filter(query.status)?;
    let search = normalized_filter(query.search);
    let promotion_id = query.promotion_id.filter(|id| *id > 0);
    let batch_id = query.batch_id.filter(|id| *id > 0);
    let voucher_kind = normalized_filter(query.voucher_kind)
        .map(|k| validation::validate_voucher_kind(&k))
        .transpose()?;

    let (total, items) = PromotionRepository::list_admin_vouchers_filtered(
        pool,
        status.as_deref(),
        search.as_deref(),
        promotion_id,
        batch_id,
        voucher_kind.as_deref(),
        None,
        None,
    )
    .await?;

    let mut csv = String::from(
        "id,code_masked,promotion_id,promotion_name,promotion_slug,batch_id,voucher_kind,status,source,guest_id,guest_name,initial_value,remaining_balance,currency,uses_count,max_uses,expires_at,claimed_at,redeemed_at,revoked_at,revocation_reason,created_at\n",
    );
    for v in &items {
        let cells = [
            v.id.to_string(),
            v.code_masked.clone(),
            v.promotion_id.to_string(),
            v.promotion_name.clone(),
            v.promotion_slug.clone(),
            v.batch_id.map(|id| id.to_string()).unwrap_or_default(),
            v.voucher_kind.clone(),
            v.status.clone(),
            v.source.clone(),
            v.guest_id.map(|id| id.to_string()).unwrap_or_default(),
            v.guest_name.clone().unwrap_or_default(),
            v.initial_value
                .map(|val| format!("{val:.2}"))
                .unwrap_or_default(),
            v.remaining_balance
                .map(|val| format!("{val:.2}"))
                .unwrap_or_default(),
            v.currency.clone().unwrap_or_default(),
            v.uses_count.to_string(),
            v.max_uses.to_string(),
            v.expires_at.map(|dt| dt.to_rfc3339()).unwrap_or_default(),
            v.claimed_at.map(|dt| dt.to_rfc3339()).unwrap_or_default(),
            v.redeemed_at.map(|dt| dt.to_rfc3339()).unwrap_or_default(),
            v.revoked_at.map(|dt| dt.to_rfc3339()).unwrap_or_default(),
            v.revocation_reason.clone().unwrap_or_default(),
            v.created_at.to_rfc3339(),
        ];
        let escaped = cells
            .iter()
            .map(|c| csv_cell(c))
            .collect::<Vec<_>>()
            .join(",");
        csv.push_str(&escaped);
        csv.push('\n');
    }

    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_id),
            action: "voucher.exported",
            resource_type: "voucher",
            resource_id: promotion_id,
            details: Some(json!({
                "format": "csv",
                "status": status,
                "promotion_id": promotion_id,
                "batch_id": batch_id,
                "voucher_kind": voucher_kind,
                "exported_count": total,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;

    Ok(csv)
}

pub async fn update_admin_voucher_expiry(
    pool: &DbPool,
    actor_id: i64,
    voucher_id: i64,
    input: VoucherUpdateExpiryInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<Voucher, ApiError> {
    if input
        .expires_at
        .is_some_and(|expires_at| expires_at <= Utc::now())
    {
        return Err(ApiError::BadRequest(
            "Voucher expiry must be in the future".to_string(),
        ));
    }
    let reason = validation::sanitize_optional_reason(input.reason)?;
    let existing = PromotionRepository::find_voucher_admin(pool, voucher_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Voucher not found".to_string()))?;
    if existing.status != "available" {
        return Err(ApiError::Conflict(
            "Only available vouchers can update expiry".to_string(),
        ));
    }
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if PromotionRepository::update_voucher_expiry_tx(&mut tx, voucher_id, input.expires_at)
        .await?
        .is_none()
    {
        return Err(ApiError::Conflict(
            "This voucher changed. Refresh it before updating expiry.".to_string(),
        ));
    }
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "voucher.expiry_updated",
            resource_type: "voucher",
            resource_id: Some(voucher_id),
            details: Some(json!({
                "previous_expires_at": existing.expires_at,
                "new_expires_at": input.expires_at,
                "reason": reason,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    PromotionRepository::find_voucher_admin(pool, voucher_id)
        .await?
        .ok_or_else(|| ApiError::Internal("Updated voucher was not found".to_string()))
}

pub async fn bulk_revoke_vouchers(
    pool: &DbPool,
    actor_id: i64,
    input: BulkRevokeVouchersInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<BulkVoucherActionResponse, ApiError> {
    let ids = validation::validate_bulk_voucher_ids(input.voucher_ids)?;
    let reason = validation::sanitize_optional_reason(input.reason)?;
    let requested_count = ids.len() as i64;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let updated_ids =
        PromotionRepository::bulk_revoke_vouchers_tx(&mut tx, actor_id, &ids, reason.as_deref())
            .await?;
    let updated_count = updated_ids.len() as i64;
    let skipped_count = requested_count - updated_count;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "voucher.bulk_revoked",
            resource_type: "voucher",
            resource_id: None,
            details: Some(json!({
                "requested_count": requested_count,
                "updated_count": updated_count,
                "updated_ids": updated_ids,
                "reason": reason,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Ok(BulkVoucherActionResponse {
        requested_count,
        updated_count,
        skipped_count,
        updated_ids,
    })
}

pub async fn bulk_extend_vouchers(
    pool: &DbPool,
    actor_id: i64,
    input: BulkExtendVouchersInput,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<BulkVoucherActionResponse, ApiError> {
    let ids = validation::validate_bulk_voucher_ids(input.voucher_ids)?;
    match (input.expires_at, input.extend_days) {
        (Some(dt), None) => {
            if dt <= Utc::now() {
                return Err(ApiError::BadRequest(
                    "Voucher expiry must be in the future".to_string(),
                ));
            }
        }
        (None, Some(days)) => {
            if !(1..=3650).contains(&days) {
                return Err(ApiError::BadRequest(
                    "extend_days must be between 1 and 3650".to_string(),
                ));
            }
        }
        _ => {
            return Err(ApiError::BadRequest(
                "Provide either expires_at or extend_days (not both)".to_string(),
            ));
        }
    }
    let requested_count = ids.len() as i64;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let updated_ids = PromotionRepository::bulk_extend_vouchers_tx(
        &mut tx,
        &ids,
        input.expires_at,
        input.extend_days,
    )
    .await?;
    let updated_count = updated_ids.len() as i64;
    let skipped_count = requested_count - updated_count;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_id),
            action: "voucher.bulk_extended",
            resource_type: "voucher",
            resource_id: None,
            details: Some(json!({
                "requested_count": requested_count,
                "updated_count": updated_count,
                "updated_ids": updated_ids,
                "expires_at": input.expires_at,
                "extend_days": input.extend_days,
            })),
            ip_address,
            user_agent,
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Ok(BulkVoucherActionResponse {
        requested_count,
        updated_count,
        skipped_count,
        updated_ids,
    })
}

#[cfg(test)]
mod tests {
    use super::normalized_voucher_status_filter;

    #[test]
    fn voucher_status_filter_accepts_query_aliases() {
        assert_eq!(
            normalized_voucher_status_filter(Some("expired".to_string())).unwrap(),
            Some("expired".to_string())
        );
        assert_eq!(
            normalized_voucher_status_filter(Some("Expiring_Soon".to_string())).unwrap(),
            Some("expiring_soon".to_string())
        );
        assert_eq!(
            normalized_voucher_status_filter(Some("expiring-soon".to_string())).unwrap(),
            Some("expiring_soon".to_string())
        );
        assert_eq!(
            normalized_voucher_status_filter(Some(" Expiring soon ".to_string())).unwrap(),
            Some("expiring_soon".to_string())
        );
    }

    #[test]
    fn voucher_status_filter_normalizes_persisted_statuses() {
        assert_eq!(
            normalized_voucher_status_filter(Some(" Available ".to_string())).unwrap(),
            Some("available".to_string())
        );
    }

    #[test]
    fn voucher_status_filter_rejects_non_voucher_statuses() {
        assert!(normalized_voucher_status_filter(Some("paused".to_string())).is_err());
        assert!(normalized_voucher_status_filter(Some("archived".to_string())).is_err());
    }

    #[test]
    fn voucher_status_filter_passes_through_empty() {
        assert_eq!(normalized_voucher_status_filter(None).unwrap(), None);
        assert_eq!(
            normalized_voucher_status_filter(Some("   ".to_string())).unwrap(),
            None
        );
    }
}
