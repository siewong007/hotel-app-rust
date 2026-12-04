import React from 'react';
import { Box, IconButton, Tooltip, Typography } from '@mui/material';
import LogoutIcon from '@mui/icons-material/Logout';
import SearchIcon from '@mui/icons-material/Search';
import { useAuth } from '../../auth/AuthContext';
import { LANDING_PAGE_PATH } from '../../guest/guestDocumentPaths';
import { useTranslation } from '../../i18n';
import { LanguageSwitcher } from '../common/LanguageSwitcher';
import { SeasonalThemeSwitcher } from './SeasonalThemeSwitcher';
import { FullscreenToggle } from './FullscreenToggle';
import { Breadcrumbs, CurrentPageTitle } from './Breadcrumbs';
import { useCommandPalette } from './CommandPalette';
import { NotificationCenter } from './NotificationCenter';
import { UserMenu } from './UserMenu';

/**
 * The staff shell's 56px header: breadcrumbs on the left (current page title
 * below `sm`, where the trail does not fit); command-palette trigger,
 * notification bell, language, fullscreen (browser only), account menu and a
 * one-tap sign-out on the right. Phones slim the right side to a search icon, the bell, the same
 * language globe as desktop (icon-only menu), fullscreen (browser only),
 * the avatar and the one-tap sign-out icon; the page title gives way with an
 * ellipsis so the controls fit a 320px bar. Below `sm` navigation lives in the bottom bar
 * and from `sm` up in the sidebar rail, so the header carries no menu button
 * at any width.
 */
export const AppTopbar: React.FC = () => {
  const { open: openPalette } = useCommandPalette();
  const { logout } = useAuth();
  const { t: tNav } = useTranslation('nav');

  // The one logout control: end the session, then leave the staff document for
  // the public landing page. `logout` waits for the server before navigating
  // and ignores a second tap while it does.
  const handleLogout = () => {
    void logout({ redirectTo: LANDING_PAGE_PATH });
  };
  const logoutLabel = tNav('userMenu.logout');

  return (
    <Box
      component="header"
      data-seasonal-header="true"
      sx={(theme) => ({
        height: 56,
        px: { xs: 1.5, sm: 2.5 },
        display: 'flex',
        alignItems: 'center',
        gap: { xs: 0.5, sm: 1.5 },
        bgcolor: 'background.paper',
        borderBottom: '1px solid',
        borderColor: 'divider',
        position: 'sticky',
        top: 0,
        zIndex: theme.zIndex.appBar,
      })}
    >
      <Box sx={{ display: { xs: 'flex', sm: 'none' }, minWidth: 0, flex: 1 }}>
        <CurrentPageTitle />
      </Box>
      <Box sx={{ display: { xs: 'none', sm: 'block' }, minWidth: 0, flex: 1 }}>
        <Breadcrumbs />
      </Box>

      {/* Command-palette trigger: field-style ≥sm; on phones the compact
          search icon below stands in for it. */}
      <Box
        component="button"
        type="button"
        aria-label={tNav('aria.search')}
        onClick={openPalette}
        sx={{
          display: { xs: 'none', sm: 'flex' },
          alignItems: 'center',
          gap: 1.25,
          width: 'min(320px, 100%)',
          height: 40,
          px: 1.75,
          borderRadius: 2.5,
          border: '1px solid',
          borderColor: 'divider',
          bgcolor: 'action.hover',
          color: 'text.secondary',
          fontFamily: 'inherit',
          cursor: 'text',
          flexShrink: 0,
          '&:hover': { borderColor: 'text.disabled' },
        }}
      >
        <SearchIcon sx={{ fontSize: 18, color: 'text.secondary' }} />
        <Typography
          sx={{
            fontSize: '0.84rem',
            flex: 1,
            textAlign: 'left',
            color: 'text.secondary',
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
        >
          {tNav('aria.search')}
        </Typography>
        <Box
          sx={{
            fontFamily: 'monospace',
            fontSize: '0.66rem',
            px: 0.875,
            py: '2px',
            borderRadius: 0.75,
            bgcolor: 'background.paper',
            color: 'text.secondary',
            fontWeight: 600,
          }}
        >
          ⌘K
        </Box>
      </Box>

      {/* Phone-only search affordance — the compact stand-in for the ≥sm
          palette field, keeping Search one tap away on the smallest bars. */}
      <IconButton
        aria-label={tNav('aria.search')}
        onClick={openPalette}
        sx={{ display: { xs: 'inline-flex', sm: 'none' }, flexShrink: 0 }}
      >
        <SearchIcon fontSize="small" />
      </IconButton>
      <NotificationCenter />
      {/* Language globe at every width: the same icon-menu switcher as
          desktop (same `setLocale`, same persistence), so phones reach it
          from the bar instead of the More sheet. With the one-tap sign-out
          icon below, the phone bar carries five icons; the title above is
          the only flexible item and ellipsizes on a 320px screen. */}
      <Box sx={{ display: 'inline-flex', flexShrink: 0 }}>
        <LanguageSwitcher color="inherit" size="small" />
      </Box>
      <SeasonalThemeSwitcher />
      <FullscreenToggle />
      <UserMenu variant="avatar" />
      <Tooltip title={logoutLabel}>
        <IconButton
          aria-label={logoutLabel}
          onClick={handleLogout}
          sx={{
            flexShrink: 0,
            color: 'text.secondary',
          }}
        >
          <LogoutIcon fontSize="small" />
        </IconButton>
      </Tooltip>
    </Box>
  );
};
