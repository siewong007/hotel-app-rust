import { useMemo, useState } from 'react';
import {
  Alert,
  AlertTitle,
  Box,
  Button,
  Chip,
  IconButton,
  Paper,
  Stack,
  Tooltip,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import ContentCopyIcon from '@mui/icons-material/ContentCopy';
import DeleteOutlineIcon from '@mui/icons-material/DeleteOutlined';
import EventNoteIcon from '@mui/icons-material/EventNote';
import RefreshIcon from '@mui/icons-material/Refresh';
import SyncIcon from '@mui/icons-material/Sync';
import WarningAmberIcon from '@mui/icons-material/WarningAmber';
import { isHTTPError } from 'ky';

import { readErrorData } from '../../../api/client';
import {
  DataTable,
  EmptyState,
  LogoLoader,
  MobileCardRow,
  StatusChip,
  useConfirm,
  type ColumnDef,
} from '../../../components';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n/useTranslation';
import { formatHotelDateTime } from '../../../utils/date';
import { errorMessage } from '../../../utils/errorMessage';
import { formatDateRange, formatStatusLabel } from '../../../utils/formatters';
import {
  useIcalConflicts,
  useIcalFeeds,
  useIcalMutations,
} from '../hooks/useIcalFeeds';
import type {
  CreateIcalFeedRequest,
  IcalFeed,
  IcalFeedCreateResponse,
  IcalFeedDirection,
} from '../types';
import { IcalEventsDialog } from './IcalEventsDialog';
import { IcalFeedDialog } from './IcalFeedDialog';

interface Props {
  canManage: boolean;
}

type DirectionFilter = 'all' | IcalFeedDirection;

function extractApiError(err: unknown, fallback: string): string {
  if (isHTTPError(err)) {
    const data = readErrorData(err);
    if (typeof data.error === 'string' && data.error) return data.error;
    if (typeof data.message === 'string' && data.message) return data.message;
  }
  return errorMessage(err, fallback);
}

function fullExportUrl(relativeOrAbsolute: string): string {
  if (/^https?:\/\//i.test(relativeOrAbsolute)) return relativeOrAbsolute;
  const origin =
    typeof window !== 'undefined' && window.location?.origin
      ? window.location.origin
      : '';
  return `${origin}${relativeOrAbsolute}`;
}

export const IcalSyncTab = ({ canManage }: Props) => {
  const { t } = useTranslation('channels');
  const isPhone = useIsPhone();
  const confirm = useConfirm();

  const [directionFilter, setDirectionFilter] = useState<DirectionFilter>('all');
  const [dialogState, setDialogState] = useState<{
    open: boolean;
    direction: IcalFeedDirection;
  }>({ open: false, direction: 'import' });
  const [dialogError, setDialogError] = useState<string | null>(null);
  const [createdExport, setCreatedExport] = useState<IcalFeedCreateResponse | null>(null);
  const [copiedUrl, setCopiedUrl] = useState(false);
  const [notice, setNotice] = useState<{
    severity: 'success' | 'warning' | 'error';
    text: string;
  } | null>(null);
  const [eventsFeed, setEventsFeed] = useState<IcalFeed | null>(null);

  const queryFilter = useMemo(
    () => (directionFilter === 'all' ? undefined : { direction: directionFilter }),
    [directionFilter],
  );
  const feedsQuery = useIcalFeeds(queryFilter);
  const conflictsQuery = useIcalConflicts();
  const mutations = useIcalMutations();

  const feeds = feedsQuery.data ?? [];
  const conflicts = conflictsQuery.data ?? [];

  const handleCreate = async (input: CreateIcalFeedRequest) => {
    setDialogError(null);
    try {
      const created = await mutations.createFeed.mutateAsync(input);
      setDialogState((prev) => ({ ...prev, open: false }));
      if (created.export_url) {
        setCreatedExport(created);
        setCopiedUrl(false);
      } else {
        setNotice({
          severity: 'success',
          text: t('ical.messages.feedCreated', { name: created.name }),
        });
      }
    } catch (err) {
      setDialogError(extractApiError(err, t('ical.errors.createFailed')));
    }
  };

  const handleCopyExportUrl = async () => {
    if (!createdExport?.export_url) return;
    const url = fullExportUrl(createdExport.export_url);
    try {
      await navigator.clipboard.writeText(url);
      setCopiedUrl(true);
    } catch {
      setNotice({ severity: 'error', text: t('ical.errors.copyFailed') });
    }
  };

  const handleSync = async (feed: IcalFeed) => {
    setNotice(null);
    try {
      const res = await mutations.syncFeed.mutateAsync(feed.id);
      setNotice({
        severity: res.conflicts_detected > 0 ? 'warning' : 'success',
        text: t('ical.messages.syncCompleted', {
          name: feed.name,
          parsed: res.events_parsed,
          conflicts: res.conflicts_detected,
        }),
      });
    } catch (err) {
      setNotice({
        severity: 'error',
        text: extractApiError(err, t('ical.errors.syncFailed')),
      });
    }
  };

  const handleToggleActive = async (feed: IcalFeed) => {
    setNotice(null);
    try {
      await mutations.updateFeed.mutateAsync({
        id: feed.id,
        input: { is_active: !feed.is_active },
      });
    } catch (err) {
      setNotice({
        severity: 'error',
        text: extractApiError(err, t('ical.errors.updateFailed')),
      });
    }
  };

  const handleDelete = async (feed: IcalFeed) => {
    const ok = await confirm({
      title: t('ical.confirm.deleteTitle'),
      message: t('ical.confirm.deleteMessage', { name: feed.name }),
      confirmText: t('common:actions.delete'),
      severity: 'warning',
    });
    if (!ok) return;
    setNotice(null);
    try {
      await mutations.deleteFeed.mutateAsync(feed.id);
      setNotice({
        severity: 'success',
        text: t('ical.messages.feedDeleted', { name: feed.name }),
      });
    } catch (err) {
      setNotice({
        severity: 'error',
        text: extractApiError(err, t('ical.errors.deleteFailed')),
      });
    }
  };

  const scopeLabel = (feed: IcalFeed): string => {
    const parts: string[] = [];
    if (feed.channel_name) parts.push(feed.channel_name);
    if (feed.room_number) parts.push(t('ical.scopeRoom', { room: feed.room_number }));
    else if (feed.room_type_name) parts.push(feed.room_type_name);
    return parts.length > 0 ? parts.join(' · ') : t('ical.scopeAllRooms');
  };

  const syncTone = (status: string | null): 'success' | 'error' | 'warning' | 'neutral' => {
    if (status === 'ok') return 'success';
    if (status === 'conflict') return 'warning';
    if (status === 'error') return 'error';
    return 'neutral';
  };

  const syncingId =
    mutations.syncFeed.isPending && typeof mutations.syncFeed.variables === 'number'
      ? mutations.syncFeed.variables
      : null;

  return (
    <Stack spacing={2}>
      {createdExport?.export_url ? (
        <Alert
          severity="success"
          onClose={() => setCreatedExport(null)}
          sx={{
            border: '1px solid var(--hotel-border-subtle, currentColor)',
          }}
          action={
            <Button
              size="small"
              color="inherit"
              startIcon={<ContentCopyIcon fontSize="small" />}
              onClick={() => void handleCopyExportUrl()}
            >
              {copiedUrl ? t('ical.exportBanner.copied') : t('ical.exportBanner.copy')}
            </Button>
          }
        >
          <AlertTitle>
            {t('ical.exportBanner.title', { name: createdExport.name })}
          </AlertTitle>
          <Typography variant="body2" sx={{ mb: 0.75 }}>
            {t('ical.exportBanner.body')}
          </Typography>
          <Box
            component="code"
            sx={{
              display: 'block',
              p: 1,
              borderRadius: 1,
              bgcolor: 'action.hover',
              wordBreak: 'break-all',
              fontSize: '0.8125rem',
            }}
          >
            {fullExportUrl(createdExport.export_url)}
          </Box>
        </Alert>
      ) : null}

      {notice ? (
        <Alert severity={notice.severity} onClose={() => setNotice(null)}>
          {notice.text}
        </Alert>
      ) : null}

      {conflicts.length > 0 ? (
        <Alert
          severity="warning"
          icon={<WarningAmberIcon />}
          sx={{ '& .MuiAlert-message': { width: '100%' } }}
        >
          <AlertTitle>
            {t('ical.conflicts.alertTitle', { count: conflicts.length })}
          </AlertTitle>
          <Stack spacing={0.75} sx={{ mt: 0.5 }}>
            {conflicts.map((item) => (
              <Typography key={item.event_id} variant="body2">
                {t('ical.conflicts.itemLine', {
                  feed: item.feed_name,
                  room: item.room_number ?? t('ical.scopeAllRooms'),
                  dates: formatDateRange(item.start_date, item.end_date),
                  booking:
                    item.conflict_booking_number ??
                    (item.conflict_booking_id ? `#${item.conflict_booking_id}` : '—'),
                })}
                {item.summary ? ` (${item.summary})` : ''}
              </Typography>
            ))}
          </Stack>
        </Alert>
      ) : null}

      <Paper variant="outlined" sx={{ borderRadius: 3, p: 2 }}>
        <Stack
          direction={{ xs: 'column', sm: 'row' }}
          spacing={1.5}
          sx={{ justifyContent: 'space-between', alignItems: { sm: 'center' }, mb: 2 }}
        >
          <Stack direction="row" spacing={1} useFlexGap sx={{ flexWrap: 'wrap', alignItems: 'center' }}>
            {(['all', 'import', 'export'] as const).map((dir) => (
              <Chip
                key={dir}
                label={t(`ical.filters.${dir}`)}
                color={directionFilter === dir ? 'primary' : 'default'}
                variant={directionFilter === dir ? 'filled' : 'outlined'}
                onClick={() => setDirectionFilter(dir)}
                aria-pressed={directionFilter === dir}
              />
            ))}
            <Tooltip title={t('ical.actions.refresh')}>
              <span>
                <IconButton
                  size="small"
                  aria-label={t('ical.actions.refresh')}
                  onClick={() => {
                    void feedsQuery.refetch();
                    void conflictsQuery.refetch();
                  }}
                  disabled={feedsQuery.isFetching}
                >
                  <RefreshIcon fontSize="small" />
                </IconButton>
              </span>
            </Tooltip>
          </Stack>

          {canManage ? (
            <Stack direction="row" spacing={1} useFlexGap sx={{ flexWrap: 'wrap' }}>
              <Button
                variant="outlined"
                size="small"
                startIcon={<AddIcon />}
                onClick={() => {
                  setDialogError(null);
                  setDialogState({ open: true, direction: 'export' });
                }}
              >
                {t('ical.actions.newExport')}
              </Button>
              <Button
                variant="contained"
                size="small"
                startIcon={<AddIcon />}
                onClick={() => {
                  setDialogError(null);
                  setDialogState({ open: true, direction: 'import' });
                }}
              >
                {t('ical.actions.newImport')}
              </Button>
            </Stack>
          ) : null}
        </Stack>

        {feedsQuery.isLoading ? (
          <LogoLoader variant="inline" />
        ) : feedsQuery.isError ? (
          <Alert severity="error">{t('ical.errors.loadFailed')}</Alert>
        ) : feeds.length === 0 ? (
          <EmptyState
            title={t('ical.empty.title')}
            description={t('ical.empty.body')}
          />
        ) : (
          <DataTable
            data={feeds}
            getRowId={(feed) => String(feed.id)}
            isMobile={isPhone}
            mobileCardFlush
            tableProps={{ size: 'small', 'aria-label': t('ical.tableAria') }}
            containerProps={{ sx: { overflowX: 'auto' } }}
            getRowProps={() => ({ hover: true })}
            columns={[
              {
                accessorKey: 'name',
                header: t('ical.columns.name'),
                cell: ({ row }) => (
                  <Box>
                    <Typography variant="body2" sx={{ fontWeight: 600 }}>
                      {row.original.name}
                    </Typography>
                    <Typography variant="caption" color="text.secondary">
                      {scopeLabel(row.original)}
                    </Typography>
                    {row.original.external_url ? (
                      <Typography
                        variant="caption"
                        color="text.secondary"
                        sx={{ display: 'block', maxWidth: 260 }}
                        noWrap
                      >
                        {row.original.external_url}
                      </Typography>
                    ) : null}
                  </Box>
                ),
              },
              {
                accessorKey: 'direction',
                header: t('ical.columns.direction'),
                cell: ({ row }) => (
                  <Chip
                    size="small"
                    variant="outlined"
                    color={row.original.direction === 'export' ? 'info' : 'secondary'}
                    label={
                      row.original.direction === 'export'
                        ? t('ical.directions.export')
                        : t('ical.directions.import')
                    }
                  />
                ),
              },
              {
                id: 'sync_status',
                header: t('ical.columns.status'),
                cell: ({ row }) => (
                  <Stack direction="row" spacing={0.75} useFlexGap sx={{ flexWrap: 'wrap' }}>
                    <StatusChip
                      status={row.original.is_active ? 'active' : 'inactive'}
                      label={
                        row.original.is_active ? t('status.active') : t('status.inactive')
                      }
                      tone={row.original.is_active ? 'success' : 'neutral'}
                    />
                    {row.original.last_sync_status ? (
                      <Tooltip title={row.original.last_sync_error ?? ''}>
                        <span>
                          <StatusChip
                            status={row.original.last_sync_status}
                            label={formatStatusLabel(row.original.last_sync_status)}
                            tone={syncTone(row.original.last_sync_status)}
                          />
                        </span>
                      </Tooltip>
                    ) : null}
                  </Stack>
                ),
              },
              {
                id: 'last_synced_at',
                header: t('ical.columns.lastSynced'),
                accessorFn: (feed) =>
                  feed.last_synced_at ? formatHotelDateTime(feed.last_synced_at) : '—',
              },
              {
                id: 'actions',
                header: t('ical.columns.actions'),
                enableSorting: false,
                meta: { align: 'right', stopRowClick: true },
                cell: ({ row }) => {
                  const feed = row.original;
                  const isImport = feed.direction === 'import';
                  const isSyncing = syncingId === feed.id;
                  return (
                    <Stack direction="row" spacing={0.5} sx={{ justifyContent: 'flex-end' }}>
                      {isImport && canManage ? (
                        <Button
                          size="small"
                          variant="outlined"
                          startIcon={<SyncIcon fontSize="small" />}
                          disabled={!feed.is_active || isSyncing}
                          onClick={() => void handleSync(feed)}
                        >
                          {isSyncing ? t('ical.actions.syncing') : t('ical.actions.sync')}
                        </Button>
                      ) : null}
                      {isImport ? (
                        <Tooltip title={t('ical.actions.viewEvents')}>
                          <IconButton
                            size="small"
                            aria-label={t('ical.actions.viewEventsAria', { name: feed.name })}
                            onClick={() => setEventsFeed(feed)}
                          >
                            <EventNoteIcon fontSize="small" />
                          </IconButton>
                        </Tooltip>
                      ) : null}
                      {canManage ? (
                        <>
                          <Button
                            size="small"
                            onClick={() => void handleToggleActive(feed)}
                          >
                            {feed.is_active
                              ? t('ical.actions.disable')
                              : t('ical.actions.enable')}
                          </Button>
                          <Tooltip title={t('common:actions.delete')}>
                            <IconButton
                              size="small"
                              color="error"
                              aria-label={t('ical.actions.deleteAria', { name: feed.name })}
                              onClick={() => void handleDelete(feed)}
                            >
                              <DeleteOutlineIcon fontSize="small" />
                            </IconButton>
                          </Tooltip>
                        </>
                      ) : null}
                    </Stack>
                  );
                },
              },
            ] as ColumnDef<IcalFeed>[]}
            renderMobileCard={(feed) => {
              const isImport = feed.direction === 'import';
              const isSyncing = syncingId === feed.id;
              return (
                <MobileCardRow
                  title={feed.name}
                  subtitle={scopeLabel(feed)}
                  meta={
                    feed.last_synced_at
                      ? t('ical.lastSyncedMeta', {
                          time: formatHotelDateTime(feed.last_synced_at),
                        })
                      : undefined
                  }
                  status={
                    <Stack direction="row" spacing={0.5}>
                      <Chip
                        size="small"
                        variant="outlined"
                        label={
                          feed.direction === 'export'
                            ? t('ical.directions.export')
                            : t('ical.directions.import')
                        }
                      />
                      <StatusChip
                        status={feed.is_active ? 'active' : 'inactive'}
                        label={feed.is_active ? t('status.active') : t('status.inactive')}
                        tone={feed.is_active ? 'success' : 'neutral'}
                      />
                    </Stack>
                  }
                  footer={
                    <Stack direction="row" spacing={1} useFlexGap sx={{ flexWrap: 'wrap' }}>
                      {isImport && canManage ? (
                        <Button
                          size="small"
                          variant="outlined"
                          startIcon={<SyncIcon fontSize="small" />}
                          disabled={!feed.is_active || isSyncing}
                          onClick={() => void handleSync(feed)}
                        >
                          {isSyncing ? t('ical.actions.syncing') : t('ical.actions.sync')}
                        </Button>
                      ) : null}
                      {isImport ? (
                        <Button size="small" onClick={() => setEventsFeed(feed)}>
                          {t('ical.actions.viewEvents')}
                        </Button>
                      ) : null}
                      {canManage ? (
                        <Button
                          size="small"
                          color="error"
                          onClick={() => void handleDelete(feed)}
                        >
                          {t('common:actions.delete')}
                        </Button>
                      ) : null}
                    </Stack>
                  }
                />
              );
            }}
          />
        )}
      </Paper>

      <IcalFeedDialog
        open={dialogState.open}
        initialDirection={dialogState.direction}
        saving={mutations.createFeed.isPending}
        errorMessage={dialogError}
        onClose={() => setDialogState((prev) => ({ ...prev, open: false }))}
        onSubmit={(input) => void handleCreate(input)}
      />

      <IcalEventsDialog feed={eventsFeed} onClose={() => setEventsFeed(null)} />
    </Stack>
  );
};
