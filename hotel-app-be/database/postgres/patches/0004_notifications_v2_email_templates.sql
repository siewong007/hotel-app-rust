-- Notifications v2: multi-locale & category support on email_templates.
--
-- Extends email_templates with `locale` ('en' | 'ms' | 'zh' | 'zh-TW') and
-- `category` ('campaign' | 'transactional'), replacing the legacy single-column
-- UNIQUE (code) constraint with UNIQUE (code, locale) so each transactional
-- template code can carry independent locale overrides while preserving every
-- existing campaign template row as ('campaign', 'en'). Idempotent.

ALTER TABLE public.email_templates
    ADD COLUMN IF NOT EXISTS locale character varying(10) DEFAULT 'en'::character varying NOT NULL;

ALTER TABLE public.email_templates
    ADD COLUMN IF NOT EXISTS category character varying(20) DEFAULT 'campaign'::character varying NOT NULL;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        JOIN pg_class t ON t.oid = c.conrelid
        JOIN pg_namespace n ON n.oid = t.relnamespace
        WHERE n.nspname = 'public'
          AND t.relname = 'email_templates'
          AND c.conname = 'email_templates_category_check'
    ) THEN
        ALTER TABLE ONLY public.email_templates
            ADD CONSTRAINT email_templates_category_check
            CHECK (((category)::text = ANY ((ARRAY['campaign'::character varying, 'transactional'::character varying])::text[])));
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        JOIN pg_class t ON t.oid = c.conrelid
        JOIN pg_namespace n ON n.oid = t.relnamespace
        WHERE n.nspname = 'public'
          AND t.relname = 'email_templates'
          AND c.conname = 'email_templates_locale_check'
    ) THEN
        ALTER TABLE ONLY public.email_templates
            ADD CONSTRAINT email_templates_locale_check
            CHECK (((locale)::text = ANY ((ARRAY['en'::character varying, 'ms'::character varying, 'zh'::character varying, 'zh-TW'::character varying])::text[])));
    END IF;

    IF EXISTS (
        SELECT 1
        FROM pg_constraint c
        JOIN pg_class t ON t.oid = c.conrelid
        JOIN pg_namespace n ON n.oid = t.relnamespace
        WHERE n.nspname = 'public'
          AND t.relname = 'email_templates'
          AND c.conname = 'email_templates_code_key'
    ) THEN
        ALTER TABLE ONLY public.email_templates
            DROP CONSTRAINT email_templates_code_key;
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        JOIN pg_class t ON t.oid = c.conrelid
        JOIN pg_namespace n ON n.oid = t.relnamespace
        WHERE n.nspname = 'public'
          AND t.relname = 'email_templates'
          AND c.conname = 'email_templates_code_locale_key'
    ) THEN
        ALTER TABLE ONLY public.email_templates
            ADD CONSTRAINT email_templates_code_locale_key UNIQUE (code, locale);
    END IF;
END
$$;
