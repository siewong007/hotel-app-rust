//! Passkey/WebAuthn business workflows.

use super::repository::PasskeyRepository;
use crate::core::auth::AuthService;
use crate::core::config;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::settings_cache;
use crate::models::AuditEvent;
use crate::models::{
    AuthResponse, PasskeyDeleteRequest, PasskeyInfo, PasskeyLoginFinish, PasskeyLoginStart,
    PasskeyRegistrationFinish, PasskeyRegistrationStart, PasskeySecondFactorFinish,
    PasskeySecondFactorStart, PasskeyUpdateInput, User,
};
use crate::modules::auth::repository::AuthRepository;
use crate::services::audit::AuditLog;
use base64::Engine;
use base64::engine::general_purpose;
use rand::RngExt;
use ring::signature;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub async fn list_passkeys(pool: &DbPool, user_id: i64) -> Result<Vec<PasskeyInfo>, ApiError> {
    Ok(PasskeyRepository::list_passkeys(pool, user_id)
        .await?
        .into_iter()
        .map(|row| PasskeyInfo {
            id: row.id,
            credential_id: base64url_encode(&row.credential_id),
            device_name: row.device_name,
            created_at: row.created_at,
            last_used_at: row.last_used_at,
        })
        .collect())
}

pub async fn delete_passkey(
    pool: &DbPool,
    user_id: i64,
    passkey_id: uuid::Uuid,
    req: PasskeyDeleteRequest,
) -> Result<(), ApiError> {
    crate::modules::auth::service::ensure_step_up(
        pool,
        user_id,
        req.password.as_deref(),
        req.totp_code.as_deref(),
    )
    .await?;

    if PasskeyRepository::delete_passkey(pool, user_id, passkey_id).await? {
        let _ = AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: Some(user_id),
                action: "passkey_deleted",
                resource_type: "passkey",
                resource_id: None,
                details: Some(json!({ "passkey_id": passkey_id.to_string() })),
                ..Default::default()
            },
        )
        .await;
        Ok(())
    } else {
        Err(ApiError::NotFound("Passkey not found".to_string()))
    }
}

pub async fn update_passkey(
    pool: &DbPool,
    user_id: i64,
    passkey_id: uuid::Uuid,
    input: PasskeyUpdateInput,
) -> Result<(), ApiError> {
    if PasskeyRepository::update_device_name(pool, user_id, passkey_id, &input.device_name).await? {
        Ok(())
    } else {
        Err(ApiError::NotFound("Passkey not found".to_string()))
    }
}

pub async fn register_start(
    pool: &DbPool,
    authenticated_user_id: i64,
    req: PasskeyRegistrationStart,
) -> Result<serde_json::Value, ApiError> {
    let user = PasskeyRepository::find_active_user_by_id_and_username(
        pool,
        authenticated_user_id,
        &req.username,
    )
    .await?
    .ok_or_else(|| ApiError::Forbidden("Cannot register a passkey for another user".to_string()))?;

    // A passkey satisfies 2FA on its own, so registering one is a step-up
    // operation — a live session alone must not be enough to mint one.
    crate::modules::auth::service::ensure_step_up(
        pool,
        user.id,
        req.password.as_deref(),
        req.totp_code.as_deref(),
    )
    .await?;

    let passkey_count = PasskeyRepository::passkey_count(pool, user.id).await?;
    if passkey_count >= 10 {
        return Err(ApiError::BadRequest(
            "Maximum of 10 passkeys allowed per user".to_string(),
        ));
    }

    let challenge_bytes: [u8; 32] = rand::rng().random();
    let challenge_b64 = general_purpose::STANDARD.encode(challenge_bytes);

    PasskeyRepository::insert_challenge(
        pool,
        user.id,
        &challenge_bytes,
        "registration",
        chrono::Utc::now() + chrono::Duration::minutes(5),
    )
    .await?;

    let rp_name = settings_cache::get_hotel_display_name(pool, "passkey_relying_party_name").await;

    let passkeys = PasskeyRepository::active_passkeys(pool, user.id).await?;
    let exclude_credentials: Vec<serde_json::Value> = passkeys
        .iter()
        .map(|passkey| {
            json!({
                "id": base64url_encode(&passkey.credential_id),
                "type": "public-key"
            })
        })
        .collect();

    Ok(json!({
        "challenge": challenge_b64,
        "rp": {
            "name": rp_name,
            "id": rp_id(),
        },
        "user": {
            "id": base64url_encode(&user.id.to_string().into_bytes()),
            "name": user.username,
            "displayName": user.full_name.as_ref().unwrap_or(&user.username),
        },
        "pubKeyCredParams": [
            { "type": "public-key", "alg": -7 },
            { "type": "public-key", "alg": -257 },
            { "type": "public-key", "alg": -8 }
        ],
        "excludeCredentials": exclude_credentials,
        "authenticatorSelection": {
            "residentKey": "preferred",
            "userVerification": "required"
        }
    }))
}

pub async fn register_finish(
    pool: &DbPool,
    authenticated_user_id: i64,
    req: PasskeyRegistrationFinish,
) -> Result<(), ApiError> {
    let user = PasskeyRepository::find_active_user_by_id_and_username(
        pool,
        authenticated_user_id,
        &req.username,
    )
    .await?
    .ok_or_else(|| ApiError::Forbidden("Cannot register a passkey for another user".to_string()))?;

    let expected_challenge = decode_standard_b64(&req.challenge, "challenge")?;
    // Consume the challenge before anything else: the ceremony is single-use,
    // and the atomic UPDATE makes that hold under concurrency. A rejected
    // attempt burns the challenge and the client starts a fresh ceremony.
    if !PasskeyRepository::consume_challenge(pool, user.id, &expected_challenge, "registration")
        .await?
    {
        return Err(ApiError::Unauthorized(
            "Invalid or expired challenge".to_string(),
        ));
    }

    let credential: Value = serde_json::from_str(&req.credential)
        .map_err(|_| ApiError::BadRequest("Invalid credential format".to_string()))?;

    let credential_id_str = credential["id"]
        .as_str()
        .ok_or_else(|| ApiError::BadRequest("Missing credential ID".to_string()))?;
    let credential_id_from_json = decode_base64url(credential_id_str)
        .map_err(|e| ApiError::BadRequest(format!("Invalid credential ID format: {}", e)))?;

    let response = credential
        .get("response")
        .ok_or_else(|| ApiError::BadRequest("Missing credential response".to_string()))?;
    let client_data_json = json_byte_array(
        response
            .get("clientDataJSON")
            .ok_or_else(|| ApiError::BadRequest("Missing clientDataJSON".to_string()))?,
        "clientDataJSON",
    )?;
    let attestation_object = json_byte_array(
        response
            .get("attestationObject")
            .ok_or_else(|| ApiError::BadRequest("Missing attestationObject".to_string()))?,
        "attestationObject",
    )?;

    let rp_id = rp_id();
    verify_client_data(
        &client_data_json,
        "webauthn.create",
        &expected_challenge,
        &rp_id,
    )?;
    let auth_data = extract_auth_data_from_attestation(&attestation_object)?;
    let (credential_id_bytes, public_key, counter) = parse_attested_credential(&auth_data, &rp_id)?;
    if credential_id_bytes != credential_id_from_json {
        return Err(ApiError::BadRequest(
            "Credential ID does not match attestation data".to_string(),
        ));
    }

    let device_name = req
        .device_name
        .clone()
        .unwrap_or_else(|| format!("Passkey {}", chrono::Utc::now().format("%Y-%m-%d")));

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    let current_count = PasskeyRepository::passkey_count_tx(&mut tx, user.id).await?;
    if current_count >= 10 {
        return Err(ApiError::BadRequest(
            "Maximum of 10 passkeys allowed per user".to_string(),
        ));
    }
    PasskeyRepository::insert_passkey_tx(
        &mut tx,
        user.id,
        &credential_id_bytes,
        &public_key,
        i64::from(counter),
        &device_name,
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    // Enrollment is the step that turns a stolen session into permanent
    // access, so it must be on the record even though nothing else in this
    // file used to be.
    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user.id),
            action: "passkey_registered",
            resource_type: "user",
            resource_id: Some(user.id),
            details: Some(json!({ "device_name": device_name })),
            ..Default::default()
        },
    )
    .await;

    Ok(())
}

pub async fn login_start(
    pool: &DbPool,
    req: PasskeyLoginStart,
) -> Result<serde_json::Value, ApiError> {
    let trimmed = req.username.trim();
    if trimmed.is_empty() {
        let challenge_bytes: [u8; 32] = rand::rng().random();
        let challenge_b64 = general_purpose::STANDARD.encode(challenge_bytes);
        PasskeyRepository::insert_discoverable_challenge(
            pool,
            &challenge_bytes,
            "authentication",
            chrono::Utc::now() + chrono::Duration::minutes(5),
        )
        .await?;
        return Ok(json!({
            "challenge": challenge_b64,
            "allowCredentials": [],
            "rpId": rp_id(),
            "userVerification": "required"
        }));
    }

    let Some(user) = PasskeyRepository::find_active_user_by_username(pool, trimmed).await? else {
        return Err(ApiError::Unauthorized(
            "Invalid credentials or no passkeys configured".to_string(),
        ));
    };

    issue_assertion_challenge(pool, user.id, "required")
        .await
        .map_err(|err| match err {
            ApiError::NotFound(_) => {
                ApiError::Unauthorized("Invalid credentials or no passkeys configured".to_string())
            }
            other => other,
        })
}

/// Mint a single-use authentication challenge for `user_id` and the
/// `allowCredentials` list of their active passkeys — the request options for
/// `navigator.credentials.get`. Shared by passkey sign-in and the passkey
/// second factor so both ceremonies are built the same way.
async fn issue_assertion_challenge(
    pool: &DbPool,
    user_id: i64,
    user_verification: &'static str,
) -> Result<serde_json::Value, ApiError> {
    let passkeys = PasskeyRepository::active_passkeys(pool, user_id).await?;
    if passkeys.is_empty() {
        return Err(ApiError::NotFound(
            "No passkeys found for this user".to_string(),
        ));
    }

    let challenge_bytes: [u8; 32] = rand::rng().random();
    let challenge_b64 = general_purpose::STANDARD.encode(challenge_bytes);

    PasskeyRepository::insert_challenge(
        pool,
        user_id,
        &challenge_bytes,
        "authentication",
        chrono::Utc::now() + chrono::Duration::minutes(5),
    )
    .await?;

    let allow_credentials: Vec<serde_json::Value> = passkeys
        .iter()
        .map(|passkey| {
            json!({
                "id": base64url_encode(&passkey.credential_id),
                "type": "public-key"
            })
        })
        .collect();

    Ok(json!({
        "challenge": challenge_b64,
        "rpId": rp_id(),
        "userVerification": user_verification,
        "allowCredentials": allow_credentials
    }))
}

/// The browser's answer to an authentication challenge.
struct AssertionResponse<'a> {
    credential_id: &'a str,
    authenticator_data: &'a str,
    client_data_json: &'a str,
    signature: &'a str,
    challenge: &'a str,
}

struct PasskeyVerifyPolicy {
    require_uv: bool,
    discoverable: bool,
}

/// Verify a WebAuthn assertion for `user_id`: spends the user's pending
/// authentication challenge (single-use, so a replay or race fails), checks the
/// credential belongs to this user, the client data, RP id, sign counter and
/// signature, and records the new counter. `username` is only the audit label.
async fn verify_assertion_with_policy(
    pool: &DbPool,
    user_id: i64,
    username: &str,
    assertion: AssertionResponse<'_>,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
    policy: PasskeyVerifyPolicy,
) -> Result<(), ApiError> {
    let PasskeyVerifyPolicy {
        require_uv,
        discoverable,
    } = policy;
    let expected_challenge = decode_standard_b64(assertion.challenge, "challenge")?;
    // Single-use, consumed atomically — a replayed or raced assertion finds
    // the row already spent. A rejected attempt burns the challenge.
    let consumed = if discoverable {
        PasskeyRepository::consume_discoverable_challenge(
            pool,
            &expected_challenge,
            "authentication",
        )
        .await?
    } else {
        PasskeyRepository::consume_challenge(pool, user_id, &expected_challenge, "authentication")
            .await?
    };
    if !consumed {
        let _ = AuditLog::log_login_failure(
            pool,
            username,
            "Invalid or expired passkey challenge",
            ip_address.map(str::to_string),
            user_agent.map(str::to_string),
        )
        .await;
        return Err(ApiError::Unauthorized(
            "Invalid or expired challenge".to_string(),
        ));
    }

    let credential_id_bytes = decode_base64url(assertion.credential_id)
        .map_err(|e| ApiError::BadRequest(format!("Invalid credential ID format: {}", e)))?;

    let passkey = match PasskeyRepository::find_active_passkey_by_credential(
        pool,
        user_id,
        &credential_id_bytes,
    )
    .await?
    {
        Some(passkey) => passkey,
        None => {
            let _ = AuditLog::log_login_failure(
                pool,
                username,
                "Unknown passkey credential",
                ip_address.map(str::to_string),
                user_agent.map(str::to_string),
            )
            .await;
            return Err(ApiError::Unauthorized("Invalid passkey".to_string()));
        }
    };

    let client_data_json = decode_standard_b64(assertion.client_data_json, "clientDataJSON")?;
    let authenticator_data =
        decode_standard_b64(assertion.authenticator_data, "authenticatorData")?;
    let signature_bytes = decode_standard_b64(assertion.signature, "signature")?;
    let rp_id = rp_id();
    let client_data_hash = verify_client_data(
        &client_data_json,
        "webauthn.get",
        &expected_challenge,
        &rp_id,
    )?;
    let counter = validate_auth_data_prefix(&authenticator_data, &rp_id, false, require_uv)?;

    if passkey.counter > 0 && i64::from(counter) <= passkey.counter {
        return Err(ApiError::Unauthorized(
            "Passkey sign counter did not advance".to_string(),
        ));
    }

    let mut signed_data = Vec::with_capacity(authenticator_data.len() + client_data_hash.len());
    signed_data.extend_from_slice(&authenticator_data);
    signed_data.extend_from_slice(&client_data_hash);

    verify_stored_public_key(&passkey.public_key, &signed_data, &signature_bytes)?;

    let advanced =
        PasskeyRepository::update_last_used(pool, passkey.id, i64::from(counter)).await?;
    if !advanced {
        return Err(ApiError::Unauthorized(
            "Passkey sign counter did not advance".to_string(),
        ));
    }
    Ok(())
}

/// Completes a passkey login. Supports both explicit `username` challenges and
/// discoverable (resident-key) login where `username` is empty and the user is
/// resolved from `credential_id`.
pub async fn login_finish(
    pool: &DbPool,
    req: PasskeyLoginFinish,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
    client_timezone: Option<&str>,
) -> Result<(AuthResponse, String), ApiError> {
    let trimmed = req.username.trim();
    let (user, discoverable) = if trimmed.is_empty() {
        let credential_id_bytes = decode_base64url(&req.credential_id)
            .map_err(|e| ApiError::BadRequest(format!("Invalid credential ID format: {}", e)))?;
        let passkey =
            PasskeyRepository::find_active_passkey_only_by_credential(pool, &credential_id_bytes)
                .await?
                .ok_or_else(|| ApiError::Unauthorized("Invalid credentials".to_string()))?;
        let user = AuthRepository::find_user_by_id(pool, passkey.user_id)
            .await?
            .filter(|u| u.is_active)
            .ok_or_else(|| ApiError::Unauthorized("Invalid credentials".to_string()))?;
        (user, true)
    } else {
        let user = PasskeyRepository::find_active_user_by_username(pool, trimmed)
            .await?
            .ok_or_else(|| ApiError::Unauthorized("Invalid credentials".to_string()))?;
        (user, false)
    };

    verify_assertion_with_policy(
        pool,
        user.id,
        &user.username,
        AssertionResponse {
            credential_id: &req.credential_id,
            authenticator_data: &req.authenticator_data,
            client_data_json: &req.client_data_json,
            signature: &req.signature,
            challenge: &req.challenge,
        },
        ip_address,
        user_agent,
        PasskeyVerifyPolicy {
            require_uv: true,
            discoverable,
        },
    )
    .await?;

    // Account lockout applies to every login door, not just the password one.
    // Run after cryptographic assertion verification so an unauthenticated
    // caller cannot distinguish a locked username from a missing one.
    crate::modules::auth::service::ensure_not_locked(
        pool,
        user.id,
        &req.username,
        ip_address,
        user_agent,
    )
    .await?;

    let skip_email_verification = crate::core::config::get().skip_email_verification;
    if !skip_email_verification && !user.is_verified {
        return Err(ApiError::Unauthorized(
            "Please verify your email address before logging in. Check your email for the verification link."
                .to_string(),
        ));
    }

    // Passkey logins were completely invisible (no audit row on success or
    // failure), unlike password logins. Mirror the password path.
    let _ = AuditLog::log_login_success(
        pool,
        user.id,
        "passkey",
        ip_address.map(str::to_string),
        user_agent.map(str::to_string),
    )
    .await;

    // The session-minting sequence is shared with the password and Google
    // doors so all three stay in step; see `services::auth`.
    crate::modules::auth::service::issue_authenticated_response(
        pool,
        &user,
        ip_address,
        user_agent,
        client_timezone,
    )
    .await
}

/// Resolve a sign-in second-factor token to the active user it was issued to.
/// Unknown, expired, spent, or belonging to an account that has since been
/// deactivated all read the same: start the sign-in again.
async fn second_factor_user(pool: &DbPool, mfa_token: &str) -> Result<User, ApiError> {
    let token_hash = AuthService::hash_refresh_token(mfa_token);
    let user_id = AuthRepository::find_login_mfa_user(pool, &token_hash)
        .await?
        .ok_or(ApiError::TwoFactorExpired)?;
    AuthRepository::find_user_by_id(pool, user_id)
        .await?
        .filter(|user| user.is_active)
        .ok_or(ApiError::TwoFactorExpired)
}

/// Begin a passkey ceremony as the second factor of a password sign-in. The
/// token proves which user passed the password check; the challenge is minted
/// for that user only, so a passkey of any other account cannot answer it.
/// Starting does not spend the token — a cancelled browser prompt can be
/// retried until the token expires.
pub async fn second_factor_start(
    pool: &DbPool,
    req: PasskeySecondFactorStart,
) -> Result<serde_json::Value, ApiError> {
    let user = second_factor_user(pool, &req.mfa_token).await?;
    issue_assertion_challenge(pool, user.id, "preferred").await
}

/// Finish a password sign-in with a passkey as its second factor. The
/// assertion must verify for the token's user, and the token is then spent
/// atomically — so a token completes at most one sign-in, and two racing
/// finishes cannot both mint a session.
pub async fn second_factor_finish(
    pool: &DbPool,
    req: PasskeySecondFactorFinish,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
    client_timezone: Option<&str>,
) -> Result<(AuthResponse, String), ApiError> {
    let user = second_factor_user(pool, &req.mfa_token).await?;

    crate::modules::auth::service::ensure_not_locked(
        pool,
        user.id,
        &user.username,
        ip_address,
        user_agent,
    )
    .await?;

    verify_assertion_with_policy(
        pool,
        user.id,
        &user.username,
        AssertionResponse {
            credential_id: &req.credential_id,
            authenticator_data: &req.authenticator_data,
            client_data_json: &req.client_data_json,
            signature: &req.signature,
            challenge: &req.challenge,
        },
        ip_address,
        user_agent,
        PasskeyVerifyPolicy {
            require_uv: false,
            discoverable: false,
        },
    )
    .await?;

    let token_hash = AuthService::hash_refresh_token(&req.mfa_token);
    if !AuthRepository::consume_login_mfa_challenge(pool, user.id, &token_hash).await? {
        return Err(ApiError::TwoFactorExpired);
    }

    let _ = AuthRepository::reset_login_attempts(pool, user.id).await;
    let _ = AuditLog::log_login_success(
        pool,
        user.id,
        "password+passkey",
        ip_address.map(str::to_string),
        user_agent.map(str::to_string),
    )
    .await;

    crate::modules::auth::service::issue_authenticated_response(
        pool,
        &user,
        ip_address,
        user_agent,
        client_timezone,
    )
    .await
}

fn decode_base64url(input: &str) -> Result<Vec<u8>, String> {
    general_purpose::URL_SAFE_NO_PAD
        .decode(input.trim_end_matches('='))
        .map_err(|e| format!("Base64 decode error: {}", e))
}

fn decode_standard_b64(input: &str, label: &str) -> Result<Vec<u8>, ApiError> {
    general_purpose::STANDARD
        .decode(input)
        .map_err(|_| ApiError::BadRequest(format!("Invalid {label} encoding")))
}

fn base64url_encode(bytes: &[u8]) -> String {
    general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn json_byte_array(value: &Value, label: &str) -> Result<Vec<u8>, ApiError> {
    let values = value
        .as_array()
        .ok_or_else(|| ApiError::BadRequest(format!("Missing {label}")))?;

    values
        .iter()
        .map(|v| {
            let byte = v
                .as_u64()
                .ok_or_else(|| ApiError::BadRequest(format!("Invalid {label}")))?;
            u8::try_from(byte).map_err(|_| ApiError::BadRequest(format!("Invalid {label}")))
        })
        .collect()
}

fn rp_id() -> String {
    config::get().passkey_rp_id.clone()
}

fn parse_strict_origin(origin: &str) -> Option<(String, String)> {
    if origin.contains('@') || origin.contains('?') || origin.contains('#') {
        return None;
    }
    let uri: axum::http::Uri = origin.parse().ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    let authority = uri.authority()?;
    if authority.as_str().contains('@') {
        return None;
    }
    if !matches!(uri.path(), "" | "/") {
        return None;
    }
    let host = authority
        .host()
        .trim_start_matches('[')
        .trim_end_matches(']');
    if host.is_empty() {
        return None;
    }
    Some((scheme, host.to_ascii_lowercase()))
}

fn origin_allowed_with(
    origin: &str,
    rp_id: &str,
    environment: config::Environment,
    desktop_mode: bool,
    allowed_origins: &config::AllowedOrigins,
) -> bool {
    let Some((scheme, host)) = parse_strict_origin(origin) else {
        return false;
    };
    let rp_id = rp_id.to_ascii_lowercase();
    let host_matches_rp = host == rp_id
        || host.ends_with(&format!(".{rp_id}"))
        || (rp_id == "localhost" && matches!(host.as_str(), "127.0.0.1" | "::1"));
    if !host_matches_rp {
        return false;
    }

    if !desktop_mode && !matches!(environment, config::Environment::Development) {
        if scheme != "https" {
            return false;
        }
        if let config::AllowedOrigins::List(allowed) = allowed_origins {
            let normalized = origin.trim_end_matches('/');
            return allowed.iter().any(|entry| {
                entry
                    .to_str()
                    .map(|val| val.trim_end_matches('/').eq_ignore_ascii_case(normalized))
                    .unwrap_or(false)
            }) || normalized.eq_ignore_ascii_case(&format!("https://{rp_id}"));
        }
        return true;
    }

    scheme == "https"
        || (scheme == "http"
            && matches!(
                host.as_str(),
                "localhost" | "127.0.0.1" | "::1" | "tauri.localhost"
            ))
        || (desktop_mode
            && matches!(scheme.as_str(), "tauri" | "app")
            && matches!(
                host.as_str(),
                "localhost" | "127.0.0.1" | "::1" | "tauri.localhost"
            ))
}

fn origin_allowed(origin: &str, rp_id: &str) -> bool {
    if parse_strict_origin(origin).is_none() {
        return false;
    }
    let cfg = config::get();
    origin_allowed_with(
        origin,
        rp_id,
        cfg.environment,
        cfg.desktop_mode,
        &cfg.allowed_origins,
    )
}

fn verify_client_data(
    client_data: &[u8],
    expected_type: &str,
    expected_challenge: &[u8],
    rp_id: &str,
) -> Result<Vec<u8>, ApiError> {
    let value: Value = serde_json::from_slice(client_data)
        .map_err(|_| ApiError::BadRequest("Invalid WebAuthn client data".to_string()))?;

    let actual_type = value
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::BadRequest("Missing WebAuthn client data type".to_string()))?;
    if actual_type != expected_type {
        return Err(ApiError::Unauthorized(
            "Invalid WebAuthn client data type".to_string(),
        ));
    }

    let challenge = value
        .get("challenge")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::BadRequest("Missing WebAuthn challenge".to_string()))?;
    let challenge_bytes = decode_base64url(challenge)
        .map_err(|_| ApiError::BadRequest("Invalid WebAuthn challenge".to_string()))?;
    if !constant_time_eq::constant_time_eq(&challenge_bytes, expected_challenge) {
        return Err(ApiError::Unauthorized(
            "WebAuthn challenge mismatch".to_string(),
        ));
    }

    let origin = value
        .get("origin")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::BadRequest("Missing WebAuthn origin".to_string()))?;
    if !origin_allowed(origin, rp_id) {
        return Err(ApiError::Unauthorized(
            "WebAuthn origin is not allowed".to_string(),
        ));
    }

    if value
        .get("crossOrigin")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err(ApiError::Unauthorized(
            "Cross-origin WebAuthn assertions are not allowed".to_string(),
        ));
    }

    Ok(Sha256::digest(client_data).to_vec())
}

struct CborReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> CborReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_u8(&mut self) -> Result<u8, ApiError> {
        let byte = *self
            .data
            .get(self.pos)
            .ok_or_else(|| ApiError::BadRequest("Truncated CBOR data".to_string()))?;
        self.pos += 1;
        Ok(byte)
    }

    fn read_exact(&mut self, len: usize) -> Result<&'a [u8], ApiError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| ApiError::BadRequest("Invalid CBOR length".to_string()))?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or_else(|| ApiError::BadRequest("Truncated CBOR data".to_string()))?;
        self.pos = end;
        Ok(slice)
    }

    fn read_type_len(&mut self) -> Result<(u8, u64), ApiError> {
        let first = self.read_u8()?;
        let major = first >> 5;
        let additional = first & 0x1f;
        let len = match additional {
            0..=23 => additional as u64,
            24 => self.read_u8()? as u64,
            25 => {
                let bytes = self.read_exact(2)?;
                u16::from_be_bytes([bytes[0], bytes[1]]) as u64
            }
            26 => {
                let bytes = self.read_exact(4)?;
                u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as u64
            }
            27 => {
                let bytes = self.read_exact(8)?;
                u64::from_be_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                ])
            }
            _ => {
                return Err(ApiError::BadRequest(
                    "Indefinite CBOR is not supported".to_string(),
                ));
            }
        };
        Ok((major, len))
    }

    fn read_map_len(&mut self) -> Result<usize, ApiError> {
        let (major, len) = self.read_type_len()?;
        if major != 5 {
            return Err(ApiError::BadRequest("Expected CBOR map".to_string()));
        }
        usize::try_from(len).map_err(|_| ApiError::BadRequest("CBOR map too large".to_string()))
    }

    fn read_text(&mut self) -> Result<String, ApiError> {
        let (major, len) = self.read_type_len()?;
        if major != 3 {
            return Err(ApiError::BadRequest("Expected CBOR text".to_string()));
        }
        let bytes = self.read_exact(
            usize::try_from(len)
                .map_err(|_| ApiError::BadRequest("CBOR text too large".to_string()))?,
        )?;
        std::str::from_utf8(bytes)
            .map(|s| s.to_string())
            .map_err(|_| ApiError::BadRequest("Invalid CBOR text".to_string()))
    }

    fn read_bytes(&mut self) -> Result<&'a [u8], ApiError> {
        let (major, len) = self.read_type_len()?;
        if major != 2 {
            return Err(ApiError::BadRequest("Expected CBOR bytes".to_string()));
        }
        self.read_exact(
            usize::try_from(len)
                .map_err(|_| ApiError::BadRequest("CBOR bytes too large".to_string()))?,
        )
    }

    fn read_int(&mut self) -> Result<i64, ApiError> {
        let (major, value) = self.read_type_len()?;
        match major {
            0 => i64::try_from(value)
                .map_err(|_| ApiError::BadRequest("CBOR integer too large".to_string())),
            1 => {
                let value = i64::try_from(value)
                    .map_err(|_| ApiError::BadRequest("CBOR integer too large".to_string()))?;
                Ok(-1 - value)
            }
            _ => Err(ApiError::BadRequest("Expected CBOR integer".to_string())),
        }
    }

    fn skip(&mut self) -> Result<(), ApiError> {
        self.skip_with_depth(0)
    }

    fn skip_with_depth(&mut self, depth: usize) -> Result<(), ApiError> {
        const MAX_CBOR_DEPTH: usize = 32;
        if depth >= MAX_CBOR_DEPTH {
            return Err(ApiError::BadRequest(
                "CBOR structure exceeds maximum nesting depth".to_string(),
            ));
        }
        let (major, len) = self.read_type_len()?;
        match major {
            0 | 1 => Ok(()),
            2 | 3 => {
                self.read_exact(
                    usize::try_from(len)
                        .map_err(|_| ApiError::BadRequest("CBOR value too large".to_string()))?,
                )?;
                Ok(())
            }
            4 => {
                for _ in 0..len {
                    self.skip_with_depth(depth + 1)?;
                }
                Ok(())
            }
            5 => {
                for _ in 0..len {
                    self.skip_with_depth(depth + 1)?;
                    self.skip_with_depth(depth + 1)?;
                }
                Ok(())
            }
            6 => self.skip_with_depth(depth + 1),
            7 => Ok(()),
            _ => Err(ApiError::BadRequest("Unsupported CBOR value".to_string())),
        }
    }
}

fn extract_auth_data_from_attestation(attestation_object: &[u8]) -> Result<Vec<u8>, ApiError> {
    let mut reader = CborReader::new(attestation_object);
    let entries = reader.read_map_len()?;
    let mut auth_data = None;

    for _ in 0..entries {
        let key = reader.read_text()?;
        if key == "authData" {
            auth_data = Some(reader.read_bytes()?.to_vec());
        } else {
            reader.skip()?;
        }
    }

    auth_data.ok_or_else(|| ApiError::BadRequest("Missing WebAuthn authData".to_string()))
}

fn der_len(buf: &mut Vec<u8>, len: usize) {
    if len < 0x80 {
        buf.push(len as u8);
    } else if len <= 0xFF {
        buf.push(0x81);
        buf.push(len as u8);
    } else {
        buf.push(0x82);
        buf.push((len >> 8) as u8);
        buf.push((len & 0xFF) as u8);
    }
}

fn der_integer(buf: &mut Vec<u8>, bytes: &[u8]) {
    let trimmed = match bytes.iter().position(|&b| b != 0) {
        Some(idx) => &bytes[idx..],
        None => &[0u8],
    };
    let needs_pad = trimmed[0] >= 0x80;
    buf.push(0x02);
    der_len(buf, trimmed.len() + usize::from(needs_pad));
    if needs_pad {
        buf.push(0x00);
    }
    buf.extend_from_slice(trimmed);
}

fn cose_rsa_to_pkcs1_der(n: &[u8], e: &[u8]) -> Result<Vec<u8>, ApiError> {
    if n.len() < 128 || e.is_empty() {
        return Err(ApiError::BadRequest(
            "Invalid RS256 passkey parameters".to_string(),
        ));
    }
    let mut inner = Vec::with_capacity(n.len() + e.len() + 16);
    der_integer(&mut inner, n);
    der_integer(&mut inner, e);
    let mut seq = Vec::with_capacity(inner.len() + 4);
    seq.push(0x30);
    der_len(&mut seq, inner.len());
    seq.extend_from_slice(&inner);
    Ok(seq)
}

fn parse_cose_public_key(cose_key: &[u8]) -> Result<Vec<u8>, ApiError> {
    let mut reader = CborReader::new(cose_key);
    let entries = reader.read_map_len()?;
    let mut kty = None;
    let mut alg = None;
    let mut crv = None;
    let mut x = None;
    let mut y = None;

    for _ in 0..entries {
        let key = reader.read_int()?;
        match key {
            1 => kty = Some(reader.read_int()?),
            3 => alg = Some(reader.read_int()?),
            -1 => {
                // EC2/OKP curve (int) or RSA modulus n (bytes)
                let first_major = reader.data.get(reader.pos).map(|b| b >> 5);
                if first_major == Some(2) {
                    x = Some(reader.read_bytes()?.to_vec());
                } else {
                    crv = Some(reader.read_int()?);
                }
            }
            -2 => {
                // EC2/OKP x or RSA exponent e (bytes)
                let first_major = reader.data.get(reader.pos).map(|b| b >> 5);
                if kty == Some(3) || x.is_some() && y.is_none() && crv.is_none() {
                    y = Some(reader.read_bytes()?.to_vec());
                } else if first_major == Some(2) {
                    x = Some(reader.read_bytes()?.to_vec());
                } else {
                    reader.skip()?;
                }
            }
            -3 => y = Some(reader.read_bytes()?.to_vec()),
            _ => reader.skip()?,
        }
    }

    match (kty, alg) {
        (Some(2), Some(-7)) if crv == Some(1) => {
            let x =
                x.ok_or_else(|| ApiError::BadRequest("Missing passkey public key x".to_string()))?;
            let y =
                y.ok_or_else(|| ApiError::BadRequest("Missing passkey public key y".to_string()))?;
            if x.len() != 32 || y.len() != 32 {
                return Err(ApiError::BadRequest(
                    "Invalid ES256 public key length".to_string(),
                ));
            }
            let mut public_key = Vec::with_capacity(65);
            public_key.push(0x04);
            public_key.extend_from_slice(&x);
            public_key.extend_from_slice(&y);
            Ok(public_key)
        }
        (Some(1), Some(-8)) if crv == Some(6) => {
            let x =
                x.ok_or_else(|| ApiError::BadRequest("Missing Ed25519 public key".to_string()))?;
            if x.len() != 32 {
                return Err(ApiError::BadRequest(
                    "Invalid Ed25519 public key length".to_string(),
                ));
            }
            Ok(x)
        }
        (Some(3), Some(-257)) => {
            let n = x.ok_or_else(|| ApiError::BadRequest("Missing RS256 modulus".to_string()))?;
            let e = y.ok_or_else(|| ApiError::BadRequest("Missing RS256 exponent".to_string()))?;
            cose_rsa_to_pkcs1_der(&n, &e)
        }
        _ => Err(ApiError::BadRequest(
            "Unsupported passkey algorithm (expected ES256, RS256, or Ed25519)".to_string(),
        )),
    }
}

fn verify_stored_public_key(
    public_key: &[u8],
    signed_data: &[u8],
    signature_bytes: &[u8],
) -> Result<(), ApiError> {
    let alg: &dyn signature::VerificationAlgorithm =
        if public_key.len() == 65 && public_key[0] == 0x04 {
            &signature::ECDSA_P256_SHA256_ASN1
        } else if public_key.len() == 32 {
            &signature::ED25519
        } else if public_key.len() > 70 && public_key[0] == 0x30 {
            &signature::RSA_PKCS1_2048_8192_SHA256
        } else {
            return Err(ApiError::Unauthorized(
                "Unsupported passkey public key format".to_string(),
            ));
        };

    signature::UnparsedPublicKey::new(alg, public_key)
        .verify(signed_data, signature_bytes)
        .map_err(|_| ApiError::Unauthorized("Invalid passkey signature".to_string()))
}

fn validate_auth_data_prefix(
    auth_data: &[u8],
    rp_id: &str,
    require_attested: bool,
    require_uv: bool,
) -> Result<u32, ApiError> {
    if auth_data.len() < 37 {
        return Err(ApiError::BadRequest(
            "Invalid WebAuthn authenticator data".to_string(),
        ));
    }

    let expected_rp_hash = Sha256::digest(rp_id.as_bytes());
    if auth_data[..32] != expected_rp_hash[..] {
        return Err(ApiError::Unauthorized(
            "WebAuthn RP ID hash mismatch".to_string(),
        ));
    }

    let flags = auth_data[32];
    if flags & 0x01 == 0 {
        return Err(ApiError::Unauthorized(
            "Passkey user presence is required".to_string(),
        ));
    }
    if require_uv && flags & 0x04 == 0 {
        return Err(ApiError::Unauthorized(
            "Passkey user verification is required".to_string(),
        ));
    }
    if require_attested && flags & 0x40 == 0 {
        return Err(ApiError::BadRequest(
            "Missing passkey attested credential data".to_string(),
        ));
    }

    Ok(u32::from_be_bytes([
        auth_data[33],
        auth_data[34],
        auth_data[35],
        auth_data[36],
    ]))
}

fn parse_attested_credential(
    auth_data: &[u8],
    rp_id: &str,
) -> Result<(Vec<u8>, Vec<u8>, u32), ApiError> {
    let counter = validate_auth_data_prefix(auth_data, rp_id, true, true)?;
    let mut pos = 37usize;

    pos += 16;
    if auth_data.len() < pos + 2 {
        return Err(ApiError::BadRequest(
            "Invalid passkey credential data".to_string(),
        ));
    }

    let credential_len = u16::from_be_bytes([auth_data[pos], auth_data[pos + 1]]) as usize;
    pos += 2;
    let credential_end = pos
        .checked_add(credential_len)
        .ok_or_else(|| ApiError::BadRequest("Invalid passkey credential length".to_string()))?;
    if credential_len == 0 || auth_data.len() <= credential_end {
        return Err(ApiError::BadRequest(
            "Invalid passkey credential data".to_string(),
        ));
    }

    let credential_id = auth_data[pos..credential_end].to_vec();
    let public_key = parse_cose_public_key(&auth_data[credential_end..])?;
    Ok((credential_id, public_key, counter))
}

#[cfg(test)]
mod tests {
    use super::{
        CborReader, base64url_encode, decode_base64url, origin_allowed, origin_allowed_with,
        parse_cose_public_key, validate_auth_data_prefix, verify_stored_public_key,
    };
    use crate::core::config::{AllowedOrigins, Environment};
    use axum::http::HeaderValue;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use sha2::{Digest, Sha256};

    #[test]
    fn cbor_skip_rejects_excessive_nesting_depth() {
        let mut deeply_nested = vec![0x81u8; 64];
        deeply_nested.push(0x00);
        let mut reader = CborReader::new(&deeply_nested);
        let err = reader.skip().unwrap_err();
        assert!(err.to_string().contains("maximum nesting depth"), "{err}");
    }

    #[test]
    fn origin_allowed_rejects_userinfo_paths_and_queries() {
        assert!(!origin_allowed("https://user@localhost", "localhost"));
        assert!(!origin_allowed("https://localhost/extra", "localhost"));
        assert!(!origin_allowed("https://localhost?q=1", "localhost"));
        assert!(!origin_allowed("https://localhost#frag", "localhost"));
    }

    #[test]
    fn staging_requires_https_and_configured_allowed_origins() {
        let allowed = AllowedOrigins::List(vec![HeaderValue::from_static(
            "https://staging.saliminn.my",
        )]);
        assert!(origin_allowed_with(
            "https://staging.saliminn.my",
            "saliminn.my",
            Environment::Staging,
            false,
            &allowed,
        ));
        assert!(!origin_allowed_with(
            "https://evil.saliminn.my",
            "saliminn.my",
            Environment::Staging,
            false,
            &allowed,
        ));
        assert!(!origin_allowed_with(
            "http://localhost:3000",
            "localhost",
            Environment::Staging,
            false,
            &allowed,
        ));
        assert!(!origin_allowed_with(
            "tauri://localhost",
            "localhost",
            Environment::Staging,
            false,
            &allowed,
        ));
    }

    #[test]
    fn supports_ed25519_cose_key_and_flow_aware_uv() {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("ed25519 keygen");
        let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("ed25519 kp");
        let pub_bytes = kp.public_key().as_ref();

        // Build COSE OKP Ed25519 key: { 1: 1, 3: -8, -1: 6, -2: bstr(32) }
        let mut cose = vec![0xa4, 0x01, 0x01, 0x03, 0x27, 0x20, 0x06, 0x21, 0x58, 0x20];
        cose.extend_from_slice(pub_bytes);

        let parsed = parse_cose_public_key(&cose).expect("ed25519 cose parses");
        assert_eq!(parsed, pub_bytes);

        let msg = b"webauthn-challenge-payload";
        let sig = kp.sign(msg);
        assert!(verify_stored_public_key(&parsed, msg, sig.as_ref()).is_ok());

        // Base64url round-trip uses URL_SAFE_NO_PAD
        let b64 = base64url_encode(sig.as_ref());
        assert!(!b64.contains('='));
        assert_eq!(decode_base64url(&b64).expect("b64 decode"), sig.as_ref());

        // UV flag check: UP-only (0x01) passes step-up (require_uv=false), fails login (require_uv=true)
        let mut auth_data = Vec::from(Sha256::digest(b"localhost").as_slice());
        auth_data.push(0x01); // UP only
        auth_data.extend_from_slice(&1u32.to_be_bytes());
        assert!(validate_auth_data_prefix(&auth_data, "localhost", false, false).is_ok());
        assert!(validate_auth_data_prefix(&auth_data, "localhost", false, true).is_err());
    }
}
