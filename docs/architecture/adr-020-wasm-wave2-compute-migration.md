# ADR 020: Wave 2 WebAssembly Compute Migration (SSCN SIMD, Unified Folio PDFs, Financial Kernels, Timeline Sweep-Line, and Off-Thread CSV)

> **Status:** Accepted (`2026-12-06`)  
> **Extends:** [ADR 019](adr-019-wasm-migration.md)  
> **Related Docs:** [ADR Index](decision-records.md) · [Architecture Overview](overview.md) · [WASM Build Script](../../scripts/build-wasm.sh) · [WASM Mirror Check](../../scripts/check-wasm-mirror.sh)

---

## 1. Context

Following [ADR 019](adr-019-wasm-migration.md), five additional compute-heavy browser workflows remained in TypeScript/JavaScript or fragmented DOM/iframe print templates:

1. **Phase A — Salim Inn Cooked SSCN Mesh Dequantization & GPU Packing (`salim-inn/src/engine/`):** Parsing `exterior.bin`, `interior.bin`, and `rooms.bin` unpacked `570,015` unique vertices (`246` meshes, `84` instanced groups, `13,095` total instances) with JS per-vertex loops for WebGPU 20-byte packed vertex buffers, 44-byte instance transforms, instanced world-bounding-sphere reductions, and WebGL interleaved buffers on startup.
2. **Phase B — Remaining Printable HTML Surfaces (`insights/`, `invoices/`, `CustomerLedger/`):** Insights reports (`ReportShell.tsx` / `reportEnvelopePrint.ts`), Checkout Folios (`CheckoutInvoiceModal.tsx`), Group Receipts (`GroupReceiptButton.tsx`), and Customer Ledger Company Invoices/Statements/Receipts (`customerLedgerPrint.ts`) only offered HTML print windows/downloads rather than real vector CJK-subsetted PDFs.
3. **Phase C — Stay Quotes, Online Inventory Bulk Edits & Ledger Aggregations:** Unified booking stay quotes (`UnifiedBookingModal.tsx`), online inventory bulk projections (`online-inventory/utils.ts`), customer ledger KPIs/company aggregates (`useCustomerLedgerWorkspace.ts`), and FIFO company payment allocation lived in separate IEEE-754 `money.ts` loops rather than sharing fixed-point `rust_decimal` arithmetic with `hotel-erp-wasm`.
4. **Phase D — Room Reservation Timeline Interval Packing (`RoomReservationTimeline.tsx`):** Timeline rendering scanned `rooms × bookings` (`bookings.filter` inside `rooms.map`), parsed dates on every cell, and computed day-agenda buckets separately.
5. **Phase E — Large Spreadsheet CSV Generation (`NightAuditPage.tsx`, `GuestRelationsPage.tsx`):** Multi-section night audit and CRM exports formatted RFC-4180 cells and formula-injection guards (`=`, `+`, `-`, `@`, `|`, tabs/whitespace triggers) synchronously on the UI thread.

---

## 2. Decision

Expand the two split crates in the standalone `hotel-wasm/` Cargo workspace without breaking [ADR 001](decision-records.md#adr-001-separate-docker-build-contexts-for-backend-and-frontend) Docker context isolation or inflating the public landing bundle:

1. **Shared ERP WASM Runtime (`hotel-web-fe/src/wasm/erpWasmRuntime.ts`) & Single Shared Web Worker (`pdf.worker.ts`):**
   - Consolidate main-thread initialization of `hotel_erp_wasm` into `erpWasmRuntime.ts` (`preloadErpWasm`, `initErpWasmSync`, `isErpWasmReady`), shared across `pricingClient.ts`, `ekycImagePrep.ts`, `stayQuote.ts`, and `timelineLayout.ts`.
   - Reuse the single `pdf.worker.ts` Web Worker for `table-report`, `folio-pdf`, `image-pdf`, and `csv-export` messages (`csvClient.ts`) so heavy PDF and CSV serialization execute off the main thread while instantiating `hotel_erp_wasm` only once per worker session.

2. **Phase A — `salim-splat-wasm` SSCN SIMD128 Kernels (`hotel-wasm/crates/salim-splat-wasm/src/sscn.rs`):**
   - Added `pack_sscn_webgpu_vertices`, `pack_sscn_webgpu_instances`, `compute_instanced_world_sphere`, `dequantize_sscn_positions`, `dequantize_sscn_normals`, `dequantize_sscn_uvs`, and `split_sscn_color_ao_sun`.
   - Wired through `hotel-web-fe/salim-inn/src/cooked/sscnWasm.ts` into both `WebGpuEngine.ts` and `WebGlEngine.ts` (preloading `preloadSalimWasm()` in `init()`), retaining exact pure-JS fallbacks for non-SIMD runtimes.

3. **Phase B — Unified `krilla` + `skrifa` Folio & Report PDF Engine (`hotel-wasm/crates/hotel-erp-wasm/src/pdf.rs`):**
   - Added `FolioPdfSpec` (`FolioMetaColumn`, `FolioMetaRow`, `FolioTotalsRow`, multi-page `SectionSpec` tables, accented badge/totals, footer pagination) and `render_folio_pdf` / `render_folio_pdf_cached`.
   - Added `common:actions.downloadPdf` across all four locales (`en`, `ms`, `zh`, `zh-TW`) and wired worker-backed vector PDF downloads into:
     - **Insights Reports**: `buildReportEnvelopePdfSpec` / `downloadReportEnvelopePdf` + PDF button in `ReportShell.tsx`.
     - **Checkout Folios & Group Receipts**: `hotel-web-fe/src/features/invoices/utils/folioPdf.ts` + buttons in `CheckoutInvoiceModal.tsx` and `GroupReceiptButton.tsx`.
     - **Customer Ledger**: `buildCompanyInvoiceFolioSpec`, `downloadCompanyInvoicePdf` (invoked by `downloadCompanyInvoice` in Worker-capable browsers), `buildCompanyStatementFolioSpec` / `downloadCompanyStatementPdf`, and `buildSingleReceiptFolioSpec` / `downloadSingleReceiptPdf` with Download PDF menu action in `CustomerLedgerPage.tsx`.
   - Preserved iframe HTML printing and jsdom HTML fallback intact for desktop/print-dialog flows.

4. **Phase C — `rust_decimal` Financial & Inventory Kernels (`pricing.rs` + `ledger.rs`):**
   - Added `calculate_stay_quote_json`, `project_bulk_inventory_json`, `aggregate_customer_ledgers_json`, and `allocate_company_payment_json`.
   - Wired into `src/wasm/pricingClient.ts`, `features/bookings/utils/stayQuote.ts` (`UnifiedBookingModal.tsx`), `features/online-inventory/utils.ts` (`projectBulkAction`, preloaded in `useOnlineInventory.ts`), and `useCustomerLedgerWorkspace.ts` (computing `summary` and `companyAggregates` in one O(L) pass while preserving JS fallbacks).

5. **Phase D — O(R + B log B) Timeline Sweep-Line Packer (`timeline.rs`):**
   - Added `layout_reservation_timeline_json` using integer Howard Hinnant day indices, window clipping, `synthetic-{room.id}` occupied-hold generation, per-room greedy sweep-line interval packing, and day-agenda bucketing.
   - Wired via `features/rooms/utils/timelineLayout.ts` into `RoomReservationTimeline.tsx`, replacing O(R × B) render filtering while preserving `Number(id)` grid matching semantics.

6. **Phase E — Off-Thread Formula-Safe CSV Serializer (`csv_export.rs`):**
   - Added `build_safe_csv_bytes` (RFC-4180 quoting, formula-trigger neutralization on leading `=`, `+`, `-`, `@`, `|`, `\t`, `\r`, `\n`, or whitespace before triggers, plus optional UTF-8 BOM) executed inside `pdf.worker.ts` via `src/wasm/csvClient.ts`.
   - Wired into `NightAuditPage.tsx` (`exportAuditToCSV`) and `GuestRelationsPage.tsx` (`handleExportGuests`, preserving synchronous `buildGuestsCsv` fallback when `Worker` is unavailable).

---

## 3. Measured Impact & Verification

- **Artifact Footprint (`hotel-web-fe/dist/assets/`):**
  - `salim_splat_wasm_bg-BuPSgpn8.wasm`: **`37,276 B`** raw (`~36.4 KiB`), **`13,945 B` (`13.62 KiB`)** brotli — below the `15 KiB` landing-page budget.
  - `hotel_erp_wasm_bg-C8YXHlAC.wasm`: **`2,362,747 B`** raw (`~2.25 MiB`), **`688,210 B` (`~672.1 KiB`)** brotli (lazy/worker-only for ERP & eKYC).
  - `jspdf*` chunks: **`0`** (`package.json` contains no `jsPDF` dependency).
- **Live Headless Chromium Measurements (Playwright against Vite dev + built `dist/` under strict `nginx.conf` CSP):**
  - **Salim Inn SSCN (3 cooked chunks: `exterior.bin`, `interior.bin`, `rooms.bin`; `246` meshes, `84` instanced groups, `570,015` unique vertices, `13,095` instances):** **`10.8 ms`** cold WASM SIMD128 vs **`21.7 ms`** cold JS (`2.01×` faster cold unpack/pack); **`10.5 ms`** warm median WASM vs **`11.1 ms`** warm median JS; **`0`** vertex packing mismatches and **`0.0`** max world-sphere difference.
  - **CJK Checkout Folio PDF (`zh` locale, `NotoSansCJKsc-Regular.ttf` subsetted via `krilla`):** valid `%PDF-` output of **`17,703 B` (`17.29 KiB`)** (under `200 KiB`).
  - **Insights Table Report PDF (`en`, warm worker):** valid `%PDF-` output of **`7,920 B`** in **`4.1 ms`**.
  - **Off-thread RFC-4180 Formula-Safe CSV (`pdf.worker.ts`):** UTF-8 BOM + escaped formula trigger (`'=CMD...`) in **`8.8 ms`**.
  - **Strict `nginx.conf` CSP (`'wasm-unsafe-eval'`, `worker-src 'self'`):** **`0`** `securitypolicyviolation` events, **`0`** console errors, and **`0`** page errors across both ERP `/` and static `/salim-inn/` built `dist/`.
- **CI Gates:**
  - `hotel-wasm`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (`20/20` across 4 suites), `cargo audit` (`0` vulnerabilities; 2 expected `unmaintained` advisories on transitive `rustybuzz`/`ttf-parser` via `krilla 0.8.2`).
  - `./scripts/check-wasm-mirror.sh`: all 6 generated `.wasm`/`.js`/`.d.ts` files and all Wave 1 + Wave 2 symbols verified.
  - `hotel-desktop`: `bun test scripts/` (`34/34` pass).
  - Infrastructure: `nginx:1.31-alpine nginx -t` and `oven/bun:1.3.14-alpine bun install --frozen-lockfile --dry-run` both pass.

---

## 4. Consequences

- ✅ Unifies frontend financial, bulk-inventory, ledger aggregation, FIFO allocation, timeline interval packing, CSV formula neutralization, PDF rendering, and 3D SSCN packing under deterministic Rust/WASM implementations with zero backend/Docker coupling.
- ✅ Eliminates main-thread freezes during large CSV and PDF exports via one reused worker module while keeping fallback JS paths for jsdom and non-SIMD environments.
- ❌ Every change to exported symbols or serialization schemas in `hotel-wasm/` must still run `./scripts/build-wasm.sh`, commit updated `pkg/` files, and stay listed in [`scripts/check-wasm-mirror.sh`](../../scripts/check-wasm-mirror.sh).
