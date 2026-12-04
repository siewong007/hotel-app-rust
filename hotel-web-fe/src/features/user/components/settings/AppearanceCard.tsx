import React from "react";
import {
  Box,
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
  LightMode as LightModeIcon,
  NightsStay as NightsStayIcon,
  Palette as PaletteIcon,
} from "@mui/icons-material";

import {
  DEFAULT_SEASONAL_THEME,
  SEASONAL_THEME_REGISTRY,
  SEASONAL_THEMES,
  type SeasonalTheme,
  type ThemeMode,
} from "../../../../theme";
import {
  DEFAULT_GLASS_BLUR_PX,
  MAX_GLASS_BLUR_PX,
  MIN_GLASS_BLUR_PX,
} from "../../../../theme/glassBlur";
import { useTranslation } from "../../../../i18n";

interface AppearanceCardProps {
  themeMode: ThemeMode;
  onThemeModeChange: (mode: ThemeMode) => void;
  glassBlur: number;
  onGlassBlurChange: (px: number) => void;
  seasonalTheme?: SeasonalTheme;
  onSeasonalThemeChange?: (season: SeasonalTheme) => Promise<void> | void;
  isUpdatingSeason?: boolean;
  canManageSeason?: boolean;
  effectsEnabled?: boolean;
  onEffectsEnabledChange?: (enabled: boolean) => void;
}

const SEASON_ICONS: Record<SeasonalTheme, React.ReactNode> = {
  normal: <PaletteIcon fontSize="small" />,
  christmas: <AcUnitIcon fontSize="small" />,
  hari_raya: <NightsStayIcon fontSize="small" />,
  chinese_new_year: <CelebrationIcon fontSize="small" />,
  deepavali: <AutoAwesomeIcon fontSize="small" />,
};

/**
 * "Appearance" card of SettingsPage: local light/dark mode + backdrop blur,
 * hotel-wide hot-swappable seasonal theme selector, and local festive-effects
 * toggle.
 */
export function AppearanceCard({
  themeMode,
  onThemeModeChange,
  glassBlur,
  onGlassBlurChange,
  seasonalTheme = DEFAULT_SEASONAL_THEME,
  onSeasonalThemeChange,
  isUpdatingSeason = false,
  canManageSeason = false,
  effectsEnabled = true,
  onEffectsEnabledChange,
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
            return (
              <ButtonBase
                key={seasonId}
                type="button"
                aria-pressed={selected}
                disabled={!canSwitchSeason || isUpdatingSeason}
                onClick={() => {
                  if (canSwitchSeason && !selected) {
                    void onSeasonalThemeChange?.(seasonId);
                  }
                }}
                sx={{
                  position: 'relative',
                  overflow: 'hidden',
                  display: 'flex',
                  alignItems: 'flex-start',
                  justifyContent: 'space-between',
                  gap: 1.5,
                  pt: 2.25,
                  pb: 1.85,
                  px: 1.85,
                  borderRadius: 2,
                  textAlign: 'left',
                  border: '1px solid',
                  borderColor: selected ? 'primary.main' : 'divider',
                  bgcolor: selected ? 'var(--hotel-primary-subtle)' : 'var(--hotel-surface-raised)',
                  backgroundImage: `radial-gradient(circle at 92% 16%, color-mix(in srgb, ${def.swatch.primary} ${selected ? '22%' : '11%'}, transparent), transparent 58%)`,
                  boxShadow: selected ? `0 6px 20px -6px color-mix(in srgb, ${def.swatch.primary} 38%, transparent)` : 'none',
                  transition: 'border-color 180ms ease, background-color 180ms ease, transform 180ms ease, box-shadow 180ms ease',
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
                  '&:hover:not(:disabled)': {
                    transform: 'translateY(-1px)',
                    borderColor: 'primary.main',
                    bgcolor: selected ? 'var(--hotel-primary-subtle)' : 'action.hover',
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
