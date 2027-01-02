//! Guest portal workflows

use axum::http::HeaderMap;
use chrono::{Duration, Utc};
use rand::RngExt;
use regex::Regex;
use sha2::{Digest, Sha256};

use super::repository::GuestPortalRepository;
use super::session_repository::GuestPortalSessionRepository;
use crate::core::auth::AuthService;
use crate::core::db::{DbPool, hotel_today};
use crate::core::error::ApiError;
use crate::core::rate_limiter::RateLimiters;
use crate::models::AuditEvent;
use crate::models::{
    Booking, GuestPortalBenefitsResponse, GuestPortalBookingResponse, GuestPortalBookingSummary,
    GuestPortalClaimAccountRequest, GuestPortalClaimAccountResponse, GuestPortalCreditsResponse,
    GuestPortalLoginResponse, GuestPortalMeResponse, GuestPortalMembershipResponse,
    GuestPortalPage, GuestPortalTransaction, GuestPortalVerifyRequest, GuestPortalVerifyResponse,
    PreCheckInUpdateRequest,
};
use crate::modules::auth::repository::{AuthRepository, ClaimGuestAccountValues};
use crate::modules::bookings::auto_checkin;
use crate::modules::communications::service as communications_service;
use crate::modules::consent::models::{ConsentDocument, ConsentSource};
use crate::modules::consent::service::{self as consent_service, ConsentContext, ConsentSubject};
use crate::modules::consent::validation as consent_validation;
use crate::services::audit::AuditLog;
use crate::utils::sanitization::Sanitizer;
use validator::Validate;

/// Generate a 256-bit random token as a hex string.
pub(crate) fn generate_session_token() -> String {
    let mut rng = rand::rng();
    let token_bytes: [u8; 32] = rng.random();
    hex::encode(token_bytes)
}

/// SHA-256 hash of a token, hex-encoded (matches the refresh-token scheme).
fn hash_session_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

const BOOKING_ACCESS_TOKEN_HASH_PREFIX: &str = "sha256:";

/// Value stored in `bookings.pre_checkin_token` for a newly issued token.
///
/// Prefixed so a database dump of the column cannot be replayed as the URL
/// token: the HTTP shape-check rejects `:`, and lookup never treats a prefixed
/// row as legacy plaintext.
pub(crate) fn persist_booking_access_token(token: &str) -> String {
    format!(
        "{BOOKING_ACCESS_TOKEN_HASH_PREFIX}{}",
        hash_session_token(token)
    )
}

/// Whether `presented` (the URL/header token) authenticates against `stored`
/// (`bookings.pre_checkin_token`). Hashed rows match the prefixed SHA-256;
/// pre-cutover plaintext rows still match the raw token.
pub(crate) fn booking_access_token_matches(presented: &str, stored: &str) -> bool {
    if stored.starts_with(BOOKING_ACCESS_TOKEN_HASH_PREFIX) {
        let digest = persist_booking_access_token(presented);
        constant_time_eq::constant_time_eq(stored.as_bytes(), digest.as_bytes())
    } else {
        constant_time_eq::constant_time_eq(stored.as_bytes(), presented.as_bytes())
    }
}

const VERIFY_BOOKING_FAILURE: &str =
    "Unable to verify booking details. Please check the booking number and name.";

fn verify_booking_failure() -> ApiError {
    ApiError::Unauthorized(VERIFY_BOOKING_FAILURE.to_string())
}

fn normalize_person_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn guest_name_matches(stored_nick_name: &str, requested_name: &str) -> bool {
    let requested = normalize_person_name(requested_name);
    if requested.is_empty() {
        return false;
    }
    normalize_person_name(stored_nick_name) == requested
}

pub async fn verify_guest_booking(
    pool: &DbPool,
    request: GuestPortalVerifyRequest,
) -> Result<GuestPortalVerifyResponse, ApiError> {
    let booking =
        GuestPortalRepository::find_eligible_booking_by_number(pool, &request.booking_number)
            .await?
            .ok_or_else(verify_booking_failure)?;

    let guest = GuestPortalRepository::find_guest(pool, booking.guest_id).await?;
    if !guest_name_matches(&guest.nick_name, &request.name) {
        return Err(verify_booking_failure());
    }
    if let Some(stored_email) = guest
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let supplied = request.email.as_deref().map(str::trim).unwrap_or("");
        if !stored_email.eq_ignore_ascii_case(supplied) {
            return Err(verify_booking_failure());
        }
    }
    if GuestPortalRepository::guest_has_active_account(pool, booking.guest_id).await? {
        return Err(ApiError::Forbidden(
            "This booking belongs to a registered guest account. Please sign in to manage your booking."
                .to_string(),
        ));
    }

    let check_in_date = booking.check_in_date;
    let today = hotel_today(pool).await?;
    let days_until_checkin = (check_in_date - today).num_days();

    if days_until_checkin < 0 {
        return Err(ApiError::BadRequest(
            "Check-in date has passed. Please check in at reception.".to_string(),
        ));
    }
    if days_until_checkin > 7 {
        return Err(ApiError::BadRequest(
            "Pre-check-in is only available 7 days before arrival.".to_string(),
        ));
    }

    let token = generate_session_token();
    let expires_at = Utc::now() + Duration::hours(48);
    GuestPortalRepository::update_precheckin_token(pool, booking.id, &token, expires_at).await?;
    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "guest_portal.precheckin_token_issued",
            resource_type: "booking",
            resource_id: Some(booking.id),
            details: Some(serde_json::json!({"guest_id": booking.guest_id})),
            ..Default::default()
        },
    )
    .await?;

    Ok(GuestPortalVerifyResponse {
        token,
        expires_at: expires_at.to_rfc3339(),
        booking_id: booking.id.to_string(),
    })
}

/// Mint a fresh booking access token so an outbound email can deep-link into
/// the pre-check-in wizard, or `None` if it could not be issued.
///
/// **This rotates the booking's token**: `bookings.pre_checkin_token` holds one
/// hashed value, so a link in an older email stops working the moment a newer
/// one is sent. That is the only option available — the stored value is a hash
/// and cannot be turned back into a URL — so the rule is that the most recent
/// email is the live one. The expiry is the same `anonymous_access_token_expiry`
/// the booking flow uses, which always reaches past the stay, so rotating never
/// shortens the window a guest has to pay.
///
/// Returns `None` rather than an error on failure: an email must still go out
/// with a lookup-page link if token issuance fails.
pub async fn issue_booking_access_token(
    pool: &DbPool,
    booking_id: i64,
    check_in_date: chrono::NaiveDate,
) -> Option<String> {
    let token = generate_session_token();
    let expires_at = crate::modules::guest_booking::service::anonymous_access_token_expiry(
        Utc::now(),
        check_in_date,
    );
    match GuestPortalRepository::update_precheckin_token(pool, booking_id, &token, expires_at).await
    {
        Ok(()) => Some(token),
        Err(error) => {
            log::error!("Failed to issue booking access token for booking {booking_id}: {error}");
            None
        }
    }
}

/// Whether this guest can sign in to the portal.
///
/// Callers use it to decide between a portal link and a booking-token deep
/// link: a guest with no account cannot use `/portal` at all, so sending them
/// there is a dead end.
pub async fn guest_has_portal_account(pool: &DbPool, guest_id: i64) -> bool {
    match GuestPortalSessionRepository::find_guest_user_id(pool, guest_id).await {
        Ok(account) => account.is_some(),
        Err(error) => {
            log::error!("Failed to resolve portal account for guest {guest_id}: {error}");
            // Assume an account exists: the fallback is the portal link, which
            // is merely unhelpful, where a wrongly-minted token would rotate a
            // live one out from under the guest.
            true
        }
    }
}

pub async fn get_booking_by_token(
    pool: &DbPool,
    token: &str,
) -> Result<GuestPortalBookingResponse, ApiError> {
    let booking = require_valid_token(pool, token).await?;
    portal_response(pool, booking).await
}

fn sanitize_bounded_field(
    slot: &mut Option<String>,
    field_label: &str,
    max_chars: usize,
    sanitize: fn(&str) -> String,
) -> Result<(), ApiError> {
    let Some(raw) = slot.as_deref() else {
        return Ok(());
    };
    let sanitized = sanitize(raw);
    if sanitized.chars().count() > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field_label} must be at most {max_chars} characters"
        )));
    }
    *slot = Some(sanitized);
    Ok(())
}

fn sanitize_phone_field(slot: &mut Option<String>, field_label: &str) -> Result<(), ApiError> {
    let Some(raw) = slot.as_deref() else {
        return Ok(());
    };
    if raw.chars().count() > 64 {
        return Err(ApiError::BadRequest(format!(
            "{field_label} must be at most 64 characters"
        )));
    }
    sanitize_bounded_field(slot, field_label, 30, Sanitizer::sanitize_phone)
}

fn sanitize_precheckin_request(request: &mut PreCheckInUpdateRequest) -> Result<(), ApiError> {
    normalize_guest_email(request)?;
    let g = &mut request.guest_update;
    sanitize_bounded_field(
        &mut g.first_name,
        "First name",
        100,
        Sanitizer::sanitize_guest_name,
    )?;
    sanitize_bounded_field(
        &mut g.last_name,
        "Last name",
        100,
        Sanitizer::sanitize_guest_name,
    )?;
    sanitize_phone_field(&mut g.phone, "Phone")?;
    sanitize_phone_field(&mut g.alt_phone, "Alternative phone")?;
    sanitize_bounded_field(&mut g.title, "Title", 20, Sanitizer::sanitize_header_line)?;
    sanitize_bounded_field(
        &mut g.postal_code,
        "Postal code",
        20,
        Sanitizer::sanitize_header_line,
    )?;
    sanitize_bounded_field(
        &mut g.ic_number,
        "ID/Passport number",
        100,
        Sanitizer::sanitize_header_line,
    )?;
    sanitize_bounded_field(
        &mut g.nationality,
        "Nationality",
        100,
        Sanitizer::sanitize_header_line,
    )?;
    sanitize_bounded_field(
        &mut g.address_line1,
        "Address",
        255,
        Sanitizer::sanitize_header_line,
    )?;
    sanitize_bounded_field(&mut g.city, "City", 100, Sanitizer::sanitize_header_line)?;
    sanitize_bounded_field(
        &mut g.state_province,
        "State/province",
        100,
        Sanitizer::sanitize_header_line,
    )?;
    sanitize_bounded_field(
        &mut g.country,
        "Country",
        100,
        Sanitizer::sanitize_header_line,
    )?;
    sanitize_bounded_field(
        &mut request.market_code,
        "Market code",
        50,
        Sanitizer::sanitize_header_line,
    )?;
    if let Some(special_requests) = request.special_requests.as_deref() {
        let sanitized = Sanitizer::sanitize_notes(special_requests)
            .trim()
            .to_string();
        if sanitized.chars().count() > 2000 {
            return Err(ApiError::BadRequest(
                "Special requests must be at most 2000 characters".to_string(),
            ));
        }
        request.special_requests = Some(sanitized);
    }
    Ok(())
}

pub async fn submit_precheckin_update(
    pool: &DbPool,
    token: &str,
    mut request: PreCheckInUpdateRequest,
) -> Result<GuestPortalBookingResponse, ApiError> {
    let booking = require_valid_token(pool, token).await?;

    if !matches!(
        booking.status.as_str(),
        "pending" | "pending_payment" | "pending_confirmation" | "confirmed"
    ) {
        return Err(ApiError::BadRequest(format!(
            "Pre-check-in cannot be modified for a booking in '{}' status",
            booking.status
        )));
    }
    if GuestPortalRepository::guest_has_active_account(pool, booking.guest_id).await? {
        return Err(ApiError::Forbidden(
            "Sign in to your guest account to update pre-check-in details for this booking."
                .to_string(),
        ));
    }

    sanitize_precheckin_request(&mut request)?;

    let existing_guest = GuestPortalRepository::find_guest(pool, booking.guest_id).await?;
    if existing_guest
        .email
        .as_deref()
        .is_some_and(|email| !email.trim().is_empty())
    {
        request.guest_update.email = None;
    }
    if GuestPortalRepository::guest_has_locked_ekyc_identity(pool, booking.guest_id).await? {
        request.guest_update.ic_number = None;
    }
    // Internal revenue market codes cannot be set via unauthenticated portal links.
    request.market_code = None;

    GuestPortalRepository::update_guest_precheckin(pool, booking.guest_id, &request.guest_update)
        .await?;
    GuestPortalRepository::update_booking_precheckin(
        pool,
        booking.id,
        request.market_code,
        request.special_requests,
    )
    .await?;

    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "guest_portal.precheckin_submitted",
            resource_type: "booking",
            resource_id: Some(booking.id),
            details: Some(serde_json::json!({"guest_id": booking.guest_id})),
            ..Default::default()
        },
    )
    .await?;

    let updated_booking = GuestPortalRepository::find_booking_by_id(pool, booking.id).await?;

    portal_response(pool, updated_booking).await
}

pub async fn auto_checkin_by_token(
    pool: &DbPool,
    token: &str,
) -> Result<crate::models::AutoCheckinResponse, ApiError> {
    let booking = require_valid_token(pool, token).await?;
    if GuestPortalRepository::guest_has_active_account(pool, booking.guest_id).await? {
        return Err(ApiError::Forbidden(
            "Sign in to your guest account to complete online check-in for this booking."
                .to_string(),
        ));
    }
    let response = auto_checkin::auto_checkin_for_guest_portal(pool, booking.id).await?;
    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "guest_portal.auto_checkin",
            resource_type: "booking",
            resource_id: Some(booking.id),
            details: Some(serde_json::json!({"guest_id": booking.guest_id})),
            ..Default::default()
        },
    )
    .await?;
    Ok(response)
}

/// Create a portal account for the guest of a token-authenticated booking.
///
/// This is the only path that can give a booked guest a login. `auth::register`
/// always inserts a new `guests` row and refuses when one already carries that
/// name, so the guest a booking created can never register as themselves. The
/// account minted here is bound to `bookings.guest_id`, which is what later
/// lets eKYC (keyed on `users.id`, resolved back through `guest_id`) and
/// `auto_checkin_for_guest_portal` see the same guest as the booking.
///
/// Claimable exactly once: an account that already has a password ends the
/// path with a conflict, so a forwarded link cannot take over an account that
/// is already in use. The booking token itself stays valid until it expires —
/// revoking it here would also kill the guest's own payment and receipt links,
/// which ride the same token.
pub async fn claim_booking_account(
    pool: &DbPool,
    token: &str,
    mut request: GuestPortalClaimAccountRequest,
    consent_context: &ConsentContext,
) -> Result<GuestPortalClaimAccountResponse, ApiError> {
    let booking = require_valid_token(pool, token).await?;
    if matches!(booking.status.as_str(), "voided" | "comp_void" | "no_show") {
        return Err(ApiError::BadRequest(
            "This booking is cancelled or no-show and cannot be used to claim an account."
                .to_string(),
        ));
    }
    let guest = GuestPortalRepository::find_guest(pool, booking.guest_id).await?;

    // The token proves possession of the booking link; these prove the holder
    // knows what is on the booking. Same generic failure as `verify_guest_booking`
    // so a probe cannot learn which half was wrong.
    let booking_number_matches = request
        .booking_number
        .trim()
        .eq_ignore_ascii_case(booking.booking_number.trim());
    if !booking_number_matches || !guest_name_matches(&guest.nick_name, &request.guest_name) {
        return Err(verify_booking_failure());
    }

    if GuestPortalRepository::guest_has_active_account(pool, booking.guest_id).await? {
        return Err(ApiError::Conflict(
            "An account already exists for this booking. Please sign in, or use \
             'forgot password' if you cannot get in."
                .to_string(),
        ));
    }

    request.email = request
        .email
        .take()
        .map(|email| Sanitizer::sanitize_email(&email))
        .filter(|email| !email.is_empty());
    if let Some(existing_email) = guest
        .email
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
    {
        match request.email.as_deref() {
            Some(supplied_email) if !existing_email.eq_ignore_ascii_case(supplied_email) => {
                return Err(ApiError::BadRequest(
                    "Supplied email does not match the email on this booking".to_string(),
                ));
            }
            None => {
                let sanitized = Sanitizer::sanitize_email(existing_email);
                if !sanitized.is_empty() {
                    request.email = Some(sanitized);
                }
            }
            Some(_) => {}
        }
    }
    request.username = request.username.trim().to_string();
    request
        .validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    AuthService::validate_password(&request.password).map_err(ApiError::BadRequest)?;

    // Consent is checked before any row is written, matching `auth::register`:
    // there must be no path that creates an account without provable consent.
    consent_validation::validate_locales(&request.consents)?;
    consent_validation::require_consents(
        &request.consents,
        consent_validation::REGISTRATION_REQUIRED,
    )?;

    if AuthRepository::username_or_email_exists(pool, &request.username, request.email.as_deref())
        .await?
    {
        return Err(ApiError::BadRequest(
            "Username or email already exists".to_string(),
        ));
    }

    let password_hash = AuthService::hash_password(&request.password)
        .await
        .map_err(|_| ApiError::Internal("Password hashing failed".to_string()))?;

    // Mirrors registration: `users.email` is NOT NULL, so an account without a
    // real address gets a reserved, non-deliverable one and skips verification
    // rather than being blocked from logging in forever.
    let account_email = request
        .email
        .clone()
        .unwrap_or_else(|| format!("{}@no-email.invalid", request.username));
    let email_verification_required = request.email.is_some();

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    AuthRepository::lock_guest_for_claim(&mut tx, booking.guest_id).await?;

    let linked_active_user: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
            SELECT 1 FROM user_guests ug \
            JOIN users u ON u.id = ug.user_id \
            WHERE ug.guest_id = $1 \
              AND u.deleted_at IS NULL \
              AND u.is_active = true \
              AND (u.password_hash IS NOT NULL OR u.google_subject IS NOT NULL) \
         )",
    )
    .bind(booking.guest_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    if linked_active_user {
        return Err(ApiError::Conflict(
            "An account already exists for this booking. Please sign in, or use \
             'forgot password' if you cannot get in."
                .to_string(),
        ));
    }

    let existing = AuthRepository::find_guest_account(&mut tx, booking.guest_id).await?;
    let existing_user_id = match existing {
        Some(account)
            if account.is_deleted
                || ((account.has_password || account.has_google_account) && !account.is_active) =>
        {
            return Err(ApiError::Conflict(
                "This guest profile has a disabled account. Please contact the front desk."
                    .to_string(),
            ));
        }
        // Deliberately does NOT echo the existing username: the caller proved
        // they hold the booking link and know the booking details, which is not
        // the same as being the account owner.
        Some(account) if account.has_password || account.has_google_account => {
            return Err(ApiError::Conflict(
                "An account already exists for this booking. Please sign in, or use \
                 'forgot password' if you cannot get in."
                    .to_string(),
            ));
        }
        // A login-disabled anchor from front-desk eKYC: upgrade it in place.
        Some(account) => Some(account.id),
        None => None,
    };

    let user = AuthRepository::claim_guest_account(
        &mut tx,
        ClaimGuestAccountValues {
            existing_user_id,
            guest_id: booking.guest_id,
            username: &request.username,
            email: &account_email,
            password_hash: &password_hash,
            full_name: Some(guest.nick_name.as_str()),
            phone: guest.phone.as_deref(),
            is_verified: !email_verification_required,
        },
    )
    .await?;

    consent_service::record_tx(
        &mut tx,
        ConsentSubject::user(user.id).with_guest(booking.guest_id),
        &request.consents,
        ConsentSource::Registration,
        consent_context,
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    // Post-commit and best-effort, exactly as registration does it: neither a
    // marketing-ledger write nor a verification mail may undo an account the
    // guest has already been told they have.
    communications_service::record_signup_marketing_consent(
        pool,
        booking.guest_id,
        request.marketing_opt_in,
        "guest_portal_claim",
        Some(ConsentDocument::PrivacyNotice.current_version()),
        consent_context.ip_address.clone(),
        consent_context.user_agent.clone(),
    )
    .await?;

    if email_verification_required {
        crate::services::account_emails::try_send_email_verification(pool, user.id).await;
    }

    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user.id),
            action: "guest_portal.account_claimed",
            resource_type: "booking",
            resource_id: Some(booking.id),
            details: Some(serde_json::json!({
                "guest_id": booking.guest_id,
                "user_id": user.id,
                "upgraded_anchor_account": existing_user_id.is_some(),
            })),
            ip_address: consent_context.ip_address.clone(),
            user_agent: consent_context.user_agent.clone(),
        },
    )
    .await?;

    let session = issue_guest_portal_session(
        pool,
        user.id,
        booking.guest_id,
        None,
        consent_context.ip_address.clone(),
        consent_context.user_agent.clone(),
    )
    .await?;

    Ok(GuestPortalClaimAccountResponse {
        session,
        username: user.username,
        email_verification_required,
    })
}

async fn require_valid_token(pool: &DbPool, token: &str) -> Result<Booking, ApiError> {
    let booking = GuestPortalRepository::find_booking_by_token(pool, token)
        .await?
        .ok_or_else(|| ApiError::NotFound("Invalid or expired token".to_string()))?;
    let stored = booking.pre_checkin_token.as_deref().unwrap_or("");
    if !booking_access_token_matches(token, stored) {
        return Err(ApiError::NotFound("Invalid or expired token".to_string()));
    }

    match booking.pre_checkin_token_expires_at {
        Some(expires_at) if expires_at >= Utc::now() => Ok(booking),
        Some(_) => Err(ApiError::Unauthorized("Token has expired".to_string())),
        None => Err(ApiError::Unauthorized("Invalid token".to_string())),
    }
}

fn normalize_guest_email(request: &mut PreCheckInUpdateRequest) -> Result<(), ApiError> {
    let Some(email) = &request.guest_update.email else {
        return Ok(());
    };
    let trimmed = email.trim();

    if trimmed.is_empty() {
        request.guest_update.email = Some(String::new());
        return Ok(());
    }
    if trimmed.chars().count() > 255 {
        return Err(ApiError::BadRequest(
            "Email must be at most 255 characters".to_string(),
        ));
    }

    static EMAIL_REGEX: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$")
            .expect("valid email validation regex")
    });
    if EMAIL_REGEX.is_match(trimmed) {
        request.guest_update.email = Some(Sanitizer::sanitize_email(trimmed));
    } else {
        request.guest_update.email = None;
    }
    Ok(())
}

async fn portal_response(
    pool: &DbPool,
    booking: Booking,
) -> Result<GuestPortalBookingResponse, ApiError> {
    let guest = GuestPortalRepository::find_guest(pool, booking.guest_id).await?;
    let ekyc_summary = auto_checkin::auto_checkin_eligibility(pool, booking.id).await?;

    let (receipt_request_payment_id, receipt_request_message, receipt_uploaded) =
        GuestPortalRepository::find_booking_receipt_request(pool, booking.id).await?;
    let has_account = GuestPortalRepository::guest_has_account(pool, booking.guest_id).await?;

    Ok(GuestPortalBookingResponse {
        booking: booking.into(),
        guest: guest.into(),
        ekyc_summary,
        receipt_request_payment_id,
        receipt_request_message,
        receipt_uploaded,
        has_account,
    })
}

// ============================================================================
// Guest portal session login + guest-scoped reads
// ============================================================================

const SESSION_TTL_HOURS: i64 = 24;

/// Issue a guest-scoped portal session after regular account authentication.
pub async fn create_authenticated_guest_portal_session(
    pool: &DbPool,
    user_id: i64,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<GuestPortalLoginResponse, ApiError> {
    create_authenticated_guest_portal_session_for_session(
        pool, user_id, None, ip_address, user_agent,
    )
    .await
}

pub async fn create_authenticated_guest_portal_session_for_session(
    pool: &DbPool,
    user_id: i64,
    refresh_session_id: Option<uuid::Uuid>,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<GuestPortalLoginResponse, ApiError> {
    let guest_id =
        GuestPortalSessionRepository::find_verified_guest_id_for_authenticated_user(pool, user_id)
            .await?
            .ok_or_else(|| ApiError::Forbidden("Guest account required".to_string()))?;

    issue_guest_portal_session(
        pool,
        user_id,
        guest_id,
        refresh_session_id,
        ip_address,
        user_agent,
    )
    .await
}

async fn issue_guest_portal_session(
    pool: &DbPool,
    user_id: i64,
    guest_id: i64,
    refresh_session_id: Option<uuid::Uuid>,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<GuestPortalLoginResponse, ApiError> {
    let token = generate_session_token();
    let token_hash = hash_session_token(&token);
    let expires_at = Utc::now() + Duration::hours(SESSION_TTL_HOURS);
    GuestPortalSessionRepository::create_session_for_refresh(
        pool,
        guest_id,
        &token_hash,
        expires_at,
        refresh_session_id,
    )
    .await?;

    let guest = GuestPortalSessionRepository::find_guest_view(pool, guest_id).await?;

    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: Some(user_id),
            action: "guest_portal.login",
            resource_type: "guest",
            resource_id: Some(guest_id),
            details: None,
            ip_address,
            user_agent,
        },
    )
    .await?;

    Ok(GuestPortalLoginResponse {
        token,
        expires_at,
        guest,
    })
}

/// Resolve the guest id for a request bearing a valid, unexpired portal session
/// token in the `Authorization: Bearer <token>` header. Bumps last_used_at.
pub async fn require_guest_session(headers: &HeaderMap, pool: &DbPool) -> Result<i64, ApiError> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ApiError::Unauthorized("Missing guest session token".to_string()))?;

    require_guest_session_token(token, pool).await
}

/// Resolve a guest session and apply the shared per-session read budget.
pub async fn require_guest_session_for_read(
    headers: &HeaderMap,
    pool: &DbPool,
    limiters: &RateLimiters,
) -> Result<i64, ApiError> {
    let guest_id = require_guest_session(headers, pool).await?;
    let (allowed, retry_after) = limiters
        .guest_portal_token_read
        .check_with_retry(format!("guest:{guest_id}"))
        .await;
    if allowed {
        Ok(guest_id)
    } else {
        Err(ApiError::TooManyRequestsRetryAfter(
            format!("Too many portal requests. Please try again in {retry_after} seconds."),
            retry_after,
        ))
    }
}

/// Revoke the current guest portal session.
pub async fn logout_guest_session(headers: &HeaderMap, pool: &DbPool) -> Result<(), ApiError> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ApiError::Unauthorized("Missing guest session token".to_string()))?;
    let guest_id = require_guest_session_token(token, pool).await?;
    let token_hash = hash_session_token(token);
    GuestPortalSessionRepository::delete_session(pool, &token_hash).await?;
    AuditLog::log_event(
        pool,
        AuditEvent {
            user_id: None,
            action: "guest_portal.logout",
            resource_type: "guest",
            resource_id: Some(guest_id),
            details: None,
            ..Default::default()
        },
    )
    .await
}

/// Resolve a raw portal token for transports that cannot set an Authorization
/// header, such as the browser WebSocket API. The token is still supplied in a
/// header (`Sec-WebSocket-Protocol`), never in the URL.
pub async fn require_guest_session_token(token: &str, pool: &DbPool) -> Result<i64, ApiError> {
    let token_hash = hash_session_token(token);
    GuestPortalSessionRepository::touch_session_guest_id(pool, &token_hash)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("Invalid or expired guest session".to_string()))
}

pub async fn is_guest_session_token_active(token: &str, pool: &DbPool) -> Result<bool, ApiError> {
    let token_hash = hash_session_token(token);
    GuestPortalSessionRepository::is_session_active(pool, &token_hash).await
}

/// GET /guest-portal/me
pub async fn get_me(pool: &DbPool, guest_id: i64) -> Result<GuestPortalMeResponse, ApiError> {
    let guest = GuestPortalSessionRepository::find_guest_view(pool, guest_id).await?;
    let completion = crate::modules::profile::service::completion_for_guest(pool, guest_id).await?;
    Ok(GuestPortalMeResponse {
        guest,
        profile_complete: completion.complete,
        missing_profile_fields: completion
            .missing_fields
            .into_iter()
            .map(str::to_string)
            .collect(),
    })
}

/// PATCH /guest-portal/me/profile
pub async fn update_my_profile(
    pool: &DbPool,
    guest_id: i64,
    mut input: crate::models::GuestPortalProfileUpdate,
) -> Result<GuestPortalMeResponse, ApiError> {
    input
        .normalize_and_validate()
        .map_err(|error| ApiError::BadRequest(error.to_string()))?;

    crate::modules::guests::repository::GuestRepository::update_contact_profile(
        pool, guest_id, &input,
    )
    .await?;

    // Which fields moved is not recorded: the values are the guest's own
    // contact details, and the audit trail only needs to show that the guest
    // edited their profile, not to hold a second copy of their address.
    let _ = AuditLog::log_event(
        pool,
        AuditEvent {
            action: "guest_profile_updated",
            resource_type: "guest",
            resource_id: Some(guest_id),
            ..Default::default()
        },
    )
    .await;

    get_me(pool, guest_id).await
}

/// GET /guest-portal/me/bookings
///
/// `guest_booking_cancellation_enabled` gates only the unpaid instant-cancel
/// path: a paid booking can never be voided by the guest directly, so the
/// button on a paid stay always means "ask staff to cancel", which stays
/// available regardless of the toggle.
async fn apply_cancellation_eligibility(pool: &DbPool, items: &mut [GuestPortalBookingSummary]) {
    let portal_cancel_enabled = portal_cancellation_enabled(pool).await;
    for booking in items {
        if booking.cancellation_unavailable_reason.is_none() {
            booking.cancellation_unavailable_reason = cancellation_block_reason(
                &booking.status,
                booking.cancellation_pending,
                booking.completed_payment_id.is_some(),
                portal_cancel_enabled,
            );
        }
        booking.can_cancel = booking.cancellation_unavailable_reason.is_none();
    }
}

pub async fn get_my_bookings(
    pool: &DbPool,
    guest_id: i64,
    limit: i64,
    offset: i64,
    search: Option<&str>,
) -> Result<GuestPortalPage<GuestPortalBookingSummary>, ApiError> {
    let (mut items, total) =
        GuestPortalSessionRepository::list_bookings(pool, guest_id, limit, offset, search).await?;
    apply_cancellation_eligibility(pool, &mut items).await;
    Ok(GuestPortalPage { items, total })
}

async fn portal_cancellation_enabled(pool: &DbPool) -> bool {
    matches!(
        crate::core::settings_cache::get_string(
            pool,
            "guest_booking_cancellation_enabled",
            "true",
        )
        .await
        .trim()
        .to_ascii_lowercase()
        .as_str(),
        "true" | "1" | "yes" | "on"
    )
}

/// Why a booking cannot be acted on from the portal, in display order.
///
/// Pure so the portal copy and the cancel endpoint never disagree: both go
/// through this function.
fn cancellation_block_reason(
    status: &str,
    cancellation_pending: bool,
    has_completed_payment: bool,
    portal_cancel_enabled: bool,
) -> Option<String> {
    if cancellation_pending {
        return Some(
            "A cancellation request for this booking is already being reviewed.".to_string(),
        );
    }
    if !matches!(
        status,
        "pending" | "pending_payment" | "pending_confirmation" | "confirmed"
    ) {
        return Some("Only upcoming bookings can be cancelled online.".to_string());
    }
    if !has_completed_payment && !portal_cancel_enabled {
        return Some(
            "Online cancellation is currently unavailable. Please contact us to cancel."
                .to_string(),
        );
    }
    None
}

pub async fn cancel_my_booking(
    pool: &DbPool,
    hub: &crate::modules::support::hub::SupportHub,
    guest_id: i64,
    booking_id: i64,
    reason: Option<String>,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<serde_json::Value, ApiError> {
    let reason = reason
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if reason
        .as_ref()
        .is_some_and(|value| value.chars().count() > 1_000)
    {
        return Err(ApiError::BadRequest(
            "Cancellation reason must be 1,000 characters or fewer".to_string(),
        ));
    }
    let mut items =
        GuestPortalSessionRepository::list_booking_unit(pool, guest_id, booking_id).await?;
    apply_cancellation_eligibility(pool, &mut items).await;
    let Some(booking) = items
        .iter()
        .find(|booking| booking.id == booking_id)
        .cloned()
    else {
        // Same contract as the other portal mutations: a booking that exists
        // but belongs to another guest is Forbidden, a nonexistent one is
        // NotFound — resolve_owned_booking maps both.
        resolve_owned_booking(pool, guest_id, booking_id).await?;
        return Err(ApiError::NotFound("Booking not found".to_string()));
    };
    if !booking.can_cancel {
        return Err(ApiError::Conflict(
            booking
                .cancellation_unavailable_reason
                .unwrap_or_else(|| "This booking cannot be cancelled.".to_string()),
        ));
    }
    // Rooms can't be removed from a multi-room booking online once any of its
    // rooms has arrived (paid or not): the guest is told to contact the hotel.
    if let Some(group_id) = booking.booking_group_id {
        let arrived: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM bookings WHERE booking_group_id = $1 AND status = ANY($2))",
        )
        .bind(group_id)
        .bind(crate::modules::booking_groups::voucher_resplit::ARRIVED_STATUSES)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;
        if arrived {
            return Err(ApiError::GroupRoomCheckedIn);
        }
    }
    // A paid booking is never voided by a guest click: money has moved, so the
    // booking stays intact and the request goes to the staff queue, where the
    // first-night-charge decision the terms leave to the hotel is made.
    if booking.completed_payment_id.is_some() {
        let (_conversation_id, conversation_number) =
            crate::modules::support::service::open_cancellation_request(
                pool,
                hub,
                crate::modules::support::service::CancellationRequest {
                    guest_id,
                    booking_id: booking.id,
                    booking_number: &booking.booking_number,
                    check_in_date: booking.check_in_date,
                    check_out_date: booking.check_out_date,
                    reason,
                    ip_address,
                    user_agent,
                    group: None,
                },
            )
            .await?;
        return Ok(serde_json::json!({
            "cancellation_requested": true,
            "conversation_number": conversation_number,
            "booking_id": booking_id,
            "message": "Cancellation request submitted. Our team will review it and email you the outcome."
        }));
    }
    // A bank-transfer claim on a group is still under review. Voiding one room
    // would split the claim, so the guest asks to cancel the whole group instead.
    if let Some(group_id) = booking.booking_group_id {
        let claim_open = items.iter().any(|room| {
            room.booking_group_id == Some(group_id)
                && room.status != "voided"
                && room.status == "pending_confirmation"
        });
        if claim_open {
            let rooms: Vec<_> = items
                .into_iter()
                .filter(|room| room.booking_group_id == Some(group_id) && room.status != "voided")
                .collect();
            return request_group_cancellation_review(
                pool, hub, guest_id, &rooms, reason, ip_address, user_agent,
            )
            .await;
        }
    }
    let user_id = GuestPortalSessionRepository::find_guest_user_id(pool, guest_id)
        .await?
        .ok_or_else(|| {
            ApiError::Forbidden("No active guest account is linked to this booking.".to_string())
        })?;
    crate::modules::bookings::service::cancel_pending_booking_by_guest(
        pool, user_id, booking_id, reason,
    )
    .await
}

/// Cancel a whole multi-room booking.
///
/// Unpaid, and no bank-transfer claim under review: every active room must be
/// cancellable online on its own (same rules as the per-room button) and the
/// rooms are voided together.
///
/// Any room paid, or any room still `pending_confirmation` from a transfer
/// claim: nothing is voided. Every active room is routed into the same
/// per-room staff review a paid single room uses (one cancellation request per
/// room, filed in one call, each naming the group). Rooms that already have a
/// request keep it. A single room with no group still cancels immediately.
pub async fn cancel_my_booking_group(
    pool: &DbPool,
    hub: &crate::modules::support::hub::SupportHub,
    guest_id: i64,
    group_id: i64,
    reason: Option<String>,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<serde_json::Value, ApiError> {
    let reason = reason
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if reason
        .as_ref()
        .is_some_and(|value| value.chars().count() > 1_000)
    {
        return Err(ApiError::BadRequest(
            "Cancellation reason must be 1,000 characters or fewer".to_string(),
        ));
    }
    let mut items =
        GuestPortalSessionRepository::list_group_bookings(pool, guest_id, group_id).await?;
    apply_cancellation_eligibility(pool, &mut items).await;
    let rooms: Vec<_> = items
        .into_iter()
        .filter(|booking| booking.booking_group_id == Some(group_id) && booking.status != "voided")
        .collect();
    if rooms.is_empty() {
        return Err(ApiError::NotFound("Booking not found".to_string()));
    }
    let claim_open = rooms
        .iter()
        .any(|room| room.status == "pending_confirmation");
    if rooms.iter().any(|room| room.completed_payment_id.is_some()) || claim_open {
        return request_group_cancellation_review(
            pool, hub, guest_id, &rooms, reason, ip_address, user_agent,
        )
        .await;
    }
    if let Some(blocked) = rooms.iter().find(|room| !room.can_cancel) {
        return Err(ApiError::Conflict(
            blocked
                .cancellation_unavailable_reason
                .clone()
                .unwrap_or_else(|| "This booking cannot be cancelled.".to_string()),
        ));
    }
    let user_id = GuestPortalSessionRepository::find_guest_user_id(pool, guest_id)
        .await?
        .ok_or_else(|| {
            ApiError::Forbidden("No active guest account is linked to this booking.".to_string())
        })?;
    crate::modules::bookings::service::cancel_pending_group_by_guest(
        pool, user_id, group_id, reason,
    )
    .await
}

/// Paid-group branch of [`cancel_my_booking_group`].
async fn request_group_cancellation_review(
    pool: &DbPool,
    hub: &crate::modules::support::hub::SupportHub,
    guest_id: i64,
    rooms: &[GuestPortalBookingSummary],
    reason: Option<String>,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> Result<serde_json::Value, ApiError> {
    // Every room here is only filed for review (never voided), so each one is
    // judged by the paid-room rules: the instant-cancel toggle does not apply.
    // A room already under review is fine (its request is reused); any other
    // block (checked in, past stay…) refuses the whole batch.
    for room in rooms.iter().filter(|room| !room.cancellation_pending) {
        if let Some(reason) = cancellation_block_reason(&room.status, false, true, false) {
            return Err(ApiError::Conflict(reason));
        }
    }
    if rooms.iter().all(|room| room.cancellation_pending) {
        return Err(ApiError::Conflict(
            "A cancellation request for this booking is already being reviewed.".to_string(),
        ));
    }
    let group_number = rooms
        .iter()
        .find_map(|room| room.group_number.clone())
        .unwrap_or_default();
    let booking_numbers: Vec<String> = rooms
        .iter()
        .map(|room| room.booking_number.clone())
        .collect();
    let mut conversation_numbers = Vec::new();
    let mut booking_ids = Vec::new();
    let mut notified = false;
    for room in rooms {
        let notify = !notified && !room.cancellation_pending;
        let (_conversation_id, conversation_number) =
            crate::modules::support::service::open_cancellation_request(
                pool,
                hub,
                crate::modules::support::service::CancellationRequest {
                    guest_id,
                    booking_id: room.id,
                    booking_number: &room.booking_number,
                    check_in_date: room.check_in_date,
                    check_out_date: room.check_out_date,
                    reason: reason.clone(),
                    ip_address: ip_address.clone(),
                    user_agent: user_agent.clone(),
                    group: Some(crate::modules::support::service::CancellationGroup {
                        group_number: &group_number,
                        booking_numbers: &booking_numbers,
                        notify,
                    }),
                },
            )
            .await?;
        notified |= notify;
        conversation_numbers.push(conversation_number);
        booking_ids.push(room.id);
    }
    Ok(serde_json::json!({
        "cancellation_requested": true,
        "conversation_numbers": conversation_numbers,
        "booking_ids": booking_ids,
        "message": "Cancellation request submitted for every room. Our team will review it and email you the outcome."
    }))
}

/// GET /guest-portal/me/transactions
pub async fn get_my_transactions(
    pool: &DbPool,
    guest_id: i64,
    limit: i64,
    offset: i64,
) -> Result<GuestPortalPage<GuestPortalTransaction>, ApiError> {
    let (items, total) =
        GuestPortalSessionRepository::list_transactions(pool, guest_id, limit, offset).await?;
    Ok(GuestPortalPage { items, total })
}

/// GET /guest-portal/me/membership
pub async fn get_my_membership(
    pool: &DbPool,
    guest_id: i64,
) -> Result<GuestPortalMembershipResponse, ApiError> {
    let membership = GuestPortalSessionRepository::find_membership(pool, guest_id).await?;
    let recent_activity = if membership.is_some() {
        GuestPortalSessionRepository::recent_points_activity(pool, guest_id).await?
    } else {
        Vec::new()
    };
    Ok(GuestPortalMembershipResponse {
        membership,
        recent_activity,
    })
}

/// GET /guest-portal/me/benefits
pub async fn get_my_benefits(
    pool: &DbPool,
    guest_id: i64,
) -> Result<GuestPortalBenefitsResponse, ApiError> {
    let membership = GuestPortalSessionRepository::find_membership(pool, guest_id).await?;
    let (tier_benefits, points_balance) = match &membership {
        Some(m) => (
            GuestPortalSessionRepository::tier_benefits(pool, guest_id).await?,
            m.points_balance,
        ),
        None => (Vec::new(), 0),
    };
    let rewards = GuestPortalSessionRepository::rewards(pool, points_balance).await?;
    Ok(GuestPortalBenefitsResponse {
        tier_benefits,
        rewards,
    })
}

/// GET /guest-portal/me/credits
///
/// Complimentary-night credits the guest can redeem in the portal booking
/// funnel. `total_nights_available` is the sum across room types; credits are
/// not fungible between room types, so the per-room-type breakdown is what the
/// guest actually spends.
pub async fn get_my_credits(
    pool: &DbPool,
    guest_id: i64,
) -> Result<GuestPortalCreditsResponse, ApiError> {
    let credits_by_room_type =
        GuestPortalSessionRepository::complimentary_credits(pool, guest_id).await?;
    let total_nights_available = credits_by_room_type
        .iter()
        .map(|credit| credit.nights_available)
        .sum();
    Ok(GuestPortalCreditsResponse {
        total_nights_available,
        credits_by_room_type,
    })
}

// ---------------------------------------------------------------------------
// Guest-portal payment entry points (session- and token-authenticated)
// ---------------------------------------------------------------------------

/// Resolve a booking the authenticated guest owns, or a 404/403. Used by the
/// session (`/me/*`) payment routes where the booking id comes from the body.
async fn resolve_owned_booking(
    pool: &DbPool,
    guest_id: i64,
    booking_id: i64,
) -> Result<Booking, ApiError> {
    let booking = GuestPortalRepository::find_booking_by_id(pool, booking_id).await?;
    if booking.guest_id != guest_id {
        return Err(ApiError::Forbidden(
            "This booking does not belong to you.".to_string(),
        ));
    }
    Ok(booking)
}

/// Validate and persist the payment-terms consent the payment form collects.
///
/// Recorded BEFORE the payment artefact exists on purpose: if claim/order
/// creation then fails, the consent row is still truthful (the guest did agree
/// at the attempt), while a payment row with no consent would be evidence the
/// terms were never shown.
async fn record_payment_consent(
    pool: &DbPool,
    subject: ConsentSubject,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    context: &ConsentContext,
) -> Result<(), ApiError> {
    consent_validation::validate_locales(consents)?;
    consent_validation::require_consents(consents, consent_validation::PAYMENT_REQUIRED)?;
    consent_service::record(pool, subject, consents, ConsentSource::Payment, context).await
}

pub async fn session_bank_transfer(
    pool: &DbPool,
    guest_id: i64,
    booking_id: i64,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    context: &ConsentContext,
) -> Result<crate::models::PaymentActionResponse, ApiError> {
    let booking = resolve_owned_booking(pool, guest_id, booking_id).await?;
    record_payment_consent(
        pool,
        ConsentSubject::guest(guest_id).with_booking(booking_id),
        consents,
        context,
    )
    .await?;
    crate::modules::payments::service::create_bank_transfer_claim(pool, &booking).await
}

/// One bank-transfer claim covering every unpaid room of the guest's group.
pub async fn session_group_bank_transfer(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    context: &ConsentContext,
) -> Result<crate::modules::payments::service::GroupPaymentActionResponse, ApiError> {
    let lead = group_lead_booking(pool, group_id, guest_id).await?;
    record_payment_consent(
        pool,
        ConsentSubject::guest(guest_id).with_booking(lead),
        consents,
        context,
    )
    .await?;
    crate::modules::payments::service::create_group_bank_transfer_claim(pool, guest_id, group_id)
        .await
}

/// Token variant: any room's booking token pays for its whole group.
pub async fn token_group_bank_transfer(
    pool: &DbPool,
    token: &str,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    context: &ConsentContext,
) -> Result<crate::modules::payments::service::GroupPaymentActionResponse, ApiError> {
    let booking = require_valid_token(pool, token).await?;
    let group_id: Option<i64> =
        sqlx::query_scalar("SELECT booking_group_id FROM bookings WHERE id = $1")
            .bind(booking.id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
    let group_id = group_id.ok_or_else(|| {
        ApiError::BadRequest("This booking is not part of a multi-room booking.".to_string())
    })?;
    record_payment_consent(
        pool,
        ConsentSubject::guest(booking.guest_id).with_booking(booking.id),
        consents,
        context,
    )
    .await?;
    crate::modules::payments::service::create_group_bank_transfer_claim(
        pool,
        booking.guest_id,
        group_id,
    )
    .await
}

/// One PayPal order covering every unpaid room of the guest's group.
pub async fn session_group_paypal_order(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    context: &ConsentContext,
) -> Result<crate::models::PaypalCreateOrderResponse, ApiError> {
    let lead = group_lead_booking(pool, group_id, guest_id).await?;
    record_payment_consent(
        pool,
        ConsentSubject::guest(guest_id).with_booking(lead),
        consents,
        context,
    )
    .await?;
    crate::modules::payments::service::create_group_paypal_order(pool, guest_id, group_id).await
}

pub async fn session_group_paypal_capture(
    pool: &DbPool,
    guest_id: i64,
    group_id: i64,
    order_id: &str,
    payment_id: i64,
) -> Result<crate::models::PaymentActionResponse, ApiError> {
    crate::modules::payments::service::capture_group_paypal_payment(
        pool, guest_id, group_id, order_id, payment_id,
    )
    .await
}

/// Resolve the group a booking token's booking belongs to.
async fn token_group(pool: &DbPool, token: &str) -> Result<(Booking, i64), ApiError> {
    let booking = require_valid_token(pool, token).await?;
    let group_id: Option<i64> =
        sqlx::query_scalar("SELECT booking_group_id FROM bookings WHERE id = $1")
            .bind(booking.id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
    let group_id = group_id.ok_or_else(|| {
        ApiError::BadRequest("This booking is not part of a multi-room booking.".to_string())
    })?;
    Ok((booking, group_id))
}

/// Token variant: any room's booking token pays for its whole group.
pub async fn token_group_paypal_order(
    pool: &DbPool,
    token: &str,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    context: &ConsentContext,
) -> Result<crate::models::PaypalCreateOrderResponse, ApiError> {
    let (booking, group_id) = token_group(pool, token).await?;
    record_payment_consent(
        pool,
        ConsentSubject::guest(booking.guest_id).with_booking(booking.id),
        consents,
        context,
    )
    .await?;
    crate::modules::payments::service::create_group_paypal_order(pool, booking.guest_id, group_id)
        .await
}

pub async fn token_group_paypal_capture(
    pool: &DbPool,
    token: &str,
    order_id: &str,
    payment_id: i64,
) -> Result<crate::models::PaymentActionResponse, ApiError> {
    let (booking, group_id) = token_group(pool, token).await?;
    crate::modules::payments::service::capture_group_paypal_payment(
        pool,
        booking.guest_id,
        group_id,
        order_id,
        payment_id,
    )
    .await
}

async fn group_lead_booking(pool: &DbPool, group_id: i64, guest_id: i64) -> Result<i64, ApiError> {
    sqlx::query_scalar::<_, i64>(
        "SELECT b.id FROM bookings b JOIN booking_groups g ON g.id = b.booking_group_id \
         WHERE g.id = $1 AND g.guest_id = $2 ORDER BY b.id LIMIT 1",
    )
    .bind(group_id)
    .bind(guest_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("Booking not found".to_string()))
}

pub async fn session_upload_payment_receipt(
    pool: &DbPool,
    guest_id: i64,
    payment_id: i64,
    bytes: &[u8],
) -> Result<(), ApiError> {
    let payment = crate::modules::payments::repository::PaymentRepository::get_payment_for_review(
        pool, payment_id,
    )
    .await?
    .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if payment.guest_id != Some(guest_id) {
        return Err(ApiError::Forbidden(
            "This payment does not belong to you.".to_string(),
        ));
    }
    crate::modules::payments::service::save_payment_receipt(pool, payment_id, bytes).await
}

pub async fn session_create_paypal_order(
    pool: &DbPool,
    guest_id: i64,
    booking_id: i64,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    context: &ConsentContext,
) -> Result<crate::models::PaypalCreateOrderResponse, ApiError> {
    let booking = resolve_owned_booking(pool, guest_id, booking_id).await?;
    record_payment_consent(
        pool,
        ConsentSubject::guest(guest_id).with_booking(booking_id),
        consents,
        context,
    )
    .await?;
    crate::modules::payments::service::create_paypal_order(pool, &booking).await
}

pub async fn session_capture_paypal(
    pool: &DbPool,
    guest_id: i64,
    booking_id: i64,
    order_id: &str,
    payment_id: i64,
) -> Result<crate::models::PaymentActionResponse, ApiError> {
    let booking = resolve_owned_booking(pool, guest_id, booking_id).await?;
    crate::modules::payments::service::capture_paypal_payment(pool, &booking, order_id, payment_id)
        .await
}

pub async fn token_bank_transfer(
    pool: &DbPool,
    token: &str,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    context: &ConsentContext,
) -> Result<crate::models::PaymentActionResponse, ApiError> {
    let booking = require_valid_token(pool, token).await?;
    record_payment_consent(
        pool,
        ConsentSubject::guest(booking.guest_id).with_booking(booking.id),
        consents,
        context,
    )
    .await?;
    crate::modules::payments::service::create_bank_transfer_claim(pool, &booking).await
}

pub async fn token_upload_payment_receipt(
    pool: &DbPool,
    token: &str,
    payment_id: i64,
    bytes: &[u8],
) -> Result<(), ApiError> {
    let booking = require_valid_token(pool, token).await?;
    let payment = crate::modules::payments::repository::PaymentRepository::get_payment_for_review(
        pool, payment_id,
    )
    .await?
    .ok_or_else(|| ApiError::NotFound("Payment not found.".to_string()))?;
    if payment.booking_id != booking.id {
        return Err(ApiError::Forbidden(
            "This payment does not belong to this booking.".to_string(),
        ));
    }
    crate::modules::payments::service::save_payment_receipt(pool, payment_id, bytes).await
}

pub async fn token_create_paypal_order(
    pool: &DbPool,
    token: &str,
    consents: &[crate::modules::consent::models::ConsentAcceptance],
    context: &ConsentContext,
) -> Result<crate::models::PaypalCreateOrderResponse, ApiError> {
    let booking = require_valid_token(pool, token).await?;
    record_payment_consent(
        pool,
        ConsentSubject::guest(booking.guest_id).with_booking(booking.id),
        consents,
        context,
    )
    .await?;
    crate::modules::payments::service::create_paypal_order(pool, &booking).await
}

pub async fn token_capture_paypal(
    pool: &DbPool,
    token: &str,
    order_id: &str,
    payment_id: i64,
) -> Result<crate::models::PaymentActionResponse, ApiError> {
    let booking = require_valid_token(pool, token).await?;
    crate::modules::payments::service::capture_paypal_payment(pool, &booking, order_id, payment_id)
        .await
}

fn validate_review_rating(value: f64, field: &str) -> Result<rust_decimal::Decimal, ApiError> {
    if !value.is_finite() || !(1.0..=5.0).contains(&value) {
        return Err(ApiError::BadRequest(format!(
            "{field} must be between 1.0 and 5.0"
        )));
    }
    let rounded = (value * 100.0).round() / 100.0;
    rust_decimal::Decimal::from_f64_retain(rounded)
        .map(|d| d.round_dp(2))
        .ok_or_else(|| ApiError::BadRequest(format!("Invalid {field}")))
}

fn validate_optional_review_rating(
    value: Option<f64>,
    field: &str,
) -> Result<Option<rust_decimal::Decimal>, ApiError> {
    value.map(|v| validate_review_rating(v, field)).transpose()
}

fn sanitize_review_text(
    raw: Option<&str>,
    field: &str,
    max_chars: usize,
    is_title: bool,
) -> Result<Option<String>, ApiError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let cleaned = if is_title {
        Sanitizer::sanitize_text(raw)
    } else {
        Sanitizer::sanitize_notes(raw)
    };
    let trimmed = cleaned.trim().to_string();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max_chars {
        return Err(ApiError::BadRequest(format!(
            "{field} must be {max_chars} characters or fewer"
        )));
    }
    Ok(Some(trimmed))
}

fn parse_arrival_time(raw: &str) -> Result<chrono::NaiveTime, ApiError> {
    let trimmed = raw.trim();
    chrono::NaiveTime::parse_from_str(trimmed, "%H:%M")
        .or_else(|_| chrono::NaiveTime::parse_from_str(trimmed, "%H:%M:%S"))
        .map_err(|_| {
            ApiError::BadRequest("expected_arrival_time must be in HH:MM format".to_string())
        })
}

/// POST /guest-portal/me/bookings/{booking_id}/review
pub async fn submit_my_booking_review(
    pool: &DbPool,
    guest_id: i64,
    booking_id: i64,
    input: crate::models::SubmitGuestReviewRequest,
) -> Result<crate::models::GuestPortalReviewResponse, ApiError> {
    let booking = resolve_owned_booking(pool, guest_id, booking_id).await?;
    if !matches!(
        booking.status.as_str(),
        "checked_in" | "auto_checked_in" | "late_checkout" | "checked_out" | "completed"
    ) {
        return Err(ApiError::BadRequest(
            "Reviews can only be submitted after check-in or check-out.".to_string(),
        ));
    }

    let overall_rating = validate_review_rating(input.overall_rating, "overall_rating")?;
    let cleanliness_rating =
        validate_optional_review_rating(input.cleanliness_rating, "cleanliness_rating")?;
    let service_rating = validate_optional_review_rating(input.service_rating, "service_rating")?;
    let comfort_rating = validate_optional_review_rating(input.comfort_rating, "comfort_rating")?;
    let location_rating =
        validate_optional_review_rating(input.location_rating, "location_rating")?;
    let value_rating = validate_optional_review_rating(input.value_rating, "value_rating")?;

    let title = sanitize_review_text(input.title.as_deref(), "title", 255, true)?;
    let content = sanitize_review_text(input.content.as_deref(), "content", 4000, false)?;
    let pros = sanitize_review_text(input.pros.as_deref(), "pros", 2000, false)?;
    let cons = sanitize_review_text(input.cons.as_deref(), "cons", 2000, false)?;

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    if !GuestPortalSessionRepository::claim_review_slot_tx(&mut tx, guest_id, booking_id).await? {
        return Err(ApiError::Conflict(
            "A review has already been submitted for this booking.".to_string(),
        ));
    }

    let review = GuestPortalSessionRepository::insert_guest_review_tx(
        &mut tx,
        guest_id,
        booking_id,
        overall_rating,
        cleanliness_rating,
        service_rating,
        comfort_rating,
        location_rating,
        value_rating,
        title.as_deref(),
        content.as_deref(),
        pros.as_deref(),
        cons.as_deref(),
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: None,
            action: "guest_review_submitted",
            resource_type: "guest_review",
            resource_id: Some(review.id),
            details: Some(serde_json::json!({
                "guest_id": guest_id,
                "booking_id": booking_id,
                "booking_number": booking.booking_number,
                "overall_rating": review.overall_rating,
            })),
            ..Default::default()
        },
    )
    .await?;

    let mut notified_staff = false;
    if overall_rating <= rust_decimal::Decimal::from(2) {
        let subject = format!("review:{}", review.id);
        let notif_title = format!(
            "Low guest review ({:.1}/5) for {}",
            review.overall_rating, booking.booking_number
        );
        let notif_body = content
            .as_deref()
            .or(title.as_deref())
            .map(|s| s.chars().take(240).collect::<String>())
            .unwrap_or_else(|| {
                format!(
                    "Guest submitted a low rating ({:.1}/5) for booking {}.",
                    review.overall_rating, booking.booking_number
                )
            });
        notified_staff = crate::modules::system::notifications::notify_staff_tx(
            &mut tx,
            crate::modules::system::notifications::StaffNotificationDraft {
                audience_permission: "bookings:read",
                kind: "low_guest_review",
                subject: Some(&subject),
                title: &notif_title,
                body: Some(&notif_body),
            },
        )
        .await?;
    }

    tx.commit().await.map_err(ApiError::from)?;
    if notified_staff {
        crate::modules::system::notifications::publish_notifications_changed(pool);
    }
    crate::modules::system::notifications::publish_domain_changed(pool, "guests");
    Ok(review)
}

/// GET /guest-portal/me/bookings/{booking_id}/invoice.pdf
pub async fn get_my_booking_invoice_pdf(
    pool: &DbPool,
    guest_id: i64,
    booking_id: i64,
) -> Result<(String, Vec<u8>), ApiError> {
    let _booking = resolve_owned_booking(pool, guest_id, booking_id).await?;
    let services: Vec<_> =
        crate::modules::services::repository::ServiceRepository::list_for_booking(pool, booking_id)
            .await?
            .into_iter()
            .filter(|item| item.status != "void")
            .collect();

    if services.is_empty() {
        return crate::modules::payments::service::render_invoice_pdf_bytes(pool, 0, booking_id)
            .await;
    }

    let preview =
        crate::modules::payments::service::get_invoice_preview(pool, 0, booking_id).await?;
    let inv = &preview.invoice;
    let hotel = crate::modules::communications::email_layout::hotel_display_name();
    let cur = inv.currency.as_str();
    let mut rows = vec![
        ("Invoice Number".to_string(), inv.invoice_number.clone()),
        ("Status".to_string(), inv.status.clone()),
        ("Issue Date".to_string(), inv.issue_date.to_string()),
    ];
    if let Some(check_in) = inv.check_in_date {
        rows.push(("Check-in".to_string(), check_in.to_string()));
    }
    if let Some(check_out) = inv.check_out_date {
        rows.push(("Check-out".to_string(), check_out.to_string()));
    }
    if let Some(nights) = inv.number_of_nights {
        rows.push(("Nights".to_string(), nights.to_string()));
    }
    if let Some(room) = inv.room_number.as_deref() {
        let label = match inv.room_type.as_deref() {
            Some(rt) => format!("{room} ({rt})"),
            None => room.to_string(),
        };
        rows.push(("Room".to_string(), label));
    }
    rows.push(("Subtotal".to_string(), format!("{cur} {:.2}", inv.subtotal)));
    if inv.tax_amount > rust_decimal::Decimal::ZERO {
        rows.push(("Tax".to_string(), format!("{cur} {:.2}", inv.tax_amount)));
    }
    if inv.discount_amount > rust_decimal::Decimal::ZERO {
        rows.push((
            "Discount".to_string(),
            format!("-{cur} {:.2}", inv.discount_amount),
        ));
    }
    rows.push((
        "Total".to_string(),
        format!("{cur} {:.2}", inv.total_amount),
    ));
    rows.push(("Paid".to_string(), format!("{cur} {:.2}", inv.paid_amount)));
    rows.push((
        "Balance Due".to_string(),
        format!("{cur} {:.2}", inv.balance_due),
    ));

    let folio = crate::modules::payments::receipt_pdf::FolioPdf {
        hotel,
        heading: format!("Invoice {}", inv.invoice_number),
        subtitle: inv.billing_name.clone(),
        rows,
        qr_payload: Some(format!("invoice:{}:{}", inv.invoice_number, inv.booking_id)),
    };
    let service_lines: Vec<crate::modules::payments::receipt_pdf::FolioServiceLine> = services
        .into_iter()
        .map(
            |item| crate::modules::payments::receipt_pdf::FolioServiceLine {
                label: format!(
                    "{} x{} ({})",
                    item.service_name, item.quantity, item.folio_window
                ),
                amount: format!("{cur} {:.2}", item.total_price),
            },
        )
        .collect();

    let bytes = tokio::task::spawn_blocking(move || {
        crate::modules::payments::receipt_pdf::render_folio_pdf_with_services(
            &folio,
            &service_lines,
        )
    })
    .await
    .map_err(|e| ApiError::Internal(format!("invoice PDF task failed: {e}")))?
    .map_err(ApiError::Internal)?;

    let safe_num: String = inv
        .invoice_number
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok((format!("invoice-{safe_num}.pdf"), bytes))
}

/// PATCH /guest-portal/me/bookings/{booking_id}/requests
pub async fn update_my_booking_requests(
    pool: &DbPool,
    guest_id: i64,
    booking_id: i64,
    input: crate::models::UpdateGuestBookingRequestsInput,
) -> Result<crate::models::GuestBookingRequestsResponse, ApiError> {
    if input.special_requests.is_none()
        && input.expected_arrival_time.is_none()
        && input.smoking_preference.is_none()
    {
        return Err(ApiError::BadRequest(
            "Provide at least one request field to update.".to_string(),
        ));
    }

    let booking = resolve_owned_booking(pool, guest_id, booking_id).await?;
    if !matches!(
        booking.status.as_str(),
        "pending"
            | "pending_payment"
            | "pending_confirmation"
            | "confirmed"
            | "checked_in"
            | "auto_checked_in"
    ) {
        return Err(ApiError::Conflict(format!(
            "Stay requests cannot be updated for a {} booking.",
            booking.status
        )));
    }

    let update_special_requests = input.special_requests.is_some();
    let special_requests = sanitize_review_text(
        input.special_requests.as_deref(),
        "special_requests",
        2000,
        false,
    )?;

    let update_arrival_time = input.expected_arrival_time.is_some();
    let arrival_time = input
        .expected_arrival_time
        .as_deref()
        .map(parse_arrival_time)
        .transpose()?;

    let update_smoking = input.smoking_preference.is_some();
    let smoking_preference = if update_smoking {
        crate::modules::guest_booking::validation::validate_smoking_preference(
            input.smoking_preference.as_deref(),
        )?
        .map(|pref| pref.as_str().to_string())
    } else {
        None
    };

    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    let updated = GuestPortalSessionRepository::update_booking_requests_tx(
        &mut tx,
        guest_id,
        booking_id,
        &super::session_repository::BookingRequestsPatch {
            update_special_requests,
            special_requests: special_requests.as_deref(),
            update_arrival_time,
            arrival_time,
            update_smoking,
            smoking_preference: smoking_preference.as_deref(),
        },
    )
    .await?;

    AuditLog::log_event_tx(
        &mut tx,
        AuditEvent {
            user_id: None,
            action: "guest_booking_requests_updated",
            resource_type: "booking",
            resource_id: Some(booking_id),
            details: Some(serde_json::json!({
                "guest_id": guest_id,
                "booking_number": booking.booking_number,
                "updated_special_requests": update_special_requests,
                "updated_expected_arrival_time": update_arrival_time,
                "updated_smoking_preference": update_smoking,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;
    crate::modules::system::notifications::publish_domain_changed(pool, "bookings");
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_name_match_allows_case_and_whitespace_differences() {
        assert!(guest_name_matches(" John   Wong ", "john wong"));
        assert!(guest_name_matches("Deeplink Retest", " deeplink  retest "));
    }

    #[test]
    fn guest_name_match_rejects_empty_or_different_name() {
        assert!(!guest_name_matches("John Wong", ""));
        assert!(!guest_name_matches("John Wong", "Jane Wong"));
        assert!(!guest_name_matches("John Wong", "John"));
    }

    #[test]
    fn verification_failure_message_is_generic() {
        let err = verify_booking_failure();
        assert!(
            matches!(err, ApiError::Unauthorized(message) if message == VERIFY_BOOKING_FAILURE)
        );
    }

    #[test]
    fn session_token_hash_is_deterministic_and_hides_the_raw_token() {
        let token = generate_session_token();
        // 256-bit token -> 64 hex chars.
        assert_eq!(token.len(), 64);

        let hash_a = hash_session_token(&token);
        let hash_b = hash_session_token(&token);
        // Same input hashes identically (needed for lookup by hash)...
        assert_eq!(hash_a, hash_b);
        // ...but a different token yields a different hash...
        assert_ne!(hash_a, hash_session_token(&generate_session_token()));
        // ...and the hash never contains the raw token.
        assert_eq!(hash_a.len(), 64);
        assert_ne!(hash_a, token);
    }

    #[test]
    fn booking_access_token_is_persisted_as_prefixed_hash() {
        let token = generate_session_token();
        let stored = persist_booking_access_token(&token);
        assert!(
            stored.starts_with("sha256:"),
            "stored value must be distinguishable from a 64-hex token, got {stored}"
        );
        assert_eq!(stored.len(), "sha256:".len() + 64);
        assert_ne!(stored, token);
        assert!(
            !stored.contains(&token),
            "raw token must not appear in the stored hash"
        );
    }

    #[test]
    fn presented_booking_token_matches_its_persisted_hash() {
        let token = generate_session_token();
        let stored = persist_booking_access_token(&token);
        assert!(booking_access_token_matches(&token, &stored));
        assert!(!booking_access_token_matches(
            &generate_session_token(),
            &stored
        ));
    }

    #[test]
    fn presented_booking_token_still_matches_legacy_plaintext_rows() {
        let token = generate_session_token();
        assert!(booking_access_token_matches(&token, &token));
    }

    #[test]
    fn dumped_persisted_hash_cannot_be_replayed_as_the_token() {
        let token = generate_session_token();
        let stored = persist_booking_access_token(&token);
        // An attacker who copies pre_checkin_token out of the database and
        // submits that value as the URL token must not authenticate. Dual-read
        // of hash-then-plaintext would otherwise treat the stored hash as a
        // legacy plaintext row.
        assert!(!booking_access_token_matches(&stored, &stored));
    }

    #[test]
    fn page_query_clamps_page_and_per_page() {
        use crate::models::GuestPortalPageQuery;

        // Defaults: per_page 20, page 1 -> offset 0.
        let (limit, offset) = GuestPortalPageQuery {
            page: None,
            per_page: None,
            search: None,
        }
        .limit_offset();
        assert_eq!((limit, offset), (20, 0));

        // per_page capped at 100, page floored at 1.
        let (limit, offset) = GuestPortalPageQuery {
            page: Some(0),
            per_page: Some(500),
            search: None,
        }
        .limit_offset();
        assert_eq!((limit, offset), (100, 0));

        // per_page floored at 1 when non-positive.
        let (limit, _) = GuestPortalPageQuery {
            page: Some(3),
            per_page: Some(0),
            search: None,
        }
        .limit_offset();
        assert_eq!(limit, 1);

        // Offset is (page-1)*per_page.
        let (_, offset) = GuestPortalPageQuery {
            page: Some(3),
            per_page: Some(20),
            search: None,
        }
        .limit_offset();
        assert_eq!(offset, 40);
    }

    #[test]
    fn cancellation_block_reason_matrix() {
        // An in-flight request wins over every other state.
        assert!(
            cancellation_block_reason("confirmed", true, true, true)
                .is_some_and(|reason| reason.contains("already being reviewed"))
        );
        // Past/cancelled stays are never actionable.
        assert!(cancellation_block_reason("checked_out", false, false, true).is_some());
        assert!(cancellation_block_reason("void", false, false, true).is_some());
        // Unpaid self-service follows the admin toggle...
        assert!(cancellation_block_reason("pending_payment", false, false, true).is_none());
        assert!(cancellation_block_reason("pending_payment", false, false, false).is_some());
        // ...while a paid booking always reaches the staff-request path —
        // the toggle only switches off instant cancellation, not the right to
        // ask for one.
        assert!(cancellation_block_reason("confirmed", false, true, true).is_none());
        assert!(cancellation_block_reason("confirmed", false, true, false).is_none());
    }

    #[test]
    fn precheckin_request_strips_html_control_chars_and_normalizes_contact_fields() {
        let mut req = PreCheckInUpdateRequest {
            guest_update: crate::models::GuestUpdateInput {
                first_name: Some("  Alice\u{0007}  ".to_string()),
                last_name: Some(" O'Brien\r\n ".to_string()),
                email: Some("  Guest.Name@Example.COM  ".to_string()),
                phone: Some("+60 (12) 345-6789".to_string()),
                alt_phone: Some("03-1234 5678".to_string()),
                address_line1: Some(" 12 Jalan\tTest\r\n ".to_string()),
                postal_code: Some(" 50000\n ".to_string()),
                ..Default::default()
            },
            market_code: Some(" WALK_IN\u{0000} ".to_string()),
            special_requests: Some(
                "<script>alert(1)</script>Quiet floor please\u{0007}".to_string(),
            ),
        };

        sanitize_precheckin_request(&mut req).expect("valid sanitized precheckin must pass");

        assert_eq!(req.guest_update.first_name.as_deref(), Some("Alice"));
        assert_eq!(req.guest_update.last_name.as_deref(), Some("O'Brien"));
        assert_eq!(
            req.guest_update.email.as_deref(),
            Some("guest.name@example.com")
        );
        assert_eq!(req.guest_update.phone.as_deref(), Some("+60123456789"));
        assert_eq!(req.guest_update.alt_phone.as_deref(), Some("0312345678"));
        assert_eq!(
            req.guest_update.address_line1.as_deref(),
            Some("12 JalanTest")
        );
        assert_eq!(req.guest_update.postal_code.as_deref(), Some("50000"));
        assert_eq!(req.market_code.as_deref(), Some("WALK_IN"));
        assert_eq!(req.special_requests.as_deref(), Some("Quiet floor please"));
    }

    #[test]
    fn precheckin_request_rejects_overlong_fields_and_preserves_blank_email_clear() {
        let mut clear_email = PreCheckInUpdateRequest {
            guest_update: crate::models::GuestUpdateInput {
                email: Some("   ".to_string()),
                ..Default::default()
            },
            market_code: None,
            special_requests: None,
        };
        sanitize_precheckin_request(&mut clear_email).expect("blank email clear must succeed");
        assert_eq!(clear_email.guest_update.email.as_deref(), Some(""));

        let cases = [
            PreCheckInUpdateRequest {
                guest_update: crate::models::GuestUpdateInput {
                    first_name: Some("a".repeat(101)),
                    ..Default::default()
                },
                market_code: None,
                special_requests: None,
            },
            PreCheckInUpdateRequest {
                guest_update: crate::models::GuestUpdateInput {
                    postal_code: Some("1".repeat(21)),
                    ..Default::default()
                },
                market_code: None,
                special_requests: None,
            },
            PreCheckInUpdateRequest {
                guest_update: crate::models::GuestUpdateInput {
                    phone: Some("1".repeat(65)),
                    ..Default::default()
                },
                market_code: None,
                special_requests: None,
            },
            PreCheckInUpdateRequest {
                guest_update: crate::models::GuestUpdateInput {
                    email: Some(format!("{}@example.com", "a".repeat(250))),
                    ..Default::default()
                },
                market_code: None,
                special_requests: None,
            },
            PreCheckInUpdateRequest {
                guest_update: Default::default(),
                market_code: None,
                special_requests: Some("x".repeat(2001)),
            },
        ];

        for mut case in cases {
            assert!(
                matches!(
                    sanitize_precheckin_request(&mut case),
                    Err(ApiError::BadRequest(_))
                ),
                "overlong precheckin field must fail validation"
            );
        }
    }
}
