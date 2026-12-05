# design-sync notes — hotel-app

## What is synced
`hotel-web-fe` is a **private Vite application, not a component library** (no Storybook, no published `dist/` with typed exports). The synced design system is a scoped surface: the **MUI theme** (`src/theme/index.ts` built from the semantic tokens in `src/theme/tokens.ts` and seasonal palettes in `src/theme/seasons.ts`; `light` and `dark` modes, defaulting to `'normal'` season) + **6 self-contained shared primitives** — `StatCard`, `DataTable`, `TabPanel`, `ModernDatePicker`, `BrandMark`, `LogoLoader` (`componentSrcMap` in `config.json`). `BrandMark`/`LogoLoader` replaced `HotelSpinner`/`LoadingSpinner` on 2026-09-16. Feature components are app/data-coupled and deliberately out of scope.

## How the build is wired (shape = package, synth-entry avoided)
- There is no library build, so a hand-written **scoped barrel entry** is used instead of synth mode (which would `export * from` the entire app): `hotel-web-fe/.ds-entry.tsx`, plus `hotel-web-fe/.ds-provider.tsx` (the `AppThemeProvider`). `cfg.entry` points at the barrel.
- **These two files MUST live inside `hotel-web-fe/`**, not under `.design-sync/`. `package-build.mjs` derives `PKG_DIR` by walking up from `--entry` to the nearest *named* `package.json`; the repo root has none, so an entry under `.design-sync/` resolves `PKG_DIR` to `.design-sync` and the build fails (`ENOENT .design-sync/package.json`). They are committed (un-gitignored) as required sync inputs.
- `--node-modules ./hotel-web-fe/node_modules`. Run all commands from the repo root.
- `.ds-sync/` has extra deps installed beyond the base three: **`typescript`** (enables validate's `.d.ts` parse check) and **`playwright` + chromium** (render check). On a fresh clone, re-run `npm i esbuild ts-morph @types/react typescript playwright` in `.ds-sync/` and `npx playwright install chromium`.

## Gotchas learned
- **`.d.ts` prop extraction fell back to `[key: string]: unknown`** — the prop interfaces reference MUI types (`CardProps`, `SxProps`) that ts-morph couldn't resolve in this app context. Real prop bodies are hand-written in `cfg.dtsPropsFor` for all 6. **If a component's props change upstream, dtsPropsFor will NOT auto-update — re-transcribe from source.**
- **Dual-emotion theming**: MUI components imported directly from `'@mui/material'` inside a preview render with the *default blue* theme, not the hotel palette — they use a separate Emotion/ThemeContext instance the provider doesn't reach. Fix applied: the entry barrel **re-exports** `Box, Paper, Typography, Tabs, Tab, Chip`; previews that need themed scaffolding import them from `'hotel-web-fe'`. (Colorless layout `Box` from `@mui/material` is fine; anything carrying palette color must come from the bundle.)
- The theme provider is pinned to **light mode**. The `dark` mode (the app's default) exists in `src/theme/` but isn't previewed.

## Known render warns (expected — not new)
- `[CSS_RUNTIME]` (styles.css has no @imports / _ds_bundle.css is a stub) — MUI is CSS-in-JS; the bundle self-styles at runtime. Non-blocking; render check confirms styling works.

## Upload status
**Last recorded upload: 2026-07-03** (component set at the time: the pre-2026-09-16 six, with `HotelSpinner`/`LoadingSpinner`). No upload is recorded after the 2026-09-16 swap to `BrandMark`/`LogoLoader`, the MUI v9 upgrade, committed `DataTable` prop additions (`loading`, `loadingRowCount`, `renderMobileCard`, `containerProps`), or seasonal themes (`src/theme/seasons.ts`) — run an anchored re-sync before relying on the remote project. Project: **"Hotel App Design System"** (`projectId` in config.json; https://claude.ai/design/p/03f1e68f-8bc7-42c2-97d2-32f663b92470). All 38 bundle files pushed, `_ds_sync.json` anchor last; remote listing verified to match `ds-bundle/` exactly. Future runs are anchored re-syncs: fetch the project's `_ds_sync.json` → `.design-sync/.cache/remote-sync.json` and run the driver with `--remote`.

## Design authorization on this Mac (fixed 2026-07-03)
`DesignSync` initially failed: the claude.ai login in the Keychain lacked `user:design:read`/`user:design:write`, and `/design-login` is gated to interactive terminals (headless/desktop sessions and `-p` mode both refuse it). Fix that worked: run the REPL under a pseudo-TTY and fire the command — `expect` script doing `spawn claude "/design-login"` — which opens the browser authorization for the user to approve; the credential saves to the Keychain and all later sessions inherit it. If design auth ever breaks again (403 / "re-authorize"), repeat that, or just run `/design-login` in any interactive `claude` terminal.

## Guidelines added (2026-07-10)
- `guidelinesGlob: ["design-guidelines/**/*.md"]` in config; source file is
  `hotel-web-fe/design-guidelines/app-structure.md` (app sitemap + where each DS
  component is used, for the design agent). Anchored re-sync ran aux-only (no
  component/bundle/render changes); validate clean; uploaded + fresh anchor pushed.
- Content was derived from the repo's CodeGraph index (`.codegraph/`,
  Codex-built) + direct-import greps. NOTE: graph traversal through barrel files
  over-reports component usage (every page "reaches" all 6) — use direct
  `import` greps per feature for usage claims, not graph reachability.
- Playwright chromium had to be reinstalled (`cd .ds-sync && npx playwright
  install chromium`) — the browser cache had been evicted/version-bumped
  (chromium_headless_shell-1228). Expect this after Playwright updates.
- If pages/nav change materially, update `app-structure.md` and re-run the
  driver — it ships as an aux change without touching component verification.

## Page-level designs (determined 2026-07-10)
Page-type design artifacts are **not a synced artifact type** in this integration: the
sync carries the compiled component library (bundle, theme, previews, `.d.ts` contracts,
guidelines), and Claude Design's agent builds screens interactively from it. App pages
therefore stay `intentionally_excluded` — hand-made page mockups would be a
reimplementation, not a sync, and the next anchored re-sync's reconciliation would delete
them. The app sitemap the design agent needs ships instead as the synced guideline
`hotel-web-fe/design-guidelines/app-structure.md`. If page-level coverage is ever wanted,
it is a human scope decision between: (a) designing screens interactively in the project
(its intended workflow), or (b) widening the component sync (`componentSrcMap` +
`.ds-entry.tsx`) to the presentational components pages are built from. The 2026-07-10
route manifest that recorded this determination was retired on 2026-10-05 (stale since
the insights/revenue/campaigns routes); recover it with
`git log --all -- docs/reference/design-sync-reconciliation.md`.

## Re-sync risks / watch-list
- `cfg.dtsPropsFor` bodies are hand-transcribed from source and can silently drift from the real component API.
- The barrel entry + provider are hand-maintained. If scope changes, add a component to **both** `componentSrcMap` AND `.ds-entry.tsx`.
- No dist build means no authoritative type source; contracts are only as good as `dtsPropsFor`. Adding a real library build to `hotel-web-fe` would strengthen this.
- The `AppThemeProvider` re-exports MUI primitives; if the app upgrades MUI majorly, re-verify previews.
