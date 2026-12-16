import React, { useCallback, useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  Container,
  IconButton,
  MenuItem,
  Paper,
  Stack,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
  Tooltip,
  Typography,
} from '@mui/material';
import AccountBalanceIcon from '@mui/icons-material/AccountBalance';
import AddIcon from '@mui/icons-material/Add';
import CalendarMonthIcon from '@mui/icons-material/CalendarMonth';
import CelebrationIcon from '@mui/icons-material/Celebration';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import RefreshIcon from '@mui/icons-material/Refresh';
import TableRowsIcon from '@mui/icons-material/TableRows';
import VisibilityOutlinedIcon from '@mui/icons-material/VisibilityOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { AllotmentsService } from '../../../api/allotments.service';
import { APIError } from '../../../api/client';
import { CompaniesService } from '../../../api/companies.service';
import {
  EventsService,
  type CreateEventRequest,
  type CreateVenueRequest,
  type EventVenue,
  type HotelEvent,
} from '../../../api/events.service';
import { GuestsService } from '../../../api/guests.service';
import { queryKeys } from '../../../api/queryKeys';
import { UsersService } from '../../../api/users.service';
import { useAuth } from '../../../auth/AuthContext';
import {
  DataTable,
  EmptyState,
  LogoLoader,
  MobileCardRow,
  PageHeader,
  ResponsiveTabs,
  StatStrip,
  StatusChip,
  TabPanel,
  useConfirm,
  type ColumnDef,
  type ResponsiveTabItem,
} from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useTranslation } from '../../../i18n';
import { formatHotelDateTime } from '../../../utils/date';
import { toMoneyNumber } from '../../../utils/money';
import { EVENT_STATUSES, EVENT_STATUS_TONE, EVENT_TYPES } from '../constants';
import { EventDetailDrawer } from '../components/EventDetailDrawer';
import { EventFormDialog, VenueFormDialog } from '../components/EventDialogs';
import { EventScheduleView } from '../components/EventScheduleView';
import { VenuesTab } from '../components/VenuesTab';

type MainTab = 'events' | 'venues';
type ViewMode = 'table' | 'schedule';

const EventsPage: React.FC = () => {
  const { t, tOr } = useTranslation('events');
  const { hasPermission } = useAuth();
  const canCreate = hasPermission('bookings:create');
  const canUpdate = hasPermission('bookings:update');
  const canManage = hasPermission('bookings:manage');
  const canPostLedger = canUpdate && hasPermission('ledgers:create');
  const { format: formatCurrency } = useCurrency();
  const confirm = useConfirm();
  const queryClient = useQueryClient();

  const [tab, setTab] = useState<MainTab>('events');
  const [viewMode, setViewMode] = useState<ViewMode>('table');

  // Event filters
  const [search, setSearch] = useState('');
  const [statusFilter, setStatusFilter] = useState('all');
  const [typeFilter, setTypeFilter] = useState('all');
  const [venueFilter, setVenueFilter] = useState('all');

  // Venue filters
  const [venueSearch, setVenueSearch] = useState('');
  const [venueTypeFilter, setVenueTypeFilter] = useState('all');
  const [venueStatusFilter, setVenueStatusFilter] = useState('all');

  // Dialogs & drawer
  const [selectedEventId, setSelectedEventId] = useState<number | null>(null);
  const [eventDialogOpen, setEventDialogOpen] = useState(false);
  const [editingEvent, setEditingEvent] = useState<HotelEvent | null>(null);
  const [venueDialogOpen, setVenueDialogOpen] = useState(false);
  const [editingVenue, setEditingVenue] = useState<EventVenue | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [isConflictError, setIsConflictError] = useState(false);

  const eventParams = useMemo(
    () => ({
      status: statusFilter !== 'all' ? statusFilter : undefined,
      event_type: typeFilter !== 'all' ? typeFilter : undefined,
      venue_id: venueFilter !== 'all' ? Number(venueFilter) : undefined,
      search: search.trim() || undefined,
    }),
    [search, statusFilter, typeFilter, venueFilter],
  );

  const venueParams = useMemo(
    () => ({
      status: venueStatusFilter !== 'all' ? venueStatusFilter : undefined,
      venue_type: venueTypeFilter !== 'all' ? venueTypeFilter : undefined,
      search: venueSearch.trim() || undefined,
    }),
    [venueSearch, venueStatusFilter, venueTypeFilter],
  );

  const summaryQuery = useQuery({
    queryKey: queryKeys.events.summary(),
    queryFn: () => EventsService.getSummary(),
  });

  const eventsQuery = useQuery({
    queryKey: queryKeys.events.list(eventParams),
    queryFn: () => EventsService.listEvents(eventParams),
  });

  const venuesQuery = useQuery({
    queryKey: queryKeys.events.venues(venueParams),
    queryFn: () => EventsService.listVenues(venueParams),
  });

  const allVenuesQuery = useQuery({
    queryKey: queryKeys.events.venues(),
    queryFn: () => EventsService.listVenues(),
  });

  const companiesQuery = useQuery({
    queryKey: queryKeys.companies.list({ is_active: true }),
    queryFn: () => CompaniesService.getCompanies({ is_active: true }),
    enabled: canCreate || canUpdate,
    retry: false,
  });

  const guestsQuery = useQuery({
    queryKey: queryKeys.guests.list({ page_size: 200 }),
    queryFn: () => GuestsService.getAllGuests(),
    enabled: canCreate || canUpdate,
    retry: false,
  });

  const allotmentsQuery = useQuery({
    queryKey: queryKeys.allotments.list({ status: 'active' }),
    queryFn: () => AllotmentsService.listAllotments({ status: 'active' }),
    enabled: canCreate || canUpdate,
    retry: false,
  });

  const staffQuery = useQuery({
    queryKey: ['events', 'staff-directory'],
    queryFn: () => UsersService.getDirectory({ status: 'active', page_size: 100 }),
    enabled: canUpdate,
    retry: false,
  });

  const invalidateAll = useCallback(
    () => queryClient.invalidateQueries({ queryKey: queryKeys.events.all }),
    [queryClient],
  );

  const saveEventMutation = useMutation({
    mutationFn: (payload: CreateEventRequest) =>
      editingEvent
        ? EventsService.updateEvent(editingEvent.id, {
            ...payload,
            currency: payload.currency ?? undefined,
          })
        : EventsService.createEvent(payload),
    onSuccess: async () => {
      await invalidateAll();
      setEventDialogOpen(false);
    },
    onError: (err: Error) => {
      setIsConflictError(err instanceof APIError && err.statusCode === 409);
      setModalError(err.message);
    },
  });

  const deleteEventMutation = useMutation({
    mutationFn: (id: number) => EventsService.deleteEvent(id),
    onSuccess: invalidateAll,
  });

  const saveVenueMutation = useMutation({
    mutationFn: (payload: CreateVenueRequest) =>
      editingVenue
        ? EventsService.updateVenue(editingVenue.id, payload)
        : EventsService.createVenue(payload),
    onSuccess: async () => {
      await invalidateAll();
      setVenueDialogOpen(false);
    },
    onError: (err: Error) => {
      setIsConflictError(false);
      setModalError(err.message);
    },
  });

  const deleteVenueMutation = useMutation({
    mutationFn: (id: number) => EventsService.deleteVenue(id),
    onSuccess: invalidateAll,
  });

  const handleDeleteEvent = useCallback(
    async (ev: HotelEvent) => {
      const ok = await confirm({
        title: t('common:actions.delete'),
        message: `${ev.event_code} · ${ev.title}`,
        confirmText: t('common:actions.delete'),
        cancelText: t('common:actions.cancel'),
        severity: 'error',
      });
      if (ok) await deleteEventMutation.mutateAsync(ev.id);
    },
    [confirm, deleteEventMutation, t],
  );

  const handleDeleteVenue = useCallback(
    async (venue: EventVenue) => {
      const ok = await confirm({
        title: t('common:actions.delete'),
        message: `${venue.code} · ${venue.name}`,
        confirmText: t('common:actions.delete'),
        cancelText: t('common:actions.cancel'),
        severity: 'error',
      });
      if (ok) await deleteVenueMutation.mutateAsync(venue.id);
    },
    [confirm, deleteVenueMutation, t],
  );

  const summary = summaryQuery.data;
  const kpis = useMemo(
    () => [
      {
        key: 'total',
        label: t('kpi.totalEvents'),
        value: summary?.total_events ?? 0,
        color: 'var(--hotel-primary)',
      },
      {
        key: 'upcoming',
        label: t('kpi.upcomingEvents'),
        value: summary?.upcoming_events ?? 0,
        color: 'var(--hotel-info)',
      },
      {
        key: 'confirmed',
        label: t('kpi.confirmedInProgress'),
        value: (summary?.confirmed_events ?? 0) + (summary?.in_progress_events ?? 0),
        color: 'var(--hotel-success)',
      },
      {
        key: 'revenue',
        label: t('kpi.totalRevenue'),
        value: formatCurrency(toMoneyNumber(summary?.total_revenue)),
      },
      {
        key: 'paid',
        label: t('kpi.totalPaid'),
        value: formatCurrency(toMoneyNumber(summary?.total_paid)),
        color: 'var(--hotel-success)',
      },
      {
        key: 'venues',
        label: t('kpi.activeVenues'),
        value: `${summary?.active_venues ?? 0} / ${summary?.total_venues ?? 0}`,
      },
    ],
    [formatCurrency, summary, t],
  );

  const columns = useMemo<ColumnDef<HotelEvent>[]>(
    () => [
      {
        accessorKey: 'title',
        header: t('events.cols.codeTitle'),
        cell: ({ row }) => (
          <Box>
            <Stack direction="row" spacing={0.75} useFlexGap sx={{ alignItems: 'center', flexWrap: 'wrap' }}>
              <Typography variant="body2" sx={{ fontWeight: 700 }}>
                {row.original.title}
              </Typography>
              {row.original.ledger_id !== null && (
                <Chip
                  size="small"
                  color="success"
                  icon={<AccountBalanceIcon />}
                  label={t('detail.ledgerNumber', { id: row.original.ledger_id })}
                />
              )}
            </Stack>
            <Typography variant="caption" sx={{ fontFamily: 'monospace' }} color="text.secondary">
              {`${row.original.event_code} · ${tOr(`eventTypes.${row.original.event_type}`, row.original.event_type)}`}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'venue_name',
        header: t('events.cols.venue'),
        cell: ({ row }) => row.original.venue_name ?? `#${row.original.venue_id}`,
      },
      {
        accessorKey: 'start_at',
        header: t('events.cols.schedule'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2">
              {`${formatHotelDateTime(row.original.start_at)} → ${formatHotelDateTime(row.original.end_at)}`}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('events.setupTeardown', {
                setup: row.original.setup_minutes,
                teardown: row.original.teardown_minutes,
              })}
            </Typography>
          </Box>
        ),
      },
      {
        id: 'attendees',
        header: t('events.cols.attendees'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2">
              {t('events.attendeesLabel', { expected: row.original.expected_attendees })}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {tOr(`setupStyles.${row.original.setup_style}`, row.original.setup_style)}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'total_amount',
        header: t('events.cols.total'),
        cell: ({ row }) => (
          <Box>
            <Typography variant="body2" sx={{ fontWeight: 700 }}>
              {formatCurrency(toMoneyNumber(row.original.total_amount))}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {formatCurrency(toMoneyNumber(row.original.paid_amount))}
            </Typography>
          </Box>
        ),
      },
      {
        accessorKey: 'status',
        header: t('events.cols.status'),
        cell: ({ row }) => (
          <StatusChip
            status={row.original.status}
            label={tOr(`statuses.${row.original.status}`, row.original.status)}
            tone={EVENT_STATUS_TONE[row.original.status] ?? 'neutral'}
          />
        ),
      },
      {
        id: 'actions',
        header: t('common:field.actions'),
        cell: ({ row }) => (
          <Stack direction="row" spacing={0.5} onClick={(e) => e.stopPropagation()}>
            <Tooltip title={t('common:actions.viewDetails')}>
              <IconButton
                size="small"
                aria-label={t('common:actions.viewDetails')}
                onClick={() => setSelectedEventId(row.original.id)}
              >
                <VisibilityOutlinedIcon fontSize="small" />
              </IconButton>
            </Tooltip>
            {canUpdate && (
              <Tooltip title={t('common:actions.edit')}>
                <IconButton
                  size="small"
                  aria-label={t('common:actions.edit')}
                  onClick={() => {
                    setEditingEvent(row.original);
                    setModalError(null);
                    setIsConflictError(false);
                    setEventDialogOpen(true);
                  }}
                >
                  <EditOutlinedIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            )}
            {canManage && row.original.ledger_id === null && (
              <Tooltip title={t('common:actions.delete')}>
                <IconButton
                  size="small"
                  color="error"
                  aria-label={t('common:actions.delete')}
                  onClick={() => void handleDeleteEvent(row.original)}
                >
                  <DeleteOutlinedIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            )}
          </Stack>
        ),
      },
    ],
    [canManage, canUpdate, formatCurrency, handleDeleteEvent, t, tOr],
  );

  const tabs: ResponsiveTabItem[] = useMemo(
    () => [
      { value: 'events', label: t('tabs.events'), badge: eventsQuery.data?.length },
      { value: 'venues', label: t('tabs.venues'), badge: venuesQuery.data?.length },
    ],
    [eventsQuery.data?.length, t, venuesQuery.data?.length],
  );

  if (eventsQuery.isLoading && !eventsQuery.data) {
    return <LogoLoader variant="page" minHeight="60vh" />;
  }

  return (
    <Container maxWidth="xl" sx={{ py: 3 }}>
      <PageHeader
        kicker={t('kicker')}
        title={t('title')}
        subtitle={t('subtitle')}
        actions={
          <Stack direction="row" spacing={1}>
            <Button
              startIcon={<RefreshIcon />}
              variant="outlined"
              onClick={() => void invalidateAll()}
            >
              {t('common:actions.refresh')}
            </Button>
            {canCreate && tab === 'events' && (
              <Button
                startIcon={<AddIcon />}
                variant="contained"
                onClick={() => {
                  setEditingEvent(null);
                  setModalError(null);
                  setIsConflictError(false);
                  setEventDialogOpen(true);
                }}
              >
                {t('events.add')}
              </Button>
            )}
          </Stack>
        }
      />

      {eventsQuery.error && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {(eventsQuery.error as Error).message}
        </Alert>
      )}

      <StatStrip items={kpis} sx={{ mb: 2.5 }} />

      <Paper sx={{ px: 2, mb: 2 }}>
        <ResponsiveTabs
          tabs={tabs.map((item, idx) => ({ ...item, value: String(idx) }))}
          value={String(tab === 'events' ? 0 : 1)}
          onChange={(next) => setTab(next === '1' ? 'venues' : 'events')}
          idPrefix="events"
        />
      </Paper>

      <TabPanel value={tab === 'events' ? 0 : 1} index={0} idPrefix="events">
        <Stack spacing={2}>
          <Paper sx={{ p: 2 }}>
            <Stack direction={{ xs: 'column', lg: 'row' }} spacing={1.5} sx={{ alignItems: { lg: 'center' } }}>
              <TextField
                size="small"
                placeholder={t('events.searchPlaceholder')}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                sx={{ flex: 1 }}
              />
              <TextField
                select
                size="small"
                label={t('events.fields.status')}
                value={statusFilter}
                onChange={(e) => setStatusFilter(e.target.value)}
                sx={{ minWidth: 150 }}
              >
                <MenuItem value="all">{t('events.allStatuses')}</MenuItem>
                {EVENT_STATUSES.map((st) => (
                  <MenuItem key={st} value={st}>
                    {tOr(`statuses.${st}`, st)}
                  </MenuItem>
                ))}
              </TextField>
              <TextField
                select
                size="small"
                label={t('events.fields.eventType')}
                value={typeFilter}
                onChange={(e) => setTypeFilter(e.target.value)}
                sx={{ minWidth: 150 }}
              >
                <MenuItem value="all">{t('events.allTypes')}</MenuItem>
                {EVENT_TYPES.map((et) => (
                  <MenuItem key={et} value={et}>
                    {tOr(`eventTypes.${et}`, et)}
                  </MenuItem>
                ))}
              </TextField>
              <TextField
                select
                size="small"
                label={t('events.fields.venue')}
                value={venueFilter}
                onChange={(e) => setVenueFilter(e.target.value)}
                sx={{ minWidth: 170 }}
              >
                <MenuItem value="all">{t('events.allVenues')}</MenuItem>
                {(allVenuesQuery.data ?? []).map((v) => (
                  <MenuItem key={v.id} value={String(v.id)}>
                    {v.name}
                  </MenuItem>
                ))}
              </TextField>
              <ToggleButtonGroup
                size="small"
                exclusive
                value={viewMode}
                onChange={(_, next) => {
                  if (next) setViewMode(next as ViewMode);
                }}
                aria-label={t('tabs.events')}
              >
                <ToggleButton value="table">
                  <TableRowsIcon fontSize="small" sx={{ mr: 0.5 }} />
                  {t('views.table')}
                </ToggleButton>
                <ToggleButton value="schedule">
                  <CalendarMonthIcon fontSize="small" sx={{ mr: 0.5 }} />
                  {t('views.schedule')}
                </ToggleButton>
              </ToggleButtonGroup>
            </Stack>
          </Paper>

          {viewMode === 'table' ? (
            <DataTable
              data={eventsQuery.data ?? []}
              columns={columns}
              loading={eventsQuery.isLoading}
              enablePagination
              pageSize={15}
              onRowClick={(row) => setSelectedEventId(row.id)}
              emptyMessage={<EmptyState icon={<CelebrationIcon />} title={t('events.empty')} />}
              mobileCardFlush
              renderMobileCard={(item) => (
                <MobileCardRow
                  title={item.title}
                  subtitle={`${item.event_code} · ${item.venue_name ?? `#${item.venue_id}`}`}
                  status={
                    <StatusChip
                      status={item.status}
                      label={tOr(`statuses.${item.status}`, item.status)}
                      tone={EVENT_STATUS_TONE[item.status] ?? 'neutral'}
                    />
                  }
                  meta={`${formatHotelDateTime(item.start_at)} · ${formatCurrency(toMoneyNumber(item.total_amount))}`}
                  onClick={() => setSelectedEventId(item.id)}
                />
              )}
            />
          ) : (
            <EventScheduleView
              events={eventsQuery.data ?? []}
              onSelectEvent={(ev) => setSelectedEventId(ev.id)}
            />
          )}
        </Stack>
      </TabPanel>

      <TabPanel value={tab === 'events' ? 0 : 1} index={1} idPrefix="events">
        <VenuesTab
          venues={venuesQuery.data ?? []}
          loading={venuesQuery.isLoading}
          canManage={canManage}
          search={venueSearch}
          typeFilter={venueTypeFilter}
          statusFilter={venueStatusFilter}
          onSearchChange={setVenueSearch}
          onTypeFilterChange={setVenueTypeFilter}
          onStatusFilterChange={setVenueStatusFilter}
          onCreate={() => {
            setEditingVenue(null);
            setModalError(null);
            setVenueDialogOpen(true);
          }}
          onEdit={(venue) => {
            setEditingVenue(venue);
            setModalError(null);
            setVenueDialogOpen(true);
          }}
          onDelete={(venue) => void handleDeleteVenue(venue)}
        />
      </TabPanel>

      <EventDetailDrawer
        eventId={selectedEventId}
        staff={staffQuery.data?.data ?? []}
        canUpdate={canUpdate}
        canPostLedger={canPostLedger}
        onClose={() => setSelectedEventId(null)}
        onEditEvent={(ev) => {
          setEditingEvent(ev);
          setModalError(null);
          setIsConflictError(false);
          setEventDialogOpen(true);
        }}
      />

      <EventFormDialog
        open={eventDialogOpen}
        event={editingEvent}
        venues={allVenuesQuery.data ?? []}
        companies={companiesQuery.data ?? []}
        guests={guestsQuery.data ?? []}
        allotments={allotmentsQuery.data ?? []}
        saving={saveEventMutation.isPending}
        error={modalError}
        isConflictError={isConflictError}
        onClose={() => setEventDialogOpen(false)}
        onSubmit={(payload) => saveEventMutation.mutateAsync(payload).then(() => undefined, () => undefined)}
      />

      <VenueFormDialog
        open={venueDialogOpen}
        venue={editingVenue}
        saving={saveVenueMutation.isPending}
        error={modalError}
        onClose={() => setVenueDialogOpen(false)}
        onSubmit={(payload) => saveVenueMutation.mutateAsync(payload).then(() => undefined, () => undefined)}
      />
    </Container>
  );
};

export default EventsPage;
