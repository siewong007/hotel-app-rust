-- ============================================================================
-- Patch 0002 (1.2): Master Code Setup (ADR 018 Phase 1)
-- ============================================================================
-- Adds `code_groups` and `code_items`, replaces the hardcoded
-- `support_conversations_category_check` constraint with an active
-- `SUPPORT_CATEGORY` lookup trigger, expands `transfer_import_ddl`,
-- grants `hotel_app` runtime permissions, and imports live `system_settings`
-- lists alongside starter code groups and items.

CREATE TABLE IF NOT EXISTS public.code_groups (
    group_code character varying(64) NOT NULL,
    name character varying(120) NOT NULL,
    description text,
    parent_group_code character varying(64),
    is_public boolean DEFAULT false NOT NULL,
    is_system boolean DEFAULT false NOT NULL,
    allow_custom_items boolean DEFAULT true NOT NULL,
    metadata_schema jsonb DEFAULT '{}'::jsonb NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT code_groups_group_code_check CHECK (((group_code)::text ~ '^[A-Z][A-Z0-9_]{1,63}$'::text)),
    CONSTRAINT code_groups_metadata_schema_check CHECK ((jsonb_typeof(metadata_schema) = 'object'::text)),
    CONSTRAINT code_groups_version_check CHECK ((version >= 1))
);

CREATE TABLE IF NOT EXISTS public.code_items (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    group_code character varying(64) NOT NULL,
    code character varying(64) NOT NULL,
    label character varying(160) NOT NULL,
    labels jsonb DEFAULT '{}'::jsonb NOT NULL,
    short_code character varying(16),
    parent_item_id bigint,
    sort_order integer DEFAULT 0 NOT NULL,
    is_system boolean DEFAULT false NOT NULL,
    is_default boolean DEFAULT false NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    effective_from date,
    effective_to date,
    metadata jsonb DEFAULT '{}'::jsonb NOT NULL,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT code_items_code_check CHECK ((length(btrim((code)::text)) > 0)),
    CONSTRAINT code_items_effective_window_check CHECK (((effective_to IS NULL) OR (effective_from IS NULL) OR (effective_to >= effective_from))),
    CONSTRAINT code_items_label_check CHECK ((length(btrim((label)::text)) > 0)),
    CONSTRAINT code_items_labels_check CHECK ((jsonb_typeof(labels) = 'object'::text)),
    CONSTRAINT code_items_metadata_check CHECK ((jsonb_typeof(metadata) = 'object'::text))
);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_groups_pkey' AND conrelid = 'public.code_groups'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_groups
            ADD CONSTRAINT code_groups_pkey PRIMARY KEY (group_code);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_groups_parent_group_code_fkey' AND conrelid = 'public.code_groups'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_groups
            ADD CONSTRAINT code_groups_parent_group_code_fkey
            FOREIGN KEY (parent_group_code) REFERENCES public.code_groups(group_code) ON DELETE RESTRICT;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_pkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_group_code_code_key' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_group_code_code_key UNIQUE (group_code, code);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_group_code_fkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_group_code_fkey
            FOREIGN KEY (group_code) REFERENCES public.code_groups(group_code) ON DELETE RESTRICT;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_parent_item_id_fkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_parent_item_id_fkey
            FOREIGN KEY (parent_item_id) REFERENCES public.code_items(id) ON DELETE RESTRICT;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_created_by_fkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_created_by_fkey
            FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_updated_by_fkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_updated_by_fkey
            FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;
END;
$$;

CREATE INDEX IF NOT EXISTS idx_code_items_group_active_order
    ON public.code_items USING btree (group_code, sort_order, code)
    WHERE is_active;

CREATE INDEX IF NOT EXISTS idx_code_items_parent
    ON public.code_items USING btree (parent_item_id)
    WHERE (parent_item_id IS NOT NULL);

CREATE UNIQUE INDEX IF NOT EXISTS uq_code_items_one_default
    ON public.code_items USING btree (group_code)
    WHERE (is_default AND is_active);

CREATE OR REPLACE FUNCTION public.validate_support_conversation_category() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    IF TG_OP = 'INSERT' OR NEW.category IS DISTINCT FROM OLD.category THEN
        IF NOT EXISTS (
            SELECT 1
            FROM public.code_items ci
            WHERE ci.group_code = 'SUPPORT_CATEGORY'
              AND ci.code = NEW.category
              AND ci.is_active
              AND (ci.effective_from IS NULL OR ci.effective_from <= CURRENT_DATE)
              AND (ci.effective_to IS NULL OR ci.effective_to >= CURRENT_DATE)
        ) THEN
            RAISE EXCEPTION 'Invalid or inactive support category: %', NEW.category
                USING ERRCODE = 'check_violation';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

ALTER TABLE public.support_conversations
    DROP CONSTRAINT IF EXISTS support_conversations_category_check;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_code_groups_updated_at' AND tgrelid = 'public.code_groups'::regclass
    ) THEN
        CREATE TRIGGER update_code_groups_updated_at
            BEFORE UPDATE ON public.code_groups
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_code_items_updated_at' AND tgrelid = 'public.code_items'::regclass
    ) THEN
        CREATE TRIGGER update_code_items_updated_at
            BEFORE UPDATE ON public.code_items
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'trg_validate_support_conversation_category'
          AND tgrelid = 'public.support_conversations'::regclass
    ) THEN
        CREATE TRIGGER trg_validate_support_conversation_category
            BEFORE INSERT OR UPDATE OF category ON public.support_conversations
            FOR EACH ROW EXECUTE FUNCTION public.validate_support_conversation_category();
    END IF;
END;
$$;

-- Keep transfer_import_ddl aligned with data_transfer/service.rs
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
        'public.code_groups',
        'public.code_items',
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

-- Grant least-privilege runtime access to hotel_app when provisioned
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'hotel_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.code_groups TO hotel_app;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.code_items TO hotel_app;
        GRANT USAGE, SELECT, UPDATE ON SEQUENCE public.code_items_id_seq TO hotel_app;
    END IF;
END;
$$;

-- Seed the 19 core code groups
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

-- Import live customized values from system_settings first
WITH setting_to_group(setting_key, group_code) AS (
    VALUES
        ('rate_codes', 'RATE_CODE'),
        ('market_codes', 'MARKET_CODE'),
        ('payment_methods', 'PAYMENT_METHOD'),
        ('guest_titles', 'GUEST_TITLE'),
        ('support_categories', 'SUPPORT_CATEGORY')
),
parsed AS (
    SELECT
        m.group_code,
        btrim(elem.val) AS item_code,
        (elem.ord::integer * 10) AS sort_order
    FROM setting_to_group m
    JOIN public.system_settings ss ON ss.key = m.setting_key
    CROSS JOIN LATERAL jsonb_array_elements_text(
        CASE WHEN jsonb_typeof(ss.value::jsonb) = 'array' THEN ss.value::jsonb ELSE '[]'::jsonb END
    ) WITH ORDINALITY AS elem(val, ord)
    WHERE btrim(elem.val) <> ''
)
INSERT INTO public.code_items (
    group_code, code, label, labels, sort_order, is_system, is_active
)
SELECT
    p.group_code,
    p.item_code,
    CASE p.group_code
        WHEN 'SUPPORT_CATEGORY' THEN initcap(replace(p.item_code, '_', ' '))
        ELSE p.item_code
    END,
    jsonb_build_object(
        'en',
        CASE p.group_code
            WHEN 'SUPPORT_CATEGORY' THEN initcap(replace(p.item_code, '_', ' '))
            ELSE p.item_code
        END
    ),
    p.sort_order,
    true,
    true
FROM parsed p
ON CONFLICT (group_code, code) DO NOTHING;

-- Backfill remaining default code items
INSERT INTO public.code_items (
    group_code, code, label, labels, sort_order, is_system, is_default, is_active, metadata
) VALUES
    ('RATE_CODE', 'RACK', 'Rack Rate', '{"en":"Rack Rate"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('RATE_CODE', 'OVR', 'Override Rate', '{"en":"Override Rate"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'CORP', 'Corporate Rate', '{"en":"Corporate Rate"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'GOVT', 'Government Rate', '{"en":"Government Rate"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'WKII', 'Walk-In Rate', '{"en":"Walk-In Rate"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'PKG', 'Package Rate', '{"en":"Package Rate"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'GRP', 'Group Rate', '{"en":"Group Rate"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'AAA', 'AAA / Member Rate', '{"en":"AAA / Member Rate"}'::jsonb, 80, true, false, true, '{}'::jsonb),
    ('RATE_CODE', 'PROMO', 'Promotional Rate', '{"en":"Promotional Rate"}'::jsonb, 90, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'WKII', 'Walk-In', '{"en":"Walk-In"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('MARKET_CODE', 'CORP', 'Corporate', '{"en":"Corporate"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'GOVT', 'Government', '{"en":"Government"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'OTA', 'Online Travel Agency', '{"en":"Online Travel Agency"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'DIRECT', 'Direct Booking', '{"en":"Direct Booking"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'GROUP', 'Group', '{"en":"Group"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'EVENTS', 'Events & Conferences', '{"en":"Events & Conferences"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    ('MARKET_CODE', 'LEISURE', 'Leisure', '{"en":"Leisure"}'::jsonb, 80, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Cash', 'Cash', '{"en":"Cash"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Visa Card', 'Visa Card', '{"en":"Visa Card"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Master Card', 'Master Card', '{"en":"Master Card"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Debit Card', 'Debit Card', '{"en":"Debit Card"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Sarawak Pay', 'Sarawak Pay', '{"en":"Sarawak Pay"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'American Express', 'American Express', '{"en":"American Express"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Bank Transfer', 'Bank Transfer', '{"en":"Bank Transfer"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'E-Wallet', 'E-Wallet', '{"en":"E-Wallet"}'::jsonb, 80, true, false, true, '{}'::jsonb),
    ('PAYMENT_METHOD', 'Other', 'Other', '{"en":"Other"}'::jsonb, 90, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Mr', 'Mr', '{"en":"Mr"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Mrs', 'Mrs', '{"en":"Mrs"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Ms', 'Ms', '{"en":"Ms"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Miss', 'Miss', '{"en":"Miss"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Dr', 'Dr', '{"en":"Dr"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Prof', 'Prof', '{"en":"Prof"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('GUEST_TITLE', 'Rev', 'Rev', '{"en":"Rev"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'booking', 'Booking', '{"en":"Booking"}'::jsonb, 10, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'stay', 'Stay', '{"en":"Stay"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'billing', 'Billing', '{"en":"Billing"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'loyalty', 'Loyalty', '{"en":"Loyalty"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'technical', 'Technical', '{"en":"Technical"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'service_request', 'Service Request', '{"en":"Service Request"}'::jsonb, 60, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'complaint', 'Complaint', '{"en":"Complaint"}'::jsonb, 70, true, false, true, '{}'::jsonb),
    ('SUPPORT_CATEGORY', 'other', 'Other', '{"en":"Other"}'::jsonb, 80, true, true, true, '{}'::jsonb),
    ('DEPARTMENT_CODE', 'ROOM', 'Room Revenue', '{"en":"Room Revenue"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('DEPARTMENT_CODE', 'TAX', 'Taxes & Levies', '{"en":"Taxes & Levies"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('DEPARTMENT_CODE', 'FNB', 'Food & Beverage', '{"en":"Food & Beverage"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('DEPARTMENT_CODE', 'MISC', 'Miscellaneous Charges', '{"en":"Miscellaneous Charges"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('DEPARTMENT_CODE', 'PAY', 'Payments & Settlements', '{"en":"Payments & Settlements"}'::jsonb, 50, true, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'accommodation', 'Accommodation', '{"en":"Accommodation"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'dining', 'Dining', '{"en":"Dining"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'laundry', 'Laundry', '{"en":"Laundry"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'transport', 'Transport', '{"en":"Transport"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'conference', 'Conference & Banquets', '{"en":"Conference & Banquets"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'incidentals', 'Incidentals', '{"en":"Incidentals"}'::jsonb, 60, false, false, true, '{}'::jsonb),
    ('EXPENSE_TYPE', 'other', 'Other', '{"en":"Other"}'::jsonb, 70, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'guest_request', 'Guest Request', '{"en":"Guest Request"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'change_of_plans', 'Change of Plans', '{"en":"Change of Plans"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'payment_expired', 'Payment Expired', '{"en":"Payment Expired"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'no_show', 'No-Show', '{"en":"No-Show"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'duplicate_booking', 'Duplicate Booking', '{"en":"Duplicate Booking"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'weather_disruption', 'Weather Disruption', '{"en":"Weather Disruption"}'::jsonb, 60, false, false, true, '{}'::jsonb),
    ('CANCELLATION_REASON', 'other', 'Other', '{"en":"Other"}'::jsonb, 70, false, false, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'vip_courtesy', 'VIP Courtesy', '{"en":"VIP Courtesy"}'::jsonb, 10, false, false, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'service_recovery', 'Service Recovery', '{"en":"Service Recovery"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'management_approval', 'Management Approval', '{"en":"Management Approval"}'::jsonb, 30, false, true, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'loyalty_reward', 'Loyalty Reward', '{"en":"Loyalty Reward"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'fam_trip', 'FAM / Trade Trip', '{"en":"FAM / Trade Trip"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('COMPLIMENTARY_REASON', 'other', 'Other', '{"en":"Other"}'::jsonb, 60, false, false, true, '{}'::jsonb),
    ('VOID_REASON', 'data_entry_error', 'Data Entry Error', '{"en":"Data Entry Error"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('VOID_REASON', 'duplicate_posting', 'Duplicate Posting', '{"en":"Duplicate Posting"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('VOID_REASON', 'guest_dispute', 'Guest Dispute', '{"en":"Guest Dispute"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('VOID_REASON', 'adjustment', 'Billing Adjustment', '{"en":"Billing Adjustment"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('VOID_REASON', 'other', 'Other', '{"en":"Other"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('HOUSEKEEPING_TASK_TYPE', 'cleaning', 'Standard Cleaning', '{"en":"Standard Cleaning"}'::jsonb, 10, true, true, true, '{}'::jsonb),
    ('HOUSEKEEPING_TASK_TYPE', 'turndown', 'Turndown Service', '{"en":"Turndown Service"}'::jsonb, 20, true, false, true, '{}'::jsonb),
    ('HOUSEKEEPING_TASK_TYPE', 'deep_clean', 'Deep Clean', '{"en":"Deep Clean"}'::jsonb, 30, true, false, true, '{}'::jsonb),
    ('HOUSEKEEPING_TASK_TYPE', 'inspection', 'Room Inspection', '{"en":"Room Inspection"}'::jsonb, 40, true, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'plumbing', 'Plumbing', '{"en":"Plumbing"}'::jsonb, 10, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'electrical', 'Electrical', '{"en":"Electrical"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'hvac', 'HVAC & Cooling', '{"en":"HVAC & Cooling"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'carpentry', 'Carpentry & Fixtures', '{"en":"Carpentry & Fixtures"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'it', 'IT & Connectivity', '{"en":"IT & Connectivity"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('MAINTENANCE_CATEGORY', 'general', 'General Repair', '{"en":"General Repair"}'::jsonb, 60, false, true, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'dining', 'Dining', '{"en":"Dining"}'::jsonb, 10, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'spa', 'Spa & Wellness', '{"en":"Spa & Wellness"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'transport', 'Transport & Transfers', '{"en":"Transport & Transfers"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'laundry', 'Laundry', '{"en":"Laundry"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'extra_bed', 'Extra Bed', '{"en":"Extra Bed"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('SERVICE_CATEGORY', 'other', 'Other', '{"en":"Other"}'::jsonb, 60, false, true, true, '{}'::jsonb),
    ('AMENITY_CATEGORY', 'room', 'Room Furnishings', '{"en":"Room Furnishings"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('AMENITY_CATEGORY', 'bathroom', 'Bathroom', '{"en":"Bathroom"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('AMENITY_CATEGORY', 'entertainment', 'Entertainment', '{"en":"Entertainment"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('AMENITY_CATEGORY', 'connectivity', 'Connectivity', '{"en":"Connectivity"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('AMENITY_CATEGORY', 'accessibility', 'Accessibility', '{"en":"Accessibility"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('ROOM_VIEW_TYPE', 'city', 'City View', '{"en":"City View"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('ROOM_VIEW_TYPE', 'sea', 'Sea View', '{"en":"Sea View"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('ROOM_VIEW_TYPE', 'garden', 'Garden View', '{"en":"Garden View"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('ROOM_VIEW_TYPE', 'pool', 'Pool View', '{"en":"Pool View"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('ROOM_VIEW_TYPE', 'courtyard', 'Courtyard View', '{"en":"Courtyard View"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('BED_TYPE', 'single', 'Single', '{"en":"Single"}'::jsonb, 10, false, false, true, '{}'::jsonb),
    ('BED_TYPE', 'twin', 'Twin', '{"en":"Twin"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('BED_TYPE', 'queen', 'Queen', '{"en":"Queen"}'::jsonb, 30, false, true, true, '{}'::jsonb),
    ('BED_TYPE', 'king', 'King', '{"en":"King"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('BED_TYPE', 'suite', 'Suite Configuration', '{"en":"Suite Configuration"}'::jsonb, 50, false, false, true, '{}'::jsonb),
    ('VIP_LEVEL', 'none', 'Regular', '{"en":"Regular"}'::jsonb, 10, false, true, true, '{}'::jsonb),
    ('VIP_LEVEL', 'silver', 'Silver VIP', '{"en":"Silver VIP"}'::jsonb, 20, false, false, true, '{}'::jsonb),
    ('VIP_LEVEL', 'gold', 'Gold VIP', '{"en":"Gold VIP"}'::jsonb, 30, false, false, true, '{}'::jsonb),
    ('VIP_LEVEL', 'platinum', 'Platinum VIP', '{"en":"Platinum VIP"}'::jsonb, 40, false, false, true, '{}'::jsonb),
    ('VIP_LEVEL', 'vvip', 'VVIP', '{"en":"VVIP"}'::jsonb, 50, false, false, true, '{}'::jsonb),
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

-- Ensure is_default does not collide with any pre-existing default in live system_settings import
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
