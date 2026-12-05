#!/usr/bin/env bash
# Runs the staging-only `/app/seed` binary inside `saliminn-staging-backend`
# using `hotel_admin` over the internal Docker `database` network — no host
# PostgreSQL port needs to be published.
#
# Usage (on the staging VPS host as root):
#   SEED_STAFF_PASSWORD='<12+ char password>' ./deploy/seed-staging.sh --all
#   SEED_STAFF_PASSWORD='<12+ char password>' ./deploy/seed-staging.sh --scenario frontdesk
#   ./deploy/seed-staging.sh --reset
#   ./deploy/seed-staging.sh --list

set -euo pipefail

APP_DIR="${SALIMINN_STAGING_DIR:-/opt/saliminn-staging}"
SECRETS_FILE="${APP_DIR}/secrets.env"
CONTAINER="saliminn-staging-backend"

if [[ "$(docker inspect -f '{{.State.Running}}' "$CONTAINER" 2>/dev/null || true)" != "true" ]]; then
  echo "error: container '$CONTAINER' is not running" >&2
  exit 1
fi

if ! docker exec "$CONTAINER" test -x /app/seed; then
  echo "error: /app/seed is not present in '$CONTAINER' (ensure staging image was built with INCLUDE_SEED_BIN=true)" >&2
  exit 1
fi

if [[ ! -r "$SECRETS_FILE" ]]; then
  echo "error: cannot read $SECRETS_FILE" >&2
  exit 1
fi

# Extract POSTGRES_PASSWORD without exposing other secrets in subshell trace.
POSTGRES_PASSWORD=$(
  set +x
  # shellcheck disable=SC1090
  source "$SECRETS_FILE"
  printf '%s' "${POSTGRES_PASSWORD:-}"
)
if [[ -z "$POSTGRES_PASSWORD" ]]; then
  echo "error: POSTGRES_PASSWORD is empty in $SECRETS_FILE" >&2
  exit 1
fi

needs_pw=true
for arg in "$@"; do
  case "$arg" in
    --list|--reset) needs_pw=false ;;
  esac
done

if [[ "$needs_pw" == true ]]; then
  if [[ -z "${SEED_STAFF_PASSWORD:-}" || ${#SEED_STAFF_PASSWORD} -lt 12 ]]; then
    echo "error: SEED_STAFF_PASSWORD (min 12 chars) is required for seeding" >&2
    exit 2
  fi
fi

exec docker exec \
  -e APP_ENV=staging \
  -e DATABASE_URL="postgres://hotel_admin:${POSTGRES_PASSWORD}@postgres:5432/hotel_management" \
  -e SEED_STAFF_PASSWORD="${SEED_STAFF_PASSWORD:-}" \
  "$CONTAINER" /app/seed "$@"
