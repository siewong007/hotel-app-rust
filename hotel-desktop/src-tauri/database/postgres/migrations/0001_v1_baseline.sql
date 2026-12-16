-- Hotel App PostgreSQL generation 1 / version 1 baseline.
-- Fresh databases only. Generated from the converged PostgreSQL 19 schema.
\set ON_ERROR_STOP on

BEGIN;
DO $$
DECLARE
    server_version_num integer := current_setting('server_version_num')::integer;
BEGIN
    IF server_version_num < 190000 THEN
        RAISE EXCEPTION
            'Hotel App requires PostgreSQL 19 or newer; connected server_version_num is %',
            server_version_num;
    END IF;
END;
$$;

SET check_function_bodies = false;
--
-- Name: app; Type: SCHEMA; Schema: -; Owner: -
--

CREATE SCHEMA app;


--
-- Name: btree_gist; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS btree_gist WITH SCHEMA public;


--
-- Name: EXTENSION btree_gist; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON EXTENSION btree_gist IS 'support for indexing common datatypes in GiST';


--
-- Name: pg_stat_statements; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS pg_stat_statements WITH SCHEMA public;


--
-- Name: EXTENSION pg_stat_statements; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON EXTENSION pg_stat_statements IS 'track planning and execution statistics of all SQL statements executed';


--
-- Name: pg_trgm; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public;


--
-- Name: EXTENSION pg_trgm; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON EXTENSION pg_trgm IS 'text similarity measurement and index searching based on trigrams';


--
-- Name: guest_type; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.guest_type AS ENUM (
    'member',
    'non_member'
);


--
-- Name: identificationtype; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.identificationtype AS ENUM (
    'passport',
    'drivers_license',
    'national_id',
    'other'
);


--
-- Name: tourism_type; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.tourism_type AS ENUM (
    'local',
    'foreign'
);


--
-- Name: usertype; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.usertype AS ENUM (
    'staff',
    'guest'
);


--
-- Name: auto_check_in_reservations(date); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.auto_check_in_reservations(p_date date) RETURNS integer
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_count INTEGER;
    v_booking RECORD;
BEGIN
    v_count := 0;

    -- Find all confirmed bookings whose check-in date has arrived or passed
    FOR v_booking IN
        SELECT b.id, b.room_id
        FROM bookings b
        WHERE b.status = 'confirmed'
          AND b.check_in_date <= p_date
          AND b.check_out_date > p_date
    LOOP
        -- Update booking status to auto_checked_in
        UPDATE bookings
        SET status = 'auto_checked_in',
            updated_at = CURRENT_TIMESTAMP
        WHERE id = v_booking.id;

        -- Update the corresponding room to occupied
        UPDATE rooms
        SET status = 'occupied'
        WHERE id = v_booking.room_id;

        v_count := v_count + 1;
    END LOOP;

    RETURN v_count;
END;
$$;


--
-- Name: FUNCTION auto_check_in_reservations(p_date date); Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON FUNCTION public.auto_check_in_reservations(p_date date) IS 'Auto-checks-in confirmed reservations whose check-in date is on or before the given date (and check-out date is still in the future). Updates booking status to auto_checked_in and room status to occupied. Returns the number of bookings processed. Intended to be called by night audit or a scheduled task.';


--
-- Name: calculate_booking_total(numeric, integer, numeric, numeric); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.calculate_booking_total(p_room_rate numeric, p_nights integer, p_tax_rate numeric DEFAULT 0.10, p_discount numeric DEFAULT 0) RETURNS TABLE(subtotal numeric, tax numeric, total numeric)
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    RETURN QUERY
    SELECT
        (p_room_rate * p_nights) - p_discount as subtotal,
        ((p_room_rate * p_nights) - p_discount) * p_tax_rate as tax,
        ((p_room_rate * p_nights) - p_discount) * (1 + p_tax_rate) as total;
END;
$$;


--
-- Name: calculate_booking_total_extended(numeric, integer, numeric, numeric, numeric, boolean, numeric, numeric); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.calculate_booking_total_extended(p_room_rate numeric, p_nights integer, p_tax_rate numeric DEFAULT 0.10, p_discount numeric DEFAULT 0, p_tourism_tax_per_night numeric DEFAULT 0, p_is_tourist boolean DEFAULT false, p_extra_bed_charge numeric DEFAULT 0, p_late_checkout_penalty numeric DEFAULT 0) RETURNS TABLE(subtotal numeric, service_tax numeric, tourism_tax numeric, extra_bed_total numeric, penalty_total numeric, total numeric)
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_room_subtotal DECIMAL;
    v_service_tax DECIMAL;
    v_tourism_tax DECIMAL;
BEGIN
    v_room_subtotal := (p_room_rate * p_nights) - p_discount;
    v_service_tax := v_room_subtotal * p_tax_rate;
    v_tourism_tax := CASE WHEN p_is_tourist THEN p_tourism_tax_per_night * p_nights ELSE 0 END;
    RETURN QUERY SELECT v_room_subtotal, v_service_tax, v_tourism_tax, p_extra_bed_charge, p_late_checkout_penalty,
        v_room_subtotal + v_service_tax + v_tourism_tax + p_extra_bed_charge + p_late_checkout_penalty;
END;
$$;


--
-- Name: calculate_tourism_tax_for_stay(date, date); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.calculate_tourism_tax_for_stay(p_check_in date, p_check_out date) RETURNS numeric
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


--
-- Name: cleanup_expired_challenges(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.cleanup_expired_challenges() RETURNS void
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    DELETE FROM passkey_challenges WHERE expires_at < CURRENT_TIMESTAMP;
END;
$$;


--
-- Name: cleanup_expired_sessions(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.cleanup_expired_sessions() RETURNS void
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    UPDATE user_sessions
    SET is_active = false
    WHERE expires_at < CURRENT_TIMESTAMP AND is_active = true;

    DELETE FROM refresh_tokens
    WHERE expires_at < CURRENT_TIMESTAMP AND is_revoked = false;
END;
$$;


--
-- Name: enforce_booking_tourism_tax(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.enforce_booking_tourism_tax() RETURNS trigger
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


--
-- Name: ensure_audit_logs_partition(date); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.ensure_audit_logs_partition(p_month date) RETURNS void
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    SET "TimeZone" TO 'UTC'
    AS $$
DECLARE
    start_date date := date_trunc('month', p_month)::date;
    end_date   date := (date_trunc('month', p_month) + INTERVAL '1 month')::date;
    start_ts   timestamptz := (start_date::timestamp AT TIME ZONE 'UTC');
    end_ts     timestamptz := (end_date::timestamp AT TIME ZONE 'UTC');
    part_name  text := format('audit_logs_%s', to_char(start_date, 'YYYY_MM'));
    late_month boolean;
BEGIN
    IF p_month IS NULL
       OR NOT isfinite(p_month)
       OR p_month < DATE '2020-01-01'
       OR p_month > DATE '2100-12-31' THEN
        RAISE EXCEPTION 'Invalid partition month' USING ERRCODE = '22023';
    END IF;
    PERFORM pg_advisory_xact_lock(hashtext('audit_logs_partition:' || to_char(start_date, 'YYYY_MM')));
    LOCK TABLE public.audit_logs_default IN SHARE ROW EXCLUSIVE MODE;
    -- Schema-qualify the DDL: the pinned search_path puts pg_catalog first, so
    -- an unqualified CREATE TABLE would (illegally) target the system catalog.
    IF NOT EXISTS (
        SELECT 1 FROM pg_class
        WHERE relname = part_name AND relnamespace = 'public'::regnamespace
    ) THEN
        late_month := EXISTS (
            SELECT 1
            FROM public.audit_logs_default
            WHERE created_at >= start_ts
              AND created_at < end_ts
        );
        IF late_month THEN
            EXECUTE 'ALTER TABLE public.audit_logs DETACH PARTITION public.audit_logs_default';
        END IF;
        EXECUTE format(
            'CREATE TABLE public.%I PARTITION OF public.audit_logs FOR VALUES FROM (%L) TO (%L)',
            part_name, start_ts, end_ts
        );
        IF late_month THEN
            WITH moved AS (
                DELETE FROM public.audit_logs_default
                WHERE created_at >= start_ts
                  AND created_at < end_ts
                RETURNING *
            )
            INSERT INTO public.audit_logs OVERRIDING SYSTEM VALUE
            SELECT * FROM moved;
            EXECUTE 'ALTER TABLE public.audit_logs ATTACH PARTITION public.audit_logs_default DEFAULT';
        END IF;
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'hotel_app') THEN
            EXECUTE format(
                'REVOKE UPDATE, DELETE, TRUNCATE ON public.%I FROM hotel_app',
                part_name
            );
        END IF;
    END IF;
END;
$$;


--
-- Name: FUNCTION ensure_audit_logs_partition(p_month date); Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON FUNCTION public.ensure_audit_logs_partition(p_month date) IS 'Idempotently creates the monthly audit_logs partition covering the given month. When a month is created late, its rows already in the DEFAULT partition move into it unchanged (detach the default, create the month, move the rows, reattach) without enabling app.allow_audit_mutation. Pre-create months during maintenance: that late path locks audit_logs exclusively and scans the default.';


--
-- Name: ensure_audit_logs_truncate_guards(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.ensure_audit_logs_truncate_guards() RETURNS integer
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    partition_row record;
    guarded integer := 0;
BEGIN
    -- TRUNCATE triggers can only be statement-level, and PostgreSQL clones
    -- row triggers to partitions but not statement triggers, so a TRUNCATE
    -- that names a partition never reaches the guard on audit_logs. Give each
    -- partition its own. Schema-qualify the DDL: the pinned search_path puts
    -- pg_catalog first. OR REPLACE keeps two concurrent callers from failing
    -- on the same partition.
    FOR partition_row IN
        SELECT partition_schema.nspname AS schema_name,
               partition_table.relname AS table_name
        FROM pg_inherits AS link
        JOIN pg_class AS partition_table ON partition_table.oid = link.inhrelid
        JOIN pg_namespace AS partition_schema
          ON partition_schema.oid = partition_table.relnamespace
        WHERE link.inhparent = 'public.audit_logs'::regclass
          AND NOT EXISTS (
              SELECT 1
              FROM pg_trigger AS guard
              WHERE guard.tgrelid = partition_table.oid
                AND guard.tgname = 'trg_audit_logs_no_truncate'
          )
        ORDER BY partition_table.relname
    LOOP
        EXECUTE format(
            'CREATE OR REPLACE TRIGGER trg_audit_logs_no_truncate BEFORE TRUNCATE ON %I.%I FOR EACH STATEMENT EXECUTE FUNCTION public.prevent_audit_log_mutation()',
            partition_row.schema_name, partition_row.table_name
        );
        guarded := guarded + 1;
    END LOOP;
    RETURN guarded;
END;
$$;


--
-- Name: FUNCTION ensure_audit_logs_truncate_guards(); Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON FUNCTION public.ensure_audit_logs_truncate_guards() IS 'Adds the statement-level BEFORE TRUNCATE trigger trg_audit_logs_no_truncate to every audit_logs partition that lacks it and returns how many it added. PostgreSQL does not clone statement triggers to partitions, so a TRUNCATE that names a partition skips the guard on audit_logs. Partition upkeep calls this after ensure_audit_logs_partition(); a partition created any other way is guarded on the next call.';


--
-- Name: prevent_audit_log_mutation(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.prevent_audit_log_mutation() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    -- Escape hatch for fixture cleanup only: integration tests set this GUC
    -- per pooled connection as the table owner so they can purge rows they
    -- wrote. Nothing in the application sets it, and unprivileged runtime roles
    -- such as `hotel_app` are rejected even if they run SET LOCAL.
    IF current_setting('app.allow_audit_mutation', true) IS DISTINCT FROM 'on'
       OR NOT pg_has_role(
           current_user,
           (SELECT relowner FROM pg_catalog.pg_class WHERE oid = 'public.audit_logs'::regclass),
           'USAGE'
       ) THEN
        RAISE EXCEPTION 'audit_logs is append-only: UPDATE and DELETE are forbidden';
    END IF;
    -- A BEFORE ROW trigger that returns NULL silently skips its row, so with
    -- the escape hatch open the row must be handed back for the UPDATE or
    -- DELETE to happen. Statement-level calls ignore the return value.
    IF TG_LEVEL = 'ROW' THEN
        IF TG_OP = 'DELETE' THEN
            RETURN OLD;
        END IF;
        RETURN NEW;
    END IF;
    RETURN NULL;
END;
$$;


--
-- Name: FUNCTION prevent_audit_log_mutation(); Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON FUNCTION public.prevent_audit_log_mutation() IS 'Trigger body that makes audit_logs append-only even for the table owner. It runs per statement on audit_logs (UPDATE, DELETE, TRUNCATE), per row on every partition through the row trigger PostgreSQL clones from audit_logs (UPDATE, DELETE), and per statement on each partition for TRUNCATE, which ensure_audit_logs_truncate_guards() adds. A statement that names a partition fires only that partition''s triggers. REVOKE cannot help here because the application connects as the owner, and owners bypass privilege checks; a BEFORE trigger is the only enforcement that applies.';


--
-- Name: hotel_currency(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.hotel_currency() RETURNS character varying
    LANGUAGE sql STABLE
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
    SELECT COALESCE(
        (SELECT upper(btrim(s.value))
           FROM public.system_settings s
          WHERE s.key = 'currency'
            AND btrim(s.value) ~ '^[A-Za-z]{3}$'
          LIMIT 1),
        'MYR'
    )::character varying(3)
$$;


--
-- Name: fill_booking_currency(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.fill_booking_currency() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    IF NEW.currency IS NULL OR btrim(NEW.currency) = '' THEN
        NEW.currency := public.hotel_currency();
    END IF;
    RETURN NEW;
END;
$$;


--
-- Name: fill_currency_from_booking(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.fill_currency_from_booking() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    IF NEW.currency IS NULL OR btrim(NEW.currency) = '' THEN
        SELECT NULLIF(btrim(b.currency), '') INTO NEW.currency
          FROM public.bookings b
         WHERE b.id = NEW.booking_id;
        NEW.currency := COALESCE(NEW.currency, public.hotel_currency());
    END IF;
    RETURN NEW;
END;
$$;


--
-- Name: gen_uuidv7(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.gen_uuidv7() RETURNS uuid
    LANGUAGE sql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$SELECT pg_catalog.uuidv7()$$;


--
-- Name: FUNCTION gen_uuidv7(); Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON FUNCTION public.gen_uuidv7() IS 'Time-ordered native UUIDv7 for the PostgreSQL 19 baseline. Prefer this for new UUID defaults so writes land sequentially in btree pages.';


--
-- Name: generate_folio_number(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.generate_folio_number() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_id_text TEXT;
BEGIN
    IF NEW.folio_number IS NULL THEN
        v_id_text := NEW.id::TEXT;
        NEW.folio_number := CASE NEW.folio_type
            WHEN 'guest_folio' THEN 'GF-'
            WHEN 'master_folio' THEN 'MF-'
            WHEN 'city_ledger' THEN 'CL-'
            WHEN 'group_folio' THEN 'GP-'
            WHEN 'ar_ledger' THEN 'AR-'
            ELSE 'TX-'
        END || TO_CHAR(CURRENT_DATE, 'YYYYMMDD') || '-' || LPAD(v_id_text, GREATEST(LENGTH(v_id_text), 6), '0');
    END IF;
    IF NEW.net_amount IS NULL THEN
        NEW.net_amount := NEW.amount - COALESCE(NEW.tax_amount, 0) - COALESCE(NEW.service_charge, 0);
    END IF;
    IF NEW.is_posted = TRUE AND NEW.posted_at IS NULL THEN
        NEW.posted_at := CURRENT_TIMESTAMP;
    END IF;
    RETURN NEW;
END;
$$;


--
-- Name: generate_invoice_number(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.generate_invoice_number() RETURNS trigger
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


--
-- Name: get_unposted_bookings(date); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.get_unposted_bookings(p_audit_date date) RETURNS TABLE(booking_id bigint, booking_number character varying, guest_name text, room_number character varying, check_in_date date, check_out_date date, status character varying, total_amount numeric)
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    RETURN QUERY
    SELECT
        b.id as booking_id,
        b.booking_number,
        CASE
            WHEN NULLIF(BTRIM(g.first_name), '') IS NOT NULL
                 AND NULLIF(BTRIM(g.last_name), '') IS NOT NULL
            THEN BTRIM(g.first_name) || ' ' || BTRIM(g.last_name)
            ELSE COALESCE(BTRIM(g.nick_name), '')
        END as guest_name,
        r.room_number,
        b.check_in_date,
        b.check_out_date,
        b.status,
        b.total_amount
    FROM bookings b
    JOIN guests g ON b.guest_id = g.id
    JOIN rooms r ON b.room_id = r.id
    WHERE b.is_posted = FALSE
    AND (
        (b.check_in_date <= p_audit_date AND b.check_out_date > p_audit_date)
        OR (b.check_out_date = p_audit_date AND b.status IN ('checked_out', 'completed'))
        OR (DATE(b.created_at) = p_audit_date OR DATE(b.updated_at) = p_audit_date)
    )
    AND b.status IN ('checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed')
    ORDER BY b.check_in_date;
END;
$$;


--
-- Name: increment_failed_login(character varying); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.increment_failed_login(user_email character varying) RETURNS void
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    UPDATE users
    SET failed_login_attempts = failed_login_attempts + 1,
        is_locked = CASE
            WHEN failed_login_attempts >= 4 THEN true
            ELSE false
        END,
        locked_until = CASE
            WHEN failed_login_attempts >= 4 THEN CURRENT_TIMESTAMP + INTERVAL '30 minutes'
            ELSE NULL
        END
    WHERE email = user_email;
END;
$$;


--
-- Name: next_document_number(text, date); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.next_document_number(p_seq_code text, p_business_date date DEFAULT CURRENT_DATE) RETURNS text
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


--
-- Name: reconcile_room_holds(bigint); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reconcile_room_holds(p_room_id bigint DEFAULT NULL::bigint) RETURNS TABLE(room_id bigint, room_number character varying, old_status character varying, new_status character varying)
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_room RECORD;
    v_desired VARCHAR(20);
    v_in_house BOOLEAN;
    v_arrival_id BIGINT;
    v_arrival_in DATE;
    v_arrival_out DATE;
    v_reason TEXT;
BEGIN
    FOR v_room IN
        SELECT r.id, r.room_number, r.status
        FROM public.rooms r
        WHERE r.is_active = true
          AND r.status IN ('available', 'reserved', 'dirty', 'reserved_dirty')
          AND (p_room_id IS NULL OR r.id = p_room_id)
        ORDER BY r.id
        FOR UPDATE OF r
    LOOP
        SELECT EXISTS (
            SELECT 1 FROM public.bookings b
            WHERE b.room_id = v_room.id
              AND b.status IN ('checked_in', 'auto_checked_in', 'late_checkout')
              AND b.check_in_date <= CURRENT_DATE
              AND b.check_out_date >= CURRENT_DATE
        ) INTO v_in_house;

        v_arrival_id := NULL;
        v_arrival_in := NULL;
        v_arrival_out := NULL;
        SELECT b.id, b.check_in_date, b.check_out_date
          INTO v_arrival_id, v_arrival_in, v_arrival_out
          FROM public.bookings b
         WHERE b.room_id = v_room.id
           AND b.status IN ('confirmed', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary')
           AND b.check_in_date <= CURRENT_DATE
           AND b.check_out_date >= CURRENT_DATE
         ORDER BY b.check_in_date, b.id
         LIMIT 1;

        IF v_room.status IN ('available', 'reserved') AND v_in_house THEN
            v_desired := 'occupied';
            v_reason := 'Guest in house';
        ELSIF v_room.status IN ('available', 'reserved') THEN
            v_desired := CASE WHEN v_arrival_id IS NULL THEN 'available' ELSE 'reserved' END;
        ELSE
            v_desired := CASE WHEN v_arrival_id IS NULL THEN 'dirty' ELSE 'reserved_dirty' END;
        END IF;

        IF v_desired <> v_room.status THEN
            IF v_desired IN ('reserved', 'reserved_dirty') THEN
                v_reason := 'Arrival day - Booking #' || v_arrival_id;
            ELSIF v_desired IN ('available', 'dirty') THEN
                v_reason := 'No arrival today - reservation hold released';
            END IF;

            INSERT INTO public.room_status_change_log (room_id, from_status, to_status, trigger_source, booking_id, reason)
            VALUES (v_room.id, v_room.status, v_desired, 'reconcile_room_holds', v_arrival_id, v_reason);

            UPDATE public.rooms AS r
               SET status = v_desired,
                   status_notes = v_reason,
                   reserved_start_date = CASE WHEN v_desired IN ('reserved', 'reserved_dirty')
                       THEN v_arrival_in::timestamp AT TIME ZONE 'UTC' END,
                   reserved_end_date = CASE WHEN v_desired IN ('reserved', 'reserved_dirty')
                       THEN v_arrival_out::timestamp AT TIME ZONE 'UTC' END,
                   updated_at = CURRENT_TIMESTAMP
             WHERE r.id = v_room.id;

            room_id := v_room.id;
            room_number := v_room.room_number;
            old_status := v_room.status;
            new_status := v_desired;
            RETURN NEXT;
        END IF;
    END LOOP;
END;
$$;


--
-- Name: FUNCTION reconcile_room_holds(p_room_id bigint); Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON FUNCTION public.reconcile_room_holds(p_room_id bigint) IS 'Recomputes the reservation hold of one room (or every active room when p_room_id is NULL): a room is reserved/reserved_dirty only on the arrival day of a room-holding booking, otherwise available/dirty. Occupied, cleaning, maintenance and out_of_order rooms are left alone. Returns the rooms it changed.';


--
-- Name: reset_failed_login(character varying); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.reset_failed_login(user_email character varying) RETURNS void
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    UPDATE users
    SET failed_login_attempts = 0,
        is_locked = false,
        locked_until = NULL,
        last_login_at = CURRENT_TIMESTAMP
    WHERE email = user_email;
END;
$$;


--
-- Name: resolve_tax_rate(text, date); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.resolve_tax_rate(p_tax_code text, p_date date DEFAULT CURRENT_DATE) RETURNS numeric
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


--
-- Name: run_night_audit(date, bigint); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.run_night_audit(p_audit_date date, p_user_id bigint) RETURNS bigint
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
    v_prior_tourism_tax DECIMAL(10, 2);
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
                    IF v_booking.complimentary_nights = 0 AND p_audit_date = v_booking.check_out_date - 1 THEN
                        v_night_discount := GREATEST(v_booking.discount_amount - v_night_discount * (v_billable_nights - 1), 0);
                    END IF;
                    v_night_rate := GREATEST(v_night_rate - v_night_discount, 0);
                END IF;
            END IF;
        END IF;

        v_room_charge := ROUND(v_night_rate / (1 + v_tax_rate), 2);
        v_service_tax := v_night_rate - v_room_charge;

        v_tourism_tax_per_night := 0;
        IF v_booking.is_tourist AND v_booking.tourism_tax_amount > 0 THEN
            SELECT COALESCE(SUM(napn.tourism_tax), 0)
              INTO v_prior_tourism_tax
              FROM night_audit_posted_nights napn
             WHERE napn.booking_id = v_booking.id
               AND napn.audit_date < p_audit_date;
            IF p_audit_date = v_booking.check_out_date - 1 THEN
                v_tourism_tax_per_night := GREATEST(v_booking.tourism_tax_amount - v_prior_tourism_tax, 0);
            ELSE
                v_tourism_tax_per_night := LEAST(
                    COALESCE(public.resolve_tax_rate('TOURISM_TAX', p_audit_date), ROUND(v_booking.tourism_tax_amount / v_nights, 2)),
                    GREATEST(v_booking.tourism_tax_amount - v_prior_tourism_tax, 0)
                );
            END IF;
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


--
-- Name: sync_all_room_statuses(bigint); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.sync_all_room_statuses(p_user_id bigint DEFAULT NULL::bigint) RETURNS TABLE(room_id bigint, room_number character varying, old_status character varying, new_status character varying)
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_room RECORD;
    v_desired VARCHAR(20);
    v_res_start DATE;
    v_res_end DATE;
BEGIN
    FOR v_room IN
        SELECT r.id, r.room_number, r.status
        FROM rooms r
        WHERE r.is_active = true
          AND r.status IN ('available', 'occupied', 'reserved')
        ORDER BY r.id
    LOOP
        v_res_start := NULL;
        v_res_end := NULL;

        IF EXISTS (
            SELECT 1 FROM bookings b
            WHERE b.room_id = v_room.id
              AND b.status IN ('checked_in', 'auto_checked_in', 'late_checkout')
              AND b.check_in_date <= CURRENT_DATE
              AND b.check_out_date >= CURRENT_DATE
        ) THEN
            v_desired := 'occupied';
        ELSE
            SELECT b.check_in_date, b.check_out_date
              INTO v_res_start, v_res_end
              FROM bookings b
             WHERE b.room_id = v_room.id
               AND b.status IN ('confirmed', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary')
               AND b.check_in_date <= CURRENT_DATE
               AND b.check_out_date >= CURRENT_DATE
             ORDER BY b.check_in_date
             LIMIT 1;
            IF FOUND THEN
                v_desired := 'reserved';
            ELSE
                v_desired := 'available';
            END IF;
        END IF;

        IF v_desired <> v_room.status THEN
            PERFORM update_room_status(v_room.id, v_desired,
                'Bulk status sync from bookings', p_user_id, v_res_start, v_res_end);
            room_id := v_room.id;
            room_number := v_room.room_number;
            old_status := v_room.status;
            new_status := v_desired;
            RETURN NEXT;
        END IF;
    END LOOP;
END;
$$;


--
-- Name: sync_booking_payment_status(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.sync_booking_payment_status() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_booking_id BIGINT;
    v_net_paid NUMERIC;
    v_new_status TEXT;
BEGIN
    v_booking_id := COALESCE(NEW.booking_id, OLD.booking_id);

    -- Money that settles the booking's charges minus room-charge refunds.
    -- Mirrors PaymentRepository::RECOMPUTE_BOOKING_PAYMENT_STATUS_SQL (two-row refund algebra).
    SELECT GREATEST(
        COALESCE(SUM(p.amount - COALESCE(p.refund_amount, 0)) FILTER (
            WHERE p.status = 'completed'
              AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
        ), 0)
        - GREATEST(
            COALESCE(SUM(p.amount) FILTER (
                WHERE p.status <> 'void'
                  AND COALESCE(p.payment_type, 'booking') = 'refund'
                  AND COALESCE(p.notes, '') LIKE 'Room charge refunded%'
            ), 0)
            - COALESCE(SUM(GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0)) FILTER (
                WHERE p.status = 'refunded'
                  AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
            ), 0),
            0
        ),
        0
    )
      INTO v_net_paid
      FROM public.payments p
     WHERE p.booking_id = v_booking_id;

    SELECT CASE
        WHEN b.status IN ('voided', 'comp_void') THEN 'void'
        WHEN (b.total_amount + COALESCE(b.tourism_billable_amount, 0)
                + COALESCE(b.extra_bed_charge, 0)) <= 0 THEN 'paid'
        WHEN v_net_paid >= (b.total_amount + COALESCE(b.tourism_billable_amount, 0)
                + COALESCE(b.extra_bed_charge, 0)) THEN 'paid'
        WHEN v_net_paid > 0 THEN 'partial'
        ELSE 'unpaid'
    END INTO v_new_status
    FROM public.bookings b
    WHERE b.id = v_booking_id;

    IF v_new_status IS NOT NULL THEN
        UPDATE public.bookings
           SET payment_status = v_new_status,
               updated_at = CURRENT_TIMESTAMP
         WHERE id = v_booking_id
           AND payment_status IS DISTINCT FROM v_new_status;
    END IF;

    RETURN COALESCE(NEW, OLD);
END;
$$;


--
-- Name: FUNCTION sync_booking_payment_status(); Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON FUNCTION public.sync_booking_payment_status() IS 'Trigger function that recalculates and updates bookings.payment_status based on the sum of completed payments whenever a payment is inserted, updated, or deleted.';


--
-- Name: sync_room_status_with_booking(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.sync_room_status_with_booking() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_current_room_status VARCHAR(20);
    v_has_other_current_stay BOOLEAN;
    v_old_room_status VARCHAR(20);
    v_old_has_other_stay BOOLEAN;
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.room_id IS DISTINCT FROM NEW.room_id THEN
        SELECT status INTO v_old_room_status FROM rooms WHERE id = OLD.room_id;
        SELECT EXISTS (
            SELECT 1 FROM bookings
            WHERE room_id = OLD.room_id
              AND id != OLD.id
              AND status IN ('checked_in', 'auto_checked_in', 'late_checkout')
              AND check_in_date <= CURRENT_DATE
              AND check_out_date >= CURRENT_DATE
        ) INTO v_old_has_other_stay;
        IF v_old_room_status = 'occupied' AND NOT v_old_has_other_stay THEN
            PERFORM update_room_status(OLD.room_id, 'available',
                'Booking moved from room - Booking #' || NEW.id, NULL, NULL, NULL);
        END IF;
        PERFORM reconcile_room_holds(OLD.room_id);
    END IF;

    -- Skip room status changes for back-dated stays that have already ended.
    IF NEW.check_out_date < CURRENT_DATE
       AND NEW.status IN ('checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed') THEN
        RETURN NEW;
    END IF;

    SELECT status INTO v_current_room_status FROM rooms WHERE id = NEW.room_id;

    SELECT EXISTS (
        SELECT 1 FROM bookings
        WHERE room_id = NEW.room_id
          AND id != NEW.id
          AND status IN ('checked_in', 'auto_checked_in', 'late_checkout')
          AND check_in_date <= CURRENT_DATE
          AND check_out_date >= CURRENT_DATE
    ) INTO v_has_other_current_stay;

    IF NEW.status IN ('checked_in', 'auto_checked_in', 'late_checkout')
       AND v_current_room_status != 'occupied' THEN
        PERFORM update_room_status(NEW.room_id, 'occupied',
            'Guest checked in - Booking #' || NEW.id, NULL,
            NEW.check_in_date, NEW.check_out_date);

    ELSIF NEW.status IN ('checked_out', 'completed')
          AND v_current_room_status = 'occupied'
          AND NOT v_has_other_current_stay THEN
        PERFORM update_room_status(NEW.room_id, 'dirty',
            'Guest checked out - Needs cleaning - Booking #' || NEW.id,
            NULL, CURRENT_TIMESTAMP, NULL);
        -- A guest arriving today keeps the room held while it is cleaned.
        PERFORM reconcile_room_holds(NEW.room_id);

    ELSIF NEW.status IN ('confirmed', 'pending', 'pending_payment', 'pending_confirmation', 'partial_complimentary', 'fully_complimentary') THEN
        -- A reservation holds its room from its arrival day only; future
        -- stays leave the room alone and never overwrite an in-house stay.
        PERFORM reconcile_room_holds(NEW.room_id);

    ELSIF NEW.status IN ('no_show', 'voided', 'comp_void') THEN
        IF v_current_room_status = 'occupied' AND NOT v_has_other_current_stay THEN
            PERFORM update_room_status(NEW.room_id, 'available',
                'Booking no-show/voided - Booking #' || NEW.id, NULL, NULL, NULL);
        END IF;
        PERFORM reconcile_room_holds(NEW.room_id);
    END IF;

    RETURN NEW;
END;
$$;


--
-- Name: update_customer_ledger_timestamp(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.update_customer_ledger_timestamp() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    NEW.updated_at = CURRENT_TIMESTAMP;
    RETURN NEW;
END;
$$;


--
-- Name: update_room_status(bigint, character varying, text, bigint, timestamp with time zone, timestamp with time zone); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.update_room_status(p_room_id bigint, p_new_status character varying, p_notes text DEFAULT NULL::text, p_user_id bigint DEFAULT NULL::bigint, p_start_date timestamp with time zone DEFAULT NULL::timestamp with time zone, p_end_date timestamp with time zone DEFAULT NULL::timestamp with time zone) RETURNS void
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_old_status VARCHAR(20);
BEGIN
    SELECT status INTO v_old_status FROM rooms WHERE id = p_room_id;
    INSERT INTO room_status_change_log (room_id, from_status, to_status, trigger_source, reason)
    VALUES (p_room_id, v_old_status, p_new_status, 'update_room_status', p_notes);
    PERFORM validate_room_status_transition(p_room_id, p_new_status, p_user_id);
    UPDATE rooms SET status = p_new_status, status_notes = COALESCE(p_notes, '') || ' [via update_room_status]',
        updated_at = CURRENT_TIMESTAMP,
        reserved_start_date = CASE WHEN p_new_status = 'reserved' THEN COALESCE(p_start_date, CURRENT_TIMESTAMP) ELSE NULL END,
        reserved_end_date = CASE WHEN p_new_status = 'reserved' THEN p_end_date ELSE NULL END,
        maintenance_start_date = CASE WHEN p_new_status = 'maintenance' THEN COALESCE(p_start_date, CURRENT_TIMESTAMP) ELSE NULL END,
        maintenance_end_date = CASE WHEN p_new_status = 'maintenance' THEN p_end_date ELSE NULL END,
        cleaning_start_date = CASE WHEN p_new_status IN ('cleaning', 'dirty', 'reserved_dirty') THEN COALESCE(p_start_date, CURRENT_TIMESTAMP) ELSE NULL END,
        cleaning_end_date = CASE WHEN p_new_status IN ('cleaning', 'dirty', 'reserved_dirty') THEN p_end_date ELSE NULL END
    WHERE id = p_room_id;
    INSERT INTO room_history (room_id, from_status, to_status, notes, start_date, end_date, changed_by, is_auto_generated)
    VALUES (p_room_id, v_old_status, p_new_status, p_notes, p_start_date, p_end_date, p_user_id, p_user_id IS NULL);
    IF p_new_status IN ('dirty', 'cleaning', 'reserved_dirty') THEN
        INSERT INTO housekeeping_tasks (room_id, task_type, priority, status, created_by, notes)
        SELECT p_room_id, 'cleaning', 'normal',
               CASE WHEN p_new_status = 'cleaning' THEN 'in_progress' ELSE 'pending' END,
               p_user_id, p_notes
        WHERE NOT EXISTS (
            SELECT 1 FROM housekeeping_tasks ht
             WHERE ht.room_id = p_room_id
               AND ht.task_type = 'cleaning'
               AND ht.status IN ('pending', 'in_progress')
        );
    END IF;
END;
$$;


--
-- Name: update_updated_at_column(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.update_updated_at_column() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
BEGIN
    NEW.updated_at = CURRENT_TIMESTAMP;
    RETURN NEW;
END;
$$;


--
-- Name: validate_booking_occupancy(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.validate_booking_occupancy() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE v_max_occupancy INTEGER; v_total_guests INTEGER;
BEGIN
    SELECT rt.max_occupancy INTO v_max_occupancy FROM rooms r JOIN room_types rt ON r.room_type_id = rt.id WHERE r.id = NEW.room_id;
    v_total_guests := COALESCE(NEW.adults, 1) + COALESCE(NEW.children, 0);
    IF v_max_occupancy IS NOT NULL AND v_total_guests > v_max_occupancy THEN
        RAISE EXCEPTION 'Total guests (%) exceeds room maximum occupancy (%)', v_total_guests, v_max_occupancy;
    END IF;
    RETURN NEW;
END;
$$;


--
-- Name: validate_support_conversation_category(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.validate_support_conversation_category() RETURNS trigger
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


--
-- Name: validate_room_status_transition(bigint, character varying, bigint); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.validate_room_status_transition(p_room_id bigint, p_new_status character varying, p_user_id bigint DEFAULT NULL::bigint) RETURNS boolean
    LANGUAGE plpgsql
    SET search_path TO 'pg_catalog', 'public', 'pg_temp'
    AS $$
DECLARE
    v_current_status VARCHAR(20);
    v_is_allowed BOOLEAN;
BEGIN
    SELECT status INTO v_current_status FROM rooms WHERE id = p_room_id;
    IF v_current_status IS NULL THEN RAISE EXCEPTION 'Room % not found', p_room_id; END IF;
    IF v_current_status = p_new_status THEN RETURN true; END IF;

    -- Auto-seed transitions if table is empty
    IF NOT EXISTS (SELECT 1 FROM room_status_transitions LIMIT 1) THEN
        INSERT INTO room_status_transitions (from_status, to_status, is_allowed) VALUES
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
        ON CONFLICT (from_status, to_status) DO NOTHING;
    END IF;

    SELECT is_allowed INTO v_is_allowed FROM room_status_transitions
    WHERE from_status = v_current_status AND to_status = p_new_status;
    IF NOT FOUND THEN RAISE EXCEPTION 'Transition from % to % is not defined', v_current_status, p_new_status; END IF;
    IF NOT v_is_allowed THEN RAISE EXCEPTION 'Transition from % to % is not allowed', v_current_status, p_new_status; END IF;
    RETURN true;
END;
$$;


SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: invalid_data_quarantine; Type: TABLE; Schema: app; Owner: -
--

CREATE TABLE app.invalid_data_quarantine (
    quarantine_id bigint NOT NULL,
    source_table text NOT NULL,
    source_key text,
    invalid_reason text NOT NULL,
    original_data jsonb NOT NULL,
    quarantined_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE invalid_data_quarantine; Type: COMMENT; Schema: app; Owner: -
--

COMMENT ON TABLE app.invalid_data_quarantine IS 'Rows quarantined by bootstrap validation before invalid or obsolete seed-managed records are removed.';


--
-- Name: invalid_data_quarantine_quarantine_id_seq; Type: SEQUENCE; Schema: app; Owner: -
--

ALTER TABLE app.invalid_data_quarantine ALTER COLUMN quarantine_id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME app.invalid_data_quarantine_quarantine_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: amenities; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.amenities (
    id bigint NOT NULL,
    name character varying(100) NOT NULL,
    category character varying(50) NOT NULL,
    icon character varying(50),
    description text,
    is_paid boolean DEFAULT false,
    price numeric(10,2),
    is_active boolean DEFAULT true,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE amenities; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.amenities IS 'Available amenities catalog';


--
-- Name: amenities_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.amenities ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.amenities_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: audit_logs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.audit_logs (
    id bigint CONSTRAINT audit_logs_id_not_null1 NOT NULL,
    user_id bigint,
    action character varying(100) CONSTRAINT audit_logs_action_not_null1 NOT NULL,
    resource_type character varying(50) CONSTRAINT audit_logs_resource_type_not_null1 NOT NULL,
    resource_id bigint,
    details jsonb,
    ip_address inet,
    user_agent text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
)
PARTITION BY RANGE (created_at);


--
-- Name: TABLE audit_logs; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.audit_logs IS 'Comprehensive audit trail for all system actions. RANGE-partitioned by month on created_at (migration 020); use ensure_audit_logs_partition() to pre-create future months.';


--
-- Name: audit_logs_default; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.audit_logs_default (
    id bigint CONSTRAINT audit_logs_id_not_null1 NOT NULL,
    user_id bigint,
    action character varying(100) CONSTRAINT audit_logs_action_not_null1 NOT NULL,
    resource_type character varying(50) CONSTRAINT audit_logs_resource_type_not_null1 NOT NULL,
    resource_id bigint,
    details jsonb,
    ip_address inet,
    user_agent text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP CONSTRAINT audit_logs_created_at_not_null NOT NULL
);


--
-- Name: audit_logs_id_seq1; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.audit_logs ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.audit_logs_id_seq1
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: booking_channels; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.booking_channels (
    id bigint NOT NULL,
    name character varying(120) NOT NULL,
    channel_type character varying(30) DEFAULT 'ota'::character varying NOT NULL,
    default_commission_type character varying(30) DEFAULT 'none'::character varying NOT NULL,
    default_commission_value numeric(10,2) DEFAULT 0 NOT NULL,
    default_commission_scope character varying(20) DEFAULT 'per_booking'::character varying NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    abbreviation character varying(8),
    code character varying(40),
    integration_mode character varying(20) DEFAULT 'manual'::character varying NOT NULL,
    settlement_payment_methods text[],
    CONSTRAINT booking_channels_channel_type_check CHECK (((channel_type)::text = ANY ((ARRAY['direct'::character varying, 'ota'::character varying, 'corporate'::character varying, 'walk_in'::character varying, 'phone'::character varying, 'website'::character varying, 'channel_manager'::character varying, 'other'::character varying])::text[]))),
    CONSTRAINT booking_channels_integration_mode_check CHECK (((integration_mode)::text = ANY ((ARRAY['manual'::character varying, 'channel_manager'::character varying, 'api'::character varying])::text[]))),
    CONSTRAINT booking_channels_default_commission_scope_check CHECK (((default_commission_scope)::text = ANY ((ARRAY['per_booking'::character varying, 'per_night'::character varying])::text[]))),
    CONSTRAINT booking_channels_default_commission_type_check CHECK (((default_commission_type)::text = ANY ((ARRAY['none'::character varying, 'percentage'::character varying, 'fixed_amount'::character varying])::text[]))),
    CONSTRAINT booking_channels_default_commission_value_check CHECK ((default_commission_value >= (0)::numeric)),
    CONSTRAINT booking_channels_percentage_range CHECK ((((default_commission_type)::text <> 'percentage'::text) OR ((default_commission_value >= (0)::numeric) AND (default_commission_value <= (100)::numeric))))
);


--
-- Name: COLUMN booking_channels.settlement_payment_methods; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.booking_channels.settlement_payment_methods IS 'Payment-method labels the room charge (payment_type booking) of a booking on this channel may be recorded with; NULL/empty = not an online-settled channel';


--
-- Name: booking_channels_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.booking_channels ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.booking_channels_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: booking_guests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.booking_guests (
    id bigint NOT NULL,
    booking_id bigint NOT NULL,
    guest_id bigint,
    first_name character varying(100),
    last_name character varying(100),
    age_group character varying(20),
    is_primary boolean DEFAULT false,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT booking_guests_age_group_check CHECK (((age_group)::text = ANY ((ARRAY['adult'::character varying, 'child'::character varying, 'infant'::character varying])::text[])))
);


--
-- Name: TABLE booking_guests; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.booking_guests IS 'Additional guests in a booking';


--
-- Name: booking_guests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.booking_guests ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.booking_guests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: booking_history; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.booking_history (
    id uuid DEFAULT public.gen_uuidv7() NOT NULL,
    booking_id bigint NOT NULL,
    previous_status character varying(50),
    new_status character varying(50) NOT NULL,
    changed_by bigint,
    change_reason text,
    metadata jsonb,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE booking_history; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.booking_history IS 'Audit trail of booking status changes';


--
-- Name: booking_modifications; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.booking_modifications (
    id uuid DEFAULT public.gen_uuidv7() NOT NULL,
    booking_id bigint NOT NULL,
    modification_type character varying(50) NOT NULL,
    old_value jsonb,
    new_value jsonb,
    reason text,
    price_adjustment numeric(10,2) DEFAULT 0,
    modified_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    modified_by bigint NOT NULL
);


--
-- Name: TABLE booking_modifications; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.booking_modifications IS 'History of booking changes';


--
-- Name: booking_services; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.booking_services (
    id uuid DEFAULT public.gen_uuidv7() NOT NULL,
    booking_id bigint NOT NULL,
    service_id bigint NOT NULL,
    quantity integer DEFAULT 1 NOT NULL,
    unit_price numeric(10,2) NOT NULL,
    total_price numeric(10,2) NOT NULL,
    service_date timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    status character varying(20) DEFAULT 'pending'::character varying,
    notes text,
    delivered_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    tax_amount numeric(10,2) DEFAULT 0 NOT NULL,
    folio_window character varying(20) DEFAULT 'guest'::character varying NOT NULL,
    voided_at timestamp with time zone,
    voided_by bigint,
    void_reason text,
    CONSTRAINT booking_services_folio_window_check CHECK (((folio_window)::text = ANY (ARRAY[('guest'::character varying)::text, ('company'::character varying)::text]))),
    CONSTRAINT booking_services_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'in_progress'::character varying, 'completed'::character varying, 'void'::character varying])::text[])))
);


--
-- Name: TABLE booking_services; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.booking_services IS 'Services ordered by guests';


--
-- Name: booking_waitlist; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.booking_waitlist (
    id bigint NOT NULL,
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


--
-- Name: booking_waitlist_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.booking_waitlist ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.booking_waitlist_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: cashier_shifts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.cashier_shifts (
    id bigint NOT NULL,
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


--
-- Name: cashier_shifts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.cashier_shifts ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.cashier_shifts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: channel_commission_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.channel_commission_rules (
    id bigint NOT NULL,
    channel_id bigint NOT NULL,
    commission_type character varying(24) NOT NULL,
    value numeric(10,2) DEFAULT 0 NOT NULL,
    scope character varying(20) DEFAULT 'per_booking'::character varying NOT NULL,
    effective_from date NOT NULL,
    effective_to date,
    priority integer DEFAULT 0 NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    reason text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT channel_commission_rules_percentage_range CHECK ((((commission_type)::text <> 'percentage'::text) OR ((value >= (0)::numeric) AND (value <= (100)::numeric)))),
    CONSTRAINT channel_commission_rules_scope_check CHECK (((scope)::text = ANY ((ARRAY['per_booking'::character varying, 'per_night'::character varying])::text[]))),
    CONSTRAINT channel_commission_rules_type_check CHECK (((commission_type)::text = ANY ((ARRAY['percentage'::character varying, 'fixed_amount'::character varying])::text[]))),
    CONSTRAINT channel_commission_rules_value_check CHECK ((value >= (0)::numeric)),
    CONSTRAINT channel_commission_rules_window_check CHECK (((effective_to IS NULL) OR (effective_to >= effective_from)))
);


--
-- Name: channel_commission_rules_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.channel_commission_rules ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.channel_commission_rules_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: channel_pricing_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.channel_pricing_rules (
    id bigint NOT NULL,
    channel_id bigint NOT NULL,
    room_type_id bigint,
    rate_plan_id bigint,
    rule_type character varying(24) NOT NULL,
    value numeric(12,2) NOT NULL,
    effective_from date NOT NULL,
    effective_to date,
    min_price numeric(10,2),
    max_price numeric(10,2),
    priority integer DEFAULT 0 NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    reason text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT channel_pricing_rules_discount_range CHECK ((((rule_type)::text <> 'discount_percent'::text) OR ((value >= (0)::numeric) AND (value <= (100)::numeric)))),
    CONSTRAINT channel_pricing_rules_min_max_check CHECK (((min_price IS NULL) OR (max_price IS NULL) OR (min_price <= max_price))),
    CONSTRAINT channel_pricing_rules_type_check CHECK (((rule_type)::text = ANY ((ARRAY['markup_percent'::character varying, 'markup_fixed'::character varying, 'discount_percent'::character varying, 'fixed_price'::character varying, 'net_rate'::character varying])::text[]))),
    CONSTRAINT channel_pricing_rules_value_check CHECK ((value >= (0)::numeric)),
    CONSTRAINT channel_pricing_rules_window_check CHECK (((effective_to IS NULL) OR (effective_to >= effective_from)))
);


--
-- Name: channel_pricing_rules_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.channel_pricing_rules ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.channel_pricing_rules_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: channel_rate_plan_mappings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.channel_rate_plan_mappings (
    id bigint NOT NULL,
    channel_id bigint NOT NULL,
    rate_plan_id bigint NOT NULL,
    external_rate_plan_id character varying(100),
    external_rate_plan_name character varying(160),
    is_enabled boolean DEFAULT true NOT NULL,
    sync_status character varying(20),
    last_synced_at timestamp with time zone,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: channel_rate_plan_mappings_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.channel_rate_plan_mappings ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.channel_rate_plan_mappings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: channel_room_type_mappings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.channel_room_type_mappings (
    id bigint NOT NULL,
    channel_id bigint NOT NULL,
    room_type_id bigint NOT NULL,
    external_room_id character varying(100),
    external_room_name character varying(160),
    is_enabled boolean DEFAULT true NOT NULL,
    sync_status character varying(20),
    last_synced_at timestamp with time zone,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: channel_room_type_mappings_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.channel_room_type_mappings ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.channel_room_type_mappings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: bookings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.bookings (
    id bigint NOT NULL,
    uuid uuid DEFAULT public.gen_uuidv7() NOT NULL,
    booking_number character varying(50) NOT NULL,
    folio_number character varying(50),
    guest_id bigint NOT NULL,
    guest_name character varying(255),
    guest_email character varying(255),
    guest_phone character varying(20),
    corporate_account_id uuid,
    room_id bigint NOT NULL,
    check_in_date date NOT NULL,
    check_out_date date NOT NULL,
    adults integer DEFAULT 1 NOT NULL,
    children integer DEFAULT 0,
    infants integer DEFAULT 0,
    rate_plan_id bigint,
    room_rate numeric(10,2) NOT NULL,
    subtotal numeric(12,2) NOT NULL,
    tax_amount numeric(12,2) DEFAULT 0,
    discount_amount numeric(12,2) DEFAULT 0,
    discount_percentage numeric(5,2) DEFAULT 0.00,
    total_amount numeric(12,2) NOT NULL,
    currency character varying(3) DEFAULT public.hotel_currency(),
    rate_override_weekday numeric(10,2),
    rate_override_weekend numeric(10,2),
    daily_rates jsonb,
    is_tourist boolean DEFAULT false,
    tourism_tax_amount numeric(10,2) DEFAULT 0,
    extra_bed_count integer DEFAULT 0,
    extra_bed_charge numeric(10,2) DEFAULT 0,
    room_card_deposit numeric(10,2) DEFAULT 0,
    late_checkout_penalty numeric(10,2) DEFAULT 0,
    is_complimentary boolean DEFAULT false,
    complimentary_reason text,
    complimentary_start_date date,
    complimentary_end_date date,
    original_total_amount numeric(12,2),
    complimentary_nights integer DEFAULT 0,
    deposit_paid boolean DEFAULT false,
    deposit_amount numeric(10,2) DEFAULT 0,
    deposit_paid_at timestamp with time zone,
    status character varying(30) DEFAULT 'pending'::character varying,
    payment_status character varying(30) DEFAULT 'unpaid'::character varying,
    payment_method character varying(100),
    payment_note text,
    market_code character varying(50),
    company_id bigint,
    company_name character varying(255),
    check_in_time time without time zone DEFAULT '15:00:00'::time without time zone,
    check_out_time time without time zone DEFAULT '11:00:00'::time without time zone,
    actual_check_in timestamp with time zone,
    actual_check_out timestamp with time zone,
    early_check_in boolean DEFAULT false,
    late_check_out boolean DEFAULT false,
    pre_checkin_completed boolean DEFAULT false,
    pre_checkin_completed_at timestamp with time zone,
    pre_checkin_token character varying(255),
    pre_checkin_token_expires_at timestamp with time zone,
    special_requests text,
    internal_notes text,
    remarks text,
    source character varying(50) DEFAULT 'direct'::character varying,
    post_type character varying(50) DEFAULT 'normal_stay'::character varying,
    channel character varying(50),
    commission_rate numeric(5,2),
    cancelled_at timestamp with time zone,
    cancelled_by bigint,
    cancellation_reason text,
    cancellation_fee numeric(10,2),
    is_posted boolean DEFAULT false,
    posted_date date,
    posted_at timestamp with time zone,
    posted_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_by bigint,
    tourism_billable_amount numeric(10,2) GENERATED ALWAYS AS (
CASE
    WHEN is_tourist THEN COALESCE(tourism_tax_amount, (0)::numeric)
    ELSE (0)::numeric
END),
    cleaning_preference boolean,
    booking_channel_id bigint,
    ota_reference character varying(100),
    commission_type_override character varying(30),
    commission_value_override numeric(10,2),
    commission_scope_override character varying(20),
    commission_amount numeric(12,2),
    net_revenue numeric(12,2),
    portal_request_id character varying(128),
    nights integer GENERATED ALWAYS AS ((check_out_date - check_in_date)),
    total_guests integer GENERATED ALWAYS AS (((adults + children) + infants)),
    channel_pricing_snapshot jsonb,
    smoking_preference character varying(20),
    booking_group_id bigint,
    group_voucher_share numeric(12,2) DEFAULT 0 NOT NULL,
    dnr_override_by bigint,
    dnr_override_reason text,
    review_submitted_at timestamp with time zone,
    allotment_id bigint,
    CONSTRAINT bookings_extra_bed_charge_non_negative CHECK (((extra_bed_charge IS NULL) OR (extra_bed_charge >= (0)::numeric))),
    CONSTRAINT bookings_extra_bed_count_non_negative CHECK (((extra_bed_count IS NULL) OR (extra_bed_count >= 0))),
    CONSTRAINT bookings_group_voucher_share_check CHECK ((group_voucher_share >= (0)::numeric)),
    CONSTRAINT bookings_payment_status_check CHECK (((payment_status)::text = ANY ((ARRAY['unpaid'::character varying, 'unpaid_deposit'::character varying, 'paid_rate'::character varying, 'partial'::character varying, 'paid'::character varying, 'refunded'::character varying, 'void'::character varying])::text[]))),
    CONSTRAINT bookings_room_rate_non_negative CHECK ((room_rate >= (0)::numeric)),
    CONSTRAINT bookings_smoking_preference_check CHECK (((smoking_preference)::text = ANY ((ARRAY['smoking'::character varying, 'non_smoking'::character varying])::text[]))),
    CONSTRAINT bookings_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'pending_payment'::character varying, 'pending_confirmation'::character varying, 'confirmed'::character varying, 'checked_in'::character varying, 'auto_checked_in'::character varying, 'late_checkout'::character varying, 'checked_out'::character varying, 'no_show'::character varying, 'completed'::character varying, 'comp_void'::character varying, 'partial_complimentary'::character varying, 'fully_complimentary'::character varying, 'voided'::character varying])::text[]))),
    CONSTRAINT bookings_subtotal_non_negative CHECK ((subtotal >= (0)::numeric)),
    CONSTRAINT bookings_total_amount_non_negative CHECK ((total_amount >= (0)::numeric)),
    CONSTRAINT valid_complimentary_dates CHECK ((((complimentary_start_date IS NULL) AND (complimentary_end_date IS NULL)) OR ((complimentary_start_date IS NOT NULL) AND (complimentary_end_date IS NOT NULL) AND (complimentary_start_date >= check_in_date) AND (complimentary_end_date <= check_out_date) AND (complimentary_start_date < complimentary_end_date)))),
    CONSTRAINT valid_dates CHECK ((check_out_date >= check_in_date)),
    CONSTRAINT valid_occupancy CHECK ((((adults + children) + infants) > 0))
);


--
-- Name: TABLE bookings; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.bookings IS 'Guest reservations and bookings';


--
-- Name: COLUMN bookings.is_tourist; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.is_tourist IS 'Derived from guests.tourism_type. Foreign guests are charged tourism tax.';


--
-- Name: COLUMN bookings.tourism_tax_amount; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.tourism_tax_amount IS 'Total tourism tax for the booking, derived from configured per-night rate times billable nights for foreign guests.';


--
-- Name: COLUMN bookings.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.status IS 'Booking status: pending_payment, pending_confirmation, confirmed, checked_in, checked_out, voided, no_show, completed, comp_void, partial_complimentary, fully_complimentary';


--
-- Name: COLUMN bookings.payment_method; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.payment_method IS 'Payment method: cash, credit_card, debit_card, bank_transfer, company_billing, online_payment, ewallet';


--
-- Name: COLUMN bookings.payment_note; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.payment_note IS 'Note or remarks about payment status changes';


--
-- Name: COLUMN bookings.company_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.company_id IS 'Reference to company for direct billing';


--
-- Name: COLUMN bookings.company_name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.company_name IS 'Denormalized company name for display';


--
-- Name: COLUMN bookings.pre_checkin_completed; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.pre_checkin_completed IS 'Guest completed pre-check-in via portal';


--
-- Name: COLUMN bookings.is_posted; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.is_posted IS 'Whether this booking has been included in a night audit';


--
-- Name: COLUMN bookings.posted_date; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.posted_date IS 'The business date when this booking was posted';


--
-- Name: COLUMN bookings.tourism_billable_amount; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.tourism_billable_amount IS 'Virtual generated column (PostgreSQL 19 baseline): tourism_tax_amount when is_tourist, else 0. Computed on read; no storage overhead. Replaces repeated CASE expressions in reporting queries.';


--
-- Name: COLUMN bookings.smoking_preference; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.bookings.smoking_preference IS 'Guest room smoking preference (smoking / non_smoking); NULL = no preference. Soft: steers allocation, never blocks.';


--
-- Name: bookings_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.bookings ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.bookings_id_seq
    START WITH 1000
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: guests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.guests (
    id bigint NOT NULL,
    uuid uuid DEFAULT public.gen_uuidv7() NOT NULL,
    nick_name character varying(255) NOT NULL,
    first_name character varying(100),
    last_name character varying(100),
    email character varying(255),
    phone character varying(20),
    title character varying(20),
    alt_phone character varying(20),
    date_of_birth date,
    nationality character varying(100),
    ic_number character varying(50),
    address_line_1 character varying(255),
    address_line_2 character varying(255),
    city character varying(100),
    state character varying(100),
    postal_code character varying(20),
    country character varying(100),
    id_type public.identificationtype,
    id_number character varying(100),
    id_expiry date,
    id_country character varying(100),
    language_preference character varying(10) DEFAULT 'en'::character varying,
    communication_preference character varying(50) DEFAULT 'email'::character varying,
    marketing_opt_in boolean DEFAULT false,
    vip_status character varying(20),
    company_name character varying(255),
    job_title character varying(100),
    notes text,
    special_requests text,
    tags text[],
    total_stays integer DEFAULT 0,
    total_spend numeric(12,2) DEFAULT 0,
    average_rating numeric(3,2),
    complimentary_nights_credit integer DEFAULT 0,
    is_blacklisted boolean DEFAULT false,
    blacklist_reason text,
    is_active boolean DEFAULT true NOT NULL,
    guest_type public.guest_type DEFAULT 'non_member'::public.guest_type NOT NULL,
    discount_percentage integer DEFAULT 0 NOT NULL,
    tourism_type public.tourism_type,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_by bigint,
    deleted_at timestamp with time zone,
    anonymized_at timestamp with time zone,
    CONSTRAINT guests_discount_percentage_check CHECK (((discount_percentage >= 0) AND (discount_percentage <= 100))),
    CONSTRAINT valid_email_format CHECK (((email IS NULL) OR ((email)::text ~ '^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$'::text)))
);


--
-- Name: TABLE guests; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.guests IS 'Guest profiles with personal information and preferences';


--
-- Name: COLUMN guests.nationality; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.guests.nationality IS 'Guest nationality/citizenship';


--
-- Name: COLUMN guests.ic_number; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.guests.ic_number IS 'Identity card or passport number';


--
-- Name: COLUMN guests.guest_type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.guests.guest_type IS 'Guest membership type: member (discounted rates) or non_member (standard rates)';


--
-- Name: COLUMN guests.discount_percentage; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.guests.discount_percentage IS 'Discount percentage for members (0-100). Only applicable when guest_type is member.';


--
-- Name: COLUMN guests.tourism_type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.guests.tourism_type IS 'Tourism type: local (no tourism tax) or foreign (tourism tax applies). NULL means not specified.';


--
-- Name: guests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.guests ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.guests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: guest_segments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.guest_segments (
    id bigint NOT NULL,
    name character varying(120) NOT NULL,
    slug character varying(160) NOT NULL,
    description text,
    rules jsonb NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT guest_segments_name_not_blank CHECK ((length(btrim(name::text)) > 0)),
    CONSTRAINT guest_segments_rules_shape CHECK ((jsonb_typeof(rules) = 'object'::text))
);


--
-- Name: guest_segments_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.guest_segments ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.guest_segments_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: room_types; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_types (
    id bigint NOT NULL,
    code character varying(20) NOT NULL,
    name character varying(100) NOT NULL,
    description text,
    base_price numeric(10,2) NOT NULL,
    weekday_rate numeric(10,2),
    weekend_rate numeric(10,2),
    max_occupancy integer DEFAULT 2,
    bed_type character varying(50),
    bed_count integer DEFAULT 1,
    allows_extra_bed boolean DEFAULT false,
    max_extra_beds integer DEFAULT 0,
    extra_bed_charge numeric(10,2) DEFAULT 0,
    keycard_deposit_amount numeric(10,2) DEFAULT 0,
    service_charge_percentage numeric(5,2) DEFAULT 0,
    size_sqm numeric(6,2),
    size_sqft numeric(6,2),
    floor_range character varying(20),
    images jsonb,
    features jsonb,
    is_active boolean DEFAULT true,
    sort_order integer DEFAULT 0,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    image_captions jsonb DEFAULT '{}'::jsonb NOT NULL,
    CONSTRAINT room_types_extra_bed_charge_check CHECK ((extra_bed_charge >= (0)::numeric)),
    CONSTRAINT room_types_max_extra_beds_check CHECK ((max_extra_beds >= 0))
);


--
-- Name: TABLE room_types; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.room_types IS 'Room type definitions with pricing';


--
-- Name: COLUMN room_types.allows_extra_bed; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.room_types.allows_extra_bed IS 'Whether this room type allows extra beds';


--
-- Name: COLUMN room_types.max_extra_beds; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.room_types.max_extra_beds IS 'Maximum number of extra beds allowed';


--
-- Name: COLUMN room_types.extra_bed_charge; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.room_types.extra_bed_charge IS 'Charge per extra bed per night';


--
-- Name: room_types_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.room_types ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.room_types_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: rooms; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rooms (
    id bigint NOT NULL,
    room_number character varying(20) NOT NULL,
    room_type_id bigint NOT NULL,
    floor integer,
    building character varying(50),
    custom_price numeric(10,2),
    status character varying(20) DEFAULT 'available'::character varying,
    status_notes text,
    reserved_start_date timestamp with time zone,
    reserved_end_date timestamp with time zone,
    maintenance_start_date timestamp with time zone,
    maintenance_end_date timestamp with time zone,
    cleaning_start_date timestamp with time zone,
    cleaning_end_date timestamp with time zone,
    current_occupancy integer DEFAULT 0,
    last_cleaned_at timestamp with time zone,
    last_inspected_at timestamp with time zone,
    inspected_by bigint,
    is_smoking boolean DEFAULT false,
    is_accessible boolean DEFAULT false,
    has_view boolean DEFAULT false,
    view_type character varying(50),
    connecting_room_id bigint,
    notes text,
    is_active boolean DEFAULT true,
    last_posted_status character varying(50),
    last_posted_date date,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    wing character varying(50),
    bed_override character varying(50),
    CONSTRAINT rooms_status_check CHECK (((status)::text = ANY ((ARRAY['available'::character varying, 'occupied'::character varying, 'reserved'::character varying, 'reserved_dirty'::character varying, 'cleaning'::character varying, 'dirty'::character varying, 'maintenance'::character varying, 'out_of_order'::character varying])::text[])))
);


--
-- Name: TABLE rooms; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.rooms IS 'Individual room inventory';


--
-- Name: rooms_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.rooms ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.rooms_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: booking_summary; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.booking_summary AS
 SELECT b.id,
    b.uuid,
    b.booking_number,
    b.status,
    b.payment_status,
    g.nick_name AS guest_name,
    g.email AS guest_email,
    g.phone AS guest_phone,
    r.room_number,
    rt.name AS room_type,
    b.check_in_date,
    b.check_out_date,
    b.nights,
    b.adults,
    b.children,
    b.total_amount,
    b.currency,
    b.source,
    b.is_tourist,
    b.tourism_tax_amount,
    b.extra_bed_count,
    b.extra_bed_charge,
    b.room_card_deposit,
    b.late_checkout_penalty,
    b.payment_method,
    b.created_at,
        CASE
            WHEN ((b.status)::text = ANY ((ARRAY['checked_in'::character varying, 'auto_checked_in'::character varying, 'late_checkout'::character varying])::text[])) THEN 'In House'::text
            WHEN (b.check_in_date = CURRENT_DATE) THEN 'Arriving Today'::text
            WHEN (b.check_out_date = CURRENT_DATE) THEN 'Departing Today'::text
            WHEN (b.check_in_date > CURRENT_DATE) THEN 'Future'::text
            ELSE 'Past'::text
        END AS booking_category
   FROM (((public.bookings b
     JOIN public.guests g ON ((b.guest_id = g.id)))
     JOIN public.rooms r ON ((b.room_id = r.id)))
     JOIN public.room_types rt ON ((r.room_type_id = rt.id)));


--
-- Name: code_groups; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.code_groups (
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


--
-- Name: code_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.code_items (
    id bigint NOT NULL,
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


--
-- Name: code_items_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.code_items ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.code_items_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: companies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.companies (
    id bigint NOT NULL,
    company_name character varying(255) NOT NULL,
    registration_number character varying(100),
    contact_person character varying(255),
    contact_email character varying(255),
    contact_phone character varying(50),
    billing_address text,
    billing_city character varying(100),
    billing_state character varying(100),
    billing_postal_code character varying(20),
    billing_country character varying(100),
    is_active boolean DEFAULT true,
    credit_limit numeric(12,2),
    payment_terms_days integer DEFAULT 30,
    notes text,
    created_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE companies; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.companies IS 'Companies for direct billing and corporate accounts';


--
-- Name: companies_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.companies ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.companies_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: consent_records; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.consent_records (
    id bigint NOT NULL,
    subject_type character varying(20) NOT NULL,
    user_id bigint,
    guest_id bigint,
    booking_id bigint,
    document_type character varying(40) NOT NULL,
    document_version character varying(40) NOT NULL,
    locale character varying(10) DEFAULT 'en'::character varying NOT NULL,
    granted boolean NOT NULL,
    source character varying(40) NOT NULL,
    ip_address inet,
    user_agent text,
    withdrawn_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT consent_records_document_type_check CHECK (((document_type)::text = ANY ((ARRAY['terms_of_service'::character varying, 'privacy_notice'::character varying, 'payment_terms'::character varying, 'ekyc_biometric'::character varying])::text[]))),
    CONSTRAINT consent_records_locale_check CHECK (((locale)::text = ANY ((ARRAY['en'::character varying, 'ms'::character varying, 'zh'::character varying, 'zh-TW'::character varying])::text[]))),
    CONSTRAINT consent_records_source_check CHECK (((source)::text = ANY ((ARRAY['registration'::character varying, 'online_booking'::character varying, 'payment'::character varying, 'ekyc'::character varying, 'guest_portal'::character varying, 'front_desk'::character varying])::text[]))),
    CONSTRAINT consent_records_subject_present_check CHECK (((user_id IS NOT NULL) OR (guest_id IS NOT NULL) OR (booking_id IS NOT NULL))),
    CONSTRAINT consent_records_subject_type_check CHECK (((subject_type)::text = ANY ((ARRAY['user'::character varying, 'guest'::character varying, 'anonymous'::character varying])::text[])))
);


--
-- Name: TABLE consent_records; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.consent_records IS 'Append-only evidence of consent given or withdrawn under the Personal Data Protection Act 2010. One row per document per act of consent; a withdrawal is a new row with granted = false rather than an update, so the history stays provable.';


--
-- Name: COLUMN consent_records.document_version; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.consent_records.document_version IS 'Version string of the document the subject actually saw, so a later reissue of the text cannot be mistaken for what was agreed to.';


--
-- Name: COLUMN consent_records.granted; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.consent_records.granted IS 'true when consent was given, false when it was refused or later withdrawn.';


--
-- Name: consent_records_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.consent_records ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.consent_records_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: consumed_oauth_tokens; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.consumed_oauth_tokens (
    token_hash character varying(128) NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    consumed_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT consumed_oauth_tokens_pkey PRIMARY KEY (token_hash)
);

CREATE INDEX idx_consumed_oauth_tokens_expires_at ON public.consumed_oauth_tokens USING btree (expires_at);


--
-- Name: corporate_account_contacts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.corporate_account_contacts (
    id bigint NOT NULL,
    corporate_account_id uuid NOT NULL,
    name character varying(255) NOT NULL,
    email character varying(255),
    phone character varying(20),
    role character varying(100),
    is_primary boolean DEFAULT false,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: corporate_account_contacts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.corporate_account_contacts ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.corporate_account_contacts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: corporate_accounts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.corporate_accounts (
    id uuid DEFAULT public.gen_uuidv7() NOT NULL,
    name character varying(255) NOT NULL,
    company_registration character varying(100),
    tax_id character varying(100),
    industry character varying(100),
    billing_address text,
    billing_email character varying(255),
    billing_phone character varying(20),
    credit_limit numeric(12,2) DEFAULT 0,
    credit_balance numeric(12,2) DEFAULT 0,
    payment_terms character varying(50) DEFAULT 'Net 30'::character varying,
    discount_percentage numeric(5,2) DEFAULT 0,
    contract_start date,
    contract_end date,
    is_active boolean DEFAULT true,
    notes text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE corporate_accounts; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.corporate_accounts IS 'Corporate accounts for business clients';


--
-- Name: customer_ledger_payments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.customer_ledger_payments (
    id bigint NOT NULL,
    ledger_id bigint NOT NULL,
    payment_amount numeric(10,2) NOT NULL,
    payment_method character varying(50) NOT NULL,
    payment_reference character varying(255),
    payment_date timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    receipt_number character varying(100),
    receipt_file_url character varying(500),
    notes text,
    processed_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    idempotency_key character varying(160),
    idempotency_fingerprint character varying(64),
    CONSTRAINT positive_payment CHECK ((payment_amount > (0)::numeric))
);


--
-- Name: TABLE customer_ledger_payments; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.customer_ledger_payments IS 'Tracks payment history for customer ledgers';


--
-- Name: customer_ledger_payments_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.customer_ledger_payments ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.customer_ledger_payments_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: customer_ledgers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.customer_ledgers (
    id bigint NOT NULL,
    company_name character varying(255) NOT NULL,
    company_registration_number character varying(100),
    contact_person character varying(255),
    contact_email character varying(255),
    contact_phone character varying(50),
    billing_address_line1 character varying(255),
    billing_city character varying(100),
    billing_state character varying(100),
    billing_postal_code character varying(20),
    billing_country character varying(100) DEFAULT 'Malaysia'::character varying,
    description text NOT NULL,
    expense_type character varying(100) NOT NULL,
    amount numeric(10,2) NOT NULL,
    currency character varying(3) DEFAULT public.hotel_currency(),
    status character varying(50) DEFAULT 'pending'::character varying NOT NULL,
    paid_amount numeric(10,2) DEFAULT 0.00,
    payment_method character varying(50),
    payment_reference character varying(255),
    payment_date timestamp with time zone,
    booking_id bigint,
    guest_id bigint,
    invoice_number character varying(100),
    invoice_date date,
    due_date date,
    notes text,
    internal_notes text,
    folio_number character varying(50),
    folio_type character varying(50) DEFAULT 'city_ledger'::character varying,
    transaction_type character varying(20) DEFAULT 'debit'::character varying,
    post_type character varying(50),
    department_code character varying(20),
    transaction_code character varying(20),
    room_number character varying(20),
    posting_date date DEFAULT CURRENT_DATE,
    transaction_date date DEFAULT CURRENT_DATE,
    reference_number character varying(100),
    cashier_id bigint,
    is_reversal boolean DEFAULT false,
    original_transaction_id bigint,
    reversal_reason text,
    tax_amount numeric(10,2) DEFAULT 0.00,
    service_charge numeric(10,2) DEFAULT 0.00,
    net_amount numeric(10,2),
    is_posted boolean DEFAULT true,
    posted_at timestamp with time zone,
    void_at timestamp with time zone,
    void_by bigint,
    void_reason text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    balance_due numeric(10,2) GENERATED ALWAYS AS ((amount - paid_amount)),
    CONSTRAINT positive_amount CHECK ((amount > (0)::numeric)),
    CONSTRAINT valid_folio_type CHECK (((folio_type)::text = ANY ((ARRAY['guest_folio'::character varying, 'master_folio'::character varying, 'city_ledger'::character varying, 'group_folio'::character varying, 'ar_ledger'::character varying])::text[]))),
    CONSTRAINT valid_paid_amount CHECK (((paid_amount >= (0)::numeric) AND (paid_amount <= amount))),
    CONSTRAINT valid_post_type CHECK (((post_type IS NULL) OR ((post_type)::text = ANY ((ARRAY['room_charge'::character varying, 'room_tax'::character varying, 'service_charge'::character varying, 'tourism_tax'::character varying, 'fnb_restaurant'::character varying, 'fnb_room_service'::character varying, 'fnb_minibar'::character varying, 'fnb_banquet'::character varying, 'laundry'::character varying, 'telephone'::character varying, 'internet'::character varying, 'parking'::character varying, 'spa'::character varying, 'gym'::character varying, 'transportation'::character varying, 'miscellaneous'::character varying, 'advance_deposit'::character varying, 'payment'::character varying, 'adjustment'::character varying, 'rebate'::character varying, 'discount'::character varying, 'commission'::character varying, 'refund'::character varying, 'transfer_in'::character varying, 'transfer_out'::character varying, 'city_ledger_transfer'::character varying])::text[])))),
    CONSTRAINT valid_status CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'partial'::character varying, 'paid'::character varying, 'overdue'::character varying, 'void'::character varying])::text[]))),
    CONSTRAINT valid_transaction_type CHECK (((transaction_type)::text = ANY ((ARRAY['debit'::character varying, 'credit'::character varying])::text[])))
);


--
-- Name: TABLE customer_ledgers; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.customer_ledgers IS 'Tracks company expenses and customer ledger accounts';


--
-- Name: COLUMN customer_ledgers.balance_due; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.customer_ledgers.balance_due IS 'Auto-calculated as amount - paid_amount';


--
-- Name: COLUMN customer_ledgers.folio_number; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.customer_ledgers.folio_number IS 'Ledger folio number (auto-generated based on folio_type)';


--
-- Name: COLUMN customer_ledgers.folio_type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.customer_ledgers.folio_type IS 'Type: guest_folio, master_folio, city_ledger, group_folio, ar_ledger';


--
-- Name: customer_ledgers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.customer_ledgers ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.customer_ledgers_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: daily_arrivals; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.daily_arrivals AS
 SELECT check_in_date AS date,
    count(*) AS total_arrivals,
    sum((adults + children)) AS total_guests,
    array_agg(booking_number ORDER BY check_in_date) AS booking_numbers
   FROM public.bookings b
  WHERE (((status)::text = ANY ((ARRAY['confirmed'::character varying, 'checked_in'::character varying, 'auto_checked_in'::character varying, 'late_checkout'::character varying, 'partial_complimentary'::character varying, 'fully_complimentary'::character varying])::text[])) AND (check_in_date >= CURRENT_DATE))
  GROUP BY check_in_date
  ORDER BY check_in_date;


--
-- Name: daily_departures; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.daily_departures AS
 SELECT check_out_date AS date,
    count(*) AS total_departures,
    sum((adults + children)) AS total_guests,
    array_agg(booking_number ORDER BY check_out_date) AS booking_numbers
   FROM public.bookings b
  WHERE (((status)::text = ANY ((ARRAY['confirmed'::character varying, 'checked_in'::character varying, 'auto_checked_in'::character varying, 'late_checkout'::character varying, 'partial_complimentary'::character varying, 'fully_complimentary'::character varying])::text[])) AND (check_out_date >= CURRENT_DATE))
  GROUP BY check_out_date
  ORDER BY check_out_date;


--
-- Name: ekyc_access_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ekyc_access_events (
    id bigint NOT NULL,
    application_id bigint,
    actor_id bigint NOT NULL,
    action character varying(100) NOT NULL,
    details jsonb,
    ip_address character varying(64),
    user_agent text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: ekyc_access_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.ekyc_access_events ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.ekyc_access_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: ekyc_decision_history; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ekyc_decision_history (
    id bigint NOT NULL,
    application_id bigint NOT NULL,
    actor_id bigint,
    action character varying(100) NOT NULL,
    from_status character varying(50),
    to_status character varying(50),
    reason_code character varying(80),
    reason text,
    details jsonb,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: ekyc_decision_history_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.ekyc_decision_history ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.ekyc_decision_history_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: ekyc_idempotency_keys; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ekyc_idempotency_keys (
    id bigint NOT NULL,
    application_id bigint NOT NULL,
    actor_id bigint NOT NULL,
    idempotency_key character varying(160) NOT NULL,
    action character varying(100) NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: ekyc_idempotency_keys_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.ekyc_idempotency_keys ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.ekyc_idempotency_keys_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: ekyc_notes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ekyc_notes (
    id bigint NOT NULL,
    application_id bigint NOT NULL,
    note_type character varying(40) DEFAULT 'internal'::character varying NOT NULL,
    body text NOT NULL,
    customer_visible boolean DEFAULT false NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: ekyc_notes_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.ekyc_notes ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.ekyc_notes_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: ekyc_reason_codes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ekyc_reason_codes (
    code character varying(80) NOT NULL,
    label character varying(160) NOT NULL,
    category character varying(80) NOT NULL,
    requires_details boolean DEFAULT false NOT NULL,
    customer_message_template text,
    is_active boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: ekyc_sensitive_reveals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ekyc_sensitive_reveals (
    id bigint NOT NULL,
    application_id bigint NOT NULL,
    actor_id bigint NOT NULL,
    field_name character varying(80) NOT NULL,
    reason text NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: ekyc_sensitive_reveals_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.ekyc_sensitive_reveals ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.ekyc_sensitive_reveals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: ekyc_verifications; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ekyc_verifications (
    id bigint NOT NULL,
    uuid uuid DEFAULT uuidv7() NOT NULL,
    user_id bigint NOT NULL,
    guest_id bigint,
    status character varying(50) DEFAULT 'submitted'::character varying NOT NULL,
    assigned_reviewer_id bigint,
    reviewer_claimed_at timestamp with time zone,
    full_name character varying(255),
    date_of_birth date,
    nationality character varying(100),
    phone character varying(50),
    email character varying(255),
    current_address text,
    id_type character varying(80),
    id_number character varying(255),
    id_issuing_country character varying(100),
    id_issue_date date,
    id_expiry_date date,
    id_front_image_path text,
    id_back_image_path text,
    selfie_image_path text,
    proof_of_address_path text,
    provider_name character varying(100),
    provider_verification_result character varying(80),
    provider_raw_response jsonb,
    ocr_data jsonb,
    user_entered_data jsonb,
    document_authenticity_result character varying(80),
    face_match_score double precision,
    face_match_passed boolean DEFAULT false,
    liveness_score double precision,
    liveness_passed boolean DEFAULT false,
    duplicate_check_result character varying(80),
    watchlist_result character varying(80),
    ip_address character varying(64),
    device_fingerprint character varying(255),
    geolocation character varying(255),
    submission_metadata jsonb,
    auto_verified boolean DEFAULT false,
    auto_verification_details jsonb,
    manual_review_required boolean DEFAULT true,
    risk_level character varying(30) DEFAULT 'medium'::character varying,
    risk_score integer DEFAULT 0,
    risk_flags jsonb DEFAULT '[]'::jsonb NOT NULL,
    recommended_action character varying(100),
    potential_duplicate boolean DEFAULT false,
    fraud_suspected boolean DEFAULT false,
    verification_notes text,
    customer_message text,
    decision_reason_code character varying(80),
    decision_reason text,
    verified_by bigint,
    verified_at timestamp with time zone,
    self_checkin_enabled boolean DEFAULT false,
    self_checkin_activated_at timestamp with time zone,
    submitted_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    version integer DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    erased_at timestamp with time zone,
    erased_by bigint,
    erasure_reason text,
    CONSTRAINT valid_ekyc_risk_level CHECK (((risk_level IS NULL) OR ((risk_level)::text = ANY ((ARRAY['low'::character varying, 'medium'::character varying, 'high'::character varying, 'critical'::character varying])::text[])))),
    CONSTRAINT valid_ekyc_status CHECK (((status)::text = ANY ((ARRAY['draft'::character varying, 'submitted'::character varying, 'automated_review'::character varying, 'pending_manual_review'::character varying, 'in_review'::character varying, 'additional_information_required'::character varying, 'approved'::character varying, 'rejected'::character varying, 'escalated'::character varying, 'expired'::character varying, 'void'::character varying, 'on_hold'::character varying, 'pending'::character varying, 'under_review'::character varying, 'verified'::character varying, 'erased'::character varying])::text[])))
);


--
-- Name: ekyc_verifications_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.ekyc_verifications ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.ekyc_verifications_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: email_campaigns; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.email_campaigns (
    id bigint NOT NULL,
    name character varying(160) NOT NULL,
    campaign_type character varying(16) NOT NULL,
    topic character varying(32) NOT NULL,
    status character varying(16) DEFAULT 'draft'::character varying NOT NULL,
    subject character varying(255) NOT NULL,
    body_html text NOT NULL,
    body_text text,
    template_id bigint,
    promotion_id bigint,
    segment_id bigint,
    scheduled_at timestamp with time zone,
    started_at timestamp with time zone,
    completed_at timestamp with time zone,
    cancelled_at timestamp with time zone,
    total_recipients integer DEFAULT 0 NOT NULL,
    sent_count integer DEFAULT 0 NOT NULL,
    failed_count integer DEFAULT 0 NOT NULL,
    error text,
    created_by bigint,
    cancelled_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT email_campaigns_campaign_type_check CHECK (((campaign_type)::text = ANY ((ARRAY['announcement'::character varying, 'promotion'::character varying])::text[]))),
    CONSTRAINT email_campaigns_promotion_required CHECK ((((campaign_type)::text <> 'promotion'::text) OR (promotion_id IS NOT NULL))),
    CONSTRAINT email_campaigns_status_check CHECK (((status)::text = ANY ((ARRAY['draft'::character varying, 'scheduled'::character varying, 'running'::character varying, 'completed'::character varying, 'cancelled'::character varying, 'failed'::character varying])::text[]))),
    CONSTRAINT email_campaigns_subject_not_blank CHECK ((length(TRIM(BOTH FROM subject)) > 0)),
    CONSTRAINT email_campaigns_topic_check CHECK (((topic)::text = ANY ((ARRAY['announcement'::character varying, 'promotion'::character varying])::text[])))
);


--
-- Name: email_campaigns_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.email_campaigns ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.email_campaigns_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: email_deliveries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.email_deliveries (
    id bigint NOT NULL,
    campaign_id bigint,
    kind character varying(20) NOT NULL,
    guest_id bigint NOT NULL,
    topic character varying(32) NOT NULL,
    recipient_email character varying(255) NOT NULL,
    subject character varying(255) NOT NULL,
    body_html text NOT NULL,
    body_text text,
    voucher_id bigint,
    status character varying(16) DEFAULT 'queued'::character varying NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    max_attempts integer DEFAULT 5 NOT NULL,
    next_attempt_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    lease_owner character varying(64),
    lease_expires_at timestamp with time zone,
    provider_message_id character varying(255),
    idempotency_key character varying(160) NOT NULL,
    last_error text,
    sent_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT email_deliveries_attempts_valid CHECK (((attempts >= 0) AND (max_attempts >= 1))),
    CONSTRAINT email_deliveries_kind_campaign_link CHECK (((((kind)::text = 'campaign'::text) AND (campaign_id IS NOT NULL)) OR (((kind)::text = ANY ((ARRAY['birthday_voucher'::character varying, 'booking_confirmation'::character varying, 'checkout_receipt'::character varying, 'pre_arrival_reminder'::character varying])::text[])) AND (campaign_id IS NULL)))),
    CONSTRAINT email_deliveries_kind_check CHECK (((kind)::text = ANY ((ARRAY['campaign'::character varying, 'birthday_voucher'::character varying, 'booking_confirmation'::character varying, 'checkout_receipt'::character varying, 'pre_arrival_reminder'::character varying])::text[]))),
    CONSTRAINT email_deliveries_status_check CHECK (((status)::text = ANY ((ARRAY['queued'::character varying, 'sending'::character varying, 'sent'::character varying, 'failed'::character varying, 'suppressed'::character varying, 'cancelled'::character varying])::text[]))),
    CONSTRAINT email_deliveries_topic_check CHECK (((topic)::text = ANY ((ARRAY['announcement'::character varying, 'promotion'::character varying, 'birthday_voucher'::character varying, 'booking_confirmation'::character varying, 'checkout_receipt'::character varying, 'pre_arrival_reminder'::character varying])::text[])))
);


--
-- Name: email_deliveries_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.email_deliveries ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.email_deliveries_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: email_suppressions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.email_suppressions (
    id bigint NOT NULL,
    email character varying(255) NOT NULL,
    reason character varying(16) NOT NULL,
    source character varying(64),
    notes text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT email_suppressions_email_lower CHECK (((email)::text = lower((email)::text))),
    CONSTRAINT email_suppressions_reason_check CHECK (((reason)::text = ANY ((ARRAY['unsubscribe'::character varying, 'bounce'::character varying, 'complaint'::character varying, 'manual'::character varying])::text[])))
);


--
-- Name: email_suppressions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.email_suppressions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.email_suppressions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: email_templates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.email_templates (
    id bigint NOT NULL,
    code character varying(50) NOT NULL,
    name character varying(100) NOT NULL,
    subject character varying(255) NOT NULL,
    body_html text NOT NULL,
    body_text text,
    variables jsonb,
    is_active boolean DEFAULT true,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    locale character varying(10) DEFAULT 'en'::character varying NOT NULL,
    category character varying(20) DEFAULT 'campaign'::character varying NOT NULL,
    CONSTRAINT email_templates_category_check CHECK (((category)::text = ANY ((ARRAY['campaign'::character varying, 'transactional'::character varying])::text[]))),
    CONSTRAINT email_templates_locale_check CHECK (((locale)::text = ANY ((ARRAY['en'::character varying, 'ms'::character varying, 'zh'::character varying, 'zh-TW'::character varying])::text[])))
);


--
-- Name: TABLE email_templates; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.email_templates IS 'Transactional email templates with variable support';


--
-- Name: email_templates_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.email_templates ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.email_templates_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: event_line_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.event_line_items (
    id bigint NOT NULL,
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


--
-- Name: event_line_items_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.event_line_items ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.event_line_items_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: event_tasks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.event_tasks (
    id bigint NOT NULL,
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


--
-- Name: event_tasks_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.event_tasks ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.event_tasks_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: event_venues; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.event_venues (
    id bigint NOT NULL,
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


--
-- Name: event_venues_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.event_venues ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.event_venues_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: guest_complimentary_credits; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.guest_complimentary_credits (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    room_type_id bigint NOT NULL,
    nights_available integer DEFAULT 0 NOT NULL,
    notes text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT guest_complimentary_credits_nights_non_negative CHECK ((nights_available >= 0))
);


--
-- Name: TABLE guest_complimentary_credits; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.guest_complimentary_credits IS 'Room-type specific complimentary night credits for guests';


--
-- Name: guest_complimentary_credits_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.guest_complimentary_credits ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.guest_complimentary_credits_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: guest_documents; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.guest_documents (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    document_type character varying(50) NOT NULL,
    document_number character varying(100),
    file_url text,
    is_verified boolean DEFAULT false,
    verified_at timestamp with time zone,
    verified_by bigint,
    expires_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE guest_documents; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.guest_documents IS 'Identity documents and files attached to guests';


--
-- Name: guest_documents_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.guest_documents ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.guest_documents_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: guest_notes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.guest_notes (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    note_type character varying(50) DEFAULT 'general'::character varying,
    content text NOT NULL,
    is_alert boolean DEFAULT false,
    is_private boolean DEFAULT false,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    subject character varying(255),
    interaction_type character varying(50) DEFAULT 'note'::character varying NOT NULL,
    booking_id bigint,
    follow_up_at timestamp with time zone,
    follow_up_completed_at timestamp with time zone,
    assigned_to bigint,
    CONSTRAINT guest_notes_interaction_type_check CHECK (interaction_type IN ('note','call','email','in_person','follow_up'))
);


--
-- Name: TABLE guest_notes; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.guest_notes IS 'Staff notes and alerts about guests';


--
-- Name: guest_notes_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.guest_notes ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.guest_notes_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: guest_portal_sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.guest_portal_sessions (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    token_hash text NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    last_used_at timestamp with time zone,
    refresh_session_id uuid
);


--
-- Name: TABLE guest_portal_sessions; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.guest_portal_sessions IS 'Bearer-token sessions for the self-service guest portal (stores token hashes only)';


--
-- Name: guest_portal_sessions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.guest_portal_sessions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.guest_portal_sessions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: guest_preferences; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.guest_preferences (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    category character varying(50) NOT NULL,
    preference_key character varying(100) NOT NULL,
    preference_value text NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE guest_preferences; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.guest_preferences IS 'Guest preferences organized by category';


--
-- Name: guest_preferences_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.guest_preferences ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.guest_preferences_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: grpc_idempotency_keys; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.grpc_idempotency_keys (
    idempotency_key character varying(255) NOT NULL,
    method_path character varying(255) NOT NULL,
    user_id bigint,
    request_fingerprint character varying(128) NOT NULL,
    response_bytes bytea NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    expires_at timestamp with time zone NOT NULL
);


--
-- Name: guest_reviews; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.guest_reviews (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    booking_id bigint,
    overall_rating numeric(3,2) NOT NULL,
    cleanliness_rating numeric(3,2),
    service_rating numeric(3,2),
    comfort_rating numeric(3,2),
    location_rating numeric(3,2),
    value_rating numeric(3,2),
    title character varying(255),
    content text,
    pros text,
    cons text,
    response text,
    response_at timestamp with time zone,
    response_by bigint,
    is_published boolean DEFAULT false,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT guest_reviews_cleanliness_rating_check CHECK (((cleanliness_rating >= (1)::numeric) AND (cleanliness_rating <= (5)::numeric))),
    CONSTRAINT guest_reviews_comfort_rating_check CHECK (((comfort_rating >= (1)::numeric) AND (comfort_rating <= (5)::numeric))),
    CONSTRAINT guest_reviews_location_rating_check CHECK (((location_rating >= (1)::numeric) AND (location_rating <= (5)::numeric))),
    CONSTRAINT guest_reviews_overall_rating_check CHECK (((overall_rating >= (1)::numeric) AND (overall_rating <= (5)::numeric))),
    CONSTRAINT guest_reviews_service_rating_check CHECK (((service_rating >= (1)::numeric) AND (service_rating <= (5)::numeric))),
    CONSTRAINT guest_reviews_value_rating_check CHECK (((value_rating >= (1)::numeric) AND (value_rating <= (5)::numeric)))
);


--
-- Name: TABLE guest_reviews; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.guest_reviews IS 'Guest reviews and feedback';


--
-- Name: guest_reviews_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.guest_reviews ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.guest_reviews_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: room_current_occupancy; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.room_current_occupancy AS
 SELECT r.id AS room_id,
    r.room_number,
    r.room_type_id,
    rt.name AS room_type_name,
    rt.max_occupancy,
    r.status AS room_status,
    COALESCE(b.adults, 0) AS current_adults,
    COALESCE(b.children, 0) AS current_children,
    COALESCE(b.infants, 0) AS current_infants,
    ((COALESCE(b.adults, 0) + COALESCE(b.children, 0)) + COALESCE(b.infants, 0)) AS current_total_guests,
        CASE
            WHEN (rt.max_occupancy > 0) THEN round((((((COALESCE(b.adults, 0) + COALESCE(b.children, 0)) + COALESCE(b.infants, 0)))::numeric / (rt.max_occupancy)::numeric) * (100)::numeric), 1)
            ELSE NULL::numeric
        END AS occupancy_percentage,
    b.id AS current_booking_id,
    b.booking_number AS current_booking_number,
    b.guest_id AS current_guest_id,
    b.check_in_date,
    b.check_out_date,
        CASE
            WHEN (b.id IS NOT NULL) THEN true
            ELSE false
        END AS is_occupied
   FROM ((public.rooms r
     LEFT JOIN public.room_types rt ON ((r.room_type_id = rt.id)))
     LEFT JOIN LATERAL ( SELECT b_1.id,
            b_1.booking_number,
            b_1.guest_id,
            b_1.check_in_date,
            b_1.check_out_date,
            b_1.adults,
            b_1.children,
            b_1.infants
           FROM public.bookings b_1
          WHERE ((b_1.room_id = r.id) AND ((b_1.status)::text = ANY (ARRAY[('checked_in'::character varying)::text, ('auto_checked_in'::character varying)::text, ('late_checkout'::character varying)::text])) AND (b_1.check_in_date <= CURRENT_DATE))
          ORDER BY (b_1.check_out_date > CURRENT_DATE) DESC, b_1.check_in_date DESC, b_1.id DESC
         LIMIT 1) b ON (true))
  WHERE (r.is_active = true);


--
-- Name: guest_service_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.guest_service_requests (
    id bigint NOT NULL,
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


--
-- Name: guest_service_requests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.guest_service_requests ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.guest_service_requests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: hotel_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.hotel_events (
    id bigint NOT NULL,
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


--
-- Name: hotel_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.hotel_events ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.hotel_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: hotel_occupancy_summary; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.hotel_occupancy_summary AS
 SELECT count(*) AS total_rooms,
    count(*) FILTER (WHERE (is_occupied = true)) AS occupied_rooms,
    count(*) FILTER (WHERE (is_occupied = false)) AS available_rooms,
    round((((count(*) FILTER (WHERE (is_occupied = true)))::numeric / (NULLIF(count(*), 0))::numeric) * (100)::numeric), 1) AS occupancy_rate,
    COALESCE(sum(current_adults), (0)::bigint) AS total_adults,
    COALESCE(sum(current_children), (0)::bigint) AS total_children,
    COALESCE(sum(current_infants), (0)::bigint) AS total_infants,
    COALESCE(sum(current_total_guests), (0)::bigint) AS total_guests,
    COALESCE(sum(max_occupancy), (0)::bigint) AS total_capacity,
        CASE
            WHEN (sum(max_occupancy) > 0) THEN round((((COALESCE(sum(current_total_guests), (0)::bigint))::numeric / (NULLIF(sum(max_occupancy), 0))::numeric) * (100)::numeric), 1)
            ELSE NULL::numeric
        END AS guest_occupancy_rate
   FROM public.room_current_occupancy;


--
-- Name: housekeeping_tasks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.housekeeping_tasks (
    id bigint NOT NULL,
    room_id bigint NOT NULL,
    task_type character varying(50) DEFAULT 'cleaning'::character varying NOT NULL,
    priority character varying(20) DEFAULT 'normal'::character varying,
    status character varying(20) DEFAULT 'pending'::character varying,
    assigned_to bigint,
    scheduled_date date,
    task_date date DEFAULT CURRENT_DATE,
    started_at timestamp with time zone,
    completed_at timestamp with time zone,
    notes text,
    inspection_notes text,
    items_used jsonb,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    checklist_json jsonb DEFAULT '[]'::jsonb NOT NULL,
    inspected_by bigint,
    inspected_at timestamp with time zone,
    inspection_passed boolean,
    CONSTRAINT housekeeping_tasks_priority_check CHECK (((priority)::text = ANY ((ARRAY['low'::character varying, 'normal'::character varying, 'high'::character varying, 'urgent'::character varying])::text[]))),
    CONSTRAINT housekeeping_tasks_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'in_progress'::character varying, 'completed'::character varying, 'void'::character varying])::text[])))
);


--
-- Name: TABLE housekeeping_tasks; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.housekeeping_tasks IS 'Housekeeping task assignments';


--
-- Name: housekeeping_tasks_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.housekeeping_tasks ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.housekeeping_tasks_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: ical_external_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ical_external_events (
    id bigint NOT NULL,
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


--
-- Name: ical_external_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.ical_external_events ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.ical_external_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: ical_feeds; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.ical_feeds (
    id bigint NOT NULL,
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


--
-- Name: ical_feeds_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.ical_feeds ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.ical_feeds_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: invoices; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.invoices (
    id bigint NOT NULL,
    uuid uuid DEFAULT public.gen_uuidv7() NOT NULL,
    invoice_number character varying(50) NOT NULL,
    booking_id bigint NOT NULL,
    bill_to_guest_id bigint,
    bill_to_corporate_id uuid,
    billing_name character varying(255) NOT NULL,
    billing_address text,
    billing_email character varying(255),
    tax_id character varying(100),
    issue_date date DEFAULT CURRENT_DATE NOT NULL,
    due_date date,
    subtotal numeric(12,2) NOT NULL,
    tax_amount numeric(12,2) DEFAULT 0,
    discount_amount numeric(12,2) DEFAULT 0,
    total_amount numeric(12,2) NOT NULL,
    paid_amount numeric(12,2) DEFAULT 0,
    currency character varying(3),
    line_items jsonb NOT NULL,
    status character varying(20) DEFAULT 'draft'::character varying,
    pdf_url text,
    invoice_type character varying(50) DEFAULT 'booking'::character varying,
    payment_terms text,
    room_charges numeric(12,2) DEFAULT 0,
    service_charges numeric(12,2) DEFAULT 0,
    additional_charges numeric(12,2) DEFAULT 0,
    notes text,
    terms text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    sent_at timestamp with time zone,
    paid_at timestamp with time zone,
    balance_due numeric(12,2) GENERATED ALWAYS AS ((total_amount - paid_amount)),
    CONSTRAINT invoices_status_check CHECK (((status)::text = ANY ((ARRAY['draft'::character varying, 'issued'::character varying, 'paid'::character varying, 'overdue'::character varying, 'void'::character varying, 'refunded'::character varying])::text[])))
);


--
-- Name: TABLE invoices; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.invoices IS 'Guest invoices and billing';


--
-- Name: COLUMN invoices.line_items; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.invoices.line_items IS 'Invoice line items as JSON array';


--
-- Name: invoices_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.invoices ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.invoices_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: lost_and_found_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.lost_and_found_items (
    id bigint NOT NULL,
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


--
-- Name: lost_and_found_items_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.lost_and_found_items ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.lost_and_found_items_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: loyalty_accounts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.loyalty_accounts (
    id bigint NOT NULL,
    member_id bigint NOT NULL,
    current_tier_id bigint NOT NULL,
    lifetime_points integer DEFAULT 0 NOT NULL,
    qualifying_points integer DEFAULT 0 NOT NULL,
    qualifying_nights integer DEFAULT 0 NOT NULL,
    qualifying_spend numeric(12,2) DEFAULT 0 NOT NULL,
    tier_evaluation_year integer DEFAULT (EXTRACT(year FROM CURRENT_DATE))::integer NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: loyalty_accounts_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.loyalty_accounts ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.loyalty_accounts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: loyalty_members; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.loyalty_members (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    member_number character varying(50) NOT NULL,
    status character varying(20) DEFAULT 'active'::character varying NOT NULL,
    enrolled_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    closed_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT loyalty_members_status_check CHECK (((status)::text = ANY ((ARRAY['active'::character varying, 'suspended'::character varying, 'closed'::character varying])::text[])))
);


--
-- Name: loyalty_members_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.loyalty_members ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.loyalty_members_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: loyalty_memberships; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.loyalty_memberships (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    program_id bigint NOT NULL,
    tier_id bigint,
    member_number character varying(50) NOT NULL,
    points_balance integer DEFAULT 0,
    lifetime_points integer DEFAULT 0,
    status character varying(20) DEFAULT 'active'::character varying,
    enrolled_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    expires_at timestamp with time zone,
    last_activity_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT loyalty_memberships_status_check CHECK (((status)::text = ANY ((ARRAY['active'::character varying, 'inactive'::character varying, 'suspended'::character varying])::text[])))
);


--
-- Name: TABLE loyalty_memberships; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.loyalty_memberships IS 'Guest memberships in loyalty programs';


--
-- Name: loyalty_memberships_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.loyalty_memberships ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.loyalty_memberships_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: loyalty_program_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.loyalty_program_rules (
    id bigint NOT NULL,
    points_per_currency_unit numeric(10,4) DEFAULT 1 NOT NULL,
    tier_qualification_metric character varying(20) DEFAULT 'points'::character varying NOT NULL,
    point_expiry_months integer,
    redemption_approval_required boolean DEFAULT true NOT NULL,
    earning_enabled boolean DEFAULT true NOT NULL,
    min_eligible_amount numeric(12,2) DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT loyalty_program_rules_id_check CHECK ((id = 1)),
    CONSTRAINT loyalty_program_rules_tier_qualification_metric_check CHECK (((tier_qualification_metric)::text = ANY ((ARRAY['points'::character varying, 'nights'::character varying, 'spend'::character varying])::text[])))
);


--
-- Name: loyalty_programs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.loyalty_programs (
    id bigint NOT NULL,
    name character varying(100) NOT NULL,
    description text,
    points_per_dollar numeric(10,4) DEFAULT 1.0,
    currency character varying(3) DEFAULT public.hotel_currency(),
    is_active boolean DEFAULT true,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE loyalty_programs; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.loyalty_programs IS 'Loyalty program definitions';


--
-- Name: loyalty_programs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.loyalty_programs ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.loyalty_programs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: loyalty_redemptions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.loyalty_redemptions (
    id bigint NOT NULL,
    member_id bigint NOT NULL,
    reward_id bigint NOT NULL,
    transaction_id bigint,
    points_spent integer NOT NULL,
    status character varying(20) DEFAULT 'pending'::character varying NOT NULL,
    requested_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    reviewed_by bigint,
    reviewed_at timestamp with time zone,
    rejection_reason text,
    notes text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT loyalty_redemptions_points_spent_check CHECK ((points_spent > 0)),
    CONSTRAINT loyalty_redemptions_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'approved'::character varying, 'rejected'::character varying, 'fulfilled'::character varying])::text[])))
);


--
-- Name: loyalty_redemptions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.loyalty_redemptions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.loyalty_redemptions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: loyalty_rewards; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.loyalty_rewards (
    id bigint NOT NULL,
    name character varying(120) NOT NULL,
    description text,
    category character varying(50) NOT NULL,
    points_cost integer NOT NULL,
    minimum_tier_id bigint,
    requires_approval boolean DEFAULT false NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    inventory_count integer,
    valid_from date,
    valid_to date,
    terms_conditions text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT loyalty_rewards_inventory_non_negative CHECK (((inventory_count IS NULL) OR (inventory_count >= 0))),
    CONSTRAINT loyalty_rewards_points_cost_check CHECK ((points_cost > 0))
);


--
-- Name: loyalty_rewards_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.loyalty_rewards ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.loyalty_rewards_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: loyalty_tiers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.loyalty_tiers (
    id bigint NOT NULL,
    program_id bigint NOT NULL,
    name character varying(50) NOT NULL,
    min_points integer DEFAULT 0 NOT NULL,
    max_points integer,
    benefits jsonb,
    discount_percentage numeric(5,2) DEFAULT 0,
    points_multiplier numeric(4,2) DEFAULT 1.0,
    color character varying(7),
    icon character varying(100),
    sort_order integer DEFAULT 0,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    code character varying(50),
    min_nights integer DEFAULT 0 NOT NULL,
    min_spend numeric(12,2) DEFAULT 0 NOT NULL,
    is_active boolean DEFAULT true NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE loyalty_tiers; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.loyalty_tiers IS 'Tier levels within loyalty programs';


--
-- Name: loyalty_tiers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.loyalty_tiers ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.loyalty_tiers_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: loyalty_transactions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.loyalty_transactions (
    id bigint NOT NULL,
    member_id bigint NOT NULL,
    account_id bigint NOT NULL,
    transaction_type character varying(20) NOT NULL,
    points_delta integer NOT NULL,
    available_delta integer NOT NULL,
    balance_after integer NOT NULL,
    source_type character varying(50),
    source_id bigint,
    booking_id bigint,
    payment_id bigint,
    invoice_id bigint,
    related_transaction_id bigint,
    description text,
    metadata text,
    actor_user_id bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT loyalty_transactions_transaction_type_check CHECK (((transaction_type)::text = ANY ((ARRAY['pending'::character varying, 'earned'::character varying, 'redeemed'::character varying, 'expired'::character varying, 'adjusted'::character varying, 'reversed'::character varying])::text[])))
);


--
-- Name: loyalty_transactions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.loyalty_transactions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.loyalty_transactions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: maintenance_tickets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.maintenance_tickets (
    id bigint NOT NULL,
    room_id bigint,
    ticket_number character varying(50) NOT NULL,
    title character varying(255) NOT NULL,
    description text,
    category character varying(50) NOT NULL,
    priority character varying(20) DEFAULT 'medium'::character varying,
    status character varying(20) DEFAULT 'open'::character varying,
    assigned_to bigint,
    reported_by bigint,
    estimated_cost numeric(10,2),
    actual_cost numeric(10,2),
    estimated_hours numeric(5,2),
    actual_hours numeric(5,2),
    scheduled_date timestamp with time zone,
    started_at timestamp with time zone,
    resolved_at timestamp with time zone,
    resolution_notes text,
    images jsonb,
    idempotency_key character varying(128),
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT maintenance_tickets_priority_check CHECK (((priority)::text = ANY ((ARRAY['low'::character varying, 'medium'::character varying, 'high'::character varying, 'critical'::character varying])::text[]))),
    CONSTRAINT maintenance_tickets_status_check CHECK (((status)::text = ANY ((ARRAY['open'::character varying, 'in_progress'::character varying, 'on_hold'::character varying, 'resolved'::character varying, 'closed'::character varying])::text[])))
);


--
-- Name: TABLE maintenance_tickets; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.maintenance_tickets IS 'Maintenance work orders';


--
-- Name: maintenance_tickets_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.maintenance_tickets ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.maintenance_tickets_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: night_audit_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.night_audit_details (
    id bigint NOT NULL,
    audit_run_id bigint NOT NULL,
    booking_id bigint,
    room_id bigint,
    record_type character varying(50) NOT NULL,
    action character varying(50) NOT NULL,
    data jsonb,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE night_audit_details; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.night_audit_details IS 'Detailed records of what was posted in each audit';


--
-- Name: night_audit_details_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.night_audit_details ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.night_audit_details_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: night_audit_posted_nights; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.night_audit_posted_nights (
    id bigint NOT NULL,
    booking_id bigint NOT NULL,
    audit_date date NOT NULL,
    room_rate numeric(10,2) NOT NULL,
    room_charge numeric(10,2) NOT NULL,
    service_tax numeric(10,2) NOT NULL,
    tourism_tax numeric(10,2) DEFAULT 0 NOT NULL,
    extra_bed_charge numeric(10,2) DEFAULT 0 NOT NULL,
    extra_bed_tax numeric(10,2) DEFAULT 0 NOT NULL,
    total_posted numeric(10,2) NOT NULL,
    audit_run_id bigint,
    posted_at timestamp with time zone DEFAULT now() NOT NULL,
    posted_by bigint
);


--
-- Name: TABLE night_audit_posted_nights; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.night_audit_posted_nights IS 'Tracks per-night posting for each booking.';


--
-- Name: night_audit_posted_nights_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.night_audit_posted_nights ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.night_audit_posted_nights_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: night_audit_runs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.night_audit_runs (
    id bigint NOT NULL,
    audit_date date NOT NULL,
    run_at timestamp with time zone DEFAULT now() NOT NULL,
    run_by bigint,
    status character varying(20) DEFAULT 'completed'::character varying NOT NULL,
    total_bookings_posted integer DEFAULT 0,
    total_checkins integer DEFAULT 0,
    total_checkouts integer DEFAULT 0,
    total_revenue numeric(12,2) DEFAULT 0,
    total_rooms_occupied integer DEFAULT 0,
    total_rooms_available integer DEFAULT 0,
    occupancy_rate numeric(5,2) DEFAULT 0,
    rooms_available integer DEFAULT 0,
    rooms_occupied integer DEFAULT 0,
    rooms_reserved integer DEFAULT 0,
    rooms_maintenance integer DEFAULT 0,
    rooms_dirty integer DEFAULT 0,
    payment_method_breakdown jsonb DEFAULT '{}'::jsonb,
    booking_channel_breakdown jsonb DEFAULT '{}'::jsonb,
    notes text,
    error_message text,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE night_audit_runs; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.night_audit_runs IS 'Tracks each night audit run with statistics';


--
-- Name: night_audit_runs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.night_audit_runs ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.night_audit_runs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: users; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.users (
    id bigint NOT NULL,
    uuid uuid DEFAULT public.gen_uuidv7() NOT NULL,
    username character varying(100) NOT NULL,
    email character varying(255) NOT NULL,
    password_hash character varying(255),
    full_name character varying(255),
    phone character varying(20),
    avatar_url text,
    user_type public.usertype DEFAULT 'staff'::public.usertype,
    guest_id bigint,
    is_active boolean DEFAULT true,
    is_verified boolean DEFAULT false,
    is_locked boolean DEFAULT false,
    is_super_admin boolean DEFAULT false,
    email_verification_token character varying(255),
    email_token_expires_at timestamp with time zone,
    two_factor_enabled boolean DEFAULT false,
    two_factor_secret character varying(255),
    two_factor_recovery_codes text[],
    failed_login_attempts integer DEFAULT 0,
    locked_until timestamp with time zone,
    last_login_at timestamp with time zone,
    last_login_ip inet,
    password_changed_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_by bigint,
    deleted_at timestamp with time zone,
    google_subject character varying(255),
    must_change_password boolean DEFAULT false NOT NULL,
    password_reset_required_at timestamp with time zone,
    CONSTRAINT users_email_check CHECK (((email)::text = lower((email)::text))),
    CONSTRAINT users_username_check CHECK (((username)::text = lower((username)::text))),
    CONSTRAINT valid_email CHECK (((email)::text ~ '^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$'::text)),
    CONSTRAINT valid_username CHECK (((username)::text ~ '^[a-z0-9][a-z0-9_-]{2,99}$'::text))
);


--
-- Name: TABLE users; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.users IS 'Core user accounts for system authentication';


--
-- Name: users_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.users ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.users_id_seq
    START WITH 1000
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: night_audit_summary; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.night_audit_summary AS
 SELECT nar.id,
    nar.audit_date,
    nar.run_at,
    u.username AS run_by_username,
    nar.status,
    nar.total_bookings_posted,
    nar.total_checkins,
    nar.total_checkouts,
    nar.total_revenue,
    nar.occupancy_rate,
    nar.rooms_available,
    nar.rooms_occupied,
    nar.rooms_reserved,
    nar.rooms_maintenance,
    nar.rooms_dirty,
    nar.notes,
    nar.created_at
   FROM (public.night_audit_runs nar
     LEFT JOIN public.users u ON ((nar.run_by = u.id)))
  ORDER BY nar.audit_date DESC;


--
-- Name: notification_consent_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.notification_consent_events (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    channel character varying(16) DEFAULT 'email'::character varying NOT NULL,
    topic character varying(32) NOT NULL,
    action character varying(8) NOT NULL,
    source character varying(32) NOT NULL,
    policy_version character varying(32),
    actor_type character varying(8) DEFAULT 'guest'::character varying NOT NULL,
    actor_user_id bigint,
    ip_address character varying(64),
    user_agent text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT notification_consent_events_action_check CHECK (((action)::text = ANY ((ARRAY['opt_in'::character varying, 'opt_out'::character varying])::text[]))),
    CONSTRAINT notification_consent_events_actor_type_check CHECK (((actor_type)::text = ANY ((ARRAY['guest'::character varying, 'staff'::character varying, 'system'::character varying])::text[])))
);


--
-- Name: notification_consent_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.notification_consent_events ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.notification_consent_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: notification_subscriptions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.notification_subscriptions (
    id bigint NOT NULL,
    guest_id bigint NOT NULL,
    channel character varying(16) DEFAULT 'email'::character varying NOT NULL,
    topic character varying(32) NOT NULL,
    subscribed boolean DEFAULT false NOT NULL,
    source character varying(32),
    policy_version character varying(32),
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT notification_subscriptions_channel_check CHECK (((channel)::text = 'email'::text)),
    CONSTRAINT notification_subscriptions_topic_check CHECK (((topic)::text = ANY ((ARRAY['announcement'::character varying, 'promotion'::character varying, 'birthday_voucher'::character varying])::text[])))
);


--
-- Name: notification_subscriptions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.notification_subscriptions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.notification_subscriptions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


CREATE TABLE public.number_sequence_counters (
    seq_code character varying(40) NOT NULL,
    period_key character varying(16) NOT NULL,
    last_value bigint DEFAULT 0 NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT number_sequence_counters_last_value_check CHECK ((last_value >= 0))
);


--
-- Name: number_sequences; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.number_sequences (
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


--
-- Name: occupancy_by_room_type; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.occupancy_by_room_type AS
 SELECT rt.id AS room_type_id,
    rt.name AS room_type_name,
    rt.max_occupancy AS capacity_per_room,
    count(DISTINCT r.id) AS total_rooms,
    count(DISTINCT r.id) FILTER (WHERE (b.id IS NOT NULL)) AS occupied_rooms,
    round((((count(DISTINCT r.id) FILTER (WHERE (b.id IS NOT NULL)))::numeric / (NULLIF(count(DISTINCT r.id), 0))::numeric) * (100)::numeric), 1) AS room_occupancy_rate,
    COALESCE(sum(((COALESCE(b.adults, 0) + COALESCE(b.children, 0)) + COALESCE(b.infants, 0))), (0)::bigint) AS total_guests,
    (count(DISTINCT r.id) * rt.max_occupancy) AS total_capacity,
        CASE
            WHEN ((count(DISTINCT r.id) * rt.max_occupancy) > 0) THEN round((((COALESCE(sum(((COALESCE(b.adults, 0) + COALESCE(b.children, 0)) + COALESCE(b.infants, 0))), (0)::bigint))::numeric / (NULLIF((count(DISTINCT r.id) * rt.max_occupancy), 0))::numeric) * (100)::numeric), 1)
            ELSE NULL::numeric
        END AS guest_occupancy_rate
   FROM ((public.room_types rt
     LEFT JOIN public.rooms r ON (((r.room_type_id = rt.id) AND (r.is_active = true))))
     LEFT JOIN LATERAL ( SELECT b_1.id,
            b_1.adults,
            b_1.children,
            b_1.infants
           FROM public.bookings b_1
          WHERE ((b_1.room_id = r.id) AND ((b_1.status)::text = ANY (ARRAY[('checked_in'::character varying)::text, ('auto_checked_in'::character varying)::text, ('late_checkout'::character varying)::text])) AND (b_1.check_in_date <= CURRENT_DATE))
          ORDER BY (b_1.check_out_date > CURRENT_DATE) DESC, b_1.check_in_date DESC, b_1.id DESC
         LIMIT 1) b ON (true))
  WHERE (rt.is_active = true)
  GROUP BY rt.id, rt.name, rt.max_occupancy;


--
-- Name: occupancy_stats; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.occupancy_stats AS
 SELECT date_trunc('day'::text, CURRENT_TIMESTAMP) AS date,
    count(DISTINCT r.id) AS total_rooms,
    count(DISTINCT
        CASE
            WHEN ((b.status)::text = ANY ((ARRAY['checked_in'::character varying, 'auto_checked_in'::character varying, 'late_checkout'::character varying])::text[])) THEN r.id
            ELSE NULL::bigint
        END) AS occupied_rooms,
    count(DISTINCT
        CASE
            WHEN ((r.status)::text = 'available'::text) THEN r.id
            ELSE NULL::bigint
        END) AS available_rooms,
    round((((count(DISTINCT
        CASE
            WHEN ((b.status)::text = ANY ((ARRAY['checked_in'::character varying, 'auto_checked_in'::character varying, 'late_checkout'::character varying])::text[])) THEN r.id
            ELSE NULL::bigint
        END))::numeric / (NULLIF(count(DISTINCT r.id), 0))::numeric) * (100)::numeric), 2) AS occupancy_percentage
   FROM (public.rooms r
     LEFT JOIN public.bookings b ON (((r.id = b.room_id) AND ((b.status)::text = ANY ((ARRAY['checked_in'::character varying, 'auto_checked_in'::character varying, 'late_checkout'::character varying])::text[])) AND (CURRENT_DATE >= b.check_in_date) AND (CURRENT_DATE <= b.check_out_date))))
  WHERE (r.is_active = true);


--
-- Name: online_inventory_allocations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.online_inventory_allocations (
    room_type_id bigint NOT NULL,
    stay_date date NOT NULL,
    walk_in_reserved_rooms integer DEFAULT 0 NOT NULL,
    online_booking_enabled boolean DEFAULT true NOT NULL,
    custom_price numeric(10,2),
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT online_inventory_allocations_walk_in_reserved_rooms_check CHECK ((walk_in_reserved_rooms >= 0)),
    CONSTRAINT online_inventory_allocations_custom_price_check CHECK (((custom_price IS NULL) OR (custom_price > 0)))
);


--
-- Name: passkey_challenges; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.passkey_challenges (
    id uuid DEFAULT public.gen_uuidv7() NOT NULL,
    user_id bigint,
    challenge bytea NOT NULL,
    challenge_type character varying(20) NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    used_at timestamp with time zone,
    CONSTRAINT passkey_challenges_challenge_type_check CHECK (((challenge_type)::text = ANY ((ARRAY['registration'::character varying, 'authentication'::character varying])::text[])))
);


--
-- Name: passkeys; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.passkeys (
    id uuid DEFAULT public.gen_uuidv7() NOT NULL,
    user_id bigint NOT NULL,
    credential_id bytea NOT NULL,
    public_key bytea NOT NULL,
    counter bigint DEFAULT 0,
    transports text[],
    device_type character varying(50),
    device_name character varying(255),
    aaguid uuid,
    backup_eligible boolean DEFAULT false,
    backup_state boolean DEFAULT false,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    last_used_at timestamp with time zone,
    is_active boolean DEFAULT true
);


--
-- Name: TABLE passkeys; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.passkeys IS 'WebAuthn passkey credentials for passwordless authentication';


--
-- Name: payments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payments (
    id bigint NOT NULL,
    uuid uuid DEFAULT public.gen_uuidv7() NOT NULL,
    booking_id bigint NOT NULL,
    amount numeric(12,2) NOT NULL,
    currency character varying(3),
    payment_method character varying(50) NOT NULL,
    payment_type character varying(20) DEFAULT 'booking'::character varying,
    transaction_id character varying(255),
    card_last_four character varying(4),
    card_brand character varying(20),
    payment_gateway character varying(50) DEFAULT 'stripe'::character varying,
    gateway_customer_id character varying(255),
    gateway_payment_intent_id character varying(255),
    gateway_charge_id character varying(255),
    status character varying(20) DEFAULT 'pending'::character varying,
    failure_reason text,
    refund_amount numeric(12,2),
    refunded_at timestamp with time zone,
    refund_reason text,
    gateway_refund_id character varying(255),
    metadata jsonb,
    notes text,
    receipt_url text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    processed_at timestamp with time zone,
    processed_by bigint,
    idempotency_key character varying(160),
    idempotency_fingerprint character varying(64),
    void_reason text,
    voided_at timestamp with time zone,
    voided_by bigint,
    void_reversal_date date,
    CONSTRAINT payments_amount_positive CHECK ((amount > (0)::numeric)),
    CONSTRAINT payments_payment_type_check CHECK (((payment_type)::text = ANY ((ARRAY['booking'::character varying, 'deposit'::character varying, 'service'::character varying, 'damage'::character varying, 'refund'::character varying, 'deposit_forfeited'::character varying])::text[]))),
    CONSTRAINT payments_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'processing'::character varying, 'completed'::character varying, 'failed'::character varying, 'refunded'::character varying, 'void'::character varying])::text[])))
);


--
-- Name: TABLE payments; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.payments IS 'Payment transactions';

--
-- Name: payments_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.payments ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.payments_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: payment_receipt_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_receipt_requests (
    payment_id bigint NOT NULL,
    requested_by bigint,
    request_message text,
    requested_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    uploaded_at timestamp with time zone,
    receipt_path text,
    receipt_content_type character varying(100)
);


--
-- Name: TABLE payment_receipt_requests; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.payment_receipt_requests IS 'Guest receipt upload requests raised against a payment';



--
-- Name: COLUMN payments.payment_gateway; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.payments.payment_gateway IS 'Payment gateway used (stripe, paypal, etc.)';


--
-- Name: COLUMN payments.void_reversal_date; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.payments.void_reversal_date IS 'Business date a reversing journal line posts on when a payment is voided after night audit closed its own day; NULL when the void simply removed it from an open day';


--
-- Name: payment_retry_capabilities; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.payment_retry_capabilities (
    id bigint NOT NULL,
    booking_id bigint NOT NULL,
    payment_id bigint,
    token_hash character varying(80) NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    consumed_at timestamp with time zone,
    replacement_payment_id bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: TABLE payment_retry_capabilities; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.payment_retry_capabilities IS 'Short-lived capability letting a guest replace one rejected payment from an emailed link, with no guest-portal session. Only the token hash is stored, so a database copy cannot yield a working link, and the booking-access token stays separate.';


--
-- Name: COLUMN payment_retry_capabilities.token_hash; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.payment_retry_capabilities.token_hash IS 'SHA-256 of the emailed token, hex-encoded behind a sha256: prefix, matching the booking-access token scheme. The raw token exists only in the delivered mail.';


--
-- Name: COLUMN payment_retry_capabilities.consumed_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.payment_retry_capabilities.consumed_at IS 'Set when the capability is spent creating a replacement payment. Viewing the recovery page deliberately leaves it NULL, so an email scanner following the link cannot exhaust the guest''s one attempt.';


--
-- Name: COLUMN payment_retry_capabilities.replacement_payment_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.payment_retry_capabilities.replacement_payment_id IS 'Payment created when this capability was consumed. A duplicate submission resolves to this row instead of creating a second payment, and it keeps an already-authorized PayPal order capturable after consumption.';


--
-- Name: payment_retry_capabilities_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.payment_retry_capabilities ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.payment_retry_capabilities_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: permissions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.permissions (
    id bigint NOT NULL,
    name character varying(100) NOT NULL,
    resource character varying(50) NOT NULL,
    action character varying(20) NOT NULL,
    description text,
    is_system_permission boolean DEFAULT false,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT permissions_name_check CHECK (((name)::text = lower((name)::text))),
    CONSTRAINT valid_action CHECK (((action)::text = ANY (ARRAY['create'::text, 'read'::text, 'update'::text, 'delete'::text, 'manage'::text, 'execute'::text, 'void'::text, 'refund'::text, 'write'::text, 'verify'::text, 'review'::text, 'assign'::text, 'approve'::text, 'reject'::text, 'escalate'::text, 'override'::text, 'export'::text, 'download'::text, 'reveal'::text, 'request_resubmission'::text, 'view_provider_raw'::text, 'manage_reason_codes'::text, 'manage_risk_rules'::text, 'compose'::text, 'send'::text, 'view'::text, 'export_sensitive'::text, 'import'::text, 'import_sensitive'::text, 'restore'::text]))),
    CONSTRAINT valid_permission_format CHECK (((name)::text ~ '^[a-z][a-z0-9_]*:[a-z][a-z0-9_]*$'::text))
);


--
-- Name: TABLE permissions; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.permissions IS 'Granular permissions for resources';


--
-- Name: permissions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.permissions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.permissions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: points_transactions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.points_transactions (
    id bigint NOT NULL,
    membership_id bigint NOT NULL,
    transaction_type character varying(20) NOT NULL,
    points integer NOT NULL,
    balance_after integer NOT NULL,
    reference_type character varying(50),
    reference_id bigint,
    description text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    CONSTRAINT points_transactions_transaction_type_check CHECK (((transaction_type)::text = ANY ((ARRAY['earn'::character varying, 'redeem'::character varying, 'adjust'::character varying, 'expire'::character varying, 'transfer'::character varying])::text[])))
);


--
-- Name: TABLE points_transactions; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.points_transactions IS 'Points earning and redemption history';


--
-- Name: points_transactions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.points_transactions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.points_transactions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: promotion_channels; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.promotion_channels (
    promotion_id bigint NOT NULL,
    booking_channel_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: promotion_exclusions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.promotion_exclusions (
    promotion_id bigint NOT NULL,
    excluded_promotion_id bigint NOT NULL,
    CONSTRAINT promotion_exclusions_check CHECK ((promotion_id <> excluded_promotion_id))
);


--
-- Name: promotion_loyalty_tiers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.promotion_loyalty_tiers (
    promotion_id bigint NOT NULL,
    loyalty_tier_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: promotion_rate_plans; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.promotion_rate_plans (
    promotion_id bigint NOT NULL,
    rate_plan_id bigint NOT NULL
);


--
-- Name: promotion_room_types; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.promotion_room_types (
    promotion_id bigint NOT NULL,
    room_type_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: promotions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.promotions (
    id bigint NOT NULL,
    slug character varying(120) NOT NULL,
    name character varying(160) NOT NULL,
    description text,
    terms text,
    status character varying(16) DEFAULT 'draft'::character varying NOT NULL,
    promotion_kind character varying(16) DEFAULT 'voucher'::character varying NOT NULL,
    discount_type character varying(24) NOT NULL,
    discount_value numeric(12,2) NOT NULL,
    max_discount_amount numeric(12,2),
    currency character varying(3) DEFAULT public.hotel_currency() NOT NULL,
    claim_starts_at timestamp with time zone,
    claim_ends_at timestamp with time zone,
    stay_starts_on date,
    stay_ends_on date,
    min_nights integer DEFAULT 1 NOT NULL,
    max_nights integer,
    min_subtotal numeric(12,2) DEFAULT 0 NOT NULL,
    claim_limit integer,
    claimed_count integer DEFAULT 0 NOT NULL,
    per_guest_limit integer DEFAULT 1 NOT NULL,
    is_public boolean DEFAULT true NOT NULL,
    is_cancellable boolean DEFAULT true NOT NULL,
    internal_code character varying(64),
    objective character varying(24),
    version integer DEFAULT 1 NOT NULL,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    budget_cap numeric(12,2),
    budget_spent numeric(12,2) DEFAULT 0 NOT NULL,
    auto_pause_on_budget boolean DEFAULT false NOT NULL,
    stacking_mode character varying(24) DEFAULT 'exclusive'::character varying NOT NULL,
    exclusion_group character varying(64),
    advance_booking_min_days integer,
    advance_booking_max_days integer,
    allowed_checkin_days smallint[],
    allowed_stay_days smallint[],
    cloned_from_id bigint,
    CONSTRAINT promotions_claim_limit_valid CHECK (((claim_limit IS NULL) OR (claim_limit >= 0))),
    CONSTRAINT promotions_claim_window_valid CHECK (((claim_starts_at IS NULL) OR (claim_ends_at IS NULL) OR (claim_ends_at > claim_starts_at))),
    CONSTRAINT promotions_claimed_count_valid CHECK (((claimed_count >= 0) AND ((claim_limit IS NULL) OR (claimed_count <= claim_limit)))),
    CONSTRAINT promotions_currency_valid CHECK (((length((currency)::text) = 3) AND ((currency)::text = upper((currency)::text)))),
    CONSTRAINT promotions_discount_type_check CHECK (((discount_type)::text = ANY ((ARRAY['percentage'::character varying, 'fixed_amount'::character varying])::text[]))),
    CONSTRAINT promotions_discount_value_valid CHECK (((discount_value >= (0)::numeric) AND (((discount_type)::text <> 'percentage'::text) OR (discount_value <= (100)::numeric)))),
    CONSTRAINT promotions_max_discount_valid CHECK (((max_discount_amount IS NULL) OR (max_discount_amount >= (0)::numeric))),
    CONSTRAINT promotions_min_subtotal_valid CHECK ((min_subtotal >= (0)::numeric)),
    CONSTRAINT promotions_name_not_blank CHECK ((length(TRIM(BOTH FROM name)) > 0)),
    CONSTRAINT promotions_nights_valid CHECK (((min_nights >= 1) AND ((max_nights IS NULL) OR (max_nights >= min_nights)))),
    CONSTRAINT promotions_objective_check CHECK (((objective IS NULL) OR ((objective)::text = ANY ((ARRAY['occupancy'::character varying, 'acquisition'::character varying, 'retention'::character varying, 'upsell'::character varying, 'loyalty'::character varying, 'other'::character varying])::text[])))),
    CONSTRAINT promotions_per_guest_limit_valid CHECK ((per_guest_limit >= 1)),
    CONSTRAINT promotions_promotion_kind_check CHECK (((promotion_kind)::text = ANY ((ARRAY['deal'::character varying, 'voucher'::character varying])::text[]))),
    CONSTRAINT promotions_slug_not_blank CHECK ((length(TRIM(BOTH FROM slug)) > 0)),
    CONSTRAINT promotions_stacking_mode_check CHECK (((stacking_mode)::text = ANY (ARRAY[('exclusive'::character varying)::text, ('stackable_with_loyalty'::character varying)::text, ('stackable'::character varying)::text]))),
    CONSTRAINT promotions_status_check CHECK (((status)::text = ANY ((ARRAY['draft'::character varying, 'published'::character varying, 'paused'::character varying, 'cancelled'::character varying, 'archived'::character varying])::text[]))),
    CONSTRAINT promotions_stay_window_valid CHECK (((stay_starts_on IS NULL) OR (stay_ends_on IS NULL) OR (stay_ends_on >= stay_starts_on))),
    CONSTRAINT promotions_version_valid CHECK ((version >= 1))
);


--
-- Name: promotions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.promotions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.promotions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: rate_limit_buckets; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rate_limit_buckets (
    bucket text NOT NULL,
    window_start timestamp with time zone NOT NULL,
    count integer NOT NULL
);


--
-- Name: rate_plan_restrictions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rate_plan_restrictions (
    id bigint NOT NULL,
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


--
-- Name: rate_plan_restrictions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.rate_plan_restrictions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.rate_plan_restrictions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: rate_plans; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.rate_plans (
    id bigint NOT NULL,
    name character varying(100) NOT NULL,
    code character varying(20) NOT NULL,
    description text,
    plan_type character varying(50) DEFAULT 'standard'::character varying,
    adjustment_type character varying(20) DEFAULT 'percentage'::character varying,
    adjustment_value numeric(10,2),
    valid_from date,
    valid_to date,
    applies_monday boolean DEFAULT true,
    applies_tuesday boolean DEFAULT true,
    applies_wednesday boolean DEFAULT true,
    applies_thursday boolean DEFAULT true,
    applies_friday boolean DEFAULT true,
    applies_saturday boolean DEFAULT true,
    applies_sunday boolean DEFAULT true,
    min_nights integer DEFAULT 1,
    max_nights integer,
    min_advance_booking integer DEFAULT 0,
    max_advance_booking integer,
    blackout_dates jsonb,
    is_active boolean DEFAULT true,
    priority integer DEFAULT 0,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT rate_plans_adjustment_type_check CHECK (((adjustment_type)::text = ANY ((ARRAY['percentage'::character varying, 'fixed'::character varying, 'override'::character varying])::text[]))),
    CONSTRAINT rate_plans_plan_type_check CHECK (((plan_type)::text = ANY ((ARRAY['standard'::character varying, 'seasonal'::character varying, 'promotional'::character varying, 'corporate'::character varying, 'group'::character varying, 'package'::character varying])::text[])))
);


--
-- Name: TABLE rate_plans; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.rate_plans IS 'Rate plan definitions for pricing strategies';


--
-- Name: rate_plans_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.rate_plans ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.rate_plans_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: refresh_token_history; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.refresh_token_history (
    token_hash text NOT NULL,
    session_id uuid NOT NULL,
    user_id bigint NOT NULL,
    rotated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: refresh_tokens; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.refresh_tokens (
    id uuid DEFAULT public.gen_uuidv7() NOT NULL,
    user_id bigint NOT NULL,
    token_hash character varying(255) NOT NULL,
    device_info jsonb,
    ip_address inet,
    user_agent text,
    expires_at timestamp with time zone NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    last_used_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    is_revoked boolean DEFAULT false,
    revoked_at timestamp with time zone,
    revoked_by bigint,
    client_timezone text,
    previous_token_hash character varying(128)
);


--
-- Name: TABLE refresh_tokens; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.refresh_tokens IS 'JWT refresh tokens for session management';


--
-- Name: COLUMN refresh_tokens.client_timezone; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.refresh_tokens.client_timezone IS 'IANA timezone reported by the client when the session was created; approximate location only.';


--
-- Name: revenue_summary; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.revenue_summary AS
 SELECT date_trunc('month'::text, (check_in_date)::timestamp with time zone) AS month,
    count(*) AS total_bookings,
    sum(total_amount) AS total_revenue,
    sum(subtotal) AS room_revenue,
    sum(tax_amount) AS tax_collected,
    avg(total_amount) AS average_booking_value,
    sum(
        CASE
            WHEN ((payment_status)::text = 'paid'::text) THEN total_amount
            ELSE (0)::numeric
        END) AS collected_revenue
   FROM public.bookings b
  WHERE ((status)::text <> ALL ((ARRAY['pending'::character varying, 'pending_payment'::character varying, 'pending_confirmation'::character varying, 'voided'::character varying, 'comp_void'::character varying, 'no_show'::character varying])::text[]))
  GROUP BY (date_trunc('month'::text, (check_in_date)::timestamp with time zone))
  ORDER BY (date_trunc('month'::text, (check_in_date)::timestamp with time zone)) DESC;


--
-- Name: reward_catalog; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.reward_catalog (
    id bigint NOT NULL,
    program_id bigint NOT NULL,
    name character varying(100) NOT NULL,
    description text,
    category character varying(50) NOT NULL,
    points_required integer NOT NULL,
    quantity_available integer,
    valid_from timestamp with time zone,
    valid_to timestamp with time zone,
    is_active boolean DEFAULT true,
    terms_conditions text,
    image_url text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE reward_catalog; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.reward_catalog IS 'Available rewards for redemption';


--
-- Name: reward_catalog_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.reward_catalog ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.reward_catalog_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: reward_redemptions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.reward_redemptions (
    id bigint NOT NULL,
    membership_id bigint NOT NULL,
    reward_id bigint NOT NULL,
    booking_id bigint,
    points_spent integer NOT NULL,
    status character varying(20) DEFAULT 'pending'::character varying,
    redemption_code character varying(50),
    redeemed_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    used_at timestamp with time zone,
    expires_at timestamp with time zone,
    notes text,
    CONSTRAINT reward_redemptions_status_check CHECK (((status)::text = ANY ((ARRAY['pending'::character varying, 'confirmed'::character varying, 'used'::character varying, 'void'::character varying, 'expired'::character varying])::text[])))
);


--
-- Name: TABLE reward_redemptions; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.reward_redemptions IS 'Reward redemption records';


--
-- Name: reward_redemptions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.reward_redemptions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.reward_redemptions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: role_permissions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.role_permissions (
    role_id bigint NOT NULL,
    permission_id bigint NOT NULL,
    granted_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    granted_by bigint
);


--
-- Name: roles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.roles (
    id bigint NOT NULL,
    name character varying(50) NOT NULL,
    display_name character varying(100) NOT NULL,
    description text,
    is_system_role boolean DEFAULT false,
    priority integer DEFAULT 0,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT roles_name_check CHECK (((name)::text = lower((name)::text))),
    CONSTRAINT valid_role_name CHECK (((name)::text ~ '^[a-z][a-z0-9_]*$'::text))
);


--
-- Name: TABLE roles; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.roles IS 'Role definitions for role-based access control';


--
-- Name: roles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.roles ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.roles_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: room_allotments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_allotments (
    id bigint NOT NULL,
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


--
-- Name: room_allotments_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.room_allotments ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.room_allotments_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: room_amenities; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_amenities (
    room_id bigint NOT NULL,
    amenity_id bigint NOT NULL,
    is_complimentary boolean DEFAULT true NOT NULL,
    notes text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: room_blocks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_blocks (
    id bigint NOT NULL,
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


--
-- Name: room_blocks_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.room_blocks ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.room_blocks_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: room_changes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_changes (
    id bigint NOT NULL,
    booking_id bigint NOT NULL,
    from_room_id bigint NOT NULL,
    to_room_id bigint NOT NULL,
    guest_id bigint,
    reason text,
    changed_by bigint,
    changed_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE room_changes; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.room_changes IS 'Tracks room changes during guest stays';


--
-- Name: COLUMN room_changes.booking_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.room_changes.booking_id IS 'The booking that had the room change';


--
-- Name: COLUMN room_changes.from_room_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.room_changes.from_room_id IS 'Original room the guest was in';


--
-- Name: COLUMN room_changes.to_room_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.room_changes.to_room_id IS 'New room the guest moved to';


--
-- Name: COLUMN room_changes.reason; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.room_changes.reason IS 'Reason for the room change';


--
-- Name: COLUMN room_changes.changed_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.room_changes.changed_by IS 'Staff member who processed the change';


--
-- Name: room_changes_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.room_changes ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.room_changes_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: room_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_events (
    id bigint NOT NULL,
    room_id bigint NOT NULL,
    event_type character varying(50) DEFAULT 'status_change'::character varying NOT NULL,
    status character varying(20),
    priority character varying(20) DEFAULT 'normal'::character varying,
    notes text,
    scheduled_date timestamp with time zone,
    created_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: room_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.room_events ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.room_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: room_history; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_history (
    id bigint NOT NULL,
    room_id bigint NOT NULL,
    from_status character varying(20),
    to_status character varying(20) NOT NULL,
    notes text,
    start_date timestamp with time zone,
    end_date timestamp with time zone,
    changed_by bigint,
    is_auto_generated boolean DEFAULT false,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE room_history; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.room_history IS 'History of room status changes';


--
-- Name: room_history_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.room_history ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.room_history_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: room_rates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_rates (
    id bigint NOT NULL,
    rate_plan_id bigint NOT NULL,
    room_type_id bigint NOT NULL,
    price numeric(10,2) NOT NULL,
    effective_from date NOT NULL,
    effective_to date,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT room_rates_effective_range CHECK (((effective_to IS NULL) OR (effective_to >= effective_from))),
    CONSTRAINT room_rates_price_non_negative CHECK ((price >= (0)::numeric))
);


--
-- Name: TABLE room_rates; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.room_rates IS 'Specific prices for room types under rate plans';


--
-- Name: room_rates_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.room_rates ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.room_rates_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: room_status_change_log; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_status_change_log (
    id uuid DEFAULT public.gen_uuidv7() NOT NULL,
    room_id bigint NOT NULL,
    from_status character varying(20),
    to_status character varying(20),
    trigger_source character varying(100),
    booking_id bigint,
    was_blocked boolean DEFAULT false,
    reason text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: room_status_summary; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.room_status_summary AS
 SELECT status,
    count(*) AS count,
    round((((count(*))::numeric * 100.0) / sum(count(*)) OVER ()), 2) AS percentage,
    json_agg(json_build_object('id', id, 'room_number', room_number, 'floor', floor) ORDER BY room_number) AS rooms
   FROM public.rooms r
  WHERE (is_active = true)
  GROUP BY status;


--
-- Name: room_status_transitions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_status_transitions (
    from_status character varying(20) NOT NULL,
    to_status character varying(20) NOT NULL,
    is_allowed boolean DEFAULT true,
    requires_permission character varying(100),
    notes text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE room_status_transitions; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.room_status_transitions IS 'Defines valid room status transitions';


--
-- Name: room_type_amenities; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.room_type_amenities (
    room_type_id bigint NOT NULL,
    amenity_id bigint NOT NULL,
    is_complimentary boolean DEFAULT true
);


--
-- Name: route_access_policies; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.route_access_policies (
    route_id character varying(100) NOT NULL,
    path character varying(255) NOT NULL,
    nav_label character varying(100),
    nav_group character varying(50),
    required_permissions jsonb DEFAULT '[]'::jsonb NOT NULL,
    required_roles jsonb DEFAULT '[]'::jsonb NOT NULL,
    excluded_roles jsonb DEFAULT '[]'::jsonb NOT NULL,
    nav_permissions jsonb DEFAULT '[]'::jsonb NOT NULL,
    nav_roles jsonb DEFAULT '[]'::jsonb NOT NULL,
    nav_excluded_roles jsonb DEFAULT '[]'::jsonb NOT NULL,
    is_navigation boolean DEFAULT false NOT NULL,
    is_system_policy boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT valid_route_access_policy_arrays CHECK (((jsonb_typeof(required_permissions) = 'array'::text) AND (jsonb_typeof(required_roles) = 'array'::text) AND (jsonb_typeof(excluded_roles) = 'array'::text) AND (jsonb_typeof(nav_permissions) = 'array'::text) AND (jsonb_typeof(nav_roles) = 'array'::text) AND (jsonb_typeof(nav_excluded_roles) = 'array'::text))),
    CONSTRAINT valid_route_access_policy_id CHECK (((route_id)::text ~ '^[a-z][a-z0-9_-]*$'::text))
);


--
-- Name: seasonal_theme_schedules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.seasonal_theme_schedules (
    id bigint NOT NULL,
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


--
-- Name: seasonal_theme_schedules_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.seasonal_theme_schedules ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.seasonal_theme_schedules_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: self_checkin_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.self_checkin_events (
    id bigint NOT NULL,
    booking_id bigint NOT NULL,
    guest_id bigint,
    ekyc_verification_id bigint,
    user_id bigint,
    checked_in_at timestamp with time zone,
    room_key_issued boolean DEFAULT false,
    digital_key_sent boolean DEFAULT false,
    device_type character varying(100),
    checkin_location character varying(255),
    event_type character varying(100),
    source character varying(100),
    event_data text,
    ip_address character varying(64),
    user_agent text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: self_checkin_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.self_checkin_events ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.self_checkin_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: services; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.services (
    id bigint NOT NULL,
    name character varying(100) NOT NULL,
    category character varying(50) NOT NULL,
    description text,
    unit_price numeric(10,2) NOT NULL,
    unit_type character varying(20) DEFAULT 'item'::character varying,
    tax_rate numeric(5,2) DEFAULT 0,
    is_taxable boolean DEFAULT true,
    is_active boolean DEFAULT true,
    image_url text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    code character varying(40),
    department_code character varying(40) DEFAULT 'extras'::character varying NOT NULL,
    is_guest_selectable boolean DEFAULT false NOT NULL,
    sort_order integer DEFAULT 0 NOT NULL
);


--
-- Name: TABLE services; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.services IS 'Additional service catalog';


--
-- Name: services_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.services ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.services_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: shift_handovers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.shift_handovers (
    id bigint NOT NULL,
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


--
-- Name: shift_handovers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.shift_handovers ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.shift_handovers_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: sms_deliveries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sms_deliveries (
    id bigint NOT NULL,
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


--
-- Name: sms_deliveries_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.sms_deliveries ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.sms_deliveries_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: support_action_idempotency_keys; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.support_action_idempotency_keys (
    id bigint NOT NULL,
    conversation_id bigint NOT NULL,
    actor_user_id bigint NOT NULL,
    idempotency_key character varying(128) NOT NULL,
    action character varying(64) NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: support_action_idempotency_keys_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.support_action_idempotency_keys ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.support_action_idempotency_keys_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: support_conversations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.support_conversations (
    id bigint NOT NULL,
    conversation_number character varying(40) NOT NULL,
    guest_id bigint NOT NULL,
    booking_id bigint,
    subject character varying(160) NOT NULL,
    category character varying(32) NOT NULL,
    status character varying(32) DEFAULT 'waiting_for_staff'::character varying NOT NULL,
    priority character varying(16) DEFAULT 'normal'::character varying NOT NULL,
    assigned_team character varying(64) DEFAULT 'front_desk'::character varying NOT NULL,
    assigned_to_user_id bigint,
    escalation_level smallint DEFAULT 0 NOT NULL,
    escalated_at timestamp with time zone,
    first_response_due_at timestamp with time zone,
    resolution_due_at timestamp with time zone,
    first_response_at timestamp with time zone,
    resolved_at timestamp with time zone,
    closed_at timestamp with time zone,
    resolution_code character varying(64),
    resolution_summary text,
    reopen_count integer DEFAULT 0 NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    last_activity_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT support_conversations_escalation_level_check CHECK (((escalation_level >= 0) AND (escalation_level <= 3))),
    CONSTRAINT support_conversations_priority_check CHECK (((priority)::text = ANY ((ARRAY['low'::character varying, 'normal'::character varying, 'high'::character varying, 'urgent'::character varying])::text[]))),
    CONSTRAINT support_conversations_reopen_count_check CHECK ((reopen_count >= 0)),
    CONSTRAINT support_conversations_status_check CHECK (((status)::text = ANY ((ARRAY['waiting_for_staff'::character varying, 'waiting_for_guest'::character varying, 'resolved'::character varying, 'closed'::character varying])::text[]))),
    CONSTRAINT support_conversations_version_check CHECK ((version >= 1))
);


--
-- Name: support_conversations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.support_conversations ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.support_conversations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: support_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.support_events (
    id bigint NOT NULL,
    conversation_id bigint NOT NULL,
    actor_guest_id bigint,
    actor_user_id bigint,
    event_type character varying(64) NOT NULL,
    from_status character varying(32),
    to_status character varying(32),
    details jsonb,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: support_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.support_events ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.support_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: support_guest_request_idempotency_keys; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.support_guest_request_idempotency_keys (
    guest_id bigint NOT NULL,
    idempotency_key character varying(128) NOT NULL,
    conversation_id bigint NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);


--
-- Name: support_messages; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.support_messages (
    id bigint NOT NULL,
    conversation_id bigint NOT NULL,
    author_type character varying(16) NOT NULL,
    author_guest_id bigint,
    author_user_id bigint,
    body text NOT NULL,
    client_message_id character varying(128),
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT support_messages_author_type_check CHECK (((author_type)::text = ANY ((ARRAY['guest'::character varying, 'staff'::character varying, 'system'::character varying])::text[])))
);


--
-- Name: support_messages_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.support_messages ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.support_messages_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: system_settings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.system_settings (
    id bigint NOT NULL,
    key character varying(100) NOT NULL,
    value text NOT NULL,
    value_type character varying(20) DEFAULT 'string'::character varying,
    category character varying(50) DEFAULT 'general'::character varying,
    description text,
    is_public boolean DEFAULT false,
    is_encrypted boolean DEFAULT false,
    validation_pattern character varying(255),
    default_value text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_by bigint,
    CONSTRAINT system_settings_value_type_check CHECK (((value_type)::text = ANY ((ARRAY['string'::character varying, 'number'::character varying, 'boolean'::character varying, 'json'::character varying])::text[])))
);


--
-- Name: TABLE system_settings; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.system_settings IS 'System-wide configuration settings including tax rates';


--
-- Name: system_settings_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.system_settings ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.system_settings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: tax_rate_schedules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.tax_rate_schedules (
    id bigint NOT NULL,
    tax_code character varying(40) NOT NULL,
    name character varying(120) NOT NULL,
    rate numeric(10,4) NOT NULL,
    rate_type character varying(20) NOT NULL,
    effective_from date NOT NULL,
    effective_to date,
    effective_period daterange GENERATED ALWAYS AS (daterange(effective_from,
        CASE
            WHEN (effective_to IS NULL) THEN 'infinity'::date
            ELSE (effective_to + 1)
        END, '[)'::text)),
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


--
-- Name: tax_rate_schedules_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.tax_rate_schedules ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.tax_rate_schedules_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: team_members; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.team_members (
    team_id bigint NOT NULL,
    user_id bigint NOT NULL,
    is_lead boolean DEFAULT false NOT NULL,
    joined_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    added_by bigint,
    expires_at timestamp with time zone
);


--
-- Name: COLUMN team_members.expires_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.team_members.expires_at IS 'Membership lapses at this instant; the permission-resolution query filters on it.';


--
-- Name: team_roles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.team_roles (
    team_id bigint NOT NULL,
    role_id bigint NOT NULL,
    granted_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    granted_by bigint
);


--
-- Name: teams; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.teams (
    id bigint NOT NULL,
    uuid uuid DEFAULT public.gen_uuidv7() NOT NULL,
    code character varying(50) NOT NULL,
    name character varying(100) NOT NULL,
    description text,
    is_active boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    created_by bigint,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_by bigint,
    deleted_at timestamp with time zone,
    CONSTRAINT valid_team_code CHECK (((code)::text ~ '^[a-z][a-z0-9_]*$'::text))
);


--
-- Name: TABLE teams; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.teams IS 'Departments / working teams. Membership confers the roles in team_roles.';


--
-- Name: teams_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.teams ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.teams_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: two_factor_challenges; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.two_factor_challenges (
    user_id bigint NOT NULL,
    challenge_code character varying(255) NOT NULL,
    purpose character varying(50) NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE two_factor_challenges; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.two_factor_challenges IS 'Short-lived challenges issued while a user sets up two-factor authentication; one active challenge per (user, purpose)';


--
-- Name: user_roles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_roles (
    user_id bigint NOT NULL,
    role_id bigint NOT NULL,
    assigned_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    assigned_by bigint,
    expires_at timestamp with time zone
);


--
-- Name: user_complete; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.user_complete AS
 SELECT u.id,
    u.uuid,
    u.username,
    u.email,
    u.full_name,
    u.user_type,
    u.is_active,
    u.is_verified,
    u.is_super_admin,
    u.last_login_at,
    array_agg(DISTINCT r.name) FILTER (WHERE (r.name IS NOT NULL)) AS roles,
    array_agg(DISTINCT p.name) FILTER (WHERE (p.name IS NOT NULL)) AS permissions
   FROM ((((public.users u
     LEFT JOIN public.user_roles ur ON ((u.id = ur.user_id)))
     LEFT JOIN public.roles r ON ((ur.role_id = r.id)))
     LEFT JOIN public.role_permissions rp ON ((r.id = rp.role_id)))
     LEFT JOIN public.permissions p ON ((rp.permission_id = p.id)))
  WHERE (u.deleted_at IS NULL)
  GROUP BY u.id, u.uuid, u.username, u.email, u.full_name, u.user_type, u.is_active, u.is_verified, u.is_super_admin, u.last_login_at;


--
-- Name: user_guests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_guests (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    guest_id bigint NOT NULL,
    relationship_type character varying(50) DEFAULT 'family'::character varying,
    can_book_for boolean DEFAULT true,
    can_view_bookings boolean DEFAULT true,
    can_modify boolean DEFAULT false,
    notes text,
    linked_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


--
-- Name: TABLE user_guests; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.user_guests IS 'Links users to guests they can book/manage on behalf of';


--
-- Name: user_guests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.user_guests ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.user_guests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: user_permissions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_permissions (
    user_id bigint NOT NULL,
    permission_id bigint NOT NULL,
    assigned_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    assigned_by bigint,
    effect character varying(10) DEFAULT 'allow'::character varying NOT NULL,
    expires_at timestamp with time zone,
    CONSTRAINT user_permissions_effect_check CHECK (((effect)::text = ANY (ARRAY[('allow'::character varying)::text, ('deny'::character varying)::text])))
);


--
-- Name: user_sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_sessions (
    id bigint NOT NULL,
    session_id uuid DEFAULT public.gen_uuidv7() NOT NULL,
    user_id bigint NOT NULL,
    ip_address inet,
    user_agent text,
    device_info jsonb,
    started_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    last_activity_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP,
    expires_at timestamp with time zone NOT NULL,
    is_active boolean DEFAULT true
);


--
-- Name: TABLE user_sessions; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.user_sessions IS 'Active user sessions for tracking';


--
-- Name: user_sessions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.user_sessions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.user_sessions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: utility_bill_meters; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.utility_bill_meters (
    bill_id bigint NOT NULL,
    meter_id bigint NOT NULL
);


--
-- Name: utility_bills; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.utility_bills (
    id bigint NOT NULL,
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


--
-- Name: utility_bills_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.utility_bills ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.utility_bills_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: utility_meter_readings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.utility_meter_readings (
    id bigint NOT NULL,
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


--
-- Name: utility_meter_readings_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.utility_meter_readings ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.utility_meter_readings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: utility_meters; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.utility_meters (
    id bigint NOT NULL,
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


--
-- Name: utility_meters_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.utility_meters ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.utility_meters_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: utility_tariffs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.utility_tariffs (
    id bigint NOT NULL,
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


--
-- Name: utility_tariffs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.utility_tariffs ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.utility_tariffs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: voucher_batches; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.voucher_batches (
    id bigint NOT NULL,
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


--
-- Name: voucher_batches_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.voucher_batches ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.voucher_batches_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: voucher_redemption_allocations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.voucher_redemption_allocations (
    id bigint NOT NULL,
    redemption_id bigint NOT NULL,
    booking_id bigint NOT NULL,
    stay_date date NOT NULL,
    gross_amount numeric(12,2) NOT NULL,
    discount_amount numeric(12,2) NOT NULL,
    net_amount numeric(12,2) NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT voucher_redemption_allocations_check CHECK (((discount_amount >= (0)::numeric) AND (discount_amount <= gross_amount))),
    CONSTRAINT voucher_redemption_allocations_check1 CHECK (((net_amount >= (0)::numeric) AND (net_amount = (gross_amount - discount_amount)))),
    CONSTRAINT voucher_redemption_allocations_gross_amount_check CHECK ((gross_amount >= (0)::numeric))
);


--
-- Name: voucher_redemption_allocations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.voucher_redemption_allocations ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.voucher_redemption_allocations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: voucher_redemptions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.voucher_redemptions (
    id bigint NOT NULL,
    voucher_id bigint NOT NULL,
    promotion_id bigint NOT NULL,
    booking_id bigint NOT NULL,
    guest_id bigint NOT NULL,
    status character varying(16) DEFAULT 'applied'::character varying NOT NULL,
    gross_subtotal numeric(12,2) NOT NULL,
    discount_type character varying(24) NOT NULL,
    discount_value numeric(12,2) NOT NULL,
    discount_amount numeric(12,2) NOT NULL,
    net_total numeric(12,2) NOT NULL,
    applied_by bigint,
    applied_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    reversed_by bigint,
    reversed_at timestamp with time zone,
    reversal_reason text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    balance_before numeric(12,2),
    balance_after numeric(12,2),
    CONSTRAINT voucher_redemptions_check CHECK (((discount_value >= (0)::numeric) AND (((discount_type)::text <> 'percentage'::text) OR (discount_value <= (100)::numeric)))),
    CONSTRAINT voucher_redemptions_check1 CHECK (((discount_amount >= (0)::numeric) AND (discount_amount <= gross_subtotal))),
    CONSTRAINT voucher_redemptions_check2 CHECK (((net_total >= (0)::numeric) AND (net_total = (gross_subtotal - discount_amount)))),
    CONSTRAINT voucher_redemptions_discount_type_check CHECK (((discount_type)::text = ANY ((ARRAY['percentage'::character varying, 'fixed_amount'::character varying])::text[]))),
    CONSTRAINT voucher_redemptions_gross_subtotal_check CHECK ((gross_subtotal >= (0)::numeric)),
    CONSTRAINT voucher_redemptions_status_check CHECK (((status)::text = ANY ((ARRAY['applied'::character varying, 'reversed'::character varying])::text[])))
);


--
-- Name: voucher_redemptions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.voucher_redemptions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.voucher_redemptions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: vouchers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.vouchers (
    id bigint NOT NULL,
    promotion_id bigint NOT NULL,
    guest_id bigint,
    code character varying(64) NOT NULL,
    status character varying(16) DEFAULT 'available'::character varying NOT NULL,
    source character varying(16) NOT NULL,
    expires_at timestamp with time zone,
    redeemed_at timestamp with time zone,
    revoked_at timestamp with time zone,
    revoked_by bigint,
    revocation_reason text,
    issued_by bigint,
    claimed_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    source_reference character varying(64),
    batch_id bigint,
    voucher_kind character varying(24) DEFAULT 'promo'::character varying NOT NULL,
    initial_value numeric(12,2),
    remaining_balance numeric(12,2),
    currency character varying(3),
    max_uses integer DEFAULT 1 NOT NULL,
    uses_count integer DEFAULT 0 NOT NULL,
    CONSTRAINT vouchers_code_not_blank CHECK ((length(TRIM(BOTH FROM code)) > 0)),
    CONSTRAINT vouchers_max_uses_check CHECK ((max_uses > 0)),
    CONSTRAINT vouchers_source_check CHECK (((source)::text = ANY ((ARRAY['guest_claim'::character varying, 'admin_issue'::character varying])::text[]))),
    CONSTRAINT vouchers_status_check CHECK (((status)::text = ANY ((ARRAY['available'::character varying, 'redeemed'::character varying, 'revoked'::character varying])::text[]))),
    CONSTRAINT vouchers_uses_count_check CHECK ((uses_count >= 0)),
    CONSTRAINT vouchers_voucher_kind_check CHECK (((voucher_kind)::text = ANY (ARRAY[('promo'::character varying)::text, ('gift_card'::character varying)::text, ('stored_value'::character varying)::text])))
);


--
-- Name: vouchers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.vouchers ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.vouchers_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: wakeup_calls; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.wakeup_calls (
    id bigint NOT NULL,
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


--
-- Name: wakeup_calls_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

ALTER TABLE public.wakeup_calls ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.wakeup_calls_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: audit_logs_default; Type: TABLE ATTACH; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_logs ATTACH PARTITION public.audit_logs_default DEFAULT;


--
-- Name: invalid_data_quarantine invalid_data_quarantine_pkey; Type: CONSTRAINT; Schema: app; Owner: -
--

ALTER TABLE ONLY app.invalid_data_quarantine
    ADD CONSTRAINT invalid_data_quarantine_pkey PRIMARY KEY (quarantine_id);


--
-- Name: amenities amenities_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.amenities
    ADD CONSTRAINT amenities_name_key UNIQUE (name);


--
-- Name: amenities amenities_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.amenities
    ADD CONSTRAINT amenities_pkey PRIMARY KEY (id);


--
-- Name: audit_logs audit_logs_pkey1; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_logs
    ADD CONSTRAINT audit_logs_pkey1 PRIMARY KEY (id, created_at);


--
-- Name: audit_logs_default audit_logs_default_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.audit_logs_default
    ADD CONSTRAINT audit_logs_default_pkey PRIMARY KEY (id, created_at);


--
-- Name: booking_channels booking_channels_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_channels
    ADD CONSTRAINT booking_channels_name_key UNIQUE (name);


--
-- Name: booking_channels booking_channels_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_channels
    ADD CONSTRAINT booking_channels_pkey PRIMARY KEY (id);


--
-- Name: booking_guests booking_guests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_guests
    ADD CONSTRAINT booking_guests_pkey PRIMARY KEY (id);


--
-- Name: booking_history booking_history_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_history
    ADD CONSTRAINT booking_history_pkey PRIMARY KEY (id);


--
-- Name: booking_modifications booking_modifications_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_modifications
    ADD CONSTRAINT booking_modifications_pkey PRIMARY KEY (id);


--
-- Name: booking_services booking_services_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_services
    ADD CONSTRAINT booking_services_pkey PRIMARY KEY (id);


--
-- Name: booking_waitlist booking_waitlist_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_waitlist
    ADD CONSTRAINT booking_waitlist_pkey PRIMARY KEY (id);


--
-- Name: bookings bookings_booking_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_booking_number_key UNIQUE (booking_number);


--
-- Name: bookings bookings_no_room_date_overlap; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_no_room_date_overlap EXCLUDE USING gist (room_id WITH =, daterange(check_in_date, GREATEST(check_out_date, (check_in_date + 1)), '[)'::text) WITH &&) WHERE (((status)::text = ANY ((ARRAY['pending'::character varying, 'pending_payment'::character varying, 'pending_confirmation'::character varying, 'confirmed'::character varying, 'checked_in'::character varying, 'auto_checked_in'::character varying, 'late_checkout'::character varying, 'partial_complimentary'::character varying, 'fully_complimentary'::character varying])::text[])));


--
-- Name: bookings bookings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_pkey PRIMARY KEY (id);


--
-- Name: bookings bookings_uuid_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_uuid_key UNIQUE (uuid);


--
-- Name: cashier_shifts cashier_shifts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cashier_shifts
    ADD CONSTRAINT cashier_shifts_pkey PRIMARY KEY (id);


--
-- Name: channel_commission_rules channel_commission_rules_no_overlap; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_commission_rules
    ADD CONSTRAINT channel_commission_rules_no_overlap EXCLUDE USING gist (channel_id WITH =, priority WITH =, daterange(effective_from,
        CASE
            WHEN (effective_to IS NULL) THEN 'infinity'::date
            ELSE (effective_to + 1)
        END, '[)'::text) WITH &&) WHERE (is_active);


--
-- Name: channel_commission_rules channel_commission_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_commission_rules
    ADD CONSTRAINT channel_commission_rules_pkey PRIMARY KEY (id);


--
-- Name: channel_pricing_rules channel_pricing_rules_no_overlap; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_pricing_rules
    ADD CONSTRAINT channel_pricing_rules_no_overlap EXCLUDE USING gist (channel_id WITH =, COALESCE(room_type_id, (0)::bigint) WITH =, COALESCE(rate_plan_id, (0)::bigint) WITH =, priority WITH =, daterange(effective_from,
        CASE
            WHEN (effective_to IS NULL) THEN 'infinity'::date
            ELSE (effective_to + 1)
        END, '[)'::text) WITH &&) WHERE (is_active);


--
-- Name: channel_pricing_rules channel_pricing_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_pricing_rules
    ADD CONSTRAINT channel_pricing_rules_pkey PRIMARY KEY (id);


--
-- Name: channel_rate_plan_mappings channel_rate_plan_mappings_channel_id_rate_plan_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_rate_plan_mappings
    ADD CONSTRAINT channel_rate_plan_mappings_channel_id_rate_plan_id_key UNIQUE (channel_id, rate_plan_id);


--
-- Name: channel_rate_plan_mappings channel_rate_plan_mappings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_rate_plan_mappings
    ADD CONSTRAINT channel_rate_plan_mappings_pkey PRIMARY KEY (id);


--
-- Name: channel_room_type_mappings channel_room_type_mappings_channel_id_room_type_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_room_type_mappings
    ADD CONSTRAINT channel_room_type_mappings_channel_id_room_type_id_key UNIQUE (channel_id, room_type_id);


--
-- Name: channel_room_type_mappings channel_room_type_mappings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_room_type_mappings
    ADD CONSTRAINT channel_room_type_mappings_pkey PRIMARY KEY (id);


--
-- Name: code_groups code_groups_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.code_groups
    ADD CONSTRAINT code_groups_pkey PRIMARY KEY (group_code);


--
-- Name: code_items code_items_group_code_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.code_items
    ADD CONSTRAINT code_items_group_code_code_key UNIQUE (group_code, code);


--
-- Name: code_items code_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.code_items
    ADD CONSTRAINT code_items_pkey PRIMARY KEY (id);


--
-- Name: companies companies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.companies
    ADD CONSTRAINT companies_pkey PRIMARY KEY (id);


--
-- Name: consent_records consent_records_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.consent_records
    ADD CONSTRAINT consent_records_pkey PRIMARY KEY (id);


--
-- Name: corporate_account_contacts corporate_account_contacts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.corporate_account_contacts
    ADD CONSTRAINT corporate_account_contacts_pkey PRIMARY KEY (id);


--
-- Name: corporate_accounts corporate_accounts_company_registration_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.corporate_accounts
    ADD CONSTRAINT corporate_accounts_company_registration_key UNIQUE (company_registration);


--
-- Name: corporate_accounts corporate_accounts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.corporate_accounts
    ADD CONSTRAINT corporate_accounts_pkey PRIMARY KEY (id);


--
-- Name: customer_ledger_payments customer_ledger_payments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledger_payments
    ADD CONSTRAINT customer_ledger_payments_pkey PRIMARY KEY (id);


--
-- Name: customer_ledgers customer_ledgers_invoice_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledgers
    ADD CONSTRAINT customer_ledgers_invoice_number_key UNIQUE (invoice_number);


--
-- Name: customer_ledgers customer_ledgers_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledgers
    ADD CONSTRAINT customer_ledgers_pkey PRIMARY KEY (id);


--
-- Name: ekyc_access_events ekyc_access_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_access_events
    ADD CONSTRAINT ekyc_access_events_pkey PRIMARY KEY (id);


--
-- Name: ekyc_decision_history ekyc_decision_history_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_decision_history
    ADD CONSTRAINT ekyc_decision_history_pkey PRIMARY KEY (id);


--
-- Name: ekyc_idempotency_keys ekyc_idempotency_keys_application_id_actor_id_idempotency_k_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_idempotency_keys
    ADD CONSTRAINT ekyc_idempotency_keys_application_id_actor_id_idempotency_k_key UNIQUE (application_id, actor_id, idempotency_key);


--
-- Name: ekyc_idempotency_keys ekyc_idempotency_keys_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_idempotency_keys
    ADD CONSTRAINT ekyc_idempotency_keys_pkey PRIMARY KEY (id);


--
-- Name: ekyc_notes ekyc_notes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_notes
    ADD CONSTRAINT ekyc_notes_pkey PRIMARY KEY (id);


--
-- Name: ekyc_reason_codes ekyc_reason_codes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_reason_codes
    ADD CONSTRAINT ekyc_reason_codes_pkey PRIMARY KEY (code);


--
-- Name: ekyc_sensitive_reveals ekyc_sensitive_reveals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_sensitive_reveals
    ADD CONSTRAINT ekyc_sensitive_reveals_pkey PRIMARY KEY (id);


--
-- Name: ekyc_verifications ekyc_verifications_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_verifications
    ADD CONSTRAINT ekyc_verifications_pkey PRIMARY KEY (id);


--
-- Name: ekyc_verifications ekyc_verifications_uuid_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_verifications
    ADD CONSTRAINT ekyc_verifications_uuid_key UNIQUE (uuid);


--
-- Name: email_campaigns email_campaigns_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_campaigns
    ADD CONSTRAINT email_campaigns_pkey PRIMARY KEY (id);


--
-- Name: email_deliveries email_deliveries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_deliveries
    ADD CONSTRAINT email_deliveries_pkey PRIMARY KEY (id);


--
-- Name: email_suppressions email_suppressions_email_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_suppressions
    ADD CONSTRAINT email_suppressions_email_key UNIQUE (email);


--
-- Name: email_suppressions email_suppressions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_suppressions
    ADD CONSTRAINT email_suppressions_pkey PRIMARY KEY (id);


--
-- Name: email_templates email_templates_code_locale_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_templates
    ADD CONSTRAINT email_templates_code_locale_key UNIQUE (code, locale);


--
-- Name: email_templates email_templates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_templates
    ADD CONSTRAINT email_templates_pkey PRIMARY KEY (id);


--
-- Name: event_line_items event_line_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.event_line_items
    ADD CONSTRAINT event_line_items_pkey PRIMARY KEY (id);


--
-- Name: event_tasks event_tasks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.event_tasks
    ADD CONSTRAINT event_tasks_pkey PRIMARY KEY (id);


--
-- Name: event_venues event_venues_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.event_venues
    ADD CONSTRAINT event_venues_code_key UNIQUE (code);


--
-- Name: event_venues event_venues_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.event_venues
    ADD CONSTRAINT event_venues_pkey PRIMARY KEY (id);


--
-- Name: guest_complimentary_credits guest_complimentary_credits_guest_id_room_type_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_complimentary_credits
    ADD CONSTRAINT guest_complimentary_credits_guest_id_room_type_id_key UNIQUE (guest_id, room_type_id);


--
-- Name: guest_complimentary_credits guest_complimentary_credits_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_complimentary_credits
    ADD CONSTRAINT guest_complimentary_credits_pkey PRIMARY KEY (id);


--
-- Name: guest_documents guest_documents_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_documents
    ADD CONSTRAINT guest_documents_pkey PRIMARY KEY (id);


--
-- Name: guest_notes guest_notes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_notes
    ADD CONSTRAINT guest_notes_pkey PRIMARY KEY (id);


--
-- Name: guest_portal_sessions guest_portal_sessions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_portal_sessions
    ADD CONSTRAINT guest_portal_sessions_pkey PRIMARY KEY (id);


--
-- Name: guest_portal_sessions guest_portal_sessions_token_hash_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_portal_sessions
    ADD CONSTRAINT guest_portal_sessions_token_hash_key UNIQUE (token_hash);


--
-- Name: guest_preferences guest_preferences_guest_id_category_preference_key_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_preferences
    ADD CONSTRAINT guest_preferences_guest_id_category_preference_key_key UNIQUE (guest_id, category, preference_key);


--
-- Name: guest_preferences guest_preferences_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_preferences
    ADD CONSTRAINT guest_preferences_pkey PRIMARY KEY (id);


--
-- Name: guest_reviews guest_reviews_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_reviews
    ADD CONSTRAINT guest_reviews_pkey PRIMARY KEY (id);


--
-- Name: grpc_idempotency_keys grpc_idempotency_keys_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.grpc_idempotency_keys
    ADD CONSTRAINT grpc_idempotency_keys_pkey PRIMARY KEY (idempotency_key);


--
-- Name: guest_service_requests guest_service_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_service_requests
    ADD CONSTRAINT guest_service_requests_pkey PRIMARY KEY (id);


--
-- Name: guests guests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guests
    ADD CONSTRAINT guests_pkey PRIMARY KEY (id);


--
-- Name: guests guests_uuid_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guests
    ADD CONSTRAINT guests_uuid_key UNIQUE (uuid);


--
-- Name: guest_segments guest_segments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_segments
    ADD CONSTRAINT guest_segments_pkey PRIMARY KEY (id);


--
-- Name: guest_segments guest_segments_slug_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_segments
    ADD CONSTRAINT guest_segments_slug_key UNIQUE (slug);


--
-- Name: hotel_events hotel_events_event_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hotel_events
    ADD CONSTRAINT hotel_events_event_code_key UNIQUE (event_code);


--
-- Name: hotel_events hotel_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hotel_events
    ADD CONSTRAINT hotel_events_pkey PRIMARY KEY (id);


--
-- Name: housekeeping_tasks housekeeping_tasks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.housekeeping_tasks
    ADD CONSTRAINT housekeeping_tasks_pkey PRIMARY KEY (id);


--
-- Name: ical_external_events ical_external_events_feed_id_external_uid_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ical_external_events
    ADD CONSTRAINT ical_external_events_feed_id_external_uid_key UNIQUE (feed_id, external_uid);


--
-- Name: ical_external_events ical_external_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ical_external_events
    ADD CONSTRAINT ical_external_events_pkey PRIMARY KEY (id);


--
-- Name: ical_feeds ical_feeds_export_token_hash_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ical_feeds
    ADD CONSTRAINT ical_feeds_export_token_hash_key UNIQUE (export_token_hash);


--
-- Name: ical_feeds ical_feeds_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ical_feeds
    ADD CONSTRAINT ical_feeds_pkey PRIMARY KEY (id);


--
-- Name: invoices invoices_invoice_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_invoice_number_key UNIQUE (invoice_number);


--
-- Name: invoices invoices_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_pkey PRIMARY KEY (id);


--
-- Name: invoices invoices_uuid_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_uuid_key UNIQUE (uuid);


--
-- Name: lost_and_found_items lost_and_found_items_item_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lost_and_found_items
    ADD CONSTRAINT lost_and_found_items_item_code_key UNIQUE (item_code);


--
-- Name: lost_and_found_items lost_and_found_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lost_and_found_items
    ADD CONSTRAINT lost_and_found_items_pkey PRIMARY KEY (id);


--
-- Name: loyalty_accounts loyalty_accounts_member_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_accounts
    ADD CONSTRAINT loyalty_accounts_member_id_key UNIQUE (member_id);


--
-- Name: loyalty_accounts loyalty_accounts_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_accounts
    ADD CONSTRAINT loyalty_accounts_pkey PRIMARY KEY (id);


--
-- Name: loyalty_members loyalty_members_guest_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_members
    ADD CONSTRAINT loyalty_members_guest_id_key UNIQUE (guest_id);


--
-- Name: loyalty_members loyalty_members_member_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_members
    ADD CONSTRAINT loyalty_members_member_number_key UNIQUE (member_number);


--
-- Name: loyalty_members loyalty_members_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_members
    ADD CONSTRAINT loyalty_members_pkey PRIMARY KEY (id);


--
-- Name: loyalty_memberships loyalty_memberships_guest_id_program_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_memberships
    ADD CONSTRAINT loyalty_memberships_guest_id_program_id_key UNIQUE (guest_id, program_id);


--
-- Name: loyalty_memberships loyalty_memberships_member_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_memberships
    ADD CONSTRAINT loyalty_memberships_member_number_key UNIQUE (member_number);


--
-- Name: loyalty_memberships loyalty_memberships_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_memberships
    ADD CONSTRAINT loyalty_memberships_pkey PRIMARY KEY (id);


--
-- Name: loyalty_program_rules loyalty_program_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_program_rules
    ADD CONSTRAINT loyalty_program_rules_pkey PRIMARY KEY (id);


--
-- Name: loyalty_programs loyalty_programs_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_programs
    ADD CONSTRAINT loyalty_programs_name_key UNIQUE (name);


--
-- Name: loyalty_programs loyalty_programs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_programs
    ADD CONSTRAINT loyalty_programs_pkey PRIMARY KEY (id);


--
-- Name: loyalty_redemptions loyalty_redemptions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_redemptions
    ADD CONSTRAINT loyalty_redemptions_pkey PRIMARY KEY (id);


--
-- Name: loyalty_rewards loyalty_rewards_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_rewards
    ADD CONSTRAINT loyalty_rewards_pkey PRIMARY KEY (id);


--
-- Name: loyalty_tiers loyalty_tiers_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_tiers
    ADD CONSTRAINT loyalty_tiers_pkey PRIMARY KEY (id);


--
-- Name: loyalty_tiers loyalty_tiers_program_id_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_tiers
    ADD CONSTRAINT loyalty_tiers_program_id_name_key UNIQUE (program_id, name);


--
-- Name: loyalty_transactions loyalty_transactions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_transactions
    ADD CONSTRAINT loyalty_transactions_pkey PRIMARY KEY (id);


--
-- Name: maintenance_tickets maintenance_tickets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.maintenance_tickets
    ADD CONSTRAINT maintenance_tickets_pkey PRIMARY KEY (id);


--
-- Name: maintenance_tickets maintenance_tickets_ticket_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.maintenance_tickets
    ADD CONSTRAINT maintenance_tickets_ticket_number_key UNIQUE (ticket_number);


--
-- Name: night_audit_details night_audit_details_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.night_audit_details
    ADD CONSTRAINT night_audit_details_pkey PRIMARY KEY (id);


--
-- Name: night_audit_posted_nights night_audit_posted_nights_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.night_audit_posted_nights
    ADD CONSTRAINT night_audit_posted_nights_pkey PRIMARY KEY (id);


--
-- Name: night_audit_runs night_audit_runs_audit_date_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.night_audit_runs
    ADD CONSTRAINT night_audit_runs_audit_date_key UNIQUE (audit_date);


--
-- Name: night_audit_runs night_audit_runs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.night_audit_runs
    ADD CONSTRAINT night_audit_runs_pkey PRIMARY KEY (id);


--
-- Name: notification_consent_events notification_consent_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notification_consent_events
    ADD CONSTRAINT notification_consent_events_pkey PRIMARY KEY (id);


--
-- Name: notification_subscriptions notification_subscriptions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notification_subscriptions
    ADD CONSTRAINT notification_subscriptions_pkey PRIMARY KEY (id);


--
-- Name: number_sequence_counters number_sequence_counters_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.number_sequence_counters
    ADD CONSTRAINT number_sequence_counters_pkey PRIMARY KEY (seq_code, period_key);


--
-- Name: number_sequences number_sequences_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.number_sequences
    ADD CONSTRAINT number_sequences_pkey PRIMARY KEY (seq_code);


--
-- Name: online_inventory_allocations online_inventory_allocations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.online_inventory_allocations
    ADD CONSTRAINT online_inventory_allocations_pkey PRIMARY KEY (room_type_id, stay_date);


--
-- Name: passkey_challenges passkey_challenges_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.passkey_challenges
    ADD CONSTRAINT passkey_challenges_pkey PRIMARY KEY (id);


--
-- Name: passkeys passkeys_credential_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.passkeys
    ADD CONSTRAINT passkeys_credential_id_key UNIQUE (credential_id);


--
-- Name: passkeys passkeys_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.passkeys
    ADD CONSTRAINT passkeys_pkey PRIMARY KEY (id);


--
-- Name: payment_receipt_requests payment_receipt_requests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_receipt_requests
    ADD CONSTRAINT payment_receipt_requests_pkey PRIMARY KEY (payment_id);


--
-- Name: payments payments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payments
    ADD CONSTRAINT payments_pkey PRIMARY KEY (id);


--
-- Name: payments payments_uuid_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payments
    ADD CONSTRAINT payments_uuid_key UNIQUE (uuid);


--
-- Name: permissions permissions_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.permissions
    ADD CONSTRAINT permissions_name_key UNIQUE (name);


--
-- Name: payment_retry_capabilities payment_retry_capabilities_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_retry_capabilities
    ADD CONSTRAINT payment_retry_capabilities_pkey PRIMARY KEY (id);


--
-- Name: permissions permissions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.permissions
    ADD CONSTRAINT permissions_pkey PRIMARY KEY (id);


--
-- Name: points_transactions points_transactions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.points_transactions
    ADD CONSTRAINT points_transactions_pkey PRIMARY KEY (id);


--
-- Name: promotion_channels promotion_channels_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_channels
    ADD CONSTRAINT promotion_channels_pkey PRIMARY KEY (promotion_id, booking_channel_id);


--
-- Name: promotion_exclusions promotion_exclusions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_exclusions
    ADD CONSTRAINT promotion_exclusions_pkey PRIMARY KEY (promotion_id, excluded_promotion_id);


--
-- Name: promotion_loyalty_tiers promotion_loyalty_tiers_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_loyalty_tiers
    ADD CONSTRAINT promotion_loyalty_tiers_pkey PRIMARY KEY (promotion_id, loyalty_tier_id);


--
-- Name: promotion_rate_plans promotion_rate_plans_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_rate_plans
    ADD CONSTRAINT promotion_rate_plans_pkey PRIMARY KEY (promotion_id, rate_plan_id);


--
-- Name: promotion_room_types promotion_room_types_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_room_types
    ADD CONSTRAINT promotion_room_types_pkey PRIMARY KEY (promotion_id, room_type_id);


--
-- Name: promotions promotions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotions
    ADD CONSTRAINT promotions_pkey PRIMARY KEY (id);


--
-- Name: promotions promotions_slug_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotions
    ADD CONSTRAINT promotions_slug_key UNIQUE (slug);


--
-- Name: rate_limit_buckets rate_limit_buckets_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_limit_buckets
    ADD CONSTRAINT rate_limit_buckets_pkey PRIMARY KEY (bucket, window_start);


--
-- Name: rate_plan_restrictions rate_plan_restrictions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_plan_restrictions
    ADD CONSTRAINT rate_plan_restrictions_pkey PRIMARY KEY (id);


--
-- Name: rate_plan_restrictions rate_plan_restrictions_rate_plan_id_restriction_date_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_plan_restrictions
    ADD CONSTRAINT rate_plan_restrictions_rate_plan_id_restriction_date_key UNIQUE (rate_plan_id, restriction_date);


--
-- Name: rate_plans rate_plans_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_plans
    ADD CONSTRAINT rate_plans_code_key UNIQUE (code);


--
-- Name: rate_plans rate_plans_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_plans
    ADD CONSTRAINT rate_plans_name_key UNIQUE (name);


--
-- Name: rate_plans rate_plans_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_plans
    ADD CONSTRAINT rate_plans_pkey PRIMARY KEY (id);


--
-- Name: refresh_token_history refresh_token_history_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_token_history
    ADD CONSTRAINT refresh_token_history_pkey PRIMARY KEY (token_hash);


--
-- Name: refresh_tokens refresh_tokens_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_tokens
    ADD CONSTRAINT refresh_tokens_pkey PRIMARY KEY (id);


--
-- Name: refresh_tokens refresh_tokens_token_hash_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_tokens
    ADD CONSTRAINT refresh_tokens_token_hash_key UNIQUE (token_hash);


--
-- Name: reward_catalog reward_catalog_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reward_catalog
    ADD CONSTRAINT reward_catalog_pkey PRIMARY KEY (id);


--
-- Name: reward_redemptions reward_redemptions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reward_redemptions
    ADD CONSTRAINT reward_redemptions_pkey PRIMARY KEY (id);


--
-- Name: reward_redemptions reward_redemptions_redemption_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reward_redemptions
    ADD CONSTRAINT reward_redemptions_redemption_code_key UNIQUE (redemption_code);


--
-- Name: role_permissions role_permissions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.role_permissions
    ADD CONSTRAINT role_permissions_pkey PRIMARY KEY (role_id, permission_id);


--
-- Name: roles roles_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.roles
    ADD CONSTRAINT roles_name_key UNIQUE (name);


--
-- Name: roles roles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.roles
    ADD CONSTRAINT roles_pkey PRIMARY KEY (id);


--
-- Name: room_allotments room_allotments_allotment_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_allotments
    ADD CONSTRAINT room_allotments_allotment_code_key UNIQUE (allotment_code);


--
-- Name: room_allotments room_allotments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_allotments
    ADD CONSTRAINT room_allotments_pkey PRIMARY KEY (id);


--
-- Name: room_amenities room_amenities_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_amenities
    ADD CONSTRAINT room_amenities_pkey PRIMARY KEY (room_id, amenity_id);


--
-- Name: room_blocks room_blocks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_blocks
    ADD CONSTRAINT room_blocks_pkey PRIMARY KEY (id);


--
-- Name: room_changes room_changes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_changes
    ADD CONSTRAINT room_changes_pkey PRIMARY KEY (id);


--
-- Name: room_events room_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_events
    ADD CONSTRAINT room_events_pkey PRIMARY KEY (id);


--
-- Name: room_history room_history_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_history
    ADD CONSTRAINT room_history_pkey PRIMARY KEY (id);


--
-- Name: room_rates room_rates_no_overlap; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_rates
    ADD CONSTRAINT room_rates_no_overlap EXCLUDE USING gist (rate_plan_id WITH =, room_type_id WITH =, daterange(effective_from,
        CASE
            WHEN (effective_to IS NULL) THEN 'infinity'::date
            ELSE (effective_to + 1)
        END, '[)'::text) WITH &&);


--
-- Name: room_rates room_rates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_rates
    ADD CONSTRAINT room_rates_pkey PRIMARY KEY (id);


--
-- Name: room_rates room_rates_rate_plan_id_room_type_id_effective_from_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_rates
    ADD CONSTRAINT room_rates_rate_plan_id_room_type_id_effective_from_key UNIQUE (rate_plan_id, room_type_id, effective_from);


--
-- Name: room_status_change_log room_status_change_log_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_status_change_log
    ADD CONSTRAINT room_status_change_log_pkey PRIMARY KEY (id);


--
-- Name: room_status_transitions room_status_transitions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_status_transitions
    ADD CONSTRAINT room_status_transitions_pkey PRIMARY KEY (from_status, to_status);


--
-- Name: room_type_amenities room_type_amenities_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_type_amenities
    ADD CONSTRAINT room_type_amenities_pkey PRIMARY KEY (room_type_id, amenity_id);


--
-- Name: room_types room_types_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_types
    ADD CONSTRAINT room_types_code_key UNIQUE (code);


--
-- Name: room_types room_types_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_types
    ADD CONSTRAINT room_types_name_key UNIQUE (name);


--
-- Name: room_types room_types_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_types
    ADD CONSTRAINT room_types_pkey PRIMARY KEY (id);


--
-- Name: rooms rooms_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rooms
    ADD CONSTRAINT rooms_pkey PRIMARY KEY (id);


--
-- Name: rooms rooms_room_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rooms
    ADD CONSTRAINT rooms_room_number_key UNIQUE (room_number);


--
-- Name: route_access_policies route_access_policies_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.route_access_policies
    ADD CONSTRAINT route_access_policies_pkey PRIMARY KEY (route_id);


--
-- Name: seasonal_theme_schedules seasonal_theme_schedules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.seasonal_theme_schedules
    ADD CONSTRAINT seasonal_theme_schedules_pkey PRIMARY KEY (id);


--
-- Name: self_checkin_events self_checkin_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.self_checkin_events
    ADD CONSTRAINT self_checkin_events_pkey PRIMARY KEY (id);


--
-- Name: services services_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.services
    ADD CONSTRAINT services_pkey PRIMARY KEY (id);


--
-- Name: shift_handovers shift_handovers_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.shift_handovers
    ADD CONSTRAINT shift_handovers_pkey PRIMARY KEY (id);


--
-- Name: sms_deliveries sms_deliveries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sms_deliveries
    ADD CONSTRAINT sms_deliveries_pkey PRIMARY KEY (id);


--
-- Name: support_action_idempotency_keys support_action_idempotency_ke_conversation_id_actor_user_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_action_idempotency_keys
    ADD CONSTRAINT support_action_idempotency_ke_conversation_id_actor_user_id_key UNIQUE (conversation_id, actor_user_id, idempotency_key);


--
-- Name: support_action_idempotency_keys support_action_idempotency_keys_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_action_idempotency_keys
    ADD CONSTRAINT support_action_idempotency_keys_pkey PRIMARY KEY (id);


--
-- Name: support_conversations support_conversations_conversation_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_conversations
    ADD CONSTRAINT support_conversations_conversation_number_key UNIQUE (conversation_number);


--
-- Name: support_conversations support_conversations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_conversations
    ADD CONSTRAINT support_conversations_pkey PRIMARY KEY (id);


--
-- Name: support_events support_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_events
    ADD CONSTRAINT support_events_pkey PRIMARY KEY (id);


--
-- Name: support_guest_request_idempotency_keys support_guest_request_idempotency_keys_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_guest_request_idempotency_keys
    ADD CONSTRAINT support_guest_request_idempotency_keys_pkey PRIMARY KEY (guest_id, idempotency_key);


--
-- Name: support_messages support_messages_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_messages
    ADD CONSTRAINT support_messages_pkey PRIMARY KEY (id);


--
-- Name: system_settings system_settings_key_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.system_settings
    ADD CONSTRAINT system_settings_key_key UNIQUE (key);


--
-- Name: system_settings system_settings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.system_settings
    ADD CONSTRAINT system_settings_pkey PRIMARY KEY (id);


--
-- Name: tax_rate_schedules tax_rate_schedules_no_overlap; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tax_rate_schedules
    ADD CONSTRAINT tax_rate_schedules_no_overlap EXCLUDE USING gist (tax_code WITH =, daterange(effective_from,
        CASE
            WHEN (effective_to IS NULL) THEN 'infinity'::date
            ELSE (effective_to + 1)
        END, '[)'::text) WITH &&) WHERE (is_active);


--
-- Name: tax_rate_schedules tax_rate_schedules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tax_rate_schedules
    ADD CONSTRAINT tax_rate_schedules_pkey PRIMARY KEY (id);


--
-- Name: team_members team_members_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.team_members
    ADD CONSTRAINT team_members_pkey PRIMARY KEY (team_id, user_id);


--
-- Name: team_roles team_roles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.team_roles
    ADD CONSTRAINT team_roles_pkey PRIMARY KEY (team_id, role_id);


--
-- Name: teams teams_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.teams
    ADD CONSTRAINT teams_pkey PRIMARY KEY (id);


--
-- Name: two_factor_challenges two_factor_challenges_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.two_factor_challenges
    ADD CONSTRAINT two_factor_challenges_pkey PRIMARY KEY (user_id, purpose);


--
-- Name: night_audit_posted_nights unique_booking_night; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.night_audit_posted_nights
    ADD CONSTRAINT unique_booking_night UNIQUE (booking_id, audit_date);


--
-- Name: email_deliveries uq_email_deliveries_idempotency; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_deliveries
    ADD CONSTRAINT uq_email_deliveries_idempotency UNIQUE (idempotency_key);


--
-- Name: notification_subscriptions uq_notification_subscriptions_guest_channel_topic; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notification_subscriptions
    ADD CONSTRAINT uq_notification_subscriptions_guest_channel_topic UNIQUE (guest_id, channel, topic);


--
-- Name: user_guests user_guests_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_guests
    ADD CONSTRAINT user_guests_pkey PRIMARY KEY (id);


--
-- Name: user_guests user_guests_user_id_guest_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_guests
    ADD CONSTRAINT user_guests_user_id_guest_id_key UNIQUE (user_id, guest_id);


--
-- Name: user_permissions user_permissions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_permissions
    ADD CONSTRAINT user_permissions_pkey PRIMARY KEY (user_id, permission_id);


--
-- Name: user_roles user_roles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_roles
    ADD CONSTRAINT user_roles_pkey PRIMARY KEY (user_id, role_id);


--
-- Name: user_sessions user_sessions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_sessions
    ADD CONSTRAINT user_sessions_pkey PRIMARY KEY (id);


--
-- Name: user_sessions user_sessions_session_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_sessions
    ADD CONSTRAINT user_sessions_session_id_key UNIQUE (session_id);


--
-- Name: users users_email_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_email_key UNIQUE (email);


--
-- Name: users users_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);


--
-- Name: users users_username_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_username_key UNIQUE (username);


--
-- Name: users users_uuid_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_uuid_key UNIQUE (uuid);


--
-- Name: utility_bill_meters utility_bill_meters_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_bill_meters
    ADD CONSTRAINT utility_bill_meters_pkey PRIMARY KEY (bill_id, meter_id);


--
-- Name: utility_bills utility_bills_bill_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_bills
    ADD CONSTRAINT utility_bills_bill_code_key UNIQUE (bill_code);


--
-- Name: utility_bills utility_bills_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_bills
    ADD CONSTRAINT utility_bills_pkey PRIMARY KEY (id);


--
-- Name: utility_meter_readings utility_meter_readings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_meter_readings
    ADD CONSTRAINT utility_meter_readings_pkey PRIMARY KEY (id);


--
-- Name: utility_meters utility_meters_meter_number_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_meters
    ADD CONSTRAINT utility_meters_meter_number_key UNIQUE (meter_number);


--
-- Name: utility_meters utility_meters_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_meters
    ADD CONSTRAINT utility_meters_pkey PRIMARY KEY (id);


--
-- Name: utility_tariffs utility_tariffs_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_tariffs
    ADD CONSTRAINT utility_tariffs_code_key UNIQUE (code);


--
-- Name: utility_tariffs utility_tariffs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_tariffs
    ADD CONSTRAINT utility_tariffs_pkey PRIMARY KEY (id);


--
-- Name: voucher_batches voucher_batches_batch_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_batches
    ADD CONSTRAINT voucher_batches_batch_code_key UNIQUE (batch_code);


--
-- Name: voucher_batches voucher_batches_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_batches
    ADD CONSTRAINT voucher_batches_pkey PRIMARY KEY (id);


--
-- Name: voucher_redemption_allocations voucher_redemption_allocations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemption_allocations
    ADD CONSTRAINT voucher_redemption_allocations_pkey PRIMARY KEY (id);


--
-- Name: voucher_redemption_allocations voucher_redemption_allocations_redemption_booking_night_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemption_allocations
    ADD CONSTRAINT voucher_redemption_allocations_redemption_booking_night_key UNIQUE (redemption_id, booking_id, stay_date);


--
-- Name: voucher_redemptions voucher_redemptions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemptions
    ADD CONSTRAINT voucher_redemptions_pkey PRIMARY KEY (id);


--
-- Name: vouchers vouchers_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vouchers
    ADD CONSTRAINT vouchers_code_key UNIQUE (code);


--
-- Name: vouchers vouchers_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vouchers
    ADD CONSTRAINT vouchers_pkey PRIMARY KEY (id);


--
-- Name: wakeup_calls wakeup_calls_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wakeup_calls
    ADD CONSTRAINT wakeup_calls_pkey PRIMARY KEY (id);


--
-- Name: idx_invalid_data_quarantine_source; Type: INDEX; Schema: app; Owner: -
--

CREATE INDEX idx_invalid_data_quarantine_source ON app.invalid_data_quarantine USING btree (source_table, quarantined_at DESC);


--
-- Name: idx_audit_logs_action; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_audit_logs_action ON ONLY public.audit_logs USING btree (action);


--
-- Name: idx_audit_logs_action_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_audit_logs_action_created ON ONLY public.audit_logs USING btree (action, created_at DESC);


--
-- Name: audit_logs_default_action_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_logs_default_action_created_at_idx ON public.audit_logs_default USING btree (action, created_at DESC);


--
-- Name: audit_logs_default_action_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_logs_default_action_idx ON public.audit_logs_default USING btree (action);


--
-- Name: idx_audit_logs_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_audit_logs_created_at ON ONLY public.audit_logs USING btree (created_at DESC);


--
-- Name: audit_logs_default_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_logs_default_created_at_idx ON public.audit_logs_default USING btree (created_at DESC);




--
-- Name: idx_audit_logs_details_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_audit_logs_details_trgm ON ONLY public.audit_logs USING gin (((details)::text) public.gin_trgm_ops);


--
-- Name: audit_logs_default_details_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_logs_default_details_idx ON public.audit_logs_default USING gin (((details)::text) public.gin_trgm_ops);


--
-- Name: idx_audit_logs_resource; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_audit_logs_resource ON ONLY public.audit_logs USING btree (resource_type, resource_id);


--
-- Name: audit_logs_default_resource_type_resource_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_logs_default_resource_type_resource_id_idx ON public.audit_logs_default USING btree (resource_type, resource_id);


--
-- Name: idx_audit_logs_resource_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_audit_logs_resource_created ON ONLY public.audit_logs USING btree (resource_type, resource_id, created_at DESC);


--
-- Name: audit_logs_default_resource_type_resource_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_logs_default_resource_type_resource_id_created_at_idx ON public.audit_logs_default USING btree (resource_type, resource_id, created_at DESC);


--
-- Name: idx_audit_logs_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_audit_logs_user_id ON ONLY public.audit_logs USING btree (user_id);


--
-- Name: idx_audit_logs_user_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_audit_logs_user_created ON ONLY public.audit_logs USING btree (user_id, created_at DESC);


--
-- Name: audit_logs_default_user_id_created_at_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_logs_default_user_id_created_at_idx ON public.audit_logs_default USING btree (user_id, created_at DESC);


--
-- Name: audit_logs_default_user_id_idx; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX audit_logs_default_user_id_idx ON public.audit_logs_default USING btree (user_id);


--
-- Name: idx_booking_channels_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_channels_active ON public.booking_channels USING btree (is_active) WHERE (is_active = true);


--
-- Name: idx_booking_channels_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_channels_type ON public.booking_channels USING btree (channel_type);


--
-- Name: idx_booking_guests_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_guests_booking ON public.booking_guests USING btree (booking_id);


--
-- Name: idx_booking_guests_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_guests_guest ON public.booking_guests USING btree (guest_id);


--
-- Name: idx_booking_history_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_history_booking ON public.booking_history USING btree (booking_id);


--
-- Name: idx_booking_history_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_history_created_at ON public.booking_history USING btree (created_at DESC);


--
-- Name: idx_booking_mods_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_mods_booking ON public.booking_modifications USING btree (booking_id);


--
-- Name: idx_booking_mods_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_mods_date ON public.booking_modifications USING btree (modified_at DESC);


--
-- Name: idx_booking_services_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_services_booking ON public.booking_services USING btree (booking_id);


--
-- Name: idx_booking_services_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_services_date ON public.booking_services USING btree (service_date);


--
-- Name: idx_booking_services_service; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_services_service ON public.booking_services USING btree (service_id);


--
-- Name: idx_booking_waitlist_room_type_dates; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_booking_waitlist_room_type_dates ON public.booking_waitlist USING btree (room_type_id, check_in_date, check_out_date) WHERE ((status)::text = ANY (ARRAY[('waiting'::character varying)::text, ('notified'::character varying)::text]));


--
-- Name: idx_bookings_booking_channel_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_booking_channel_id ON public.bookings USING btree (booking_channel_id);


--
-- Name: idx_bookings_booking_number_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_booking_number_trgm ON public.bookings USING gin (booking_number public.gin_trgm_ops);


--
-- Name: idx_bookings_company_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_company_id ON public.bookings USING btree (company_id) WHERE (company_id IS NOT NULL);


--
-- Name: idx_bookings_complimentary_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_complimentary_status ON public.bookings USING btree (status) WHERE ((status)::text = ANY ((ARRAY['partial_complimentary'::character varying, 'fully_complimentary'::character varying])::text[]));


--
-- Name: idx_bookings_corporate; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_corporate ON public.bookings USING btree (corporate_account_id) WHERE (corporate_account_id IS NOT NULL);


--
-- Name: idx_bookings_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_created_at ON public.bookings USING btree (created_at DESC);


--
-- Name: idx_bookings_dates; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_dates ON public.bookings USING btree (check_in_date, check_out_date);


--
-- Name: idx_bookings_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_guest ON public.bookings USING btree (guest_id);


--
-- Name: idx_bookings_is_posted; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_is_posted ON public.bookings USING btree (is_posted);


--
-- Name: idx_bookings_market_code; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_market_code ON public.bookings USING btree (market_code) WHERE (market_code IS NOT NULL);


--
-- Name: idx_bookings_payment_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_payment_status ON public.bookings USING btree (payment_status);


--
-- Name: idx_bookings_posted_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_posted_date ON public.bookings USING btree (posted_date);


--
-- Name: idx_bookings_pre_checkin_token; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_pre_checkin_token ON public.bookings USING btree (pre_checkin_token) WHERE (pre_checkin_token IS NOT NULL);



--
-- Name: idx_bookings_room_status_covering; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_room_status_covering ON public.bookings USING btree (room_id, status) INCLUDE (check_in_date, check_out_date, total_amount);


--
-- Name: idx_bookings_room_status_dates; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_room_status_dates ON public.bookings USING btree (room_id, status, check_in_date, check_out_date);


--
-- Name: idx_bookings_source; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_source ON public.bookings USING btree (source);


--
-- Name: idx_bookings_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_status ON public.bookings USING btree (status);


--
-- Name: idx_channel_commission_rules_window; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_channel_commission_rules_window ON public.channel_commission_rules USING btree (channel_id, effective_from, effective_to);


--
-- Name: idx_channel_pricing_rules_window; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_channel_pricing_rules_window ON public.channel_pricing_rules USING btree (channel_id, room_type_id, effective_from, effective_to);


--
-- Name: idx_code_items_group_active_order; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_code_items_group_active_order ON public.code_items USING btree (group_code, sort_order, code) WHERE is_active;


--
-- Name: idx_code_items_parent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_code_items_parent ON public.code_items USING btree (parent_item_id) WHERE (parent_item_id IS NOT NULL);


--
-- Name: idx_companies_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_companies_active ON public.companies USING btree (is_active) WHERE (is_active = true);


--
-- Name: idx_companies_company_name_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_companies_company_name_trgm ON public.companies USING gin (company_name public.gin_trgm_ops);


--
-- Name: idx_companies_name_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX idx_companies_name_unique ON public.companies USING btree (lower((company_name)::text));


--
-- Name: uq_code_items_one_default; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_code_items_one_default ON public.code_items USING btree (group_code) WHERE (is_default AND is_active);


--
-- Name: idx_consent_records_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_consent_records_booking ON public.consent_records USING btree (booking_id) WHERE (booking_id IS NOT NULL);


--
-- Name: idx_consent_records_document; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_consent_records_document ON public.consent_records USING btree (document_type, document_version);


--
-- Name: idx_consent_records_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_consent_records_guest ON public.consent_records USING btree (guest_id) WHERE (guest_id IS NOT NULL);


--
-- Name: idx_consent_records_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_consent_records_user ON public.consent_records USING btree (user_id) WHERE (user_id IS NOT NULL);


--
-- Name: idx_corporate_account_contacts_corp; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_corporate_account_contacts_corp ON public.corporate_account_contacts USING btree (corporate_account_id);


--
-- Name: idx_corporate_accounts_name; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_corporate_accounts_name ON public.corporate_accounts USING btree (name);


--
-- Name: idx_customer_ledger_payments_ledger; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledger_payments_ledger ON public.customer_ledger_payments USING btree (ledger_id);


--
-- Name: idx_customer_ledger_payments_receipt_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX idx_customer_ledger_payments_receipt_unique ON public.customer_ledger_payments USING btree (ledger_id, lower(TRIM(BOTH FROM receipt_number))) WHERE ((receipt_number IS NOT NULL) AND (TRIM(BOTH FROM receipt_number) <> ''::text));


--
-- Name: uq_ledger_payments_ledger_idempotency; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_ledger_payments_ledger_idempotency ON public.customer_ledger_payments USING btree (ledger_id, idempotency_key) WHERE ((idempotency_key IS NOT NULL) AND (TRIM(BOTH FROM idempotency_key) <> ''::text));


--
-- Name: idx_customer_ledgers_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_booking ON public.customer_ledgers USING btree (booking_id);


--
-- Name: idx_customer_ledgers_company; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_company ON public.customer_ledgers USING btree (company_name);


--
-- Name: idx_customer_ledgers_department_code; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_department_code ON public.customer_ledgers USING btree (department_code);


--
-- Name: idx_customer_ledgers_due_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_due_date ON public.customer_ledgers USING btree (due_date);


--
-- Name: idx_customer_ledgers_folio_number; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_folio_number ON public.customer_ledgers USING btree (folio_number);


--
-- Name: idx_customer_ledgers_folio_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_folio_type ON public.customer_ledgers USING btree (folio_type);


--
-- Name: idx_customer_ledgers_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_guest ON public.customer_ledgers USING btree (guest_id);


--
-- Name: idx_customer_ledgers_posting_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_posting_date ON public.customer_ledgers USING btree (posting_date);


--
-- Name: idx_customer_ledgers_room_number; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_room_number ON public.customer_ledgers USING btree (room_number);


--
-- Name: idx_customer_ledgers_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_status ON public.customer_ledgers USING btree (status);


--
-- Name: idx_customer_ledgers_transaction_code; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_transaction_code ON public.customer_ledgers USING btree (transaction_code);


--
-- Name: idx_ekyc_access_application; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_access_application ON public.ekyc_access_events USING btree (application_id, created_at DESC);


--
-- Name: idx_ekyc_assigned_reviewer; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_assigned_reviewer ON public.ekyc_verifications USING btree (assigned_reviewer_id);


--
-- Name: idx_ekyc_email; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_email ON public.ekyc_verifications USING btree (email);



--
-- Name: idx_ekyc_guest_latest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_guest_latest ON public.ekyc_verifications USING btree (guest_id, submitted_at DESC, updated_at DESC, id DESC);


--
-- Name: idx_ekyc_history_application; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_history_application ON public.ekyc_decision_history USING btree (application_id, created_at DESC);


--
-- Name: idx_ekyc_id_number; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_id_number ON public.ekyc_verifications USING btree (id_number);


--
-- Name: idx_ekyc_manual_review; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_manual_review ON public.ekyc_verifications USING btree (manual_review_required);


--
-- Name: idx_ekyc_notes_application; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_notes_application ON public.ekyc_notes USING btree (application_id, created_at DESC);


--
-- Name: idx_ekyc_reveals_application; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_reveals_application ON public.ekyc_sensitive_reveals USING btree (application_id, created_at DESC);


--
-- Name: idx_ekyc_risk; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_risk ON public.ekyc_verifications USING btree (risk_level, risk_score DESC);


--
-- Name: idx_ekyc_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_status ON public.ekyc_verifications USING btree (status);


--
-- Name: idx_ekyc_submitted_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_submitted_at ON public.ekyc_verifications USING btree (submitted_at DESC);


--
-- Name: idx_ekyc_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_user ON public.ekyc_verifications USING btree (user_id);


--
-- Name: idx_email_campaigns_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_email_campaigns_status ON public.email_campaigns USING btree (status, scheduled_at);


--
-- Name: idx_email_campaigns_segment; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_email_campaigns_segment ON public.email_campaigns USING btree (segment_id) WHERE (segment_id IS NOT NULL);


--
-- Name: idx_email_deliveries_campaign; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_email_deliveries_campaign ON public.email_deliveries USING btree (campaign_id);


--
-- Name: idx_email_deliveries_claim; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_email_deliveries_claim ON public.email_deliveries USING btree (status, next_attempt_at);


--
-- Name: idx_email_deliveries_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_email_deliveries_guest ON public.email_deliveries USING btree (guest_id, created_at DESC);



--
-- Name: idx_guest_credits_room_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_credits_room_type ON public.guest_complimentary_credits USING btree (room_type_id);


--
-- Name: idx_guest_documents_guest_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_documents_guest_id ON public.guest_documents USING btree (guest_id);


--
-- Name: idx_guest_notes_alert; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_notes_alert ON public.guest_notes USING btree (guest_id, is_alert) WHERE (is_alert = true);


--
-- Name: idx_guest_notes_follow_up_open; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_notes_follow_up_open ON public.guest_notes USING btree (follow_up_at) WHERE ((follow_up_at IS NOT NULL) AND (follow_up_completed_at IS NULL));


--
-- Name: idx_guest_notes_guest_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_notes_guest_created ON public.guest_notes USING btree (guest_id, created_at DESC);



--
-- Name: idx_guest_portal_sessions_expires_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_portal_sessions_expires_at ON public.guest_portal_sessions USING btree (expires_at);


--
-- Name: idx_guest_portal_sessions_guest_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_portal_sessions_guest_id ON public.guest_portal_sessions USING btree (guest_id);


--
-- Name: idx_guest_portal_sessions_refresh_session_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_portal_sessions_refresh_session_id ON public.guest_portal_sessions USING btree (refresh_session_id) WHERE (refresh_session_id IS NOT NULL);



--
-- Name: idx_guest_reviews_guest_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_reviews_guest_id ON public.guest_reviews USING btree (guest_id);


--
-- Name: idx_guest_reviews_published; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_reviews_published ON public.guest_reviews USING btree (is_published) WHERE (is_published = true);


--
-- Name: idx_guest_reviews_rating; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_reviews_rating ON public.guest_reviews USING btree (overall_rating);


--
-- Name: idx_guests_blacklist; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_blacklist ON public.guests USING btree (is_blacklisted) WHERE (is_blacklisted = true);


--
-- Name: idx_guests_company; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_company ON public.guests USING btree (company_name) WHERE (company_name IS NOT NULL);


--
-- Name: idx_guests_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_created_at ON public.guests USING btree (created_at DESC);


--
-- Name: idx_guests_email; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_email ON public.guests USING btree (email) WHERE (deleted_at IS NULL);


--
-- Name: idx_guests_email_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_email_trgm ON public.guests USING gin (email public.gin_trgm_ops) WHERE ((deleted_at IS NULL) AND (email IS NOT NULL));


--
-- Name: idx_guests_guest_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_guest_type ON public.guests USING btree (guest_type);


--
-- Name: idx_guest_segments_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_segments_active ON public.guest_segments USING btree (is_active) WHERE (is_active = true);


--
-- Name: idx_grpc_idempotency_keys_expires_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_grpc_idempotency_keys_expires_at ON public.grpc_idempotency_keys USING btree (expires_at);


--
-- Name: idx_guest_service_requests_booking_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_service_requests_booking_status ON public.guest_service_requests USING btree (booking_id, status);


--
-- Name: idx_guests_ic_number; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_ic_number ON public.guests USING btree (ic_number);


--
-- Name: idx_guests_member_discount; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_member_discount ON public.guests USING btree (guest_type, discount_percentage) WHERE (guest_type = 'member'::public.guest_type);


--
-- Name: idx_guests_nick_name; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_nick_name ON public.guests USING btree (nick_name);


--
-- Name: idx_guests_nick_name_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_nick_name_trgm ON public.guests USING gin (nick_name public.gin_trgm_ops) WHERE (deleted_at IS NULL);


--
-- Name: idx_guests_nick_name_unique; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX idx_guests_nick_name_unique ON public.guests USING btree (lower(TRIM(BOTH FROM nick_name))) WHERE (deleted_at IS NULL);


--
-- Name: idx_guests_phone; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_phone ON public.guests USING btree (phone) WHERE (deleted_at IS NULL);


--
-- Name: idx_guests_tourism_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_tourism_type ON public.guests USING btree (tourism_type) WHERE (tourism_type IS NOT NULL);


--
-- Name: idx_guests_vip; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_vip ON public.guests USING btree (vip_status) WHERE (vip_status IS NOT NULL);


--
-- Name: idx_hotel_events_public_upcoming; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_hotel_events_public_upcoming ON public.hotel_events USING btree (is_public_guest_event, start_at) WHERE (is_public_guest_event = true);


--
-- Name: idx_hotel_events_venue_window; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_hotel_events_venue_window ON public.hotel_events USING btree (venue_id, start_at, end_at);


--
-- Name: idx_housekeeping_assigned; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_housekeeping_assigned ON public.housekeeping_tasks USING btree (assigned_to);


--
-- Name: idx_housekeeping_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_housekeeping_date ON public.housekeeping_tasks USING btree (scheduled_date);



--
-- Name: idx_housekeeping_room_date_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_housekeeping_room_date_status ON public.housekeeping_tasks USING btree (room_id, task_date, status);


--
-- Name: idx_housekeeping_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_housekeeping_status ON public.housekeeping_tasks USING btree (status);


--
-- Name: idx_invoices_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_invoices_booking ON public.invoices USING btree (booking_id);


--
-- Name: idx_invoices_corporate; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_invoices_corporate ON public.invoices USING btree (bill_to_corporate_id);


--
-- Name: idx_invoices_due_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_invoices_due_date ON public.invoices USING btree (due_date);


--
-- Name: idx_invoices_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_invoices_guest ON public.invoices USING btree (bill_to_guest_id);


--
-- Name: idx_invoices_issue_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_invoices_issue_date ON public.invoices USING btree (issue_date DESC);


--
-- Name: idx_invoices_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_invoices_status ON public.invoices USING btree (status);


--
-- Name: idx_lost_and_found_items_status_found_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_lost_and_found_items_status_found_date ON public.lost_and_found_items USING btree (status, found_date DESC);


--
-- Name: idx_loyalty_members_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_members_status ON public.loyalty_members USING btree (status);



--
-- Name: idx_loyalty_memberships_program; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_memberships_program ON public.loyalty_memberships USING btree (program_id);


--
-- Name: idx_loyalty_redemptions_member; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_redemptions_member ON public.loyalty_redemptions USING btree (member_id, requested_at DESC);


--
-- Name: idx_loyalty_redemptions_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_redemptions_status ON public.loyalty_redemptions USING btree (status, requested_at DESC);


--
-- Name: idx_loyalty_rewards_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_rewards_status ON public.loyalty_rewards USING btree (is_active, category);



--
-- Name: idx_loyalty_transactions_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_transactions_booking ON public.loyalty_transactions USING btree (booking_id);


--
-- Name: idx_loyalty_transactions_member_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_transactions_member_created ON public.loyalty_transactions USING btree (member_id, created_at DESC);


--
-- Name: idx_loyalty_transactions_source; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_transactions_source ON public.loyalty_transactions USING btree (source_type, source_id);


--
-- Name: idx_maintenance_assigned; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_maintenance_assigned ON public.maintenance_tickets USING btree (assigned_to);


--
-- Name: idx_maintenance_priority; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_maintenance_priority ON public.maintenance_tickets USING btree (priority);


--
-- Name: idx_maintenance_room; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_maintenance_room ON public.maintenance_tickets USING btree (room_id);


--
-- Name: idx_maintenance_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_maintenance_status ON public.maintenance_tickets USING btree (status);


--
-- Name: idx_maintenance_tickets_idempotency; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX idx_maintenance_tickets_idempotency ON public.maintenance_tickets USING btree (reported_by, idempotency_key) WHERE (idempotency_key IS NOT NULL);


--
-- Name: idx_night_audit_details_audit_run_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_night_audit_details_audit_run_id ON public.night_audit_details USING btree (audit_run_id);


--
-- Name: idx_night_audit_details_booking_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_night_audit_details_booking_id ON public.night_audit_details USING btree (booking_id);



--
-- Name: idx_notification_consent_events_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_notification_consent_events_guest ON public.notification_consent_events USING btree (guest_id, created_at DESC);


--
-- Name: idx_notification_subscriptions_topic; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_notification_subscriptions_topic ON public.notification_subscriptions USING btree (channel, topic, subscribed);


--
-- Name: idx_online_inventory_allocations_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_online_inventory_allocations_date ON public.online_inventory_allocations USING btree (stay_date, room_type_id);


--
-- Name: idx_passkey_challenges_expires; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_passkey_challenges_expires ON public.passkey_challenges USING btree (expires_at);


--
-- Name: idx_passkeys_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_passkeys_user_id ON public.passkeys USING btree (user_id) WHERE (is_active = true);


--
-- Name: idx_payment_retry_capabilities_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payment_retry_capabilities_booking ON public.payment_retry_capabilities USING btree (booking_id);


--
-- Name: idx_payment_retry_capabilities_token; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX idx_payment_retry_capabilities_token ON public.payment_retry_capabilities USING btree (token_hash);


--
-- Name: idx_payments_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_booking ON public.payments USING btree (booking_id);


--
-- Name: uq_payments_booking_idempotency; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_payments_booking_idempotency ON public.payments USING btree (booking_id, idempotency_key) WHERE ((idempotency_key IS NOT NULL) AND (TRIM(BOTH FROM idempotency_key) <> ''::text));


--
-- Name: idx_payments_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_created_at ON public.payments USING btree (created_at DESC);


--
-- Name: idx_payments_gateway_payment_intent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_gateway_payment_intent ON public.payments USING btree (gateway_payment_intent_id) WHERE (gateway_payment_intent_id IS NOT NULL);


--
-- Name: idx_payments_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_status ON public.payments USING btree (status);


--
-- Name: idx_payments_transaction; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_transaction ON public.payments USING btree (transaction_id) WHERE (transaction_id IS NOT NULL);


--
-- Name: idx_payments_void_reversal_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_void_reversal_date ON public.payments USING btree (void_reversal_date) WHERE (void_reversal_date IS NOT NULL);


--
-- Name: idx_points_transactions_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_points_transactions_created ON public.points_transactions USING btree (created_at DESC);


--
-- Name: idx_points_transactions_membership; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_points_transactions_membership ON public.points_transactions USING btree (membership_id);


--
-- Name: idx_points_transactions_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_points_transactions_type ON public.points_transactions USING btree (transaction_type);


--
-- Name: idx_posted_nights_audit_run; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_posted_nights_audit_run ON public.night_audit_posted_nights USING btree (audit_run_id);



--
-- Name: idx_posted_nights_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_posted_nights_date ON public.night_audit_posted_nights USING btree (audit_date);


--
-- Name: idx_promotion_channels_channel; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_promotion_channels_channel ON public.promotion_channels USING btree (booking_channel_id, promotion_id);


--
-- Name: idx_promotion_loyalty_tiers_tier; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_promotion_loyalty_tiers_tier ON public.promotion_loyalty_tiers USING btree (loyalty_tier_id, promotion_id);


--
-- Name: idx_promotion_room_types_room_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_promotion_room_types_room_type ON public.promotion_room_types USING btree (room_type_id, promotion_id);


--
-- Name: idx_promotions_public_window; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_promotions_public_window ON public.promotions USING btree (status, is_public, claim_starts_at, claim_ends_at);


--
-- Name: promotions_internal_code_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX promotions_internal_code_key ON public.promotions USING btree (internal_code) WHERE (internal_code IS NOT NULL);


--
-- Name: idx_rate_plans_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rate_plans_active ON public.rate_plans USING btree (is_active) WHERE (is_active = true);


--
-- Name: idx_rate_plans_dates; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rate_plans_dates ON public.rate_plans USING btree (valid_from, valid_to);


--
-- Name: idx_rate_plans_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rate_plans_type ON public.rate_plans USING btree (plan_type);


--
-- Name: idx_refresh_token_history_session_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_refresh_token_history_session_id ON public.refresh_token_history USING btree (session_id);


--
-- Name: idx_refresh_tokens_expires; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_refresh_tokens_expires ON public.refresh_tokens USING btree (expires_at) WHERE (is_revoked = false);



--
-- Name: idx_refresh_tokens_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_refresh_tokens_user_id ON public.refresh_tokens USING btree (user_id) WHERE (is_revoked = false);


--
-- Name: idx_reward_catalog_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_reward_catalog_active ON public.reward_catalog USING btree (is_active) WHERE (is_active = true);


--
-- Name: idx_reward_catalog_category; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_reward_catalog_category ON public.reward_catalog USING btree (category);


--
-- Name: idx_reward_catalog_program; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_reward_catalog_program ON public.reward_catalog USING btree (program_id);


--
-- Name: idx_reward_redemptions_membership; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_reward_redemptions_membership ON public.reward_redemptions USING btree (membership_id);


--
-- Name: idx_reward_redemptions_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_reward_redemptions_status ON public.reward_redemptions USING btree (status);


--
-- Name: idx_role_permissions_permission_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_role_permissions_permission_id ON public.role_permissions USING btree (permission_id);


--
-- Name: idx_room_blocks_active_range; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_blocks_active_range ON public.room_blocks USING btree (room_id, start_date, end_date) WHERE ((status)::text = 'active'::text);



--
-- Name: idx_room_changes_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_changes_booking ON public.room_changes USING btree (booking_id);


--
-- Name: idx_room_changes_changed_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_changes_changed_at ON public.room_changes USING btree (changed_at DESC);


--
-- Name: idx_room_changes_from_room; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_changes_from_room ON public.room_changes USING btree (from_room_id);


--
-- Name: idx_room_changes_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_changes_guest ON public.room_changes USING btree (guest_id);


--
-- Name: idx_room_changes_to_room; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_changes_to_room ON public.room_changes USING btree (to_room_id);


--
-- Name: idx_room_events_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_events_created ON public.room_events USING btree (created_at DESC);


--
-- Name: idx_room_events_room; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_events_room ON public.room_events USING btree (room_id);


--
-- Name: idx_room_history_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_history_created ON public.room_history USING btree (created_at DESC);


--
-- Name: idx_room_history_room; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_history_room ON public.room_history USING btree (room_id);


--
-- Name: idx_room_rates_dates; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_rates_dates ON public.room_rates USING btree (effective_from, effective_to);



--
-- Name: idx_room_rates_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_rates_type ON public.room_rates USING btree (room_type_id);


--
-- Name: idx_room_status_log_room_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_status_log_room_created ON public.room_status_change_log USING btree (room_id, created_at DESC);



--
-- Name: idx_rooms_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rooms_active ON public.rooms USING btree (is_active) WHERE (is_active = true);


--
-- Name: idx_rooms_floor; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rooms_floor ON public.rooms USING btree (floor);


--
-- Name: idx_rooms_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rooms_status ON public.rooms USING btree (status);


--
-- Name: idx_rooms_status_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rooms_status_active ON public.rooms USING btree (status, is_active) WHERE (is_active = true);


--
-- Name: idx_rooms_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rooms_type ON public.rooms USING btree (room_type_id);


--
-- Name: idx_seasonal_theme_schedules_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_seasonal_theme_schedules_active ON public.seasonal_theme_schedules USING btree (enabled, starts_at, ends_at);


--
-- Name: idx_self_checkin_events_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_self_checkin_events_guest ON public.self_checkin_events USING btree (guest_id);


--
-- Name: idx_self_checkin_events_source; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_self_checkin_events_source ON public.self_checkin_events USING btree (source);


--
-- Name: idx_services_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_services_active ON public.services USING btree (is_active) WHERE (is_active = true);


--
-- Name: idx_services_category; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_services_category ON public.services USING btree (category);


--
-- Name: idx_shift_handovers_shift_date_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_shift_handovers_shift_date_status ON public.shift_handovers USING btree (shift_date DESC, status);


--
-- Name: idx_sms_deliveries_status_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_sms_deliveries_status_created_at ON public.sms_deliveries USING btree (status, created_at DESC);


--
-- Name: idx_support_conversations_assignee; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_support_conversations_assignee ON public.support_conversations USING btree (assigned_to_user_id, status, last_activity_at DESC) WHERE (assigned_to_user_id IS NOT NULL);


--
-- Name: idx_support_conversations_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_support_conversations_booking ON public.support_conversations USING btree (booking_id) WHERE (booking_id IS NOT NULL);


--
-- Name: idx_support_conversations_guest_activity; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_support_conversations_guest_activity ON public.support_conversations USING btree (guest_id, last_activity_at DESC);


--
-- Name: idx_support_conversations_queue; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_support_conversations_queue ON public.support_conversations USING btree (status, priority DESC, first_response_due_at, last_activity_at);


--
-- Name: idx_support_events_conversation_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_support_events_conversation_created ON public.support_events USING btree (conversation_id, created_at, id);


--
-- Name: idx_support_guest_request_idempotency_conversation; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_support_guest_request_idempotency_conversation ON public.support_guest_request_idempotency_keys USING btree (conversation_id);


--
-- Name: idx_support_messages_conversation_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_support_messages_conversation_created ON public.support_messages USING btree (conversation_id, created_at, id);


--
-- Name: idx_system_settings_category; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_system_settings_category ON public.system_settings USING btree (category);


--
-- Name: idx_system_settings_public; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_system_settings_public ON public.system_settings USING btree (is_public) WHERE (is_public = true);


--
-- Name: idx_team_members_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_team_members_user_id ON public.team_members USING btree (user_id);


--
-- Name: idx_team_roles_role_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_team_roles_role_id ON public.team_roles USING btree (role_id);


--
-- Name: teams_code_live_key; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX teams_code_live_key ON public.teams USING btree (code) WHERE (deleted_at IS NULL);


--
-- Name: idx_user_guests_guest_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_guests_guest_id ON public.user_guests USING btree (guest_id);




--
-- Name: idx_user_roles_role_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_roles_role_id ON public.user_roles USING btree (role_id);



--
-- Name: idx_user_sessions_expires; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_sessions_expires ON public.user_sessions USING btree (expires_at);


--
-- Name: idx_user_sessions_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_sessions_user_id ON public.user_sessions USING btree (user_id) WHERE (is_active = true);


--
-- Name: idx_users_active; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_users_active ON public.users USING btree (is_active) WHERE (deleted_at IS NULL);


--
-- Name: idx_users_email; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_users_email ON public.users USING btree (email) WHERE (deleted_at IS NULL);


--
-- Name: idx_users_guest_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_users_guest_id ON public.users USING btree (guest_id) WHERE (guest_id IS NOT NULL);


--
-- Name: idx_users_user_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_users_user_type ON public.users USING btree (user_type);


--
-- Name: idx_users_username; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_users_username ON public.users USING btree (username) WHERE (deleted_at IS NULL);


--
-- Name: idx_users_username_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_users_username_trgm ON public.users USING gin (username public.gin_trgm_ops) WHERE (deleted_at IS NULL);


--
-- Name: idx_voucher_redemption_allocations_booking_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_voucher_redemption_allocations_booking_date ON public.voucher_redemption_allocations USING btree (booking_id, stay_date);


--
-- Name: idx_voucher_redemptions_guest_applied; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_voucher_redemptions_guest_applied ON public.voucher_redemptions USING btree (guest_id, applied_at DESC);


--
-- Name: idx_vouchers_guest_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_vouchers_guest_status ON public.vouchers USING btree (guest_id, status, expires_at);



--
-- Name: idx_bookings_check_out_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_check_out_status ON public.bookings USING btree (check_out_date, status);


--
-- Name: idx_bookings_created_by; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_created_by ON public.bookings USING btree (created_by) WHERE (created_by IS NOT NULL);


--
-- Name: idx_bookings_guest_dates; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_guest_dates ON public.bookings USING btree (guest_id, check_in_date DESC, check_out_date DESC);


--
-- Name: idx_bookings_pending_payment_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_pending_payment_created ON public.bookings USING btree (created_at) WHERE ((status)::text = 'pending_payment'::text);


--
-- Name: idx_bookings_portal_request_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_bookings_portal_request_id ON public.bookings USING btree (portal_request_id) WHERE (portal_request_id IS NOT NULL);


--
-- Name: idx_customer_ledger_payments_idempotency_key; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledger_payments_idempotency_key ON public.customer_ledger_payments USING btree (idempotency_key) WHERE ((idempotency_key IS NOT NULL) AND (btrim((idempotency_key)::text) <> ''::text));


--
-- Name: idx_customer_ledger_payments_payment_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledger_payments_payment_date ON public.customer_ledger_payments USING btree (payment_date);


--
-- Name: idx_customer_ledgers_company_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_company_created ON public.customer_ledgers USING btree (company_name, created_at DESC);


--
-- Name: idx_customer_ledgers_inv_pattern; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_inv_pattern ON public.customer_ledgers USING btree (invoice_number varchar_pattern_ops);


--
-- Name: idx_customer_ledgers_status_due; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_customer_ledgers_status_due ON public.customer_ledgers USING btree (status, due_date) WHERE (void_at IS NULL);


--
-- Name: idx_ekyc_guest_effective_submitted; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_guest_effective_submitted ON public.ekyc_verifications USING btree (guest_id, COALESCE(submitted_at, created_at) DESC, updated_at DESC, id DESC);


--
-- Name: idx_ekyc_idempotency_keys_created_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_idempotency_keys_created_at ON public.ekyc_idempotency_keys USING btree (created_at);


--
-- Name: idx_ekyc_status_submitted; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_ekyc_status_submitted ON public.ekyc_verifications USING btree (status, submitted_at DESC);


--
-- Name: idx_guest_reviews_booking_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guest_reviews_booking_id ON public.guest_reviews USING btree (booking_id) WHERE (booking_id IS NOT NULL);


--
-- Name: idx_guests_lower_email; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_lower_email ON public.guests USING btree (lower(btrim((email)::text))) WHERE ((deleted_at IS NULL) AND (email IS NOT NULL));


--
-- Name: idx_guests_phone_digits; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_phone_digits ON public.guests USING btree (regexp_replace(COALESCE((phone)::text, ''::text), '[^0-9]'::text, ''::text, 'g'::text)) WHERE ((deleted_at IS NULL) AND (phone IS NOT NULL));


--
-- Name: idx_guests_tags_gin; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_guests_tags_gin ON public.guests USING gin (tags);


--
-- Name: idx_housekeeping_tasks_open_room; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_housekeeping_tasks_open_room ON public.housekeeping_tasks USING btree (room_id, created_at DESC) WHERE ((status)::text = ANY (ARRAY[('pending'::character varying)::text, ('in_progress'::character varying)::text]));


--
-- Name: idx_housekeeping_tasks_status_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_housekeeping_tasks_status_created ON public.housekeeping_tasks USING btree (status, created_at DESC);


--
-- Name: idx_invoices_created_by_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_invoices_created_by_id ON public.invoices USING btree (created_by, id DESC) WHERE (created_by IS NOT NULL);


--
-- Name: idx_invoices_invoice_number_pattern; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_invoices_invoice_number_pattern ON public.invoices USING btree (invoice_number varchar_pattern_ops);


--
-- Name: idx_invoices_open_balance; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_invoices_open_balance ON public.invoices USING btree (((total_amount - paid_amount)) DESC) WHERE (((status)::text = ANY (ARRAY[('issued'::character varying)::text, ('overdue'::character varying)::text])) AND (total_amount > paid_amount));


--
-- Name: idx_loyalty_accounts_current_tier_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_accounts_current_tier_id ON public.loyalty_accounts USING btree (current_tier_id);


--
-- Name: idx_loyalty_transactions_member_delta; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_transactions_member_delta ON public.loyalty_transactions USING btree (member_id) INCLUDE (available_delta);


--
-- Name: idx_loyalty_transactions_payment_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_loyalty_transactions_payment_id ON public.loyalty_transactions USING btree (payment_id) WHERE (payment_id IS NOT NULL);


--
-- Name: idx_maintenance_tickets_number_pattern; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_maintenance_tickets_number_pattern ON public.maintenance_tickets USING btree (ticket_number varchar_pattern_ops);


--
-- Name: idx_maintenance_tickets_status_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_maintenance_tickets_status_created ON public.maintenance_tickets USING btree (status, created_at DESC);


--
-- Name: idx_payment_receipt_requests_unfulfilled; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payment_receipt_requests_unfulfilled ON public.payment_receipt_requests USING btree (requested_at) WHERE (uploaded_at IS NULL);


--
-- Name: idx_payments_booking_status_covering; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_booking_status_covering ON public.payments USING btree (booking_id, status) INCLUDE (amount, payment_type);


--
-- Name: idx_payments_group_payment_ref; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_group_payment_ref ON public.payments USING btree (((metadata ->> 'group_payment_ref'::text))) WHERE (metadata ? 'group_payment_ref'::text);


--
-- Name: idx_payments_pending_method_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_pending_method_created ON public.payments USING btree (payment_method, created_at, id) WHERE ((status)::text = 'pending'::text);


--
-- Name: idx_payments_refunded_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_payments_refunded_at ON public.payments USING btree (refunded_at) WHERE (refund_amount IS NOT NULL);


--
-- Name: idx_rate_limit_buckets_window_start; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_rate_limit_buckets_window_start ON public.rate_limit_buckets USING btree (window_start);


--
-- Name: idx_refresh_tokens_revoked_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_refresh_tokens_revoked_at ON public.refresh_tokens USING btree (revoked_at) WHERE (revoked_at IS NOT NULL);


--
-- Name: idx_refresh_tokens_previous_token_hash; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_refresh_tokens_previous_token_hash ON public.refresh_tokens USING btree (previous_token_hash) WHERE (previous_token_hash IS NOT NULL);


--
-- Name: idx_room_events_room_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_events_room_created ON public.room_events USING btree (room_id, created_at DESC);


--
-- Name: idx_room_history_room_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_history_room_created ON public.room_history USING btree (room_id, created_at DESC);


--
-- Name: idx_room_rates_room_type_effective; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_room_rates_room_type_effective ON public.room_rates USING btree (room_type_id, effective_from, effective_to);


--
-- Name: idx_support_action_idempotency_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_support_action_idempotency_created ON public.support_action_idempotency_keys USING btree (created_at);


--
-- Name: idx_support_guest_req_idempotency_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_support_guest_req_idempotency_created ON public.support_guest_request_idempotency_keys USING btree (created_at);


--
-- Name: idx_tax_rate_schedules_lookup; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_tax_rate_schedules_lookup ON public.tax_rate_schedules USING btree (tax_code, effective_from DESC) WHERE is_active;


--
-- Name: idx_two_factor_challenges_expires_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_two_factor_challenges_expires_at ON public.two_factor_challenges USING btree (expires_at);


--
-- Name: idx_users_lower_email; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_users_lower_email ON public.users USING btree (lower((email)::text)) WHERE (deleted_at IS NULL);


--
-- Name: idx_utility_meter_readings_meter_reading_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_utility_meter_readings_meter_reading_at ON public.utility_meter_readings USING btree (meter_id, reading_at DESC);


--
-- Name: idx_utility_meter_readings_unacked_anomalies; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_utility_meter_readings_unacked_anomalies ON public.utility_meter_readings USING btree (is_anomaly, reading_at DESC) WHERE ((is_anomaly = true) AND (anomaly_acknowledged_at IS NULL));


--
-- Name: idx_voucher_redemptions_booking_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_voucher_redemptions_booking_id ON public.voucher_redemptions USING btree (booking_id);


--
-- Name: idx_voucher_redemptions_promotion_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_voucher_redemptions_promotion_status ON public.voucher_redemptions USING btree (promotion_id, status);


--
-- Name: idx_voucher_redemptions_voucher_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_voucher_redemptions_voucher_id ON public.voucher_redemptions USING btree (voucher_id);


--
-- Name: idx_vouchers_batch_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_vouchers_batch_id ON public.vouchers USING btree (batch_id) WHERE (batch_id IS NOT NULL);


--
-- Name: idx_vouchers_lower_code; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_vouchers_lower_code ON public.vouchers USING btree (lower((code)::text));


--
-- Name: idx_vouchers_status_expires; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_vouchers_status_expires ON public.vouchers USING btree (status, expires_at);


--
-- Name: idx_wakeup_calls_scheduled_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_wakeup_calls_scheduled_status ON public.wakeup_calls USING btree (scheduled_for, status);


--
-- Name: uq_bookings_guest_portal_request; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_bookings_guest_portal_request ON public.bookings USING btree (guest_id, portal_request_id) WHERE (portal_request_id IS NOT NULL);


--
-- Name: uq_cashier_shifts_open_drawer; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_cashier_shifts_open_drawer ON public.cashier_shifts USING btree (drawer_code) WHERE ((status)::text = 'open'::text);


--
-- Name: uq_customer_ledgers_active_reversal; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_customer_ledgers_active_reversal ON public.customer_ledgers USING btree (original_transaction_id) WHERE ((COALESCE(is_reversal, false) = true) AND (original_transaction_id IS NOT NULL) AND (void_at IS NULL) AND ((status)::text <> 'void'::text));


--
-- Name: uq_customer_ledgers_booking_room_charge; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_customer_ledgers_booking_room_charge ON public.customer_ledgers USING btree (booking_id) WHERE (((post_type)::text = 'room_charge'::text) AND (COALESCE(is_reversal, false) = false) AND (booking_id IS NOT NULL) AND (void_at IS NULL) AND ((status)::text <> 'void'::text));



--
-- Name: uq_support_messages_client_id; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_support_messages_client_id ON public.support_messages USING btree (conversation_id, author_type, client_message_id) WHERE (client_message_id IS NOT NULL);


--
-- Name: uq_users_google_subject; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_users_google_subject ON public.users USING btree (google_subject) WHERE (google_subject IS NOT NULL);


--
-- Name: uq_utility_meter_readings_idempotency; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_utility_meter_readings_idempotency ON public.utility_meter_readings USING btree (meter_id, idempotency_key) WHERE (idempotency_key IS NOT NULL);


--
-- Name: uq_voucher_redemptions_active_booking; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_voucher_redemptions_active_booking ON public.voucher_redemptions USING btree (booking_id) WHERE ((status)::text = 'applied'::text);


--
-- Name: uq_voucher_redemptions_active_voucher; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_voucher_redemptions_active_voucher ON public.voucher_redemptions USING btree (voucher_id) WHERE (((status)::text = 'applied'::text) AND (balance_after IS NULL));


--
-- Name: uq_vouchers_promotion_guest; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_vouchers_promotion_guest ON public.vouchers USING btree (promotion_id, guest_id) WHERE ((guest_id IS NOT NULL) AND (batch_id IS NULL));


--
-- Name: uq_vouchers_source_reference; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_vouchers_source_reference ON public.vouchers USING btree (guest_id, source_reference) WHERE (source_reference IS NOT NULL);


--
-- Name: ux_loyalty_earned_source; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ux_loyalty_earned_source ON public.loyalty_transactions USING btree (member_id, source_type, source_id, transaction_type) WHERE ((source_type IS NOT NULL) AND (source_id IS NOT NULL) AND ((transaction_type)::text = 'earned'::text));


--
-- Name: ux_loyalty_reversal_once; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ux_loyalty_reversal_once ON public.loyalty_transactions USING btree (related_transaction_id, transaction_type) WHERE ((related_transaction_id IS NOT NULL) AND ((transaction_type)::text = 'reversed'::text));


--
-- Name: ux_loyalty_tiers_code; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ux_loyalty_tiers_code ON public.loyalty_tiers USING btree (code) WHERE (code IS NOT NULL);


--
-- Name: audit_logs_default_action_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.idx_audit_logs_action_created ATTACH PARTITION public.audit_logs_default_action_created_at_idx;


--
-- Name: audit_logs_default_action_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.idx_audit_logs_action ATTACH PARTITION public.audit_logs_default_action_idx;


--
-- Name: audit_logs_default_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.idx_audit_logs_created_at ATTACH PARTITION public.audit_logs_default_created_at_idx;



--
-- Name: audit_logs_default_details_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.idx_audit_logs_details_trgm ATTACH PARTITION public.audit_logs_default_details_idx;


--
-- Name: audit_logs_default_pkey; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.audit_logs_pkey1 ATTACH PARTITION public.audit_logs_default_pkey;


--
-- Name: audit_logs_default_resource_type_resource_id_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.idx_audit_logs_resource ATTACH PARTITION public.audit_logs_default_resource_type_resource_id_idx;


--
-- Name: audit_logs_default_resource_type_resource_id_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.idx_audit_logs_resource_created ATTACH PARTITION public.audit_logs_default_resource_type_resource_id_created_at_idx;


--
-- Name: audit_logs_default_user_id_created_at_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.idx_audit_logs_user_created ATTACH PARTITION public.audit_logs_default_user_id_created_at_idx;


--
-- Name: audit_logs_default_user_id_idx; Type: INDEX ATTACH; Schema: public; Owner: -
--

ALTER INDEX public.idx_audit_logs_user_id ATTACH PARTITION public.audit_logs_default_user_id_idx;


--
-- Name: audit_logs trg_audit_logs_append_only; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_audit_logs_append_only BEFORE UPDATE OR DELETE OR TRUNCATE ON public.audit_logs FOR EACH STATEMENT EXECUTE FUNCTION public.prevent_audit_log_mutation();


--
-- Name: audit_logs trg_audit_logs_append_only_row; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_audit_logs_append_only_row BEFORE DELETE OR UPDATE ON public.audit_logs FOR EACH ROW EXECUTE FUNCTION public.prevent_audit_log_mutation();


--
-- Name: audit_logs_default trg_audit_logs_no_truncate; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_audit_logs_no_truncate BEFORE TRUNCATE ON public.audit_logs_default FOR EACH STATEMENT EXECUTE FUNCTION public.prevent_audit_log_mutation();


--
-- Name: bookings trg_fill_booking_currency; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_fill_booking_currency BEFORE INSERT ON public.bookings FOR EACH ROW EXECUTE FUNCTION public.fill_booking_currency();


--
-- Name: payments trg_fill_payment_currency; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_fill_payment_currency BEFORE INSERT ON public.payments FOR EACH ROW EXECUTE FUNCTION public.fill_currency_from_booking();


--
-- Name: invoices trg_fill_invoice_currency; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_fill_invoice_currency BEFORE INSERT ON public.invoices FOR EACH ROW EXECUTE FUNCTION public.fill_currency_from_booking();


--
-- Name: bookings trg_enforce_booking_tourism_tax; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_enforce_booking_tourism_tax BEFORE INSERT OR UPDATE OF guest_id, check_in_date, check_out_date, is_tourist, tourism_tax_amount ON public.bookings FOR EACH ROW EXECUTE FUNCTION public.enforce_booking_tourism_tax();


--
-- Name: payments trg_sync_booking_payment_status; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_sync_booking_payment_status AFTER INSERT OR DELETE OR UPDATE OF booking_id, amount, refund_amount, status, payment_type, notes ON public.payments FOR EACH ROW EXECUTE FUNCTION public.sync_booking_payment_status();


--
-- Name: bookings trg_sync_room_status_booking; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_sync_room_status_booking AFTER INSERT OR UPDATE OF status, check_in_date, check_out_date, room_id ON public.bookings FOR EACH ROW EXECUTE FUNCTION public.sync_room_status_with_booking();


--
-- Name: customer_ledgers trigger_generate_folio_number; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trigger_generate_folio_number BEFORE INSERT ON public.customer_ledgers FOR EACH ROW EXECUTE FUNCTION public.generate_folio_number();


--
-- Name: customer_ledgers trigger_generate_invoice_number; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trigger_generate_invoice_number BEFORE INSERT ON public.customer_ledgers FOR EACH ROW EXECUTE FUNCTION public.generate_invoice_number();


--
-- Name: customer_ledgers trigger_update_customer_ledger_timestamp; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trigger_update_customer_ledger_timestamp BEFORE UPDATE ON public.customer_ledgers FOR EACH ROW EXECUTE FUNCTION public.update_customer_ledger_timestamp();


--
-- Name: bookings trigger_validate_booking_occupancy; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trigger_validate_booking_occupancy BEFORE INSERT OR UPDATE OF room_id, adults, children ON public.bookings FOR EACH ROW EXECUTE FUNCTION public.validate_booking_occupancy();


--
-- Name: support_conversations trg_validate_support_conversation_category; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER trg_validate_support_conversation_category BEFORE INSERT OR UPDATE OF category ON public.support_conversations FOR EACH ROW EXECUTE FUNCTION public.validate_support_conversation_category();


--
-- Name: booking_channels update_booking_channels_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_booking_channels_updated_at BEFORE UPDATE ON public.booking_channels FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: booking_waitlist update_booking_waitlist_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_booking_waitlist_updated_at BEFORE UPDATE ON public.booking_waitlist FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: bookings update_bookings_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_bookings_updated_at BEFORE UPDATE ON public.bookings FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: cashier_shifts update_cashier_shifts_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_cashier_shifts_updated_at BEFORE UPDATE ON public.cashier_shifts FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: code_groups update_code_groups_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_code_groups_updated_at BEFORE UPDATE ON public.code_groups FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: code_items update_code_items_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_code_items_updated_at BEFORE UPDATE ON public.code_items FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: corporate_accounts update_corporate_accounts_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_corporate_accounts_updated_at BEFORE UPDATE ON public.corporate_accounts FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: email_campaigns update_email_campaigns_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_email_campaigns_updated_at BEFORE UPDATE ON public.email_campaigns FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: email_deliveries update_email_deliveries_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_email_deliveries_updated_at BEFORE UPDATE ON public.email_deliveries FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: email_templates update_email_templates_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_email_templates_updated_at BEFORE UPDATE ON public.email_templates FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: event_line_items update_event_line_items_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_event_line_items_updated_at BEFORE UPDATE ON public.event_line_items FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: event_tasks update_event_tasks_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_event_tasks_updated_at BEFORE UPDATE ON public.event_tasks FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: event_venues update_event_venues_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_event_venues_updated_at BEFORE UPDATE ON public.event_venues FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: guest_notes update_guest_notes_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_guest_notes_updated_at BEFORE UPDATE ON public.guest_notes FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: guest_preferences update_guest_preferences_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_guest_preferences_updated_at BEFORE UPDATE ON public.guest_preferences FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: guest_reviews update_guest_reviews_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_guest_reviews_updated_at BEFORE UPDATE ON public.guest_reviews FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: guest_service_requests update_guest_service_requests_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_guest_service_requests_updated_at BEFORE UPDATE ON public.guest_service_requests FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: hotel_events update_hotel_events_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_hotel_events_updated_at BEFORE UPDATE ON public.hotel_events FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: guests update_guests_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_guests_updated_at BEFORE UPDATE ON public.guests FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: housekeeping_tasks update_housekeeping_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_housekeeping_updated_at BEFORE UPDATE ON public.housekeeping_tasks FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: ical_feeds update_ical_feeds_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_ical_feeds_updated_at BEFORE UPDATE ON public.ical_feeds FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: invoices update_invoices_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_invoices_updated_at BEFORE UPDATE ON public.invoices FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: lost_and_found_items update_lost_and_found_items_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_lost_and_found_items_updated_at BEFORE UPDATE ON public.lost_and_found_items FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: loyalty_accounts update_loyalty_accounts_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_loyalty_accounts_updated_at BEFORE UPDATE ON public.loyalty_accounts FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: loyalty_members update_loyalty_members_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_loyalty_members_updated_at BEFORE UPDATE ON public.loyalty_members FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: loyalty_memberships update_loyalty_memberships_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_loyalty_memberships_updated_at BEFORE UPDATE ON public.loyalty_memberships FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: loyalty_programs update_loyalty_programs_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_loyalty_programs_updated_at BEFORE UPDATE ON public.loyalty_programs FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: loyalty_rewards update_loyalty_rewards_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_loyalty_rewards_updated_at BEFORE UPDATE ON public.loyalty_rewards FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: maintenance_tickets update_maintenance_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_maintenance_updated_at BEFORE UPDATE ON public.maintenance_tickets FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: notification_subscriptions update_notification_subscriptions_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_notification_subscriptions_updated_at BEFORE UPDATE ON public.notification_subscriptions FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: number_sequences update_number_sequences_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_number_sequences_updated_at BEFORE UPDATE ON public.number_sequences FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: promotions update_promotions_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_promotions_updated_at BEFORE UPDATE ON public.promotions FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: rate_plan_restrictions update_rate_plan_restrictions_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_rate_plan_restrictions_updated_at BEFORE UPDATE ON public.rate_plan_restrictions FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: rate_plans update_rate_plans_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_rate_plans_updated_at BEFORE UPDATE ON public.rate_plans FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: reward_catalog update_reward_catalog_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_reward_catalog_updated_at BEFORE UPDATE ON public.reward_catalog FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: roles update_roles_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_roles_updated_at BEFORE UPDATE ON public.roles FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: room_allotments update_room_allotments_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_room_allotments_updated_at BEFORE UPDATE ON public.room_allotments FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: room_blocks update_room_blocks_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_room_blocks_updated_at BEFORE UPDATE ON public.room_blocks FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: room_types update_room_types_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_room_types_updated_at BEFORE UPDATE ON public.room_types FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: rooms update_rooms_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_rooms_updated_at BEFORE UPDATE ON public.rooms FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: route_access_policies update_route_access_policies_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_route_access_policies_updated_at BEFORE UPDATE ON public.route_access_policies FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: seasonal_theme_schedules update_seasonal_theme_schedules_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_seasonal_theme_schedules_updated_at BEFORE UPDATE ON public.seasonal_theme_schedules FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: services update_services_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_services_updated_at BEFORE UPDATE ON public.services FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: shift_handovers update_shift_handovers_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_shift_handovers_updated_at BEFORE UPDATE ON public.shift_handovers FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: sms_deliveries update_sms_deliveries_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_sms_deliveries_updated_at BEFORE UPDATE ON public.sms_deliveries FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: support_conversations update_support_conversations_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_support_conversations_updated_at BEFORE UPDATE ON public.support_conversations FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: system_settings update_system_settings_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_system_settings_updated_at BEFORE UPDATE ON public.system_settings FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: tax_rate_schedules update_tax_rate_schedules_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_tax_rate_schedules_updated_at BEFORE UPDATE ON public.tax_rate_schedules FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: user_guests update_user_guests_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_user_guests_updated_at BEFORE UPDATE ON public.user_guests FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: users update_users_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_users_updated_at BEFORE UPDATE ON public.users FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: utility_bills update_utility_bills_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_utility_bills_updated_at BEFORE UPDATE ON public.utility_bills FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: utility_meter_readings update_utility_meter_readings_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_utility_meter_readings_updated_at BEFORE UPDATE ON public.utility_meter_readings FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: utility_meters update_utility_meters_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_utility_meters_updated_at BEFORE UPDATE ON public.utility_meters FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: utility_tariffs update_utility_tariffs_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_utility_tariffs_updated_at BEFORE UPDATE ON public.utility_tariffs FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: voucher_redemptions update_voucher_redemptions_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_voucher_redemptions_updated_at BEFORE UPDATE ON public.voucher_redemptions FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: vouchers update_vouchers_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_vouchers_updated_at BEFORE UPDATE ON public.vouchers FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: wakeup_calls update_wakeup_calls_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER update_wakeup_calls_updated_at BEFORE UPDATE ON public.wakeup_calls FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();


--
-- Name: audit_logs audit_logs_user_id_fkey1; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE public.audit_logs
    ADD CONSTRAINT audit_logs_user_id_fkey1 FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: booking_guests booking_guests_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_guests
    ADD CONSTRAINT booking_guests_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: booking_guests booking_guests_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_guests
    ADD CONSTRAINT booking_guests_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: booking_history booking_history_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_history
    ADD CONSTRAINT booking_history_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: booking_history booking_history_changed_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_history
    ADD CONSTRAINT booking_history_changed_by_fkey FOREIGN KEY (changed_by) REFERENCES public.users(id);


--
-- Name: booking_modifications booking_modifications_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_modifications
    ADD CONSTRAINT booking_modifications_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: booking_modifications booking_modifications_modified_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_modifications
    ADD CONSTRAINT booking_modifications_modified_by_fkey FOREIGN KEY (modified_by) REFERENCES public.users(id);


--
-- Name: booking_services booking_services_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_services
    ADD CONSTRAINT booking_services_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: booking_services booking_services_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_services
    ADD CONSTRAINT booking_services_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: booking_services booking_services_delivered_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_services
    ADD CONSTRAINT booking_services_delivered_by_fkey FOREIGN KEY (delivered_by) REFERENCES public.users(id);


--
-- Name: booking_services booking_services_service_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_services
    ADD CONSTRAINT booking_services_service_id_fkey FOREIGN KEY (service_id) REFERENCES public.services(id);


--
-- Name: booking_services booking_services_voided_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_services
    ADD CONSTRAINT booking_services_voided_by_fkey FOREIGN KEY (voided_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: booking_waitlist booking_waitlist_converted_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_waitlist
    ADD CONSTRAINT booking_waitlist_converted_booking_id_fkey FOREIGN KEY (converted_booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;


--
-- Name: booking_waitlist booking_waitlist_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.booking_waitlist
    ADD CONSTRAINT booking_waitlist_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;


--
-- Name: bookings bookings_allotment_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_allotment_id_fkey FOREIGN KEY (allotment_id) REFERENCES public.room_allotments(id) ON DELETE SET NULL;


--
-- Name: bookings bookings_booking_channel_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_booking_channel_id_fkey FOREIGN KEY (booking_channel_id) REFERENCES public.booking_channels(id);


--
-- Name: bookings bookings_cancelled_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_cancelled_by_fkey FOREIGN KEY (cancelled_by) REFERENCES public.users(id);


--
-- Name: bookings bookings_company_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_company_id_fkey FOREIGN KEY (company_id) REFERENCES public.companies(id);


--
-- Name: bookings bookings_corporate_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_corporate_account_id_fkey FOREIGN KEY (corporate_account_id) REFERENCES public.corporate_accounts(id);


--
-- Name: bookings bookings_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: bookings bookings_dnr_override_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_dnr_override_by_fkey FOREIGN KEY (dnr_override_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: bookings bookings_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: bookings bookings_posted_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_posted_by_fkey FOREIGN KEY (posted_by) REFERENCES public.users(id);


--
-- Name: bookings bookings_rate_plan_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_rate_plan_id_fkey FOREIGN KEY (rate_plan_id) REFERENCES public.rate_plans(id);


--
-- Name: bookings bookings_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id);


--
-- Name: bookings bookings_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id);


--
-- Name: cashier_shifts cashier_shifts_cashier_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cashier_shifts
    ADD CONSTRAINT cashier_shifts_cashier_user_id_fkey FOREIGN KEY (cashier_user_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: channel_commission_rules channel_commission_rules_channel_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_commission_rules
    ADD CONSTRAINT channel_commission_rules_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES public.booking_channels(id) ON DELETE CASCADE;


--
-- Name: channel_commission_rules channel_commission_rules_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_commission_rules
    ADD CONSTRAINT channel_commission_rules_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: channel_commission_rules channel_commission_rules_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_commission_rules
    ADD CONSTRAINT channel_commission_rules_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id);


--
-- Name: channel_pricing_rules channel_pricing_rules_channel_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_pricing_rules
    ADD CONSTRAINT channel_pricing_rules_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES public.booking_channels(id) ON DELETE CASCADE;


--
-- Name: channel_pricing_rules channel_pricing_rules_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_pricing_rules
    ADD CONSTRAINT channel_pricing_rules_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: channel_pricing_rules channel_pricing_rules_rate_plan_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_pricing_rules
    ADD CONSTRAINT channel_pricing_rules_rate_plan_id_fkey FOREIGN KEY (rate_plan_id) REFERENCES public.rate_plans(id) ON DELETE CASCADE;


--
-- Name: channel_pricing_rules channel_pricing_rules_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_pricing_rules
    ADD CONSTRAINT channel_pricing_rules_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;


--
-- Name: channel_pricing_rules channel_pricing_rules_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_pricing_rules
    ADD CONSTRAINT channel_pricing_rules_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id);


--
-- Name: channel_rate_plan_mappings channel_rate_plan_mappings_channel_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_rate_plan_mappings
    ADD CONSTRAINT channel_rate_plan_mappings_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES public.booking_channels(id) ON DELETE CASCADE;


--
-- Name: channel_rate_plan_mappings channel_rate_plan_mappings_rate_plan_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_rate_plan_mappings
    ADD CONSTRAINT channel_rate_plan_mappings_rate_plan_id_fkey FOREIGN KEY (rate_plan_id) REFERENCES public.rate_plans(id) ON DELETE CASCADE;


--
-- Name: channel_room_type_mappings channel_room_type_mappings_channel_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_room_type_mappings
    ADD CONSTRAINT channel_room_type_mappings_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES public.booking_channels(id) ON DELETE CASCADE;


--
-- Name: channel_room_type_mappings channel_room_type_mappings_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.channel_room_type_mappings
    ADD CONSTRAINT channel_room_type_mappings_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;


--
-- Name: code_groups code_groups_parent_group_code_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.code_groups
    ADD CONSTRAINT code_groups_parent_group_code_fkey FOREIGN KEY (parent_group_code) REFERENCES public.code_groups(group_code) ON DELETE RESTRICT;


--
-- Name: code_items code_items_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.code_items
    ADD CONSTRAINT code_items_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: code_items code_items_group_code_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.code_items
    ADD CONSTRAINT code_items_group_code_fkey FOREIGN KEY (group_code) REFERENCES public.code_groups(group_code) ON DELETE RESTRICT;


--
-- Name: code_items code_items_parent_item_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.code_items
    ADD CONSTRAINT code_items_parent_item_id_fkey FOREIGN KEY (parent_item_id) REFERENCES public.code_items(id) ON DELETE RESTRICT;


--
-- Name: code_items code_items_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.code_items
    ADD CONSTRAINT code_items_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: companies companies_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.companies
    ADD CONSTRAINT companies_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: consent_records consent_records_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.consent_records
    ADD CONSTRAINT consent_records_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: consent_records consent_records_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.consent_records
    ADD CONSTRAINT consent_records_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: consent_records consent_records_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.consent_records
    ADD CONSTRAINT consent_records_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: corporate_account_contacts corporate_account_contacts_corporate_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.corporate_account_contacts
    ADD CONSTRAINT corporate_account_contacts_corporate_account_id_fkey FOREIGN KEY (corporate_account_id) REFERENCES public.corporate_accounts(id) ON DELETE CASCADE;


--
-- Name: corporate_accounts corporate_accounts_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.corporate_accounts
    ADD CONSTRAINT corporate_accounts_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: customer_ledger_payments customer_ledger_payments_ledger_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledger_payments
    ADD CONSTRAINT customer_ledger_payments_ledger_id_fkey FOREIGN KEY (ledger_id) REFERENCES public.customer_ledgers(id) ON DELETE CASCADE;


--
-- Name: customer_ledger_payments customer_ledger_payments_processed_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledger_payments
    ADD CONSTRAINT customer_ledger_payments_processed_by_fkey FOREIGN KEY (processed_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: customer_ledgers customer_ledgers_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledgers
    ADD CONSTRAINT customer_ledgers_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;


--
-- Name: customer_ledgers customer_ledgers_cashier_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledgers
    ADD CONSTRAINT customer_ledgers_cashier_id_fkey FOREIGN KEY (cashier_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: customer_ledgers customer_ledgers_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledgers
    ADD CONSTRAINT customer_ledgers_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: customer_ledgers customer_ledgers_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledgers
    ADD CONSTRAINT customer_ledgers_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: customer_ledgers customer_ledgers_original_transaction_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledgers
    ADD CONSTRAINT customer_ledgers_original_transaction_id_fkey FOREIGN KEY (original_transaction_id) REFERENCES public.customer_ledgers(id) ON DELETE SET NULL;


--
-- Name: customer_ledgers customer_ledgers_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledgers
    ADD CONSTRAINT customer_ledgers_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: customer_ledgers customer_ledgers_void_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.customer_ledgers
    ADD CONSTRAINT customer_ledgers_void_by_fkey FOREIGN KEY (void_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: ekyc_access_events ekyc_access_events_actor_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_access_events
    ADD CONSTRAINT ekyc_access_events_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: ekyc_access_events ekyc_access_events_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_access_events
    ADD CONSTRAINT ekyc_access_events_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.ekyc_verifications(id) ON DELETE CASCADE;


--
-- Name: ekyc_decision_history ekyc_decision_history_actor_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_decision_history
    ADD CONSTRAINT ekyc_decision_history_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: ekyc_decision_history ekyc_decision_history_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_decision_history
    ADD CONSTRAINT ekyc_decision_history_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.ekyc_verifications(id) ON DELETE CASCADE;


--
-- Name: ekyc_idempotency_keys ekyc_idempotency_keys_actor_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_idempotency_keys
    ADD CONSTRAINT ekyc_idempotency_keys_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: ekyc_idempotency_keys ekyc_idempotency_keys_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_idempotency_keys
    ADD CONSTRAINT ekyc_idempotency_keys_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.ekyc_verifications(id) ON DELETE CASCADE;


--
-- Name: ekyc_notes ekyc_notes_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_notes
    ADD CONSTRAINT ekyc_notes_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.ekyc_verifications(id) ON DELETE CASCADE;


--
-- Name: ekyc_notes ekyc_notes_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_notes
    ADD CONSTRAINT ekyc_notes_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: ekyc_sensitive_reveals ekyc_sensitive_reveals_actor_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_sensitive_reveals
    ADD CONSTRAINT ekyc_sensitive_reveals_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.users(id) ON DELETE RESTRICT;


--
-- Name: ekyc_sensitive_reveals ekyc_sensitive_reveals_application_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_sensitive_reveals
    ADD CONSTRAINT ekyc_sensitive_reveals_application_id_fkey FOREIGN KEY (application_id) REFERENCES public.ekyc_verifications(id) ON DELETE CASCADE;


--
-- Name: ekyc_verifications ekyc_verifications_assigned_reviewer_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_verifications
    ADD CONSTRAINT ekyc_verifications_assigned_reviewer_id_fkey FOREIGN KEY (assigned_reviewer_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: ekyc_verifications ekyc_verifications_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_verifications
    ADD CONSTRAINT ekyc_verifications_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: ekyc_verifications ekyc_verifications_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_verifications
    ADD CONSTRAINT ekyc_verifications_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: ekyc_verifications ekyc_verifications_verified_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_verifications
    ADD CONSTRAINT ekyc_verifications_erased_by_fkey FOREIGN KEY (erased_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: ekyc_verifications ekyc_verifications_verified_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ekyc_verifications
    ADD CONSTRAINT ekyc_verifications_verified_by_fkey FOREIGN KEY (verified_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: email_campaigns email_campaigns_cancelled_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_campaigns
    ADD CONSTRAINT email_campaigns_cancelled_by_fkey FOREIGN KEY (cancelled_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: email_campaigns email_campaigns_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_campaigns
    ADD CONSTRAINT email_campaigns_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: email_campaigns email_campaigns_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_campaigns
    ADD CONSTRAINT email_campaigns_promotion_id_fkey FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE RESTRICT;


--
-- Name: email_campaigns email_campaigns_segment_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_campaigns
    ADD CONSTRAINT email_campaigns_segment_id_fkey FOREIGN KEY (segment_id) REFERENCES public.guest_segments(id) ON DELETE RESTRICT;


--
-- Name: email_campaigns email_campaigns_template_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_campaigns
    ADD CONSTRAINT email_campaigns_template_id_fkey FOREIGN KEY (template_id) REFERENCES public.email_templates(id) ON DELETE SET NULL;


--
-- Name: email_deliveries email_deliveries_campaign_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_deliveries
    ADD CONSTRAINT email_deliveries_campaign_id_fkey FOREIGN KEY (campaign_id) REFERENCES public.email_campaigns(id) ON DELETE CASCADE;


--
-- Name: email_deliveries email_deliveries_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_deliveries
    ADD CONSTRAINT email_deliveries_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: email_deliveries email_deliveries_voucher_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_deliveries
    ADD CONSTRAINT email_deliveries_voucher_id_fkey FOREIGN KEY (voucher_id) REFERENCES public.vouchers(id) ON DELETE SET NULL;


--
-- Name: event_line_items event_line_items_event_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.event_line_items
    ADD CONSTRAINT event_line_items_event_id_fkey FOREIGN KEY (event_id) REFERENCES public.hotel_events(id) ON DELETE CASCADE;


--
-- Name: event_tasks event_tasks_assigned_to_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.event_tasks
    ADD CONSTRAINT event_tasks_assigned_to_fkey FOREIGN KEY (assigned_to) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: event_tasks event_tasks_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.event_tasks
    ADD CONSTRAINT event_tasks_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: event_tasks event_tasks_event_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.event_tasks
    ADD CONSTRAINT event_tasks_event_id_fkey FOREIGN KEY (event_id) REFERENCES public.hotel_events(id) ON DELETE CASCADE;


--
-- Name: guest_complimentary_credits fk_guest_credits_room_type; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_complimentary_credits
    ADD CONSTRAINT fk_guest_credits_room_type FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;


--
-- Name: guest_reviews fk_guest_reviews_booking; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_reviews
    ADD CONSTRAINT fk_guest_reviews_booking FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;


--
-- Name: reward_redemptions fk_reward_redemptions_booking; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reward_redemptions
    ADD CONSTRAINT fk_reward_redemptions_booking FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;


--
-- Name: room_changes fk_room_changes_booking; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_changes
    ADD CONSTRAINT fk_room_changes_booking FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: room_changes fk_room_changes_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_changes
    ADD CONSTRAINT fk_room_changes_user FOREIGN KEY (changed_by) REFERENCES public.users(id);


--
-- Name: users fk_users_guest; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT fk_users_guest FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: guest_complimentary_credits guest_complimentary_credits_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_complimentary_credits
    ADD CONSTRAINT guest_complimentary_credits_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: guest_documents guest_documents_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_documents
    ADD CONSTRAINT guest_documents_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: guest_documents guest_documents_verified_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_documents
    ADD CONSTRAINT guest_documents_verified_by_fkey FOREIGN KEY (verified_by) REFERENCES public.users(id);


--
-- Name: guest_notes guest_notes_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_notes
    ADD CONSTRAINT guest_notes_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: guest_notes guest_notes_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_notes
    ADD CONSTRAINT guest_notes_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: guest_portal_sessions guest_portal_sessions_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_portal_sessions
    ADD CONSTRAINT guest_portal_sessions_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: guest_portal_sessions guest_portal_sessions_refresh_session_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_portal_sessions
    ADD CONSTRAINT guest_portal_sessions_refresh_session_id_fkey FOREIGN KEY (refresh_session_id) REFERENCES public.refresh_tokens(id) ON DELETE CASCADE;


--
-- Name: guest_preferences guest_preferences_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_preferences
    ADD CONSTRAINT guest_preferences_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: guest_reviews guest_reviews_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_reviews
    ADD CONSTRAINT guest_reviews_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: guest_reviews guest_reviews_response_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_reviews
    ADD CONSTRAINT guest_reviews_response_by_fkey FOREIGN KEY (response_by) REFERENCES public.users(id);


--
-- Name: guest_service_requests guest_service_requests_assigned_to_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_service_requests
    ADD CONSTRAINT guest_service_requests_assigned_to_fkey FOREIGN KEY (assigned_to) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: guest_service_requests guest_service_requests_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_service_requests
    ADD CONSTRAINT guest_service_requests_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: guest_service_requests guest_service_requests_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_service_requests
    ADD CONSTRAINT guest_service_requests_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: guest_service_requests guest_service_requests_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_service_requests
    ADD CONSTRAINT guest_service_requests_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE SET NULL;


--
-- Name: guests guests_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guests
    ADD CONSTRAINT guests_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: guests guests_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guests
    ADD CONSTRAINT guests_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id);


--
-- Name: guest_segments guest_segments_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_segments
    ADD CONSTRAINT guest_segments_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: guest_segments guest_segments_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.guest_segments
    ADD CONSTRAINT guest_segments_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: hotel_events hotel_events_allotment_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hotel_events
    ADD CONSTRAINT hotel_events_allotment_id_fkey FOREIGN KEY (allotment_id) REFERENCES public.room_allotments(id) ON DELETE SET NULL;


--
-- Name: hotel_events hotel_events_company_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hotel_events
    ADD CONSTRAINT hotel_events_company_id_fkey FOREIGN KEY (company_id) REFERENCES public.companies(id) ON DELETE SET NULL;


--
-- Name: hotel_events hotel_events_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hotel_events
    ADD CONSTRAINT hotel_events_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: hotel_events hotel_events_ledger_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hotel_events
    ADD CONSTRAINT hotel_events_ledger_id_fkey FOREIGN KEY (ledger_id) REFERENCES public.customer_ledgers(id) ON DELETE SET NULL;


--
-- Name: hotel_events hotel_events_venue_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.hotel_events
    ADD CONSTRAINT hotel_events_venue_id_fkey FOREIGN KEY (venue_id) REFERENCES public.event_venues(id) ON DELETE RESTRICT;


--
-- Name: housekeeping_tasks housekeeping_tasks_assigned_to_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.housekeeping_tasks
    ADD CONSTRAINT housekeeping_tasks_assigned_to_fkey FOREIGN KEY (assigned_to) REFERENCES public.users(id);


--
-- Name: housekeeping_tasks housekeeping_tasks_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.housekeeping_tasks
    ADD CONSTRAINT housekeeping_tasks_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: housekeeping_tasks housekeeping_tasks_inspected_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.housekeeping_tasks
    ADD CONSTRAINT housekeeping_tasks_inspected_by_fkey FOREIGN KEY (inspected_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: housekeeping_tasks housekeeping_tasks_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.housekeeping_tasks
    ADD CONSTRAINT housekeeping_tasks_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE CASCADE;


--
-- Name: ical_external_events ical_external_events_conflict_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ical_external_events
    ADD CONSTRAINT ical_external_events_conflict_booking_id_fkey FOREIGN KEY (conflict_booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;


--
-- Name: ical_external_events ical_external_events_feed_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ical_external_events
    ADD CONSTRAINT ical_external_events_feed_id_fkey FOREIGN KEY (feed_id) REFERENCES public.ical_feeds(id) ON DELETE CASCADE;


--
-- Name: ical_feeds ical_feeds_channel_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ical_feeds
    ADD CONSTRAINT ical_feeds_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES public.booking_channels(id) ON DELETE SET NULL;


--
-- Name: ical_feeds ical_feeds_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ical_feeds
    ADD CONSTRAINT ical_feeds_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE CASCADE;


--
-- Name: ical_feeds ical_feeds_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.ical_feeds
    ADD CONSTRAINT ical_feeds_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;


--
-- Name: invoices invoices_bill_to_corporate_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_bill_to_corporate_id_fkey FOREIGN KEY (bill_to_corporate_id) REFERENCES public.corporate_accounts(id);


--
-- Name: invoices invoices_bill_to_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_bill_to_guest_id_fkey FOREIGN KEY (bill_to_guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: invoices invoices_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: invoices invoices_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.invoices
    ADD CONSTRAINT invoices_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: lost_and_found_items lost_and_found_items_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lost_and_found_items
    ADD CONSTRAINT lost_and_found_items_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;


--
-- Name: lost_and_found_items lost_and_found_items_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lost_and_found_items
    ADD CONSTRAINT lost_and_found_items_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: lost_and_found_items lost_and_found_items_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lost_and_found_items
    ADD CONSTRAINT lost_and_found_items_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE SET NULL;


--
-- Name: loyalty_accounts loyalty_accounts_current_tier_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_accounts
    ADD CONSTRAINT loyalty_accounts_current_tier_id_fkey FOREIGN KEY (current_tier_id) REFERENCES public.loyalty_tiers(id);


--
-- Name: loyalty_accounts loyalty_accounts_member_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_accounts
    ADD CONSTRAINT loyalty_accounts_member_id_fkey FOREIGN KEY (member_id) REFERENCES public.loyalty_members(id) ON DELETE CASCADE;


--
-- Name: loyalty_members loyalty_members_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_members
    ADD CONSTRAINT loyalty_members_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: loyalty_memberships loyalty_memberships_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_memberships
    ADD CONSTRAINT loyalty_memberships_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: loyalty_memberships loyalty_memberships_program_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_memberships
    ADD CONSTRAINT loyalty_memberships_program_id_fkey FOREIGN KEY (program_id) REFERENCES public.loyalty_programs(id) ON DELETE CASCADE;


--
-- Name: loyalty_memberships loyalty_memberships_tier_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_memberships
    ADD CONSTRAINT loyalty_memberships_tier_id_fkey FOREIGN KEY (tier_id) REFERENCES public.loyalty_tiers(id);


--
-- Name: loyalty_redemptions loyalty_redemptions_member_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_redemptions
    ADD CONSTRAINT loyalty_redemptions_member_id_fkey FOREIGN KEY (member_id) REFERENCES public.loyalty_members(id) ON DELETE CASCADE;


--
-- Name: loyalty_redemptions loyalty_redemptions_reviewed_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_redemptions
    ADD CONSTRAINT loyalty_redemptions_reviewed_by_fkey FOREIGN KEY (reviewed_by) REFERENCES public.users(id);


--
-- Name: loyalty_redemptions loyalty_redemptions_reward_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_redemptions
    ADD CONSTRAINT loyalty_redemptions_reward_id_fkey FOREIGN KEY (reward_id) REFERENCES public.loyalty_rewards(id);


--
-- Name: loyalty_redemptions loyalty_redemptions_transaction_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_redemptions
    ADD CONSTRAINT loyalty_redemptions_transaction_id_fkey FOREIGN KEY (transaction_id) REFERENCES public.loyalty_transactions(id);


--
-- Name: loyalty_rewards loyalty_rewards_minimum_tier_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_rewards
    ADD CONSTRAINT loyalty_rewards_minimum_tier_id_fkey FOREIGN KEY (minimum_tier_id) REFERENCES public.loyalty_tiers(id);


--
-- Name: loyalty_tiers loyalty_tiers_program_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_tiers
    ADD CONSTRAINT loyalty_tiers_program_id_fkey FOREIGN KEY (program_id) REFERENCES public.loyalty_programs(id) ON DELETE CASCADE;


--
-- Name: loyalty_transactions loyalty_transactions_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_transactions
    ADD CONSTRAINT loyalty_transactions_account_id_fkey FOREIGN KEY (account_id) REFERENCES public.loyalty_accounts(id) ON DELETE CASCADE;


--
-- Name: loyalty_transactions loyalty_transactions_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_transactions
    ADD CONSTRAINT loyalty_transactions_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id);


--
-- Name: loyalty_transactions loyalty_transactions_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_transactions
    ADD CONSTRAINT loyalty_transactions_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;


--
-- Name: loyalty_transactions loyalty_transactions_invoice_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_transactions
    ADD CONSTRAINT loyalty_transactions_invoice_id_fkey FOREIGN KEY (invoice_id) REFERENCES public.invoices(id) ON DELETE SET NULL;


--
-- Name: loyalty_transactions loyalty_transactions_member_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_transactions
    ADD CONSTRAINT loyalty_transactions_member_id_fkey FOREIGN KEY (member_id) REFERENCES public.loyalty_members(id) ON DELETE CASCADE;


--
-- Name: loyalty_transactions loyalty_transactions_payment_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_transactions
    ADD CONSTRAINT loyalty_transactions_payment_id_fkey FOREIGN KEY (payment_id) REFERENCES public.payments(id) ON DELETE SET NULL;


--
-- Name: loyalty_transactions loyalty_transactions_related_transaction_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.loyalty_transactions
    ADD CONSTRAINT loyalty_transactions_related_transaction_id_fkey FOREIGN KEY (related_transaction_id) REFERENCES public.loyalty_transactions(id);


--
-- Name: maintenance_tickets maintenance_tickets_assigned_to_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.maintenance_tickets
    ADD CONSTRAINT maintenance_tickets_assigned_to_fkey FOREIGN KEY (assigned_to) REFERENCES public.users(id);


--
-- Name: maintenance_tickets maintenance_tickets_reported_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.maintenance_tickets
    ADD CONSTRAINT maintenance_tickets_reported_by_fkey FOREIGN KEY (reported_by) REFERENCES public.users(id);


--
-- Name: maintenance_tickets maintenance_tickets_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.maintenance_tickets
    ADD CONSTRAINT maintenance_tickets_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE SET NULL;


--
-- Name: night_audit_details night_audit_details_audit_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.night_audit_details
    ADD CONSTRAINT night_audit_details_audit_run_id_fkey FOREIGN KEY (audit_run_id) REFERENCES public.night_audit_runs(id) ON DELETE CASCADE;


--
-- Name: night_audit_posted_nights night_audit_posted_nights_audit_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.night_audit_posted_nights
    ADD CONSTRAINT night_audit_posted_nights_audit_run_id_fkey FOREIGN KEY (audit_run_id) REFERENCES public.night_audit_runs(id) ON DELETE SET NULL;


--
-- Name: night_audit_posted_nights night_audit_posted_nights_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.night_audit_posted_nights
    ADD CONSTRAINT night_audit_posted_nights_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: night_audit_runs night_audit_runs_run_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.night_audit_runs
    ADD CONSTRAINT night_audit_runs_run_by_fkey FOREIGN KEY (run_by) REFERENCES public.users(id);


--
-- Name: notification_consent_events notification_consent_events_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notification_consent_events
    ADD CONSTRAINT notification_consent_events_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: notification_consent_events notification_consent_events_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notification_consent_events
    ADD CONSTRAINT notification_consent_events_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: notification_subscriptions notification_subscriptions_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notification_subscriptions
    ADD CONSTRAINT notification_subscriptions_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: number_sequence_counters number_sequence_counters_seq_code_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.number_sequence_counters
    ADD CONSTRAINT number_sequence_counters_seq_code_fkey FOREIGN KEY (seq_code) REFERENCES public.number_sequences(seq_code) ON DELETE RESTRICT;


--
-- Name: number_sequences number_sequences_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.number_sequences
    ADD CONSTRAINT number_sequences_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: online_inventory_allocations online_inventory_allocations_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.online_inventory_allocations
    ADD CONSTRAINT online_inventory_allocations_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;


--
-- Name: online_inventory_allocations online_inventory_allocations_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.online_inventory_allocations
    ADD CONSTRAINT online_inventory_allocations_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: passkey_challenges passkey_challenges_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.passkey_challenges
    ADD CONSTRAINT passkey_challenges_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: passkeys passkeys_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.passkeys
    ADD CONSTRAINT passkeys_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: payment_receipt_requests payment_receipt_requests_payment_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_receipt_requests
    ADD CONSTRAINT payment_receipt_requests_payment_id_fkey FOREIGN KEY (payment_id) REFERENCES public.payments(id) ON DELETE CASCADE;


--
-- Name: payment_receipt_requests payment_receipt_requests_requested_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_receipt_requests
    ADD CONSTRAINT payment_receipt_requests_requested_by_fkey FOREIGN KEY (requested_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: payment_retry_capabilities payment_retry_capabilities_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_retry_capabilities
    ADD CONSTRAINT payment_retry_capabilities_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: payment_retry_capabilities payment_retry_capabilities_payment_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_retry_capabilities
    ADD CONSTRAINT payment_retry_capabilities_payment_id_fkey FOREIGN KEY (payment_id) REFERENCES public.payments(id) ON DELETE SET NULL;


--
-- Name: payment_retry_capabilities payment_retry_capabilities_replacement_payment_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payment_retry_capabilities
    ADD CONSTRAINT payment_retry_capabilities_replacement_payment_id_fkey FOREIGN KEY (replacement_payment_id) REFERENCES public.payments(id) ON DELETE SET NULL;


--
-- Name: payments payments_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payments
    ADD CONSTRAINT payments_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: payments payments_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payments
    ADD CONSTRAINT payments_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: payments payments_processed_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payments
    ADD CONSTRAINT payments_processed_by_fkey FOREIGN KEY (processed_by) REFERENCES public.users(id);


--
-- Name: payments payments_voided_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.payments
    ADD CONSTRAINT payments_voided_by_fkey FOREIGN KEY (voided_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: points_transactions points_transactions_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.points_transactions
    ADD CONSTRAINT points_transactions_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: points_transactions points_transactions_membership_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.points_transactions
    ADD CONSTRAINT points_transactions_membership_id_fkey FOREIGN KEY (membership_id) REFERENCES public.loyalty_memberships(id) ON DELETE CASCADE;


--
-- Name: promotion_channels promotion_channels_booking_channel_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_channels
    ADD CONSTRAINT promotion_channels_booking_channel_id_fkey FOREIGN KEY (booking_channel_id) REFERENCES public.booking_channels(id) ON DELETE RESTRICT;


--
-- Name: promotion_channels promotion_channels_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_channels
    ADD CONSTRAINT promotion_channels_promotion_id_fkey FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;


--
-- Name: promotion_exclusions promotion_exclusions_excluded_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_exclusions
    ADD CONSTRAINT promotion_exclusions_excluded_promotion_id_fkey FOREIGN KEY (excluded_promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;


--
-- Name: promotion_exclusions promotion_exclusions_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_exclusions
    ADD CONSTRAINT promotion_exclusions_promotion_id_fkey FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;


--
-- Name: promotion_loyalty_tiers promotion_loyalty_tiers_loyalty_tier_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_loyalty_tiers
    ADD CONSTRAINT promotion_loyalty_tiers_loyalty_tier_id_fkey FOREIGN KEY (loyalty_tier_id) REFERENCES public.loyalty_tiers(id) ON DELETE RESTRICT;


--
-- Name: promotion_loyalty_tiers promotion_loyalty_tiers_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_loyalty_tiers
    ADD CONSTRAINT promotion_loyalty_tiers_promotion_id_fkey FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;


--
-- Name: promotion_rate_plans promotion_rate_plans_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_rate_plans
    ADD CONSTRAINT promotion_rate_plans_promotion_id_fkey FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;


--
-- Name: promotion_rate_plans promotion_rate_plans_rate_plan_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_rate_plans
    ADD CONSTRAINT promotion_rate_plans_rate_plan_id_fkey FOREIGN KEY (rate_plan_id) REFERENCES public.rate_plans(id) ON DELETE CASCADE;


--
-- Name: promotion_room_types promotion_room_types_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_room_types
    ADD CONSTRAINT promotion_room_types_promotion_id_fkey FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;


--
-- Name: promotion_room_types promotion_room_types_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotion_room_types
    ADD CONSTRAINT promotion_room_types_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE RESTRICT;


--
-- Name: promotions promotions_cloned_from_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotions
    ADD CONSTRAINT promotions_cloned_from_id_fkey FOREIGN KEY (cloned_from_id) REFERENCES public.promotions(id) ON DELETE SET NULL;


--
-- Name: promotions promotions_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotions
    ADD CONSTRAINT promotions_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: promotions promotions_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.promotions
    ADD CONSTRAINT promotions_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: rate_plan_restrictions rate_plan_restrictions_rate_plan_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_plan_restrictions
    ADD CONSTRAINT rate_plan_restrictions_rate_plan_id_fkey FOREIGN KEY (rate_plan_id) REFERENCES public.rate_plans(id) ON DELETE CASCADE;


--
-- Name: rate_plans rate_plans_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rate_plans
    ADD CONSTRAINT rate_plans_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: refresh_token_history refresh_token_history_session_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_token_history
    ADD CONSTRAINT refresh_token_history_session_id_fkey FOREIGN KEY (session_id) REFERENCES public.refresh_tokens(id) ON DELETE CASCADE;


--
-- Name: refresh_token_history refresh_token_history_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_token_history
    ADD CONSTRAINT refresh_token_history_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: refresh_tokens refresh_tokens_revoked_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_tokens
    ADD CONSTRAINT refresh_tokens_revoked_by_fkey FOREIGN KEY (revoked_by) REFERENCES public.users(id);


--
-- Name: refresh_tokens refresh_tokens_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_tokens
    ADD CONSTRAINT refresh_tokens_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: reward_catalog reward_catalog_program_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reward_catalog
    ADD CONSTRAINT reward_catalog_program_id_fkey FOREIGN KEY (program_id) REFERENCES public.loyalty_programs(id) ON DELETE CASCADE;


--
-- Name: reward_redemptions reward_redemptions_membership_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reward_redemptions
    ADD CONSTRAINT reward_redemptions_membership_id_fkey FOREIGN KEY (membership_id) REFERENCES public.loyalty_memberships(id) ON DELETE CASCADE;


--
-- Name: reward_redemptions reward_redemptions_reward_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.reward_redemptions
    ADD CONSTRAINT reward_redemptions_reward_id_fkey FOREIGN KEY (reward_id) REFERENCES public.reward_catalog(id);


--
-- Name: role_permissions role_permissions_permission_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.role_permissions
    ADD CONSTRAINT role_permissions_permission_id_fkey FOREIGN KEY (permission_id) REFERENCES public.permissions(id) ON DELETE CASCADE;


--
-- Name: role_permissions role_permissions_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.role_permissions
    ADD CONSTRAINT role_permissions_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.roles(id) ON DELETE CASCADE;


--
-- Name: room_allotments room_allotments_company_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_allotments
    ADD CONSTRAINT room_allotments_company_id_fkey FOREIGN KEY (company_id) REFERENCES public.companies(id) ON DELETE SET NULL;


--
-- Name: room_allotments room_allotments_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_allotments
    ADD CONSTRAINT room_allotments_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;


--
-- Name: room_amenities room_amenities_amenity_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_amenities
    ADD CONSTRAINT room_amenities_amenity_id_fkey FOREIGN KEY (amenity_id) REFERENCES public.amenities(id) ON DELETE CASCADE;


--
-- Name: room_amenities room_amenities_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_amenities
    ADD CONSTRAINT room_amenities_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE CASCADE;


--
-- Name: room_blocks room_blocks_maintenance_ticket_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_blocks
    ADD CONSTRAINT room_blocks_maintenance_ticket_id_fkey FOREIGN KEY (maintenance_ticket_id) REFERENCES public.maintenance_tickets(id) ON DELETE SET NULL;


--
-- Name: room_blocks room_blocks_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_blocks
    ADD CONSTRAINT room_blocks_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE CASCADE;


--
-- Name: room_changes room_changes_from_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_changes
    ADD CONSTRAINT room_changes_from_room_id_fkey FOREIGN KEY (from_room_id) REFERENCES public.rooms(id);


--
-- Name: room_changes room_changes_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_changes
    ADD CONSTRAINT room_changes_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: room_changes room_changes_to_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_changes
    ADD CONSTRAINT room_changes_to_room_id_fkey FOREIGN KEY (to_room_id) REFERENCES public.rooms(id);


--
-- Name: room_events room_events_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_events
    ADD CONSTRAINT room_events_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: room_events room_events_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_events
    ADD CONSTRAINT room_events_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE CASCADE;


--
-- Name: room_history room_history_changed_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_history
    ADD CONSTRAINT room_history_changed_by_fkey FOREIGN KEY (changed_by) REFERENCES public.users(id);


--
-- Name: room_history room_history_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_history
    ADD CONSTRAINT room_history_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE CASCADE;


--
-- Name: room_rates room_rates_rate_plan_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_rates
    ADD CONSTRAINT room_rates_rate_plan_id_fkey FOREIGN KEY (rate_plan_id) REFERENCES public.rate_plans(id) ON DELETE CASCADE;


--
-- Name: room_rates room_rates_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_rates
    ADD CONSTRAINT room_rates_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;


--
-- Name: room_status_change_log room_status_change_log_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_status_change_log
    ADD CONSTRAINT room_status_change_log_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id);


--
-- Name: room_type_amenities room_type_amenities_amenity_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_type_amenities
    ADD CONSTRAINT room_type_amenities_amenity_id_fkey FOREIGN KEY (amenity_id) REFERENCES public.amenities(id) ON DELETE CASCADE;


--
-- Name: room_type_amenities room_type_amenities_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.room_type_amenities
    ADD CONSTRAINT room_type_amenities_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id) ON DELETE CASCADE;


--
-- Name: rooms rooms_connecting_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rooms
    ADD CONSTRAINT rooms_connecting_room_id_fkey FOREIGN KEY (connecting_room_id) REFERENCES public.rooms(id);


--
-- Name: rooms rooms_inspected_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rooms
    ADD CONSTRAINT rooms_inspected_by_fkey FOREIGN KEY (inspected_by) REFERENCES public.users(id);


--
-- Name: rooms rooms_room_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.rooms
    ADD CONSTRAINT rooms_room_type_id_fkey FOREIGN KEY (room_type_id) REFERENCES public.room_types(id);


--
-- Name: self_checkin_events self_checkin_events_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.self_checkin_events
    ADD CONSTRAINT self_checkin_events_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


--
-- Name: self_checkin_events self_checkin_events_ekyc_verification_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.self_checkin_events
    ADD CONSTRAINT self_checkin_events_ekyc_verification_id_fkey FOREIGN KEY (ekyc_verification_id) REFERENCES public.ekyc_verifications(id) ON DELETE SET NULL;


--
-- Name: seasonal_theme_schedules seasonal_theme_schedules_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.seasonal_theme_schedules
    ADD CONSTRAINT seasonal_theme_schedules_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: self_checkin_events self_checkin_events_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.self_checkin_events
    ADD CONSTRAINT self_checkin_events_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: self_checkin_events self_checkin_events_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.self_checkin_events
    ADD CONSTRAINT self_checkin_events_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: sms_deliveries sms_deliveries_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sms_deliveries
    ADD CONSTRAINT sms_deliveries_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;


--
-- Name: sms_deliveries sms_deliveries_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sms_deliveries
    ADD CONSTRAINT sms_deliveries_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: support_action_idempotency_keys support_action_idempotency_keys_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_action_idempotency_keys
    ADD CONSTRAINT support_action_idempotency_keys_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: support_action_idempotency_keys support_action_idempotency_keys_conversation_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_action_idempotency_keys
    ADD CONSTRAINT support_action_idempotency_keys_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.support_conversations(id) ON DELETE CASCADE;


--
-- Name: support_conversations support_conversations_assigned_to_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_conversations
    ADD CONSTRAINT support_conversations_assigned_to_user_id_fkey FOREIGN KEY (assigned_to_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: support_conversations support_conversations_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_conversations
    ADD CONSTRAINT support_conversations_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE SET NULL;


--
-- Name: support_conversations support_conversations_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_conversations
    ADD CONSTRAINT support_conversations_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE RESTRICT;


--
-- Name: support_events support_events_actor_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_events
    ADD CONSTRAINT support_events_actor_guest_id_fkey FOREIGN KEY (actor_guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: support_events support_events_actor_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_events
    ADD CONSTRAINT support_events_actor_user_id_fkey FOREIGN KEY (actor_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: support_events support_events_conversation_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_events
    ADD CONSTRAINT support_events_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.support_conversations(id) ON DELETE CASCADE;


--
-- Name: support_guest_request_idempotency_keys support_guest_request_idempotency_keys_conversation_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_guest_request_idempotency_keys
    ADD CONSTRAINT support_guest_request_idempotency_keys_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.support_conversations(id) ON DELETE CASCADE;


--
-- Name: support_guest_request_idempotency_keys support_guest_request_idempotency_keys_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_guest_request_idempotency_keys
    ADD CONSTRAINT support_guest_request_idempotency_keys_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: support_messages support_messages_author_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_messages
    ADD CONSTRAINT support_messages_author_guest_id_fkey FOREIGN KEY (author_guest_id) REFERENCES public.guests(id) ON DELETE SET NULL;


--
-- Name: support_messages support_messages_author_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_messages
    ADD CONSTRAINT support_messages_author_user_id_fkey FOREIGN KEY (author_user_id) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: support_messages support_messages_conversation_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.support_messages
    ADD CONSTRAINT support_messages_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.support_conversations(id) ON DELETE CASCADE;


--
-- Name: system_settings system_settings_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.system_settings
    ADD CONSTRAINT system_settings_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id);


--
-- Name: tax_rate_schedules tax_rate_schedules_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tax_rate_schedules
    ADD CONSTRAINT tax_rate_schedules_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: tax_rate_schedules tax_rate_schedules_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.tax_rate_schedules
    ADD CONSTRAINT tax_rate_schedules_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: team_members team_members_added_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.team_members
    ADD CONSTRAINT team_members_added_by_fkey FOREIGN KEY (added_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: team_members team_members_team_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.team_members
    ADD CONSTRAINT team_members_team_id_fkey FOREIGN KEY (team_id) REFERENCES public.teams(id) ON DELETE CASCADE;


--
-- Name: team_members team_members_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.team_members
    ADD CONSTRAINT team_members_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: team_roles team_roles_granted_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.team_roles
    ADD CONSTRAINT team_roles_granted_by_fkey FOREIGN KEY (granted_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: team_roles team_roles_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.team_roles
    ADD CONSTRAINT team_roles_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.roles(id) ON DELETE CASCADE;


--
-- Name: team_roles team_roles_team_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.team_roles
    ADD CONSTRAINT team_roles_team_id_fkey FOREIGN KEY (team_id) REFERENCES public.teams(id) ON DELETE CASCADE;


--
-- Name: teams teams_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.teams
    ADD CONSTRAINT teams_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: teams teams_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.teams
    ADD CONSTRAINT teams_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: two_factor_challenges two_factor_challenges_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.two_factor_challenges
    ADD CONSTRAINT two_factor_challenges_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_guests user_guests_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_guests
    ADD CONSTRAINT user_guests_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE CASCADE;


--
-- Name: user_guests user_guests_linked_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_guests
    ADD CONSTRAINT user_guests_linked_by_fkey FOREIGN KEY (linked_by) REFERENCES public.users(id);


--
-- Name: user_guests user_guests_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_guests
    ADD CONSTRAINT user_guests_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_permissions user_permissions_assigned_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_permissions
    ADD CONSTRAINT user_permissions_assigned_by_fkey FOREIGN KEY (assigned_by) REFERENCES public.users(id);


--
-- Name: user_permissions user_permissions_permission_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_permissions
    ADD CONSTRAINT user_permissions_permission_id_fkey FOREIGN KEY (permission_id) REFERENCES public.permissions(id) ON DELETE CASCADE;


--
-- Name: user_permissions user_permissions_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_permissions
    ADD CONSTRAINT user_permissions_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_roles user_roles_assigned_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_roles
    ADD CONSTRAINT user_roles_assigned_by_fkey FOREIGN KEY (assigned_by) REFERENCES public.users(id);


--
-- Name: user_roles user_roles_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_roles
    ADD CONSTRAINT user_roles_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.roles(id) ON DELETE CASCADE;


--
-- Name: user_roles user_roles_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_roles
    ADD CONSTRAINT user_roles_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_sessions user_sessions_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_sessions
    ADD CONSTRAINT user_sessions_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: users users_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id);


--
-- Name: users users_updated_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id);


--
-- Name: utility_bill_meters utility_bill_meters_bill_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_bill_meters
    ADD CONSTRAINT utility_bill_meters_bill_id_fkey FOREIGN KEY (bill_id) REFERENCES public.utility_bills(id) ON DELETE CASCADE;


--
-- Name: utility_bill_meters utility_bill_meters_meter_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_bill_meters
    ADD CONSTRAINT utility_bill_meters_meter_id_fkey FOREIGN KEY (meter_id) REFERENCES public.utility_meters(id) ON DELETE CASCADE;


--
-- Name: utility_meter_readings utility_meter_readings_anomaly_acknowledged_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_meter_readings
    ADD CONSTRAINT utility_meter_readings_anomaly_acknowledged_by_fkey FOREIGN KEY (anomaly_acknowledged_by) REFERENCES public.users(id);


--
-- Name: utility_meter_readings utility_meter_readings_meter_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_meter_readings
    ADD CONSTRAINT utility_meter_readings_meter_id_fkey FOREIGN KEY (meter_id) REFERENCES public.utility_meters(id) ON DELETE CASCADE;


--
-- Name: utility_meter_readings utility_meter_readings_recorded_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_meter_readings
    ADD CONSTRAINT utility_meter_readings_recorded_by_fkey FOREIGN KEY (recorded_by) REFERENCES public.users(id);


--
-- Name: utility_meters utility_meters_room_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_meters
    ADD CONSTRAINT utility_meters_room_id_fkey FOREIGN KEY (room_id) REFERENCES public.rooms(id) ON DELETE SET NULL;


--
-- Name: utility_meters utility_meters_tariff_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.utility_meters
    ADD CONSTRAINT utility_meters_tariff_id_fkey FOREIGN KEY (tariff_id) REFERENCES public.utility_tariffs(id) ON DELETE SET NULL;


--
-- Name: voucher_batches voucher_batches_created_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_batches
    ADD CONSTRAINT voucher_batches_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: voucher_batches voucher_batches_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_batches
    ADD CONSTRAINT voucher_batches_promotion_id_fkey FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE CASCADE;


--
-- Name: voucher_redemption_allocations voucher_redemption_allocations_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemption_allocations
    ADD CONSTRAINT voucher_redemption_allocations_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE RESTRICT;


--
-- Name: voucher_redemption_allocations voucher_redemption_allocations_redemption_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemption_allocations
    ADD CONSTRAINT voucher_redemption_allocations_redemption_id_fkey FOREIGN KEY (redemption_id) REFERENCES public.voucher_redemptions(id) ON DELETE CASCADE;


--
-- Name: voucher_redemptions voucher_redemptions_applied_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemptions
    ADD CONSTRAINT voucher_redemptions_applied_by_fkey FOREIGN KEY (applied_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: voucher_redemptions voucher_redemptions_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemptions
    ADD CONSTRAINT voucher_redemptions_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE RESTRICT;


--
-- Name: voucher_redemptions voucher_redemptions_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemptions
    ADD CONSTRAINT voucher_redemptions_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE RESTRICT;


--
-- Name: voucher_redemptions voucher_redemptions_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemptions
    ADD CONSTRAINT voucher_redemptions_promotion_id_fkey FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE RESTRICT;


--
-- Name: voucher_redemptions voucher_redemptions_reversed_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemptions
    ADD CONSTRAINT voucher_redemptions_reversed_by_fkey FOREIGN KEY (reversed_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: voucher_redemptions voucher_redemptions_voucher_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.voucher_redemptions
    ADD CONSTRAINT voucher_redemptions_voucher_id_fkey FOREIGN KEY (voucher_id) REFERENCES public.vouchers(id) ON DELETE RESTRICT;


--
-- Name: vouchers vouchers_batch_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vouchers
    ADD CONSTRAINT vouchers_batch_id_fkey FOREIGN KEY (batch_id) REFERENCES public.voucher_batches(id) ON DELETE SET NULL;


--
-- Name: vouchers vouchers_guest_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vouchers
    ADD CONSTRAINT vouchers_guest_id_fkey FOREIGN KEY (guest_id) REFERENCES public.guests(id) ON DELETE RESTRICT;


--
-- Name: vouchers vouchers_issued_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vouchers
    ADD CONSTRAINT vouchers_issued_by_fkey FOREIGN KEY (issued_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: vouchers vouchers_promotion_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vouchers
    ADD CONSTRAINT vouchers_promotion_id_fkey FOREIGN KEY (promotion_id) REFERENCES public.promotions(id) ON DELETE RESTRICT;


--
-- Name: vouchers vouchers_revoked_by_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.vouchers
    ADD CONSTRAINT vouchers_revoked_by_fkey FOREIGN KEY (revoked_by) REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: wakeup_calls wakeup_calls_booking_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wakeup_calls
    ADD CONSTRAINT wakeup_calls_booking_id_fkey FOREIGN KEY (booking_id) REFERENCES public.bookings(id) ON DELETE CASCADE;


-- The partition function is defined above. Pre-create this month plus the next 11,
-- then give each new partition its TRUNCATE guard.
DO $$
DECLARE
    base_month date := date_trunc('month', CURRENT_DATE)::date;
    offset_month integer;
BEGIN
    FOR offset_month IN 0..11 LOOP
        PERFORM public.ensure_audit_logs_partition(
            (base_month + make_interval(months => offset_month))::date
        );
    END LOOP;
    PERFORM public.ensure_audit_logs_truncate_guards();
END;
$$;

CREATE TABLE public.hotel_schema_revisions (
    generation integer NOT NULL CHECK (generation > 0),
    version integer NOT NULL CHECK (version > 0),
    name text NOT NULL,
    checksum text NOT NULL,
    applied_at timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP,
    app_build text,
    PRIMARY KEY (generation, version)
);

-- One row per background-loop iteration, written by the schedulers spawned in
-- main.rs. `status` is 'ok' or 'error'; `detail` carries per-tick counters
-- (e.g. rows processed) and `error` the last failure message. This is a
-- heartbeat log, not a job queue: loops write it best-effort so a monitoring
-- surface can answer "is the loop alive, and did it last succeed?".
CREATE TABLE public.job_runs (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    job_name character varying(100) NOT NULL,
    status character varying(20) NOT NULL,
    detail jsonb,
    error text,
    duration_ms integer,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT job_runs_duration_non_negative CHECK ((duration_ms >= 0)),
    CONSTRAINT job_runs_status_check CHECK (((status)::text = ANY (ARRAY[('ok'::character varying)::text, ('error'::character varying)::text])))
);

CREATE INDEX idx_job_runs_job_created ON public.job_runs USING btree (job_name, created_at DESC);
CREATE INDEX idx_job_runs_created ON public.job_runs USING btree (created_at DESC);

-- Staff-facing alerts (distinct from the guest email pipeline in
-- email_deliveries): one shared row per event, addressed to a permission name
-- rather than enumerated users, with per-user read state tracked separately.
-- Producers today: background-job failures via core::job_runs.
CREATE TABLE public.staff_notifications (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    audience_permission character varying(100) NOT NULL,
    kind character varying(50) NOT NULL,
    subject character varying(200),
    title character varying(300) NOT NULL,
    body text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

CREATE INDEX idx_staff_notifications_audience ON public.staff_notifications
    USING btree (audience_permission, created_at DESC);
CREATE INDEX idx_staff_notifications_kind_subject ON public.staff_notifications
    USING btree (kind, subject, created_at DESC);

CREATE TABLE public.staff_notification_reads (
    notification_id bigint NOT NULL REFERENCES public.staff_notifications(id) ON DELETE CASCADE,
    user_id bigint NOT NULL REFERENCES public.users(id) ON DELETE CASCADE,
    read_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    PRIMARY KEY (notification_id, user_id)
);

-- One guest booking that holds several rooms. Each room stays an ordinary
-- `bookings` row (room status, night audit, folio and the same-room overlap
-- constraint keep working per room); `bookings.booking_group_id` ties them to
-- this parent, which carries the shared payment state, the group-level
-- totals and the shared unpaid-hold expiry. Each member booking persists its
-- own allocated discount/credit/tax, so a single-room cancel or refund never
-- recomputes the group. Totals here are the sum over non-voided members.
CREATE TABLE public.booking_groups (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    uuid uuid DEFAULT public.gen_uuidv7() NOT NULL UNIQUE,
    group_number character varying(50) NOT NULL UNIQUE,
    guest_id bigint NOT NULL REFERENCES public.guests(id) ON DELETE CASCADE,
    check_in_date date NOT NULL,
    check_out_date date NOT NULL,
    source character varying(50) DEFAULT 'website'::character varying NOT NULL,
    status character varying(30) DEFAULT 'active'::character varying NOT NULL,
    payment_status character varying(30) DEFAULT 'unpaid'::character varying NOT NULL,
    payment_method character varying(100),
    room_count integer DEFAULT 0 NOT NULL,
    subtotal numeric(12,2) DEFAULT 0 NOT NULL,
    discount_amount numeric(12,2) DEFAULT 0 NOT NULL,
    tax_amount numeric(12,2) DEFAULT 0 NOT NULL,
    tourism_tax_amount numeric(12,2) DEFAULT 0 NOT NULL,
    total_amount numeric(12,2) DEFAULT 0 NOT NULL,
    currency character varying(3) DEFAULT public.hotel_currency() NOT NULL,
    voucher_id bigint REFERENCES public.vouchers(id) ON DELETE SET NULL,
    hold_expires_at timestamp with time zone,
    portal_request_id character varying(128),
    created_by bigint REFERENCES public.users(id) ON DELETE SET NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT booking_groups_dates_check CHECK ((check_out_date > check_in_date)),
    CONSTRAINT booking_groups_room_count_check CHECK ((room_count >= 0)),
    CONSTRAINT booking_groups_status_check CHECK (((status)::text = ANY ((ARRAY['active'::character varying, 'voided'::character varying])::text[]))),
    CONSTRAINT booking_groups_payment_status_check CHECK (((payment_status)::text = ANY ((ARRAY['unpaid'::character varying, 'unpaid_deposit'::character varying, 'paid_rate'::character varying, 'partial'::character varying, 'paid'::character varying, 'refunded'::character varying, 'void'::character varying])::text[])))
);

CREATE INDEX idx_booking_groups_guest ON public.booking_groups USING btree (guest_id, created_at DESC);
CREATE INDEX idx_booking_groups_hold_expiry ON public.booking_groups USING btree (hold_expires_at)
    WHERE ((hold_expires_at IS NOT NULL) AND ((status)::text = 'active'::text));
CREATE UNIQUE INDEX uq_booking_groups_portal_request ON public.booking_groups USING btree (guest_id, portal_request_id)
    WHERE (portal_request_id IS NOT NULL);
CREATE INDEX idx_booking_groups_portal_request_id ON public.booking_groups USING btree (portal_request_id)
    WHERE (portal_request_id IS NOT NULL);

ALTER TABLE ONLY public.bookings
    ADD CONSTRAINT bookings_booking_group_id_fkey FOREIGN KEY (booking_group_id)
    REFERENCES public.booking_groups(id) ON DELETE SET NULL;
CREATE INDEX idx_bookings_booking_group ON public.bookings USING btree (booking_group_id)
    WHERE (booking_group_id IS NOT NULL);
COMMENT ON COLUMN public.bookings.booking_group_id IS 'Parent multi-room booking group; NULL for a standalone single-room booking.';

-- Restricted runtime capabilities. Table allowlist mirrors data_transfer/service.rs.
-- No general SQL, ownership, or role switching is exposed to the runtime.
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

-- Keep the runtime capability aligned with the current partition upkeep
-- algorithm. The definer owns the required DDL rights; the application role
-- receives EXECUTE only through the deployment grant.
CREATE OR REPLACE FUNCTION public.maintain_audit_partition(p_month date)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
SET TimeZone = 'UTC'
AS $function$
DECLARE
    start_date date := date_trunc('month', p_month)::date;
    end_date date := (date_trunc('month', p_month) + INTERVAL '1 month')::date;
    start_ts timestamptz := (start_date::timestamp AT TIME ZONE 'UTC');
    end_ts timestamptz := (end_date::timestamp AT TIME ZONE 'UTC');
    part_name text := format('audit_logs_%s', to_char(start_date, 'YYYY_MM'));
    late_month boolean;
    has_hotel_app boolean := EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'hotel_app');
    partition_row record;
BEGIN
    IF p_month IS NULL
       OR NOT isfinite(p_month)
       OR p_month < DATE '2020-01-01'
       OR p_month > DATE '2100-12-31' THEN
        RAISE EXCEPTION 'Invalid partition month' USING ERRCODE = '22023';
    END IF;
    PERFORM pg_advisory_xact_lock(hashtext('audit_logs_partition:' || to_char(start_date, 'YYYY_MM')));
    LOCK TABLE public.audit_logs_default IN SHARE ROW EXCLUSIVE MODE;
    IF NOT EXISTS (
        SELECT 1 FROM pg_class
        WHERE relname = part_name AND relnamespace = 'public'::regnamespace
    ) THEN
        late_month := EXISTS (
            SELECT 1
            FROM public.audit_logs_default
            WHERE created_at >= start_ts
              AND created_at < end_ts
        );
        IF late_month THEN
            EXECUTE 'ALTER TABLE public.audit_logs DETACH PARTITION public.audit_logs_default';
        END IF;
        EXECUTE format(
            'CREATE TABLE public.%I PARTITION OF public.audit_logs FOR VALUES FROM (%L) TO (%L)',
            part_name, start_ts, end_ts
        );
        IF late_month THEN
            WITH moved AS (
                DELETE FROM public.audit_logs_default
                WHERE created_at >= start_ts
                  AND created_at < end_ts
                RETURNING *
            )
            INSERT INTO public.audit_logs OVERRIDING SYSTEM VALUE
            SELECT * FROM moved;
            EXECUTE 'ALTER TABLE public.audit_logs ATTACH PARTITION public.audit_logs_default DEFAULT';
        END IF;
    END IF;
    FOR partition_row IN
        SELECT partition_schema.nspname AS schema_name,
               partition_table.relname AS table_name,
               partition_table.oid AS table_oid,
               EXISTS (
                   SELECT 1
                   FROM pg_trigger AS guard
                   WHERE guard.tgrelid = partition_table.oid
                     AND guard.tgname = 'trg_audit_logs_no_truncate'
               ) AS has_truncate_guard
        FROM pg_inherits AS link
        JOIN pg_class AS partition_table ON partition_table.oid = link.inhrelid
        JOIN pg_namespace AS partition_schema
          ON partition_schema.oid = partition_table.relnamespace
        WHERE link.inhparent = 'public.audit_logs'::regclass
        ORDER BY partition_table.relname
    LOOP
        IF NOT partition_row.has_truncate_guard THEN
            EXECUTE format(
                'CREATE OR REPLACE TRIGGER trg_audit_logs_no_truncate BEFORE TRUNCATE ON %I.%I FOR EACH STATEMENT EXECUTE FUNCTION public.prevent_audit_log_mutation()',
                partition_row.schema_name, partition_row.table_name
            );
        END IF;
        IF has_hotel_app THEN
            IF pg_catalog.has_table_privilege('hotel_app', partition_row.table_oid, 'UPDATE')
               OR pg_catalog.has_table_privilege('hotel_app', partition_row.table_oid, 'DELETE')
               OR pg_catalog.has_table_privilege('hotel_app', partition_row.table_oid, 'TRUNCATE') THEN
                EXECUTE format(
                    'REVOKE UPDATE, DELETE, TRUNCATE ON %I.%I FROM hotel_app',
                    partition_row.schema_name, partition_row.table_name
                );
            END IF;
        END IF;
    END LOOP;
END
$function$;
REVOKE ALL ON FUNCTION public.maintain_audit_partition(date) FROM PUBLIC;

-- PDPA audit-log partition pruning with an enforced 12-month floor.
CREATE OR REPLACE FUNCTION public.prune_audit_logs_partitions(p_keep_months integer)
RETURNS integer LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
SET TimeZone = 'UTC'
AS $function$
DECLARE
    cutoff_month date;
    partition_row record;
    part_year integer;
    part_month integer;
    part_start date;
    dropped_count integer := 0;
BEGIN
    IF p_keep_months IS NULL OR p_keep_months < 12 THEN
        RAISE EXCEPTION 'audit log retention floor is 12 months' USING ERRCODE = '22023';
    END IF;
    cutoff_month := (date_trunc('month', now() AT TIME ZONE 'UTC') - make_interval(months => p_keep_months))::date;
    FOR partition_row IN
        SELECT ns.nspname AS schema_name,
               cls.relname AS table_name
        FROM pg_inherits inh
        JOIN pg_class cls ON cls.oid = inh.inhrelid
        JOIN pg_namespace ns ON ns.oid = cls.relnamespace
        WHERE inh.inhparent = 'public.audit_logs'::regclass
          AND cls.relname ~ '^audit_logs_[0-9]{4}_[0-9]{2}$'
        ORDER BY cls.relname
    LOOP
        part_year := substring(partition_row.table_name FROM '^audit_logs_([0-9]{4})_[0-9]{2}$')::integer;
        part_month := substring(partition_row.table_name FROM '^audit_logs_[0-9]{4}_([0-9]{2})$')::integer;
        IF part_month BETWEEN 1 AND 12 THEN
            part_start := make_date(part_year, part_month, 1);
            IF part_start < cutoff_month THEN
                EXECUTE format('DROP TABLE %I.%I', partition_row.schema_name, partition_row.table_name);
                dropped_count := dropped_count + 1;
            END IF;
        END IF;
    END LOOP;
    RETURN dropped_count;
END
$function$;
REVOKE ALL ON FUNCTION public.prune_audit_logs_partitions(integer) FROM PUBLIC;

COMMIT;
