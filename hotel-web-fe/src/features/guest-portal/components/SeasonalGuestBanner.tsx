import { useState } from 'react';
import { Box, Button, Chip, Container, IconButton, Typography } from '@mui/material';
import CelebrationOutlinedIcon from '@mui/icons-material/CelebrationOutlined';
import CloseOutlinedIcon from '@mui/icons-material/CloseOutlined';
import { Link } from '../../../router';
import { useAuth } from '../../../auth/AuthContext';
import { useTranslation } from '../../../i18n';
import { useOptionalSeasonalTheme } from '../../../router/SeasonalThemeContext';
import { DEFAULT_SEASONAL_PROMO_BANNER } from '../../../theme';

const DISMISS_KEY = 'seasonalGuestBannerDismissed';

/**
 * Dismissible seasonal greeting & promotional offer strip on guest portal pages.
 * Never rendered inside invoices, PaperIsland, or print layouts.
 */
export function SeasonalGuestBanner() {
  const { isAuthenticated, user } = useAuth();
  const { seasonalTheme, promoBanner = DEFAULT_SEASONAL_PROMO_BANNER } = useOptionalSeasonalTheme();
  const { t } = useTranslation('guestPortal');
  const [dismissedSeason, setDismissedSeason] = useState<string | null>(() => {
    try {
      return window.sessionStorage.getItem(DISMISS_KEY);
    } catch {
      return null;
    }
  });

  if (seasonalTheme === 'normal' || !promoBanner.enabled || dismissedSeason === seasonalTheme) {
    return null;
  }

  const headline =
    promoBanner.custom_message.trim() ||
    t(`seasonalBanner.greetings.${seasonalTheme}`);
  const ctaText = promoBanner.cta_label.trim() || t('seasonalBanner.defaultCta');
  const targetUrl = promoBanner.promo_code
    ? `/guest-portal?view=booking&promo=${encodeURIComponent(promoBanner.promo_code)}`
    : isAuthenticated && user?.user_type === 'guest'
      ? '/guest-portal?section=offers'
      : '/offers';

  const handleDismiss = () => {
    setDismissedSeason(seasonalTheme);
    try {
      window.sessionStorage.setItem(DISMISS_KEY, seasonalTheme);
    } catch {
      // ignore
    }
  };

  return (
    <Container
      maxWidth="lg"
      sx={{
        pt: 2,
        '@media print': { display: 'none' },
      }}
    >
      <Box
        data-testid="seasonal-guest-banner"
        sx={{
          display: 'flex',
          flexWrap: 'wrap',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 1.5,
          px: 2.25,
          py: 1.25,
          borderRadius: 2.5,
          border: '1px solid var(--hotel-primary-border)',
          bgcolor: 'var(--hotel-primary-subtle)',
        }}
      >
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.25, minWidth: 0, flex: '1 1 260px' }}>
          <CelebrationOutlinedIcon fontSize="small" sx={{ color: 'primary.main', flexShrink: 0 }} />
          <Typography variant="body2" sx={{ fontWeight: 600, color: 'text.primary' }}>
            {headline}
          </Typography>
          {promoBanner.promo_code && (
            <Chip
              size="small"
              color="primary"
              variant="outlined"
              label={t('seasonalBanner.codeChip', { code: promoBanner.promo_code })}
              sx={{ fontWeight: 700 }}
            />
          )}
        </Box>

        <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75 }}>
          <Button
            component={Link}
            to={targetUrl}
            size="small"
            variant="contained"
            disableElevation
          >
            {ctaText}
          </Button>
          <IconButton
            size="small"
            aria-label={t('seasonalBanner.dismissAria')}
            onClick={handleDismiss}
          >
            <CloseOutlinedIcon fontSize="small" />
          </IconButton>
        </Box>
      </Box>
    </Container>
  );
}
