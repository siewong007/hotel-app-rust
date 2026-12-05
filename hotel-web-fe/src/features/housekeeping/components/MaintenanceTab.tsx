import {
  Alert,
  Box,
  Button,
  Chip,
  FormControl,
  InputAdornment,
  InputLabel,
  MenuItem,
  Select,
  Skeleton,
  Stack,
  TextField,
  Typography,
  useMediaQuery,
  useTheme,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import SearchIcon from '@mui/icons-material/Search';
import { useMemo, useState } from 'react';
import EmptyState from '../../../components/common/EmptyState';
import { SearchAndFilters } from '../../../components/common/SearchAndFilters';
import StatusChip from '../../../components/common/StatusChip';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { errorMessage } from '../../../utils/errorMessage';
import { formatHotelDateTime } from '../../../utils/date';
import { statusLabel } from '../../../i18n/statusLabel';
import { useTranslation } from '../../../i18n/useTranslation';
import type {
  ListMaintenanceTicketsQuery,
  MaintenanceCategory,
  MaintenancePriority,
  MaintenanceStatus,
  MaintenanceTicket,
  UpdateMaintenanceTicketRequest,
} from '../../../types/maintenance.types';
import {
  MAINTENANCE_PRIORITIES,
  MAINTENANCE_PRIORITY_META,
  MAINTENANCE_STATUS_META,
  MAINTENANCE_STATUSES,
} from '../housekeepingConfig';
import {
  useCreateMaintenanceTicket,
  useMaintenanceTickets,
  useUpdateMaintenanceTicket,
} from '../hooks/useMaintenanceQueries';
import NewTicketDialog from './NewTicketDialog';
import TicketDetailDialog from './TicketDetailDialog';

const CATEGORIES: MaintenanceCategory[] = [
  'electrical',
  'plumbing',
  'hvac',
  'furniture',
  'appliance',
  'structural',
  'other',
];

interface MaintenanceTabProps {
  canWrite: boolean;
  /** Snackbar relay from the page so mutation feedback is consistent. */
  onNotify: (severity: 'success' | 'error', message: string) => void;
}

export default function MaintenanceTab({ canWrite, onNotify }: MaintenanceTabProps) {
  const { t } = useTranslation('housekeeping');
  const theme = useTheme();
  const isMobile = useMediaQuery(theme.breakpoints.down('md'));
  const isPhone = useIsPhone();
  const [statusFilter, setStatusFilter] = useState<string>('open');
  const [categoryFilter, setCategoryFilter] = useState<string>('all');
  const [priorityFilter, setPriorityFilter] = useState<string>('all');
  const [search, setSearch] = useState('');
  const [newTicketOpen, setNewTicketOpen] = useState(false);
  const [selectedTicket, setSelectedTicket] = useState<MaintenanceTicket | null>(null);
  const sheetFilterCount = (categoryFilter !== 'all' ? 1 : 0) + (priorityFilter !== 'all' ? 1 : 0);

  const searchNode = (
    <TextField
      size="small"
      fullWidth={isPhone}
      placeholder={t('maint.searchPlaceholder')}
      value={search}
      onChange={(event) => setSearch(event.target.value)}
      slotProps={{
        htmlInput: { 'aria-label': t('maint.searchAria') },
        input: {
          startAdornment: (
            <InputAdornment position="start">
              <SearchIcon fontSize="small" />
            </InputAdornment>
          ),
        },
      }}
      sx={{ minWidth: { xs: 0, sm: 220 } }}
    />
  );

  const filterSelects = (
    <>
      <FormControl size="small" fullWidth={isPhone} sx={{ minWidth: { xs: 0, sm: 130 } }}>
        <InputLabel id="maintenance-category-filter">{t('maint.category')}</InputLabel>
        <Select
          labelId="maintenance-category-filter"
          label={t('maint.category')}
          value={categoryFilter}
          onChange={(event) => setCategoryFilter(event.target.value)}
        >
          <MenuItem value="all">{t('maint.allCategories')}</MenuItem>
          {CATEGORIES.map((category) => (
            <MenuItem key={category} value={category}>
              {statusLabel(t, 'maintenance_category', category)}
            </MenuItem>
          ))}
        </Select>
      </FormControl>
      <FormControl size="small" fullWidth={isPhone} sx={{ minWidth: { xs: 0, sm: 120 } }}>
        <InputLabel id="maintenance-priority-filter">{t('board.priority')}</InputLabel>
        <Select
          labelId="maintenance-priority-filter"
          label={t('board.priority')}
          value={priorityFilter}
          onChange={(event) => setPriorityFilter(event.target.value)}
        >
          <MenuItem value="all">{t('board.allPriorities')}</MenuItem>
          {MAINTENANCE_PRIORITIES.map((priority) => (
            <MenuItem key={priority} value={priority}>
              {statusLabel(t, 'priority', priority)}
            </MenuItem>
          ))}
        </Select>
      </FormControl>
    </>
  );

  const STATUS_FILTERS: { key: string; label: string }[] = [
    { key: 'all', label: t('common:field.all') },
    ...MAINTENANCE_STATUSES.map((status) => ({
      key: status,
      label: statusLabel(t, 'maintenance', status),
    })),
  ];

  const params = useMemo<ListMaintenanceTicketsQuery>(
    () => ({
      page_size: 200,
      status: statusFilter === 'all' ? undefined : (statusFilter as MaintenanceStatus),
      category: categoryFilter === 'all' ? undefined : (categoryFilter as MaintenanceCategory),
      priority: priorityFilter === 'all' ? undefined : (priorityFilter as MaintenancePriority),
    }),
    [statusFilter, categoryFilter, priorityFilter],
  );

  const ticketsQuery = useMaintenanceTickets(params);
  const createTicket = useCreateMaintenanceTicket();
  const updateTicket = useUpdateMaintenanceTicket();

  const tickets = useMemo(() => {
    const items = ticketsQuery.data?.items ?? [];
    const needle = search.trim().toLowerCase();
    if (!needle) return items;
    return items.filter((ticket) =>
      `${ticket.ticket_number} ${ticket.title} ${ticket.room_number ?? ''} ${ticket.assigned_to_name ?? ''}`
        .toLowerCase()
        .includes(needle),
    );
  }, [ticketsQuery.data, search]);

  const handleCreate = async (input: Parameters<typeof createTicket.mutateAsync>[0]) => {
    await createTicket.mutateAsync(input);
    onNotify('success', t('success.ticketCreated'));
  };

  const handleUpdate = async (id: number, input: UpdateMaintenanceTicketRequest) => {
    await updateTicket.mutateAsync({ id, input });
    onNotify('success', t('success.ticketUpdated'));
  };

  return (
    <Stack spacing={2}>
      <Stack
        direction="row"
        spacing={1.25}
        useFlexGap
        sx={{ flexWrap: 'wrap', alignItems: 'center' }}
      >
        {STATUS_FILTERS.map((filter) => (
          <Chip
            key={filter.key}
            label={filter.label}
            color={statusFilter === filter.key ? 'primary' : 'default'}
            variant={statusFilter === filter.key ? 'filled' : 'outlined'}
            onClick={() => setStatusFilter(filter.key)}
            aria-pressed={statusFilter === filter.key}
            sx={{ fontWeight: 600 }}
          />
        ))}
        <Box sx={{ flexGrow: 1 }} />
        {canWrite ? (
          <Button
            size="small"
            variant="contained"
            startIcon={<AddIcon />}
            onClick={() => setNewTicketOpen(true)}
          >
            {t('maint.newTicket')}
          </Button>
        ) : null}
      </Stack>

      {isPhone ? (
        <SearchAndFilters
          search={searchNode}
          activeFilterCount={sheetFilterCount}
          onReset={() => {
            setCategoryFilter('all');
            setPriorityFilter('all');
          }}
        >
          {filterSelects}
        </SearchAndFilters>
      ) : (
        <Stack
          direction="row"
          spacing={1.25}
          useFlexGap
          sx={{ flexWrap: 'wrap', alignItems: 'center' }}
        >
          {searchNode}
          {filterSelects}
          <Typography variant="body2" sx={{ color: 'text.secondary', ml: 'auto' }}>
            {ticketsQuery.data ? t('maint.countSummary', { shown: tickets.length, total: ticketsQuery.data.total }) : ''}
          </Typography>
        </Stack>
      )}

      {ticketsQuery.error ? (
        <Alert severity="error" action={<Button onClick={() => ticketsQuery.refetch()}>{t('common:state.retry')}</Button>}>
          {errorMessage(ticketsQuery.error, t('errors.loadTickets'))}
        </Alert>
      ) : null}

      {ticketsQuery.isLoading ? (
        <Stack spacing={1}>
          {[0, 1, 2, 3].map((row) => (
            <Skeleton key={row} variant="rounded" height={52} />
          ))}
        </Stack>
      ) : tickets.length === 0 ? (
        <EmptyState
          title={search ? t('maint.emptySearch') : t('maint.empty')}
          description={
            statusFilter !== 'all'
              ? t('maint.emptyStatus', { status: statusLabel(t, 'maintenance', statusFilter).toLowerCase() })
              : search
                ? t('maint.emptySearchBody')
                : t('maint.emptyBody')
          }
        />
      ) : (
        <DataTable
          data={tickets}
          getRowId={(ticket) => String(ticket.id)}
          isMobile={isMobile}
          mobileCardFlush
          onRowClick={(ticket) => setSelectedTicket(ticket)}
          tableProps={{ size: 'small', 'aria-label': t('maint.tableAria') }}
          containerProps={{
            sx: {
              border: '1px solid',
              borderColor: 'divider',
              borderRadius: 1,
              overflowX: 'auto',
            },
          }}
          getRowProps={() => ({ hover: true })}
          columns={[
            {
              accessorKey: 'ticket_number',
              header: t('maint.colTicket'),
              meta: { stopRowClick: true },
              cell: ({ row }) => {
                const ticket = row.original;
                return (
                  <Button
                    size="small"
                    variant="text"
                    sx={{ p: 0, minWidth: 0, fontWeight: 700 }}
                    onClick={() => setSelectedTicket(ticket)}
                    aria-label={t('maint.openTicketAria', { number: ticket.ticket_number })}
                  >
                    {ticket.ticket_number}
                  </Button>
                );
              },
            },
            {
              accessorKey: 'title',
              header: t('maint.colTitle'),
            },
            {
              id: 'room_number',
              header: t('maint.colRoom'),
              accessorFn: (ticket) => ticket.room_number ?? '—',
            },
            {
              id: 'category',
              header: t('maint.colCategory'),
              accessorFn: (ticket) => statusLabel(t, 'maintenance_category', ticket.category),
            },
            {
              accessorKey: 'priority',
              header: t('maint.colPriority'),
              cell: ({ row }) => (
                <StatusChip
                  status={row.original.priority}
                  domain="priority"
                  tone={MAINTENANCE_PRIORITY_META[row.original.priority].tone}
                />
              ),
            },
            {
              accessorKey: 'status',
              header: t('maint.colStatus'),
              cell: ({ row }) => (
                <StatusChip
                  status={row.original.status}
                  domain="maintenance"
                  tone={MAINTENANCE_STATUS_META[row.original.status].tone}
                />
              ),
            },
            {
              id: 'assigned_to_name',
              header: t('maint.colAssignedTo'),
              accessorFn: (ticket) => ticket.assigned_to_name ?? '—',
            },
            {
              accessorKey: 'updated_at',
              header: t('maint.colUpdated'),
              cell: ({ row }) => formatHotelDateTime(row.original.updated_at),
            },
          ] as ColumnDef<MaintenanceTicket>[]}
          renderMobileCard={(ticket) => (
            <Box
              component="button"
              type="button"
              onClick={() => setSelectedTicket(ticket)}
              sx={{
                p: 2,
                bgcolor: 'background.paper',
                textAlign: 'left',
                cursor: 'pointer',
                width: '100%',
                border: 0,
              }}
            >
              <Stack
                direction="row"
                sx={{ justifyContent: 'space-between', alignItems: 'flex-start', gap: 1, flexWrap: 'wrap' }}
              >
                <Box sx={{ minWidth: 0, flex: '1 1 160px' }}>
                  <Typography variant="body2" sx={{ fontWeight: 700 }}>
                    {ticket.title}
                  </Typography>
                  <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                    {ticket.ticket_number}
                    {ticket.room_number ? ` · ${t('card.roomN', { number: ticket.room_number })}` : ''}
                    {' · '}
                    {statusLabel(t, 'maintenance_category', ticket.category)}
                    {ticket.assigned_to_name ? ` · ${ticket.assigned_to_name}` : ''}
                  </Typography>
                </Box>
                <Stack direction="row" spacing={0.5} useFlexGap sx={{ flexShrink: 0, flexWrap: 'wrap' }}>
                  <StatusChip
                    status={ticket.priority}
                    domain="priority"
                    tone={MAINTENANCE_PRIORITY_META[ticket.priority].tone}
                  />
                  <StatusChip status={ticket.status} domain="maintenance" tone={MAINTENANCE_STATUS_META[ticket.status].tone} />
                </Stack>
              </Stack>
            </Box>
          )}
        />
      )}

      <NewTicketDialog
        open={newTicketOpen}
        onClose={() => setNewTicketOpen(false)}
        onSubmit={handleCreate}
      />
      <TicketDetailDialog
        open={Boolean(selectedTicket)}
        ticket={selectedTicket}
        canWrite={canWrite}
        onClose={() => setSelectedTicket(null)}
        onSubmit={handleUpdate}
      />
    </Stack>
  );
}
