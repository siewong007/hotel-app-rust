import { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  MenuItem,
  Paper,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import RefreshIcon from '@mui/icons-material/Refresh';
import SendOutlinedIcon from '@mui/icons-material/SendOutlined';
import { isHTTPError } from 'ky';

import { readErrorData } from '../../../api/client';
import {
  DataTable,
  EmptyState,
  LogoLoader,
  MobileCardRow,
  StatusChip,
  type ColumnDef,
} from '../../../components';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n/useTranslation';
import { formatHotelDateTime } from '../../../utils/date';
import { errorMessage } from '../../../utils/errorMessage';
import { formatStatusLabel } from '../../../utils/formatters';
import {
  useSmsConfig,
  useSmsDeliveries,
  useSmsMutations,
} from '../hooks/useSmsChannel';
import type {
  SmsConfigResponse,
  SmsDeliverySummary,
  SmsProviderType,
} from '../types';

interface ConfigDraft {
  provider: SmsProviderType;
  webhookUrl: string;
  twilioAccountSid: string;
  twilioFromNumber: string;
  twilioAuthToken: string;
}

const VALID_PROVIDERS: SmsProviderType[] = ['disabled', 'webhook', 'twilio'];

function toConfigDraft(cfg?: SmsConfigResponse): ConfigDraft {
  const provider = VALID_PROVIDERS.includes((cfg?.provider ?? 'disabled') as SmsProviderType)
    ? ((cfg?.provider ?? 'disabled') as SmsProviderType)
    : 'disabled';
  return {
    provider,
    webhookUrl: cfg?.webhook_url ?? '',
    twilioAccountSid: cfg?.twilio_account_sid ?? '',
    twilioFromNumber: cfg?.twilio_from_number ?? '',
    twilioAuthToken: '',
  };
}

function extractApiError(err: unknown, fallback: string): string {
  if (isHTTPError(err)) {
    const data = readErrorData(err);
    if (typeof data.error === 'string' && data.error) return data.error;
    if (typeof data.message === 'string' && data.message) return data.message;
  }
  return errorMessage(err, fallback);
}

function deliveryStatusTone(
  status: string,
): 'success' | 'error' | 'warning' | 'info' | 'neutral' {
  if (status === 'sent') return 'success';
  if (status === 'failed') return 'error';
  if (status === 'skipped') return 'warning';
  if (status === 'queued') return 'info';
  return 'neutral';
}

export function SmsTab() {
  const { t } = useTranslation('communications');
  const isPhone = useIsPhone();

  const [configDraft, setConfigDraft] = useState<ConfigDraft | null>(null);
  const [configNotice, setConfigNotice] = useState<{
    severity: 'success' | 'error';
    text: string;
  } | null>(null);

  const [recipientPhone, setRecipientPhone] = useState('');
  const [messageBody, setMessageBody] = useState('');
  const [templateCode, setTemplateCode] = useState('');
  const [sendNotice, setSendNotice] = useState<{
    severity: 'success' | 'warning' | 'error';
    text: string;
  } | null>(null);

  const [statusFilter, setStatusFilter] = useState('all');
  const [providerFilter, setProviderFilter] = useState('all');
  const [page, setPage] = useState(1);

  const configQuery = useSmsConfig();
  const deliveriesParams = useMemo(
    () => ({
      ...(statusFilter !== 'all' ? { status: statusFilter } : {}),
      ...(providerFilter !== 'all' ? { provider: providerFilter } : {}),
      page,
      page_size: 20,
    }),
    [statusFilter, providerFilter, page],
  );
  const deliveriesQuery = useSmsDeliveries(deliveriesParams);
  const mutations = useSmsMutations();

  const form = configDraft ?? toConfigDraft(configQuery.data);
  const patchForm = (patch: Partial<ConfigDraft>) =>
    setConfigDraft({ ...form, ...patch });

  const handleSaveConfig = async () => {
    setConfigNotice(null);
    try {
      const updated = await mutations.updateConfig.mutateAsync({
        provider: form.provider,
        webhook_url: form.webhookUrl.trim() || null,
        twilio_account_sid: form.twilioAccountSid.trim() || null,
        twilio_from_number: form.twilioFromNumber.trim() || null,
        ...(form.twilioAuthToken.trim()
          ? { twilio_auth_token: form.twilioAuthToken.trim() }
          : {}),
      });
      setConfigDraft(toConfigDraft(updated));
      setConfigNotice({
        severity: 'success',
        text: t('sms.config.saved'),
      });
    } catch (err) {
      setConfigNotice({
        severity: 'error',
        text: extractApiError(err, t('sms.config.saveError')),
      });
    }
  };

  const handleDispatchResult = (summary: SmsDeliverySummary) => {
    if (summary.status === 'sent') {
      setSendNotice({
        severity: 'success',
        text: t('sms.send.sentSuccess', { recipient: summary.recipient_masked }),
      });
    } else if (summary.status === 'skipped') {
      setSendNotice({
        severity: 'warning',
        text: t('sms.send.skippedNotice', {
          reason: summary.error_message || formatStatusLabel(summary.status),
        }),
      });
    } else {
      setSendNotice({
        severity: 'error',
        text: summary.error_message || t('sms.send.failedError'),
      });
    }
  };

  const handleSendSms = async () => {
    setSendNotice(null);
    try {
      const res = await mutations.sendSms.mutateAsync({
        recipient_phone: recipientPhone.trim(),
        message_body: messageBody.trim(),
        template_code: templateCode.trim() || null,
      });
      handleDispatchResult(res);
      if (res.status === 'sent') {
        setMessageBody('');
      }
    } catch (err) {
      setSendNotice({
        severity: 'error',
        text: extractApiError(err, t('sms.send.failedError')),
      });
    }
  };

  const handleTestSms = async () => {
    setSendNotice(null);
    try {
      const res = await mutations.testSms.mutateAsync({
        recipient_phone: recipientPhone.trim(),
        message_body: messageBody.trim() || null,
      });
      handleDispatchResult(res);
    } catch (err) {
      setSendNotice({
        severity: 'error',
        text: extractApiError(err, t('sms.send.failedError')),
      });
    }
  };

  const deliveries = deliveriesQuery.data?.items ?? [];
  const totalDeliveries = deliveriesQuery.data?.total ?? 0;
  const totalPages = Math.max(1, Math.ceil(totalDeliveries / 20));
  const sending = mutations.sendSms.isPending || mutations.testSms.isPending;

  return (
    <Stack spacing={2.5}>
      <Stack direction={{ xs: 'column', lg: 'row' }} spacing={2.5} sx={{ alignItems: 'stretch' }}>
        <Paper
          variant="outlined"
          sx={{
            flex: 1,
            p: 2,
            borderRadius: 2,
            borderColor: 'var(--hotel-border-subtle, divider)',
          }}
        >
          <Typography variant="h6" sx={{ mb: 0.5 }}>
            {t('sms.config.title')}
          </Typography>
          <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
            {t('sms.config.description')}
          </Typography>

          {configQuery.isLoading ? (
            <LogoLoader variant="inline" />
          ) : configQuery.isError ? (
            <Alert severity="error">{t('sms.config.loadError')}</Alert>
          ) : (
            <Stack spacing={2}>
              {configNotice ? (
                <Alert
                  severity={configNotice.severity}
                  onClose={() => setConfigNotice(null)}
                >
                  {configNotice.text}
                </Alert>
              ) : null}

              <TextField
                select
                size="small"
                label={t('sms.config.provider')}
                value={form.provider}
                onChange={(event) =>
                  patchForm({ provider: event.target.value as SmsProviderType })
                }
                disabled={mutations.updateConfig.isPending}
                fullWidth
              >
                {VALID_PROVIDERS.map((provider) => (
                  <MenuItem key={provider} value={provider}>
                    {t(`sms.providers.${provider}`)}
                  </MenuItem>
                ))}
              </TextField>

              {form.provider === 'webhook' ? (
                <TextField
                  size="small"
                  label={t('sms.config.webhookUrl')}
                  value={form.webhookUrl}
                  onChange={(event) => patchForm({ webhookUrl: event.target.value })}
                  placeholder={t('sms.config.webhookPlaceholder')}
                  helperText={t('sms.config.webhookHelp')}
                  required
                  disabled={mutations.updateConfig.isPending}
                  fullWidth
                />
              ) : null}

              {form.provider === 'twilio' ? (
                <Stack spacing={1.5}>
                  <TextField
                    size="small"
                    label={t('sms.config.twilioSid')}
                    value={form.twilioAccountSid}
                    onChange={(event) =>
                      patchForm({ twilioAccountSid: event.target.value })
                    }
                    disabled={mutations.updateConfig.isPending}
                    fullWidth
                  />
                  <TextField
                    size="small"
                    label={t('sms.config.twilioFrom')}
                    value={form.twilioFromNumber}
                    onChange={(event) =>
                      patchForm({ twilioFromNumber: event.target.value })
                    }
                    placeholder={t('sms.send.phonePlaceholder')}
                    disabled={mutations.updateConfig.isPending}
                    fullWidth
                  />
                  <TextField
                    size="small"
                    type="password"
                    label={t('sms.config.twilioToken')}
                    value={form.twilioAuthToken}
                    onChange={(event) =>
                      patchForm({ twilioAuthToken: event.target.value })
                    }
                    helperText={
                      configQuery.data?.twilio_auth_token_configured
                        ? t('sms.config.twilioTokenSaved')
                        : t('sms.config.twilioTokenUnset')
                    }
                    disabled={mutations.updateConfig.isPending}
                    fullWidth
                  />
                </Stack>
              ) : null}

              <Box sx={{ display: 'flex', justifyContent: 'flex-end' }}>
                <Button
                  variant="contained"
                  disabled={
                    mutations.updateConfig.isPending ||
                    (form.provider === 'webhook' && !form.webhookUrl.trim())
                  }
                  onClick={() => void handleSaveConfig()}
                >
                  {mutations.updateConfig.isPending
                    ? t('sms.config.saving')
                    : t('sms.config.save')}
                </Button>
              </Box>
            </Stack>
          )}
        </Paper>

        <Paper
          variant="outlined"
          sx={{
            flex: 1,
            p: 2,
            borderRadius: 2,
            borderColor: 'var(--hotel-border-subtle, divider)',
          }}
        >
          <Typography variant="h6" sx={{ mb: 0.5 }}>
            {t('sms.send.title')}
          </Typography>
          <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
            {t('sms.send.description')}
          </Typography>

          <Stack spacing={1.5}>
            {sendNotice ? (
              <Alert severity={sendNotice.severity} onClose={() => setSendNotice(null)}>
                {sendNotice.text}
              </Alert>
            ) : null}

            <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
              <TextField
                size="small"
                label={t('sms.send.recipientPhone')}
                value={recipientPhone}
                onChange={(event) => setRecipientPhone(event.target.value)}
                placeholder={t('sms.send.phonePlaceholder')}
                required
                disabled={sending}
                fullWidth
              />
              <TextField
                size="small"
                label={t('sms.send.templateCode')}
                value={templateCode}
                onChange={(event) => setTemplateCode(event.target.value)}
                placeholder={t('sms.send.templatePlaceholder')}
                disabled={sending}
                fullWidth
              />
            </Stack>

            <TextField
              size="small"
              label={t('sms.send.messageBody')}
              value={messageBody}
              onChange={(event) => setMessageBody(event.target.value)}
              placeholder={t('sms.send.messagePlaceholder')}
              multiline
              minRows={3}
              disabled={sending}
              fullWidth
            />

            <Stack direction="row" spacing={1} useFlexGap sx={{ justifyContent: 'flex-end', flexWrap: 'wrap' }}>
              <Button
                variant="outlined"
                disabled={sending || !recipientPhone.trim()}
                onClick={() => void handleTestSms()}
              >
                {mutations.testSms.isPending
                  ? t('sms.send.sending')
                  : t('sms.send.sendTest')}
              </Button>
              <Button
                variant="contained"
                startIcon={<SendOutlinedIcon fontSize="small" />}
                disabled={sending || !recipientPhone.trim() || !messageBody.trim()}
                onClick={() => void handleSendSms()}
              >
                {mutations.sendSms.isPending
                  ? t('sms.send.sending')
                  : t('sms.send.sendNow')}
              </Button>
            </Stack>
          </Stack>
        </Paper>
      </Stack>

      <Paper
        variant="outlined"
        sx={{
          p: 2,
          borderRadius: 2,
          borderColor: 'var(--hotel-border-subtle, divider)',
        }}
      >
        <Stack
          direction={{ xs: 'column', sm: 'row' }}
          spacing={1.5}
          sx={{ justifyContent: 'space-between', alignItems: { sm: 'center' }, mb: 2 }}
        >
          <Box>
            <Typography variant="h6">{t('sms.deliveries.title')}</Typography>
            <Typography variant="body2" color="text.secondary">
              {t('sms.deliveries.totalCount', { count: totalDeliveries })}
            </Typography>
          </Box>

          <Stack direction="row" spacing={1} useFlexGap sx={{ flexWrap: 'wrap', alignItems: 'center' }}>
            <TextField
              select
              size="small"
              label={t('sms.deliveries.filterStatus')}
              value={statusFilter}
              onChange={(event) => {
                setStatusFilter(event.target.value);
                setPage(1);
              }}
              sx={{ minWidth: 130 }}
            >
              <MenuItem value="all">{t('sms.deliveries.allStatuses')}</MenuItem>
              {['sent', 'skipped', 'failed', 'queued'].map((st) => (
                <MenuItem key={st} value={st}>
                  {formatStatusLabel(st)}
                </MenuItem>
              ))}
            </TextField>

            <TextField
              select
              size="small"
              label={t('sms.deliveries.filterProvider')}
              value={providerFilter}
              onChange={(event) => {
                setProviderFilter(event.target.value);
                setPage(1);
              }}
              sx={{ minWidth: 140 }}
            >
              <MenuItem value="all">{t('sms.deliveries.allProviders')}</MenuItem>
              {VALID_PROVIDERS.map((prov) => (
                <MenuItem key={prov} value={prov}>
                  {t(`sms.providers.${prov}`)}
                </MenuItem>
              ))}
            </TextField>

            <Button
              size="small"
              variant="outlined"
              startIcon={<RefreshIcon fontSize="small" />}
              disabled={deliveriesQuery.isFetching}
              onClick={() => void deliveriesQuery.refetch()}
            >
              {t('sms.deliveries.refresh')}
            </Button>
          </Stack>
        </Stack>

        {deliveriesQuery.isLoading ? (
          <LogoLoader variant="inline" />
        ) : deliveriesQuery.isError ? (
          <Alert severity="error">{t('sms.deliveries.loadError')}</Alert>
        ) : deliveries.length === 0 ? (
          <EmptyState
            title={t('sms.deliveries.emptyTitle')}
            description={t('sms.deliveries.emptyBody')}
          />
        ) : (
          <>
            <DataTable
              data={deliveries}
              getRowId={(row) => String(row.id)}
              isMobile={isPhone}
              mobileCardFlush
              tableProps={{ size: 'small', 'aria-label': t('sms.deliveries.tableAria') }}
              containerProps={{ sx: { overflowX: 'auto' } }}
              getRowProps={() => ({ hover: true })}
              columns={[
                {
                  accessorKey: 'recipient_masked',
                  header: t('sms.deliveries.colRecipient'),
                },
                {
                  accessorKey: 'provider',
                  header: t('sms.deliveries.colProvider'),
                  cell: ({ row }) => (
                    <Chip
                      size="small"
                      variant="outlined"
                      label={formatStatusLabel(row.original.provider)}
                    />
                  ),
                },
                {
                  accessorKey: 'status',
                  header: t('sms.deliveries.colStatus'),
                  cell: ({ row }) => (
                    <StatusChip
                      status={row.original.status}
                      label={formatStatusLabel(row.original.status)}
                      tone={deliveryStatusTone(row.original.status)}
                    />
                  ),
                },
                {
                  id: 'template_code',
                  header: t('sms.deliveries.colTemplate'),
                  accessorFn: (row) => row.template_code ?? '—',
                },
                {
                  accessorKey: 'attempts',
                  header: t('sms.deliveries.colAttempts'),
                },
                {
                  id: 'error_message',
                  header: t('sms.deliveries.colError'),
                  accessorFn: (row) => row.error_message ?? '—',
                },
                {
                  id: 'created_at',
                  header: t('sms.deliveries.colTimestamp'),
                  accessorFn: (row) =>
                    formatHotelDateTime(row.sent_at ?? row.created_at),
                },
              ] as ColumnDef<SmsDeliverySummary>[]}
              renderMobileCard={(row) => (
                <MobileCardRow
                  title={row.recipient_masked}
                  subtitle={`${formatStatusLabel(row.provider)}${row.template_code ? ` · ${row.template_code}` : ''}`}
                  meta={
                    row.error_message
                      ? `${formatHotelDateTime(row.sent_at ?? row.created_at)} · ${row.error_message}`
                      : formatHotelDateTime(row.sent_at ?? row.created_at)
                  }
                  wrapMeta
                  status={
                    <StatusChip
                      status={row.status}
                      label={formatStatusLabel(row.status)}
                      tone={deliveryStatusTone(row.status)}
                    />
                  }
                />
              )}
            />

            {totalPages > 1 ? (
              <Stack
                direction="row"
                spacing={1}
                sx={{ justifyContent: 'flex-end', alignItems: 'center', mt: 2 }}
              >
                <Button
                  size="small"
                  disabled={page <= 1}
                  onClick={() => setPage((p) => Math.max(1, p - 1))}
                >
                  {t('sms.deliveries.prevPage')}
                </Button>
                <Typography variant="caption" color="text.secondary">
                  {t('sms.deliveries.pageInfo', { page, total: totalPages })}
                </Typography>
                <Button
                  size="small"
                  disabled={page >= totalPages}
                  onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
                >
                  {t('sms.deliveries.nextPage')}
                </Button>
              </Stack>
            ) : null}
          </>
        )}
      </Paper>
    </Stack>
  );
}
