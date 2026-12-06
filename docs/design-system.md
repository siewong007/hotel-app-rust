# Design System

Single semantic token layer (`hotel-web-fe/src/theme/tokens.ts`) feeding the MUI theme
(`src/theme/index.ts`), which publishes every token as a `--hotel-*` CSS custom
property. Components consume semantic roles — never raw palette values.

## Modes

- `dark` — flagship. Layered blue-charcoal surfaces, muted champagne-gold accent.
- `light` — warm paper counterpart; same token names, darker bronze accent for AA.

`ThemeMode = 'light' | 'dark'`. Legacy persisted `night` values normalize to dark.

## Seasonal Themes

`SeasonalTheme = 'normal' | 'christmas' | 'hari_raya' | 'chinese_new_year' | 'deepavali' | 'new_year' | 'merdeka'` (`hotel-web-fe/src/theme/seasons.ts`), controlled hotel-wide via `system_settings.seasonal_theme` (`is_public = true`, default `'normal'`) and scheduled automated windows (`seasonal_theme_schedules`), with per-surface toggles (`staff_pms`, `guest_portal`, `guest_landing`, `guest_emails`):

- **Non-Blocking Stacking Plane (`z-index: -1`) & Pre-Paint Hydration**: `html` owns `--hotel-bg` while `body` and `#root` stay transparent (`isolation: isolate`), so `SeasonalDecorLayer` (ambient radial washes + 1px horizon/corner hairlines) and `SeasonalAmbientOverlay` (minimalist HiDPI canvas particles up to `3x` DPR, e.g., multi-plane sculpted falling snowballs for Christmas, rising champagne effervescence for New Year, pelita motes for Hari Raya, warm embers for Deepavali) always sit *behind* every interactive route, dialog, drawer, and form. Season switches apply scoped `260ms` transitions via `html[data-season-transitioning='true']`. `public/guest-branding.js` (PMS + Guest Portal) and `public/salim-inn/season-boot.js` (3D landing) hydrate `data-season`, `data-seasonEffects`, and `data-seasonIntensity` before first paint without flash or inline scripts.
- **Staff PMS / Desktop** (`App.tsx`, `Settings → Appearance`, `AppTopbar`, `More` sheet, `Profile`, `⌘K` palette): admin changes (`settings:update` / `settings:manage`) optimistically apply, persist via `PATCH /api/settings/seasonal_theme`, and broadcast via the `settings` WebSocket domain (enabled in Tauri production CSP as well as dev); during active festivals, any staff member can also toggle local animations or intensity (`Subtle` / `Standard` / `Festive`), and non-blocking greeting toasts dock at bottom-right (`sm+`) / above `MobileNavBar` (`xs`).
- **Guest Portal & Hospitality Emails**: `GuestApp.tsx`, `GuestPortalShell`, `SeasonalGuestBanner`, `PortalSupportWidget`, and transactional hospitality emails (`email_layout::render_with_season`, leaving `email_verification` / account security emails neutral) synchronize live across tabs and respect surface toggles.
- **3D Public Landing Page** (`hotel-web-fe/salim-inn/`): `SeasonController`, `SEASONAL_MOOD` 3D fog/sky/ground tinting, GPU `SeasonalParticles` (GLSL + WGSL shaders supporting up to `3x` DPR with sculpted 3D-lit falling snowballs for Christmas), `SeasonalWorldDecor` (`THREE.LineSegments` + `THREE.Points` with season-scoped canopy motifs and no `THREE.Mesh` PVS drift), and minimalist 6px horizon `SeasonalGarland` + responsive bottom-safe scrims.

Every seasonal theme keeps `'normal'` byte-for-byte identical, preserves semantic `status.*` tones, keeps `PaperIsland` / `@media print` on warm-paper `lightTokens`, clears WCAG 2.1 AA (`>= 4.5:1`) in both `dark` and `light` modes on both Staff and Guest palettes (`seasons.test.ts`), and disables animations automatically when muted (`seasonalEffectsEnabled`) or under `prefers-reduced-motion: reduce`.

## Surfaces (elevation)

| Token | Dark | Use |
|---|---|---|
| `--hotel-bg` | `#0B0E13` | app background |
| `--hotel-surface` | `#12161D` | cards, sidebar, tables |
| `--hotel-surface-raised` | `#171C24` | nested panels, header bands |
| `--hotel-surface-overlay` | `#1C222C` | dialogs, menus, popovers |
| `--hotel-surface-sunken` | `#0D1117` | inset wells, table header bands |
| `--hotel-hover` / `--hotel-active` | | row hover / pressed |
| `--hotel-selected` | | selected rows/items |

Never pure `#000`/`#fff` for surfaces. Elevation differences stay subtle.

## Text

`--hotel-text`, `--hotel-text-secondary`, `--hotel-text-muted`, `--hotel-text-disabled`.

## Borders

`--hotel-border-subtle` (dividers), `--hotel-border` (cards/tables),
`--hotel-border-strong` (inputs, emphasis).

## Accent — champagne gold

`--hotel-primary`, `--hotel-primary-hover`, `--hotel-primary-active`,
`--hotel-primary-subtle` (tinted fill), `--hotel-primary-border`,
`--hotel-on-primary` (text on gold), `--hotel-primary-text` (gold text on surfaces),
`--hotel-focus-ring`.

Use gold only for: primary actions, active nav, focus, links, key metrics.
Never flood a surface with it.

## Status tones

Each status has `{fg, bg, border}`: `--hotel-{success,warning,danger,info,neutral,orange,violet}`,
`-bg`, `-border` (`StatusTone` also includes `primary`, and `--hotel-secondary` is published). Badges/alerts use the tinted pattern — subtle bg + fg + border —
never a saturated solid block. `StatusChip` and the `MuiChip` overrides already
implement this; don't hand-roll per-page badge colors.

## Charts

`--hotel-chart-1..5` (series), `--hotel-chart-grid`, `--hotel-chart-axis`,
`--hotel-tooltip-bg`. The Nivo wrappers in `src/components/charts/` and the
custom SVG charts both consume these. No rainbow palettes, no literal hexes
in chart props.

## Misc

`--hotel-scrim` (dialog backdrop), `--hotel-scrollbar-{track,thumb,thumb-hover}`,
`--hotel-shadow-{sm,md,lg}`.

## Loading

Loading uses the Salim Inn monogram — `BrandMark`
(`src/components/common/BrandMark.tsx`, inline SVG, zero network requests) inside
`LogoLoader` (`src/components/common/LogoLoader.tsx`). No spinning rings; skeletons
stay for content-shaped waits.

| Variant | Use | Notes |
|---|---|---|
| `fullScreen` | app boot, auth resolution, desktop service start | mark + hotel name; shows immediately |
| `page` | a route or panel whose content is not loaded and a skeleton is the wrong shape | ~200ms entrance delay; `minHeight` sizes the region (default 240px) |
| `inline` | inside a card/section/row alongside other content | 24px mark; `label` adds a status line |
| `overlay` | blocking wait over a positioned ancestor | scrim + centered mark |

- `label` is a visible status line *and* the accessible name; without it a
  visually-hidden "Loading" is announced once via `role="status"`. No
  repeated live-region announcements, no fake percentages.
- Non-`fullScreen` variants wait ~200ms (`delayMs`) before fading in, so fast
  requests never flash.
- `prefers-reduced-motion` renders a static mark — entrance only, no
  breath/sheen (component-level; the global CSS rule is the backstop).
- Motion: one-shot stroke draw-on → slow opacity breath → periodic champagne
  sheen across the tile. Pure CSS on transform/opacity/stroke-dashoffset —
  no JS loops, no animation dependency.

Hierarchy — pick the smallest surface that fits:

```text
#boot-splash (static HTML, pre-React; guest-branding.js pre-hydrates bootTheme & dataset.season)
  → LogoLoader fullScreen   (boot/auth)
  → LogoLoader page         (routes, panels, dialog bodies)
  → LogoLoader inline       (sections, rows)
  → CircularProgress ≤24px  (buttons, input adornments only — never standalone)
  → LinearProgress          (only when real progress is known)
```

Skeletons (`LoadingFallback`, `Skeleton`) still own content-shaped lazy-route
fallbacks. Never put LogoLoader inside a button, and never replace a skeleton
with a spinner when the skeleton communicates the page structure better.

## Rules

- **`alpha()` cannot parse `var(...)`** — it throws. Use `color-mix(in srgb, var(--hotel-x) N%, transparent)` for tints, or the dedicated `*-bg`/`*-border` tokens.
- **`${color}NN` hex-alpha suffixes are invalid on var()** — same fix.
- `grey.NN` MUI palette values are absolute shades (near-white in dark) — use surface/border/text tokens instead.
- Guest-facing portal keeps Georgia serif display headings on the same tokens.
- **Print/PDF output (invoices, ledgers) intentionally stays paper-light** — it's a printed document, not app UI. On-screen invoice previews render inside `PaperIsland` (nested light `ThemeProvider` + republished `--hotel-*` vars on the wrapper), so the sheet, its text, and token-driven children (deposit card, inputs, chips) all read the warm-paper palette inside the dark shell. Print iframes can't see the vars — the print styles interpolate `paperTokens` literals for the same palette.
- **Frosted glass is user-tunable** — `--hotel-glass-blur` (0–20px, default 10) and `--hotel-glass-alpha` on `:root` drive every blurred surface (filled toasts, `MuiBackdrop` scrims at ×0.5, portal nav). At 0 the alpha goes 100% so surfaces render solid instead of translucent. Set via Settings → Appearance → Background blur (`glassBlur` localStorage key, `GlassBlurContext`).
- OTA channel badges (Agoda/Booking/Expedia/Airbnb) keep their brand colors — external identities, not app palette.
- Loyalty tier colors (bronze/silver/gold/platinum metals) are tier identities — kept as hues, rendered as tints.

## Android Material 3 (`hotel-android`)

The native Android staff client (`hotel-android/app/src/main/java/com/hotelapp/staff/core/design/`) mirrors these dark/light/status semantics on Material 3 (`HotelStaffTheme`, adaptive dynamic-color support, edge-to-edge system bars via `enableEdgeToEdge()`, and `WindowWidthSizeClass` switching between `NavigationBar` on phones and `NavigationRail` on tablets). Status chips and cards share consistent semantic tone mappings (`success`, `warning`, `danger`, `info`, `neutral`), while folio printouts render light paper-formatted HTML via Android `PrintManager`.
