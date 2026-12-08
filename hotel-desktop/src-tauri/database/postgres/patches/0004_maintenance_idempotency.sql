-- ============================================================================
-- Patch 0004 (1.4): Idempotency Key on Maintenance Tickets
-- ============================================================================

ALTER TABLE public.maintenance_tickets
    ADD COLUMN IF NOT EXISTS idempotency_key character varying(128);

CREATE UNIQUE INDEX IF NOT EXISTS idx_maintenance_tickets_idempotency
    ON public.maintenance_tickets USING btree (reported_by, idempotency_key)
    WHERE (idempotency_key IS NOT NULL);
