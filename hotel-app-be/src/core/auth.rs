use super::config;
use super::db::DbPool;
use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use bcrypt::verify;
use chrono::{Duration, Utc};
use hex;
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use rand::RngExt;
use regex::Regex;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, Row};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Instant;
use totp_rs::{Algorithm, Builder as TotpBuilder, Secret};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String, // user_id
    pub username: String,
    pub iss: String,
    pub aud: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exp: Option<usize>,
    pub iat: usize,
    pub roles: Vec<String>,
    /// Stable refresh-session identifier. Tokens minted before session management
    /// deliberately omit it and remain valid until their normal expiry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid: Option<String>,
}

pub struct AuthService;

#[derive(Debug, FromRow)]
pub struct ActiveSessionRecord {
    pub id: String,
    pub user_agent: Option<String>,
    pub ip_address: Option<String>,
    pub created_at: chrono::DateTime<Utc>,
    pub last_used_at: Option<chrono::DateTime<Utc>>,
    pub expires_at: chrono::DateTime<Utc>,
    /// IANA zone the browser reported at sign-in, e.g. `Asia/Kuala_Lumpur`.
    /// Approximate location only — nothing here geolocates an IP.
    pub client_timezone: Option<String>,
}

const ACCESS_TOKEN_TTL_MINUTES: i64 = 30;
/// `aud` claim pinned on step-up tokens — they prove recent re-authentication
/// for a single privileged operation and are never accepted as access tokens.
const STEP_UP_AUDIENCE: &str = "data-transfer-step-up";
/// Step-up lifetime: long enough to cover the confirm dialog + file picker,
/// short enough that "re-authenticated recently" stays meaningful.
const STEP_UP_TTL_SECS: i64 = 120;
const SESSION_CACHE_MAX_ENTRIES: usize = 10_000;
static SESSION_CACHE_TTL: LazyLock<std::time::Duration> = LazyLock::new(|| {
    let secs = std::env::var("SESSION_CACHE_TTL_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(5);
    std::time::Duration::from_secs(secs)
});
static ACTIVE_SESSION_CACHE: LazyLock<Mutex<HashMap<(i64, String), Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static SESSION_CACHE_EPOCH: AtomicU64 = AtomicU64::new(0);
static JWT_SECRET: OnceLock<String> = OnceLock::new();

fn jwt_secret() -> &'static str {
    JWT_SECRET
        .get_or_init(|| {
            let secret = config::get().jwt_secret.clone();
            config::validate_jwt_secret(&secret).expect("JWT_SECRET must meet minimum length");
            secret
        })
        .as_str()
}

fn is_desktop_mode() -> bool {
    config::try_get()
        .map(|config| config.desktop_mode)
        .unwrap_or_else(config::parse_desktop_mode_env)
}

fn access_token_expiration(now: chrono::DateTime<Utc>, _desktop_mode: bool) -> Option<usize> {
    Some((now + Duration::minutes(ACCESS_TOKEN_TTL_MINUTES)).timestamp() as usize)
}

fn jwt_validation(_desktop_mode: bool) -> Validation {
    let mut validation = Validation::default();
    let config = config::try_get();
    let issuer = config
        .map(|config| config.jwt_issuer.as_str())
        .unwrap_or("hotel-app-be");
    let audience = config
        .map(|config| config.jwt_audience.as_str())
        .unwrap_or("hotel-web");
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[audience]);
    validation
}

fn uppercase_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"[A-Z]").expect("uppercase regex must compile"))
}

fn lowercase_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"[a-z]").expect("lowercase regex must compile"))
}

fn digit_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"\d").expect("digit regex must compile"))
}

fn special_character_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"[!@#$%^&*(),.?":{}|<>_\-+=\[\]\\';/~`]"#)
            .expect("special character regex must compile")
    })
}

const WEAK_PASSWORDS: &[&str] = &[
    "password",
    "password123",
    "12345678",
    "qwerty123",
    "abc123456",
    "password1",
    "welcome123",
    "admin123",
    "letmein123",
    "monkey123",
];

impl AuthService {
    // ---- TOTP secret encryption-at-rest (L4) -------------------------------
    //
    // The column previously stored the base32 TOTP seed in plaintext, making a
    // stolen backup file enough to forge codes for every account. Secrets are
    // sealed with AES-256-GCM under TOTP_ENCRYPTION_KEY and persisted as
    // `enc1:<urlsafe-base64(nonce || ciphertext+tag)>`. Rows written before
    // the key existed have no prefix and are passed through untouched, so
    // enabling the key never locks anyone out; they re-encrypt on their next
    // setup/disable cycle.

    /// Decode TOTP_ENCRYPTION_KEY: 32-byte std-base64, 64-char hex, or a raw
    /// ASCII string of at least 32 bytes (hashed to 32). `None` when unset or
    /// before configuration is initialised (unit tests).
    pub fn totp_encryption_key_from_env() -> Option<[u8; 32]> {
        Self::totp_encryption_key_from_config(
            config::try_get().and_then(|c| c.totp_encryption_key.clone()),
        )
    }

    pub(crate) fn totp_encryption_key_from_config(raw: Option<String>) -> Option<[u8; 32]> {
        let raw = raw.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(raw)
            && bytes.len() == 32
        {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Some(key);
        }
        if raw.len() == 64
            && let Ok(bytes) = hex::decode(raw)
            && bytes.len() == 32
        {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Some(key);
        }
        if raw.len() >= 32 {
            return Some(Sha256::digest(raw.as_bytes()).into());
        }
        log::error!(
            "TOTP_ENCRYPTION_KEY must be base64/hex of 32 bytes, or an ASCII string of at least 32 characters"
        );
        None
    }

    fn seal_with(key: &[u8; 32], plaintext: &str) -> String {
        let mut rng = rand::rng();
        let nonce_bytes: [u8; 12] = rng.random();
        let mut in_out = plaintext.as_bytes().to_vec();
        let sealing_key = UnboundKey::new(&AES_256_GCM, key).expect("valid AES-256 key");
        let nonce = Nonce::assume_unique_for_key(nonce_bytes);
        let sealing_key = LessSafeKey::new(sealing_key);
        let tag_len = sealing_key.algorithm().tag_len();
        sealing_key
            .seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
            .expect("AES-256-GCM seal cannot fail with valid key/nonce");
        let ciphertext = &in_out[..in_out.len() - tag_len];
        let tag = &in_out[in_out.len() - tag_len..];
        let mut payload = Vec::with_capacity(12 + in_out.len());
        payload.extend_from_slice(&nonce_bytes);
        payload.extend_from_slice(ciphertext);
        payload.extend_from_slice(tag);
        format!("enc1:{}", B64URL.encode(payload))
    }

    fn open_with(key: &[u8; 32], stored: &str) -> Result<String, String> {
        let mut payload = B64URL
            .decode(stored.trim_start_matches("enc1:"))
            .map_err(|e| format!("corrupt encrypted TOTP secret: {e}"))?;
        if payload.len() < 12 + 16 {
            return Err("corrupt encrypted TOTP secret: too short".to_string());
        }
        let (nonce_bytes, in_out) = payload.split_at_mut(12);
        let mut nonce_array = [0u8; 12];
        nonce_array.copy_from_slice(nonce_bytes);
        let opening_key = UnboundKey::new(&AES_256_GCM, key).expect("valid AES-256 key");
        let opening_key = LessSafeKey::new(opening_key);
        let nonce = Nonce::assume_unique_for_key(nonce_array);
        let plain = opening_key
            .open_in_place(nonce, Aad::empty(), in_out)
            .map_err(|_| "encrypted TOTP secret failed authentication".to_string())?;
        String::from_utf8(plain.to_vec())
            .map_err(|_| "decrypted TOTP secret is not UTF-8".to_string())
    }

    /// Encrypt for storage. Without a configured key this is the identity
    /// function (plaintext status quo), keeping existing deployments booting.
    pub fn encrypt_stored_totp_secret(plaintext: &str) -> String {
        match Self::totp_encryption_key_from_env() {
            Some(key) => Self::seal_with(&key, plaintext),
            None => plaintext.to_string(),
        }
    }

    /// Recover the plaintext seed from what is stored. Legacy plaintext rows
    /// pass through unchanged; `enc1:` rows require the key.
    pub fn decrypt_stored_totp_secret(stored: &str) -> Result<String, String> {
        if !stored.starts_with("enc1:") {
            return Ok(stored.to_string());
        }
        match Self::totp_encryption_key_from_env() {
            Some(key) => Self::open_with(&key, stored),
            None => Err(
                "TOTP secret is encrypted but TOTP_ENCRYPTION_KEY is not configured".to_string(),
            ),
        }
    }

    pub fn init_jwt_secret(secret: &str) -> Result<(), String> {
        config::validate_jwt_secret(secret)?;

        let _ = JWT_SECRET.set(secret.to_string());
        Ok(())
    }

    /// Generates an access token bound to one persisted refresh session.
    pub fn generate_session_jwt(
        user_id: i64,
        username: String,
        roles: Vec<String>,
        session_id: String,
    ) -> Result<String, jsonwebtoken::errors::Error> {
        let now = Utc::now();
        let exp = access_token_expiration(now, is_desktop_mode());
        let claims = Claims {
            sub: user_id.to_string(),
            username,
            iss: config::try_get()
                .map(|config| config.jwt_issuer.clone())
                .unwrap_or_else(|| "hotel-app-be".to_string()),
            aud: config::try_get()
                .map(|config| config.jwt_audience.clone())
                .unwrap_or_else(|| "hotel-web".to_string()),
            exp,
            iat: now.timestamp() as usize,
            roles,
            sid: Some(session_id),
        };

        encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(jwt_secret().as_ref()),
        )
    }

    pub fn verify_jwt(token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
        decode::<Claims>(
            token,
            &DecodingKey::from_secret(jwt_secret().as_ref()),
            &jwt_validation(is_desktop_mode()),
        )
        .map(|data| data.claims)
    }

    /// Mint a short-lived step-up token proving recent re-authentication for
    /// one privileged operation (full/backup data export, restore import).
    /// The token carries the dedicated [`STEP_UP_AUDIENCE`] so it is useless
    /// as an access token, is bound to the caller's refresh session (`sid`),
    /// and always expires — desktop mode never disables this expiry.
    pub fn issue_step_up_token(
        user_id: i64,
        username: String,
        session_id: Option<String>,
    ) -> Result<String, jsonwebtoken::errors::Error> {
        let now = Utc::now();
        let claims = Claims {
            sub: user_id.to_string(),
            username,
            iss: config::try_get()
                .map(|config| config.jwt_issuer.clone())
                .unwrap_or_else(|| "hotel-app-be".to_string()),
            aud: STEP_UP_AUDIENCE.to_string(),
            exp: Some((now + Duration::seconds(STEP_UP_TTL_SECS)).timestamp() as usize),
            iat: now.timestamp() as usize,
            roles: Vec::new(),
            sid: session_id,
        };
        encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(jwt_secret().as_ref()),
        )
    }

    /// Verify a step-up token: signature, expiry, and the pinned step-up
    /// audience. Returns the claims so the caller can compare `sub` and `sid`
    /// against the live session token — audience alone does not prove the
    /// token belongs to this user.
    pub fn verify_step_up_token(token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
        let mut validation = Validation::default();
        let issuer = config::try_get()
            .map(|config| config.jwt_issuer.clone())
            .unwrap_or_else(|| "hotel-app-be".to_string());
        validation.set_issuer(&[issuer]);
        validation.set_audience(&[STEP_UP_AUDIENCE]);
        decode::<Claims>(
            token,
            &DecodingKey::from_secret(jwt_secret().as_ref()),
            &validation,
        )
        .map(|data| data.claims)
    }

    /// Hash a new password using Argon2id on the blocking pool.
    pub async fn hash_password(password: &str) -> Result<String, String> {
        let password = password.to_owned();
        tokio::task::spawn_blocking(move || {
            let mut salt_bytes = [0u8; 16];
            rand::fill(&mut salt_bytes);
            let salt = SaltString::encode_b64(&salt_bytes)
                .map_err(|error| format!("salt encoding failed: {error}"))?;
            Argon2::default()
                .hash_password(password.as_bytes(), &salt)
                .map(|ph| ph.to_string())
                .map_err(|error| format!("password hashing failed: {error}"))
        })
        .await
        .map_err(|join_error| format!("password hashing worker failed: {join_error}"))?
    }

    /// Returns `true` when an existing password hash uses legacy bcrypt (or
    /// older parameters) and should be transparently upgraded to Argon2id on
    /// the next successful login.
    pub fn needs_password_rehash(hash: &str) -> bool {
        !hash.starts_with("$argon2id$")
    }

    /// Verify a candidate password against either an Argon2id PHC string or a
    /// legacy bcrypt hash (`$2a$` / `$2b$` / `$2y$`) on the blocking pool.
    pub async fn verify_password(password: &str, hash: &str) -> Result<bool, String> {
        let password = password.to_owned();
        let hash = hash.to_owned();
        tokio::task::spawn_blocking(move || {
            if hash.starts_with("$argon2") {
                let parsed = PasswordHash::new(&hash)
                    .map_err(|error| format!("invalid argon2 hash: {error}"))?;
                Ok(Argon2::default()
                    .verify_password(password.as_bytes(), &parsed)
                    .is_ok())
            } else {
                verify(&password, &hash)
                    .map_err(|error| format!("password verification failed: {error}"))
            }
        })
        .await
        .map_err(|join_error| format!("password verification worker failed: {join_error}"))?
    }

    /// Validates password complexity and returns an error message if invalid
    pub fn validate_password(password: &str) -> Result<(), String> {
        // Minimum length check (count Unicode scalar values, not UTF-8 bytes)
        if password.chars().count() < 8 {
            return Err("Password must be at least 8 characters long".to_string());
        }

        // Maximum length check (bcrypt silently truncates inputs beyond 72 bytes,
        // and long passwords also cause unnecessary CPU work).
        if password.len() > 72 {
            return Err("Password must not exceed 72 bytes".to_string());
        }

        // Check for at least one uppercase letter
        let has_uppercase = uppercase_regex().is_match(password);
        if !has_uppercase {
            return Err("Password must contain at least one uppercase letter".to_string());
        }

        // Check for at least one lowercase letter
        let has_lowercase = lowercase_regex().is_match(password);
        if !has_lowercase {
            return Err("Password must contain at least one lowercase letter".to_string());
        }

        // Check for at least one digit
        let has_digit = digit_regex().is_match(password);
        if !has_digit {
            return Err("Password must contain at least one number".to_string());
        }

        // Check for at least one special character
        let has_special = special_character_regex().is_match(password);
        if !has_special {
            return Err("Password must contain at least one special character".to_string());
        }

        // Check for common weak passwords
        let lowercase_pwd = password.to_lowercase();
        for weak in WEAK_PASSWORDS {
            if lowercase_pwd.contains(weak) {
                return Err("Password is too common or weak".to_string());
            }
        }

        Ok(())
    }

    /// Generates a cryptographically secure refresh token
    pub fn generate_refresh_token() -> String {
        let mut rng = rand::rng();
        let token_bytes: [u8; 32] = rng.random();
        hex::encode(token_bytes)
    }

    /// Hashes a refresh token for secure storage
    pub fn hash_refresh_token(token: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(token.as_bytes());
        hex::encode(hasher.finalize())
    }

    /// Stores a refresh token in the database
    pub async fn store_refresh_token(
        pool: &DbPool,
        user_id: i64,
        token: &str,
        expires_in_days: i64,
        ip_address: Option<&str>,
        user_agent: Option<&str>,
        client_timezone: Option<&str>,
    ) -> Result<String, sqlx::Error> {
        let session_id = crate::core::db::generate_uuid();
        let token_hash = Self::hash_refresh_token(token);
        let expires_at = Utc::now() + Duration::days(expires_in_days);

        let query = r#"
                INSERT INTO refresh_tokens (id, user_id, token_hash, ip_address, user_agent, expires_at, client_timezone)
                VALUES ($1::uuid, $2, $3, $4::inet, $5, $6, $7)
            "#;
        sqlx::query(query)
            .bind(&session_id)
            .bind(user_id)
            .bind(token_hash)
            .bind(ip_address)
            .bind(user_agent)
            .bind(expires_at)
            .bind(client_timezone)
            .execute(pool)
            .await?;

        Ok(session_id)
    }

    /// Validates a refresh token and returns the user_id if valid
    pub async fn validate_refresh_token(
        pool: &DbPool,
        token: &str,
    ) -> Result<Option<(i64, String)>, sqlx::Error> {
        let token_hash = Self::hash_refresh_token(token);

        let query = r#"
                SELECT user_id, id::text AS session_id
                FROM refresh_tokens
                WHERE token_hash = $1 AND expires_at > CURRENT_TIMESTAMP
                  AND revoked_at IS NULL AND is_revoked = false
            "#;
        let result = sqlx::query(query)
            .bind(token_hash)
            .fetch_optional(pool)
            .await?;

        Ok(result.map(|row| {
            (
                sqlx::Row::try_get::<i64, _>(&row, "user_id").unwrap_or_default(),
                sqlx::Row::try_get::<String, _>(&row, "session_id").unwrap_or_default(),
            )
        }))
    }

    /// Atomically replaces a refresh token while preserving the session row and
    /// its stable identifier. A replayed token cannot win this update twice.
    pub async fn rotate_refresh_token(
        pool: &DbPool,
        session_id: &str,
        previous_token: &str,
        next_token: &str,
        expires_in_days: i64,
    ) -> Result<bool, sqlx::Error> {
        let previous_hash = Self::hash_refresh_token(previous_token);
        let next_hash = Self::hash_refresh_token(next_token);
        let expires_at = Utc::now() + Duration::days(expires_in_days);
        let mut tx = pool.begin().await?;
        let user_id: Option<i64> = sqlx::query_scalar(
            r#"
                UPDATE refresh_tokens
                SET previous_token_hash = token_hash, token_hash = $1, expires_at = $2, last_used_at = CURRENT_TIMESTAMP
                WHERE id = $3::uuid AND token_hash = $4 AND revoked_at IS NULL AND is_revoked = false
                  AND expires_at > CURRENT_TIMESTAMP
                RETURNING user_id
            "#,
        )
        .bind(&next_hash)
        .bind(expires_at)
        .bind(session_id)
        .bind(&previous_hash)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(user_id) = user_id else {
            tx.commit().await?;
            return Ok(false);
        };

        sqlx::query(
            r#"
            INSERT INTO refresh_token_history (token_hash, session_id, user_id)
            VALUES ($1, $2::uuid, $3)
            ON CONFLICT (token_hash) DO NOTHING
            "#,
        )
        .bind(&previous_hash)
        .bind(session_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(true)
    }

    /// Detects reuse of an already-rotated refresh token (`previous_token_hash`).
    /// When matched on an active session, revokes the session immediately and
    /// clears its validation cache so any stolen sibling tokens stop working.
    pub async fn revoke_session_if_reused_refresh_token(
        pool: &DbPool,
        token: &str,
    ) -> Result<Option<(i64, String)>, sqlx::Error> {
        let token_hash = Self::hash_refresh_token(token);
        let row = sqlx::query(
            r#"
            UPDATE refresh_tokens
            SET is_revoked = true, revoked_at = CURRENT_TIMESTAMP
            WHERE (previous_token_hash = $1
               OR id IN (SELECT session_id FROM refresh_token_history WHERE token_hash = $1))
              AND revoked_at IS NULL AND is_revoked = false
            RETURNING user_id, id::text AS session_id
            "#,
        )
        .bind(token_hash)
        .fetch_optional(pool)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };
        let user_id: i64 = row.try_get("user_id")?;
        let session_id: String = row.try_get("session_id")?;
        Self::invalidate_session_cache_for_session(pool, &session_id).await;
        if let Ok(sid) = uuid::Uuid::parse_str(&session_id) {
            sqlx::query("DELETE FROM guest_portal_sessions WHERE refresh_session_id = $1")
                .bind(sid)
                .execute(pool)
                .await?;
        }
        Self::revoke_guest_portal_sessions_if_no_active_sessions(pool, user_id).await?;
        Ok(Some((user_id, session_id)))
    }

    /// Revokes a refresh token. Returns `(user_id, session_id)` when this call
    /// ended a live session, `None` when the token was unknown or already
    /// revoked — an already-revoked row keeps its original `revoked_at`, so a
    /// replayed sign-out cannot restart its retention clock.
    pub async fn revoke_refresh_token(
        pool: &DbPool,
        token: &str,
    ) -> Result<Option<(i64, String)>, sqlx::Error> {
        let token_hash = Self::hash_refresh_token(token);

        let row = sqlx::query(
            r#"
            UPDATE refresh_tokens
            SET is_revoked = true, revoked_at = CURRENT_TIMESTAMP
            WHERE token_hash = $1 AND revoked_at IS NULL AND is_revoked = false
            RETURNING user_id, id::text AS session_id
            "#,
        )
        .bind(token_hash)
        .fetch_optional(pool)
        .await?;

        let revoked = row.map(|row| {
            (
                sqlx::Row::try_get::<i64, _>(&row, "user_id").unwrap_or_default(),
                sqlx::Row::try_get::<String, _>(&row, "session_id").unwrap_or_default(),
            )
        });
        if let Some((_, ref session_id)) = revoked
            && !session_id.is_empty()
        {
            Self::invalidate_session_cache_for_session(pool, session_id).await;
            if let Ok(sid) = uuid::Uuid::parse_str(session_id) {
                sqlx::query("DELETE FROM guest_portal_sessions WHERE refresh_session_id = $1")
                    .bind(sid)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(revoked)
    }

    /// Deletes a guest's portal sessions when no active refresh session remains.
    pub async fn revoke_guest_portal_sessions_if_no_active_sessions(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM guest_portal_sessions
            WHERE guest_id = (SELECT guest_id FROM users WHERE id = $1 AND guest_id IS NOT NULL)
              AND NOT EXISTS (
                  SELECT 1
                  FROM refresh_tokens rt
                  WHERE rt.user_id = $1
                    AND rt.revoked_at IS NULL
                    AND rt.is_revoked = false
                    AND rt.expires_at > CURRENT_TIMESTAMP
              )
            "#,
        )
        .bind(user_id)
        .execute(pool)
        .await?;
        Ok(())
    }

    /// Revokes all refresh tokens and pending auth challenges for a user.
    pub async fn revoke_all_user_tokens(pool: &DbPool, user_id: i64) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            UPDATE refresh_tokens
            SET is_revoked = true, revoked_at = CURRENT_TIMESTAMP
            WHERE user_id = $1 AND revoked_at IS NULL
            "#,
        )
        .bind(user_id)
        .execute(pool)
        .await?;

        Self::invalidate_session_cache_for_user(pool, user_id).await;

        sqlx::query(
            r#"
            DELETE FROM guest_portal_sessions
            WHERE guest_id = (SELECT guest_id FROM users WHERE id = $1)
            "#,
        )
        .bind(user_id)
        .execute(pool)
        .await?;

        sqlx::query("DELETE FROM two_factor_challenges WHERE user_id = $1")
            .bind(user_id)
            .execute(pool)
            .await?;

        sqlx::query("DELETE FROM passkey_challenges WHERE user_id = $1")
            .bind(user_id)
            .execute(pool)
            .await?;

        Ok(())
    }

    /// Revokes all active refresh tokens for a user except the caller's current
    /// refresh session (`current_session_id`), preserving the session currently
    /// changing sensitive account settings (e.g. email update). Falls back to
    /// revoking all sessions when `current_session_id` is absent or invalid.
    pub async fn revoke_other_user_tokens(
        pool: &DbPool,
        user_id: i64,
        current_session_id: Option<&str>,
    ) -> Result<(), sqlx::Error> {
        let Some(current_uuid) = current_session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
        else {
            return Self::revoke_all_user_tokens(pool, user_id).await;
        };

        sqlx::query(
            r#"
            UPDATE refresh_tokens
            SET is_revoked = true, revoked_at = CURRENT_TIMESTAMP
            WHERE user_id = $1
              AND revoked_at IS NULL
              AND id <> $2
            "#,
        )
        .bind(user_id)
        .bind(current_uuid)
        .execute(pool)
        .await?;

        Self::invalidate_session_cache_for_user(pool, user_id).await;

        sqlx::query(
            r#"
            DELETE FROM guest_portal_sessions
            WHERE guest_id = (SELECT guest_id FROM users WHERE id = $1)
            "#,
        )
        .bind(user_id)
        .execute(pool)
        .await?;

        sqlx::query("DELETE FROM two_factor_challenges WHERE user_id = $1")
            .bind(user_id)
            .execute(pool)
            .await?;

        sqlx::query("DELETE FROM passkey_challenges WHERE user_id = $1")
            .bind(user_id)
            .execute(pool)
            .await?;

        Ok(())
    }

    pub async fn list_active_sessions(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<Vec<ActiveSessionRecord>, sqlx::Error> {
        let query = r#"
                SELECT id::text AS id, user_agent, host(ip_address) AS ip_address,
                       created_at, last_used_at, expires_at, client_timezone
                FROM refresh_tokens
                WHERE user_id = $1 AND expires_at > CURRENT_TIMESTAMP
                  AND revoked_at IS NULL AND is_revoked = false
                ORDER BY last_used_at DESC NULLS LAST, created_at DESC
            "#;
        sqlx::query_as(query).bind(user_id).fetch_all(pool).await
    }

    pub async fn revoke_user_session(
        pool: &DbPool,
        user_id: i64,
        session_id: &str,
    ) -> Result<bool, sqlx::Error> {
        let query = r#"
                UPDATE refresh_tokens
                SET is_revoked = true, revoked_at = CURRENT_TIMESTAMP, revoked_by = $1
                WHERE id = $2::uuid AND user_id = $1 AND revoked_at IS NULL AND is_revoked = false
            "#;
        let revoked = sqlx::query(query)
            .bind(user_id)
            .bind(session_id)
            .execute(pool)
            .await?
            .rows_affected()
            == 1;
        if revoked {
            Self::invalidate_session_cache_for_session(pool, session_id).await;
            if let Ok(sid) = uuid::Uuid::parse_str(session_id) {
                sqlx::query("DELETE FROM guest_portal_sessions WHERE refresh_session_id = $1")
                    .bind(sid)
                    .execute(pool)
                    .await?;
            }
            Self::revoke_guest_portal_sessions_if_no_active_sessions(pool, user_id).await?;
        }
        Ok(revoked)
    }

    pub fn clear_session_cache() {
        let mut cache = ACTIVE_SESSION_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        SESSION_CACHE_EPOCH.fetch_add(1, Ordering::AcqRel);
        cache.clear();
    }

    pub fn clear_session_cache_for_user(user_id: i64) {
        let mut cache = ACTIVE_SESSION_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        SESSION_CACHE_EPOCH.fetch_add(1, Ordering::AcqRel);
        cache.retain(|(uid, _), _| *uid != user_id);
    }

    pub fn clear_session_cache_for_session(session_id: &str) {
        let mut cache = ACTIVE_SESSION_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        SESSION_CACHE_EPOCH.fetch_add(1, Ordering::AcqRel);
        cache.retain(|(_, sid), _| sid != session_id);
    }

    fn insert_session_cache_if_fresh(
        user_id: i64,
        session_id: String,
        valid_until: Instant,
        epoch_before: u64,
    ) -> bool {
        let mut cache = ACTIVE_SESSION_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if SESSION_CACHE_EPOCH.load(Ordering::Acquire) != epoch_before {
            return false;
        }
        if cache.len() >= SESSION_CACHE_MAX_ENTRIES {
            let now = Instant::now();
            cache.retain(|_, until| now < *until);
            if cache.len() >= SESSION_CACHE_MAX_ENTRIES {
                cache.clear();
            }
        }
        cache.insert((user_id, session_id), valid_until);
        true
    }

    pub async fn invalidate_all_session_caches(pool: &DbPool) {
        Self::clear_session_cache();
        crate::core::cache_bus::publish(pool, "sessions:*").await;
    }

    pub async fn invalidate_session_cache_for_user(pool: &DbPool, user_id: i64) {
        Self::clear_session_cache_for_user(user_id);
        crate::core::cache_bus::publish(pool, &format!("sessions:u:{user_id}")).await;
    }

    pub async fn invalidate_session_cache_for_session(pool: &DbPool, session_id: &str) {
        Self::clear_session_cache_for_session(session_id);
        crate::core::cache_bus::publish(pool, &format!("sessions:s:{session_id}")).await;
    }

    pub async fn is_session_active(
        pool: &DbPool,
        user_id: i64,
        session_id: &str,
    ) -> Result<bool, sqlx::Error> {
        let Ok(session_uuid) = uuid::Uuid::parse_str(session_id.trim()) else {
            return Ok(false);
        };
        let session_id = session_uuid.to_string();
        let ttl = *SESSION_CACHE_TTL;
        if !ttl.is_zero() {
            let now = Instant::now();
            let cache = ACTIVE_SESSION_CACHE
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(&valid_until) = cache.get(&(user_id, session_id.clone()))
                && now < valid_until
            {
                return Ok(true);
            }
        }
        let epoch_before = SESSION_CACHE_EPOCH.load(Ordering::Acquire);

        let query = r#"
                SELECT session.expires_at
                FROM refresh_tokens AS session
                INNER JOIN users AS account ON account.id = session.user_id
                WHERE session.id = $1::uuid AND session.user_id = $2
                  AND session.expires_at > CURRENT_TIMESTAMP
                  AND session.revoked_at IS NULL AND session.is_revoked = false
                  AND account.is_active = true
                  AND account.is_locked = false
                  AND (account.locked_until IS NULL OR account.locked_until <= CURRENT_TIMESTAMP)
                  AND account.deleted_at IS NULL
                LIMIT 1
            "#;
        let expires_at: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(query)
            .bind(&session_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await?;

        let Some(expires_at) = expires_at else {
            return Ok(false);
        };

        if !ttl.is_zero() {
            let remaining = (expires_at - Utc::now())
                .to_std()
                .unwrap_or(std::time::Duration::ZERO);
            let effective_ttl = ttl.min(remaining);
            if !effective_ttl.is_zero() {
                let valid_until = Instant::now() + effective_ttl;
                Self::insert_session_cache_if_fresh(user_id, session_id, valid_until, epoch_before);
            }
        }
        Ok(true)
    }

    pub async fn get_user_permissions(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<Vec<String>, sqlx::Error> {
        // Same definition of "effective" as the RBAC cache — (direct roles
        // UNION team-conferred roles UNION user_permissions allow) EXCEPT
        // user_permissions deny, all filtered on expiry. Sharing the constants
        // keeps the two from drifting apart, which would show up as a
        // permission check that answers differently depending on which resolver
        // ran.
        let permissions = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
            "{}{}",
            crate::core::rbac_cache::EFFECTIVE_ROLES_CTE,
            crate::core::rbac_cache::EFFECTIVE_PERMISSIONS_SQL
        )))
        .bind(user_id)
        .fetch_all(pool)
        .await?;

        Ok(permissions)
    }

    pub async fn get_user_roles<'e, E>(
        executor: E,
        user_id: i64,
    ) -> Result<Vec<String>, sqlx::Error>
    where
        E: sqlx::PgExecutor<'e>,
    {
        let roles = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
            "{}{}",
            crate::core::rbac_cache::EFFECTIVE_ROLES_CTE,
            crate::core::rbac_cache::EFFECTIVE_ROLE_NAMES_SQL
        )))
        .bind(user_id)
        .fetch_all(executor)
        .await?;

        Ok(roles)
    }

    /// Check whether a user holds a permission (or the implied
    /// `<resource>:manage`). Backed by [`crate::core::rbac_cache`] so the common
    /// case answers from an in-process cache instead of a per-request join.
    pub async fn check_permission(
        pool: &DbPool,
        user_id: i64,
        permission: &str,
    ) -> Result<bool, sqlx::Error> {
        super::rbac_cache::has_permission(pool, user_id, permission).await
    }

    /// Check whether a user holds a role. Backed by the same RBAC cache.
    pub async fn check_role(
        pool: &DbPool,
        user_id: i64,
        role_name: &str,
    ) -> Result<bool, sqlx::Error> {
        super::rbac_cache::has_role(pool, user_id, role_name).await
    }

    /// Generate a secure email verification token
    pub fn generate_email_verification_token() -> String {
        let mut rng = rand::rng();
        let token_bytes: [u8; 32] = rng.random();
        hex::encode(token_bytes)
    }

    /// Update user with email verification token
    ///
    /// Only the SHA-256 digest is stored, matching refresh tokens, 2FA
    /// challenges and recovery codes. The plaintext token exists solely in
    /// the verification link.
    pub async fn create_email_verification_token(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<String, sqlx::Error> {
        let token = Self::generate_email_verification_token();
        let expires_at = Utc::now() + Duration::hours(24); // 24 hour expiry

        sqlx::query(
            r#"
            UPDATE users
            SET email_verification_token = $1,
                email_token_expires_at = $2,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $3
            "#,
        )
        .bind(Self::hash_email_verification_token(&token))
        .bind(expires_at)
        .bind(user_id)
        .execute(pool)
        .await?;

        Ok(token)
    }

    /// Mint and store a new verification token only if any previous unexpired
    /// token is at least `cooldown_secs` old (24h lifetime minus cooldown).
    pub async fn create_email_verification_token_if_cooldown_elapsed(
        pool: &DbPool,
        user_id: i64,
        cooldown_secs: i64,
    ) -> Result<Option<String>, sqlx::Error> {
        let token = Self::generate_email_verification_token();
        let expires_at = Utc::now() + Duration::hours(24);
        let max_remaining_secs = (24 * 3600 - cooldown_secs).max(0) as f64;

        let updated = sqlx::query_scalar::<_, i64>(
            r#"
            UPDATE users
            SET email_verification_token = $1,
                email_token_expires_at = $2,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $3
              AND (
                  email_token_expires_at IS NULL
                  OR email_token_expires_at <= CURRENT_TIMESTAMP + make_interval(secs => $4)
              )
            RETURNING id
            "#,
        )
        .bind(Self::hash_email_verification_token(&token))
        .bind(expires_at)
        .bind(user_id)
        .bind(max_remaining_secs)
        .fetch_optional(pool)
        .await?;

        Ok(updated.map(|_| token))
    }

    pub(crate) fn hash_email_verification_token(token: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(token.as_bytes());
        hex::encode(hasher.finalize())
    }

    /// Verify email token and mark guest user as verified
    pub async fn verify_email_token(
        pool: &DbPool,
        token: &str,
    ) -> Result<Option<i64>, sqlx::Error> {
        let result = sqlx::query_scalar::<_, i64>(
            r#"
            UPDATE users
            SET is_verified = true,
                email_verification_token = NULL,
                email_token_expires_at = NULL,
                updated_at = CURRENT_TIMESTAMP
            WHERE email_verification_token = $1
              AND email_token_expires_at > CURRENT_TIMESTAMP
              AND is_verified = false
              AND user_type = 'guest'
              AND is_active = true
              AND deleted_at IS NULL
            RETURNING id
            "#,
        )
        .bind(Self::hash_email_verification_token(token))
        .fetch_optional(pool)
        .await?;

        Ok(result)
    }

    // ============================================================================
    // TWO-FACTOR AUTHENTICATION METHODS
    // ============================================================================

    /// Generate a new TOTP secret and QR code URL for Google Authenticator setup
    pub fn generate_totp_secret(
        username: &str,
        issuer_name: &str,
    ) -> Result<(String, String), Box<dyn std::error::Error>> {
        // Generate random secret bytes (20 bytes = 160 bits for SHA1)
        let mut rng = rand::rng();
        let secret_bytes: Vec<u8> = (0..20).map(|_| rng.random::<u8>()).collect();

        let secret = Secret::new(secret_bytes.into_boxed_slice());
        let secret_base32 = secret.to_base32();

        let totp = TotpBuilder::new()
            .with_algorithm(Algorithm::SHA1)
            .with_digits(6)
            .with_skew(1)
            .with_step_duration(30)
            .with_secret(secret)
            .with_issuer(Some(issuer_name.to_string()))
            .with_account_name(username.to_string())
            .build()?;

        let qr_code_url = totp.to_url()?;

        Ok((secret_base32, qr_code_url))
    }

    /// Generate backup recovery codes (10 codes, each 10 random bytes)
    pub fn generate_backup_codes() -> Vec<String> {
        let mut codes = Vec::new();
        let mut rng = rand::rng();

        for _ in 0..10 {
            let code_bytes: [u8; 10] = rng.random();
            let code = hex::encode(code_bytes).to_uppercase();
            let formatted = code
                .as_bytes()
                .chunks(5)
                .map(|chunk| std::str::from_utf8(chunk).expect("hex code must be valid UTF-8"))
                .collect::<Vec<_>>()
                .join("-");
            codes.push(formatted);
        }

        codes
    }

    pub fn hash_recovery_code(code: &str) -> String {
        Self::hash_refresh_token(&code.trim().to_uppercase())
    }

    #[cfg(test)]
    fn hash_recovery_codes(codes: &[String]) -> Vec<String> {
        codes
            .iter()
            .map(|code| Self::hash_recovery_code(code))
            .collect()
    }

    fn is_recovery_code_hash(code: &str) -> bool {
        code.len() == 64 && code.chars().all(|c| c.is_ascii_hexdigit())
    }

    fn recovery_codes_for_storage(codes: &[String]) -> Vec<String> {
        codes
            .iter()
            .map(|code| {
                let trimmed = code.trim();
                if Self::is_recovery_code_hash(trimmed) {
                    trimmed.to_ascii_lowercase()
                } else {
                    Self::hash_recovery_code(trimmed)
                }
            })
            .collect()
    }

    /// Verify a TOTP code against the secret and return the matched time step.
    pub fn verify_totp_step(secret: &str, code: &str) -> Result<Option<u64>, String> {
        let secret = Secret::try_from_base32(secret).map_err(|error| error.to_string())?;
        let totp = TotpBuilder::new()
            .with_algorithm(Algorithm::SHA1)
            .with_digits(6)
            .with_skew(1)
            .with_step_duration(30)
            .with_secret(secret)
            .build()
            .map_err(|error| error.to_string())?;

        // `with_skew(1)` already checks the previous, current, and next
        // 30-second windows (3 windows total = 90s tolerance).
        Ok(totp.check_current(code))
    }

    /// Consume a matched TOTP step in `rate_limit_buckets` so the same 6-digit
    /// code cannot be replayed across its 90-second skew window or concurrent
    /// requests. Returns `true` when this call claimed the step.
    pub async fn consume_totp_step(
        pool: &DbPool,
        user_id: i64,
        step: u64,
    ) -> Result<bool, sqlx::Error> {
        let step_secs = if step < 1_000_000_000 {
            step.saturating_mul(30)
        } else {
            step
        };
        let window_start =
            chrono::DateTime::from_timestamp(step_secs.min(i64::MAX as u64) as i64, 0)
                .unwrap_or_else(Utc::now);
        let bucket = format!("totp_used:{user_id}:{step}");

        let inserted: Option<i32> = sqlx::query_scalar(
            r#"
            INSERT INTO rate_limit_buckets (bucket, window_start, count)
            VALUES ($1, $2, 1)
            ON CONFLICT (bucket, window_start) DO NOTHING
            RETURNING count
            "#,
        )
        .bind(&bucket)
        .bind(window_start)
        .fetch_optional(pool)
        .await?;

        Ok(inserted.is_some())
    }

    /// Verify a TOTP code and atomically consume the matched step for `user_id`
    /// so codes remain strictly single-use across login and step-up flows.
    pub async fn verify_and_consume_totp_code(
        pool: &DbPool,
        user_id: i64,
        secret: &str,
        code: &str,
    ) -> Result<bool, String> {
        let Some(step) = Self::verify_totp_step(secret, code)? else {
            return Ok(false);
        };
        Self::consume_totp_step(pool, user_id, step)
            .await
            .map_err(|error| format!("Failed to record TOTP usage: {error}"))
    }

    /// Verify a TOTP code against the secret (stateless check).
    pub fn verify_totp_code(secret: &str, code: &str) -> Result<bool, Box<dyn std::error::Error>> {
        let secret = Secret::try_from_base32(secret)?;
        let totp = TotpBuilder::new()
            .with_algorithm(Algorithm::SHA1)
            .with_digits(6)
            .with_skew(1)
            .with_step_duration(30)
            .with_secret(secret)
            .build()?;

        // `with_skew(1)` already checks the previous, current, and next
        // 30-second windows (3 windows total = 90s tolerance).
        Ok(totp.check_current(code).is_some())
    }

    /// Check if a recovery code matches any of the user's backup codes
    pub fn check_recovery_code(provided_code: &str, stored_codes: &[String]) -> Option<usize> {
        let provided_hash = Self::hash_recovery_code(provided_code);
        let provided_normalized = provided_code.trim().to_uppercase();
        for (index, stored_code) in stored_codes.iter().enumerate() {
            let stored_trimmed = stored_code.trim();
            let matches = if Self::is_recovery_code_hash(stored_trimmed) {
                constant_time_eq::constant_time_eq(
                    provided_hash.as_bytes(),
                    stored_trimmed.to_ascii_lowercase().as_bytes(),
                )
            } else {
                constant_time_eq::constant_time_eq(
                    provided_normalized.as_bytes(),
                    stored_trimmed.to_uppercase().as_bytes(),
                )
            };

            if matches {
                return Some(index);
            }
        }
        None
    }

    /// Create a temporary 2FA challenge for user operations.
    /// The plaintext code is returned to the caller (and ultimately the client);
    /// only its SHA-256 hash is stored, like refresh tokens.
    pub async fn create_2fa_challenge(
        pool: &DbPool,
        user_id: i64,
        purpose: &str,
    ) -> Result<String, sqlx::Error> {
        let challenge_code = Self::generate_refresh_token(); // Reuse for 2FA challenge
        let challenge_hash = Self::hash_refresh_token(&challenge_code);
        let expires_at = Utc::now() + Duration::minutes(10);

        sqlx::query(
            r#"
            INSERT INTO two_factor_challenges (user_id, challenge_code, purpose, expires_at)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (user_id, purpose) DO UPDATE SET
                challenge_code = EXCLUDED.challenge_code,
                expires_at = EXCLUDED.expires_at,
                created_at = CURRENT_TIMESTAMP
            "#,
        )
        .bind(user_id)
        .bind(&challenge_hash)
        .bind(purpose)
        .bind(expires_at)
        .execute(pool)
        .await?;

        Ok(challenge_code)
    }

    /// Atomically consume a pending 2FA challenge: the row is deleted only when
    /// the hashed code matches and it has not expired, so a successful challenge
    /// is single-use. Returns whether a matching, unexpired challenge existed.
    /// A mismatch or an expired row leaves the table untouched — a typo must not
    /// burn the challenge, and callers treat `false` as "restart setup".
    pub async fn consume_2fa_challenge(
        pool: &DbPool,
        user_id: i64,
        purpose: &str,
        challenge_code: &str,
    ) -> Result<bool, sqlx::Error> {
        let challenge_hash = Self::hash_refresh_token(challenge_code);

        let result = sqlx::query(
            r#"
            DELETE FROM two_factor_challenges
            WHERE user_id = $1
              AND purpose = $2
              AND challenge_code = $3
              AND expires_at > CURRENT_TIMESTAMP
            "#,
        )
        .bind(user_id)
        .bind(purpose)
        .bind(&challenge_hash)
        .execute(pool)
        .await?;

        Ok(result.rows_affected() == 1)
    }

    /// Enable 2FA for a user
    pub async fn enable_2fa(
        pool: &DbPool,
        user_id: i64,
        secret: &str,
        recovery_codes: &[String],
    ) -> Result<(), sqlx::Error> {
        let encrypted_secret = Self::encrypt_stored_totp_secret(secret);
        let recovery_code_hashes = Self::recovery_codes_for_storage(recovery_codes);

        sqlx::query(
            r#"
            UPDATE users
            SET two_factor_enabled = true,
                two_factor_secret = $2,
                two_factor_recovery_codes = $3,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1
            "#,
        )
        .bind(user_id)
        .bind(&encrypted_secret)
        .bind(&recovery_code_hashes)
        .execute(pool)
        .await?;

        Ok(())
    }

    /// Disable 2FA for a user
    pub async fn disable_2fa(pool: &DbPool, user_id: i64) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            UPDATE users
            SET two_factor_enabled = false,
                two_factor_secret = NULL,
                two_factor_recovery_codes = NULL,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1
            "#,
        )
        .bind(user_id)
        .execute(pool)
        .await?;

        Ok(())
    }

    /// Update recovery codes for a user (e.g., after using one)
    pub async fn update_recovery_codes(
        pool: &DbPool,
        user_id: i64,
        recovery_codes: &[String],
    ) -> Result<(), sqlx::Error> {
        let recovery_code_hashes = Self::recovery_codes_for_storage(recovery_codes);

        sqlx::query(
            r#"
            UPDATE users
            SET two_factor_recovery_codes = $2,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1
            "#,
        )
        .bind(user_id)
        .bind(&recovery_code_hashes)
        .execute(pool)
        .await?;

        Ok(())
    }

    /// Atomically consume one stored recovery-code entry (pass the entry
    /// exactly as stored -- hash or legacy plaintext). The guarded
    /// `array_remove` spends the code only if it is still present, so two
    /// concurrent logins can never both accept the same code, and a
    /// concurrent regeneration (full-array rewrite) is never clobbered.
    /// Returns the remaining count, or `None` if the entry was already gone.
    pub async fn consume_recovery_code(
        pool: &DbPool,
        user_id: i64,
        stored_entry: &str,
    ) -> Result<Option<usize>, sqlx::Error> {
        let row: Option<(Option<i32>,)> = sqlx::query_as(
            r#"
            UPDATE users
            SET two_factor_recovery_codes = array_remove(two_factor_recovery_codes, $2),
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1 AND $2 = ANY(two_factor_recovery_codes)
            RETURNING array_length(two_factor_recovery_codes, 1)
            "#,
        )
        .bind(user_id)
        .bind(stored_entry)
        .fetch_optional(pool)
        .await?;

        Ok(row.map(|(remaining,)| remaining.unwrap_or(0).max(0) as usize))
    }

    /// Get user 2FA status
    pub async fn get_user_2fa_status(
        pool: &DbPool,
        user_id: i64,
    ) -> Result<(bool, i32), sqlx::Error> {
        let result = sqlx::query(
            r#"
            SELECT two_factor_enabled, array_length(two_factor_recovery_codes, 1) as recovery_count
            FROM users
            WHERE id = $1
            "#,
        )
        .bind(user_id)
        .fetch_optional(pool)
        .await?;

        match result {
            Some(row) => {
                let enabled: bool = row.try_get("two_factor_enabled")?;
                let count: Option<i32> = row.try_get("recovery_count").unwrap_or(None);
                Ok((enabled, count.unwrap_or(0)))
            }
            None => Ok((false, 0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCESS_TOKEN_TTL_MINUTES, AuthService, access_token_expiration, jwt_validation};
    use crate::core::config::validate_jwt_secret;

    #[test]
    fn validate_password_accepts_strong_password() {
        assert!(AuthService::validate_password("S3cure_Rooms!").is_ok());
    }

    #[tokio::test]
    async fn password_hashing_uses_argon2id_and_verifies_legacy_bcrypt() {
        let hashed = AuthService::hash_password("S3cure_Rooms!")
            .await
            .expect("argon2id hash succeeds");
        assert!(hashed.starts_with("$argon2id$"), "got {hashed}");
        assert!(!AuthService::needs_password_rehash(&hashed));
        assert!(
            AuthService::verify_password("S3cure_Rooms!", &hashed)
                .await
                .expect("verify succeeds")
        );
        assert!(
            !AuthService::verify_password("Wrong_Pass!", &hashed)
                .await
                .expect("verify mismatch")
        );

        let legacy = bcrypt::hash("LegacyPass1!", 4).expect("bcrypt hash");
        assert!(AuthService::needs_password_rehash(&legacy));
        assert!(
            AuthService::verify_password("LegacyPass1!", &legacy)
                .await
                .expect("legacy verify succeeds")
        );
    }

    #[test]
    fn validate_password_rejects_each_complexity_gap() {
        let cases = [
            ("Short1!", "at least 8 characters"),
            ("lowercase1!", "uppercase"),
            ("UPPERCASE1!", "lowercase"),
            ("NoDigits!", "number"),
            ("NoSpecial1", "special character"),
            ("Password123!", "too common"),
        ];

        for (password, expected_message) in cases {
            let error = AuthService::validate_password(password)
                .expect_err("weak password should be rejected");

            assert!(
                error.contains(expected_message),
                "expected '{error}' to contain '{expected_message}'"
            );
        }
    }

    #[test]
    fn validate_password_rejects_excessively_long_passwords() {
        let password = format!("A1!{}", "a".repeat(70));
        let error = AuthService::validate_password(&password)
            .expect_err("password longer than 72 bytes should be rejected");

        assert!(error.contains("must not exceed 72 bytes"));
    }

    #[test]
    fn jwt_secret_validation_enforces_minimum_length() {
        let short_secret = "too-short";
        let valid_secret = "x".repeat(32);

        assert!(validate_jwt_secret(short_secret).is_err());
        assert!(validate_jwt_secret(&valid_secret).is_ok());
    }

    #[test]
    fn access_tokens_expire_even_in_desktop_mode() {
        let now = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let expected =
            Some((now + chrono::Duration::minutes(ACCESS_TOKEN_TTL_MINUTES)).timestamp() as usize);

        assert_eq!(access_token_expiration(now, true), expected);
        assert_eq!(access_token_expiration(now, false), expected);
    }

    #[test]
    fn jwt_validation_requires_exp_even_in_desktop_mode() {
        let desktop_validation = jwt_validation(true);
        assert!(desktop_validation.validate_exp);
        assert!(desktop_validation.required_spec_claims.contains("exp"));

        let server_validation = jwt_validation(false);
        assert!(server_validation.validate_exp);
        assert!(server_validation.required_spec_claims.contains("exp"));
    }

    #[test]
    fn refresh_tokens_are_hex_encoded_and_hashed_deterministically() {
        let token = AuthService::generate_refresh_token();

        assert_eq!(token.len(), 64);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(
            AuthService::hash_refresh_token(&token),
            AuthService::hash_refresh_token(&token)
        );
        assert_ne!(AuthService::hash_refresh_token(&token), token);
    }

    #[test]
    fn email_verification_tokens_are_hex_encoded() {
        let token = AuthService::generate_email_verification_token();

        assert_eq!(token.len(), 64);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn backup_codes_have_expected_count_format_and_uniqueness() {
        let codes = AuthService::generate_backup_codes();
        let unique: std::collections::HashSet<_> = codes.iter().collect();

        assert_eq!(codes.len(), 10);
        assert_eq!(unique.len(), codes.len());
        assert!(codes.iter().all(|code| {
            code.len() == 23
                && code.as_bytes()[5] == b'-'
                && code.as_bytes()[11] == b'-'
                && code.as_bytes()[17] == b'-'
                && code
                    .chars()
                    .filter(|c| *c != '-')
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
        }));
    }

    #[test]
    fn recovery_code_lookup_returns_matching_index_only() {
        let codes = vec![
            "AAAAA-11111-BBBBB-22222".to_string(),
            "CCCCC-33333-DDDDD-44444".to_string(),
            "EEEEE-55555-FFFFF-66666".to_string(),
        ];
        let stored_codes = AuthService::hash_recovery_codes(&codes);

        assert!(
            stored_codes.iter().all(|stored| {
                stored.len() == 64 && stored.chars().all(|c| c.is_ascii_hexdigit())
            })
        );
        assert_ne!(stored_codes[1], codes[1]);

        assert_eq!(
            AuthService::check_recovery_code("CCCCC-33333-DDDDD-44444", &stored_codes),
            Some(1)
        );
        assert_eq!(
            AuthService::check_recovery_code("ccccc-33333-ddddd-44444", &stored_codes),
            Some(1)
        );
        assert_eq!(
            AuthService::check_recovery_code("GGGGG-77777-HHHHH-88888", &stored_codes),
            None
        );
        assert_eq!(
            AuthService::check_recovery_code("aaaaa-11111-bbbbb-22222", &codes),
            Some(0)
        );
    }
    #[cfg(test)]
    mod totp_encryption_tests {
        use super::*;

        const KEY: [u8; 32] = [7u8; 32];
        const OTHER_KEY: [u8; 32] = [9u8; 32];

        #[test]
        fn seal_then_open_roundtrips() {
            let sealed = AuthService::seal_with(&KEY, "JBSWY3DPEHPK3PXP");
            assert!(sealed.starts_with("enc1:"));
            assert_ne!(sealed, "JBSWY3DPEHPK3PXP");
            assert_eq!(
                AuthService::open_with(&KEY, &sealed).unwrap(),
                "JBSWY3DPEHPK3PXP"
            );
        }

        #[test]
        fn same_plaintext_seals_to_different_ciphertexts() {
            let a = AuthService::seal_with(&KEY, "secret");
            let b = AuthService::seal_with(&KEY, "secret");
            assert_ne!(a, b, "random nonce required");
        }

        #[test]
        fn tampered_ciphertext_fails_authentication() {
            let mut sealed = AuthService::seal_with(&KEY, "JBSWY3DPEHPK3PXP");
            // Flip the last payload character (inside the tag region).
            let last = sealed.pop().unwrap();
            sealed.push(if last == 'A' { 'B' } else { 'A' });
            assert!(AuthService::open_with(&KEY, &sealed).is_err());
        }

        #[test]
        fn wrong_key_fails_authentication() {
            let sealed = AuthService::seal_with(&KEY, "JBSWY3DPEHPK3PXP");
            assert!(AuthService::open_with(&OTHER_KEY, &sealed).is_err());
        }

        #[test]
        fn legacy_plaintext_rows_pass_through_decryption() {
            // No key configured path: decrypt of a non-enc1 value is identity.
            assert_eq!(
                AuthService::decrypt_stored_totp_secret("JBSWY3DPEHPK3PXP").unwrap(),
                "JBSWY3DPEHPK3PXP"
            );
            // Encrypted row without any key configured is a hard error, never
            // silently treated as an invalid code.
            let sealed = AuthService::seal_with(&KEY, "JBSWY3DPEHPK3PXP");
            assert!(
                AuthService::decrypt_stored_totp_secret(&sealed)
                    .unwrap_err()
                    .contains("TOTP_ENCRYPTION_KEY")
            );
        }
    }

    #[test]
    fn session_cache_rejects_stale_insert_after_epoch_bump() {
        use std::sync::atomic::Ordering;
        use std::time::Instant;

        let epoch_before = super::SESSION_CACHE_EPOCH.load(Ordering::Acquire);
        AuthService::clear_session_cache_for_user(999_001);
        let inserted = AuthService::insert_session_cache_if_fresh(
            999_001,
            "00000000-0000-0000-0000-000000000001".to_string(),
            Instant::now() + std::time::Duration::from_secs(30),
            epoch_before,
        );
        assert!(!inserted);

        let fresh_epoch = super::SESSION_CACHE_EPOCH.load(Ordering::Acquire);
        assert!(AuthService::insert_session_cache_if_fresh(
            999_001,
            "00000000-0000-0000-0000-000000000001".to_string(),
            Instant::now() + std::time::Duration::from_secs(30),
            fresh_epoch,
        ));
        AuthService::clear_session_cache_for_user(999_001);
    }

    mod property_tests {
        use super::AuthService;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]

            #[test]
            fn prop_validate_password_enforces_char_min_and_byte_max(
                password in "[A-Za-z0-9!@#\\u{4e00}-\\u{4e10}\\u{1f600}-\\u{1f605}]{0,90}"
            ) {
                if AuthService::validate_password(&password).is_ok() {
                    prop_assert!(password.chars().count() >= 8);
                    prop_assert!(password.len() <= 72);
                }
            }
        }

        #[test]
        fn validate_password_rejects_short_multibyte_utf8_password() {
            // 5 chars ("A1!😀😀") is 11 UTF-8 bytes (> 8 bytes) but < 8 characters.
            let err = AuthService::validate_password("A1!😀😀")
                .expect_err("5-char multibyte password must be rejected");
            assert!(err.contains("at least 8 characters"), "{err}");
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(32))]

            #[test]
            fn prop_totp_seal_open_roundtrips_and_rejects_bit_flips(
                pt in "[A-Z2-7]{1,64}",
                key in prop::array::uniform32(any::<u8>()),
                flip_pos in any::<proptest::sample::Index>(),
                flip_bit in 0u8..8u8,
            ) {
                let sealed1 = AuthService::seal_with(&key, &pt);
                let sealed2 = AuthService::seal_with(&key, &pt);
                prop_assert!(sealed1.starts_with("enc1:"));
                prop_assert_ne!(&sealed1, &sealed2);
                prop_assert_eq!(AuthService::open_with(&key, &sealed1), Ok(pt.clone()));

                use base64::Engine as _;
                let mut raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
                    .decode(sealed1.trim_start_matches("enc1:"))
                    .expect("sealed base64");
                let idx = flip_pos.index(raw.len());
                raw[idx] ^= 1u8 << flip_bit;
                let tampered = format!(
                    "enc1:{}",
                    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&raw)
                );
                prop_assert!(AuthService::open_with(&key, &tampered).is_err());
            }
        }
    }
}
