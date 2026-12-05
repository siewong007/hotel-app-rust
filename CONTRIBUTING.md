# Contributing to Hotel App

Thank you for your interest in contributing to the Hotel Management System! This document provides guidelines and instructions for contributing.

## Table of Contents
1. [Code of Conduct](#code-of-conduct)
2. [Getting Started](#getting-started)
3. [Development Workflow](#development-workflow)
4. [Project Structure](#project-structure)
5. [Coding Standards](#coding-standards)
6. [Testing Guidelines](#testing-guidelines)
7. [Pull Request Process](#pull-request-process)
8. [Commit Conventions](#commit-conventions)
9. [Documentation](#documentation)

## Code of Conduct

By participating in this project, you agree to abide by the [Code of Conduct](CODE_OF_CONDUCT.md). Please report unacceptable behavior.

## Getting Started

### Initial Setup

See [README.md](README.md#getting-started) for installation instructions and `hotel-app-be/.env.example` for environment configuration.

### Development Commands

Quick reference for common tasks:

```bash
# Start backend (PostgreSQL)
make dev-be


# Start frontend
make dev-fe

# Typecheck all projects
make check-all

# Run backend and frontend tests (DATABASE_URL must point to a scratch database)
make test-all

# Lint all projects
make lint-all

# Start production Compose stack on VPS host (see docs/guides/deployment.md — not a local dev stack)
# make docker-up
```

## Development Workflow

### Branch Strategy

- `master` — stable, production-ready code
- `feature/<name>` — new features
- `fix/<name>` — bug fixes
- `refactor/<name>` — code restructuring
- `docs/<name>` — documentation changes

### Workflow

1. Create a branch from `master`
2. Make your changes
3. Run the verification commands for your project:
   ```bash
   # Backend
   cd hotel-app-be
   cargo fmt
   cargo check --all-features
   cargo clippy --all-features -- -D warnings
   cargo test --all-features

   # Frontend
   cd hotel-web-fe
   bun run typecheck
   bun run lint:strict
   bun run test -- --run
   bun run build

   # Android
   cd hotel-android
   ./gradlew testDebugUnitTest lintDebug assembleDebug assembleRelease --console=plain
   ```
4. Submit a pull request

## Project Structure

Project layout: see [README.md](README.md#project-structure) for the monorepo structure and
module descriptions. Layer responsibilities, naming conventions, and refactoring safety
rules are in [AGENTS.md](AGENTS.md).

## Coding Standards

### Backend (Rust)

- **Formatting:** Use `cargo fmt` before committing
- **Linting:** Ensure `cargo clippy --all-features -- -D warnings` passes
- **Naming:**
  - Files and modules: `snake_case`
  - Functions and variables: `snake_case`
  - Types, structs, enums, traits: `PascalCase`
  - Constants: `SCREAMING_SNAKE_CASE`
- **Architecture:** Follow the domain-module pattern:
  `modules/<domain>/routes.rs` → `handlers.rs` → `service.rs` → `repository.rs` → `models.rs`
- **SQL:** Always parameterize SQL queries. Never interpolate user input.
  Use `param!(N)` and `sql_compat::{current_timestamp,current_date}` from `core/sql_compat.rs` (never literal `$1` or `NOW()`).
- **Sanitization:** Apply `Sanitizer` from `utils/sanitization.rs` to free-text user input.
- **Errors:** Return generic error messages to clients; log specifics server-side.
- **Transactions:** Use transactions for multi-step mutations.

### Frontend (TypeScript/React)

- **TypeScript:** Prefer strict types; check with `bun run typecheck`
- **Naming:**
  - Components: `PascalCase` file and export names
  - Hooks: `useX` names in `useX.ts` files
  - Services: `<Domain>Service` in `<domain>.service.ts`
  - Event handlers: `handleX`
  - Boolean props/state: `isX`, `hasX`, `canX`, `shouldX`
- **API calls:** Always use `src/api/client.ts` (never `fetch` directly)
- **Storage:** Always use `src/utils/storage.ts` for localStorage access
- **State management:**
  - Server state: TanStack Query (`src/api/queryKeys.ts` owns the key definitions)
  - Client state: React state and context — there is no separate store library
- **Dates:** Use `src/utils/date.ts`; `toISOString().split/.slice` is lint-banned and fails CI
- **UI:** Prefer MUI components and existing shared components

### Desktop (Rust/Tauri)

- **Formatting:** Use `cargo fmt`
- **Commands:** Keep Tauri commands thin; delegate to backend modules
- **Resources:** Use sync scripts to keep desktop resources aligned with backend

### Android (Kotlin / Jetpack Compose)

- **Architecture:** `feature/<domain>/` (Compose UI + `ViewModel`) → `data/repository/` → `data/api/` (Retrofit + kotlinx.serialization), with cross-cutting security/network/sync/theme in `core/`
- **RBAC & Security:** Gate all navigation destinations, deep links, search scopes, OS notifications, and action buttons via `StaffSession`; reject guest-only accounts in `AuthRepository`; run `./gradlew testDebugUnitTest lintDebug assembleDebug assembleRelease`

## Testing Guidelines

### Backend Tests

- **Unit tests:** Pure logic tests without database
  - Place in the same file as the code being tested (inline `#[cfg(test)]`)
  - Or in separate test modules under `tests/`
- **Integration tests:** Database-backed tests in `hotel-app-be/tests/`
  - Run with `cargo test --all-features` (`postgres` is a default feature — do not pass `--no-default-features`)
  - **80 of the 84 files read `DATABASE_URL` and return early without it, and the suite still exits 0.** Each early return counts as a *pass*, so the run count looks the same with or without a database — it is no evidence. Point `DATABASE_URL` at a scratch database (baseline + `seed.sql` + patches, never one with real data) and judge by per-suite wall-clock: `payment_characterization` takes ~3.5s for real and 0.00s when skipped. See [`docs/development.md`](docs/development.md#validate).
- **What to test:**
  - Pure business logic and calculations
  - SQL query builders and PostgreSQL helpers
  - Date, money, status, permission, and validation logic
  - Booking state transitions, payments, ledgers, night audit

### Frontend Tests

- **Framework:** Vitest with Testing Library
- **Component tests:** `*.test.tsx` with `@vitest-environment jsdom`
- **Pure utility tests:** `*.test.ts` (no DOM needed)
- **What to test:**
  - Utility functions (date formatting, currency, validation)
  - Component rendering and user interactions
  - Hook behavior and state management
  - API service functions (mock HTTP)

### Running Tests

```bash
# Backend and frontend tests (requires scratch DATABASE_URL)
make test-all

# Backend
make test-be         # Requires scratch DATABASE_URL; includes PostgreSQL tests
make test-be-pg      # Alias for test-be
make test-be-unit    # Database-free library tests only; not the full suite

# Frontend
make test-fe
```

## Pull Request Process

1. **Before submitting, verify:**
   - [ ] Code compiles without warnings
   - [ ] Linting passes (`clippy` for Rust, `eslint` for frontend)
   - [ ] All existing tests pass
   - [ ] New tests cover your changes
   - [ ] Formatting is applied (`cargo fmt`; the frontend is formatted by ESLint rules, not Prettier)
   - [ ] Documentation is updated (README, inline docs, ADRs)
   - [ ] No unnecessary dependencies added

2. **Create a focused PR:**
   - Keep changes focused on a single concern
   - Do not combine refactoring with feature changes
   - Reference related issues

3. **PR description should include:**
   - What this PR does
   - Why this change is needed
   - How it was tested
   - Screenshots for UI changes (if applicable)
   - Any migration or deployment notes

4. **Review process:**
   - At least one approval required
   - All CI checks must pass
   - Address all review comments

## Commit Conventions

Use conventional commit messages:

```
<type>(<scope>): <description>

[optional body]

[optional footer]
```

**Types:**
- `feat` — New feature
- `fix` — Bug fix
- `refactor` — Code restructuring
- `test` — Adding or updating tests
- `docs` — Documentation changes
- `chore` — Maintenance, dependencies, tooling
- `ci` — CI configuration changes
- `style` — Formatting, styling (no code change)
- `perf` — Performance improvement

**Scopes (examples):**
- `backend`, `frontend`, `desktop`, `android`
- `auth`, `bookings`, `rooms`, `ledgers`, `payments`
- `ci`, `docs`, `deps`

**Examples:**
```
feat(bookings): add check-in workflow for group bookings
fix(auth): handle expired JWT token gracefully
refactor(backend): extract room repository from handler
test(frontend): add currency utility tests
docs: update deployment guide with Docker Compose
```

## Versioning & Releases

The canonical project version lives in `VERSION` at the repository root and is kept in
sync across the backend (`hotel-app-be/Cargo.toml`), web frontend (`hotel-web-fe/package.json`),
desktop app (`hotel-desktop/package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`),
and Android app (`hotel-android/app/build.gradle.kts`).

- Check parity: `make version-check`
- Bump all manifests together (and increment Android `versionCode`): `make version-bump TO=patch|minor|major|X.Y.Z`
- Release tags (`vX.Y.Z`) are verified against `VERSION` in CI and desktop release builds.
- Web deployments emit `/version.json` (`Cache-Control: no-cache, no-store, must-revalidate`) so open browser tabs automatically detect new releases and prompt users to reload.

## Documentation

Each fact has exactly one owning document. Update it there rather than restating
it. [docs/README.md](docs/README.md) is the full map — the short version:

- **README.md** — Project overview, features, tech stack, installation, API surface
- **CLAUDE.md** — Agent routing index: commands, CI jobs, environment, architecture essentials
- **AGENTS.md** — Layer responsibilities, naming, refactoring safety, dependency policy
- **CONTRIBUTING.md** — Contribution process: branching, PR checklist, commit conventions
- **SECURITY.md** — Vulnerability reporting policy and contributor security boundaries
- **CODE_OF_CONDUCT.md** — Community standards and enforcement
- **docs/README.md** — Canonical documentation map (one file per subject)
- **docs/features.md** — Feature registry; only place delivery status is recorded
- **docs/architecture/overview.md** — System architecture, flows, gRPC-Web & Guest Relations CRM
- **docs/architecture/decision-records.md** — Architecture Decision Records (ADRs 001–017)
- **docs/api/README.md** — API contract beside generated `docs/api/openapi.json`
- **docs/guides/deployment.md** — Deployment, staging, AIC VPS, patching & PG19 upgrade guide
- **docs/guides/desktop.md** — Desktop packaging, build pipeline, updater & backup/restore
- **docs/guides/android.md** — Native Android staff app architecture, security & CI
- **docs/security.md** — Production operations, PDPA retention, restore drill, readiness & go-live checklist
- **docs/ongoing-dev.md** — Live tracker for remaining open work
- **hotel-app-be/database/README.md** — Schema, baseline, and seed lifecycle
- **Inline documentation** — Rust docstrings (`///`) and TypeScript JSDoc

New documents live under `docs/` in lower-case kebab-case (`data-transfer.md`,
not `DATA_TRANSFER.md`), and must be added to `docs/README.md` in the same commit —
an unlisted document has no owner. `make docs-check` gates relative links, and it
runs on Linux: a case-only mismatch passes locally on macOS and fails in CI.

When adding a new feature (in your commits):
1. Update `README.md` with the feature description
2. Add API endpoint documentation if applicable
3. Update or add Architecture Decision Records for significant decisions
4. Add inline documentation for new functions and types
