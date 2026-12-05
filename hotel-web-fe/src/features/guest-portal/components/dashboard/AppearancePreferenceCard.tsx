import {
  Box,
  Card,
  CardContent,
  Divider,
  FormControlLabel,
  Radio,
  RadioGroup,
  Switch,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from '@mui/material';
import { useGuestThemePreference } from '../../theme/guestThemePreference';
import type { GuestThemePreference } from '../../theme/guestTokens';
import { useOptionalSeasonalTheme } from '../../../../router/SeasonalThemeContext';
import {
  DEFAULT_SEASONAL_INTENSITY,
  SEASONAL_INTENSITIES,
  type SeasonalIntensity,
} from '../../../../theme';
import { useTranslation } from '../../../../i18n';

/**
 * Appearance preference (System / Light / Dark + local festive animations
 * and intensity selector during active seasons) for the guest portal.
 */
export function AppearancePreferenceCard() {
  const themePreference = useGuestThemePreference();
  const {
    seasonalTheme,
    effectsEnabled,
    onEffectsEnabledChange,
    effectsIntensity = DEFAULT_SEASONAL_INTENSITY,
    onEffectsIntensityChange,
  } = useOptionalSeasonalTheme();
  const { t } = useTranslation('guestPortal');
  const { t: tAdmin } = useTranslation('admin');
  if (!themePreference) return null;
  const { preference, onPreferenceChange } = themePreference;

  return (
    <Card variant="outlined" sx={{ borderColor: 'var(--hotel-border)', borderRadius: 3, mb: 3 }}>
      <CardContent sx={{ p: { xs: 2, sm: 3 }, '&:last-child': { pb: { xs: 2, sm: 3 } } }}>
        <Typography variant="h6" sx={{ color: 'var(--hotel-text)', fontWeight: 700 }}>
          {t('preferences.appearance')}
        </Typography>
        <Typography
          variant="body2"
          sx={{ color: 'text.secondary', mt: 0.5, mb: 2 }}
        >
          {t('preferences.appearanceHint')}
        </Typography>
        <RadioGroup
          row
          aria-label={t('preferences.appearance')}
          value={preference}
          onChange={(event) =>
            onPreferenceChange(event.target.value as GuestThemePreference)
          }
        >
          <FormControlLabel
            value="system"
            control={<Radio />}
            label={t('preferences.themeSystem')}
          />
          <FormControlLabel
            value="light"
            control={<Radio />}
            label={t('preferences.themeLight')}
          />
          <FormControlLabel
            value="dark"
            control={<Radio />}
            label={t('preferences.themeDark')}
          />
        </RadioGroup>
        {seasonalTheme !== 'normal' && (
          <>
            <Divider sx={{ my: 2 }} />
            <FormControlLabel
              control={
                <Switch
                  checked={effectsEnabled}
                  onChange={(_, checked) => onEffectsEnabledChange(checked)}
                />
              }
              label={t('preferences.seasonalEffects')}
            />
            <Typography variant="body2" sx={{ color: 'text.secondary', mt: 0.25 }}>
              {t('preferences.seasonalEffectsHint')}
            </Typography>
            {effectsEnabled && onEffectsIntensityChange && (
              <Box sx={{ mt: 1.5 }}>
                <Typography variant="body2" sx={{ fontWeight: 600, mb: 0.75 }}>
                  {t('preferences.seasonalIntensity')}
                </Typography>
                <ToggleButtonGroup
                  size="small"
                  exclusive
                  value={effectsIntensity}
                  onChange={(_, val: SeasonalIntensity | null) => {
                    if (val) onEffectsIntensityChange(val);
                  }}
                  aria-label={t('preferences.seasonalIntensity')}
                >
                  {SEASONAL_INTENSITIES.map((tier) => (
                    <ToggleButton key={tier} value={tier}>
                      {tAdmin(`settings.seasonalIntensity.options.${tier}`)}
                    </ToggleButton>
                  ))}
                </ToggleButtonGroup>
              </Box>
            )}
          </>
        )}
      </CardContent>
    </Card>
  );
}
