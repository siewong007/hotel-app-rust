import React from 'react';
import { Box, Button, Container, Paper, Stack, Typography } from '@mui/material';
import { cookieUsage, localize } from '../content';
import { useLegalLocale } from '../LegalLocaleContext';

const CookieUsagePage: React.FC = () => {
  const { locale } = useLegalLocale();

  return (
    <Box lang={locale} sx={{ minHeight: ['100vh', '100dvh'], py: { xs: 3, sm: 8 }, pb: { xs: 'calc(24px + var(--sab, 0px))', sm: 8 }, bgcolor: 'background.default' }}>
      <Container maxWidth="md" sx={{ px: { xs: 2, sm: 3 } }}>
        <Paper component="article" elevation={0} sx={{ p: { xs: 2.5, sm: 6 }, border: 1, borderColor: 'divider', borderRadius: 3 }}>
          <Stack spacing={{ xs: 3, sm: 4 }}>
            <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 2 }}>
              <Button href="/salim-inn/" sx={{ minHeight: 44 }}>Salim Inn</Button>
            </Box>
            <Box>
              <Typography component="h1" variant="h3" sx={{ mb: 3, fontSize: { xs: '1.65rem', sm: undefined } }}>
                {localize(cookieUsage.title, locale)}
              </Typography>
              <Stack spacing={2}>
                {cookieUsage.paragraphs.map((paragraph) => (
                  <Typography key={paragraph.en} color="text.secondary" sx={{ lineHeight: 1.8 }}>
                    {localize(paragraph, locale)}
                  </Typography>
                ))}
              </Stack>
            </Box>
            <Button href="/legal/privacy" sx={{ alignSelf: 'flex-start', minHeight: 44 }}>
              {localize(cookieUsage.privacyLink, locale)}
            </Button>
          </Stack>
        </Paper>
      </Container>
    </Box>
  );
};

export default CookieUsagePage;
