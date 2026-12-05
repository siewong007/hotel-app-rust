import { useEffect, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  Divider,
  Stack,
  Switch,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { LogoLoader } from '../../../components';
import { PublicCommunicationsApi } from '../api';
import { type NotificationTopic } from '../types';
import { guestErrorMessage } from '../../guest-portal/utils/feedback';
import { useTranslation } from '../../../i18n';
import { formatStatusLabel } from '../../../utils/formatters';
import { useAutoFocusError } from '../../../hooks/useAutoFocusError';

const TOPIC_KEYS: Record<NotificationTopic, string> = {
  announcement: 'preferences.topics.announcement',
  promotion: 'preferences.topics.promotion',
  birthday_voucher: 'preferences.topics.birthday_voucher',
};

/**
 * Public email-preferences page reached from the unsubscribe link in every
 * outgoing email. Authenticated solely by the signed token in the URL.
 */
export default function UnsubscribePage({ token: routeToken }: { token: string }) {
  const { t } = useTranslation('guestPortal');
  const [token] = useState(() => routeToken);
  const queryClient = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState(false);
  const errorRef = useAutoFocusError(error);

  useEffect(() => {
    if (typeof window !== 'undefined' && window.location.search) {
      window.history.replaceState(
        window.history.state,
        '',
        window.location.pathname + window.location.hash,
      );
    }
  }, []);

  const prefs = useQuery({
    queryKey: ['unsubscribe', token],
    queryFn: () => PublicCommunicationsApi.view(token),
    retry: false,
  });

  const apply = useMutation({
    mutationFn: (arg: { topic?: NotificationTopic; global?: boolean }) =>
      arg.global
        ? PublicCommunicationsApi.unsubscribeAll(token)
        : PublicCommunicationsApi.unsubscribeTopic(token, arg.topic!),
    onMutate: () => {
      setError(null);
      setDone(false);
    },
    onSuccess: (data) => {
      queryClient.setQueryData(['unsubscribe', token], data);
      setDone(true);
    },
    onError: (e) => setError(guestErrorMessage(e, t('unsubscribe.saveFailed'))),
  });

  if (prefs.isLoading) {
    return <LogoLoader variant="page" sx={{ mt: 8 }} />;
  }
  if (prefs.isError) {
    return (
      <Box sx={{ maxWidth: 480, mx: 'auto', mt: { xs: 3, sm: 8 }, px: 2, pb: 'calc(24px + var(--sab, 0px))' }}>
        <Alert severity="error" role="alert">
          {t('unsubscribe.invalidLink')}
        </Alert>
      </Box>
    );
  }

  const subscriptions = prefs.data?.subscriptions ?? [];

  return (
    <Box sx={{ maxWidth: 520, mx: 'auto', mt: { xs: 2, sm: 6 }, px: 2, pb: 'calc(24px + var(--sab, 0px))' }}>
      <Card>
        <CardContent>
          <Typography variant="h5" gutterBottom>
            {t('unsubscribe.title')}
          </Typography>
          <Typography
            variant="body2"
            sx={{
              color: "text.secondary",
              mb: 2
            }}>
            {t('unsubscribe.subtitle')}
          </Typography>
          {error && (
            <Alert severity="error" role="alert" ref={errorRef} tabIndex={-1} onClose={() => setError(null)} sx={{ mb: 2 }}>
              {error}
            </Alert>
          )}
          {done && (
            <Alert severity="success" role="alert" sx={{ mb: 2 }}>
              {t('unsubscribe.saved')}
            </Alert>
          )}
          <Stack divider={<Divider flexItem />} spacing={0.5} sx={{ mb: 1.5 }}>
            {subscriptions.map((s) => (
              <Stack
                key={s.topic}
                direction="row"
                spacing={1.5}
                sx={{
                  minHeight: 48,
                  py: 0.75,
                  justifyContent: 'space-between',
                  alignItems: 'center',
                }}>
                <Typography sx={{ minWidth: 0 }}>{TOPIC_KEYS[s.topic] ? t(TOPIC_KEYS[s.topic]) : formatStatusLabel(s.topic)}</Typography>
                <Switch
                  checked={s.subscribed}
                  disabled={!s.subscribed || apply.isPending}
                  onChange={() => apply.mutate({ topic: s.topic })}
                  slotProps={{
                    input: {
                      'aria-label': t('unsubscribe.toggleAria', {
                        topic: TOPIC_KEYS[s.topic] ? t(TOPIC_KEYS[s.topic]) : formatStatusLabel(s.topic),
                      }),
                    }
                  }}
                />
              </Stack>
            ))}
          </Stack>
          <Typography variant="caption" sx={{
            color: "text.secondary"
          }}>
            {t('unsubscribe.note')}
          </Typography>
          <Divider sx={{ my: 2 }} />
          <Button
            fullWidth
            color="error"
            variant="outlined"
            disabled={apply.isPending}
            onClick={() => apply.mutate({ global: true })}
          >
            {t('unsubscribe.allButton')}
          </Button>
        </CardContent>
      </Card>
    </Box>
  );
}
