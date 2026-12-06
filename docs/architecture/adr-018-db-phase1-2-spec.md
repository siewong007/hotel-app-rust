# ADR 018 & Implementation Specification: Master Code Setup, Document Number Sequences, and Effective-Dated Tax/Rate Schedules (Phases 1 & 2)

> **Status:** Accepted (`2026-12-06`) — Implemented in Phases 1 & 2 (`0002_code_setup.sql` and `0003_number_sequences_and_effective_schedules.sql`)
> **Implemented Post-Fold Lineage:** After baseline fold commit `7e77b8285` reset V1 baseline to `1.1`, Phase 1 landed as `1.2` ([`0002_code_setup.sql`](../../hotel-app-be/database/postgres/patches/0002_code_setup.sql)) and Phase 2 landed as `1.3` ([`0003_number_sequences_and_effective_schedules.sql`](../../hotel-app-be/database/postgres/patches/0003_number_sequences_and_effective_schedules.sql)).  
> **Related Docs:** [ADR Index](decision-records.md) · [Architecture Overview](overview.md) · [PostgreSQL Lifecycle](../../hotel-app-be/database/README.md) · [Deployment Guide](../guides/deployment.md) · [Desktop Guide](../guides/desktop.md) · [Data Transfer](../guides/data-transfer.md) · [Security](../security.md)

---

## Merge-Sequencing Notice & Summary Entry for `decision-records.md`

When `feat/platform-enhancements-v2` finishes merging into `master`, append the following block to [decision-records.md](decision-records.md) immediately after ADR 017:

```markdown
---

## ADR 018: Master Code Setup, Document Number Sequences, and Effective-Dated Tax/Rate Schedules

**Status:** Proposed (2026-12-05) — Full spec in [adr-018-db-phase1-2-spec.md](adr-018-db-phase1-2-spec.md)

**Context:** Reference codes were fragmented across `system_settings` JSON arrays (`rate_codes`, `market_codes`, `payment_methods`, `guest_titles`, `support_categories`, duplicate `booking_channels`), 71 hardcoded `CHECK` lists (including `support_conversations_category_check`, which drifted from `system_settings.support_categories`), unvalidated `VARCHAR` code columns (`customer_ledgers.department_code`, `transaction_code`, `expense_type`, etc.), and duplicated frontend defaults in `hotelSettings.ts`. Meanwhile, invoice numbering (`services/invoice_numbers.rs` and `generate_invoice_number()`) scanned `MAX(...)` across `invoices UNION ALL customer_ledgers`, scalar `service_tax_rate` / `tourism_tax_rate` settings could not schedule future rate transitions without corrupting historical recalculations, and rate/commission rule tables lacked DB-level overlap constraints.

**Decision:** Introduce two purely additive V1 catalog patches (`0007_code_setup.sql`, `0008_number_sequences_and_effective_schedules.sql`) and matching baseline definitions:
- **Phase 1 (Code Setup):** Add `code_groups` and `code_items` (with multi-locale `labels JSONB`, parent hierarchies, sort order, soft retirement, and effective dates), backed by `code_setup_cache` + `cache_bus` (`LISTEN`/`NOTIFY`), a compatibility bridge for legacy `/api/settings` code keys, and a trigger replacing `support_conversations_category_check`.
- **Phase 2 (Number Sequences & Effective-Dated Schedules):** Add `number_sequences` + `number_sequence_counters` with transactional `next_document_number()`, add `tax_rate_schedules` with `STORED` `daterange` + `btree_gist` `EXCLUDE` constraints resolving statutory rates by **per-night stay date**, and enforce `btree_gist` non-overlap constraints on `room_rates`, `channel_pricing_rules` (same-priority + scope), and `channel_commission_rules` (same-priority).

**Consequences:**
- ✅ Admins manage localized code lists, document numbering formats, and scheduled SST/tourism-tax transitions safely without code deploys or historical data drift
- ✅ Eliminates `MAX+1` invoice union scans, unlocks atomic rollback-safe counters, and catches overlapping rate/tax windows at PostgreSQL commit time (`23P01` → HTTP `409`)
- ❌ Legacy `/api/settings/{key}` shims and dual-read compatibility (`system_settings` ↔ `code_items` / `tax_rate_schedules`) must remain active until web, desktop, and Android clients migrate to `/api/codes/*` and `/api/tax-schedules/*`
```

---

## 1. ADR 018: Architectural Context, Decisions & Boundaries

### 1.1 Verified Baseline Findings

Inspection of `hotel-app-be/database/postgres/migrations/0001_v1_baseline.sql`, `hotel-app-be/database/postgres/seed.sql`, `hotel-app-be/src/`, and `hotel-web-fe/src/utils/hotelSettings.ts` established four structural gaps:

1. **Six competing patterns for reference codes:**
   - **JSON arrays inside `system_settings`:** `rate_codes`, `market_codes`, `payment_methods`, `guest_titles`, `support_categories`, and `booking_channels` (duplicating the normalized `booking_channels` table).
   - **71 hardcoded `CHECK (... = ANY (ARRAY[...]))` constraints** across the baseline. Notably, `support_conversations_category_check` restricts `category` to `('booking','stay','billing','loyalty','technical','other','service_request','complaint')`, while `system_settings.support_categories` is admin-editable JSON — adding a category via Settings causes `INSERT` failures on `support_conversations`.
   - **4 rigid PostgreSQL `ENUM` types:** `public.guest_type`, `public.identificationtype`, `public.tourism_type`, `public.usertype`.
   - **Unvalidated free-text `VARCHAR` code columns:** `customer_ledgers.department_code`, `customer_ledgers.transaction_code`, `customer_ledgers.expense_type`, `bookings.market_code`, `bookings.payment_method`, `bookings.cancellation_reason`, `guests.title`, `guests.nationality`, `guests.vip_status`, `services.category`, `amenities.category`, `housekeeping_tasks.task_type`, `maintenance_tickets.category`, `rooms.view_type`, `room_types.bed_type`.
   - **One-off lookup table:** `public.ekyc_reason_codes` (separate pattern with its own schema and routes).
   - **Hardcoded client defaults:** `DEFAULT_SETTINGS` in `hotel-web-fe/src/utils/hotelSettings.ts` duplicates code arrays locally.

2. **Invoice numbering relies on `MAX(SUBSTRING(...))` union scans:**
   - `hotel-app-be/src/repositories/invoice_numbers.rs` and the SQL trigger `public.generate_invoice_number()` take a per-month `pg_advisory_xact_lock` and scan `invoices UNION ALL customer_ledgers` for `LIKE 'INV-' || YYYYMM || '-%'`.
   - `hotel-app-be/src/modules/bookings/lifecycle.rs` contains a call to `next_invoice_number(&mut **tx)` (unlocked variant) rather than `next_invoice_number_tx(&mut tx)`.
   - `generate_folio_number()` hardcodes prefix formatting in PL/pgSQL (`GF-`, `MF-`, `CL-`, `GP-`, `AR-`, `TX-`) and `bookings/helpers.rs::generate_booking_number_for_date` hardcodes `BK-YYYYMMDD-<uuid8>`.

3. **Scalar tax settings lack effective-dating:**
   - `system_settings.service_tax_rate` and `system_settings.tourism_tax_rate` store single scalar values (`8` and `10`).
   - `public.enforce_booking_tourism_tax()`, `public.run_night_audit()`, `modules/bookings/{lifecycle,credits,group_create}.rs`, `modules/guest_booking/service.rs`, `modules/night_audit/repository.rs`, and `modules/analytics/{repository,channel_net_revenue}.rs` all read the scalar rate at execution time. Scheduling a future statutory SST/tourism-tax change is impossible without mutating past recalculations or audit runs.

4. **Rate & channel rule windows lack DB-level overlap protection:**
   - `public.room_rates`, `public.channel_pricing_rules`, and `public.channel_commission_rules` enforce `effective_to IS NULL OR effective_to >= effective_from`, but nothing prevents overlapping effective date ranges at equal priority.

### 1.2 Key Architectural Decisions

| Topic | Decision | Rationale |
|---|---|---|
| **Schema Generation Compatibility** | Purely additive V1 patches (`0007`, `0008`) + matching baseline additions; no columns dropped or retyped. | Preserves V1 patch convergence (`hotel_schema_revisions`) and avoids breaking desktop/VPS rollouts ([README](../../hotel-app-be/database/README.md)). |
| **RBAC Model** | Reuse `settings:read`, `settings:update`, and `settings:manage` (elevated for system/financial code groups, `number_sequences`, and `tax_rate_schedules`). | Avoids modifying the 6-list `expected_system_permissions` / `valid_action` / RBAC seed invariant while enforcing least-privilege separation on financial config. |
| **Tax Effective-Date Policy** | **Per-night stay date:** each stay night in `[check_in_date, check_out_date)` uses the tax schedule active on that night (`check_in_date` for 0-night day-use). | Matches `run_night_audit(p_audit_date)` daily revenue posting and handles cross-boundary rate changes cleanly. |
| **Caching & Cross-Replica Sync** | Process-local 30s TTL caches (`code_setup_cache`, `tax_schedule_cache`) invalidated immediately across replicas via `core::cache_bus` (`pg_notify` on `hotel_cache`). | Matches `settings_cache.rs` and `rbac_cache.rs`; zero external dependencies (ADR 002, ADR 005). |
| **Code Setup Scope Boundary** | Centralize operational/master lookup lists; keep core state machines, RBAC entities, and commercial pricing entities outside Code Setup. | Prevents admins from adding arbitrary statuses that break Rust `match` arms or financial state machines. |

### 1.3 Scope Boundary Matrix: What Belongs in Code Setup

| Belongs in **Code Setup** (`code_groups` / `code_items`) | Remains **Outside** Code Setup |
|---|---|
| `RATE_CODE`, `MARKET_CODE`, `PAYMENT_METHOD`, `GUEST_TITLE`, `SUPPORT_CATEGORY` (migrated out of `system_settings` JSON) | `booking_channels` table (commercial entity with commission/pricing rules — deprecate duplicate `system_settings.booking_channels` JSON instead) |
| `DEPARTMENT_CODE` → `TRANSACTION_CODE` (parent-child hierarchy with GL/tax flags in `metadata`) & `EXPENSE_TYPE` (`customer_ledgers`) | Workflow status columns (`bookings.status`, `payments.status`, `invoices.status`, `ekyc_verifications.status`, `housekeeping_tasks.status`, `maintenance_tickets.status`) |
| `CANCELLATION_REASON`, `COMPLIMENTARY_REASON`, `VOID_REASON` | `roles`, `permissions`, `route_access_policies` (RBAC tables) |
| `HOUSEKEEPING_TASK_TYPE`, `MAINTENANCE_CATEGORY`, `SERVICE_CATEGORY`, `AMENITY_CATEGORY`, `ROOM_VIEW_TYPE`, `BED_TYPE`, `VIP_LEVEL`, `NATIONALITY` | `room_types`, `rate_plans`, `loyalty_tiers`, `email_templates` |
| *(Future Phase 3 candidate)* `ekyc_reason_codes` alignment | `public.guest_type`, `public.identificationtype`, `public.tourism_type`, `public.usertype` (V2 baseline cleanup) |

---

## 2. Phase 1 Specification: Master Code Setup (`0007_code_setup.sql`)

### 2.1 PostgreSQL 19 Schema Design (pg_dump-Shaped)

Remember the baseline rule in [../../hotel-app-be/database/README.md](../../hotel-app-be/database/README.md): `0001_v1_baseline.sql` declares **table bodies first**, then **PKs/UNIQUEs**, then **FKs**, then **indexes**, then **triggers/functions**, and `0007_code_setup.sql` must be idempotent (`CREATE TABLE IF NOT EXISTS`, `pg_constraint` / `pg_trigger` existence checks, `IF NOT EXISTS` indexes) and match `pg_dump` expression spelling verbatim.

```sql
-- ============================================================================
-- Patch 0007: Master Code Setup (code_groups, code_items, support category trigger)
-- ============================================================================

CREATE TABLE IF NOT EXISTS public.code_groups (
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

CREATE TABLE IF NOT EXISTS public.code_items (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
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
```

#### Primary Keys, Unique Constraints, and Foreign Keys

```sql
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_groups_pkey' AND conrelid = 'public.code_groups'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_groups
            ADD CONSTRAINT code_groups_pkey PRIMARY KEY (group_code);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_groups_parent_group_code_fkey' AND conrelid = 'public.code_groups'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_groups
            ADD CONSTRAINT code_groups_parent_group_code_fkey
            FOREIGN KEY (parent_group_code) REFERENCES public.code_groups(group_code) ON DELETE RESTRICT;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_pkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_pkey PRIMARY KEY (id);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_group_code_code_key' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_group_code_code_key UNIQUE (group_code, code);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_group_code_fkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_group_code_fkey
            FOREIGN KEY (group_code) REFERENCES public.code_groups(group_code) ON DELETE RESTRICT;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_parent_item_id_fkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_parent_item_id_fkey
            FOREIGN KEY (parent_item_id) REFERENCES public.code_items(id) ON DELETE RESTRICT;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_created_by_fkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_created_by_fkey
            FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conname = 'code_items_updated_by_fkey' AND conrelid = 'public.code_items'::regclass
    ) THEN
        ALTER TABLE ONLY public.code_items
            ADD CONSTRAINT code_items_updated_by_fkey
            FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL;
    END IF;
END;
$$;
```

#### Indexes & `updated_at` Triggers

```sql
CREATE INDEX IF NOT EXISTS idx_code_items_group_active_order
    ON public.code_items USING btree (group_code, sort_order, code)
    WHERE is_active;

CREATE INDEX IF NOT EXISTS idx_code_items_parent
    ON public.code_items USING btree (parent_item_id)
    WHERE (parent_item_id IS NOT NULL);

CREATE UNIQUE INDEX IF NOT EXISTS uq_code_items_one_default
    ON public.code_items USING btree (group_code)
    WHERE (is_default AND is_active);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_code_groups_updated_at' AND tgrelid = 'public.code_groups'::regclass
    ) THEN
        CREATE TRIGGER update_code_groups_updated_at
            BEFORE UPDATE ON public.code_groups
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'update_code_items_updated_at' AND tgrelid = 'public.code_items'::regclass
    ) THEN
        CREATE TRIGGER update_code_items_updated_at
            BEFORE UPDATE ON public.code_items
            FOR EACH ROW EXECUTE FUNCTION public.update_updated_at_column();
    END IF;
END;
$$;
```

#### Fixing the `support_conversations.category` Drift Hazard

`public.support_conversations` currently carries `CONSTRAINT support_conversations_category_check CHECK (category IN ('booking','stay','billing','loyalty','technical','other','service_request','complaint'))`, which rejects any new category added via `system_settings.support_categories`. Replace it with a trigger that enforces an active `SUPPORT_CATEGORY` code on `INSERT` or when `category` changes, while allowing status/assignment updates on historical tickets whose category was later soft-retired:

```sql
CREATE OR REPLACE FUNCTION public.validate_support_conversation_category()
RETURNS trigger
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

ALTER TABLE public.support_conversations
    DROP CONSTRAINT IF EXISTS support_conversations_category_check;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_trigger
        WHERE tgname = 'trg_validate_support_conversation_category'
          AND tgrelid = 'public.support_conversations'::regclass
    ) THEN
        CREATE TRIGGER trg_validate_support_conversation_category
            BEFORE INSERT OR UPDATE OF category ON public.support_conversations
            FOR EACH ROW EXECUTE FUNCTION public.validate_support_conversation_category();
    END IF;
END;
$$;
```

> **Note:** Also remove `support_conversations_category_check` from `0001_v1_baseline.sql` and add `validate_support_conversation_category()` + `trg_validate_support_conversation_category` in `0001_v1_baseline.sql` (order matters: seed `SUPPORT_CATEGORY` rows in `seed.sql` before any test/seed inserts into `support_conversations`).

### 2.2 Bootstrap Seed & Live-DB Migration (`seed.sql` + `0007_code_setup.sql`)

#### 19 Core Code Groups

| `group_code` | `is_public` | `is_system` | `allow_custom_items` | Parent Group | Purpose / Target Columns |
|---|---:|---:|---:|---|---|
| `RATE_CODE` | `false` | `true` | `true` | `NULL` | Replaces `system_settings.rate_codes` (`rate_plans`, front desk) |
| `MARKET_CODE` | `false` | `true` | `true` | `NULL` | Replaces `system_settings.market_codes` (`bookings.market_code`) |
| `PAYMENT_METHOD` | `true` | `true` | `true` | `NULL` | Replaces `system_settings.payment_methods` (`payments.payment_method`, `bookings.payment_method`, `customer_ledgers.payment_method`, `booking_channels.settlement_payment_methods`) |
| `GUEST_TITLE` | `true` | `true` | `true` | `NULL` | Replaces `system_settings.guest_titles` (`guests.title`) |
| `SUPPORT_CATEGORY` | `true` | `true` | `true` | `NULL` | Replaces `system_settings.support_categories` (`support_conversations.category`) |
| `DEPARTMENT_CODE` | `false` | `true` | `true` | `NULL` | Ledger/POS departments (`customer_ledgers.department_code`) |
| `TRANSACTION_CODE` | `false` | `true` | `true` | `DEPARTMENT_CODE` | Folio charge/settlement codes (`customer_ledgers.transaction_code`), linked via `parent_item_id` |
| `EXPENSE_TYPE` | `false` | `false` | `true` | `NULL` | City ledger / folio expense types (`customer_ledgers.expense_type`) |
| `CANCELLATION_REASON` | `false` | `false` | `true` | `NULL` | Structured booking void/cancel reasons (`bookings.cancellation_reason`) |
| `COMPLIMENTARY_REASON` | `false` | `false` | `true` | `NULL` | Comp stay reasons (`bookings.complimentary_reason`) |
| `VOID_REASON` | `false` | `false` | `true` | `NULL` | Ledger/invoice void reasons (`customer_ledgers.void_reason`) |
| `HOUSEKEEPING_TASK_TYPE` | `false` | `true` | `true` | `NULL` | `housekeeping_tasks.task_type` (`cleaning`, `turndown`, `deep_clean`, `inspection`) |
| `MAINTENANCE_CATEGORY` | `false` | `false` | `true` | `NULL` | `maintenance_tickets.category` (`plumbing`, `electrical`, `hvac`, `carpentry`, `it`, `general`) |
| `SERVICE_CATEGORY` | `true` | `false` | `true` | `NULL` | `services.category` (`dining`, `spa`, `transport`, `laundry`, `extra_bed`, `other`) |
| `AMENITY_CATEGORY` | `true` | `false` | `true` | `NULL` | `amenities.category` (`room`, `bathroom`, `entertainment`, `connectivity`, `accessibility`) |
| `ROOM_VIEW_TYPE` | `true` | `false` | `true` | `NULL` | `rooms.view_type` (`city`, `sea`, `garden`, `pool`, `courtyard`) |
| `BED_TYPE` | `true` | `false` | `true` | `NULL` | `room_types.bed_type` (`single`, `twin`, `queen`, `king`, `suite`) |
| `VIP_LEVEL` | `false` | `false` | `true` | `NULL` | `guests.vip_status` (`none`, `silver`, `gold`, `platinum`, `vvip`) |
| `NATIONALITY` | `true` | `false` | `true` | `NULL` | `guests.nationality` / `country` (ISO-3166-1 alpha-2/3 `metadata`) |

#### Idempotent Live-Database Import from `system_settings` (Inside `0007_code_setup.sql`)

In live databases, admins may have customized `rate_codes`, `market_codes`, `payment_methods`, `guest_titles`, or `support_categories` in `system_settings`. Patch `0007_code_setup.sql` imports live values directly via `jsonb_array_elements_text` + `WITH ORDINALITY`:

```sql
WITH setting_to_group(setting_key, group_code) AS (
    VALUES
        ('rate_codes', 'RATE_CODE'),
        ('market_codes', 'MARKET_CODE'),
        ('payment_methods', 'PAYMENT_METHOD'),
        ('guest_titles', 'GUEST_TITLE'),
        ('support_categories', 'SUPPORT_CATEGORY')
),
parsed AS (
    SELECT
        m.group_code,
        btrim(elem.val) AS item_code,
        (elem.ord::integer * 10) AS sort_order
    FROM setting_to_group m
    JOIN public.system_settings ss ON ss.key = m.setting_key
    CROSS JOIN LATERAL jsonb_array_elements_text(
        CASE WHEN jsonb_typeof(ss.value::jsonb) = 'array' THEN ss.value::jsonb ELSE '[]'::jsonb END
    ) WITH ORDINALITY AS elem(val, ord)
    WHERE btrim(elem.val) <> ''
)
INSERT INTO public.code_items (
    group_code, code, label, labels, sort_order, is_system, is_active
)
SELECT
    p.group_code,
    p.item_code,
    CASE p.group_code
        WHEN 'SUPPORT_CATEGORY' THEN initcap(replace(p.item_code, '_', ' '))
        ELSE p.item_code
    END,
    jsonb_build_object(
        'en',
        CASE p.group_code
            WHEN 'SUPPORT_CATEGORY' THEN initcap(replace(p.item_code, '_', ' '))
            ELSE p.item_code
        END
    ),
    p.sort_order,
    true,
    true
FROM parsed p
ON CONFLICT (group_code, code) DO NOTHING;
```

> **Note on `DEPARTMENT_CODE` → `TRANSACTION_CODE`:** Seed `DEPARTMENT_CODE` rows first (`ROOM`, `TAX`, `FNB`, `MISC`, `PAY`), then insert `TRANSACTION_CODE` rows resolving `parent_item_id` via `SELECT id FROM public.code_items WHERE group_code = 'DEPARTMENT_CODE' AND code = ...` (with GL/tax flags in `metadata`, e.g., `{"gl_account":"4000","taxable":true,"posting_side":"debit"}`).

### 2.3 Security, Privileges & Data-Transfer Integration

1. **Runtime Role (`hotel_app`):** In both `0007_code_setup.sql` and `deploy/db-least-privilege.sql`:
   ```sql
   DO $$
   BEGIN
       IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'hotel_app') THEN
           GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.code_groups TO hotel_app;
           GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.code_items TO hotel_app;
           GRANT USAGE, SELECT, UPDATE ON SEQUENCE public.code_items_id_seq TO hotel_app;
       END IF;
   END;
   $$;
   ```
   Update `deploy/tests/runtime-privileges.sql` to assert `hotel_app` CRUD access on `code_groups` and `code_items`.
2. **Backup & Restore (`hotel-app-be/src/modules/data_transfer/service.rs` & `transfer_import_ddl`):**
   - Add `'public.code_groups'` and `'public.code_items'` to the allowlist inside `public.transfer_import_ddl(...)` (in alphabetical order, matching patch `0004` style) in both `0007_code_setup.sql` and `0001_v1_baseline.sql`.
   - Add `"code_groups"` then `"code_items"` near the top of `TABLE_INSERT_ORDER` in `hotel-app-be/src/modules/data_transfer/service.rs` (before domain tables such as `support_conversations`, `bookings`, `customer_ledgers`), and add `code_setup_cache::invalidate_all(pool)` at the end of restore import.
3. **Seed binary (`hotel-app-be/src/bin/seed/`):** Staging fixtures stay in `800000..899999` (`wipe.rs` cleans any fixture-band `code_items` if added; bootstrap codes seeded by `seed.sql` are left untouched).

### 2.4 Backend Module, Caching, API & Compatibility Shim (`hotel-app-be/`)

#### Module Layout (`hotel-app-be/src/modules/code_setup/`)

- `mod.rs` — exports `routes()` and service helpers; register `pub mod code_setup;` in `hotel-app-be/src/modules/mod.rs` and `.merge(modules::code_setup::routes())` in `hotel-app-be/src/routes/mod.rs::create_router`.
- `models.rs` — `CodeGroup`, `CodeItem`, `PublicCodeGroupDto`, `PublicCodeItemDto`, `CreateCodeGroupInput`, `UpdateCodeGroupInput`, `CreateCodeItemInput`, `UpdateCodeItemInput`, `ReorderCodeItemsInput`.
- `validation.rs` — validates `group_code` regex (`^[A-Z][A-Z0-9_]{1,63}$`), non-empty `code`/`label` (max 64/160 chars), valid locale keys in `labels` (`en`, `ms`, `zh`, `zh-TW`), `effective_to >= effective_from`, and sanitizes `name`, `description`, `label`, `short_code`, and `labels` values via `crate::utils::sanitization::Sanitizer::sanitize_text`.
- `repository.rs` — SQL-only (`param!(N)`, `sql_compat::current_timestamp()`), handles `is_default` toggling inside a transaction (clearing previous `is_default = true` for `group_code` before setting the new default so `uq_code_items_one_default` never collides), and checks cross-table reference counts before allowing hard `DELETE`.
- `service.rs` — orchestrates permissions, transactions, `AuditLog::log_event_tx` (`resource_type = "code_group"` / `"code_item"` using existing `valid_action` values `'create'`, `'update'`, `'delete'`), and cache invalidation.
- `handlers.rs` & `routes.rs` — thin HTTP wrappers.

#### Cache (`hotel-app-be/src/core/code_setup_cache.rs`)

- Mirrors `hotel-app-be/src/core/settings_cache.rs`:
  - `LazyLock<CodeSetupCache>` with `Mutex<HashMap<String, CachedCodeGroup>>` and `ttl` from `config.settings_cache_ttl_secs` (default 30s).
  - Helpers: `get_active_codes(pool, group_code) -> Vec<CodeItem>`, `is_active_code(pool, group_code, code, as_of: NaiveDate) -> bool`, `invalidate_group(pool, group_code)`, `invalidate_all(pool)`.
  - Extend `dispatch()` in `hotel-app-be/src/core/cache_bus.rs` to handle `"codes:*"` (`code_setup_cache::clear_all()`) and `payload.strip_prefix("codes:")` (`code_setup_cache::clear_group(group)`).

#### REST Endpoints & Authorization Matrix

| Method & Path | Auth / Permission Guard | Behavior & Notes |
|---|---|---|
| `GET /api/codes/public` | Unauthenticated | Returns active, currently effective items grouped by `group_code` where `code_groups.is_public = true`, ordered by `sort_order, code`. Optional `?locale=` resolves display label with fallback to `label`. |
| `GET /api/codes/groups` | `settings:read` | Lists all `code_groups` with active/total item counts. |
| `POST /api/codes/groups` | `settings:manage` | Creates a custom `code_group` (`is_system = false`). |
| `PATCH /api/codes/groups/{group_code}` | `settings:manage` | Updates `name`, `description`, `is_public`, `allow_custom_items`, `metadata_schema`; bumps `version`. |
| `GET /api/codes/groups/{group_code}/items` | `settings:read` | Lists items for a group; supports `?include_inactive=true` and `?as_of=YYYY-MM-DD`. |
| `POST /api/codes/groups/{group_code}/items` | `settings:update` (elevated to `settings:manage` if `group.is_system` & `!allow_custom_items`, or financial groups `PAYMENT_METHOD`, `DEPARTMENT_CODE`, `TRANSACTION_CODE`) | Creates item; maps SQLSTATE `23505` (duplicate `(group_code, code)`) to `ApiError::Conflict` (`409`). |
| `PATCH /api/codes/groups/{group_code}/items/{id}` | Same as `POST` above | Updates `label`, `labels`, `short_code`, `parent_item_id`, `sort_order`, `is_default`, `is_active`, `effective_from`, `effective_to`, `metadata`. (`code` itself is immutable when `is_system = true` or referenced.) |
| `POST /api/codes/groups/{group_code}/items/reorder` | `settings:update` (or `settings:manage` for restricted groups) | Batch-updates `sort_order` from ordered `item_ids: Vec<i64>` in one transaction. |
| `DELETE /api/codes/groups/{group_code}/items/{id}` | `settings:manage` | Rejects (`409 Conflict`) if `item.is_system = true` or referenced by domain rows — instructs caller to soft-retire via `is_active = false`. |

#### Backward-Compatibility Shim (`hotel-app-be/src/modules/settings/service.rs`)

Keep existing `/api/settings/*` and `/api/settings/public` contracts 100% intact for web, desktop, and Android (`1.x`) clients:
1. **Reads (`list_system_settings`, `list_public_settings`, `get_rate_codes`, `get_market_codes`):** When assembling `rate_codes`, `market_codes`, `payment_methods`, `guest_titles`, and `support_categories`, project active `code_items` ordered by `(sort_order, code)` into the exact existing JSON string array format (falling back to `system_settings.value` only if the group has zero rows).
2. **Legacy Writes (`update_system_setting` / `reset_system_setting`):** When an admin mutates one of those 5 keys via `PATCH /api/settings/{key}`, validate the JSON string array, write `system_settings`, and inside the same transaction upsert listed codes into `code_items` (`is_active = true`, updating `sort_order = (idx + 1) * 10`) while soft-deactivating (`is_active = false`) non-system codes removed from the array. Publish both `settings:{key}` and `codes:{GROUP_CODE}`.
3. **Deprecation Path for `system_settings.booking_channels`:** Stop exposing `system_settings.booking_channels` as a separate mutable list in UI once `booking_channels` table endpoints are verified as sole source (keep the row readable until V2 to satisfy `expected_system_settings` in `seed.sql`).

---

## 3. Phase 2 Specification: Number Sequences & Effective-Dated Tax/Rate Schedules (`0008_number_sequences_and_effective_schedules.sql`)

### 3.1 Part 2A: Document Number Sequences (`number_sequences` & `number_sequence_counters`)

#### PostgreSQL 19 Schema

```sql
-- ============================================================================
-- Patch 0008 Part 2A: Document Number Sequences
-- ============================================================================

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
```

- **PKs & FKs:**
  - `number_sequences_pkey PRIMARY KEY (seq_code)`
  - `number_sequences_updated_by_fkey FOREIGN KEY (updated_by) REFERENCES public.users(id) ON DELETE SET NULL`
  - `number_sequence_counters_pkey PRIMARY KEY (seq_code, period_key)`
  - `number_sequence_counters_seq_code_fkey FOREIGN KEY (seq_code) REFERENCES public.number_sequences(seq_code) ON DELETE RESTRICT`
- **Trigger:** `update_number_sequences_updated_at` (`update_updated_at_column()`).

#### Atomic, Rollback-Safe Allocator Function

Why a counter table instead of PostgreSQL `SEQUENCE` (`nextval`/`setval`): PostgreSQL `nextval()`/`setval()` changes persist across `ROLLBACK` (documented in `.claude/rules/lessons.md`), which produces gaps on failed checkouts and breaks transactional seed/test resets. An `INSERT ... ON CONFLICT DO UPDATE` row lock on `number_sequence_counters` is atomic across concurrent transactions and **automatically rolls back** if the enclosing booking/invoice transaction fails.

```sql
CREATE OR REPLACE FUNCTION public.next_document_number(
    p_seq_code text,
    p_business_date date DEFAULT CURRENT_DATE
) RETURNS text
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
```

#### Seeding Default Sequences & Backfilling Existing `INVOICE` High-Water Marks

Seed in both `seed.sql` and `0008_number_sequences_and_effective_schedules.sql`:
- `('INVOICE', 'Invoices & City Ledger', 'INV', '-', 'YYYYMM', 'monthly', 4, 1, true)` — produces exact `INV-YYYYMM-XXXX` format.
- `('FOLIO_GF', 'Guest Folio', 'GF', '-', 'YYYYMMDD', 'daily', 6, 1, true)`
- `('FOLIO_MF', 'Master Folio', 'MF', '-', 'YYYYMMDD', 'daily', 6, 1, true)`
- `('FOLIO_CL', 'City Ledger Folio', 'CL', '-', 'YYYYMMDD', 'daily', 6, 1, true)`
- `('FOLIO_GP', 'Group Folio', 'GP', '-', 'YYYYMMDD', 'daily', 6, 1, true)`
- `('FOLIO_AR', 'AR Ledger Folio', 'AR', '-', 'YYYYMMDD', 'daily', 6, 1, true)`
- `('BOOKING', 'Reservations', 'BK', '-', 'YYYYMMDD', 'daily', 6, 1, true)` *(opt-in for sequential booking numbers; existing `bookings/helpers.rs::generate_booking_number_for_date` `BK-YYYYMMDD-<uuid8>` remains default until explicitly toggled so existing tests do not break)*
- `('VOUCHER', 'Promo Vouchers', 'VCH', '-', 'YYYYMM', 'monthly', 5, 1, true)`

**Critical High-Water Mark Migration inside `0008`:** Seed `number_sequence_counters` for `'INVOICE'` from all existing `INV-YYYYMM-NNNN` rows across `invoices UNION ALL customer_ledgers` so upgrading a live database never collides with previously issued invoices:

```sql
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
```

#### Updating `generate_invoice_number()` & `services/invoice_numbers.rs`

- Update `public.generate_invoice_number()` trigger in `0008` and `0001_v1_baseline.sql`:
  ```sql
  IF NEW.invoice_number IS NULL THEN
      NEW.invoice_number := public.next_document_number('INVOICE', CURRENT_DATE);
  END IF;
  RETURN NEW;
  ```
- Update `hotel-app-be/src/services/invoice_numbers.rs`:
  - `next_invoice_number(executor)` executes `SELECT public.next_document_number('INVOICE', CURRENT_DATE)` (`CURRENT_DATE` honors session timezone set by `core/db.rs`, or pass `hotel_today()`).
  - `next_invoice_number_tx(tx)` calls `next_invoice_number(&mut **tx)` — no separate `pg_advisory_xact_lock` + `UNION ALL` scan needed because `number_sequence_counters` row locking serializes concurrent allocators per `(seq_code, period_key)`.
  - Fix the unlocked `next_invoice_number` call in `hotel-app-be/src/modules/bookings/lifecycle.rs` (around line 787) to behave identically inside the active transaction via `next_invoice_number_tx(tx)`.
  - Keep `backfill_missing_booking_invoices` using `public.next_document_number('INVOICE', created_date)` per booking month so backfills also advance `number_sequence_counters`.
  - Keep `generate_folio_number()` untouched by default (or add a guarded opt-in later) because existing ledger tests expect `GF-<YYYYMMDD>-<6-digit id>` tied to `NEW.id`; admins can still view and configure `FOLIO_*` definitions in `number_sequences` for future rollout.

---

### 3.2 Part 2B: Effective-Dated Tax Schedules (`tax_rate_schedules`)

#### PostgreSQL 19 Schema

> **PG19 Critical Constraint:** `effective_period` is `VIRTUAL` (omitting `STORED` per `tests/status_vocabulary.rs`), and `tax_rate_schedules_no_overlap` indexes the direct `daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text)` expression (matching `room_rates_no_overlap` and `channel_*_rules_no_overlap`, because PG19 virtual generated columns cannot be referenced directly in GiST `EXCLUDE` constraints).

```sql
-- ============================================================================
-- Patch 0008 Part 2B: Effective-Dated Tax Schedules (Per-Night Stay Date)
-- ============================================================================

CREATE TABLE IF NOT EXISTS public.tax_rate_schedules (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    tax_code character varying(40) NOT NULL,
    name character varying(120) NOT NULL,
    rate numeric(10,4) NOT NULL,
    rate_type character varying(20) NOT NULL,
    effective_from date NOT NULL,
    effective_to date,
    effective_period daterange GENERATED ALWAYS AS (
        daterange(
            effective_from,
            CASE
                WHEN (effective_to IS NULL) THEN 'infinity'::date
                ELSE (effective_to + 1)
            END,
            '[)'::text
        )
    ) VIRTUAL,
    is_active boolean DEFAULT true NOT NULL,
    notes text,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT tax_rate_schedules_percentage_max_check CHECK ((((rate_type)::text <> 'percentage'::text) OR (rate <= (100)::numeric))),
    CONSTRAINT tax_rate_schedules_per_night_max_check CHECK ((((rate_type)::text <> 'fixed_per_night'::text) OR (rate <= (1000)::numeric))),
    CONSTRAINT tax_rate_schedules_rate_non_negative_check CHECK ((rate >= (0)::numeric)),
    CONSTRAINT tax_rate_schedules_rate_type_check CHECK (((rate_type)::text = ANY ((ARRAY['percentage'::character varying, 'fixed_per_night'::character varying])::text[]))),
    CONSTRAINT tax_rate_schedules_tax_code_check CHECK (((tax_code)::text = ANY ((ARRAY['SERVICE_TAX'::character varying, 'TOURISM_TAX'::character varying])::text[]))),
    CONSTRAINT tax_rate_schedules_window_check CHECK (((effective_to IS NULL) OR (effective_to >= effective_from)))
);
```

- **PK, FKs & GiST Exclusion Constraint:**
  - `tax_rate_schedules_pkey PRIMARY KEY (id)`
  - `tax_rate_schedules_created_by_fkey`, `tax_rate_schedules_updated_by_fkey` → `public.users(id) ON DELETE SET NULL`
  - `tax_rate_schedules_no_overlap EXCLUDE USING gist (tax_code WITH =, daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text) WITH &&) WHERE (is_active)`
- **Index:** `idx_tax_rate_schedules_lookup ON public.tax_rate_schedules USING btree (tax_code, effective_from DESC) WHERE is_active`
- **Trigger:** `update_tax_rate_schedules_updated_at` (`update_updated_at_column()`).

#### SQL Resolution Functions (Per-Night Stay Date Policy)

```sql
CREATE OR REPLACE FUNCTION public.resolve_tax_rate(
    p_tax_code text,
    p_date date DEFAULT CURRENT_DATE
) RETURNS numeric
LANGUAGE plpgsql
STABLE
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

CREATE OR REPLACE FUNCTION public.calculate_tourism_tax_for_stay(
    p_check_in date,
    p_check_out date
) RETURNS numeric
LANGUAGE sql
STABLE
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
```

**Edge-case behavior locked by `calculate_tourism_tax_for_stay`:**
- **Standard multi-night stay** (`2026-12-30` to `2027-01-02`, 3 nights): evaluates `2026-12-30`, `2026-12-31`, `2027-01-01`. If TTx changes from `10` to `15` on `2027-01-01`, total = `10 + 10 + 15 = 35.00`.
- **Day-use / same-day stay** (`check_out_date = check_in_date`): `GREATEST(p_check_out - 1, p_check_in) = p_check_in`, matching existing `GREATEST((check_out_date - check_in_date), 1)` (1 billable night on `check_in_date`).

#### Updating Triggers & Night Audit

1. **`public.enforce_booking_tourism_tax()`** (in `0008` and `0001_v1_baseline.sql`):
   ```sql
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
   ```
2. **`public.run_night_audit(p_audit_date, p_user_id)`** (in `0008` and `0001_v1_baseline.sql`):
   Replace the `SELECT CAST(value AS DECIMAL) / 100.0 ... FROM system_settings WHERE key = 'service_tax_rate'` block with:
   ```sql
   v_tax_rate := COALESCE(public.resolve_tax_rate('SERVICE_TAX', p_audit_date), 8) / 100.0;
   ```
3. **Seed Baseline Schedules in `0008` and `seed.sql`:**
   For each of `'SERVICE_TAX'` (from `system_settings.service_tax_rate`, fallback `8`) and `'TOURISM_TAX'` (from `system_settings.tourism_tax_rate`, fallback `10`), insert an initial active row (`effective_from = DATE '2000-01-01'`, `effective_to = NULL`) only if no row for that `tax_code` exists yet (`WHERE NOT EXISTS (SELECT 1 FROM public.tax_rate_schedules WHERE tax_code = ...)`). Live databases immediately inherit their exact active rates without altering any existing calculation.

#### Rust Integration (`src/core/tax_schedule_cache.rs` & `src/modules/tax_schedules/`)

- **Cache (`src/core/tax_schedule_cache.rs`):** Caches active `tax_rate_schedules` rows (small table, ~2–20 rows) with `settings_cache_ttl_secs` TTL; invalidated on `"tax_schedules"` over `core::cache_bus::CACHE_CHANNEL`.
  - Expose `resolve_service_tax_rate_for_date(pool, date: NaiveDate) -> Decimal` and `calculate_tourism_tax_for_stay(pool, check_in: NaiveDate, check_out: NaiveDate) -> Decimal`.
- **Call Sites to Update:**
  - `modules/bookings/lifecycle.rs` (`canonical_tourism_tax_for_guest*`, `create_booking_handler`)
  - `modules/bookings/credits.rs` & `modules/bookings/group_create.rs`
  - `modules/guest_booking/service.rs`
  - `modules/night_audit/repository.rs` (`service_tax_rate` resolved for `audit_date`)
  - `modules/analytics/repository.rs` & `modules/analytics/channel_net_revenue.rs` (resolved per booking check-in / audit date rather than global scalar)
- **Bidirectional Compatibility Bridge with `system_settings`:**
  - **Admin updates `service_tax_rate` or `tourism_tax_rate` via legacy `PATCH /api/settings/{key}`:** Requires `settings:manage` (already enforced in `settings/service.rs`). Inside one transaction:
    1. Read `today = core::db::hotel_today(&mut *tx).await?`.
    2. Find the currently active schedule covering `today`. If its `effective_from == today`, update its `rate` in place; if `effective_from < today`, close it by setting `effective_to = today - 1` and insert a new active row (`effective_from = today`, `effective_to = NULL`, `rate = new_rate`). Historical dates `< today` keep their historical rate!
    3. Update `system_settings` and invalidate both `settings:{key}` and `tax_schedules`.
  - **Admin creates/updates/activates a `tax_rate_schedules` row via `/api/tax-schedules`:** If the mutated schedule covers `hotel_today()`, sync its rate back to `system_settings.service_tax_rate` / `tourism_tax_rate` and invalidate `settings:{key}` + `tax_schedules`.

---

### 3.3 Part 2C: Non-Overlap GiST Exclusion Guards on Rate & Channel Rule Tables

`public.room_rates` has no `priority` column, whereas `public.channel_pricing_rules` and `public.channel_commission_rules` intentionally support layered rules with distinct `priority` values (verified in `hotel-app-be/src/bin/seed/sections/channels.rs`). Add `btree_gist` exclusion constraints that prevent ambiguous **same-key / same-priority** overlaps while preserving multi-priority overrides:

| Table | `EXCLUDE USING gist` Definition | Notes |
|---|---|---|
| `public.room_rates` | `EXCLUDE USING gist (rate_plan_id WITH =, room_type_id WITH =, daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text) WITH &&)` | Prevents two prices for the same `(rate_plan_id, room_type_id)` on the same date. |
| `public.channel_pricing_rules` | `EXCLUDE USING gist (channel_id WITH =, COALESCE(room_type_id, (0)::bigint) WITH =, COALESCE(rate_plan_id, (0)::bigint) WITH =, priority WITH =, daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text) WITH &&) WHERE (is_active)` | Allows base rule (`priority = 0`) + override (`priority = 10`), rejects ambiguous ties at equal scope & priority. |
| `public.channel_commission_rules` | `EXCLUDE USING gist (channel_id WITH =, priority WITH =, daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text) WITH &&) WHERE (is_active)` | Same-priority overlap guard per channel for active commission rules. |

#### Preflight Conflict Diagnostic in Patch `0008` & Rust `23P01` Error Mapping

- **Preflight in `0008`:** Before executing `ALTER TABLE ... ADD CONSTRAINT ... EXCLUDE`, run a `DO $$` check over `room_rates`, `channel_pricing_rules`, and `channel_commission_rules` that queries self-joins for existing overlapping pairs and `RAISE EXCEPTION 'Cannot add % overlap constraint; resolve conflicting row ids first: %', ...` with the exact conflicting `(id_a, id_b)` list if any live database has dirty pre-existing overlaps.
- **Rust `ApiError::Conflict` mapping:** In `modules/rates/`, `modules/booking_channels/`, and `modules/tax_schedules/`, inspect `sqlx::Error::Database(db_err)` for `db_err.code().as_deref() == Some("23P01")` (`exclusion_violation`) and return `ApiError::Conflict(...)` (`409 Conflict`) with a clear message naming the overlapping effective date window.

---

### 3.4 Phase 2 Security, Privileges, Data-Transfer & API Endpoints

1. **Runtime Role (`hotel_app`):** Grant `SELECT, INSERT, UPDATE, DELETE` on `public.number_sequences`, `public.number_sequence_counters`, and `public.tax_rate_schedules`, plus `USAGE, SELECT, UPDATE` on `tax_rate_schedules_id_seq` in `0008` and `deploy/db-least-privilege.sql`. Ensure `next_document_number`, `resolve_tax_rate`, and `calculate_tourism_tax_for_stay` pin `SET search_path TO 'pg_catalog', 'public', 'pg_temp'` (ADR 017).
2. **Data Transfer (`transfer_import_ddl` + `TABLE_INSERT_ORDER`):**
   - Add `'public.number_sequences'`, `'public.number_sequence_counters'`, and `'public.tax_rate_schedules'` to `transfer_import_ddl` allowlist.
   - Add `"number_sequences"`, `"number_sequence_counters"`, and `"tax_rate_schedules"` to `TABLE_INSERT_ORDER` in `hotel-app-be/src/modules/data_transfer/service.rs` (after `users`, before `bookings`/`invoices`/`customer_ledgers`), and invalidate `tax_schedule_cache` on restore.
3. **Phase 2 REST Endpoints (`hotel-app-be/src/modules/number_sequences/` and `src/modules/tax_schedules/`):**
   - `GET /api/number-sequences` (`settings:read`) — returns sequence definitions + current active `period_key` counter + live formatted preview (`sample_next`).
   - `PATCH /api/number-sequences/{seq_code}` (`settings:manage`) — updates `prefix`, `separator`, `date_format`, `reset_period`, `pad_length`, `next_start_value` (with validation that `next_start_value` cannot jump backwards below active counter unless reset period changes, or warns clearly) + `AuditLog`.
   - `GET /api/tax-schedules` (`settings:read`; optional `?tax_code=SERVICE_TAX|TOURISM_TAX`) — lists schedules ordered by `tax_code, effective_from DESC`.
   - `POST /api/tax-schedules` (`settings:manage`) — creates schedule (`23P01` → `409`), syncs `system_settings` if active today, publishes `tax_schedules` + `settings:*`, logs audit event.
   - `PATCH /api/tax-schedules/{id}` (`settings:manage`) — updates/deactivates future or current schedule (prevents mutating historical schedules whose `effective_to < hotel_today()` unless deactivating with audit trail, or require explicit confirmation), syncs `system_settings`, publishes cache invalidation.
   - `GET /api/tax-schedules/preview?check_in=YYYY-MM-DD&check_out=YYYY-MM-DD` (`bookings:read` or `settings:read`) — returns per-night breakdown (`[{ date, tourism_tax, service_tax_rate }]`) for booking/checkout UI previews.

---

## 4. React Admin UI Specification (`hotel-web-fe/`)

All UI code follows **ADR 006** (TanStack Query + `src/api/client.ts` `ky` instance, never raw `fetch`), **ADR 011** (TanStack Router + `src/navigation/routeRegistry.tsx`), **ADR 012** (`Intl` across `en`, `ms`, `zh`, `zh-TW`), `--hotel-*` design tokens (`src/theme/tokens.ts`), shared `DataTable` / `PageHeader` / `EmptyState`, and `src/utils/date.ts` (never `toISOString().split`).

### 4.1 Frontend File Structure

- `hotel-web-fe/src/api/queryKeys.ts` — add `codeSetup`, `numberSequences`, and `taxSchedules` query key factories.
- `hotel-web-fe/src/features/code-setup/`:
  - `api.ts` — `ky` wrappers for `/api/codes/*`
  - `types.ts` — `CodeGroup`, `CodeItem`, `PublicCodeMap`, `CreateCodeItemPayload`, `UpdateCodeItemPayload`
  - `hooks/useCodeSetup.ts` — TanStack Query hooks + optimistic/invalidation mutations (invalidating both `queryKeys.codeSetup.*` and `queryKeys.settings.*` for bridged keys)
  - `components/CodeGroupList.tsx` — left-hand filterable group directory showing system vs custom badges and active counts
  - `components/CodeItemTable.tsx` — `DataTable`-based item list with active/inactive filter, localized label preview, default star toggle, drag/arrow reorder, and effective window chips
  - `components/CodeItemDialog.tsx` — create/edit dialog with `en`/`ms`/`zh`/`zh-TW` label inputs, `short_code`, optional `parent_item_id` selector (for `TRANSACTION_CODE`), `effective_from`/`effective_to` pickers (using `utils/date.ts`), and JSON metadata editor
  - `pages/CodeSetupPage.tsx` — unified **Master Setup** administration page with tabs:
    1. **Code Setup** (`CodeGroupList` + `CodeItemTable`)
    2. **Document Sequences** (`NumberSequencesTab` from `src/features/number-sequences/`)
    3. **Tax Schedules** (`TaxSchedulesTab` from `src/features/tax-schedules/`)
- `hotel-web-fe/src/features/number-sequences/`:
  - `api.ts`, `types.ts`, `hooks/useNumberSequences.ts`, `components/NumberSequencesTab.tsx`, `components/NumberSequenceEditDialog.tsx` (live preview chip e.g. `INV-202612-0001`).
- `hotel-web-fe/src/features/tax-schedules/`:
  - `api.ts`, `types.ts`, `hooks/useTaxSchedules.ts`, `components/TaxSchedulesTab.tsx`, `components/TaxScheduleDialog.tsx` (surfaces `409 Conflict` overlap messages inline; warns when scheduling changes affecting future stays).

### 4.2 Navigation, Settings Integration & i18n

1. **Routing:** Register `/admin/code-setup` in `hotel-web-fe/src/routes/` and `hotel-web-fe/src/navigation/routeRegistry.tsx` under `navGroup: 'administration'`, `policyId: 'settings'` (or dedicated route policy if seeded later) gated on `settings:read` / `settings:manage`.
2. **`SettingsPage.tsx` & `hotelSettings.ts` Cleanup:**
   - Replace raw chip/string editors for `rate_codes`, `market_codes`, `payment_methods`, `guest_titles`, and `support_categories` in `SettingsPage.tsx` with summary cards linking directly to `/admin/code-setup?group=...` (keeping `PATCH /api/settings/{key}` working via the backend shim for any older cached client).
   - Add a **"Manage Tax Schedules"** link/badge beside `service_tax_rate` and `tourism_tax_rate` in `SettingsPage.tsx`.
   - Update `hotelSettings.ts` + public bootstrap hooks to hydrate public code lists from `GET /api/codes/public?locale=<activeLocale>`, keeping `DEFAULT_SETTINGS` only as a last-resort offline fallback.
3. **Internationalization:** Add translation keys across all four locale bundles (`en`, `ms`, `zh`, `zh-TW`) under `hotel-web-fe/src/i18n/resources/<locale>/admin.json` (or a registered `codeSetup` namespace).

---

## 5. Cross-Cutting Integration Checklist & Rollout Order

Follow the mandatory checklist from `.claude/rules/00-diagnosis.md` (Leak #3) and [../../hotel-app-be/database/README.md](../../hotel-app-be/database/README.md):

1. **Schema & Patches (must land together, LF line endings via `.gitattributes`):**
   - Update `hotel-app-be/database/postgres/migrations/0001_v1_baseline.sql` in `pg_dump` order (table bodies → PKs/UNIQUEs → FKs/EXCLUDEs → indexes → functions/triggers → `transfer_import_ddl`).
   - Update `hotel-app-be/database/postgres/seed.sql` inside its single transaction to seed the 19 `code_groups`, default `code_items`, 8 `number_sequences`, and initial `tax_rate_schedules`.
   - Create `hotel-app-be/database/postgres/patches/0007_code_setup.sql` and `0008_number_sequences_and_effective_schedules.sql`.
   - Register both patches with `sha256:` checksums in:
     - `hotel-app-be/database/postgres/patches/manifest.tsv`
     - `deploy/deploy.sh` (allowlist + copy)
     - `deploy/deploy-staging.sh` (allowlist + copy)
     - `.github/workflows/deploy.yml`
     - `.github/workflows/deploy-staging.yml`
   - Update `deploy/db-least-privilege.sql` and `deploy/tests/runtime-privileges.sql`.
2. **Schema Convergence Proof (Required):**
   - Using macOS embedded PG19 (`hotel-desktop/src-tauri/pgsql/bin/`):
     - Scratch-install A: new `0001_v1_baseline.sql` + new `seed.sql` + `apply-patches.sh`.
     - Scratch-install B: previous `0001_v1_baseline.sql` + previous `seed.sql` + `apply-patches.sh` (including `0007` and `0008`).
     - Run `pg_dump --schema-only --no-owner --no-privileges` on both (stripping `\restrict`/`\unrestrict` lines), confirm non-trivial line counts and presence of `code_groups`, `code_items`, `number_sequences`, `number_sequence_counters`, `tax_rate_schedules`, and assert **zero diff**.
3. **Desktop Mirror Sync:**
   - Run `bun run sync:resources` inside `hotel-desktop/` and verify `make db-mirror-check` passes (matching `hotel-desktop/src-tauri/database/postgres/` byte-for-byte).
4. **Backend Code & OpenAPI:**
   - Implement `core/code_setup_cache.rs`, `core/tax_schedule_cache.rs`, `cache_bus.rs` dispatch branches, `modules/code_setup/`, `modules/number_sequences/`, `modules/tax_schedules/`, `services/invoice_numbers.rs` updates, `modules/settings/service.rs` compatibility bridge, `modules/data_transfer/service.rs` `TABLE_INSERT_ORDER`, and `bookings`/`night_audit`/`analytics` tax call sites.
   - Regenerate `docs/api/openapi.json` via `HOTEL_APP_UPDATE_OPENAPI=1 cargo test --all-features --test openapi_drift`.
5. **Frontend & Translations:**
   - Implement `code-setup`, `number-sequences`, `tax-schedules` features, router/registry wiring, `SettingsPage.tsx` updates, and 4-locale i18n bundles.
6. **Verification Gate Matrix (run after final edit):**
   - **Backend live-PG integration tests** (`DATABASE_URL` set; confirm non-zero wall-clock time, not `0.00s` skipped pass):
     - `code_setup_lifecycle`: group/item CRUD, default uniqueness, soft-retire, `support_conversations` trigger allows status updates on retired category while rejecting new inserts with inactive category, settings compatibility shim round-trip, `cache_bus` invalidation.
     - `number_sequences_concurrency`: concurrent `next_document_number('INVOICE')` across parallel Tokio tasks (zero collisions), rolled-back transaction does **not** leak counter increments, high-water mark seeding preserves continuity above existing `invoices`/`customer_ledgers`.
     - `tax_schedules_per_night`: single-rate stay, cross-boundary stay spanning rate change (`check_in` before effective date, `check_out` after), day-use (`check_in == check_out`), `run_night_audit` historical date resolution, `409` on overlapping schedule (`23P01`), legacy `PATCH /api/settings/service_tax_rate` splits schedule at `hotel_today()` without altering past dates.
     - `rate_rule_overlap_guards`: `room_rates` rejects overlapping dates; `channel_pricing_rules` & `channel_commission_rules` allow multi-priority overlap while rejecting same-priority overlap (`23P01` → `409`).
     - Existing catalog/contract suites: `postgres_patch_catalog`, `postgres_patch_lifecycle`, `status_vocabulary`, `openapi_drift`, `data_transfer_import`.
   - **Backend static gates:** `cargo fmt --check && cargo clippy --all-features -- -D warnings`.
   - **Frontend gates:** `bun run typecheck && bun run lint:strict && bun run test && bun run build` (with Vitest suites for `CodeSetupPage`, `NumberSequencesTab`, `TaxSchedulesTab`, and `SettingsPage`).
   - **Docs / CI parity:** `make docs-check` and `make db-mirror-check`.

---

## 6. Known Pitfalls & Implementation Guardrails

1. **`effective_period` is `VIRTUAL` (omit `STORED`) with direct `daterange(...)` GiST exclusion:** `tests/status_vocabulary.rs` enforces that the PG19 baseline omits `STORED` generated columns. Keep `effective_period` as `VIRTUAL` (no `STORED` keyword) and express `tax_rate_schedules_no_overlap` over the direct `daterange(effective_from, CASE WHEN (effective_to IS NULL) THEN 'infinity'::date ELSE (effective_to + 1) END, '[)'::text)` expression, matching `room_rates_no_overlap` and `channel_*_rules_no_overlap`.
2. **Match `pg_dump` expression spelling verbatim:** Use `((col)::text = ANY ((ARRAY['a'::character varying, 'b'::character varying])::text[]))` in both `0001_v1_baseline.sql` and patches `0007`/`0008`, or `pg_dump --schema-only` convergence diffs report false drift.
3. **Never touch the frozen V1 baseline checksum token:** `seed.sql` and `patches/_begin.sql` share a frozen V1 lineage token (`sha256:1149266e...`); do not recompute it from `0001_v1_baseline.sql`.
4. **Runtime-only SQLx checking (`param!(N)` & `sql_compat`):** Never use literal `$1`/`NOW()`/`CURRENT_DATE` in Rust SQL; use `param!(N)`, `sql_compat::current_timestamp()`, `sql_compat::current_date()`, `core/db.rs::hotel_today`, and `decimal_to_db`. Every new `#[derive(FromRow)]` struct over `NaiveDate`, `DateTime<Utc>`, `Decimal`, or `serde_json::Value` **must** have a live-PG test that executes and decodes it.
5. **Preserve `audit_logs.valid_action` & `Sanitizer`:** Audit mutations on `code_groups`, `code_items`, `number_sequences`, and `tax_rate_schedules` using existing `valid_action` verbs (`'create'`, `'update'`, `'delete'`) so `audit_logs` inserts never violate `valid_action`, and sanitize all free-text fields via `Sanitizer::sanitize_text`.
6. **Preflight before adding `EXCLUDE` constraints in `0008`:** Live databases may already contain duplicate/overlapping `room_rates` or equal-priority `channel_*_rules`. Run a clear diagnostic check first so operators know which IDs to resolve rather than hitting a raw `23P01` migration abort.
