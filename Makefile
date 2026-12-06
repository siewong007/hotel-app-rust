# Hotel App - Project Makefile
# Provides common development commands across all three projects.

BUN ?= $(shell command -v bun 2>/dev/null || printf '%s' "$$HOME/.bun/bin/bun")
override DATABASE_URL := $(value DATABASE_URL)
export DATABASE_URL
override BASELINE_DATABASE_URL := $(value BASELINE_DATABASE_URL)
export BASELINE_DATABASE_URL
override TARGET_DATABASE_URL := $(value TARGET_DATABASE_URL)
export TARGET_DATABASE_URL

.PHONY: help setup-all setup-be setup-fe setup-desktop install-hooks \
        dev-be dev-fe dev-desktop \
        build build-all build-be build-fe build-desktop build-android wasm-build \
        typecheck check-be check-fe check-desktop check-all \
        lint lint-be lint-fe lint-desktop lint-android lint-wasm lint-all \
        test test-be test-be-pg test-be-unit test-fe test-android wasm-test test-all \
        docker-up docker-down docker-logs \
        db-baseline db-seed db-setup db-patch require-database-url db-reset db-pg19-tune db-pg19-tune-rollback db-pg19-benchmark \
        db-schema-drift require-schema-drift-urls \
        db-repack db-repack-full \
        prepare-desktop docs docs-check db-mirror-check wasm-check \
        sync-proto proto-mirror-check \
        version version-check version-bump \
        format fmt fmt-all fmt-wasm fmt-check fmt-check-be fmt-check-desktop fmt-check-wasm \
        clean clean-wasm clean-all

help: ## Show this help
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | \
		awk 'BEGIN {FS = ":.*?## "}; {printf "\033[36m%-20s\033[0m %s\n", $$1, $$2}'

# ─── Setup ────────────────────────────────────────────────────────────────────

setup-all: setup-be setup-fe setup-desktop ## Install dependencies for all projects

setup-be: ## Install backend dependencies
	cd hotel-app-be && cargo fetch

setup-fe: ## Install frontend dependencies
	cd hotel-web-fe && $(BUN) install

setup-desktop: ## Install desktop dependencies
	cd hotel-desktop && $(BUN) install && cd src-tauri && cargo fetch

install-hooks: ## Configure Git to run repository pre-commit hooks
	git config core.hooksPath .githooks

# ─── Development ──────────────────────────────────────────────────────────────

dev-be: ## Start backend in development mode
	cd hotel-app-be && cargo run --bin hotel-app-be

dev-fe: ## Start frontend development server
	cd hotel-web-fe && $(BUN) run start

dev-desktop: ## Start desktop app in development mode
	cd hotel-desktop && $(BUN) run dev

# ─── Build ────────────────────────────────────────────────────────────────────

build-be: ## Build backend release
	cd hotel-app-be && cargo build --release

build-fe: ## Build frontend production
	cd hotel-web-fe && $(BUN) run build

build-desktop: ## Build desktop production
	cd hotel-desktop && $(BUN) run build

build-android: ## Build Android debug APK
	cd hotel-android && ./gradlew assembleDebug --console=plain

wasm-build: ## Build release WebAssembly bundles into hotel-web-fe
	./scripts/build-wasm.sh

build-all: build-be build-fe ## Build backend and frontend production artifacts

build: build-all ## Alias for build-all

# ─── Type Checking ────────────────────────────────────────────────────────────

check-be: ## Check backend compilation
	cd hotel-app-be && cargo check --all-features

check-fe: ## Typecheck frontend
	cd hotel-web-fe && $(BUN) run typecheck

check-desktop: ## Check desktop compilation
	cd hotel-desktop/src-tauri && cargo check

check-wasm: wasm-check ## Check WASM bindings and exports

check-all: check-be check-fe check-desktop check-wasm ## Typecheck all projects and WASM mirrors

typecheck: check-all ## Alias for check-all

# ─── Linting ──────────────────────────────────────────────────────────────────

lint-be: ## Lint backend
	cd hotel-app-be && cargo clippy --all-features -- -D warnings

lint-fe: ## Lint frontend
	cd hotel-web-fe && $(BUN) run lint:strict

lint-desktop: ## Lint desktop
	cd hotel-desktop/src-tauri && cargo clippy -- -D warnings

lint-android: ## Lint Android app
	cd hotel-android && ./gradlew lintDebug --console=plain

lint-wasm: ## Lint WebAssembly Rust workspace
	cd hotel-wasm && cargo clippy --all-targets -- -D warnings

lint-all: fmt-check lint-be lint-fe lint-desktop lint-wasm ## Lint all projects (includes the rustfmt check CI runs)

lint: lint-all ## Alias for lint-all

# ─── Formatting ───────────────────────────────────────────────────────────────

fmt-be: ## Format backend code
	cd hotel-app-be && cargo fmt

fmt-desktop: ## Format desktop code
	cd hotel-desktop/src-tauri && cargo fmt

fmt-wasm: ## Format WebAssembly workspace code
	cd hotel-wasm && cargo fmt

fmt-all: fmt-be fmt-desktop fmt-wasm ## Format all Rust code

fmt-check-be: ## Check backend formatting without writing (CI gate)
	cd hotel-app-be && cargo fmt --check

fmt-check-desktop: ## Check desktop formatting without writing (CI gate)
	cd hotel-desktop/src-tauri && cargo fmt --check

fmt-check-wasm: ## Check WebAssembly workspace formatting without writing (CI gate)
	cd hotel-wasm && cargo fmt --check

fmt-check: fmt-check-be fmt-check-desktop fmt-check-wasm ## Check all Rust formatting without writing

fmt: fmt-all ## Alias for fmt-all

format: fmt-all ## Alias for fmt-all

# ─── Testing ──────────────────────────────────────────────────────────────────

test-be: require-database-url ## Run all backend tests (requires scratch DATABASE_URL)
	cd hotel-app-be && cargo test --all-features

test-be-pg: test-be ## Alias for the full backend suite (requires scratch DATABASE_URL)

test-be-unit: ## Run database-free backend library tests only
	cd hotel-app-be && env -u DATABASE_URL cargo test --all-features --lib

test-fe: ## Run frontend tests
	cd hotel-web-fe && $(BUN) run test -- --run

test-android: ## Run Android unit tests
	cd hotel-android && ./gradlew testDebugUnitTest --console=plain

wasm-test: ## Run Rust unit tests for WebAssembly crates
	cd hotel-wasm && cargo test

test-all: require-database-url ## Run backend, frontend, and WASM tests (requires scratch DATABASE_URL)
	$(MAKE) test-be test-fe wasm-test

test: test-all ## Alias for test-all

# ─── Docker ───────────────────────────────────────────────────────────────────

docker-up: ## Start the production Compose stack
	docker compose -f deploy/docker-compose.prod.yml up -d

docker-down: ## Stop the production Compose stack
	docker compose -f deploy/docker-compose.prod.yml down

docker-logs: ## View production Compose logs
	docker compose -f deploy/docker-compose.prod.yml logs -f

# ─── Database ─────────────────────────────────────────────────────────────────

require-database-url:
	@case "$$DATABASE_URL" in *[![:space:]]*) ;; *) printf '%s\n' 'DATABASE_URL is required' >&2; exit 1 ;; esac

require-schema-drift-urls:
	@case "$$BASELINE_DATABASE_URL" in *[![:space:]]*) ;; *) printf '%s\n' 'BASELINE_DATABASE_URL is required' >&2; exit 1 ;; esac
	@case "$$TARGET_DATABASE_URL" in *[![:space:]]*) ;; *) printf '%s\n' 'TARGET_DATABASE_URL is required' >&2; exit 1 ;; esac
	@test "$$BASELINE_DATABASE_URL" != "$$TARGET_DATABASE_URL" || { printf '%s\n' 'baseline and target database URLs must be distinct' >&2; exit 1; }

db-baseline: require-database-url ## Canonical: create schema + system bootstrap on an empty DB (requires DATABASE_URL)
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -f hotel-app-be/database/postgres/migrations/0001_v1_baseline.sql
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -f hotel-app-be/database/postgres/seed.sql
	$(MAKE) db-patch

db-seed: require-database-url ## Canonical: populate comprehensive deterministic staging data (requires DATABASE_URL)
	cd hotel-app-be && cargo run --quiet --bin seed -- --all $(if $(SEED_STAFF_PASSWORD),,--allow-dev-default-password)

db-setup: db-baseline ## DEPRECATED alias for db-baseline (kept for compatibility)
	@printf '%s\n' 'warning: `db-setup` is deprecated — use `db-baseline` (structure) + `db-seed` (staging data)' >&2

db-patch: require-database-url ## Apply verified V1 compatibility patches (requires DATABASE_URL)
	hotel-app-be/database/postgres/apply-patches.sh

db-schema-drift: require-schema-drift-urls ## Compare target schema with a current-baseline database (read-only)
	hotel-app-be/database/postgres/report-schema-drift.sh

db-reset: require-database-url ## Reset and re-create PostgreSQL database structure only (no staging data)
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -c "DROP SCHEMA IF EXISTS public, app CASCADE; CREATE SCHEMA public;"
	$(MAKE) db-baseline

db-pg19-tune: require-database-url ## Apply opt-in PostgreSQL 19 Beta 2/3 physical/planner tuning (values benchmarked on beta2 only)
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -f hotel-app-be/database/postgres/optimization/pg19_beta2.sql
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -c "ALTER SYSTEM SET autovacuum_max_parallel_workers = 4;"
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -c "SELECT pg_reload_conf();"

db-pg19-tune-rollback: require-database-url ## Revert the opt-in PostgreSQL 19 Beta 2/3 schema tuning
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -f hotel-app-be/database/postgres/optimization/pg19_beta2_rollback.sql
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -c "ALTER SYSTEM RESET autovacuum_max_parallel_workers;"
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -c "SELECT pg_reload_conf();"

db-pg19-benchmark: require-database-url ## Collect PostgreSQL 19 Beta 2 settings and representative query plans
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -f hotel-app-be/database/postgres/optimization/pg19_beta2_benchmark.sql

db-repack: require-database-url ## Online-rebuild one table (PostgreSQL 19 REPACK CONCURRENTLY); usage: make db-repack TABLE=public.bookings
	@test -n "$(TABLE)" || { echo "Usage: make db-repack TABLE=public.bookings"; exit 1; }
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -c "REPACK (CONCURRENTLY, ANALYZE, VERBOSE) $(TABLE);"

db-repack-full: require-database-url ## Rebuild and analyze every table (locking REPACK; maintenance window only)
	psql -v ON_ERROR_STOP=1 "$$DATABASE_URL" -c "REPACK (ANALYZE, VERBOSE);"

# ─── Desktop Preparation ──────────────────────────────────────────────────────

prepare-desktop: ## Prepare desktop app resources
	cd hotel-desktop && $(BUN) run desktop:prepare

# ─── Documentation ────────────────────────────────────────────────────────────

docs: ## Generate documentation (backend)
	cd hotel-app-be && cargo doc --no-deps --document-private-items

docs-check: ## Check Markdown links resolve to real files
	python3 scripts/check-doc-links.py

# Same gate CI runs. The desktop database bundle is a hand-run copy
# (`bun run sync:resources` from hotel-desktop/); nothing else compares the two
# trees, because the desktop CI job builds against placeholder resources.
db-mirror-check: ## Check the desktop DB bundle matches the backend's
	scripts/check-desktop-db-mirror.sh

wasm-check: ## Check committed WASM bindings and exports
	scripts/check-wasm-mirror.sh

# proto/hotel/ is the contract of record; hotel-app-be/proto/hotel/ is the
# copy build.rs compiles (the Docker context is the crate dir only).
sync-proto: ## Refresh the backend's proto mirror from proto/hotel/
	rsync -a --delete proto/hotel/ hotel-app-be/proto/hotel/

proto-mirror-check: ## Check the backend proto mirror matches proto/hotel/
	scripts/check-proto-mirror.sh

# ─── Versioning ───────────────────────────────────────────────────────────────

version: ## Print the canonical project version
	node scripts/version.mjs show

version-check: ## Verify VERSION matches backend, frontend, desktop, and Android manifests
	node scripts/version.mjs check

version-bump: ## Bump project version across all manifests (usage: make version-bump TO=patch|minor|major|X.Y.Z)
	@test -n "$(TO)" || { echo "Usage: make version-bump TO=patch|minor|major|X.Y.Z" >&2; exit 1; }
	node scripts/version.mjs bump "$(TO)"

# ─── Clean ────────────────────────────────────────────────────────────────────

clean-be: ## Clean backend build artifacts
	cd hotel-app-be && cargo clean

clean-fe: ## Clean frontend build artifacts
	cd hotel-web-fe && rm -rf node_modules dist

clean-desktop: ## Clean desktop build artifacts
	cd hotel-desktop && rm -rf node_modules src-tauri/target

clean-wasm: ## Clean WebAssembly workspace target directory
	cd hotel-wasm && cargo clean

clean-all: clean-be clean-fe clean-desktop clean-wasm ## Clean all build artifacts

clean: clean-all ## Alias for clean-all
