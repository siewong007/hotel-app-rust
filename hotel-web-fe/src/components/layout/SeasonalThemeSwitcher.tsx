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
  SEASONAL_THEME_REGISTRY,
  SEASONAL_THEMES,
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
 * Compact topbar menu for administrators to hot-swap the hotel-wide seasonal
 * theme (and toggle local festive effects) from any screen. Hidden on phones
 * (< sm) to preserve the 5-icon mobile topbar budget, and hidden for staff
 * without settings permissions.
 */
export const SeasonalThemeSwitcher: React.FC = () => {
  const { hasPermission, hasRole } = useAuth();
  const {
    seasonalTheme,
    onSeasonalThemeChange,
    isUpdatingSeason,
    effectsEnabled,
    onEffectsEnabledChange,
  } = useOptionalSeasonalTheme();
  const { t } = useTranslation('nav');
  const { t: tAdmin } = useTranslation('admin');
  const [anchorEl, setAnchorEl] = useState<HTMLElement | null>(null);

  const canManageSeason = Boolean(
    hasPermission?.('settings:update') ||
      hasPermission?.('settings:manage') ||
      hasRole?.('manager'),
  );

  if (!canManageSeason || !onSeasonalThemeChange) {
    return null;
  }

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
        {SEASONAL_THEMES.map((seasonId) => {
          const def = SEASONAL_THEME_REGISTRY[seasonId];
          const selected = seasonalTheme === seasonId;
          return (
            <MenuItem
              key={seasonId}
              selected={selected}
              onClick={() => {
                setAnchorEl(null);
                if (!selected) {
                  void onSeasonalThemeChange(seasonId);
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
        <Divider />
        <MenuItem
          onClick={() => onEffectsEnabledChange(!effectsEnabled)}
        >
          <ListItemText primary={t('topbar.seasonalEffects')} />
          <Switch
            size="small"
            edge="end"
            checked={effectsEnabled}
            slotProps={{ input: { 'aria-label': t('topbar.seasonalEffects') } }}
          />
        </MenuItem>
      </Menu>
    </Box>
  );
};
