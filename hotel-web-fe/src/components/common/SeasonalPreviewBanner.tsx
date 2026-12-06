import { Box, Button, Chip, Typography } from '@mui/material';
import VisibilityOutlinedIcon from '@mui/icons-material/VisibilityOutlined';
import OpenInNewOutlinedIcon from '@mui/icons-material/OpenInNewOutlined';
import PublishOutlinedIcon from '@mui/icons-material/PublishOutlined';
import CloseOutlinedIcon from '@mui/icons-material/CloseOutlined';
import { useTranslation } from '../../i18n';
import { useOptionalSeasonalTheme } from '../../router/SeasonalThemeContext';
import { SEASONAL_THEME_REGISTRY } from '../../theme';

/**
 * Sticky session-only banner displayed only to an administrator previewing a
 * seasonal theme before publishing it hotel-wide.
 */
export function SeasonalPreviewBanner() {
  const {
    previewSeason,
    publishPreview,
    clearPreview,
    isUpdatingSeason,
  } = useOptionalSeasonalTheme();
  const { t } = useTranslation('admin');

  if (!previewSeason || !clearPreview) return null;

  const def = SEASONAL_THEME_REGISTRY[previewSeason];
  const label = t(def.labelKey);

  return (
    <Box
      role="region"
      aria-label={t('settings.seasonalPreview.bannerAria')}
      data-testid="seasonal-preview-banner"
      sx={{
        display: 'flex',
        flexWrap: 'wrap',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: 1.5,
        px: { xs: 2, sm: 3 },
        py: 1,
        bgcolor: 'color-mix(in srgb, var(--hotel-primary) 12%, var(--hotel-surface))',
        borderBottom: '1px solid var(--hotel-primary-border)',
        '@media print': { display: 'none' },
      }}
    >
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, minWidth: 0 }}>
        <VisibilityOutlinedIcon fontSize="small" sx={{ color: 'primary.main' }} />
        <Chip
          size="small"
          color="primary"
          label={t('settings.seasonalPreview.badge')}
          sx={{ fontWeight: 700 }}
        />
        <Typography variant="body2" sx={{ fontWeight: 600, color: 'text.primary' }}>
          {t('settings.seasonalPreview.activeText', { season: label })}
        </Typography>
      </Box>

      <Box sx={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 1 }}>
        <Button
          size="small"
          variant="outlined"
          component="a"
          href={`/salim-inn/index.html?season=${encodeURIComponent(previewSeason)}`}
          target="_blank"
          rel="noopener noreferrer"
          startIcon={<OpenInNewOutlinedIcon fontSize="small" />}
        >
          {t('settings.seasonalPreview.open3d')}
        </Button>
        {publishPreview && (
          <Button
            size="small"
            variant="contained"
            disabled={isUpdatingSeason}
            startIcon={<PublishOutlinedIcon fontSize="small" />}
            onClick={() => void publishPreview()}
          >
            {t('settings.seasonalPreview.publish')}
          </Button>
        )}
        <Button
          size="small"
          color="inherit"
          startIcon={<CloseOutlinedIcon fontSize="small" />}
          onClick={clearPreview}
        >
          {t('settings.seasonalPreview.exit')}
        </Button>
      </Box>
    </Box>
  );
}
