-- ============================================================================
-- Patch 0005 (1.5): Financial Integrity & Session Hardening
-- ============================================================================
-- 1. Align public.sync_booking_payment_status() and trg_sync_booking_payment_status
--    with the canonical two-row room refund algebra (including refund_amount).
-- 2. Bind public.guest_portal_sessions to public.refresh_tokens(id) ON DELETE CASCADE
--    so logout / session revocation / idle sweep immediately invalidates portal tokens.
-- 3. Resolve per-night TOURISM_TAX in public.run_night_audit() with final-night
--    rounding-remainder absorption for tourism tax and booking discounts.
-- ============================================================================

ALTER TABLE public.guest_portal_sessions
    ADD COLUMN IF NOT EXISTS refresh_session_id uuid;

CREATE INDEX IF NOT EXISTS idx_guest_portal_sessions_refresh_session_id
    ON public.guest_portal_sessions USING btree (refresh_session_id)
    WHERE (refresh_session_id IS NOT NULL);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'guest_portal_sessions_refresh_session_id_fkey'
          AND conrelid = 'public.guest_portal_sessions'::regclass
    ) THEN
        ALTER TABLE ONLY public.guest_portal_sessions
            ADD CONSTRAINT guest_portal_sessions_refresh_session_id_fkey
            FOREIGN KEY (refresh_session_id) REFERENCES public.refresh_tokens(id) ON DELETE CASCADE;
    END IF;
END
$$;

CREATE OR REPLACE FUNCTION public.sync_booking_payment_status() RETURNS trigger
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

DROP TRIGGER IF EXISTS trg_sync_booking_payment_status ON public.payments;
CREATE TRIGGER trg_sync_booking_payment_status
    AFTER INSERT OR DELETE OR UPDATE OF booking_id, amount, refund_amount, status, payment_type, notes
    ON public.payments
    FOR EACH ROW EXECUTE FUNCTION public.sync_booking_payment_status();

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
