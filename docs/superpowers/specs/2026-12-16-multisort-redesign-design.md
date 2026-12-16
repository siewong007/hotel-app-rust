# User-Friendly Sorting & Multi-Sort Overhaul Design

**Date:** 2026-12-16
**Scope:** Web PMS (`hotel-web-fe`) + Backend (`hotel-app-be`)

## 1. Overview & Goals

Replace fragmented, single-key, and hardcoded sorting across the Web PMS and backend with a cohesive, user-friendly, multi-sort system:
- **Hybrid UX:** Click column headers for fast single-sort (`Shift+Click` to stack), plus a reusable `SortControl` (`Sort` / `Sort (N)` trigger opening a desktop Popover or mobile bottom Drawer + inline numbered priority chips `1`, `2`, `3` with flip/reorder/remove/reset + quick presets).
- **URL-Synced Operational Pages:** Persist multi-sort in `?sort=field:dir,field2:dir` (omitting `?sort` when equal to page default) across **Bookings**, **Customer Ledger**, **eKYC Management**, **Audit Log**, **Staff Users**, and **Room Management**.
- **Shared `DataTable` Upgrade:** All 47 `DataTable` instances gain controlled/server-side sorting (`manualSorting`), priority badges on headers, natural alphanumeric sorting, and an automatic mobile card sort bar.

## 2. Backend Multi-Sort Contract & SQL Safety

- **Wire Format:** Optional `sort` query parameter (`sort=check_in_date:desc,room_number:asc`), capped at 5 keys, deduplicated (first wins).
- **Backwards Compatibility:** Existing `sort_by` and `sort_order` remain supported. Precedence: non-empty `sort` -> `sort_by`/`sort_order` -> endpoint default.
- **gRPC Compatibility:** `BookingPaginationParams` and `LedgerListQuery` accept `sort: Option<String>` (gRPC adapters pass `sort: None` since `buf` is not installed locally; frontend routes multi-sort `params.sort?.includes(',')` over REST while preserving single-sort gRPC compatibility).
- **Shared Module (`hotel-app-be/src/core/sorting.rs`):**
  - Strictly allow-listed `SortColumn` definitions (`Column(&'static str)` and `NaturalRoom(&'static str)`).
  - Natural room number SQL expression: `substring(col FROM '^[^0-9]*') DIR, NULLIF(substring(col FROM '[0-9]{1,18}'), '')::bigint DIR NULLS LAST, col DIR`.
  - Deterministic tie-breaker appended to `ORDER BY` when not already present.
- **Endpoints Updated:**
  1. **Bookings** (`modules/bookings/list.rs`): disables early CTE pagination whenever any active sort clause has `requires_full_query = true` (`invoice_number`, `balance_due`).
  2. **Customer Ledger** (`modules/ledgers/repository.rs`).
  3. **eKYC** (`modules/ekyc/{validation,service,repository}.rs`).
  4. **Audit Log** (`services/audit.rs`, `repositories/audit.rs`).
  5. **Staff Users Directory** (`modules/users/repository.rs`).

## 3. Frontend Shared UX

- **Utilities (`src/utils/sorting.ts`):** `SortFieldKind`, `SortFieldOption`, `SortPreset`, `serializeSort`, `parseSort`, `toApiSortParams`, `compareNatural` (`Intl.Collator` numeric), `applyClientMultiSort`, and human-friendly direction label helpers (`A -> Z`, `Newest first`, `Low -> High`, etc.).
- **URL Hook (`src/hooks/useUrlSort.ts`):** Syncs `SortingState` with `?sort=...` using `{ replace: true }` and keeps default URLs clean.
- **`SortControl` (`src/components/data-table/SortControl.tsx`):** Token-styled (`--hotel-*`), WCAG AA accessible builder (Popover on `sm+`, bottom Drawer on phones) + inline active sort chips strip.
- **`DataTable` (`src/components/data-table/DataTable.tsx`):** Controlled/uncontrolled sorting, `manualSorting`, `enableMultiSort`, `showSortBar` (`auto` | `always` | `never`), header priority badges (`1`, `2`, ...), `aria-sort`, and `naturalAlphanumeric` `sortFn`.
- **i18n:** Complete translations across `en`, `ms`, `zh`, and `zh-TW`.

## 4. Rollout & Verification

- Wire all 6 operational pages + `ComplimentaryBookingsTable`, `GuestListTable`, and `RoomBlocksPanel` column metadata.
- Fix `AuditLogPage` day-grouping when primary sort is non-time, and fix `RoomManagementPage` `roomsByFloor` hardcoded room-number sort override.
- Verify with backend `cargo check --all-features --tests`, `cargo fmt --check`, `cargo clippy --all-features --tests -- -D warnings`, `cargo test`, `openapi_drift`, and frontend `bun run typecheck && bun run lint:strict && bun run test && bun run build`.
