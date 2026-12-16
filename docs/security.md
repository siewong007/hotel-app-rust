# Security, Readiness & Operations

Canonical production security runbook, PDPA retention & breach procedures, backup/restore drill, readiness assessment (`2026-12-16`), and go-live checklist. Root vulnerability-reporting policy lives in [../SECURITY.md](../SECURITY.md).

## Table of Contents

1. [Release & Runtime Security Controls](#1-release--runtime-security-controls)
2. [Operational Runbooks](#2-operational-runbooks)
3. [PDPA Compliance, Requests & Breach Response](#3-pdpa-compliance-requests--breach-response)
4. [Data Retention Policy (Active + Draft Matrix)](#4-data-retention-policy-active--draft-matrix)
5. [Backup & Quarterly Restore Drill](#5-backup--quarterly-restore-drill)
6. [Production Readiness Assessment & Backlog](#6-production-readiness-assessment--backlog)
7. [Production Go-Live Checklist](#7-production-go-live-checklist)

---

## 1. Release & Runtime Security Controls

- **Release gates**: CI ([`.github/workflows/ci.yml`](../.github/workflows/ci.yml), [`.github/workflows/android-ci.yml`](../.github/workflows/android-ci.yml)) and Security (`security.yml`: Gitleaks, CodeQL, `cargo audit`, `bun audit` + dependency review) must pass cleanly before deployment. Production deploys run strictly from green `master` CI runs.
- **Non-development environment invariants** (startup refuses invalid combinations across `staging` and `production` in `hotel-app-be/src/core/config.rs` unless `HOTEL_DESKTOP_MODE=1`):
  - `ENVIRONMENT=production` (or `APP_ENV=production`)
  - HTTPS-only non-localhost `ALLOWED_ORIGINS` and `PUBLIC_BASE_URL` (no credentials, paths, or queries) and non-localhost `PASSKEY_RP_ID`
  - `JWT_SECRET` (≥32 chars, no placeholder prefixes)
  - `TOTP_ENCRYPTION_KEY` set, valid (base64/hex of 32 bytes or ≥32 ASCII chars), and no placeholder prefix (`CHANGE_ME`/`REPLACE_WITH`) — required in all non-dev startup so TOTP seeds are always AES-256-GCM encrypted at rest
  - `SKIP_EMAIL_VERIFICATION=false`
  - Valid distinct `TURNSTILE_SITE_KEY` / `TURNSTILE_SECRET_KEY` and `https://` `TURNSTILE_VERIFY_URL` when `TURNSTILE_ENABLED=true`
  - `https://` `PAYPAL_API_BASE` (non-sandbox in `production` when `PAYPAL_ENABLED=true`, unless staging explicitly sets `PAYPAL_ALLOW_SANDBOX=true`)
  - `SMTP_SECURITY=none` blocked in production unless `SMTP_ALLOW_INSECURE_PLAINTEXT=true`
- **Database privilege separation**: Production and staging deploy scripts apply catalog patches as `hotel_admin`, provision the restricted `hotel_app` runtime role (`deploy/db-least-privilege.sql`, consolidated baseline, + post-fold patches `0002`–`0007`, granting `hotel_app` runtime permissions on the 13 new tables/sequences added in `0007_six_domains_enhancement.sql`), revoke `UPDATE`/`DELETE`/`TRUNCATE` on `audit_logs`, its partitions, and six compliance/forensic tables (`ekyc_access_events`, `ekyc_decision_history`, `ekyc_sensitive_reveals`, `consent_records`, `notification_consent_events`, `booking_history`), pin `search_path = pg_catalog, public, pg_temp` on all user-defined public functions, and run the backend under `hotel_app` with `HOTEL_APP_PASSWORD`. Never use `hotel_admin` for runtime API requests.
- **Native Android client security (`hotel-android/`)**: Staff-only login/session guard rejects guest-only accounts (`isGuestOnlyAccount`), JWT access tokens live in memory, refresh cookies and offline SQLite (`HotelLocalDatabase`) use AES-GCM encryption backed by Android Keystore, cold-launch `BiometricPrompt` activates before `restoreSession()` with a 30s background idle re-lock, RBAC filters routes/deep-links/search/actions, offline queue (`OfflineOpsCoordinator`, including `UTILITY_READING_CREATE` keyed by `utility_meter:<id>` + UUID `Idempotency-Key`) enforces `LocalDataScope` origin/user/session-generation isolation, release builds enforce `ALLOW_CLEARTEXT=false`, domain-only URLs (`ServerUrlNormalizer`), R8 shrinking, and unconditional `FLAG_SECURE`, and sign-out/server-switch clears caches, files, widget, search history, and biometric lock state ([guides/android.md](guides/android.md)).
- **Desktop client boundary (`hotel-desktop/`)**: Offline/local runtime is explicitly outside web production server controls (`postgres-password.txt` mode `0600` in app data dir; OS file lock `.desktop.lock` enforces single instance; `unix_socket_directories = ''` loopback-only Postgres; strict local-only `tauri.conf.json` CSP; `X-Desktop-Client-Token` + `X-Desktop-Instance` sidecar guard; `0600` non-symlink local backups verified with `pg_restore --list` TOC allowlist; tagged release builds fail closed without `TAURI_SIGNING_PRIVATE_KEY`, require `https://` timestamping, and drop CLI `--password` notarization, [guides/desktop.md](guides/desktop.md)).
- **Backend & Edge/Web hardening (`hotel-app-be/`, `hotel-web-fe/`, `deploy/`)**: Production crates enforce `#![deny(unsafe_code)]` and `clippy::unwrap_used` deny lints; multi-rotation refresh-token reuse detection (`refresh_token_history`); 72-byte max password length (preventing bcrypt truncation); runtime `user_permissions` `allow`/`deny`-beats-`:manage` and `expires_at` enforcement (`core/rbac_cache.rs` caps TTL at next grant expiry); `must_change_password` / `password_reset_required_at` + audited admin `reset-mfa` (clearing 2FA, passkeys, and active sessions) and `force-password-reset`; elevated `settings:manage` guard on `security`, `service_tax_rate`, `tourism_tax_rate`, and `auto_checkin_requires_ekyc`; `ekyc:reveal_sensitive` gates email/phone search; `promotions:manage` gates audited voucher plaintext reveal (`POST /api/admin/vouchers/{id}/reveal` → `voucher.revealed`) and audited formula-injection-safe masked CSV export (`GET /api/admin/vouchers/export` → `voucher.exported`, `csv_cell`, `Cache-Control: private, no-store`); sanitized allowlisted `GET /api/guest-portal/events` (IP rate-limited, strips internal/financial/organizer PII); `pg_advisory_xact_lock` event venue overlap guard + dual-permission `bookings:update` + `ledgers:create` requirement for event ledger posting (`fnb_banquet`); utility reading anomaly detection (`negative_jump`, `vacant_room_usage`, `above_daily_max`, `spike_vs_avg`) + `(meter_id, idempotency_key)` deduplication; `guest` excluded from `help` route policy; guest portal capped at 10 active sessions/guest with locked-account blocking; rate-plan and room-rate mutations unify under `rooms:write`; data-transfer enforces per-user upload ownership/caps and KDF bounds ([guides/data-transfer.md](guides/data-transfer.md)); per-surface Nginx CSP isolates PayPal to `/guest.html` (`Referrer-Policy: no-referrer`) and sandboxes SVGs; Caddy enforces `trusted_proxies_strict` + `Cf-Connecting-Ip` and redacts capability URIs and sensitive headers from access logs.

---

## 2. Operational Runbooks

### Monthly Access Reviews & Incident Response

Monthly: review active staff accounts, assigned RBAC roles, passkeys, and `audit_logs`; remove dormant accounts and force credential re-enrollment on uncertain ownership.

For suspected account or token compromise:

1. Deactivate the account, trigger `reset-mfa` (clears 2FA, deletes passkeys, revokes sessions) / `force-password-reset` (`must_change_password = true`), or reset its password in User Management (`manager` or `super_admin`).
2. Copy relevant application, Caddy journald, and GitHub Actions logs off-host before cleanup.
3. Audit `audit_logs` and DB state across the incident window.
4. Rotate `JWT_SECRET` (invalidates all staff access tokens), SSH/API credentials, and confirm CORS/proxy rules.
5. Require independent reviewer approval before reactivation.

### Backup & Operational Webhook Alerting

- `deploy/check-backup-health.sh` fires transition-deduped webhook POSTs (`{"text": "saliminn backup-health: UNHEALTHY: …"}` and recovery notifications) when `/opt/saliminn/backup-alert.env` sets `SALIMINN_ALERT_WEBHOOK=<url>`.
- The backend runtime (`hotel-app-be/src/core/alerting.rs`) emits SSRF-validated, cooldown-deduped (`ALERT_WEBHOOK_COOLDOWN_SECS=3600`) operational webhook alerts (`ALERT_WEBHOOK_URL` or fallback `SALIMINN_ALERT_WEBHOOK`, formatted via `ALERT_WEBHOOK_FORMAT=text|discord`) on scheduler/job failures, audit-log sink failures, and persistent email delivery failures.
- Nightly `saliminn-backup.timer` (`database-backup.sh`) supports encrypted off-site sync (`age` + `rclone copy` + `rclone check`) when `SALIMINN_OFFSITE_REMOTE` and `SALIMINN_AGE_RECIPIENTS_FILE` are configured on `saliminn-backup.service`. **By owner decision (`2026-09-25`)**, production backups remain local-only on the AIC VPS (`"offsite": false` expected; [guides/deployment.md#aic-vps-access--operations](guides/deployment.md#aic-vps-access--operations)).

### Maintenance Mode

No app toggle exists; Caddy returns HTTP `503` while keeping `/health` open:

- `deploy/docker-compose.prod.yml` does not run Caddy; maintenance mode is controlled in the host Caddy configuration (`/etc/caddy/saliminn.Caddyfile` or `deploy/Caddyfile` via `MAINTENANCE_MODE=on`).
- **Host Caddy (`/etc/caddy/saliminn.Caddyfile`)**: Insert `@maintenance not path /health` → `respond 503` directly above `@backend` and run `caddy validate && systemctl reload caddy` (`deploy.sh` regenerates the site file automatically on next release).

### Payment Reconciliation (Weekly or Incident)

1. Export period payments (`payments:read`) and compare against PayPal activity logs and bank statements.
2. Inspect missing PayPal/bank entries in the app first (missed webhooks / unentered claims), then app records absent at the processor, and review `system/jobs/failures` (`receipts` / webhook errors).
3. Correct via payment void/re-record screens (closed-day night-audit reversals) — never mutate `payments` rows directly in SQL.
4. Log reconciliation outcome and escalations.

---

## 3. PDPA Compliance, Requests & Breach Response

Governing Malaysian & Sarawakian statutes: **PDPA 2010 (Act 709) as amended by PDPA (Amendment) Act 2024 (Act A1727)**, **CPETTR 2024**, **Registration of Guests Act 1965 (Act 381)**, **Service Tax Act 2018 (Act 807)**, **Tourism Tax Act 2017 (Act 791)**, **Income Tax Act 1967 (Act 53)**, and **Control of Smoking Products for Public Health Act 2024 (Act 852)**.

### Data-Breach Response (PDPA s.12B)

1. **Contain**: Deactivate compromised accounts; switch edge proxy to maintenance mode (`503`) if public intake is exposed.
2. **Preserve**: Export backend logs, Caddy journal, and relevant `audit_logs` partitions off-host.
3. **Scope**: Correlate `audit_logs` (`resource_type`, `action`, `ekyc_document_downloaded`) to identify affected data subjects.
4. **Notify (mandatory statutory windows)**: For breaches causing or likely to cause significant harm:
   - Notify **JPDP (Personal Data Protection Commissioner)** as soon as practicable and **within 72 hours** of awareness.
   - Notify **affected data subjects within 7 days** after initial Commissioner notification.
5. **Remediate & rotate**: Rotate `JWT_SECRET`, DB/API credentials, review independently before closing.

### Data-Subject Requests & eKYC Biometric Withdrawal (PDPA ss. 30, 34, 40, 42, 43A)

1. Verify identity or lawful parental/guardian authority (`Regulations 2013 r.4` for minors <18).
2. **21-day clock**: Fulfill Data Access (s.30), Correction (s.34, plus self-service `PATCH /api/guest-portal/me/profile`), and Portability (s.43A JSON/CSV) within **21 calendar days** (written extension notice up to +14 days if strictly necessary).
3. **eKYC image & PII erasure on verified s.42 withdrawal**: Staff with eKYC permissions execute step-up password re-authentication via `POST /api/ekyc/admin/applications/{id}/erase` (`modules/ekyc/routes.rs`, UI `StepUpDialog` + `EkycManagementPage`). The backend blocks erasure if an active stay or open city-ledger balance exists, canonicalizes uploaded image paths inside `ekyc` upload storage, unlinks the biometric blobs, scrubs PII columns, marks the row `status='erased'` with `erased_at`, `erased_by`, and `erasure_reason` (patch `0005`), preserves non-biometric verification state/`ekyc_decision_history`, and writes an immutable `audit_logs` entry.

---

## 4. Data Retention Policy (Active + Draft Matrix)

Under PDPA s.10, personal data must not outlive its purpose while honoring 7-year Malaysian tax/corporate retention and Registration of Guests statutes. Draft rows require legal counsel sign-off before enabling automated purges.

| Store | Contents | Retention / Policy | State |
|---|---|---|---|
| `refresh_tokens`, `refresh_token_history`, `guest_portal_sessions`, `user_sessions`, `consumed_oauth_tokens` | Expired/revoked sessions & replay markers | **7 days** post-expiry/revocation (`session_purge_*_days`, cap `10` active/user and `10` active/guest); `refresh_token_history` cascades with `refresh_tokens`; expired `consumed_oauth_tokens` pruned on insert | **Live** — hourly `modules/auth/session_retention.rs` + `ON DELETE CASCADE` |
| `private_uploads/data-transfer` | Staged backup imports | Deleted on completion/discard; orphans swept after **24h** | **Live** — `modules/data_transfer/jobs.rs` |
| `job_runs` | Background scheduler history | **7 days** — pruned during night audit upkeep | **Live** — `modules/night_audit/scheduler.rs` |
| `rate_limit_buckets` | Fixed-window counters | Pruned every 10 min | **Live** — `main.rs` maintenance loop |
| Host logs & backups | App/Caddy logs; dumps & uploads tarballs | Logs **14d** (`logrotate`); **14** nightly / **5** predeploy dumps, **7** upload tarballs | **Live** — host cron/systemd |
| `audit_logs` partitions | Partitioned append-only trail (dual-layer triggers + `hotel_app` revocations) | `retention_audit_log_months` (default `0`/off; **12-month floor** enforced in SQL `prune_audit_logs_partitions`) | **Implemented (disabled)** — `modules/system/retention.rs` (folded into V1 baseline `2026-12-05`), awaits legal sign-off |
| `private_uploads/ekyc` + `ekyc_verifications` PII | Biometric selfies, ID scans & PII | `retention_ekyc_days` post-terminal state (default `0`/off; **30-day floor**) + immediate step-up s.42 erase | **Implemented (worker off by default; s.42 erase live)** — `modules/system/retention.rs`, `modules/ekyc` |
| `guests` (`anonymized_at`) | Inactive contacts (`hard_delete` FK-blocked) | `retention_inactive_guest_days` post-last-stay with zero active stays/balances (default `0`/off; **90-day floor**) | **Implemented (disabled)** — `modules/system/retention.rs` (folded into V1 baseline `2026-12-05`), awaits legal sign-off |
| `email_deliveries` | Outbound mail queue/history | **Proposed:** 90 days post-terminal state | **Draft** — awaits legal sign-off |
| `consent_records`, `notification_consent_events` | Explicit PDPA consent proofs | Relationship + statutory limitation (6–7 years) | **Retained** |
| `bookings`, `booking_guests` | Guest register particulars | Statutory retention per Act 381 & Act 791 | **Retained (do not purge)** |
| `invoices`, `customer_ledgers`, `payments`, `night_audit_*` | Financial & tax ledgers | **7 years** statutory retention (Income Tax Act s.82, Companies Act s.245, SST/TTx) | **Retained (do not purge)** |

---

## 5. Backup & Quarterly Restore Drill

Nightly host dumps (`nightly-*.dump` + `uploads-*.tar.gz`) remain on `/opt/saliminn/backups`. Off-host shipping requires an external encrypted storage destination (`age` + `rclone` check).

### Quarterly Isolated Restore Acceptance Drill

1. Decrypt the target dump and matching uploads tarball only on an isolated restore host.
2. Start a fresh PostgreSQL 19 container with an empty volume (never target production).
3. Run `pg_restore --clean --if-exists --no-owner -d hotel_management <dump>`.
4. Extract `uploads-*.tar.gz` into the restore host's data dir and confirm sample eKYC/document paths resolve.
5. Boot the matching backend image against the restored DB and verify `GET /health`.
6. Spot-check bookings, ledgers, invoices, users, guest documents metadata, and audit rows.
7. Record RTO, RPO verification (≤24h implied by nightly schedule), verifier, and remediation gaps.

---

## 6. Production Readiness Assessment & Backlog

Verified `2026-12-16` (incorporating consolidated V1 baseline, post-fold patches `0002`–`0007` up to `0007_six_domains_enhancement.sql`, non-dev `TOTP_ENCRYPTION_KEY` & `PUBLIC_BASE_URL` enforcement, `hotel_app` least-privilege role + compliance/forensic table revocations, runtime `user_permissions` `allow`/`deny` + `expires_at`, `refresh_token_history` reuse detection, backend webhook alerting & `pdpa_data_retention`, `booking_groups`, `2026-11-18` PDPA legal corpus, restored-DB boot smoke + Playwright E2E CI, and native Android client `hotel-android/`). **Verdict: Ready with conditions** — application auth, RBAC, SQL parameterization, audit immutability, CSP/CORS, and CI/security pipelines are strong; operator/legal gates remain before calling the system fully certified.

### Open Prioritized Backlog

| # | Sev | Area | Finding & Current Status | Closing Evidence |
|---|---|---|---|---|
| 1 | P1 | Database | Server/CI pin `postgres:19beta3` (desktop `19beta2`); beta clusters require `pg_dump`/`pg_restore` to reach PG 19 GA (Beta 4 reverts cleared in consolidated V1 baseline) | Staged `pg_dump`→`pg_restore` rehearsal & GA cutover ([guides/deployment.md](guides/deployment.md)) |
| 2 | P1 | Backup | Off-site `age`+`rclone` wired in `database-backup.sh`, **declined by owner `2026-09-25`** (`"offsite": false` accepted single-VPS risk) | Configured remote destination + verified remote pull/restore |
| 3 | P1 | Database | Least-privilege `hotel_app` runtime role wired in deploy scripts (`deploy/db-least-privilege.sql`, consolidated baseline, + post-fold patches `0002`–`0007`) — confirm live on host | `SELECT current_user` on backend connection returns `hotel_app` |
| 4 | P1 | Observability | Backup webhook (`SALIMINN_ALERT_WEBHOOK`) and backend webhook (`ALERT_WEBHOOK_URL`) code shipped; configure external endpoint & uptime `/health` monitor on host | Live webhook POST on forced fail + external `/health` monitor |
| 5 | P1 | DR | Full-DB restore boot smoke automated in `ci.yml`; zero executed production restore drill record on file | Completed quarterly drill log (§5) |
| 6 | P1 | Compliance | Session/staging retention live; s.42 erase live; automated eKYC purge, guest anonymization & audit partition drop implemented in `modules/system/retention.rs` (default `0`/off, folded into V1 baseline `2026-12-05`) awaiting legal sign-off | Signed-off retention policy (§4) + enabled non-zero retention windows |
| 7 | P2 | Compliance | Third-party processor / DPA register (`PayPal`, `Google`, `Cloudflare`, `SMTP`, AIC host) not yet documented outside privacy notice | Completed DPA register + counsel sign-off |
| 8 | P2 | Desktop & Android | Tauri minisign active; desktop OS signing secrets & Android upload keystore secrets (`ANDROID_KEYSTORE_*`) remain unprovisioned for public distribution | Signed/notarized desktop installers + signed Android AAB |
| 9 | P2 | Testing | 99 BE test files, 427 FE Vitest files (`398` in `src/` + `29` in `salim-inn/`), 61 WASM tests, Playwright desktop/mobile E2E, restored-DB CI boot smoke, desktop script tests, and 43 Android test suites (`163` offline + `2` env-gated E2E) pass; annual load baseline remains open | Completed load baseline run |

---

## 7. Production Go-Live Checklist

1. **Operator/Host**: Confirm `SELECT current_user = 'hotel_app'`, configure `ALERT_WEBHOOK_URL` / `SALIMINN_ALERT_WEBHOOK` + external `/health` monitor, complete one quarterly restore drill (§5), execute PG 19 GA upgrade when ready ([guides/deployment.md](guides/deployment.md)), provision desktop OS signing certs ([guides/desktop.md](guides/desktop.md)), and provision Android upload keystore secrets ([guides/android.md](guides/android.md)).
2. **External/Legal**: Counsel sign-off on `2026-11-18` PDPA legal corpus, Sarawak Cap. 64 / DPO disclosures, §4 retention schedule (to activate non-zero `retention_*` settings), third-party processor/DPA register, authenticated penetration test, and Cloudflare WAF/SSH review.
3. **Code Follow-up**: Add `email_deliveries` purge once 90-day policy is signed off.

Update Backlog (§6), Verdict, and [../README.md](../README.md) Status once all gates carry closing evidence.
