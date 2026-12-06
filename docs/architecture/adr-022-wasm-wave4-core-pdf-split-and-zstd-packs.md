# ADR 022: Wave 4 WebAssembly Core/PDF Runtime Split, Guest Cold-Boot Trim & Zstd KTX2 Packs

**Status:** Accepted (2026-12-06)

**Related ADRs:** [ADR 001](decision-records.md#adr-001-four-project-monorepo-structure), [ADR 019](adr-019-wasm-migration.md), [ADR 020](adr-020-wasm-wave2-compute-migration.md), [ADR 021](adr-021-wasm-wave3-platform-enhancements.md)

---

## Context

Even after Waves 1–3 ([ADRs 019–021](decision-records.md#adr-019-selective-rust-to-webassembly-migration-for-client-side-compute-workloads)), two packaging inefficiencies remained in the production client build:

1. **Monolithic `hotel-erp-wasm` payload (~694 KiB brotli)**: Every interactive screen or worker flow that only needed CSV serialization, checkout/FIFO/promotion math, timeline packing, fuzzy CJK help search, or eKYC EXIF/glare analysis pulled the heavyweight `krilla` + `skrifa` + `qrcodegen` PDF engine (~85% of the binary).
2. **Salim Inn uncompressed GPU texture packs (~27.9 MB each)**: `textures-bc7.pack` and `textures-astc.pack` (73 textures each) shipped with `supercompressionScheme = 0`, leaving the lazy `salim-ktx2-zstd-wasm` decoder idle, while Guest Portal entry chunks transitively preloaded `useSettingsQueries` / `AdminService`.

---

## Decision

Split the ERP compute kernels into a lightweight core crate, Zstd-19 supercompress the cooked Salim Inn KTX2 texture packs, and isolate public settings boot fetching from admin queries:

### 1. Phase A — Salim Inn KTX2 Zstd-19 Supercompression (Commit `626a3bd`)
- Upgraded [`cook-ktx2.mjs`](../../hotel-web-fe/salim-inn/scripts/cook-ktx2.mjs) with `compressZstdMip` (`zstd -19` + `node:zlib.zstdCompressSync` fallback), `supercompressionScheme = 2` container output, and `--repack-zstd` mode.
- Repacked all 73 BC7 (`27.88 MB -> 6.88 MB`) and 73 ASTC (`27.88 MB -> 6.75 MB`) cooked textures in `hotel-web-fe/public/salim-inn/cooked/` and stamped `ktx2.zstd = true` in `manifest.json`.
- Verified end-to-end decompression of all 73 BC7 & 73 ASTC textures against [`ktx2.test.ts`](../../hotel-web-fe/salim-inn/src/engine/webgpu/ktx2.test.ts) and live Chromium `parseKtx2Pack` + `parseKtx2Async` (`272.2 ms`, 0 errors).

### 2. Phase B — Wave 4 Core vs. PDF WASM Split & Guest Boot Trim
- Extracted interactive kernels (`pricing.rs`, `ledger.rs`, `timeline.rs`, `search.rs`, `image_prep.rs`, `csv_export.rs`) into a dedicated [`hotel-erp-core-wasm`](../../hotel-wasm/crates/hotel-erp-core-wasm/Cargo.toml) crate (`312,577 B` raw / `101,735 B` = `99.35 KiB` brotli), leaving [`hotel-erp-wasm`](../../hotel-wasm/crates/hotel-erp-wasm/Cargo.toml) as a PDF-only crate (`631.1 KiB` brotli).
- Updated [`scripts/build-wasm.sh`](../../scripts/build-wasm.sh) and [`scripts/check-wasm-mirror.sh`](../../scripts/check-wasm-mirror.sh) to build and validate **12 artifacts across 4 WASM packages** (`hotel-erp-wasm`, `hotel-erp-core-wasm`, `salim-splat-wasm`, `salim-ktx2-zstd-wasm`).
- Converted [`pdf.worker.ts`](../../hotel-web-fe/src/wasm/pdf.worker.ts) to dual-lazy dynamic imports (`ensureCoreWasm()` vs. `ensurePdfWasm()`), guaranteeing EXIF stripping, glare analysis, and CSV export never fetch `hotel_erp_wasm_bg.wasm`.
- Extracted [`publicHotelSettings.ts`](../../hotel-web-fe/src/utils/publicHotelSettings.ts) and converted [`useSeasonalThemeState.ts`](../../hotel-web-fe/src/hooks/useSeasonalThemeState.ts) admin mutations to dynamic `import('../api/admin.service')`, removing `useSettingsQueries` and `admin.service` from `dist/guest.html` preloads.

---

## Consequences

- **Cold-boot & transfer wins**: Salim Inn texture packs shrank by ~75% (`27.88 MB -> 6.88 MB` BC7 / `6.75 MB` ASTC), non-PDF ERP WASM loads dropped to `99.35 KiB` brotli (`0 B` PDF WASM fetched until PDF export), `dist/guest.html` loads `0` `.wasm` bytes and zero admin query modules, and `0` `jspdf` chunks exist.
- **Verification**: Rust workspace tests (`29 passed`), `tsc` across all 3 tsconfigs, `eslint --max-warnings=0`, full Vitest (`380` test files / `2,924` tests passed), `bun run build`, and live strict-CSP Chromium verification (`hasCoreBeforePdf: true`, `hasPdfBeforePdf: false`, `hasPdfAfterPdf: true`, `bc7PackCount: 73`) all passed with 0 errors or CSP violations.
