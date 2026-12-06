import { useState } from 'react';
import {
  Box,
  Button,
  Checkbox,
  FormControlLabel,
  FormGroup,
  Switch,
  TextField,
  Typography,
} from '@mui/material';
import { useTranslation } from '../../../../i18n';
import {
  SEASONAL_SURFACES,
  type SeasonalPromoBannerConfig,
  type SeasonalSurface,
  type SeasonalSurfaceConfig,
} from '../../../../theme';

interface SeasonalScopeAndPromoPanelProps {
  surfaces: SeasonalSurfaceConfig;
  onSurfacesChange?: (next: SeasonalSurfaceConfig) => Promise<void>;
  promoBanner: SeasonalPromoBannerConfig;
  onPromoBannerChange?: (next: SeasonalPromoBannerConfig) => Promise<void>;
  isUpdating?: boolean;
}

export function SeasonalScopeAndPromoPanel({
  surfaces,
  onSurfacesChange,
  promoBanner,
  onPromoBannerChange,
  isUpdating = false,
}: SeasonalScopeAndPromoPanelProps) {
  const { t } = useTranslation('admin');
  const [bannerDraft, setBannerDraft] = useState<SeasonalPromoBannerConfig>(promoBanner);
  const [prevPromoBanner, setPrevPromoBanner] = useState<SeasonalPromoBannerConfig>(promoBanner);

  if (promoBanner !== prevPromoBanner) {
    setPrevPromoBanner(promoBanner);
    setBannerDraft(promoBanner);
  }

  const handleSurfaceToggle = (surface: SeasonalSurface, checked: boolean) => {
    if (!onSurfacesChange) return;
    void onSurfacesChange({ ...surfaces, [surface]: checked });
  };

  const handleBannerSave = () => {
    if (!onPromoBannerChange) return;
    void onPromoBannerChange(bannerDraft);
  };

  return (
    <Box sx={{ mt: 3, display: 'grid', gridTemplateColumns: { xs: '1fr', lg: '1fr 1fr' }, gap: 2.5 }}>
      {onSurfacesChange && (
        <Box
          sx={{
            p: 2,
            borderRadius: 2,
            border: '1px solid',
            borderColor: 'divider',
            bgcolor: 'var(--hotel-surface-sunken)',
          }}
        >
          <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 0.5 }}>
            {t('settings.seasonalSurfaces.title')}
          </Typography>
          <Typography variant="caption" sx={{ display: 'block', color: 'text.secondary', mb: 1.5 }}>
            {t('settings.seasonalSurfaces.hint')}
          </Typography>
          <FormGroup>
            {SEASONAL_SURFACES.map((surfaceKey) => (
              <FormControlLabel
                key={surfaceKey}
                control={
                  <Checkbox
                    size="small"
                    disabled={isUpdating}
                    checked={surfaces[surfaceKey]}
                    onChange={(_, checked) => handleSurfaceToggle(surfaceKey, checked)}
                  />
                }
                label={t(`settings.seasonalSurfaces.items.${surfaceKey}`)}
              />
            ))}
          </FormGroup>
        </Box>
      )}

      {onPromoBannerChange && (
        <Box
          sx={{
            p: 2,
            borderRadius: 2,
            border: '1px solid',
            borderColor: 'divider',
            bgcolor: 'var(--hotel-surface-sunken)',
          }}
        >
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 0.5 }}>
            <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
              {t('settings.seasonalBanner.title')}
            </Typography>
            <Switch
              size="small"
              disabled={isUpdating}
              checked={bannerDraft.enabled}
              onChange={(_, checked) => {
                const next = { ...bannerDraft, enabled: checked };
                setBannerDraft(next);
                void onPromoBannerChange(next);
              }}
              slotProps={{ input: { 'aria-label': t('settings.seasonalBanner.title') } }}
            />
          </Box>
          <Typography variant="caption" sx={{ display: 'block', color: 'text.secondary', mb: 1.5 }}>
            {t('settings.seasonalBanner.hint')}
          </Typography>

          <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1.25 }}>
            <TextField
              size="small"
              label={t('settings.seasonalBanner.messageLabel')}
              value={bannerDraft.custom_message}
              onChange={(e) => setBannerDraft((prev) => ({ ...prev, custom_message: e.target.value }))}
              slotProps={{ htmlInput: { maxLength: 240 } }}
            />
            <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' }, gap: 1.25 }}>
              <TextField
                size="small"
                label={t('settings.seasonalBanner.promoCodeLabel')}
                value={bannerDraft.promo_code}
                onChange={(e) =>
                  setBannerDraft((prev) => ({ ...prev, promo_code: e.target.value.toUpperCase() }))
                }
                slotProps={{ htmlInput: { maxLength: 40 } }}
              />
              <TextField
                size="small"
                label={t('settings.seasonalBanner.ctaLabel')}
                value={bannerDraft.cta_label}
                onChange={(e) => setBannerDraft((prev) => ({ ...prev, cta_label: e.target.value }))}
                slotProps={{ htmlInput: { maxLength: 60 } }}
              />
            </Box>
            <Box sx={{ display: 'flex', justifyContent: 'flex-end' }}>
              <Button
                size="small"
                variant="outlined"
                disabled={isUpdating}
                onClick={handleBannerSave}
              >
                {t('settings.seasonalBanner.saveButton')}
              </Button>
            </Box>
          </Box>
        </Box>
      )}
    </Box>
  );
}
