import React, { useCallback, useMemo, useState } from 'react';
import {
  Alert,
  AlertTitle,
  Box,
  Button,
  Chip,
  Container,
  IconButton,
  LinearProgress,
  MenuItem,
  Paper,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import AddCircleOutlinedIcon from '@mui/icons-material/AddCircleOutlined';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import DomainOutlinedIcon from '@mui/icons-material/DomainOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import LockOpenOutlinedIcon from '@mui/icons-material/LockOpenOutlined';
import RefreshIcon from '@mui/icons-material/Refresh';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  AllotmentsService,
  type CreateAllotmentRequest,
  type RoomAllotment,
} from '../../../api/allotments.service';
import { CompaniesService } from '../../../api/companies.service';
import { queryKeys } from '../../../api/queryKeys';
import { RoomsService } from '../../../api/rooms.service';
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
import { addLocalDays, formatHotelDate, formatLocalDate } from '../../../utils/date';
import { toMoneyNumber } from '../../../utils/money';
import { AllotmentFormDialog, PickupAllotmentDialog } from '../components/AllotmentDialogs';

const ALLOTMENT_STATUS_TONE: Record<string, StatusTone> = {
  active: 'success',
  released: 'info',
  completed: 'primary',
  cancelled: 'error',
};

const ALLOTMENT_STATUSES = ['active', 'released', 'completed', 'cancelled'] as const;

const AllotmentsPage: React.FC = () => {
  const { t } = useTranslation('operations');
  const { hasPermission } = useAuth();
  const canManage = hasPermission('bookings:manage');
  const { format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();
  const confirm = useConfirm();
  const queryClient = useQueryClient();

  const [statusFilter, setStatusFilter] = useState('all');
  const [search, setSearch] = useState('');
  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<RoomAllotment | null>(null);
  const [pickupTarget, setPickupTarget] = useState<RoomAllotment | null>(null);
  const [mobileSelected, setMobileSelected] = useState<RoomAllotment | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);

  const listParams = useMemo(
    () => ({
      status: statusFilter !== 'all' ? statusFilter : undefined,
      search: search.trim() || undefined,
    }),
    [statusFilter, search],
  );

  const { data: roomTypes = [] } = useQuery({
    queryKey: queryKeys.roomTypes.list(),
    queryFn: () => RoomsService.getRoomTypes(),
  });

  const { data: companies = [] } = useQuery({
    queryKey: queryKeys.companies.list({ is_active: true }),
    queryFn: () => CompaniesService.getCompanies({ is_active: true }),
    enabled: canManage,
    retry: false,
  });

  const { data: summary } = useQuery({
    queryKey: queryKeys.allotments.summary(),
    queryFn: () => AllotmentsService.getSummary(),
  });

  const { data: items = [], isLoading, error, refetch } = useQuery({
    queryKey: queryKeys.allotments.list(listParams),
    queryFn: () => AllotmentsService.listAllotments(listParams),
  });

  const invalidate = () => queryClient.invalidateQueries({ queryKey: queryKeys.allotments.all });

  const saveMutation = useMutation({
    mutationFn: (payload: CreateAllotmentRequest) =>
      editing
        ? AllotmentsService.updateAllotment(editing.id, {
            ...payload,
            cutoff_date: payload.cutoff_date ?? undefined,
          })
        : AllotmentsService.createAllotment(payload),
    onSuccess: async () => {
      await invalidate();
      setFormOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const pickupMutation = useMutation({
    mutationFn: ({ id, delta }: { id: number; delta?: number }) =>
      AllotmentsService.pickupAllotment(id, { delta }),
    onSuccess: async () => {
      await invalidate();
      setPickupTarget(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const { mutateAsync: releaseAllotment } = useMutation({
    mutationFn: (id: number) => AllotmentsService.releaseAllotment(id),
    onSuccess: invalidate,
  });

  const { mutateAsync: deleteAllotment } = useMutation({
    mutationFn: (id: number) => AllotmentsService.deleteAllotment(id),
    onSuccess: invalidate,
  });

  const handleRelease = useCallback(
    async (item: RoomAllotment) => {
      const ok = await confirm({
        title: t('allotments.actions.confirmReleaseTitle'),
        message: t('allotments.actions.confirmReleaseBody'),
        confirmText: t('allotments.actions.release'),
        cancelText: t('common.cancel'),
        severity: 'warning',
      });
      if (ok) await releaseAllotment(item.id);
    },
    [confirm, releaseAllotment, t],
  );

  const handleDelete = useCallback(
    async (item: RoomAllotment) => {
      const ok = await confirm({
        title: t('common.delete'),
        message: item.name,
        confirmText: t('common.delete'),
        cancelText: t('common.cancel'),
        severity: 'error',
      });
      if (ok) await deleteAllotment(item.id);
    },
    [confirm, deleteAllotment, t],
  );

  const todayStr = formatLocalDate();
  const soonCutoffStr = formatLocalDate(addLocalDays(new Date(), 7));

  const kpis = useMemo(
    () => [
      {
        key: 'active',
        label: t('allotments.kpi.activeBlocks'),
        value: summary?.active_allotments ?? 0,
        color: 'var(--hotel-primary)',
      },
      {
        key: 'blocked',
        label: t('allotments.kpi.roomsBlocked'),
        value: summary?.total_rooms_blocked ?? 0,
      },
      {
        key: 'pickedUp',
        label: t('allotments.kpi.roomsPickedUp'),
        value: summary?.total_rooms_picked_up ?? 0,
        color: 'var(--hotel-success)',
      },
      {
        key: 'remaining',
        label: t('allotments.kpi.roomsRemaining'),
        value: summary?.total_rooms_remaining ?? 0,
        color: 'var(--hotel-info)',
      },
      {
        key: 'cutoffs',
        label: t('allotments.kpi.upcomingCutoffs'),
        value: summary?.upcoming_cutoffs ?? 0,
        color: 'var(--hotel-warning)',
      },
    ],
    [summary, t],
  );

  const columns = useMemo<ColumnDef<RoomAllotment>[]>(
    () => [
      {
        accessorKey: 'name',
        header: t('allotments.cols.codeName'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 700 }}>
              {row.original.name}
            </Typography>
            <Typography variant="caption" sx={{ fontFamily: 'monospace' }} color="text.secondary">
              {row.original.allotment_code}
            </Typography>
          </Box>
        ),
      },
      {
        id: 'company',
        header: t('allotments.cols.company'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2">{row.original.company_name || '—'}</Typography>
            {row.original.contact_name && (
              <Typography variant="caption" color="text.secondary">
                {row.original.contact_name}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        accessorKey: 'room_type_name',
        header: t('allotments.cols.roomType'),
        cell: ({ row }) => row.original.room_type_name || `#${row.original.room_type_id}`,
      },
      {
        accessorKey: 'start_date',
        header: t('allotments.cols.dates'),
        cell: ({ row }) =>
          `${formatHotelDate(row.original.start_date)} → ${formatHotelDate(row.original.end_date)}`,
      },
      {
        id: 'pickup',
        header: t('allotments.cols.pickup'),
        cell: ({ row }) => {
          const pct =
            row.original.rooms_blocked > 0
              ? Math.min(100, (row.original.rooms_picked_up / row.original.rooms_blocked) * 100)
              : 0;
          return (
            <Box sx={{ minWidth: 110 }}>
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {`${row.original.rooms_picked_up} / ${row.original.rooms_blocked}`}
              </Typography>
              <LinearProgress
                variant="determinate"
                value={pct}
                aria-label={t('allotments.cols.pickup')}
                sx={{ mt: 0.5, borderRadius: 1 }}
              />
            </Box>
          );
        },
      },
      {
        accessorKey: 'cutoff_date',
        header: t('allotments.cols.cutoff'),
        cell: ({ row }) => {
          const cutoff = row.original.cutoff_date.slice(0, 10);
          const isPast = row.original.status === 'active' && cutoff < todayStr;
          const isSoon =
            row.original.status === 'active' && cutoff >= todayStr && cutoff <= soonCutoffStr;
          return (
            <Stack spacing={0.25}>
              <Typography variant="body2">{formatHotelDate(row.original.cutoff_date)}</Typography>
              {isPast && <Chip size="small" color="error" label={t('allotments.cutoffPassedBadge')} />}
              {isSoon && <Chip size="small" color="warning" label={t('allotments.cutoffSoonBadge')} />}
            </Stack>
          );
        },
      },
      {
        accessorKey: 'negotiated_rate',
        header: t('allotments.cols.rate'),
        cell: ({ row }) =>
          row.original.negotiated_rate !== null
            ? formatCurrency(toMoneyNumber(row.original.negotiated_rate))
            : '—',
      },
      {
        accessorKey: 'status',
        header: t('allotments.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.status}
            label={t(`allotments.statuses.${row.original.status}`)}
            tone={ALLOTMENT_STATUS_TONE[row.original.status] ?? 'neutral'}
          />
        ),
      },
      ...(canManage
        ? [
            {
              id: 'actions',
              header: t('common.actions'),
              cell: ({ row }) => (
                <Stack direction="row" spacing={0.5}>
                  {row.original.status === 'active' && (
                    <>
                      <Tooltip title={t('allotments.actions.pickup')}>
                        <IconButton
                          size="small"
                          color="success"
                          aria-label={t('allotments.actions.pickup')}
                          disabled={row.original.rooms_remaining <= 0}
                          onClick={() => {
                            setModalError(null);
                            setPickupTarget(row.original);
                          }}
                        >
                          <AddCircleOutlinedIcon fontSize="small" />
                        </IconButton>
                      </Tooltip>
                      <Tooltip title={t('allotments.actions.release')}>
                        <IconButton
                          size="small"
                          color="warning"
                          aria-label={t('allotments.actions.release')}
                          onClick={() => void handleRelease(row.original)}
                        >
                          <LockOpenOutlinedIcon fontSize="small" />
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
              ),
            } satisfies ColumnDef<RoomAllotment>,
          ]
        : []),
    ],
    [canManage, formatCurrency, handleDelete, handleRelease, soonCutoffStr, t, todayStr],
  );

  if (isLoading && items.length === 0) {
    return <LogoLoader variant="page" minHeight="60vh" />;
  }

  return (
    <Container maxWidth="xl" sx={{ py: 3 }}>
      <PageHeader
        kicker={t('allotments.kicker')}
        title={t('allotments.title')}
        subtitle={t('allotments.subtitle')}
        actions={
          <Stack direction="row" spacing={1}>
            <Button startIcon={<RefreshIcon />} variant="outlined" onClick={() => void refetch()}>
              {t('common.refresh')}
            </Button>
            {canManage && (
              <Button
                startIcon={<AddIcon />}
                variant="contained"
                onClick={() => {
                  setEditing(null);
                  setModalError(null);
                  setFormOpen(true);
                }}
              >
                {t('allotments.createBlock')}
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

      {(summary?.upcoming_cutoffs ?? 0) > 0 && (
        <Alert severity="warning" sx={{ mb: 2.5 }} data-testid="allotments-cutoff-warning">
          <AlertTitle>
            {t('allotments.cutoffWarningTitle', { count: summary?.upcoming_cutoffs ?? 0 })}
          </AlertTitle>
          {t('allotments.cutoffWarningSubtitle')}
        </Alert>
      )}

      <StatStrip items={kpis} sx={{ mb: 2.5 }} />

      <Paper sx={{ p: 2, mb: 2 }}>
        <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
          <TextField
            size="small"
            placeholder={t('allotments.searchPlaceholder')}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            sx={{ flex: 1 }}
          />
          <TextField
            select
            size="small"
            label={t('allotments.statusFilter')}
            value={statusFilter}
            onChange={(e) => setStatusFilter(e.target.value)}
            sx={{ minWidth: 160 }}
          >
            <MenuItem value="all">{t('common.all')}</MenuItem>
            {ALLOTMENT_STATUSES.map((st) => (
              <MenuItem key={st} value={st}>
                {t(`allotments.statuses.${st}`)}
              </MenuItem>
            ))}
          </TextField>
        </Stack>
      </Paper>

      <DataTable
        data={items}
        columns={columns}
        loading={isLoading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<DomainOutlinedIcon />} title={t('allotments.empty')} />}
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={item.name}
            subtitle={`${item.allotment_code} · ${item.room_type_name || `#${item.room_type_id}`}`}
            status={
              <StatusChip
                status={item.status}
                label={t(`allotments.statuses.${item.status}`)}
                tone={ALLOTMENT_STATUS_TONE[item.status] ?? 'neutral'}
              />
            }
            meta={`${t('allotments.cols.pickup')}: ${item.rooms_picked_up} / ${item.rooms_blocked} · ${t('allotments.cols.cutoff')}: ${formatHotelDate(item.cutoff_date)}`}
            onClick={canManage ? () => setMobileSelected(item) : undefined}
          />
        )}
      />

      <AllotmentFormDialog
        open={formOpen}
        allotment={editing}
        roomTypes={roomTypes}
        companies={companies}
        saving={saveMutation.isPending}
        error={modalError}
        onClose={() => setFormOpen(false)}
        onSubmit={async (payload) => {
          await saveMutation.mutateAsync(payload);
        }}
      />

      <PickupAllotmentDialog
        allotment={pickupTarget}
        saving={pickupMutation.isPending}
        error={modalError}
        onClose={() => setPickupTarget(null)}
        onSubmit={async (id, payload) => {
          await pickupMutation.mutateAsync({ id, delta: payload.delta });
        }}
      />

      {isPhone && (
        <BottomSheet
          open={Boolean(mobileSelected)}
          onClose={() => setMobileSelected(null)}
          title={mobileSelected?.name}
        >
          {mobileSelected && (
            <Stack spacing={1.5}>
              {mobileSelected.status === 'active' && (
                <>
                  <Button
                    variant="contained"
                    color="success"
                    fullWidth
                    disabled={mobileSelected.rooms_remaining <= 0}
                    onClick={() => {
                      const target = mobileSelected;
                      setMobileSelected(null);
                      setModalError(null);
                      setPickupTarget(target);
                    }}
                  >
                    {t('allotments.actions.pickup')}
                  </Button>
                  <Button
                    variant="outlined"
                    color="warning"
                    fullWidth
                    onClick={() => {
                      const target = mobileSelected;
                      setMobileSelected(null);
                      void handleRelease(target);
                    }}
                  >
                    {t('allotments.actions.release')}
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

export default AllotmentsPage;
