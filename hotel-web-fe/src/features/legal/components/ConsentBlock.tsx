import React from 'react';
import LanguageIcon from '@mui/icons-material/Language';
import {
  Alert,
  Box,
  Checkbox,
  FormControlLabel,
  FormHelperText,
  Stack,
  Typography,
} from '@mui/material';
import {
  CONSENT_RECORD_NOTE,
  type ConsentPrompt,
  type LocalizedText,
} from '../content';
// The placeholder-to-link rendering is shared with ConsentNotice, so both
// styles of consent draw the same links to the same documents.
import { plainLabel, renderLabel } from './legalLinks';
import { useLegalLocale } from '../LegalLocaleContext';
import { translateFor } from '../../../i18n';
import type { ConsentState } from '../useConsent';

export interface ConsentBlockProps {
  prompts: ConsentPrompt[];
  state: ConsentState;
  /** Extra points shown above the checkboxes (payment and eKYC use this). */
  keyPoints?: LocalizedText[];
  /** Hide the "change language with the globe" hint (e.g. where the page
   *  has no header globe or already says so). */
  hideLocaleToggle?: boolean;
  /** Optional heading above the block. */
  title?: LocalizedText;
}

/**
 * The consent checkboxes shown wherever personal data is collected.
 *
 * Every box starts unticked and each purpose gets its own box — bundling
 * marketing into the terms checkbox is what makes consent invalid under the
 * PDPA, not merely impolite.
 */
export const ConsentBlock: React.FC<ConsentBlockProps> = ({
  prompts,
  state,
  keyPoints,
  hideLocaleToggle,
  title,
}) => {
  const { locale } = useLegalLocale();
  // Chrome keys live in the legal bundle but resolve in the corpus locale the
  // guest picked — consent chrome has to match the language the notice was
  // read in, not the interface locale.
  const lt = (key: string) => translateFor(locale, key, undefined, 'legal');

  return (
    <Box sx={{ mt: 3 }}>
      <Stack
        direction={{ xs: 'column', sm: 'row' }}
        sx={{ justifyContent: 'space-between', alignItems: { sm: 'center' }, gap: 1, mb: 1 }}
      >
        {title ? (
          <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
            {title[locale]}
          </Typography>
        ) : (
          <span />
        )}
        {!hideLocaleToggle && (
          // Language is switched only with the header globe (one control for
          // the whole page); the consent text and the recorded locale follow it.
          <Typography
            variant="caption"
            data-testid="consent-language-hint"
            sx={{ display: 'inline-flex', alignItems: 'center', gap: 0.5, color: 'text.secondary' }}
          >
            <LanguageIcon sx={{ fontSize: 16 }} aria-hidden="true" />
            {lt('consent.languageHint')}
          </Typography>
        )}
      </Stack>

      {keyPoints && keyPoints.length > 0 && (
        <Alert severity="info" sx={{ mb: 2 }}>
          <Stack component="ul" sx={{ m: 0, pl: 2, gap: 0.5 }}>
            {keyPoints.map((point, index) => (
              <Typography key={index} component="li" variant="body2">
                {point[locale]}
              </Typography>
            ))}
          </Stack>
        </Alert>
      )}

      <Stack sx={{ gap: 0.5 }}>
        {prompts.map((prompt) => {
          const isMissing = state.showErrors && state.missing.includes(prompt.documentId);
          return (
            <Box key={prompt.documentId}>
              <FormControlLabel
                sx={{ alignItems: 'flex-start', m: 0, minHeight: 44 }}
                control={
                  <Checkbox
                    checked={Boolean(state.checked[prompt.documentId])}
                    onChange={(event) => state.toggle(prompt.documentId, event.target.checked)}
                    sx={{ pt: 0.25 }}
                    slotProps={{
                      input: {
                        'aria-label': plainLabel(prompt.label[locale], locale),
                        'aria-required': prompt.required,
                      },
                    }}
                    color={isMissing ? 'error' : 'primary'}
                  />
                }
                label={
                  <Typography variant="body2" sx={{ pt: 0.75 }}>
                    {renderLabel(prompt.label[locale], locale)}
                    {prompt.required && (
                      <Box component="span" sx={{ color: 'error.main' }} aria-hidden>
                        {' *'}
                      </Box>
                    )}
                  </Typography>
                }
              />
              {prompt.helper && (
                <FormHelperText sx={{ ml: 4, mt: -0.5 }}>{prompt.helper[locale]}</FormHelperText>
              )}
              {isMissing && (
                <FormHelperText error sx={{ ml: 4 }}>
                  {lt('consent.requiredToContinue')}
                </FormHelperText>
              )}
            </Box>
          );
        })}
      </Stack>

      <Typography variant="caption" sx={{ display: 'block', mt: 1.5, color: 'text.secondary' }}>
        {CONSENT_RECORD_NOTE[locale]}
      </Typography>
    </Box>
  );
};

export default ConsentBlock;
