-- Security hardening patch:
-- 1. Add public.refresh_token_history for multi-rotation refresh-token reuse detection.
-- 2. Harden hotel_app grants on compliance/forensic audit tables and grant access to refresh_token_history.
-- 3. Exclude 'guest' from the 'help' route_access_policies entry.
-- 4. Pin search_path = pg_catalog, public, pg_temp on all user-defined public functions.

CREATE TABLE IF NOT EXISTS public.refresh_token_history (
    token_hash text NOT NULL,
    session_id uuid NOT NULL,
    user_id bigint NOT NULL,
    rotated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_constraint
        WHERE conname = 'refresh_token_history_pkey'
          AND conrelid = 'public.refresh_token_history'::regclass
    ) THEN
        ALTER TABLE ONLY public.refresh_token_history
            ADD CONSTRAINT refresh_token_history_pkey PRIMARY KEY (token_hash);
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_constraint
        WHERE conname = 'refresh_token_history_session_id_fkey'
          AND conrelid = 'public.refresh_token_history'::regclass
    ) THEN
        ALTER TABLE ONLY public.refresh_token_history
            ADD CONSTRAINT refresh_token_history_session_id_fkey FOREIGN KEY (session_id) REFERENCES public.refresh_tokens(id) ON DELETE CASCADE;
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_constraint
        WHERE conname = 'refresh_token_history_user_id_fkey'
          AND conrelid = 'public.refresh_token_history'::regclass
    ) THEN
        ALTER TABLE ONLY public.refresh_token_history
            ADD CONSTRAINT refresh_token_history_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;
    END IF;
END;
$$;

CREATE INDEX IF NOT EXISTS idx_refresh_token_history_session_id ON public.refresh_token_history USING btree (session_id);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'hotel_app') THEN
        GRANT SELECT, INSERT, DELETE ON TABLE public.refresh_token_history TO hotel_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE
            public.ekyc_access_events,
            public.ekyc_decision_history,
            public.ekyc_sensitive_reveals,
            public.consent_records,
            public.notification_consent_events,
            public.booking_history
        FROM hotel_app;
    END IF;
END;
$$;

UPDATE public.route_access_policies
SET excluded_roles = CASE
        WHEN NOT (excluded_roles @> '["guest"]'::jsonb)
        THEN excluded_roles || '["guest"]'::jsonb
        ELSE excluded_roles
    END,
    nav_excluded_roles = CASE
        WHEN NOT (nav_excluded_roles @> '["guest"]'::jsonb)
        THEN nav_excluded_roles || '["guest"]'::jsonb
        ELSE nav_excluded_roles
    END,
    updated_at = CURRENT_TIMESTAMP
WHERE route_id = 'help'
  AND (
      NOT (excluded_roles @> '["guest"]'::jsonb)
      OR NOT (nav_excluded_roles @> '["guest"]'::jsonb)
  );

DO $$
DECLARE
    fn record;
BEGIN
    FOR fn IN
        SELECT p.oid,
               p.proname,
               pg_catalog.pg_get_function_identity_arguments(p.oid) AS args
        FROM pg_catalog.pg_proc p
        JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'public'
          AND p.prokind = 'f'
          AND NOT EXISTS (
              SELECT 1
              FROM pg_catalog.pg_depend d
              WHERE d.objid = p.oid
                AND d.classid = 'pg_catalog.pg_proc'::regclass
                AND d.deptype = 'e'
          )
          AND (
              p.proconfig IS NULL
              OR NOT ('search_path=pg_catalog, public, pg_temp' = ANY(p.proconfig))
          )
        ORDER BY p.proname, p.oid
    LOOP
        EXECUTE format(
            'ALTER FUNCTION public.%I(%s) SET search_path = pg_catalog, public, pg_temp',
            fn.proname,
            fn.args
        );
    END LOOP;
END;
$$;
