import React, { useMemo, useState } from 'react';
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
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import PlayArrowOutlinedIcon from '@mui/icons-material/PlayArrowOutlined';
import RoomServiceOutlinedIcon from '@mui/icons-material/RoomServiceOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  ConciergeService,
  type CreateServiceRequestInput,
  type GuestServiceRequest,
  type UpdateServiceRequestInput,
} from '../../../api/concierge.service';
import { HousekeepingService } from '../../../api/housekeeping.service';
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
import { dateFormatter, useTranslation } from '../../../i18n';
import {
  CreateServiceRequestDialog,
  REQUEST_PRIORITIES,
  REQUEST_STATUSES,
  UpdateServiceRequestDialog,
} from './ServiceRequestDialogs';

const REQUEST_STATUS_TONE: Record<string, StatusTone> = {
  pending: 'warning',
  acknowledged: 'info',
  in_progress: 'primary',
  completed: 'success',
  cancelled: 'neutral',
};

const PRIORITY_TONE: Record<string, StatusTone> = {
  low: 'neutral',
  normal: 'info',
  high: 'warning',
  urgent: 'error',
};

function isOverdue(req: GuestServiceRequest): boolean {
  if (!req.sla_due_at) return false;
  if (req.status === 'completed' || req.status === 'cancelled') return false;
  return new Date(req.sla_due_at).getTime() < Date.now();
}

export const ServiceRequestsTab: React.FC = () => {
  const { t } = useTranslation('operations');
  const { hasPermission } = useAuth();
  const canCreate = hasPermission('bookings:update');
  const canUpdate = hasPermission('bookings:update') || hasPermission('housekeeping:update');
  const queryClient = useQueryClient();

  const [priorityFilter, setPriorityFilter] = useState('all');
  const [statusFilter, setStatusFilter] = useState('all');
  const [overdueOnly, setOverdueOnly] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);
  const [editing, setEditing] = useState<GuestServiceRequest | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);

  const queryParams = useMemo(
    () => ({
      priority: priorityFilter !== 'all' ? priorityFilter : undefined,
      status: statusFilter !== 'all' ? statusFilter : undefined,
      overdue_only: overdueOnly ? true : undefined,
      page_size: 100,
    }),
    [priorityFilter, statusFilter, overdueOnly],
  );

  const { data, isLoading, error } = useQuery({
    queryKey: queryKeys.concierge.requests(queryParams),
    queryFn: () => ConciergeService.listRequests(queryParams),
  });

  const { data: staff = [] } = useQuery({
    queryKey: queryKeys.housekeeping.assignableStaff('housekeeping'),
    queryFn: () => HousekeepingService.getAssignableStaff('housekeeping'),
    enabled: canUpdate,
    retry: false,
  });

  const items = data?.items ?? [];
  const invalidate = () => queryClient.invalidateQueries({ queryKey: queryKeys.concierge.all });

  const createMutation = useMutation({
    mutationFn: (payload: CreateServiceRequestInput) => ConciergeService.createRequest(payload),
    onSuccess: async () => {
      await invalidate();
      setCreateOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const updateMutation = useMutation({
    mutationFn: ({ id, payload }: { id: number; payload: UpdateServiceRequestInput }) =>
      ConciergeService.updateRequest(id, payload),
    onSuccess: async () => {
      await invalidate();
      setEditing(null);
    },
    onError: (err: Error) => setModalError(err.message),
  });
  const updateRequestMutate = updateMutation.mutate;

  const columns = useMemo<ColumnDef<GuestServiceRequest>[]>(
    () => [
      {
        accessorKey: 'subject',
        header: t('concierge.requests.cols.subject'),
        cell: ({ row }) => (
          <Box sx={{ maxWidth: 280 }}>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>
              {row.original.subject}
            </Typography>
            {row.original.details && (
              <Typography variant="caption" color="text.secondary" noWrap sx={{ display: 'block' }}>
                {row.original.details}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        id: 'roomGuest',
        header: t('concierge.requests.cols.roomGuest'),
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
        accessorKey: 'request_type',
        header: t('concierge.requests.cols.type'),
        cell: ({ row }) => (
          <Chip size="small" label={t(`concierge.requests.types.${row.original.request_type}`)} />
        ),
      },
      {
        accessorKey: 'priority',
        header: t('concierge.requests.cols.priority'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.priority}
            label={t(`concierge.requests.priorities.${row.original.priority}`)}
            tone={PRIORITY_TONE[row.original.priority] ?? 'neutral'}
          />
        ),
      },
      {
        accessorKey: 'assigned_to_name',
        header: t('concierge.requests.cols.assignee'),
        cell: ({ row }) => row.original.assigned_to_name || t('common.unassigned'),
      },
      {
        accessorKey: 'sla_due_at',
        header: t('concierge.requests.cols.sla'),
        cell: ({ row }) => {
          const overdue = isOverdue(row.original);
          return (
            <Stack spacing={0.25}>
              <Typography variant="caption" color={overdue ? 'error.main' : 'text.secondary'}>
                {row.original.sla_due_at
                  ? dateFormatter({
                      month: 'short',
                      day: 'numeric',
                      hour: '2-digit',
                      minute: '2-digit',
                    }).format(new Date(row.original.sla_due_at))
                  : '—'}
              </Typography>
              {overdue && (
                <Chip size="small" color="error" label={t('concierge.requests.overdueBadge')} />
              )}
            </Stack>
          );
        },
      },
      {
        accessorKey: 'status',
        header: t('concierge.requests.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.status}
            label={t(`concierge.requests.statuses.${row.original.status}`)}
            tone={REQUEST_STATUS_TONE[row.original.status] ?? 'neutral'}
          />
        ),
      },
      ...(canUpdate
        ? [
            {
              id: 'actions',
              header: t('common.actions'),
              cell: ({ row }) => (
                <Stack direction="row" spacing={0.5}>
                  {row.original.status === 'pending' && (
                    <Tooltip title={t('concierge.requests.start')}>
                      <IconButton
                        size="small"
                        color="primary"
                        aria-label={t('concierge.requests.start')}
                        onClick={() =>
                          updateRequestMutate({
                            id: row.original.id,
                            payload: { status: 'in_progress' },
                          })
                        }
                      >
                        <PlayArrowOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                  )}
                  {row.original.status !== 'completed' && row.original.status !== 'cancelled' && (
                    <Tooltip title={t('concierge.requests.complete')}>
                      <IconButton
                        size="small"
                        color="success"
                        aria-label={t('concierge.requests.complete')}
                        onClick={() =>
                          updateRequestMutate({
                            id: row.original.id,
                            payload: { status: 'completed' },
                          })
                        }
                      >
                        <CheckCircleOutlinedIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                  )}
                  <Tooltip title={t('common.edit')}>
                    <IconButton
                      size="small"
                      aria-label={t('common.edit')}
                      onClick={() => {
                        setModalError(null);
                        setEditing(row.original);
                      }}
                    >
                      <EditOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                </Stack>
              ),
            } satisfies ColumnDef<GuestServiceRequest>,
          ]
        : []),
    ],
    [canUpdate, t, updateRequestMutate],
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
              label={t('concierge.requests.priorityFilter')}
              value={priorityFilter}
              onChange={(e) => setPriorityFilter(e.target.value)}
              sx={{ minWidth: 150 }}
            >
              <MenuItem value="all">{t('common.all')}</MenuItem>
              {REQUEST_PRIORITIES.map((prio) => (
                <MenuItem key={prio} value={prio}>
                  {t(`concierge.requests.priorities.${prio}`)}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              select
              size="small"
              label={t('concierge.requests.statusFilter')}
              value={statusFilter}
              onChange={(e) => setStatusFilter(e.target.value)}
              sx={{ minWidth: 160 }}
            >
              <MenuItem value="all">{t('common.all')}</MenuItem>
              {REQUEST_STATUSES.map((st) => (
                <MenuItem key={st} value={st}>
                  {t(`concierge.requests.statuses.${st}`)}
                </MenuItem>
              ))}
            </TextField>
            <FormControlLabel
              control={<Switch checked={overdueOnly} onChange={(e) => setOverdueOnly(e.target.checked)} />}
              label={t('concierge.requests.overdueOnly')}
            />
          </Stack>
          {canCreate && (
            <Button
              variant="contained"
              startIcon={<AddIcon />}
              onClick={() => {
                setModalError(null);
                setCreateOpen(true);
              }}
            >
              {t('concierge.requests.newRequest')}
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
        emptyMessage={
          <EmptyState icon={<RoomServiceOutlinedIcon />} title={t('concierge.requests.empty')} />
        }
        mobileCardFlush
        renderMobileCard={(item) => (
          <MobileCardRow
            title={item.subject}
            subtitle={item.room_number ? t('common.roomPrefix', { number: item.room_number }) : item.guest_name}
            status={
              <StatusChip
                status={item.status}
                label={t(`concierge.requests.statuses.${item.status}`)}
                tone={REQUEST_STATUS_TONE[item.status] ?? 'neutral'}
              />
            }
            meta={`${t(`concierge.requests.priorities.${item.priority}`)} · ${item.assigned_to_name || t('common.unassigned')}`}
            onClick={canUpdate ? () => setEditing(item) : undefined}
          />
        )}
      />

      <CreateServiceRequestDialog
        open={createOpen}
        staff={staff}
        saving={createMutation.isPending}
        error={modalError}
        onClose={() => setCreateOpen(false)}
        onSubmit={async (payload) => {
          await createMutation.mutateAsync(payload);
        }}
      />

      <UpdateServiceRequestDialog
        request={editing}
        staff={staff}
        saving={updateMutation.isPending}
        error={modalError}
        onClose={() => setEditing(null)}
        onSubmit={async (id, payload) => {
          await updateMutation.mutateAsync({ id, payload });
        }}
      />
    </Box>
  );
};
