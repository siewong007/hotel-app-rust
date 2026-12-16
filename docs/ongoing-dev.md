# Ongoing Development

Single live tracker for remaining open work (`2026-12-16`). Keep entries concise and **delete finished items** rather than striking them through. Shipped features belong in [features.md](features.md); security/readiness blockers belong in [security.md](security.md).

## P0 — Infrastructure & Security Gates Remaining

- **PostgreSQL 19 GA upgrade (`19beta3` server/CI/compose; `19beta2` desktop).** Schema blockers from PG 19 Beta 4 (`hotel_graph` SQL/PGQ and `SPLIT PARTITION`) were removed by pre-fold patches `0015`/`0016`/`0021`/`0022` (now folded into the V1 baseline). Execute the staged dump-and-restore onto PostgreSQL 19 GA per [guides/deployment.md](guides/deployment.md#postgresql-engine-upgrade-dump-and-restore) once ready, moving desktop `CONFIGURED_POSTGRES_BUILD_IDENTITY` in lockstep ([guides/desktop.md](guides/desktop.md)).
- **Runtime DB privilege verification on live host.** Deploy scripts provision least-privilege `hotel_app` (`deploy/db-least-privilege.sql`, consolidated baseline, + post-fold patches `0002`–`0007`); verify `SELECT current_user = 'hotel_app'` on production/staging backend connections.
- **PDPA retention activation sign-off.** Automated hourly session purge, 24h staged-upload cleanup, staff eKYC s.42 step-up erasure (`POST /api/ekyc/admin/applications/{id}/erase`), retention preview (`GET /api/system/retention/preview`), and the daily leader-locked `pdpa_data_retention` worker (`retention_ekyc_days`, `retention_inactive_guest_days`, `retention_audit_log_months`, all default `0`/disabled, folded into V1 baseline `2026-12-05`) are shipped; enabling non-zero retention windows awaits legal counsel sign-off ([security.md#4-data-retention-policy-active--draft-matrix](security.md#4-data-retention-policy-active--draft-matrix)).

## P1 — Decided, External / Operator Gated

- **Backup restore drill & webhook monitoring.** Configure `SALIMINN_ALERT_WEBHOOK` + external `/health` uptime probe and execute one quarterly isolated restore drill ([security.md#5-backup--quarterly-restore-drill](security.md#5-backup--quarterly-restore-drill)).
- **Legal review & processor DPA register.** Legal sign-off on `2026-11-18` PDPA corpus, Sarawak Cap. 64 disclosures, and third-party processor/DPA register (`PayPal`, `Google`, `Cloudflare`, `SMTP`, AIC host).

## P2 — Engineering Backlog

- **Desktop OS signing certificates.** Minisign updater signing (`TAURI_SIGNING_PRIVATE_KEY`) is live; provision Windows PFX and Apple Developer ID + notarization secrets and verify signed installers end-to-end ([guides/desktop.md#4-platform-packaging-os-signing--ci](guides/desktop.md#4-platform-packaging-os-signing--ci)). Session persistence across desktop restarts remains an accepted limitation (SameSite cookie origin boundary).
- **Android production keystore provisioning.** Env-driven `signingConfigs.release` (`ANDROID_KEYSTORE_*`, `ANDROID_VERSION_*`) and Play Store AAB CI builds (`bundleRelease` in `android-ci.yml`) are wired; provisioning a production upload keystore remains when preparing Play Store / MDM distribution ([guides/android.md](guides/android.md)).
- **Dependabot alert #13 (Linux desktop `glib 0.18.5` soundness).** `gtk 0.18` pins `glib ^0.18` across Tauri 2.x; unfixable until Tauri migrates to GTK 4.
- **UI/UX table & load-baseline follow-up.** Legacy admin views are consolidated onto shared `DataTable`; periodic load-baseline runs remain manual.

## Recent Milestone (Shipped — Reference Only)

- **Wave B + Wave C Six-Domain Enhancement (`0007_six_domains_enhancement.sql` / `1.7`).** Delivered end-to-end across `hotel-app-be` (`53` modules, OpenAPI regenerated), `hotel-web-fe` (staff + guest portal + 4-locale i18n), `hotel-desktop` DB mirror, and `hotel-android` (`20` feature packages, `163` offline + `2` E2E tests): Users/RBAC/Teams (`user_permissions` `allow`/`deny` + `expires_at`, `must_change_password`, `reset-mfa`, `force-password-reset`, `RouteAccessSimulator`, `RolesMatrixView`), Rooms/Amenities/Timeline (`room_amenities`, `wing`, `bed_override`, `image_captions`, Android rooms parity), Utilities Management (`utility_*` tables, anomaly detection, idempotency, Android `UTILITY_READING_CREATE` offline sync), Promotions/Rules/Simulator (`promotion_rate_plans`, `promotion_exclusions`, budget caps, dry-run simulator), Vouchers/Batches/Stored-Value/QR/CSV (`voucher_batches`, local WASM QR, audited reveal & masked CSV export), and Event & Banquet Management (`event_venues`, `hotel_events`, `event_line_items`, `event_tasks`, `pg_advisory_xact_lock` overlap guard, `fnb_banquet` ledger posting, public guest-portal feed, Android events). See [features.md](features.md).

## Standing Policy Decisions

- **iOS native development: paused.** Focus remains on Web SPA (`hotel-web-fe`), Desktop (`hotel-desktop`), and Android (`hotel-android`); any SwiftUI/Metal plans are on hold until explicitly resumed.

- **Branch protection (`master-protection`).** Active ruleset requires PR + 17 status checks for non-admins while allowing repo admin bypass (`RepositoryRole: always`).
- **Guest portal forgot-password & max-booking-window: won't do.** Intentionally omitted by product decision.
- **Zero-balance un-invoiced ledger rows read "Draft", not "Paid".** Matches `ui_status='draft'` backend semantics; reversal rows remain "Paid".
