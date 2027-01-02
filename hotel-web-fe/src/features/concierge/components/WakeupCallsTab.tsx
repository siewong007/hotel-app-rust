import React, { useCallback, useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Grid,
  MenuItem,
  Paper,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import AlarmIcon from '@mui/icons-material/Alarm';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  ConciergeService,
  type CreateWakeupCallInput,
  type UpdateWakeupCallInput,
  type WakeupCall,
} from '../../../api/concierge.service';
import { queryKeys } from '../../../api/queryKeys';
import { useAuth } from '../../../auth/AuthContext';
import {
  DataTable,
  EmptyState,
  MobileCardRow,
  StatusChip,
  type ColumnDef,
  type StatusTone,
} from '../../../components';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { dateFormatter, useTranslation } from '../../../i18n';

const WAKEUP_STATUS_TONE: Record<string, StatusTone> = {
  scheduled: 'info',
  triggered: 'warning',
  snoozed: 'warning',
  answered: 'success',
  missed: 'error',
  cancelled: 'neutral',
};

const WAKEUP_STATUSES = [
  'scheduled',
  'triggered',
  'snoozed',
  'answered',
  'missed',
  'cancelled',
] as const;

export const WakeupCallsTab: React.FC = () => {
  const { t } = useTranslation('operations');
  const { hasPermission } = useAuth();
  const canUpdate = hasPermission('bookings:update');
  const isPhone = useIsPhone();
  const queryClient = useQueryClient();

  const [statusFilter, setStatusFilter] = useState('all');
  const [dateFilter, setDateFilter] = useState('');
  const [createOpen, setCreateOpen] = useState(false);
  const [bookingId, setBookingId] = useState('');
  const [scheduledFor, setScheduledFor] = useState('');
  const [notes, setNotes] = useState('');
  const [formError, setFormError] = useState<string | null>(null);

  const queryParams = useMemo(
    () => ({
      status: statusFilter !== 'all' ? statusFilter : undefined,
      date: dateFilter || undefined,
      page_size: 100,
    }),
    [statusFilter, dateFilter],
  );

  const { data, isLoading, error } = useQuery({
    queryKey: queryKeys.concierge.wakeupCalls(queryParams),
    queryFn: () => ConciergeService.listWakeupCalls(queryParams),
  });

  const calls = data?.items ?? [];
  const invalidate = () => queryClient.invalidateQueries({ queryKey: queryKeys.concierge.all });

  const createMutation = useMutation({
    mutationFn: (payload: CreateWakeupCallInput) => ConciergeService.createWakeupCall(payload),
    onSuccess: async () => {
      await invalidate();
      setCreateOpen(false);
    },
    onError: (err: Error) => setFormError(err.message),
  });

  const { mutate: updateWakeupMutate } = useMutation({
    mutationFn: ({ id, payload }: { id: number; payload: UpdateWakeupCallInput }) =>
      ConciergeService.updateWakeupCall(id, payload),
    onSuccess: invalidate,
  });

  const handleCreate = async (event: React.FormEvent) => {
    event.preventDefault();
    const parsedBooking = Number.parseInt(bookingId.trim(), 10);
    if (!Number.isFinite(parsedBooking) || parsedBooking <= 0 || !scheduledFor) {
      setFormError(t('concierge.errors.bookingTimeRequired'));
      return;
    }
    setFormError(null);
    await createMutation.mutateAsync({
      booking_id: parsedBooking,
      scheduled_for: new Date(scheduledFor).toISOString(),
      notes: notes.trim() || null,
    });
  };

  const handleSnooze = useCallback(
    (call: WakeupCall) => {
      const baseMs = Math.max(Date.now(), new Date(call.scheduled_for).getTime());
      const nextIso = new Date(baseMs + 10 * 60_000).toISOString();
      updateWakeupMutate({
        id: call.id,
        payload: { status: 'snoozed', scheduled_for: nextIso },
      });
    },
    [updateWakeupMutate],
  );

  const columns = useMemo<ColumnDef<WakeupCall>[]>(
    () => [
      {
        accessorKey: 'scheduled_for',
        header: t('concierge.wakeup.cols.scheduledFor'),
        cell: ({ row }) =>
          dateFormatter({
            month: 'short',
            day: 'numeric',
            hour: '2-digit',
            minute: '2-digit',
          }).format(new Date(row.original.scheduled_for)),
      },
      {
        id: 'roomGuest',
        header: t('concierge.wakeup.cols.roomGuest'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.room_number
                ? t('common.roomPrefix', { number: row.original.room_number })
                : t('common.bookingPrefix', { id: row.original.booking_id })}
            </Typography>
            {row.original.guest_name && (
              <Typography variant="caption" color="text.secondary">
                {row.original.guest_name}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        accessorKey: 'notes',
        header: t('concierge.wakeup.cols.notes'),
        cell: ({ row }) => row.original.notes || '—',
      },
      {
        accessorKey: 'status',
        header: t('concierge.wakeup.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.status}
            label={t(`concierge.wakeup.statuses.${row.original.status}`)}
            tone={WAKEUP_STATUS_TONE[row.original.status] ?? 'neutral'}
          />
        ),
      },
      ...(canUpdate
        ? [
            {
              id: 'actions',
              header: t('common.actions'),
              cell: ({ row }) => {
                const st = row.original.status;
                const active = st === 'scheduled' || st === 'triggered' || st === 'snoozed';
                return (
                  <Stack direction="row" spacing={0.5} sx={{ flexWrap: 'wrap' }}>
                    {(st === 'scheduled' || st === 'snoozed') && (
                      <Button
                        size="small"
                        variant="outlined"
                        color="warning"
                        onClick={() =>
                          updateWakeupMutate({
                            id: row.original.id,
                            payload: { status: 'triggered' },
                          })
                        }
                      >
                        {t('concierge.wakeup.trigger')}
                      </Button>
                    )}
                    {active && (
                      <>
                        <Button
                          size="small"
                          variant="contained"
                          color="success"
                          onClick={() =>
                            updateWakeupMutate({
                              id: row.original.id,
                              payload: { status: 'answered' },
                            })
                          }
                        >
                          {t('concierge.wakeup.answer')}
                        </Button>
                        <Button
                          size="small"
                          variant="outlined"
                          onClick={() => handleSnooze(row.original)}
                        >
                          {t('concierge.wakeup.snooze')}
                        </Button>
                        <Button
                          size="small"
                          color="error"
                          onClick={() =>
                            updateWakeupMutate({
                              id: row.original.id,
                              payload: { status: 'cancelled' },
                            })
                          }
                        >
                          {t('concierge.wakeup.cancelCall')}
                        </Button>
                      </>
                    )}
                  </Stack>
                );
              },
            } satisfies ColumnDef<WakeupCall>,
          ]
        : []),
    ],
    [canUpdate, handleSnooze, t, updateWakeupMutate],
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
          direction={{ xs: 'column', sm: 'row' }}
          spacing={1.5}
          sx={{ alignItems: { sm: 'center' }, justifyContent: 'space-between' }}
        >
          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            <TextField
              select
              size="small"
              label={t('concierge.wakeup.statusFilter')}
              value={statusFilter}
              onChange={(e) => setStatusFilter(e.target.value)}
              sx={{ minWidth: 160 }}
            >
              <MenuItem value="all">{t('common.all')}</MenuItem>
              {WAKEUP_STATUSES.map((st) => (
                <MenuItem key={st} value={st}>
                  {t(`concierge.wakeup.statuses.${st}`)}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              size="small"
              type="date"
              label={t('concierge.wakeup.dateFilter')}
              slotProps={{ inputLabel: { shrink: true } }}
              value={dateFilter}
              onChange={(e) => setDateFilter(e.target.value)}
            />
          </Stack>
          {canUpdate && (
            <Button
              variant="contained"
              startIcon={<AddIcon />}
              onClick={() => {
                setFormError(null);
                setBookingId('');
                setScheduledFor('');
                setNotes('');
                setCreateOpen(true);
              }}
            >
              {t('concierge.wakeup.newCall')}
            </Button>
          )}
        </Stack>
      </Paper>

      <DataTable
        data={calls}
        columns={columns}
        loading={isLoading}
        enablePagination
        pageSize={15}
        emptyMessage={<EmptyState icon={<AlarmIcon />} title={t('concierge.wakeup.empty')} />}
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={
              item.room_number
                ? t('common.roomPrefix', { number: item.room_number })
                : t('common.bookingPrefix', { id: item.booking_id })
            }
            subtitle={dateFormatter({
              month: 'short',
              day: 'numeric',
              hour: '2-digit',
              minute: '2-digit',
            }).format(new Date(item.scheduled_for))}
            status={
              <StatusChip
                status={item.status}
                label={t(`concierge.wakeup.statuses.${item.status}`)}
                tone={WAKEUP_STATUS_TONE[item.status] ?? 'neutral'}
              />
            }
          />
        )}
      />

      <Dialog open={createOpen} onClose={() => setCreateOpen(false)} fullScreen={isPhone} fullWidth maxWidth="xs">
        <form onSubmit={(e) => void handleCreate(e)}>
          <DialogTitle>{t('concierge.wakeup.newCall')}</DialogTitle>
          <DialogContent dividers>
            {formError && (
              <Alert severity="error" sx={{ mb: 2 }}>
                {formError}
              </Alert>
            )}
            <Grid container spacing={2} sx={{ pt: 0.5 }}>
              <Grid size={12}>
                <TextField
                  required
                  fullWidth
                  size="small"
                  type="number"
                  label={t('concierge.wakeup.fields.booking')}
                  value={bookingId}
                  onChange={(e) => setBookingId(e.target.value)}
                />
              </Grid>
              <Grid size={12}>
                <TextField
                  required
                  fullWidth
                  size="small"
                  type="datetime-local"
                  label={t('concierge.wakeup.fields.scheduledFor')}
                  slotProps={{ inputLabel: { shrink: true } }}
                  value={scheduledFor}
                  onChange={(e) => setScheduledFor(e.target.value)}
                />
              </Grid>
              <Grid size={12}>
                <TextField
                  fullWidth
                  multiline
                  minRows={2}
                  size="small"
                  label={t('concierge.wakeup.fields.notes')}
                  value={notes}
                  onChange={(e) => setNotes(e.target.value)}
                />
              </Grid>
            </Grid>
          </DialogContent>
          <DialogActions>
            <Button onClick={() => setCreateOpen(false)} disabled={createMutation.isPending}>
              {t('common.cancel')}
            </Button>
            <Button type="submit" variant="contained" disabled={createMutation.isPending}>
              {createMutation.isPending ? t('common.saving') : t('common.save')}
            </Button>
          </DialogActions>
        </form>
      </Dialog>
    </Box>
  );
};
