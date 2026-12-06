//! Extra auth/RBAC fixtures (new coverage — staging.sql had no 2FA user).
//!
//! 800019 `twofa_stg` has two-factor enabled with a deterministic TOTP secret
//! (base32 `JBSWY3DPEHPK3PXP` — the canonical "Hello!" test vector) and two
//! known recovery codes: `stg-rc-0001`, `stg-rc-0002`. The secret goes through
//! `AuthService::encrypt_stored_totp_secret`, so it lands encrypted when
//! `TOTP_ENCRYPTION_KEY` is configured and as plaintext otherwise — matching
//! what the app reads back. Recovery codes are stored as the app's
//! sha256(uppercase(code)) hashes, computed in SQL.

use hotel_app_be::AuthService;

use crate::engine::Tx;

/// Fixed base32 TOTP seed — a well-known test vector, never a real secret.
const TEST_TOTP_SECRET: &str = "JBSWY3DPEHPK3PXP";

pub async fn seed(tx: &mut Tx<'_>) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(SQL).execute(&mut **tx).await?;

    // Same dev password as the other seed users; role 'staff' + explicit
    // bookings:read so the account can exercise the 2FA login flow end to end.
    sqlx::query(
        "UPDATE public.users SET two_factor_enabled = true, two_factor_secret = $2 \
         WHERE id = 800019",
    )
    .bind(800019_i64)
    .bind(AuthService::encrypt_stored_totp_secret(TEST_TOTP_SECRET))
    .execute(&mut **tx)
    .await?;

    sqlx::query("UPDATE public.users SET two_factor_recovery_codes = $2 WHERE id = 800019")
        .bind(800019_i64)
        .bind(vec![
            // hash_recovery_code uppercases the code, then sha256-hexes it.
            hex_sha256_upper("stg-rc-0001"),
            hex_sha256_upper("stg-rc-0002"),
        ])
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// hex(sha256(upper(code))) — the app's recovery-code storage form.
fn hex_sha256_upper(code: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(code.trim().to_uppercase().as_bytes());
    hex::encode(h.finalize())
}

const SQL: &str = r#"
INSERT INTO public.users (
    id, username, email, password_hash, full_name, phone,
    user_type, is_active, is_verified, is_locked, failed_login_attempts,
    is_super_admin, last_login_at, created_at
)
OVERRIDING SYSTEM VALUE VALUES
    -- 2FA-enabled staff login: seeded password + TOTP (or a recovery code).
    (800019, 'twofa_stg', 'twofa.stg@staging.hotel-app.test', (SELECT staff_password_hash FROM staging_ref), 'Two-Factor Seed', '+60-12-555-0117', 'staff', true, true, false, 0, false, ((SELECT today FROM staging_ref)::timestamptz + interval '12 hours') - interval '1 day', ((SELECT today FROM staging_ref)::timestamptz + interval '12 hours') - interval '30 days'),
    -- Timed lockout still in force (is_locked=false but locked_until future).
    (800020, 'locked_timed', 'locked.timed@staging.hotel-app.test', (SELECT staff_password_hash FROM staging_ref), 'Timed Lockout Seed', '+60-12-555-0118', 'staff', true, true, false, 5, false, NULL, ((SELECT today FROM staging_ref)::timestamptz + interval '12 hours') - interval '10 days');

UPDATE public.users SET locked_until = (SELECT today + 1 FROM staging_ref)::timestamptz WHERE id = 800020;

-- Pending email-verification token on the unverified account (800014),
-- matching the registration flow's stored token shape.
UPDATE public.users
SET email_verification_token = 'stg-verify-' || id::text,
    email_token_expires_at = (SELECT today + 2 FROM staging_ref)::timestamptz
WHERE id = 800014;

INSERT INTO public.user_roles (user_id, role_id)
SELECT u.id, r.id FROM (VALUES (800019, 'staff'), (800020, 'staff')) AS m(user_id, role_name)
JOIN public.users u ON u.id = m.user_id
JOIN public.roles r ON r.name = m.role_name;

-- Active, idle (>10d), expired, and revoked session / refresh-token fixtures
-- for `/users` session lists and `session_retention` dry-runs.
INSERT INTO public.user_sessions (
    id, session_id, user_id, ip_address, user_agent, device_info,
    started_at, last_activity_at, expires_at, is_active
)
OVERRIDING SYSTEM VALUE VALUES
    (800801, '80000000-0000-4000-8000-000000000001'::uuid, 800002, '203.0.113.11'::inet,
     'Mozilla/5.0 Chrome/131.0 FrontDesk-POS', '{"platform":"macOS","device":"Desk-01"}'::jsonb,
     (SELECT today FROM staging_ref)::timestamptz + interval '8 hours',
     (SELECT today FROM staging_ref)::timestamptz + interval '11 hours',
     (SELECT today + 7 FROM staging_ref)::timestamptz, true),
    (800802, '80000000-0000-4000-8000-000000000002'::uuid, 800001, '203.0.113.10'::inet,
     'Mozilla/5.0 Safari/18.1 Manager-Mac', '{"platform":"macOS","device":"ManagerBook"}'::jsonb,
     (SELECT today FROM staging_ref)::timestamptz + interval '7 hours',
     (SELECT today FROM staging_ref)::timestamptz + interval '11 hours 30 minutes',
     (SELECT today + 7 FROM staging_ref)::timestamptz, true),
    (800803, '80000000-0000-4000-8000-000000000003'::uuid, 800002, '203.0.113.19'::inet,
     'HotelStaff-Android/1.4', '{"platform":"Android","device":"Tablet-Lobby"}'::jsonb,
     (SELECT today - 12 FROM staging_ref)::timestamptz,
     (SELECT today - 11 FROM staging_ref)::timestamptz,
     (SELECT today + 3 FROM staging_ref)::timestamptz, true),
    (800804, '80000000-0000-4000-8000-000000000004'::uuid, 800004, '203.0.113.24'::inet,
     'HotelStaff-Android/1.4', '{"platform":"Android","device":"HK-Phone-02"}'::jsonb,
     (SELECT today - 15 FROM staging_ref)::timestamptz,
     (SELECT today - 14 FROM staging_ref)::timestamptz,
     (SELECT today - 1 FROM staging_ref)::timestamptz, true),
    (800805, '80000000-0000-4000-8000-000000000005'::uuid, 800001, '203.0.113.30'::inet,
     'Mozilla/5.0 Firefox/132.0', '{"platform":"Linux","device":"Backup-Station"}'::jsonb,
     (SELECT today - 5 FROM staging_ref)::timestamptz,
     (SELECT today - 4 FROM staging_ref)::timestamptz,
     (SELECT today + 2 FROM staging_ref)::timestamptz, false);

INSERT INTO public.refresh_tokens (
    id, user_id, token_hash, device_info, ip_address, user_agent,
    expires_at, created_at, last_used_at, is_revoked, revoked_at, revoked_by, client_timezone
) VALUES
    ('80000000-0000-4000-8000-000000000101'::uuid, 800002,
     encode(sha256('stg-refresh-token-800801'::bytea), 'hex'),
     '{"platform":"macOS","device":"Desk-01"}'::jsonb, '203.0.113.11'::inet,
     'Mozilla/5.0 Chrome/131.0 FrontDesk-POS',
     (SELECT today + 7 FROM staging_ref)::timestamptz,
     (SELECT today FROM staging_ref)::timestamptz + interval '8 hours',
     (SELECT today FROM staging_ref)::timestamptz + interval '11 hours',
     false, NULL, NULL, 'Asia/Kuala_Lumpur'),
    ('80000000-0000-4000-8000-000000000102'::uuid, 800001,
     encode(sha256('stg-refresh-token-800802'::bytea), 'hex'),
     '{"platform":"macOS","device":"ManagerBook"}'::jsonb, '203.0.113.10'::inet,
     'Mozilla/5.0 Safari/18.1 Manager-Mac',
     (SELECT today + 7 FROM staging_ref)::timestamptz,
     (SELECT today FROM staging_ref)::timestamptz + interval '7 hours',
     (SELECT today FROM staging_ref)::timestamptz + interval '11 hours 30 minutes',
     false, NULL, NULL, 'Asia/Kuala_Lumpur'),
    ('80000000-0000-4000-8000-000000000103'::uuid, 800002,
     encode(sha256('stg-refresh-token-800803'::bytea), 'hex'),
     '{"platform":"Android","device":"Tablet-Lobby"}'::jsonb, '203.0.113.19'::inet,
     'HotelStaff-Android/1.4',
     (SELECT today + 3 FROM staging_ref)::timestamptz,
     (SELECT today - 12 FROM staging_ref)::timestamptz,
     (SELECT today - 11 FROM staging_ref)::timestamptz,
     false, NULL, NULL, 'Asia/Kuala_Lumpur'),
    ('80000000-0000-4000-8000-000000000104'::uuid, 800004,
     encode(sha256('stg-refresh-token-800804'::bytea), 'hex'),
     '{"platform":"Android","device":"HK-Phone-02"}'::jsonb, '203.0.113.24'::inet,
     'HotelStaff-Android/1.4',
     (SELECT today - 1 FROM staging_ref)::timestamptz,
     (SELECT today - 15 FROM staging_ref)::timestamptz,
     (SELECT today - 14 FROM staging_ref)::timestamptz,
     false, NULL, NULL, 'Asia/Kuala_Lumpur'),
    ('80000000-0000-4000-8000-000000000105'::uuid, 800001,
     encode(sha256('stg-refresh-token-800805'::bytea), 'hex'),
     '{"platform":"Linux","device":"Backup-Station"}'::jsonb, '203.0.113.30'::inet,
     'Mozilla/5.0 Firefox/132.0',
     (SELECT today + 2 FROM staging_ref)::timestamptz,
     (SELECT today - 5 FROM staging_ref)::timestamptz,
     (SELECT today - 4 FROM staging_ref)::timestamptz,
     true, (SELECT today - 3 FROM staging_ref)::timestamptz, 800001, 'Asia/Kuala_Lumpur');
"#;
