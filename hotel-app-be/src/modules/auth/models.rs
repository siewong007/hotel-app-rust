//! Authentication-related models

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::models::RouteAccessPolicy;
use crate::models::UserResponse;

/// Username vocabulary for self-registration. Deliberately narrow: usernames
/// are echoed into audit exports and admin UIs.
pub(crate) static USERNAME_PATTERN: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"^[A-Za-z0-9._-]+$").expect("valid regex"));
use crate::utils::sanitization::Sanitizer;
use validator::{Validate, ValidationError, ValidationErrors};

/// Login request
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct LoginRequest {
    #[validate(length(min = 1, message = "Username is required"))]
    pub username: String,
    #[validate(length(min = 1, message = "Password is required"))]
    pub password: String,
    pub totp_code: Option<String>,
}

/// First-step login lookup: does this username or email belong to an active account?
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct LoginLookupRequest {
    #[validate(length(min = 1, message = "Username or email is required"))]
    pub username: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LoginLookupResponse {
    pub exists: bool,
}

/// Google Identity Services credential exchange request.
#[derive(Deserialize, Validate)]
pub struct GoogleLoginRequest {
    #[validate(length(min = 1, message = "Google credential is required"))]
    pub credential: String,
    /// Required when this sign-in creates a guest account. Existing Google
    /// sessions omit it; a first-time create without Booking Terms + Privacy
    /// Notice consent is rejected.
    #[serde(default)]
    pub consents: Vec<crate::modules::consent::models::ConsentAcceptance>,
    #[serde(default)]
    pub marketing_opt_in: bool,
}

// A Google credential is a bearer token and must not appear in debug logs.
impl std::fmt::Debug for GoogleLoginRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoogleLoginRequest")
            .field("credential", &"<redacted>")
            .field("consents", &self.consents.len())
            .field("marketing_opt_in", &self.marketing_opt_in)
            .finish()
    }
}

/// Guest contact details supplied after Google sign-in.
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct CompleteGuestProfileRequest {
    #[validate(
        length(max = 50, message = "First name must be at most 50 characters"),
        custom(function = "validate_trimmed_guest_name")
    )]
    pub first_name: String,
    #[validate(
        length(max = 50, message = "Last name must be at most 50 characters"),
        custom(function = "validate_trimmed_guest_name")
    )]
    pub last_name: String,
    #[validate(custom(function = "validate_guest_phone"))]
    pub phone: String,
    #[validate(length(max = 255, message = "Address is too long"))]
    pub address_line1: Option<String>,
}

impl CompleteGuestProfileRequest {
    pub fn normalize_and_validate(&mut self) -> Result<(), ValidationErrors> {
        self.validate()?;

        self.first_name = Sanitizer::sanitize_guest_name(&self.first_name);
        self.last_name = Sanitizer::sanitize_guest_name(&self.last_name);
        self.phone = Sanitizer::sanitize_phone(&self.phone);
        self.address_line1 = self
            .address_line1
            .take()
            .map(|address| Sanitizer::sanitize_text(address.trim()))
            .filter(|address| !address.is_empty());

        self.validate()
    }
}

pub(crate) fn validate_trimmed_guest_name(value: &str) -> Result<(), ValidationError> {
    if Sanitizer::sanitize_guest_name(value).is_empty() {
        return Err(ValidationError::new("required"));
    }

    Ok(())
}

pub(crate) fn validate_guest_phone(value: &str) -> Result<(), ValidationError> {
    let value = value.trim();
    if value.is_empty()
        || !value.chars().all(|character| {
            character.is_ascii_digit() || matches!(character, '+' | ' ' | '-' | '(' | ')')
        })
        || value.matches('+').count() > 1
        || value.find('+').is_some_and(|index| index != 0)
    {
        return Err(ValidationError::new("invalid_phone"));
    }

    let phone = Sanitizer::sanitize_phone(value);
    let digits = phone.trim_start_matches('+');

    if (8..=15).contains(&digits.len())
        && digits.chars().all(|character| character.is_ascii_digit())
    {
        Ok(())
    } else {
        Err(ValidationError::new("invalid_phone"))
    }
}

#[cfg(test)]
mod google_guest_profile_tests {
    use super::CompleteGuestProfileRequest;
    use validator::Validate;

    fn request(first_name: &str, last_name: &str, phone: &str) -> CompleteGuestProfileRequest {
        CompleteGuestProfileRequest {
            first_name: first_name.to_string(),
            last_name: last_name.to_string(),
            phone: phone.to_string(),
            address_line1: None,
        }
    }

    #[test]
    fn complete_guest_profile_rejects_whitespace_only_names() {
        assert!(request("  ", "Rahman", "+60123456789").validate().is_err());
        assert!(request("Aisha", "\t", "+60123456789").validate().is_err());
    }

    #[test]
    fn complete_guest_profile_rejects_a_phone_without_digits() {
        assert!(
            request("Aisha", "Rahman", "phone-number")
                .validate()
                .is_err()
        );
    }

    #[test]
    fn complete_guest_profile_rejects_letters_in_a_phone_number() {
        assert!(
            request("Aisha", "Rahman", "abc12345678")
                .validate()
                .is_err()
        );
    }

    #[test]
    fn complete_guest_profile_normalization_rejects_raw_invalid_phone_characters() {
        let mut letters = request("Aisha", "Rahman", "abc12345678");
        let mut repeated_plus = request("Aisha", "Rahman", "++60123456789");

        assert!(letters.normalize_and_validate().is_err());
        assert!(repeated_plus.normalize_and_validate().is_err());
    }

    #[test]
    fn complete_guest_profile_requires_eight_to_fifteen_phone_digits() {
        assert!(request("Aisha", "Rahman", "1234567").validate().is_err());
        assert!(
            request("Aisha", "Rahman", "1234567890123456")
                .validate()
                .is_err()
        );
        assert!(request("Aisha", "Rahman", "12345678").validate().is_ok());
        assert!(
            request("Aisha", "Rahman", "123456789012345")
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn complete_guest_profile_normalizes_a_formatted_valid_phone() {
        let mut input = request(" Aisha ", " Rahman ", "+60 (12) 345-6789");

        input.normalize_and_validate().unwrap();

        assert_eq!(input.first_name, "Aisha");
        assert_eq!(input.last_name, "Rahman");
        assert_eq!(input.phone, "+60123456789");
    }
}

/// Authentication response after login
#[derive(Debug, Serialize, Deserialize)]
pub struct AuthResponse {
    pub access_token: String,
    pub user: UserResponse,
    pub roles: Vec<String>,
    pub permissions: Vec<String>,
    pub route_policies: Vec<RouteAccessPolicy>,
    pub is_first_login: bool,
    /// Set only when this login consumed a 2FA recovery code: how many
    /// recovery codes remain afterwards, so the client can warn the user
    /// to regenerate when the supply runs low.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_codes_remaining: Option<usize>,
    /// Whether the account's guest-contact details are complete. Always
    /// `true` for non-guest accounts. See
    /// `services::profile::completion_for_user`, the single source of this
    /// verdict — both this response and `POST /profile/complete` must agree.
    pub profile_complete: bool,
    /// The guest-contact fields still missing when `profile_complete` is
    /// `false` (e.g. `"first_name"`, `"last_name"`, `"phone"`).
    pub missing_profile_fields: Vec<String>,
    /// This account's role requires two-factor authentication, no factor is
    /// enrolled yet, and the grace period has not expired. The session is
    /// valid; the client must route the user to 2FA enrolment. Once the
    /// deadline passes the sign-in fails with
    /// `ApiError::TwoFactorEnrollmentRequired` instead.
    #[serde(default)]
    pub two_factor_enrollment_required: bool,
    /// When that grace period ends. Set only alongside
    /// `two_factor_enrollment_required`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub two_factor_enrollment_deadline: Option<DateTime<Utc>>,
}

/// Current user's dynamic access snapshot.
#[derive(Debug, Serialize, Deserialize)]
pub struct AccessSnapshot {
    pub roles: Vec<String>,
    pub permissions: Vec<String>,
    pub route_policies: Vec<RouteAccessPolicy>,
}

/// Refresh token request.
///
/// The refresh token is transported via an `HttpOnly` cookie, not the JSON body,
/// so this struct is constructed server-side from the cookie value.
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct RefreshTokenRequest {
    #[validate(length(min = 32, max = 512, message = "Invalid refresh token"))]
    pub refresh_token: String,
}

/// Refresh token response.
///
/// `access_token` is returned in the JSON body; `refresh_token` is set on an
/// `HttpOnly` cookie by the route handler and is never serialized to the client.
#[derive(Debug, Serialize, Deserialize)]
pub struct RefreshTokenResponse {
    pub access_token: String,
    #[serde(skip_serializing)]
    pub refresh_token: String,
}

/// A currently active login session, backed by a rotating refresh-token record.
/// The refresh-token value itself is never included in this response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSessionInfo {
    pub id: String,
    pub user_agent: Option<String>,
    pub ip_address: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: DateTime<Utc>,
    pub is_current: bool,
    /// Human-readable approximate place, derived from the timezone the browser
    /// reported at sign-in (`Asia/Kuala_Lumpur` -> `Kuala Lumpur`). NOT an IP
    /// geolocation — there is no such lookup anywhere in this codebase, and the
    /// IP itself is masked before it leaves the server.
    pub location: Option<String>,
    /// The raw IANA zone behind `location`, so a caller can render the precise
    /// value rather than re-deriving it from the label.
    pub timezone: Option<String>,
}

/// Registration request
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct RegisterRequest {
    // Character-class rule: usernames land in audit CSV exports (see
    // export_audit_logs_csv), and an anonymous registrant planting
    // `=HYPERLINK(...)` as a username is the sharpest injection path. The
    // csv_cell guard already neutralises formulas; this closes the door too.
    #[validate(regex(
        path = *USERNAME_PATTERN,
        message = "Username may only contain letters, digits, dots, underscores and dashes"
    ))]
    #[validate(length(
        min = 3,
        max = 50,
        message = "Username must be between 3 and 50 characters"
    ))]
    pub username: String,
    #[validate(email(message = "Invalid email format"))]
    pub email: Option<String>,
    #[validate(length(
        min = 8,
        max = 100,
        message = "Password must be at least 8 characters long"
    ))]
    pub password: String,
    pub full_name: Option<String>,
    #[validate(length(min = 1, max = 50, message = "First name is required"))]
    pub first_name: String,
    #[validate(length(min = 1, max = 50, message = "Last name is required"))]
    pub last_name: String,
    #[validate(length(
        min = 8,
        max = 16,
        message = "Phone number must contain between 8 and 15 digits"
    ))]
    pub phone: String,
    #[validate(length(max = 255, message = "Address is too long"))]
    pub address_line1: Option<String>,
    /// Consent decisions taken on the registration form. The Booking Terms and
    /// the Privacy Notice are mandatory here — `consent::validation` rejects the
    /// request if either is missing, refused, or pinned to a superseded
    /// version, so a client that stops sending these cannot quietly create
    /// accounts with no provable consent.
    #[serde(default)]
    pub consents: Vec<crate::modules::consent::models::ConsentAcceptance>,
    /// Optional marketing opt-in. Recorded through the notification consent
    /// ledger rather than `consent_records`; see
    /// `communications::service::record_signup_marketing_consent`.
    #[serde(default)]
    pub marketing_opt_in: bool,
}

/// Email verification confirmation
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct EmailVerificationConfirm {
    #[validate(length(min = 32, max = 256, message = "Invalid verification token"))]
    pub token: String,
}

/// Resend verification email request
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct ResendVerificationRequest {
    #[validate(email(message = "Invalid email format"))]
    pub email: String,
}

// Two-Factor Authentication models

/// Request to setup 2FA
#[derive(Debug, Serialize, Deserialize)]
pub struct TwoFactorSetupRequest {
    /// Proof of a pre-existing credential, never the newly generated factor.
    #[serde(default)]
    pub password: Option<String>,
}

/// Request to enable 2FA
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct TwoFactorEnableRequest {
    /// Required again so legacy pending setups cannot bypass re-authentication.
    #[serde(default)]
    pub password: Option<String>,
    #[validate(length(min = 6, max = 12, message = "Invalid 2FA code"))]
    pub code: String,
    // The 64-hex-char challenge minted by /2fa/setup (AuthService::generate_refresh_token);
    // proves the enable follows a setup on this account within the challenge TTL.
    #[validate(length(equal = 64, message = "Invalid challenge code"))]
    pub challenge_code: String,
}

/// Request to disable 2FA
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct TwoFactorDisableRequest {
    // Accepts either a 6-digit TOTP code or a 23-char dashed recovery code
    // (XXXXX-XXXXX-XXXXX-XXXXX as produced by generate_backup_codes).
    #[validate(length(min = 6, max = 32, message = "Invalid 2FA code"))]
    pub code: String,
    /// Account password required alongside the 2FA code on password-bearing
    /// accounts so a stolen session + single TOTP cannot silently turn off 2FA.
    #[serde(default)]
    pub password: Option<String>,
}

/// 2FA status response
#[derive(Debug, Serialize, Deserialize)]
pub struct TwoFactorStatusResponse {
    pub enabled: bool,
    pub has_backup_codes: bool,
    pub backup_codes_remaining: usize,
    /// When the current set of recovery codes was issued, so the holder can
    /// tell a set they saved recently from one they can no longer find.
    /// `None` when 2FA is off, or when the issuing event has aged out of the
    /// retained audit partitions.
    pub backup_codes_generated_at: Option<DateTime<Utc>>,
}

/// 2FA verification request
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct TwoFactorVerifyRequest {
    #[validate(length(min = 6, max = 20, message = "Invalid 2FA code"))]
    pub code: String,
}

/// Request to regenerate backup codes
#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct RegenerateBackupCodesRequest {
    #[validate(length(min = 6, max = 20, message = "Invalid 2FA code"))]
    pub code: String,
    #[validate(length(min = 1, max = 128, message = "Password is required"))]
    pub password: Option<String>,
}

// Passkey models

/// Start passkey registration
#[derive(Debug, Serialize, Deserialize)]
pub struct PasskeyRegistrationStart {
    pub username: String,
    /// Step-up re-authentication. A passkey is a permanent credential that
    /// satisfies 2FA on its own, so minting one must cost more than an
    /// already-open session — otherwise any hijacked session becomes a
    /// durable, 2FA-bypassing account takeover.
    #[serde(default)]
    pub password: Option<String>,
    /// Alternative to `password` when registering a passwordless passkey.
    #[serde(default)]
    pub totp_code: Option<String>,
}

/// Request payload for deleting a passkey (requires step-up re-authentication).
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PasskeyDeleteRequest {
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub totp_code: Option<String>,
}

/// Finish passkey registration
#[derive(Debug, Serialize, Deserialize)]
pub struct PasskeyRegistrationFinish {
    pub username: String,
    pub credential: String,
    pub challenge: String,
    pub device_name: Option<String>,
}

/// Start passkey login
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PasskeyLoginStart {
    #[serde(default)]
    pub username: String,
}

/// Finish passkey login
#[derive(Debug, Serialize, Deserialize)]
pub struct PasskeyLoginFinish {
    #[serde(default)]
    pub username: String,
    pub credential_id: String,
    pub authenticator_data: String,
    pub client_data_json: String,
    pub signature: String,
    pub challenge: String,
}

/// Start a passkey ceremony as the second factor of a password sign-in.
/// `mfa_token` is the token the `two_factor_required` answer carried; it binds
/// the ceremony to the user who just passed the password check. No `Debug`
/// derive, so the token cannot reach a log line through `{:?}`.
#[derive(Deserialize)]
pub struct PasskeySecondFactorStart {
    pub mfa_token: String,
}

/// Finish a passkey ceremony as the second factor of a password sign-in.
#[derive(Deserialize)]
pub struct PasskeySecondFactorFinish {
    pub mfa_token: String,
    pub credential_id: String,
    pub authenticator_data: String,
    pub client_data_json: String,
    pub signature: String,
    pub challenge: String,
}

/// Stored passkey credential
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Passkey {
    pub id: Uuid,
    pub user_id: i64,
    pub credential_id: Vec<u8>,
    pub public_key: Vec<u8>,
    pub counter: i64,
    pub device_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// Passkey info for display
#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct PasskeyInfo {
    pub id: Uuid,
    pub credential_id: String,
    pub device_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// Raw passkey info row before credential IDs are encoded for clients.
#[derive(Debug, FromRow)]
pub struct PasskeyInfoRow {
    pub id: Uuid,
    pub credential_id: Vec<u8>,
    pub device_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// Input for updating passkey
#[derive(Debug, Serialize, Deserialize)]
pub struct PasskeyUpdateInput {
    pub device_name: String,
}
