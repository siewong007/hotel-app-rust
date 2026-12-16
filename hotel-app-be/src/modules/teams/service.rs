//! Team business workflows: authorization decisions, audit, cache invalidation.

use super::models::*;
use super::repository::TeamRepository;
use super::validation;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::AuditEvent;
use crate::services::audit::AuditLog;

/// Fail-closed audit write.
///
/// Teams change who can do what, so an untraceable membership or role change
/// is exactly the event the trail exists to record. `AuditLog::log_event`
/// deliberately swallows its error to keep unrelated operations alive; this
/// domain opts out of that while still capturing request metadata and scrubbing
/// sensitive keys via `AuditLog::log_event_tx`.
async fn audit(
    tx: &mut crate::core::db::DbTransaction<'_>,
    event: AuditEvent<'_>,
) -> Result<(), ApiError> {
    AuditLog::log_event_tx(tx, event)
        .await
        .map_err(|e| ApiError::Database(format!("Audit write failed, change rejected: {e}")))
}

pub async fn list_teams(
    pool: &DbPool,
    include_inactive: bool,
) -> Result<Vec<TeamSummary>, ApiError> {
    TeamRepository::list(pool, include_inactive).await
}

pub async fn get_team(pool: &DbPool, team_id: i64) -> Result<TeamDetail, ApiError> {
    let team = TeamRepository::find(pool, team_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Team not found".to_string()))?;
    let members = TeamRepository::members(pool, team_id).await?;
    let roles = TeamRepository::roles(pool, team_id).await?;
    Ok(TeamDetail {
        team,
        members,
        roles,
    })
}

pub async fn create_team(
    pool: &DbPool,
    actor_user_id: i64,
    mut input: TeamCreateInput,
) -> Result<Team, ApiError> {
    validation::validate_create(&mut input)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let team = TeamRepository::create(&mut *tx, &input, actor_user_id).await?;

    audit(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "team_created",
            resource_type: "team",
            resource_id: Some(team.id),
            details: Some(serde_json::json!({
                "code": team.code,
                "name": team.name,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    Ok(team)
}

pub async fn update_team(
    pool: &DbPool,
    actor_user_id: i64,
    team_id: i64,
    mut input: TeamUpdateInput,
) -> Result<Team, ApiError> {
    validation::validate_update(&mut input)?;

    // Read before writing so the audit row can carry both sides. "What did it
    // used to be" is the question an audit trail is asked most often.
    let before = TeamRepository::find(pool, team_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Team not found".to_string()))?;
    if input.is_active.is_some() && input.is_active != Some(before.is_active) {
        let role_ids = TeamRepository::role_ids(pool, team_id).await?;
        if input.is_active == Some(true) && !before.is_active {
            crate::modules::rbac::service::ensure_actor_can_manage_roles_until(
                pool,
                actor_user_id,
                &role_ids,
                None,
            )
            .await?;
        } else {
            crate::modules::rbac::service::ensure_actor_can_manage_roles(
                pool,
                actor_user_id,
                &role_ids,
            )
            .await?;
        }
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let team = TeamRepository::update(&mut *tx, team_id, &input, actor_user_id).await?;

    audit(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "team_updated",
            resource_type: "team",
            resource_id: Some(team.id),
            details: Some(serde_json::json!({
                "before": { "name": before.name, "description": before.description, "is_active": before.is_active },
                "after":  { "name": team.name,   "description": team.description,   "is_active": team.is_active },
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    // Deactivating a team withdraws every role it conferred.
    crate::core::rbac_cache::invalidate_all(pool).await;
    Ok(team)
}

pub async fn delete_team(pool: &DbPool, actor_user_id: i64, team_id: i64) -> Result<(), ApiError> {
    let before = TeamRepository::find(pool, team_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Team not found".to_string()))?;
    let role_ids = TeamRepository::role_ids(pool, team_id).await?;
    crate::modules::rbac::service::ensure_actor_can_manage_roles(pool, actor_user_id, &role_ids)
        .await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    if !TeamRepository::soft_delete(&mut *tx, team_id, actor_user_id).await? {
        return Err(ApiError::NotFound("Team not found".to_string()));
    }

    audit(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "team_deleted",
            resource_type: "team",
            resource_id: Some(team_id),
            details: Some(serde_json::json!({ "code": before.code, "name": before.name })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    crate::core::rbac_cache::invalidate_all(pool).await;
    Ok(())
}

pub struct MembershipAuthority {
    pub has_teams_assign: bool,
    pub lead_expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// The one team-scoped authorization rule in the system.
///
/// Membership may be changed by anyone holding the global `teams:assign`
/// (or `teams:manage`, implied one layer down), **or** by a current lead of
/// that specific team.
pub async fn ensure_can_manage_membership(
    pool: &DbPool,
    actor_user_id: i64,
    team_id: i64,
) -> Result<MembershipAuthority, ApiError> {
    if crate::core::middleware::check_permission(pool, actor_user_id, "teams:assign")
        .await
        .is_ok()
    {
        return Ok(MembershipAuthority {
            has_teams_assign: true,
            lead_expires_at: None,
        });
    }

    if let Some(lead_expires_at) =
        TeamRepository::lead_expires_at(pool, team_id, actor_user_id).await?
    {
        return Ok(MembershipAuthority {
            has_teams_assign: false,
            lead_expires_at,
        });
    }

    Err(ApiError::Forbidden(
        "You must hold teams:assign or lead this team to change its membership".to_string(),
    ))
}

pub async fn add_member(
    pool: &DbPool,
    actor_user_id: i64,
    team_id: i64,
    input: TeamMemberInput,
) -> Result<(), ApiError> {
    let authority = ensure_can_manage_membership(pool, actor_user_id, team_id).await?;
    crate::modules::rbac::service::ensure_target_is_staff_user(pool, input.user_id).await?;

    if TeamRepository::find(pool, team_id).await?.is_none() {
        return Err(ApiError::NotFound("Team not found".to_string()));
    }

    if !authority.has_teams_assign {
        if input.is_lead {
            return Err(ApiError::Forbidden(
                "Only an actor with teams:assign can grant team lead status".to_string(),
            ));
        }
        if TeamRepository::is_lead(pool, team_id, input.user_id).await? {
            return Err(ApiError::Forbidden(
                "Only an actor with teams:assign can modify a team lead".to_string(),
            ));
        }
        if let Some(actor_end) = authority.lead_expires_at
            && input
                .expires_at
                .is_none_or(|target_end| target_end > actor_end)
        {
            return Err(ApiError::Forbidden(
                "Cannot grant team membership beyond your own lead expiration".to_string(),
            ));
        }
    } else {
        crate::modules::rbac::service::ensure_actor_holds_permission_valid_until(
            pool,
            actor_user_id,
            "teams:assign",
            input.expires_at,
            "Cannot grant team membership beyond your own teams:assign grant expiration",
        )
        .await?;
    }

    // Joining a team confers its roles, so adding a member must clear the same
    // bar as granting those roles directly and protect peer/superior targets --
    // otherwise teams become a laundering path around the escalation guard.
    let role_ids = TeamRepository::role_ids(pool, team_id).await?;
    if input.user_id != actor_user_id {
        crate::modules::rbac::service::ensure_actor_can_manage_user(
            pool,
            actor_user_id,
            input.user_id,
        )
        .await?;
    }
    crate::modules::rbac::service::ensure_actor_can_manage_roles_until(
        pool,
        actor_user_id,
        &role_ids,
        input.expires_at,
    )
    .await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    TeamRepository::upsert_member(&mut *tx, team_id, &input, actor_user_id).await?;

    audit(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "team_member_added",
            resource_type: "team",
            resource_id: Some(team_id),
            details: Some(serde_json::json!({
                "member_user_id": input.user_id,
                "is_lead": input.is_lead,
                "expires_at": input.expires_at,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    crate::core::rbac_cache::invalidate_all(pool).await;
    Ok(())
}

pub async fn remove_member(
    pool: &DbPool,
    actor_user_id: i64,
    team_id: i64,
    member_user_id: i64,
) -> Result<(), ApiError> {
    if TeamRepository::find(pool, team_id).await?.is_none() {
        return Err(ApiError::NotFound("Team not found".to_string()));
    }
    let authority = ensure_can_manage_membership(pool, actor_user_id, team_id).await?;
    if !authority.has_teams_assign
        && member_user_id != actor_user_id
        && TeamRepository::is_lead(pool, team_id, member_user_id).await?
    {
        return Err(ApiError::Forbidden(
            "Only an actor with teams:assign can remove a team lead".to_string(),
        ));
    }

    let role_ids = TeamRepository::role_ids(pool, team_id).await?;
    if member_user_id != actor_user_id {
        crate::modules::rbac::service::ensure_actor_can_manage_user_until(
            pool,
            actor_user_id,
            member_user_id,
        )
        .await?;
    }
    crate::modules::rbac::service::ensure_actor_can_manage_roles(pool, actor_user_id, &role_ids)
        .await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    if !TeamRepository::remove_member(&mut *tx, team_id, member_user_id).await? {
        return Err(ApiError::NotFound(
            "That user is not a member of this team".to_string(),
        ));
    }

    audit(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "team_member_removed",
            resource_type: "team",
            resource_id: Some(team_id),
            details: Some(serde_json::json!({ "member_user_id": member_user_id })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    crate::core::rbac_cache::invalidate_all(pool).await;
    Ok(())
}

/// Replace the roles a team confers.
///
/// Guarded by the same permission-superset rule as a direct user-role grant,
/// applied to both the outgoing and incoming role sets: an actor may not
/// withdraw a role they could not have granted, and may not grant one whose
/// permissions they do not hold.
pub async fn replace_team_roles(
    pool: &DbPool,
    actor_user_id: i64,
    team_id: i64,
    input: TeamRoleIdsInput,
) -> Result<usize, ApiError> {
    if TeamRepository::find(pool, team_id).await?.is_none() {
        return Err(ApiError::NotFound("Team not found".to_string()));
    }

    let current = TeamRepository::role_ids(pool, team_id).await?;
    let mut next = input.role_ids;
    next.sort_unstable();
    next.dedup();

    crate::modules::rbac::service::ensure_actor_can_manage_roles_until(
        pool,
        actor_user_id,
        &current,
        None,
    )
    .await?;
    crate::modules::rbac::service::ensure_actor_can_manage_roles_until(
        pool,
        actor_user_id,
        &next,
        None,
    )
    .await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    TeamRepository::replace_roles_tx(&mut tx, team_id, &next, actor_user_id).await?;

    audit(
        &mut tx,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "team_roles_replaced",
            resource_type: "team",
            resource_id: Some(team_id),
            details: Some(serde_json::json!({ "before": current, "after": next })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    crate::core::rbac_cache::invalidate_all(pool).await;
    Ok(next.len())
}

pub async fn bulk_members(
    pool: &DbPool,
    actor_user_id: i64,
    team_id: i64,
    input: BulkTeamMembersInput,
) -> Result<BulkTeamMembersResult, ApiError> {
    let action = input.action.trim().to_ascii_lowercase();
    if action != "add" && action != "remove" {
        return Err(ApiError::BadRequest(format!(
            "Invalid bulk team member action '{}' — expected add or remove",
            input.action
        )));
    }

    if TeamRepository::find(pool, team_id).await?.is_none() {
        return Err(ApiError::NotFound("Team not found".to_string()));
    }
    ensure_can_manage_membership(pool, actor_user_id, team_id).await?;

    let items: Vec<TeamMemberInput> = if let Some(members) = input.members {
        members
    } else if let Some(user_ids) = input.user_ids {
        user_ids
            .into_iter()
            .map(|user_id| TeamMemberInput {
                user_id,
                is_lead: input.is_lead,
                expires_at: input.expires_at,
            })
            .collect()
    } else {
        return Err(ApiError::BadRequest(
            "Either members or user_ids must be provided".to_string(),
        ));
    };

    if items.is_empty() {
        return Err(ApiError::BadRequest(
            "members must contain at least one user".to_string(),
        ));
    }
    if items.len() > 200 {
        return Err(ApiError::BadRequest(
            "members cannot exceed 200 users per bulk request".to_string(),
        ));
    }

    let mut seen = std::collections::HashSet::new();
    let deduped: Vec<TeamMemberInput> = items
        .into_iter()
        .filter(|m| seen.insert(m.user_id))
        .collect();

    let mut succeeded = Vec::new();
    let mut failed = Vec::new();
    for member in deduped {
        let user_id = member.user_id;
        let outcome = if action == "add" {
            add_member(pool, actor_user_id, team_id, member).await
        } else {
            remove_member(pool, actor_user_id, team_id, user_id).await
        };
        match outcome {
            Ok(()) => succeeded.push(user_id),
            Err(e) => failed.push(BulkTeamMemberFailure {
                user_id,
                error: e.to_string(),
            }),
        }
    }

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(actor_user_id),
            action: "team_members_bulk_updated",
            resource_type: "team",
            resource_id: Some(team_id),
            details: Some(serde_json::json!({
                "action": action,
                "succeeded": succeeded,
                "failed_count": failed.len(),
            })),
            ..Default::default()
        },
    )
    .await;

    Ok(BulkTeamMembersResult {
        action,
        succeeded,
        failed,
    })
}
