import { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  MenuItem,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import CancelOutlinedIcon from '@mui/icons-material/CancelOutlined';
import EditIcon from '@mui/icons-material/Edit';
import ListAltOutlinedIcon from '@mui/icons-material/ListAltOutlined';
import SendOutlinedIcon from '@mui/icons-material/SendOutlined';
import VisibilityOutlinedIcon from '@mui/icons-material/VisibilityOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { statusLabel, useTranslation } from '../../../i18n';
import { formatStatusLabel } from '../../../utils/formatters';
import { LogoLoader } from '../../../components';
import { ActionsMenu } from '../../../components/common/ActionsMenu';
import PageHeader from '../../../components/common/PageHeader';
import { ResponsiveTabs } from '../../../components/common/ResponsiveTabs';
import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { PromotionsApi } from '../../promotions/api/promotionsApi';
import { SegmentsApi } from '../../segments/api';
import { CommunicationsApi } from '../api';
import { SmsTab } from '../components/SmsTab';
import { TemplatesTab } from '../components/TemplatesTab';
import type {
  CampaignInput,
  EmailCampaign,
  PreviewResponse,
} from '../types';

const STATUS_COLORS: Record<string, 'default' | 'info' | 'warning' | 'success' | 'error'> = {
  draft: 'default',
  scheduled: 'info',
  running: 'warning',
  completed: 'success',
  cancelled: 'default',
  failed: 'error',
};

function useErrorText() {
  const { t } = useTranslation('communications');
  const [error, setError] = useState<string | null>(null);
  const capture = (e: unknown) =>
    setError(e instanceof Error ? e.message : t('errors:api.server_error'));
  return { error, setError, capture };
}

const EMPTY_CAMPAIGN: CampaignInput = {
  name: '',
  campaign_type: 'announcement',
  subject: '',
  body_html: '',
  promotion_id: null,
  template_id: null,
  segment_id: null,
};

function CampaignDialog({
  open,
  initial,
  campaignId,
  onClose,
}: {
  open: boolean;
  initial: CampaignInput;
  campaignId: number | null;
  onClose: () => void;
}) {
  const { t } = useTranslation('communications');
  const isPhone = useIsPhone();
  const queryClient = useQueryClient();
  const { error, setError, capture } = useErrorText();
  const [form, setForm] = useState<CampaignInput>(initial);
  const promotions = useQuery({
    queryKey: ['communications', 'campaign-promotion-options'],
    queryFn: () =>
      PromotionsApi.listAdmin({
        page: 1,
        page_size: 100,
        status: 'live',
      }),
    enabled: open && form.campaign_type === 'promotion',
  });
  const segments = useQuery({
    queryKey: ['segments', 'campaign-options'],
    queryFn: () => SegmentsApi.list({ is_active: true, page_size: 100 }),
    enabled: open,
  });
  const audience = useQuery({
    queryKey: ['communications', 'audience', form.campaign_type, form.segment_id],
    queryFn: () => CommunicationsApi.audienceCount(form.campaign_type, form.segment_id),
    enabled: open,
  });
  const save = useMutation({
    mutationFn: (input: CampaignInput) =>
      campaignId === null
        ? CommunicationsApi.createCampaign(input)
        : CommunicationsApi.updateCampaign(campaignId, input),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ['communications', 'campaigns'] });
      onClose();
    },
    onError: capture,
  });
  const set = (patch: Partial<CampaignInput>) => setForm((f) => ({ ...f, ...patch }));

  return (
    <Dialog open={open} onClose={onClose} fullWidth maxWidth="md" fullScreen={isPhone}>
      <DialogTitle>{campaignId === null ? t('campaigns.new') : t('campaigns.edit')}</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          {error && <Alert severity="error">{error}</Alert>}
          <TextField
            label={t('campaigns.name')}
            value={form.name}
            onChange={(e) => set({ name: e.target.value })}
            fullWidth
          />
          <TextField
            select
            label={t('campaigns.type')}
            value={form.campaign_type}
            onChange={(e) =>
              set({
                campaign_type: e.target.value as CampaignInput['campaign_type'],
                promotion_id: null,
              })
            }
          >
            <MenuItem value="announcement">{t('campaigns.types.announcement')}</MenuItem>
            <MenuItem value="promotion">{t('campaigns.types.promotion')}</MenuItem>
          </TextField>
          {form.campaign_type === 'promotion' && (
            <TextField
              select
              label={t('campaigns.publishedPromotion')}
              value={form.promotion_id ?? ''}
              onChange={(e) =>
                set({ promotion_id: e.target.value ? Number(e.target.value) : null })
              }
              helperText={
                promotions.isError
                  ? t('campaigns.promotionsLoadFailed')
                  : t('campaigns.promotionHelp')
              }
              disabled={promotions.isLoading || promotions.isError}
              required
            >
              {promotions.isLoading ? (
                <MenuItem value="" disabled>
                  {t('campaigns.promotionsLoading')}
                </MenuItem>
              ) : null}
              {!promotions.isLoading && (promotions.data?.items.length ?? 0) === 0 ? (
                <MenuItem value="" disabled>
                  {t('campaigns.noPublishedPromotions')}
                </MenuItem>
              ) : null}
              {(promotions.data?.items ?? []).map((promotion) => (
                <MenuItem key={promotion.id} value={promotion.id}>
                  {promotion.name}
                </MenuItem>
              ))}
            </TextField>
          )}
          <TextField
            select
            label={t('campaigns.segment')}
            value={form.segment_id ?? ''}
            onChange={(e) =>
              set({ segment_id: e.target.value ? Number(e.target.value) : null })
            }
            helperText={
              segments.isError
                ? t('campaigns.segmentsLoadFailed')
                : form.segment_id
                  ? t('campaigns.segmentScopedHelp')
                  : t('campaigns.segmentAllHelp')
            }
            disabled={segments.isLoading || segments.isError}
          >
            <MenuItem value="">{t('campaigns.allEligibleGuests')}</MenuItem>
            {(segments.data?.items ?? []).map((s) => (
              <MenuItem key={s.id} value={s.id}>
                {s.name}
              </MenuItem>
            ))}
          </TextField>
          {audience.data && (
            <Alert severity="info" icon={false} sx={{ py: 0.5 }}>
              {t('campaigns.audienceLabel')} <strong>{audience.data.eligible}</strong>{' '}
              {t('campaigns.audienceEligible')}
              {form.segment_id
                ? t('campaigns.audienceOutsideSegment', { count: audience.data.excluded_segment })
                : ''}
            </Alert>
          )}
          <TextField
            label={t('campaigns.subject')}
            value={form.subject}
            onChange={(e) => set({ subject: e.target.value })}
            fullWidth
          />
          <TextField
            label={t('campaigns.bodyHtml')}
            value={form.body_html}
            onChange={(e) => set({ body_html: e.target.value })}
            fullWidth
            multiline
            minRows={8}
          />
        </Stack>
      </DialogContent>
      <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
        <Button onClick={onClose}>{t('common:actions.close')}</Button>
        <Button
          variant="contained"
          disabled={
            save.isPending ||
            (form.campaign_type === 'promotion' &&
              (form.promotion_id == null || promotions.isLoading || promotions.isError))
          }
          onClick={() => {
            setError(null);
            save.mutate(form);
          }}
        >
          {t('common:actions.save')}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function CampaignsTab() {
  const { t, tOr } = useTranslation('communications');
  const isPhone = useIsPhone();
  const queryClient = useQueryClient();
  const { error, setError, capture } = useErrorText();
  const [editor, setEditor] = useState<{ id: number | null; input: CampaignInput } | null>(null);
  const [preview, setPreview] = useState<PreviewResponse | null>(null);
  const [deliveriesFor, setDeliveriesFor] = useState<EmailCampaign | null>(null);
  const [testSendFor, setTestSendFor] = useState<EmailCampaign | null>(null);
  const [testEmail, setTestEmail] = useState('');
  const [notice, setNotice] = useState<string | null>(null);

  const campaigns = useQuery({
    queryKey: ['communications', 'campaigns'],
    queryFn: () => CommunicationsApi.listCampaigns({ page_size: 50 }),
  });
  const invalidate = () =>
    queryClient.invalidateQueries({ queryKey: ['communications', 'campaigns'] });

  const act = useMutation({
    mutationFn: async ({
      action,
      campaign,
    }: {
      action: 'schedule' | 'cancel' | 'preview';
      campaign: EmailCampaign;
    }) => {
      if (action === 'schedule') return CommunicationsApi.scheduleCampaign(campaign.id);
      if (action === 'cancel') return CommunicationsApi.cancelCampaign(campaign.id);
      const p = await CommunicationsApi.previewCampaign(campaign.id);
      setPreview(p);
      return campaign;
    },
    onSuccess: invalidate,
    onError: capture,
  });

  const testSend = useMutation({
    mutationFn: () =>
      CommunicationsApi.testSendCampaign(testSendFor!.id, testEmail),
    onSuccess: () => {
      setNotice(t('campaigns.testSent'));
      setTestSendFor(null);
    },
    onError: capture,
  });

  const deliveries = useQuery({
    queryKey: ['communications', 'deliveries', deliveriesFor?.id],
    queryFn: () => CommunicationsApi.listDeliveries(deliveriesFor!.id),
    enabled: deliveriesFor !== null,
  });

  if (campaigns.isLoading) return <LogoLoader variant="page" />;

  return (
    <Box>
      <Stack
        direction="row"
        sx={{
          justifyContent: "space-between",
          alignItems: "center",
          flexWrap: "wrap",
          gap: 1,
          mb: 2
        }}>
        <Typography variant="h6">{t('campaigns.title')}</Typography>
        <Button
          variant="contained"
          onClick={() => setEditor({ id: null, input: EMPTY_CAMPAIGN })}
        >
          {t('campaigns.new')}
        </Button>
      </Stack>
      {error && (
        <Alert severity="error" onClose={() => setError(null)} sx={{ mb: 2 }}>
          {error}
        </Alert>
      )}
      {notice && (
        <Alert severity="success" onClose={() => setNotice(null)} sx={{ mb: 2 }}>
          {notice}
        </Alert>
      )}
      <DataTable
        data={campaigns.data?.items ?? []}
        getRowId={(c) => String(c.id)}
        tableProps={{ size: 'small' }}
        containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
        getRowProps={() => ({ hover: true })}
        mobileCardFlush
        columns={[
          { accessorKey: 'name', header: t('campaigns.colName') },
          {
            id: 'campaign_type',
            header: t('campaigns.colType'),
            accessorFn: (c) => tOr(`campaigns.types.${c.campaign_type}`, formatStatusLabel(c.campaign_type)),
          },
          {
            accessorKey: 'status',
            header: t('campaigns.colStatus'),
            cell: ({ row }) => (
              <Chip
                size="small"
                label={statusLabel(t, 'campaign', row.original.status)}
                color={STATUS_COLORS[row.original.status] ?? 'default'}
              />
            ),
          },
          { accessorKey: 'total_recipients', header: t('campaigns.colRecipients') },
          {
            id: 'sent_failed',
            header: t('campaigns.colSentFailed'),
            accessorFn: (c) => `${c.sent_count} / ${c.failed_count}`,
          },
          {
            id: 'actions',
            header: t('campaigns.colActions'),
            enableSorting: false,
            meta: { align: 'right', stopRowClick: true },
            cell: ({ row }) => {
              const c = row.original;
              return (
                <Stack direction="row" spacing={1} sx={{ justifyContent: 'flex-end' }}>
                  {c.status === 'draft' && (
                    <>
                      <Button
                        size="small"
                        onClick={() =>
                          setEditor({
                            id: c.id,
                            input: {
                              name: c.name,
                              campaign_type: c.campaign_type,
                              subject: c.subject,
                              body_html: c.body_html,
                              body_text: c.body_text,
                              template_id: c.template_id,
                              promotion_id: c.promotion_id,
                              segment_id: c.segment_id,
                            },
                          })
                        }
                      >
                        {t('common:actions.edit')}
                      </Button>
                      <Button size="small" onClick={() => setTestSendFor(c)}>
                        {t('campaigns.testSend')}
                      </Button>
                      <Tooltip title={t('campaigns.sendTooltip')}>
                        <Button
                          size="small"
                          variant="outlined"
                          onClick={() => act.mutate({ action: 'schedule', campaign: c })}
                        >
                          {t('campaigns.send')}
                        </Button>
                      </Tooltip>
                    </>
                  )}
                  {(c.status === 'scheduled' || c.status === 'running') && (
                    <Button
                      size="small"
                      color="error"
                      onClick={() => act.mutate({ action: 'cancel', campaign: c })}
                    >
                      {t('common:actions.cancel')}
                    </Button>
                  )}
                  <Button size="small" onClick={() => act.mutate({ action: 'preview', campaign: c })}>
                    {t('campaigns.preview')}
                  </Button>
                  <Button size="small" onClick={() => setDeliveriesFor(c)}>
                    {t('campaigns.deliveries')}
                  </Button>
                </Stack>
              );
            },
          },
        ] as ColumnDef<EmailCampaign>[]}
        renderMobileCard={(c) => {
          const openEdit = () =>
            setEditor({
              id: c.id,
              input: {
                name: c.name,
                campaign_type: c.campaign_type,
                subject: c.subject,
                body_html: c.body_html,
                body_text: c.body_text,
                template_id: c.template_id,
                promotion_id: c.promotion_id,
                segment_id: c.segment_id,
              },
            });
          const menuActions = [
            ...(c.status === 'draft'
              ? [
                  { id: 'edit', label: t('common:actions.edit'), icon: <EditIcon fontSize="small" />, onClick: openEdit },
                  { id: 'test', label: t('campaigns.testSend'), icon: <SendOutlinedIcon fontSize="small" />, onClick: () => setTestSendFor(c) },
                  { id: 'send', label: t('campaigns.send'), icon: <SendOutlinedIcon fontSize="small" />, onClick: () => act.mutate({ action: 'schedule', campaign: c }) },
                ]
              : []),
            ...(c.status === 'scheduled' || c.status === 'running'
              ? [{ id: 'cancel', label: t('common:actions.cancel'), icon: <CancelOutlinedIcon fontSize="small" />, destructive: true, onClick: () => act.mutate({ action: 'cancel', campaign: c }) }]
              : []),
            { id: 'preview', label: t('campaigns.preview'), icon: <VisibilityOutlinedIcon fontSize="small" />, onClick: () => act.mutate({ action: 'preview', campaign: c }) },
            { id: 'deliveries', label: t('campaigns.deliveries'), icon: <ListAltOutlinedIcon fontSize="small" />, onClick: () => setDeliveriesFor(c) },
          ];
          return (
            <MobileCardRow
              title={c.name}
              subtitle={t('campaigns.rowSubtitle', {
                type: tOr(`campaigns.types.${c.campaign_type}`, formatStatusLabel(c.campaign_type)),
                count: c.total_recipients,
              })}
              wrapSubtitle
              meta={t('campaigns.rowMeta', {
                sent: c.sent_count,
                failed: c.failed_count,
              })}
              wrapMeta
              status={
                <Chip size="small" label={statusLabel(t, 'campaign', c.status)} color={STATUS_COLORS[c.status] ?? 'default'} />
              }
              onClick={() => act.mutate({ action: 'preview', campaign: c })}
              footer={
                <Stack direction="row" spacing={1} sx={{ alignItems: 'center', justifyContent: 'space-between', width: '100%' }}>
                  {c.status === 'draft' ? (
                    <Button size="small" variant="outlined" onClick={openEdit}>
                      {t('common:actions.edit')}
                    </Button>
                  ) : c.status === 'scheduled' || c.status === 'running' ? (
                    <Button
                      size="small"
                      color="error"
                      onClick={() => act.mutate({ action: 'cancel', campaign: c })}
                    >
                      {t('common:actions.cancel')}
                    </Button>
                  ) : (
                    <Button size="small" onClick={() => setDeliveriesFor(c)}>
                      {t('campaigns.deliveries')}
                    </Button>
                  )}
                  <ActionsMenu actions={menuActions} />
                </Stack>
              }
            />
          );
        }}
      />
      {editor && (
        <CampaignDialog
          open
          campaignId={editor.id}
          initial={editor.input}
          onClose={() => {
            setEditor(null);
            invalidate();
          }}
        />
      )}
      <Dialog open={preview !== null} onClose={() => setPreview(null)} fullWidth maxWidth="md" fullScreen={isPhone}>
        <DialogTitle>{t('campaigns.previewTitle', { subject: preview?.subject ?? '' })}</DialogTitle>
        <DialogContent>
          {preview && (
            <Stack spacing={2}>
              <Alert severity="info">
                {t('campaigns.previewAudience', {
                  eligible: preview.audience.eligible,
                  noEmail: preview.audience.excluded_no_email,
                  inactive: preview.audience.excluded_inactive,
                  unsubscribed: preview.audience.excluded_unsubscribed,
                  suppressed: preview.audience.excluded_suppressed,
                  segment:
                    preview.audience.excluded_segment > 0
                      ? t('campaigns.previewAudienceSegment', { count: preview.audience.excluded_segment })
                      : '',
                })}
              </Alert>
              <Box
                component="iframe"
                sandbox=""
                referrerPolicy="no-referrer"
                srcDoc={preview.body_html}
                title={t('campaigns.previewTitle', { subject: preview.subject })}
                sx={{
                  width: '100%',
                  minHeight: 360,
                  border: '1px solid',
                  borderColor: 'divider',
                  borderRadius: 1,
                  bgcolor: '#fff',
                }}
              />
            </Stack>
          )}
        </DialogContent>
        <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
          <Button onClick={() => setPreview(null)}>{t('common:actions.close')}</Button>
        </DialogActions>
      </Dialog>
      <Dialog open={testSendFor !== null} onClose={() => setTestSendFor(null)} fullWidth maxWidth="xs">
        <DialogTitle>{t('campaigns.testSendTitle')}</DialogTitle>
        <DialogContent>
          <TextField
            autoFocus
            type="email"
            label={t('campaigns.recipientEmail')}
            value={testEmail}
            onChange={(e) => setTestEmail(e.target.value)}
            fullWidth
            sx={{ mt: 1 }}
          />
        </DialogContent>
        <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
          <Button onClick={() => setTestSendFor(null)}>{t('common:actions.close')}</Button>
          <Button
            variant="contained"
            disabled={testSend.isPending || !testEmail}
            onClick={() => testSend.mutate()}
          >
            {t('campaigns.sendTest')}
          </Button>
        </DialogActions>
      </Dialog>
      <Dialog
        open={deliveriesFor !== null}
        onClose={() => setDeliveriesFor(null)}
        fullWidth
        maxWidth="md"
        fullScreen={isPhone}
      >
        <DialogTitle>{t('campaigns.deliveriesTitle', { name: deliveriesFor?.name ?? '' })}</DialogTitle>
        <DialogContent>
          <DataTable
            data={deliveries.data?.items ?? []}
            getRowId={(d) => String(d.id)}
            tableProps={{ size: 'small' }}
            containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
            mobileCardFlush
            columns={[
              { accessorKey: 'recipient_masked', header: t('campaigns.colRecipient') },
              {
                accessorKey: 'status',
                header: t('campaigns.colStatus'),
                cell: ({ row }) => statusLabel(t, 'email_delivery', row.original.status),
              },
              { accessorKey: 'attempts', header: t('campaigns.colAttempts') },
              {
                id: 'last_error',
                header: t('campaigns.colLastError'),
                accessorFn: (d) => d.last_error ?? '—',
              },
            ]}
            renderMobileCard={(d) => (
              <MobileCardRow
                title={d.recipient_masked}
                subtitle={t('campaigns.deliverySubtitle', {
                  count: d.attempts,
                  error: d.last_error ? ` · ${d.last_error}` : '',
                })}
                wrapSubtitle
                status={
                  <Chip
                    size="small"
                    variant="outlined"
                    label={statusLabel(t, 'email_delivery', d.status)}
                  />
                }
              />
            )}
          />
        </DialogContent>
        <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
          <Button onClick={() => setDeliveriesFor(null)}>{t('common:actions.close')}</Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
}

function SuppressionsTab() {
  const { t, tOr } = useTranslation('communications');
  const isPhone = useIsPhone();
  const queryClient = useQueryClient();
  const { error, setError, capture } = useErrorText();
  const [email, setEmail] = useState('');
  const suppressions = useQuery({
    queryKey: ['communications', 'suppressions'],
    queryFn: () => CommunicationsApi.listSuppressions(),
  });
  const invalidate = () =>
    queryClient.invalidateQueries({ queryKey: ['communications', 'suppressions'] });
  const add = useMutation({
    mutationFn: () => CommunicationsApi.addSuppression({ email, reason: 'manual' }),
    onSuccess: () => {
      setEmail('');
      invalidate();
    },
    onError: capture,
  });
  const remove = useMutation({
    mutationFn: (target: string) => CommunicationsApi.removeSuppression(target),
    onSuccess: invalidate,
    onError: capture,
  });

  return (
    <Box>
      <Typography variant="h6" sx={{ mb: 1 }}>
        {t('suppressions.title')}
      </Typography>
      <Typography
        variant="body2"
        sx={{
          color: "text.secondary",
          mb: 2
        }}>
        {t('suppressions.description')}
      </Typography>
      {error && (
        <Alert severity="error" onClose={() => setError(null)} sx={{ mb: 2 }}>
          {error}
        </Alert>
      )}
      <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1} sx={{ mb: 2 }}>
        <TextField
          size="small"
          type="email"
          fullWidth={isPhone}
          label={t('suppressions.emailLabel')}
          value={email}
          onChange={(e) => setEmail(e.target.value)}
        />
        <Button variant="outlined" disabled={!email || add.isPending} onClick={() => add.mutate()} sx={{ minHeight: 40 }}>
          {t('suppressions.suppress')}
        </Button>
      </Stack>
      <DataTable
        data={suppressions.data?.items ?? []}
        getRowId={(s) => String(s.id)}
        tableProps={{ size: 'small' }}
        containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
        mobileCardFlush
        columns={[
          { accessorKey: 'email', header: t('suppressions.colEmail') },
          {
            id: 'reason',
            header: t('suppressions.colReason'),
            accessorFn: (s) => tOr(`suppressions.reasons.${s.reason}`, formatStatusLabel(s.reason)),
          },
          {
            id: 'source',
            header: t('suppressions.colSource'),
            accessorFn: (s) =>
              s.source ? tOr(`suppressions.sources.${s.source}`, formatStatusLabel(s.source)) : '—',
          },
          {
            id: 'actions',
            header: t('suppressions.colActions'),
            enableSorting: false,
            meta: { align: 'right', stopRowClick: true },
            cell: ({ row }) => (
              <Button size="small" color="error" onClick={() => remove.mutate(row.original.email)}>
                {t('suppressions.remove')}
              </Button>
            ),
          },
        ]}
        renderMobileCard={(s) => (
          <MobileCardRow
            title={s.email}
            subtitle={t('suppressions.rowSubtitle', {
              reason: tOr(`suppressions.reasons.${s.reason}`, formatStatusLabel(s.reason)),
              source: s.source
                ? ` · ${tOr(`suppressions.sources.${s.source}`, formatStatusLabel(s.source))}`
                : '',
            })}
            wrapSubtitle
            footer={
              <Button size="small" color="error" onClick={() => remove.mutate(s.email)}>
                {t('suppressions.remove')}
              </Button>
            }
          />
        )}
      />
    </Box>
  );
}

export default function CommunicationsPage() {
  const { t } = useTranslation('communications');
  const [tab, setTab] = useState(0);
  const tabs = useMemo(
    () => [
      { label: t('tabs.campaigns'), node: <CampaignsTab /> },
      { label: t('tabs.templates'), node: <TemplatesTab /> },
      { label: t('tabs.suppressions'), node: <SuppressionsTab /> },
      { label: t('tabs.sms'), node: <SmsTab /> },
    ],
    [t]
  );
  return (
    <Box sx={{ px: { xs: 0, sm: 3 }, py: { xs: 1, sm: 3 } }}>
      <PageHeader title={t('pageTitle')} sx={{ mb: 2 }} />
      <Box sx={{ mb: 3 }}>
        <ResponsiveTabs
          value={String(tab)}
          onChange={(v) => setTab(Number(v))}
          phoneMode="scroll"
          tabs={tabs.map((item, idx) => ({ value: String(idx), label: item.label }))}
        />
      </Box>
      {tabs[tab].node}
    </Box>
  );
}
