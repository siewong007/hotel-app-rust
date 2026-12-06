# ADR 019: Selective Rust-to-WebAssembly Migration for Client-Side Compute Workloads

> **Status:** Accepted (`2026-12-06`)  
> **Related Docs:** [ADR Index](decision-records.md) · [Architecture Overview](overview.md) · [WASM Build Script](../../scripts/build-wasm.sh) · [WASM Mirror Check](../../scripts/check-wasm-mirror.sh)

---

## 1. Context

Four browser-side workflows in `hotel-web-fe` and the public `salim-inn` landing experience carried heavy CPU, allocation, or numerical-consistency burdens in JavaScript:

1. **Client-side PDF exports (`audit.service.ts`, `NightAuditPage.tsx`, `paymentReceiptPdf.ts`):** `jsPDF` + `jspdf-autotable` ran synchronously on the UI thread, converting TrueType fonts into Base64 strings in JS heap memory and embedding the full `~19.9 MB` `NotoSansCJKsc-Regular.ttf` font whenever a Chinese (`zh` / `zh-TW`) export ran.
2. **Salim Inn 3D Gaussian Splat decoding (`salim-inn/src/engine/splat/`):** Decoding `salim-world.spz` (`120,000` splats) instantiated five intermediate typed arrays in `decodeSpzV2` followed by a second pass in `packSplatsForGpu`, duplicating memory traffic on the main thread before WebGPU buffer upload.
3. **Checkout & promotion monetary math (`chargesCalculation.ts`):** Frontend invoice previews and promotion calculators duplicated backend `rust_decimal` rounding rules in IEEE-754 `number` helpers (`money.ts`), risking rounding drift when tax splits or multi-night promotion residual allocation were adjusted.
4. **eKYC document upload prep (`EkycRegistrationPage.tsx`):** Selected ID and selfie photos were read via `FileReader.readAsDataURL`, stored as Base64 data URLs in React state, and decoded back to binary via `atob` + per-byte `charCodeAt` loops prior to upload, without stripping JPEG EXIF/GPS metadata or checking image focus client-side.

Meanwhile, **ADR 001** forbids creating a root Cargo workspace that couples the backend container context (`hotel-app-be/Dockerfile`) or frontend container context (`hotel-web-fe/Dockerfile`) to unrelated crates, and the public landing page must never download ERP PDF/pricing WASM code.

---

## 2. Decision

Create a standalone Cargo workspace under `hotel-wasm/` targeting `wasm32-unknown-unknown` with two strictly separated `cdylib` crates compiled via [`scripts/build-wasm.sh`](../../scripts/build-wasm.sh) (`wasm-pack --target web --release` + `wasm-opt -Oz`) and committed alongside their `.js`/`.d.ts` bindings (guarded by [`scripts/check-wasm-mirror.sh`](../../scripts/check-wasm-mirror.sh) and the CI `wasm` job):

1. **`hotel-wasm/crates/hotel-erp-wasm`** → `hotel-web-fe/src/wasm/pkg/` (ERP & eKYC features only):
   - **Off-thread PDF Web Worker (`src/wasm/pdf.worker.ts` + `src/wasm/pdfClient.ts`):** Uses `krilla 0.8.2` (`simple-text`, `raster-images`) + `skrifa 0.42.1` glyph-advance layout to render multi-page Audit Log reports, Night Audit reports, and JPEG/PNG/WebP/GIF Payment Receipt PDFs inside a dedicated module Web Worker. Fonts are registered once per worker session from raw `Uint8Array` bytes (`src/utils/pdfFont.ts`, importing only side-effect-free `src/i18n/locales.ts` so `window` is never referenced inside the worker). Latin locales load compact subsetted `Inter-Regular.ttf` / `Inter-Bold.ttf` (`47,600 B` / `47,744 B`); Chinese locales lazily fetch `NotoSansCJKsc-Regular.ttf` and rely on `krilla`'s automatic per-document glyph subsetting. `jspdf` and `jspdf-autotable` are removed from `hotel-web-fe/package.json`.
   - **Deterministic `rust_decimal` Pricing Bridge (`src/wasm/pricingClient.ts`):** Exposes `calculate_charges_json` and `calculate_promotion_pricing_json` using exact midpoint-away-from-zero decimal arithmetic and backward residual cent allocation. `CheckoutInvoiceModal.tsx` warms the module asynchronously on modal open (`preloadPricingWasm()`), `calculateChargesFromInputs` delegates synchronously once initialized, and falls back to the pure-TS implementation cleanly until ready.
   - **eKYC Binary Upload Pipeline & Privacy Checks (`src/features/ekyc/utils/ekycImagePrep.ts`):** Replaces Base64 `FileReader` / `atob` / `charCodeAt` handling with direct `File` + managed `URL.createObjectURL` previews (revoked on removal/unmount), lossless `strip_jpeg_exif` (drops `APP1` Exif/XMP, `COM`, and `Photoshop` markers while preserving `ICC_PROFILE` and scan entropy), and non-blocking 3x3 Laplacian variance blur feedback (`assess_luma_sharpness`).

2. **`hotel-wasm/crates/salim-splat-wasm`** → `hotel-web-fe/salim-inn/src/wasm/pkg/` (`wasm32` + `+simd128`):
   - Zero-dependency single-pass SPZ v2 decoder & 16-float (`64 B/splat`) GPU storage packer (`decode_and_pack_spz_v2`, `spz_v2_point_count`).
   - `salim-inn/src/engine/splat/spzWasm.ts` probes `WebAssembly.validate` for SIMD128 support and loads `salim_splat_wasm_bg.wasm?url` dynamically inside `SplatEngine.ts`, falling back transparently to `spzDecode.ts` in non-SIMD environments and reporting `spzBackend` / `spzDecodeMs` on `EngineStats`.

3. **Content Security Policy (`hotel-web-fe/nginx.conf`):**
   - Added `'wasm-unsafe-eval'` to `script-src` and `worker-src 'self'` across the server-level default header and all HTML document location blocks (`/index.html`, `/guest.html`, `/salim-inn/*.html`, `*.html`) without permitting JS `'unsafe-eval'`.
   - Explicit `?url` WASM imports (`*.wasm?url`) guarantee Vite emits hashed immutable `/assets/*.wasm` URLs usable inside both main chunks and module Web Workers.

---

## 3. Measured Production Bundle Sizes & Browser Verification (`2026-12-06`)

Measured on `hotel-web-fe/dist/assets/` built via `vite build` and verified in headless Chromium (`Playwright`) against both Vite dev server and `vite preview` enforcing the exact `nginx.conf` CSP:

| Artifact | Raw | Gzip (`-9`) | Brotli (`-11`) | Zstd |
| :--- | ---: | ---: | ---: | ---: |
| `hotel_erp_wasm_bg.wasm` | 2,225,892 B | 859,337 B | 655,163 B | 840,340 B |
| `salim_splat_wasm_bg.wasm` | 22,027 B | 10,251 B | 8,901 B | 10,514 B |
| `pdf.worker-*.js` | 5,769 B | — | — | — |
| `Inter-Regular-*.ttf` | 47,600 B | — | — | — |
| `Inter-Bold-*.ttf` | 47,744 B | — | — | — |
| `jspdf*` / `html2canvas*` chunks | 0 B (removed) | — | — | — |

- **PDF Worker in Chromium (`krilla`):**
  - English 20-row landscape table: `%PDF-`, `14,641 B` (`892.8 ms` cold WASM init + Inter fetch + render).
  - Simplified Chinese (`zh`) 20-row landscape table (`NotoSansCJKsc` subsetted from `19,940,780 B` TTF): `%PDF-`, **`14,631 B`** (`73.0 ms` in dev; **`9,341 B`** in production `dist/` worker under Nginx CSP with 0 console/CSP errors).
  - PNG image-to-PDF: `%PDF-`, `1,694 B` (`2.6 ms`).
- **Salim Inn 120,000-splat `salim-world.spz` (`1,112,436 B` gzip / `2,280,016 B` raw):**
  - `backend: 'wasm-simd'`, `coldWasmMs: 10.2 ms`, **`warmWasmMs: 2.8 ms`** vs **`9.9 ms` pure JS** (~3.5x faster), max F32 element delta across `1,920,000` floats `1.026e-5` (exact `expf`/`sqrtf` ULP variance; synthetic integer/rational tests within `1e-5`).
- **Rust `cargo audit` on `hotel-wasm`:** `0` vulnerabilities across 110 dependencies (`2` upstream `unmaintained` warnings on transitive `rustybuzz 0.20.1` and `ttf-parser 0.25.1` pulled in by `krilla 0.8.2`).

---

## 4. Consequences

- **Positive:** Off-thread CJK PDF exports shrink output files by `> 1,300x` (`~9–15 KiB` vs `~19.9 MB`) and remove `jsPDF` completely; Salim Inn visitors load only an `8.9 KiB` brotli SIMD decoder and decode `salim-world.spz` in `~2.8 ms`; eKYC avoids Base64 memory spikes and strips JPEG GPS/Exif before upload; backend/frontend Docker contexts stay isolated per ADR 001.
- **Negative / Trade-offs:** Editing crates under `hotel-wasm/` requires running `./scripts/build-wasm.sh` (`make wasm-build`) and committing regenerated `pkg/` bindings (enforced by CI `wasm` + `scripts/check-wasm-mirror.sh`). Upgrading `krilla` when `harfrust`/`read-fonts` replaces `rustybuzz` upstream will clear the two transitive `unmaintained` advisories.
