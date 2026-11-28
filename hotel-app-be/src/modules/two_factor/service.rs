//! Two-factor authentication workflows

use crate::core::auth::AuthService;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::settings_cache;
use crate::models::AuditEvent;
use crate::models::{
    RegenerateBackupCodesRequest, TwoFactorDisableRequest, TwoFactorEnableRequest,
    TwoFactorSetupRequest, TwoFactorStatusResponse, TwoFactorVerifyRequest, User,
};
use crate::modules::auth::repository::AuthRepository;
use crate::modules::users::repository::UserRepository;
use crate::repositories::audit::AuditRepository;
use crate::services::audit::AuditLog;
use serde_json::Value;
use validator::Validate;

pub async fn setup_2fa(
    pool: &DbPool,
    user_id: i64,
    req: TwoFactorSetupRequest,
) -> Result<Value, ApiError> {
    log::info!("2FA setup service called for user {}", user_id);
    let user = get_user(pool, user_id).await?;

    if user.two_factor_enabled.unwrap_or(false) {
        return Err(ApiError::BadRequest(
            "2FA is already enabled for this account".to_string(),
        ));
    }

    require_enrollment_password(pool, user_id, req.password.as_deref()).await?;

    let username = user.username.clone();
    let issuer_name = settings_cache::get_hotel_display_name(pool, "totp_issuer_name").await;
    let (secret, qr_code_url) = AuthService::generate_totp_secret(&username, &issuer_name)
        .map_err(|error| {
            log::error!("Failed to generate TOTP secret: {}", error);
            ApiError::Internal(format!("Failed to generate TOTP secret: {}", error))
        })?;
    // Stored sealed under TOTP_ENCRYPTION_KEY when configured (L4).
    UserRepository::update_two_factor_secret(
        pool,
        user_id,
        &AuthService::encrypt_stored_totp_secret(&secret),
    )
    .await?;

    // Minted after the secret write, so an incomplete setup never leaves a
    // consumable challenge bound to a stale secret.
    let challenge_code = AuthService::create_2fa_challenge(pool, user_id, "setup")
        .await
        .map_err(|error| {
            log::error!("Failed to create 2FA challenge: {}", error);
            ApiError::Database(error.to_string())
        })?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "two_factor_setup_initiated",
            resource_type: "user",
            resource_id: Some(user_id),
            details: None,
            ..Default::default()
        },
    )
    .await;

    // Backup codes are intentionally absent here: enable_2fa mints and persists
    // its own set, so any codes surfaced at setup time would never work.
    Ok(serde_json::json!({
        "secret": secret,
        "qr_code_url": qr_code_url,
        "challenge_code": challenge_code
    }))
}

pub async fn enable_2fa(
    pool: &DbPool,
    user_id: i64,
    req: TwoFactorEnableRequest,
) -> Result<Value, ApiError> {
    req.validate()
        .map_err(|error| ApiError::BadRequest(error.to_string()))?;
    let user = get_user(pool, user_id).await?;
    require_enrollment_password(pool, user_id, req.password.as_deref()).await?;
    let stored = user.two_factor_secret.ok_or_else(|| {
        ApiError::BadRequest("2FA setup not initiated. Call /auth/2fa/setup first.".to_string())
    })?;
    let two_factor_secret =
        AuthService::decrypt_stored_totp_secret(&stored).map_err(ApiError::Internal)?;

    let step = AuthService::verify_totp_step(&two_factor_secret, &req.code)
        .map_err(|error| ApiError::BadRequest(format!("Invalid TOTP code: {}", error)))?
        .ok_or_else(|| ApiError::BadRequest("Invalid 2FA code".to_string()))?;

    // Consume the setup challenge only after the TOTP code checked out, so a
    // typo in the code leaves the (single-use) challenge intact for a retry,
    // while consuming the single-use TOTP step only after the challenge matches
    // so a stale/expired challenge never burns a valid code.
    let challenge_ok =
        AuthService::consume_2fa_challenge(pool, user_id, "setup", &req.challenge_code)
            .await
            .map_err(|error| ApiError::Database(error.to_string()))?;

    if !challenge_ok {
        // A valid TOTP code with a bad challenge is an attack signal worth keeping.
        let _ = AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: Some(user_id),
                action: "two_factor_enable_challenge_rejected",
                resource_type: "user",
                resource_id: Some(user_id),
                details: None,
                ..Default::default()
            },
        )
        .await;
        return Err(ApiError::BadRequest(
            "2FA setup challenge is invalid or has expired. Restart 2FA setup.".to_string(),
        ));
    }

    let consumed = AuthService::consume_totp_step(pool, user_id, step)
        .await
        .map_err(|error| ApiError::Database(error.to_string()))?;
    if !consumed {
        return Err(ApiError::BadRequest("Invalid 2FA code".to_string()));
    }

    let backup_codes = AuthService::generate_backup_codes();
    AuthService::enable_2fa(pool, user_id, &two_factor_secret, &backup_codes)
        .await
        .map_err(|error| ApiError::Database(error.to_string()))?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "two_factor_enabled",
            resource_type: "user",
            resource_id: Some(user_id),
            details: None,
            ..Default::default()
        },
    )
    .await;

    Ok(serde_json::json!({
        "message": "2FA enabled successfully",
        "backup_codes": backup_codes
    }))
}

async fn verify_2fa_password_if_present(
    pool: &DbPool,
    user_id: i64,
    password: Option<&str>,
    action_label: &str,
) -> Result<(), ApiError> {
    let Some(hash) = AuthRepository::password_hash(pool, user_id).await? else {
        return Ok(());
    };
    let supplied = password.filter(|value| !value.is_empty()).ok_or_else(|| {
        ApiError::Forbidden(format!(
            "Confirm your current account password to {action_label}."
        ))
    })?;
    let valid_password = AuthService::verify_password(supplied, &hash)
        .await
        .map_err(|error| {
            log::error!(
                "2FA {action_label} password verification failed for user {user_id}: {error}"
            );
            ApiError::Internal("Password verification failed".to_string())
        })?;
    if !valid_password {
        return Err(ApiError::Forbidden(
            "Current password is incorrect.".to_string(),
        ));
    }
    Ok(())
}

pub async fn disable_2fa(
    pool: &DbPool,
    user_id: i64,
    req: TwoFactorDisableRequest,
) -> Result<Value, ApiError> {
    req.validate()
        .map_err(|error| ApiError::BadRequest(error.to_string()))?;
    let user = get_user(pool, user_id).await?;

    if !user.two_factor_enabled.unwrap_or(false) {
        return Err(ApiError::BadRequest(
            "2FA is not enabled for this account".to_string(),
        ));
    }

    // Verify account password BEFORE verifying/consuming TOTP or recovery codes
    // so a wrong password never spends a single-use second-factor code.
    verify_2fa_password_if_present(pool, user_id, req.password.as_deref(), "disable 2FA").await?;

    let stored = user
        .two_factor_secret
        .ok_or_else(|| ApiError::Internal("2FA secret missing".to_string()))?;
    let totp_secret =
        AuthService::decrypt_stored_totp_secret(&stored).map_err(ApiError::Internal)?;
    let recovery_codes = user.two_factor_recovery_codes.unwrap_or_default();

    let mut code_valid = false;
    if AuthService::verify_and_consume_totp_code(pool, user_id, &totp_secret, &req.code)
        .await
        .unwrap_or(false)
    {
        code_valid = true;
    } else if let Some(index) = AuthService::check_recovery_code(&req.code, &recovery_codes)
        && AuthService::consume_recovery_code(pool, user_id, &recovery_codes[index])
            .await
            .map_err(|error| ApiError::Database(error.to_string()))?
            .is_some()
    {
        code_valid = true;
    }

    if !code_valid {
        return Err(ApiError::BadRequest(
            "Invalid code. Use a valid TOTP code or recovery code.".to_string(),
        ));
    }

    AuthService::disable_2fa(pool, user_id)
        .await
        .map_err(|error| ApiError::Database(error.to_string()))?;
    AuthService::revoke_all_user_tokens(pool, user_id)
        .await
        .map_err(|error| ApiError::Database(error.to_string()))?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "two_factor_disabled",
            resource_type: "user",
            resource_id: Some(user_id),
            details: None,
            ..Default::default()
        },
    )
    .await;

    Ok(serde_json::json!({
        "message": "2FA disabled successfully. All sessions have been revoked for security."
    }))
}

pub async fn get_2fa_status(
    pool: &DbPool,
    user_id: i64,
) -> Result<TwoFactorStatusResponse, ApiError> {
    let (enabled, backup_codes_remaining) =
        AuthService::get_user_2fa_status(pool, user_id)
            .await
            .map_err(|error| ApiError::Database(error.to_string()))?;

    // Only meaningful while 2FA is on: disabling it discards the codes, so a
    // stale issue date would imply codes that no longer exist.
    let backup_codes_generated_at = if enabled {
        AuditRepository::latest_backup_code_issue(pool, user_id).await?
    } else {
        None
    };

    Ok(TwoFactorStatusResponse {
        enabled,
        has_backup_codes: backup_codes_remaining > 0,
        backup_codes_remaining: backup_codes_remaining as usize,
        backup_codes_generated_at,
    })
}

pub async fn verify_2fa_code(
    pool: &DbPool,
    user_id: i64,
    req: TwoFactorVerifyRequest,
) -> Result<Value, ApiError> {
    req.validate()
        .map_err(|error| ApiError::BadRequest(error.to_string()))?;
    let user = get_user(pool, user_id).await?;

    if !user.two_factor_enabled.unwrap_or(false) {
        return Err(ApiError::BadRequest(
            "2FA is not enabled for this account".to_string(),
        ));
    }

    let stored = user
        .two_factor_secret
        .ok_or_else(|| ApiError::Internal("2FA secret missing".to_string()))?;
    let secret = AuthService::decrypt_stored_totp_secret(&stored).map_err(ApiError::Internal)?;
    let valid = AuthService::verify_and_consume_totp_code(pool, user_id, &secret, &req.code)
        .await
        .map_err(|_| ApiError::Unauthorized("Invalid 2FA code".to_string()))?;

    if !valid {
        return Err(ApiError::Unauthorized("Invalid 2FA code".to_string()));
    }

    Ok(serde_json::json!({ "verified": true }))
}

pub async fn regenerate_backup_codes(
    pool: &DbPool,
    user_id: i64,
    req: RegenerateBackupCodesRequest,
) -> Result<Value, ApiError> {
    req.validate()
        .map_err(|error| ApiError::BadRequest(error.to_string()))?;
    let user = get_user(pool, user_id).await?;

    if !user.two_factor_enabled.unwrap_or(false) {
        return Err(ApiError::BadRequest(
            "2FA is not enabled for this account".to_string(),
        ));
    }

    // Verify password BEFORE consuming the single-use TOTP window.
    verify_2fa_password_if_present(
        pool,
        user_id,
        req.password.as_deref(),
        "regenerate 2FA backup codes",
    )
    .await?;

    let stored_secret = user
        .two_factor_secret
        .ok_or_else(|| ApiError::Internal("2FA secret missing".to_string()))?;
    let totp_secret =
        AuthService::decrypt_stored_totp_secret(&stored_secret).map_err(ApiError::Internal)?;
    let valid = AuthService::verify_and_consume_totp_code(pool, user_id, &totp_secret, &req.code)
        .await
        .map_err(|error| ApiError::BadRequest(format!("Invalid TOTP code: {}", error)))?;

    if !valid {
        return Err(ApiError::BadRequest("Invalid 2FA code".to_string()));
    }

    let new_backup_codes = AuthService::generate_backup_codes();
    AuthService::update_recovery_codes(pool, user_id, &new_backup_codes)
        .await
        .map_err(|error| ApiError::Database(error.to_string()))?;

    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "two_factor_backup_codes_regenerated",
            resource_type: "user",
            resource_id: Some(user_id),
            details: None,
            ..Default::default()
        },
    )
    .await;

    Ok(serde_json::json!({
        "message": "Backup codes regenerated successfully",
        "backup_codes": new_backup_codes
    }))
}

// A session alone must not bootstrap the TOTP credential accepted by passkey
// step-up. Check both stages, including setup challenges issued before this fix.
async fn require_enrollment_password(
    pool: &DbPool,
    user_id: i64,
    password: Option<&str>,
) -> Result<(), ApiError> {
    // A valid session with insufficient re-authentication is forbidden, not
    // expired: 401 makes desktop clients discard their valid login.
    let denied = || {
        ApiError::Forbidden(
            "Confirm your current account password to enroll an authenticator.".to_string(),
        )
    };
    let password = password
        .filter(|value| !value.is_empty())
        .ok_or_else(denied)?;
    let hash = AuthRepository::password_hash(pool, user_id)
        .await?
        .ok_or_else(denied)?;
    let valid = AuthService::verify_password(password, &hash)
        .await
        .map_err(|error| {
            log::error!(
                "Enrollment password verification failed for user {}: {}",
                user_id,
                error
            );
            ApiError::Internal("Password verification failed".to_string())
        })?;
    if !valid {
        return Err(denied());
    }
    Ok(())
}

async fn get_user(pool: &DbPool, user_id: i64) -> Result<User, ApiError> {
    UserRepository::find_by_id(pool, user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("User not found".to_string()))
}
