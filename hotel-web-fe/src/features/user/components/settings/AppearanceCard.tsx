import React from "react";
import {
  Box,
  Button,
  ButtonBase,
  Card,
  CardContent,
  Divider,
  FormControlLabel,
  Slider,
  Switch,
  ToggleButton,
  ToggleButtonGroup,
  Tooltip,
  Typography,
  useMediaQuery,
} from "@mui/material";
import {
  AcUnit as AcUnitIcon,
  AutoAwesome as AutoAwesomeIcon,
  Celebration as CelebrationIcon,
  Check as CheckIcon,
  DarkMode as DarkModeIcon,
  Flag as FlagIcon,
  Flare as SparklesIcon,
  LightMode as LightModeIcon,
  NightsStay as NightsStayIcon,
  Palette as PaletteIcon,
  VisibilityOutlined as VisibilityOutlinedIcon,
} from "@mui/icons-material";

import {
  DEFAULT_SEASONAL_INTENSITY,
  DEFAULT_SEASONAL_PROMO_BANNER,
  DEFAULT_SEASONAL_SURFACES,
  DEFAULT_SEASONAL_THEME,
  SEASONAL_INTENSITIES,
  SEASONAL_THEME_REGISTRY,
  SEASONAL_THEMES,
  type SeasonalIntensity,
  type SeasonalPromoBannerConfig,
  type SeasonalSurfaceConfig,
  type SeasonalTheme,
  type ThemeMode,
} from "../../../../theme";
import {
  DEFAULT_GLASS_BLUR_PX,
  MAX_GLASS_BLUR_PX,
  MIN_GLASS_BLUR_PX,
} from "../../../../theme/glassBlur";
import { useTranslation } from "../../../../i18n";
import { SeasonalSchedulePanel } from "./SeasonalSchedulePanel";
import { SeasonalScopeAndPromoPanel } from "./SeasonalScopeAndPromoPanel";

interface AppearanceCardProps {
  themeMode: ThemeMode;
  onThemeModeChange: (mode: ThemeMode) => void;
  glassBlur: number;
  onGlassBlurChange: (px: number) => void;
  seasonalTheme?: SeasonalTheme;
  previewSeason?: SeasonalTheme | null;
  onSeasonalThemeChange?: (season: SeasonalTheme) => Promise<void> | void;
  onPreviewSeason?: (season: SeasonalTheme) => void;
  isUpdatingSeason?: boolean;
  canManageSeason?: boolean;
  effectsEnabled?: boolean;
  onEffectsEnabledChange?: (enabled: boolean) => void;
  effectsIntensity?: SeasonalIntensity;
  onEffectsIntensityChange?: (intensity: SeasonalIntensity) => void;
  onHotelIntensityChange?: (intensity: SeasonalIntensity) => Promise<void>;
  surfaces?: SeasonalSurfaceConfig;
  onSurfacesChange?: (surfaces: SeasonalSurfaceConfig) => Promise<void>;
  promoBanner?: SeasonalPromoBannerConfig;
  onPromoBannerChange?: (banner: SeasonalPromoBannerConfig) => Promise<void>;
  showSchedules?: boolean;
}

const SEASON_ICONS: Record<SeasonalTheme, React.ReactNode> = {
  normal: <PaletteIcon fontSize="small" />,
  christmas: <AcUnitIcon fontSize="small" />,
  hari_raya: <NightsStayIcon fontSize="small" />,
  chinese_new_year: <CelebrationIcon fontSize="small" />,
  deepavali: <AutoAwesomeIcon fontSize="small" />,
  new_year: <SparklesIcon fontSize="small" />,
  merdeka: <FlagIcon fontSize="small" />,
};

/**
 * "Appearance" card of SettingsPage: local light/dark mode + backdrop blur,
 * hotel-wide hot-swappable seasonal theme selector, session preview, intensity
 * and surface controls, festive calendar schedules, and local animations toggle.
 */
export function AppearanceCard({
  themeMode,
  onThemeModeChange,
  glassBlur,
  onGlassBlurChange,
  seasonalTheme = DEFAULT_SEASONAL_THEME,
  previewSeason = null,
  onSeasonalThemeChange,
  onPreviewSeason,
  isUpdatingSeason = false,
  canManageSeason = false,
  effectsEnabled = true,
  onEffectsEnabledChange,
  effectsIntensity = DEFAULT_SEASONAL_INTENSITY,
  onEffectsIntensityChange,
  onHotelIntensityChange,
  surfaces = DEFAULT_SEASONAL_SURFACES,
  onSurfacesChange,
  promoBanner = DEFAULT_SEASONAL_PROMO_BANNER,
  onPromoBannerChange,
  showSchedules = false,
}: AppearanceCardProps) {
  const { t } = useTranslation('admin');
  const reduceMotion = useMediaQuery('(prefers-reduced-motion: reduce)');
  const canSwitchSeason = Boolean(canManageSeason && onSeasonalThemeChange);

  return (
    <Card sx={{ mb: 3 }}>
      <CardContent>
        <Box sx={{ display: "flex", alignItems: "center", mb: 2 }}>
          <PaletteIcon sx={{ mr: 1, color: "primary.main" }} />
          <Typography variant="h6" component="h2">{t('settings.tabs.appearance')}</Typography>
        </Box>
        <Divider sx={{ mb: 3 }} />

        <Typography variant="subtitle1" component="h3" gutterBottom sx={{
          fontWeight: "medium"
        }}>
          {t('settings.themeMode')}
        </Typography>
        <Typography variant="body2" gutterBottom sx={{
          color: "text.secondary"
        }}>
          {t('settings.themeModeHint')}
        </Typography>

        <ToggleButtonGroup
          exclusive
          value={themeMode}
          onChange={(_, value: ThemeMode | null) => {
            if (value === "light" || value === "dark")
              onThemeModeChange(value);
          }}
          sx={{ mt: 2 }}
        >
          <ToggleButton value="light" aria-label={t('settings.theme.lightMode')}>
            <Tooltip title={t('settings.theme.lightMode')}>
              <LightModeIcon fontSize="small" />
            </Tooltip>
            <Box component="span" sx={{ ml: 1 }}>
              {t('settings.theme.light')}
            </Box>
          </ToggleButton>
          <ToggleButton value="dark" aria-label={t('settings.theme.darkMode')}>
            <Tooltip title={t('settings.theme.darkMode')}>
              <DarkModeIcon fontSize="small" />
            </Tooltip>
            <Box component="span" sx={{ ml: 1 }}>
              {t('settings.theme.dark')}
            </Box>
          </ToggleButton>
        </ToggleButtonGroup>

        <Divider sx={{ my: 4 }} />

        <Typography variant="subtitle1" component="h3" gutterBottom sx={{
          fontWeight: "medium"
        }}>
          {t('settings.seasonalTheme')}
        </Typography>
        <Typography variant="body2" gutterBottom sx={{
          color: "text.secondary"
        }}>
          {canSwitchSeason
            ? t('settings.seasonalThemeHint')
            : t('settings.seasonalThemeReadOnlyHint')}
        </Typography>

        <Box
          role="group"
          aria-label={t('settings.seasonalTheme')}
          sx={{
            mt: 2,
            display: 'grid',
            gridTemplateColumns: { xs: '1fr', sm: 'repeat(2, minmax(0, 1fr))', lg: 'repeat(3, minmax(0, 1fr))' },
            gap: 1.5,
          }}
        >
          {SEASONAL_THEMES.map((seasonId) => {
            const def = SEASONAL_THEME_REGISTRY[seasonId];
            const selected = seasonalTheme === seasonId;
            const previewing = previewSeason === seasonId;
            return (
              <Box
                key={seasonId}
                sx={{
                  position: 'relative',
                  overflow: 'hidden',
                  display: 'flex',
                  flexDirection: 'column',
                  borderRadius: 2,
                  border: '1px solid',
                  borderColor: selected || previewing ? 'primary.main' : 'divider',
                  bgcolor: selected ? 'var(--hotel-primary-subtle)' : 'var(--hotel-surface-raised)',
                  backgroundImage: `radial-gradient(circle at 92% 16%, color-mix(in srgb, ${def.swatch.primary} ${selected ? '22%' : '11%'}, transparent), transparent 58%)`,
                  boxShadow: selected ? `0 6px 20px -6px color-mix(in srgb, ${def.swatch.primary} 38%, transparent)` : 'none',
                  transition: 'border-color 180ms ease, background-color 180ms ease, box-shadow 180ms ease',
                  '&::before': {
                    content: '""',
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    right: 0,
                    height: 3,
                    background: `linear-gradient(90deg, ${def.swatch.primary}, ${def.swatch.secondary})`,
                    opacity: selected ? 1 : 0.68,
                  },
                }}
              >
                <ButtonBase
                  type="button"
                  aria-pressed={selected}
                  disabled={!canSwitchSeason || isUpdatingSeason}
                  onClick={() => {
                    if (canSwitchSeason && !selected) {
                      void onSeasonalThemeChange?.(seasonId);
                    }
                  }}
                  sx={{
                    display: 'flex',
                    alignItems: 'flex-start',
                    justifyContent: 'space-between',
                    gap: 1.5,
                    pt: 2.25,
                    pb: canSwitchSeason && onPreviewSeason && seasonId !== 'normal' ? 1.15 : 1.85,
                    px: 1.85,
                    width: '100%',
                    textAlign: 'left',
                    flex: 1,
                    '&:hover:not(:disabled)': {
                      bgcolor: selected ? 'transparent' : 'action.hover',
                    },
                    '&.Mui-disabled': {
                      opacity: selected ? 1 : 0.7,
                      cursor: 'default',
                    },
                  }}
                >
                  <Box sx={{ minWidth: 0, flex: 1 }}>
                    <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 0.5 }}>
                      <Box
                        component="span"
                        sx={{
                          display: 'inline-flex',
                          color: selected ? 'primary.main' : 'text.secondary',
                        }}
                      >
                        {SEASON_ICONS[seasonId]}
                      </Box>
                      <Typography variant="subtitle2" sx={{ fontWeight: 700, color: 'text.primary' }}>
                        {t(def.labelKey)}
                      </Typography>
                    </Box>
                    <Typography variant="caption" sx={{ display: 'block', color: 'text.secondary' }}>
                      {t(def.descriptionKey)}
                    </Typography>
                    <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75, mt: 1 }} aria-hidden="true">
                      <Box sx={{ width: 12, height: 12, borderRadius: '50%', bgcolor: def.swatch.surface, border: '1px solid', borderColor: 'divider' }} />
                      <Box sx={{ width: 12, height: 12, borderRadius: '50%', bgcolor: def.swatch.primary }} />
                      <Box sx={{ width: 12, height: 12, borderRadius: '50%', bgcolor: def.swatch.secondary }} />
                    </Box>
                  </Box>
                  {selected && (
                    <CheckIcon fontSize="small" sx={{ color: 'primary.main', flexShrink: 0, mt: 0.25 }} />
                  )}
                </ButtonBase>
                {canSwitchSeason && onPreviewSeason && seasonId !== 'normal' && (
                  <Box
                    sx={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: previewing ? 'space-between' : 'flex-end',
                      px: 1.5,
                      pb: 1,
                    }}
                  >
                    {previewing && (
                      <Typography variant="caption" sx={{ color: 'primary.main', fontWeight: 700 }}>
                        {t('settings.seasonalPreview.badge')}
                      </Typography>
                    )}
                    <Button
                      size="small"
                      variant="text"
                      startIcon={<VisibilityOutlinedIcon fontSize="small" />}
                      onClick={() => onPreviewSeason(seasonId)}
                      sx={{ minHeight: { xs: 44, sm: 32 }, px: 1, fontSize: '0.75rem' }}
                    >
                      {t('settings.seasonalPreview.previewButton')}
                    </Button>
                  </Box>
                )}
              </Box>
            );
          })}
        </Box>

        {onEffectsEnabledChange && (
          <Box sx={{ mt: 2.5 }}>
            <FormControlLabel
              control={
                <Switch
                  checked={effectsEnabled}
                  onChange={(_, checked) => onEffectsEnabledChange(checked)}
                />
              }
              label={t('settings.seasonalEffects')}
            />
            <Typography variant="body2" sx={{ color: 'text.secondary', ml: 0.5 }}>
              {reduceMotion
                ? t('settings.seasonalReducedMotionHint')
                : t('settings.seasonalEffectsHint')}
            </Typography>
          </Box>
        )}

        {effectsEnabled && !reduceMotion && onEffectsIntensityChange && (
          <Box sx={{ mt: 2 }}>
            <Typography variant="body2" sx={{ fontWeight: 600, mb: 1 }}>
              {t('settings.seasonalIntensity.label')}
            </Typography>
            <ToggleButtonGroup
              size="small"
              exclusive
              value={effectsIntensity}
              onChange={(_, val: SeasonalIntensity | null) => {
                if (!val) return;
                onEffectsIntensityChange(val);
                if (canSwitchSeason && onHotelIntensityChange) {
                  void onHotelIntensityChange(val);
                }
              }}
              aria-label={t('settings.seasonalIntensity.label')}
            >
              {SEASONAL_INTENSITIES.map((tier) => (
                <ToggleButton key={tier} value={tier}>
                  {t(`settings.seasonalIntensity.options.${tier}`)}
                </ToggleButton>
              ))}
            </ToggleButtonGroup>
          </Box>
        )}

        {canSwitchSeason && (
          <>
            <SeasonalScopeAndPromoPanel
              surfaces={surfaces}
              onSurfacesChange={onSurfacesChange}
              promoBanner={promoBanner}
              onPromoBannerChange={onPromoBannerChange}
              isUpdating={isUpdatingSeason}
            />
            {showSchedules && <SeasonalSchedulePanel canManage={canSwitchSeason} />}
          </>
        )}

        <Divider sx={{ my: 4 }} />

        <Typography variant="subtitle1" component="h3" gutterBottom sx={{
          fontWeight: "medium",
        }}>
          {t('settings.glassBlur')}
        </Typography>
        <Typography variant="body2" gutterBottom sx={{
          color: "text.secondary"
        }}>
          {t('settings.glassBlurHint')}
        </Typography>

        <Box sx={{ px: 1, mt: 1 }}>
          <Slider
            value={glassBlur}
            onChange={(_, value) => onGlassBlurChange(value as number)}
            min={MIN_GLASS_BLUR_PX}
            max={MAX_GLASS_BLUR_PX}
            step={1}
            marks={[
              { value: MIN_GLASS_BLUR_PX, label: '0' },
              { value: DEFAULT_GLASS_BLUR_PX, label: `${DEFAULT_GLASS_BLUR_PX}px` },
              { value: MAX_GLASS_BLUR_PX, label: `${MAX_GLASS_BLUR_PX}px` },
            ]}
            valueLabelDisplay="auto"
            valueLabelFormat={(value) => `${value}px`}
            aria-label={t('settings.glassBlur')}
          />
        </Box>
      </CardContent>
    </Card>
  );
}

export default AppearanceCard;
