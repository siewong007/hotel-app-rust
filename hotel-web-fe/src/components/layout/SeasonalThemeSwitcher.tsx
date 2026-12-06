import React, { useState } from 'react';
import {
  Box,
  Divider,
  IconButton,
  ListItemIcon,
  ListItemText,
  Menu,
  MenuItem,
  Switch,
  ToggleButton,
  ToggleButtonGroup,
  Tooltip,
} from '@mui/material';
import AcUnitIcon from '@mui/icons-material/AcUnit';
import AutoAwesomeIcon from '@mui/icons-material/AutoAwesome';
import CelebrationIcon from '@mui/icons-material/Celebration';
import CheckIcon from '@mui/icons-material/Check';
import FlagIcon from '@mui/icons-material/Flag';
import NightsStayIcon from '@mui/icons-material/NightsStay';
import PaletteOutlinedIcon from '@mui/icons-material/PaletteOutlined';
import SparklesIcon from '@mui/icons-material/AutoFixHigh';
import { useAuth } from '../../auth/AuthContext';
import { useTranslation } from '../../i18n';
import { useOptionalSeasonalTheme } from '../../router/SeasonalThemeContext';
import {
  DEFAULT_SEASONAL_INTENSITY,
  SEASONAL_INTENSITIES,
  SEASONAL_THEME_REGISTRY,
  SEASONAL_THEMES,
  type SeasonalIntensity,
  type SeasonalTheme,
} from '../../theme/seasons';

const SEASON_TRIGGERS: Record<SeasonalTheme, React.ReactNode> = {
  normal: <PaletteOutlinedIcon fontSize="small" />,
  christmas: <AcUnitIcon fontSize="small" />,
  hari_raya: <NightsStayIcon fontSize="small" />,
  chinese_new_year: <CelebrationIcon fontSize="small" />,
  deepavali: <AutoAwesomeIcon fontSize="small" />,
  new_year: <SparklesIcon fontSize="small" />,
  merdeka: <FlagIcon fontSize="small" />,
};

/**
 * Compact topbar menu for hot-swapping the hotel-wide seasonal theme (admins
 * & managers) and toggling local festive animations / intensity (all staff
 * whenever a festival is active). Hidden on phones (< sm) where MobileMoreSheet
 * exposes the toggle to preserve the 5-icon mobile topbar budget.
 */
export const SeasonalThemeSwitcher: React.FC = () => {
  const { hasPermission, hasRole } = useAuth();
  const {
    seasonalTheme,
    liveSeasonalTheme,
    onSeasonalThemeChange,
    isUpdatingSeason,
    effectsEnabled,
    onEffectsEnabledChange,
    effectsIntensity = DEFAULT_SEASONAL_INTENSITY,
    onEffectsIntensityChange,
  } = useOptionalSeasonalTheme();
  const { t } = useTranslation('nav');
  const { t: tAdmin } = useTranslation('admin');
  const [anchorEl, setAnchorEl] = useState<HTMLElement | null>(null);

  const canManageSeason = Boolean(
    onSeasonalThemeChange &&
      (hasPermission?.('settings:update') ||
        hasPermission?.('settings:manage') ||
        hasRole?.('manager')),
  );

  // Non-admin staff only see this control when a festive season is active so
  // they can mute or dial down ambient effects without needing Settings access.
  if (!canManageSeason && seasonalTheme === 'normal') {
    return null;
  }

  const activeLiveSeason = liveSeasonalTheme ?? seasonalTheme;
  const open = Boolean(anchorEl);
  const label = t('topbar.seasonalTheme');

  return (
    <Box sx={{ display: { xs: 'none', sm: 'inline-flex' }, flexShrink: 0 }}>
      <Tooltip title={label}>
        <IconButton
          size="small"
          aria-label={label}
          aria-haspopup="menu"
          aria-expanded={open}
          aria-controls={open ? 'seasonal-theme-menu' : undefined}
          disabled={isUpdatingSeason}
          onClick={(event) => setAnchorEl(event.currentTarget)}
          sx={{
            color: seasonalTheme === 'normal' ? 'text.secondary' : 'primary.main',
          }}
        >
          {SEASON_TRIGGERS[seasonalTheme]}
        </IconButton>
      </Tooltip>
      <Menu
        id="seasonal-theme-menu"
        anchorEl={anchorEl}
        open={open}
        onClose={() => setAnchorEl(null)}
        anchorOrigin={{ vertical: 'bottom', horizontal: 'right' }}
        transformOrigin={{ vertical: 'top', horizontal: 'right' }}
        slotProps={{ list: { 'aria-label': label } }}
      >
        {canManageSeason &&
          SEASONAL_THEMES.map((seasonId) => {
            const def = SEASONAL_THEME_REGISTRY[seasonId];
            const selected = activeLiveSeason === seasonId;
            return (
              <MenuItem
                key={seasonId}
                selected={selected}
                onClick={() => {
                  setAnchorEl(null);
                  if (!selected) {
                    void onSeasonalThemeChange?.(seasonId);
                  }
                }}
              >
                <ListItemIcon sx={{ minWidth: 28 }}>
                  <Box
                    aria-hidden="true"
                    sx={{
                      width: 12,
                      height: 12,
                      borderRadius: '50%',
                      bgcolor: def.swatch.primary,
                      border: '1px solid',
                      borderColor: 'divider',
                    }}
                  />
                </ListItemIcon>
                <ListItemText primary={tAdmin(def.labelKey)} />
                {selected && <CheckIcon fontSize="small" sx={{ ml: 2, color: 'primary.main' }} />}
              </MenuItem>
            );
          })}
        {canManageSeason && <Divider />}
        <MenuItem onClick={() => onEffectsEnabledChange(!effectsEnabled)}>
          <ListItemText primary={t('topbar.seasonalEffects')} />
          <Switch
            size="small"
            edge="end"
            checked={effectsEnabled}
            onClick={(event) => event.stopPropagation()}
            onChange={(_, checked) => onEffectsEnabledChange(checked)}
            slotProps={{ input: { 'aria-label': t('topbar.seasonalEffects') } }}
          />
        </MenuItem>
        {effectsEnabled && onEffectsIntensityChange && (
          <Box sx={{ px: 2, pt: 0.75, pb: 1.25 }}>
            <ToggleButtonGroup
              size="small"
              exclusive
              fullWidth
              value={effectsIntensity}
              onChange={(_, val: SeasonalIntensity | null) => {
                if (val) onEffectsIntensityChange(val);
              }}
              aria-label={tAdmin('settings.seasonalIntensity.label')}
            >
              {SEASONAL_INTENSITIES.map((tier) => (
                <ToggleButton key={tier} value={tier} sx={{ textTransform: 'none', py: 0.35, fontSize: '0.75rem' }}>
                  {tAdmin(`settings.seasonalIntensity.options.${tier}`)}
                </ToggleButton>
              ))}
            </ToggleButtonGroup>
          </Box>
        )}
      </Menu>
    </Box>
  );
};
