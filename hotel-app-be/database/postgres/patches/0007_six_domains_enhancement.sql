-- ============================================================================
-- Patch 0007 (1.7): Six Domains Enhancement
-- ============================================================================
-- 1. User & RBAC: add `effect` and `expires_at` to `user_permissions`, and
--    `must_change_password` and `password_reset_required_at` to `users`.
-- 2. Room Management: add `wing` and `bed_override` to `rooms`,
--    `image_captions` to `room_types`, and create `room_amenities`.
-- 3. Promotions & Vouchers: enrich `promotions`, `vouchers`, and
--    `voucher_redemptions`; add `promotion_rate_plans`, `promotion_exclusions`,
--    and `voucher_batches`; replace `uq_vouchers_promotion_guest` and
--    `uq_voucher_redemptions_active_voucher` with partial unique indexes.
-- 4. Utility Management: add `utility_tariffs`, `utility_meters`,
--    `utility_meter_readings`, `utility_bills`, and `utility_bill_meters`.
-- 5. Event Management: add `event_venues`, `hotel_events`, `event_line_items`,
--    and `event_tasks`.
-- 6. Update `public.transfer_import_ddl` allowlist to cover all 13 new
--    transferable business tables.
-- 7. Grant `hotel_app` runtime permissions on new tables/sequences when the
--    least-privilege role exists.
-- ============================================================================

-- ----------------------------------------------------------------------------
-- 1. Enrich Existing Tables
-- ----------------------------------------------------------------------------

ALTER TABLE public.user_permissions
    ADD COLUMN IF NOT EXISTS effect character varying(10) DEFAULT 'allow'::character varying NOT NULL,
    ADD COLUMN IF NOT EXISTS expires_at timestamp with time zone;

ALTER TABLE public.users
    ADD COLUMN IF NOT EXISTS must_change_password boolean DEFAULT false NOT NULL,
    ADD COLUMN IF NOT EXISTS password_reset_required_at timestamp with time zone;

ALTER TABLE public.rooms
    ADD COLUMN IF NOT EXISTS wing character varying(50),
    ADD COLUMN IF NOT EXISTS bed_override character varying(50);

ALTER TABLE public.room_types
    ADD COLUMN IF NOT EXISTS image_captions jsonb DEFAULT '{}'::jsonb NOT NULL;

ALTER TABLE public.promotions
    ADD COLUMN IF NOT EXISTS budget_cap numeric(12,2),
    ADD COLUMN IF NOT EXISTS budget_spent numeric(12,2) DEFAULT 0 NOT NULL,
    ADD COLUMN IF NOT EXISTS auto_pause_on_budget boolean DEFAULT false NOT NULL,
    ADD COLUMN IF NOT EXISTS stacking_mode character varying(24) DEFAULT 'exclusive'::character varying NOT NULL,
    ADD COLUMN IF NOT EXISTS exclusion_group character varying(64),
    ADD COLUMN IF NOT EXISTS advance_booking_min_days integer,
    ADD COLUMN IF NOT EXISTS advance_booking_max_days integer,
    ADD COLUMN IF NOT EXISTS allowed_checkin_days smallint[],
    ADD COLUMN IF NOT EXISTS allowed_stay_days smallint[],
    ADD COLUMN IF NOT EXISTS cloned_from_id bigint;

ALTER TABLE public.vouchers
    ALTER COLUMN guest_id DROP NOT NULL;

ALTER TABLE public.vouchers
    ADD COLUMN IF NOT EXISTS batch_id bigint,
    ADD COLUMN IF NOT EXISTS voucher_kind character varying(24) DEFAULT 'promo'::character varying NOT NULL,
    ADD COLUMN IF NOT EXISTS initial_value numeric(12,2),
    ADD COLUMN IF NOT EXISTS remaining_balance numeric(12,2),
    ADD COLUMN IF NOT EXISTS currency character varying(3),
    ADD COLUMN IF NOT EXISTS max_uses integer DEFAULT 1 NOT NULL,
    ADD COLUMN IF NOT EXISTS uses_count integer DEFAULT 0 NOT NULL;

ALTER TABLE public.voucher_redemptions
    ADD COLUMN IF NOT EXISTS balance_before numeric(12,2),
    ADD COLUMN IF NOT EXISTS balance_after numeric(12,2);

-- ----------------------------------------------------------------------------
-- 2. New Tables
-- ----------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS public.room_amenities (
    room_id bigint NOT NULL,
    amenity_id bigint NOT NULL,
    is_complimentary boolean DEFAULT true NOT NULL,
    notes text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

CREATE TABLE IF NOT EXISTS public.promotion_rate_plans (
    promotion_id bigint NOT NULL,
    rate_plan_id bigint NOT NULL
);

CREATE TABLE IF NOT EXISTS public.promotion_exclusions (
    promotion_id bigint NOT NULL,
    excluded_promotion_id bigint NOT NULL,
    CONSTRAINT promotion_exclusions_check CHECK ((promotion_id <> excluded_promotion_id))
);

CREATE TABLE IF NOT EXISTS public.voucher_batches (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    promotion_id bigint NOT NULL,
    batch_code character varying(40) NOT NULL,
    prefix character varying(16) DEFAULT 'VCH'::character varying NOT NULL,
    quantity integer NOT NULL,
    voucher_kind character varying(24) DEFAULT 'promo'::character varying NOT NULL,
    initial_value numeric(12,2),
    max_uses integer DEFAULT 1 NOT NULL,
    expires_at timestamp with time zone,
    notes text,
    created_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT voucher_batches_max_uses_check CHECK ((max_uses > 0)),
    CONSTRAINT voucher_batches_quantity_check CHECK ((quantity > 0)),
    CONSTRAINT voucher_batches_voucher_kind_check CHECK (((voucher_kind)::text = ANY (ARRAY[('promo'::character varying)::text, ('gift_card'::character varying)::text, ('stored_value'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.utility_tariffs (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    code character varying(40) NOT NULL,
    name character varying(120) NOT NULL,
    utility_type character varying(24) NOT NULL,
    unit character varying(16) NOT NULL,
    rate_per_unit numeric(12,4) NOT NULL,
    fixed_monthly_charge numeric(12,2) DEFAULT 0 NOT NULL,
    tax_rate numeric(6,4) DEFAULT 0 NOT NULL,
    currency character varying(3) DEFAULT public.hotel_currency() NOT NULL,
    effective_from date NOT NULL,
    effective_to date,
    tier_config_json jsonb DEFAULT '[]'::jsonb NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    notes text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT utility_tariffs_check CHECK (((effective_to IS NULL) OR (effective_to >= effective_from))),
    CONSTRAINT utility_tariffs_fixed_monthly_charge_check CHECK ((fixed_monthly_charge >= (0)::numeric)),
    CONSTRAINT utility_tariffs_rate_per_unit_check CHECK ((rate_per_unit >= (0)::numeric)),
    CONSTRAINT utility_tariffs_tax_rate_check CHECK ((tax_rate >= (0)::numeric)),
    CONSTRAINT utility_tariffs_unit_check CHECK (((unit)::text = ANY (ARRAY[('kWh'::character varying)::text, ('m3'::character varying)::text, ('L'::character varying)::text, ('GB'::character varying)::text]))),
    CONSTRAINT utility_tariffs_utility_type_check CHECK (((utility_type)::text = ANY (ARRAY[('electricity'::character varying)::text, ('water'::character varying)::text, ('gas'::character varying)::text, ('internet'::character varying)::text, ('chilled_water'::character varying)::text, ('solar'::character varying)::text, ('waste'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.utility_meters (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    meter_number character varying(64) NOT NULL,
    name character varying(160) NOT NULL,
    utility_type character varying(24) NOT NULL,
    unit character varying(16) NOT NULL,
    scope character varying(20) NOT NULL,
    room_id bigint,
    floor integer,
    location character varying(160),
    provider_name character varying(160),
    provider_account character varying(100),
    tariff_id bigint,
    max_daily_usage numeric(14,4),
    vacant_threshold numeric(14,4),
    is_active boolean DEFAULT true NOT NULL,
    notes text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT utility_meters_check CHECK ((((scope)::text <> 'room'::text) OR (room_id IS NOT NULL))),
    CONSTRAINT utility_meters_scope_check CHECK (((scope)::text = ANY (ARRAY[('property'::character varying)::text, ('zone'::character varying)::text, ('floor'::character varying)::text, ('room'::character varying)::text]))),
    CONSTRAINT utility_meters_unit_check CHECK (((unit)::text = ANY (ARRAY[('kWh'::character varying)::text, ('m3'::character varying)::text, ('L'::character varying)::text, ('GB'::character varying)::text]))),
    CONSTRAINT utility_meters_utility_type_check CHECK (((utility_type)::text = ANY (ARRAY[('electricity'::character varying)::text, ('water'::character varying)::text, ('gas'::character varying)::text, ('internet'::character varying)::text, ('chilled_water'::character varying)::text, ('solar'::character varying)::text, ('waste'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.utility_meter_readings (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    meter_id bigint NOT NULL,
    reading_at timestamp with time zone NOT NULL,
    reading_value numeric(14,4) NOT NULL,
    previous_reading numeric(14,4),
    consumption numeric(14,4),
    estimated_cost numeric(12,2),
    is_anomaly boolean DEFAULT false NOT NULL,
    anomaly_reason character varying(64),
    anomaly_acknowledged_by bigint,
    anomaly_acknowledged_at timestamp with time zone,
    photo_url text,
    notes text,
    recorded_by bigint,
    idempotency_key character varying(128),
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT utility_meter_readings_anomaly_reason_check CHECK (((anomaly_reason IS NULL) OR ((anomaly_reason)::text = ANY (ARRAY[('negative_jump'::character varying)::text, ('spike_vs_avg'::character varying)::text, ('vacant_room_usage'::character varying)::text, ('above_daily_max'::character varying)::text])))),
    CONSTRAINT utility_meter_readings_reading_value_check CHECK ((reading_value >= (0)::numeric))
);

CREATE TABLE IF NOT EXISTS public.utility_bills (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    bill_code character varying(40) NOT NULL,
    utility_type character varying(24) NOT NULL,
    provider_name character varying(160) NOT NULL,
    invoice_number character varying(100),
    period_start date NOT NULL,
    period_end date NOT NULL,
    billed_consumption numeric(14,4),
    unit character varying(16),
    subtotal_amount numeric(12,2) NOT NULL,
    tax_amount numeric(12,2) DEFAULT 0 NOT NULL,
    total_amount numeric(12,2) NOT NULL,
    currency character varying(3) DEFAULT public.hotel_currency() NOT NULL,
    due_date date NOT NULL,
    status character varying(20) DEFAULT 'pending'::character varying NOT NULL,
    paid_at timestamp with time zone,
    payment_reference character varying(120),
    notes text,
    created_by bigint,
    updated_by bigint,
    approved_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT utility_bills_check CHECK ((period_end >= period_start)),
    CONSTRAINT utility_bills_status_check CHECK (((status)::text = ANY (ARRAY[('pending'::character varying)::text, ('approved'::character varying)::text, ('paid'::character varying)::text, ('overdue'::character varying)::text, ('cancelled'::character varying)::text]))),
    CONSTRAINT utility_bills_subtotal_amount_check CHECK ((subtotal_amount >= (0)::numeric)),
    CONSTRAINT utility_bills_tax_amount_check CHECK ((tax_amount >= (0)::numeric)),
    CONSTRAINT utility_bills_total_amount_check CHECK ((total_amount >= (0)::numeric)),
    CONSTRAINT utility_bills_unit_check CHECK (((unit IS NULL) OR ((unit)::text = ANY (ARRAY[('kWh'::character varying)::text, ('m3'::character varying)::text, ('L'::character varying)::text, ('GB'::character varying)::text])))),
    CONSTRAINT utility_bills_utility_type_check CHECK (((utility_type)::text = ANY (ARRAY[('electricity'::character varying)::text, ('water'::character varying)::text, ('gas'::character varying)::text, ('internet'::character varying)::text, ('chilled_water'::character varying)::text, ('solar'::character varying)::text, ('waste'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.utility_bill_meters (
    bill_id bigint NOT NULL,
    meter_id bigint NOT NULL
);

CREATE TABLE IF NOT EXISTS public.event_venues (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    code character varying(32) NOT NULL,
    name character varying(160) NOT NULL,
    venue_type character varying(24) NOT NULL,
    floor character varying(40),
    location character varying(160),
    area_sqm numeric(8,2),
    capacities_json jsonb DEFAULT '{}'::jsonb NOT NULL,
    hourly_rate numeric(10,2) DEFAULT 0 NOT NULL,
    half_day_rate numeric(10,2) DEFAULT 0 NOT NULL,
    full_day_rate numeric(10,2) DEFAULT 0 NOT NULL,
    amenities_json jsonb DEFAULT '[]'::jsonb NOT NULL,
    status character varying(20) DEFAULT 'active'::character varying NOT NULL,
    notes text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT event_venues_full_day_rate_check CHECK ((full_day_rate >= (0)::numeric)),
    CONSTRAINT event_venues_half_day_rate_check CHECK ((half_day_rate >= (0)::numeric)),
    CONSTRAINT event_venues_hourly_rate_check CHECK ((hourly_rate >= (0)::numeric)),
    CONSTRAINT event_venues_status_check CHECK (((status)::text = ANY (ARRAY[('active'::character varying)::text, ('maintenance'::character varying)::text, ('inactive'::character varying)::text]))),
    CONSTRAINT event_venues_venue_type_check CHECK (((venue_type)::text = ANY (ARRAY[('ballroom'::character varying)::text, ('conference_room'::character varying)::text, ('meeting_room'::character varying)::text, ('boardroom'::character varying)::text, ('banquet_hall'::character varying)::text, ('rooftop'::character varying)::text, ('outdoor'::character varying)::text, ('other'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.hotel_events (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    event_code character varying(32) NOT NULL,
    title character varying(200) NOT NULL,
    event_type character varying(24) NOT NULL,
    venue_id bigint NOT NULL,
    start_at timestamp with time zone NOT NULL,
    end_at timestamp with time zone NOT NULL,
    setup_minutes integer DEFAULT 0 NOT NULL,
    teardown_minutes integer DEFAULT 0 NOT NULL,
    expected_attendees integer DEFAULT 1 NOT NULL,
    guaranteed_attendees integer,
    setup_style character varying(24) DEFAULT 'banquet'::character varying NOT NULL,
    status character varying(20) DEFAULT 'inquiry'::character varying NOT NULL,
    organizer_name character varying(160),
    organizer_email character varying(255),
    organizer_phone character varying(60),
    company_id bigint,
    guest_id bigint,
    allotment_id bigint,
    venue_fee numeric(12,2) DEFAULT 0 NOT NULL,
    packages_total numeric(12,2) DEFAULT 0 NOT NULL,
    tax_amount numeric(12,2) DEFAULT 0 NOT NULL,
    total_amount numeric(12,2) DEFAULT 0 NOT NULL,
    deposit_amount numeric(12,2) DEFAULT 0 NOT NULL,
    paid_amount numeric(12,2) DEFAULT 0 NOT NULL,
    currency character varying(3) DEFAULT public.hotel_currency() NOT NULL,
    ledger_id bigint,
    is_public_guest_event boolean DEFAULT false NOT NULL,
    public_description text,
    av_notes text,
    dietary_notes text,
    internal_notes text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT hotel_events_check CHECK ((end_at > start_at)),
    CONSTRAINT hotel_events_event_type_check CHECK (((event_type)::text = ANY (ARRAY[('conference'::character varying)::text, ('wedding'::character varying)::text, ('banquet'::character varying)::text, ('meeting'::character varying)::text, ('seminar'::character varying)::text, ('private_party'::character varying)::text, ('hotel_hosted'::character varying)::text, ('other'::character varying)::text]))),
    CONSTRAINT hotel_events_expected_attendees_check CHECK ((expected_attendees > 0)),
    CONSTRAINT hotel_events_setup_minutes_check CHECK ((setup_minutes >= 0)),
    CONSTRAINT hotel_events_setup_style_check CHECK (((setup_style)::text = ANY (ARRAY[('theater'::character varying)::text, ('banquet'::character varying)::text, ('classroom'::character varying)::text, ('boardroom'::character varying)::text, ('cocktail'::character varying)::text, ('custom'::character varying)::text]))),
    CONSTRAINT hotel_events_status_check CHECK (((status)::text = ANY (ARRAY[('inquiry'::character varying)::text, ('tentative'::character varying)::text, ('confirmed'::character varying)::text, ('in_progress'::character varying)::text, ('completed'::character varying)::text, ('cancelled'::character varying)::text]))),
    CONSTRAINT hotel_events_teardown_minutes_check CHECK ((teardown_minutes >= 0))
);

CREATE TABLE IF NOT EXISTS public.event_line_items (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    event_id bigint NOT NULL,
    category character varying(24) NOT NULL,
    description character varying(255) NOT NULL,
    quantity numeric(10,2) DEFAULT 1 NOT NULL,
    unit_price numeric(12,2) NOT NULL,
    tax_amount numeric(12,2) DEFAULT 0 NOT NULL,
    total_price numeric(12,2) NOT NULL,
    notes text,
    sort_order integer DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT event_line_items_category_check CHECK (((category)::text = ANY (ARRAY[('venue'::character varying)::text, ('catering'::character varying)::text, ('av_equipment'::character varying)::text, ('decor'::character varying)::text, ('staffing'::character varying)::text, ('other'::character varying)::text]))),
    CONSTRAINT event_line_items_quantity_check CHECK ((quantity > (0)::numeric)),
    CONSTRAINT event_line_items_tax_amount_check CHECK ((tax_amount >= (0)::numeric)),
    CONSTRAINT event_line_items_total_price_check CHECK ((total_price >= (0)::numeric)),
    CONSTRAINT event_line_items_unit_price_check CHECK ((unit_price >= (0)::numeric))
);

CREATE TABLE IF NOT EXISTS public.event_tasks (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    event_id bigint NOT NULL,
    title character varying(200) NOT NULL,
    department character varying(24) NOT NULL,
    due_at timestamp with time zone,
    assigned_to bigint,
    status character varying(20) DEFAULT 'pending'::character varying NOT NULL,
    notes text,
    completed_at timestamp with time zone,
    created_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT event_tasks_department_check CHECK (((department)::text = ANY (ARRAY[('banquet'::character varying)::text, ('av'::character varying)::text, ('housekeeping'::character varying)::text, ('front_desk'::character varying)::text, ('kitchen'::character varying)::text, ('security'::character varying)::text]))),
    CONSTRAINT event_tasks_status_check CHECK (((status)::text = ANY (ARRAY[('pending'::character varying)::text, ('in_progress'::character varying)::text, ('completed'::character varying)::text, ('cancelled'::character varying)::text])))
);

-- ----------------------------------------------------------------------------
-- 3. Primary Keys, Unique Constraints, Checks, and Foreign Keys
-- ----------------------------------------------------------------------------

DO $$
BEGIN
    -- Existing table constraints & foreign keys
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'user_permissions_effect_check' AND conrelid = 'public.user_permissions'::regclass
    ) THEN
        ALTER TABLE ONLY public.user_permissions
            ADD CONSTRAINT user_permissions_effect_check
            CHECK (((effect)::text = ANY (ARRAY[('allow'::character varying)::text, ('deny'::character varying)::text])));
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'promotions_stacking_mode_check' AND conrelid = 'public.promotions'::regclass
    ) THEN
        ALTER TABLE ONLY public.promotions
            ADD CONSTRAINT promotions_stacking_mode_check
            CHECK (((stacking_mode)::text = ANY (ARRAY[('exclusive'::character varying)::text, ('stackable_with_loyalty'::character varying)::text, ('stackable'::character varying)::text])));
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'promotions_cloned_from_id_fkey' AND conrelid = 'public.promotions'::regclass
    ) THEN
        ALTER TABLE ONLY public.promotions
            ADD CONSTRAINT promotions_cloned_from_id_fkey
            FOREIGN KEY (cloned_from_id) REFERENCES public.promotions(id) ON DELETE SET NULL;
    END IF;

    -- voucher_batches PK/UNIQUE/FKs (before vouchers.batch_id FK)
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'voucher_batches_pkey' AND conrelid = 'public.voucher_batches'::regclass
    ) THEN
        ALTER TABLE ONLY public.voucher_batches
            ADD CONSTRAINT voucher_batches_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'voucher_batches_batch_code_key' AND conrelid = 'public.voucher_batches'::regclass
    ) THEN
        ALTER TABLE ONLY public.voucher_batches
            ADD CONSTRAINT voucher_batches_batch_code_key UNIQUE (batch_code);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'voucher_batches_promotion_id_fkey' AND conrelid = 'public.voucher_batches'::regclass
    ) THEN
        ALTER TABLE ONLY public.voucher_batches
            ADD CONSTRAINT voucher_batches_promotion_id_fkey
            FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'voucher_batches_created_by_fkey' AND conrelid = 'public.voucher_batches'::regclass
    ) THEN
        ALTER TABLE ONLY public.voucher_batches
            ADD CONSTRAINT voucher_batches_created_by_fkey
            FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    -- vouchers constraints & FK
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'vouchers_max_uses_check' AND conrelid = 'public.vouchers'::regclass
    ) THEN
        ALTER TABLE ONLY public.vouchers
            ADD CONSTRAINT vouchers_max_uses_check CHECK ((max_uses > 0));
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'vouchers_uses_count_check' AND conrelid = 'public.vouchers'::regclass
    ) THEN
        ALTER TABLE ONLY public.vouchers
            ADD CONSTRAINT vouchers_uses_count_check CHECK ((uses_count >= 0));
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'vouchers_voucher_kind_check' AND conrelid = 'public.vouchers'::regclass
    ) THEN
        ALTER TABLE ONLY public.vouchers
            ADD CONSTRAINT vouchers_voucher_kind_check
            CHECK (((voucher_kind)::text = ANY (ARRAY[('promo'::character varying)::text, ('gift_card'::character varying)::text, ('stored_value'::character varying)::text])));
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'vouchers_batch_id_fkey' AND conrelid = 'public.vouchers'::regclass
    ) THEN
        ALTER TABLE ONLY public.vouchers
            ADD CONSTRAINT vouchers_batch_id_fkey
            FOREIGN KEY (batch_id) REFERENCES public.voucher_batches(id) ON DELETE SET NULL;
    END IF;

    -- room_amenities
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_amenities_pkey' AND conrelid = 'public.room_amenities'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_amenities
            ADD CONSTRAINT room_amenities_pkey PRIMARY KEY (room_id, amenity_id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_amenities_room_id_fkey' AND conrelid = 'public.room_amenities'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_amenities
            ADD CONSTRAINT room_amenities_room_id_fkey
            FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_amenities_amenity_id_fkey' AND conrelid = 'public.room_amenities'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_amenities
            ADD CONSTRAINT room_amenities_amenity_id_fkey
            FOREIGN KEY (amenity_id) REFERENCES public.amenities(id) ON DELETE CASCADE;
    END IF;

    -- promotion_rate_plans
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'promotion_rate_plans_pkey' AND conrelid = 'public.promotion_rate_plans'::regclass
    ) THEN
        ALTER TABLE ONLY public.promotion_rate_plans
            ADD CONSTRAINT promotion_rate_plans_pkey PRIMARY KEY (promotion_id, rate_plan_id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'promotion_rate_plans_promotion_id_fkey' AND conrelid = 'public.promotion_rate_plans'::regclass
    ) THEN
        ALTER TABLE ONLY public.promotion_rate_plans
            ADD CONSTRAINT promotion_rate_plans_promotion_id_fkey
            FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'promotion_rate_plans_rate_plan_id_fkey' AND conrelid = 'public.promotion_rate_plans'::regclass
    ) THEN
        ALTER TABLE ONLY public.promotion_rate_plans
            ADD CONSTRAINT promotion_rate_plans_rate_plan_id_fkey
            FOREIGN KEY (rate_plan_id) REFERENCES public.rate_plans(id) ON DELETE CASCADE;
    END IF;

    -- promotion_exclusions
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'promotion_exclusions_pkey' AND conrelid = 'public.promotion_exclusions'::regclass
    ) THEN
        ALTER TABLE ONLY public.promotion_exclusions
            ADD CONSTRAINT promotion_exclusions_pkey PRIMARY KEY (promotion_id, excluded_promotion_id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'promotion_exclusions_promotion_id_fkey' AND conrelid = 'public.promotion_exclusions'::regclass
    ) THEN
        ALTER TABLE ONLY public.promotion_exclusions
            ADD CONSTRAINT promotion_exclusions_promotion_id_fkey
            FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'promotion_exclusions_excluded_promotion_id_fkey' AND conrelid = 'public.promotion_exclusions'::regclass
    ) THEN
        ALTER TABLE ONLY public.promotion_exclusions
            ADD CONSTRAINT promotion_exclusions_excluded_promotion_id_fkey
            FOREIGN KEY (excluded_promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;
    END IF;

    -- utility_tariffs
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_tariffs_pkey' AND conrelid = 'public.utility_tariffs'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_tariffs
            ADD CONSTRAINT utility_tariffs_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_tariffs_code_key' AND conrelid = 'public.utility_tariffs'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_tariffs
            ADD CONSTRAINT utility_tariffs_code_key UNIQUE (code);
    END IF;

    -- utility_meters
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_meters_pkey' AND conrelid = 'public.utility_meters'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_meters
            ADD CONSTRAINT utility_meters_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_meters_meter_number_key' AND conrelid = 'public.utility_meters'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_meters
            ADD CONSTRAINT utility_meters_meter_number_key UNIQUE (meter_number);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_meters_room_id_fkey' AND conrelid = 'public.utility_meters'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_meters
            ADD CONSTRAINT utility_meters_room_id_fkey
            FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_meters_tariff_id_fkey' AND conrelid = 'public.utility_meters'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_meters
            ADD CONSTRAINT utility_meters_tariff_id_fkey
            FOREIGN KEY (tariff_id) REFERENCES public.utility_tariffs(id) ON DELETE SET NULL;
    END IF;

    -- utility_meter_readings
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_meter_readings_pkey' AND conrelid = 'public.utility_meter_readings'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_meter_readings
            ADD CONSTRAINT utility_meter_readings_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_meter_readings_meter_id_fkey' AND conrelid = 'public.utility_meter_readings'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_meter_readings
            ADD CONSTRAINT utility_meter_readings_meter_id_fkey
            FOREIGN KEY (meter_id) REFERENCES public.utility_meters(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_meter_readings_anomaly_acknowledged_by_fkey' AND conrelid = 'public.utility_meter_readings'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_meter_readings
            ADD CONSTRAINT utility_meter_readings_anomaly_acknowledged_by_fkey
            FOREIGN KEY (anomaly_acknowledged_by) REFERENCES public.users(id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_meter_readings_recorded_by_fkey' AND conrelid = 'public.utility_meter_readings'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_meter_readings
            ADD CONSTRAINT utility_meter_readings_recorded_by_fkey
            FOREIGN KEY (recorded_by) REFERENCES public.users(id);
    END IF;

    -- utility_bills
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_bills_pkey' AND conrelid = 'public.utility_bills'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_bills
            ADD CONSTRAINT utility_bills_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_bills_bill_code_key' AND conrelid = 'public.utility_bills'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_bills
            ADD CONSTRAINT utility_bills_bill_code_key UNIQUE (bill_code);
    END IF;

    -- utility_bill_meters
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_bill_meters_pkey' AND conrelid = 'public.utility_bill_meters'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_bill_meters
            ADD CONSTRAINT utility_bill_meters_pkey PRIMARY KEY (bill_id, meter_id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_bill_meters_bill_id_fkey' AND conrelid = 'public.utility_bill_meters'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_bill_meters
            ADD CONSTRAINT utility_bill_meters_bill_id_fkey
            FOREIGN KEY (bill_id) REFERENCES public.utility_bills(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'utility_bill_meters_meter_id_fkey' AND conrelid = 'public.utility_bill_meters'::regclass
    ) THEN
        ALTER TABLE ONLY public.utility_bill_meters
            ADD CONSTRAINT utility_bill_meters_meter_id_fkey
            FOREIGN KEY (meter_id) REFERENCES public.utility_meters(id) ON DELETE CASCADE;
    END IF;

    -- event_venues
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'event_venues_pkey' AND conrelid = 'public.event_venues'::regclass
    ) THEN
        ALTER TABLE ONLY public.event_venues
            ADD CONSTRAINT event_venues_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'event_venues_code_key' AND conrelid = 'public.event_venues'::regclass
    ) THEN
        ALTER TABLE ONLY public.event_venues
            ADD CONSTRAINT event_venues_code_key UNIQUE (code);
    END IF;

    -- hotel_events
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'hotel_events_pkey' AND conrelid = 'public.hotel_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.hotel_events
            ADD CONSTRAINT hotel_events_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'hotel_events_event_code_key' AND conrelid = 'public.hotel_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.hotel_events
            ADD CONSTRAINT hotel_events_event_code_key UNIQUE (event_code);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'hotel_events_venue_id_fkey' AND conrelid = 'public.hotel_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.hotel_events
            ADD CONSTRAINT hotel_events_venue_id_fkey
            FOREIGN KEY (venue_id) REFERENCES public.event_venues(id) ON DELETE RESTRICT;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'hotel_events_company_id_fkey' AND conrelid = 'public.hotel_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.hotel_events
            ADD CONSTRAINT hotel_events_company_id_fkey
            FOREIGN KEY (company_id) REFERENCES public.companies(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'hotel_events_guest_id_fkey' AND conrelid = 'public.hotel_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.hotel_events
            ADD CONSTRAINT hotel_events_guest_id_fkey
            FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'hotel_events_allotment_id_fkey' AND conrelid = 'public.hotel_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.hotel_events
            ADD CONSTRAINT hotel_events_allotment_id_fkey
            FOREIGN KEY (allotment_id) REFERENCES public.room_allotments(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'hotel_events_ledger_id_fkey' AND conrelid = 'public.hotel_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.hotel_events
            ADD CONSTRAINT hotel_events_ledger_id_fkey
            FOREIGN KEY (ledger_id) REFERENCES public.customer_ledgers(id) ON DELETE SET NULL;
    END IF;

    -- event_line_items
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'event_line_items_pkey' AND conrelid = 'public.event_line_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.event_line_items
            ADD CONSTRAINT event_line_items_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'event_line_items_event_id_fkey' AND conrelid = 'public.event_line_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.event_line_items
            ADD CONSTRAINT event_line_items_event_id_fkey
            FOREIGN KEY (event_id) REFERENCES public.hotel_events(id) ON DELETE CASCADE;
    END IF;

    -- event_tasks
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'event_tasks_pkey' AND conrelid = 'public.event_tasks'::regclass
    ) THEN
        ALTER TABLE ONLY public.event_tasks
            ADD CONSTRAINT event_tasks_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'event_tasks_event_id_fkey' AND conrelid = 'public.event_tasks'::regclass
    ) THEN
        ALTER TABLE ONLY public.event_tasks
            ADD CONSTRAINT event_tasks_event_id_fkey
            FOREIGN KEY (event_id) REFERENCES public.hotel_events(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'event_tasks_assigned_to_fkey' AND conrelid = 'public.event_tasks'::regclass
    ) THEN
        ALTER TABLE ONLY public.event_tasks
            ADD CONSTRAINT event_tasks_assigned_to_fkey
            FOREIGN KEY (assigned_to) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'event_tasks_created_by_fkey' AND conrelid = 'public.event_tasks'::regclass
    ) THEN
        ALTER TABLE ONLY public.event_tasks
            ADD CONSTRAINT event_tasks_created_by_fkey
            FOREIGN KEY (created_by) REFERENCES public.users(id);
    END IF;
END;
$$;

-- ----------------------------------------------------------------------------
-- 4. Indexes
-- ----------------------------------------------------------------------------

DROP INDEX IF EXISTS public.uq_vouchers_promotion_guest;
CREATE UNIQUE INDEX uq_vouchers_promotion_guest
    ON public.vouchers USING btree (promotion_id, guest_id)
    WHERE ((guest_id IS NOT NULL) AND (batch_id IS NULL));

CREATE INDEX IF NOT EXISTS idx_vouchers_batch_id
    ON public.vouchers USING btree (batch_id)
    WHERE (batch_id IS NOT NULL);

DROP INDEX IF EXISTS public.uq_voucher_redemptions_active_voucher;
CREATE UNIQUE INDEX uq_voucher_redemptions_active_voucher
    ON public.voucher_redemptions USING btree (voucher_id)
    WHERE (((status)::text = 'applied'::text) AND (balance_after IS NULL));

CREATE UNIQUE INDEX IF NOT EXISTS uq_utility_meter_readings_idempotency
    ON public.utility_meter_readings USING btree (meter_id, idempotency_key)
    WHERE (idempotency_key IS NOT NULL);

CREATE INDEX IF NOT EXISTS idx_utility_meter_readings_meter_reading_at
    ON public.utility_meter_readings USING btree (meter_id, reading_at DESC);

CREATE INDEX IF NOT EXISTS idx_utility_meter_readings_unacked_anomalies
    ON public.utility_meter_readings USING btree (is_anomaly, reading_at DESC)
    WHERE ((is_anomaly = true) AND (anomaly_acknowledged_at IS NULL));

CREATE INDEX IF NOT EXISTS idx_hotel_events_venue_window
    ON public.hotel_events USING btree (venue_id, start_at, end_at);

CREATE INDEX IF NOT EXISTS idx_hotel_events_public_upcoming
    ON public.hotel_events USING btree (is_public_guest_event, start_at)
    WHERE (is_public_guest_event = true);

-- ----------------------------------------------------------------------------
-- 5. Triggers
-- ----------------------------------------------------------------------------

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_utility_tariffs_updated_at' AND tgrelid = 'public.utility_tariffs'::regclass
    ) THEN
        CREATE TRIGGER update_utility_tariffs_updated_at
            BEFORE UPDATE ON public.utility_tariffs
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_utility_meters_updated_at' AND tgrelid = 'public.utility_meters'::regclass
    ) THEN
        CREATE TRIGGER update_utility_meters_updated_at
            BEFORE UPDATE ON public.utility_meters
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_utility_meter_readings_updated_at' AND tgrelid = 'public.utility_meter_readings'::regclass
    ) THEN
        CREATE TRIGGER update_utility_meter_readings_updated_at
            BEFORE UPDATE ON public.utility_meter_readings
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_utility_bills_updated_at' AND tgrelid = 'public.utility_bills'::regclass
    ) THEN
        CREATE TRIGGER update_utility_bills_updated_at
            BEFORE UPDATE ON public.utility_bills
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_event_venues_updated_at' AND tgrelid = 'public.event_venues'::regclass
    ) THEN
        CREATE TRIGGER update_event_venues_updated_at
            BEFORE UPDATE ON public.event_venues
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_hotel_events_updated_at' AND tgrelid = 'public.hotel_events'::regclass
    ) THEN
        CREATE TRIGGER update_hotel_events_updated_at
            BEFORE UPDATE ON public.hotel_events
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_event_line_items_updated_at' AND tgrelid = 'public.event_line_items'::regclass
    ) THEN
        CREATE TRIGGER update_event_line_items_updated_at
            BEFORE UPDATE ON public.event_line_items
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_event_tasks_updated_at' AND tgrelid = 'public.event_tasks'::regclass
    ) THEN
        CREATE TRIGGER update_event_tasks_updated_at
            BEFORE UPDATE ON public.event_tasks
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;
END;
$$;

-- ----------------------------------------------------------------------------
-- 6. Keep transfer_import_ddl aligned with data_transfer/service.rs
-- ----------------------------------------------------------------------------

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
        'public.booking_waitlist',
        'public.bookings',
        'public.cashier_shifts',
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
        'public.event_line_items',
        'public.event_tasks',
        'public.event_venues',
        'public.grpc_idempotency_keys',
        'public.guest_complimentary_credits',
        'public.guest_documents',
        'public.guest_notes',
        'public.guest_portal_sessions',
        'public.guest_preferences',
        'public.guest_reviews',
        'public.guest_segments',
        'public.guest_service_requests',
        'public.guests',
        'public.hotel_events',
        'public.housekeeping_tasks',
        'public.ical_external_events',
        'public.ical_feeds',
        'public.invoices',
        'public.job_runs',
        'public.lost_and_found_items',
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
        'public.number_sequence_counters',
        'public.number_sequences',
        'public.online_inventory_allocations',
        'public.passkey_challenges',
        'public.passkeys',
        'public.payment_receipt_requests',
        'public.payment_retry_capabilities',
        'public.payments',
        'public.permissions',
        'public.points_transactions',
        'public.promotion_channels',
        'public.promotion_exclusions',
        'public.promotion_loyalty_tiers',
        'public.promotion_rate_plans',
        'public.promotion_room_types',
        'public.promotions',
        'public.rate_limit_buckets',
        'public.rate_plan_restrictions',
        'public.rate_plans',
        'public.refresh_tokens',
        'public.reward_catalog',
        'public.reward_redemptions',
        'public.role_permissions',
        'public.roles',
        'public.room_allotments',
        'public.room_amenities',
        'public.room_blocks',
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
        'public.shift_handovers',
        'public.sms_deliveries',
        'public.staff_notification_reads',
        'public.staff_notifications',
        'public.support_action_idempotency_keys',
        'public.support_conversations',
        'public.support_events',
        'public.support_guest_request_idempotency_keys',
        'public.support_messages',
        'public.system_settings',
        'public.tax_rate_schedules',
        'public.team_members',
        'public.team_roles',
        'public.teams',
        'public.two_factor_challenges',
        'public.user_guests',
        'public.user_permissions',
        'public.user_roles',
        'public.user_sessions',
        'public.users',
        'public.utility_bill_meters',
        'public.utility_bills',
        'public.utility_meter_readings',
        'public.utility_meters',
        'public.utility_tariffs',
        'public.voucher_batches',
        'public.voucher_redemption_allocations',
        'public.voucher_redemptions',
        'public.vouchers',
        'public.wakeup_calls'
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

-- ----------------------------------------------------------------------------
-- 7. Least-privilege runtime grants for hotel_app (when provisioned)
-- ----------------------------------------------------------------------------

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'hotel_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
            public.room_amenities,
            public.promotion_rate_plans,
            public.promotion_exclusions,
            public.voucher_batches,
            public.utility_tariffs,
            public.utility_meters,
            public.utility_meter_readings,
            public.utility_bills,
            public.utility_bill_meters,
            public.event_venues,
            public.hotel_events,
            public.event_line_items,
            public.event_tasks
            TO hotel_app;

        GRANT USAGE, SELECT, UPDATE ON SEQUENCE
            public.voucher_batches_id_seq,
            public.utility_tariffs_id_seq,
            public.utility_meters_id_seq,
            public.utility_meter_readings_id_seq,
            public.utility_bills_id_seq,
            public.event_venues_id_seq,
            public.hotel_events_id_seq,
            public.event_line_items_id_seq,
            public.event_tasks_id_seq
            TO hotel_app;
    END IF;
END;
$$;
