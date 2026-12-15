-- ============================================================================
-- HOTEL APP SEED DATA (V1)
-- ============================================================================
-- Purpose:
-- Run once, immediately after the V1 schema migration.
-- This file owns required/reference data and fresh-install bootstrap records.
-- It is never an application-startup task.
-- ============================================================================

\set ON_ERROR_STOP on

BEGIN;

-- Prevent two deployments from initializing seed data simultaneously.
SELECT pg_advisory_xact_lock(hashtext('hotel_app_v1_fresh_bootstrap'));

DO $$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM public.hotel_schema_revisions
        WHERE generation = 1 AND version = 1
    ) THEN
        RAISE EXCEPTION
            'seed.sql is a one-time V1 installation step and must not run against an existing V1 database';
    END IF;
END;
$$;


-- Current canonical system roles.
CREATE TEMP TABLE expected_system_roles (
    name TEXT PRIMARY KEY
) ON COMMIT DROP;

INSERT INTO expected_system_roles (name)
VALUES
    ('super_admin'),
    ('admin'),
    ('manager'),
    ('receptionist'),
    ('housekeeping'),
    ('staff'),
    ('guest'),
    ('compliance_admin'),
    ('ekyc_reviewer'),
    ('senior_reviewer'),
    ('auditor'),
    ('support_readonly');

-- Current canonical system permissions seeded by migrations and seed data.
CREATE TEMP TABLE expected_system_permissions (
    name TEXT PRIMARY KEY
) ON COMMIT DROP;

INSERT INTO expected_system_permissions (name)
VALUES
    ('analytics:read'),
    ('audit:export'),
    ('audit:read'),
    ('bookings:create'),
    ('bookings:delete'),
    ('bookings:manage'),
    ('bookings:read'),
    ('bookings:update'),
    ('channels:manage'),
    ('channels:read'),
    ('channels:write'),
    ('companies:create'),
    ('companies:delete'),
    ('companies:manage'),
    ('companies:read'),
    ('companies:update'),
    ('data_transfer:export'),
    ('data_transfer:export_sensitive'),
    ('data_transfer:import'),
    ('data_transfer:import_sensitive'),
    ('data_transfer:manage'),
    ('data_transfer:override'),
    ('data_transfer:restore'),
    ('data_transfer:view'),
    ('ekyc:approve'),
    ('ekyc:assign'),
    ('ekyc:download_documents'),
    ('ekyc:escalate'),
    ('ekyc:export'),
    ('ekyc:manage'),
    ('ekyc:manage_reason_codes'),
    ('ekyc:manage_risk_rules'),
    ('ekyc:override'),
    ('ekyc:read'),
    ('ekyc:reject'),
    ('ekyc:request_resubmission'),
    ('ekyc:reveal_sensitive'),
    ('ekyc:review'),
    ('ekyc:view_provider_raw'),
    ('ekyc:view_sensitive'),
    ('guests:create'),
    ('guests:delete'),
    ('guests:manage'),
    ('guests:read'),
    ('guests:reveal'),
    ('guests:update'),
    ('housekeeping:create'),
    ('housekeeping:manage'),
    ('housekeeping:read'),
    ('housekeeping:update'),
    ('ledgers:create'),
    ('ledgers:manage'),
    ('ledgers:read'),
    ('ledgers:update'),
    ('ledgers:void'),
    ('loyalty:manage'),
    ('loyalty:read'),
    ('maintenance:manage'),
    ('maintenance:read'),
    ('maintenance:write'),
    ('navigation_housekeeping:read'),
    ('navigation_promotions:read'),
    ('navigation_revenue:read'),
    ('navigation_segments:read'),
    ('night_audit:execute'),
    ('night_audit:read'),
    ('online_inventory:manage'),
    ('payments:approve'),
    ('payments:create'),
    ('payments:delete'),
    ('payments:manage'),
    ('payments:read'),
    ('payments:refund'),
    ('payments:update'),
    ('permissions:create'),
    ('permissions:delete'),
    ('permissions:manage'),
    ('permissions:read'),
    ('permissions:update'),
    ('promotions:approve'),
    ('promotions:manage'),
    ('promotions:read'),
    ('communications:read'),
    ('communications:compose'),
    ('communications:send'),
    ('communications:manage'),
    ('navigation_communications:read'),
    ('reports:execute'),
    ('reports:read'),
    ('revenue:read'),
    ('reviews:create'),
    ('reviews:delete'),
    ('reviews:manage'),
    ('reviews:read'),
    ('reviews:update'),
    ('roles:create'),
    ('roles:delete'),
    ('roles:manage'),
    ('roles:read'),
    ('roles:update'),
    ('rooms:create'),
    ('rooms:delete'),
    ('rooms:manage'),
    ('rooms:read'),
    ('rooms:update'),
    ('rooms:write'),
    ('segments:manage'),
    ('segments:read'),
    ('services:create'),
    ('services:delete'),
    ('services:manage'),
    ('services:read'),
    ('services:update'),
    ('settings:manage'),
    ('settings:read'),
    ('settings:update'),
    ('support:assign'),
    ('support:escalate'),
    ('support:manage'),
    ('support:read'),
    ('support:write'),
    ('navigation_support:read'),
    ('teams:assign'),
    ('teams:create'),
    ('teams:delete'),
    ('teams:manage'),
    ('teams:read'),
    ('teams:update'),
    ('users:create'),
    ('users:delete'),
    ('users:manage'),
    ('users:read'),
    ('users:update'),
    ('vouchers:manage'),
    ('vouchers:read');

CREATE TEMP TABLE expected_system_settings (
    key TEXT PRIMARY KEY
) ON COMMIT DROP;

INSERT INTO expected_system_settings (key)
VALUES
    ('booking_channels'),
    ('auto_checkin_requires_ekyc'),
    ('check_in_time'),
    ('check_out_time'),
    ('currency'),
    ('default_locale'),
    ('default_payment_terms_days'),
    ('deposit_amount'),
    ('enable_2fa'),
    ('enable_email_verification'),
    ('guest_titles'),
    ('hotel_address'),
    ('hotel_business_number'),
    ('hotel_email'),
    ('hotel_name'),
    ('hotel_phone'),
    ('market_codes'),
    ('max_login_attempts'),
    ('new_reservation_visible_time'),
    ('night_audit_auto_no_show'),
    ('night_shift_time'),
    ('passkey_relying_party_name'),
    ('payment_methods'),
    ('post_stay_review_email_enabled'),
    ('rate_codes'),
    ('report_caption_font_size'),
    ('report_chip_font_size'),
    ('report_font_family'),
    ('report_font_size'),
    ('report_heading_font_size'),
    ('report_section_heading_font_size'),
    ('report_table_font_size'),
    ('require_two_factor_grace_days'),
    ('require_two_factor_roles'),
    ('retention_audit_log_months'),
    ('retention_ekyc_days'),
    ('retention_inactive_guest_days'),
    ('seasonal_effects_intensity'),
    ('seasonal_promo_banner'),
    ('seasonal_schedule_active_id'),
    ('seasonal_theme'),
    ('seasonal_theme_surfaces'),
    ('service_tax_rate'),
    ('session_timeout'),
    ('session_idle_days'),
    ('session_max_active_per_user'),
    ('session_purge_expired_days'),
    ('session_purge_revoked_days'),
    ('sms_provider'),
    ('sms_webhook_url'),
    ('support_categories'),
    ('support_enabled'),
    ('support_first_response_high_minutes'),
    ('support_first_response_low_minutes'),
    ('support_first_response_normal_minutes'),
    ('support_first_response_urgent_minutes'),
    ('support_reopen_window_days'),
    ('support_resolution_high_minutes'),
    ('support_resolution_low_minutes'),
    ('support_resolution_normal_minutes'),
    ('support_resolution_urgent_minutes'),
    ('timezone'),
    ('unpaid_hold_release_hours'),
    ('totp_issuer_name'),
    ('tourism_tax_rate');

CREATE TEMP TABLE expected_route_access_policies (
    route_id TEXT PRIMARY KEY
) ON COMMIT DROP;

INSERT INTO expected_route_access_policies (route_id)
VALUES
    ('audit-log'),
    ('bookings'),
    ('campaigns'),
    ('channels'),
    ('communications'),
    ('company-ledger'),
    ('complimentary'),
    ('dashboard'),
    ('data-transfer'),
    ('ekyc'),
    ('ekyc-admin'),
    ('guest-config'),
    ('guest-relations'),
    ('guest-relations-detail'),
    ('guest-relations-follow-ups'),
    ('help'),
    ('housekeeping'),
    ('insights'),
    ('jobs'),
    ('loyalty'),
    ('night-audit'),
    ('online-inventory'),
    ('payment-approvals'),
    ('profile'),
    ('rates'),
    ('rbac'),
    ('reports'),
    ('revenue'),
    ('room-config'),
    ('room-management'),
    ('settings'),
    ('segments'),
    ('support'),
    ('system-health'),
    ('teams'),
    ('timeline');

-- Quarantine invalid system-owned roles before canonical upserts.
INSERT INTO app.invalid_data_quarantine (
    source_table,
    source_key,
    invalid_reason,
    original_data
)
SELECT
    'public.roles',
    r.id::TEXT,
    concat_ws(
        '; ',
        CASE WHEN r.name IS NULL OR r.name !~ '^[a-z][a-z0-9_]*$' THEN 'Invalid role name' END,
        CASE WHEN r.display_name IS NULL OR length(trim(r.display_name)) = 0 THEN 'Missing display name' END,
        CASE WHEN r.priority IS NULL OR r.priority < 0 THEN 'Invalid priority' END
    ),
    to_jsonb(r)
FROM roles r
WHERE r.is_system_role IS TRUE
  AND (
      r.name IS NULL
      OR r.name !~ '^[a-z][a-z0-9_]*$'
      OR r.display_name IS NULL
      OR length(trim(r.display_name)) = 0
      OR r.priority IS NULL
      OR r.priority < 0
  );

-- Invalid system-owned rows are quarantined but never deleted automatically.
-- The final validation stops the transaction so the retained database can be
-- corrected deliberately without losing role or permission history.
INSERT INTO app.invalid_data_quarantine (
    source_table,
    source_key,
    invalid_reason,
    original_data
)
SELECT
    'public.permissions',
    p.id::TEXT,
    concat_ws(
        '; ',
        CASE WHEN p.name IS NULL OR p.name !~ '^[a-z][a-z0-9_]*:[a-z][a-z0-9_]*$' THEN 'Invalid permission name' END,
        CASE WHEN p.resource IS NULL OR length(trim(p.resource)) = 0 THEN 'Missing resource' END,
        CASE WHEN p.action IS NULL OR p.action NOT IN (
            'create', 'read', 'update', 'delete', 'manage', 'execute', 'void', 'refund',
            'write', 'verify', 'review', 'assign', 'approve', 'reject', 'escalate',
            'override', 'export', 'download', 'reveal', 'request_resubmission',
            'view_provider_raw', 'manage_reason_codes', 'manage_risk_rules',
            'compose', 'send', 'view', 'import', 'import_sensitive',
            'export_sensitive', 'restore'
        ) THEN 'Invalid action' END
    ),
    to_jsonb(p)
FROM permissions p
WHERE p.is_system_permission IS TRUE
  AND (
      p.name IS NULL
      OR p.name !~ '^[a-z][a-z0-9_]*:[a-z][a-z0-9_]*$'
      OR p.resource IS NULL
      OR length(trim(p.resource)) = 0
      OR p.action IS NULL
      OR p.action NOT IN (
          'create', 'read', 'update', 'delete', 'manage', 'execute', 'void', 'refund',
          'write', 'verify', 'review', 'assign', 'approve', 'reject', 'escalate',
          'override', 'export', 'download', 'reveal', 'request_resubmission',
          'view_provider_raw', 'manage_reason_codes', 'manage_risk_rules',
          'compose', 'send', 'view', 'import', 'import_sensitive',
          'export_sensitive', 'restore'
      )
  );

-- Quarantine malformed system route policies without deleting them.
INSERT INTO app.invalid_data_quarantine (
    source_table,
    source_key,
    invalid_reason,
    original_data
)
SELECT
    'public.route_access_policies',
    p.route_id,
    concat_ws(
        '; ',
        CASE WHEN p.route_id IS NULL OR p.route_id !~ '^[a-z][a-z0-9_-]*$' THEN 'Invalid route id' END,
        CASE WHEN p.path IS NULL OR length(trim(p.path)) = 0 THEN 'Missing path' END,
        CASE WHEN jsonb_typeof(p.required_permissions) IS DISTINCT FROM 'array' THEN 'Invalid required_permissions' END,
        CASE WHEN jsonb_typeof(p.required_roles) IS DISTINCT FROM 'array' THEN 'Invalid required_roles' END,
        CASE WHEN jsonb_typeof(p.excluded_roles) IS DISTINCT FROM 'array' THEN 'Invalid excluded_roles' END,
        CASE WHEN jsonb_typeof(p.nav_permissions) IS DISTINCT FROM 'array' THEN 'Invalid nav_permissions' END,
        CASE WHEN jsonb_typeof(p.nav_roles) IS DISTINCT FROM 'array' THEN 'Invalid nav_roles' END,
        CASE WHEN jsonb_typeof(p.nav_excluded_roles) IS DISTINCT FROM 'array' THEN 'Invalid nav_excluded_roles' END
    ),
    to_jsonb(p)
FROM route_access_policies p
WHERE p.is_system_policy IS TRUE
  AND (
      p.route_id IS NULL
      OR p.route_id !~ '^[a-z][a-z0-9_-]*$'
      OR p.path IS NULL
      OR length(trim(p.path)) = 0
      OR jsonb_typeof(p.required_permissions) IS DISTINCT FROM 'array'
      OR jsonb_typeof(p.required_roles) IS DISTINCT FROM 'array'
      OR jsonb_typeof(p.excluded_roles) IS DISTINCT FROM 'array'
      OR jsonb_typeof(p.nav_permissions) IS DISTINCT FROM 'array'
      OR jsonb_typeof(p.nav_roles) IS DISTINCT FROM 'array'
      OR jsonb_typeof(p.nav_excluded_roles) IS DISTINCT FROM 'array'
  );

\echo '[data] System configuration, roles, permissions, and route policies...';
-- ============================================================================
-- REQUIRED SYSTEM CONFIGURATION, ROLES, PERMISSIONS & ROUTE POLICIES
-- ============================================================================

-- ============================================================================
-- ROLES
-- ============================================================================

INSERT INTO roles (name, display_name, description, is_system_role, priority) VALUES
('super_admin', 'Super Administrator', 'Super administrator with full system access', true, 1000),
('admin', 'Administrator', 'Hotel administration without user management or data transfer', true, 100),
('manager', 'Manager', 'Hotel management: everything admin has, plus user management and data transfer', true, 150),
('receptionist', 'Receptionist', 'Front desk and booking management', true, 60),
('housekeeping', 'Housekeeping', 'Room cleaning and maintenance operations', true, 45),
('staff', 'Staff', 'Basic hotel staff access', true, 40),
('guest', 'Guest', 'Guest user access', true, 20),
('compliance_admin', 'Compliance Administrator', 'Compliance administration and eKYC oversight', true, 90),
('ekyc_reviewer', 'eKYC Reviewer', 'Reviews and actions assigned eKYC applications', true, 70),
('senior_reviewer', 'Senior Reviewer', 'Second-level eKYC review and high-risk approvals', true, 75),
('auditor', 'Auditor', 'Read-only audit and compliance access', true, 65),
('support_readonly', 'Read-only Support', 'Read-only operational support access', true, 30)
ON CONFLICT (name) DO UPDATE SET
    display_name = EXCLUDED.display_name,
    description = EXCLUDED.description,
    is_system_role = EXCLUDED.is_system_role,
    priority = EXCLUDED.priority,
    updated_at = CURRENT_TIMESTAMP
WHERE roles.display_name IS DISTINCT FROM EXCLUDED.display_name
   OR roles.description IS DISTINCT FROM EXCLUDED.description
   OR roles.is_system_role IS DISTINCT FROM EXCLUDED.is_system_role
   OR roles.priority IS DISTINCT FROM EXCLUDED.priority;

-- ============================================================================
-- PERMISSIONS
-- ============================================================================

INSERT INTO permissions (name, resource, action, description, is_system_permission) VALUES
-- Gated by live routes but never seeded until now. `audit:export` and the
-- two `loyalty:*` names made their endpoints permanently 403 for EVERY role
-- including super_admin, because the `<resource>:manage` fallback resolves
-- to a name that was equally absent. `rooms:write` and the `permissions:*`
-- four were rescued by their `:manage` sibling, so they worked -- but at a
-- wider privilege than the code declared it needed.
('audit:export', 'audit', 'export', 'Export audit logs', true),
('loyalty:read', 'loyalty', 'read', 'View loyalty programme data', true),
('loyalty:manage', 'loyalty', 'manage', 'Full control over the loyalty programme', true),
('rooms:write', 'rooms', 'write', 'Create or modify rooms', true),
('permissions:create', 'permissions', 'create', 'Create permissions', true),
('permissions:read', 'permissions', 'read', 'View permissions', true),
('permissions:update', 'permissions', 'update', 'Update permissions', true),
('permissions:delete', 'permissions', 'delete', 'Delete permissions', true),
('teams:create', 'teams', 'create', 'Create teams', true),
('teams:read', 'teams', 'read', 'View teams and their membership', true),
('teams:update', 'teams', 'update', 'Update team details', true),
('teams:delete', 'teams', 'delete', 'Delete teams', true),
('teams:assign', 'teams', 'assign', 'Add or remove team members', true),
('teams:manage', 'teams', 'manage', 'Full control over teams', true),
('users:create', 'users', 'create', 'Create new users', true),
('users:read', 'users', 'read', 'View user information', true),
('users:update', 'users', 'update', 'Update user information', true),
('users:delete', 'users', 'delete', 'Delete users', true),
('users:manage', 'users', 'manage', 'Full user management', true),
('roles:create', 'roles', 'create', 'Create new roles', true),
('roles:read', 'roles', 'read', 'View roles', true),
('roles:update', 'roles', 'update', 'Update roles', true),
('roles:delete', 'roles', 'delete', 'Delete roles', true),
('roles:manage', 'roles', 'manage', 'Full role management', true),
('permissions:manage', 'permissions', 'manage', 'Full permission management access', true),
('rooms:create', 'rooms', 'create', 'Create new rooms', true),
('rooms:read', 'rooms', 'read', 'View room information', true),
('rooms:update', 'rooms', 'update', 'Update room information', true),
('rooms:delete', 'rooms', 'delete', 'Delete rooms', true),
('rooms:manage', 'rooms', 'manage', 'Full room management', true),
('online_inventory:manage', 'online_inventory', 'manage', 'Change online inventory: online sales, walk-in holds and custom online prices', true),
('housekeeping:read', 'housekeeping', 'read', 'View housekeeping tasks and board', true),
('housekeeping:create', 'housekeeping', 'create', 'Create housekeeping tasks', true),
('housekeeping:update', 'housekeeping', 'update', 'Update housekeeping task status and assignments', true),
('housekeeping:manage', 'housekeeping', 'manage', 'Full housekeeping management', true),
('maintenance:read', 'maintenance', 'read', 'View maintenance tickets', true),
('maintenance:write', 'maintenance', 'write', 'Create and update maintenance tickets', true),
('maintenance:manage', 'maintenance', 'manage', 'Full maintenance management', true),
('navigation_housekeeping:read', 'navigation:housekeeping', 'read', 'Show Housekeeping navigation', true),
('support:read', 'support', 'read', 'View guest support conversations', true),
('support:write', 'support', 'write', 'Reply to and resolve assigned guest support conversations', true),
('support:assign', 'support', 'assign', 'Claim, assign, and hand off guest support conversations', true),
('support:escalate', 'support', 'escalate', 'Escalate guest support conversations', true),
('support:manage', 'support', 'manage', 'Full guest support management', true),
('navigation_support:read', 'navigation:support', 'read', 'Show Support navigation', true),
('promotions:read', 'promotions', 'read', 'View promotions and promotion performance', true),
('promotions:manage', 'promotions', 'manage', 'Create and manage promotions', true),
('promotions:approve', 'promotions', 'approve', 'Approve and publish campaigns', true),
('vouchers:read', 'vouchers', 'read', 'View issued vouchers and redemptions', true),
('vouchers:manage', 'vouchers', 'manage', 'Issue, revoke, and manage vouchers', true),
('navigation_promotions:read', 'navigation:promotions', 'read', 'Show Promotions navigation', true),
('communications:read', 'communications', 'read', 'View communications campaigns, templates, and delivery status', true),
('communications:compose', 'communications', 'write', 'Draft and edit email campaigns and templates', true),
('communications:send', 'communications', 'execute', 'Schedule, test-send, and send email campaigns', true),
('communications:manage', 'communications', 'manage', 'Full communications management including automation and suppressions', true),
('navigation_communications:read', 'navigation:communications', 'read', 'Show Communications navigation', true),
('segments:read', 'segments', 'read', 'View guest segments and segment previews', true),
('segments:manage', 'segments', 'manage', 'Create and manage guest segments', true),
('navigation_segments:read', 'navigation:segments', 'read', 'Show Segments navigation', true),
('revenue:read', 'revenue', 'read', 'View revenue performance, pricing, and occupancy analytics', true),
('navigation_revenue:read', 'navigation:revenue', 'read', 'Show Revenue navigation', true),
('channels:read', 'channels', 'read', 'View booking channels, pricing rules, and price previews', true),
('channels:write', 'channels', 'write', 'Create and edit channels, pricing rules, commission rules, and integration mappings', true),
('channels:manage', 'channels', 'manage', 'Full channel management including activation, deactivation, and deletion', true),
('bookings:create', 'bookings', 'create', 'Create new bookings', true),
('bookings:read', 'bookings', 'read', 'View bookings', true),
('bookings:update', 'bookings', 'update', 'Update bookings', true),
('bookings:delete', 'bookings', 'delete', 'Cancel bookings', true),
('bookings:manage', 'bookings', 'manage', 'Full booking management', true),
('companies:read', 'companies', 'read', 'View corporate billing accounts', true),
('companies:create', 'companies', 'create', 'Create corporate billing accounts', true),
('companies:update', 'companies', 'update', 'Update corporate billing accounts', true),
('companies:delete', 'companies', 'delete', 'Delete corporate billing accounts', true),
('companies:manage', 'companies', 'manage', 'Full corporate billing account management', true),
('guests:create', 'guests', 'create', 'Create guest profiles', true),
('guests:read', 'guests', 'read', 'View guest information', true),
('guests:update', 'guests', 'update', 'Update guest information', true),
('guests:delete', 'guests', 'delete', 'Delete guest profiles', true),
('guests:manage', 'guests', 'manage', 'Full guest management', true),
('payments:approve', 'payments', 'approve', 'Approve or reject pending payments', true),
('payments:create', 'payments', 'create', 'Process payments', true),
('payments:read', 'payments', 'read', 'View payment information', true),
('payments:update', 'payments', 'update', 'Update payments', true),
('payments:delete', 'payments', 'delete', 'Void payments (reason required; the record is kept and audited)', true),
('payments:refund', 'payments', 'refund', 'Refund and revert deposit payments', true),
('payments:manage', 'payments', 'manage', 'Full payment management', true),
('ledgers:read', 'ledgers', 'read', 'View customer ledger entries and payments', true),
('ledgers:create', 'ledgers', 'create', 'Create customer ledger entries and record ledger payments', true),
('ledgers:update', 'ledgers', 'update', 'Update customer ledger entries and payment dates', true),
('ledgers:void', 'ledgers', 'void', 'Void customer ledger entries and create reversals', true),
('ledgers:manage', 'ledgers', 'manage', 'Full customer ledger management', true),
('services:create', 'services', 'create', 'Create new services', true),
('services:read', 'services', 'read', 'View service information', true),
('services:update', 'services', 'update', 'Update services', true),
('services:delete', 'services', 'delete', 'Delete services', true),
('services:manage', 'services', 'manage', 'Full service management', true),
('reviews:create', 'reviews', 'create', 'Create reviews', true),
('reviews:read', 'reviews', 'read', 'View reviews', true),
('reviews:update', 'reviews', 'update', 'Update reviews', true),
('reviews:delete', 'reviews', 'delete', 'Delete reviews', true),
('reviews:manage', 'reviews', 'manage', 'Full review management', true),
('settings:read', 'settings', 'read', 'View system settings', true),
('settings:update', 'settings', 'update', 'Update system settings', true),
('settings:manage', 'settings', 'manage', 'Full settings management', true),
('reports:read', 'reports', 'read', 'View reports', true),
('reports:execute', 'reports', 'execute', 'Generate reports', true),
('analytics:read', 'analytics', 'read', 'Access to analytics and reports', true),
('audit:read', 'audit', 'read', 'View audit logs', true),
('night_audit:read', 'night_audit', 'read', 'View night audit data', true),
('night_audit:execute', 'night_audit', 'execute', 'Execute night audit', true),
('ekyc:read', 'ekyc', 'read', 'View masked eKYC applications', true),
('ekyc:review', 'ekyc', 'review', 'Review eKYC application details and notes', true),
('ekyc:view_sensitive', 'ekyc', 'read', 'View sensitive eKYC data when explicitly returned', true),
('ekyc:reveal_sensitive', 'ekyc', 'reveal', 'Reveal masked eKYC identity fields with audit', true),
('ekyc:download_documents', 'ekyc', 'download', 'Download private eKYC documents', true),
('ekyc:assign', 'ekyc', 'assign', 'Claim, assign, or reassign eKYC cases', true),
('ekyc:approve', 'ekyc', 'approve', 'Approve eKYC applications', true),
('ekyc:reject', 'ekyc', 'reject', 'Reject eKYC applications', true),
('ekyc:escalate', 'ekyc', 'escalate', 'Escalate eKYC applications', true),
('ekyc:request_resubmission', 'ekyc', 'request_resubmission', 'Request additional eKYC information', true),
('ekyc:override', 'ekyc', 'override', 'Perform controlled eKYC manual overrides', true),
('ekyc:export', 'ekyc', 'export', 'Export masked eKYC records', true),
('ekyc:manage_reason_codes', 'ekyc', 'manage_reason_codes', 'Manage eKYC reason codes', true),
('ekyc:manage_risk_rules', 'ekyc', 'manage_risk_rules', 'Manage eKYC risk rules', true),
('ekyc:view_provider_raw', 'ekyc', 'view_provider_raw', 'View raw eKYC provider responses', true),
('ekyc:manage', 'ekyc', 'manage', 'Full eKYC administration', true),
-- Mirrored by patch 0019 for databases installed before it existed. It must
-- stay after every prior seeded permission so patched databases and fresh
-- seeds agree on its identity value.
('guests:reveal', 'guests', 'reveal', 'Reveal sensitive guest identification fields', true),
-- Mirrored by patch 0005 for databases installed before these existed; they
-- append after guests:reveal there, so they sit after it here too.
('data_transfer:view', 'data_transfer', 'view', 'View the data transfer page and transfer history', true),
('data_transfer:export', 'data_transfer', 'export', 'Export standard (non-sensitive) data', true),
('data_transfer:export_sensitive', 'data_transfer', 'export_sensitive', 'Export sensitive and full-system backup data', true),
('data_transfer:import', 'data_transfer', 'import', 'Import non-sensitive data', true),
('data_transfer:import_sensitive', 'data_transfer', 'import_sensitive', 'Import files containing sensitive data', true),
('data_transfer:override', 'data_transfer', 'override', 'Update existing records during import', true),
('data_transfer:restore', 'data_transfer', 'restore', 'Run destructive restore/replace imports', true),
('data_transfer:manage', 'data_transfer', 'manage', 'Full data transfer management', true)
ON CONFLICT (name) DO UPDATE SET
    description = EXCLUDED.description,
    resource = EXCLUDED.resource,
    action = EXCLUDED.action,
    is_system_permission = EXCLUDED.is_system_permission
WHERE permissions.description IS DISTINCT FROM EXCLUDED.description
   OR permissions.resource IS DISTINCT FROM EXCLUDED.resource
   OR permissions.action IS DISTINCT FROM EXCLUDED.action
   OR permissions.is_system_permission IS DISTINCT FROM EXCLUDED.is_system_permission;

-- ============================================================================
-- ROLE-PERMISSION MAPPINGS
-- ============================================================================

-- Super Admin & Manager get all permissions; Manager owns user management
-- and data transfer while Admin holds operational permissions only.
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name IN ('super_admin', 'manager')
ON CONFLICT (role_id, permission_id) DO NOTHING;

-- Admin permissions (all permissions except user management and data transfer)
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p
WHERE r.name = 'admin'
  AND p.resource NOT IN ('users', 'roles', 'permissions', 'data_transfer')
  AND p.name NOT IN (
      'teams:create', 'teams:update', 'teams:delete', 'teams:assign', 'teams:manage',
      'navigation_rbac:read', 'navigation_data_transfer:read'
  )
ON CONFLICT (role_id, permission_id) DO NOTHING;

-- Auditor: the role exists for compliance review, and audit:export is the
-- one action that job needs beyond reading.
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p
WHERE r.name = 'auditor' AND p.name IN ('audit:read', 'audit:export')
ON CONFLICT (role_id, permission_id) DO NOTHING;

-- Receptionist permissions
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name = 'receptionist' AND p.name IN (
    'rooms:read', 'rooms:update', 'bookings:create', 'bookings:read', 'bookings:update',
    'housekeeping:read', 'housekeeping:create', 'housekeeping:update', 'navigation_housekeeping:read',
    'support:read', 'support:write', 'support:assign', 'support:escalate', 'navigation_support:read',
    'guests:create', 'guests:read', 'guests:update', 'guests:manage', 'payments:create', 'payments:read',
    'payments:update', 'payments:refund', 'payments:delete', 'payments:approve',
    'ledgers:read', 'ledgers:create', 'companies:read', 'companies:create',
    'services:read', 'services:create', 'reviews:read', 'settings:read',
    'analytics:read', 'reports:execute', 'teams:read'
) ON CONFLICT (role_id, permission_id) DO NOTHING;

-- Housekeeping permissions
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name = 'housekeeping' AND p.name IN (
    'rooms:read', 'rooms:update',
    'housekeeping:read', 'housekeeping:create', 'housekeeping:update', 'housekeeping:manage',
    'maintenance:read', 'maintenance:write',
    'navigation_housekeeping:read', 'navigation_room_management:read', 'teams:read'
) ON CONFLICT (role_id, permission_id) DO NOTHING;

-- Staff permissions
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name = 'staff' AND p.name IN (
    'rooms:read', 'bookings:read', 'guests:read', 'services:read', 'services:create', 'reviews:read',
    'support:read', 'support:write', 'navigation_support:read'
) ON CONFLICT (role_id, permission_id) DO NOTHING;

-- Guest permissions. Deliberately no bookings:create/bookings:read/rooms:read/
-- reviews:read/reviews:update: guests use the scoped /api/guest-portal/* surface
-- (see tests/guest_booking_isolation.rs).
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name = 'guest' AND p.name IN (
    'reviews:create'
) ON CONFLICT (role_id, permission_id) DO NOTHING;

-- eKYC compliance roles
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name = 'compliance_admin' AND p.name IN (
    'ekyc:read', 'ekyc:review', 'ekyc:view_sensitive', 'ekyc:reveal_sensitive',
    'ekyc:download_documents', 'ekyc:assign', 'ekyc:approve', 'ekyc:reject',
    'ekyc:escalate', 'ekyc:request_resubmission', 'ekyc:override',
    'ekyc:export', 'ekyc:manage_reason_codes', 'ekyc:manage_risk_rules',
    'ekyc:view_provider_raw', 'navigation_ekyc_admin:read', 'audit:read'
) ON CONFLICT (role_id, permission_id) DO NOTHING;

INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name = 'ekyc_reviewer' AND p.name IN (
    'ekyc:read', 'ekyc:review', 'ekyc:download_documents', 'ekyc:assign',
    'ekyc:approve', 'ekyc:reject', 'ekyc:escalate',
    'ekyc:request_resubmission', 'navigation_ekyc_admin:read'
) ON CONFLICT (role_id, permission_id) DO NOTHING;

INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name = 'senior_reviewer' AND p.name IN (
    'ekyc:read', 'ekyc:review', 'ekyc:view_sensitive', 'ekyc:download_documents',
    'ekyc:assign', 'ekyc:approve', 'ekyc:reject', 'ekyc:escalate',
    'ekyc:request_resubmission', 'ekyc:override', 'navigation_ekyc_admin:read'
) ON CONFLICT (role_id, permission_id) DO NOTHING;

INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name = 'auditor' AND p.name IN (
    'ekyc:read', 'ekyc:export', 'navigation_ekyc_admin:read', 'audit:read'
) ON CONFLICT (role_id, permission_id) DO NOTHING;

INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r CROSS JOIN permissions p WHERE r.name = 'support_readonly' AND p.name IN (
    'ekyc:read', 'navigation_ekyc_admin:read', 'support:read', 'navigation_support:read'
) ON CONFLICT (role_id, permission_id) DO NOTHING;

INSERT INTO route_access_policies (
    route_id,
    path,
    nav_label,
    nav_group,
    required_permissions,
    required_roles,
    excluded_roles,
    nav_permissions,
    nav_roles,
    nav_excluded_roles,
    is_navigation,
    is_system_policy
)
VALUES (
    'housekeeping',
    '/housekeeping',
    'Housekeeping',
    'operations',
    '["housekeeping:read"]'::jsonb,
    '[]'::jsonb,
    '[]'::jsonb,
    '["navigation_housekeeping:read","housekeeping:read"]'::jsonb,
    '[]'::jsonb,
    '["guest"]'::jsonb,
    true,
    true
)
ON CONFLICT (route_id) DO UPDATE SET
    path = EXCLUDED.path,
    nav_label = EXCLUDED.nav_label,
    nav_group = EXCLUDED.nav_group,
    required_permissions = EXCLUDED.required_permissions,
    required_roles = EXCLUDED.required_roles,
    excluded_roles = EXCLUDED.excluded_roles,
    nav_permissions = EXCLUDED.nav_permissions,
    nav_roles = EXCLUDED.nav_roles,
    nav_excluded_roles = EXCLUDED.nav_excluded_roles,
    is_navigation = EXCLUDED.is_navigation,
    is_system_policy = EXCLUDED.is_system_policy,
    updated_at = CURRENT_TIMESTAMP;

INSERT INTO route_access_policies (
    route_id,
    path,
    nav_label,
    nav_group,
    required_permissions,
    required_roles,
    excluded_roles,
    nav_permissions,
    nav_roles,
    nav_excluded_roles,
    is_navigation,
    is_system_policy
)
VALUES (
    'support',
    '/support',
    'Support',
    'operations',
    '["support:read"]'::jsonb,
    '[]'::jsonb,
    '[]'::jsonb,
    '["navigation_support:read","support:read"]'::jsonb,
    '[]'::jsonb,
    '["guest"]'::jsonb,
    true,
    true
)
ON CONFLICT (route_id) DO UPDATE SET
    path = EXCLUDED.path,
    nav_label = EXCLUDED.nav_label,
    nav_group = EXCLUDED.nav_group,
    required_permissions = EXCLUDED.required_permissions,
    required_roles = EXCLUDED.required_roles,
    excluded_roles = EXCLUDED.excluded_roles,
    nav_permissions = EXCLUDED.nav_permissions,
    nav_roles = EXCLUDED.nav_roles,
    nav_excluded_roles = EXCLUDED.nav_excluded_roles,
    is_navigation = EXCLUDED.is_navigation,
    is_system_policy = EXCLUDED.is_system_policy,
    updated_at = CURRENT_TIMESTAMP;

INSERT INTO route_access_policies (
    route_id,
    path,
    nav_label,
    nav_group,
    required_permissions,
    required_roles,
    excluded_roles,
    nav_permissions,
    nav_roles,
    nav_excluded_roles,
    is_navigation,
    is_system_policy
)
VALUES (
    'campaigns',
    '/campaigns',
    'Campaigns',
    'revenue',
    '["promotions:read"]'::jsonb,
    '[]'::jsonb,
    '[]'::jsonb,
    '["navigation_promotions:read","promotions:read"]'::jsonb,
    '[]'::jsonb,
    '["guest"]'::jsonb,
    true,
    true
)
ON CONFLICT (route_id) DO UPDATE SET
    path = EXCLUDED.path,
    nav_label = EXCLUDED.nav_label,
    nav_group = EXCLUDED.nav_group,
    required_permissions = EXCLUDED.required_permissions,
    required_roles = EXCLUDED.required_roles,
    excluded_roles = EXCLUDED.excluded_roles,
    nav_permissions = EXCLUDED.nav_permissions,
    nav_roles = EXCLUDED.nav_roles,
    nav_excluded_roles = EXCLUDED.nav_excluded_roles,
    is_navigation = EXCLUDED.is_navigation,
    is_system_policy = EXCLUDED.is_system_policy,
    updated_at = CURRENT_TIMESTAMP;

INSERT INTO route_access_policies (
    route_id,
    path,
    nav_label,
    nav_group,
    required_permissions,
    required_roles,
    excluded_roles,
    nav_permissions,
    nav_roles,
    nav_excluded_roles,
    is_navigation,
    is_system_policy
)
VALUES (
    'communications',
    '/communications',
    'Communications',
    'admin',
    '["communications:read"]'::jsonb,
    '[]'::jsonb,
    '[]'::jsonb,
    '["navigation_communications:read","communications:read"]'::jsonb,
    '[]'::jsonb,
    '["guest"]'::jsonb,
    true,
    true
)
ON CONFLICT (route_id) DO UPDATE SET
    path = EXCLUDED.path,
    nav_label = EXCLUDED.nav_label,
    nav_group = EXCLUDED.nav_group,
    required_permissions = EXCLUDED.required_permissions,
    required_roles = EXCLUDED.required_roles,
    excluded_roles = EXCLUDED.excluded_roles,
    nav_permissions = EXCLUDED.nav_permissions,
    nav_roles = EXCLUDED.nav_roles,
    nav_excluded_roles = EXCLUDED.nav_excluded_roles,
    is_navigation = EXCLUDED.is_navigation,
    is_system_policy = EXCLUDED.is_system_policy,
    updated_at = CURRENT_TIMESTAMP;

-- ============================================================================
-- SYSTEM SETTINGS
-- ============================================================================

INSERT INTO system_settings (key, value, value_type, category, description, is_public) VALUES
('hotel_name', 'Grand Hotel', 'string', 'general', 'Hotel name', true),
('hotel_address', '123 Main Street, City', 'string', 'general', 'Hotel address', true),
('hotel_phone', '+1-555-0123', 'string', 'general', 'Hotel contact phone', true),
('hotel_email', 'info@grandhotel.com', 'string', 'general', 'Hotel contact email', true),
-- The registered business (SSM) number of the operating entity. Malaysian
-- e-commerce disclosure (Electronic Commerce Act 2006 s.10 and the Consumer
-- Protection (Electronic Trade Transactions) Regulations 2012 r.3) requires the
-- supplier's registration number to be shown to an online buyer, so the booking
-- terms render it. Public because those terms are readable before sign-in.
('hotel_business_number', 'SA2012724', 'string', 'general', 'Business registration (SSM) number shown in the booking terms and other legal disclosures', true),
('auto_checkin_requires_ekyc', 'true', 'boolean', 'frontdesk', 'Require approved guest eKYC before scheduled auto check-in', false),
('check_in_time', '15:00', 'string', 'general', 'Standard check-in time', true),
('check_out_time', '11:00', 'string', 'general', 'Standard check-out time', true),
('night_shift_time', '23:00', 'string', 'operations', 'Scheduled night audit posting time', false),
('currency', 'MYR', 'string', 'general', 'Default currency code', true),
-- The backend mail-locale chain already falls back to this key when a guest
-- has no language_preference, but the row was never seeded — so the setting
-- could not be stored (update rejects unknown keys) and no Settings picker
-- could reach it. Public because the frontend reads /settings/public at boot
-- to apply the hotel's language to guests who have not chosen one.
('default_locale', 'en', 'string', 'general', 'Fallback language for the interface and guest emails when a guest has no language preference. One of: en, ms, zh, zh-TW.', true),
('seasonal_theme', 'normal', 'string', 'general', 'Active hotel-wide seasonal theme across web, mobile, and email interfaces. One of: normal, christmas, hari_raya, chinese_new_year, deepavali, new_year, merdeka.', true),
('seasonal_theme_surfaces', '{"guest_landing":true,"guest_portal":true,"staff_pms":true,"android_staff":true,"guest_emails":true}', 'json', 'general', 'Per-surface enablement flags controlling where the active seasonal theme applies.', true),
('seasonal_effects_intensity', 'standard', 'string', 'general', 'Hotel default festive animation intensity. One of: subtle, standard, festive.', true),
('seasonal_promo_banner', '{"enabled":false,"custom_message":"","promo_code":"","cta_label":""}', 'json', 'general', 'Optional festive greeting and promotion strip shown on guest surfaces when a season is active.', true),
('seasonal_schedule_active_id', '', 'string', 'general', 'Internal tracker for the currently applied seasonal schedule window id.', false),
('timezone', 'Asia/Kuala_Lumpur', 'string', 'general', 'Hotel timezone', false),
('unpaid_hold_release_hours', '24', 'number', 'booking', 'Hours an unpaid online booking keeps its room before it is released automatically. 0 disables automatic release. Front-desk bookings are never released automatically.', false),
('deposit_amount', '50', 'number', 'payments', 'Default room card or check-in deposit amount', false),
('tourism_tax_rate', '10', 'number', 'tax', 'Tourism tax amount charged per night for foreign guests', false),
-- Declared expected since V1 but never actually seeded, which the newly-armed
-- missing-seed guard caught. Six backend call sites silently fell back to 8
-- (settings_cache::get_positive_decimal default), while the frontend invoice
-- calculator reads it as `hotelSettings.service_tax_rate / 100` with no
-- fallback -- an absent row yields NaN. 8 matches the backend default, so
-- seeding it changes no server-side number; it makes the value real, editable
-- from Settings, and consistent across the two halves.
('service_tax_rate', '8', 'number', 'tax', 'Service tax percentage applied to room charges', true),
('default_payment_terms_days', '30', 'number', 'ledger', 'Default ledger due-date offset in days when a company has no payment terms', false),
('max_login_attempts', '5', 'number', 'security', 'Maximum failed login attempts before lockout', false),
('session_timeout', '3600', 'number', 'security', 'Session timeout in seconds', false),
-- Session retention (patch 0017): the hourly sweep deletes sessions expired or
-- revoked longer ago than these, and sign-in trims an account to the cap.
-- 0 switches a policy off.
('session_purge_expired_days', '7', 'number', 'security', 'Days an expired sign-in session is kept before it is deleted automatically. 0 keeps expired sessions forever.', false),
('session_purge_revoked_days', '7', 'number', 'security', 'Days a signed-out or revoked session is kept before it is deleted automatically. 0 keeps them forever.', false),
('retention_ekyc_days', '0', 'number', 'security', 'Days after terminal eKYC verification before PII and uploaded identity images are automatically scrubbed (0 disables; minimum 30 days when enabled)', false),
('retention_inactive_guest_days', '0', 'number', 'security', 'Days of inactivity with no active bookings or open ledger balances before inactive guest profiles are anonymized (0 disables; minimum 90 days when enabled)', false),
('retention_audit_log_months', '0', 'number', 'security', 'Months of audit log partitions kept before expired monthly partitions are pruned (0 disables; minimum 12 months when enabled)', false),
('session_max_active_per_user', '10', 'number', 'security', 'Most signed-in devices one account may have. Signing in on another device signs out the least recently used one. 0 means no limit.', false),
('session_idle_days', '0', 'number', 'security', 'Days without activity after which a signed-in device is signed out automatically. 0 turns this off (sessions still expire 30 days after their last use).', false),
('enable_2fa', 'false', 'boolean', 'security', 'Enable two-factor authentication', false),
('enable_email_verification', 'true', 'boolean', 'security', 'Require email verification', false),
-- Both ship EMPTY, which means "use hotel_name". They used to ship the product
-- label 'Hotel Management System', so that is the brand every staff member's
-- authenticator app displayed instead of the hotel's own name. An administrator
-- can still type an explicit override in Settings when the two should differ.
('totp_issuer_name', '', 'string', 'security', 'Issuer name shown in authenticator apps during TOTP setup. Empty uses hotel_name.', false),
('passkey_relying_party_name', '', 'string', 'security', 'Display name shown by passkey authenticators during registration. Empty uses hotel_name.', false),
('rate_codes', '["RACK","OVR","CORP","GOVT","WKII","PKG","GRP","AAA","PROMO"]', 'json', 'rates', 'Available rate codes', true),
('market_codes', '["WKII","CORP","GOVT","OTA","DIRECT","GROUP","EVENTS","LEISURE"]', 'json', 'sales', 'Market segment codes', true),
('booking_channels', '[{"name":"Booking.com","abbreviation":"B.C"},{"name":"Agoda","abbreviation":"A.C"},{"name":"Traveloka","abbreviation":"T.C"},{"name":"Expedia","abbreviation":"E.C"},{"name":"Hotels.com","abbreviation":"H.C"},{"name":"Airbnb","abbreviation":"AB"},{"name":"Trip.com","abbreviation":"TR"},{"name":"Direct Website","abbreviation":"DW"},{"name":"Other OTA","abbreviation":"OT"}]', 'json', 'sales', 'Online and direct booking channels available to front desk workflows', true),
('payment_methods', '["Cash","Visa Card","Master Card","Debit Card","Sarawak Pay","American Express","Bank Transfer","E-Wallet","Other"]', 'json', 'payments', 'Payment methods available to walk-in and payment workflows', true),
('report_font_size', '14', 'number', 'reports', 'Base font size in pixels for generated report previews and print output', false),
('report_font_family', 'Arial, Helvetica, sans-serif', 'string', 'reports', 'Font family for generated report previews and print output', false),
('report_heading_font_size', '24', 'number', 'reports', 'Large heading and KPI font size in pixels for generated reports', false),
('report_section_heading_font_size', '18', 'number', 'reports', 'Section heading font size in pixels for generated reports', false),
('report_table_font_size', '14', 'number', 'reports', 'Table font size in pixels for generated reports', false),
('report_caption_font_size', '13', 'number', 'reports', 'Caption and secondary label font size in pixels for generated reports', false),
('report_chip_font_size', '12', 'number', 'reports', 'Status chip font size in pixels for generated reports', false),
('support_enabled', 'true', 'boolean', 'support', 'Enable guest portal support conversations', false),
('support_categories', '["booking","stay","billing","loyalty","technical","other","service_request","complaint"]', 'json', 'support', 'Guest-selectable support conversation categories', false),
('support_first_response_low_minutes', '240', 'number', 'support', 'First-response SLA for low priority support conversations in minutes', false),
('support_first_response_normal_minutes', '60', 'number', 'support', 'First-response SLA for normal priority support conversations in minutes', false),
('support_first_response_high_minutes', '15', 'number', 'support', 'First-response SLA for high priority support conversations in minutes', false),
('support_first_response_urgent_minutes', '5', 'number', 'support', 'First-response SLA for urgent priority support conversations in minutes', false),
('support_resolution_low_minutes', '1440', 'number', 'support', 'Resolution SLA for low priority support conversations in minutes', false),
('support_resolution_normal_minutes', '480', 'number', 'support', 'Resolution SLA for normal priority support conversations in minutes', false),
('support_resolution_high_minutes', '120', 'number', 'support', 'Resolution SLA for high priority support conversations in minutes', false),
('support_resolution_urgent_minutes', '30', 'number', 'support', 'Resolution SLA for urgent priority support conversations in minutes', false),
('support_reopen_window_days', '7', 'number', 'support', 'Days a resolved guest support conversation can be reopened by its guest', false),
('new_reservation_visible_time', '07:00', 'string', 'general', 'Hotel-local time when a new reservation for today first appears on the New reservations strip. Same-day bookings created after this time appear immediately. Does not hide reservations from the timeline, room grid, guest stays or the booking list.', false),
('guest_titles', '["Mr","Mrs","Ms","Miss","Dr","Prof","Rev"]', 'json', 'guests', 'Guest title options', true)
-- NOTE: `value` is intentionally NOT updated here. This seed re-runs on every
-- desktop restart (see hotel-desktop/src-tauri/src/postgres.rs::run_database_setup),
-- so overwriting `value` would revert any user-edited setting back to the default
-- on every restart. New keys are still inserted; existing rows keep their value
-- while metadata (label/category/type/visibility) stays in sync with the seed.
ON CONFLICT (key) DO UPDATE SET
    value_type = EXCLUDED.value_type,
    category = EXCLUDED.category,
    description = EXCLUDED.description,
    is_public = EXCLUDED.is_public,
    updated_at = CURRENT_TIMESTAMP
WHERE system_settings.value_type IS DISTINCT FROM EXCLUDED.value_type
   OR system_settings.category IS DISTINCT FROM EXCLUDED.category
   OR system_settings.description IS DISTINCT FROM EXCLUDED.description
   OR system_settings.is_public IS DISTINCT FROM EXCLUDED.is_public;

-- ============================================================================
-- BOOKING CHANNELS
-- ============================================================================

INSERT INTO booking_channels
    (name, channel_type, default_commission_type, default_commission_value, default_commission_scope, is_active, abbreviation, code, settlement_payment_methods)
VALUES
    ('Direct', 'direct', 'none', 0, 'per_booking', true, NULL, 'direct', NULL),
    ('Walk-in', 'walk_in', 'none', 0, 'per_booking', true, NULL, 'walk_in', NULL),
    ('Phone', 'phone', 'none', 0, 'per_booking', true, NULL, 'phone', NULL),
    ('Direct Website', 'website', 'none', 0, 'per_booking', true, 'DW', 'direct_website', ARRAY['Bank Transfer', 'PayPal']),
    ('Booking.com', 'ota', 'none', 0, 'per_booking', true, 'B.C', 'booking_com', ARRAY['Booking.com']),
    ('Agoda', 'ota', 'none', 0, 'per_booking', true, 'A.C', 'agoda', ARRAY['Agoda.com']),
    ('Traveloka', 'ota', 'none', 0, 'per_booking', true, 'T.C', 'traveloka', ARRAY['Traveloka']),
    ('Expedia', 'ota', 'none', 0, 'per_booking', true, 'E.C', 'expedia', ARRAY['Expedia.com']),
    ('Hotels.com', 'ota', 'none', 0, 'per_booking', true, 'H.C', 'hotels_com', NULL),
    ('Airbnb', 'ota', 'none', 0, 'per_booking', true, 'AB', 'airbnb', NULL),
    ('Trip.com', 'ota', 'none', 0, 'per_booking', true, 'TR', 'trip_com', NULL),
    ('Other OTA', 'ota', 'none', 0, 'per_booking', true, 'OT', 'other_ota', NULL)
ON CONFLICT (name) DO NOTHING;

-- ============================================================================
-- LOYALTY PROGRAM BOOTSTRAP
-- ============================================================================
-- The loyalty module has no CRUD surface for programs, tiers, or program
-- rules: it only ever SELECTs them (modules/loyalty/repository.rs
-- default_tier_id / get_rules) and UPDATEs the single rules row
-- (update_rules ... WHERE id = 1). Without these rows every enrollment fails
-- with "no rows returned by a query that expected to return at least one row"
-- and the whole module is unusable. The values below are the canonical ones
-- carried over from the pre-PostgreSQL seed data.

INSERT INTO loyalty_programs (name, description, points_per_dollar, currency, is_active)
SELECT 'Stay Rewards', 'Default guest loyalty program', 1.0000, 'MYR', true
WHERE NOT EXISTS (SELECT 1 FROM loyalty_programs);

-- One statement per tier, lowest rank first: `LoyaltyRepository::list_rewards`
-- gating compares tier ids directly (`minimum_tier_id <= member.tier_id`), so
-- the generated ids must ascend with the tier rank.
INSERT INTO loyalty_tiers
    (program_id, code, name, sort_order, min_points, min_nights, min_spend, benefits, is_active)
SELECT p.id, 'silver', 'Silver', 1, 0, 0, 0,
       '["Member rates","Points on eligible stays"]'::jsonb, true
FROM (SELECT id FROM loyalty_programs ORDER BY id LIMIT 1) p
WHERE NOT EXISTS (SELECT 1 FROM loyalty_tiers WHERE code = 'silver');

INSERT INTO loyalty_tiers
    (program_id, code, name, sort_order, min_points, min_nights, min_spend, benefits, is_active)
SELECT p.id, 'gold', 'Gold', 2, 5000, 10, 2500,
       '["Priority support","Late checkout when available","Bonus earning"]'::jsonb, true
FROM (SELECT id FROM loyalty_programs ORDER BY id LIMIT 1) p
WHERE NOT EXISTS (SELECT 1 FROM loyalty_tiers WHERE code = 'gold');

INSERT INTO loyalty_tiers
    (program_id, code, name, sort_order, min_points, min_nights, min_spend, benefits, is_active)
SELECT p.id, 'platinum', 'Platinum', 3, 15000, 30, 7500,
       '["Room upgrade priority","Welcome amenity","Highest earning rate"]'::jsonb, true
FROM (SELECT id FROM loyalty_programs ORDER BY id LIMIT 1) p
WHERE NOT EXISTS (SELECT 1 FROM loyalty_tiers WHERE code = 'platinum');

INSERT INTO loyalty_program_rules
    (id, points_per_currency_unit, tier_qualification_metric, point_expiry_months,
     redemption_approval_required, earning_enabled, min_eligible_amount)
VALUES (1, 1, 'points', 24, true, true, 0)
ON CONFLICT (id) DO NOTHING;

DO $$ BEGIN RAISE NOTICE 'Required system configuration loaded'; END $$;

-- Normalize ownership markers for canonical records whose conflict updates do
-- not change the marker.
UPDATE roles r
SET is_system_role = TRUE
WHERE EXISTS (
    SELECT 1
    FROM expected_system_roles expected
    WHERE expected.name = r.name
)
AND r.is_system_role IS DISTINCT FROM TRUE;

UPDATE permissions p
SET is_system_permission = TRUE
WHERE EXISTS (
    SELECT 1
    FROM expected_system_permissions expected
    WHERE expected.name = p.name
)
AND p.is_system_permission IS DISTINCT FROM TRUE;

UPDATE route_access_policies p
SET is_system_policy = TRUE
WHERE EXISTS (
    SELECT 1
    FROM expected_route_access_policies expected
    WHERE expected.route_id = p.route_id
)
AND p.is_system_policy IS DISTINCT FROM TRUE;

-- Quarantine obsolete system-owned records for review. They are intentionally
-- retained so the one important database never loses authorization history.
INSERT INTO app.invalid_data_quarantine (
    source_table,
    source_key,
    invalid_reason,
    original_data
)
SELECT
    'public.permissions',
    p.id::TEXT,
    'Obsolete system seed record',
    to_jsonb(p)
FROM permissions p
WHERE p.is_system_permission IS TRUE
  AND NOT EXISTS (
      SELECT 1
      FROM expected_system_permissions expected
      WHERE expected.name = p.name
  );

-- Obsolete system roles with live assignments are quarantined but preserved.
INSERT INTO app.invalid_data_quarantine (
    source_table,
    source_key,
    invalid_reason,
    original_data
)
SELECT
    'public.roles',
    r.id::TEXT,
    CASE
        WHEN EXISTS (SELECT 1 FROM user_roles ur WHERE ur.role_id = r.id)
            THEN 'Obsolete system seed record retained because users are assigned'
        ELSE 'Obsolete system seed record'
    END,
    to_jsonb(r)
FROM roles r
WHERE r.is_system_role IS TRUE
  AND NOT EXISTS (
      SELECT 1
      FROM expected_system_roles expected
      WHERE expected.name = r.name
  );

-- Retain obsolete route policies as well; the quarantine copy makes them easy
-- to audit and remove later through an explicit operator decision.
INSERT INTO app.invalid_data_quarantine (
    source_table,
    source_key,
    invalid_reason,
    original_data
)
SELECT
    'public.route_access_policies',
    p.route_id,
    'Obsolete system seed record',
    to_jsonb(p)
FROM route_access_policies p
WHERE p.is_system_policy IS TRUE
  AND NOT EXISTS (
      SELECT 1
      FROM expected_route_access_policies expected
      WHERE expected.route_id = p.route_id
  );

-- Guest-portal cancellation defaults must be present before validation.
INSERT INTO system_settings (key, value, value_type, category, description, is_public)
VALUES ('guest_booking_cancellation_enabled', 'false', 'boolean', 'booking',
        'Allow guests to cancel eligible bookings in the guest portal', false)
ON CONFLICT (key) DO NOTHING;

-- Notifications v2: pre-arrival reminder emails (scheduler-driven).
INSERT INTO system_settings (key, value, value_type, category, description, is_public) VALUES
('pre_arrival_reminder_enabled', 'false', 'boolean', 'general',
        'Send guests a pre-arrival reminder email before check-in', false),
('pre_arrival_reminder_hours_before', '48', 'number', 'general',
        'Hours before check-in to send the pre-arrival reminder (2-168)', false)
ON CONFLICT (key) DO NOTHING;

-- Role-based two-factor enrolment policy, read by services::auth on every
-- sign-in. Ships disabled: an empty role list means no account is in scope.
-- Mirrored by patch 0013 for databases installed before it existed. The grace
-- window is dated from require_two_factor_roles' own updated_at, so this row
-- must never be rewritten once a hotel has set it — hence DO NOTHING.
INSERT INTO system_settings (key, value, value_type, category, description, is_public) VALUES
('require_two_factor_roles', '', 'string', 'security',
        'Comma-separated role names whose members must have two-factor authentication enrolled, either an authenticator app or a passkey. Empty disables the requirement.', false),
('require_two_factor_grace_days', '14', 'number', 'security',
        'Days a member of a role listed in require_two_factor_roles may sign in before two-factor enrolment is enforced. 0 enforces immediately.', false)
ON CONFLICT (key) DO NOTHING;

-- PMS operations expansion defaults (Patch 0006).
INSERT INTO system_settings (key, value, value_type, category, description, is_public) VALUES
('night_audit_auto_no_show', 'false', 'boolean', 'operations',
        'Automatically mark pending/confirmed arrivals from prior business days as no_show during night audit', false),
('post_stay_review_email_enabled', 'true', 'boolean', 'communications',
        'Automatically send guests a post-stay review request email after check-out', false),
('sms_provider', 'disabled', 'string', 'communications',
        'Outbound SMS delivery provider (disabled, webhook)', false),
('sms_webhook_url', '', 'string', 'communications',
        'Webhook endpoint URL for outbound SMS delivery when sms_provider is webhook', false)
ON CONFLICT (key) DO NOTHING;

-- Record the seeded value as the default for every setting that does not
-- already carry one. This runs inside the same transaction as the INSERTs, so
-- on a fresh install `value` IS the seeded default. On desktop re-runs the
-- IS NULL guard keeps a previously recorded default even when the hotel has
-- since edited the live value. Changing a key's default later is deliberate
-- work: update this seed and write a patch, exactly like changing the value.
UPDATE system_settings SET default_value = value WHERE default_value IS NULL;

-- This policy is part of the required route-policy set, so it must be present
-- before the integrity checks below.
INSERT INTO route_access_policies (
    route_id, path, nav_label, nav_group, required_permissions, required_roles,
    excluded_roles, nav_permissions, nav_roles, nav_excluded_roles, is_navigation, is_system_policy
)
VALUES (
    'online-inventory', '/online-inventory', 'Online Inventory', 'operations',
    '["rooms:update","rooms:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb,
    '["rooms:update","rooms:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true
)
ON CONFLICT (route_id) DO UPDATE SET
    path = EXCLUDED.path,
    nav_label = EXCLUDED.nav_label,
    nav_group = EXCLUDED.nav_group,
    required_permissions = EXCLUDED.required_permissions,
    nav_permissions = EXCLUDED.nav_permissions,
    is_navigation = EXCLUDED.is_navigation,
    is_system_policy = EXCLUDED.is_system_policy,
    updated_at = CURRENT_TIMESTAMP;

-- Backfill the remaining system route policies. Postgres previously shipped only
-- the five module policies above, so every other accessControlled tab in the
-- frontend (see hotel-web-fe routeRegistry.tsx / canAccessNavigationRoute) was
-- hidden: that function returns false when an accessControlled route has no
-- matching policy. super_admin and manager hold every permission referenced below,
-- so they see all navigation tabs; other roles remain gated per permission.
-- These policies use only permissions that exist in the PostgreSQL seed.
INSERT INTO route_access_policies (
    route_id, path, nav_label, nav_group, required_permissions, required_roles,
    excluded_roles, nav_permissions, nav_roles, nav_excluded_roles, is_navigation, is_system_policy
)
VALUES
    ('timeline', '/timeline', 'Timeline', 'main', '["rooms:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, '["bookings:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('guest-config', '/guest-config', 'Guests', 'main', '["guests:read","guests:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["guests:read","guests:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('bookings', '/bookings', 'Bookings', 'main', '["bookings:read","bookings:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["bookings:read","bookings:manage"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('room-management', '/room-management', 'Rooms', 'main', '["rooms:read","rooms:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["rooms:read","rooms:manage"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('reports', '/reports', 'Reports', 'operations', '["analytics:read","reports:execute"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["analytics:read","reports:execute"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('insights', '/insights', 'Insights', 'operations', '["analytics:read","reports:execute"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["analytics:read","reports:execute"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('revenue', '/revenue', 'Revenue', 'revenue', '["revenue:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, '["navigation_revenue:read","revenue:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('rates', '/rates', 'Rates', 'revenue', '["revenue:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, '["navigation_revenue:read","revenue:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('channels', '/channels', 'Channels', 'revenue', '["channels:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, '["navigation_revenue:read","channels:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('segments', '/segments', 'Segments', 'revenue', '["segments:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, '["navigation_segments:read","segments:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('company-ledger', '/company-ledger', 'Ledger', 'operations', '["ledgers:read","ledgers:create","ledgers:update","ledgers:void","ledgers:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["ledgers:read","ledgers:create","ledgers:update","ledgers:void","ledgers:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('room-config', '/room-config', 'Room Configuration', 'config', '["rooms:update","rooms:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["rooms:update","rooms:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('settings', '/settings', 'Settings', 'config', '["settings:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["settings:read","settings:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('rbac', '/rbac', 'Access Control', 'config', '["roles:read","roles:manage","permissions:manage","users:read","users:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["roles:read","roles:manage","permissions:manage","users:read","users:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('night-audit', '/night-audit', 'Night Audit', 'admin', '["night_audit:read","night_audit:execute"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["night_audit:read","night_audit:execute"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('payment-approvals', '/payment-approvals', 'Payment Approvals', 'admin', '["payments:approve","payments:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["payments:approve","payments:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('audit-log', '/audit-log', 'Audit Log', 'admin', '["audit:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["audit:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('complimentary', '/complimentary', 'Complimentary Nights', 'admin', '["bookings:read","bookings:update"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["bookings:read","bookings:update"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('loyalty', '/loyalty', 'Loyalty', 'admin', '["loyalty:read","loyalty:manage","analytics:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["loyalty:read","loyalty:manage","analytics:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('data-transfer', '/data-transfer', 'Data Transfer', 'admin', '["data_transfer:view"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["data_transfer:view","data_transfer:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('system-health', '/system-health', 'System Health', 'admin', '["settings:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["settings:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('jobs', '/jobs', 'Jobs', 'admin', '["settings:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["settings:manage"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('ekyc-admin', '/ekyc-admin', 'eKYC Admin', 'admin', '["ekyc:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["ekyc:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, true, true),
    ('dashboard', '/', NULL, NULL, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, false, true),
    ('profile', '/profile', NULL, NULL, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, false, true),
    ('help', '/help', NULL, NULL, '[]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, false, true),
    ('ekyc', '/ekyc', NULL, NULL, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, '[]'::jsonb, false, true),
    ('teams', '/teams', 'Teams', 'config', '["teams:read"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["teams:read"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('guest-relations', '/guest-relations', 'Guest Relations', 'operations', '["guests:read","guests:manage"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, '["guests:read","guests:manage"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, true, true),
    ('guest-relations-detail', '/guest-relations/guests/$guestId', NULL, NULL, '["guests:read","guests:manage"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, false, true),
    ('guest-relations-follow-ups', '/guest-relations/follow-ups', NULL, NULL, '["guests:read","guests:manage"]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, '[]'::jsonb, '[]'::jsonb, '["guest"]'::jsonb, false, true)
ON CONFLICT (route_id) DO UPDATE SET
    path = EXCLUDED.path,
    nav_label = EXCLUDED.nav_label,
    nav_group = EXCLUDED.nav_group,
    required_permissions = EXCLUDED.required_permissions,
    required_roles = EXCLUDED.required_roles,
    excluded_roles = EXCLUDED.excluded_roles,
    nav_permissions = EXCLUDED.nav_permissions,
    nav_roles = EXCLUDED.nav_roles,
    nav_excluded_roles = EXCLUDED.nav_excluded_roles,
    is_navigation = EXCLUDED.is_navigation,
    is_system_policy = EXCLUDED.is_system_policy,
    updated_at = CURRENT_TIMESTAMP;

-- Final integrity checks.
DO $$
DECLARE
    invalid_count INTEGER;
    missing_seed_count INTEGER;
    missing_seed_detail TEXT;
    unknown_route_permission_count INTEGER;
    unknown_route_role_count INTEGER;
    obsolete_assigned_role_count INTEGER;
BEGIN
    SELECT COUNT(*)
    INTO invalid_count
    FROM (
        SELECT 'roles' AS source_name
        FROM roles r
        WHERE r.is_system_role IS TRUE
          AND (
              r.name !~ '^[a-z][a-z0-9_]*$'
              OR length(trim(r.display_name)) = 0
              OR r.priority < 0
          )
        UNION ALL
        SELECT 'permissions' AS source_name
        FROM permissions p
        WHERE p.is_system_permission IS TRUE
          AND (
              p.name !~ '^[a-z][a-z0-9_]*:[a-z][a-z0-9_]*$'
              OR length(trim(p.resource)) = 0
              OR p.action NOT IN (
                  'create', 'read', 'update', 'delete', 'manage', 'execute', 'void', 'refund',
                  'write', 'verify', 'review', 'assign', 'approve', 'reject', 'escalate',
                  'override', 'export', 'download', 'reveal', 'request_resubmission',
                  'view_provider_raw', 'manage_reason_codes', 'manage_risk_rules',
                  'compose', 'send', 'view', 'import', 'import_sensitive',
                  'export_sensitive', 'restore'
              )
          )
        UNION ALL
        SELECT 'route_access_policies' AS source_name
        FROM route_access_policies p
        WHERE p.is_system_policy IS TRUE
          AND (
              p.route_id !~ '^[a-z][a-z0-9_-]*$'
              OR length(trim(p.path)) = 0
              OR jsonb_typeof(p.required_permissions) IS DISTINCT FROM 'array'
              OR jsonb_typeof(p.required_roles) IS DISTINCT FROM 'array'
              OR jsonb_typeof(p.excluded_roles) IS DISTINCT FROM 'array'
              OR jsonb_typeof(p.nav_permissions) IS DISTINCT FROM 'array'
              OR jsonb_typeof(p.nav_roles) IS DISTINCT FROM 'array'
              OR jsonb_typeof(p.nav_excluded_roles) IS DISTINCT FROM 'array'
          )
    ) invalid_records;

    IF invalid_count > 0 THEN
        RAISE EXCEPTION
            'Database bootstrap validation failed: % invalid system-owned records remain',
            invalid_count;
    END IF;

    SELECT COUNT(*)
    INTO missing_seed_count
    FROM (
        SELECT 'role:' || expected.name AS seed_key
        FROM expected_system_roles expected
        WHERE NOT EXISTS (SELECT 1 FROM roles actual WHERE actual.name = expected.name)
        UNION ALL
        SELECT 'permission:' || expected.name AS seed_key
        FROM expected_system_permissions expected
        WHERE NOT EXISTS (SELECT 1 FROM permissions actual WHERE actual.name = expected.name)
        UNION ALL
        SELECT 'setting:' || expected.key AS seed_key
        FROM expected_system_settings expected
        WHERE NOT EXISTS (SELECT 1 FROM system_settings actual WHERE actual.key = expected.key)
        UNION ALL
        SELECT 'route_policy:' || expected.route_id AS seed_key
        FROM expected_route_access_policies expected
        WHERE NOT EXISTS (SELECT 1 FROM route_access_policies actual WHERE actual.route_id = expected.route_id)
    ) missing_seed_records;

    -- This count was computed and then discarded for the whole life of the V1
    -- seed, while its three siblings below all raised. That is how three
    -- permissions gating live endpoints (audit:export, loyalty:read,
    -- loyalty:manage) shipped absent -- their routes returned 403 to every
    -- role including super_admin, and nothing anywhere reported it. Arming the
    -- guard is the actual fix; seeding those three is just today's instance.
    IF missing_seed_count > 0 THEN
        SELECT string_agg(seed_key, ', ' ORDER BY seed_key)
        INTO missing_seed_detail
        FROM (
            SELECT 'role:' || expected.name AS seed_key
            FROM expected_system_roles expected
            WHERE NOT EXISTS (SELECT 1 FROM roles actual WHERE actual.name = expected.name)
            UNION ALL
            SELECT 'permission:' || expected.name
            FROM expected_system_permissions expected
            WHERE NOT EXISTS (SELECT 1 FROM permissions actual WHERE actual.name = expected.name)
            UNION ALL
            SELECT 'setting:' || expected.key
            FROM expected_system_settings expected
            WHERE NOT EXISTS (SELECT 1 FROM system_settings actual WHERE actual.key = expected.key)
            UNION ALL
            SELECT 'route_policy:' || expected.route_id
            FROM expected_route_access_policies expected
            WHERE NOT EXISTS (SELECT 1 FROM route_access_policies actual WHERE actual.route_id = expected.route_id)
        ) missing_seed_records;

        RAISE EXCEPTION
            'Database bootstrap validation failed: % expected system record(s) were never seeded: %',
            missing_seed_count, missing_seed_detail;
    END IF;

    -- Some route policies and permissions are intentionally feature-optional;
    -- validate their references when present, but do not reject a V1 install
    -- merely because that feature is not enabled in this deployment.

    SELECT COUNT(*)
    INTO unknown_route_permission_count
    FROM route_access_policies policy
    CROSS JOIN LATERAL jsonb_array_elements_text(policy.required_permissions || policy.nav_permissions) route_permission(permission_name)
    LEFT JOIN permissions permission ON permission.name = route_permission.permission_name
    WHERE policy.is_system_policy IS TRUE
      AND permission.id IS NULL;

    IF unknown_route_permission_count > 0 THEN
        RAISE EXCEPTION
            'Database bootstrap validation failed: % route policy permission references are unknown',
            unknown_route_permission_count;
    END IF;

    SELECT COUNT(*)
    INTO unknown_route_role_count
    FROM route_access_policies policy
    CROSS JOIN LATERAL jsonb_array_elements_text(
        policy.required_roles
        || policy.excluded_roles
        || policy.nav_roles
        || policy.nav_excluded_roles
    ) route_role(role_name)
    LEFT JOIN roles role_record ON role_record.name = route_role.role_name
    WHERE policy.is_system_policy IS TRUE
      AND role_record.id IS NULL;

    IF unknown_route_role_count > 0 THEN
        RAISE EXCEPTION
            'Database bootstrap validation failed: % route policy role references are unknown',
            unknown_route_role_count;
    END IF;

    SELECT COUNT(*)
    INTO obsolete_assigned_role_count
    FROM roles r
    WHERE r.is_system_role IS TRUE
      AND NOT EXISTS (
          SELECT 1
          FROM expected_system_roles expected
          WHERE expected.name = r.name
      )
      AND EXISTS (
          SELECT 1
          FROM user_roles ur
          WHERE ur.role_id = r.id
      );

    IF obsolete_assigned_role_count > 0 THEN
        RAISE NOTICE
            'Database bootstrap retained % obsolete system role(s) because users are assigned; review app.invalid_data_quarantine',
            obsolete_assigned_role_count;
    END IF;
END;
$$;


-- ============================================================================
-- FRESH-INSTALL BOOTSTRAP DATA
-- ============================================================================
CREATE TEMP TABLE v1_seed_state (
    seed_accounts boolean NOT NULL,
    seed_property boolean NOT NULL
) ON COMMIT DROP;

INSERT INTO v1_seed_state (seed_accounts, seed_property)
SELECT
    NOT EXISTS (SELECT 1 FROM users),
    NOT EXISTS (
        SELECT 1 FROM room_types
        UNION ALL SELECT 1 FROM rooms
        UNION ALL SELECT 1 FROM rate_plans
        UNION ALL SELECT 1 FROM room_rates
    );

-- Seeded accounts use a non-recoverable placeholder password hash. Set the
-- initial password explicitly with the backend fix_password helper.
INSERT INTO users (
    id, username, email, password_hash, full_name, is_active, is_verified,
    is_super_admin, created_at, updated_at
)
OVERRIDING SYSTEM VALUE
SELECT
    1000, 'admin', 'admin@hotel.com',
    '$2b$12$Fq3zPzZ.mr/wuYrbUPUItOqoC9YvsFfW.mcq4B6U5e3nWsPr4JQdK',
    'System Administrator', true, true, true, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP
WHERE (SELECT seed_accounts FROM v1_seed_state)
ON CONFLICT (username) DO NOTHING;

SELECT setval('users_id_seq', GREATEST((SELECT COALESCE(MAX(id), 1000) FROM users), 1000) + 1, false)
WHERE (SELECT seed_accounts FROM v1_seed_state);

INSERT INTO users (
    username, email, password_hash, full_name, is_active, is_verified,
    is_super_admin, created_at
)
SELECT
    'superadmin', 'superadmin@hotel.local',
    '$2b$12$Fq3zPzZ.mr/wuYrbUPUItOqoC9YvsFfW.mcq4B6U5e3nWsPr4JQdK',
    'Super Administrator', true, true, true, CURRENT_TIMESTAMP
WHERE (SELECT seed_accounts FROM v1_seed_state)
ON CONFLICT (username) DO NOTHING;

INSERT INTO user_roles (user_id, role_id)
SELECT u.id, r.id FROM users u JOIN roles r ON r.name IN ('admin', 'super_admin')
WHERE u.username = 'admin'
  AND (SELECT seed_accounts FROM v1_seed_state)
ON CONFLICT DO NOTHING;

INSERT INTO user_roles (user_id, role_id)
SELECT u.id, r.id FROM users u JOIN roles r ON r.name = 'super_admin'
WHERE u.username = 'superadmin'
  AND (SELECT seed_accounts FROM v1_seed_state)
ON CONFLICT DO NOTHING;

\echo '[seed] Initial room types, rooms & rate plans...';
-- ============================================================================
-- SEED 03: ROOM TYPES, ROOMS & RATE PLANS
-- ============================================================================
-- Description: Room inventory and pricing configuration
-- ============================================================================

-- ============================================================================
-- ROOM TYPES
-- ============================================================================

-- Room types are user-editable business data, not a system invariant. Seed the
-- sample catalog only on a fresh database (empty table). On an existing install
-- we must never re-insert (the name/code unique constraints would collide with
-- renamed/recoded types) nor UPDATE (that would clobber the operator's own
-- pricing/occupancy/names). See the bootstrap validation note below.
DO $$
BEGIN
    IF (SELECT seed_property FROM v1_seed_state) THEN
        INSERT INTO room_types (name, code, description, max_occupancy, base_price, size_sqm, bed_type, bed_count, allows_extra_bed, max_extra_beds, extra_bed_charge, sort_order)
        VALUES
            ('Standard Room', 'STD', 'Comfortable room with essential amenities', 2, 150.00, 25.0, 'Queen', 1, false, 0, 0.00, 1),
            ('Deluxe Room', 'DLX', 'Spacious room with premium amenities', 3, 250.00, 35.0, 'King', 1, true, 1, 50.00, 2),
            ('Suite', 'STE', 'Luxury suite with separate living area', 4, 450.00, 55.0, 'King', 1, true, 2, 75.00, 3),
            ('Family Room', 'FAM', 'Large room perfect for families with children', 6, 350.00, 45.0, 'Queen', 2, true, 2, 40.00, 4);
    END IF;
END $$;

-- System-managed, non-public voucher issued automatically when a guest portal
-- account is activated. It can only be redeemed against the Deluxe room type.
DO $$
DECLARE
    welcome_promotion_id BIGINT;
    deluxe_room_type_id BIGINT;
    admin_user_id BIGINT;
BEGIN
    IF (SELECT seed_property FROM v1_seed_state) THEN
        -- The seeded administrator is not id 1; resolve it by username so the
        -- promotion audit columns satisfy promotions_created_by_fkey.
        SELECT id INTO admin_user_id FROM users WHERE username = 'admin';

        INSERT INTO promotions (
            slug, name, description, terms, status, promotion_kind, discount_type,
            discount_value, currency, min_nights, min_subtotal, per_guest_limit,
            is_public, is_cancellable, created_by, updated_by
        ) VALUES (
            'welcome-deluxe-10', 'Welcome Deluxe 10%',
            'A one-time welcome voucher for 10% off a Deluxe Room.',
            'Valid for one eligible Deluxe Room booking. One voucher per guest.',
            'published', 'voucher', 'percentage', 10.00, 'MYR', 1, 0, 1,
            false, true, admin_user_id, admin_user_id
        ) ON CONFLICT (slug) DO NOTHING;

        SELECT id INTO welcome_promotion_id FROM promotions WHERE slug = 'welcome-deluxe-10';
        SELECT id INTO deluxe_room_type_id FROM room_types WHERE code = 'DLX';
        IF welcome_promotion_id IS NOT NULL AND deluxe_room_type_id IS NOT NULL THEN
            INSERT INTO promotion_room_types (promotion_id, room_type_id)
            VALUES (welcome_promotion_id, deluxe_room_type_id)
            ON CONFLICT DO NOTHING;
        END IF;
    END IF;
END $$;

-- ============================================================================
-- ROOMS - 16 rooms across 4 floors
-- ============================================================================

-- Sample rooms are user-editable business data, not a system invariant. Seed the
-- sample catalog only on a fresh database (no rooms yet). On an existing install
-- the operator already manages their own rooms, and their room_types may use
-- different codes (e.g. a restored backup), so re-seeding here must be skipped.
-- Each insert JOINs room_types (instead of a scalar subquery) so a missing code
-- yields zero rows rather than a NULL room_type_id that violates NOT NULL and
-- aborts the whole bootstrap transaction.
DO $$
BEGIN
    IF (SELECT seed_property FROM v1_seed_state) THEN
        -- Floor 1: Standard Rooms (101-105)
        INSERT INTO rooms (room_number, room_type_id, floor, status)
        SELECT '10' || ROW_NUMBER() OVER(), rt.id, 1, 'available'
        FROM generate_series(1, 5)
        CROSS JOIN (SELECT id FROM room_types WHERE code = 'STD' LIMIT 1) rt
        ON CONFLICT (room_number) DO NOTHING;

        -- Floor 2: Deluxe Rooms (201-205)
        INSERT INTO rooms (room_number, room_type_id, floor, status)
        SELECT '20' || ROW_NUMBER() OVER(), rt.id, 2, 'available'
        FROM generate_series(1, 5)
        CROSS JOIN (SELECT id FROM room_types WHERE code = 'DLX' LIMIT 1) rt
        ON CONFLICT (room_number) DO NOTHING;

        -- Floor 3: Suites (301-303)
        INSERT INTO rooms (room_number, room_type_id, floor, status)
        SELECT '30' || ROW_NUMBER() OVER(), rt.id, 3, 'available'
        FROM generate_series(1, 3)
        CROSS JOIN (SELECT id FROM room_types WHERE code = 'STE' LIMIT 1) rt
        ON CONFLICT (room_number) DO NOTHING;

        -- Floor 4: Family Rooms (401-403)
        INSERT INTO rooms (room_number, room_type_id, floor, status)
        SELECT '40' || ROW_NUMBER() OVER(), rt.id, 4, 'available'
        FROM generate_series(1, 3)
        CROSS JOIN (SELECT id FROM room_types WHERE code = 'FAM' LIMIT 1) rt
        ON CONFLICT (room_number) DO NOTHING;
    END IF;
END $$;

-- ============================================================================
-- RATE PLANS
-- ============================================================================

-- Rate plans and room rates are deliberately not seeded. Public online pricing
-- resolves room_types base/weekday/weekend rates directly (plus explicit
-- online-inventory custom prices); seeded promo plans were anchored to base
-- prices that never matched the catalogue and silently raised guest quotes.
-- Complimentary nights are member free-night credit redemptions, not a
-- sellable rate. Rate plans remain available for staff to create deliberately.

DO $$
BEGIN
    IF (SELECT seed_property FROM v1_seed_state) THEN
        RAISE NOTICE 'Rooms loaded: 4 room types, 16 rooms (no seeded rate plans)';
    ELSE
        RAISE NOTICE 'Existing property catalogue preserved; sample rooms and rates were not loaded';
    END IF;
END $$;


-- Loyalty-only July offer. It remains private to the rewards catalogue so
-- guests must redeem points before the voucher is issued.
INSERT INTO promotions (
    slug, name, description, terms, status, promotion_kind, discount_type,
    discount_value, currency, claim_starts_at, claim_ends_at, stay_starts_on,
    stay_ends_on, min_nights, min_subtotal, per_guest_limit, is_public,
    is_cancellable, created_by, updated_by
)
SELECT
    'july-deluxe-20-loyalty', 'July Deluxe Room 20% Voucher',
    'Redeem 2,000 loyalty points for 20% off one eligible Deluxe Room booking.',
    'One voucher per guest. Claim and stay dates must be in July 2026. Valid only for Deluxe Rooms.',
    'published', 'voucher', 'percentage', 20.00, 'MYR',
    '2026-07-01 00:00:00+00', '2026-07-31 23:59:59+00', '2026-07-01', '2026-07-31',
    1, 0, 1, false, true, u.id, u.id
FROM users u
WHERE u.username = 'admin'
ON CONFLICT (slug) DO NOTHING;

INSERT INTO promotion_room_types (promotion_id, room_type_id)
SELECT p.id, rt.id
FROM promotions p
JOIN room_types rt ON rt.code = 'DLX'
WHERE p.slug = 'july-deluxe-20-loyalty'
ON CONFLICT DO NOTHING;

INSERT INTO loyalty_rewards (
    name, description, category, points_cost, requires_approval, is_active,
    valid_from, valid_to, terms_conditions
)
SELECT
    'July Deluxe Room 20% Voucher',
    'Redeem 2,000 points for a voucher worth 20% off a Deluxe Room.',
    'discount', 2000, false, true, '2026-07-01', '2026-07-31',
    'The voucher is issued immediately, may be used once, and is valid only for a Deluxe Room stay in July 2026.'
WHERE NOT EXISTS (
    SELECT 1 FROM loyalty_rewards WHERE name = 'July Deluxe Room 20% Voucher'
);

-- Fresh-property validation. Rate plans are deliberately not part of the
-- invariant: none are seeded (see the RATE PLANS block above), so asserting a
-- seeded count would fail every fresh bootstrap.
DO $$
BEGIN
    IF (SELECT seed_property FROM v1_seed_state)
       AND ((SELECT COUNT(*) FROM room_types) < 4
            OR (SELECT COUNT(*) FROM rooms) < 16) THEN
        RAISE EXCEPTION 'fresh V1 property bootstrap did not create its required records';
    END IF;
END;
$$;

INSERT INTO audit_logs (user_id, action, resource_type, details)
SELECT u.id, 'system.seed', 'system',
       jsonb_build_object('message', 'V1 bootstrap data loaded', 'timestamp', CURRENT_TIMESTAMP)
FROM users u
WHERE u.username = 'admin'
  AND NOT EXISTS (
      SELECT 1 FROM audit_logs
      WHERE action = 'system.seed' AND resource_type = 'system'
  );

-- ============================================================================
-- ROOM STATUS TRANSITIONS
-- ============================================================================
INSERT INTO public.room_status_transitions (from_status, to_status, is_allowed) VALUES
    ('available', 'occupied', true), ('available', 'reserved', true),
    ('available', 'reserved_dirty', true), ('available', 'cleaning', true),
    ('available', 'dirty', true), ('available', 'maintenance', true),
    ('available', 'out_of_order', true),
    ('occupied', 'available', true), ('occupied', 'dirty', true),
    ('occupied', 'maintenance', true), ('occupied', 'out_of_order', true),
    ('occupied', 'reserved', true), ('occupied', 'reserved_dirty', true),
    ('reserved', 'occupied', true), ('reserved', 'available', true),
    ('reserved', 'dirty', true), ('reserved', 'reserved_dirty', true),
    ('reserved', 'cleaning', true), ('reserved', 'maintenance', true),
    ('reserved', 'out_of_order', true),
    ('dirty', 'available', true), ('dirty', 'cleaning', true),
    ('dirty', 'maintenance', true), ('dirty', 'out_of_order', true),
    ('dirty', 'reserved', true), ('dirty', 'reserved_dirty', true),
    ('dirty', 'occupied', true),
    ('cleaning', 'available', true), ('cleaning', 'dirty', true),
    ('cleaning', 'reserved', true), ('cleaning', 'reserved_dirty', true),
    ('cleaning', 'maintenance', true), ('cleaning', 'out_of_order', true),
    ('reserved_dirty', 'reserved', true), ('reserved_dirty', 'dirty', true),
    ('reserved_dirty', 'cleaning', true), ('reserved_dirty', 'maintenance', true),
    ('reserved_dirty', 'out_of_order', true), ('reserved_dirty', 'available', true),
    ('reserved_dirty', 'occupied', true),
    ('maintenance', 'available', true), ('maintenance', 'dirty', true),
    ('maintenance', 'reserved', true), ('maintenance', 'reserved_dirty', true),
    ('maintenance', 'out_of_order', true),
    ('out_of_order', 'available', true), ('out_of_order', 'maintenance', true),
    ('out_of_order', 'dirty', true), ('out_of_order', 'reserved', true),
    ('out_of_order', 'reserved_dirty', true)
ON CONFLICT (from_status, to_status) DO UPDATE SET is_allowed = EXCLUDED.is_allowed;

-- ============================================================================
-- STARTER TEAMS
-- ============================================================================
-- Three obvious hotel departments so the Teams page is not empty on first run.
-- These are sample data, not bootstrap data: nothing reads them with fetch_one
-- and an empty teams table is a valid state, so they live here rather than in
-- seed.sql. `created_by` resolves the admin by username -- the seeded admin is
-- id 1000, and hardcoding an id here has broken this file before.
INSERT INTO teams (code, name, description, created_by, updated_by)
SELECT v.code, v.name, v.description, u.id, u.id
FROM (VALUES
    ('front_desk',  'Front Desk',  'Reception, check-in/out and guest relations'),
    ('housekeeping','Housekeeping','Room cleaning, turndown and laundry'),
    ('maintenance', 'Maintenance', 'Engineering, repairs and preventive upkeep')
) AS v(code, name, description)
LEFT JOIN users u ON u.username = 'admin'
ON CONFLICT DO NOTHING;

-- ============================================================================
-- eKYC REASON CODES (Reference Lookup)
-- ============================================================================
INSERT INTO public.ekyc_reason_codes (
    code, label, category, requires_details, customer_message_template, is_active
) VALUES
    ('blurry_document', 'Blurry or unreadable ID document', 'document', false, 'Your ID photo was too blurry to verify clearly. Please upload a sharp, well-lit photo of your document.', true),
    ('expired_document', 'Expired identification document', 'document', false, 'The identification document provided appears to be expired. Please submit a valid, unexpired ID or passport.', true),
    ('incomplete_document', 'Cropped or partially obscured document', 'document', false, 'Part of your ID document was cut off or covered. Please upload the full document with all four corners visible.', true),
    ('tampered_document', 'Suspected document alteration or forgery', 'document', true, 'We could not verify the authenticity of your submitted document. Please contact hotel support.', true),
    ('selfie_mismatch', 'Selfie does not match ID portrait', 'biometric', false, 'Your selfie did not clearly match your ID portrait. Please take a fresh, front-facing selfie in good lighting.', true),
    ('name_mismatch', 'Submitted details do not match ID', 'identity', true, 'The personal details entered do not match your identification document. Please review and resubmit.', true),
    ('high_risk_escalation', 'High-risk profile requires senior review', 'risk', true, 'Your verification requires additional manual review by our compliance team.', true),
    ('other_requires_details', 'Other reason (specify details)', 'other', true, 'Additional information is required to complete your identity verification. Please see reviewer notes.', true)
ON CONFLICT (code) DO NOTHING;

-- ============================================================================
-- MASTER CODE SETUP (ADR 018 Phase 1)
-- ============================================================================
INSERT INTO public.code_groups (
    group_code, name, description, parent_group_code, is_public, is_system, allow_custom_items
) VALUES
    ('RATE_CODE', 'Rate Codes', 'Rate plan classification codes', NULL, false, true, true),
    ('MARKET_CODE', 'Market Codes', 'Booking market segment codes', NULL, false, true, true),
    ('PAYMENT_METHOD', 'Payment Methods', 'Accepted tender and payment methods', NULL, true, true, true),
    ('GUEST_TITLE', 'Guest Titles', 'Guest honorific titles', NULL, true, true, true),
    ('SUPPORT_CATEGORY', 'Support Categories', 'Guest support conversation categories', NULL, true, true, true),
    ('DEPARTMENT_CODE', 'Department Codes', 'Folio and POS posting departments', NULL, false, true, true),
    ('TRANSACTION_CODE', 'Transaction Codes', 'Folio charge and settlement codes linked to a department', 'DEPARTMENT_CODE', false, true, true),
    ('EXPENSE_TYPE', 'Expense Types', 'City ledger and folio expense categories', NULL, false, false, true),
    ('CANCELLATION_REASON', 'Cancellation Reasons', 'Structured booking void and cancellation reasons', NULL, false, false, true),
    ('COMPLIMENTARY_REASON', 'Complimentary Reasons', 'Complimentary stay authorization reasons', NULL, false, false, true),
    ('VOID_REASON', 'Void Reasons', 'Ledger and invoice void reasons', NULL, false, false, true),
    ('HOUSEKEEPING_TASK_TYPE', 'Housekeeping Task Types', 'Housekeeping board task classifications', NULL, false, true, true),
    ('MAINTENANCE_CATEGORY', 'Maintenance Categories', 'Maintenance work order categories', NULL, false, false, true),
    ('SERVICE_CATEGORY', 'Service Categories', 'Guest add-on service categories', NULL, true, false, true),
    ('AMENITY_CATEGORY', 'Amenity Categories', 'Room and property amenity categories', NULL, true, false, true),
    ('ROOM_VIEW_TYPE', 'Room View Types', 'Room view classifications', NULL, true, false, true),
    ('BED_TYPE', 'Bed Types', 'Room bed configuration types', NULL, true, false, true),
    ('VIP_LEVEL', 'VIP Levels', 'Guest VIP recognition tiers', NULL, false, false, true),
    ('NATIONALITY', 'Nationalities', 'Guest country and nationality codes', NULL, true, false, true)
ON CONFLICT (group_code) DO NOTHING;

INSERT INTO public.code_items (
    group_code, code, label, labels, sort_order, is_system, is_default, is_active, metadata
) VALUES
    -- RATE_CODE
    ('RATE_CODE', 'RACK', 'Rack Rate', '{"en":"Rack Rate"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('RATE_CODE', 'OVR', 'Override Rate', '{"en":"Override Rate"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'CORP', 'Corporate Rate', '{"en":"Corporate Rate"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'GOVT', 'Government Rate', '{"en":"Government Rate"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'WKII', 'Walk-In Rate', '{"en":"Walk-In Rate"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'PKG', 'Package Rate', '{"en":"Package Rate"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'GRP', 'Group Rate', '{"en":"Group Rate"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'AAA', 'AAA / Member Rate', '{"en":"AAA / Member Rate"}'::jsonb, 80, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'PROMO', 'Promotional Rate', '{"en":"Promotional Rate"}'::jsonb, 90, true, false, true, '{}'::jsonb),
    -- MARKET_CODE
    ('MARKET_CODE', 'WKII', 'Walk-In', '{"en":"Walk-In"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('MARKET_CODE', 'CORP', 'Corporate', '{"en":"Corporate"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'GOVT', 'Government', '{"en":"Government"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'OTA', 'Online Travel Agency', '{"en":"Online Travel Agency"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'DIRECT', 'Direct Booking', '{"en":"Direct Booking"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'GROUP', 'Group', '{"en":"Group"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'EVENTS', 'Events & Conferences', '{"en":"Events & Conferences"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'LEISURE', 'Leisure', '{"en":"Leisure"}'::jsonb, 80, true, false, true, '{}'::jsonb),
    -- PAYMENT_METHOD
    ('PAYMENT_METHOD', 'Cash', 'Cash', '{"en":"Cash"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Visa Card', 'Visa Card', '{"en":"Visa Card"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Master Card', 'Master Card', '{"en":"Master Card"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Debit Card', 'Debit Card', '{"en":"Debit Card"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Sarawak Pay', 'Sarawak Pay', '{"en":"Sarawak Pay"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'American Express', 'American Express', '{"en":"American Express"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Bank Transfer', 'Bank Transfer', '{"en":"Bank Transfer"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'E-Wallet', 'E-Wallet', '{"en":"E-Wallet"}'::jsonb, 80, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Other', 'Other', '{"en":"Other"}'::jsonb, 90, true, false, true, '{}'::jsonb),
    -- GUEST_TITLE
    ('GUEST_TITLE', 'Mr', 'Mr', '{"en":"Mr"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Mrs', 'Mrs', '{"en":"Mrs"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Ms', 'Ms', '{"en":"Ms"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Miss', 'Miss', '{"en":"Miss"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Dr', 'Dr', '{"en":"Dr"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Prof', 'Prof', '{"en":"Prof"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Rev', 'Rev', '{"en":"Rev"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    -- SUPPORT_CATEGORY
    ('SUPPORT_CATEGORY', 'booking', 'Booking', '{"en":"Booking"}'::jsonb, 10, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'stay', 'Stay', '{"en":"Stay"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'billing', 'Billing', '{"en":"Billing"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'loyalty', 'Loyalty', '{"en":"Loyalty"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'technical', 'Technical', '{"en":"Technical"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'service_request', 'Service Request', '{"en":"Service Request"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'complaint', 'Complaint', '{"en":"Complaint"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'other', 'Other', '{"en":"Other"}'::jsonb, 80, true, true, true, '{}'::jsonb),
    -- DEPARTMENT_CODE
    ('DEPARTMENT_CODE', 'ROOM', 'Room Revenue', '{"en":"Room Revenue"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('DEPARTMENT_CODE', 'TAX', 'Taxes & Levies', '{"en":"Taxes & Levies"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('DEPARTMENT_CODE', 'FNB', 'Food & Beverage', '{"en":"Food & Beverage"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('DEPARTMENT_CODE', 'MISC', 'Miscellaneous Charges', '{"en":"Miscellaneous Charges"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('DEPARTMENT_CODE', 'PAY', 'Payments & Settlements', '{"en":"Payments & Settlements"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    -- EXPENSE_TYPE
    ('EXPENSE_TYPE', 'accommodation', 'Accommodation', '{"en":"Accommodation"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'dining', 'Dining', '{"en":"Dining"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'laundry', 'Laundry', '{"en":"Laundry"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'transport', 'Transport', '{"en":"Transport"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'conference', 'Conference & Banquets', '{"en":"Conference & Banquets"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'incidentals', 'Incidentals', '{"en":"Incidentals"}'::jsonb, 60, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'other', 'Other', '{"en":"Other"}'::jsonb, 70, false, false, true, '{}'::jsonb),
    -- CANCELLATION_REASON
    ('CANCELLATION_REASON', 'guest_request', 'Guest Request', '{"en":"Guest Request"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'change_of_plans', 'Change of Plans', '{"en":"Change of Plans"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'payment_expired', 'Payment Expired', '{"en":"Payment Expired"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'no_show', 'No-Show', '{"en":"No-Show"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'duplicate_booking', 'Duplicate Booking', '{"en":"Duplicate Booking"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'weather_disruption', 'Weather Disruption', '{"en":"Weather Disruption"}'::jsonb, 60, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'other', 'Other', '{"en":"Other"}'::jsonb, 70, false, false, true, '{}'::jsonb),
    -- COMPLIMENTARY_REASON
    ('COMPLIMENTARY_REASON', 'vip_courtesy', 'VIP Courtesy', '{"en":"VIP Courtesy"}'::jsonb, 10, false, false, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'service_recovery', 'Service Recovery', '{"en":"Service Recovery"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'management_approval', 'Management Approval', '{"en":"Management Approval"}'::jsonb, 30, false, true, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'loyalty_reward', 'Loyalty Reward', '{"en":"Loyalty Reward"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'fam_trip', 'FAM / Trade Trip', '{"en":"FAM / Trade Trip"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'other', 'Other', '{"en":"Other"}'::jsonb, 60, false, false, true, '{}'::jsonb),
    -- VOID_REASON
    ('VOID_REASON', 'data_entry_error', 'Data Entry Error', '{"en":"Data Entry Error"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('VOID_REASON', 'duplicate_posting', 'Duplicate Posting', '{"en":"Duplicate Posting"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('VOID_REASON', 'guest_dispute', 'Guest Dispute', '{"en":"Guest Dispute"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('VOID_REASON', 'adjustment', 'Billing Adjustment', '{"en":"Billing Adjustment"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('VOID_REASON', 'other', 'Other', '{"en":"Other"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    -- HOUSEKEEPING_TASK_TYPE
    ('HOUSEKEEPING_TASK_TYPE', 'cleaning', 'Standard Cleaning', '{"en":"Standard Cleaning"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('HOUSEKEEPING_TASK_TYPE', 'turndown', 'Turndown Service', '{"en":"Turndown Service"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('HOUSEKEEPING_TASK_TYPE', 'deep_clean', 'Deep Clean', '{"en":"Deep Clean"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('HOUSEKEEPING_TASK_TYPE', 'inspection', 'Room Inspection', '{"en":"Room Inspection"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    -- MAINTENANCE_CATEGORY
    ('MAINTENANCE_CATEGORY', 'plumbing', 'Plumbing', '{"en":"Plumbing"}'::jsonb, 10, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'electrical', 'Electrical', '{"en":"Electrical"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'hvac', 'HVAC & Cooling', '{"en":"HVAC & Cooling"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'carpentry', 'Carpentry & Fixtures', '{"en":"Carpentry & Fixtures"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'it', 'IT & Connectivity', '{"en":"IT & Connectivity"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'general', 'General Repair', '{"en":"General Repair"}'::jsonb, 60, false, true, true, '{}'::jsonb),
    -- SERVICE_CATEGORY
    ('SERVICE_CATEGORY', 'dining', 'Dining', '{"en":"Dining"}'::jsonb, 10, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'spa', 'Spa & Wellness', '{"en":"Spa & Wellness"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'transport', 'Transport & Transfers', '{"en":"Transport & Transfers"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'laundry', 'Laundry', '{"en":"Laundry"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'extra_bed', 'Extra Bed', '{"en":"Extra Bed"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'other', 'Other', '{"en":"Other"}'::jsonb, 60, false, true, true, '{}'::jsonb),
    -- AMENITY_CATEGORY
    ('AMENITY_CATEGORY', 'room', 'Room Furnishings', '{"en":"Room Furnishings"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('AMENITY_CATEGORY', 'bathroom', 'Bathroom', '{"en":"Bathroom"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('AMENITY_CATEGORY', 'entertainment', 'Entertainment', '{"en":"Entertainment"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('AMENITY_CATEGORY', 'connectivity', 'Connectivity', '{"en":"Connectivity"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('AMENITY_CATEGORY', 'accessibility', 'Accessibility', '{"en":"Accessibility"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    -- ROOM_VIEW_TYPE
    ('ROOM_VIEW_TYPE', 'city', 'City View', '{"en":"City View"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('ROOM_VIEW_TYPE', 'sea', 'Sea View', '{"en":"Sea View"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('ROOM_VIEW_TYPE', 'garden', 'Garden View', '{"en":"Garden View"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('ROOM_VIEW_TYPE', 'pool', 'Pool View', '{"en":"Pool View"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('ROOM_VIEW_TYPE', 'courtyard', 'Courtyard View', '{"en":"Courtyard View"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    -- BED_TYPE
    ('BED_TYPE', 'single', 'Single', '{"en":"Single"}'::jsonb, 10, false, false, true, '{}'::jsonb),
    ('BED_TYPE', 'twin', 'Twin', '{"en":"Twin"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('BED_TYPE', 'queen', 'Queen', '{"en":"Queen"}'::jsonb, 30, false, true, true, '{}'::jsonb),
    ('BED_TYPE', 'king', 'King', '{"en":"King"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('BED_TYPE', 'suite', 'Suite Configuration', '{"en":"Suite Configuration"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    -- VIP_LEVEL
    ('VIP_LEVEL', 'none', 'Regular', '{"en":"Regular"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('VIP_LEVEL', 'silver', 'Silver VIP', '{"en":"Silver VIP"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('VIP_LEVEL', 'gold', 'Gold VIP', '{"en":"Gold VIP"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('VIP_LEVEL', 'platinum', 'Platinum VIP', '{"en":"Platinum VIP"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('VIP_LEVEL', 'vvip', 'VVIP', '{"en":"VVIP"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    -- NATIONALITY
    ('NATIONALITY', 'MY', 'Malaysia', '{"en":"Malaysia"}'::jsonb, 10, false, true, true, '{"alpha2":"MY","alpha3":"MYS"}'::jsonb),
    ('NATIONALITY', 'SG', 'Singapore', '{"en":"Singapore"}'::jsonb, 20, false, false, true, '{"alpha2":"SG","alpha3":"SGP"}'::jsonb),
    ('NATIONALITY', 'ID', 'Indonesia', '{"en":"Indonesia"}'::jsonb, 30, false, false, true, '{"alpha2":"ID","alpha3":"IDN"}'::jsonb),
    ('NATIONALITY', 'BN', 'Brunei', '{"en":"Brunei"}'::jsonb, 40, false, false, true, '{"alpha2":"BN","alpha3":"BRN"}'::jsonb),
    ('NATIONALITY', 'TH', 'Thailand', '{"en":"Thailand"}'::jsonb, 50, false, false, true, '{"alpha2":"TH","alpha3":"THA"}'::jsonb),
    ('NATIONALITY', 'CN', 'China', '{"en":"China"}'::jsonb, 60, false, false, true, '{"alpha2":"CN","alpha3":"CHN"}'::jsonb),
    ('NATIONALITY', 'GB', 'United Kingdom', '{"en":"United Kingdom"}'::jsonb, 70, false, false, true, '{"alpha2":"GB","alpha3":"GBR"}'::jsonb),
    ('NATIONALITY', 'US', 'United States', '{"en":"United States"}'::jsonb, 80, false, false, true, '{"alpha2":"US","alpha3":"USA"}'::jsonb),
    ('NATIONALITY', 'AU', 'Australia', '{"en":"Australia"}'::jsonb, 90, false, false, true, '{"alpha2":"AU","alpha3":"AUS"}'::jsonb),
    ('NATIONALITY', 'JP', 'Japan', '{"en":"Japan"}'::jsonb, 100, false, false, true, '{"alpha2":"JP","alpha3":"JPN"}'::jsonb)
ON CONFLICT (group_code, code) DO NOTHING;

INSERT INTO public.code_items (
    group_code, code, label, labels, parent_item_id, sort_order, is_system, is_default, is_active, metadata
)
SELECT
    'TRANSACTION_CODE',
    v.code,
    v.label,
    jsonb_build_object('en', v.label),
    dept.id,
    v.sort_order,
    true,
    v.is_default,
    true,
    v.metadata
FROM (VALUES
    ('ROOM', 'RM_CHG', 'Room Charge', 10, true, '{"gl_account":"4000","taxable":true,"posting_side":"debit"}'::jsonb),
    ('ROOM', 'RM_LATE', 'Late Checkout Fee', 20, false, '{"gl_account":"4010","taxable":true,"posting_side":"debit"}'::jsonb),
    ('TAX', 'SVC_TAX', 'Service Tax', 30, false, '{"gl_account":"2100","taxable":false,"posting_side":"debit"}'::jsonb),
    ('TAX', 'TRM_TAX', 'Tourism Tax', 40, false, '{"gl_account":"2110","taxable":false,"posting_side":"debit"}'::jsonb),
    ('FNB', 'FB_DINING', 'Dining & Room Service', 50, false, '{"gl_account":"4200","taxable":true,"posting_side":"debit"}'::jsonb),
    ('MISC', 'MISC_LAUNDRY', 'Laundry & Dry Cleaning', 60, false, '{"gl_account":"4300","taxable":true,"posting_side":"debit"}'::jsonb),
    ('MISC', 'MISC_SPA', 'Spa & Wellness', 70, false, '{"gl_account":"4310","taxable":true,"posting_side":"debit"}'::jsonb),
    ('PAY', 'PAY_CASH', 'Cash Receipt', 80, false, '{"gl_account":"1000","taxable":false,"posting_side":"credit"}'::jsonb),
    ('PAY', 'PAY_CARD', 'Card Settlement', 90, false, '{"gl_account":"1010","taxable":false,"posting_side":"credit"}'::jsonb),
    ('PAY', 'PAY_BANK', 'Bank Transfer Receipt', 100, false, '{"gl_account":"1020","taxable":false,"posting_side":"credit"}'::jsonb)
) AS v(dept_code, code, label, sort_order, is_default, metadata)
JOIN public.code_items dept
  ON dept.group_code = 'DEPARTMENT_CODE'
 AND dept.code = v.dept_code
ON CONFLICT (group_code, code) DO NOTHING;

-- ============================================================================
-- NUMBER SEQUENCES & TAX RATE SCHEDULES (ADR 018 Phase 2)
-- ============================================================================
INSERT INTO public.number_sequences (
    seq_code, name, prefix, separator, date_format, reset_period, pad_length, next_start_value, is_active
) VALUES
    ('INVOICE', 'Invoices & City Ledger', 'INV', '-', 'YYYYMM', 'monthly', 4, 1, true),
    ('FOLIO_GF', 'Guest Folio', 'GF', '-', 'YYYYMMDD', 'daily', 6, 1, true),
    ('FOLIO_MF', 'Master Folio', 'MF', '-', 'YYYYMMDD', 'daily', 6, 1, true),
    ('FOLIO_CL', 'City Ledger Folio', 'CL', '-', 'YYYYMMDD', 'daily', 6, 1, true),
    ('FOLIO_GP', 'Group Folio', 'GP', '-', 'YYYYMMDD', 'daily', 6, 1, true),
    ('FOLIO_AR', 'AR Ledger Folio', 'AR', '-', 'YYYYMMDD', 'daily', 6, 1, true),
    ('BOOKING', 'Reservations', 'BK', '-', 'YYYYMMDD', 'daily', 6, 1, true),
    ('VOUCHER', 'Promo Vouchers', 'VCH', '-', 'YYYYMM', 'monthly', 5, 1, true)
ON CONFLICT (seq_code) DO NOTHING;

INSERT INTO public.tax_rate_schedules (
    tax_code, name, rate, rate_type, effective_from, effective_to, is_active, notes
)
SELECT
    'SERVICE_TAX',
    'Standard Service Tax',
    8.0000,
    'percentage',
    DATE '2000-01-01',
    NULL,
    true,
    'Baseline rate migrated from system_settings.service_tax_rate'
WHERE NOT EXISTS (
    SELECT 1 FROM public.tax_rate_schedules WHERE tax_code = 'SERVICE_TAX'
);

INSERT INTO public.tax_rate_schedules (
    tax_code, name, rate, rate_type, effective_from, effective_to, is_active, notes
)
SELECT
    'TOURISM_TAX',
    'Standard Tourism Tax',
    10.0000,
    'fixed_per_night',
    DATE '2000-01-01',
    NULL,
    true,
    'Baseline rate migrated from system_settings.tourism_tax_rate'
WHERE NOT EXISTS (
    SELECT 1 FROM public.tax_rate_schedules WHERE tax_code = 'TOURISM_TAX'
);

-- The revision row is deliberately the last persistent action: it certifies
-- that schema, required data, and fresh bootstrap data all succeeded.
INSERT INTO public.hotel_schema_revisions (
    generation, version, name, checksum, app_build
) VALUES (
    1, 1, 'v1-baseline',
    'sha256:1149266ee7cc6ae8a0733098a15e1ee0377568eea3aed65254709afe992d1e1d',
    NULL
);

COMMIT;
