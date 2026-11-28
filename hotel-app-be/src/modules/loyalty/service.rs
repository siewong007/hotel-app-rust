use super::models::*;
use super::repository::{LoyaltyRepository, NewTransaction};
use super::validation;
use crate::core::db::{DbPool, DbTransaction, hotel_today};
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::modules::promotions::repository::PromotionRepository;
use crate::services::audit::AuditLog;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use uuid::Uuid;
use validator::Validate;

/// System-managed loyalty reward that issues a voucher immediately after points are redeemed.
const JULY_DELUXE_VOUCHER_REWARD_NAME: &str = "July Deluxe Room 20% Voucher";
const JULY_DELUXE_PROMOTION_SLUG: &str = "july-deluxe-20-loyalty";
const JULY_DELUXE_VOUCHER_TERMS: &str = "The voucher is issued immediately, may be used once, and is valid only for a Deluxe Room stay in July 2026.";

fn generate_voucher_code() -> String {
    let random = Uuid::new_v4().simple().to_string().to_ascii_uppercase();
    format!("VCH{}", &random[..20])
}

pub async fn resolve_user_guest(
    pool: &DbPool,
    user_id: i64,
) -> Result<LoyaltyGuestProfile, ApiError> {
    LoyaltyRepository::find_guest_for_user(pool, user_id)
        .await?
        .ok_or_else(|| {
            ApiError::NotFound("No guest profile is linked to the current account.".to_string())
        })
}

pub async fn me(pool: &DbPool, user_id: i64) -> Result<LoyaltyMeResponse, ApiError> {
    let profile = resolve_user_guest(pool, user_id).await?;
    let member = LoyaltyRepository::member_by_guest(pool, profile.guest_id).await?;

    if let Some(member) = member {
        let tier_progress = tier_progress(pool, &member).await?;
        let recent_activity =
            LoyaltyRepository::transactions_for_member(pool, member.id, 20).await?;
        let redemptions = LoyaltyRepository::redemptions_for_member(pool, member.id).await?;
        Ok(LoyaltyMeResponse {
            enrolled: true,
            profile,
            member: Some(member),
            tier_progress: Some(tier_progress),
            recent_activity,
            redemptions,
        })
    } else {
        Ok(LoyaltyMeResponse {
            enrolled: false,
            profile,
            member: None,
            tier_progress: None,
            recent_activity: vec![],
            redemptions: vec![],
        })
    }
}

pub async fn enroll(pool: &DbPool, user_id: i64) -> Result<LoyaltyEnrollmentResponse, ApiError> {
    let profile = resolve_user_guest(pool, user_id).await?;
    if LoyaltyRepository::member_by_guest(pool, profile.guest_id)
        .await?
        .is_some()
    {
        return Err(ApiError::Conflict(
            "This guest is already enrolled in the loyalty program.".to_string(),
        ));
    }

    let default_tier_id = LoyaltyRepository::default_tier_id(pool).await?;
    let member_number = format!("LP{:08}", profile.guest_id);
    let member =
        LoyaltyRepository::create_member(pool, profile.guest_id, &member_number, default_tier_id)
            .await?;
    let tier_progress = tier_progress(pool, &member).await?;
    Ok(LoyaltyEnrollmentResponse {
        member,
        tier_progress,
    })
}

pub async fn ensure_member_for_guest(
    pool: &DbPool,
    guest_id: i64,
) -> Result<LoyaltyMemberSummary, ApiError> {
    if let Some(member) = LoyaltyRepository::member_by_guest(pool, guest_id).await? {
        return Ok(member);
    }

    let default_tier_id = LoyaltyRepository::default_tier_id(pool).await?;
    let member_number = format!("LP{:08}", guest_id);
    LoyaltyRepository::create_member(pool, guest_id, &member_number, default_tier_id).await
}

pub async fn activity(pool: &DbPool, user_id: i64) -> Result<Vec<LoyaltyTransaction>, ApiError> {
    let profile = resolve_user_guest(pool, user_id).await?;
    let member = active_member_for_guest(pool, profile.guest_id).await?;
    LoyaltyRepository::transactions_for_member(pool, member.id, 100).await
}

pub async fn rewards(
    pool: &DbPool,
    user_id: Option<i64>,
    query: LoyaltyRewardQuery,
) -> Result<Vec<LoyaltyReward>, ApiError> {
    let rewards = LoyaltyRepository::list_rewards(pool, &query).await?;
    let Some(user_id) = user_id else {
        return Ok(rewards);
    };
    let Ok(profile) = resolve_user_guest(pool, user_id).await else {
        return Ok(rewards);
    };
    let Some(member) = LoyaltyRepository::member_by_guest(pool, profile.guest_id).await? else {
        return Ok(rewards);
    };

    let tier_orders: std::collections::HashMap<i64, i32> = LoyaltyRepository::list_tiers(pool)
        .await?
        .into_iter()
        .map(|tier| (tier.id, tier.sort_order))
        .collect();
    let member_sort = tier_orders.get(&member.tier_id).copied();

    Ok(rewards
        .into_iter()
        .filter(|reward| {
            reward.minimum_tier_id.is_none_or(|tier_id| {
                matches!(
                    (tier_orders.get(&tier_id).copied(), member_sort),
                    (Some(required_order), Some(current_order)) if required_order <= current_order
                )
            })
        })
        .collect())
}

async fn ensure_member_meets_tier<'e, E>(
    executor: E,
    minimum_tier_id: Option<i64>,
    member_tier_id: i64,
) -> Result<(), ApiError>
where
    E: sqlx::PgExecutor<'e>,
{
    let Some(required_tier_id) = minimum_tier_id else {
        return Ok(());
    };
    if required_tier_id == member_tier_id {
        return Ok(());
    }
    let (required_order, member_order): (Option<i32>, Option<i32>) = sqlx::query_as(
        "SELECT \
            (SELECT sort_order FROM loyalty_tiers WHERE id = $1), \
            (SELECT sort_order FROM loyalty_tiers WHERE id = $2)",
    )
    .bind(required_tier_id)
    .bind(member_tier_id)
    .fetch_one(executor)
    .await
    .map_err(ApiError::from)?;
    match (required_order, member_order) {
        (Some(required), Some(current)) if required <= current => Ok(()),
        _ => Err(ApiError::BadRequest(
            "This reward requires a higher loyalty tier.".to_string(),
        )),
    }
}

pub async fn redeem_reward(
    pool: &DbPool,
    user_id: i64,
    reward_id: i64,
    input: RedeemRewardInput,
) -> Result<LoyaltyRedemption, ApiError> {
    let profile = resolve_user_guest(pool, user_id).await?;
    redeem_reward_for_guest(pool, profile.guest_id, Some(user_id), reward_id, input).await
}

/// Redeem a reward from a guest-authenticated surface, such as the guest portal.
/// The caller has already resolved and authenticated the guest session.
pub async fn redeem_reward_for_guest(
    pool: &DbPool,
    guest_id: i64,
    actor_user_id: Option<i64>,
    reward_id: i64,
    input: RedeemRewardInput,
) -> Result<LoyaltyRedemption, ApiError> {
    input
        .validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let member = active_member_for_guest(pool, guest_id).await?;
    ensure_member_can_redeem(&member)?;
    if let Some(booking_id) = input.booking_id
        && !LoyaltyRepository::booking_belongs_to_guest(pool, booking_id, guest_id).await?
    {
        return Err(ApiError::BadRequest(
            "Selected booking does not belong to this guest.".to_string(),
        ));
    }

    let reward = LoyaltyRepository::find_reward(pool, reward_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Reward not found.".to_string()))?;
    // Reward validity windows are hotel-local business dates, so compare
    // against the database's CURRENT_DATE rather than the server UTC date.
    let today = hotel_today(pool).await.map_err(ApiError::from)?;
    validate_reward_redeemable(&reward, today)?;
    ensure_member_meets_tier(pool, reward.minimum_tier_id, member.tier_id).await?;
    if member.available_points < reward.points_cost {
        return Err(ApiError::BadRequest(format!(
            "Insufficient points. Required: {}, available: {}.",
            reward.points_cost, member.available_points
        )));
    }

    let rules = LoyaltyRepository::get_rules(pool).await?;
    let july_deluxe_promotion_id = if reward.name == JULY_DELUXE_VOUCHER_REWARD_NAME
        && reward.category == "discount"
        && reward.points_cost == 2_000
        && reward.terms_conditions.as_deref() == Some(JULY_DELUXE_VOUCHER_TERMS)
    {
        let promotion = PromotionRepository::find_by_slug(pool, JULY_DELUXE_PROMOTION_SLUG)
            .await?
            .ok_or_else(|| {
                ApiError::Internal("July Deluxe voucher promotion is not configured.".to_string())
            })?;
        if promotion.status != "published" {
            return Err(ApiError::Conflict(
                "The July Deluxe voucher is not currently available.".to_string(),
            ));
        }
        if PromotionRepository::guest_has_voucher(pool, promotion.id, guest_id).await? {
            return Err(ApiError::Conflict(
                "You have already claimed the July Deluxe voucher.".to_string(),
            ));
        }
        Some(promotion.id)
    } else {
        None
    };
    // This campaign is fulfilled by a voucher in the same transaction, so it
    // must not be delayed by the program-wide manual-review setting.
    let requires_approval = july_deluxe_promotion_id.is_none()
        && (reward.requires_approval || rules.redemption_approval_required);
    let status = if requires_approval {
        "pending"
    } else {
        "approved"
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let locked_member = LoyaltyRepository::lock_member_account_tx(&mut tx, member.id).await?;
    ensure_member_can_redeem(&locked_member)?;
    let locked_reward = LoyaltyRepository::find_reward_for_update_tx(&mut tx, reward.id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Reward not found.".to_string()))?;
    validate_reward_redeemable(&locked_reward, today)?;
    ensure_member_meets_tier(
        &mut *tx,
        locked_reward.minimum_tier_id,
        locked_member.tier_id,
    )
    .await?;
    if locked_member.available_points < locked_reward.points_cost {
        return Err(ApiError::BadRequest(format!(
            "Insufficient points. Required: {}, available: {}.",
            locked_reward.points_cost, locked_member.available_points
        )));
    }
    if locked_reward.inventory_count.is_some() {
        LoyaltyRepository::decrement_reward_inventory(&mut tx, locked_reward.id).await?;
    }

    let transaction = LoyaltyRepository::insert_transaction(
        &mut tx,
        NewTransaction {
            member_id: locked_member.id,
            account_id: locked_member.account_id,
            transaction_type: "redeemed",
            points_delta: -locked_reward.points_cost,
            available_delta: -locked_reward.points_cost,
            source_type: Some("reward"),
            source_id: Some(locked_reward.id),
            booking_id: input.booking_id,
            payment_id: None,
            invoice_id: None,
            related_transaction_id: None,
            description: Some(&format!("Redeemed reward: {}", locked_reward.name)),
            metadata: Some(serde_json::json!({
                "reward_name": locked_reward.name,
                "requires_approval": requires_approval,
            })),
            actor_user_id,
        },
    )
    .await?;

    let redemption_id = LoyaltyRepository::insert_redemption(
        &mut tx,
        locked_member.id,
        locked_reward.id,
        transaction.id,
        locked_reward.points_cost,
        status,
        input.notes.as_deref(),
    )
    .await?;
    if let Some(promotion_id) = july_deluxe_promotion_id {
        let voucher_id = PromotionRepository::insert_voucher_if_new(
            &mut tx,
            promotion_id,
            guest_id,
            &generate_voucher_code(),
            // Voucher provenance is intentionally constrained to guest_claim or
            // admin_issue in the database. This redemption is a
            // guest-initiated claim; using a longer ad-hoc value also exceeds
            // PostgreSQL's VARCHAR(16) column.
            "guest_claim",
            None,
            None,
        )
        .await?;
        if voucher_id.is_none()
            || !PromotionRepository::reserve_claim_capacity(&mut tx, promotion_id).await?
        {
            return Err(ApiError::Conflict(
                "The July Deluxe voucher is no longer available.".to_string(),
            ));
        }
    }
    tx.commit().await.map_err(ApiError::from)?;

    LoyaltyRepository::find_redemption(pool, redemption_id)
        .await?
        .ok_or_else(|| ApiError::Internal("Created redemption was not found.".to_string()))
}

pub async fn admin_members(
    pool: &DbPool,
    query: LoyaltyMemberQuery,
) -> Result<Vec<LoyaltyMemberSummary>, ApiError> {
    if let Some(status) = query.status.as_deref()
        && !status.trim().is_empty()
    {
        validation::validate_membership_status(status)?;
    }
    LoyaltyRepository::list_members(pool, &query).await
}

pub async fn admin_member_detail(
    pool: &DbPool,
    member_id: i64,
) -> Result<LoyaltyMemberDetail, ApiError> {
    let member = LoyaltyRepository::member_by_id(pool, member_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Loyalty member not found.".to_string()))?;
    let tier_progress = tier_progress(pool, &member).await?;
    let recent_activity = LoyaltyRepository::transactions_for_member(pool, member.id, 100).await?;
    let redemptions = LoyaltyRepository::redemptions_for_member(pool, member.id).await?;
    Ok(LoyaltyMemberDetail {
        member,
        tier_progress,
        recent_activity,
        redemptions,
    })
}

pub async fn manual_adjustment(
    pool: &DbPool,
    actor_user_id: i64,
    member_id: i64,
    input: ManualAdjustmentInput,
) -> Result<LoyaltyTransaction, ApiError> {
    input
        .validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    validation::validate_transaction_type("adjusted")?;
    if input.points_delta == 0 {
        return Err(ApiError::BadRequest(
            "Adjustment points cannot be zero.".to_string(),
        ));
    }
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let member = LoyaltyRepository::lock_member_account_tx(&mut tx, member_id).await?;
    let projected_balance = i64::from(member.available_points) + i64::from(input.points_delta);
    if projected_balance < i64::from(i32::MIN) || projected_balance > i64::from(i32::MAX) {
        return Err(ApiError::BadRequest(
            "Adjustment would overflow loyalty points balance.".to_string(),
        ));
    }
    if input.points_delta < 0
        && !input.allow_negative_balance.unwrap_or(false)
        && projected_balance < 0
    {
        return Err(ApiError::BadRequest(
            "Negative adjustment cannot exceed available balance.".to_string(),
        ));
    }

    let transaction = LoyaltyRepository::insert_transaction(
        &mut tx,
        NewTransaction {
            member_id: member.id,
            account_id: member.account_id,
            transaction_type: "adjusted",
            points_delta: input.points_delta,
            available_delta: input.points_delta,
            source_type: Some("manual_adjustment"),
            source_id: Some(actor_user_id),
            booking_id: None,
            payment_id: None,
            invoice_id: None,
            related_transaction_id: None,
            description: Some(&input.reason),
            metadata: Some(serde_json::json!({
                "reason": input.reason,
                "allow_negative_balance": input.allow_negative_balance.unwrap_or(false),
            })),
            actor_user_id: Some(actor_user_id),
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "loyalty.manual_adjustment",
            resource_type: "loyalty_member",
            resource_id: Some(member_id),
            details: Some(serde_json::json!({
                "transaction_id": transaction.id,
                "points_delta": input.points_delta,
                "balance_after": transaction.balance_after,
                "allow_negative_balance": input.allow_negative_balance.unwrap_or(false),
                "reason": input.reason,
            })),
            ..Default::default()
        },
    )
    .await;
    Ok(transaction)
}

pub async fn gift_points(
    pool: &DbPool,
    actor_user_id: i64,
    member_id: i64,
    input: GiftPointsInput,
) -> Result<LoyaltyTransaction, ApiError> {
    input
        .validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let reason = input.reason.trim();
    if reason.len() < 5 {
        return Err(ApiError::BadRequest(
            "Gift reason must contain at least 5 non-whitespace characters.".to_string(),
        ));
    }

    validation::validate_transaction_type("adjusted")?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let member = LoyaltyRepository::lock_member_account_tx(&mut tx, member_id).await?;
    let transaction = LoyaltyRepository::insert_transaction(
        &mut tx,
        NewTransaction {
            member_id: member.id,
            account_id: member.account_id,
            transaction_type: "adjusted",
            points_delta: input.points,
            available_delta: input.points,
            source_type: Some("admin_gift"),
            source_id: Some(actor_user_id),
            booking_id: None,
            payment_id: None,
            invoice_id: None,
            related_transaction_id: None,
            description: Some(reason),
            metadata: Some(serde_json::json!({
                "reason": reason,
                "gifted_by_user_id": actor_user_id,
            })),
            actor_user_id: Some(actor_user_id),
        },
    )
    .await?;
    LoyaltyRepository::add_lifetime_points(&mut tx, member.account_id, input.points).await?;
    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "loyalty_gift",
            resource_type: "loyalty_member",
            resource_id: Some(member.id),
            details: Some(serde_json::json!({
                "guest_id": member.guest_id,
                "points": input.points,
                "reason": reason,
                "transaction_id": transaction.id,
            })),
            ..Default::default()
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;
    Ok(transaction)
}

pub async fn get_rules(pool: &DbPool) -> Result<LoyaltyProgramRules, ApiError> {
    LoyaltyRepository::get_rules(pool).await
}

pub async fn update_rules(
    pool: &DbPool,
    input: LoyaltyRulesInput,
) -> Result<LoyaltyProgramRules, ApiError> {
    input
        .validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    validation::validate_rules(&input)?;
    LoyaltyRepository::update_rules(pool, &input).await
}

pub async fn create_reward(pool: &DbPool, input: RewardInput) -> Result<LoyaltyReward, ApiError> {
    input
        .validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    validation::validate_reward_input(&input)?;
    LoyaltyRepository::create_reward(pool, &input).await
}

pub async fn update_reward(
    pool: &DbPool,
    reward_id: i64,
    input: RewardUpdateInput,
) -> Result<LoyaltyReward, ApiError> {
    input
        .validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    validation::validate_reward_update(&input)?;
    let existing = LoyaltyRepository::find_reward(pool, reward_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Reward not found.".to_string()))?;
    let merged_from = input.valid_from.or(existing.valid_from);
    let merged_to = input.valid_to.or(existing.valid_to);
    if let (Some(start), Some(end)) = (merged_from, merged_to)
        && end < start
    {
        return Err(ApiError::BadRequest(
            "Reward valid-to date cannot be before valid-from date".to_string(),
        ));
    }
    LoyaltyRepository::update_reward(pool, reward_id, &input, &existing).await
}

pub async fn redemptions(
    pool: &DbPool,
    query: LoyaltyRedemptionQuery,
) -> Result<Vec<LoyaltyRedemption>, ApiError> {
    if let Some(status) = query.status.as_deref()
        && !status.trim().is_empty()
    {
        validation::validate_redemption_status(status)?;
    }
    LoyaltyRepository::list_redemptions(pool, &query).await
}

pub async fn approve_redemption(
    pool: &DbPool,
    actor_user_id: i64,
    redemption_id: i64,
) -> Result<LoyaltyRedemption, ApiError> {
    let existing = LoyaltyRepository::find_redemption(pool, redemption_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Redemption not found.".to_string()))?;
    if existing.status != "pending" {
        return Err(ApiError::BadRequest(
            "Only pending redemptions can be approved.".to_string(),
        ));
    }
    let approved =
        LoyaltyRepository::approve_redemption(pool, redemption_id, actor_user_id).await?;
    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "loyalty.redemption_approved",
            resource_type: "loyalty_redemption",
            resource_id: Some(redemption_id),
            details: Some(serde_json::json!({
                "member_id": approved.member_id,
                "reward_id": approved.reward_id,
                "points_spent": approved.points_spent,
            })),
            ..Default::default()
        },
    )
    .await;
    Ok(approved)
}

pub async fn reject_redemption(
    pool: &DbPool,
    actor_user_id: i64,
    redemption_id: i64,
    input: RejectRedemptionInput,
) -> Result<LoyaltyRedemption, ApiError> {
    input
        .validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let existing = LoyaltyRepository::find_redemption(pool, redemption_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Redemption not found.".to_string()))?;
    if existing.status != "pending" {
        return Err(ApiError::BadRequest(
            "Only pending redemptions can be rejected.".to_string(),
        ));
    }
    let transaction_id = existing
        .transaction_id
        .ok_or_else(|| ApiError::Internal("Redemption has no points transaction.".to_string()))?;
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let member = LoyaltyRepository::lock_member_account_tx(&mut tx, existing.member_id).await?;
    LoyaltyRepository::reject_redemption_status(
        &mut tx,
        redemption_id,
        actor_user_id,
        &input.reason,
    )
    .await?;
    LoyaltyRepository::increment_reward_inventory(&mut tx, existing.reward_id).await?;
    LoyaltyRepository::insert_transaction(
        &mut tx,
        NewTransaction {
            member_id: member.id,
            account_id: member.account_id,
            transaction_type: "reversed",
            points_delta: existing.points_spent,
            available_delta: existing.points_spent,
            source_type: Some("redemption_rejection"),
            source_id: Some(redemption_id),
            booking_id: None,
            payment_id: None,
            invoice_id: None,
            related_transaction_id: Some(transaction_id),
            description: Some(&format!("Rejected redemption: {}", input.reason)),
            metadata: Some(serde_json::json!({ "reason": input.reason })),
            actor_user_id: Some(actor_user_id),
        },
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    let rejected = LoyaltyRepository::find_redemption(pool, redemption_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Redemption not found.".to_string()))?;
    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "loyalty.redemption_rejected",
            resource_type: "loyalty_redemption",
            resource_id: Some(redemption_id),
            details: Some(serde_json::json!({
                "member_id": rejected.member_id,
                "reward_id": rejected.reward_id,
                "points_refunded": rejected.points_spent,
                "reason": input.reason,
            })),
            ..Default::default()
        },
    )
    .await;
    Ok(rejected)
}

pub async fn award_eligible_booking_points(
    pool: &DbPool,
    booking_id: i64,
    payment_id: Option<i64>,
    actor_user_id: Option<i64>,
) -> Result<Vec<LoyaltyAwardResult>, ApiError> {
    let rules = LoyaltyRepository::get_rules(pool).await?;
    if !rules.earning_enabled {
        return Ok(vec![]);
    }

    let candidates =
        LoyaltyRepository::payment_award_candidates(pool, Some(booking_id), payment_id).await?;
    let mut results = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        results.push(award_payment_candidate(pool, &rules, candidate, actor_user_id).await?);
    }
    Ok(results)
}

fn parse_earned_metadata(metadata: Option<&serde_json::Value>) -> (f64, i32) {
    let amount = metadata
        .and_then(|m| m.get("amount"))
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(0.0);
    let nights = metadata
        .and_then(|m| m.get("nights_increment"))
        .and_then(|v| v.as_i64())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|v| *v > 0)
        .unwrap_or(0);
    (amount, nights)
}

async fn apply_transaction_reversal_tx(
    tx: &mut DbTransaction<'_>,
    transaction: &LoyaltyTransaction,
    source_type: &str,
    source_id: i64,
    actor_user_id: Option<i64>,
    reason: &str,
    tier_metric: &str,
) -> Result<LoyaltyTransaction, ApiError> {
    LoyaltyRepository::lock_member_account_tx(tx, transaction.member_id).await?;
    let reversal = LoyaltyRepository::insert_transaction(
        tx,
        NewTransaction {
            member_id: transaction.member_id,
            account_id: transaction.account_id,
            transaction_type: "reversed",
            points_delta: -transaction.points_delta,
            available_delta: -transaction.available_delta,
            source_type: Some(source_type),
            source_id: Some(source_id),
            booking_id: transaction.booking_id,
            payment_id: transaction.payment_id,
            invoice_id: transaction.invoice_id,
            related_transaction_id: Some(transaction.id),
            description: Some(reason),
            metadata: Some(serde_json::json!({ "reason": reason })),
            actor_user_id,
        },
    )
    .await?;

    let (earned_amount, earned_nights) = parse_earned_metadata(transaction.metadata.as_ref());
    LoyaltyRepository::revert_account_earning(
        tx,
        transaction.account_id,
        transaction.points_delta,
        earned_amount,
        earned_nights,
        tier_metric,
    )
    .await?;

    Ok(reversal)
}

pub async fn reverse_payment_points_tx(
    tx: &mut DbTransaction<'_>,
    payment_id: i64,
    actor_user_id: Option<i64>,
    reason: &str,
) -> Result<Vec<LoyaltyTransaction>, ApiError> {
    let transactions =
        LoyaltyRepository::reversible_earned_transactions_for_payment_tx(tx, payment_id).await?;
    if transactions.is_empty() {
        return Ok(Vec::new());
    }
    let tier_metric: String = sqlx::query_scalar(
        "SELECT tier_qualification_metric FROM loyalty_program_rules WHERE id = 1",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::from)?
    .unwrap_or_else(|| "points".to_string());

    let mut reversed = Vec::with_capacity(transactions.len());
    for transaction in &transactions {
        reversed.push(
            apply_transaction_reversal_tx(
                tx,
                transaction,
                "payment_reversal",
                payment_id,
                actor_user_id,
                reason,
                &tier_metric,
            )
            .await?,
        );
    }
    Ok(reversed)
}

pub async fn reverse_booking_points(
    pool: &DbPool,
    booking_id: i64,
    actor_user_id: Option<i64>,
    reason: &str,
) -> Result<Vec<LoyaltyTransaction>, ApiError> {
    let rules = LoyaltyRepository::get_rules(pool).await?;
    let transactions =
        LoyaltyRepository::reversible_earned_transactions_for_booking(pool, booking_id).await?;
    let mut reversed = Vec::with_capacity(transactions.len());
    for transaction in &transactions {
        let mut tx = pool.begin().await.map_err(ApiError::from)?;
        let reversal = apply_transaction_reversal_tx(
            &mut tx,
            transaction,
            "booking_reversal",
            booking_id,
            actor_user_id,
            reason,
            &rules.tier_qualification_metric,
        )
        .await?;
        tx.commit().await.map_err(ApiError::from)?;
        reversed.push(reversal);
    }
    Ok(reversed)
}

async fn active_member_for_guest(
    pool: &DbPool,
    guest_id: i64,
) -> Result<LoyaltyMemberSummary, ApiError> {
    let member = LoyaltyRepository::member_by_guest(pool, guest_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("No loyalty membership found.".to_string()))?;
    if member.status != "active" {
        return Err(ApiError::BadRequest(format!(
            "Loyalty membership is {}.",
            member.status
        )));
    }
    Ok(member)
}

fn ensure_member_can_redeem(member: &LoyaltyMemberSummary) -> Result<(), ApiError> {
    if member.status != "active" {
        return Err(ApiError::BadRequest(
            "Suspended or closed members cannot redeem rewards.".to_string(),
        ));
    }
    Ok(())
}

fn validate_reward_redeemable(
    reward: &LoyaltyReward,
    today: chrono::NaiveDate,
) -> Result<(), ApiError> {
    if !reward.is_active {
        return Err(ApiError::BadRequest("Reward is inactive.".to_string()));
    }
    if reward.inventory_count.is_some_and(|count| count <= 0) {
        return Err(ApiError::BadRequest("Reward is out of stock.".to_string()));
    }
    if reward.valid_from.is_some_and(|start| start > today) {
        return Err(ApiError::BadRequest(
            "Reward is not available yet.".to_string(),
        ));
    }
    if reward.valid_to.is_some_and(|end| end < today) {
        return Err(ApiError::BadRequest("Reward has expired.".to_string()));
    }
    Ok(())
}

async fn award_payment_candidate(
    pool: &DbPool,
    rules: &LoyaltyProgramRules,
    candidate: PaymentAwardCandidate,
    actor_user_id: Option<i64>,
) -> Result<LoyaltyAwardResult, ApiError> {
    if candidate.amount < rules.min_eligible_amount {
        return Ok(LoyaltyAwardResult {
            payment_id: candidate.payment_id,
            member_id: None,
            points_awarded: 0,
            skipped_reason: Some("Payment is below the minimum eligible amount.".to_string()),
        });
    }

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let Some(member) =
        LoyaltyRepository::member_by_guest_for_update_tx(&mut tx, candidate.guest_id).await?
    else {
        return Ok(LoyaltyAwardResult {
            payment_id: candidate.payment_id,
            member_id: None,
            points_awarded: 0,
            skipped_reason: Some("Guest is not enrolled in loyalty.".to_string()),
        });
    };
    if member.status != "active" {
        return Ok(LoyaltyAwardResult {
            payment_id: candidate.payment_id,
            member_id: Some(member.id),
            points_awarded: 0,
            skipped_reason: Some(format!("Member is {}.", member.status)),
        });
    }
    if LoyaltyRepository::has_source_transaction(
        &mut *tx,
        member.id,
        "payment",
        candidate.payment_id,
        "earned",
    )
    .await?
    {
        return Ok(LoyaltyAwardResult {
            payment_id: candidate.payment_id,
            member_id: Some(member.id),
            points_awarded: 0,
            skipped_reason: Some("Points already awarded for this payment.".to_string()),
        });
    }

    let points = Decimal::from_f64_retain(candidate.amount)
        .and_then(|amt| {
            Decimal::from_f64_retain(rules.points_per_currency_unit)
                .map(|rate| (amt * rate).floor())
        })
        .and_then(|d| d.to_i32())
        .unwrap_or(0);
    if points <= 0 {
        return Ok(LoyaltyAwardResult {
            payment_id: candidate.payment_id,
            member_id: Some(member.id),
            points_awarded: 0,
            skipped_reason: Some("Eligible payment produced zero points.".to_string()),
        });
    }

    let prior_booking_awards = LoyaltyRepository::earned_booking_transaction_count(
        &mut *tx,
        member.id,
        candidate.booking_id,
    )
    .await?;
    let nights_increment = if prior_booking_awards == 0 {
        candidate.nights
    } else {
        0
    };

    let metric_value_after = match rules.tier_qualification_metric.as_str() {
        "nights" => (member.qualifying_nights + nights_increment) as f64,
        "spend" => member.qualifying_spend + candidate.amount,
        _ => (member.qualifying_points + points) as f64,
    };
    let new_tier = LoyaltyRepository::best_tier_for_metric_tx(
        &mut *tx,
        &rules.tier_qualification_metric,
        metric_value_after,
    )
    .await?;

    let transaction = LoyaltyRepository::insert_transaction(
        &mut tx,
        NewTransaction {
            member_id: member.id,
            account_id: member.account_id,
            transaction_type: "earned",
            points_delta: points,
            available_delta: points,
            source_type: Some("payment"),
            source_id: Some(candidate.payment_id),
            booking_id: Some(candidate.booking_id),
            payment_id: Some(candidate.payment_id),
            invoice_id: candidate.invoice_id,
            related_transaction_id: None,
            description: Some("Points earned from eligible stay payment"),
            metadata: Some(serde_json::json!({
                "amount": candidate.amount,
                "nights_increment": nights_increment,
                "tier_metric": rules.tier_qualification_metric,
            })),
            actor_user_id,
        },
    )
    .await?;
    LoyaltyRepository::update_account_earning(
        &mut tx,
        member.account_id,
        points,
        candidate.amount,
        nights_increment,
        new_tier.id,
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Ok(LoyaltyAwardResult {
        payment_id: candidate.payment_id,
        member_id: Some(member.id),
        points_awarded: transaction.points_delta,
        skipped_reason: None,
    })
}

fn metric_value(member: &LoyaltyMemberSummary, metric: &str) -> f64 {
    match metric {
        "nights" => member.qualifying_nights as f64,
        "spend" => member.qualifying_spend,
        _ => member.qualifying_points as f64,
    }
}

fn tier_minimum(tier: &LoyaltyTier, metric: &str) -> f64 {
    match metric {
        "nights" => tier.min_nights as f64,
        "spend" => tier.min_spend,
        _ => tier.min_points as f64,
    }
}

async fn tier_progress(
    pool: &DbPool,
    member: &LoyaltyMemberSummary,
) -> Result<TierProgress, ApiError> {
    let rules = LoyaltyRepository::get_rules(pool).await?;
    let current_value = metric_value(member, &rules.tier_qualification_metric);
    let current_tier = LoyaltyRepository::tier_by_id(pool, member.tier_id)
        .await?
        .ok_or_else(|| ApiError::Internal("Current loyalty tier is missing.".to_string()))?;
    let next_tier = LoyaltyRepository::next_tier_for_metric(
        pool,
        &rules.tier_qualification_metric,
        current_value,
    )
    .await?;
    let current_minimum = tier_minimum(&current_tier, &rules.tier_qualification_metric);
    let next_minimum = next_tier
        .as_ref()
        .map(|tier| tier_minimum(tier, &rules.tier_qualification_metric));
    let remaining = next_minimum.map(|min| (min - current_value).max(0.0));
    let progress_percent = if let Some(next) = next_minimum {
        let span = (next - current_minimum).max(1.0);
        (((current_value - current_minimum).max(0.0) / span) * 100.0).clamp(0.0, 100.0)
    } else {
        100.0
    };

    Ok(TierProgress {
        metric: rules.tier_qualification_metric,
        current_value,
        current_tier_minimum: current_minimum,
        next_tier_id: next_tier.as_ref().map(|tier| tier.id),
        next_tier_name: next_tier.as_ref().map(|tier| tier.name.clone()),
        next_tier_minimum: next_minimum,
        remaining_to_next_tier: remaining,
        progress_percent,
    })
}
