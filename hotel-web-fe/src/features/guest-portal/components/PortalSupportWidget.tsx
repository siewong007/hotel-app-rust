import { useEffect, useRef } from 'react';
import CloseRoundedIcon from '@mui/icons-material/CloseRounded';
import SupportAgentOutlinedIcon from '@mui/icons-material/SupportAgentOutlined';
import { Box, Fab, IconButton, Paper, Portal, Slide, Typography, useMediaQuery, useTheme } from '@mui/material';
import { useTranslation } from '../../../i18n';
import { useOptionalSeasonalTheme } from '../../../router/SeasonalThemeContext';
import { resolveGuestBrandAccent } from '../../../theme';
import { PortalSupportTab } from './PortalSupportTab';

const WIDGET_Z_INDEX = 1200;
const FAB_MOBILE_BOTTOM = 'calc(96px + env(safe-area-inset-bottom, 0px))';

interface PortalSupportWidgetProps {
  token: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  hideFabOnPhone?: boolean;
}

/**
 * Floating, dockable support panel. A launcher bubble sits at the bottom-right of
 * every guest-portal page; opening it reveals the full support experience
 * (conversation list + thread + intake) inside a docked card. The panel reuses
 * {@link PortalSupportTab} unchanged so all conversation logic lives in one place.
 *
 * On phones the launcher is an icon-only bubble and the panel opens as a
 * full-screen sheet, so it never floats awkwardly over — and partially blocks —
 * the page content. From tablet up it becomes a docked bottom-right card.
 */
export function PortalSupportWidget({
  token,
  open,
  onOpenChange,
  hideFabOnPhone = false,
}: PortalSupportWidgetProps) {
  const { t } = useTranslation('guestPortal');
  const { seasonalTheme } = useOptionalSeasonalTheme();
  const brand = resolveGuestBrandAccent(seasonalTheme);
  const theme = useTheme();
  const isPhone = useMediaQuery(theme.breakpoints.down('sm'));
  const closeButtonRef = useRef<HTMLButtonElement>(null);

  // Escape closes the panel; matches the dismiss affordance guests expect from a chat widget.
  useEffect(() => {
    if (!open) return undefined;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onOpenChange(false);
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [open, onOpenChange]);

  return (
    // Portal to <body> so position:fixed is relative to the viewport, not the
    // shell's #guest-portal-main, which retains a transform (animation fill-mode)
    // and would otherwise become the containing block — misplacing/clipping the
    // panel in Safari.
    <Portal>
      <Fab
        variant={isPhone ? 'circular' : 'extended'}
        aria-label={t('support.widgetOpen')}
        aria-expanded={open}
        onClick={() => onOpenChange(true)}
        sx={{
          position: 'fixed',
          // Lifted above the mobile bottom navigation (present below md); tucked to the corner on desktop.
          right: { xs: 16, md: 24 },
          bottom: { xs: FAB_MOBILE_BOTTOM, md: 24 },
          zIndex: WIDGET_Z_INDEX,
          display: open ? 'none' : hideFabOnPhone ? { xs: 'none', md: 'inline-flex' } : 'inline-flex',
          textTransform: 'none',
          fontWeight: 700,
          bgcolor: 'var(--hotel-primary)',
          color: 'var(--hotel-on-primary)',
          boxShadow: 'var(--hotel-shadow-md)',
          '&:hover': { bgcolor: 'var(--hotel-primary-hover)' },
        }}
      >
        <SupportAgentOutlinedIcon sx={{ mr: isPhone ? 0 : 1 }} />
        {isPhone ? null : t('support.widgetTitle')}
      </Fab>
      <Slide
        in={open}
        direction="up"
        mountOnEnter
        unmountOnExit
        // Focus once the enter transition has mounted the panel; at plain
        // effect time the close button does not exist yet under mountOnEnter.
        onEntered={() => closeButtonRef.current?.focus()}
      >
        <Paper
          elevation={12}
          role="dialog"
          aria-modal={isPhone ? true : false}
          aria-label={t('support.dialogAria')}
          sx={{
            position: 'fixed',
            zIndex: WIDGET_Z_INDEX,
            // Phone: full-screen sheet. Tablet/desktop: docked bottom-right card.
            top: { xs: 0, sm: 'auto' },
            right: { xs: 0, sm: 24 },
            bottom: { xs: 0, sm: 84, md: 24 },
            left: { xs: 0, sm: 'auto' },
            width: { xs: 'auto', sm: 'min(94vw, 720px)' },
            height: { xs: 'auto', sm: 'min(80vh, 620px)' },
            display: 'flex',
            flexDirection: 'column',
            overflow: 'hidden',
            borderRadius: { xs: 0, sm: 3 },
            border: { xs: 'none', sm: '1px solid var(--hotel-border)' },
            boxShadow: { xs: 'none', sm: 'var(--hotel-shadow-lg)' },
          }}
        >
          <Box
            sx={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              px: 2,
              py: 1.25,
              // Respect the notch/status bar when the sheet is full-screen on phones.
              pt: { xs: 'max(12px, env(safe-area-inset-top))', sm: 1.25 },
              bgcolor: brand.bg,
              color: brand.text,
              flexShrink: 0,
            }}
          >
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
              <SupportAgentOutlinedIcon fontSize="small" />
              <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
                {t('support.widgetTitle')}
              </Typography>
            </Box>
            <IconButton
              ref={closeButtonRef}
              onClick={() => onOpenChange(false)}
              aria-label={t('support.widgetClose')}
              size="small"
              sx={{ minWidth: 44, minHeight: 44, color: brand.text, '&:hover': { bgcolor: brand.hover } }}
            >
              <CloseRoundedIcon />
            </IconButton>
          </Box>

          <Box sx={{ flex: 1, minHeight: 0, overflowY: 'auto', p: { xs: 2, md: 2.5 }, bgcolor: 'var(--hotel-surface-raised)' }}>
            <PortalSupportTab token={token} />
          </Box>
        </Paper>
      </Slide>
    </Portal>
  );
}

export default PortalSupportWidget;
