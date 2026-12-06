-- Run as database owner on an isolated baseline+seed+patched test database,
-- after deploy/db-least-privilege.sql. All application changes roll back.
\set ON_ERROR_STOP on
BEGIN;
SET LOCAL ROLE hotel_app;
DO $$ BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = current_user AND
        (rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls)) THEN
        RAISE EXCEPTION 'runtime role has administrative privileges';
    END IF;
    BEGIN
        CREATE TABLE public.runtime_forbidden(id int);
        RAISE EXCEPTION 'runtime unexpectedly created a table';
    EXCEPTION WHEN insufficient_privilege THEN NULL; END;
    BEGIN
        CREATE SCHEMA runtime_forbidden;
        RAISE EXCEPTION 'runtime unexpectedly created a schema';
    EXCEPTION WHEN insufficient_privilege THEN NULL; END;
    BEGIN
        ALTER TABLE public.guests ADD COLUMN runtime_forbidden int;
        RAISE EXCEPTION 'runtime unexpectedly altered a table';
    EXCEPTION WHEN insufficient_privilege THEN NULL; END;
    BEGIN
        UPDATE public.hotel_schema_revisions SET name = name;
        RAISE EXCEPTION 'runtime unexpectedly wrote schema revisions';
    EXCEPTION WHEN insufficient_privilege THEN NULL; END;
    BEGIN
        EXECUTE format('SET ROLE %I', pg_get_userbyid((
            SELECT relowner FROM pg_class WHERE oid = 'public.users'::regclass
        )));
        RAISE EXCEPTION 'runtime unexpectedly switched to the table owner';
    EXCEPTION WHEN insufficient_privilege THEN NULL; END;
END $$;
SELECT public.transfer_import_ddl('public','users','fk_defer','fk_users_guest');
SELECT public.transfer_import_ddl('public','guests','fk_defer','guests_created_by_fkey');
SELECT public.transfer_import_ddl('public','users','triggers_off',NULL);
SELECT public.transfer_import_ddl('public','guests','triggers_off',NULL);
SET CONSTRAINTS ALL DEFERRED;
INSERT INTO public.users(id,username,email,guest_id) OVERRIDING SYSTEM VALUE
VALUES (929990001,'runtime_role_test','runtime-role-test@example.invalid',929990001);
INSERT INTO public.guests(id,nick_name,created_by) OVERRIDING SYSTEM VALUE
VALUES (929990001,'Runtime role test',929990001);
SET CONSTRAINTS ALL IMMEDIATE;
SELECT public.transfer_import_ddl('public','users','triggers_on',NULL);
SELECT public.transfer_import_ddl('public','guests','triggers_on',NULL);
SELECT public.transfer_import_ddl('public','users','fk_immediate','fk_users_guest');
SELECT public.transfer_import_ddl('public','guests','fk_immediate','guests_created_by_fkey');
DO $$ BEGIN
    BEGIN
        PERFORM public.transfer_import_ddl('public','hotel_schema_revisions','triggers_off',NULL);
        RAISE EXCEPTION 'helper accepted schema revisions';
    EXCEPTION WHEN insufficient_privilege THEN NULL; END;
    BEGIN
        PERFORM public.transfer_import_ddl('pg_catalog','pg_authid','triggers_off',NULL);
        RAISE EXCEPTION 'helper accepted system object';
    EXCEPTION WHEN insufficient_privilege THEN NULL; END;
    BEGIN
        PERFORM public.transfer_import_ddl('public','users','fk_defer','not_a_foreign_key');
        RAISE EXCEPTION 'helper accepted unapproved constraint';
    EXCEPTION WHEN invalid_parameter_value THEN NULL; END;
    BEGIN
        PERFORM public.transfer_import_ddl('public','users','DROP TABLE',NULL);
        RAISE EXCEPTION 'helper accepted arbitrary operation';
    EXCEPTION WHEN invalid_parameter_value THEN NULL; END;
    BEGIN
        PERFORM public.transfer_import_ddl('public','users','fk_defer','fk_users_guest');
        UPDATE public.users SET guest_id=929999999 WHERE id=929990001;
        SET CONSTRAINTS ALL IMMEDIATE;
        RAISE EXCEPTION 'invalid FK unexpectedly succeeded';
    EXCEPTION WHEN foreign_key_violation THEN NULL; END;
    IF EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='public.users'::regclass AND conname='fk_users_guest' AND condeferrable) THEN
        RAISE EXCEPTION 'failed import did not roll back FK DDL';
    END IF;
END $$;
INSERT INTO app.invalid_data_quarantine
    (quarantine_id, source_table, source_key, invalid_reason, original_data)
OVERRIDING SYSTEM VALUE
VALUES
    (929990001, 'runtime-role-test', '929990001', 'privilege test', '{}'::jsonb);
UPDATE app.invalid_data_quarantine SET invalid_reason = 'updated' WHERE quarantine_id = 929990001;
DELETE FROM app.invalid_data_quarantine WHERE quarantine_id = 929990001;

CREATE TEMP VIEW pg_class AS
SELECT 'audit_logs_2098_01'::name AS relname, 'public'::regnamespace AS relnamespace;
SELECT public.maintain_audit_partition('2098-01-01'::date);
DO $$ BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_class
        WHERE relname = 'audit_logs_2098_01' AND relnamespace = 'public'::regnamespace
    ) THEN
        RAISE EXCEPTION 'temporary catalog shadow prevented audit partition creation';
    END IF;
END $$;
INSERT INTO public.audit_logs (id, action, resource_type, created_at) OVERRIDING SYSTEM VALUE
VALUES (929990002, 'runtime-role-test', 'runtime-role-test', '2098-02-15 12:00:00+00');
SELECT public.maintain_audit_partition('2098-02-01'::date);
DO $$ BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM public.audit_logs
        WHERE id = 929990002 AND tableoid = 'public.audit_logs_2098_02'::regclass
    ) THEN
        RAISE EXCEPTION 'audit partition maintenance did not move the DEFAULT row';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgrelid = 'public.audit_logs_2098_02'::regclass
          AND tgname = 'trg_audit_logs_no_truncate'
          AND tgenabled = 'O'
          AND NOT tgisinternal
    ) THEN
        RAISE EXCEPTION 'runtime partition maintenance did not install the TRUNCATE guard';
    END IF;
    BEGIN
        EXECUTE 'TRUNCATE TABLE public.audit_logs_2098_02';
        RAISE EXCEPTION 'runtime role truncated a guarded audit partition';
    EXCEPTION WHEN raise_exception OR insufficient_privilege THEN
        IF SQLERRM = 'runtime role truncated a guarded audit partition' THEN
            RAISE;
        END IF;
    END;
    -- Setting app.allow_audit_mutation as hotel_app must still fail at ACL or trigger guard.
    SET LOCAL app.allow_audit_mutation = 'on';
    BEGIN
        UPDATE public.audit_logs SET action = action WHERE id = 929990002;
        RAISE EXCEPTION 'runtime role updated audit_logs with app.allow_audit_mutation=on';
    EXCEPTION WHEN raise_exception OR insufficient_privilege THEN
        IF SQLERRM = 'runtime role updated audit_logs with app.allow_audit_mutation=on' THEN
            RAISE;
        END IF;
    END;
    BEGIN
        DELETE FROM public.audit_logs WHERE id = 929990002;
        RAISE EXCEPTION 'runtime role deleted audit_logs with app.allow_audit_mutation=on';
    EXCEPTION WHEN raise_exception OR insufficient_privilege THEN
        IF SQLERRM = 'runtime role deleted audit_logs with app.allow_audit_mutation=on' THEN
            RAISE;
        END IF;
    END;
    BEGIN
        UPDATE public.audit_logs_2098_02 SET action = action WHERE id = 929990002;
        RAISE EXCEPTION 'runtime role updated audit partition directly';
    EXCEPTION WHEN raise_exception OR insufficient_privilege THEN
        IF SQLERRM = 'runtime role updated audit partition directly' THEN
            RAISE;
        END IF;
    END;
    BEGIN
        DELETE FROM public.audit_logs_2098_02 WHERE id = 929990002;
        RAISE EXCEPTION 'runtime role deleted audit partition directly';
    EXCEPTION WHEN raise_exception OR insufficient_privilege THEN
        IF SQLERRM = 'runtime role deleted audit partition directly' THEN
            RAISE;
        END IF;
    END;
    BEGIN
        DELETE FROM public.audit_logs_default;
        RAISE EXCEPTION 'runtime role deleted audit_logs_default directly';
    EXCEPTION WHEN raise_exception OR insufficient_privilege THEN
        IF SQLERRM = 'runtime role deleted audit_logs_default directly' THEN
            RAISE;
        END IF;
    END;
    BEGIN
        PERFORM public.transfer_import_ddl('public', 'audit_logs', 'triggers_off', NULL);
        RAISE EXCEPTION 'helper unexpectedly disabled triggers on audit_logs';
    EXCEPTION WHEN insufficient_privilege THEN NULL; END;
    PERFORM public.transfer_import_ddl('public', 'booking_groups', 'triggers_off', NULL);
    PERFORM public.transfer_import_ddl('public', 'booking_groups', 'triggers_on', NULL);
    SET LOCAL TimeZone = 'Asia/Kuala_Lumpur';
    PERFORM public.maintain_audit_partition(DATE '2098-03-01');
    SET LOCAL TimeZone = 'UTC';
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_class
        WHERE relname = 'audit_logs_2098_03' AND relnamespace = 'public'::regnamespace
          AND pg_catalog.pg_get_expr(relpartbound, oid, true) LIKE '%2098-03-01 00:00:00+00%'
    ) THEN
        RAISE EXCEPTION 'maintain_audit_partition failed to create UTC-aligned partition under Asia/Kuala_Lumpur';
    END IF;
    RESET app.allow_audit_mutation;
    BEGIN
        PERFORM public.prune_audit_logs_partitions(6);
        RAISE EXCEPTION 'prune_audit_logs_partitions accepted keep_months below 12';
    EXCEPTION WHEN invalid_parameter_value THEN NULL; END;
    PERFORM public.prune_audit_logs_partitions(12);
END $$;
INSERT INTO public.code_groups (group_code, name, is_public, is_system, allow_custom_items)
VALUES ('RUNTIME_PRIV_TEST', 'Runtime Privilege Test', false, false, true);
UPDATE public.code_groups SET name = 'Runtime Privilege Test Updated' WHERE group_code = 'RUNTIME_PRIV_TEST';
INSERT INTO public.code_items (group_code, code, label, sort_order, is_system, is_active)
VALUES ('RUNTIME_PRIV_TEST', 'TEST_ITEM', 'Test Item', 10, false, true);
UPDATE public.code_items SET label = 'Test Item Updated' WHERE group_code = 'RUNTIME_PRIV_TEST' AND code = 'TEST_ITEM';
DELETE FROM public.code_items WHERE group_code = 'RUNTIME_PRIV_TEST';
DELETE FROM public.code_groups WHERE group_code = 'RUNTIME_PRIV_TEST';
DO $$ BEGIN
    IF public.next_document_number('INVOICE', DATE '2099-01-15') NOT LIKE 'INV-209901-%' THEN
        RAISE EXCEPTION 'next_document_number returned unexpected format';
    END IF;
    IF public.resolve_tax_rate('SERVICE_TAX', DATE '2099-01-15') < 0 THEN
        RAISE EXCEPTION 'resolve_tax_rate returned negative rate';
    END IF;
    IF public.calculate_tourism_tax_for_stay(DATE '2099-01-15', DATE '2099-01-17') < 0 THEN
        RAISE EXCEPTION 'calculate_tourism_tax_for_stay returned negative amount';
    END IF;
END $$;
INSERT INTO public.number_sequences (seq_code, name, prefix, separator, date_format, reset_period, pad_length, next_start_value, is_active)
VALUES ('RUNTIME_PRIV_SEQ', 'Runtime Privilege Seq', 'RPS', '-', 'YYYYMM', 'monthly', 4, 1, true);
UPDATE public.number_sequences SET prefix = 'RPX' WHERE seq_code = 'RUNTIME_PRIV_SEQ';
DELETE FROM public.number_sequences WHERE seq_code = 'RUNTIME_PRIV_SEQ';
INSERT INTO public.tax_rate_schedules (tax_code, name, rate, rate_type, effective_from, effective_to, is_active)
VALUES ('SERVICE_TAX', 'Runtime Privilege Tax', 9.0000, 'percentage', DATE '2099-06-01', DATE '2099-06-30', false);
UPDATE public.tax_rate_schedules SET notes = 'updated' WHERE name = 'Runtime Privilege Tax' AND effective_from = DATE '2099-06-01';
DELETE FROM public.tax_rate_schedules WHERE name = 'Runtime Privilege Tax' AND effective_from = DATE '2099-06-01';
ROLLBACK;
