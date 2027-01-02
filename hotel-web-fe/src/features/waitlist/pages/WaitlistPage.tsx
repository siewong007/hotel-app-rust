import React, { useCallback, useMemo, useState } from 'react';
import {
  Alert,
  AlertTitle,
  Box,
  Button,
  Chip,
  Container,
  IconButton,
  MenuItem,
  Paper,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import CancelOutlinedIcon from '@mui/icons-material/CancelOutlined';
import CheckCircleOutlinedIcon from '@mui/icons-material/CheckCircleOutlined';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import HourglassEmptyIcon from '@mui/icons-material/HourglassEmpty';
import NotificationsActiveOutlinedIcon from '@mui/icons-material/NotificationsActiveOutlined';
import RefreshIcon from '@mui/icons-material/Refresh';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { RoomsService } from '../../../api/rooms.service';
import { queryKeys } from '../../../api/queryKeys';
import {
  WaitlistService,
  type CreateWaitlistRequest,
  type WaitlistEntry,
} from '../../../api/waitlist.service';
import { useAuth } from '../../../auth/AuthContext';
import {
  BottomSheet,
  DataTable,
  EmptyState,
  LogoLoader,
  MobileCardRow,
  PageHeader,
  StatStrip,
  StatusChip,
  useConfirm,
  type ColumnDef,
  type StatusTone,
} from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { formatHotelDate } from '../../../utils/date';
import { toMoneyNumber } from '../../../utils/money';
import { WaitlistActionDialog, WaitlistFormDialog } from '../components/WaitlistDialogs';

const WAITLIST_STATUS_TONE: Record<string, StatusTone> = {
  waiting: 'warning',
  notified: 'info',
  converted: 'success',
  expired: 'neutral',
  cancelled: 'error',
};

const WAITLIST_STATUSES = ['waiting', 'notified', 'converted', 'expired', 'cancelled'] as const;

const WaitlistPage: React.FC = () => {
  const { t } = useTranslation('operations');
  const { hasPermission } = useAuth();
  const canCreate = hasPermission('bookings:create');
  const canUpdate = hasPermission('bookings:update');
  const { format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();
  const confirm = useConfirm();
  const queryClient = useQueryClient();

  const [statusFilter, setStatusFilter] = useState('all');
  const [roomTypeFilter, setRoomTypeFilter] = useState('all');
  const [search, setSearch] = useState('');
  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<WaitlistEntry | null>(null);
  const [actionTarget, setActionTarget] = useState<WaitlistEntry | null>(null);
  const [actionMode, setActionMode] = useState<'notify' | 'convert' | null>(null);
  const [mobileSelected, setMobileSelected] = useState<WaitlistEntry | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);

  const listParams = useMemo(
    () => ({
      status: statusFilter !== 'all' ? statusFilter : undefined,
      room_type_id: roomTypeFilter !== 'all' ? Number.parseInt(roomTypeFilter, 10) : undefined,
      search: search.trim() || undefined,
    }),
    [statusFilter, roomTypeFilter, search],
  );

  const { data: roomTypes = [] } = useQuery({
    queryKey: queryKeys.roomTypes.list(),
    queryFn: () => RoomsService.getRoomTypes(),
  });

  const { data: entries = [], isLoading, error, refetch } = useQuery({
    queryKey: queryKeys.waitlist.list(listParams),
    queryFn: () => WaitlistService.listEntries(listParams),
  });

  const { data: matches = [] } = useQuery({
    queryKey: queryKeys.waitlist.matches(),
    queryFn: () => WaitlistService.getMatches(),
  });

  const invalidate = () => queryClient.invalidateQueries({ queryKey: queryKeys.waitlist.all });

  const saveMutation = useMutation({
    mutationFn: (payload: CreateWaitlistRequest) =>
      editing
        ? WaitlistService.updateEntry(editing.id, payload)
        : WaitlistService.createEntry(payload),
    onSuccess: async () => {
      await invalidate();
      setFormOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const notifyMutation = useMutation({
    mutationFn: ({ id, notes }: { id: number; notes?: string | null }) =>
      WaitlistService.notifyEntry(id, { notes }),
    onSuccess: async () => {
      await invalidate();
      setActionTarget(null);
      setActionMode(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const convertMutation = useMutation({
    mutationFn: ({ id, converted_booking_id }: { id: number; converted_booking_id?: number | null }) =>
      WaitlistService.convertEntry(id, { converted_booking_id }),
    onSuccess: async () => {
      await invalidate();
      setActionTarget(null);
      setActionMode(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const { mutate: cancelMutate } = useMutation({
    mutationFn: (id: number) => WaitlistService.updateEntry(id, { status: 'cancelled' }),
    onSuccess: invalidate,
  });

  const { mutateAsync: deleteWaitlistMutate } = useMutation({
    mutationFn: (id: number) => WaitlistService.deleteEntry(id),
    onSuccess: invalidate,
  });

  const handleDelete = useCallback(
    async (entry: WaitlistEntry) => {
      const ok = await confirm({
        title: t('waitlist.actions.confirmDeleteTitle'),
        message: t('waitlist.actions.confirmDeleteBody'),
        confirmText: t('common.delete'),
        cancelText: t('common.cancel'),
        severity: 'error',
      });
      if (ok) await deleteWaitlistMutate(entry.id);
    },
    [confirm, deleteWaitlistMutate, t],
  );

  const kpis = useMemo(
    () => [
      { key: 'total', label: t('waitlist.kpi.total'), value: entries.length },
      {
        key: 'waiting',
        label: t('waitlist.kpi.waiting'),
        value: entries.filter((e) => e.status === 'waiting').length,
        color: 'var(--hotel-warning)',
      },
      {
        key: 'notified',
        label: t('waitlist.kpi.notified'),
        value: entries.filter((e) => e.status === 'notified').length,
        color: 'var(--hotel-info)',
      },
      {
        key: 'matches',
        label: t('waitlist.kpi.liveMatches'),
        value: matches.length,
        color: 'var(--hotel-success)',
      },
    ],
    [entries, matches, t],
  );

  const columns = useMemo<ColumnDef<WaitlistEntry>[]>(
    () => [
      {
        accessorKey: 'guest_name',
        header: t('waitlist.cols.guest'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.guest_name}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {[row.original.guest_email, row.original.guest_phone].filter(Boolean).join(' · ') || '—'}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'room_type_name',
        header: t('waitlist.cols.roomType'),
        cell: ({ row }) => row.original.room_type_name || `#${row.original.room_type_id}`,
      },
      {
        accessorKey: 'check_in_date',
        header: t('waitlist.cols.dates'),
        cell: ({ row }) =>
          `${formatHotelDate(row.original.check_in_date)} → ${formatHotelDate(row.original.check_out_date)}`,
      },
      {
        id: 'party',
        header: t('waitlist.cols.party'),
        cell: ({ row }) => `${row.original.adults}A / ${row.original.children}C`,
      },
      {
        accessorKey: 'max_rate',
        header: t('waitlist.cols.maxRate'),
        cell: ({ row }) =>
          row.original.max_rate !== null
            ? formatCurrency(toMoneyNumber(row.original.max_rate))
            : '—',
      },
      {
        accessorKey: 'priority',
        header: t('waitlist.cols.priority'),
        cell: ({ row }) => <Chip size="small" label={String(row.original.priority)} />,
      },
      {
        accessorKey: 'status',
        header: t('waitlist.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.status}
            label={t(`waitlist.statuses.${row.original.status}`)}
            tone={WAITLIST_STATUS_TONE[row.original.status] ?? 'neutral'}
          />
        ),
      },
      ...(canUpdate
        ? [
            {
              id: 'actions',
              header: t('common.actions'),
              cell: ({ row }) => {
                const actionable =
                  row.original.status === 'waiting' || row.original.status === 'notified';
                return (
                  <Stack direction="row" spacing={0.5}>
                    {actionable && (
                      <>
                        <Tooltip title={t('waitlist.actions.notify')}>
                          <IconButton
                            size="small"
                            color="info"
                            aria-label={t('waitlist.actions.notify')}
                            onClick={() => {
                              setModalError(null);
                              setActionTarget(row.original);
                              setActionMode('notify');
                            }}
                          >
                            <NotificationsActiveOutlinedIcon fontSize="small" />
                          </IconButton>
                        </Tooltip>
                        <Tooltip title={t('waitlist.actions.convert')}>
                          <IconButton
                            size="small"
                            color="success"
                            aria-label={t('waitlist.actions.convert')}
                            onClick={() => {
                              setModalError(null);
                              setActionTarget(row.original);
                              setActionMode('convert');
                            }}
                          >
                            <CheckCircleOutlinedIcon fontSize="small" />
                          </IconButton>
                        </Tooltip>
                        <Tooltip title={t('waitlist.actions.cancel')}>
                          <IconButton
                            size="small"
                            color="warning"
                            aria-label={t('waitlist.actions.cancel')}
                            onClick={() => cancelMutate(row.original.id)}
                          >
                            <CancelOutlinedIcon fontSize="small" />
                          </IconButton>
                        </Tooltip>
                      </>
                    )}
                    <Tooltip title={t('common.edit')}>
                      <IconButton
                        size="small"
                        aria-label={t('common.edit')}
                        onClick={() => {
                          setEditing(row.original);
                          setModalError(null);
                          setFormOpen(true);
                        }}
                      >
                        <EditOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                    <Tooltip title={t('common.delete')}>
                      <IconButton
                        size="small"
                        color="error"
                        aria-label={t('common.delete')}
                        onClick={() => void handleDelete(row.original)}
                      >
                        <DeleteOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                  </Stack>
                );
              },
            } satisfies ColumnDef<WaitlistEntry>,
          ]
        : []),
    ],
    [canUpdate, cancelMutate, formatCurrency, handleDelete, t],
  );

  if (isLoading && entries.length === 0) {
    return <LogoLoader variant="page" minHeight="60vh" />;
  }

  return (
    <Container maxWidth="xl" sx={{ py: 3 }}>
      <PageHeader
        kicker={t('waitlist.kicker')}
        title={t('waitlist.title')}
        subtitle={t('waitlist.subtitle')}
        actions={
          <Stack direction="row" spacing={1}>
            <Button startIcon={<RefreshIcon />} variant="outlined" onClick={() => void refetch()}>
              {t('common.refresh')}
            </Button>
            {canCreate && (
              <Button
                startIcon={<AddIcon />}
                variant="contained"
                onClick={() => {
                  setEditing(null);
                  setModalError(null);
                  setFormOpen(true);
                }}
              >
                {t('waitlist.addEntry')}
              </Button>
            )}
          </Stack>
        }
      />

      {error && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {(error as Error).message}
        </Alert>
      )}

      {matches.length > 0 && (
        <Alert severity="success" sx={{ mb: 2.5 }} data-testid="waitlist-matches-banner">
          <AlertTitle>{t('waitlist.matchesBannerTitle', { count: matches.length })}</AlertTitle>
          <Typography variant="body2" sx={{ mb: 1 }}>
            {t('waitlist.matchesBannerSubtitle')}
          </Typography>
          <Stack spacing={1}>
            {matches.map((match) => (
              <Stack
                key={match.id}
                direction={{ xs: 'column', sm: 'row' }}
                spacing={1}
                sx={{ alignItems: { sm: 'center' }, justifyContent: 'space-between' }}
              >
                <Typography variant="body2" sx={{ fontWeight: 600 }}>
                  {`${match.guest_name} · ${match.room_type_name || `#${match.room_type_id}`} (${formatHotelDate(match.check_in_date)} → ${formatHotelDate(match.check_out_date)}) · ${t('waitlist.availableCount', { count: match.available_rooms })}`}
                </Typography>
                {canUpdate && (
                  <Stack direction="row" spacing={1}>
                    <Button
                      size="small"
                      variant="outlined"
                      onClick={() => {
                        setModalError(null);
                        setActionTarget(match);
                        setActionMode('notify');
                      }}
                    >
                      {t('waitlist.actions.notify')}
                    </Button>
                    <Button
                      size="small"
                      variant="contained"
                      color="success"
                      onClick={() => {
                        setModalError(null);
                        setActionTarget(match);
                        setActionMode('convert');
                      }}
                    >
                      {t('waitlist.actions.convert')}
                    </Button>
                  </Stack>
                )}
              </Stack>
            ))}
          </Stack>
        </Alert>
      )}

      <StatStrip items={kpis} sx={{ mb: 2.5 }} />

      <Paper sx={{ p: 2, mb: 2 }}>
        <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
          <TextField
            size="small"
            placeholder={t('waitlist.searchPlaceholder')}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            sx={{ flex: 1 }}
          />
          <TextField
            select
            size="small"
            label={t('waitlist.statusFilter')}
            value={statusFilter}
            onChange={(e) => setStatusFilter(e.target.value)}
            sx={{ minWidth: 160 }}
          >
            <MenuItem value="all">{t('common.all')}</MenuItem>
            {WAITLIST_STATUSES.map((st) => (
              <MenuItem key={st} value={st}>
                {t(`waitlist.statuses.${st}`)}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            select
            size="small"
            label={t('waitlist.roomTypeFilter')}
            value={roomTypeFilter}
            onChange={(e) => setRoomTypeFilter(e.target.value)}
            sx={{ minWidth: 180 }}
          >
            <MenuItem value="all">{t('common.all')}</MenuItem>
            {roomTypes.map((rt) => (
              <MenuItem key={rt.id} value={String(rt.id)}>
                {rt.name}
              </MenuItem>
            ))}
          </TextField>
        </Stack>
      </Paper>

      <DataTable
        data={entries}
        columns={columns}
        loading={isLoading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<HourglassEmptyIcon />} title={t('waitlist.empty')} />}
        mobileCardFlush
        renderMobileCard={(entry) => (
          <MobileCardRow
            title={entry.guest_name}
            subtitle={entry.room_type_name || `#${entry.room_type_id}`}
            status={
              <StatusChip
                status={entry.status}
                label={t(`waitlist.statuses.${entry.status}`)}
                tone={WAITLIST_STATUS_TONE[entry.status] ?? 'neutral'}
              />
            }
            meta={`${formatHotelDate(entry.check_in_date)} → ${formatHotelDate(entry.check_out_date)} · ${t('waitlist.cols.priority')}: ${entry.priority}`}
            onClick={canUpdate ? () => setMobileSelected(entry) : undefined}
          />
        )}
      />

      <WaitlistFormDialog
        open={formOpen}
        entry={editing}
        roomTypes={roomTypes}
        saving={saveMutation.isPending}
        error={modalError}
        onClose={() => setFormOpen(false)}
        onSubmit={async (payload) => {
          await saveMutation.mutateAsync(payload);
        }}
      />

      <WaitlistActionDialog
        entry={actionTarget}
        mode={actionMode}
        saving={notifyMutation.isPending || convertMutation.isPending}
        error={modalError}
        onClose={() => {
          setActionTarget(null);
          setActionMode(null);
        }}
        onNotify={async (id, payload) => {
          await notifyMutation.mutateAsync({ id, notes: payload.notes });
        }}
        onConvert={async (id, payload) => {
          await convertMutation.mutateAsync({
            id,
            converted_booking_id: payload.converted_booking_id,
          });
        }}
      />

      {isPhone && (
        <BottomSheet
          open={Boolean(mobileSelected)}
          onClose={() => setMobileSelected(null)}
          title={mobileSelected?.guest_name}
        >
          {mobileSelected && (
            <Stack spacing={1.5}>
              {(mobileSelected.status === 'waiting' || mobileSelected.status === 'notified') && (
                <>
                  <Button
                    variant="outlined"
                    fullWidth
                    onClick={() => {
                      const target = mobileSelected;
                      setMobileSelected(null);
                      setModalError(null);
                      setActionTarget(target);
                      setActionMode('notify');
                    }}
                  >
                    {t('waitlist.actions.notify')}
                  </Button>
                  <Button
                    variant="contained"
                    color="success"
                    fullWidth
                    onClick={() => {
                      const target = mobileSelected;
                      setMobileSelected(null);
                      setModalError(null);
                      setActionTarget(target);
                      setActionMode('convert');
                    }}
                  >
                    {t('waitlist.actions.convert')}
                  </Button>
                </>
              )}
              <Button
                variant="outlined"
                fullWidth
                onClick={() => {
                  const target = mobileSelected;
                  setMobileSelected(null);
                  setEditing(target);
                  setModalError(null);
                  setFormOpen(true);
                }}
              >
                {t('common.edit')}
              </Button>
            </Stack>
          )}
        </BottomSheet>
      )}
    </Container>
  );
};

export default WaitlistPage;
