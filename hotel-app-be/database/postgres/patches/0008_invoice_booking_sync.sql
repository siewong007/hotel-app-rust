-- ============================================================================
-- Patch 0008 (1.8): Keep booking invoices in step with their booking
-- ============================================================================
-- Invoices used to be refreshed only by some payment/booking code paths, so
-- paid invoices stayed "issued", invoices kept stale totals after rate or
-- extension changes, and invoices of voided bookings stayed open.
--
-- public.sync_booking_invoice(booking_id) recomputes every booking invoice of
-- one booking from the booking, its payments and its city-ledger room charge,
-- using the same settlement formula as the application. Triggers call it
-- whenever payments, booking charges/status, or city-ledger rows change.
-- It only ever writes to public.invoices: payments, bookings, ledgers and
-- night-audit tables are read, never modified.

CREATE OR REPLACE FUNCTION public.sync_booking_invoice(p_booking_id bigint) RETURNS integer
    LANGUAGE plpgsql
    SET search_path = pg_catalog, public, pg_temp
    AS $$
DECLARE
    v_status text;
    v_booking_total numeric;
    v_booking_subtotal numeric;
    v_booking_room_charges numeric;
    v_booking_tax numeric;
    v_booking_discount numeric;
    v_ledger_amount numeric;
    v_ledger_paid numeric;
    v_has_ledger boolean := false;
    v_net_paid numeric;
    v_total numeric;
    v_paid numeric;
    v_changed integer := 0;
BEGIN
    IF p_booking_id IS NULL THEN
        RETURN 0;
    END IF;

    SELECT COALESCE(b.status, 'pending'),
           b.total_amount + COALESCE(b.tourism_billable_amount, 0) + COALESCE(b.extra_bed_charge, 0),
           COALESCE(b.subtotal, b.total_amount + COALESCE(b.discount_amount, 0)) + COALESCE(b.extra_bed_charge, 0),
           COALESCE(b.subtotal, b.total_amount + COALESCE(b.discount_amount, 0)),
           COALESCE(b.tourism_billable_amount, 0),
           COALESCE(b.discount_amount, 0)
      INTO v_status, v_booking_total, v_booking_subtotal, v_booking_room_charges, v_booking_tax, v_booking_discount
      FROM public.bookings b
     WHERE b.id = p_booking_id;
    IF NOT FOUND THEN
        RETURN 0;
    END IF;

    -- Voided / cancelled booking: its invoices are void (amounts kept for history).
    IF v_status IN ('voided', 'comp_void', 'cancelled', 'canceled') THEN
        UPDATE public.invoices i
           SET status = 'void',
               updated_at = CURRENT_TIMESTAMP
         WHERE i.booking_id = p_booking_id
           AND COALESCE(i.invoice_type, 'booking') = 'booking'
           AND i.status IS DISTINCT FROM 'void';
        GET DIAGNOSTICS v_changed = ROW_COUNT;
        RETURN v_changed;
    END IF;

    -- City ledger stay: the ledger room charge is authoritative for the total
    -- and for what the company has paid, so the invoice stays open until the
    -- ledger payment arrives.
    SELECT cl.amount, COALESCE(cl.paid_amount, 0)
      INTO v_ledger_amount, v_ledger_paid
      FROM public.customer_ledgers cl
     WHERE cl.booking_id = p_booking_id
       AND cl.post_type = 'room_charge'
       AND cl.status <> 'void'
       AND cl.void_at IS NULL
       AND COALESCE(cl.is_reversal, FALSE) = FALSE
     ORDER BY cl.created_at DESC
     LIMIT 1;
    v_has_ledger := FOUND;

    SELECT GREATEST(
             COALESCE(SUM(p.amount - COALESCE(p.refund_amount, 0)) FILTER (
                 WHERE p.status = 'completed'
                   AND COALESCE(p.payment_type, 'booking') NOT IN
                       ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
             ), 0)
             - GREATEST(
                 COALESCE(SUM(p.amount) FILTER (
                     WHERE p.status <> 'void'
                       AND COALESCE(p.payment_type, 'booking') = 'refund'
                       AND COALESCE(p.notes, '') LIKE 'Room charge refunded%'
                 ), 0)
                 - COALESCE(SUM(GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0)) FILTER (
                     WHERE p.status = 'refunded'
                       AND COALESCE(p.payment_type, 'booking') NOT IN
                           ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                 ), 0),
                 0
             ),
             0
           )
      INTO v_net_paid
      FROM public.payments p
     WHERE p.booking_id = p_booking_id;

    IF v_has_ledger THEN
        v_total := COALESCE(v_ledger_amount, v_booking_total);
        v_paid := COALESCE(v_ledger_paid, 0);
    ELSE
        v_total := v_booking_total;
        v_paid := COALESCE(v_net_paid, 0);
    END IF;
    v_paid := LEAST(GREATEST(v_paid, 0), GREATEST(v_total, 0));

    UPDATE public.invoices i
       SET subtotal = CASE
               WHEN NOT v_has_ledger THEN v_booking_subtotal
               WHEN i.total_amount IS DISTINCT FROM v_total THEN
                   GREATEST(i.subtotal + (v_total - i.total_amount), 0)
               ELSE i.subtotal
           END,
           room_charges = CASE WHEN NOT v_has_ledger THEN v_booking_room_charges ELSE i.room_charges END,
           tax_amount = CASE WHEN NOT v_has_ledger THEN v_booking_tax ELSE i.tax_amount END,
           discount_amount = CASE WHEN NOT v_has_ledger THEN v_booking_discount ELSE i.discount_amount END,
           total_amount = v_total,
           paid_amount = v_paid,
           status = CASE
               WHEN v_total <= 0 THEN 'paid'
               WHEN v_paid >= v_total THEN 'paid'
               ELSE 'issued'
           END,
           paid_at = CASE
               WHEN v_total <= 0 OR v_paid >= v_total THEN COALESCE(i.paid_at, CURRENT_TIMESTAMP)
               ELSE NULL
           END,
           updated_at = CURRENT_TIMESTAMP
     WHERE i.booking_id = p_booking_id
       AND COALESCE(i.invoice_type, 'booking') = 'booking'
       AND i.status <> 'refunded'
       AND (
            i.total_amount IS DISTINCT FROM v_total
         OR i.paid_amount IS DISTINCT FROM v_paid
         OR i.status IS DISTINCT FROM (CASE
               WHEN v_total <= 0 THEN 'paid'
               WHEN v_paid >= v_total THEN 'paid'
               ELSE 'issued'
           END)
         OR (i.status = 'void')
       );
    GET DIAGNOSTICS v_changed = ROW_COUNT;
    RETURN v_changed;
END;
$$;

-- Payments posted, voided, edited (amount/method/date), refunded or deleted.
CREATE OR REPLACE FUNCTION public.trg_sync_invoice_from_payment() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path = pg_catalog, public, pg_temp
    AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM public.sync_booking_invoice(OLD.booking_id);
        RETURN OLD;
    END IF;
    PERFORM public.sync_booking_invoice(NEW.booking_id);
    IF TG_OP = 'UPDATE' AND OLD.booking_id IS DISTINCT FROM NEW.booking_id THEN
        PERFORM public.sync_booking_invoice(OLD.booking_id);
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_sync_invoice_from_payment ON public.payments;
CREATE TRIGGER trg_sync_invoice_from_payment
    AFTER INSERT OR DELETE OR UPDATE OF booking_id, amount, refund_amount, status, payment_type, notes
    ON public.payments
    FOR EACH ROW EXECUTE FUNCTION public.trg_sync_invoice_from_payment();

-- Booking charges changed (rate, extension, room change, extra bed, tourism
-- tax, discount) or booking voided / cancelled / reactivated.
CREATE OR REPLACE FUNCTION public.trg_sync_invoice_from_booking() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path = pg_catalog, public, pg_temp
    AS $$
BEGIN
    PERFORM public.sync_booking_invoice(NEW.id);
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_sync_invoice_from_booking ON public.bookings;
CREATE TRIGGER trg_sync_invoice_from_booking
    AFTER UPDATE OF status, total_amount, subtotal, discount_amount, extra_bed_charge,
                    extra_bed_count, tourism_tax_amount, is_tourist, tax_amount
    ON public.bookings
    FOR EACH ROW
    WHEN (
        OLD.status IS DISTINCT FROM NEW.status
        OR OLD.total_amount IS DISTINCT FROM NEW.total_amount
        OR OLD.subtotal IS DISTINCT FROM NEW.subtotal
        OR OLD.discount_amount IS DISTINCT FROM NEW.discount_amount
        OR OLD.extra_bed_charge IS DISTINCT FROM NEW.extra_bed_charge
        OR OLD.extra_bed_count IS DISTINCT FROM NEW.extra_bed_count
        OR OLD.tourism_tax_amount IS DISTINCT FROM NEW.tourism_tax_amount
        OR OLD.is_tourist IS DISTINCT FROM NEW.is_tourist
        OR OLD.tax_amount IS DISTINCT FROM NEW.tax_amount
    )
    EXECUTE FUNCTION public.trg_sync_invoice_from_booking();

-- City ledger charges posted, settled, adjusted or voided.
CREATE OR REPLACE FUNCTION public.trg_sync_invoice_from_ledger() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path = pg_catalog, public, pg_temp
    AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM public.sync_booking_invoice(OLD.booking_id);
        RETURN OLD;
    END IF;
    PERFORM public.sync_booking_invoice(NEW.booking_id);
    IF TG_OP = 'UPDATE' AND OLD.booking_id IS DISTINCT FROM NEW.booking_id THEN
        PERFORM public.sync_booking_invoice(OLD.booking_id);
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_sync_invoice_from_ledger ON public.customer_ledgers;
CREATE TRIGGER trg_sync_invoice_from_ledger
    AFTER INSERT OR DELETE OR UPDATE OF booking_id, amount, paid_amount, status, void_at, post_type, is_reversal
    ON public.customer_ledgers
    FOR EACH ROW EXECUTE FUNCTION public.trg_sync_invoice_from_ledger();

-- A newly created invoice (checkout, night-audit number backfill) starts in step.
CREATE OR REPLACE FUNCTION public.trg_sync_invoice_on_insert() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path = pg_catalog, public, pg_temp
    AS $$
BEGIN
    PERFORM public.sync_booking_invoice(NEW.booking_id);
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_sync_invoice_on_insert ON public.invoices;
CREATE TRIGGER trg_sync_invoice_on_insert
    AFTER INSERT ON public.invoices
    FOR EACH ROW EXECUTE FUNCTION public.trg_sync_invoice_on_insert();
