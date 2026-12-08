use super::auth::{AuthService, Claims};
use super::db::DbPool;
use super::error::ApiError;
use axum::http::header::HeaderMap;
use std::future::Future;

tokio::task_local! {
    static VERIFIED_TOKEN_CLAIMS: (String, Claims);
}

/// Bind pre-verified `(raw_bearer_token, claims)` across the downstream handler
/// future so `extract_claims` / `require_auth` / `require_permission_helper`
/// reuse the middleware's JWT verification without re-verifying the signature.
pub async fn scope_verified_claims<F, T>(token: String, claims: Claims, fut: F) -> T
where
    F: Future<Output = T>,
{
    VERIFIED_TOKEN_CLAIMS.scope((token, claims), fut).await
}

/// Extract raw bearer token from `Authorization` header.
pub fn extract_bearer_token(headers: &HeaderMap) -> Result<&str, ApiError> {
    let auth_header = headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .ok_or_else(|| ApiError::Unauthorized("Missing authorization header".to_string()))?;

    auth_header
        .strip_prefix("Bearer ")
        .ok_or_else(|| ApiError::Unauthorized("Invalid authorization header format".to_string()))
}

// Extract JWT token from Authorization header
pub async fn extract_claims(headers: &HeaderMap) -> Result<Claims, ApiError> {
    let token = extract_bearer_token(headers)?;
    if let Ok(Some(claims)) = VERIFIED_TOKEN_CLAIMS
        .try_with(|(cached_token, claims)| (cached_token == token).then(|| claims.clone()))
    {
        return Ok(claims);
    }
    AuthService::verify_jwt(token).map_err(|_| {
        // Counts tokens that were PRESENTED and failed verification (forged,
        // tampered, or expired). A missing header is deliberately not counted:
        // unauthenticated probes of public routes are routine noise, whereas a
        // bad token is a signal worth thresholding on.
        crate::core::metrics::incr(&crate::core::metrics::AUTH_DENIED);
        ApiError::Unauthorized("Invalid or expired token".to_string())
    })
}

// Extract user ID from claims
pub fn extract_user_id(claims: &Claims) -> Result<i64, ApiError> {
    claims
        .sub
        .parse::<i64>()
        .map_err(|_| ApiError::Unauthorized("Invalid user ID in token".to_string()))
}

/// Check if a user holds `permission`.
///
/// The `<resource>:manage` implication is resolved one layer down, inside
/// [`AuthService::check_permission`] (see `core::rbac_cache::has_permission`),
/// so this function must NOT re-derive it — doing so cost a second cache
/// lookup on every denial for no behavioural difference.
pub async fn check_permission(
    pool: &DbPool,
    user_id: i64,
    permission: &str,
) -> Result<(), ApiError> {
    let has_permission = AuthService::check_permission(pool, user_id, permission)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if has_permission {
        return Ok(());
    }

    // Authorization-boundary probing is otherwise invisible: a 403 writes no
    // audit row and, before this, no log line. WARN (not INFO) so it survives
    // the production RUST_LOG=warn setting.
    crate::core::metrics::incr(&crate::core::metrics::PERMISSION_DENIED);
    log::warn!("Permission denied: user {user_id} lacks '{permission}'");

    Err(ApiError::Forbidden(format!(
        "Missing permission: {}",
        permission
    )))
}

/// True when the user is flagged `users.is_super_admin`.
///
/// Super admins are the ceiling of the authorization hierarchy: they bypass
/// the role-priority and permission-superset guards in
/// [`crate::modules::rbac::service`], and they alone may mutate system roles and the
/// permission catalogue. Soft-deleted and deactivated accounts never qualify.
pub async fn is_super_admin(pool: &DbPool, user_id: i64) -> Result<bool, ApiError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT is_super_admin FROM users \
         WHERE id = $1 AND is_active = true AND deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map(|flag| flag.unwrap_or(false))
    .map_err(|e| ApiError::Database(e.to_string()))
}

/// True when the user account carries `users.is_super_admin` regardless of
/// whether the account is currently suspended (`is_active = false`). Used to
/// protect suspended super-admin accounts from mutation by non-super-admins.
pub async fn is_super_admin_account(pool: &DbPool, user_id: i64) -> Result<bool, ApiError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT is_super_admin FROM users \
         WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map(|flag| flag.unwrap_or(false))
    .map_err(|e| ApiError::Database(e.to_string()))
}

pub async fn check_any_permission(
    pool: &DbPool,
    user_id: i64,
    permissions: &[&str],
) -> Result<(), ApiError> {
    for permission in permissions {
        let has_permission = AuthService::check_permission(pool, user_id, permission)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;
        if has_permission {
            return Ok(());
        }
    }

    crate::core::metrics::incr(&crate::core::metrics::PERMISSION_DENIED);
    log::warn!(
        "Permission denied: user {user_id} lacks any of [{}]",
        permissions.join(", ")
    );

    Err(ApiError::Forbidden(format!(
        "Missing one of required permissions: {}",
        permissions.join(", ")
    )))
}

// Helper function to create authenticated user from request
pub async fn require_auth(headers: &HeaderMap) -> Result<i64, ApiError> {
    let claims = extract_claims(headers).await?;
    extract_user_id(&claims)
}

// Helper function to require permission
pub async fn require_permission_helper(
    pool: &DbPool,
    headers: &HeaderMap,
    permission: &str,
) -> Result<i64, ApiError> {
    let user_id = require_auth(headers).await?;
    check_permission(pool, user_id, permission).await?;
    Ok(user_id)
}

pub async fn require_any_permission_helper(
    pool: &DbPool,
    headers: &HeaderMap,
    permissions: &[&str],
) -> Result<i64, ApiError> {
    let user_id = require_auth(headers).await?;
    check_any_permission(pool, user_id, permissions).await?;
    Ok(user_id)
}

/// Reject a known user id that is not a super admin.
///
/// Callers already hold the actor id from `require_permission_helper`, so a
/// separate headers-taking wrapper would only re-parse the token.
pub async fn is_guest_only_user(pool: &DbPool, user_id: i64) -> Result<bool, ApiError> {
    let (roles, account) = super::rbac_cache::effective_roles_and_account(pool, user_id)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;
    if !account.exists || account.is_super_admin {
        return Ok(false);
    }
    let has_guest_role = roles.contains("guest");
    if !has_guest_role && !account.is_guest_user_type {
        return Ok(false);
    }
    let has_non_guest_role = roles.iter().any(|role| role != "guest");
    Ok(!has_non_guest_role)
}

pub async fn reject_guest_only(pool: &DbPool, user_id: i64) -> Result<(), ApiError> {
    if is_guest_only_user(pool, user_id).await? {
        crate::core::metrics::incr(&crate::core::metrics::PERMISSION_DENIED);
        return Err(ApiError::Forbidden("Staff access required".to_string()));
    }
    Ok(())
}

/// Restrict guest self-service routes to accounts whose `user_type` is
/// `'guest'` and actively linked to a guest profile.
pub async fn require_guest_user(pool: &DbPool, user_id: i64) -> Result<(), ApiError> {
    let (_, account) = super::rbac_cache::effective_roles_and_account(pool, user_id)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    if !(account.exists && account.is_guest_user_type && account.is_active) {
        crate::core::metrics::incr(&crate::core::metrics::PERMISSION_DENIED);
        return Err(ApiError::Forbidden("Guest account required".to_string()));
    }
    Ok(())
}

/// Validates a browser `Origin` (or fallback `Referer` and `Sec-Fetch-Site`)
/// against `ALLOWED_ORIGINS` for cookie-authenticated endpoints and WebSocket
/// upgrades. Requests carrying neither browser origin header nor a cross-site
/// fetch signal pass (native mobile apps, CLI clients, in-process tests).
pub fn validate_request_origin(headers: &HeaderMap) -> Result<(), ApiError> {
    let Some(cfg) = crate::core::config::try_get() else {
        return Ok(());
    };
    let crate::core::config::AllowedOrigins::List(origins) = &cfg.allowed_origins else {
        return Ok(());
    };

    if let Some(sec_fetch_site) = headers.get("sec-fetch-site") {
        let Ok(site) = sec_fetch_site.to_str() else {
            return Err(ApiError::Forbidden(
                "Cross-origin request denied".to_string(),
            ));
        };
        if site.trim().eq_ignore_ascii_case("cross-site") {
            return Err(ApiError::Forbidden(
                "Cross-site request rejected".to_string(),
            ));
        }
    }

    if let Some(origin_header) = headers.get(axum::http::header::ORIGIN) {
        let Ok(origin) = origin_header.to_str() else {
            return Err(ApiError::Forbidden(
                "Cross-origin request denied".to_string(),
            ));
        };
        let trimmed = origin.trim();
        return if origins.iter().any(|allowed| {
            allowed
                .to_str()
                .is_ok_and(|a| a.eq_ignore_ascii_case(trimmed))
        }) {
            Ok(())
        } else {
            Err(ApiError::Forbidden(
                "Cross-origin request denied".to_string(),
            ))
        };
    }

    if let Some(referer_header) = headers.get(axum::http::header::REFERER) {
        let Ok(referer) = referer_header.to_str() else {
            return Err(ApiError::Forbidden(
                "Cross-origin request denied".to_string(),
            ));
        };
        let Ok(parsed) = reqwest::Url::parse(referer.trim()) else {
            return Err(ApiError::Forbidden(
                "Cross-origin request denied".to_string(),
            ));
        };
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(ApiError::Forbidden(
                "Cross-origin request denied".to_string(),
            ));
        }
        let referer_origin = parsed.origin().ascii_serialization();
        return if origins.iter().any(|allowed| {
            allowed
                .to_str()
                .is_ok_and(|a| a.eq_ignore_ascii_case(&referer_origin))
        }) {
            Ok(())
        } else {
            Err(ApiError::Forbidden(
                "Cross-origin request denied".to_string(),
            ))
        };
    }

    Ok(())
}

pub async fn ensure_super_admin(pool: &DbPool, user_id: i64) -> Result<(), ApiError> {
    if is_super_admin(pool, user_id).await? {
        Ok(())
    } else {
        Err(ApiError::Forbidden(
            "Only super administrators can perform this operation".to_string(),
        ))
    }
}

/// Type-level permission string binding used by [`RequirePermission`] and
/// [`RequireStaffPermission`].
pub trait PermissionSpec: Send + Sync + 'static {
    const PERMISSION: &'static str;
}

/// Axum extractor that verifies the JWT and checks `P::PERMISSION`, resolving
/// directly to the authenticated caller's `user_id`.
#[derive(Debug, Clone, Copy)]
pub struct RequirePermission<P: PermissionSpec>(pub i64, std::marker::PhantomData<P>);

impl<P: PermissionSpec> RequirePermission<P> {
    pub fn user_id(self) -> i64 {
        self.0
    }
}

impl<P: PermissionSpec> axum::extract::FromRequestParts<DbPool> for RequirePermission<P> {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &DbPool,
    ) -> Result<Self, Self::Rejection> {
        let user_id = require_permission_helper(state, &parts.headers, P::PERMISSION).await?;
        Ok(Self(user_id, std::marker::PhantomData))
    }
}

/// Axum extractor that verifies the JWT, checks `P::PERMISSION`, and rejects
/// guest-only accounts via [`reject_guest_only`].
#[derive(Debug, Clone, Copy)]
pub struct RequireStaffPermission<P: PermissionSpec>(pub i64, std::marker::PhantomData<P>);

impl<P: PermissionSpec> RequireStaffPermission<P> {
    pub fn user_id(self) -> i64 {
        self.0
    }
}

impl<P: PermissionSpec> axum::extract::FromRequestParts<DbPool> for RequireStaffPermission<P> {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &DbPool,
    ) -> Result<Self, Self::Rejection> {
        let user_id = require_permission_helper(state, &parts.headers, P::PERMISSION).await?;
        reject_guest_only(state, user_id).await?;
        Ok(Self(user_id, std::marker::PhantomData))
    }
}

/// Axum extractor that verifies the bearer JWT and resolves the caller's `user_id`.
#[derive(Debug, Clone, Copy)]
pub struct AuthenticatedUser(pub i64);

impl axum::extract::FromRequestParts<DbPool> for AuthenticatedUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &DbPool,
    ) -> Result<Self, Self::Rejection> {
        let user_id = require_auth(&parts.headers).await?;
        Ok(Self(user_id))
    }
}

/// Declare zero-sized marker structs implementing [`PermissionSpec`] for declarative
/// Axum route-level authorization extractors.
#[macro_export]
macro_rules! define_permissions {
    ($( $vis:vis struct $name:ident = $perm:literal; )*) => {
        $(
            #[derive(Debug, Clone, Copy)]
            $vis struct $name;

            impl $crate::core::middleware::PermissionSpec for $name {
                const PERMISSION: &'static str = $perm;
            }
        )*
    };
}

#[cfg(test)]
mod origin_tests {
    use super::validate_request_origin;
    use crate::core::error::ApiError;
    use axum::http::HeaderMap;

    #[test]
    fn allows_requests_without_origin_or_referer_when_not_cross_site() {
        let headers = HeaderMap::new();
        assert!(validate_request_origin(&headers).is_ok());
    }

    #[test]
    fn rejects_cross_site_sec_fetch_site_if_config_initialized() {
        let mut headers = HeaderMap::new();
        headers.insert("sec-fetch-site", "cross-site".parse().unwrap());
        if let Some(cfg) = crate::core::config::try_get()
            && !matches!(
                cfg.allowed_origins,
                crate::core::config::AllowedOrigins::Any
            )
        {
            assert!(matches!(
                validate_request_origin(&headers),
                Err(ApiError::Forbidden(_))
            ));
        }
    }
}
