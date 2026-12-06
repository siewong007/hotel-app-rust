import React from 'react';
import {
  Box,
  Button,
  Container,
  Divider,
  Link,
  Paper,
  Stack,
  Typography,
} from '@mui/material';
import type { Theme } from '@mui/material/styles';
import ArrowBackIcon from '@mui/icons-material/ArrowBack';
import GavelOutlinedIcon from '@mui/icons-material/GavelOutlined';
import InfoOutlinedIcon from '@mui/icons-material/InfoOutlined';
import { useNavigate } from '../../../router';
import {
  HOTEL_LEGAL_IDENTITY,
  LEGAL_DOCUMENT_PATHS,
  getHotelLegalIdentity,
  getLegalDocuments,
  type LegalDocumentId,
  type LegalLocale,
} from '../content';
import { useLegalLocale } from '../LegalLocaleContext';
import { returnToPreviousPage } from '../../../utils/returnNavigation';
import { translateFor, type TranslationVars } from '../../../i18n';

const SIBLING_LINKS: { id: LegalDocumentId; label: Record<LegalLocale, string> }[] = [
  {
    id: 'terms_of_service',
    label: { en: 'Booking Terms', ms: 'Terma Tempahan', zh: '预订条款', 'zh-TW': '預訂條款' },
  },
  {
    id: 'privacy_notice',
    label: { en: 'Privacy Notice', ms: 'Notis Privasi', zh: '隐私通知', 'zh-TW': '隱私通知' },
  },
  {
    id: 'payment_terms',
    label: { en: 'Payment Terms', ms: 'Terma Pembayaran', zh: '付款条款', 'zh-TW': '付款條款' },
  },
  {
    id: 'ekyc_biometric',
    label: { en: 'Identity Verification', ms: 'Pengesahan Identiti', zh: '身份验证', 'zh-TW': '身分驗證' },
  },
];

/**
 * Boutique reading palette wired to `--hotel-*` design tokens so editorial
 * legal documents stay legible and harmonize across Light, Dark, and every
 * active seasonal theme.
 */
const LEGAL_SERIF = 'Georgia, "Times New Roman", serif';

const hairlineColor = (_theme: Theme): string => 'var(--hotel-border-subtle)';

/**
 * The quiet bordered block shared by the "In this document" rail and the
 * contact callout — a hairline frame with no fill, so it reads as page
 * furniture rather than a card.
 */
const quietFrameSx = (theme: Theme) => ({
  maxWidth: '68ch',
  px: { xs: 2, sm: 3 },
  py: { xs: 1.5, sm: 2 },
  border: '1px solid',
  borderColor: hairlineColor(theme),
  borderRadius: 2,
});

/**
 * Accent for an emphasis callout: warning/amber flags an obligation the guest
 * must meet, primary flags helpful context across every palette.
 */
const emphasisAccent = (_theme: Theme, emphasis: 'requirement' | 'info'): string =>
  emphasis === 'requirement' ? 'var(--hotel-warning)' : 'var(--hotel-primary-text)';

const paperFrameSx = (_theme: Theme) => ({
  p: { xs: 2.5, sm: 4, md: 6 },
  border: '1px solid',
  borderColor: 'var(--hotel-border)',
  borderRadius: 3,
  bgcolor: 'var(--hotel-surface)',
});

const eyebrowSx = (_theme: Theme) => ({
  display: 'block',
  fontSize: '0.6875rem',
  fontWeight: 700,
  letterSpacing: '0.2em',
  textTransform: 'uppercase',
  color: 'var(--hotel-primary-text)',
});

const documentTitleSx = (_theme: Theme) => ({
  mt: 0.75,
  fontFamily: LEGAL_SERIF,
  fontSize: { xs: '1.75rem', sm: '2rem', md: '2.125rem' },
  fontWeight: 400,
  letterSpacing: '-0.02em',
  lineHeight: 1.2,
  color: 'var(--hotel-text)',
});

const sectionHeadingSx = (_theme: Theme) => ({
  mt: 0,
  mb: 2,
  fontFamily: LEGAL_SERIF,
  fontSize: '1.35rem',
  fontWeight: 400,
  letterSpacing: '-0.01em',
  lineHeight: 1.3,
  color: 'var(--hotel-text)',
});

const NUMERAL_PREFIX = /^(\d+)\.\s*(.*)$/;

/**
 * Splits "4. Cancellation, changes and no-shows" into ("4.", "Cancellation…")
 * for display only — the localized string keeps its numbering, the renderer
 * just gets to style the numeral separately (gold serif in the heading,
 * supplied by the ordered list in the contents rail).
 */
function splitHeadingNumeral(heading: string): { numeral: string | null; text: string } {
  const match = NUMERAL_PREFIX.exec(heading);
  if (!match) return { numeral: null, text: heading };
  return { numeral: `${match[1]}.`, text: match[2] };
}

/**
 * Renders one legal document in the reader's chosen language.
 *
 * These pages are public and unauthenticated by design: a guest must be able to
 * read what they are agreeing to before they have an account, and a consent
 * checkbox that links somewhere you need to log in to read is not informed
 * consent.
 */
export const LegalDocumentPage: React.FC<{ documentId: LegalDocumentId }> = ({ documentId }) => {
  const { locale } = useLegalLocale();
  const navigate = useNavigate();
  // The terms disclose the configured business registration number, which the
  // boot-time `settings/public` fetch may deliver after this page has already
  // mounted. Re-resolving on `hotelSettingsChange` keeps a reader from being
  // left looking at the compiled-in fallback.
  const [documents, setDocuments] = React.useState(getLegalDocuments);
  const [identity, setIdentity] = React.useState(getHotelLegalIdentity);
  React.useEffect(() => {
    const refresh = () => {
      setDocuments(getLegalDocuments());
      setIdentity(getHotelLegalIdentity());
    };
    window.addEventListener('hotelSettingsChange', refresh);
    return () => window.removeEventListener('hotelSettingsChange', refresh);
  }, []);
  const document = documents[documentId];
  // Page chrome follows the corpus locale the reader chose (en/ms), not the
  // interface locale — the toggle that switches the prose switches these too,
  // which the reading-experience tests pin.
  const lt = (key: string, vars?: TranslationVars) => translateFor(locale, key, vars, 'legal');
  const backLabel = translateFor(locale, 'actions.back', undefined, 'common');

  if (!document) {
    return (
      <Container maxWidth="md" sx={{ py: { xs: 4, md: 8 } }}>
        <Paper elevation={0} sx={paperFrameSx}>
          <Typography component="span" sx={eyebrowSx}>
            {HOTEL_LEGAL_IDENTITY.tradingName}
          </Typography>
          <Typography variant="h4" component="h1" sx={documentTitleSx}>
            {lt('documentNotFound.title')}
          </Typography>
          <Typography sx={{ color: 'text.secondary', mt: 1.5 }}>
            {lt('documentNotFound.body')}
          </Typography>
          <Stack direction="row" sx={{ flexWrap: 'wrap', gap: 2, mt: 3, alignItems: 'center' }}>
            <Button
              startIcon={<ArrowBackIcon />}
              onClick={() => returnToPreviousPage(navigate)}
            >
              {backLabel}
            </Button>
            {SIBLING_LINKS.map((entry) => (
              <Link key={entry.id} href={LEGAL_DOCUMENT_PATHS[entry.id]} variant="body2">
                {entry.label[locale]}
              </Link>
            ))}
          </Stack>
        </Paper>
      </Container>
    );
  }

  return (
    <Container
      maxWidth="md"
      sx={{ py: { xs: 3, md: 6 } }}
      // The language toggle swaps the prose client-side, so `lang` has to live
      // on the page — a screen reader that keeps announcing Malay pronunciation
      // over English text is how "accessible" becomes unusable.
      lang={locale}
    >
      <Paper elevation={0} sx={paperFrameSx}>
        <Button
          startIcon={<ArrowBackIcon />}
          onClick={() => returnToPreviousPage(navigate)}
          sx={{ mb: 2, ml: -1 }}
        >
          {backLabel}
        </Button>
        <Stack
          direction={{ xs: 'column', sm: 'row' }}
          sx={{ justifyContent: 'space-between', alignItems: 'flex-start', gap: 2 }}
        >
          <Box sx={{ minWidth: 0 }}>
            <Typography component="span" sx={eyebrowSx}>
              {HOTEL_LEGAL_IDENTITY.tradingName}
            </Typography>
            <Typography variant="h4" component="h1" sx={documentTitleSx}>
              {document.title[locale]}
            </Typography>
          </Box>
          {/* Language is switched with the header globe only. */}
        </Stack>

        <Typography variant="body2" sx={{ color: 'text.secondary', mt: 1.5 }}>
          {lt('versionLine', { version: document.version, date: document.effectiveDate })}
        </Typography>

        <Typography sx={{ mt: 3, fontSize: '1.05rem', lineHeight: 1.8, color: 'text.primary', maxWidth: '68ch' }}>
          {document.summary[locale]}
        </Typography>

        {document.sections.length > 1 ? (
          <Box
            component="nav"
            aria-label={lt('contentsAria')}
            sx={(theme) => ({ mt: 4, ...quietFrameSx(theme) })}
          >
            <Typography sx={(theme) => ({ ...eyebrowSx(theme), mb: 1 })}>
              {lt('inThisDocument')}
            </Typography>
            <Box
              component="ol"
              sx={(theme) => ({
                m: 0,
                // Two-digit markers ("14.") are ~18px wide; pl:2.5 (20px)
                // leaves almost no gap before the link text.
                pl: 3,
                '& li::marker': {
                  fontFamily: LEGAL_SERIF,
                  color: 'var(--hotel-primary-text)',
                },
              })}
            >
              {document.sections.map((section, index) => (
                <Typography
                  key={section.id}
                  component="li"
                  variant="body2"
                  sx={(theme) => ({
                    py: 0.5,
                    borderBottom: index === document.sections.length - 1 ? 'none' : '1px solid',
                    borderColor: hairlineColor(theme),
                  })}
                >
                  <Link
                    href={`#${section.id}`}
                    underline="hover"
                    sx={{
                      display: 'inline-block',
                      py: 0.5,
                      color: 'var(--hotel-primary-text)',
                    }}
                  >
                    {splitHeadingNumeral(section.heading[locale]).text}
                  </Link>
                </Typography>
              ))}
            </Box>
          </Box>
        ) : null}

        {/* With children, MUI paints the two hairline segments via ::before/
            ::after whose borderTop is hardcoded to palette.divider — a root
            borderColor would be inert, so the segments are colored directly. */}
        <Divider
          sx={(theme) => ({
            my: 4,
            '&::before, &::after': { borderTopColor: hairlineColor(theme) },
          })}
        >
          <Box
            sx={{
              width: 48,
              height: 2,
              borderRadius: 1,
              bgcolor: 'var(--hotel-primary-border)',
            }}
          />
        </Divider>

        <Box sx={{ maxWidth: '68ch' }}>
          <Stack sx={{ gap: 5 }}>
            {document.sections.map((section, index) => {
              const heading = splitHeadingNumeral(section.heading[locale]);
              const emphasis = section.emphasis;
              const sectionContent = (
                <>
                  {section.body?.map((paragraph, paragraphIndex) => (
                    <Typography key={paragraphIndex} sx={{ mb: 1.5, lineHeight: 1.85 }}>
                      {paragraph[locale]}
                    </Typography>
                  ))}
                  {section.bullets && section.bullets.length > 0 && (
                    // Plain <ul>, not Stack: Stack is display:flex, which
                    // blockifies <li> children so no ::marker ever generates
                    // and bullets render with no glyph at all.
                    <Box
                      component="ul"
                      sx={(theme) => ({
                        m: 0,
                        pl: 3,
                        '& > li + li': { mt: 1 },
                        '& li::marker': {
                          color: 'var(--hotel-primary-text)',
                        },
                      })}
                    >
                      {section.bullets.map((bullet, bulletIndex) => (
                        <Typography key={bulletIndex} component="li" sx={{ lineHeight: 1.85 }}>
                          {bullet[locale]}
                        </Typography>
                      ))}
                    </Box>
                  )}
                </>
              );
              return (
                <Box
                  key={section.id}
                  id={section.id}
                  component="section"
                  sx={(theme) => ({
                    scrollMarginTop: { xs: 80, md: 92 },
                    ...(index > 0
                      ? { pt: 4, borderTop: '1px solid', borderColor: hairlineColor(theme) }
                      : null),
                  })}
                >
                  <Typography component="h2" sx={sectionHeadingSx}>
                    {heading.numeral ? (
                      <Box
                        component="span"
                        sx={{
                          mr: 0.75,
                          fontFamily: LEGAL_SERIF,
                          color: 'var(--hotel-primary-text)',
                        }}
                      >
                        {/* The trailing space is real text, not formatting:
                            without it the heading's textContent fuses to
                            "4.Cancellation…" and a screen reader announces the
                            numeral glued to the first word. */}
                        {heading.numeral}{' '}
                      </Box>
                    ) : null}
                    {heading.text}
                  </Typography>
                  {emphasis ? (
                    <Box
                      // Landmark for assistive tech: flags the callout as a
                      // parenthetical aside so it is discoverable by role.
                      role="note"
                      sx={(theme) => ({
                        mt: 1.5,
                        p: 2.5,
                        border: '1px solid',
                        borderColor: hairlineColor(theme),
                        borderLeftWidth: 3,
                        borderLeftColor: emphasisAccent(theme, emphasis),
                        borderRadius: 2,
                        bgcolor: emphasis === 'requirement' ? 'var(--hotel-warning-bg)' : 'var(--hotel-primary-subtle)',
                      })}
                    >
                      <Box
                        sx={(theme) => ({
                          display: 'flex',
                          alignItems: 'center',
                          gap: 0.75,
                          mb: 1.5,
                          color: emphasisAccent(theme, emphasis),
                        })}
                      >
                        {emphasis === 'requirement' ? (
                          <GavelOutlinedIcon sx={{ fontSize: 16 }} />
                        ) : (
                          <InfoOutlinedIcon sx={{ fontSize: 16 }} />
                        )}
                        <Typography
                          component="span"
                          variant="caption"
                          sx={{
                            color: 'inherit',
                            fontWeight: 700,
                            letterSpacing: '0.08em',
                            textTransform: 'uppercase',
                          }}
                        >
                          {emphasis === 'requirement'
                            ? lt('emphasis.requirement')
                            : lt('emphasis.info')}
                        </Typography>
                      </Box>
                      {sectionContent}
                    </Box>
                  ) : (
                    sectionContent
                  )}
                </Box>
              );
            })}
          </Stack>
        </Box>

        <Divider sx={(theme) => ({ my: 4, borderColor: hairlineColor(theme) })} />

        <Box sx={quietFrameSx}>
          <Typography sx={(theme) => ({ ...eyebrowSx(theme), mb: 1 })}>
            {lt('questionsTitle')}
          </Typography>
          <Typography variant="body2" sx={{ color: 'text.secondary', lineHeight: 1.9 }}>
            {identity.registeredName} ({identity.companyRegistrationNumber})
            <br />
            {identity.addressLines.map((line) => (
              <React.Fragment key={line}>
                {line}
                <br />
              </React.Fragment>
            ))}
            <Link href={`mailto:${identity.email}`}>{identity.email}</Link>
            {' · '}
            <Link href={`tel:${identity.phone.replace(/\s/g, '')}`}>
              {identity.phone}
            </Link>
          </Typography>
        </Box>

        <Divider sx={(theme) => ({ my: 4, borderColor: hairlineColor(theme) })} />

        <Stack direction="row" sx={{ flexWrap: 'wrap', gap: 2, alignItems: 'center' }}>
          <Button
            startIcon={<ArrowBackIcon />}
            onClick={() => returnToPreviousPage(navigate)}
            sx={{ ml: -1 }}
          >
            {backLabel}
          </Button>
          {SIBLING_LINKS.filter((entry) => entry.id !== documentId).map((entry) => (
            <Link
              key={entry.id}
              href={LEGAL_DOCUMENT_PATHS[entry.id]}
              variant="body2"
              sx={{ display: 'inline-flex', alignItems: 'center', minHeight: 40 }}
            >
              {entry.label[locale]}
            </Link>
          ))}
        </Stack>
      </Paper>
    </Container>
  );
};

export default LegalDocumentPage;
