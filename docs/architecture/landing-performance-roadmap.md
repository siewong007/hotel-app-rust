# Landing Page (`salim-inn`) Performance & Architecture Roadmap

> Architectural blueprint for taking the Salim Inn 3D scroll-driven landing page ([`hotel-web-fe/salim-inn/`](../../hotel-web-fe/salim-inn/index.html)) from a heavy runtime asset compiler + post-processed WebGL2 pipeline to **10×–1,000× higher efficiency** without sacrificing visual quality.
>
> Baseline measurements in this document were captured on `2026-12-05` from production `dist/` and live Chromium (ANGLE Metal on Apple M4 Pro, `1280×800@2`).

---

## 1. Cost & Licensing Summary (\$0 Open-Source Stack)

**Every recommended option (Tiers 1, 2, 3, 4, and 5) incurs \$0 in software, API, or SaaS licensing fees.** All build tools, decoders, shaders, and browser runtime APIs are open source and self-hosted on the existing nginx + VPS/Cloudflare stack:

| Option | Tools / Runtimes Required | License / Monetary Charge | Notes |
|---|---|---|---:|
| **Tier 1** (Transport, Cache, 0-Hz Idle, Worker) | `nginx`, Brotli/Zstd, `sharp`/AVIF, native Web Workers, `OffscreenCanvas`, CSS Scroll-Driven Animations | **\$0** | Runs on existing origin & CDN config |
| **Tier 2** (Offline `.glb` + `KTX2` + Lightmaps) | Blender Cycles (GPL), `gltf-transform` / `meshoptimizer` (MIT), KTX-Software (Apache-2.0), Three.js / WebGL2 | **\$0** | Build happens once at CI/asset-cook time |
| **Tier 3 (Recommended)** (TS / Rust-WASM + WebGPU) | Native browser WebGPU (`WGSL`), TypeScript, Rust `wasm32-unknown-unknown` (`wasm-pack` / `wasm-opt`, MIT/Apache-2.0), PlayCanvas Engine v2 (MIT) | **\$0** | Avoid `Wonderland Engine` (commercial runtime royalty tiers — skipped) |
| **Tier 4** (3D Gaussian Splatting on WebGPU) | Blender Cycles + open-source `gsplat` / `nerfstudio` (Apache-2.0), `.spz` / `.sog` (MIT), custom WebGPU compute radix-sort rasterizer | **\$0** | Trained offline on owner hardware |
| **Tier 5** (Hybrid `WebCodecs` Film + Ch 6 WebGPU Room) | Blender Cycles (GPL), `FFmpeg` + `SVT-AV1` / `x265` (BSD/GPL), native browser `WebCodecs` `VideoDecoder` + tiny WebGPU Ch 6 stage | **\$0** | Only consider origin/CDN egress bandwidth (`~8–20 MB` video vs `~1–2 MB` `.glb`+`KTX2`; free under Cloudflare unmetered cache) |

---

## 2. Measured Baseline Bottlenecks (`2026-12-05`)

Inspection of production bundles ([`nginx.conf`](../../hotel-web-fe/nginx.conf)) and the live Three.js runtime revealed that over **90%** of startup and frame cost comes from compiling and shading static architecture inside every visitor's browser:

| Subsystem | Measured Baseline | Root Cause in Current Stack |
|---|---|---|
| **JS & Data Payload** | `2,041.5 kB` raw (`665.8 kB` gzip) for `film-*.js`; `71.5 kB` HTML | Monolithic runtime bundle: `three`, `postprocessing` (`654.7 kB`), `n8ao@2.1.0` (`291 kB` including unused neural-denoise shaders), [`site.json`](../../hotel-web-fe/salim-inn/src/data/site.json) (`562.4 kB` raw OSM JSON), `polygon-clipping`, `detect-gpu` (`712 kB` benchmark JSONs) |
| **Procedural Geometry (CPU)** | `652,138` triangles, `30.62 MB` raw buffers built in JS every cold load | Buildings, roads, far-field Sibu blocks, cars, trees, lobby, stair, and room props extruded & merged per visit (`shadow-casters`: `205,478` tris; `far-field`: `102,120`; `trees`: `86,812`; `interiors`: `65,408`) |
| **Procedural Textures (CPU + VRAM)** | `69 / 70` textures are runtime `<canvas>` textures → `101.34 MB` uncompressed RGBA VRAM | [`Ground.ts`](../../hotel-web-fe/salim-inn/src/world/Ground.ts) (`2048×2048` = `21.33 MB`), six `1024×1024` canvases (`32 MB`), CPU Sobel normal generation in [`lobbyMaterials.ts`](../../hotel-web-fe/salim-inn/src/interiors/lobbyMaterials.ts) and [`roomMaterials.ts`](../../hotel-web-fe/salim-inn/src/interiors/roomMaterials.ts), runtime `PMREMGenerator` |
| **Shader Programs** | `122` WebGLPrograms compiled per visit (`63` Standard + `21` Physical + `16` Shader + `6` Depth + post) | Static surfaces use lit PBR shaders compiled twice (0-light outdoor set & 6-light indoor set) via [`World.ts`](../../hotel-web-fe/salim-inn/src/world/World.ts) |
| **CPU Frame Loop (`tick`)** | `0.057 ms` (`rig.update` + `world.update`) | JS scene graph updates are already sub-millisecond |
| **GPU Frame Cost (`2×` DPR, M4 Pro)** | Scene draw = `0.98–5.22 ms`; Post-processing = **`25–39 ms`** (>90% of GPU frame time) | Legacy `Post.ts` (later replaced by [`CookedPost.ts`](../../hotel-web-fe/salim-inn/src/engine/webgl/CookedPost.ts) and removed): `N8AO` + `DepthMipAtlas` (`10–15 ms`), `DOF` (`7–10 ms`), `Bloom` (`4–9 ms`), `SMAA` + `Grade` (`~10 ms`); settled idle frames ([`FrameKey.ts`](../../hotel-web-fe/salim-inn/src/experience/FrameKey.ts)) still re-run the final pass at 60–120 Hz solely for grain |
| **HTTP Caching & Media Format** | `/salim-inn/posters/*` (`2.7 MB`), `/rooms/*`, `/gallery/*`, `/assets/benchmarks/*` served with `Cache-Control: no-cache, must-revalidate` | [`nginx.conf`](../../hotel-web-fe/nginx.conf#L108-L130) only grants `1y, immutable` to `^/assets/`; Ch 2–8 fallback posters lack WebP/AVIF variants; no static `.br`/`.zst` precompression |

### Core Architectural Insight

The experience has:
1. **A 1D camera rail** (`p ∈ [0, 1]`),
2. **98% static geometry and static lighting**, and
3. **Only four dynamic axes**: scroll position, atmospheric mood (weather / dusk / season), Chapter 6's 5-room configurator (`RoomBuilder`), and HTML overlays.

Eliminating runtime procedural baking and screen-space post hacks—replacing them with **offline baked lighting + GPU-compressed assets + demand-driven WebGPU / WebCodecs rendering**—delivers dramatically better image quality while cutting load, VRAM, active GPU time, and idle wattage by orders of magnitude.

---

## 3. Five Enhancement Tiers (10× → 1,000×)

### Tier 1 — Transport, Caching, Zero-Idle & Main-Thread Isolation (3×–10× Load, ∞× Idle, \$0)
*Keeps Three.js + WebGL2 with zero visual regressions.*

1. **Fix Static Caching & Precompression ([`nginx.conf`](../../hotel-web-fe/nginx.conf))**:
   - Serve `/salim-inn/(posters|rooms|gallery|share|assets)/` with `Cache-Control: public, max-age=31536000, immutable` (relying on the existing `?v=` URL revisions).
   - Emit build-time `.br` (Brotli-11) and `.zst` sidecars and serve via `ngx_brotli` / Caddy (~25–30% smaller than gzip on JS and JSON).
   - Transcode `posters/`, `rooms/`, and `gallery/` JPEGs (`2.7+ MB`) to **AVIF + WebP** inside `<picture>` tags (`~650–800 kB`), enable HTTP/3, and emit `103 Early Hints` for `ch1` AVIF.
2. **True 0-Hz Idle Rendering**:
   - Move subtle animated film grain out of `Post.renderSettled()` into a compositor-only CSS/SVG noise overlay (or stop grain animation when settled) in [`film.ts`](../../hotel-web-fe/salim-inn/src/film.ts) + legacy `Post.ts` (superseded by [`CookedPost.ts`](../../hotel-web-fe/salim-inn/src/engine/webgl/CookedPost.ts)).
   - Stop scheduling `requestAnimationFrame` once settled; wake immediately on `scroll`, `wheel`, `pointer`, `resize`, weather/season update, or configurator interaction (`120–480 ms/sec` idle GPU → **`0.00 ms/sec`**).
3. **`OffscreenCanvas` Worker + CSS Scroll-Driven UI**:
   - Move rendering into a dedicated Web Worker (`canvas.transferControlToOffscreen()`), and drive chapter copy transitions and scrims via **CSS Scroll-Driven Animations** (`animation-timeline: scroll()`) plus `content-visibility: auto` on below-the-fold HTML sections.

---

### Tier 2 — Offline Geometry, Texture, Environment & Lightmap Cooking (15×–50× Load & GPU, *Higher* Visual Quality, \$0)
*Preserves full real-time 3D meshes, dynamic weather/seasons, and full interactive Chapter 6 room morphing.*

1. **Offline Geometry Cooking (`site.json` + Builders → `.glb` + `EXT_meshopt_compression`)**:
   - Run architectural builders (`FarField`, `FarleyBlocks`, `SalimInnBuilding`, `Roads`, `Lobby`, `Corridor`, `cars`, `trees`) once in a build script to output quantized `.glb` chunks (`exterior.glb`, `interior.glb`, `rooms.glb`).
   - Removes [`site.json`](../../hotel-web-fe/salim-inn/src/data/site.json) (`562.4 kB`), `polygon-clipping`, and extrusion code from client JS.
   - `30.62 MB` raw buffers compress to **`~400–800 kB`** wire size and decode in **`~12–20 ms`** inside a Worker via WASM SIMD128 `meshopt_decoder`.
2. **Offline Texture & IBL Cooking (`69` `<canvas>` Textures → `KTX2` Basis Universal)**:
   - Bake all albedo/roughness/normal maps and static cubemap PMREMs at build time into GPU block-compressed `.ktx2` (`ETC1S` for color/roughness, `UASTC` for normals and reception mural) packed into 2–3 atlases.
   - Drops VRAM from **`101.34 MB` → `~12–16 MB`** (direct L1/L2 ASTC/BC7 sampling) and cuts canvas painting + PMREM CPU startup (`~1,050 ms`) to **`0 ms`**.
3. **Offline Path-Traced Lightmaps + Vertex AO (Highest ROI Real-Time 3D Win)**:
   - Bake multi-bounce sunlight/skylight GI, facade window glow, lobby downlights, and crevice AO into UV2 lightmap textures (`KTX2`) + vertex AO (Blender Cycles + `xatlas`).
   - Replaces real-time **`N8AO` (`10–15 ms`)** and the **`205,478`-tri directional shadow pass (`2048×2048`)** with real path-traced bounce lighting at **`0 ms`** per frame.
   - Collapses `122` compiled WebGLPrograms (including 0-light vs 6-light duplicates) down to **`~6–10`** static/dynamic uber-shaders (`< 25 ms` total compile).
   - Expected result: **`~1.5–3.5 ms` GPU per frame at native `2×` Retina** (locked 120 Hz on M4 / iPhone / midrange laptops).

---

### Tier 3 — Fundamental Language, Graphics API & Engine Shift (30×–150× Efficiency, \$0)

Moving from Three.js + WebGL2 to native **WebGPU (`WGSL`)** eliminates WebGL2→ANGLE validation overhead, enables compute post-passes, and records static draw calls once:

| Stack / Language | Est. Client JS/WASM (gzip) | Rendering & Execution Advantages | Trade-offs / Recommendation |
|---|---:|---|---|
| **Raw TypeScript + Native WebGPU (`WGSL`)** | **`~35–65 kB`** | **Top pick for pure real-time 3D.** Records static scene draw calls into a **`GPURenderBundle`** (**1 GPU submit, `< 0.01 ms` CPU**), runs single-pass compute **XeGTAO** (`~0.8 ms` vs N8AO `15 ms`) and **FidelityFX SPD Bloom** (`~0.3 ms` vs 16 passes), uses bindless storage-buffer materials, and persists WGSL→Metal pipelines across visits. | Pair with lightweight WebGL2 fallback or poster fallback on ~2–4% non-WebGPU browsers; highest bespoke engineering ownership. |
| **Rust (`wasm32` + `SIMD128`) + Direct WebGPU** | **`~90–180 kB`** | Zero-GC binary decoding (`.glb` Meshopt/KTX2/splats), BVH culling, and timeline math compiled from Rust via `wasm-bindgen` driving native `GPUDevice`. Matches backend Rust expertise cleanly. | **Do NOT use Bevy/Macroquad**: full ECS engine WASM payloads (`5–15 MB`) ruin landing LCP. Use Rust strictly as a thin zero-GC math/decoder kernel. |
| **Zig / C++ (Emscripten `-Oz` + `wasm-opt`) + WebGPU** | **`~50–100 kB`** | Smallest SIMD128 WASM kernel with `emdawnwebgpu` C-API parity. | Introduces a non-repo toolchain (C++/Zig) vs existing Rust + TS stack. |
| **PlayCanvas Engine v2 (WebGPU + WebGL2)** | **`~180–240 kB`** | Lean open-source (MIT) engine with built-in WebGPU, lightmaps, KTX2/Meshopt, and native 3DGS (`SOGS`). | Smaller migration lift than custom WGSL, larger payload than custom TS+WebGPU. |
| **Three.js `WebGPURenderer` + TSL** | **`~450–650 kB`** | Keeps existing Three.js scene/math while unlocking `GPURenderBundle` and compute nodes. | `three.webgpu.nodes.js` (`2.3 MB` raw) keeps JS parse & download heavy. |

---

### Tier 4 — 3D Gaussian Splatting (`.spz` / `.sog`) + Micro Ch 6 Room Stage (100×–300× GPU, Photorealistic, \$0)

- Render the entire Sibu city, Farley blocks, Salim Inn exterior, lobby, reception counter, and staircase offline in Blender Cycles or photogrammetry and convert to compressed **3D Gaussian Splats** (`.spz` / `.sog`, **`~3–8 MB`**).
- Render via a **`~40 kB` WebGPU compute radix-sort splat rasterizer**:
  - **1 shader program** (vs `122`), **0 real-time shadow maps, 0 N8AO passes, 0 bloom passes** (real path-traced GI and glass reflections live directly in spherical harmonics).
  - Full 6-DoF parallax supporting arbitrary aspect ratios (portrait & desktop) from a single asset at **`~0.8–2.5 ms/frame`**.
- Hand off seamlessly at Chapter 6 (`DOOR_OPEN`) to a micro **`< 150 kB` baked-lightmap WebGPU mesh room** so the 5-room [`RoomBuilder`](../../hotel-web-fe/salim-inn/src/interiors/RoomBuilder.ts) morph transitions remain 100% crisp and interactive.

---

### Tier 5 — True 1,000× Energy & GPU Ceiling: `WebCodecs` Path-Traced Film + Micro 3D Room (100×–500× Active GPU / 1,000×+ Session Power, \$0)

For maximum possible device reach (locked **120 Hz** at Retina clarity on budget phones and fanless laptops) and cinema-grade visuals:
1. **Chapters 1–5, stairs, and 7–8 (the 1D scroll rail)**:
   - Render offline in Blender Cycles at 4K 60fps (real GI, volumetric cloud deck, physically accurate glass reflections, real optical DOF).
   - Encode with `FFmpeg` / `SVT-AV1` into short-GOP seekable **AV1 / HEVC** chunks (`wide` + `tall`; ~400 kB for Chapter 1 so scrub playback starts in `< 100 ms`, remaining chapters fetched lazily ahead of scroll).
   - Decode on dedicated hardware ASIC silicon (Apple Media Engine, NVDEC, mobile DSP) via **`WebCodecs` `VideoDecoder`** → composite onto `<canvas>` with a single **`~0.08–0.35 ms`** WebGPU/WebGL2 pass applying live weather/dusk/night LUT grading plus GPU particles (rain, snow, fireworks).
2. **Chapter 6 (5-Room Configurator)**:
   - Cross-fade seamlessly into a tiny `< 150 kB` baked-lightmap WebGPU 3D room (`~15k` tris, ~4 draw calls, `< 0.4 ms/frame`) so switching between `STDQ`, `DLX`, `SUP`, `FR`, and `FS` stays live and interactive.
3. **Physics Result**:
   - Cold JS payload drops from `2,041.5 kB` → **`~60 kB` (`< 100 ms` TTI)**.
   - Active GPU cost drops from `20–44 ms` (`15–25 W`) → **`~0.1–0.35 ms`** (`< 0.5 W`), and **`0.00 ms`** at rest (**1,000×+ reduction** over a typical browsing session).

---

## 4. Decision Matrix

| Tier | Cold Start Speedup | Active GPU Speedup | Idle Compute / Power | Visual Quality | Flexibility (Weather / Free Cam) | Engineering Effort |
|---|---:|---:|---:|---|---|---|
| **Tier 1** (`nginx` + AVIF/Brotli + 0-Hz idle + Worker) | 2×–4× | 1×–1.5× | **∞× (`0 ms`)** | Identical | 100% dynamic | **1–2 days** |
| **Tier 2** (`.glb` Meshopt + `KTX2` + **Baked Lightmaps**) | **15×–30×** | **15×–25× (`~2 ms`)** | **∞×** | **Higher** (real GI) | 100% dynamic | **1–2 weeks** |
| **Tier 3** (Raw TS / Rust-WASM + **WebGPU `WGSL`**) | **30×–50×** | **30×–80× (`~0.5–1.5 ms`)** | **∞×** | **Higher** | 100% dynamic | **3–5 weeks** |
| **Tier 4** (**3D Gaussian Splatting** + WebGPU Ch 6 room) | **25×–40×** | **100×–200× (`~0.8 ms`)** | **∞×** | **Photorealistic** | Weather relighting limited | **2–4 weeks** |
| **Tier 5** (**`WebCodecs` Path-Traced Film** + WebGPU Ch 6 room) | **30×–40×** | **100×–500× (`~0.15 ms`)** | **∞× (1,000×+ avg)** | **Theatrical 4K Path-Traced** | Rail + weather LUT/FX + 3D Ch 6 room | **2–3 weeks** |

---

## 5. Compatibility & Invariants Checklist

Any tier implemented must preserve all landing-page contracts verified in CI and [overview.md](overview.md):
1. **Fallback & Progressive Enhancement**: Always retain the static JPEG/AVIF poster fallback (`?fallback=1` / WebGL2-absent / `prefers-reduced-motion: reduce`), plus a WebGL2 fallback path when adopting WebGPU (Tier 3/4).
2. **PVS / Scene Invariants**: While Three.js PVS remains in use (Tier 1/2), [`Visibility.ts`](../../hotel-web-fe/salim-inn/src/world/Visibility.ts) must keep `visibility.active === true` (`153-5bjbbt`) or regenerate `config/visibility.json` deterministically with static `.glb` roots.
3. **Functional Parity**: Preserve Chapter 1–8 timeline scrubbing, Chapter 5 Reception counter, Staircase, Chapter 6 5-room configurator (`STDQ`, `DLX`, `SUP`, `FR`, `FS`) + `"See the real room"` overlay, Sibu live weather + seasonal themes, 4-locale i18n (`en`, `ms`, `zh`, `zh-TW`), static SEO JSON-LD, and anonymous `/` routing.

---

## 6. Recommended Phased Execution & Target KPIs

- **Phase A (Immediate, Low-Risk — Tier 1)**: Fix `nginx.conf` caching headers + AVIF/Brotli assets + true 0-Hz idle rAF + Worker `OffscreenCanvas` → eliminates repeat network fetches and idle laptop/phone battery drain.
- **Phase B (High-ROI Real-Time 3D — Tier 2 → Tier 3)**: Offline `.glb` (Meshopt) + `KTX2` + Cycles baked lightmaps (`N8AO` & `205k` shadow pass removed), followed by a native **TypeScript + WebGPU (`WGSL`)** renderer with optional thin **Rust-WASM** SIMD128 binary decoders (keeping WebGL2/poster fallback).
- *Alternative fast-track for cinema visuals*: **Phase A → Tier 5** (`WebCodecs` rail film + micro baked-lightmap WebGPU Ch 6 room).

### Acceptance Targets
- **First 3D / Interactive Paint (`salim:first-frame`)**: `< 500 ms` on cached/warm visits, `< 1.5 s` cold on mid-tier mobile.
- **Interiors Ready (`salim:interior`)**: `< 250 ms` (Tier 2/3 pre-cooked chunks) or `0 ms` delay (Tier 5).
- **Client 3D JS/WASM Payload**: `< 150 kB` gzipped (down from `665.8 kB` gzipped / `2,041.5 kB` raw).
- **VRAM Footprint**: `< 25 MB` GPU memory (down from `131.9 MB` = `30.62 MB` geo + `101.34 MB` textures).
- **Frame Timing (`1280×800@2` & mobile Retina)**: `< 2.5 ms` GPU per frame during scroll (`≥ 120 FPS` headroom) and **`0.00 ms` GPU/CPU when settled at rest**.

---

## 7. Implemented Results (Measured — Tiers 1–3)

Track 2 (**Tiers 1 + 2 + 3**) has been implemented and verified against production builds and headless Chromium (`1440×900`, Apple M4 Pro Metal via ANGLE/Dawn):

### Architecture Implemented
- **Tier 1 (Transport, Media & 0-Hz Idle)**: Immutable 1-year `Cache-Control` for `/salim-inn/*` ([`nginx.conf`](../../hotel-web-fe/nginx.conf)), Vite build-time `.gz` sidecars ([`vite.config.ts`](../../hotel-web-fe/vite.config.ts)), AVIF + WebP poster/room/gallery transcoding via `transcode-media.mjs` (25 JPEGs: `3,522.2 kB` JPEG → `981.8 kB` AVIF), CSS `content-visibility: auto`, and true **0-Hz settled idle** via [`DemandLoop`](../../hotel-web-fe/salim-inn/src/experience/DemandLoop.ts) and [`FrameKey`](../../hotel-web-fe/salim-inn/src/experience/FrameKey.ts).
- **Tier 2 (Offline `SSCN` Cooking + Lean WebGL2 Fallback)**: Offline scene cooker ([`cookEntry.ts`](../../hotel-web-fe/salim-inn/src/cooked/cookEntry.ts)) baking quantized binary geometry, vertex AO / sun visibility, ground shadow maps, PVS spans, and `73` WebP textures with zero runtime `N8AO`, `ShadowCasters`, `site.json`, or `polygon-clipping`, rendered by [`WebGlEngine`](../../hotel-web-fe/salim-inn/src/engine/webgl/WebGlEngine.ts) + [`CookedPost`](../../hotel-web-fe/salim-inn/src/engine/webgl/CookedPost.ts).
- **Tier 3 (Native TypeScript + WebGPU `WGSL` Primary)**: Zero-Three.js native WebGPU renderer ([`WebGpuDevice`](../../hotel-web-fe/salim-inn/src/engine/webgpu/WebGpuDevice.ts), [`WebGpuEngine`](../../hotel-web-fe/salim-inn/src/engine/webgpu/WebGpuEngine.ts), and modular `.wgsl` shaders) using cached `GPURenderBundle` static batches, 4× MSAA `rgba16float` + `depth32float`, 5-level compute Bloom, single-pass AgX Composite, hardware `timestamp-query`, and clean fallback routing in [`film.ts`](../../hotel-web-fe/salim-inn/src/film.ts) → `WebGlEngine` → [`Fallback.ts`](../../hotel-web-fe/salim-inn/src/ui/Fallback.ts).

### Verified Production Bundle & Cooked Assets
- **Default WebGPU JS Path** (zero `three`, zero `site.json`, zero `n8ao`, zero `polygon-clipping`):
  - `salimInn-*.js` (entry): `57.46 kB` raw (`19.86 kB` gzip)
  - `film-*.js` (timeline/UI controller): `96.26 kB` raw (`34.47 kB` gzip)
  - `WebGpuEngine-*.js` (WGSL engine + shaders): `97.20 kB` raw (`29.15 kB` gzip)
  - `RoomController-*.js` + helpers (`preload-helper`, `rolldown-runtime`, `html`): `13.17 kB` raw
  - **Total WebGPU 3D path**: **`264.09 kB` raw / `88.86 kB` gzipped** (`film` + `WebGpuEngine` = `193.46 kB` raw / `63.62 kB` gzipped, down **86.7%** gzipped / **87.1%** raw from `2,041.5 kB` raw / `665.8 kB` gzip baseline).
- **Lazy WebGL2 Fallback Engine**: `WebGlEngine-*.js` = `731.99 kB` raw (`180.03 kB` gzip), loaded dynamically only when WebGPU is unavailable or disabled (`?engine=webgl`).
- **Cooked `SSCN` Chunks** (`public/salim-inn/cooked/` + `.gz` sidecars):
  - `exterior.bin`: `8,737.6 kB` raw (`2,001.3 kB` gzip)
  - `interior.bin`: `2,083.2 kB` raw (`511.5 kB` gzip)
  - `rooms.bin`: `6,542.9 kB` raw (`1,222.2 kB` gzip)
  - `manifest.json`: `131.2 kB` raw (`14.1 kB` gzip)
  - `textures/`: `73` WebP textures (`1,247.61 kB` total)

### Verified Runtime & Test Gate Metrics
- **WebGPU Primary (`verify_m3.mjs`)**: `0` console/page errors, `threeFetched: []` (verified zero Three.js requests on load), `12` shader programs (vs `122` baseline), `73` textures, `0.029 ms` CPU command encoding (`3.15 ms` full queue-synchronized GPU wall time), and verified **0-Hz idle** (`settledDiff === 0`, `idle === true`) in both Reception and Chapter 6 Room.
- **WebGL2 Fallback (`?engine=webgl`)**: `0` errors, `0.62 ms` frame bench, and verified **0-Hz idle** (`diff === 0`, `idle === true`).
- **Static AVIF Fallback (`?fallback=1`)**: `0` errors, `.is-fallback` active with `.avif` poster (`/salim-inn/posters/ch1-wide.avif?v=1`) and AVIF room photos (`/salim-inn/rooms/superior-twin.avif` via `#fb-tab-SUP`).
- **Static & Unit Suites**: `bun run build`, `tsc --noEmit -p salim-inn/tsconfig.json`, `eslint salim-inn --quiet`, and `vitest run salim-inn` (`24` files, `178` tests passed).

---

## 8. Implemented Results (Measured — Phases 1–4 Cascade)

All four next-generation performance phases have been implemented and verified in headless Chromium (`1280×720` / `1440×900`, Apple M4 Pro Metal via ANGLE/Dawn) and `bun run build`:

### Architecture Implemented
- **Milestone A — `SSCN` Optimization & Zero-WASM Native `KTX2` (`BC7` + `ASTC 4×4`)**:
  - Offline vertex welding, quantized bounding spheres, shared-geometry deduplication (`FLAG_SHARED_GEO`), and offline `meshoptimizer@1.3.0` LOD1 simplification (`FLAG_LOD1`, `'LockBorder'`) in [`optimize.ts`](../../hotel-web-fe/salim-inn/src/cooked/optimize.ts), [`lodOptimize.ts`](../../hotel-web-fe/salim-inn/src/cooked/lodOptimize.ts), [`encode.ts`](../../hotel-web-fe/salim-inn/src/cooked/encode.ts), and [`decode.ts`](../../hotel-web-fe/salim-inn/src/cooked/decode.ts) (zero runtime `meshoptimizer` dependency).
  - Offline [`cook-ktx2.mjs`](../../hotel-web-fe/salim-inn/scripts/cook-ktx2.mjs) using `basis_universal` (`2.50.0`) to bake all `73` scene textures into KTX2 v2 (`BC7` for desktop, `ASTC 4×4` for mobile), decoded directly into VRAM by [`ktx2.ts`](../../hotel-web-fe/salim-inn/src/engine/webgpu/ktx2.ts) with zero browser WASM transcoder.
  - Build-time `.gz` (level 9), `.br` (Brotli q11), and `.zst` precompression sidecars in [`vite.config.ts`](../../hotel-web-fe/vite.config.ts) paired with responsive AVIF `Link` Early Hints and immutable headers in [`nginx.conf`](../../hotel-web-fe/nginx.conf).
- **Milestone B — Tier 3.5 GPU-Driven `OffscreenCanvas` Worker WebGPU**:
  - `20`-byte packed GPU vertices, GPU compute 6-plane frustum culling + projected-radius LOD1 selection ([`cull.wgsl`](../../hotel-web-fe/salim-inn/src/engine/webgpu/shaders/cull.wgsl)) writing `drawIndexedIndirect` arguments executed via cached static `GPURenderBundle`s, single-sample `rg11b10ufloat` HDR + FXAA 3.11 edge blend ([`composite.wgsl`](../../hotel-web-fe/salim-inn/src/engine/webgpu/shaders/composite.wgsl)), and `OffscreenCanvas` Worker isolation ([`webgpu.worker.ts`](../../hotel-web-fe/salim-inn/src/engine/webgpu/webgpu.worker.ts), [`WebGpuWorkerEngine.ts`](../../hotel-web-fe/salim-inn/src/engine/webgpu/WebGpuWorkerEngine.ts)).
  - Main-thread fallback routing in [`film.ts`](../../hotel-web-fe/salim-inn/src/film.ts) clones the `<canvas>` if `transferControlToOffscreen()` fails before falling back to main-thread `WebGpuEngine` -> `WebGlEngine` -> static AVIF posters.
- **Milestone C — Stage 4 CSS Scroll-Driven Compositor Layer**:
  - Responsive AVIF hero `<link rel="preload">` tags and `<div class="scroll-rail">` in [`index.html`](../../hotel-web-fe/salim-inn/index.html) paired with compositor-only `@supports (animation-timeline: scroll())` progress (`scroll(root block)`) and reduced-motion guards in [`main.css`](../../hotel-web-fe/salim-inn/src/styles/main.css).
- **Milestone D — Tier 5 `WebCodecs` Hardware-ASIC Cinema Rail + Ch 6 Embedded 3D Room (`?engine=cinema`, auto on `low` tier)**:
  - Offline [`bake-cinema.mjs`](../../hotel-web-fe/salim-inn/scripts/bake-cinema.mjs) encodes 3 GOP-8 H.264 Main (`avc1.4D401F`) `SCIN` rail segments (`seg-0`: 60 frames, `seg-1`: 72 frames, `seg-2`: 24 frames).
  - [`CinemaDecoder.ts`](../../hotel-web-fe/salim-inn/src/engine/cinema/CinemaDecoder.ts), [`cinema.wgsl`](../../hotel-web-fe/salim-inn/src/engine/cinema/cinema.wgsl), and [`CinemaEngine.ts`](../../hotel-web-fe/salim-inn/src/engine/cinema/CinemaEngine.ts) decode on ASIC hardware and composite in 1 draw call, seamlessly handing off across Chapter 6 to a lazy-loaded `roomOnly` `WebGpuEngine` sharing the same `WebGpuDevice`.
- **Milestone E — Tier 4 WebGPU Compute Radix-Sort 3D Gaussian Splatting (`?engine=splat`)**:
  - Offline [`bake-splats.mjs`](../../hotel-web-fe/salim-inn/scripts/bake-splats.mjs) packs `120,000` zone-balanced surface Gaussians into Niantic `.spz` v2 (`1,086.4 KiB`).
  - Zero-dependency `.spz` v2 decoder ([`spzDecode.ts`](../../hotel-web-fe/salim-inn/src/engine/splat/spzDecode.ts)) + 2-pass 8-bit WebGPU compute radix sort ([`splatSort.wgsl`](../../hotel-web-fe/salim-inn/src/engine/splat/splatSort.wgsl)) + instanced Gaussian rasterizer ([`splatRender.wgsl`](../../hotel-web-fe/salim-inn/src/engine/splat/splatRender.wgsl)) + [`SplatEngine.ts`](../../hotel-web-fe/salim-inn/src/engine/splat/SplatEngine.ts) with embedded Ch 6 3D room handoff.

### Measured Production Artifacts & Precompression (`hotel-web-fe/dist/`)
Binary sizes measured in KiB (`1,024 B`):

| Artifact / Chunk | Raw (`KiB`) | Gzip (`KiB`) | Brotli q11 (`KiB`) | Zstd (`KiB`) | Notes |
|---|---:|---:|---:|---:|---|
| `salimInn-*.js` | `56.11` | `19.40` | `17.12` | `20.28` | Landing HTML/UI entry (`0` `three` leaks) |
| `salimInn-*.css` | `49.72` | `11.15` | `9.88` | `12.57` | Includes Stage 4 scroll-rail |
| `film-*.js` | `95.57` | `33.99` | `30.05` | `35.58` | Timeline, chapters, calibration, routing |
| `WebGpuWorkerEngine-*.js` | `9.11` | `3.17` | `2.87` | `3.29` | Main-thread Worker proxy (`?debug=1`) |
| `webgpu.worker-*.js` | `148.40` | `46.98` | `40.30` | `48.30` | Dedicated `OffscreenCanvas` WebGPU bundle |
| `WebGpuEngine-*.js` | `100.64` | `30.13` | `26.76` | `32.46` | Main-thread WebGPU & lazy Ch 6 room |
| `CinemaEngine-*.js` | `20.97` | `7.01` | `6.35` | `7.42` | Tier 5 `WebCodecs` + compositing shader |
| `SplatEngine-*.js` | `28.12` | `8.26` | `7.51` | `8.76` | Tier 4 `.spz` v2 + compute radix sort |
| `WebGlEngine-*.js` | `714.87` | `175.85` | `145.63` | `185.63` | Lazy WebGL2 fallback only (`?engine=webgl`) |
| `cooked/exterior.bin` | `6,885.8` | `2,296.2` | `1,396.4` | `2,413.6` | Welded + LOD1 (`319,919` unique verts) |
| `cooked/interior.bin` | `2,189.2` | `655.9` | `444.6` | `796.6` | `19` shared geometries |
| `cooked/rooms.bin` | `2,449.6` | `1,028.6` | `565.7` | `1,222.5` | `24` shared geometries (`71.1%` vertex cut) |
| `cooked/textures-bc7/` (`73`) | `28,546.2` | `7,752.9` | `6,405.8` | `7,798.8` | `27.86 MiB` GPU VRAM (`~112 MiB` RGBA8 prior) |
| `cooked/textures-astc/` (`73`) | `28,546.2` | `7,596.0` | `6,336.8` | `7,790.3` | Mobile native `ASTC 4×4` VRAM path |
| `cinema/` (`seg-0..2` + JSON) | `11,177.8` | — | — | — | `seg-0` `6,266.9 kB`, `seg-1` `3,735.9 kB`, `seg-2` `1,174.4 kB` |
| `splats/salim-world.spz` + JSON | `1,086.5` | — | — | — | `120,000` Gaussians (`.spz` v2 gzipped) |

### Verified Runtime & Test Gates Across Engines
- **Tier 3.5 Worker & Main WebGPU**: `0` console/page errors, `0` WebGPU validation warnings, `threeFetched: []`, `73` `.ktx2` textures loaded (`0` `.webp` scene textures), `wallBench(24)` `cpuMs: 0.012 ms`, `gpuWallMs: 4.04 ms` (Worker) / `2.90 ms` (Main).
- **Stage 4 Fallback (`?fallback=1`)**: `0` errors, `.scroll-rail` driven natively via `animationTimeline: scroll(root)` (`scaleX(0)` -> `scaleX(0.504)` at 50%), AVIF preloads & fallback `1440px` posters verified.
- **Tier 5 Cinema (`?engine=cinema`)**: `0` errors, `0` warnings, `threeFetched: []`, `1` draw call (`2` tris), `gpuMs: 0.121 ms` (`0.004 ms` CPU, `0.896 ms` wall bench), verified `0`-Hz sleep (`sleeps: 1`), Ch 6 embedded 3D room handoff (`61` calls, `25,800` tris) + `STDQ`->`SUP` switching.
- **Tier 4 3DGS (`?engine=splat`)**: `0` errors, `0` warnings, `threeFetched: []`, `2` draw calls (`240,000` tris / `120,000` splats), `gpuMs: 1.36 ms` (`0.008 ms` CPU, `7.51 ms` wall bench), Ch 6 embedded 3D room handoff (`61` calls, `25,800` tris).
- **Static & Unit Suites**: `tsc --noEmit -p salim-inn/tsconfig.json`, `eslint salim-inn --quiet`, `bun run build`, `vitest run salim-inn` (`26` files, `182` tests passed), and `python3 scripts/check-doc-links.py` (exit `0`).

## 9. Implemented Results — Option 2 (Tier 6 + Tier 3.9 Mega-Atlas Sweep)

Following the initial WebGPU / Cinema / 3DGS milestones (§8), Option 2 adds six cross-tier upgrades across startup payload, zero-JS CSS scroll playback, zero-copy VP9 decoding, `KTXP` texture packing + single-pass SPD bloom, and GPU-indirect 3D Gaussian Splat compaction:

### Milestone 1 — Font Subsetting, Zero-Network Hardware Probe, Service Worker & Speculation Rules
- **Font subsetting** (`hotel-web-fe/salim-inn/scripts/subset-fonts.mjs` via `pyftsubset`): subsets Cormorant Garamond + Inter (400/500/600/700) to the exact landing character set (`205` codepoints across `5` `.woff2` faces) in `hotel-web-fe/public/salim-inn/fonts/` totaling **`72.20 KiB` (`73,932 B`)** (`cormorant-garamond-wght.woff2` `24.68 KiB`, `inter-400.woff2` `11.66 KiB`, `inter-500.woff2` `11.94 KiB`, `inter-600.woff2` `11.96 KiB`, `inter-700.woff2` `11.96 KiB`), replacing `@fontsource` imports in `src/styles/main.css` and preloading hero faces in `index.html`.
- **Zero-network GPU probe** (`src/experience/Quality.ts`): removes `detect-gpu` (and its remote benchmark fetches) in favor of an in-process `navigator.gpu.requestAdapter()` + WebGL2 fallback hardware probe (`?quality=` override preserved). Note: `detect-gpu` remains listed as an unused package entry in `package.json`, with **`0` matches** shipped across every `dist/` landing chunk.
- **Service Worker & Speculation Rules**: adds `public/salim-inn/sw.js` (`1.47 KiB` raw / `557 B` `.br`) for cache-first immutable assets + network-first HTML navigation, and `public/salim-inn/speculation.json` (`134 B`, prerendering `/salim-inn/` and `/booking` at `moderate` eagerness). `hotel-web-fe/nginx.conf` emits `Speculation-Rules: "/salim-inn/speculation.json"`, serves `/salim-inn/speculation.json` with `default_type application/speculationrules+json`, and includes `fonts/` and `.pack` in the 1-year immutable location block.

### Milestone 2 — Tier 6 Pure-CSS Compositor Scroll Film (`?engine=css` / `Save-Data` / `2G`)
- `src/ui/Tier6Compositor.ts` (`3.74 KiB` raw / `1.54 KiB` `.br`) renders 8 `.t6-frame--{1..8}` AVIF/WebP layers driven natively by `@supports (animation-timeline: scroll())` compositor crossfades (`t6-s1..t6-s8` in `src/styles/main.css`), `IntersectionObserver` chapter dots, and interactive Ch 6 room picker (`#t6-tab-*`).
- Verified in Playwright (`?engine=css`): `0` console/page errors, `0` WebGPU validation warnings, `backend: 'css'`, `ticks: 0` at start and end of scroll, `gpuAssetsFetched: []`, `threeFetched: []`, `benchmarkFetched: []`, `selectedSup: "true"`.

### Milestone 3 — Tier 5 Cinema Upgrade (VP9 + Zero-Copy `importExternalTexture()`)
- `scripts/bake-cinema.mjs` re-encodes the `SCIN` segments using `libvpx-vp9` (`vp09.00.31.08`, `-deadline good -cpu-used 2 -crf 34`) -> IVF -> `SCIN` (`seg-0.scin` `6.32 MiB` / `60` frames, `seg-1.scin` `3.55 MiB` / `72` frames, `seg-2.scin` `1.19 MiB` / `24` frames).
- `src/engine/cinema/CinemaEngine.ts` + `cinemaExternal.wgsl` bind live `VideoFrame` instances via zero-copy `GPUDevice.importExternalTexture()` (with `copyExternalImageToTexture` fallback).
- Verified in Playwright (`?engine=cinema`): `0` errors, `0` warnings, zero-copy active at `0.00` and `0.48` scroll (`zc0: true`, `zc48: true`), `benchWall` `cpuMs: 0.017 ms`, `gpuWallMs: 1.60 ms`, `gpuMs: 0.215 ms`, Ch 6 embedded room handoff (`61` calls, `25,800` tris).

### Milestone 4 — Tier 3.9 WebGPU (`KTXP` Mega-Pack, Single-Pass SPD Bloom, Zero-Clone Worker)
- **`KTXP` Mega-Pack** (`scripts/cook-ktx2.mjs`, `src/engine/webgpu/ktx2.ts`): packs all `73` cooked textures (`27.86 MiB` VRAM) into one HTTP request per GPU format (`textures-bc7.pack` `27.88 MiB` raw / `7.57 MiB` `.gz` / `6.17 MiB` `.br` / `7.59 MiB` `.zst`; `textures-astc.pack` `27.88 MiB` raw / `7.42 MiB` `.gz` / `6.11 MiB` `.br` / `7.58 MiB` `.zst`).
- **Single-pass 5-mip SPD bloom** (`shaders/bloom.wgsl` `csBloomSpd`, `WebGpuDevice.ts`, `WebGpuEngine.ts`): requests `maxStorageTexturesPerShaderStage >= 5` when supported by the adapter (falling back to the 5-dispatch downsample chain when the adapter limit is `4`), reducing bloom downsample dispatch overhead to 1 compute pass on capable Metal/WebGPU adapters.
- **Zero-clone worker transport** (`webgpu.worker.ts`, `WebGpuWorkerEngine.ts`): streams a flat `Float32Array(18)` (`72 B`) per frame instead of cloning nested camera/state objects, paired with sorted `recordStaticBundles()` in `WebGpuEngine.ts`.
- Verified in Playwright Worker WebGPU: `0` errors, `0` warnings, `packFetched: ["textures-bc7.pack"]`, `individualKtx2Count: 0`, all `5` subset `.woff2` faces fetched, `threeFetched: []`, `benchmarkFetched: []`, `benchWall` `cpuMs: 0.033 ms`, `gpuWallMs: 2.98 ms`.

### Milestone 5 — Tier 4 3DGS Indirect Frustum Compaction & View-Delta Sort Skip
- `shaders/splatSort.wgsl` + `src/engine/splat/SplatEngine.ts`: adds atomic frustum compaction in `csProject`, `DynamicSortState` + `csBuildIndirect` + `dispatchWorkgroupsIndirect` for `csHistogram`/`csScatter`, `drawIndirect` (`enc.clearBuffer` for zeroing indirect counters), and view-delta sort skipping (`forceSort=true` preserved for `bench`/`benchWall`).
- Verified in Playwright (`?engine=splat`): `0` errors, `0` warnings, `spzFetched: ["salim-world.spz"]` (`1.06 MiB`), `calibration: "high@1.00 4.8 ms"`, `benchWall` `cpuMs: 0.008 ms`, `gpuWallMs: 7.59 ms`, `gpuMs: 4.17 ms`, Ch 6 embedded room handoff (`61` calls, `25,800` tris).

### Milestone 6 — Production Build, `dist/` Size/Leak Audit & Verification Gates
- **Production chunk sizes (`hotel-web-fe/dist/assets/`)**:
  - `salimInn-*.js` (`56.32 KiB` raw / `19.47 KiB` `.gz` / `17.23 KiB` `.br` / `20.36 KiB` `.zst`) + `salimInn-*.css` (`50.73 KiB` raw / `11.06 KiB` `.gz` / `9.76 KiB` `.br`)
  - `Tier6Compositor-*.js` (`3.74 KiB` raw / `1.54 KiB` `.br`)
  - `film-*.js` (`81.79 KiB` raw / `27.87 KiB` `.gz` / `24.73 KiB` `.br`)
  - `CinemaEngine-*.js` (`26.00 KiB` raw / `6.69 KiB` `.br`)
  - `SplatEngine-*.js` (`31.65 KiB` raw / `8.22 KiB` `.br`)
  - `WebGpuWorkerEngine-*.js` (`9.43 KiB` raw / `2.98 KiB` `.br`)
  - `webgpu.worker-*.js` (`155.95 KiB` raw / `41.70 KiB` `.br`)
  - `WebGpuEngine-*.js` (`107.65 KiB` raw / `28.08 KiB` `.br`)
  - `WebGlEngine-*.js` (legacy WebGL fallback only: `716.03 KiB` raw / `145.84 KiB` `.br`)
- **Leak scan across all 8 non-WebGL landing chunks** (`CinemaEngine`, `SplatEngine`, `Tier6Compositor`, `WebGpuEngine`, `WebGpuWorkerEngine`, `film`, `salimInn`, `webgpu.worker`): `0` matches for `detect-gpu`, `benchmarks`, `unpkg.com`, `site.json`, or `meshoptimizer`; the `6` substring occurrences of `"three"` inside `salimInn-*.js` are prose/evidence strings (`at least three days`, `salim-inn-threejs-v16-three-shop-corrected/...`), with `0` Three.js runtime code in any non-WebGL chunk.
- **Verification**: `bun run build` (exit `0`), `tsc --noEmit -p salim-inn/tsconfig.json`, `eslint salim-inn --quiet`, `vitest run salim-inn` (`26` files, `185` tests passed), and `python3 scripts/check-doc-links.py` (exit `0`).
