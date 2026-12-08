# Deployment & Infrastructure Guide

Canonical operations guide for Docker Compose, OCI dev environments, production and staging deployments, AIC VPS host access, PostgreSQL V1 patching/drift reporting, and the PostgreSQL engine upgrade runbook.

## Table of Contents

1. [Quick Start (Docker Compose)](#quick-start-docker-compose)
2. [Oracle Cloud Always Free Development](#oracle-cloud-always-free-development)
3. [Production & Staging Environments](#production--staging-environments)
4. [AIC VPS Access & Operations](#aic-vps-access--operations)
5. [Manual & Multi-Replica Deployment](#manual--multi-replica-deployment)
6. [Environment Configuration](#environment-configuration)
7. [Database Setup, Patching & Schema Drift](#database-setup-patching--schema-drift)
8. [PostgreSQL Engine Upgrade (Dump and Restore)](#postgresql-engine-upgrade-dump-and-restore)
9. [Monitoring, Backups & Log Rotation](#monitoring-backups--log-rotation)
10. [Troubleshooting](#troubleshooting)

---

## Quick Start (Docker Compose)

The only Compose file is [`deploy/docker-compose.prod.yml`](../../deploy/docker-compose.prod.yml). It runs the production stack on `/opt/saliminn` and expects pre-loaded release images and host-provisioned secrets (`deploy/deploy.sh` / `deploy/deploy-staging.sh`).

```bash
git clone https://github.com/siewong007/hotel-app-rust.git
cd hotel-app-rust
# Production/staging images and /opt/saliminn[-staging] paths are managed by
# deploy/deploy.sh and deploy/deploy-staging.sh against deploy/docker-compose.prod.yml.
```

---

## Oracle Cloud Always Free Development

`infra/terraform/oci/environments/dev` provisions a development stack on one Oracle Ampere A1 Flex VM (2 OCPU / 12 GB defaults) running `deploy/docker-compose.prod.yml`. See [infra/terraform/oci/README.md](../../infra/terraform/oci/README.md) for Vault secret prerequisites, Object Storage state, and Always Free limits. PostgreSQL 19 (`postgres:19beta3`) on this VM is for development/preview only.

---

## Production & Staging Environments

Production (`saliminn.my`) and staging (`staging.saliminn.my`) coexist on the AIC VPS in isolated Compose projects.

| Item | Production | Staging |
|---|---|---|
| Dir | `/opt/saliminn` | `/opt/saliminn-staging` |
| Host | `saliminn.my` | `staging.saliminn.my` |
| API port | `127.0.0.1:3030` | `127.0.0.1:3031` |
| FE port | `127.0.0.1:8081` | `127.0.0.1:8083` |
| DB container | `saliminn-db` | `saliminn-staging-db` |
| Volume | `saliminn_postgres_data` | `saliminn-staging_postgres_data` |
| PostgreSQL | `postgres:19beta3` | `postgres:19beta3` |
| Auth | public (Cloudflare) | Edge-secret header `X-Staging-Access` (`/opt/saliminn-staging/edge-secret.txt`, `STAGING_REQUIRE_EDGE_SECRET=true`, `403` without header) + UI-only Caddy basic auth (`/opt/saliminn-staging/basic-auth.hash`, `401`) + Cloudflare |
| Workflow | `deploy.yml` (`master` after green CI only) | `deploy-staging.yml` (`master` CI or CI-verified `master` ancestor SHA `workflow_dispatch`; `pause-check` skips when frozen/paused) + `staging-power.yml` (`envctl`) |

### Staging specifics

- **DNS / Cloudflare / Freeze**: `staging.saliminn.my` proxies through Cloudflare, requires `X-Staging-Access` across all paths (`403` without it), and returns `401` on `/` until basic auth is supplied. `deploy-staging.yml` sets `PUBLIC_DNS_CUTOVER: "true"` to verify public HTTPS alongside localhost probes, restricts manual `workflow_dispatch` SHAs to CI-verified `master` ancestors, and skips cleanly via `pause-check` when `/etc/envctl/frozen/saliminn-staging` or `/opt/saliminn-staging/PAUSED` is present.
- **Capacity & `Staging power`**: The VPS has 2 GB RAM running `saliminn`, `saliminn-staging`, `payroll`, and `online-shopping` stacks. Use [`.github/workflows/staging-power.yml`](../../.github/workflows/staging-power.yml) (`Staging power`, owner-only `workflow_dispatch` using forced-command `ENVCTL_SSH_KEY` → `envctl <status|on|off> <env>`) to freeze/unfreeze non-prod stacks without touching data volumes or production.
- **Staging demo data**: Deploys initialize fresh volumes with baseline + `seed.sql` + patches only (`seed` binary is not in the backend image and `saliminn-staging-db` binds no host port). Seeding staging requires copying a Linux `seed` build to the host against the container network with `APP_ENV=staging` and `SEED_STAFF_PASSWORD` (never `ENVIRONMENT=production`; see [hotel-app-be/database/README.md](../../hotel-app-be/database/README.md)).

### Caddy HTTPS Architecture

The host Caddy process owns ports `80`/`443`, terminates TLS, sets security headers (`Strict-Transport-Security`, `-Server`, `Permissions-Policy`, `Referrer-Policy`, `Cross-Origin-Opener-Policy: same-origin`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`), enforces `260MB` (`/api/data-transfer/import/uploads`) and `15MB` (`@backend`) body limits, redacts capability-token URIs and sensitive headers (canonical `Sec-Websocket-Protocol`, `X-Booking-Access-Token`, `X-Desktop-Client-Token`, `X-Step-Up`, `X-Backup-Passphrase`, plus `X-Staging-Access` on staging) from access logs, and serves frontend + API on the **same domain** (required for `SameSite=Lax` refresh cookies). `deploy.sh` preserves persistent `vps-infra` Compose resource limits via `docker-compose.prod.yml` overlay alongside disabled duplicate nginx gzip in `hotel-web-fe/nginx.conf`. Compose services bind only to `127.0.0.1` (`deploy/Caddyfile` holds the reference Caddyfile template with Cloudflare `trusted_proxies`, `trusted_proxies_strict`, and `client_ip_headers Cf-Connecting-Ip X-Forwarded-For`; `deploy.sh` and `deploy-staging.sh` auto-upgrade existing host `servers` blocks if those directives are missing).

> **gRPC-Web edge routing**: `PROXY_PREFIXES` in `hotel-web-fe/vite.config.ts`, `deploy/Caddyfile` (`@backend`), [`deploy/deploy.sh`](../../deploy/deploy.sh), and [`deploy/deploy-staging.sh`](../../deploy/deploy-staging.sh) all match `/api`, `/uploads`, `/health`, `/ws`, and `/hotel.*`. `VITE_GRPC_CONTEXTS` remains unset by default in CI web builds (REST default) for controlled per-context rollout ([../architecture/overview.md#grpc-web-transport-partial-rollout](../architecture/overview.md#grpc-web-transport-partial-rollout)).

---

## AIC VPS Access & Operations

- **Provider / Container**: AIC cloud Proxmox LXC (`vps-av1w`). Shared IPv4 `162.19.81.122` forwards **port `20049` only** to SSH (`443`/`80` belong to another tenant). Origin **IPv6** is `2001:41d0:306:277a::2450` (proxied by Cloudflare; `nodad` / `DuplicateAddressDetection=none` must remain configured in `/etc/systemd/network/eth0.network` + `/etc/sysctl.d/99-lxc-ipv6-dad.conf`).
- **Private key**: Dedicated local admin key `deploy/credentials/aic-vps-ed25519` (mode `0600`, pinned fingerprint `SHA256:HV6OszvuYmwmWRLEY7z7jm8GojWZJppJlDBHIhJVUxw`, gitignored) + `/root/.ssh/authorized_keys` (keep provider key `aic-cloud-support-key-2026`). Connect with:

```bash
ssh \
  -i deploy/credentials/aic-vps-ed25519 \
  -p 20049 \
  -o IdentitiesOnly=yes \
  -o StrictHostKeyChecking=yes \
  -o UserKnownHostsFile=deploy/credentials/aic-known-hosts \
  root@162.19.81.122
```

- **Host layout**: 13 containers across 5 Compose projects (`saliminn`, `saliminn-staging`, `payroll`, `online-shopping`, `online-shopping-hitpay-sandbox`) bound to loopback and fronted by host Caddy. Before DB maintenance, verify container & user:

```bash
docker inspect --format '{{.Name}} {{.State.Health.Status}}' saliminn-db
docker exec saliminn-db psql -U hotel_admin -d hotel_management -Atc 'SELECT current_database(), current_user;'
```

- **TLS & Cloudflare**: Cloudflare SSL mode is **Full**; host ports 80/443 are restricted to Cloudflare edge CIDRs and Caddy's `trusted_proxies` + `trusted_proxies_strict` + `client_ip_headers Cf-Connecting-Ip X-Forwarded-For` match them.
- **Backups (local-only decision 2026-09-25)**: All backups stay on the AIC host (`/opt/saliminn/backups`, `"offsite": false` expected; previous AWS accounts/S3/Route 53 were torn down on 2026-09-25, with pre-teardown snapshots archived under `/srv/backups/{aws-archive,lightsail-final-20260925}`).
- **Key rotation**: Add replacement public key to `/root/.ssh/authorized_keys`, test in a second session, then delete the old `hotel-app-local-aic-access-2026-09-05` line by comment. If the box returns 522 / *Network is unreachable*, raise a ticket with AIC (provider container outage).

---

## Manual & Multi-Replica Deployment

### Manual systemd + Nginx Setup

1. Create PostgreSQL role/DB (`CREATE USER hotel_admin ...; CREATE DATABASE hotel_management OWNER hotel_admin;`), initialize V1 baseline + seed + `make db-patch`, then execute `deploy/db-least-privilege.sql` as `hotel_admin` (which restricts `hotel_app` from schema DDL, `hotel_schema_revisions`, and `UPDATE`/`DELETE`/`TRUNCATE` on `audit_logs`, its partitions, and six compliance/forensic tables), set `\password hotel_app`, and run the backend with `hotel_app` (`deploy.sh` / `deploy-staging.sh` parse `secrets.env` via non-executing `load_env_file`, auto-generate `HOTEL_APP_PASSWORD`, and apply `db-least-privilege.sql` automatically):

```bash
HOTEL_PRIVILEGE_TEST=1 DATABASE_URL=postgresql://hotel_admin@127.0.0.1:55439/postgres \
  deploy/tests/run-runtime-privileges.sh   # verifies runtime privileges on disposable cluster
```

2. Build and run `hotel-app-be`:

```bash
cd hotel-app-be
cargo build --release
DATABASE_URL=postgres://hotel_app:<runtime-password>@localhost:5432/hotel_management \
  JWT_SECRET="your-random-secret-at-least-32-chars" \
  TOTP_ENCRYPTION_KEY="your-base64-or-32-char-totp-key" \
  BACKEND_PORT=3030 ALLOWED_ORIGINS=https://your-frontend-domain.com RUST_LOG=info \
  ./target/release/hotel-app-be
```

3. Build frontend (`cd hotel-web-fe && bun run build`, leave `VITE_API_URL` unset) and reverse proxy `/api`, `/uploads`, `/ws`, `/hotel.*`, and `/health` from the same origin with WebSocket `Upgrade` headers and ≥120s timeouts.

### Multiple Backend Replicas

Replicas share state via PostgreSQL with zero extra brokers: rate limits (`rate_limit_buckets`), `pg_notify` cache invalidation (`hotel_cache`), advisory-locked schedulers (`core::leader::spawn_exclusive`, ~30s failover), and staff data-change WebSockets (`hotel_data_changed`).

**Sticky sessions (`lb_policy ip_hash` in Caddy) are still required** because staged import uploads (`private_uploads/data-transfer/`), `IMPORT_JOBS` state, loyalty/support WS connections, and per-instance health/PayPal/JWKS caches are local to each replica.

---

## Environment Configuration

Three example files own their scope: root [`.env.example`](../../.env.example) (Docker Compose), [`hotel-app-be/.env.example`](../../hotel-app-be/.env.example) (full backend reference), and [`hotel-web-fe/.env.example`](../../hotel-web-fe/.env.example) (build-time `VITE_*`).

| Variable | Required | Default / Example | Purpose |
|---|---|---|---|
| `POSTGRES_PASSWORD` | Compose (`:?`) | (blank) | `hotel_admin` password |
| `HOTEL_APP_PASSWORD` | Compose (`:?`) | (auto-generated by deploy scripts) | Least-privilege `hotel_app` runtime DB password |
| `DATABASE_URL` | Backend | `postgres://hotel_app:...@host:5432/hotel_management` | PostgreSQL connection string (`DATABASE_MAX_CONNECTIONS >= 4`) |
| `JWT_SECRET` | Always | `≥32 chars` | JWT signing key (startup refuses weak/placeholder secrets) |
| `TOTP_ENCRYPTION_KEY` | Non-dev (`staging`/`prod`) | 32-byte base64/hex or ≥32 ASCII chars | AES-256-GCM TOTP secret encryption at rest (startup refuses unset/malformed/placeholder) |
| `ALLOWED_ORIGINS` | Non-dev (`staging`/`prod`) | `https://saliminn.my` | Non-localhost HTTPS CORS allow-list |
| `PUBLIC_BASE_URL` | Non-dev (if set) | `https://saliminn.my` | Non-localhost HTTPS origin for outbound links |
| `PASSKEY_RP_ID` | Non-dev (`staging`/`prod`) | `saliminn.my` | WebAuthn relying-party domain (non-localhost) |
| `TRUST_PROXY_HEADERS` | Behind proxy | `false` | Read `X-Forwarded-For` when set by trusted Caddy/Nginx |
| `APP_ENV` / `ENVIRONMENT` | Production | `production` | `APP_ENV` takes precedence; enforces non-dev boot guards |
| `PAYPAL_API_BASE` | Non-dev w/ PayPal | `https://api-m.paypal.com` | HTTPS required; prod refuses sandbox URL when `PAYPAL_ENABLED=true` unless `PAYPAL_ALLOW_SANDBOX=true` |
| `PAYPAL_ALLOW_SANDBOX` | Staging w/ PayPal sandbox | `false` | Explicit opt-out allowing sandbox `PAYPAL_API_BASE` under `ENVIRONMENT=production` |
| `PAYPAL_WEBHOOK_ID` | Production w/ PayPal | (unset) | PayPal webhook ID for `POST /api/webhooks/paypal` signature verification (returns 503 until set) |
| `SKIP_EMAIL_VERIFICATION` | Security | `false` (`true` on desktop) | Refused if `true` in non-dev environments |
| `TURNSTILE_ALLOWED_HOSTNAMES` | Optional | (`ALLOWED_ORIGINS` hostnames) | Comma-separated expected Turnstile widget hostnames |
| `UNSUBSCRIBE_SECRET` | Optional | (SHA-256 of `JWT_SECRET`) | HMAC key for v2 communications unsubscribe tokens |
| `SMTP_ALLOW_INSECURE_PLAINTEXT` | Optional | `false` | Must be `true` to permit `SMTP_SECURITY=none` in production |
| `GRPC_REFLECTION_ENABLED` | Optional | `true` in dev, `false` in staging/prod | Enables gRPC reflection endpoints |
| `SESSION_CACHE_TTL_SECS` | Optional | `5` | Process-local active-session cache TTL (`cache_bus`-invalidated) |
| `STAGING_REQUIRE_EDGE_SECRET` | Staging deploy | `true` | Requires `/opt/saliminn-staging/edge-secret.txt` (`X-Staging-Access`) |

### PayPal Webhook

Guest-portal PayPal checkout captures synchronously, so payments complete without a webhook. The webhook is the safety net: it records a capture whose browser never returned to the portal. Until `PAYPAL_WEBHOOK_ID` is set, `POST /api/webhooks/paypal` answers 503 and no PayPal call is made.

1. In the PayPal developer dashboard, open the app whose credentials the environment uses (the **live** app for production, the sandbox app for staging) and add a webhook for `https://<domain>/api/webhooks/paypal`, subscribed to `PAYMENT.CAPTURE.COMPLETED` and `PAYMENT.CAPTURE.DENIED`.
2. Copy the webhook's **Webhook ID**.
3. Production: set it as the `PAYPAL_WEBHOOK_ID` repository variable (`gh variable set PAYPAL_WEBHOOK_ID`). The deploy workflow writes it into the host's `secrets.env` on the next deploy, and `deploy.sh` logs whether verification is enabled. Staging has no CI provisioning path yet, so its value goes in the staging `secrets.env`.
4. Confirm with a real capture: PayPal's dashboard should show the delivery as succeeded. Simulator events may fail signature verification (403) and prove nothing either way.

---

## Database Setup, Patching & Schema Drift

Canonical V1 lifecycle reference: [hotel-app-be/database/README.md](../../hotel-app-be/database/README.md). On an empty database from the repo root:

```bash
make db-baseline DATABASE_URL="$DATABASE_URL"
```

### Patching an Installed V1 Database

`make db-baseline` finishes by applying the catalog, so fresh databases are already at head (`manifest.tsv`, generation 1, carrying post-fold patches `0002`–`0005` / revisions `1.2`–`1.5` after folding `0002–0038` on `2026-11-29` and `0002–0006` on `2026-12-05` into baseline+seed; future iterative patches continue sequentially). To converge an installed database, always take and verify a backup first, then run the catalog:

```bash
set -e
umask 077
patch_backup_path=$(mktemp "${TMPDIR:-/tmp}/hotel-v1-prepatch.XXXXXX.dump")
pg_dump --format=custom --no-owner --no-acl --file "$patch_backup_path" "$DATABASE_URL" &&
pg_restore --list "$patch_backup_path" >/dev/null &&
printf 'verified pre-patch backup: %s\n' "$patch_backup_path"
```

```bash
make db-patch DATABASE_URL="$DATABASE_URL"
```

Verify recorded revisions:

```bash
psql "$DATABASE_URL" -X -At -v ON_ERROR_STOP=1 -c \
  "SELECT generation || '.' || version || ' ' || name FROM public.hotel_schema_revisions WHERE generation = 1 ORDER BY version;"
```

### Read-Only Schema Drift Reporting

```bash
make db-schema-drift \
  TARGET_DATABASE_URL="$TARGET_DATABASE_URL" \
  BASELINE_DATABASE_URL="$BASELINE_DATABASE_URL"
```

Both URLs must be distinct. Exit `0` = identical schema, `2` = drift diff printed (`baseline`/`target`).

### One-Time Reset: Stale Pre-Fold Patch Lineage

Production and staging deploys (`deploy.sh` / `deploy-staging.sh`) **automatically** converge and retire the `2026-11-29` (`1.2..1.38`) and `2026-12-05` (`1.2..1.6`) folded lineages (`retire_folded_v1_patch_lineage()`, applying `0038` and/or `0002..0006` inline as needed) before running `apply-patches.sh`. Manual reset is only needed for local dev/desktop databases or older dumps whose `hotel_schema_revisions` still holds pre-fold names like `1.2 google-subject`, `1.2 deposit-forfeited`, or `1.2 seasonal-theme` (`patch 1.2 checksum mismatch` on boot):

1. Inspect `SELECT version, name, checksum FROM public.hotel_schema_revisions WHERE generation = 1 ORDER BY version;` (do **not** run step 3 if the database already matches the active `manifest.tsv`).
2. Take a verified `pg_dump` + `pg_restore --list` backup.
3. Delete only `version > 1` rows (keep `version = 1`, the frozen baseline lineage token):

```bash
docker exec saliminn-db psql -U hotel_admin -d hotel_management -X -v ON_ERROR_STOP=1 -c \
  "DELETE FROM public.hotel_schema_revisions WHERE generation = 1 AND version > 1;"
```

4. Re-run `deploy.sh` or `make db-patch` (on desktop, apply against port `5433` using `postgres-password.txt`, or restore after fresh re-init).

### Initial Administrator Password

```bash
cd hotel-app-be
DATABASE_URL="postgres://hotel_admin:strong_password@localhost:5432/hotel_management" \
  cargo run --bin fix_password -- admin '<strong-admin-password>'
```

---

## PostgreSQL Engine Upgrade (Dump and Restore)

Used when moving between incompatible PostgreSQL 19 beta data directories (`19beta3` → `19 GA`). Rehearse on staging (`STACK=saliminn-staging`) before production (`STACK=saliminn`).

### Prerequisite: Verify Beta4/RC/GA Blockers Removed

PostgreSQL 19 Beta 4 reverted SQL/PGQ (`hotel_graph`) and `ALTER TABLE ... SPLIT PARTITION` (`ensure_audit_logs_partition`). Pre-fold patches `0015` and `0016` (applied to prod/staging `2026-10-06` and folded into the V1 baseline on `2026-11-29`) removed both, **and must have run while still on `19beta3`** before taking the dump:

```bash
docker exec "${STACK}-db" psql -U hotel_admin -d hotel_management -Atc "
  SELECT count(*) FROM pg_class WHERE relkind = 'g';
  SELECT pg_get_functiondef('public.ensure_audit_logs_partition(date)'::regprocedure) ILIKE '%SPLIT PARTITION%';"
# Expect 0 and f
```

### Capture → Cutover → Restore → Verify

Use a subshell wrapper so secrets never leak into shell history (`STACK=saliminn` or `saliminn-staging`):

```bash
dc() (
  set -a; . "/opt/$STACK/secrets.env"; set +a
  IMAGE_TAG=$(cat "/opt/$STACK/current-tag") \
    docker compose --project-name "$STACK" -f "/opt/$STACK/docker-compose.prod.yml" "$@"
)
```

1. **Confirm state & ≥6 GiB free disk**: `docker exec ${STACK}-db psql -U hotel_admin -d hotel_management -c 'SELECT version();'` and `df -h /opt`.
2. **Verified logical dump + row-count baseline + off-host copy**:
   - `docker exec ${STACK}-db pg_dump --format=custom --no-owner --no-acl -U hotel_admin hotel_management > /opt/$STACK/backups/cutover-$TS.dump`
   - Verify with `pg_restore --list`, capture exact per-table `count(*)` (`pg_stat_user_tables` XML query to `/root/rowcounts-before.txt`), and `scp` a copy off-host.
3. **Stop & move `initdb/` aside** (prevents empty-volume auto-init from colliding with `pg_restore`):
   - `dc down` (NO `-v`), `mv /opt/$STACK/initdb /opt/$STACK/initdb.hold && install -d -m 0755 /opt/$STACK/initdb`.
4. **Tarball old volume for physical rollback**:
   - `docker run --rm -v ${STACK}_postgres_data:/from:ro -v /opt/$STACK/volbackup:/to alpine tar cf /to/pgdata-old.tar -C /from .` and verify `tar tf`.
5. **Recreate volume on new Postgres image**:
   - `docker volume rm ${STACK}_postgres_data && dc up -d postgres`. Verify `SELECT version();` shows the **new** engine (if rollback left an older compose pin on host, update `image:` before continuing).
6. **Restore & verify counts/sequences**:
   - `docker exec -i ${STACK}-db pg_restore --no-owner --no-acl --exit-on-error -U hotel_admin -d hotel_management < "$DUMP"`.
   - Diff `/root/rowcounts-before.txt` against post-restore `count(*)` and verify `last_value >= max(id)` on money/booking sequences and max `hotel_schema_revisions.version`.
7. **Restore `initdb/` directory & start stack**: `rmdir /opt/$STACK/initdb && mv /opt/$STACK/initdb.hold /opt/$STACK/initdb && dc up -d`. Verify `https://saliminn.my/` and `/health`, run `deploy.yml` against `master` tip, and remove `pgdata-old.tar` after one full business cycle.
8. **Desktop follow-up**: Bump `CONFIGURED_POSTGRES_BUILD_IDENTITY` in `hotel-desktop/src-tauri/src/postgres.rs`, `provision-pgsql.mjs` expectations, and `.github/workflows/desktop-build.yml` together ([desktop.md](desktop.md)).

---

## Monitoring, Backups & Log Rotation

- **Health checks**: `GET /health` (`{"status":"ok"}` via `SELECT 1`), `GET /ws/status`, and authenticated in-process counters on `GET /api/system/health` (`settings:manage`; there is no Prometheus `/metrics` endpoint).
- **Automated host backups**: `deploy.sh` installs `saliminn-backup.timer` (18:10 UTC) running `database-backup.sh` to create verified `nightly-*.dump` + `uploads-*.tar.gz` (retaining 14 nightly dumps, 5 predeploy dumps in `database-backup.sh` / 3 pruned per deploy in `deploy.sh`, and 7 upload archives), plus `saliminn-backup-health.timer` (every 15 min; staging uses `:10,:25,:40,:55`). `check-backup-health.sh` requires `/opt/saliminn/backup-alert.env` to be a non-symlink root-owned `0400`/`0600` file and fires transition-deduped webhooks (`--max-redirs 0`, public HTTPS URLs only) to `SALIMINN_ALERT_WEBHOOK` ([../security.md](../security.md)).
- **Log rotation**: `hotel-app-be` appends to `${HOTEL_LOG_DIR}/backend.log`; `deploy.sh`/`deploy-staging.sh` install `/etc/logrotate.d/saliminn{,-staging}` with `daily`, `maxsize 10M`, `rotate 7`, `copytruncate` (required because the process keeps the FD open), and `su`.

---

## Troubleshooting

- **Backend won't boot**: Check `DATABASE_URL`, `JWT_SECRET` (≥32 chars), `TOTP_ENCRYPTION_KEY` (required in production), non-localhost HTTPS `ALLOWED_ORIGINS` in prod, and `make db-patch`.
- **Desktop sidecar/PG issues**: Inspect `~/Library/Application Support/HotelApp/logs/` and run `bun run desktop:prepare:force`.
- **Slow queries**: Inspect `DATABASE_SLOW_STATEMENT_MS` logs and `pg_stat_statements`.
