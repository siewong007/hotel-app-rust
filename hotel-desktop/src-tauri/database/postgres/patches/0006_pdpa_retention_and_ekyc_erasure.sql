-- PDPA compliance: eKYC s.42 erasure metadata, guest anonymization marker,
-- default-OFF retention settings, and floor-enforced audit partition pruning.
-- Idempotent.

ALTER TABLE public.ekyc_verifications
    ADD COLUMN IF NOT EXISTS erased_at timestamp with time zone;

ALTER TABLE public.ekyc_verifications
    ADD COLUMN IF NOT EXISTS erased_by bigint;

ALTER TABLE public.ekyc_verifications
    ADD COLUMN IF NOT EXISTS erasure_reason text;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        JOIN pg_class t ON t.oid = c.conrelid
        JOIN pg_namespace n ON n.oid = t.relnamespace
        WHERE n.nspname = 'public'
          AND t.relname = 'ekyc_verifications'
          AND c.conname = 'ekyc_verifications_erased_by_fkey'
    ) THEN
        ALTER TABLE ONLY public.ekyc_verifications
            ADD CONSTRAINT ekyc_verifications_erased_by_fkey
            FOREIGN KEY (erased_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    ALTER TABLE ONLY public.ekyc_verifications
        DROP CONSTRAINT IF EXISTS valid_ekyc_status;

    ALTER TABLE ONLY public.ekyc_verifications
        ADD CONSTRAINT valid_ekyc_status CHECK (((status)::text = ANY ((ARRAY['draft'::character varying, 'submitted'::character varying, 'automated_review'::character varying, 'pending_manual_review'::character varying, 'in_review'::character varying, 'additional_information_required'::character varying, 'approved'::character varying, 'rejected'::character varying, 'escalated'::character varying, 'expired'::character varying, 'void'::character varying, 'on_hold'::character varying, 'pending'::character varying, 'under_review'::character varying, 'verified'::character varying, 'erased'::character varying])::text[])));
END
$$;

ALTER TABLE public.guests
    ADD COLUMN IF NOT EXISTS anonymized_at timestamp with time zone;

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

DO $grant_prune$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'hotel_app') THEN
        GRANT EXECUTE ON FUNCTION public.prune_audit_logs_partitions(integer) TO hotel_app;
    END IF;
END
$grant_prune$;

INSERT INTO public.system_settings (key, value, value_type, category, description, is_public) VALUES
('retention_ekyc_days', '0', 'number', 'security', 'Days after terminal eKYC verification before PII and uploaded identity images are automatically scrubbed (0 disables; minimum 30 days when enabled)', false),
('retention_inactive_guest_days', '0', 'number', 'security', 'Days of inactivity with no active bookings or open ledger balances before inactive guest profiles are anonymized (0 disables; minimum 90 days when enabled)', false),
('retention_audit_log_months', '0', 'number', 'security', 'Months of audit log partitions kept before expired monthly partitions are pruned (0 disables; minimum 12 months when enabled)', false)
ON CONFLICT (key) DO NOTHING;
