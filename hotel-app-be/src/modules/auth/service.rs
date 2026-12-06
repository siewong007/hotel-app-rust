//! Authentication business workflows.

use super::repository::AuthRepository;
use crate::core::auth::AuthService;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::core::settings_cache;
use crate::models::AuditEvent;
use crate::models::{
    AccessSnapshot, AuthResponse, EmailVerificationConfirm, LoginLookupRequest,
    LoginLookupResponse, LoginRequest, RefreshTokenRequest, RefreshTokenResponse, RegisterRequest,
    ResendVerificationRequest, User, UserResponse,
};
use crate::modules::communications::service as communications_service;
use crate::modules::consent::models::{ConsentDocument, ConsentSource};
use crate::modules::consent::service::{self as consent_service, ConsentContext, ConsentSubject};
use crate::modules::consent::validation as consent_validation;
use crate::modules::passkey::repository::PasskeyRepository;
use crate::modules::rbac::repository::RbacRepository;
use crate::modules::settings::repository::SettingsRepository;
use crate::services::account_emails;
use crate::services::audit::AuditLog;
use crate::services::google_identity;
use crate::utils::sanitization::Sanitizer;
use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use validator::Validate;

/// Login refusal for an account with no password (created via Google sign-in).
/// The frontend matches this exact text to show a translated message.
/// Precomputed cost-12 bcrypt hash used for dummy verification when a login
/// identifier is missing or passwordless so timing matches real password checks.
const DUMMY_PASSWORD_HASH: &str = "$2b$12$paebF.90tFowf.mlBSqRMOq7x7BPEsRUcx154TZ9llqwgel52js9K";

pub const GOOGLE_SIGN_IN_ONLY_MESSAGE: &str = "This account uses Google sign-in";

/// Re-authenticate an already-authenticated user before a high-value account
/// change (currently: registering a passkey).
///
/// Accepts the account password (plus a single-use TOTP code when 2FA is
/// enabled), or a single-use TOTP code on passwordless accounts. An account
/// with neither factor is refused rather than waved through.
pub(crate) async fn ensure_step_up(
    pool: &DbPool,
    user_id: i64,
    password: Option<&str>,
    totp_code: Option<&str>,
) -> Result<(), ApiError> {
    let stored_hash = AuthRepository::password_hash(pool, user_id).await?;
    let (enabled, stored) = AuthRepository::two_factor_state(pool, user_id).await?;
    let two_factor_enabled = enabled.unwrap_or(false);

    if stored_hash.is_none() && !two_factor_enabled {
        return Err(ApiError::BadRequest(
            "Set a password or enable two-factor authentication before performing this action."
                .to_string(),
        ));
    }

    if let Some(hash) = stored_hash.as_deref() {
        let password_ok = match password.filter(|value| !value.is_empty()) {
            Some(supplied) => AuthService::verify_password(supplied, hash)
                .await
                .unwrap_or(false),
            None => false,
        };
        if !password_ok {
            return Err(ApiError::Unauthorized(if two_factor_enabled {
                "Re-enter your password and two-factor code to continue.".to_string()
            } else {
                "Re-enter your password to continue.".to_string()
            }));
        }
        if !two_factor_enabled {
            return Ok(());
        }
    }

    // Password factor already cleared (or account is passwordless); consume the
    // single-use TOTP step only after that check so a wrong password never spends
    // a valid authenticator code.
    if let (Some(code), Some(stored_secret)) =
        (totp_code.filter(|c| !c.is_empty()), stored.as_deref())
        && let Ok(secret) = AuthService::decrypt_stored_totp_secret(stored_secret)
        && AuthService::verify_and_consume_totp_code(pool, user_id, &secret, code)
            .await
            .unwrap_or(false)
    {
        return Ok(());
    }

    Err(ApiError::Unauthorized(if stored_hash.is_some() {
        "Re-enter your password and two-factor code to continue.".to_string()
    } else {
        "Enter your two-factor code to continue.".to_string()
    }))
}

/// How long the token that carries a verified password into the sign-in
/// second-factor step stays valid.
pub const LOGIN_MFA_TTL_MINUTES: i64 = 5;

/// Count one failed sign-in attempt (wrong password or wrong second factor)
/// against the account. Locks the account — and revokes its sessions — when
/// the configured maximum is reached, returning the lockout error; otherwise
/// returns how many attempts remain.
pub(crate) async fn record_failed_login(
    pool: &DbPool,
    user_id: i64,
    username: &str,
    reason: &str,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
) -> Result<i32, ApiError> {
    let max_attempts = AuthRepository::max_login_attempts(pool).await;
    // One atomic statement increments and decides the lockout, so
    // concurrent guesses each cost exactly one increment.
    let (attempts_now, is_locked) = AuthRepository::register_failed_login(
        pool,
        user_id,
        max_attempts,
        Utc::now() + Duration::minutes(30),
    )
    .await?;

    if is_locked {
        AuthService::revoke_all_user_tokens(pool, user_id)
            .await
            .map_err(|error| {
                ApiError::Database(format!("Failed to revoke locked-user sessions: {error}"))
            })?;
        // The second-factor token is a half-finished sign-in; a lock ends it.
        let _ = AuthRepository::clear_login_mfa_challenge(pool, user_id).await;

        let _ = AuditLog::log_login_failure(
            pool,
            username,
            "Account locked after max attempts",
            ip_address.map(str::to_string),
            user_agent.map(str::to_string),
        )
        .await;
        return Err(ApiError::TooManyRequests(
            "Account locked due to too many failed login attempts. Try again in 30 minutes."
                .to_string(),
        ));
    }

    let _ = AuditLog::log_login_failure(
        pool,
        username,
        reason,
        ip_address.map(str::to_string),
        user_agent.map(str::to_string),
    )
    .await;
    Ok((max_attempts - attempts_now).max(0))
}

/// The second-factor methods an account can finish signing in with, in the
/// order the sign-in page offers them. `backup_code` is listed only while the
/// account still holds unspent backup codes; the page shows it behind a link,
/// never as a primary method.
pub fn available_second_factor_methods(
    has_totp: bool,
    has_passkey: bool,
    backup_codes_remaining: usize,
) -> Vec<String> {
    let mut methods = Vec::with_capacity(3);
    if has_totp {
        methods.push("totp".to_string());
    }
    if has_passkey {
        methods.push("passkey".to_string());
    }
    // Backup codes are verified on the authenticator path, so they only work
    // for an account that has an authenticator enrolled.
    if has_totp && backup_codes_remaining > 0 {
        methods.push("backup_code".to_string());
    }
    methods
}

/// Mint the short-lived, single-use token proving this user just passed the
/// password check, and build the `two_factor_required` answer around it.
/// Only the token's SHA-256 is stored, like refresh tokens.
async fn two_factor_required(
    pool: &DbPool,
    user: &User,
    has_totp: bool,
    has_passkey: bool,
) -> Result<ApiError, ApiError> {
    let token = AuthService::generate_refresh_token();
    AuthRepository::upsert_login_mfa_challenge(
        pool,
        user.id,
        &AuthService::hash_refresh_token(&token),
        Utc::now() + Duration::minutes(LOGIN_MFA_TTL_MINUTES),
    )
    .await?;
    let backup_codes_remaining = user
        .two_factor_recovery_codes
        .as_ref()
        .map_or(0, |codes| codes.len());
    Ok(ApiError::TwoFactorRequired {
        mfa_token: token.into(),
        available_methods: available_second_factor_methods(
            has_totp,
            has_passkey,
            backup_codes_remaining,
        ),
    })
}

/// Reject a login attempt against a locked account, clearing the lock when it
/// has already elapsed.
///
/// Shared by the password and passkey login paths. Passkey login previously
/// had no lock check at all, so a locked-out account stayed fully usable
/// through that entry point — the two paths must apply the same rule or the
/// lockout is only as strong as its weakest door.
pub(crate) async fn ensure_not_locked(
    pool: &DbPool,
    user_id: i64,
    username: &str,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
) -> Result<(), ApiError> {
    let (is_locked, locked_until, _) = AuthRepository::login_lock_state(pool, user_id).await?;
    let now = Utc::now();
    if let Some(until) = locked_until {
        if now < until {
            let remaining_mins = (until - now).num_minutes() + 1;
            let _ = AuditLog::log_login_failure(
                pool,
                username,
                "Account locked",
                ip_address.map(str::to_string),
                user_agent.map(str::to_string),
            )
            .await;
            return Err(ApiError::TooManyRequests(format!(
                "Account is locked due to too many failed attempts. Try again in {} minute(s).",
                remaining_mins
            )));
        }
        let _ = AuthRepository::unlock_user(pool, user_id).await;
    } else if is_locked.unwrap_or(false) {
        let _ = AuditLog::log_login_failure(
            pool,
            username,
            "Account locked",
            ip_address.map(str::to_string),
            user_agent.map(str::to_string),
        )
        .await;
        return Err(ApiError::Unauthorized("Account is locked".to_string()));
    }
    Ok(())
}

/// First-step login check. Deliberately constant for every well-formed
/// identifier: returning the real answer would let anyone enumerate which
/// usernames/emails map to active accounts. The client always proceeds to the
/// password step, where unknown identifiers fail with the same generic
/// "Invalid credentials" as a wrong password.
pub async fn lookup_login_identifier(
    _pool: &DbPool,
    req: LoginLookupRequest,
) -> Result<LoginLookupResponse, ApiError> {
    req.validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;

    Ok(LoginLookupResponse {
        exists: !req.username.trim().is_empty(),
    })
}

/// Authenticates a user. Returns the `AuthResponse` (access token + profile) plus
/// the freshly minted refresh token as a separate `String`; the route handler
/// sets that token on an `HttpOnly` cookie and never includes it in the JSON body.
pub async fn login(
    pool: &DbPool,
    req: LoginRequest,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
    client_timezone: Option<&str>,
) -> Result<(AuthResponse, String), ApiError> {
    req.validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;

    // The caller already resolved these (routes/auth.rs uses extract_client_ip)
    // and they are passed to `store_refresh_token` below. Every login audit row
    // used to discard them, which made "one IP against many accounts"
    // unanswerable from audit_logs -- only "many attempts on one account".
    let audit_ip = || ip_address.map(str::to_string);
    let audit_ua = || user_agent.map(str::to_string);

    let user = AuthRepository::find_user_by_login(pool, &req.username).await?;
    let user = match user {
        Some(user) if user.is_active => user,
        Some(_) => {
            let _ = AuthService::verify_password(&req.password, DUMMY_PASSWORD_HASH).await;
            let _ = AuditLog::log_login_failure(
                pool,
                &req.username,
                "Account is inactive",
                audit_ip(),
                audit_ua(),
            )
            .await;
            // Same message as a wrong password: a distinct response would
            // enumerate which identifiers map to real (disabled) accounts.
            return Err(ApiError::Unauthorized("Invalid credentials".to_string()));
        }
        None => {
            let _ = AuthService::verify_password(&req.password, DUMMY_PASSWORD_HASH).await;
            let _ = AuditLog::log_login_failure(
                pool,
                &req.username,
                "User not found",
                audit_ip(),
                audit_ua(),
            )
            .await;
            return Err(ApiError::Unauthorized("Invalid credentials".to_string()));
        }
    };

    let password_hash = AuthRepository::password_hash(pool, user.id).await?;
    let Some(password_hash) = password_hash else {
        // Passwordless account (Google sign-in): run a cost-matched dummy
        // bcrypt check and return the same generic error as an unknown
        // identifier so /auth/login cannot enumerate Google-linked emails.
        let _ = AuthService::verify_password(&req.password, DUMMY_PASSWORD_HASH).await;
        return Err(ApiError::Unauthorized("Invalid credentials".to_string()));
    };

    let valid = AuthService::verify_password(&req.password, &password_hash)
        .await
        .map_err(|_| ApiError::Internal("Password verification failed".to_string()))?;

    if !valid {
        let already_locked =
            ensure_not_locked(pool, user.id, &req.username, ip_address, user_agent)
                .await
                .is_err();
        if !already_locked {
            // Count the miss, but mask any lockout response with 401 so
            // unauthenticated password guesses cannot probe account lock state.
            let _ = record_failed_login(
                pool,
                user.id,
                &req.username,
                "Invalid password",
                ip_address,
                user_agent,
            )
            .await;
        }
        return Err(ApiError::Unauthorized("Invalid credentials".to_string()));
    }

    // Only enforce lockout explicitly AFTER the password verified so
    // unauthenticated probes cannot learn lock status from HTTP 429.
    ensure_not_locked(pool, user.id, &req.username, ip_address, user_agent).await?;

    // Checked only after the password verifies: reporting an unverified
    // account any earlier would confirm the identifier is registered to
    // anyone who probes it.
    let skip_email_verification = crate::core::config::get().skip_email_verification;
    if !skip_email_verification && !user.is_verified {
        return Err(ApiError::Unauthorized(
            "Please verify your email address before logging in. Check your email for the verification link.".to_string()
        ));
    }

    let (two_factor_enabled, two_factor_secret) =
        AuthRepository::two_factor_state(pool, user.id).await?;
    let has_totp = two_factor_enabled.unwrap_or(false);
    // A registered passkey is a second factor in its own right (the 2FA
    // enrolment policy already counts it), so a password alone must not
    // complete a sign-in for an account that has one: the passkey has to be
    // presented through the second-factor step.
    let has_passkey = PasskeyRepository::passkey_count(pool, user.id).await? > 0;
    // Set only when this login consumed a recovery code (the lost-authenticator
    // path); carried through to the response so the client can warn the user.
    let mut recovery_codes_remaining: Option<usize> = None;
    if has_totp || has_passkey {
        // A code only means something to an account with an authenticator; a
        // passkey-only account must finish with its passkey.
        let submitted_code = req
            .totp_code
            .as_deref()
            .map(str::trim)
            .filter(|code| !code.is_empty() && has_totp);
        let Some(submitted_code) = submitted_code else {
            let _ = AuditLog::log_login_failure(
                pool,
                &req.username,
                "2FA code not provided",
                audit_ip(),
                audit_ua(),
            )
            .await;
            return Err(two_factor_required(pool, &user, has_totp, has_passkey).await?);
        };

        let stored = two_factor_secret
            .ok_or_else(|| ApiError::Internal("2FA secret missing".to_string()))?;
        let secret =
            AuthService::decrypt_stored_totp_secret(&stored).map_err(ApiError::Internal)?;
        // TOTP first, then recovery-code fallback — the same order the
        // 2FA-disable flow uses. Recovery codes must work here: this is the
        // only unauthenticated surface, so without it a user who lost their
        // authenticator is locked out despite holding valid codes.
        let valid_totp =
            match AuthService::verify_and_consume_totp_code(pool, user.id, &secret, submitted_code)
                .await
            {
                Ok(valid) => valid,
                Err(error) => {
                    log::warn!("TOTP verification errored for user {}: {error}", user.id);
                    false
                }
            };
        if !valid_totp {
            let recovery_codes = user.two_factor_recovery_codes.clone().unwrap_or_default();
            // check_recovery_code identifies the matching stored entry
            // (constant-time, hash or legacy plaintext); the guarded
            // consume_recovery_code then spends that exact entry atomically,
            // so a concurrent login replaying the same code loses the race
            // and falls through to the failure path below.
            let consumed = match AuthService::check_recovery_code(submitted_code, &recovery_codes) {
                Some(index) => {
                    AuthService::consume_recovery_code(pool, user.id, &recovery_codes[index])
                        .await
                        .map_err(|e| ApiError::Database(e.to_string()))?
                }
                None => None,
            };
            match consumed {
                Some(remaining) => {
                    recovery_codes_remaining = Some(remaining);
                    if remaining <= 3 {
                        log::warn!(
                            "User {} logged in with a 2FA recovery code; only {remaining} recovery code(s) remain",
                            user.id
                        );
                    }
                    let _ = AuditLog::log_event(
                        pool,
                        AuditEvent {
                            user_id: Some(user.id),
                            action: "two_factor_recovery_code_used",
                            resource_type: "user",
                            resource_id: Some(user.id),
                            details: Some(json!({
                                "context": "login",
                                "recovery_codes_remaining": remaining,
                            })),
                            ..Default::default()
                        },
                    )
                    .await;
                }
                None => {
                    // A wrong second factor costs an attempt exactly like a
                    // wrong password. It used to cost nothing, which left a
                    // password-holder free to guess six digits bounded only by
                    // the per-IP rate limit.
                    let attempts_remaining = record_failed_login(
                        pool,
                        user.id,
                        &req.username,
                        "Invalid 2FA code",
                        ip_address,
                        user_agent,
                    )
                    .await?;
                    return Err(ApiError::TwoFactorInvalid { attempts_remaining });
                }
            }
        }
        // Signed in by authenticator or backup code: a passkey token issued
        // for this attempt is no longer needed. Bookkeeping only.
        if let Err(error) = AuthRepository::clear_login_mfa_challenge(pool, user.id).await {
            log::warn!(
                "Failed to clear login MFA token for user {}: {error}",
                user.id
            );
        }
    }

    let _ = AuthRepository::reset_login_attempts(pool, user.id).await;

    if AuthService::needs_password_rehash(&password_hash)
        && let Ok(upgraded_hash) = AuthService::hash_password(&req.password).await
        && let Err(error) = crate::modules::users::repository::UserRepository::update_password_hash(
            pool,
            user.id,
            &upgraded_hash,
        )
        .await
    {
        log::warn!(
            "Failed transparent Argon2id password upgrade for user {}: {error}",
            user.id
        );
    }

    let login_method = if recovery_codes_remaining.is_some() {
        "password+2fa_recovery"
    } else if has_totp {
        "password+2fa"
    } else {
        "password"
    };
    let (mut response, refresh_token) =
        issue_authenticated_response(pool, &user, ip_address, user_agent, client_timezone).await?;
    response.recovery_codes_remaining = recovery_codes_remaining;
    let _ = AuditLog::log_login_success(pool, user.id, login_method, audit_ip(), audit_ua()).await;

    Ok((response, refresh_token))
}

/// Authenticates a guest from a verified Google ID token. The credential is
/// consumed only by Google verification and is never written to logs or audits.
///
/// Creating a new guest account requires the same Booking Terms + Privacy
/// Notice consent as password registration. An existing Google session does not.
pub async fn login_with_google(
    pool: &DbPool,
    credential: &str,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
    client_timezone: Option<&str>,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    marketing_opt_in: bool,
) -> Result<(AuthResponse, String), ApiError> {
    let identity = google_identity::verify_id_token(
        credential,
        crate::core::config::get().google_client_id.as_deref(),
    )
    .await?;
    let token_hash = AuthService::hash_refresh_token(credential);
    let expires_at = DateTime::from_timestamp(identity.expiry, 0)
        .unwrap_or_else(|| Utc::now() + Duration::hours(1));
    if !AuthRepository::consume_oauth_token(pool, &token_hash, expires_at).await? {
        return Err(ApiError::Unauthorized(
            "Google credential has already been used. Please sign in again.".to_string(),
        ));
    }
    let consent_context = ConsentContext {
        ip_address: ip_address.map(str::to_string),
        user_agent: user_agent.map(str::to_string),
    };
    let language_preference = consent_validation::preferred_locale(consents);
    let new_account = if consents.is_empty() {
        None
    } else {
        consent_validation::validate_locales(consents)?;
        consent_validation::require_consents(consents, consent_validation::REGISTRATION_REQUIRED)?;
        Some(super::repository::NewGoogleAccountConsent {
            consents,
            context: &consent_context,
            language_preference: &language_preference,
        })
    };
    let resolution =
        AuthRepository::resolve_google_guest(pool, &identity, new_account.as_ref()).await?;
    let user = resolution.user;
    if resolution.created
        && let Some(guest_id) = resolution.guest_id
    {
        communications_service::record_signup_marketing_consent(
            pool,
            guest_id,
            marketing_opt_in,
            "registration",
            Some(ConsentDocument::PrivacyNotice.current_version()),
            consent_context.ip_address.clone(),
            consent_context.user_agent.clone(),
        )
        .await?;
    }

    ensure_not_locked(pool, user.id, &user.username, ip_address, user_agent).await?;
    let (two_factor_enabled, _) = AuthRepository::two_factor_state(pool, user.id).await?;
    let has_totp = two_factor_enabled.unwrap_or(false);
    let has_passkey = PasskeyRepository::passkey_count(pool, user.id).await? > 0;
    if has_totp || has_passkey {
        return Err(two_factor_required(pool, &user, has_totp, has_passkey).await?);
    }
    let _ = AuthRepository::reset_login_attempts(pool, user.id).await;

    let response =
        issue_authenticated_response(pool, &user, ip_address, user_agent, client_timezone).await?;
    let _ = AuditLog::log_login_success(
        pool,
        user.id,
        "google",
        ip_address.map(str::to_string),
        user_agent.map(str::to_string),
    )
    .await;

    Ok(response)
}

/// Comma-separated role names whose members must have a second factor
/// enrolled. Empty — the default — disables the policy entirely.
const REQUIRE_TWO_FACTOR_ROLES: &str = "require_two_factor_roles";
/// Days an in-scope account may keep signing in before enrolment is enforced.
const REQUIRE_TWO_FACTOR_GRACE_DAYS: &str = "require_two_factor_grace_days";

/// Whether a sign-in satisfies the role-based two-factor enrolment policy.
enum TwoFactorPolicy {
    /// Out of scope, or a factor is already enrolled.
    Satisfied,
    /// In scope and unenrolled, inside a grace window ending at this instant.
    Grace(DateTime<Utc>),
    /// In scope, unenrolled, and out of time.
    Expired,
}

/// Applies the `require_two_factor_roles` policy to one sign-in.
///
/// The grace window runs from the later of the account's creation and the
/// moment an administrator last wrote `require_two_factor_roles`, so existing
/// staff get a full window when the policy is switched on and a new hire gets
/// one from their own start date. Editing the setting therefore restarts every
/// unenrolled user's window. That is deliberate: widening the policy must not
/// lock out a shift that never had a chance to enrol.
///
/// `Utc::now()` is right here despite the hotel-business-day rule — this is an
/// absolute security deadline, not a business date.
async fn two_factor_policy(
    pool: &DbPool,
    user: &User,
    roles: &[String],
) -> Result<TwoFactorPolicy, ApiError> {
    let configured = settings_cache::get_string(pool, REQUIRE_TWO_FACTOR_ROLES, "").await;
    let required: Vec<&str> = configured
        .split(',')
        .map(str::trim)
        .filter(|role| !role.is_empty())
        .collect();
    // Policy off: the common path costs nothing beyond one cached read.
    if required.is_empty() {
        return Ok(TwoFactorPolicy::Satisfied);
    }

    let in_scope = roles
        .iter()
        .any(|role| required.iter().any(|want| want.eq_ignore_ascii_case(role)))
        // A super admin bypasses RBAC outright, so omitting them would leave the
        // policy decorative on the most privileged account in the system.
        || crate::core::middleware::is_super_admin(pool, user.id).await?;
    if !in_scope {
        return Ok(TwoFactorPolicy::Satisfied);
    }

    // A passkey is a second factor in its own right — `services::passkey`
    // already treats one as satisfying 2FA — so demanding TOTP on top would
    // push users off a phishing-resistant credential onto a weaker one.
    if user.two_factor_enabled.unwrap_or(false)
        || PasskeyRepository::passkey_count(pool, user.id).await? > 0
    {
        return Ok(TwoFactorPolicy::Satisfied);
    }

    let grace_days = i64::from(
        settings_cache::get_i32(pool, REQUIRE_TWO_FACTOR_GRACE_DAYS, 14)
            .await
            .max(0),
    );
    let policy_since = SettingsRepository::updated_at(pool, REQUIRE_TWO_FACTOR_ROLES)
        .await?
        .unwrap_or_else(Utc::now);
    let deadline = policy_since.max(user.created_at) + Duration::days(grace_days);

    if Utc::now() < deadline {
        Ok(TwoFactorPolicy::Grace(deadline))
    } else {
        Ok(TwoFactorPolicy::Expired)
    }
}

pub(crate) async fn issue_authenticated_response(
    pool: &DbPool,
    user: &User,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
    client_timezone: Option<&str>,
) -> Result<(AuthResponse, String), ApiError> {
    let roles = AuthService::get_user_roles(pool, user.id)
        .await
        .map_err(|error| ApiError::Database(error.to_string()))?;

    // Enforced here rather than inside `login` so every door — password, Google
    // and passkey — is covered by construction: this is the only place a
    // session is minted. Checked before the refresh token and JWT exist, so a
    // refused sign-in leaves nothing behind to revoke.
    let two_factor_enrollment_deadline = match two_factor_policy(pool, user, &roles).await? {
        TwoFactorPolicy::Satisfied => None,
        TwoFactorPolicy::Grace(deadline) => {
            log::info!(
                "User {} signed in without an enrolled second factor; enrolment due {}",
                user.id,
                deadline
            );
            Some(deadline)
        }
        TwoFactorPolicy::Expired => {
            let _ = AuditLog::log_event(
                pool,
                AuditEvent {
                    user_id: Some(user.id),
                    action: "two_factor_enrollment_blocked",
                    resource_type: "user",
                    resource_id: Some(user.id),
                    ip_address: ip_address.map(str::to_string),
                    user_agent: user_agent.map(str::to_string),
                    ..Default::default()
                },
            )
            .await;
            return Err(ApiError::TwoFactorEnrollmentRequired);
        }
    };

    let permissions = AuthService::get_user_permissions(pool, user.id)
        .await
        .map_err(|error| ApiError::Database(error.to_string()))?;
    let route_policies = if crate::core::middleware::is_guest_only_user(pool, user.id).await? {
        Vec::new()
    } else {
        RbacRepository::find_all_route_access_policies(pool).await?
    };
    let refresh_token = AuthService::generate_refresh_token();
    let is_first_login = AuthRepository::is_first_login(pool, user.id)
        .await
        .unwrap_or(false);
    let session_id = AuthService::store_refresh_token(
        pool,
        user.id,
        &refresh_token,
        30,
        ip_address,
        user_agent,
        client_timezone,
    )
    .await
    .map_err(|error| ApiError::Database(format!("Failed to store refresh token: {error}")))?;
    // Keep the account under its live-session cap: scripts and test runs that
    // sign in without signing out otherwise pile up hundreds of sessions.
    super::session_retention::apply_cap_after_sign_in(
        pool,
        user.id,
        &session_id,
        ip_address,
        user_agent,
    )
    .await;
    let access_token = AuthService::generate_session_jwt(
        user.id,
        user.username.clone(),
        roles.clone(),
        session_id,
    )
    .map_err(|error| ApiError::Internal(format!("Token generation failed: {error}")))?;

    let _ = AuthRepository::update_last_login(pool, user.id).await;

    let profile_completion =
        crate::modules::profile::service::completion_for_user(pool, user.id).await?;

    Ok((
        AuthResponse {
            access_token,
            user: UserResponse::from(user.clone()),
            roles,
            permissions,
            route_policies,
            is_first_login,
            recovery_codes_remaining: None,
            profile_complete: profile_completion.complete,
            missing_profile_fields: profile_completion
                .missing_fields
                .into_iter()
                .map(str::to_string)
                .collect(),
            two_factor_enrollment_required: two_factor_enrollment_deadline.is_some(),
            two_factor_enrollment_deadline,
        },
        refresh_token,
    ))
}

pub async fn access_snapshot(pool: &DbPool, user_id: i64) -> Result<AccessSnapshot, ApiError> {
    let user = AuthRepository::find_user_by_id(pool, user_id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("User not found".to_string()))?;

    if !user.is_active {
        let _ = AuthService::revoke_all_user_tokens(pool, user.id).await;
        return Err(ApiError::Unauthorized("Account is inactive".to_string()));
    }

    let roles = AuthService::get_user_roles(pool, user.id)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let permissions = AuthService::get_user_permissions(pool, user.id)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    let route_policies = if crate::core::middleware::is_guest_only_user(pool, user.id).await? {
        Vec::new()
    } else {
        RbacRepository::find_all_route_access_policies(pool).await?
    };

    Ok(AccessSnapshot {
        roles,
        permissions,
        route_policies,
    })
}

pub async fn refresh_token(
    pool: &DbPool,
    req: RefreshTokenRequest,
) -> Result<RefreshTokenResponse, ApiError> {
    req.validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;

    let (user_id, session_id) = match AuthService::validate_refresh_token(pool, &req.refresh_token)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?
    {
        Some(session) => session,
        None => {
            if let Ok(Some((reused_user_id, reused_session_id))) =
                AuthService::revoke_session_if_reused_refresh_token(pool, &req.refresh_token).await
            {
                let _ = AuditLog::log_event(
                    pool,
                    AuditEvent {
                        user_id: Some(reused_user_id),
                        action: "refresh_token_reused",
                        resource_type: "session",
                        resource_id: None,
                        details: Some(json!({ "session_id": reused_session_id })),
                        ..Default::default()
                    },
                )
                .await;
            }
            return Err(ApiError::Unauthorized(
                "Invalid or expired refresh token".to_string(),
            ));
        }
    };

    let user = AuthRepository::find_user_by_id(pool, user_id)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("User not found".to_string()))?;

    if !user.is_active {
        let _ = AuthService::revoke_all_user_tokens(pool, user.id).await;
        return Err(ApiError::Unauthorized("Account is inactive".to_string()));
    }

    let (is_locked, locked_until, _) = AuthRepository::login_lock_state(pool, user.id).await?;
    let now = Utc::now();
    if let Some(until) = locked_until {
        if now < until {
            let remaining_mins = (until - now).num_minutes() + 1;
            let _ = AuthService::revoke_refresh_token(pool, &req.refresh_token).await;
            return Err(ApiError::TooManyRequests(format!(
                "Account is locked due to too many failed attempts. Try again in {} minute(s).",
                remaining_mins
            )));
        }
        let _ = AuthRepository::unlock_user(pool, user.id).await;
    } else if is_locked.unwrap_or(false) {
        let _ = AuthService::revoke_refresh_token(pool, &req.refresh_token).await;
        return Err(ApiError::Unauthorized("Account is locked".to_string()));
    }

    if !crate::core::config::get().skip_email_verification && !user.is_verified {
        return Err(ApiError::Unauthorized(
            "Please verify your email address before continuing.".to_string(),
        ));
    }

    let roles = AuthService::get_user_roles(pool, user.id)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    if matches!(
        two_factor_policy(pool, &user, &roles).await?,
        TwoFactorPolicy::Expired
    ) {
        let _ = AuthService::revoke_refresh_token(pool, &req.refresh_token).await;
        return Err(ApiError::TwoFactorEnrollmentRequired);
    }
    let new_refresh_token = AuthService::generate_refresh_token();

    let rotated = AuthService::rotate_refresh_token(
        pool,
        &session_id,
        &req.refresh_token,
        &new_refresh_token,
        30,
    )
    .await
    .map_err(|e| ApiError::Database(format!("Failed to rotate refresh token: {}", e)))?;
    if !rotated {
        if let Ok(Some((reused_user_id, reused_session_id))) =
            AuthService::revoke_session_if_reused_refresh_token(pool, &req.refresh_token).await
        {
            let _ = AuditLog::log_event(
                pool,
                AuditEvent {
                    user_id: Some(reused_user_id),
                    action: "refresh_token_reused",
                    resource_type: "session",
                    resource_id: None,
                    details: Some(json!({ "session_id": reused_session_id })),
                    ..Default::default()
                },
            )
            .await;
        }
        return Err(ApiError::Unauthorized(
            "Refresh token was already used or revoked".to_string(),
        ));
    }
    let access_token = AuthService::generate_session_jwt(
        user.id,
        user.username.clone(),
        roles.clone(),
        session_id,
    )
    .map_err(|e| ApiError::Internal(format!("Token generation failed: {}", e)))?;

    Ok(RefreshTokenResponse {
        access_token,
        refresh_token: new_refresh_token,
    })
}

pub async fn logout(
    pool: &DbPool,
    req: RefreshTokenRequest,
    ip_address: Option<&str>,
    user_agent: Option<&str>,
) -> Result<(), ApiError> {
    req.validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;

    let revoked = AuthService::revoke_refresh_token(pool, &req.refresh_token)
        .await
        .map_err(|e| ApiError::Database(format!("Failed to revoke token: {}", e)))?;

    // Sign-outs were the one half of the session lifecycle with no audit row.
    // Only a sign-out that actually ended a live session is recorded, so a
    // replayed or stale cookie does not write a misleading entry.
    if let Some((user_id, session_id)) = revoked {
        let _ =
            AuthService::revoke_guest_portal_sessions_if_no_active_sessions(pool, user_id).await;

        let _ = AuditLog::log_event(
            pool,
            AuditEvent {
                user_id: Some(user_id),
                action: "logout",
                resource_type: "user",
                resource_id: Some(user_id),
                details: Some(json!({ "session_id": session_id })),
                ip_address: ip_address.map(str::to_string),
                user_agent: user_agent.map(str::to_string),
            },
        )
        .await;
    }
    Ok(())
}

pub async fn register(
    pool: &DbPool,
    mut req: RegisterRequest,
    consent_context: &ConsentContext,
) -> Result<serde_json::Value, ApiError> {
    req.email = req
        .email
        .take()
        .map(|email| Sanitizer::sanitize_email(&email))
        .filter(|email| !email.is_empty());
    req.phone = Sanitizer::sanitize_phone(&req.phone);
    req.address_line1 = req
        .address_line1
        .take()
        .map(|address| Sanitizer::sanitize_text(address.trim()))
        .filter(|address| !address.is_empty());

    req.validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;

    // Consent is checked before any row is written. A request that has not
    // accepted the current Booking Terms and Privacy Notice is rejected here,
    // so there is no path that creates an account without provable consent.
    consent_validation::validate_locales(&req.consents)?;
    consent_validation::require_consents(&req.consents, consent_validation::REGISTRATION_REQUIRED)?;

    req.first_name = Sanitizer::sanitize_guest_name(&req.first_name);
    req.last_name = Sanitizer::sanitize_guest_name(&req.last_name);
    AuthService::validate_password(&req.password).map_err(ApiError::BadRequest)?;

    if AuthRepository::username_or_email_exists(pool, &req.username, req.email.as_deref()).await? {
        return Err(ApiError::BadRequest(
            "Username or email already exists".to_string(),
        ));
    }

    let password_hash = AuthService::hash_password(&req.password)
        .await
        .map_err(|_| ApiError::Internal("Password hashing failed".to_string()))?;

    let language_preference = consent_validation::preferred_locale(&req.consents);
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let (guest, user) =
        AuthRepository::register_guest_user(&mut tx, &req, &password_hash, &language_preference)
            .await?;
    consent_service::record_tx(
        &mut tx,
        ConsentSubject::user(user.id).with_guest(guest.id),
        &req.consents,
        ConsentSource::Registration,
        consent_context,
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    // Marketing goes to the notification consent ledger, which owns the
    // unsubscribe link. A refusal is recorded there explicitly rather than left
    // absent, so "asked and declined" stays distinguishable from "never asked".
    communications_service::record_signup_marketing_consent(
        pool,
        guest.id,
        req.marketing_opt_in,
        "registration",
        Some(ConsentDocument::PrivacyNotice.current_version()),
        consent_context.ip_address.clone(),
        consent_context.user_agent.clone(),
    )
    .await?;

    // Mints the token AND queues the mail carrying it. Best-effort: the account
    // is already committed, so a mail failure must not fail the registration —
    // the guest can ask for another link.
    if req.email.is_some() {
        account_emails::try_send_email_verification(pool, user.id).await;
    }

    let message = if req.email.is_some() {
        "Registration successful! Please check your email to verify your account."
    } else {
        "Registration successful! You can now log in with your username."
    };

    Ok(json!({
        "message": message,
        "user": {
            "id": user.id,
            "username": user.username,
            "email": req.email,
            "full_name": user.full_name,
            "user_type": user.user_type,
            "is_verified": user.is_verified,
        },
        "guest_id": guest.id
    }))
}

pub async fn verify_email(
    pool: &DbPool,
    req: EmailVerificationConfirm,
) -> Result<serde_json::Value, ApiError> {
    req.validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;

    let user_id = AuthService::verify_email_token(pool, &req.token)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    match user_id {
        Some(id) => Ok(json!({
            "message": "Email verified successfully",
            "user_id": id
        })),
        None => Err(ApiError::BadRequest(
            "Invalid or expired verification token".to_string(),
        )),
    }
}

pub async fn resend_verification(
    pool: &DbPool,
    req: ResendVerificationRequest,
) -> Result<serde_json::Value, ApiError> {
    req.validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let email = Sanitizer::sanitize_email(&req.email);

    let user = AuthRepository::find_user_by_email(pool, &email).await?;
    let Some(user) = user else {
        return Ok(generic_verification_response());
    };

    if user.is_verified {
        return Ok(generic_verification_response());
    }

    // The response is deliberately generic (it must not reveal whether an
    // address is registered), which is exactly why this used to be able to
    // claim "a new email has been sent" while sending nothing.
    account_emails::try_resend_email_verification(pool, user.id).await;

    Ok(generic_verification_response())
}

fn generic_verification_response() -> serde_json::Value {
    json!({
        "message": "If that account needs verification, a new email has been sent."
    })
}

/// What the public landing page needs to know about the visitor's session.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SessionHint {
    pub signed_in: bool,
    /// `staff` or `guest`; `None` when signed out.
    pub account: Option<&'static str>,
    pub display_name: Option<String>,
}

impl SessionHint {
    pub fn signed_out() -> Self {
        Self {
            signed_in: false,
            account: None,
            display_name: None,
        }
    }
}

/// Read-only session check for the landing page. It validates the refresh
/// token without rotating it (so it can never race the app's own refresh and
/// burn the session) and returns only a display label.
pub async fn session_hint(pool: &DbPool, refresh_token: Option<&str>) -> SessionHint {
    let Some(token) = refresh_token.filter(|t| !t.is_empty()) else {
        return SessionHint::signed_out();
    };
    let Ok(Some((user_id, _))) = AuthService::validate_refresh_token(pool, token).await else {
        return SessionHint::signed_out();
    };
    let Ok(Some(user)) = AuthRepository::find_user_by_id(pool, user_id).await else {
        return SessionHint::signed_out();
    };
    let skip_email_verification = crate::core::config::try_get()
        .map(|cfg| cfg.skip_email_verification)
        .unwrap_or(false);
    let locked_until_active = user
        .locked_until
        .is_some_and(|until| until > chrono::Utc::now());
    if !user.is_active
        || user.is_locked
        || locked_until_active
        || (!user.is_verified && !skip_email_verification)
    {
        return SessionHint::signed_out();
    }
    let account = match user.user_type {
        Some(crate::constants::UserType::Guest) => "guest",
        _ => "staff",
    };
    let display_name = user
        .full_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(&user.username)
        .chars()
        .take(80)
        .collect();
    SessionHint {
        signed_in: true,
        account: Some(account),
        display_name: Some(display_name),
    }
}
