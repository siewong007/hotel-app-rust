import React, { useCallback, useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  FormControlLabel,
  IconButton,
  MenuItem,
  Paper,
  Stack,
  Switch,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import CheckCircleOutlinedIcon from '@mui/icons-material/CheckCircleOutlined';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import DoneAllIcon from '@mui/icons-material/DoneAll';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import EventNoteIcon from '@mui/icons-material/EventNote';
import PushPinIcon from '@mui/icons-material/PushPin';
import PushPinOutlinedIcon from '@mui/icons-material/PushPinOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  ShiftsService,
  type CreateHandoverRequest,
  type ShiftHandover,
} from '../../../api/shifts.service';
import { queryKeys } from '../../../api/queryKeys';
import { useAuth } from '../../../auth/AuthContext';
import {
  DataTable,
  EmptyState,
  MobileCardRow,
  StatusChip,
  useConfirm,
  type ColumnDef,
  type StatusTone,
} from '../../../components';
import { useTranslation } from '../../../i18n';
import { formatHotelDate } from '../../../utils/date';
import {
  HANDOVER_CATEGORIES,
  HandoverFormDialog,
  SHIFT_NAMES,
} from './HandoverFormDialog';

const HANDOVER_STATUS_TONE: Record<string, StatusTone> = {
  open: 'warning',
  acknowledged: 'info',
  resolved: 'success',
};

const PRIORITY_TONE: Record<string, StatusTone> = {
  low: 'neutral',
  normal: 'info',
  high: 'warning',
  urgent: 'error',
};

export const HandoversTab: React.FC = () => {
  const { t } = useTranslation('operations');
  const { hasPermission } = useAuth();
  const canUpdate = hasPermission('bookings:update');
  const canManage = hasPermission('bookings:manage');
  const confirm = useConfirm();
  const queryClient = useQueryClient();

  const [shiftFilter, setShiftFilter] = useState('all');
  const [categoryFilter, setCategoryFilter] = useState('all');
  const [statusFilter, setStatusFilter] = useState('all');
  const [pinnedOnly, setPinnedOnly] = useState(false);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<ShiftHandover | null>(null);
  const [formError, setFormError] = useState<string | null>(null);

  const queryParams = useMemo(
    () => ({
      shift_name: shiftFilter !== 'all' ? shiftFilter : undefined,
      category: categoryFilter !== 'all' ? categoryFilter : undefined,
      status: statusFilter !== 'all' ? statusFilter : undefined,
      pinned_only: pinnedOnly ? true : undefined,
      page_size: 100,
    }),
    [shiftFilter, categoryFilter, statusFilter, pinnedOnly],
  );

  const { data, isLoading, error } = useQuery({
    queryKey: queryKeys.shifts.handovers(queryParams),
    queryFn: () => ShiftsService.listHandovers(queryParams),
  });

  const items = data?.items ?? [];
  const invalidate = () => queryClient.invalidateQueries({ queryKey: queryKeys.shifts.all });

  const saveMutation = useMutation({
    mutationFn: (payload: CreateHandoverRequest) =>
      editing
        ? ShiftsService.updateHandover(editing.id, payload)
        : ShiftsService.createHandover(payload),
    onSuccess: async () => {
      await invalidate();
      setDialogOpen(false);
    },
    onError: (err: Error) => setFormError(err.message),
  });

  const { mutate: pinMutate } = useMutation({
    mutationFn: (item: ShiftHandover) =>
      ShiftsService.updateHandover(item.id, { is_pinned: !item.is_pinned }),
    onSuccess: invalidate,
  });

  const { mutate: ackMutate } = useMutation({
    mutationFn: (id: number) => ShiftsService.acknowledgeHandover(id),
    onSuccess: invalidate,
  });

  const { mutate: resolveMutate } = useMutation({
    mutationFn: (id: number) => ShiftsService.resolveHandover(id),
    onSuccess: invalidate,
  });

  const { mutateAsync: deleteHandoverMutate } = useMutation({
    mutationFn: (id: number) => ShiftsService.deleteHandover(id),
    onSuccess: invalidate,
  });

  const handleDelete = useCallback(
    async (item: ShiftHandover) => {
      const ok = await confirm({
        title: t('shifts.handover.confirmDeleteTitle'),
        message: t('shifts.handover.confirmDeleteBody'),
        confirmText: t('common.delete'),
        cancelText: t('common.cancel'),
        severity: 'error',
      });
      if (ok) await deleteHandoverMutate(item.id);
    },
    [confirm, deleteHandoverMutate, t],
  );

  const columns = useMemo<ColumnDef<ShiftHandover>[]>(
    () => [
      {
        accessorKey: 'shift_date',
        header: t('shifts.handover.cols.when'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {formatHotelDate(row.original.shift_date)}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t(`shifts.shiftNames.${row.original.shift_name}`)}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'title',
        header: t('shifts.handover.cols.title'),
        cell: ({ row }) => (
          <Box sx={{ maxWidth: 340 }}>
            <Stack direction="row" spacing={0.75} sx={{ alignItems: 'center' }}>
              {row.original.is_pinned && (
                <Chip
                  size="small"
                  color="warning"
                  icon={<PushPinIcon />}
                  label={t('shifts.handover.pinnedBadge')}
                />
              )}
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {row.original.title}
              </Typography>
            </Stack>
            <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mt: 0.25 }}>
              {row.original.body}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'category',
        header: t('shifts.handover.cols.category'),
        cell: ({ row }) => (
          <Chip size="small" label={t(`shifts.handover.categories.${row.original.category}`)} />
        ),
      },
      {
        accessorKey: 'priority',
        header: t('shifts.handover.cols.priority'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.priority}
            label={t(`shifts.handover.priorities.${row.original.priority}`)}
            tone={PRIORITY_TONE[row.original.priority] ?? 'neutral'}
          />
        ),
      },
      {
        id: 'linked',
        header: t('shifts.handover.cols.linked'),
        cell: ({ row }) => {
          const parts: string[] = [];
          if (row.original.room_number) {
            parts.push(t('common.roomPrefix', { number: row.original.room_number }));
          }
          if (row.original.booking_id) {
            parts.push(t('common.bookingPrefix', { id: row.original.booking_id }));
          }
          return parts.length > 0 ? parts.join(' · ') : '—';
        },
      },
      {
        accessorKey: 'status',
        header: t('shifts.handover.cols.status'),
        cell: ({ row }) => (
          <Stack spacing={0.25}>
            <StatusChip
              status={row.original.status}
              label={t(`shifts.handover.statuses.${row.original.status}`)}
              tone={HANDOVER_STATUS_TONE[row.original.status] ?? 'neutral'}
            />
            {row.original.acknowledged_by_name && (
              <Typography variant="caption" color="text.secondary">
                {t('shifts.handover.acknowledgedBy', { name: row.original.acknowledged_by_name })}
              </Typography>
            )}
            {row.original.resolved_by_name && (
              <Typography variant="caption" color="text.secondary">
                {t('shifts.handover.resolvedBy', { name: row.original.resolved_by_name })}
              </Typography>
            )}
          </Stack>
        ),
      },
      {
        id: 'actions',
        header: t('common.actions'),
        cell: ({ row }) => (
          <Stack direction="row" spacing={0.5}>
            {canUpdate && (
              <>
                <Tooltip title={row.original.is_pinned ? t('shifts.handover.unpin') : t('shifts.handover.pin')}>
                  <IconButton
                    size="small"
                    aria-label={row.original.is_pinned ? t('shifts.handover.unpin') : t('shifts.handover.pin')}
                    onClick={() => pinMutate(row.original)}
                  >
                    {row.original.is_pinned ? (
                      <PushPinIcon fontSize="small" color="warning" />
                    ) : (
                      <PushPinOutlinedIcon fontSize="small" />
                    )}
                  </IconButton>
                </Tooltip>
                {row.original.status === 'open' && (
                  <Tooltip title={t('shifts.handover.acknowledge')}>
                    <IconButton
                      size="small"
                      color="info"
                      aria-label={t('shifts.handover.acknowledge')}
                      onClick={() => ackMutate(row.original.id)}
                    >
                      <CheckCircleOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                )}
                {row.original.status !== 'resolved' && (
                  <Tooltip title={t('shifts.handover.resolve')}>
                    <IconButton
                      size="small"
                      color="success"
                      aria-label={t('shifts.handover.resolve')}
                      onClick={() => resolveMutate(row.original.id)}
                    >
                      <DoneAllIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                )}
                <Tooltip title={t('common.edit')}>
                  <IconButton
                    size="small"
                    aria-label={t('common.edit')}
                    onClick={() => {
                      setEditing(row.original);
                      setFormError(null);
                      setDialogOpen(true);
                    }}
                  >
                    <EditOutlinedIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              </>
            )}
            {canManage && (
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
            )}
          </Stack>
        ),
      },
    ],
    [ackMutate, canUpdate, canManage, handleDelete, pinMutate, resolveMutate, t],
  );

  return (
    <Box>
      {error && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {(error as Error).message}
        </Alert>
      )}

      <Paper sx={{ p: 2, mb: 2 }}>
        <Stack
          direction={{ xs: 'column', md: 'row' }}
          spacing={1.5}
          sx={{ alignItems: { md: 'center' }, justifyContent: 'space-between' }}
        >
          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5} sx={{ flexWrap: 'wrap' }}>
            <TextField
              select
              size="small"
              label={t('shifts.handover.shiftFilter')}
              value={shiftFilter}
              onChange={(e) => setShiftFilter(e.target.value)}
              sx={{ minWidth: 140 }}
            >
              <MenuItem value="all">{t('common.all')}</MenuItem>
              {SHIFT_NAMES.map((shift) => (
                <MenuItem key={shift} value={shift}>
                  {t(`shifts.shiftNames.${shift}`)}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              select
              size="small"
              label={t('shifts.handover.categoryFilter')}
              value={categoryFilter}
              onChange={(e) => setCategoryFilter(e.target.value)}
              sx={{ minWidth: 160 }}
            >
              <MenuItem value="all">{t('common.all')}</MenuItem>
              {HANDOVER_CATEGORIES.map((cat) => (
                <MenuItem key={cat} value={cat}>
                  {t(`shifts.handover.categories.${cat}`)}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              select
              size="small"
              label={t('shifts.handover.statusFilter')}
              value={statusFilter}
              onChange={(e) => setStatusFilter(e.target.value)}
              sx={{ minWidth: 150 }}
            >
              <MenuItem value="all">{t('common.all')}</MenuItem>
              <MenuItem value="open">{t('shifts.handover.statuses.open')}</MenuItem>
              <MenuItem value="acknowledged">{t('shifts.handover.statuses.acknowledged')}</MenuItem>
              <MenuItem value="resolved">{t('shifts.handover.statuses.resolved')}</MenuItem>
            </TextField>
            <FormControlLabel
              control={<Switch checked={pinnedOnly} onChange={(e) => setPinnedOnly(e.target.checked)} />}
              label={t('shifts.handover.pinnedOnly')}
            />
          </Stack>
          {canUpdate && (
            <Button
              variant="contained"
              startIcon={<AddIcon />}
              onClick={() => {
                setEditing(null);
                setFormError(null);
                setDialogOpen(true);
              }}
            >
              {t('shifts.handover.newNote')}
            </Button>
          )}
        </Stack>
      </Paper>

      <DataTable
        data={items}
        columns={columns}
        loading={isLoading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<EventNoteIcon />} title={t('shifts.handover.empty')} />}
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={item.title}
            subtitle={`${formatHotelDate(item.shift_date)} · ${t(`shifts.shiftNames.${item.shift_name}`)}`}
            status={
              <StatusChip
                status={item.status}
                label={t(`shifts.handover.statuses.${item.status}`)}
                tone={HANDOVER_STATUS_TONE[item.status] ?? 'neutral'}
              />
            }
            meta={`${t(`shifts.handover.categories.${item.category}`)} · ${t(`shifts.handover.priorities.${item.priority}`)}`}
          />
        )}
      />

      <HandoverFormDialog
        open={dialogOpen}
        handover={editing}
        saving={saveMutation.isPending}
        error={formError}
        onClose={() => setDialogOpen(false)}
        onSubmit={async (payload) => {
          await saveMutation.mutateAsync(payload);
        }}
      />
    </Box>
  );
};
