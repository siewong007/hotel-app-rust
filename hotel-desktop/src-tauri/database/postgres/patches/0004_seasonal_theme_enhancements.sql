-- Seasonal theme enhancements:
-- 1. Create public.seasonal_theme_schedules for automated festive calendar windows.
-- 2. Expand seasonal_theme description to include new_year and merdeka.
-- 3. Seed seasonal_theme_surfaces, seasonal_effects_intensity, seasonal_promo_banner,
--    and seasonal_schedule_active_id system settings (preserving existing live values).
-- 4. Update transfer_import_ddl allowlist with public.seasonal_theme_schedules.

CREATE TABLE IF NOT EXISTS public.seasonal_theme_schedules (
    id bigint GENERATED ALWAYS AS IDENTITY,
    season character varying(50) NOT NULL,
    label character varying(120) DEFAULT ''::character varying NOT NULL,
    starts_at timestamp with time zone NOT NULL,
    ends_at timestamp with time zone NOT NULL,
    priority integer DEFAULT 0 NOT NULL,
    auto_revert_to character varying(50) DEFAULT 'normal'::character varying NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    created_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT seasonal_theme_schedules_auto_revert_to_check CHECK (((auto_revert_to)::text = ANY ((ARRAY['normal'::character varying, 'christmas'::character varying, 'hari_raya'::character varying, 'chinese_new_year'::character varying, 'deepavali'::character varying, 'new_year'::character varying, 'merdeka'::character varying])::text[]))),
    CONSTRAINT seasonal_theme_schedules_season_check CHECK (((season)::text = ANY ((ARRAY['normal'::character varying, 'christmas'::character varying, 'hari_raya'::character varying, 'chinese_new_year'::character varying, 'deepavali'::character varying, 'new_year'::character varying, 'merdeka'::character varying])::text[]))),
    CONSTRAINT seasonal_theme_schedules_window_check CHECK ((ends_at > starts_at))
);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_constraint
        WHERE conname = 'seasonal_theme_schedules_pkey'
          AND conrelid = 'public.seasonal_theme_schedules'::regclass
    ) THEN
        ALTER TABLE ONLY public.seasonal_theme_schedules
            ADD CONSTRAINT seasonal_theme_schedules_pkey PRIMARY KEY (id);
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_constraint
        WHERE conname = 'seasonal_theme_schedules_created_by_fkey'
          AND conrelid = 'public.seasonal_theme_schedules'::regclass
    ) THEN
        ALTER TABLE ONLY public.seasonal_theme_schedules
            ADD CONSTRAINT seasonal_theme_schedules_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;
END;
$$;

CREATE INDEX IF NOT EXISTS idx_seasonal_theme_schedules_active
    ON public.seasonal_theme_schedules USING btree (enabled, starts_at, ends_at);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_seasonal_theme_schedules_updated_at'
          AND tgrelid = 'public.seasonal_theme_schedules'::regclass
    ) THEN
        CREATE TRIGGER update_seasonal_theme_schedules_updated_at
            BEFORE UPDATE ON public.seasonal_theme_schedules
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;
END;
$$;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'hotel_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.seasonal_theme_schedules TO hotel_app;
        GRANT USAGE, SELECT, UPDATE ON SEQUENCE public.seasonal_theme_schedules_id_seq TO hotel_app;
    END IF;
END;
$$;

INSERT INTO system_settings (key, value, value_type, category, description, is_public, default_value)
VALUES
    (
        'seasonal_theme',
        'normal',
        'string',
        'general',
        'Active hotel-wide seasonal theme across web, mobile, and email interfaces. One of: normal, christmas, hari_raya, chinese_new_year, deepavali, new_year, merdeka.',
        true,
        'normal'
    ),
    (
        'seasonal_theme_surfaces',
        '{"guest_landing":true,"guest_portal":true,"staff_pms":true,"android_staff":true,"guest_emails":true}',
        'json',
        'general',
        'Per-surface enablement flags controlling where the active seasonal theme applies.',
        true,
        '{"guest_landing":true,"guest_portal":true,"staff_pms":true,"android_staff":true,"guest_emails":true}'
    ),
    (
        'seasonal_effects_intensity',
        'standard',
        'string',
        'general',
        'Hotel default festive animation intensity. One of: subtle, standard, festive.',
        true,
        'standard'
    ),
    (
        'seasonal_promo_banner',
        '{"enabled":false,"custom_message":"","promo_code":"","cta_label":""}',
        'json',
        'general',
        'Optional festive greeting and promotion strip shown on guest surfaces when a season is active.',
        true,
        '{"enabled":false,"custom_message":"","promo_code":"","cta_label":""}'
    ),
    (
        'seasonal_schedule_active_id',
        '',
        'string',
        'general',
        'Internal tracker for the currently applied seasonal schedule window id.',
        false,
        ''
    )
ON CONFLICT (key) DO UPDATE SET
    value_type = EXCLUDED.value_type,
    category = EXCLUDED.category,
    description = EXCLUDED.description,
    is_public = EXCLUDED.is_public,
    default_value = COALESCE(system_settings.default_value, EXCLUDED.default_value),
    updated_at = CURRENT_TIMESTAMP
WHERE system_settings.value_type IS DISTINCT FROM EXCLUDED.value_type
   OR system_settings.category IS DISTINCT FROM EXCLUDED.category
   OR system_settings.description IS DISTINCT FROM EXCLUDED.description
   OR system_settings.is_public IS DISTINCT FROM EXCLUDED.is_public
   OR system_settings.default_value IS NULL;

CREATE OR REPLACE FUNCTION public.transfer_import_ddl(p_schema text, p_table text, p_action text, p_constraint text DEFAULT NULL)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $function$
DECLARE
    target oid;
BEGIN
    IF p_schema IS NULL OR p_table IS NULL OR NOT (p_schema || '.' || p_table = ANY(ARRAY[
        'app.invalid_data_quarantine',
        'public.amenities',
        'public.audit_logs',
        'public.booking_channels',
        'public.booking_groups',
        'public.booking_guests',
        'public.booking_history',
        'public.booking_modifications',
        'public.booking_services',
        'public.bookings',
        'public.channel_commission_rules',
        'public.channel_pricing_rules',
        'public.channel_rate_plan_mappings',
        'public.channel_room_type_mappings',
        'public.companies',
        'public.consent_records',
        'public.corporate_account_contacts',
        'public.corporate_accounts',
        'public.customer_ledger_payments',
        'public.customer_ledgers',
        'public.ekyc_access_events',
        'public.ekyc_decision_history',
        'public.ekyc_idempotency_keys',
        'public.ekyc_notes',
        'public.ekyc_reason_codes',
        'public.ekyc_sensitive_reveals',
        'public.ekyc_verifications',
        'public.email_campaigns',
        'public.email_deliveries',
        'public.email_suppressions',
        'public.email_templates',
        'public.guest_complimentary_credits',
        'public.guest_documents',
        'public.guest_notes',
        'public.guest_portal_sessions',
        'public.guest_preferences',
        'public.guest_reviews',
        'public.guest_segments',
        'public.guests',
        'public.housekeeping_tasks',
        'public.invoices',
        'public.job_runs',
        'public.loyalty_accounts',
        'public.loyalty_members',
        'public.loyalty_memberships',
        'public.loyalty_program_rules',
        'public.loyalty_programs',
        'public.loyalty_redemptions',
        'public.loyalty_rewards',
        'public.loyalty_tiers',
        'public.loyalty_transactions',
        'public.maintenance_tickets',
        'public.night_audit_details',
        'public.night_audit_posted_nights',
        'public.night_audit_runs',
        'public.notification_consent_events',
        'public.notification_subscriptions',
        'public.online_inventory_allocations',
        'public.passkey_challenges',
        'public.passkeys',
        'public.payment_receipt_requests',
        'public.payment_retry_capabilities',
        'public.payments',
        'public.permissions',
        'public.points_transactions',
        'public.promotion_channels',
        'public.promotion_loyalty_tiers',
        'public.promotion_room_types',
        'public.promotions',
        'public.rate_limit_buckets',
        'public.rate_plans',
        'public.refresh_tokens',
        'public.reward_catalog',
        'public.reward_redemptions',
        'public.role_permissions',
        'public.roles',
        'public.room_changes',
        'public.room_events',
        'public.room_history',
        'public.room_rates',
        'public.room_status_change_log',
        'public.room_status_transitions',
        'public.room_type_amenities',
        'public.room_types',
        'public.rooms',
        'public.route_access_policies',
        'public.seasonal_theme_schedules',
        'public.self_checkin_events',
        'public.services',
        'public.staff_notification_reads',
        'public.staff_notifications',
        'public.support_action_idempotency_keys',
        'public.support_conversations',
        'public.support_events',
        'public.support_guest_request_idempotency_keys',
        'public.support_messages',
        'public.system_settings',
        'public.team_members',
        'public.team_roles',
        'public.teams',
        'public.two_factor_challenges',
        'public.user_guests',
        'public.user_permissions',
        'public.user_roles',
        'public.user_sessions',
        'public.users',
        'public.voucher_redemption_allocations',
        'public.voucher_redemptions',
        'public.vouchers'
    ])) THEN
        RAISE EXCEPTION 'Table is not eligible for import' USING ERRCODE = '42501';
    END IF;
    IF p_schema = 'public' AND p_table = 'audit_logs' AND p_action = 'triggers_off' THEN
        RAISE EXCEPTION 'Cannot disable append-only triggers on audit_logs' USING ERRCODE = '42501';
    END IF;
    SELECT c.oid INTO target FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = p_schema AND c.relname = p_table AND c.relkind IN ('r', 'p')
      AND NOT c.relispartition AND c.relowner = (SELECT oid FROM pg_roles WHERE rolname = current_user)
      AND NOT EXISTS (SELECT 1 FROM pg_inherits WHERE inhrelid = c.oid);
    IF target IS NULL THEN
        RAISE EXCEPTION 'Table is not owned by the import capability owner' USING ERRCODE = '42501';
    END IF;
    IF p_action IN ('triggers_on', 'triggers_off') AND p_constraint IS NULL THEN
        EXECUTE format('ALTER TABLE %I.%I %s TRIGGER USER', p_schema, p_table,
            CASE p_action WHEN 'triggers_on' THEN 'ENABLE' ELSE 'DISABLE' END);
    ELSIF p_action IN ('fk_defer', 'fk_immediate') AND EXISTS (
        SELECT 1 FROM pg_constraint WHERE conrelid = target AND conname = p_constraint AND contype = 'f'
    ) THEN
        EXECUTE format('ALTER TABLE %I.%I ALTER CONSTRAINT %I %s', p_schema, p_table, p_constraint,
            CASE p_action WHEN 'fk_defer' THEN 'DEFERRABLE INITIALLY DEFERRED'
            ELSE 'NOT DEFERRABLE INITIALLY IMMEDIATE' END);
    ELSE
        RAISE EXCEPTION 'Invalid import DDL operation or foreign key' USING ERRCODE = '22023';
    END IF;
END
$function$;
REVOKE ALL ON FUNCTION public.transfer_import_ddl(text,text,text,text) FROM PUBLIC;
