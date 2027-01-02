-- ============================================================================
-- Patch 0006 (1.6): PMS Operations Expansion
-- ============================================================================
-- 1. Enrich existing `services`, `booking_services`, `housekeeping_tasks`,
--    and `bookings` tables (columns appended in canonical order).
-- 2. Add operational tables: `room_blocks`, `lost_and_found_items`,
--    `shift_handovers`, `cashier_shifts`, `guest_service_requests`,
--    `wakeup_calls`, `booking_waitlist`, `ical_feeds`, `ical_external_events`,
--    `rate_plan_restrictions`, `room_allotments`, `grpc_idempotency_keys`,
--    and `sms_deliveries`.
-- 3. Update `public.transfer_import_ddl` allowlist to cover the 12 new
--    transferable business tables plus `public.grpc_idempotency_keys`.
-- 4. Grant `hotel_app` runtime permissions on new tables/sequences when the
--    least-privilege role exists, and seed new `system_settings` defaults.
-- ============================================================================

-- ----------------------------------------------------------------------------
-- 1. Enrich Existing Tables
-- ----------------------------------------------------------------------------

ALTER TABLE public.services
    ADD COLUMN IF NOT EXISTS code character varying(40),
    ADD COLUMN IF NOT EXISTS department_code character varying(40) DEFAULT 'extras'::character varying NOT NULL,
    ADD COLUMN IF NOT EXISTS is_guest_selectable boolean DEFAULT false NOT NULL,
    ADD COLUMN IF NOT EXISTS sort_order integer DEFAULT 0 NOT NULL;

ALTER TABLE public.booking_services
    ADD COLUMN IF NOT EXISTS tax_amount numeric(10,2) DEFAULT 0 NOT NULL,
    ADD COLUMN IF NOT EXISTS folio_window character varying(20) DEFAULT 'guest'::character varying NOT NULL,
    ADD COLUMN IF NOT EXISTS voided_at timestamp with time zone,
    ADD COLUMN IF NOT EXISTS voided_by bigint,
    ADD COLUMN IF NOT EXISTS void_reason text;

ALTER TABLE public.housekeeping_tasks
    ADD COLUMN IF NOT EXISTS checklist_json jsonb DEFAULT '[]'::jsonb NOT NULL,
    ADD COLUMN IF NOT EXISTS inspected_by bigint,
    ADD COLUMN IF NOT EXISTS inspected_at timestamp with time zone,
    ADD COLUMN IF NOT EXISTS inspection_passed boolean;

ALTER TABLE public.bookings
    ADD COLUMN IF NOT EXISTS dnr_override_by bigint,
    ADD COLUMN IF NOT EXISTS dnr_override_reason text,
    ADD COLUMN IF NOT EXISTS review_submitted_at timestamp with time zone,
    ADD COLUMN IF NOT EXISTS allotment_id bigint;

-- ----------------------------------------------------------------------------
-- 2. New Tables
-- ----------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS public.room_allotments (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    allotment_code character varying(32) NOT NULL,
    name character varying(160) NOT NULL,
    company_id bigint,
    room_type_id bigint NOT NULL,
    start_date date NOT NULL,
    end_date date NOT NULL,
    rooms_blocked integer NOT NULL,
    rooms_picked_up integer DEFAULT 0 NOT NULL,
    cutoff_date date NOT NULL,
    negotiated_rate numeric(10,2),
    status character varying(20) DEFAULT 'active'::character varying NOT NULL,
    contact_name character varying(120),
    contact_email character varying(255),
    notes text,
    created_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT room_allotments_dates_check CHECK ((end_date > start_date)),
    CONSTRAINT room_allotments_rooms_blocked_check CHECK ((rooms_blocked > 0)),
    CONSTRAINT room_allotments_rooms_picked_up_check CHECK ((rooms_picked_up >= 0)),
    CONSTRAINT room_allotments_status_check CHECK (((status)::text = ANY (ARRAY[('active'::character varying)::text, ('released'::character varying)::text, ('cancelled'::character varying)::text, ('completed'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.room_blocks (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    room_id bigint NOT NULL,
    block_type character varying(24) NOT NULL,
    start_date date NOT NULL,
    end_date date NOT NULL,
    reason text NOT NULL,
    maintenance_ticket_id bigint,
    status character varying(20) DEFAULT 'active'::character varying NOT NULL,
    created_by bigint,
    released_by bigint,
    released_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT room_blocks_block_type_check CHECK (((block_type)::text = ANY (ARRAY[('out_of_order'::character varying)::text, ('out_of_service'::character varying)::text, ('renovation'::character varying)::text, ('management_hold'::character varying)::text]))),
    CONSTRAINT room_blocks_dates_check CHECK ((end_date >= start_date)),
    CONSTRAINT room_blocks_status_check CHECK (((status)::text = ANY (ARRAY[('active'::character varying)::text, ('released'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.lost_and_found_items (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    item_code character varying(32) NOT NULL,
    title character varying(160) NOT NULL,
    category character varying(40) NOT NULL,
    description text,
    found_location character varying(160) NOT NULL,
    room_id bigint,
    booking_id bigint,
    guest_id bigint,
    found_date date NOT NULL,
    found_by_name character varying(120),
    storage_location character varying(120),
    status character varying(24) DEFAULT 'stored'::character varying NOT NULL,
    claimed_by_name character varying(120),
    claimed_id_number character varying(80),
    claimed_at timestamp with time zone,
    shipping_tracking character varying(120),
    disposal_notes text,
    disposed_at timestamp with time zone,
    photo_url text,
    notes text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT lost_and_found_items_status_check CHECK (((status)::text = ANY (ARRAY[('stored'::character varying)::text, ('matched'::character varying)::text, ('claimed'::character varying)::text, ('shipped'::character varying)::text, ('disposed'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.shift_handovers (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    shift_date date NOT NULL,
    shift_name character varying(24) NOT NULL,
    category character varying(32) DEFAULT 'general'::character varying NOT NULL,
    priority character varying(16) DEFAULT 'normal'::character varying NOT NULL,
    title character varying(160) NOT NULL,
    body text NOT NULL,
    room_id bigint,
    booking_id bigint,
    is_pinned boolean DEFAULT false NOT NULL,
    status character varying(20) DEFAULT 'open'::character varying NOT NULL,
    created_by bigint,
    acknowledged_by bigint,
    acknowledged_at timestamp with time zone,
    resolved_by bigint,
    resolved_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT shift_handovers_category_check CHECK (((category)::text = ANY (ARRAY[('general'::character varying)::text, ('vip'::character varying)::text, ('arrival'::character varying)::text, ('departure'::character varying)::text, ('maintenance'::character varying)::text, ('billing'::character varying)::text, ('urgent'::character varying)::text]))),
    CONSTRAINT shift_handovers_priority_check CHECK (((priority)::text = ANY (ARRAY[('low'::character varying)::text, ('normal'::character varying)::text, ('high'::character varying)::text, ('urgent'::character varying)::text]))),
    CONSTRAINT shift_handovers_shift_name_check CHECK (((shift_name)::text = ANY (ARRAY[('morning'::character varying)::text, ('afternoon'::character varying)::text, ('night'::character varying)::text]))),
    CONSTRAINT shift_handovers_status_check CHECK (((status)::text = ANY (ARRAY[('open'::character varying)::text, ('acknowledged'::character varying)::text, ('resolved'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.cashier_shifts (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    shift_date date NOT NULL,
    shift_name character varying(24) NOT NULL,
    drawer_code character varying(40) DEFAULT 'FRONT_DESK_1'::character varying NOT NULL,
    cashier_user_id bigint NOT NULL,
    status character varying(20) DEFAULT 'open'::character varying NOT NULL,
    opening_float numeric(12,2) DEFAULT 0 NOT NULL,
    expected_cash numeric(12,2) DEFAULT 0 NOT NULL,
    expected_card numeric(12,2) DEFAULT 0 NOT NULL,
    expected_bank_transfer numeric(12,2) DEFAULT 0 NOT NULL,
    expected_other numeric(12,2) DEFAULT 0 NOT NULL,
    counted_cash numeric(12,2),
    cash_variance numeric(12,2),
    closing_notes text,
    opened_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    closed_at timestamp with time zone,
    verified_by bigint,
    verified_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT cashier_shifts_shift_name_check CHECK (((shift_name)::text = ANY (ARRAY[('morning'::character varying)::text, ('afternoon'::character varying)::text, ('night'::character varying)::text]))),
    CONSTRAINT cashier_shifts_status_check CHECK (((status)::text = ANY (ARRAY[('open'::character varying)::text, ('closed'::character varying)::text, ('verified'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.guest_service_requests (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    booking_id bigint NOT NULL,
    room_id bigint,
    guest_id bigint,
    request_type character varying(32) NOT NULL,
    priority character varying(16) DEFAULT 'normal'::character varying NOT NULL,
    subject character varying(160) NOT NULL,
    details text,
    requested_for timestamp with time zone,
    status character varying(24) DEFAULT 'pending'::character varying NOT NULL,
    assigned_to bigint,
    sla_due_at timestamp with time zone,
    completed_at timestamp with time zone,
    staff_notes text,
    source character varying(20) DEFAULT 'guest_portal'::character varying NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT guest_service_requests_priority_check CHECK (((priority)::text = ANY (ARRAY[('low'::character varying)::text, ('normal'::character varying)::text, ('high'::character varying)::text, ('urgent'::character varying)::text]))),
    CONSTRAINT guest_service_requests_request_type_check CHECK (((request_type)::text = ANY (ARRAY[('amenities'::character varying)::text, ('housekeeping'::character varying)::text, ('maintenance'::character varying)::text, ('transport'::character varying)::text, ('luggage'::character varying)::text, ('extra_towels'::character varying)::text, ('late_checkout'::character varying)::text, ('room_service'::character varying)::text, ('other'::character varying)::text]))),
    CONSTRAINT guest_service_requests_source_check CHECK (((source)::text = ANY (ARRAY[('guest_portal'::character varying)::text, ('front_desk'::character varying)::text, ('android'::character varying)::text]))),
    CONSTRAINT guest_service_requests_status_check CHECK (((status)::text = ANY (ARRAY[('pending'::character varying)::text, ('acknowledged'::character varying)::text, ('in_progress'::character varying)::text, ('completed'::character varying)::text, ('cancelled'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.wakeup_calls (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    booking_id bigint NOT NULL,
    room_id bigint,
    guest_id bigint,
    scheduled_for timestamp with time zone NOT NULL,
    status character varying(20) DEFAULT 'scheduled'::character varying NOT NULL,
    notes text,
    created_by bigint,
    completed_by bigint,
    completed_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT wakeup_calls_status_check CHECK (((status)::text = ANY (ARRAY[('scheduled'::character varying)::text, ('triggered'::character varying)::text, ('answered'::character varying)::text, ('snoozed'::character varying)::text, ('missed'::character varying)::text, ('cancelled'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.booking_waitlist (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    guest_id bigint,
    guest_name character varying(160) NOT NULL,
    guest_email character varying(255),
    guest_phone character varying(60),
    room_type_id bigint NOT NULL,
    check_in_date date NOT NULL,
    check_out_date date NOT NULL,
    adults integer DEFAULT 1 NOT NULL,
    children integer DEFAULT 0 NOT NULL,
    max_rate numeric(10,2),
    priority integer DEFAULT 0 NOT NULL,
    status character varying(24) DEFAULT 'waiting'::character varying NOT NULL,
    notes text,
    converted_booking_id bigint,
    notified_at timestamp with time zone,
    created_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT booking_waitlist_dates_check CHECK ((check_out_date > check_in_date)),
    CONSTRAINT booking_waitlist_status_check CHECK (((status)::text = ANY (ARRAY[('waiting'::character varying)::text, ('notified'::character varying)::text, ('converted'::character varying)::text, ('expired'::character varying)::text, ('cancelled'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.ical_feeds (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    room_id bigint,
    room_type_id bigint,
    channel_id bigint,
    name character varying(120) NOT NULL,
    direction character varying(16) NOT NULL,
    export_token_hash character varying(128),
    external_url text,
    is_active boolean DEFAULT true NOT NULL,
    last_synced_at timestamp with time zone,
    last_sync_status character varying(24),
    last_sync_error text,
    created_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT ical_feeds_direction_check CHECK (((direction)::text = ANY (ARRAY[('export'::character varying)::text, ('import'::character varying)::text])))
);

CREATE TABLE IF NOT EXISTS public.ical_external_events (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    feed_id bigint NOT NULL,
    external_uid character varying(255) NOT NULL,
    summary character varying(255),
    start_date date NOT NULL,
    end_date date NOT NULL,
    has_conflict boolean DEFAULT false NOT NULL,
    conflict_booking_id bigint,
    raw_status character varying(40),
    synced_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

CREATE TABLE IF NOT EXISTS public.rate_plan_restrictions (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    rate_plan_id bigint NOT NULL,
    restriction_date date NOT NULL,
    stop_sell boolean DEFAULT false NOT NULL,
    closed_to_arrival boolean DEFAULT false NOT NULL,
    closed_to_departure boolean DEFAULT false NOT NULL,
    min_stay_override integer,
    max_stay_override integer,
    notes text,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

CREATE TABLE IF NOT EXISTS public.grpc_idempotency_keys (
    idempotency_key character varying(255) NOT NULL,
    method_path character varying(255) NOT NULL,
    user_id bigint,
    request_fingerprint character varying(128) NOT NULL,
    response_bytes bytea NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    expires_at timestamp with time zone NOT NULL
);

CREATE TABLE IF NOT EXISTS public.sms_deliveries (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    guest_id bigint,
    booking_id bigint,
    recipient_phone character varying(40) NOT NULL,
    template_code character varying(64),
    message_body text NOT NULL,
    provider character varying(32) DEFAULT 'webhook'::character varying NOT NULL,
    provider_message_id character varying(160),
    status character varying(20) DEFAULT 'queued'::character varying NOT NULL,
    error_message text,
    attempts integer DEFAULT 0 NOT NULL,
    sent_at timestamp with time zone,
    created_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT sms_deliveries_status_check CHECK (((status)::text = ANY (ARRAY[('queued'::character varying)::text, ('sent'::character varying)::text, ('failed'::character varying)::text, ('skipped'::character varying)::text])))
);

-- ----------------------------------------------------------------------------
-- 3. Primary Keys, Unique Constraints, Checks, and Foreign Keys
-- ----------------------------------------------------------------------------

DO $$
BEGIN
    -- Existing table constraints & foreign keys
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'booking_services_folio_window_check' AND conrelid = 'public.booking_services'::regclass
    ) THEN
        ALTER TABLE ONLY public.booking_services
            ADD CONSTRAINT booking_services_folio_window_check
            CHECK (((folio_window)::text = ANY (ARRAY[('guest'::character varying)::text, ('company'::character varying)::text])));
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'booking_services_voided_by_fkey' AND conrelid = 'public.booking_services'::regclass
    ) THEN
        ALTER TABLE ONLY public.booking_services
            ADD CONSTRAINT booking_services_voided_by_fkey
            FOREIGN KEY (voided_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'housekeeping_tasks_inspected_by_fkey' AND conrelid = 'public.housekeeping_tasks'::regclass
    ) THEN
        ALTER TABLE ONLY public.housekeeping_tasks
            ADD CONSTRAINT housekeeping_tasks_inspected_by_fkey
            FOREIGN KEY (inspected_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    -- room_allotments PK/UNIQUE/FKs (before bookings.allotment_id FK)
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_allotments_pkey' AND conrelid = 'public.room_allotments'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_allotments
            ADD CONSTRAINT room_allotments_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_allotments_allotment_code_key' AND conrelid = 'public.room_allotments'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_allotments
            ADD CONSTRAINT room_allotments_allotment_code_key UNIQUE (allotment_code);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_allotments_company_id_fkey' AND conrelid = 'public.room_allotments'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_allotments
            ADD CONSTRAINT room_allotments_company_id_fkey
            FOREIGN KEY (company_id) REFERENCES public.companies(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_allotments_room_type_id_fkey' AND conrelid = 'public.room_allotments'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_allotments
            ADD CONSTRAINT room_allotments_room_type_id_fkey
            FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;
    END IF;

    -- bookings FKs
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'bookings_dnr_override_by_fkey' AND conrelid = 'public.bookings'::regclass
    ) THEN
        ALTER TABLE ONLY public.bookings
            ADD CONSTRAINT bookings_dnr_override_by_fkey
            FOREIGN KEY (dnr_override_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'bookings_allotment_id_fkey' AND conrelid = 'public.bookings'::regclass
    ) THEN
        ALTER TABLE ONLY public.bookings
            ADD CONSTRAINT bookings_allotment_id_fkey
            FOREIGN KEY (allotment_id) REFERENCES public.room_allotments(id) ON DELETE SET NULL;
    END IF;

    -- room_blocks
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_blocks_pkey' AND conrelid = 'public.room_blocks'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_blocks
            ADD CONSTRAINT room_blocks_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_blocks_room_id_fkey' AND conrelid = 'public.room_blocks'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_blocks
            ADD CONSTRAINT room_blocks_room_id_fkey
            FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_blocks_maintenance_ticket_id_fkey' AND conrelid = 'public.room_blocks'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_blocks
            ADD CONSTRAINT room_blocks_maintenance_ticket_id_fkey
            FOREIGN KEY (maintenance_ticket_id) REFERENCES public.maintenance_tickets(id) ON DELETE SET NULL;
    END IF;

    -- lost_and_found_items
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'lost_and_found_items_pkey' AND conrelid = 'public.lost_and_found_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.lost_and_found_items
            ADD CONSTRAINT lost_and_found_items_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'lost_and_found_items_item_code_key' AND conrelid = 'public.lost_and_found_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.lost_and_found_items
            ADD CONSTRAINT lost_and_found_items_item_code_key UNIQUE (item_code);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'lost_and_found_items_room_id_fkey' AND conrelid = 'public.lost_and_found_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.lost_and_found_items
            ADD CONSTRAINT lost_and_found_items_room_id_fkey
            FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'lost_and_found_items_booking_id_fkey' AND conrelid = 'public.lost_and_found_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.lost_and_found_items
            ADD CONSTRAINT lost_and_found_items_booking_id_fkey
            FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'lost_and_found_items_guest_id_fkey' AND conrelid = 'public.lost_and_found_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.lost_and_found_items
            ADD CONSTRAINT lost_and_found_items_guest_id_fkey
            FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;
    END IF;

    -- shift_handovers
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'shift_handovers_pkey' AND conrelid = 'public.shift_handovers'::regclass
    ) THEN
        ALTER TABLE ONLY public.shift_handovers
            ADD CONSTRAINT shift_handovers_pkey PRIMARY KEY (id);
    END IF;

    -- cashier_shifts
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'cashier_shifts_pkey' AND conrelid = 'public.cashier_shifts'::regclass
    ) THEN
        ALTER TABLE ONLY public.cashier_shifts
            ADD CONSTRAINT cashier_shifts_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'cashier_shifts_cashier_user_id_fkey' AND conrelid = 'public.cashier_shifts'::regclass
    ) THEN
        ALTER TABLE ONLY public.cashier_shifts
            ADD CONSTRAINT cashier_shifts_cashier_user_id_fkey
            FOREIGN KEY (cashier_user_id) REFERENCES public.users(id) ON DELETE RESTRICT;
    END IF;

    -- guest_service_requests
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'guest_service_requests_pkey' AND conrelid = 'public.guest_service_requests'::regclass
    ) THEN
        ALTER TABLE ONLY public.guest_service_requests
            ADD CONSTRAINT guest_service_requests_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'guest_service_requests_booking_id_fkey' AND conrelid = 'public.guest_service_requests'::regclass
    ) THEN
        ALTER TABLE ONLY public.guest_service_requests
            ADD CONSTRAINT guest_service_requests_booking_id_fkey
            FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'guest_service_requests_room_id_fkey' AND conrelid = 'public.guest_service_requests'::regclass
    ) THEN
        ALTER TABLE ONLY public.guest_service_requests
            ADD CONSTRAINT guest_service_requests_room_id_fkey
            FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'guest_service_requests_guest_id_fkey' AND conrelid = 'public.guest_service_requests'::regclass
    ) THEN
        ALTER TABLE ONLY public.guest_service_requests
            ADD CONSTRAINT guest_service_requests_guest_id_fkey
            FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'guest_service_requests_assigned_to_fkey' AND conrelid = 'public.guest_service_requests'::regclass
    ) THEN
        ALTER TABLE ONLY public.guest_service_requests
            ADD CONSTRAINT guest_service_requests_assigned_to_fkey
            FOREIGN KEY (assigned_to) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    -- wakeup_calls
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'wakeup_calls_pkey' AND conrelid = 'public.wakeup_calls'::regclass
    ) THEN
        ALTER TABLE ONLY public.wakeup_calls
            ADD CONSTRAINT wakeup_calls_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'wakeup_calls_booking_id_fkey' AND conrelid = 'public.wakeup_calls'::regclass
    ) THEN
        ALTER TABLE ONLY public.wakeup_calls
            ADD CONSTRAINT wakeup_calls_booking_id_fkey
            FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;
    END IF;

    -- booking_waitlist
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'booking_waitlist_pkey' AND conrelid = 'public.booking_waitlist'::regclass
    ) THEN
        ALTER TABLE ONLY public.booking_waitlist
            ADD CONSTRAINT booking_waitlist_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'booking_waitlist_room_type_id_fkey' AND conrelid = 'public.booking_waitlist'::regclass
    ) THEN
        ALTER TABLE ONLY public.booking_waitlist
            ADD CONSTRAINT booking_waitlist_room_type_id_fkey
            FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'booking_waitlist_converted_booking_id_fkey' AND conrelid = 'public.booking_waitlist'::regclass
    ) THEN
        ALTER TABLE ONLY public.booking_waitlist
            ADD CONSTRAINT booking_waitlist_converted_booking_id_fkey
            FOREIGN KEY (converted_booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;
    END IF;

    -- ical_feeds
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'ical_feeds_pkey' AND conrelid = 'public.ical_feeds'::regclass
    ) THEN
        ALTER TABLE ONLY public.ical_feeds
            ADD CONSTRAINT ical_feeds_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'ical_feeds_export_token_hash_key' AND conrelid = 'public.ical_feeds'::regclass
    ) THEN
        ALTER TABLE ONLY public.ical_feeds
            ADD CONSTRAINT ical_feeds_export_token_hash_key UNIQUE (export_token_hash);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'ical_feeds_room_id_fkey' AND conrelid = 'public.ical_feeds'::regclass
    ) THEN
        ALTER TABLE ONLY public.ical_feeds
            ADD CONSTRAINT ical_feeds_room_id_fkey
            FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'ical_feeds_room_type_id_fkey' AND conrelid = 'public.ical_feeds'::regclass
    ) THEN
        ALTER TABLE ONLY public.ical_feeds
            ADD CONSTRAINT ical_feeds_room_type_id_fkey
            FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'ical_feeds_channel_id_fkey' AND conrelid = 'public.ical_feeds'::regclass
    ) THEN
        ALTER TABLE ONLY public.ical_feeds
            ADD CONSTRAINT ical_feeds_channel_id_fkey
            FOREIGN KEY (channel_id) REFERENCES public.booking_channels(id) ON DELETE SET NULL;
    END IF;

    -- ical_external_events
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'ical_external_events_pkey' AND conrelid = 'public.ical_external_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.ical_external_events
            ADD CONSTRAINT ical_external_events_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'ical_external_events_feed_id_external_uid_key' AND conrelid = 'public.ical_external_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.ical_external_events
            ADD CONSTRAINT ical_external_events_feed_id_external_uid_key UNIQUE (feed_id, external_uid);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'ical_external_events_feed_id_fkey' AND conrelid = 'public.ical_external_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.ical_external_events
            ADD CONSTRAINT ical_external_events_feed_id_fkey
            FOREIGN KEY (feed_id) REFERENCES public.ical_feeds(id) ON DELETE CASCADE;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'ical_external_events_conflict_booking_id_fkey' AND conrelid = 'public.ical_external_events'::regclass
    ) THEN
        ALTER TABLE ONLY public.ical_external_events
            ADD CONSTRAINT ical_external_events_conflict_booking_id_fkey
            FOREIGN KEY (conflict_booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;
    END IF;

    -- rate_plan_restrictions
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'rate_plan_restrictions_pkey' AND conrelid = 'public.rate_plan_restrictions'::regclass
    ) THEN
        ALTER TABLE ONLY public.rate_plan_restrictions
            ADD CONSTRAINT rate_plan_restrictions_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'rate_plan_restrictions_rate_plan_id_restriction_date_key' AND conrelid = 'public.rate_plan_restrictions'::regclass
    ) THEN
        ALTER TABLE ONLY public.rate_plan_restrictions
            ADD CONSTRAINT rate_plan_restrictions_rate_plan_id_restriction_date_key UNIQUE (rate_plan_id, restriction_date);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'rate_plan_restrictions_rate_plan_id_fkey' AND conrelid = 'public.rate_plan_restrictions'::regclass
    ) THEN
        ALTER TABLE ONLY public.rate_plan_restrictions
            ADD CONSTRAINT rate_plan_restrictions_rate_plan_id_fkey
            FOREIGN KEY (rate_plan_id) REFERENCES public.rate_plans(id) ON DELETE CASCADE;
    END IF;

    -- grpc_idempotency_keys
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'grpc_idempotency_keys_pkey' AND conrelid = 'public.grpc_idempotency_keys'::regclass
    ) THEN
        ALTER TABLE ONLY public.grpc_idempotency_keys
            ADD CONSTRAINT grpc_idempotency_keys_pkey PRIMARY KEY (idempotency_key);
    END IF;

    -- sms_deliveries
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'sms_deliveries_pkey' AND conrelid = 'public.sms_deliveries'::regclass
    ) THEN
        ALTER TABLE ONLY public.sms_deliveries
            ADD CONSTRAINT sms_deliveries_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'sms_deliveries_guest_id_fkey' AND conrelid = 'public.sms_deliveries'::regclass
    ) THEN
        ALTER TABLE ONLY public.sms_deliveries
            ADD CONSTRAINT sms_deliveries_guest_id_fkey
            FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'sms_deliveries_booking_id_fkey' AND conrelid = 'public.sms_deliveries'::regclass
    ) THEN
        ALTER TABLE ONLY public.sms_deliveries
            ADD CONSTRAINT sms_deliveries_booking_id_fkey
            FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;
    END IF;
END;
$$;

-- ----------------------------------------------------------------------------
-- 4. Indexes
-- ----------------------------------------------------------------------------

CREATE INDEX IF NOT EXISTS idx_room_blocks_active_range
    ON public.room_blocks USING btree (room_id, start_date, end_date)
    WHERE ((status)::text = 'active'::text);

CREATE INDEX IF NOT EXISTS idx_lost_and_found_items_status_found_date
    ON public.lost_and_found_items USING btree (status, found_date DESC);

CREATE INDEX IF NOT EXISTS idx_shift_handovers_shift_date_status
    ON public.shift_handovers USING btree (shift_date DESC, status);

CREATE UNIQUE INDEX IF NOT EXISTS uq_cashier_shifts_open_drawer
    ON public.cashier_shifts USING btree (drawer_code)
    WHERE ((status)::text = 'open'::text);

CREATE INDEX IF NOT EXISTS idx_guest_service_requests_booking_status
    ON public.guest_service_requests USING btree (booking_id, status);

CREATE INDEX IF NOT EXISTS idx_wakeup_calls_scheduled_status
    ON public.wakeup_calls USING btree (scheduled_for, status);

CREATE INDEX IF NOT EXISTS idx_booking_waitlist_room_type_dates
    ON public.booking_waitlist USING btree (room_type_id, check_in_date, check_out_date)
    WHERE ((status)::text = ANY (ARRAY[('waiting'::character varying)::text, ('notified'::character varying)::text]));

CREATE INDEX IF NOT EXISTS idx_grpc_idempotency_keys_expires_at
    ON public.grpc_idempotency_keys USING btree (expires_at);

CREATE INDEX IF NOT EXISTS idx_sms_deliveries_status_created_at
    ON public.sms_deliveries USING btree (status, created_at DESC);

-- ----------------------------------------------------------------------------
-- 5. Triggers
-- ----------------------------------------------------------------------------

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_room_allotments_updated_at' AND tgrelid = 'public.room_allotments'::regclass
    ) THEN
        CREATE TRIGGER update_room_allotments_updated_at
            BEFORE UPDATE ON public.room_allotments
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_room_blocks_updated_at' AND tgrelid = 'public.room_blocks'::regclass
    ) THEN
        CREATE TRIGGER update_room_blocks_updated_at
            BEFORE UPDATE ON public.room_blocks
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_lost_and_found_items_updated_at' AND tgrelid = 'public.lost_and_found_items'::regclass
    ) THEN
        CREATE TRIGGER update_lost_and_found_items_updated_at
            BEFORE UPDATE ON public.lost_and_found_items
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_shift_handovers_updated_at' AND tgrelid = 'public.shift_handovers'::regclass
    ) THEN
        CREATE TRIGGER update_shift_handovers_updated_at
            BEFORE UPDATE ON public.shift_handovers
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_cashier_shifts_updated_at' AND tgrelid = 'public.cashier_shifts'::regclass
    ) THEN
        CREATE TRIGGER update_cashier_shifts_updated_at
            BEFORE UPDATE ON public.cashier_shifts
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_guest_service_requests_updated_at' AND tgrelid = 'public.guest_service_requests'::regclass
    ) THEN
        CREATE TRIGGER update_guest_service_requests_updated_at
            BEFORE UPDATE ON public.guest_service_requests
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_wakeup_calls_updated_at' AND tgrelid = 'public.wakeup_calls'::regclass
    ) THEN
        CREATE TRIGGER update_wakeup_calls_updated_at
            BEFORE UPDATE ON public.wakeup_calls
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_booking_waitlist_updated_at' AND tgrelid = 'public.booking_waitlist'::regclass
    ) THEN
        CREATE TRIGGER update_booking_waitlist_updated_at
            BEFORE UPDATE ON public.booking_waitlist
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_ical_feeds_updated_at' AND tgrelid = 'public.ical_feeds'::regclass
    ) THEN
        CREATE TRIGGER update_ical_feeds_updated_at
            BEFORE UPDATE ON public.ical_feeds
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_rate_plan_restrictions_updated_at' AND tgrelid = 'public.rate_plan_restrictions'::regclass
    ) THEN
        CREATE TRIGGER update_rate_plan_restrictions_updated_at
            BEFORE UPDATE ON public.rate_plan_restrictions
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_sms_deliveries_updated_at' AND tgrelid = 'public.sms_deliveries'::regclass
    ) THEN
        CREATE TRIGGER update_sms_deliveries_updated_at
            BEFORE UPDATE ON public.sms_deliveries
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
        'public.promotion_loyalty_tiers',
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
            public.room_blocks,
            public.lost_and_found_items,
            public.shift_handovers,
            public.cashier_shifts,
            public.guest_service_requests,
            public.wakeup_calls,
            public.booking_waitlist,
            public.ical_feeds,
            public.ical_external_events,
            public.rate_plan_restrictions,
            public.room_allotments,
            public.grpc_idempotency_keys,
            public.sms_deliveries
            TO hotel_app;

        GRANT USAGE, SELECT, UPDATE ON SEQUENCE
            public.room_blocks_id_seq,
            public.lost_and_found_items_id_seq,
            public.shift_handovers_id_seq,
            public.cashier_shifts_id_seq,
            public.guest_service_requests_id_seq,
            public.wakeup_calls_id_seq,
            public.booking_waitlist_id_seq,
            public.ical_feeds_id_seq,
            public.ical_external_events_id_seq,
            public.rate_plan_restrictions_id_seq,
            public.room_allotments_id_seq,
            public.sms_deliveries_id_seq
            TO hotel_app;
    END IF;
END;
$$;

-- ----------------------------------------------------------------------------
-- 8. Default system_settings keys
-- ----------------------------------------------------------------------------

INSERT INTO public.system_settings (key, value, value_type, category, description, is_public, default_value) VALUES
    ('night_audit_auto_no_show', 'false', 'boolean', 'operations', 'Automatically mark pending/confirmed arrivals from prior business days as no_show during night audit', false, 'false'),
    ('post_stay_review_email_enabled', 'true', 'boolean', 'communications', 'Automatically send guests a post-stay review request email after check-out', false, 'true'),
    ('sms_provider', 'disabled', 'string', 'communications', 'Outbound SMS delivery provider (disabled, webhook)', false, 'disabled'),
    ('sms_webhook_url', '', 'string', 'communications', 'Webhook endpoint URL for outbound SMS delivery when sms_provider is webhook', false, '')
ON CONFLICT (key) DO NOTHING;
