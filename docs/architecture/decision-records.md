# Architecture Decision Records (ADRs)

Canonical record of key architectural decisions and amendments across the platform.

## ADR 001: Four-Project Monorepo Structure

**Status:** Accepted (2025); amended 2026-11 (native Android app added)

**Context:** The platform serves web, desktop, and mobile staff/guest clients from a shared REST + WebSocket backend without coupling native mobile or desktop build toolchains to web builds.

**Decision:** Organize as a monorepo with four independent subdirectories:
- `hotel-app-be/` — Rust backend API & PostgreSQL resources
- `hotel-web-fe/` — React web frontend (staff SPA, guest portal, Salim Inn landing)
- `hotel-desktop/` — Tauri 2 desktop wrapper with sidecar backend + embedded PostgreSQL
- `hotel-android/` — Native Kotlin / Jetpack Compose Material 3 Android staff application

Each project owns its build system, lockfile, dependencies, and CI pipeline. There is no root workspace manager.

**Consequences:**
- ✅ Independent toolchains and CI pipelines (`ci.yml`, `android-ci.yml`, `desktop-build.yml`)
- ✅ Shared backend API, RBAC, and database truth without duplicating business rules
- ❌ Cross-cutting changes require updating multiple projects and documentation mirrors

---

## ADR 002: PostgreSQL-Only Persistence

**Status:** Accepted (2026)

**Context:** Web, Docker, and desktop deployments all use PostgreSQL. Maintaining an additional compile-time database backend created schema drift, duplicated queries, and unrepresentative test paths.

**Decision:** PostgreSQL is the sole supported database engine. SQLx compiles for PostgreSQL only, `DATABASE_URL` is required, and all server and desktop targets run the PostgreSQL V1 lifecycle.

**Consequences:**
- ✅ Single schema, exclusion constraints, triggers, and query semantics everywhere
- ✅ Integration tests exercise the exact production engine
- ❌ Local development and backend integration suites require PostgreSQL

---

## ADR 003: Layered Domain-Module Backend Architecture (`modules/<domain>/`)

**Status:** Accepted (2025); domain-module migration completed (2026)

**Context:** Early flat-by-layer backend code mixed HTTP extraction, business rules, and SQL inside handlers.

**Decision:** Organize all 40 backend domains inside `modules/<domain>/`:
- `routes.rs` — path registration, RBAC guards, rate limiters
- `handlers.rs` — thin HTTP/DTO translation
- `service.rs` — transactions, business workflows, cross-entity validation
- `repository.rs` — parameterized SQL only (`param!(N)`)
- `models.rs` — request/response DTOs and `validator` derives

Cross-cutting globals stay in `core/`, `routes/mod.rs`, `services/{audit,account_emails,google_identity,invoice_numbers}.rs`, `repositories/{audit,invoice_numbers}.rs`, and `models/{audit,common,row_mappers}.rs`.

**Consequences:**
- ✅ Clear domain ownership and isolated service/repository layers
- ❌ Discipline required when splitting large legacy modules (`bookings/`, `payments/`)

---

## ADR 004: JWT-based Authentication with RBAC

**Status:** Accepted (2025); amended 2026-09 (cache sync), 2026-12 (session-bound JWTs & refresh-token reuse history)

**Context:** Staff and guests require distinct auth surfaces and granular `<resource>:<action>` permissions.

**Decision:** Issue short-lived session-bound JWT access tokens (`sid` claim verified against active `refresh_tokens` and active/unlocked `users` via `enforce_active_session` on REST, gRPC, and WebSocket upgrades, backed by a short-TTL `SESSION_CACHE_TTL_SECS=5` local cache) paired with server-side revocable refresh tokens (HttpOnly `SameSite=Lax` cookie on web; Android Keystore encrypted cookie jar on Android). Refresh-token rotation records prior token hashes in `refresh_token_history`, revoking the entire session immediately on multi-rotation replay. Permissions follow `<resource>:<action>`, with `:manage` implying every action on that resource. Process-local session, RBAC, and settings caches converge across replicas via `core::cache_bus` `pg_notify` invalidation.

**Consequences:**
- ✅ Session-bound verification with fast local caching + revocable refresh sessions + reuse revocation + cross-replica cache invalidation
- ❌ Refresh cookies cannot cross Tauri webview/localhost origin boundaries on desktop restart (accepted)

---

## ADR 005: In-Memory Rate Limiting (Superseded)

**Status:** Superseded (2026-09-17)

**Decision & Supersession:** Originally used an in-memory token bucket (`RateLimiter::new`), which now survives only for isolated unit tests. Production/multi-replica rate limiting uses PostgreSQL fixed-window counters in `rate_limit_buckets` (`RateLimiters::new(pool)`), preserving zero external dependencies (no Redis) across multiple replicas.

---

## ADR 006: Frontend State Management (TanStack Query, no client-state library)

**Status:** Accepted (2025), amended 2026-08-02

**Decision:** Server state lives in TanStack Query (`src/api/queryKeys.ts`), HTTP goes exclusively through `src/api/client.ts` (`ky` with in-memory access token, refresh cookie, single-flight 401 refresh-and-retry), route state lives in TanStack Router, and auth state lives in `AuthContext`. Zustand was never adopted and introducing any client-state library requires a new ADR.

---

## ADR 007: Desktop Sidecar Pattern (Tauri + Backend Binary)

**Status:** Accepted (2025); amended 2026-11 (sidecar token/host/nonce guard)

**Decision:** Package `hotel-web-fe` with Tauri 2 (`hotel-desktop/`), spawning `hotel-app-be` as a localhost sidecar (`HOTEL_DESKTOP_MODE=1`) against an embedded PostgreSQL runtime (`src-tauri/pgsql/`, `19beta2`), enforcing per-launch `DESKTOP_CLIENT_TOKEN` (`X-Desktop-Client-Token`), strict localhost `Host` validation, and `DESKTOP_INSTANCE_NONCE` port pinning, backed by resource sync scripts and local managed `pg_dump` + uploads backup/restore pairs (see [../guides/desktop.md](../guides/desktop.md)).

---

## ADR 008: Append-Only Audit Logging

**Status:** Accepted (2025); hardened 2026-10 (triggers, folded into baseline) & 2026-12 (owner-only escape hatch, least-privilege grants)

**Decision:** Every mutating path logs via `services/audit.rs` to partitioned `audit_logs`, protected at the database layer by `prevent_audit_log_mutation` (`BEFORE UPDATE/DELETE` row triggers cloned across partitions with an owner-only `app.allow_audit_mutation` check, plus per-partition `BEFORE TRUNCATE` statement triggers created by UTC-pinned `maintain_audit_partition`). `transfer_import_ddl` refuses `triggers_off` on `audit_logs`, and the `hotel_app` runtime role has `UPDATE`/`DELETE`/`TRUNCATE` revoked across `audit_logs`, its partitions, and six compliance/forensic tables (ADR 017).

---

## ADR 009: MCP Server Integration (Never Implemented)

**Status:** Proposed — never implemented (corrected 2026-08-02)

**Context & Constraint:** Early planning proposed `hotel-app-be/mcp-server/` wrapping backend access, which was never built. Any future implementation must call the authenticated HTTP API as a normal client (or enforce `check_permission` identically) rather than bypassing route-layer RBAC directly against PostgreSQL.

---

## ADR 010: Schema-as-Source for PostgreSQL (No sqlx Migrations)

**Status:** Accepted (2025); amended 2026-08-21 (checksum-verified patch catalog) & 2026-11-29 (baseline fold)

**Decision:** Initialize empty databases once from `0001_v1_baseline.sql` + self-validating `seed.sql`, then converge installed V1 databases strictly via `patches/manifest.tsv` (generation 1, sha256-verified, immutable once published). Every additive schema change lands in **both** the baseline and a new manifest-registered patch, proven with a `pg_dump --schema-only` convergence diff and mirrored to `hotel-desktop/` (`bun run sync:resources`). Periodic baseline consolidations fold prior patches into `0001_v1_baseline.sql` + `seed.sql` while `deploy/deploy{,-staging}.sh` automatically retire verified pre-fold lineages before applying post-fold patches. Backend startup refuses to boot if any compiled-in revision is missing or mismatched. See [../guides/deployment.md](../guides/deployment.md) and [../../hotel-app-be/database/README.md](../../hotel-app-be/database/README.md).

---

## ADR 011: React 19 with TanStack Router (File-Based Routing)

**Status:** Accepted (2026)

**Decision:** Use TanStack Router file routes (`src/routes/`) paired with lazy-loaded views in `src/navigation/routeRegistry.tsx` and generated `routeTree.gen.ts`, enforced per role via `route_access_policies`.

---

## ADR 012: Hand-Rolled Internationalisation on `Intl`

**Status:** Accepted (2026-09-09)

**Decision:** Implement i18n directly on native `Intl.PluralRules` / `Intl.NumberFormat` / `Intl.DateTimeFormat` / `Intl.RelativeTimeFormat` across `hotel-web-fe/src/i18n/` and `hotel-app-be/src/core/i18n.rs` with shared `{{name}}` placeholders and four locales (`en`, `ms`, `zh`, `zh-TW`), enforced by key-parity, plural, placeholder, and hardcoded-string tests rather than adding `i18next`. See [../guides/internationalization.md](../guides/internationalization.md).

---

## ADR 013: Write-Time Snapshots for Channel Economics

**Status:** Accepted (2026-09-16)

**Decision:** Resolve channel pricing (`channel_pricing_rules`) and commission (`channel_commission_rules`) in `modules/booking_channels/pricing.rs` and freeze `channel_pricing_snapshot`, `commission_amount`, and `net_revenue` onto each `bookings` row at write time so historical net-revenue reports (`channel_net_revenue.rs`) remain invariant under future rule edits.

---

## ADR 014: gRPC-Web for Selected Domains (Strangler Migration)

**Status:** Accepted (2026-09); expanded 2026-12 (8 services / 96 RPCs live; staging canary `rooms,housekeeping,maintenance,guests`)

**Decision:** Serve tonic gRPC + `tonic_web::GrpcWebLayer` adapters (`src/grpc/`) inside the same Axum process at `/hotel.<package>.<Service>/<Method>`, delegating directly to the domain service/repository layer so auth, RBAC, audit, and realtime logic stay single-sourced. Browser Connect-ES clients in `hotel-web-fe/src/gen/` are opted in per bounded context via `src/api/grpc/flags.ts` (`VITE_GRPC_CONTEXTS` or `grpcContexts` override), with REST as default/fallback. `deploy/Caddyfile` and `deploy/deploy{,-staging}.sh` all route `/hotel.*`, server hardening adds per-IP/user rate limits, a `2 MiB` decode limit, session-bound auth, and dev-only reflection (`GRPC_REFLECTION_ENABLED`), and staging enables `VITE_GRPC_CONTEXTS=rooms,housekeeping,maintenance,guests` canary traffic while production keeps flags off by default. See [overview.md#grpc-web-transport-partial-rollout](overview.md#grpc-web-transport-partial-rollout).

---

## ADR 015: WebSocket + `pg_notify` for Realtime Fan-out (Not SSE)

**Status:** Accepted (2026)

**Decision:** Use authenticated WebSocket hubs (`/api/updates/socket`, loyalty, support, availability) with access tokens passed in `Sec-WebSocket-Protocol` and session checks prior to upgrade. Mutating requests publish thin domain names (no PII/data payloads) locally and across replicas via PostgreSQL `pg_notify` (`core::cache_bus`); clients refetch via permission-checked REST queries and reconnect with exponential backoff.

---

## ADR 016: Native Kotlin / Jetpack Compose Android Staff Application

**Status:** Accepted (2026-11); expanded 2026-12 (Group Bookings, Support Inbox, Night Audit & AAB release signing)

**Context:** Hotel staff needed a fast, reliable mobile operations client for front-desk check-in/out, room turns, housekeeping, maintenance, payment approvals, eKYC review, guest CRM, support inbox, night audit, global search, and offline resilience on Android devices without shipping a sluggish wrapped WebView.

**Decision:** Build a native Android staff app under `hotel-android/` (`com.hotelapp.staff`) using Kotlin, Jetpack Compose Material 3, Retrofit/OkHttp, kotlinx.serialization, DataStore, SQLite offline caching + WorkManager (`SyncPendingMutationsWorker`), Glance widget (`HotelOpsWidget`), Android Keystore-backed encrypted refresh cookies (`EncryptedCookieJar`), AndroidX Biometric cold lock, Credential Manager passkeys & saved login, env-driven release signing & Play Store AAB packaging (`bundleRelease`), and Android `PrintManager` folio printing — consuming the existing REST `/api/*` endpoints and `/api/updates/socket` WebSocket without backend forks.

**Consequences:**
- ✅ Native Material 3 ergonomics, adaptive phone/tablet rail navigation, Keystore hardware-backed secrets, biometrics, passkeys, and home-screen Glance widget
- ✅ Zero backend fork: Android exercises the exact RBAC, validation, idempotency, and guest-account rejection (`isGuestOnlyAccount`) policies as web/desktop
- ❌ Kotlin DTOs and RBAC route maps must stay aligned with backend contract changes (mitigated by CI `android-ci.yml` and `LiveBackendE2eTest`)

---

## ADR 017: Least-Privilege PostgreSQL Runtime Role (`hotel_app`) & Restricted `SECURITY DEFINER` Capabilities

**Status:** Accepted (2026-11); expanded 2026-12 (`0003_security_hardening.sql`)

**Context:** Historically the API connected to PostgreSQL as schema owner `hotel_admin`, which bypassed object-level `REVOKE` guards and could execute arbitrary DDL or alter audit/schema metadata if application SQL were ever abused.

**Decision:** Split database privileges in [`deploy/db-least-privilege.sql`](../../deploy/db-least-privilege.sql) and [`deploy/docker-compose.prod.yml`](../../deploy/docker-compose.prod.yml):
- `hotel_admin` remains schema owner and runs `0001_v1_baseline.sql`, `seed.sql`, `apply-patches.sh`, and `pg_dump` backups.
- The backend API connects as unprivileged `hotel_app` (`NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS`), with `CREATE` revoked on database/`public`/`app`, no write privileges on `hotel_schema_revisions`, and `UPDATE`/`DELETE`/`TRUNCATE` revoked on `audit_logs`, its partitions, and six compliance/forensic tables (`ekyc_access_events`, `ekyc_decision_history`, `ekyc_sensitive_reveals`, `consent_records`, `notification_consent_events`, `booking_history`).
- All user-defined `public` functions pin `search_path = pg_catalog, public, pg_temp`, and only two allowlisted `SECURITY DEFINER` runtime capabilities are exposed to `hotel_app`: `public.transfer_import_ddl` (refuses `triggers_off` on `audit_logs`) and `public.maintain_audit_partition` (UTC-pinned monthly partition upkeep). Privilege invariants are verified by `deploy/tests/run-runtime-privileges.sh`.

**Consequences:**
- ✅ Application queries cannot alter schema, forge patch revisions, or bypass append-only audit/compliance protections
- ❌ Every future patch adding tables or functions must grant/revoke `hotel_app` access appropriately and pin `search_path` (e.g., `0003_security_hardening.sql`)

---

## ADR 018: Master Code Setup, Document Number Sequences, and Effective-Dated Tax/Rate Schedules

**Status:** Accepted (2026-12-06) — Phases 1 & 2 implemented (post-fold patches [`0002_code_setup.sql`](../../hotel-app-be/database/postgres/patches/0002_code_setup.sql) and [`0003_number_sequences_and_effective_schedules.sql`](../../hotel-app-be/database/postgres/patches/0003_number_sequences_and_effective_schedules.sql), `/api/codes/*`, `/api/number-sequences/*`, `/api/tax-schedules/*`, bidirectional `settings/service.rs` shims, `btree_gist` overlap guards, and Settings UI tabs) — Full specification in [adr-018-db-phase1-2-spec.md](adr-018-db-phase1-2-spec.md)

---

## ADR 019: Selective Rust-to-WebAssembly Migration for Client-Side Compute Workloads

**Status:** Accepted (2026-12-06) — Full record in [adr-019-wasm-migration.md](adr-019-wasm-migration.md)

**Context:** Browser-side PDF generation (`jsPDF` / `jspdf-autotable` embedding the full `~19.9 MB` CJK font on the main thread), 120k-splat `salim-world.spz` decoding, IEEE-754 checkout pricing parity, and Base64 eKYC image handling imposed unnecessary CPU/heap cost and precision risk, while ADR 001 requires keeping backend/frontend Docker build contexts decoupled.

**Decision:** Introduce a separate `hotel-wasm/` Cargo workspace producing two split `cdylib` bundles built via [`scripts/build-wasm.sh`](../../scripts/build-wasm.sh) and verified by [`scripts/check-wasm-mirror.sh`](../../scripts/check-wasm-mirror.sh) + the CI `wasm` job:
- `hotel-erp-wasm` (`655,163 B` brotli): powers an off-thread `krilla 0.8.2` + `skrifa` PDF Web Worker with automatic per-document CJK font subsetting and compact subsetted Latin `Inter` TTFs (`~47 KiB` each), a synchronous `rust_decimal` checkout/promotion pricing bridge (`pricingClient.ts` with JS fallback), and eKYC lossless JPEG Exif/COM stripping + 3x3 Laplacian sharpness scoring alongside direct `File`/object-URL uploads.
- `salim-splat-wasm` (`8,901 B` brotli, `+simd128`): decodes and packs SPZ v2 Gaussian splats in one pass (`~2.8 ms` warm in Chromium for 120k splats vs `9.9 ms` JS) with automatic `WebAssembly.validate` fallback.
- `nginx.conf` adds `'wasm-unsafe-eval'` to `script-src` and `worker-src 'self'` across all CSP policies.

**Consequences:**
- ✅ Removes `jsPDF`/`jspdf-autotable` entirely, cuts CJK exported PDFs from `~19.9 MB` to `~9.3–14.6 KiB`, keeps Salim Inn's WASM footprint under `9 KiB` brotli, eliminates Base64 eKYC round-trips, and enforces deterministic `rust_decimal` parity
- ❌ Changes to `hotel-wasm/` require running `make wasm-build` and committing updated `pkg/` artifacts; `krilla 0.8.2` transitively pulls `rustybuzz 0.20.1` / `ttf-parser 0.25.1` (`cargo audit` `unmaintained` warnings, `0` security vulnerabilities)

---

## ADR 020: Wave 2 WebAssembly Compute Migration (SSCN SIMD, Unified Folio PDFs, Financial Kernels, Timeline Sweep-Line, CSV Worker)

**Status:** Accepted (2026-12-06) — Full record in [adr-020-wasm-wave2-compute-migration.md](adr-020-wasm-wave2-compute-migration.md)

**Context:** After Wave 1 ([ADR 019](adr-019-wasm-migration.md)), Salim Inn's cooked SSCN mesh dequantization/GPU packing, four ERP print surfaces (Insights reports, Checkout Folios, Group Receipts, Customer Ledger invoices/statements/receipts), stay quote / bulk inventory / ledger aggregation & FIFO math, room timeline sweep-line packing, and formula-safe CSV serialization still ran in JavaScript loops or HTML print templates.

**Decision:** Expand `salim-splat-wasm` (`13,945 B` brotli) with `+simd128` SSCN dequantization, WebGPU vertex/instance packing, and world-sphere reduction kernels (`sscn.rs`), and expand `hotel-erp-wasm` (`688,210 B` brotli) behind a single shared runtime (`erpWasmRuntime.ts`) and unified Web Worker (`pdf.worker.ts`) for `krilla` `FolioPdfSpec` PDFs (`pdf.rs`), `rust_decimal` stay quote / bulk inventory / customer ledger & FIFO kernels (`pricing.rs`, `ledger.rs`), O(R + B log B) room reservation timeline packing (`timeline.rs`), and off-thread RFC-4180 formula-safe CSV encoding (`csv_export.rs`), while preserving pure-JS fallbacks and ADR 001 Docker context isolation.

**Consequences:**
- ✅ Cuts Salim Inn cold SSCN packing across `570,015` unique vertices (`13,095` instances) from `21.7 ms` JS to `10.8 ms` WASM SIMD128 (`0` byte mismatches), renders subsetted CJK Checkout Folio PDFs in `17,703 B`, offloads CSV/PDF generation off the UI thread under strict `nginx.conf` CSP (`0` violations), and keeps `0` `jspdf` chunks
- ❌ New exports in `hotel-wasm/` must be rebuilt with `make wasm-build` and registered in [`scripts/check-wasm-mirror.sh`](../../scripts/check-wasm-mirror.sh)

---

## ADR 021: Wave 3 WebAssembly Platform Enhancements (Exports, Lazy Guest Receipts, Fuzzy CJK Search, Glare/EXIF Worker, Vector QR, Zero-Copy SSCN & Lazy KTX2 Zstd)

**Status:** Accepted (2026-12-06) — Full record in [adr-021-wasm-wave3-platform-enhancements.md](adr-021-wasm-wave3-platform-enhancements.md)

**Context:** After Wave 2 ([ADR 020](adr-020-wasm-wave2-compute-migration.md)), several UI surfaces still lacked vector PDF/CSV exports or lazy PDF receipts, compiled FIFO allocation and promotion pricing WASM kernels remained unwired in dialogs, help search lacked fuzzy typo + CJK bigram ranking, eKYC capture only flagged blur on the main thread, generated folios lacked QR verification codes, and Salim Inn copied SSCN packing buffers across the WASM boundary and lacked Zstd KTX2 mip support.

**Decision:** Complete Wave 3 Phases 3A–3E across `hotel-wasm/` and `hotel-web-fe/` while isolating a separate lazy Zstd crate ([`salim-ktx2-zstd-wasm`](../../hotel-wasm/crates/salim-ktx2-zstd-wasm/src/lib.rs), `34.5 KiB` brotli) so `salim_splat_wasm` (`14.4 KiB` brotli) remains under `15 KiB` brotli and Guest Portal / Salim landing initial bundles load `0 B` of ERP or Zstd WASM upfront, wire `ReportsAnalytics`/Insights/Revenue/Bookings exports, FIFO/promotion simulators, `HelpSearchIndex` BM25 + Damerau-Levenshtein + CJK bigrams, worker EXIF/glare/dark quality prep, `qrcodegen` vector folio QR blocks, and zero-copy `SCRATCH_U8` WebGPU staging views (`packWebGpuVerticesView` / `packWebGpuInstancesView`).

**Consequences:**
- ✅ All audit gaps (Phases 3A–3E) shipped and verified across Rust (`29/29`), TypeScript/ESLint/Vitest (`380` files / `2,923` tests), `hotel-desktop` (`34/34`), strict-CSP Playwright Chromium (`14,962 B` QR CJK PDF in `87.7 ms`, `1.1 ms` 50k zero-copy SSCN view), `0` `/guest` initial `.wasm` requests, and `0` `jspdf` chunks
- ❌ `check-wasm-mirror.sh` now validates 9 artifacts across 3 WASM packages; `packWebGpu*View` linear-memory views must be consumed synchronously before the next scratch write

---

## ADR 022: Wave 4 WebAssembly Core/PDF Runtime Split, Guest Cold-Boot Trim & Zstd KTX2 Packs

**Status:** Accepted (2026-12-06) — Full record in [adr-022-wasm-wave4-core-pdf-split-and-zstd-packs.md](adr-022-wasm-wave4-core-pdf-split-and-zstd-packs.md)

**Context:** After Wave 3 ([ADR 021](adr-021-wasm-wave3-platform-enhancements.md)), non-PDF ERP features still downloaded the heavyweight `krilla`/`skrifa` PDF binary (~694 KiB brotli), Salim Inn's cooked BC7/ASTC KTX2 packs (`27.88 MB` each) remained uncompressed (`supercompressionScheme = 0`), and `guest.html` preloaded `useSettingsQueries` / `admin.service`.

**Decision:** Zstd-19 supercompress Salim Inn's KTX2 packs (`27.88 MB -> 6.88 MB` BC7 / `6.75 MB` ASTC), split interactive compute kernels into [`hotel-erp-core-wasm`](../../hotel-wasm/crates/hotel-erp-core-wasm/Cargo.toml) (`99.35 KiB` brotli) behind dual-lazy [`pdf.worker.ts`](../../hotel-web-fe/src/wasm/pdf.worker.ts), and extract [`publicHotelSettings.ts`](../../hotel-web-fe/src/utils/publicHotelSettings.ts) + dynamic `admin.service` imports.

**Consequences:**
- ✅ Non-PDF worker flows load only `hotel-erp-core-wasm` (`0` `hotel_erp_wasm` requests until PDF export), `dist/guest.html` preloads exclude `useSettingsQueries`/`admin.service` and load `0` `.wasm` bytes, and live Chromium decodes all 73 Zstd BC7 textures cleanly (`380` files / `2,924` tests pass)
- ❌ `check-wasm-mirror.sh` now validates 12 artifacts across 4 crates (`hotel-erp-wasm`, `hotel-erp-core-wasm`, `salim-splat-wasm`, `salim-ktx2-zstd-wasm`)

---

## ADR 023: Full-Stack Rust & WebAssembly Platform Upgrades (Waves 4A–4C & Waves 5–6)

**Status:** Accepted (2026-12-06) — Full record in [adr-023-rust-wasm-platform-upgrades.md](adr-023-rust-wasm-platform-upgrades.md)

**Context:** Remaining precision, bundle, blocking-FS, security, multi-replica parity, and maintainability gaps spanned `hotel-wasm/`, `hotel-web-fe/` (incl. `salim-inn/`), `hotel-app-be/`, `hotel-desktop/`, and `hotel-android/` (inline `19 MB` CJK PDF font in backend binary, synchronous `std::fs` on async handlers, bcrypt-only hashes, ES256-only passkeys, missing official invoice PDF API & Android fallback, monolithic Desktop `postgres.rs`, and `Double` outgoing DTOs on Android).

**Decision:** Stabilize all 4 `hotel-wasm/` crates (`hotel_erp_core_wasm` `130,394 B` brotli-11, `salim_splat_wasm` `14,603 B` brotli-11), wire all Wave 4B ERP/Portal WASM kernels (`<WasmQrCode />`, off-thread PDF iframe prints, cached `Intl.NumberFormat`, EXIF/PNG/WebP sanitization, exports), ship `tools/salim-cook-cli` & WebGPU optimizations (`salim-inn/`), harden [`hotel-app-be`](../../hotel-app-be/Cargo.toml) (runtime CJK font + `GET /api/invoices/{booking_id}/pdf`, `argon2` transparent upgrade, ES256/RS256/Ed25519 discoverable passkeys, `tokio::fs`, batched `jsonb_populate_recordset` restores, streaming CSV exports, `pg_notify` hub sync, coalesced gRPC rate limiting, image sanitization), modularize Desktop `postgres/` + daily log rotation + `set_window_theme`, and adopt [`DecimalNumberSerializer`](../../hotel-android/app/src/main/java/com/hotelapp/staff/core/network/FlexibleDecimalSerializer.kt) + server invoice PDF download in [`hotel-android`](../../hotel-android/app/src/main/java/com/hotelapp/staff/core/print/InvoicePdfPrinter.kt).

**Consequences:**
- ✅ All 5 projects verified (`hotel-app-be` 710 lib tests + OpenAPI drift + clippy, `hotel-desktop` 49 Rust + 4 sync tests, `hotel-android` 125/127 executed unit tests + lint + APK, `hotel-wasm` 44 tests, `tools/salim-cook-cli` 2 tests, `hotel-web-fe` typecheck + strict ESLint + build + Vitest suites)
- ❌ Backend runtime requires `NotoSansCJKsc-Regular.ttf` at `HOTEL_PDF_FONT_PATH` / `./assets/fonts` (bundled in Docker and Tauri desktop resources); live-PostgreSQL backend integration suites still require `DATABASE_URL`
