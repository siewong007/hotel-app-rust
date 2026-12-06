import { createTheme, type Shadows, type Theme, type ThemeOptions } from '@mui/material/styles';
import { DEFAULT_GLASS_BLUR_CSS, GLASS_FILL_ALPHA } from './glassBlur';
import {
  darkTokens,
  lightTokens,
  normalizeThemeMode,
  paperTokens,
  statusToneVars,
  tokensFor,
  type DesignTokens,
  type StatusTone,
  type ThemeMode,
} from './tokens';

import {
  DEFAULT_SEASONAL_INTENSITY,
  DEFAULT_SEASONAL_PROMO_BANNER,
  DEFAULT_SEASONAL_SURFACES,
  DEFAULT_SEASONAL_THEME,
  normalizeSeasonalEffectsEnabled,
  normalizeSeasonalIntensity,
  normalizeSeasonalPromoBanner,
  normalizeSeasonalSurfaces,
  normalizeSeasonalTheme,
  resolveGuestBrandAccent,
  resolveGuestTokens,
  resolveStaffTokens,
  SEASONAL_EFFECTS_STORAGE_KEY,
  SEASONAL_INTENSITIES,
  SEASONAL_INTENSITY_STORAGE_KEY,
  SEASONAL_PREVIEW_STORAGE_KEY,
  SEASONAL_SURFACES,
  SEASONAL_THEME_REGISTRY,
  SEASONAL_THEMES,
  type GuestBrandAccent,
  type SeasonalEffectKind,
  type SeasonalIntensity,
  type SeasonalPromoBannerConfig,
  type SeasonalSurface,
  type SeasonalSurfaceConfig,
  type SeasonalTheme,
  type SeasonalThemeDefinition,
} from './seasons';

export {
  darkTokens,
  DEFAULT_SEASONAL_INTENSITY,
  DEFAULT_SEASONAL_PROMO_BANNER,
  DEFAULT_SEASONAL_SURFACES,
  DEFAULT_SEASONAL_THEME,
  lightTokens,
  normalizeSeasonalEffectsEnabled,
  normalizeSeasonalIntensity,
  normalizeSeasonalPromoBanner,
  normalizeSeasonalSurfaces,
  normalizeSeasonalTheme,
  normalizeThemeMode,
  paperTokens,
  resolveGuestBrandAccent,
  resolveGuestTokens,
  resolveStaffTokens,
  SEASONAL_EFFECTS_STORAGE_KEY,
  SEASONAL_INTENSITIES,
  SEASONAL_INTENSITY_STORAGE_KEY,
  SEASONAL_PREVIEW_STORAGE_KEY,
  SEASONAL_SURFACES,
  SEASONAL_THEME_REGISTRY,
  SEASONAL_THEMES,
  statusToneVars,
  tokensFor,
};
export type {
  DesignTokens,
  GuestBrandAccent,
  SeasonalEffectKind,
  SeasonalIntensity,
  SeasonalPromoBannerConfig,
  SeasonalSurface,
  SeasonalSurfaceConfig,
  SeasonalTheme,
  SeasonalThemeDefinition,
  StatusTone,
  ThemeMode,
};

/**
 * Absolute neutral ramp (bluish greys) for legacy `grey[n]` consumers. These
 * are raw shades, not theme-relative — semantic usages are migrated to tokens,
 * the ramp remains for hairline/utility cases.
 */
const NEUTRAL_GREY = {
  50: '#F5F6F8',
  100: '#E9EAF0',
  200: '#C9CFDA',
  300: '#A7AEBC',
  400: '#79828F',
  500: '#5A6270',
  600: '#454C59',
  700: '#333A46',
  800: '#222936',
  900: '#151A22',
};

// CJK faces sit after the Latin faces so Latin rendering is unchanged and
// Chinese glyphs get an intentional fallback everywhere — body and display.
const CJK_STACK =
  '"PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", "Noto Sans SC", "Noto Sans CJK SC", sans-serif';
const SERIF_STACK =
  'Georgia, "Times New Roman", "Songti SC", "Noto Serif CJK SC", serif';
const SANS_STACK = `"Inter", "Roboto", "Helvetica", "Arial", ${CJK_STACK}`;

/**
 * Breakpoint scale — declared explicitly rather than inherited silently from
 * MUI's defaults, so the device mapping is intentional and reviewable:
 *
 *   xs    0     phones                      320 / 360 / 375 / 390 / 414 / 430
 *   sm    600   tablets, portrait           iPad Mini 744, iPad 768 / 810 / 820
 *   md    900   tablets landscape, laptops  1024 / 1080
 *   lg   1200   desktop                     1280 / 1440
 *   xl   1536   large desktop               1920+
 *
 * The VALUES deliberately match MUI's defaults: ~1,500 responsive props across
 * the app are already written against them, and moving a value would silently
 * reinterpret every one of them rather than fix anything. What this scale buys
 * is that the mapping is now written down, so layout decisions can be made
 * against the right key (`sm` is where a tablet starts, not `md`).
 *
 * Deliberately NOT added: a 480px "large phone" stop — every phone width in
 * the support matrix is below it, so it would split nothing — and separate
 * 1024/1280 stops, which sit within ~100px of `md`/`lg` and would buy a third
 * and fourth way to say the same thing. Widths between stops are handled
 * fluidly (wrap, minmax, clamp) rather than by adding more stops.
 */
const BREAKPOINT_VALUES = { xs: 0, sm: 600, md: 900, lg: 1200, xl: 1536 } as const;

/**
 * A fluid type step: `minRem` at the 320px floor, `maxRem` from 1200px up, and
 * linear in between. Preferred over per-breakpoint font sizes because headings
 * then stay proportionate at intermediate widths — a resized window, a
 * split-screen tablet — instead of jumping at five fixed points.
 */
const FLUID_FLOOR_PX = 320;
const FLUID_CEIL_PX = 1200;
const fluidType = (minRem: number, maxRem: number): string => {
  // Slope in px-of-font per px-of-viewport, expressed as vw for the clamp.
  const slope = ((maxRem - minRem) * 16) / (FLUID_CEIL_PX - FLUID_FLOOR_PX);
  const interceptRem = minRem - (slope * FLUID_FLOOR_PX) / 16;
  return `clamp(${minRem}rem, ${interceptRem.toFixed(4)}rem + ${(slope * 100).toFixed(3)}vw, ${maxRem}rem)`;
};

/** Elevation ramp: near-flat on surfaces, real lift only for overlays. */
const buildShadows = (t: DesignTokens): Shadows =>
  [
    'none',
    ...Array<Shadows[number]>(3).fill(t.shadow.sm),
    ...Array<Shadows[number]>(9).fill(t.shadow.md),
    ...Array<Shadows[number]>(12).fill(t.shadow.lg),
  ] as Shadows;

/** Every token published as a `--hotel-*` custom property so plain CSS files,
 *  SVG chart fills, and generated markup share the active theme. Exported so
 *  scoped theme islands (the guest portal) can republish the same vars on a
 *  wrapper element instead of :root. */
export const cssVarDeclarations = (t: DesignTokens): Record<string, string> => ({
  '--hotel-bg': t.surfaces.app,
  '--hotel-surface': t.surfaces.base,
  '--hotel-surface-raised': t.surfaces.raised,
  '--hotel-surface-overlay': t.surfaces.overlay,
  '--hotel-surface-sunken': t.surfaces.sunken,
  '--hotel-hover': t.surfaces.hover,
  '--hotel-active': t.surfaces.active,
  '--hotel-selected': t.surfaces.selected,
  '--hotel-text': t.text.primary,
  '--hotel-text-secondary': t.text.secondary,
  '--hotel-text-muted': t.text.muted,
  '--hotel-text-disabled': t.text.disabled,
  '--hotel-border-subtle': t.border.subtle,
  '--hotel-border': t.border.base,
  '--hotel-border-strong': t.border.strong,
  '--hotel-primary': t.primary.main,
  '--hotel-primary-hover': t.primary.hover,
  '--hotel-primary-active': t.primary.active,
  '--hotel-primary-subtle': t.primary.subtle,
  '--hotel-primary-border': t.primary.subtleBorder,
  '--hotel-on-primary': t.primary.contrastText,
  '--hotel-primary-text': t.primary.onSurface,
  '--hotel-secondary': t.secondary.main,
  '--hotel-success': t.status.success.fg,
  '--hotel-success-bg': t.status.success.bg,
  '--hotel-success-border': t.status.success.border,
  '--hotel-warning': t.status.warning.fg,
  '--hotel-warning-bg': t.status.warning.bg,
  '--hotel-warning-border': t.status.warning.border,
  '--hotel-danger': t.status.danger.fg,
  '--hotel-danger-bg': t.status.danger.bg,
  '--hotel-danger-border': t.status.danger.border,
  '--hotel-info': t.status.info.fg,
  '--hotel-info-bg': t.status.info.bg,
  '--hotel-info-border': t.status.info.border,
  '--hotel-neutral': t.status.neutral.fg,
  '--hotel-neutral-bg': t.status.neutral.bg,
  '--hotel-neutral-border': t.status.neutral.border,
  '--hotel-orange': t.status.orange.fg,
  '--hotel-orange-bg': t.status.orange.bg,
  '--hotel-orange-border': t.status.orange.border,
  '--hotel-violet': t.status.violet.fg,
  '--hotel-violet-bg': t.status.violet.bg,
  '--hotel-violet-border': t.status.violet.border,
  '--hotel-chart-1': t.chart.series[0],
  '--hotel-chart-2': t.chart.series[1],
  '--hotel-chart-3': t.chart.series[2],
  '--hotel-chart-4': t.chart.series[3],
  '--hotel-chart-5': t.chart.series[4],
  '--hotel-chart-grid': t.chart.grid,
  '--hotel-chart-axis': t.chart.axis,
  '--hotel-tooltip-bg': t.chart.tooltipBg,
  '--hotel-focus-ring': t.focusRing,
  '--hotel-scrim': t.scrim,
  '--hotel-scrollbar-track': t.scrollbar.track,
  '--hotel-scrollbar-thumb': t.scrollbar.thumb,
  '--hotel-scrollbar-thumb-hover': t.scrollbar.thumbHover,
  '--hotel-shadow-sm': t.shadow.sm,
  '--hotel-shadow-md': t.shadow.md,
  '--hotel-shadow-lg': t.shadow.lg,
  // Frosted-glass defaults — the user's blur preference overrides these via
  // inline style on :root (see theme/glassBlur.ts), these keep un-set sessions
  // and scoped islands consistent.
  '--hotel-glass-blur': DEFAULT_GLASS_BLUR_CSS,
  '--hotel-glass-alpha': GLASS_FILL_ALPHA,
});

const componentOverrides = (t: DesignTokens): ThemeOptions['components'] => ({
  MuiCssBaseline: {
    styleOverrides: {
      ':root': cssVarDeclarations(t),
      html: {
        minHeight: '100%',
        backgroundColor: t.surfaces.app,
        color: t.text.primary,
      },
      'html[data-season-transitioning="true"], html[data-season-transitioning="true"] .MuiPaper-root, html[data-season-transitioning="true"] .MuiCard-root, html[data-season-transitioning="true"] .MuiAppBar-root, html[data-season-transitioning="true"] .MuiDrawer-paper': {
        transition:
          'background-color 220ms cubic-bezier(0.22, 1, 0.36, 1), color 180ms ease-out, border-color 220ms ease-out',
      },
      body: {
        minHeight: '100%',
        visibility: 'visible',
        backgroundColor: 'transparent',
        color: t.text.primary,
        // Hotel ops = numbers everywhere (rates, IDs, dates); tabular figures
        // keep columns aligned and scannable.
        fontVariantNumeric: 'tabular-nums',
      },
      '#root': {
        minHeight: '100%',
        position: 'relative',
        isolation: 'isolate',
        backgroundColor: 'transparent',
      },
      'body :focus-visible': {
        outline: `2px solid ${t.focusRing}`,
        outlineOffset: 2,
      },

    },
  },
  MuiPaper: {
    styleOverrides: {
      root: {
        backgroundImage: 'none',
        backgroundColor: t.surfaces.base,
      },
    },
  },
  MuiCard: {
    styleOverrides: {
      root: {
        backgroundColor: t.surfaces.base,
        border: `1px solid ${t.border.subtle}`,
        borderRadius: 12,
        boxShadow: t.shadow.sm,
      },
    },
  },
  MuiCardHeader: {
    styleOverrides: {
      root: {
        borderBottom: `1px solid ${t.border.subtle}`,
        paddingBottom: 12,
      },
      title: {
        fontWeight: 600,
      },
    },
  },
  MuiButton: {
    defaultProps: { disableElevation: true },
    styleOverrides: {
      root: {
        textTransform: 'none',
        fontWeight: 600,
        borderRadius: 8,
        padding: '7px 16px',
        transition:
          'background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease, box-shadow 0.15s ease',
        // Coarse pointers (phones + tablets) get the 44px touch floor;
        // mouse viewports keep the dense 36px default.
        '@media (pointer: coarse)': { minHeight: 44 },
      },
      contained: {
        backgroundColor: t.primary.main,
        color: t.primary.contrastText,
        '&:hover': { backgroundColor: t.primary.hover },
        '&:active': { backgroundColor: t.primary.active },
        '&.Mui-disabled': {
          backgroundColor: t.surfaces.active,
          color: t.text.disabled,
        },
      },
      outlined: {
        borderColor: t.border.strong,
        color: t.text.primary,
        backgroundColor: 'transparent',
        '&:hover': {
          backgroundColor: t.surfaces.hover,
          borderColor: t.border.strong,
        },
      },
      text: {
        color: t.text.secondary,
        '&:hover': { backgroundColor: t.surfaces.hover, color: t.text.primary },
      },
    },
  },
  MuiIconButton: {
    styleOverrides: {
      root: {
        color: t.text.secondary,
        '&:hover': { backgroundColor: t.surfaces.hover, color: t.text.primary },
        // 24px icon + 12px padding = 48px square hit area on touch devices.
        '@media (pointer: coarse)': { padding: 12 },
      },
    },
  },
  MuiChip: {
    styleOverrides: {
      root: {
        fontWeight: 600,
        borderRadius: 6,
        border: '1px solid transparent',
        '& .MuiChip-icon, & .MuiChip-deleteIcon': { color: 'inherit' },
      },
      // Tinted status badges: subtle fill + readable fg + tone border — never
      // a saturated solid block. Applies to both filled and outlined variants.
      colorDefault: {
        backgroundColor: t.status.neutral.bg,
        color: t.status.neutral.fg,
        borderColor: t.status.neutral.border,
      },
      colorPrimary: {
        backgroundColor: t.primary.subtle,
        color: t.primary.onSurface,
        borderColor: t.primary.subtleBorder,
      },
      colorSecondary: {
        backgroundColor: t.status.info.bg,
        color: t.status.info.fg,
        borderColor: t.status.info.border,
      },
      colorSuccess: {
        backgroundColor: t.status.success.bg,
        color: t.status.success.fg,
        borderColor: t.status.success.border,
      },
      colorWarning: {
        backgroundColor: t.status.warning.bg,
        color: t.status.warning.fg,
        borderColor: t.status.warning.border,
      },
      colorError: {
        backgroundColor: t.status.danger.bg,
        color: t.status.danger.fg,
        borderColor: t.status.danger.border,
      },
      colorInfo: {
        backgroundColor: t.status.info.bg,
        color: t.status.info.fg,
        borderColor: t.status.info.border,
      },
    },
  },
  MuiTableContainer: {
    styleOverrides: {
      root: {
        border: `1px solid ${t.border.base}`,
        borderRadius: 12,
        backgroundColor: t.surfaces.base,
        boxShadow: t.shadow.sm,
      },
    },
  },
  MuiTableCell: {
    styleOverrides: {
      head: {
        backgroundColor: t.surfaces.raised,
        color: t.text.secondary,
        fontWeight: 600,
        fontSize: '0.75rem',
        letterSpacing: '0.04em',
        borderBottom: `1px solid ${t.border.base}`,
      },
      body: {
        color: t.text.primary,
        borderBottom: `1px solid ${t.border.subtle}`,
      },
    },
  },
  MuiTableRow: {
    styleOverrides: {
      root: {
        '&:hover': { backgroundColor: t.surfaces.hover },
        '&.Mui-selected': {
          backgroundColor: t.primary.subtle,
          '&:hover': { backgroundColor: t.primary.subtle },
        },
      },
    },
  },
  MuiOutlinedInput: {
    styleOverrides: {
      root: {
        borderRadius: 8,
        backgroundColor: t.surfaces.sunken,
        transition: 'box-shadow 0.15s ease',
        '&:hover .MuiOutlinedInput-notchedOutline': {
          borderColor: t.border.strong,
        },
        '&.Mui-focused': {
          boxShadow: `0 0 0 3px ${t.primary.subtle}`,
        },
        '&.Mui-focused .MuiOutlinedInput-notchedOutline': {
          borderColor: t.primary.main,
          borderWidth: 1,
        },
        '&.Mui-error .MuiOutlinedInput-notchedOutline': {
          borderColor: t.status.danger.fg,
        },
        '&.Mui-disabled': {
          backgroundColor: t.surfaces.sunken,
          color: t.text.disabled,
        },
      },
      notchedOutline: {
        borderColor: t.border.base,
        borderWidth: 1,
      },
      input: {
        '&::placeholder': { color: t.text.muted, opacity: 1 },
      },
    },
  },
  MuiFilledInput: {
    styleOverrides: {
      root: {
        backgroundColor: t.surfaces.sunken,
        borderRadius: 8,
        '&:hover': { backgroundColor: t.surfaces.hover },
        '&.Mui-focused': { backgroundColor: t.surfaces.sunken },
      },
    },
  },
  MuiInputLabel: {
    styleOverrides: {
      root: {
        color: t.text.muted,
        '&.Mui-focused': { color: t.primary.onSurface },
        '&.Mui-error': { color: t.status.danger.fg },
      },
    },
  },
  MuiInputAdornment: {
    styleOverrides: {
      root: { color: t.text.muted },
    },
  },
  MuiFormHelperText: {
    styleOverrides: {
      root: {
        color: t.text.muted,
        '&.Mui-error': { color: t.status.danger.fg },
      },
    },
  },
  MuiSelect: {
    styleOverrides: {
      icon: { color: t.text.secondary },
    },
  },
  MuiCheckbox: {
    styleOverrides: {
      root: {
        color: t.text.muted,
        '&.Mui-checked': { color: t.primary.main },
        '&.Mui-disabled': { color: t.text.disabled },
      },
    },
  },
  MuiRadio: {
    styleOverrides: {
      root: {
        color: t.text.muted,
        '&.Mui-checked': { color: t.primary.main },
      },
    },
  },
  MuiSwitch: {
    styleOverrides: {
      root: {
        '& .MuiSwitch-switchBase.Mui-checked': { color: t.primary.main },
        '& .MuiSwitch-switchBase.Mui-checked + .MuiSwitch-track': {
          backgroundColor: t.primary.main,
          opacity: 0.5,
        },
        '& .MuiSwitch-track': {
          backgroundColor: t.border.strong,
          opacity: 1,
        },
      },
    },
  },
  MuiSlider: {
    styleOverrides: {
      root: { color: t.primary.main },
    },
  },
  MuiTabs: {
    styleOverrides: {
      root: {
        borderBottom: `1px solid ${t.border.subtle}`,
        minHeight: 44,
      },
      indicator: {
        backgroundColor: t.primary.main,
        height: 2,
      },
    },
  },
  MuiTab: {
    styleOverrides: {
      root: {
        fontWeight: 600,
        minHeight: 44,
        textTransform: 'none',
        color: t.text.secondary,
        '&.Mui-selected': { color: t.text.primary },
      },
    },
  },
  MuiListItemButton: {
    styleOverrides: {
      root: {
        borderRadius: 8,
        '@media (pointer: coarse)': { minHeight: 48 },
        '&:hover': { backgroundColor: t.surfaces.hover },
        '&.Mui-selected': {
          backgroundColor: t.primary.subtle,
          '&:hover': { backgroundColor: t.primary.subtle },
        },
      },
    },
  },
  MuiMenuItem: {
    styleOverrides: {
      root: {
        color: t.text.primary,
        '@media (pointer: coarse)': { minHeight: 44 },
        '&:hover': { backgroundColor: t.surfaces.hover },
        '&.Mui-selected': {
          backgroundColor: t.primary.subtle,
          '&:hover': { backgroundColor: t.primary.subtle },
        },
      },
    },
  },
  MuiMenu: {
    styleOverrides: {
      paper: {
        backgroundColor: t.surfaces.overlay,
        color: t.text.primary,
        border: `1px solid ${t.border.base}`,
        boxShadow: t.shadow.md,
      },
      list: { padding: '4px' },
    },
  },
  MuiAutocomplete: {
    styleOverrides: {
      paper: {
        backgroundColor: t.surfaces.overlay,
        color: t.text.primary,
        border: `1px solid ${t.border.base}`,
        boxShadow: t.shadow.md,
      },
      option: {
        color: t.text.primary,
        '&[aria-selected="true"], &.Mui-focused': {
          backgroundColor: t.primary.subtle,
        },
      },
      tag: {
        backgroundColor: t.surfaces.active,
        color: t.text.primary,
      },
    },
  },
  MuiPopover: {
    styleOverrides: {
      paper: {
        backgroundColor: t.surfaces.overlay,
        color: t.text.primary,
        border: `1px solid ${t.border.base}`,
        boxShadow: t.shadow.md,
      },
    },
  },
  MuiDialog: {
    styleOverrides: {
      paper: ({ theme }) => ({
        backgroundColor: t.surfaces.overlay,
        color: t.text.primary,
        border: `1px solid ${t.border.base}`,
        backgroundImage: 'none',
        borderRadius: 14,
        boxShadow: t.shadow.lg,
        // Phones get a full-height sheet instead of a floating card — dense
        // workflows are unusable in a floating dialog on a ~375px viewport.
        // Compact `maxWidth="xs"` confirmation dialogs stay centered cards so
        // short prompts aren't stretched across an empty 100dvh screen.
        [theme.breakpoints.down('sm')]: {
          '&:not(.MuiDialog-paperWidthXs), &.MuiDialog-paperFullScreen': {
            margin: 0,
            width: '100%',
            maxWidth: 'none',
            height: '100dvh',
            maxHeight: '100dvh',
            borderRadius: 0,
            border: 'none',
          },
          '&.MuiDialog-paperWidthXs:not(.MuiDialog-paperFullScreen)': {
            margin: 16,
            width: 'calc(100% - 32px)',
            maxHeight: 'calc(100dvh - 32px)',
            borderRadius: 14,
          },
        },
      }),
    },
  },
  MuiDialogTitle: {
    styleOverrides: {
      root: ({ theme }) => ({
        fontWeight: 650,
        borderBottom: `1px solid ${t.border.subtle}`,
        [theme.breakpoints.down('sm')]: {
          position: 'sticky',
          top: 0,
          zIndex: 1,
          backgroundColor: t.surfaces.overlay,
        },
      }),
    },
  },
  MuiDialogContent: {
    styleOverrides: {
      root: {
        backgroundColor: t.surfaces.overlay,
      },
    },
  },
  MuiDialogActions: {
    styleOverrides: {
      root: ({ theme }) => ({
        backgroundColor: t.surfaces.overlay,
        borderTop: `1px solid ${t.border.subtle}`,
        padding: '12px 20px',
        // Keep confirm/cancel reachable without scrolling a tall sheet. The
        // sheet is 100dvh, which excludes browser chrome but NOT the home
        // indicator, so the safe-area inset is added here or the buttons sit
        // under it on notched phones.
        [theme.breakpoints.down('sm')]: {
          position: 'sticky',
          bottom: 0,
          zIndex: 1,
          paddingBottom: 'calc(12px + var(--sab, 0px))',
          // Actions wrap instead of shrinking below the touch floor when a
          // dialog carries three or more buttons on a 320px viewport.
          flexWrap: 'wrap',
        },
      }),
    },
  },
  MuiDrawer: {
    styleOverrides: {
      paper: {
        backgroundColor: t.surfaces.base,
        borderColor: t.border.subtle,
        transform: 'translateZ(0)',
        backfaceVisibility: 'hidden',
      },
    },
  },
  MuiAppBar: {
    styleOverrides: {
      root: {
        backgroundColor: t.surfaces.base,
        color: t.text.primary,
        boxShadow: 'none',
        borderBottom: `1px solid ${t.border.subtle}`,
        backgroundImage: 'none',
      },
    },
  },
  MuiBackdrop: {
    styleOverrides: {
      root: {
        backgroundColor: t.scrim,
        // Frosted scrim at half the user's glass-blur value — full strength
        // behind every dialog would smear the page more than a scrim should.
        backdropFilter: `blur(calc(var(--hotel-glass-blur, ${DEFAULT_GLASS_BLUR_CSS}) * 0.5))`,
        WebkitBackdropFilter: `blur(calc(var(--hotel-glass-blur, ${DEFAULT_GLASS_BLUR_CSS}) * 0.5))`,
        transition: 'opacity 0.2s cubic-bezier(0.4, 0, 0.2, 1)',
      },
    },
  },
  MuiTooltip: {
    styleOverrides: {
      tooltip: {
        backgroundColor: t.surfaces.raised,
        color: t.text.primary,
        border: `1px solid ${t.border.base}`,
        boxShadow: t.shadow.md,
        fontSize: '0.75rem',
        fontWeight: 500,
      },
      arrow: { color: t.surfaces.raised },
    },
  },
  MuiAlert: {
    styleOverrides: {
      root: {
        borderRadius: 10,
        border: '1px solid transparent',
        color: t.text.primary,
        '&.MuiAlert-standardSuccess, &.MuiAlert-colorSuccess': {
          backgroundColor: t.status.success.bg,
          borderColor: t.status.success.border,
          '& .MuiAlert-icon': { color: t.status.success.fg },
        },
        '&.MuiAlert-standardWarning, &.MuiAlert-colorWarning': {
          backgroundColor: t.status.warning.bg,
          borderColor: t.status.warning.border,
          '& .MuiAlert-icon': { color: t.status.warning.fg },
        },
        '&.MuiAlert-standardError, &.MuiAlert-colorError': {
          backgroundColor: t.status.danger.bg,
          borderColor: t.status.danger.border,
          '& .MuiAlert-icon': { color: t.status.danger.fg },
        },
        '&.MuiAlert-standardInfo, &.MuiAlert-colorInfo': {
          backgroundColor: t.status.info.bg,
          borderColor: t.status.info.border,
          '& .MuiAlert-icon': { color: t.status.info.fg },
        },
        // Filled alerts are floating surfaces (toasts), not inline banners:
        // the flat 13% badge tint let page content bleed through and read as
        // "blurry". Frost the fill over the overlay surface at the user's
        // glass-blur preference; the per-tone gradient keeps the status tint.
        '&.MuiAlert-filled': {
          backdropFilter: `blur(var(--hotel-glass-blur, ${DEFAULT_GLASS_BLUR_CSS}))`,
          WebkitBackdropFilter: `blur(var(--hotel-glass-blur, ${DEFAULT_GLASS_BLUR_CSS}))`,
          backgroundColor: `color-mix(in srgb, ${t.surfaces.overlay} var(--hotel-glass-alpha, ${GLASS_FILL_ALPHA}), transparent)`,
          // Filled variants ship getContrastText(accent) — white or near-black —
          // which is unreadable on the tinted glass fill; pin readable text.
          color: t.text.primary,
          boxShadow: t.shadow.md,
        },
        '&.MuiAlert-filledSuccess': {
          backgroundImage: `linear-gradient(${t.status.success.bg}, ${t.status.success.bg})`,
          borderColor: t.status.success.border,
        },
        '&.MuiAlert-filledWarning': {
          backgroundImage: `linear-gradient(${t.status.warning.bg}, ${t.status.warning.bg})`,
          borderColor: t.status.warning.border,
        },
        '&.MuiAlert-filledError': {
          backgroundImage: `linear-gradient(${t.status.danger.bg}, ${t.status.danger.bg})`,
          borderColor: t.status.danger.border,
        },
        '&.MuiAlert-filledInfo': {
          backgroundImage: `linear-gradient(${t.status.info.bg}, ${t.status.info.bg})`,
          borderColor: t.status.info.border,
        },
      },
    },
  },
  MuiSnackbarContent: {
    styleOverrides: {
      root: {
        backgroundColor: t.surfaces.overlay,
        color: t.text.primary,
        border: `1px solid ${t.border.base}`,
        boxShadow: t.shadow.md,
      },
    },
  },
  MuiSkeleton: {
    styleOverrides: {
      root: {
        backgroundColor: t.surfaces.hover,
      },
    },
  },
  MuiLinearProgress: {
    styleOverrides: {
      root: {
        borderRadius: 999,
        backgroundColor: t.surfaces.hover,
      },
      bar: { backgroundColor: t.primary.main },
    },
  },
  MuiDivider: {
    styleOverrides: {
      root: { borderColor: t.border.subtle },
    },
  },
  MuiAccordion: {
    styleOverrides: {
      root: {
        backgroundColor: t.surfaces.base,
        border: `1px solid ${t.border.subtle}`,
        borderRadius: 10,
        boxShadow: 'none',
        overflow: 'hidden',
        '&:before': { display: 'none' },
      },
    },
  },
  MuiToggleButton: {
    styleOverrides: {
      root: {
        borderColor: t.border.base,
        color: t.text.secondary,
        textTransform: 'none',
        '&.Mui-selected': {
          backgroundColor: t.primary.subtle,
          color: t.primary.onSurface,
          '&:hover': { backgroundColor: t.primary.subtle },
        },
      },
    },
  },
  MuiPagination: {
    styleOverrides: {
      root: {
        '& .MuiPaginationItem-root.Mui-selected': {
          backgroundColor: t.primary.subtle,
          color: t.primary.onSurface,
        },
      },
    },
  },
  MuiBreadcrumbs: {
    styleOverrides: {
      separator: { color: t.text.muted },
    },
  },
});

export interface HotelThemeOptions {
  /** Serif display headings — the hospitality signature used on guest-facing
   *  surfaces (portal, auth). Staff screens stay on Inter. */
  displaySerif?: boolean;
  /** Explicit light/dark mode — required so seasonal light palettes (which are
   *  new token objects, not `=== lightTokens`) resolve `palette.mode = 'light'`. */
  mode?: ThemeMode;
}

/** Shared builder: staff app and guest-facing surfaces consume the same
 *  tokens and component language; only the display face differs. */
export const createHotelTheme = (
  t: DesignTokens,
  options: HotelThemeOptions = {},
): Theme => {
  const isLight = (options.mode ?? (t === lightTokens ? 'light' : 'dark')) === 'light';
  const displayFamily = options.displaySerif ? SERIF_STACK : SANS_STACK;
  const displayWeight = options.displaySerif ? 700 : 650;

  return createTheme({
    breakpoints: { values: { ...BREAKPOINT_VALUES } },
    palette: {
      mode: isLight ? 'light' : 'dark',
      primary: {
        main: t.primary.main,
        light: t.primary.hover,
        dark: t.primary.active,
        contrastText: t.primary.contrastText,
      },
      secondary: {
        main: t.secondary.main,
        contrastText: t.secondary.contrastText,
      },
      background: {
        default: t.surfaces.app,
        paper: t.surfaces.base,
      },
      text: {
        primary: t.text.primary,
        secondary: t.text.secondary,
        disabled: t.text.disabled,
      },
      divider: t.border.base,
      grey: NEUTRAL_GREY,
      action: {
        active: t.text.secondary,
        hover: t.surfaces.hover,
        selected: t.surfaces.active,
        disabled: t.text.disabled,
        disabledBackground: isLight
          ? 'rgba(28, 30, 36, 0.08)'
          : 'rgba(233, 234, 240, 0.10)',
        focus: t.surfaces.hover,
      },
      success: {
        main: t.status.success.fg,
        light: t.status.success.fg,
        dark: t.status.success.fg,
        contrastText: isLight ? '#FFFFFF' : '#0C1410',
      },
      warning: {
        main: t.status.warning.fg,
        light: t.status.warning.fg,
        dark: t.status.warning.fg,
        contrastText: isLight ? '#FFFFFF' : '#171006',
      },
      error: {
        main: t.status.danger.fg,
        light: t.status.danger.fg,
        dark: t.status.danger.fg,
        contrastText: isLight ? '#FFFFFF' : '#1A0B0A',
      },
      info: {
        main: t.status.info.fg,
        light: t.status.info.fg,
        dark: t.status.info.fg,
        contrastText: isLight ? '#FFFFFF' : '#0C131C',
      },
    },
    typography: {
      fontFamily: SANS_STACK,
      // h1-h3 scale fluidly (see `fluidType`); h4-h6 span under 3px across the
      // whole range, so a clamp there would be noise and they stay fixed.
      h1: { fontFamily: displayFamily, fontWeight: displayWeight, fontSize: fluidType(1.625, 2), letterSpacing: options.displaySerif ? '-0.03em' : '-0.02em' },
      h2: { fontFamily: displayFamily, fontWeight: displayWeight, fontSize: fluidType(1.375, 1.625), letterSpacing: options.displaySerif ? '-0.025em' : '-0.015em' },
      h3: { fontFamily: displayFamily, fontWeight: displayWeight, fontSize: fluidType(1.1875, 1.375), letterSpacing: options.displaySerif ? '-0.02em' : '-0.01em' },
      h4: { fontFamily: displayFamily, fontWeight: displayWeight, fontSize: '1.1875rem' },
      h5: { fontFamily: displayFamily, fontWeight: displayWeight, fontSize: '1.0625rem' },
      h6: { fontFamily: displayFamily, fontWeight: displayWeight, fontSize: '0.9375rem' },
      button: { fontWeight: 600 },
    },
    shape: { borderRadius: 8 },
    shadows: buildShadows(t),
    components: componentOverrides(t),
  });
};

export const createAppTheme = (
  themeMode: ThemeMode = 'dark',
  seasonalTheme: SeasonalTheme = DEFAULT_SEASONAL_THEME,
): Theme =>
  createHotelTheme(resolveStaffTokens(themeMode, seasonalTheme), { mode: themeMode });

export const theme = createAppTheme('dark');
