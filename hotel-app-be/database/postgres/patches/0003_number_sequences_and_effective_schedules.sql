-- ============================================================================
-- Patch 0003 (1.3): Number Sequences, Effective-Dated Tax Schedules &
--                    Non-Overlap GiST Guards (ADR 018 Phase 2)
-- ============================================================================

-- ----------------------------------------------------------------------------
-- Part 2A: Document Number Sequences
-- ----------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS public.number_sequences (
    seq_code character varying(40) NOT NULL,
    name character varying(120) NOT NULL,
    prefix character varying(24) NOT NULL,
    separator character varying(4) DEFAULT '-'::character varying NOT NULL,
    date_format character varying(16) DEFAULT 'YYYYMM'::character varying NOT NULL,
    reset_period character varying(16) DEFAULT 'monthly'::character varying NOT NULL,
    pad_length smallint DEFAULT 4 NOT NULL,
    next_start_value bigint DEFAULT 1 NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT number_sequences_date_format_check CHECK (((date_format)::text = ANY ((ARRAY[''::character varying, 'YYYY'::character varying, 'YYYYMM'::character varying, 'YYYYMMDD'::character varying])::text[]))),
    CONSTRAINT number_sequences_next_start_value_check CHECK ((next_start_value >= 1)),
    CONSTRAINT number_sequences_pad_length_check CHECK (((pad_length >= 1) AND (pad_length <= 12))),
    CONSTRAINT number_sequences_prefix_check CHECK ((length(btrim((prefix)::text)) > 0)),
    CONSTRAINT number_sequences_reset_period_check CHECK (((reset_period)::text = ANY ((ARRAY['never'::character varying, 'yearly'::character varying, 'monthly'::character varying, 'daily'::character varying])::text[]))),
    CONSTRAINT number_sequences_seq_code_check CHECK (((seq_code)::text ~ '^[A-Z][A-Z0-9_]{1,39}$'::text))
);

CREATE TABLE IF NOT EXISTS public.number_sequence_counters (
    seq_code character varying(40) NOT NULL,
    period_key character varying(16) NOT NULL,
    last_value bigint DEFAULT 0 NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT number_sequence_counters_last_value_check CHECK ((last_value >= 0))
);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'number_sequences_pkey' AND conrelid = 'public.number_sequences'::regclass
    ) THEN
        ALTER TABLE ONLY public.number_sequences
            ADD CONSTRAINT number_sequences_pkey PRIMARY KEY (seq_code);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'number_sequence_counters_pkey' AND conrelid = 'public.number_sequence_counters'::regclass
    ) THEN
        ALTER TABLE ONLY public.number_sequence_counters
            ADD CONSTRAINT number_sequence_counters_pkey PRIMARY KEY (seq_code, period_key);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'number_sequences_updated_by_fkey' AND conrelid = 'public.number_sequences'::regclass
    ) THEN
        ALTER TABLE ONLY public.number_sequences
            ADD CONSTRAINT number_sequences_updated_by_fkey
            FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'number_sequence_counters_seq_code_fkey' AND conrelid = 'public.number_sequence_counters'::regclass
    ) THEN
        ALTER TABLE ONLY public.number_sequence_counters
            ADD CONSTRAINT number_sequence_counters_seq_code_fkey
            FOREIGN KEY (seq_code) REFERENCES public.number_sequences(seq_code) ON DELETE RESTRICT;
    END IF;
END;
$$;

CREATE OR REPLACE TRIGGER update_number_sequences_updated_at
    BEFORE UPDATE ON public.number_sequences
    FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();

CREATE OR REPLACE FUNCTION public.next_document_number(p_seq_code text, p_business_date date DEFAULT CURRENT_DATE) RETURNS text
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_seq public.number_sequences%ROWTYPE;
    v_effective_date date := COALESCE(p_business_date, CURRENT_DATE);
    v_period_key text;
    v_date_segment text;
    v_next_val bigint;
    v_num_text text;
    v_result text;
BEGIN
    SELECT * INTO v_seq
    FROM public.number_sequences
    WHERE seq_code = p_seq_code AND is_active;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Document number sequence % is missing or inactive', p_seq_code;
    END IF;

    v_period_key := CASE v_seq.reset_period
        WHEN 'never' THEN 'ALL'
        WHEN 'yearly' THEN to_char(v_effective_date, 'YYYY')
        WHEN 'monthly' THEN to_char(v_effective_date, 'YYYYMM')
        WHEN 'daily' THEN to_char(v_effective_date, 'YYYYMMDD')
    END;

    v_date_segment := CASE v_seq.date_format
        WHEN '' THEN ''
        ELSE to_char(v_effective_date, v_seq.date_format)
    END;

    INSERT INTO public.number_sequence_counters (seq_code, period_key, last_value, updated_at)
    VALUES (p_seq_code, v_period_key, v_seq.next_start_value, CURRENT_TIMESTAMP)
    ON CONFLICT (seq_code, period_key) DO UPDATE
        SET last_value = GREATEST(
                public.number_sequence_counters.last_value + 1,
                v_seq.next_start_value
            ),
            updated_at = CURRENT_TIMESTAMP
    RETURNING last_value INTO v_next_val;

    v_num_text := lpad(v_next_val::text, GREATEST(length(v_next_val::text), v_seq.pad_length), '0');

    v_result := v_seq.prefix;
    IF v_date_segment <> '' THEN
        v_result := v_result || v_seq.separator || v_date_segment;
    END IF;
    v_result := v_result || v_seq.separator || v_num_text;

    RETURN v_result;
END;
$$;

CREATE OR REPLACE FUNCTION public.generate_invoice_number() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    IF NEW.invoice_number IS NULL THEN
        NEW.invoice_number := public.next_document_number('INVOICE', CURRENT_DATE);
    END IF;
    RETURN NEW;
END;
$$;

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

INSERT INTO public.number_sequence_counters (seq_code, period_key, last_value)
SELECT
    'INVOICE',
    period_key,
    MAX(seq_num)
FROM (
    SELECT
        m[1] AS period_key,
        m[2]::bigint AS seq_num
    FROM public.invoices i
    CROSS JOIN LATERAL regexp_match(i.invoice_number, '^INV-([0-9]{6})-([0-9]+)$') AS m
    UNION ALL
    SELECT
        m[1] AS period_key,
        m[2]::bigint AS seq_num
    FROM public.customer_ledgers cl
    CROSS JOIN LATERAL regexp_match(cl.invoice_number, '^INV-([0-9]{6})-([0-9]+)$') AS m
) existing
GROUP BY period_key
ON CONFLICT (seq_code, period_key) DO UPDATE
    SET last_value = GREATEST(public.number_sequence_counters.last_value, EXCLUDED.last_value),
        updated_at = CURRENT_TIMESTAMP;

-- ----------------------------------------------------------------------------
-- Part 2B: Effective-Dated Tax Schedules (Per-Night Stay Date)
-- ----------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS public.tax_rate_schedules (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    tax_code character varying(40) NOT NULL,
    name character varying(120) NOT NULL,
    rate numeric(10,4) NOT NULL,
    rate_type character varying(20) NOT NULL,
    effective_from date NOT NULL,
    effective_to date,
    effective_period daterange GENERATED ALWAYS AS (daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text)),
    is_active boolean DEFAULT true NOT NULL,
    notes text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT tax_rate_schedules_per_night_max_check CHECK ((((rate_type)::text <> 'fixed_per_night'::text) OR (rate <= (1000)::numeric))),
    CONSTRAINT tax_rate_schedules_percentage_max_check CHECK ((((rate_type)::text <> 'percentage'::text) OR (rate <= (100)::numeric))),
    CONSTRAINT tax_rate_schedules_rate_non_negative_check CHECK ((rate >= (0)::numeric)),
    CONSTRAINT tax_rate_schedules_rate_type_check CHECK (((rate_type)::text = ANY ((ARRAY['percentage'::character varying, 'fixed_per_night'::character varying])::text[]))),
    CONSTRAINT tax_rate_schedules_tax_code_check CHECK (((tax_code)::text = ANY ((ARRAY['SERVICE_TAX'::character varying, 'TOURISM_TAX'::character varying])::text[]))),
    CONSTRAINT tax_rate_schedules_window_check CHECK (((effective_to IS NULL) OR (effective_to >= effective_from)))
);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'tax_rate_schedules_pkey' AND conrelid = 'public.tax_rate_schedules'::regclass
    ) THEN
        ALTER TABLE ONLY public.tax_rate_schedules
            ADD CONSTRAINT tax_rate_schedules_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'tax_rate_schedules_no_overlap' AND conrelid = 'public.tax_rate_schedules'::regclass
    ) THEN
        ALTER TABLE ONLY public.tax_rate_schedules
            ADD CONSTRAINT tax_rate_schedules_no_overlap EXCLUDE USING gist (tax_code WITH =, daterange(effective_from,
                CASE
                    WHEN (effective_to IS NULL) THEN 'infinity'::date
                    ELSE (effective_to + 1)
                END, '[)'::text) WITH &&) WHERE (is_active);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'tax_rate_schedules_created_by_fkey' AND conrelid = 'public.tax_rate_schedules'::regclass
    ) THEN
        ALTER TABLE ONLY public.tax_rate_schedules
            ADD CONSTRAINT tax_rate_schedules_created_by_fkey
            FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'tax_rate_schedules_updated_by_fkey' AND conrelid = 'public.tax_rate_schedules'::regclass
    ) THEN
        ALTER TABLE ONLY public.tax_rate_schedules
            ADD CONSTRAINT tax_rate_schedules_updated_by_fkey
            FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;
END;
$$;

CREATE INDEX IF NOT EXISTS idx_tax_rate_schedules_lookup
    ON public.tax_rate_schedules USING btree (tax_code, effective_from DESC)
    WHERE is_active;

CREATE OR REPLACE TRIGGER update_tax_rate_schedules_updated_at
    BEFORE UPDATE ON public.tax_rate_schedules
    FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();

CREATE OR REPLACE FUNCTION public.resolve_tax_rate(p_tax_code text, p_date date DEFAULT CURRENT_DATE) RETURNS numeric
    LANGUAGE plpgsql STABLE
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_rate numeric;
    v_setting_key text;
    v_fallback numeric;
BEGIN
    SELECT trs.rate
      INTO v_rate
      FROM public.tax_rate_schedules trs
     WHERE trs.tax_code = p_tax_code
       AND trs.is_active
       AND trs.effective_period @> COALESCE(p_date, CURRENT_DATE)
     LIMIT 1;

    IF v_rate IS NOT NULL THEN
        RETURN v_rate;
    END IF;

    v_setting_key := CASE p_tax_code
        WHEN 'SERVICE_TAX' THEN 'service_tax_rate'
        WHEN 'TOURISM_TAX' THEN 'tourism_tax_rate'
        ELSE NULL
    END;
    v_fallback := CASE p_tax_code
        WHEN 'SERVICE_TAX' THEN 8
        WHEN 'TOURISM_TAX' THEN 10
        ELSE 0
    END;

    IF v_setting_key IS NULL THEN
        RETURN 0;
    END IF;

    SELECT COALESCE(
        (
            SELECT CASE
                WHEN trim(value) ~ '^[0-9]+(\.[0-9]+)?$' AND trim(value)::numeric >= 0
                    THEN trim(value)::numeric
                ELSE NULL
            END
            FROM public.system_settings
            WHERE key = v_setting_key
            LIMIT 1
        ),
        v_fallback
    ) INTO v_rate;

    RETURN COALESCE(v_rate, v_fallback);
END;
$$;

CREATE OR REPLACE FUNCTION public.calculate_tourism_tax_for_stay(p_check_in date, p_check_out date) RETURNS numeric
    LANGUAGE sql STABLE
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
    SELECT COALESCE(
        SUM(public.resolve_tax_rate('TOURISM_TAX', stay_night::date)),
        0
    )::numeric(10,2)
    FROM generate_series(
        p_check_in,
        GREATEST(p_check_out - 1, p_check_in),
        interval '1 day'
    ) AS stay_night;
$$;

CREATE OR REPLACE FUNCTION public.enforce_booking_tourism_tax() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $_$
DECLARE
    v_is_tourist BOOLEAN := false;
BEGIN
    SELECT COALESCE(g.tourism_type::text = 'foreign', false)
      INTO v_is_tourist
      FROM public.guests g
     WHERE g.id = NEW.guest_id;

    NEW.is_tourist := COALESCE(v_is_tourist, false);
    NEW.tourism_tax_amount := CASE
        WHEN NEW.is_tourist THEN public.calculate_tourism_tax_for_stay(NEW.check_in_date, NEW.check_out_date)
        ELSE 0
    END;

    RETURN NEW;
END;
$_$;

CREATE OR REPLACE FUNCTION public.run_night_audit(p_audit_date date, p_user_id bigint) RETURNS bigint
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_audit_run_id BIGINT;
    v_bookings_posted INTEGER := 0;
    v_checkins INTEGER := 0;
    v_checkouts INTEGER := 0;
    v_revenue DECIMAL(12, 2) := 0;
    v_rooms_occupied INTEGER := 0;
    v_rooms_available INTEGER := 0;
    v_rooms_reserved INTEGER := 0;
    v_rooms_maintenance INTEGER := 0;
    v_rooms_dirty INTEGER := 0;
    v_total_rooms INTEGER := 0;
    v_occupancy_rate DECIMAL(5, 2) := 0;
    v_booking RECORD;
    v_tax_rate DECIMAL(5, 4) := 0.08;
    v_night_rate DECIMAL(10, 2);
    v_allocated_net DECIMAL(10, 2);
    v_room_charge DECIMAL(10, 2);
    v_service_tax DECIMAL(10, 2);
    v_tourism_tax_per_night DECIMAL(10, 2);
    v_nights INTEGER;
    v_billable_nights INTEGER;
    v_night_discount DECIMAL(10, 2);
    v_base_extra_bed DECIMAL(10, 2);
    v_extra_bed_gross_per_night DECIMAL(10, 2);
    v_extra_bed_charge_per_night DECIMAL(10, 2);
    v_extra_bed_tax DECIMAL(10, 2);
    v_night_total DECIMAL(10, 2);
BEGIN
    IF EXISTS (SELECT 1 FROM night_audit_runs WHERE audit_date = p_audit_date AND status = 'completed') THEN
        RAISE EXCEPTION 'Night audit already completed for date %', p_audit_date;
    END IF;

    v_tax_rate := COALESCE(public.resolve_tax_rate('SERVICE_TAX', p_audit_date), 8) / 100.0;

    INSERT INTO night_audit_runs (audit_date, run_by, status)
    VALUES (p_audit_date, p_user_id, 'in_progress')
    RETURNING id INTO v_audit_run_id;

    FOR v_booking IN
        SELECT b.id, b.booking_number, b.status, b.room_rate, b.total_amount,
               COALESCE(b.discount_amount, 0) as discount_amount,
               b.check_in_date, b.check_out_date, b.guest_id, b.room_id,
               b.daily_rates,
               COALESCE(b.is_complimentary, false) as is_complimentary,
               b.complimentary_start_date,
               b.complimentary_end_date,
               COALESCE(b.complimentary_nights, 0) as complimentary_nights,
               COALESCE(b.is_tourist, false) as is_tourist,
               COALESCE(b.tourism_tax_amount, 0) as tourism_tax_amount,
               COALESCE(b.extra_bed_charge, 0) as extra_bed_charge
        FROM bookings b
        WHERE b.status IN ('checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed')
        AND b.check_in_date <= p_audit_date
        AND b.check_out_date > p_audit_date
        AND NOT EXISTS (
            SELECT 1 FROM night_audit_posted_nights napn
            WHERE napn.booking_id = b.id AND napn.audit_date = p_audit_date
        )
    LOOP
        v_nights := GREATEST((v_booking.check_out_date - v_booking.check_in_date), 1);

        IF v_booking.is_complimentary
           AND ((v_booking.complimentary_start_date IS NOT NULL
                 AND v_booking.complimentary_end_date IS NOT NULL
                 AND p_audit_date >= v_booking.complimentary_start_date
                 AND p_audit_date < v_booking.complimentary_end_date)
                OR v_booking.total_amount <= 0) THEN
            v_night_rate := 0;
        ELSE
            SELECT vra.net_amount
              INTO v_allocated_net
              FROM voucher_redemption_allocations vra
              JOIN voucher_redemptions vr ON vr.id = vra.redemption_id
             WHERE vra.booking_id = v_booking.id
               AND vra.stay_date = p_audit_date
               AND vr.status = 'applied'
             LIMIT 1;

            IF FOUND THEN
                v_night_rate := v_allocated_net;
            ELSE
                IF v_booking.daily_rates IS NOT NULL
                   AND v_booking.daily_rates ? p_audit_date::TEXT THEN
                    v_night_rate := (v_booking.daily_rates ->> p_audit_date::TEXT)::DECIMAL;
                ELSE
                    v_night_rate := v_booking.room_rate;
                END IF;

                IF v_booking.discount_amount > 0 THEN
                    v_billable_nights := GREATEST(v_nights - LEAST(v_booking.complimentary_nights, v_nights), 1);
                    v_night_discount := ROUND(v_booking.discount_amount / v_billable_nights, 2);
                    v_night_rate := GREATEST(v_night_rate - v_night_discount, 0);
                END IF;
            END IF;
        END IF;

        v_room_charge := ROUND(v_night_rate / (1 + v_tax_rate), 2);
        v_service_tax := v_night_rate - v_room_charge;

        v_tourism_tax_per_night := 0;
        IF v_booking.is_tourist AND v_booking.tourism_tax_amount > 0 THEN
            v_tourism_tax_per_night := ROUND(v_booking.tourism_tax_amount / v_nights, 2);
        END IF;

        v_extra_bed_gross_per_night := 0;
        v_extra_bed_charge_per_night := 0;
        v_extra_bed_tax := 0;
        IF v_booking.extra_bed_charge > 0 THEN
            v_base_extra_bed := ROUND(v_booking.extra_bed_charge / v_nights, 2);
            IF p_audit_date = v_booking.check_out_date - 1 THEN
                v_extra_bed_gross_per_night := GREATEST(v_booking.extra_bed_charge - v_base_extra_bed * (v_nights - 1), 0);
            ELSE
                v_extra_bed_gross_per_night := v_base_extra_bed;
            END IF;
            v_extra_bed_charge_per_night := ROUND(v_extra_bed_gross_per_night / (1 + v_tax_rate), 2);
            v_extra_bed_tax := v_extra_bed_gross_per_night - v_extra_bed_charge_per_night;
        END IF;

        v_night_total := v_night_rate + v_extra_bed_gross_per_night + v_tourism_tax_per_night;

        INSERT INTO night_audit_posted_nights
            (booking_id, audit_date, room_rate, room_charge, service_tax, tourism_tax,
             extra_bed_charge, extra_bed_tax, total_posted, audit_run_id, posted_by)
        VALUES
            (v_booking.id, p_audit_date, v_night_rate, v_room_charge, v_service_tax,
             v_tourism_tax_per_night, v_extra_bed_charge_per_night, v_extra_bed_tax,
             v_night_total, v_audit_run_id, p_user_id);

        INSERT INTO night_audit_details (audit_run_id, booking_id, record_type, action, data)
        VALUES (v_audit_run_id, v_booking.id, 'booking', 'night_posted',
            jsonb_build_object(
                'status', v_booking.status,
                'room_rate', v_booking.room_rate,
                'night_rate', v_night_rate,
                'has_daily_rates', (v_booking.daily_rates IS NOT NULL),
                'night_date', p_audit_date,
                'room_charge', v_room_charge,
                'service_tax', v_service_tax,
                'tourism_tax', v_tourism_tax_per_night,
                'extra_bed_charge', v_extra_bed_charge_per_night,
                'extra_bed_tax', v_extra_bed_tax,
                'check_in_date', v_booking.check_in_date,
                'check_out_date', v_booking.check_out_date
            )
        );

        v_bookings_posted := v_bookings_posted + 1;
        v_revenue := v_revenue + v_night_total;
    END LOOP;

    -- Same-day checkout (hourly stays)
    FOR v_booking IN
        SELECT b.id, b.booking_number, b.status, b.room_rate, b.total_amount,
               COALESCE(b.discount_amount, 0) as discount_amount,
               b.check_in_date, b.check_out_date, b.guest_id, b.room_id,
               b.daily_rates,
               COALESCE(b.is_complimentary, false) as is_complimentary,
               COALESCE(b.is_tourist, false) as is_tourist,
               COALESCE(b.tourism_tax_amount, 0) as tourism_tax_amount,
               COALESCE(b.extra_bed_charge, 0) as extra_bed_charge
        FROM bookings b
        WHERE b.status IN ('checked_out', 'completed')
        AND b.check_in_date = p_audit_date
        AND b.check_out_date = p_audit_date
        AND NOT EXISTS (
            SELECT 1 FROM night_audit_posted_nights napn
            WHERE napn.booking_id = b.id AND napn.audit_date = p_audit_date
        )
    LOOP
        IF v_booking.is_complimentary AND v_booking.total_amount <= 0 THEN
            v_night_rate := 0;
        ELSE
            SELECT vra.net_amount
              INTO v_allocated_net
              FROM voucher_redemption_allocations vra
              JOIN voucher_redemptions vr ON vr.id = vra.redemption_id
             WHERE vra.booking_id = v_booking.id
               AND vra.stay_date = p_audit_date
               AND vr.status = 'applied'
             LIMIT 1;

            IF FOUND THEN
                v_night_rate := v_allocated_net;
            ELSE
                IF v_booking.daily_rates IS NOT NULL
                   AND v_booking.daily_rates ? p_audit_date::TEXT THEN
                    v_night_rate := (v_booking.daily_rates ->> p_audit_date::TEXT)::DECIMAL;
                ELSE
                    v_night_rate := v_booking.room_rate;
                END IF;

                IF v_booking.discount_amount > 0 THEN
                    v_night_rate := GREATEST(v_night_rate - v_booking.discount_amount, 0);
                END IF;
            END IF;
        END IF;

        v_room_charge := ROUND(v_night_rate / (1 + v_tax_rate), 2);
        v_service_tax := v_night_rate - v_room_charge;

        v_tourism_tax_per_night := 0;
        IF v_booking.is_tourist AND v_booking.tourism_tax_amount > 0 THEN
            v_tourism_tax_per_night := v_booking.tourism_tax_amount;
        END IF;

        v_extra_bed_gross_per_night := 0;
        v_extra_bed_charge_per_night := 0;
        v_extra_bed_tax := 0;
        IF v_booking.extra_bed_charge > 0 THEN
            v_extra_bed_gross_per_night := v_booking.extra_bed_charge;
            v_extra_bed_charge_per_night := ROUND(v_extra_bed_gross_per_night / (1 + v_tax_rate), 2);
            v_extra_bed_tax := v_extra_bed_gross_per_night - v_extra_bed_charge_per_night;
        END IF;

        v_night_total := v_night_rate + v_extra_bed_gross_per_night + v_tourism_tax_per_night;

        INSERT INTO night_audit_posted_nights
            (booking_id, audit_date, room_rate, room_charge, service_tax, tourism_tax,
             extra_bed_charge, extra_bed_tax, total_posted, audit_run_id, posted_by)
        VALUES
            (v_booking.id, p_audit_date, v_night_rate, v_room_charge, v_service_tax,
             v_tourism_tax_per_night, v_extra_bed_charge_per_night, v_extra_bed_tax,
             v_night_total, v_audit_run_id, p_user_id);

        INSERT INTO night_audit_details (audit_run_id, booking_id, record_type, action, data)
        VALUES (v_audit_run_id, v_booking.id, 'booking', 'night_posted',
            jsonb_build_object(
                'status', v_booking.status,
                'room_rate', v_booking.room_rate,
                'night_rate', v_night_rate,
                'has_daily_rates', (v_booking.daily_rates IS NOT NULL),
                'night_date', p_audit_date,
                'room_charge', v_room_charge,
                'service_tax', v_service_tax,
                'tourism_tax', v_tourism_tax_per_night,
                'extra_bed_charge', v_extra_bed_charge_per_night,
                'extra_bed_tax', v_extra_bed_tax,
                'check_in_date', v_booking.check_in_date,
                'check_out_date', v_booking.check_out_date
            )
        );

        v_bookings_posted := v_bookings_posted + 1;
        v_revenue := v_revenue + v_night_total;
    END LOOP;

    SELECT COUNT(*) INTO v_checkins FROM bookings
    WHERE status IN ('checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed')
      AND check_in_date = p_audit_date;

    SELECT COUNT(*) INTO v_checkouts FROM bookings
    WHERE status IN ('checked_out', 'completed')
    AND COALESCE((actual_check_out AT TIME ZONE COALESCE((SELECT value FROM system_settings WHERE key = 'timezone'), 'UTC'))::date, check_out_date) = p_audit_date;

    SELECT COUNT(*) INTO v_total_rooms FROM rooms WHERE is_active = true;

    SELECT
        COUNT(*) FILTER (WHERE status = 'available'),
        COUNT(*) FILTER (WHERE status = 'occupied'),
        COUNT(*) FILTER (WHERE status = 'reserved'),
        COUNT(*) FILTER (WHERE status IN ('maintenance', 'out_of_order')),
        COUNT(*) FILTER (WHERE status IN ('dirty', 'cleaning', 'reserved_dirty'))
    INTO v_rooms_available, v_rooms_occupied, v_rooms_reserved, v_rooms_maintenance, v_rooms_dirty
    FROM rooms
    WHERE is_active = true;

    SELECT COUNT(DISTINCT r.id) INTO v_rooms_occupied
    FROM rooms r
    JOIN bookings b ON r.id = b.room_id
    WHERE r.is_active = true
      AND b.status IN ('checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed')
      AND b.check_in_date <= p_audit_date
      AND b.check_out_date > p_audit_date;

    IF v_total_rooms > 0 THEN
        v_occupancy_rate := ROUND((v_rooms_occupied::DECIMAL / v_total_rooms) * 100, 2);
    END IF;

    UPDATE rooms
    SET last_posted_status = status, last_posted_date = p_audit_date;

    UPDATE night_audit_runs
    SET status = 'completed',
        total_bookings_posted = v_bookings_posted,
        total_checkins = v_checkins,
        total_checkouts = v_checkouts,
        total_revenue = v_revenue,
        total_rooms_occupied = v_rooms_occupied,
        total_rooms_available = v_rooms_available,
        occupancy_rate = v_occupancy_rate,
        rooms_available = v_rooms_available,
        rooms_occupied = v_rooms_occupied,
        rooms_reserved = v_rooms_reserved,
        rooms_maintenance = v_rooms_maintenance,
        rooms_dirty = v_rooms_dirty,
        run_at = CURRENT_TIMESTAMP
    WHERE id = v_audit_run_id;

    RETURN v_audit_run_id;
END;
$$;

INSERT INTO public.tax_rate_schedules (
    tax_code, name, rate, rate_type, effective_from, effective_to, is_active, notes
)
SELECT
    'SERVICE_TAX',
    'Standard Service Tax',
    COALESCE(
        (
            SELECT CASE
                WHEN trim(value) ~ '^[0-9]+(\.[0-9]+)?$' AND trim(value)::numeric BETWEEN 0 AND 100
                    THEN trim(value)::numeric(10,4)
                ELSE NULL
            END
            FROM public.system_settings
            WHERE key = 'service_tax_rate'
            LIMIT 1
        ),
        8.0000
    ),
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
    COALESCE(
        (
            SELECT CASE
                WHEN trim(value) ~ '^[0-9]+(\.[0-9]+)?$' AND trim(value)::numeric BETWEEN 0 AND 1000
                    THEN trim(value)::numeric(10,4)
                ELSE NULL
            END
            FROM public.system_settings
            WHERE key = 'tourism_tax_rate'
            LIMIT 1
        ),
        10.0000
    ),
    'fixed_per_night',
    DATE '2000-01-01',
    NULL,
    true,
    'Baseline rate migrated from system_settings.tourism_tax_rate'
WHERE NOT EXISTS (
    SELECT 1 FROM public.tax_rate_schedules WHERE tax_code = 'TOURISM_TAX'
);

-- ----------------------------------------------------------------------------
-- Part 2C: Non-Overlap GiST Exclusion Guards on Rate & Channel Rule Tables
-- ----------------------------------------------------------------------------

DO $$
DECLARE
    v_conflicts text;
BEGIN
    SELECT string_agg(format('(%s,%s)', a.id, b.id), ', ')
      INTO v_conflicts
      FROM public.room_rates a
      JOIN public.room_rates b
        ON a.id < b.id
       AND a.rate_plan_id = b.rate_plan_id
       AND a.room_type_id = b.room_type_id
       AND daterange(a.effective_from, CASE WHEN a.effective_to IS NULL THEN 'infinity'::date ELSE a.effective_to + 1 END, '[)')
        && daterange(b.effective_from, CASE WHEN b.effective_to IS NULL THEN 'infinity'::date ELSE b.effective_to + 1 END, '[)');
    IF v_conflicts IS NOT NULL THEN
        RAISE EXCEPTION 'Cannot add room_rates_no_overlap constraint; resolve conflicting row ids first: %', v_conflicts;
    END IF;

    SELECT string_agg(format('(%s,%s)', a.id, b.id), ', ')
      INTO v_conflicts
      FROM public.channel_pricing_rules a
      JOIN public.channel_pricing_rules b
        ON a.id < b.id
       AND a.is_active AND b.is_active
       AND a.channel_id = b.channel_id
       AND COALESCE(a.room_type_id, 0) = COALESCE(b.room_type_id, 0)
       AND COALESCE(a.rate_plan_id, 0) = COALESCE(b.rate_plan_id, 0)
       AND a.priority = b.priority
       AND daterange(a.effective_from, CASE WHEN a.effective_to IS NULL THEN 'infinity'::date ELSE a.effective_to + 1 END, '[)')
        && daterange(b.effective_from, CASE WHEN b.effective_to IS NULL THEN 'infinity'::date ELSE b.effective_to + 1 END, '[)');
    IF v_conflicts IS NOT NULL THEN
        RAISE EXCEPTION 'Cannot add channel_pricing_rules_no_overlap constraint; resolve conflicting row ids first: %', v_conflicts;
    END IF;

    SELECT string_agg(format('(%s,%s)', a.id, b.id), ', ')
      INTO v_conflicts
      FROM public.channel_commission_rules a
      JOIN public.channel_commission_rules b
        ON a.id < b.id
       AND a.is_active AND b.is_active
       AND a.channel_id = b.channel_id
       AND a.priority = b.priority
       AND daterange(a.effective_from, CASE WHEN a.effective_to IS NULL THEN 'infinity'::date ELSE a.effective_to + 1 END, '[)')
        && daterange(b.effective_from, CASE WHEN b.effective_to IS NULL THEN 'infinity'::date ELSE b.effective_to + 1 END, '[)');
    IF v_conflicts IS NOT NULL THEN
        RAISE EXCEPTION 'Cannot add channel_commission_rules_no_overlap constraint; resolve conflicting row ids first: %', v_conflicts;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'room_rates_no_overlap' AND conrelid = 'public.room_rates'::regclass
    ) THEN
        ALTER TABLE ONLY public.room_rates
            ADD CONSTRAINT room_rates_no_overlap EXCLUDE USING gist (
                rate_plan_id WITH =,
                room_type_id WITH =,
                daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text) WITH &&
            );
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'channel_pricing_rules_no_overlap' AND conrelid = 'public.channel_pricing_rules'::regclass
    ) THEN
        ALTER TABLE ONLY public.channel_pricing_rules
            ADD CONSTRAINT channel_pricing_rules_no_overlap EXCLUDE USING gist (
                channel_id WITH =,
                COALESCE(room_type_id, (0)::bigint) WITH =,
                COALESCE(rate_plan_id, (0)::bigint) WITH =,
                priority WITH =,
                daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text) WITH &&
            ) WHERE (is_active);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'channel_commission_rules_no_overlap' AND conrelid = 'public.channel_commission_rules'::regclass
    ) THEN
        ALTER TABLE ONLY public.channel_commission_rules
            ADD CONSTRAINT channel_commission_rules_no_overlap EXCLUDE USING gist (
                channel_id WITH =,
                priority WITH =,
                daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text) WITH &&
            ) WHERE (is_active);
    END IF;
END;
$$;

-- ----------------------------------------------------------------------------
-- Data Transfer Allowlist & Runtime Privileges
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

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'hotel_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.number_sequences TO hotel_app;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.number_sequence_counters TO hotel_app;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.tax_rate_schedules TO hotel_app;
        GRANT USAGE, SELECT, UPDATE ON SEQUENCE public.tax_rate_schedules_id_seq TO hotel_app;
    END IF;
END;
$$;
