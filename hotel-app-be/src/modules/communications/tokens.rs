//! Stateless HMAC-signed unsubscribe tokens.
//!
//! Current format (`v2`):
//! `v2.<base64url(guest_id)>.<hex(HMAC-SHA256(unsubscribe_key, guest_id))>`
//! where `unsubscribe_key` comes from `UNSUBSCRIBE_SECRET` (if configured and
//! non-empty) or a domain-separated SHA-256 digest of `JWT_SECRET`.
//!
//! Legacy (`v1`) format:
//! `base64url(guest_id) + "." + hex(HMAC-SHA256(JWT_SECRET, guest_id))`.
//! Legacy verification remains supported so already-delivered unsubscribe links
//! keep working.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

use crate::core::error::ApiError;

type HmacSha256 = Hmac<Sha256>;

fn v2_key_from_secret(unsubscribe_secret: Option<&str>, jwt_secret: &str) -> Vec<u8> {
    if let Some(secret) = unsubscribe_secret
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return secret.as_bytes().to_vec();
    }
    let mut hasher = Sha256::new();
    hasher.update(b"hotel-unsubscribe-v2:");
    hasher.update(jwt_secret.as_bytes());
    hasher.finalize().to_vec()
}

fn current_v2_key() -> Vec<u8> {
    let explicit = std::env::var("UNSUBSCRIBE_SECRET").ok();
    let jwt_secret = &crate::core::config::get().jwt_secret;
    v2_key_from_secret(explicit.as_deref(), jwt_secret)
}

fn mac_with_key(key: &[u8], payload: &[u8]) -> Result<HmacSha256, ApiError> {
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|_| ApiError::Internal("Unsubscribe token key failure".to_string()))?;
    mac.update(payload);
    Ok(mac)
}

pub fn sign_unsubscribe_token(guest_id: i64) -> Result<String, ApiError> {
    sign_unsubscribe_token_with_key(guest_id, &current_v2_key())
}

fn sign_unsubscribe_token_with_key(guest_id: i64, key: &[u8]) -> Result<String, ApiError> {
    let payload = guest_id.to_string();
    let mac = mac_with_key(key, payload.as_bytes())?;
    let signature = hex::encode(mac.finalize().into_bytes());
    Ok(format!(
        "v2.{}.{signature}",
        URL_SAFE_NO_PAD.encode(&payload)
    ))
}

pub fn verify_unsubscribe_token(token: &str) -> Option<i64> {
    let jwt_secret = &crate::core::config::get().jwt_secret;
    let explicit = std::env::var("UNSUBSCRIBE_SECRET").ok();
    let v2_key = v2_key_from_secret(explicit.as_deref(), jwt_secret);
    verify_unsubscribe_token_with_keys(token, &v2_key, jwt_secret.as_bytes())
}

fn verify_unsubscribe_token_with_keys(
    token: &str,
    v2_key: &[u8],
    legacy_v1_key: &[u8],
) -> Option<i64> {
    if let Some(rest) = token.strip_prefix("v2.") {
        let (payload_b64, signature_hex) = rest.split_once('.')?;
        let payload = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
        let signature = hex::decode(signature_hex).ok()?;
        let mac = mac_with_key(v2_key, &payload).ok()?;
        mac.verify_slice(&signature).ok()?;
        return String::from_utf8(payload).ok()?.parse().ok();
    }

    let (payload_b64, signature_hex) = token.split_once('.')?;
    let payload = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    let signature = hex::decode(signature_hex).ok()?;
    let mac = mac_with_key(legacy_v1_key, &payload).ok()?;
    mac.verify_slice(&signature).ok()?;
    String::from_utf8(payload).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_token_signs_and_verifies_without_matching_raw_jwt_secret() {
        let jwt = "jwt-secret-value-at-least-32-chars!";
        let v2_key = v2_key_from_secret(None, jwt);
        assert_ne!(v2_key.as_slice(), jwt.as_bytes());

        let token = sign_unsubscribe_token_with_key(42, &v2_key).unwrap();
        assert!(token.starts_with("v2."));
        assert_eq!(
            verify_unsubscribe_token_with_keys(&token, &v2_key, jwt.as_bytes()),
            Some(42)
        );
        // Raw JWT secret alone must NOT forge a v2 token.
        assert_eq!(
            verify_unsubscribe_token_with_keys(&token, jwt.as_bytes(), jwt.as_bytes()),
            None
        );
    }

    #[test]
    fn legacy_v1_token_remains_verifiable_and_rejects_tampering() {
        let jwt = "jwt-secret-value-at-least-32-chars!";
        let v2_key = v2_key_from_secret(Some("dedicated-unsubscribe-secret"), jwt);

        let payload = "77";
        let mac = mac_with_key(jwt.as_bytes(), payload.as_bytes()).unwrap();
        let v1_token = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(payload),
            hex::encode(mac.finalize().into_bytes())
        );

        assert_eq!(
            verify_unsubscribe_token_with_keys(&v1_token, &v2_key, jwt.as_bytes()),
            Some(77)
        );
        let tampered = format!("{v1_token}ff");
        assert_eq!(
            verify_unsubscribe_token_with_keys(&tampered, &v2_key, jwt.as_bytes()),
            None
        );
    }
}
