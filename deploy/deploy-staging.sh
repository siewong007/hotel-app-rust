#!/usr/bin/env bash
# Deploy saliminn STAGING (staging.saliminn.my) on the same AIC VPS as prod.
#
# Usage (as root):
#   deploy.sh <40-character-git-sha> <extracted-release-directory>
#
# The GitHub workflow builds linux/amd64 images and transfers them over SSH.
# This script verifies and loads those images, preserves host-generated secrets
# and application data, waits for every service to become healthy, and rolls the
# application images back when a release fails. It never contacts ECR, S3, SSM,
# Route53, or another billable deployment service.
set -Eeuo pipefail
umask 077

readonly APP_DIR=/opt/saliminn-staging
readonly RELEASES_DIR="$APP_DIR/releases"
readonly COMPOSE_FILE="$APP_DIR/docker-compose.prod.yml"
readonly SECRETS_FILE="$APP_DIR/secrets.env"
readonly CURRENT_TAG_FILE="$APP_DIR/current-tag"
readonly ADMIN_PASSWORD_FILE="$APP_DIR/initial-admin-password"
readonly ADMIN_PASSWORD_MARKER="$APP_DIR/admin-password-initialized"
readonly BACKUP_DIR="$APP_DIR/backups"
readonly LOCK_FILE="$APP_DIR/deploy.lock"
readonly CADDY_FILE=/etc/caddy/Caddyfile
readonly CADDY_SITE_FILE=/etc/caddy/saliminn-staging.Caddyfile
readonly POSTGRES_IMAGE=postgres:19beta3
readonly COMPOSE_VERSION=v5.1.4
readonly COMPOSE_SHA256=33b208d7e76639db742fae84b966cc01dacae58ca3fc4dabbc907045aefdf0c4

TAG="${1:-}"
RELEASE_DIR="${2:-}"
COMPOSE_COMMAND=()

log() {
  printf '[saliminn-deploy] %s\n' "$*"
}

die() {
  printf '[saliminn-deploy] ERROR: %s\n' "$*" >&2
  exit 1
}

load_env_file() {
  local env_file="$1"
  [[ -r "$env_file" ]] || die "Environment file is unreadable: $env_file"
  local line key val
  while IFS= read -r line || [[ -n "$line" ]]; do
    line="${line%$'\r'}"
    [[ -z "${line//[[:space:]]/}" || "$line" =~ ^[[:space:]]*# ]] && continue
    if [[ "$line" =~ ^[[:space:]]*(export[[:space:]]+)?([A-Za-z_][A-Za-z0-9_]*)=(.*)$ ]]; then
      key="${BASH_REMATCH[2]}"
      val="${BASH_REMATCH[3]}"
      if [[ ${#val} -ge 2 && "${val:0:1}" == '"' && "${val: -1}" == '"' ]]; then
        val="${val:1:${#val}-2}"
      elif [[ ${#val} -ge 2 && "${val:0:1}" == "'" && "${val: -1}" == "'" ]]; then
        val="${val:1:${#val}-2}"
      fi
      if [[ "$val" == *$'\n'* || "$val" == *$'\r'* ]]; then
        die "Invalid control character in $env_file for key $key"
      fi
      export "${key}=${val}"
    else
      die "Malformed line in $env_file"
    fi
  done < "$env_file"
}

[[ $EUID -eq 0 ]] || die "run this script as root (sudo)"
# Frozen with envctl ("Staging power" workflow): skip, successfully, without
# touching containers. The VPS also stops any frozen container that starts.
if [[ -e "${ENVCTL_FROZEN_DIR:-/etc/envctl/frozen}/saliminn-staging" ]]; then
  log "saliminn-staging is frozen (envctl): deploy skipped. Turn it on first with Actions -> Staging power (saliminn-staging, on)."
  exit 0
fi
[[ "$TAG" =~ ^[0-9a-f]{40}$ ]] || die "image tag must be a 40-character lowercase Git commit SHA"
[[ -n "$RELEASE_DIR" && -d "$RELEASE_DIR" ]] || die "release directory does not exist: $RELEASE_DIR"

install -d -m 0750 "$APP_DIR" "$RELEASES_DIR"
exec 9>"$LOCK_FILE"
flock -n 9 || die "another saliminn deployment is already running"

required_payload=(
  deploy.sh
  database-backup.sh
  check-backup-health.sh
  docker-compose.prod.yml
  SHA256SUMS
  images/backend.tar.gz
  images/frontend.tar.gz
  initdb/01-v1-baseline.sql
  initdb/02-seed.sql
  database/apply-patches.sh
  database/patches/manifest.tsv
  database/patches/_begin.sql
  database/patches/_end.sql
  database/patches/0002_seasonal_theme.sql
  database/patches/0003_security_hardening.sql
  database/patches/0004_seasonal_theme_enhancements.sql
  database/patches/0005_notifications_v2_email_templates.sql
  database/patches/0006_pdpa_retention_and_ekyc_erasure.sql
  database/db-least-privilege.sql
)
for payload in "${required_payload[@]}"; do
  [[ -f "$RELEASE_DIR/$payload" ]] || die "release payload is missing $payload"
done

(
  cd "$RELEASE_DIR"
  sha256sum --check SHA256SUMS
) || die "release checksum verification failed"

ensure_host_runtime() {
  [[ $(uname -m) == x86_64 ]] || die "this release targets the confirmed x86-64 AIC VPS host"

  local packages=()
  command -v curl >/dev/null 2>&1 || packages+=(ca-certificates curl)
  command -v docker >/dev/null 2>&1 || packages+=(docker.io)
  command -v gzip >/dev/null 2>&1 || packages+=(gzip)
  command -v htpasswd >/dev/null 2>&1 || packages+=(apache2-utils)
  command -v logrotate >/dev/null 2>&1 || packages+=(logrotate)
  command -v openssl >/dev/null 2>&1 || packages+=(openssl)

  if (( ${#packages[@]} > 0 )); then
    log "Installing the Docker runtime prerequisites (first deployment only)"
    apt-get update
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "${packages[@]}"
  fi

  systemctl enable --now docker

  if docker compose version >/dev/null 2>&1; then
    COMPOSE_COMMAND=(docker compose)
  else
    log "Installing the pinned Docker Compose plugin (first deployment only)"
    local plugin_dir=/usr/local/lib/docker/cli-plugins
    local plugin_tmp
    install -d -m 0755 "$plugin_dir"
    plugin_tmp=$(mktemp "$plugin_dir/docker-compose.XXXXXX")
    curl --fail --silent --show-error --location \
      "https://github.com/docker/compose/releases/download/$COMPOSE_VERSION/docker-compose-linux-x86_64" \
      --output "$plugin_tmp"
    printf '%s  %s\n' "$COMPOSE_SHA256" "$plugin_tmp" | sha256sum --check --status - \
      || die "downloaded Docker Compose plugin failed checksum verification"
    chmod 0755 "$plugin_tmp"
    mv "$plugin_tmp" "$plugin_dir/docker-compose"
    docker compose version >/dev/null 2>&1 || die "Docker Compose plugin installation failed"
    COMPOSE_COMMAND=(docker compose)
  fi

  command -v caddy >/dev/null 2>&1 || die "host Caddy is missing; payroll currently depends on it, so install/repair it manually"
  [[ -f "$CADDY_FILE" ]] || die "host Caddyfile is missing: $CADDY_FILE"
}

ensure_capacity() {
  # Dangling image layers accumulate with every release and stale upload
  # fragments outlive failed transfers; reclaim both before measuring so a
  # slowly filling disk does not block a deploy that would fit. The age
  # guard keeps a parallel staging/prod upload in flight safe.
  docker image prune -f >/dev/null 2>&1 || true
  find /tmp -maxdepth 1 -name 'saliminn-*.tar.gz*' -mmin +60 -delete 2>/dev/null || true

  local available_kib
  available_kib=$(df --output=avail -k "$APP_DIR" | tail -n 1 | tr -d ' ')
  [[ "$available_kib" =~ ^[0-9]+$ ]] || die "could not determine free disk space"
  (( available_kib >= 6291456 )) \
    || die "at least 6 GiB of free disk is required for images, rollback, backup, and emergency swap"

  local swap_kib
  swap_kib=$(awk '/^SwapTotal:/ {print $2}' /proc/meminfo)
  if (( swap_kib < 1048576 )); then
    local swap_file=/var/lib/saliminn.swap
    # AIC production is a Proxmox LXC. The kernel will not let the container
    # swapon a file (EPERM), and a failed swapon under `set -e` used to abort
    # the whole deploy. Skip the file on containers; on a real VM keep the
    # best-effort 2 GiB file but never let swapon failure stop the release.
    if systemd-detect-virt --quiet --container 2>/dev/null; then
      log "Skipping emergency swap file: this host is a container ($(systemd-detect-virt --container 2>/dev/null)) and cannot swapon"
      if [[ -f "$swap_file" ]] \
        && ! swapon --show=NAME --noheadings 2>/dev/null | grep -Fxq "$swap_file"; then
        rm -f -- "$swap_file"
      fi
    else
      log "Adding 2 GiB of emergency swap because this shared VPS has less than 1 GiB configured"
      if [[ ! -f "$swap_file" ]]; then
        fallocate -l 2G "$swap_file"
        chmod 0600 "$swap_file"
        mkswap "$swap_file" >/dev/null
      fi
      if swapon --show=NAME --noheadings | grep -Fxq "$swap_file"; then
        :
      elif swapon "$swap_file"; then
        grep -Fq "$swap_file none swap sw 0 0" /etc/fstab \
          || printf '%s none swap sw 0 0\n' "$swap_file" >> /etc/fstab
      else
        log "swapon $swap_file failed; continuing without extra swap"
      fi
    fi
  fi
  printf 'vm.swappiness=10\n' > /etc/sysctl.d/99-saliminn-swap.conf
  sysctl -q -w vm.swappiness=10
}

ensure_secrets() {
  if [[ ! -f "$SECRETS_FILE" ]]; then
    log "Generating persistent database and JWT secrets on the VPS"
    local secrets_tmp
    secrets_tmp=$(mktemp "$APP_DIR/.secrets.env.XXXXXX")
    printf 'POSTGRES_PASSWORD=%s\nJWT_SECRET=%s\n' \
      "$(openssl rand -hex 32)" \
      "$(openssl rand -hex 48)" > "$secrets_tmp"
    chmod 0600 "$secrets_tmp"
    mv "$secrets_tmp" "$SECRETS_FILE"
  fi

  chmod 0600 "$SECRETS_FILE"
  load_env_file "$SECRETS_FILE"

  [[ "${POSTGRES_PASSWORD:-}" =~ ^[A-Za-z0-9._~-]{32,}$ ]] \
    || die "POSTGRES_PASSWORD in $SECRETS_FILE must be at least 32 URL-safe characters"
  local jwt_value=${JWT_SECRET:-}
  (( ${#jwt_value} >= 32 )) || die "JWT_SECRET in $SECRETS_FILE must be at least 32 characters"


  # Bank-transfer details are mandatory for the guest payment page. Init with the
  # hotel's general Maybank account when missing so staging/prod never show
  # "Bank transfer details are not currently available."
  ensure_secret_default() {
    local key="$1"
    local default="$2"
    local current tmp
    current=$(grep -E "^${key}=" "$SECRETS_FILE" 2>/dev/null | tail -n1 | cut -d= -f2- || true)
    if [[ -z "${current// }" ]]; then
      tmp=$(mktemp "$APP_DIR/.secrets.env.XXXXXX") || return 1
      chmod 0600 "$tmp"
      grep -vE "^${key}=" "$SECRETS_FILE" > "$tmp" 2>/dev/null || true
      printf '%s=%s\n' "$key" "$default" >> "$tmp"
      mv "$tmp" "$SECRETS_FILE"
      chmod 0600 "$SECRETS_FILE"
      log "Initialized ${key} with general hotel bank default"
    fi
  }
  ensure_secret_default HOTEL_APP_PASSWORD "$(openssl rand -hex 32)"
  HOTEL_APP_PASSWORD=$(grep -E '^HOTEL_APP_PASSWORD=' "$SECRETS_FILE" | tail -n1 | cut -d= -f2-)
  [[ "$HOTEL_APP_PASSWORD" =~ ^[A-Za-z0-9._~-]{32,}$ ]] \
    || die "HOTEL_APP_PASSWORD must be at least 32 URL-safe characters"
  export HOTEL_APP_PASSWORD
  ensure_secret_default HOTEL_BANK_NAME "Maybank"
  ensure_secret_default HOTEL_BANK_ACCOUNT_NAME "Salim Inn"
  ensure_secret_default HOTEL_BANK_ACCOUNT_NUMBER "511270052595"

  # TOTP seed encryption is mandatory in production; initialize a generated
  # key if absent so staging (which runs ENVIRONMENT=production) can boot.
  ensure_secret_default TOTP_ENCRYPTION_KEY "$(openssl rand -base64 32)"

  load_env_file "$SECRETS_FILE"

  [[ -n "${HOTEL_BANK_NAME:-}" && -n "${HOTEL_BANK_ACCOUNT_NAME:-}" && -n "${HOTEL_BANK_ACCOUNT_NUMBER:-}" ]] \
    || die "HOTEL_BANK_NAME / HOTEL_BANK_ACCOUNT_NAME / HOTEL_BANK_ACCOUNT_NUMBER must be set in $SECRETS_FILE"
  log "Bank transfer details configured (bank=${HOTEL_BANK_NAME}, account=${HOTEL_BANK_ACCOUNT_NAME})"

  # SMTP is optional and deliberately never auto-generated: only the operator
  # can supply a real mailbox. Report the state loudly instead of failing, so a
  # deploy is never blocked by it -- but a half-configured pair is a mistake
  # worth stopping for, since it looks configured and silently sends nothing.
  if [[ -n "${SMTP_HOST:-}" && -n "${SMTP_FROM_EMAIL:-}" ]]; then
    log "Email delivery ENABLED (SMTP_HOST=${SMTP_HOST}, from=${SMTP_FROM_EMAIL})"
  elif [[ -n "${SMTP_HOST:-}" || -n "${SMTP_FROM_EMAIL:-}" ]]; then
    die "Incomplete SMTP config in $SECRETS_FILE: SMTP_HOST and SMTP_FROM_EMAIL must both be set (or both unset)"
  else
    log "Email delivery DISABLED (no SMTP_HOST/SMTP_FROM_EMAIL in $SECRETS_FILE)."
    log "  Guest email stays queued in email_deliveries and operational alerting cannot send."
    log "  To enable: append SMTP_HOST/SMTP_PORT/SMTP_USERNAME/SMTP_PASSWORD/SMTP_FROM_EMAIL to $SECRETS_FILE and redeploy."
  fi

  if [[ -n "${ALERT_WEBHOOK_URL:-${SALIMINN_ALERT_WEBHOOK:-}}" ]]; then
    log "Operational alert webhook ENABLED (format=${ALERT_WEBHOOK_FORMAT:-text}, cooldown=${ALERT_WEBHOOK_COOLDOWN_SECS:-3600}s)"
  else
    log "Operational alert webhook DISABLED (no ALERT_WEBHOOK_URL/SALIMINN_ALERT_WEBHOOK in $SECRETS_FILE; alerts stay in staff_notifications)."
  fi

  # Google sign-in is optional and, like SMTP, never auto-generated: only the
  # operator can create an OAuth client. Report the state rather than failing,
  # since an unset value disables the feature cleanly on both sides. The
  # frontend half is baked into the image by the build workflow and cannot be
  # inspected from here, so a value present here but missing from the build
  # (or vice versa) still has to be checked by signing in once.
  if [[ -n "${GOOGLE_CLIENT_ID:-}" ]]; then
    log "Google sign-in ENABLED (client id ${GOOGLE_CLIENT_ID})"
    log "  The frontend image must be built with the SAME id as VITE_GOOGLE_CLIENT_ID,"
    log "  and this site's origin must be an Authorized JavaScript origin on that client."
  else
    log "Google sign-in DISABLED (no GOOGLE_CLIENT_ID in $SECRETS_FILE)."
    log "  The backend answers 503 for /api/auth/google and the button stays hidden."
    log "  To enable: append GOOGLE_CLIENT_ID to $SECRETS_FILE, set the GOOGLE_CLIENT_ID"
    log "  repository variable to the same value, and redeploy so the bundle is rebuilt."
  fi

  # Turnstile is optional and, like Google sign-in, never auto-generated: only
  # the operator can create the widget. Report the state rather than failing.
  # The two keys are DIFFERENT halves of one widget; a deployment that sets
  # them to the same string is the common failure, so catch it here as well as
  # at backend startup -- here it is a readable deploy-log line instead of a
  # container that will not come up.
  if [[ "${TURNSTILE_ENABLED:-false}" == "true" ]]; then
    if [[ -z "${TURNSTILE_SITE_KEY:-}" || -z "${TURNSTILE_SECRET_KEY:-}" ]]; then
      die "TURNSTILE_ENABLED=true but TURNSTILE_SITE_KEY / TURNSTILE_SECRET_KEY are missing from $SECRETS_FILE"
    fi
    if [[ "$TURNSTILE_SITE_KEY" == "$TURNSTILE_SECRET_KEY" ]]; then
      die "TURNSTILE_SITE_KEY and TURNSTILE_SECRET_KEY are identical in $SECRETS_FILE -- Cloudflare issues two DIFFERENT keys per widget; copy the secret key from the dashboard"
    fi
    log "Turnstile ENABLED on login and registration (site key ${TURNSTILE_SITE_KEY})"
    log "  The frontend image must be built with the SAME site key as VITE_TURNSTILE_SITE_KEY,"
    log "  and this site's hostname must be listed on the widget in the Cloudflare dashboard."
  else
    log "Turnstile DISABLED (TURNSTILE_ENABLED is not true in $SECRETS_FILE)."
    log "  Login and registration are protected by IP rate limiting only."
    log "  To enable: append TURNSTILE_ENABLED, TURNSTILE_SITE_KEY and TURNSTILE_SECRET_KEY"
    log "  to $SECRETS_FILE, set the TURNSTILE_SITE_KEY repository variable to the same site"
    log "  key, and redeploy so the bundle is rebuilt."
  fi
}

install_release_files() {
  install -m 0644 "$RELEASE_DIR/docker-compose.prod.yml" "$COMPOSE_FILE"
  install -m 0750 "$RELEASE_DIR/deploy.sh" "$APP_DIR/deploy.sh"
  install -m 0750 "$RELEASE_DIR/database-backup.sh" "$APP_DIR/database-backup.sh"
  install -m 0750 "$RELEASE_DIR/check-backup-health.sh" "$APP_DIR/check-backup-health.sh"
  # The official PostgreSQL entrypoint processes these files as its non-root
  # postgres user, so this read-only directory must be traversable by it.
  install -d -m 0755 "$APP_DIR/initdb"
  install -m 0644 "$RELEASE_DIR/initdb/01-v1-baseline.sql" "$APP_DIR/initdb/01-v1-baseline.sql"
  install -m 0644 "$RELEASE_DIR/initdb/02-seed.sql" "$APP_DIR/initdb/02-seed.sql"
  install -d -m 0755 "$APP_DIR/database" "$APP_DIR/database/patches"
  install -m 0750 "$RELEASE_DIR/database/apply-patches.sh" "$APP_DIR/database/apply-patches.sh"
  install -m 0644 "$RELEASE_DIR/database/patches/manifest.tsv" "$APP_DIR/database/patches/manifest.tsv"
  install -m 0644 "$RELEASE_DIR/database/patches/_begin.sql" "$APP_DIR/database/patches/_begin.sql"
  install -m 0644 "$RELEASE_DIR/database/patches/_end.sql" "$APP_DIR/database/patches/_end.sql"
  install -m 0644 "$RELEASE_DIR/database/patches/0002_seasonal_theme.sql" "$APP_DIR/database/patches/0002_seasonal_theme.sql"
  install -m 0644 "$RELEASE_DIR/database/patches/0003_security_hardening.sql" "$APP_DIR/database/patches/0003_security_hardening.sql"
  install -m 0644 "$RELEASE_DIR/database/patches/0004_seasonal_theme_enhancements.sql" "$APP_DIR/database/patches/0004_seasonal_theme_enhancements.sql"
  install -m 0644 "$RELEASE_DIR/database/patches/0005_notifications_v2_email_templates.sql" "$APP_DIR/database/patches/0005_notifications_v2_email_templates.sql"
  install -m 0644 "$RELEASE_DIR/database/patches/0006_pdpa_retention_and_ekyc_erasure.sql" "$APP_DIR/database/patches/0006_pdpa_retention_and_ekyc_erasure.sql"
  install -m 0644 "$RELEASE_DIR/database/db-least-privilege.sql" "$APP_DIR/database/db-least-privilege.sql"
  # The backend image runs as uid/gid 1000. Bind-mounted application state must
  # stay writable by that non-root user across container replacements.
  install -d -m 0750 -o 1000 -g 1000 \
    "$APP_DIR/data" \
    "$APP_DIR/data/uploads" \
    "$APP_DIR/data/uploads/public" \
    "$APP_DIR/data/private_uploads" \
    "$APP_DIR/data/private_uploads/ekyc" \
    "$APP_DIR/logs"

  local logrotate_su=""
  local log_user log_group
  log_user=$(getent passwd 1000 | cut -d: -f1 || true)
  log_group=$(getent group 1000 | cut -d: -f1 || true)
  if [[ -n "$log_user" && -n "$log_group" ]]; then
    logrotate_su="    su ${log_user} ${log_group}"
  fi

  cat > /etc/logrotate.d/saliminn-staging <<LOGROTATE
/opt/saliminn-staging/logs/*.log {
    daily
    maxsize 10M
    rotate 7
    missingok
    notifempty
    compress
    delaycompress
    copytruncate
${logrotate_su}
}
LOGROTATE
  sed -i '/^[[:space:]]*$/d' /etc/logrotate.d/saliminn-staging
  chmod 0644 /etc/logrotate.d/saliminn-staging
}

# Nightly database backups. Before this timer existed, dumps only ran inside
# the deploy sequence, so between deploys there was NO recovery point — a
# disk failure or a bad patch lost everything since the last deploy. The
# service runs the standalone backup script; journald captures its output.
install_backup_schedule() {
  cat > /etc/systemd/system/saliminn-staging-backup.service <<'BACKUP_SERVICE'
[Unit]
Description=Saliminn staging nightly database backup
After=docker.service
Requires=docker.service

[Service]
Type=oneshot
ExecStart=/opt/saliminn-staging/database-backup.sh
BACKUP_SERVICE

  # 18:10 UTC = 02:10 Malaysia time: the lowest-traffic window for a hotel.
  # Persistent=true runs a missed slot on boot (e.g. after maintenance).
  cat > /etc/systemd/system/saliminn-staging-backup.timer <<'BACKUP_TIMER'
[Unit]
Description=Nightly Saliminn database backup schedule

[Timer]
OnCalendar=*-*-* 18:10:00 UTC
Persistent=true

[Install]
WantedBy=timers.target
BACKUP_TIMER

  # Mirrors the production backup-health timer. The shared check script takes its
  # status-file path from the environment, so staging points at its own directory
  # rather than shipping a near-duplicate copy of the script.
  cat > /etc/systemd/system/saliminn-staging-backup-health.service <<'HEALTH_SERVICE'
[Unit]
Description=Check the Saliminn staging database backup health (backup-status.json)
After=network.target

[Service]
Type=oneshot
Environment=CHECK_BACKUP_STATUS_FILE=/opt/saliminn-staging/backups/backup-status.json
ExecStart=/opt/saliminn-staging/check-backup-health.sh
HEALTH_SERVICE

  cat > /etc/systemd/system/saliminn-staging-backup-health.timer <<'HEALTH_TIMER'
[Unit]
Description=Run the Saliminn staging backup health check periodically

[Timer]
OnCalendar=*-*-* *:10,25,40,55:00
Persistent=true
Unit=saliminn-staging-backup-health.service

[Install]
WantedBy=timers.target
HEALTH_TIMER

  systemctl daemon-reload
  systemctl enable --now saliminn-staging-backup.timer
  systemctl enable --now saliminn-staging-backup-health.timer
}

load_release_images() {
  log "Loading application images for $TAG"
  gzip -dc "$RELEASE_DIR/images/backend.tar.gz" | docker load >/dev/null
  gzip -dc "$RELEASE_DIR/images/frontend.tar.gz" | docker load >/dev/null
  docker image inspect "saliminn-backend:$TAG" >/dev/null
  docker image inspect "saliminn-frontend:$TAG" >/dev/null
  [[ $(docker image inspect --format '{{.Architecture}}' "saliminn-backend:$TAG") == amd64 ]] \
    || die "backend image architecture is not amd64"
  [[ $(docker image inspect --format '{{.Architecture}}' "saliminn-frontend:$TAG") == amd64 ]] \
    || die "frontend image architecture is not amd64"

  if ! docker image inspect "$POSTGRES_IMAGE" >/dev/null 2>&1; then
    log "Pulling $POSTGRES_IMAGE (first deployment only)"
    docker pull "$POSTGRES_IMAGE" >/dev/null
  fi
}

compose() {
  # Same Compose file as production. These exports keep staging on its own
  # containers, ports, data directory, and smaller memory caps.
  export SALIMINN_ROOT=/opt/saliminn-staging
  export POSTGRES_CONTAINER_NAME=saliminn-staging-db
  export BACKEND_CONTAINER_NAME=saliminn-staging-backend
  export FRONTEND_CONTAINER_NAME=saliminn-staging-frontend
  export BACKEND_BIND_PORT=3031
  export FRONTEND_BIND_PORT=8083
  export ALLOWED_ORIGINS=https://staging.saliminn.my
  export PASSKEY_RP_ID=staging.saliminn.my
  export PUBLIC_BASE_URL=https://staging.saliminn.my
  export SMTP_FROM_NAME="${SMTP_FROM_NAME:-Salim Inn Staging}"
  export POSTGRES_MEM_LIMIT=192m
  export POSTGRES_CPUS=0.20
  export BACKEND_MEM_LIMIT=128m
  export BACKEND_CPUS=0.30
  export FRONTEND_MEM_LIMIT=48m
  export FRONTEND_CPUS=0.10
  "${COMPOSE_COMMAND[@]}" \
    --project-name saliminn-staging \
    --file "$COMPOSE_FILE" \
    "$@"
}

container_health() {
  docker inspect \
    --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' \
    "$1" 2>/dev/null || true
}

wait_for_healthy() {
  local container=$1
  local deadline=$((SECONDS + 240))
  local status
  while (( SECONDS < deadline )); do
    status=$(container_health "$container")
    case "$status" in
      healthy)
        log "$container is healthy"
        return 0
        ;;
      exited|dead|unhealthy)
        log "$container entered state: $status"
        return 1
        ;;
    esac
    sleep 3
  done
  log "$container did not become healthy before the timeout (last state: ${status:-missing})"
  return 1
}

wait_for_database_baseline() {
  local deadline=$((SECONDS + 240))
  local baseline_revision
  while (( SECONDS < deadline )); do
    if docker exec saliminn-staging-db pg_isready -h 127.0.0.1 -U hotel_admin -d hotel_management \
      >/dev/null 2>&1; then
      baseline_revision=$(docker exec saliminn-staging-db sh -c \
        'PGPASSWORD="$POSTGRES_PASSWORD" exec psql -h 127.0.0.1 -U hotel_admin -d hotel_management -X -Atqc "$1"' \
        sh 'SELECT 1 FROM public.hotel_schema_revisions WHERE generation = 1 AND version = 1;' \
        2>/dev/null || true)
      if [[ "$baseline_revision" == 1 ]]; then
        log "saliminn-staging-db final TCP server has the V1 baseline"
        return 0
      fi
    fi
    sleep 3
  done
  log "saliminn-staging-db final TCP server with V1 baseline did not become ready before the timeout"
  return 1
}

start_database_for_release() {
  local compose_tag=${1:-$TAG}
  export IMAGE_TAG=$compose_tag
  compose config >/dev/null
  # Preserve the live database container until its verified backup and patching succeed.
  # On first install --no-recreate still creates the missing PostgreSQL service.
  compose up --detach --no-recreate postgres
  wait_for_healthy saliminn-staging-db
  wait_for_database_baseline
}

retire_folded_v1_patch_lineage() {
  local state
  state=$(docker exec -i saliminn-staging-db psql -X -At -v ON_ERROR_STOP=1 -U hotel_admin -d hotel_management <<'SQL'
SELECT CASE
  WHEN EXISTS (
    SELECT 1 FROM public.hotel_schema_revisions
     WHERE generation = 1
       AND version = 2
       AND name = 'deposit-forfeited'
       AND checksum = 'sha256:3a2364128ce9a28292b92030cad3f35bf29afdf8b395d95569a90e6880c1b199'
  )
  AND EXISTS (
    SELECT 1 FROM public.hotel_schema_revisions
     WHERE generation = 1
       AND version = 37
       AND name = 'sync-invoice-paid-from-ledger'
       AND checksum = 'sha256:1b0a81e4c7d6c627a10c2a21f559418ec2f4feb0b9d7df80152a87441415db5c'
  )
  AND NOT EXISTS (
    SELECT 1 FROM public.hotel_schema_revisions
     WHERE generation = 1 AND version > 38
  )
  THEN CASE
    WHEN EXISTS (
      SELECT 1 FROM public.hotel_schema_revisions
       WHERE generation = 1
         AND version = 38
         AND name = 'audit-partition-and-transfer-fixes'
         AND checksum = 'sha256:3f87dc599af5943888b43b83776fac0f961aa01222db0f8ce66044ea749077a6'
    )
    THEN 'retire_only'
    ELSE 'apply_0038_and_retire'
  END
  ELSE 'none'
END;
SQL
)
  case "$state" in
    none)
      return 0
      ;;
    retire_only)
      log "Retiring consolidated V1 patch lineage (versions 2..38) in saliminn-staging-db"
      docker exec -i saliminn-staging-db psql -X -v ON_ERROR_STOP=1 -U hotel_admin -d hotel_management >/dev/null <<'SQL'
BEGIN;
SELECT pg_advisory_xact_lock(8246773601043201);
DELETE FROM public.hotel_schema_revisions
 WHERE generation = 1 AND version BETWEEN 2 AND 38;
COMMIT;
SQL
      ;;
    apply_0038_and_retire)
      log "Applying consolidated patch 0038 and retiring V1 patch lineage (versions 2..37) in saliminn-staging-db"
      docker exec -i saliminn-staging-db psql -X -v ON_ERROR_STOP=1 -U hotel_admin -d hotel_management >/dev/null <<'SQL'
BEGIN;
SELECT pg_advisory_xact_lock(8246773601043201);
-- Audit partition UTC alignment, concurrency locks & data-transfer allowlist fixes:
--   1. Restore `'public.booking_groups'` in `public.transfer_import_ddl` (reverted by
--      patch 0036's copy of patch 0024's allowlist) while keeping the `audit_logs`
--      `triggers_off` refusal and strict `hotel_app` capability bounds.
--   2. Pin `SET TimeZone = 'UTC'` (and explicit UTC bounds) on both
--      `public.maintain_audit_partition(date)` and `public.ensure_audit_logs_partition(date)`
--      so monthly partition creation under non-UTC pool connections (`Asia/Kuala_Lumpur`)
--      matches install-time UTC partitions without overlapping bounds.
--   3. Restore `0034`'s advisory lock + `audit_logs_default` share-row-exclusive lock inside
--      `maintain_audit_partition(date)`, bound `p_month` to `[2020-01-01, 2100-12-31]`, and
--      have `ensure_audit_logs_partition(date)` revoke child partition write grants from
--      `hotel_app` when that role exists.

CREATE OR REPLACE FUNCTION public.transfer_import_ddl(
    p_schema text,
    p_table text,
    p_action text,
    p_constraint text DEFAULT NULL
)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $function$
DECLARE
    target oid;
BEGIN
    IF p_schema IS NULL OR p_table IS NULL OR NOT (p_schema || '.' || p_table = ANY(ARRAY[
        'app.invalid_data_quarantine',
        'public.amenities',
        'public.audit_logs',
        'public.booking_channels',
        'public.booking_groups',
        'public.booking_guests',
        'public.booking_history',
        'public.booking_modifications',
        'public.booking_services',
        'public.bookings',
        'public.channel_commission_rules',
        'public.channel_pricing_rules',
        'public.channel_rate_plan_mappings',
        'public.channel_room_type_mappings',
        'public.companies',
        'public.consent_records',
        'public.corporate_account_contacts',
        'public.corporate_accounts',
        'public.customer_ledger_payments',
        'public.customer_ledgers',
        'public.ekyc_access_events',
        'public.ekyc_decision_history',
        'public.ekyc_idempotency_keys',
        'public.ekyc_notes',
        'public.ekyc_reason_codes',
        'public.ekyc_sensitive_reveals',
        'public.ekyc_verifications',
        'public.email_campaigns',
        'public.email_deliveries',
        'public.email_suppressions',
        'public.email_templates',
        'public.guest_complimentary_credits',
        'public.guest_documents',
        'public.guest_notes',
        'public.guest_portal_sessions',
        'public.guest_preferences',
        'public.guest_reviews',
        'public.guest_segments',
        'public.guests',
        'public.housekeeping_tasks',
        'public.invoices',
        'public.job_runs',
        'public.loyalty_accounts',
        'public.loyalty_members',
        'public.loyalty_memberships',
        'public.loyalty_program_rules',
        'public.loyalty_programs',
        'public.loyalty_redemptions',
        'public.loyalty_rewards',
        'public.loyalty_tiers',
        'public.loyalty_transactions',
        'public.maintenance_tickets',
        'public.night_audit_details',
        'public.night_audit_posted_nights',
        'public.night_audit_runs',
        'public.notification_consent_events',
        'public.notification_subscriptions',
        'public.online_inventory_allocations',
        'public.passkey_challenges',
        'public.passkeys',
        'public.payment_receipt_requests',
        'public.payment_retry_capabilities',
        'public.payments',
        'public.permissions',
        'public.points_transactions',
        'public.promotion_channels',
        'public.promotion_loyalty_tiers',
        'public.promotion_room_types',
        'public.promotions',
        'public.rate_limit_buckets',
        'public.rate_plans',
        'public.refresh_tokens',
        'public.reward_catalog',
        'public.reward_redemptions',
        'public.role_permissions',
        'public.roles',
        'public.room_changes',
        'public.room_events',
        'public.room_history',
        'public.room_rates',
        'public.room_status_change_log',
        'public.room_status_transitions',
        'public.room_type_amenities',
        'public.room_types',
        'public.rooms',
        'public.route_access_policies',
        'public.self_checkin_events',
        'public.services',
        'public.staff_notification_reads',
        'public.staff_notifications',
        'public.support_action_idempotency_keys',
        'public.support_conversations',
        'public.support_events',
        'public.support_guest_request_idempotency_keys',
        'public.support_messages',
        'public.system_settings',
        'public.team_members',
        'public.team_roles',
        'public.teams',
        'public.two_factor_challenges',
        'public.user_guests',
        'public.user_permissions',
        'public.user_roles',
        'public.user_sessions',
        'public.users',
        'public.voucher_redemption_allocations',
        'public.voucher_redemptions',
        'public.vouchers'
    ])) THEN
        RAISE EXCEPTION 'Table is not eligible for import' USING ERRCODE = '42501';
    END IF;
    IF p_schema = 'public' AND p_table = 'audit_logs' AND p_action = 'triggers_off' THEN
        RAISE EXCEPTION 'Cannot disable append-only triggers on audit_logs' USING ERRCODE = '42501';
    END IF;
    SELECT c.oid INTO target FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = p_schema AND c.relname = p_table AND c.relkind IN ('r', 'p')
      AND NOT c.relispartition AND c.relowner = (SELECT oid FROM pg_roles WHERE rolname = current_user)
      AND NOT EXISTS (SELECT 1 FROM pg_inherits WHERE inhrelid = c.oid);
    IF target IS NULL THEN
        RAISE EXCEPTION 'Table is not owned by the import capability owner' USING ERRCODE = '42501';
    END IF;
    IF p_action IN ('triggers_on', 'triggers_off') AND p_constraint IS NULL THEN
        EXECUTE format('ALTER TABLE %I.%I %s TRIGGER USER', p_schema, p_table,
            CASE p_action WHEN 'triggers_on' THEN 'ENABLE' ELSE 'DISABLE' END);
    ELSIF p_action IN ('fk_defer', 'fk_immediate') AND EXISTS (
        SELECT 1 FROM pg_constraint WHERE conrelid = target AND conname = p_constraint AND contype = 'f'
    ) THEN
        EXECUTE format('ALTER TABLE %I.%I ALTER CONSTRAINT %I %s', p_schema, p_table, p_constraint,
            CASE p_action WHEN 'fk_defer' THEN 'DEFERRABLE INITIALLY DEFERRED'
            ELSE 'NOT DEFERRABLE INITIALLY IMMEDIATE' END);
    ELSE
        RAISE EXCEPTION 'Invalid import DDL operation or foreign key' USING ERRCODE = '22023';
    END IF;
END
$function$;
REVOKE ALL ON FUNCTION public.transfer_import_ddl(text, text, text, text) FROM PUBLIC;

CREATE OR REPLACE FUNCTION public.maintain_audit_partition(p_month date)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
SET TimeZone = 'UTC'
AS $function$
DECLARE
    start_date date := date_trunc('month', p_month)::date;
    end_date date := (date_trunc('month', p_month) + INTERVAL '1 month')::date;
    start_ts timestamptz := (start_date::timestamp AT TIME ZONE 'UTC');
    end_ts timestamptz := (end_date::timestamp AT TIME ZONE 'UTC');
    part_name text := format('audit_logs_%s', to_char(start_date, 'YYYY_MM'));
    late_month boolean;
    has_hotel_app boolean := EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'hotel_app');
    partition_row record;
BEGIN
    IF p_month IS NULL
       OR NOT isfinite(p_month)
       OR p_month < DATE '2020-01-01'
       OR p_month > DATE '2100-12-31' THEN
        RAISE EXCEPTION 'Invalid partition month' USING ERRCODE = '22023';
    END IF;
    PERFORM pg_advisory_xact_lock(hashtext('audit_logs_partition:' || to_char(start_date, 'YYYY_MM')));
    LOCK TABLE public.audit_logs_default IN SHARE ROW EXCLUSIVE MODE;
    IF NOT EXISTS (
        SELECT 1 FROM pg_class
        WHERE relname = part_name AND relnamespace = 'public'::regnamespace
    ) THEN
        late_month := EXISTS (
            SELECT 1
            FROM public.audit_logs_default
            WHERE created_at >= start_ts
              AND created_at < end_ts
        );
        IF late_month THEN
            EXECUTE 'ALTER TABLE public.audit_logs DETACH PARTITION public.audit_logs_default';
        END IF;
        EXECUTE format(
            'CREATE TABLE public.%I PARTITION OF public.audit_logs FOR VALUES FROM (%L) TO (%L)',
            part_name, start_ts, end_ts
        );
        IF late_month THEN
            WITH moved AS (
                DELETE FROM public.audit_logs_default
                WHERE created_at >= start_ts
                  AND created_at < end_ts
                RETURNING *
            )
            INSERT INTO public.audit_logs OVERRIDING SYSTEM VALUE
            SELECT * FROM moved;
            EXECUTE 'ALTER TABLE public.audit_logs ATTACH PARTITION public.audit_logs_default DEFAULT';
        END IF;
    END IF;
    FOR partition_row IN
        SELECT partition_schema.nspname AS schema_name,
               partition_table.relname AS table_name,
               partition_table.oid AS table_oid,
               EXISTS (
                   SELECT 1
                   FROM pg_trigger AS guard
                   WHERE guard.tgrelid = partition_table.oid
                     AND guard.tgname = 'trg_audit_logs_no_truncate'
               ) AS has_truncate_guard
        FROM pg_inherits AS link
        JOIN pg_class AS partition_table ON partition_table.oid = link.inhrelid
        JOIN pg_namespace AS partition_schema
          ON partition_schema.oid = partition_table.relnamespace
        WHERE link.inhparent = 'public.audit_logs'::regclass
        ORDER BY partition_table.relname
    LOOP
        IF NOT partition_row.has_truncate_guard THEN
            EXECUTE format(
                'CREATE OR REPLACE TRIGGER trg_audit_logs_no_truncate BEFORE TRUNCATE ON %I.%I FOR EACH STATEMENT EXECUTE FUNCTION public.prevent_audit_log_mutation()',
                partition_row.schema_name, partition_row.table_name
            );
        END IF;
        IF has_hotel_app THEN
            IF pg_catalog.has_table_privilege('hotel_app', partition_row.table_oid, 'UPDATE')
               OR pg_catalog.has_table_privilege('hotel_app', partition_row.table_oid, 'DELETE')
               OR pg_catalog.has_table_privilege('hotel_app', partition_row.table_oid, 'TRUNCATE') THEN
                EXECUTE format(
                    'REVOKE UPDATE, DELETE, TRUNCATE ON %I.%I FROM hotel_app',
                    partition_row.schema_name, partition_row.table_name
                );
            END IF;
        END IF;
    END LOOP;
END
$function$;
REVOKE ALL ON FUNCTION public.maintain_audit_partition(date) FROM PUBLIC;

CREATE OR REPLACE FUNCTION public.ensure_audit_logs_partition(p_month date)
RETURNS void LANGUAGE plpgsql
SET search_path TO 'pg_catalog', 'public'
SET TimeZone = 'UTC'
AS $function$
DECLARE
    start_date date := date_trunc('month', p_month)::date;
    end_date   date := (date_trunc('month', p_month) + INTERVAL '1 month')::date;
    start_ts   timestamptz := (start_date::timestamp AT TIME ZONE 'UTC');
    end_ts     timestamptz := (end_date::timestamp AT TIME ZONE 'UTC');
    part_name  text := format('audit_logs_%s', to_char(start_date, 'YYYY_MM'));
    late_month boolean;
BEGIN
    IF p_month IS NULL
       OR NOT isfinite(p_month)
       OR p_month < DATE '2020-01-01'
       OR p_month > DATE '2100-12-31' THEN
        RAISE EXCEPTION 'Invalid partition month' USING ERRCODE = '22023';
    END IF;
    PERFORM pg_advisory_xact_lock(hashtext('audit_logs_partition:' || to_char(start_date, 'YYYY_MM')));
    LOCK TABLE public.audit_logs_default IN SHARE ROW EXCLUSIVE MODE;
    -- Schema-qualify the DDL: the pinned search_path puts pg_catalog first, so
    -- an unqualified CREATE TABLE would (illegally) target the system catalog.
    IF NOT EXISTS (
        SELECT 1 FROM pg_class
        WHERE relname = part_name AND relnamespace = 'public'::regnamespace
    ) THEN
        late_month := EXISTS (
            SELECT 1
            FROM public.audit_logs_default
            WHERE created_at >= start_ts
              AND created_at < end_ts
        );
        IF late_month THEN
            EXECUTE 'ALTER TABLE public.audit_logs DETACH PARTITION public.audit_logs_default';
        END IF;
        EXECUTE format(
            'CREATE TABLE public.%I PARTITION OF public.audit_logs FOR VALUES FROM (%L) TO (%L)',
            part_name, start_ts, end_ts
        );
        IF late_month THEN
            WITH moved AS (
                DELETE FROM public.audit_logs_default
                WHERE created_at >= start_ts
                  AND created_at < end_ts
                RETURNING *
            )
            INSERT INTO public.audit_logs OVERRIDING SYSTEM VALUE
            SELECT * FROM moved;
            EXECUTE 'ALTER TABLE public.audit_logs ATTACH PARTITION public.audit_logs_default DEFAULT';
        END IF;
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'hotel_app') THEN
            EXECUTE format(
                'REVOKE UPDATE, DELETE, TRUNCATE ON public.%I FROM hotel_app',
                part_name
            );
        END IF;
    END IF;
END;
$function$;

DO $audit_grants_0038$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'hotel_app') THEN
        GRANT EXECUTE ON FUNCTION public.transfer_import_ddl(text, text, text, text), public.maintain_audit_partition(date), public.prune_audit_logs_partitions(integer) TO hotel_app;
    END IF;
END
$audit_grants_0038$;
DELETE FROM public.hotel_schema_revisions
 WHERE generation = 1 AND version BETWEEN 2 AND 38;
COMMIT;
SQL
      ;;
    *)
      die "unexpected folded patch lineage state: $state"
      ;;
  esac
}

apply_database_patches_for_release() {
  "$APP_DIR/database/apply-patches.sh" \
    --container saliminn-staging-db \
    --user hotel_admin \
    --database hotel_management
}

provision_runtime_database_role() {
  # Password travels only over stdin. psql hashes it before sending SQL, so the
  # cleartext never appears in argv, SQL text, or server statement logs.
  {
    cat "$APP_DIR/database/db-least-privilege.sql"
    printf '\\password hotel_app\n%s\n%s\n' "$HOTEL_APP_PASSWORD" "$HOTEL_APP_PASSWORD"
  } | docker exec -i saliminn-staging-db psql -X -v ON_ERROR_STOP=1 -U hotel_admin -d hotel_management >/dev/null
}

deploy_tag() {
  local target_tag=$1
  export IMAGE_TAG=$target_tag
  compose config >/dev/null || return 1
  compose up --detach --remove-orphans || return 1
  wait_for_healthy saliminn-staging-db || return 1
  wait_for_healthy saliminn-staging-backend || return 1
  wait_for_healthy saliminn-staging-frontend || return 1
  curl -fsS http://127.0.0.1:3031/health >/dev/null || return 1
  curl -fsS http://127.0.0.1:8083/health >/dev/null || return 1
}

show_diagnostics() {
  compose ps >&2 || true
  compose logs --no-color --tail 100 postgres backend frontend >&2 || true
}

backup_existing_database() {
  install -d -m 0700 "$BACKUP_DIR"
  local timestamp backup_tmp backup_path
  timestamp=$(date -u +%Y%m%dT%H%M%SZ)
  backup_path="$BACKUP_DIR/predeploy-$timestamp.dump"
  backup_tmp=$(mktemp "$BACKUP_DIR/.predeploy.XXXXXX")
  log "Creating local pre-deploy database backup"
  if docker exec saliminn-staging-db \
    pg_dump --format=custom --no-owner --no-acl -U hotel_admin hotel_management \
    > "$backup_tmp" \
    && docker exec -i saliminn-staging-db pg_restore --list < "$backup_tmp" >/dev/null; then
    chmod 0600 "$backup_tmp"
    mv "$backup_tmp" "$backup_path"
  else
    rm -f "$backup_tmp"
    die "database backup failed; refusing to deploy"
  fi

  local backups=() index
  mapfile -t backups < <(
    find "$BACKUP_DIR" -maxdepth 1 -type f -name 'predeploy-*.dump' -printf '%T@ %p\n' \
      | sort -nr \
      | cut -d' ' -f2-
  )
  for ((index = 3; index < ${#backups[@]}; index++)); do
    rm -f -- "${backups[$index]}"
  done
}

ensure_initial_admin_password() {
  local placeholder_hash current_hash password password_hash updated password_tmp
  placeholder_hash="\$2b\$12\$Fq3zPzZ.mr/wuYrbUPUItOqoC9YvsFfW.mcq4B6U5e3nWsPr4JQdK"
  current_hash=$(docker exec saliminn-staging-db \
    psql -U hotel_admin -d hotel_management --tuples-only --no-align \
      --command "SELECT password_hash FROM users WHERE username = 'admin'" \
    | tr -d '[:space:]')

  # Disable seeded superadmin if it still holds the public placeholder hash.
  docker exec -i saliminn-staging-db \
    psql -U hotel_admin -d hotel_management --tuples-only --no-align >/dev/null <<SQL
UPDATE users
   SET is_active = false, updated_at = CURRENT_TIMESTAMP
 WHERE username = 'superadmin'
   AND password_hash = '${placeholder_hash}'
   AND is_active = true;
SQL

  [[ -n "$current_hash" ]] || return 1
  if [[ "$current_hash" != "$placeholder_hash" ]]; then
    if [[ -e "$ADMIN_PASSWORD_FILE" ]]; then
      rm -f -- "$ADMIN_PASSWORD_FILE"
    fi
    if [[ ! -f "$ADMIN_PASSWORD_MARKER" ]]; then
      log "Existing non-placeholder admin password was preserved"
      printf 'existing admin password preserved at %s\n' "$(date -u +%FT%TZ)" > "$ADMIN_PASSWORD_MARKER"
      chmod 0600 "$ADMIN_PASSWORD_MARKER"
    fi
    return 0
  fi

  password=$(openssl rand -hex 20) || return 1
  password_hash=$(printf '%s' "$password" | htpasswd -inBC 12 '' | tr -d ':\n') || return 1
  password_hash=${password_hash/#\$2y\$/\$2b\$}
  [[ "$password_hash" =~ ^\$2[abxy]\$[0-9]{2}\$[A-Za-z0-9./]{53}$ ]] || return 1

  # Atomically publish and durably flush the credential before activating its
  # hash. A power loss after the database update must not make the only usable
  # initial-admin password unrecoverable.
  password_tmp=$(mktemp "$APP_DIR/.initial-admin-password.XXXXXX") || return 1
  if ! printf 'username=admin\npassword=%s\n' "$password" > "$password_tmp"; then
    rm -f -- "$password_tmp"
    return 1
  fi
  if ! chmod 0600 "$password_tmp" || ! mv "$password_tmp" "$ADMIN_PASSWORD_FILE"; then
    rm -f -- "$password_tmp"
    return 1
  fi
  sync --file-system "$APP_DIR" || return 1

  updated=$(docker exec -i saliminn-staging-db \
    psql -U hotel_admin -d hotel_management --tuples-only --no-align <<SQL
WITH changed AS (
    UPDATE users
       SET password_hash = '${password_hash}', updated_at = CURRENT_TIMESTAMP
     WHERE username = 'admin'
     RETURNING 1
)
SELECT COUNT(*) FROM changed;
SQL
  )
  [[ $(printf '%s' "$updated" | tr -d '[:space:]') == 1 ]] || return 1

  printf 'generated at %s\n' "$(date -u +%FT%TZ)" > "$ADMIN_PASSWORD_MARKER"
  chmod 0600 "$ADMIN_PASSWORD_MARKER"
  log "A one-time admin credential was written to $ADMIN_PASSWORD_FILE (root-only)"
}

configure_caddy() {
  local site_tmp main_backup site_backup=""
  site_tmp=$(mktemp "$APP_DIR/.saliminn-staging.Caddyfile.XXXXXX")
  main_backup=$(mktemp "$APP_DIR/.Caddyfile.XXXXXX")
  cp -p "$CADDY_FILE" "$main_backup"
  if [[ -f "$CADDY_SITE_FILE" ]]; then
    site_backup=$(mktemp "$APP_DIR/.saliminn-staging.Caddyfile.previous.XXXXXX")
    cp -p "$CADDY_SITE_FILE" "$site_backup"
  fi

  cat > "$site_tmp" <<'CADDY'
staging.saliminn.my {
    encode zstd gzip

    # Force HTTPS on repeat visits (prevents SSL-strip downgrade). Set-if-missing
    # so an upstream that also emits HSTS is not duplicated.
    header ?Strict-Transport-Security "max-age=31536000; includeSubDomains"
    header {
        -Server
        ?Permissions-Policy "camera=(), geolocation=(), microphone=(), payment=(), usb=()"
        ?Referrer-Policy "strict-origin-when-cross-origin"
        ?Cross-Origin-Opener-Policy "same-origin"
        ?X-Content-Type-Options "nosniff"
        ?X-Frame-Options "DENY"
    }

    # Access log. The application cannot produce one: its TraceLayer spans are
    # emitted at DEBUG while the backend container runs RUST_LOG=warn, and
    # raising that would log every SQL statement (including guest PII) into a
    # file with no rotation. Caddy is the only layer that sees every request,
    # including ones the backend never routes (404 sweeps, path traversal
    # probes, scanner traffic).
    #
    # No `output` directive on purpose: Caddy then writes to stderr, which
    # systemd captures into the journal (`journalctl -u caddy`). An earlier
    # revision used `output file /var/log/caddy/...` and broke the deploy —
    # `caddy validate` passes as root without ever opening the sink, but the
    # service runs as the `caddy` user and aborts if it cannot write the file,
    # so the reload failed with "Job for caddy.service failed". stderr needs no
    # directory, no ownership, and no systemd ReadWritePaths entry, and journald
    # already handles rotation and retention.
    # Booking tokens used to travel in `?token=` and path segments. New clients
    # send a header; redact leftovers so journald does not retain them.
    log {
        format filter {
            wrap json
            fields {
                request>uri regexp "(/guest-portal/(?:booking|pre-checkin|auto-checkin)/|/booking/recover-payment/|(?:/communications)?/unsubscribe/)[A-Za-z0-9._~-]{16,}|([?&]token=)[^&#]+" "${1}${2}REDACTED"
                request>headers>Sec-WebSocket-Protocol delete
                request>headers>X-Booking-Access-Token delete
                request>headers>X-Desktop-Client-Token delete
                request>headers>X-Staging-Access delete
                request>headers>X-Step-Up delete
                request>headers>X-Backup-Passphrase delete
                resp_headers>Sec-WebSocket-Protocol delete
            }
        }
    }

    # Optional edge-secret / CIDR gate protecting BOTH @backend and UI routes on staging.
    # HTTP Basic Auth cannot sit in front of @backend without colliding with Bearer JWTs,
    # so operator deployments front staging with Cloudflare Access or supply EDGE_ACCESS_HEADER.
    __STAGING_EDGE_GUARD_BLOCK__
    @backup_upload path /api/data-transfer/import/uploads
    handle @backup_upload {
        request_body {
            max_size 260MB
        }
        reverse_proxy 127.0.0.1:3031 {
            header_up X-Real-IP {client_ip}
            header_up X-Forwarded-For {client_ip}
        }
    }

    @backend path /api /api/* /uploads /uploads/* /health /ws /ws/* /hotel.*
    handle @backend {
        request_body {
            max_size 15MB
        }
        # Replace — never append to — any client-supplied X-Forwarded-For so
        # the backend's right-to-left parse sees only this proxy's view of the
        # peer. Appending would let one host rotate spoofed IPs per request
        # and bypass every per-IP rate limiter.
        reverse_proxy 127.0.0.1:3031 {
            header_up X-Real-IP {client_ip}
            header_up X-Forwarded-For {client_ip}
        }
    }

    handle {
        # UI-only basic auth. Never put basic_auth above @backend: the SPA sends
        # Authorization: Bearer after login, which replaces Basic and would 401 APIs.
        basic_auth {
            staging __BASIC_AUTH_HASH_WILL_BE_SUBSTITUTED_AT_RUNTIME__
        }
        reverse_proxy 127.0.0.1:8083
    }
}
CADDY

  # Bake host-local basic-auth hash and required edge-access guard into the generated site file.
  hash_file="$APP_DIR/basic-auth.hash"
  [[ ! -L "$hash_file" ]] || die "Refusing symlinked $hash_file"
  if [[ ! -s "$hash_file" ]]; then
    die "missing $hash_file — create with: caddy hash-password --plaintext '…' > $hash_file"
  fi
  hash_perm=$(ls -ld "$hash_file" | awk '{print $1}')
  case "$hash_perm" in
    -r--------*|-rw-------*|-rw-r-----*|-r--r-----*) ;;
    *) die "Refusing overly permissive mode on $hash_file ($hash_perm; require 0600 or 0640)" ;;
  esac
  HASH=$(tr -d '\r\n' < "$hash_file")
  [[ "$HASH" != *$'\n'* ]] || die "Invalid multi-line $hash_file"
  STAGING_BASIC_AUTH_HASH="$HASH" python3 - "$site_tmp" <<'PY'
import os, sys
from pathlib import Path
p = Path(sys.argv[1])
p.write_text(p.read_text().replace("__BASIC_AUTH_HASH_WILL_BE_SUBSTITUTED_AT_RUNTIME__", os.environ["STAGING_BASIC_AUTH_HASH"]))
PY

  edge_secret_file="$APP_DIR/edge-secret.txt"
  if [[ -s "$edge_secret_file" ]]; then
    [[ ! -L "$edge_secret_file" ]] || die "Refusing symlinked $edge_secret_file"
    EDGE_SECRET=$(tr -d '\r\n' < "$edge_secret_file")
    if [[ ! "$EDGE_SECRET" =~ ^[A-Za-z0-9._~+/=-]{16,256}$ ]]; then
      die "Invalid $edge_secret_file: must be 16-256 characters from [A-Za-z0-9._~+/=-]"
    fi
    EDGE_GUARD=$(printf '    @denied_edge not header X-Staging-Access "%s"\n    handle @denied_edge {\n        respond "Forbidden" 403\n    }' "$EDGE_SECRET")
    STAGING_EDGE_GUARD="$EDGE_GUARD" python3 - "$site_tmp" <<'PY'
import os, sys
from pathlib import Path
p = Path(sys.argv[1])
p.write_text(p.read_text().replace("__STAGING_EDGE_GUARD_BLOCK__", os.environ["STAGING_EDGE_GUARD"]))
PY
  elif [[ "${STAGING_REQUIRE_EDGE_SECRET:-true}" == "true" ]]; then
    die "STAGING_REQUIRE_EDGE_SECRET=true (default) requires $edge_secret_file"
  else
    python3 - "$site_tmp" <<'PY'
import sys
from pathlib import Path
p = Path(sys.argv[1])
p.write_text(p.read_text().replace("__STAGING_EDGE_GUARD_BLOCK__", "    # Edge secret explicitly opted out via STAGING_REQUIRE_EDGE_SECRET=false"))
PY
  fi

  if ! grep -Eq '^[[:space:]]*trusted_proxies[[:space:]]' "$CADDY_FILE"; then
    local first_active_line caddy_main_tmp
    first_active_line=$(grep -Ev '^[[:space:]]*(#|$)' "$CADDY_FILE" | head -n 1 || true)
    if [[ "$first_active_line" != "{" ]]; then
      caddy_main_tmp=$(mktemp "$APP_DIR/.Caddyfile.global.XXXXXX")
      {
        cat <<'GLOBAL'
{
    servers {
        trusted_proxies static private_ranges 173.245.48.0/20 103.21.244.0/22 103.22.200.0/22 103.31.4.0/22 141.101.64.0/18 108.162.192.0/18 190.93.240.0/20 188.114.96.0/20 197.234.240.0/22 198.41.128.0/17 162.158.0.0/15 104.16.0.0/13 104.24.0.0/14 172.64.0.0/13 131.0.72.0/22 2400:cb00::/32 2606:4700::/32 2803:f800::/32 2405:b500::/32 2405:8100::/32 2a06:98c0::/29 2c0f:f248::/32
        trusted_proxies_strict
        client_ip_headers Cf-Connecting-Ip X-Forwarded-For
    }
}

GLOBAL
        cat "$CADDY_FILE"
      } > "$caddy_main_tmp"
      install -m 0644 "$caddy_main_tmp" "$CADDY_FILE"
      rm -f "$caddy_main_tmp"
    else
      die "$CADDY_FILE already has a global options block without trusted_proxies; add Cloudflare trusted_proxies, trusted_proxies_strict, and client_ip_headers so {client_ip} resolves real client IPs"
    fi
  else
    if ! grep -Eq '^[[:space:]]*trusted_proxies_strict\b' "$CADDY_FILE" \
      || ! grep -Eq '^[[:space:]]*client_ip_headers[[:space:]]' "$CADDY_FILE"; then
      local caddy_main_tmp add_strict=0 add_headers=0
      grep -Eq '^[[:space:]]*trusted_proxies_strict\b' "$CADDY_FILE" || add_strict=1
      grep -Eq '^[[:space:]]*client_ip_headers[[:space:]]' "$CADDY_FILE" || add_headers=1
      caddy_main_tmp=$(mktemp "$APP_DIR/.Caddyfile.global.XXXXXX")
      awk -v add_strict="$add_strict" -v add_headers="$add_headers" '
        !inserted && /^[[:space:]]*trusted_proxies[[:space:]]/ {
          print
          match($0, /^[[:space:]]*/)
          indent = substr($0, 1, RLENGTH)
          if (add_strict) print indent "trusted_proxies_strict"
          if (add_headers) print indent "client_ip_headers Cf-Connecting-Ip X-Forwarded-For"
          inserted = 1
          next
        }
        { print }
      ' "$CADDY_FILE" > "$caddy_main_tmp"
      install -m 0644 "$caddy_main_tmp" "$CADDY_FILE"
      rm -f "$caddy_main_tmp"
      log "Upgraded $CADDY_FILE servers block with trusted_proxies_strict / client_ip_headers"
    fi
    grep -Eq '^[[:space:]]*trusted_proxies_strict\b' "$CADDY_FILE" \
      || die "$CADDY_FILE defines trusted_proxies without trusted_proxies_strict"
    grep -Eq 'client_ip_headers[[:space:]].*Cf-Connecting-Ip' "$CADDY_FILE" \
      || die "$CADDY_FILE defines trusted_proxies without Cf-Connecting-Ip in client_ip_headers"
  fi

  if getent group caddy >/dev/null 2>&1; then
    install -m 0640 -o root -g caddy "$site_tmp" "$CADDY_SITE_FILE"
  else
    install -m 0600 -o root -g root "$site_tmp" "$CADDY_SITE_FILE"
  fi
  if ! grep -Fqx "import $CADDY_SITE_FILE" "$CADDY_FILE"; then
    printf '\n# Hotel application (managed by /opt/saliminn-staging/deploy.sh)\nimport %s\n' \
      "$CADDY_SITE_FILE" >> "$CADDY_FILE"
  fi

  if ! caddy validate --config "$CADDY_FILE"; then
    cp -p "$main_backup" "$CADDY_FILE"
    if [[ -n "$site_backup" ]]; then
      cp -p "$site_backup" "$CADDY_SITE_FILE"
    else
      rm -f "$CADDY_SITE_FILE"
    fi
    rm -f "$site_tmp" "$main_backup"
    [[ -z "$site_backup" ]] || rm -f "$site_backup"
    return 1
  fi

  if ! systemctl reload caddy; then
    cp -p "$main_backup" "$CADDY_FILE"
    if [[ -n "$site_backup" ]]; then
      cp -p "$site_backup" "$CADDY_SITE_FILE"
    else
      rm -f "$CADDY_SITE_FILE"
    fi
    systemctl reload caddy || true
    rm -f "$site_tmp" "$main_backup"
    [[ -z "$site_backup" ]] || rm -f "$site_backup"
    return 1
  fi

  rm -f "$site_tmp" "$main_backup"
  [[ -z "$site_backup" ]] || rm -f "$site_backup"
}

cleanup_old_releases() {
  local keep_current=$1 keep_previous=$2 directory basename
  for directory in "$RELEASES_DIR"/*; do
    [[ -d "$directory" ]] || continue
    basename=${directory##*/}
    if [[ "$basename" != "$keep_current" && "$basename" != "$keep_previous" ]]; then
      rm -rf -- "$directory"
    fi
  done
}

cleanup_old_images() {
  local repository=$1 keep_current=$2 keep_previous=$3 image_tag
  while IFS= read -r image_tag; do
    [[ -n "$image_tag" && "$image_tag" != '<none>' ]] || continue
    if [[ "$image_tag" != "$keep_current" && "$image_tag" != "$keep_previous" ]]; then
      docker image rm "$repository:$image_tag" >/dev/null 2>&1 || true
    fi
  done < <(docker image ls "$repository" --format '{{.Tag}}')
}

ensure_host_runtime
ensure_capacity
ensure_secrets

previous_tag=""
if [[ -s "$CURRENT_TAG_FILE" ]]; then
  read -r previous_tag < "$CURRENT_TAG_FILE"
  if [[ ! "$previous_tag" =~ ^[0-9a-f]{40}$ ]]; then
    log "Ignoring malformed previous release marker"
    previous_tag=""
  fi
fi

install_release_files
install_backup_schedule
load_release_images
start_database_for_release "$TAG"
backup_existing_database
retire_folded_v1_patch_lineage
apply_database_patches_for_release
provision_runtime_database_role

log "Starting release $TAG"
if deploy_tag "$TAG" && ensure_initial_admin_password && configure_caddy; then
  printf '%s\n' "$TAG" > "$CURRENT_TAG_FILE"
  chmod 0600 "$CURRENT_TAG_FILE"
  cleanup_old_images saliminn-backend "$TAG" "$previous_tag"
  cleanup_old_images saliminn-frontend "$TAG" "$previous_tag"
  cleanup_old_releases "$TAG" "$previous_tag"
  log "Release $TAG is healthy on localhost:3031 and localhost:8083"
  log "Caddy is configured for https://staging.saliminn.my"
  exit 0
fi

log "Release $TAG failed; collecting diagnostics"
export IMAGE_TAG=$TAG
show_diagnostics

if [[ -n "$previous_tag" ]] \
  && docker image inspect "saliminn-backend:$previous_tag" >/dev/null 2>&1 \
  && docker image inspect "saliminn-frontend:$previous_tag" >/dev/null 2>&1; then
  log "Rolling application containers back to $previous_tag"
  if [[ -f "$RELEASES_DIR/$previous_tag/docker-compose.prod.yml" ]]; then
    install -m 0644 "$RELEASES_DIR/$previous_tag/docker-compose.prod.yml" "$COMPOSE_FILE"
  fi
  if deploy_tag "$previous_tag"; then
    log "Rollback succeeded"
  else
    log "Rollback failed; manual intervention is required"
    show_diagnostics
  fi
else
  log "No complete previous release is available for automatic rollback"
  compose stop backend frontend >/dev/null 2>&1 || true
fi

die "deployment failed"
