# ADR 021: Wave 3 WebAssembly Platform Enhancements (Exports, Lazy Guest Receipts, Fuzzy CJK Search, Glare/EXIF Worker, Vector QR, Zero-Copy SSCN & Lazy KTX2 Zstd)

**Status:** Accepted (2026-12-06)

**Related ADRs:** [ADR 001](decision-records.md#adr-001-four-project-monorepo-structure), [ADR 019](adr-019-wasm-migration.md), [ADR 020](adr-020-wasm-wave2-compute-migration.md)

---

## Context

Following Wave 1 ([ADR 019](adr-019-wasm-migration.md)) and Wave 2 ([ADR 020](adr-020-wasm-wave2-compute-migration.md)), a feature audit identified remaining gaps where compiled WASM kernels were unused on live routes or where pure-JS/sync-main-thread work could be replaced without bloating critical landing or Guest Portal boot bundles:

1. **Unwired export surfaces & latent kernels (Phase 3A)**: `ReportsAnalytics` had a dead `Export` button, `Insights`, `RevenueOverview`, and `Bookings` lacked CSV/PDF roster downloads, `allocateCompanyPaymentWasm` and `calculatePromotionPricingWasm` were compiled in `hotel-erp-wasm` but unused in interactive dialogs, Guest Portal lacked vector PDF receipts, and secondary upload inputs (`ProfileTab`, `GuestPaymentPanel`, `PortalDashboardSections`, `GuestCheckInForm`) still bypassed `strip_jpeg_exif` or used `FileReader.readAsDataURL`.
2. **Help & Command Palette search (Phase 3B)**: English typo resilience and multi-character Chinese/CJK ranking fell back to substring checks in JavaScript.
3. **eKYC capture diagnostics (Phase 3C)**: Blurry uploads were flagged on the main thread, but flash glare and underexposed photos were not surfaced and EXIF/quality math ran synchronously on the UI thread.
4. **Folio QR verification (Phase 3D)**: Vector folios and guest receipts lacked machine-readable verification links.
5. **Salim Inn WebGPU allocation & Zstd textures (Phase 3E)**: `WebGpuEngine` allocated intermediate `ArrayBuffer` copies from WASM packing calls and only parsed uncompressed (`supercompressionScheme === 0`) KTX2 containers.

---

## Decision

Keep the ADR 001 decoupled `hotel-wasm/` Cargo workspace and split `cdylib` delivery discipline while completing five focused upgrades (Phases 3A–3E):

### 1. Phase 3A — Complete UI Wiring Without New WASM Bytes
- **Analytics, Revenue, Insights & Booking Exports**: Created [`reportsExport.ts`](../../hotel-web-fe/src/features/dashboard/components/reports/reportsExport.ts) and wired PDF + CSV exports into [`ReportsAnalytics.tsx`](../../hotel-web-fe/src/features/dashboard/components/reports/ReportsAnalytics.tsx), [`ReportShell.tsx`](../../hotel-web-fe/src/features/insights/components/ReportShell.tsx), [`RevenueOverviewPage.tsx`](../../hotel-web-fe/src/features/revenue/pages/RevenueOverviewPage.tsx), and [`BookingsPage.tsx`](../../hotel-web-fe/src/features/bookings/components/Bookings/BookingsPage.tsx), plus voucher CSV export in [`PromotionManagementPage.tsx`](../../hotel-web-fe/src/features/promotions/pages/PromotionManagementPage.tsx).
- **Lazy Guest Portal PDF Receipts (`0 B` boot cost)**: Created [`guestReceiptPdf.ts`](../../hotel-web-fe/src/features/guest-portal/utils/guestReceiptPdf.ts) using dynamic `import('../../../wasm/pdfClient')` inside button click handlers on [`PortalBookingPage.tsx`](../../hotel-web-fe/src/features/guest-portal/booking/PortalBookingPage.tsx) and [`PortalDashboardSections.tsx`](../../hotel-web-fe/src/features/guest-portal/components/dashboard/PortalDashboardSections.tsx).
- **Financial & Promotional Simulators**: Wired `allocateCompanyPaymentWasm` via [`fifoAllocation.ts`](../../hotel-web-fe/src/features/admin/components/CustomerLedger/fifoAllocation.ts) into [`RecordPaymentDialog.tsx`](../../hotel-web-fe/src/features/admin/components/CustomerLedger/components/RecordPaymentDialog.tsx), and `calculatePromotionPricingWasm` via [`promotionPreview.ts`](../../hotel-web-fe/src/features/promotions/utils/promotionPreview.ts) into [`PromotionEditorDialog.tsx`](../../hotel-web-fe/src/features/promotions/components/PromotionEditorDialog.tsx).
- **EXIF-Stripped Image Pipeline**: Replaced the final `FileReader.readAsDataURL` call in [`ProfileTab.tsx`](../../hotel-web-fe/src/features/user/components/profile/ProfileTab.tsx) with lazy `prepareCompactDataUrlImage(file, 512)` and routed image receipts across [`GuestPaymentPanel.tsx`](../../hotel-web-fe/src/features/guest-portal/components/GuestPaymentPanel.tsx), `PortalDashboardSections.tsx`, and [`GuestCheckInForm.tsx`](../../hotel-web-fe/src/features/bookings/components/GuestCheckInForm.tsx) through [`lazyReceiptPrep.ts`](../../hotel-web-fe/src/features/guest-portal/utils/lazyReceiptPrep.ts).

### 2. Phase 3B — Multilingual BM25 + Fuzzy Help Search (`hotel-erp-core-wasm/src/search.rs`)
- Added [`search.rs`](../../hotel-wasm/crates/hotel-erp-core-wasm/src/search.rs) *(moved from `hotel-erp-wasm` in Wave 4 / [ADR 022](adr-022-wasm-wave4-core-pdf-split-and-zstd-packs.md))* exposing `HelpSearchIndex` and `search_help_documents_json`: BM25 (`k1 = 1.2`, `b = 0.75`), Damerau-Levenshtein (`distance <= 1` for ASCII tokens >= 4 chars), cross-lingual synonym expansion (`HELP_SYNONYMS`), and CJK unigram + bigram tokenization.
- Wired via [`helpSearchWasm.ts`](../../hotel-web-fe/src/features/help/utils/helpSearchWasm.ts) into [`useHelpSearch.ts`](../../hotel-web-fe/src/features/help/hooks/useHelpSearch.ts) and [`CommandPalette.tsx`](../../hotel-web-fe/src/components/layout/CommandPalette.tsx) with synchronous JS fallback before WASM readiness.

### 3. Phase 3C — Single-Pass Glare/Underexposure & Worker Offload (`image_prep.rs`)
- Added `analyze_document_image_metrics` (`analyze_document_image_metrics_json`) in [`image_prep.rs`](../../hotel-wasm/crates/hotel-erp-core-wasm/src/image_prep.rs) *(moved from `hotel-erp-wasm` in Wave 4 / [ADR 022](adr-022-wasm-wave4-core-pdf-split-and-zstd-packs.md))* computing BT.601 luma histogram, `mean_luma`, `p95_luma`, specular glare ratio (`>= 248` cutoff, `> 0.08` threshold), and 3x3 Laplacian sharpness variance in one pass.
- Offloaded `strip-jpeg-exif` and `analyze-image-quality` to [`pdf.worker.ts`](../../hotel-web-fe/src/wasm/pdf.worker.ts) (`pdfClient.ts`) with main-thread fallback in [`ekycImagePrep.ts`](../../hotel-web-fe/src/features/ekyc/utils/ekycImagePrep.ts), surfacing localized blur, glare, and dark warnings in [`EkycRegistrationPage.tsx`](../../hotel-web-fe/src/features/ekyc/components/EkycRegistrationPage.tsx).

### 4. Phase 3D — Pure-Rust Vector QR Verification Codes (`pdf.rs`)
- Added `qrcodegen = "1.8"` to [`hotel-erp-wasm/Cargo.toml`](../../hotel-wasm/crates/hotel-erp-wasm/Cargo.toml) and `FolioQrCodeSpec` onto `FolioPdfSpec` in [`pdf.rs`](../../hotel-wasm/crates/hotel-erp-wasm/src/pdf.rs), emitting horizontal run-length `DrawCmd::FilledRect` vector modules beside the financial totals block on Checkout Folios, Group Receipts (`folioPdf.ts`), and Guest Portal PDF Receipts.

### 5. Phase 3E — Zero-Copy WebGPU Scratch Views & Separate Lazy KTX2 Zstd Crate
- Refactored [`sscn.rs`](../../hotel-wasm/crates/salim-splat-wasm/src/sscn.rs) around `pack_sscn_webgpu_vertices_into` / `pack_sscn_webgpu_instances_into` backed by a `thread_local! RefCell<Vec<u8>>` buffer in [`salim-splat-wasm/src/lib.rs`](../../hotel-wasm/crates/salim-splat-wasm/src/lib.rs) (`salim_scratch_ptr`, `pack_sscn_webgpu_vertices_into_scratch`, `pack_sscn_webgpu_instances_into_scratch`), exposed via `getSalimWasmMemory()` in [`spzWasm.ts`](../../hotel-web-fe/salim-inn/src/engine/splat/spzWasm.ts) and `packWebGpuVerticesView` / `packWebGpuInstancesView` in [`sscnWasm.ts`](../../hotel-web-fe/salim-inn/src/cooked/sscnWasm.ts) for [`WebGpuEngine.ts`](../../hotel-web-fe/salim-inn/src/engine/webgpu/WebGpuEngine.ts).
- Added a separate workspace crate [`crates/salim-ktx2-zstd-wasm`](../../hotel-wasm/crates/salim-ktx2-zstd-wasm/src/lib.rs) (`ruzstd = "0.9"`, `decompress_zstd_mip`) built into `hotel-web-fe/salim-inn/src/wasm/ktx2-pkg/` via [`scripts/build-wasm.sh`](../../scripts/build-wasm.sh) and dynamically loaded only when [`ktx2.ts`](../../hotel-web-fe/salim-inn/src/engine/webgpu/ktx2.ts) `parseKtx2Async` decodes `supercompressionScheme === 2` textures.

---

## Bundle Metrics & Verification Results

Measured from `bun run build`, `cargo test --workspace`, and headless Chromium Playwright verification:

- **Built WASM artifacts (`hotel-web-fe/dist/assets/`)**:
  - `salim_splat_wasm_bg-BuTlXbvi.wasm`: `41,090 B` raw (`14,793 B` / `14.4 KiB` brotli, strictly `< 15 KiB` landing cap).
  - `salim_ktx2_zstd_wasm_bg-u6ZzMgco.wasm`: `100,652 B` raw (`35,347 B` / `34.5 KiB` brotli) isolated in its own lazy chunk (`webgpu.worker` / `WebGpuEngine` async path only).
  - `hotel_erp_wasm_bg-BMcuTw2n.wasm`: `2,435,377 B` raw (`710,757 B` / `694.1 KiB` brotli), `0` `jspdf` chunks, and `0` static references in `PortalBookingPage` or `salimInn` entry chunks.
- **Automated suites & checks**:
  - Rust workspace (`hotel-wasm/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace` (`29` passed: `20` `hotel_erp_wasm`, `6` `salim_splat_wasm`, `3` `salim_ktx2_zstd_wasm`), `cargo audit` (`0` vulnerabilities; `2` inherited `unmaintained` warnings on `rustybuzz 0.20.1` / `ttf-parser 0.25.1` via `krilla 0.8.2`), [`scripts/check-wasm-mirror.sh`](../../scripts/check-wasm-mirror.sh) (`9` artifacts OK).
  - Frontend (`hotel-web-fe/`): `tsc --noEmit`, `tsc --noEmit -p salim-inn/tsconfig.json`, `tsc --noEmit -p e2e/tsconfig.json`, `eslint . --max-warnings=0`, `vitest run --run` (`380` files / `2,923` tests passed including `resources.test.ts`, `keyUsage.test.ts`, `hardcoded.test.ts`), `bun install --frozen-lockfile --dry-run`.
  - Desktop (`hotel-desktop/`): `bun run test:scripts` (`34` passed across 4 files).
- **Playwright Chromium verification (Vite dev & built `dist/` under strict `nginx.conf` CSP)**:
  - `/guest`, `/login`, and `/`: `0` console errors, `0` uncaught page errors, `0` CSP violations, `0` `.wasm` network requests on initial `/guest` boot.
  - Web Worker QR CJK Folio PDF (`zh` NotoSansCJKsc + vector QR): `14,962 B` (`< 200 KiB`) in `87.7 ms`.
  - Web Worker EXIF strip (`24 B -> 10 B`) + glare metric detection (`has_glare: true`) verified.
  - Zero-copy `packWebGpuVerticesView` (`50,000` vertices = `1,000,000 B`): `1.1 ms` with 100% byte-for-byte parity, and lazy `parseKtx2Async` decoded Zstd scheme `2` frames in Chromium.

---

## Consequences

- **Positive**:
  - Eliminates all dead UI exports and latent Wave 1–2 WASM kernels across ERP, Finance FIFO, Promotions, Bookings, and Guest Portal while preserving `0 B` WASM initial load on Guest Portal routes.
  - Protects landing performance (`salim_splat_wasm` stays `< 15 KiB` brotli) by isolating `ruzstd` into its own dynamically imported crate (`salim_ktx2_zstd_wasm`).
  - Vector QR verification and EXIF/glare/dark diagnostics run cleanly off the main thread under production `nginx.conf` strict CSP.
- **Trade-offs / Maintenance**:
  - `scripts/build-wasm.sh` and `scripts/check-wasm-mirror.sh` now validate 3 crates / 9 generated artifacts across `src/wasm/pkg/`, `salim-inn/src/wasm/pkg/`, and `salim-inn/src/wasm/ktx2-pkg/`.
  - `packWebGpuVerticesView` and `packWebGpuInstancesView` return short-lived linear-memory views backed by `SCRATCH_U8`; callers must copy into WebGPU mapped buffers synchronously before invoking another scratch-backed packer.
