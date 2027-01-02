# Architecture Overview

Canonical architecture reference for the Hotel Property Management System (`2026-12-16`). It consolidates system layers, request/database/reservation/payment/realtime flows, the gRPC-Web transport, and the Guest Relations CRM boundary into one document. Architectural rationale lives in [decision-records.md](decision-records.md); setup commands live in [../development.md](../development.md).

## System overview

Four deployment surfaces share one Rust + PostgreSQL backend:

- **Staff web application (`hotel-web-fe/`)** — front-desk and back-office operations: bookings, rooms, housekeeping, maintenance, utilities, events & banquets, night audit, invoicing, ledgers, payments, promotions/vouchers, eKYC review, communications, loyalty, reports, and administration.
- **Guest portal & landing (`hotel-web-fe/`, `guest.html` & `salim-inn/`)** — public landing page, anonymous single/multi-room booking, pre-check-in, eKYC submission, payments, loyalty, support, and legal pages.
- **Desktop application (`hotel-desktop/`)** — the same web frontend and backend packaged with Tauri 2 and an embedded PostgreSQL (`19beta2`), for on-premise/offline operation.
- **Native Android staff application (`hotel-android/`)** — native Kotlin + Jetpack Compose Material 3 app for front-desk, housekeeping, maintenance, payment approval, eKYC review, guest CRM, night-audit preview, and offline-capable operations.

Major user roles span staff hierarchies (`super_admin`, `manager`, `admin`, and operational/audit roles), companies with city-ledger accounts, and guests.

## High-level architecture & request flows

### Web & Caddy request flow

```text
Browser (React / MUI / TanStack Router and Query)
  └─ src/api/client.ts (ky, bearer token, refresh cookie, retries)
      └─ Vite proxy in development / Caddy in production
          └─ Axum routes — CORS, rate limits, security headers
              └─ require_auth + check_permission (route layer)
                  └─ handlers (thin)
                      └─ services (business logic)
                          └─ repositories (SQL only)
                              └─ PostgreSQL
```

In production the edge has two hops: **Caddy** terminates TLS and applies security headers, then splits by path — `/api/*`, `/uploads/*`, `/health`, `/ws*`, and `/hotel.*` go to `backend:3030`, and everything else goes to `frontend:80`, an **nginx:1.31-alpine** container serving three built documents (`hotel-web-fe/Dockerfile`, `hotel-web-fe/nginx.conf`, with nginx gzip disabled in favor of precompressed assets / Caddy edge compression): the staff SPA (`index.html`), the guest portal (`guest.html`), and the public landing page (`salim-inn/index.html`). nginx answers a cookie-less request for `/` with a 302 redirect to `/salim-inn/` (what crawlers and link previewers see). `deploy/Caddyfile`, `deploy/deploy.sh` (preserving VPS resource overlays), and `deploy/deploy-staging.sh` all align `@backend` with `PROXY_PREFIXES` in `hotel-web-fe/vite.config.ts` (`/api`, `/uploads`, `/health`, `/ws`, `/hotel.`), enforce `trusted_proxies_strict` + `Cf-Connecting-Ip`, redact canonical sensitive headers (`Sec-Websocket-Protocol`, `X-Booking-Access-Token`, `X-Step-Up`, etc.) and URI tokens from access logs, and cap `@backend` request bodies at `15MB` (`260MB` for `/api/data-transfer/import/uploads`). Staging enables `VITE_GRPC_CONTEXTS=rooms,housekeeping,maintenance,guests`, while production keeps flags off by default for controlled opt-in rollout.

Three transports share the single Axum process:

- **REST/JSON under `/api`** — the primary contract for web, desktop, and Android.
- **gRPC + gRPC-Web (Connect)** — tonic services merged into the same router at `/hotel.<package>.<Service>/<Method>` plus health and dev-only-by-default reflection (`GRPC_REFLECTION_ENABLED`) (ADR 014).
- **WebSocket** — staff data-change notifications and availability, loyalty, and support sockets (ADR 015). There is no SSE endpoint.

### Desktop flow

```text
Tauri webview
  └─ Tauri IPC (get_status / backend-ready event)
      └─ backend sidecar on a dynamically probed 127.0.0.1 port
          └─ bundled PostgreSQL under src-tauri/pgsql/
```

Desktop mode is signalled by `HOTEL_DESKTOP_MODE`. The webview learns the backend port via Tauri IPC; the sidecar receives an explicit `ALLOWED_ORIGINS` list (`tauri://localhost` / `http://tauri.localhost`), pins `BACKEND_PORT` when `DESKTOP_INSTANCE_NONCE` is set (`X-Desktop-Instance`), and enforces per-launch `DESKTOP_CLIENT_TOKEN` (`X-Desktop-Client-Token`) plus strict localhost `Host` validation via `enforce_desktop_local_guard`. Embedded PostgreSQL initializes via baseline → seed → patch catalog (`src-tauri/src/postgres/patches.rs`).

> **Engine versions differ by surface.** Server/Docker/CI run `postgres:19beta3`; the desktop bundle is **19beta2**, pinned by `CONFIGURED_POSTGRES_BUILD_IDENTITY` in `hotel-desktop/src-tauri/src/postgres.rs` and enforced by `hotel-desktop/scripts/provision-pgsql.mjs`. The bundled `pgsql/` tree is git-ignored and provisioned locally. Bumping it requires re-provisioning and a data-directory rebuild ("Restore from backup"). 19 Beta 4 reverted SQL/PGQ and `SPLIT/MERGE PARTITION`; historical pre-fold patches 0015/0016 (now folded into `0001_v1_baseline.sql`) removed both from the schema, so ensure any pre-fold `19beta3` database has converged before dump-and-restore ([../guides/deployment.md](../guides/deployment.md#postgresql-engine-upgrade-dump-and-restore)).

### Android staff flow

```text
Android App (Kotlin / Jetpack Compose M3)
  └─ AppContainer (Retrofit + OkHttp + TokenAuthenticator + EncryptedCookieJar)
      └─ Direct HTTPS (saliminn.my in release) / configurable URL (10.0.2.2:3030 in debug)
          └─ Backend REST API (/api/*) + Staff WebSocket (/api/updates/socket)
  └─ SQLite cache & OfflineOpsCoordinator ──▶ WorkManager (SyncPendingMutationsWorker)
  └─ Glance Home Widget (HotelOpsWidget) ──▶ WorkManager (WidgetRefreshWorker)
```

Authentication uses in-memory JWT access tokens plus an AES-GCM encrypted refresh cookie store backed by Android Keystore (`EncryptedCookieJar`), Credential Manager passkeys/saved credentials, cold-launch `BiometricPrompt` lock, and an explicit guard blocking guest-only accounts (`isGuestOnlyAccount`).

## Repository structure

```text
hotel-app-be/      Rust 1.95.0 backend (Axum 0.8, SQLx 0.9, tonic 0.14, PostgreSQL 19)
hotel-wasm/        Rust WebAssembly workspace (core pricing/eKYC, krilla PDF, KTX2/Zstd, 3D splats)
hotel-web-fe/      React 19 + TypeScript ~6.0 frontend (Vite 8, MUI 9, TanStack)
hotel-desktop/     Tauri 2 desktop wrapper (Rust sidecar + embedded PostgreSQL)
hotel-android/     Kotlin 2.4.21 / Jetpack Compose Material 3 native Android staff app
docs/              Consolidated documentation (index: docs/README.md)
proto/             gRPC contract of record (buf v2 module)
deploy/            Shared Compose file (prod/staging), Caddyfile, DB least-privilege SQL, deploy scripts
scripts/           Repo gates: doc links, desktop DB mirror, WASM mirror, proto mirror, gRPC bench
infra/             Terraform OCI Always Free dev environment
.github/workflows/ CI, Android CI, security, desktop packaging, Docker, and deploy pipelines
```

There is no root workspace: each project owns its manifest, lockfile, and toolchain commands.

## Backend architecture

`hotel-app-be/src/`:

```text
modules/<domain>/  Domain modules — routes.rs, handlers.rs, service.rs,
                   repository.rs, models.rs, plus domain-specific files
                   (queries.rs, validation.rs, schedulers, clients) as needed
grpc/              tonic service adapters (rooms, room types, housekeeping,
                   maintenance, guests, bookings, payments, ledgers) + generated pb code;
                   delegates to the same service/repository layer as the REST handlers
routes/mod.rs      Router composition (.merge per module) + shared extractors
services/          Cross-domain services only: audit, account_emails,
                   google_identity, invoice_numbers
repositories/      Cross-domain persistence only: audit, invoice_numbers
models/            Cross-domain DTOs only: audit, common, row_mappers
core/              Auth, DB pool, errors, middleware, rate limiting, RBAC/settings caches
utils/             Small pure helpers (sanitization, dates)
bin/               seed/ (deterministic demo dataset, `make db-seed`),
                   hash_password, fix_password; server entrypoint is main.rs
database/postgres/ Baseline, seed, and the checksum-verified patch catalog
```

Fifty-three domain directories live in `modules/<domain>/` — 50 are merged under `/api` in `routes/mod.rs::create_router` (including `utilities` and `events`), `platform` exposes loopback-only `/platform/{manifest,health,summary}` endpoints, and `consent` and `booking_groups` are internal routeless modules.

Cross-cutting machinery:

- `core/auth.rs` — session-bound JWT issue/verify (`enforce_active_session` + `SESSION_CACHE_TTL_SECS=5` cache), bcrypt hashing (72-byte cap), TOTP secret encryption at rest (`TOTP_ENCRYPTION_KEY`, required in all non-development environments: `staging`/`production`), passkey support, and refresh-token rotation with `refresh_token_history` multi-rotation reuse revocation.
- `core/middleware.rs` & `core/rbac_cache.rs` — `require_auth`, `check_permission`; `<resource>:manage` implies all actions on that resource except when overridden by an active `user_permissions` `deny` row. `user_permissions` supports `effect` (`allow`/`deny`) and `expires_at` alongside `user_roles.expires_at` and `team_members.expires_at`, with `RbacCache` capping per-user TTL at the soonest grant expiry.
- `core/db.rs` — pool creation (`DATABASE_MAX_CONNECTIONS >= 4`), per-connection hotel timezone from `system_settings.timezone`, `hotel_today()` business-day helper, decimal/UUID helpers.
- `core/rate_limiter.rs` — shared fixed-window limiter over `rate_limit_buckets` (multi-replica safe; supersedes ADR 005).
- `services/audit.rs` — append-only audit log called from mutating handlers.
- Background loops spawned in `main.rs` via `core::leader::spawn_exclusive_multiplexed` over one dedicated non-pooled advisory-lock connection: night audit, payment receipts, unpaid online-hold release (including daily arrival-day hold reconciliation at `new_reservation_visible_time`), communications campaign scheduler, conditional `comms_worker` (spawned only when `SMTP_HOST` + `SMTP_FROM_EMAIL` are set), and `maintenance` (10-min `rate_limit_buckets` prune + hourly `session_retention`, expired passkey/2FA challenges, 30-day eKYC/support idempotency keys, and abandoned `data_transfer` staged uploads). `core::cache_bus::spawn_listener_url` runs on its own dedicated non-pooled connection to invalidate RBAC, settings, and active-session caches and rebroadcast WebSocket domains via `pg_notify`.
- Error handling: `ApiError` variants map to HTTP status + JSON body (`{"error": ..., "code"?: ...}`); internal details stay in server logs.

## Frontend architecture

`hotel-web-fe/src/`:

```text
index.tsx           Entry: providers (QueryClient, Theme, Auth, i18n)
App.tsx / routes/   TanStack Router file routes (routeTree.gen.ts generated)
router/             RootLayout, route guards, registry→router rendering
navigation/         routeRegistry.tsx — 60 lazy page definitions driving sidebar & routing
features/<domain>/  34 feature modules: components/, hooks/, api.ts, utils, types
api/                client.ts (ky), grpc/, gen/ Connect-ES stubs, 35 <domain>.service.ts
auth/               AuthContext (session state, permissions, in-memory token store)
components/         Shared UI (data-table, dialogs, layout, common, charts)
hooks/              Shared hooks (useApi, usePermissions, useOnlineStatus, sockets, …)
guest/              Guest-facing app shell — separate `guest.html` Vite entry
desktop/            Tauri runtime helpers (service gate, IPC bridge)
theme/              MUI theme, semantic tokens & seasonal themes (see ../design-system.md)
i18n/               In-house Intl-based i18n engine + JSON locale bundles (33 namespaces)
utils/              date.ts, errorMessage, errorReporter, pagination, sanitization, …
```

- Server state: TanStack Query; deliberately no client-state library (ADR 006). Auth state lives in `AuthContext`; route state in the router.
- Routing: register pages in both `src/routes/` and `src/navigation/routeRegistry.tsx`.
- HTTP: all requests go through `src/api/client.ts` (in-memory access token, HttpOnly refresh cookie, idempotent-GET retry, single-flight refresh-and-retry on 401, `Retry-After` honored). Never call `fetch` directly.
- UI: MUI 9 + Emotion; shared `DataTable` on TanStack Table 9; charts via Nivo wrapped in `src/components/charts/` (`HotelBarChart`, `HotelLineChart`, `HotelPieChart`, `HotelSparkline`); PDFs via off-thread `hotel-erp-wasm` (`krilla` + `skrifa` + `qrcodegen`) in `src/wasm/pdf.worker.ts`; `OfflineBanner` via `useOnlineStatus`; PII-scrubbing `reportClientError` wired to `ErrorBoundary`.
- i18n: `useTranslation(ns)` → `{ t, tOr, locale, setLocale }` backed by `Intl` (ADR 012; see [../guides/internationalization.md](../guides/internationalization.md)).

## Android architecture (`hotel-android/`)

```text
app/src/main/java/com/hotelapp/staff/
  HotelStaffApp.kt    Application + manual DI AppContainer wiring network, storage, sync, notifications
  MainActivity.kt     Single-activity Compose host, SplashScreen, BiometricPrompt lock, deep-link routing
  core/               auth, config (DataStore), design (M3 theme/tokens), format, network (OkHttp/Retrofit/WS),
                      notifications (NotificationManager), print (PrintManager), storage (SQLite), sync (WorkManager), ui
  data/               api/ (19 Retrofit interfaces), dto/ (kotlinx.serialization), repository/ (18 repositories)
  feature/            20 screens/flows: auth, bookings, concierge, dashboard, ekyc, events, guests,
                      housekeeping, lostfound, maintenance, more, nightaudit, notifications, payments,
                      rooms, search, server, shifts, support, utilities
  navigation/         AppDestination routes, HotelNavHost (strict RBAC + deep-link validation)
  widget/             Glance home-screen operational summary widget + WidgetRefreshWorker
```

See [../guides/android.md](../guides/android.md) for the complete Android implementation, security, offline sync, and build/test guide.

## Database architecture

PostgreSQL is the only engine (ADR 002), and the schema is the source of truth (ADR 010):

```text
database/postgres/migrations/0001_v1_baseline.sql   (V1 baseline, fresh installs)
  → database/postgres/seed.sql                       (one-time seed, self-validating)
      → database/postgres/patches/                   (manifest.tsv-ordered, sha256-verified)
```

- Every additive schema change lands in **both** the baseline (fresh installs) and a new catalog patch (installed DBs). Only files registered in `patches/manifest.tsv` (generation 1; `0002–0038` folded on `2026-11-29` and `0002–0006` folded on `2026-12-05`; active post-fold patches `0002–0007` / `1.2–1.7`, head `0007_six_domains_enhancement.sql`) execute, and shipped versions/checksums are immutable; `deploy/deploy{,-staging}.sh` automatically converge and retire verified pre-fold `1.2..1.37/38` and `1.2..1.6` lineages before applying post-fold patches.
- Production and staging split database privileges (`deploy/db-least-privilege.sql`, ADR 017): `hotel_admin` owns the schema and runs baseline/patches/backups, while the backend runtime connects as least-privilege `hotel_app` using only two allowlisted `SECURITY DEFINER` runtime capabilities (`public.transfer_import_ddl` and `public.maintain_audit_partition`).
- Each patch runs as `_begin.sql` + `<patch>.sql` + `_end.sql` in a single transaction under `pg_advisory_xact_lock`, verifying the recorded V1 baseline checksum (`unsupported V1 baseline checksum` aborts legacy layouts) and skipping already-applied revisions via `\if`.
- Backend startup validates `manifest.tsv` via `core/schema_catalog.rs` and refuses to boot if any compiled-in revision is missing or mismatched. Revisions newer than the build are accepted for safe app rollback.
- Full lifecycle, executor table, `seed` binary (`make db-seed`, 800000–899999 id band), and failure recovery live in [../../hotel-app-be/database/README.md](../../hotel-app-be/database/README.md).

```mermaid
flowchart LR
    subgraph Identity["Identity & access"]
        Users["users / roles / permissions<br/>sessions, passkeys, TOTP"]
    end
    subgraph Inventory["Rooms & inventory"]
        Rooms["rooms / room_types"]
        Housekeep["housekeeping / maintenance"]
        OnlineInv["online_inventory"]
    end
    subgraph Stay["Stay lifecycle"]
        Bookings["bookings & booking_groups<br/>(room + dates, status)"]
        Guests["guests + portal access"]
        Ekyc["eKYC submissions"]
    end
    subgraph Money["Money"]
        Payments["payments<br/>(state, idempotency)"]
        Invoices["invoices"]
        Ledgers["customer / city ledgers"]
        Refunds["deposit refunds"]
    end
    subgraph Ops["Operations & comms"]
        NightAudit["night_audit runs"]
        Comms["communications / email_deliveries"]
        Loyalty["loyalty programs / points"]
        Audit["audit_logs (append-only)"]
    end

    Users -->|RBAC gates| Bookings
    Guests -->|owns| Bookings
    Bookings -->|allocates| Rooms
    Bookings -->|priced by| Rates["rates / rate plans / channels"]
    OnlineInv -->|advisory availability| Bookings
    Ekyc -->|pre-check-in| Bookings
    Bookings -->|charges| Invoices
    Payments -->|settles| Bookings
    Payments -->|postings| Ledgers
    Invoices -->|balances| Ledgers
    Payments -.->|may return| Refunds
    NightAudit -->|posts activity for| Bookings
    Bookings -->|emails| Comms
    Guests -->|earns/redeems| Loyalty
    Ops -.->|every mutation| Audit
    Housekeep -->|turnover for| Rooms
```

## Authentication & authorization

- **Staff login**: username/password → short-lived session-bound JWT access token (`sid` verified via `enforce_active_session` with a 5s `cache_bus`-invalidated local cache) + revocable HttpOnly refresh token row (30d TTL on web, encrypted Keystore storage on Android, `SameSite=Lax` web limitation on desktop webview; prior rotated tokens tracked in `refresh_token_history` to revoke compromised sessions on replay). Optional TOTP 2FA with hashed recovery codes; secrets are AES-256-GCM encrypted at rest under `TOTP_ENCRYPTION_KEY` (required in all non-development startup: `staging`/`production`). Enrolling TOTP requires confirming the account password. Accounts with a passkey can satisfy 2FA via `/auth/passkey/2fa/*`; registering a passkey requires password or TOTP step-up (`modules/passkey/service.rs`). Account lockout (5 failed attempts / 30 min) applies to both password and passkey logins. `require_two_factor_roles` + `require_two_factor_grace_days` enforce role-based enrollment when configured.
- **Guest portal**: separate guest registration/login sessions; anonymous booking mints a 256-bit booking access token (SHA-256 hashed at rest, expiring relative to the stay); a booking-number + guest-name lookup (`verify_guest_booking`) mints a 48-hour pre-check-in token; Turnstile protects public forms; Google Sign-In/One Tap federates both surfaces.
- **Authorization**: `check_permission(pool, user_id, "<resource>:<action>")` at the route layer resolves `(role_permissions from active effective_roles) UNION (active non-expired user_permissions WHERE effect = 'allow') EXCEPT (active non-expired user_permissions WHERE effect = 'deny')` — explicit `deny` overrides both role grants and `<resource>:manage`, and `expires_at` caps `RbacCache` TTL. Priority hierarchy: `super_admin` → `manager` (150; owns users/roles/permissions/teams/`data_transfer:*`) → `admin` (100) → operational roles → `guest`. Admin recovery actions (`POST /api/users/{id}/reset-mfa`, `POST /api/users/{id}/force-password-reset`) clear 2FA/passkeys/sessions or flag `must_change_password` + `password_reset_required_at` with audit logging.
- **Webhooks**: `/api/webhooks/paypal` carries no bearer auth by design — each delivery is signature-verified against PayPal and IP rate-limited.

## Core domain & operational flows

### Reservation lifecycle

```mermaid
stateDiagram-v2
    [*] --> pending : staff-created booking<br/>(room held on arrival day)
    [*] --> pending_payment : online single/group booking<br/>(anonymous or portal)
    pending --> pending_confirmation : payment submitted,<br/>awaiting staff confirmation
    pending_payment --> pending_confirmation
    pending --> confirmed : staff confirms
    pending_payment --> confirmed : payment applied
    pending_confirmation --> confirmed : staff approves
    confirmed --> checked_in : staff / self / eKYC check-in
    confirmed --> auto_checked_in : eligible auto check-in
    confirmed --> no_show : guest never arrives
    checked_in --> late_checkout : extended departure
    auto_checked_in --> late_checkout
    checked_in --> checked_out : checkout workspace
    auto_checked_in --> checked_out
    late_checkout --> checked_out
    checked_out --> completed : stay settled
    pending --> voided : permission-controlled void
    pending_payment --> voided
    pending_confirmation --> voided
    confirmed --> voided
    checked_in --> voided
    voided --> confirmed : reactivation<br/>(availability recheck)
    no_show --> [*]
    completed --> [*]
```

- **Overlap-blocking statuses & boundaries**: `bookings_no_room_date_overlap` blocks room/date overlap across `pending`, `pending_payment`, `pending_confirmation`, `confirmed`, `checked_in`, `auto_checked_in`, `late_checkout`, `partial_complimentary`, and `fully_complimentary`. Conflict and availability queries align with checkout-exclusive `[)` occupancy (`daterange(check_in_date, GREATEST(check_out_date, check_in_date + 1), '[)')`), permitting back-to-back stays and back-to-back hourly stays.
- **Arrival-day holds**: `reconcile_room_holds` sets physical `rooms.status = 'reserved'` only on the arrival day so future bookings do not block current walk-ins.
- **Channel check-in holdback**: channel-attributed online check-ins post only channel-settled room charges (`settlement_payment_methods`), holding back desk-collected charges (`tourism_tax_amount`, `extra_bed_charge`, upgrade differences) for reception settlement.
- **Complimentary & void**: `comp_void`, `partial_complimentary`, and `fully_complimentary` model complimentary stays alongside the main flow. Voiding reverses payment/loyalty/unpaid-ledger effects; reactivation re-checks room availability.

### Anonymous online single & group booking

Guests book single or multi-room (`booking_groups`, `modules/booking_groups` + `modules/guest_booking/group.rs`) stays without an account via `/api/booking/{offers,room-types,quote,reservations,groups*}` — public, IP rate-limited, and PDPA consent-gated (`modules/consent`).

```mermaid
sequenceDiagram
    participant Guest
    participant API as guest_booking service
    participant DB as PostgreSQL

    Guest->>API: POST /api/booking/reservations (or /groups)
    API->>API: validate PDPA consents + generate access token (256-bit)
    API->>DB: BEGIN
    API->>DB: recheck online availability + allocate room(s)<br/>(FOR UPDATE SKIP LOCKED + smoking preference)
    API->>DB: insert anonymous guest + booking(s) + consent_records (pending_payment)
    API->>DB: persist SHA-256 hash of access token
    API->>DB: reconcile arrival-day room hold + history (source: anonymous)
    API->>DB: COMMIT — bookings_no_room_date_overlap guards the range
    API-->>Guest: booking_number + raw access token (shown once)
    Guest->>API: /api/guest-portal/me/* (bearer / X-Booking-Access-Token)
    API->>DB: SHA-256(token) lookup; expiry vs stay dates
```

- `allocate_room_tx` steers selection using the optional soft `bookings.smoking_preference`, filling non-smoking rooms first when unspecified without ever blocking availability.
- `claim_account` upgrades an anonymous guest record into a portal account later.

### Payments, PayPal webhooks, idempotency & checkout deposit guard

```mermaid
flowchart TD
    Guest["Guest in portal"] -->|initiates PayPal payment| Create["Backend creates<br/>PayPal order + payment row<br/>(status: pending)"]
    Create --> TwoPaths{"Two confirmation paths,<br/>one shared policy"}

    TwoPaths -->|payer returns to site| Sync["Synchronous capture:<br/>capture_paypal_payment"]
    TwoPaths -->|PayPal delivers event| Hook["POST /api/webhooks/paypal"]

    Hook --> Verify["Verify signature via PayPal API<br/>+ IP rate limit + JSON shape"]
    Verify -->|invalid| Reject["Reject — no state change"]
    Verify -->|valid, unsupported type| Ignore["Acknowledge + audit<br/>(paypal_webhook_ignored)"]
    Verify -->|valid capture event| Apply

    Sync --> Apply["Payment service applies capture:<br/>amount checked against the<br/>stored payment row"]
    Apply -->|amount matches| Done["payment → completed;<br/>booking/payment state updated<br/>in one transaction"]
    Apply -->|mismatch after money moved| Conflict["Leave untouched + audit<br/>paypal_*_conflict → staff review"]
    Apply -->|duplicate delivery| Idem["Idempotent no-op"]

    Browser2["Browser 'success' screen"] -.->|cosmetic only — never<br/>writes paid state| Done
```

- **Bank-transfer claims**: Guest submissions create a `pending` payment row, audit `payment_pending_approval`, and notify `payments:read` staff (`bank_transfer_pending`). Staff resolve on `/payment-approvals` (or Android Pending Payments); PayPal rows cannot be manually approved, and staff rejection is refused after manual booking confirmation.
- **Idempotency & deposits**: Staff booking/ledger payment endpoints require a client `idempotency_key` paired with a SHA-256 `idempotency_fingerprint` enforced by partial unique indexes `(booking_id, idempotency_key)` and `(ledger_id, idempotency_key)`. Exact replay returns the original row; payload mismatch returns `409`. `PaymentRepository::refund_deposit` caps keycard deposit refunds by held deposit (`bookings.deposit_amount` when `deposit_paid` is positive, else sum of completed `deposit` payments; one refund + partial refunds supported).
- **Checkout deposit guard**: `ensure_checkout_balance_resolved` (`modules/bookings/lifecycle.rs`, mirrored in web `features/invoices/hooks/useDepositResolution.ts`) gates `checked_out`/`completed` transitions: (1) billable balance minus non-deposit payments must be zero unless company-billed to the city ledger, and (2) held deposits (max of ledger deposits vs `bookings.deposit_amount` legacy mirror) must already be refunded, forfeited (`deposit_forfeited`), or waived prior to the checkout request.
- **Closed-day reversals, group pay & city-ledger accounting**: Voiding payments closed by night audit posts reversing journal entries (`void_reversal_date`). Grouped rooms must be paid as a single group payment (single-room payment attempts return `409 group_one_payment`, and group Take Payment aligns with hotel `payment_methods` including `Debit Card` and `Credit Card`). City-ledger receipts debit the actual tender account (Cash / Bank Transfer) and credit City Ledger AR on the payment date without writing a booking `payments` row, and sync `invoices.paid_amount`/`status`/`paid_at`. `customer_ledgers` includes nullable booking stay dates (`check_in_date`, `check_out_date`) and prevents duplicate active reversals via `uq_customer_ledgers_active_reversal` and duplicate room charges via `uq_customer_ledgers_booking_room_charge`.

### Hotel business day, revenue attribution & segments

- **Business day & stay-date revenue**: `system_settings.timezone` is applied to every pooled PostgreSQL connection (`core/db.rs`), making SQL `CURRENT_DATE` the hotel day. Always use `hotel_today(executor)` in Rust — never `chrono::Local`/`Utc`. Stay-date revenue reports (`modules/analytics/repository.rs`) allocate room revenue across occupied nights with checkout-exclusive boundaries and cent-exact totals.
- **Channel, promo & voucher economics**: `bookings.booking_channel_id` + `channel_pricing_snapshot` + `commission_amount` + `net_revenue` freeze economics at write time (ADR 013). Promotions enforce budget caps, stacking/exclusion groups (`promotion_exclusions`), rate-plan restrictions (`promotion_rate_plans`), advance-booking/weekday windows, dry-run simulation (`/api/admin/promotions/simulate`), and allocate across stay nights in `voucher_redemption_allocations` via the single pricing engine `modules/promotions/pricing.rs::calculate_promotion_pricing`. `voucher_batches` and stored-value/gift-card vouchers track `initial_value`, `remaining_balance`, `max_uses`/`uses_count`, local WASM QR rendering, audited plaintext reveal (`POST /api/admin/vouchers/{id}/reveal`), and formula-safe masked CSV export (`GET /api/admin/vouchers/export`).
- **Utilities & Events/Banquets**: `modules/utilities` detects meter reading anomalies (`negative_jump`, `vacant_room_usage`, `above_daily_max`, `spike_vs_avg`) and deduplicates submissions via `(meter_id, idempotency_key)` (`Idempotency-Key` header or payload), mirrored offline in Android `OfflineOpsCoordinator` via `UTILITY_READING_CREATE`. `modules/events` serializes venue time-slot checks (including setup/teardown buffers) under `pg_advisory_xact_lock(9_301_000_000 + venue_id)`, posts banquet charges (`fnb_banquet`) to `customer_ledgers` under dual `bookings:update` + `ledgers:create` permission gates, and exposes a sanitized, allowlisted, IP-rate-limited `GET /api/guest-portal/events` feed for active public hotel events.
- **Guest segments & comms**: `guest_segments` JSONB rules compile live in `modules/segments/rules.rs` to parameterized SQL (no materialized member list). `email_campaigns.segment_id` intersects with suppression, topic opt-in, and per-campaign dedup inside `modules/communications/`'s leased SMTP outbox worker.

### Realtime WebSocket fan-out

```mermaid
flowchart LR
    subgraph Replica A
        Mut["Mutating REST request<br/>POST/PUT/PATCH/DELETE /api/*"]
        Mw["realtime middleware<br/>(after successful write)"]
        HubA["DataChangeHub<br/>(tokio broadcast)"]
    end
    subgraph Replica B
        Listen["cache_bus LISTEN task"]
        HubB["DataChangeHub"]
    end
    Pg[("PostgreSQL<br/>pg_notify channel")]
    Clients["Web / Android clients<br/>(Sec-WebSocket-Protocol)"]

    Mut --> Mw --> HubA
    Mw --> Pg
    Pg --> Listen --> HubB
    HubA -->|"domain name only:<br/>bookings, rooms, …"| Clients
    HubB -->|"domain name only"| Clients
    Clients -->|permission-checked REST refetch| Mut
```

- Sockets live at `/api/updates/socket` (staff), `/api/admin/loyalty/socket`, `/api/guest-portal/me/{loyalty,support}/socket`, and `/api/guest-portal/me/availability`, authenticating via `Sec-WebSocket-Protocol` (`hotel-updates`).
- Payloads carry domain names only (never record PII); clients refetch via permission-checked queries and reconnect with capped exponential backoff + jitter.

## gRPC-Web transport (partial rollout)

Tonic gRPC + `tonic_web::GrpcWebLayer` services run inside the same Axum server at `/hotel.<package>.<Service>/<Method>` alongside REST (ADR 014):

| Service | Package | RPCs | Frontend flag |
|---|---|---|---|
| `RoomService` | `hotel.rooms.v1` | 21 | `rooms` |
| `RoomTypeService` | `hotel.rooms.v1` | 5 | `rooms` |
| `HousekeepingService` | `hotel.housekeeping.v1` | 5 | `housekeeping` |
| `MaintenanceService` | `hotel.housekeeping.v1` | 4 | `maintenance` |
| `GuestService` | `hotel.guests.v1` | 12 | `guests` |
| `BookingService` | `hotel.bookings.v1` | 16 | `bookings` |
| `PaymentService` | `hotel.payments.v1` | 18 | `payments` |
| `LedgerService` | `hotel.ledgers.v1` | 15 | `ledgers` |

- **Locations**: `proto/` (buf v2 contract), `hotel-app-be/proto/hotel/` (mirror verified by `make proto-mirror-check`), `hotel-app-be/src/grpc/{rooms,housekeeping,guests,bookings,payments,ledgers,auth,convert,error,idempotency,server}.rs` (plus `tonic-health` and dev-only-by-default `tonic-reflection` gated by `GRPC_REFLECTION_ENABLED`), `hotel-web-fe/src/gen/` (`buf generate`), and `hotel-web-fe/src/api/grpc/{flags.ts,convert.ts,*.ts}`. Server hardening adds per-IP (`limit_grpc_ip`) and per-user rate limiting, a `2 MiB` max decode limit (`MAX_GRPC_DECODE_BYTES`), session-bound auth (`is_session_active`), and per-user (`512`) / global (`10,000`) idempotency cache bounds.
- **Contract rules (`src/grpc/convert.rs`)**: `hotel.common.v1.Money { int64 amount_minor; string currency_code }` (×100 over major `numeric(…,2)`), `google.type.Decimal` for ratings/percentages/hours, `google.type.Date` + UTC `Timestamp`, AIP-122 `{collection}/{id}` names, `request_id` idempotency, `FieldMask` + explicit clear booleans, `_UNSPECIFIED = 0` enums, unique response wrappers, and `ToApiError` status mapping.
- **Browser selection**: `grpcEnabled(ctx)` checks localStorage `grpcContexts` override first, then `VITE_GRPC_CONTEXTS` build default, otherwise defaults to REST.
- **Rollout status**: Staging builds enable `VITE_GRPC_CONTEXTS=rooms,housekeeping,maintenance,guests` alongside matching `@backend /hotel.*` routes in `deploy/Caddyfile`, `deploy/deploy.sh`, and `deploy/deploy-staging.sh`; production builds keep `VITE_GRPC_CONTEXTS` unset while preserving REST default/fallback. WebSockets, multipart uploads, webhooks, auth/sessions, and `/health` stay REST permanently. Benchmark with `scripts/bench-rest-vs-grpc.sh`.

## Guest Relations CRM boundary

`modules/guest_relations/` (`/guest-relations` web, Guest detail in Android) is a join workspace over the canonical `guests` record (separate from `guests.guest_type` discount flag and `users.guest_id` portal logins):

- **Owns**: `guests` profile fields, `guest_notes` (interactions + follow-ups; `is_private` restricted to author or `guests:manage`), and `guest_preferences`.
- **Joins without duplicating**: `guest_reviews` (staff response via `reviews:read|update`), `bookings`, `loyalty_*` (read summary), `vouchers` (read list), `support_conversations` (`support:read|write`), `notification_subscriptions`/`email_deliveries` (`communications:read|manage`), ledgers/payments (outstanding balance only).
- **Sensitive fields**: `guests:reveal` gates `id_*` and `date_of_birth` on `GET /guests/{id}/profile` and edits alongside `guests:update`, writing audit logs on reveal.
- **Endpoints**: `/guests/{id}/{interactions,preferences,reviews,loyalty,vouchers,communications,support}`, `GET /guest-relations/overview` (omits unauthorized sections), `GET /guest-relations/follow-ups` (`due=overdue|today|upcoming|all`), plus `segment=returning|in_house|upcoming|inactive` on `GET /guests`.

## Feature modules & invariants

Canonical per-feature delivery statuses live in [../features.md](../features.md).

### Architectural invariants

- All money/status transitions run in PostgreSQL transactions; never swallow errors with `let _ = sqlx::query(...)` inside a transaction (aborts the txn — use a savepoint or propagate).
- `bookings_no_room_date_overlap` enforces room-date exclusivity in Postgres; allocation uses `FOR UPDATE` / `FOR UPDATE SKIP LOCKED`.
- PayPal capture mismatches after money moves never auto-resolve — they log `paypal_*_conflict` for staff review.
- Every mutating handler records `services/audit.rs`, and `audit_logs` + all partitions enforce dual-layer append-only integrity: `prevent_audit_log_mutation` triggers (owner-only `app.allow_audit_mutation` escape hatch; `transfer_import_ddl` refuses `triggers_off` on `audit_logs`) plus `hotel_app` write-revocations across `audit_logs` partitions and six compliance/forensic tables (ADR 008, ADR 017). Formal TLA+ specs, Kani bounded harnesses, WASM borrow isolation, and automated 96-RPC / REST auth matrix tests live in [../formal/README.md](../formal/README.md).
- Every new backend router merges into `routes/mod.rs`; every new top-level API prefix registers in both `PROXY_PREFIXES` (`vite.config.ts`) and `ROOT_API_PREFIXES` (`runtimeApi.ts`, checked by `origin-parity.test.mjs`) as well as production edge matchers; every new web page registers in both `src/routes/` and `src/navigation/routeRegistry.tsx`.
