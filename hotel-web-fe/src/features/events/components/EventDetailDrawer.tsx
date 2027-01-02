import React, { useCallback, useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Checkbox,
  Chip,
  Divider,
  Drawer,
  Grid,
  IconButton,
  MenuItem,
  Paper,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import AccountBalanceIcon from '@mui/icons-material/AccountBalance';
import AddIcon from '@mui/icons-material/Add';
import CloseIcon from '@mui/icons-material/Close';
import DeleteOutlinedIcon from '@mui/icons-material/DeleteOutlined';
import EditOutlinedIcon from '@mui/icons-material/EditOutlined';
import PrintOutlinedIcon from '@mui/icons-material/PrintOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  EventsService,
  type CreateLineItemRequest,
  type CreateTaskRequest,
  type EventLineItem,
  type EventTask,
  type HotelEvent,
  type PostEventToLedgerRequest,
} from '../../../api/events.service';
import type { StaffDirectoryEntry } from '../../../api/users.service';
import { queryKeys } from '../../../api/queryKeys';
import {
  LogoLoader,
  ResponsiveTabs,
  StatusChip,
  TabPanel,
  useConfirm,
  type ResponsiveTabItem,
} from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';
import { formatHotelDate, formatHotelDateTime } from '../../../utils/date';
import { subtractMoney, toMoneyNumber } from '../../../utils/money';
import {
  EVENT_STATUSES,
  EVENT_STATUS_TONE,
  TASK_STATUS_TONE,
} from '../constants';
import { printBeoDocument } from '../utils/beoPrint';
import { LineItemDialog, PostToLedgerDialog, TaskDialog } from './EventDialogs';

interface EventDetailDrawerProps {
  eventId: number | null;
  staff: StaffDirectoryEntry[];
  canUpdate: boolean;
  canPostLedger: boolean;
  onClose: () => void;
  onEditEvent: (event: HotelEvent) => void;
}

type DetailTab = 'overview' | 'lineItems' | 'tasks' | 'beo';
const DETAIL_TAB_VALUES: readonly DetailTab[] = ['overview', 'lineItems', 'tasks', 'beo'];

export const EventDetailDrawer: React.FC<EventDetailDrawerProps> = ({
  eventId,
  staff,
  canUpdate,
  canPostLedger,
  onClose,
  onEditEvent,
}) => {
  const { t, tOr } = useTranslation('events');
  const { format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();
  const confirm = useConfirm();
  const queryClient = useQueryClient();

  const [tab, setTab] = useState<DetailTab>('overview');
  const [lineItemOpen, setLineItemOpen] = useState(false);
  const [editingLineItem, setEditingLineItem] = useState<EventLineItem | null>(null);
  const [taskOpen, setTaskOpen] = useState(false);
  const [editingTask, setEditingTask] = useState<EventTask | null>(null);
  const [ledgerOpen, setLedgerOpen] = useState(false);
  const [modalError, setModalError] = useState<string | null>(null);
  const [drawerError, setDrawerError] = useState<string | null>(null);

  const open = eventId !== null;

  const eventQuery = useQuery({
    queryKey: queryKeys.events.detail(eventId ?? 0),
    queryFn: () => EventsService.getEvent(eventId!),
    enabled: open,
  });

  const lineItemsQuery = useQuery({
    queryKey: queryKeys.events.lineItems(eventId ?? 0),
    queryFn: () => EventsService.listLineItems(eventId!),
    enabled: open,
  });

  const tasksQuery = useQuery({
    queryKey: queryKeys.events.tasks(eventId ?? 0),
    queryFn: () => EventsService.listTasks(eventId!),
    enabled: open,
  });

  const beoQuery = useQuery({
    queryKey: queryKeys.events.beo(eventId ?? 0),
    queryFn: () => EventsService.getBeo(eventId!),
    enabled: open && tab === 'beo',
  });

  const invalidateEvent = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.events.all });
  }, [queryClient]);

  const statusMutation = useMutation({
    mutationFn: (status: string) => EventsService.updateEvent(eventId!, { status }),
    onSuccess: async () => {
      setDrawerError(null);
      await invalidateEvent();
    },
    onError: (err: Error) => setDrawerError(err.message),
  });

  const saveLineItemMutation = useMutation({
    mutationFn: (payload: CreateLineItemRequest) =>
      editingLineItem
        ? EventsService.updateLineItem(eventId!, editingLineItem.id, payload)
        : EventsService.createLineItem(eventId!, payload),
    onSuccess: async () => {
      await invalidateEvent();
      setLineItemOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const deleteLineItemMutation = useMutation({
    mutationFn: (itemId: number) => EventsService.deleteLineItem(eventId!, itemId),
    onSuccess: invalidateEvent,
    onError: (err: Error) => setDrawerError(err.message),
  });

  const saveTaskMutation = useMutation({
    mutationFn: (payload: CreateTaskRequest) =>
      editingTask
        ? EventsService.updateTask(eventId!, editingTask.id, payload)
        : EventsService.createTask(eventId!, payload),
    onSuccess: async () => {
      await invalidateEvent();
      setTaskOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const toggleTaskMutation = useMutation({
    mutationFn: (task: EventTask) =>
      EventsService.updateTask(eventId!, task.id, {
        status: task.status === 'completed' ? 'pending' : 'completed',
      }),
    onSuccess: invalidateEvent,
    onError: (err: Error) => setDrawerError(err.message),
  });

  const deleteTaskMutation = useMutation({
    mutationFn: (taskId: number) => EventsService.deleteTask(eventId!, taskId),
    onSuccess: invalidateEvent,
    onError: (err: Error) => setDrawerError(err.message),
  });

  const postToLedgerMutation = useMutation({
    mutationFn: (payload: PostEventToLedgerRequest) =>
      EventsService.postToLedger(eventId!, payload),
    onSuccess: async () => {
      await invalidateEvent();
      await queryClient.invalidateQueries({ queryKey: queryKeys.ledgers.all });
      setLedgerOpen(false);
    },
    onError: (err: Error) => setModalError(err.message),
  });

  const handleDeleteLineItem = useCallback(
    async (item: EventLineItem) => {
      const ok = await confirm({
        title: t('common:actions.delete'),
        message: item.description,
        confirmText: t('common:actions.delete'),
        cancelText: t('common:actions.cancel'),
        severity: 'error',
      });
      if (ok) await deleteLineItemMutation.mutateAsync(item.id);
    },
    [confirm, deleteLineItemMutation, t],
  );

  const handleDeleteTask = useCallback(
    async (task: EventTask) => {
      const ok = await confirm({
        title: t('common:actions.delete'),
        message: task.title,
        confirmText: t('common:actions.delete'),
        cancelText: t('common:actions.cancel'),
        severity: 'error',
      });
      if (ok) await deleteTaskMutation.mutateAsync(task.id);
    },
    [confirm, deleteTaskMutation, t],
  );

  const handlePrintBeo = useCallback(async () => {
    if (!eventId) return;
    const beo = beoQuery.data ?? (await EventsService.getBeo(eventId));
    printBeoDocument(beo);
  }, [beoQuery.data, eventId]);

  const event = eventQuery.data;
  const lineItems = lineItemsQuery.data ?? [];
  const tasks = tasksQuery.data ?? [];

  const tabs: ResponsiveTabItem[] = useMemo(
    () => [
      { value: 'overview', label: t('detail.overview') },
      { value: 'lineItems', label: t('detail.lineItems'), badge: lineItems.length },
      { value: 'tasks', label: t('detail.tasks'), badge: tasks.length },
      { value: 'beo', label: t('detail.beo') },
    ],
    [lineItems.length, t, tasks.length],
  );

  const balanceDue = event
    ? Math.max(0, subtractMoney(event.total_amount, event.paid_amount))
    : 0;

  return (
    <Drawer
      anchor="right"
      open={open}
      onClose={onClose}
      slotProps={{
        paper: {
          sx: {
            width: isPhone ? '100%' : 760,
            maxWidth: '100%',
            p: 2.5,
          },
        },
      }}
    >
      {eventQuery.isLoading || !event ? (
        <Box sx={{ py: 6 }}>
          <LogoLoader variant="page" />
        </Box>
      ) : (
        <Stack spacing={2} sx={{ height: '100%' }}>
          <Stack direction="row" spacing={1} sx={{ justifyContent: 'space-between', alignItems: 'flex-start' }}>
            <Box>
              <Stack direction="row" spacing={1} useFlexGap sx={{ alignItems: 'center', flexWrap: 'wrap' }}>
                <Typography variant="h6" sx={{ fontWeight: 800 }}>
                  {event.title}
                </Typography>
                <StatusChip
                  status={event.status}
                  label={tOr(`statuses.${event.status}`, event.status)}
                  tone={EVENT_STATUS_TONE[event.status] ?? 'neutral'}
                />
                {event.ledger_id !== null && (
                  <Chip
                    size="small"
                    color="success"
                    icon={<AccountBalanceIcon />}
                    label={t('events.postedToLedger', { id: event.ledger_id })}
                  />
                )}
              </Stack>
              <Typography variant="caption" color="text.secondary">
                {`${event.event_code} · ${event.venue_name ?? `#${event.venue_id}`} · ${formatHotelDateTime(event.start_at)} → ${formatHotelDateTime(event.end_at)}`}
              </Typography>
            </Box>
            <IconButton aria-label={t('common:actions.close')} onClick={onClose}>
              <CloseIcon />
            </IconButton>
          </Stack>

          {drawerError && (
            <Alert severity="error" onClose={() => setDrawerError(null)}>
              {drawerError}
            </Alert>
          )}

          <Stack direction="row" spacing={1} useFlexGap sx={{ flexWrap: 'wrap', alignItems: 'center' }}>
            {canUpdate && (
              <TextField
                select
                size="small"
                label={t('detail.quickStatus')}
                value={event.status}
                onChange={(e) => statusMutation.mutate(e.target.value)}
                sx={{ minWidth: 160 }}
              >
                {EVENT_STATUSES.map((st) => (
                  <MenuItem key={st} value={st}>
                    {tOr(`statuses.${st}`, st)}
                  </MenuItem>
                ))}
              </TextField>
            )}
            {canUpdate && (
              <Button
                size="small"
                variant="outlined"
                startIcon={<EditOutlinedIcon />}
                onClick={() => onEditEvent(event)}
              >
                {t('common:actions.edit')}
              </Button>
            )}
            <Button
              size="small"
              variant="outlined"
              startIcon={<PrintOutlinedIcon />}
              onClick={() => void handlePrintBeo()}
            >
              {t('events.printBeo')}
            </Button>
            {canPostLedger && (
              <Button
                size="small"
                variant="contained"
                color="primary"
                startIcon={<AccountBalanceIcon />}
                disabled={event.ledger_id !== null || event.status === 'cancelled'}
                onClick={() => {
                  setModalError(null);
                  setLedgerOpen(true);
                }}
              >
                {event.ledger_id !== null
                  ? t('events.alreadyPosted', { id: event.ledger_id })
                  : t('events.postToLedger')}
              </Button>
            )}
          </Stack>

          <Paper variant="outlined" sx={{ p: 1.5 }}>
            <Grid container spacing={1.5}>
              <Grid size={{ xs: 4, sm: 2 }}>
                <Typography variant="caption" color="text.secondary">
                  {t('detail.venueFee')}
                </Typography>
                <Typography variant="body2" sx={{ fontWeight: 700 }}>
                  {formatCurrency(toMoneyNumber(event.venue_fee))}
                </Typography>
              </Grid>
              <Grid size={{ xs: 4, sm: 2 }}>
                <Typography variant="caption" color="text.secondary">
                  {t('detail.packagesTotal')}
                </Typography>
                <Typography variant="body2" sx={{ fontWeight: 700 }}>
                  {formatCurrency(toMoneyNumber(event.packages_total))}
                </Typography>
              </Grid>
              <Grid size={{ xs: 4, sm: 2 }}>
                <Typography variant="caption" color="text.secondary">
                  {t('detail.taxAmount')}
                </Typography>
                <Typography variant="body2" sx={{ fontWeight: 700 }}>
                  {formatCurrency(toMoneyNumber(event.tax_amount))}
                </Typography>
              </Grid>
              <Grid size={{ xs: 4, sm: 2 }}>
                <Typography variant="caption" color="text.secondary">
                  {t('detail.totalAmount')}
                </Typography>
                <Typography variant="body2" sx={{ fontWeight: 800 }}>
                  {formatCurrency(toMoneyNumber(event.total_amount))}
                </Typography>
              </Grid>
              <Grid size={{ xs: 4, sm: 2 }}>
                <Typography variant="caption" color="text.secondary">
                  {t('detail.paidAmount')}
                </Typography>
                <Typography variant="body2" sx={{ fontWeight: 700 }}>
                  {formatCurrency(toMoneyNumber(event.paid_amount))}
                </Typography>
              </Grid>
              <Grid size={{ xs: 4, sm: 2 }}>
                <Typography variant="caption" color="text.secondary">
                  {t('detail.balanceDue')}
                </Typography>
                <Typography variant="body2" sx={{ fontWeight: 800, color: 'var(--hotel-primary)' }}>
                  {formatCurrency(balanceDue)}
                </Typography>
              </Grid>
            </Grid>
          </Paper>

          <Box sx={{ borderBottom: 1, borderColor: 'divider' }}>
            <ResponsiveTabs
              tabs={tabs.map((item, idx) => ({ ...item, value: String(idx) }))}
              value={String(DETAIL_TAB_VALUES.indexOf(tab))}
              onChange={(next) => setTab(DETAIL_TAB_VALUES[Number(next)] ?? 'overview')}
              idPrefix="event-detail"
            />
          </Box>

          <Box sx={{ flex: 1, overflowY: 'auto' }}>
            <TabPanel value={DETAIL_TAB_VALUES.indexOf(tab)} index={0} idPrefix="event-detail">
              <Stack spacing={1.5}>
                <Paper variant="outlined" sx={{ p: 2 }}>
                  <Grid container spacing={1.5}>
                    <Grid size={{ xs: 12, sm: 6 }}>
                      <Typography variant="caption" color="text.secondary">
                        {t('events.fields.eventType')}
                      </Typography>
                      <Typography variant="body2">
                        {tOr(`eventTypes.${event.event_type}`, event.event_type)}
                      </Typography>
                    </Grid>
                    <Grid size={{ xs: 12, sm: 6 }}>
                      <Typography variant="caption" color="text.secondary">
                        {t('events.fields.setupStyle')}
                      </Typography>
                      <Typography variant="body2">
                        {tOr(`setupStyles.${event.setup_style}`, event.setup_style)}
                      </Typography>
                    </Grid>
                    <Grid size={{ xs: 12, sm: 6 }}>
                      <Typography variant="caption" color="text.secondary">
                        {t('events.fields.organizerName')}
                      </Typography>
                      <Typography variant="body2">
                        {event.organizer_name || '—'}
                      </Typography>
                      {(event.organizer_email || event.organizer_phone) && (
                        <Typography variant="caption" color="text.secondary">
                          {[event.organizer_email, event.organizer_phone].filter(Boolean).join(' · ')}
                        </Typography>
                      )}
                    </Grid>
                    <Grid size={{ xs: 12, sm: 6 }}>
                      <Typography variant="caption" color="text.secondary">
                        {t('beo.linkedRecords')}
                      </Typography>
                      <Typography variant="body2">
                        {[
                          event.company_name,
                          event.guest_name,
                          event.allotment_code ? `${event.allotment_code} (${event.allotment_name ?? ''})` : null,
                        ]
                          .filter(Boolean)
                          .join(' · ') || '—'}
                      </Typography>
                    </Grid>
                    {event.av_notes && (
                      <Grid size={12}>
                        <Typography variant="caption" color="text.secondary">
                          {t('events.fields.avNotes')}
                        </Typography>
                        <Typography variant="body2">{event.av_notes}</Typography>
                      </Grid>
                    )}
                    {event.dietary_notes && (
                      <Grid size={12}>
                        <Typography variant="caption" color="text.secondary">
                          {t('events.fields.dietaryNotes')}
                        </Typography>
                        <Typography variant="body2">{event.dietary_notes}</Typography>
                      </Grid>
                    )}
                    {event.internal_notes && (
                      <Grid size={12}>
                        <Typography variant="caption" color="text.secondary">
                          {t('events.fields.internalNotes')}
                        </Typography>
                        <Typography variant="body2">{event.internal_notes}</Typography>
                      </Grid>
                    )}
                  </Grid>
                </Paper>
              </Stack>
            </TabPanel>

            <TabPanel value={DETAIL_TAB_VALUES.indexOf(tab)} index={1} idPrefix="event-detail">
              <Stack spacing={1.5}>
                {canUpdate && (
                  <Stack direction="row" sx={{ justifyContent: 'flex-end' }}>
                    <Button
                      size="small"
                      variant="contained"
                      startIcon={<AddIcon />}
                      onClick={() => {
                        setEditingLineItem(null);
                        setModalError(null);
                        setLineItemOpen(true);
                      }}
                    >
                      {t('lineItems.add')}
                    </Button>
                  </Stack>
                )}
                {lineItems.length === 0 ? (
                  <Alert severity="info">{t('lineItems.empty')}</Alert>
                ) : (
                  <Paper variant="outlined" sx={{ overflowX: 'auto' }}>
                    <Table size="small">
                      <TableHead>
                        <TableRow>
                          <TableCell>{t('lineItems.cols.category')}</TableCell>
                          <TableCell>{t('lineItems.cols.description')}</TableCell>
                          <TableCell align="right">{t('lineItems.cols.qty')}</TableCell>
                          <TableCell align="right">{t('lineItems.cols.unitPrice')}</TableCell>
                          <TableCell align="right">{t('lineItems.cols.tax')}</TableCell>
                          <TableCell align="right">{t('lineItems.cols.total')}</TableCell>
                          {canUpdate && <TableCell align="right">{t('common:field.actions')}</TableCell>}
                        </TableRow>
                      </TableHead>
                      <TableBody>
                        {lineItems.map((item) => (
                          <TableRow key={item.id}>
                            <TableCell>
                              <Chip
                                size="small"
                                variant="outlined"
                                label={tOr(`lineItemCategories.${item.category}`, item.category)}
                              />
                            </TableCell>
                            <TableCell>{item.description}</TableCell>
                            <TableCell align="right">{item.quantity}</TableCell>
                            <TableCell align="right">
                              {formatCurrency(toMoneyNumber(item.unit_price))}
                            </TableCell>
                            <TableCell align="right">
                              {formatCurrency(toMoneyNumber(item.tax_amount))}
                            </TableCell>
                            <TableCell align="right" sx={{ fontWeight: 700 }}>
                              {formatCurrency(toMoneyNumber(item.total_price))}
                            </TableCell>
                            {canUpdate && (
                              <TableCell align="right">
                                <Stack direction="row" spacing={0.5} sx={{ justifyContent: 'flex-end' }}>
                                  <Tooltip title={t('common:actions.edit')}>
                                    <IconButton
                                      size="small"
                                      aria-label={t('common:actions.edit')}
                                      onClick={() => {
                                        setEditingLineItem(item);
                                        setModalError(null);
                                        setLineItemOpen(true);
                                      }}
                                    >
                                      <EditOutlinedIcon fontSize="small" />
                                    </IconButton>
                                  </Tooltip>
                                  <Tooltip title={t('common:actions.delete')}>
                                    <IconButton
                                      size="small"
                                      color="error"
                                      aria-label={t('common:actions.delete')}
                                      onClick={() => void handleDeleteLineItem(item)}
                                    >
                                      <DeleteOutlinedIcon fontSize="small" />
                                    </IconButton>
                                  </Tooltip>
                                </Stack>
                              </TableCell>
                            )}
                          </TableRow>
                        ))}
                      </TableBody>
                    </Table>
                  </Paper>
                )}
              </Stack>
            </TabPanel>

            <TabPanel value={DETAIL_TAB_VALUES.indexOf(tab)} index={2} idPrefix="event-detail">
              <Stack spacing={1.5}>
                {canUpdate && (
                  <Stack direction="row" sx={{ justifyContent: 'flex-end' }}>
                    <Button
                      size="small"
                      variant="contained"
                      startIcon={<AddIcon />}
                      onClick={() => {
                        setEditingTask(null);
                        setModalError(null);
                        setTaskOpen(true);
                      }}
                    >
                      {t('tasks.add')}
                    </Button>
                  </Stack>
                )}
                {tasks.length === 0 ? (
                  <Alert severity="info">{t('tasks.empty')}</Alert>
                ) : (
                  <Stack spacing={1}>
                    {tasks.map((task) => {
                      const isDone = task.status === 'completed';
                      return (
                        <Paper key={task.id} variant="outlined" sx={{ p: 1.5 }}>
                          <Stack direction="row" spacing={1} sx={{ alignItems: 'center', justifyContent: 'space-between' }}>
                            <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
                              {canUpdate && (
                                <Checkbox
                                  checked={isDone}
                                  slotProps={{
                                    input: {
                                      'aria-label': isDone ? t('tasks.reopen') : t('tasks.markComplete'),
                                    },
                                  }}
                                  onChange={() => toggleTaskMutation.mutate(task)}
                                />
                              )}
                              <Box>
                                <Typography
                                  variant="body2"
                                  sx={{
                                    fontWeight: 700,
                                    textDecoration: isDone ? 'line-through' : 'none',
                                  }}
                                >
                                  {task.title}
                                </Typography>
                                <Typography variant="caption" color="text.secondary">
                                  {`${tOr(`taskDepartments.${task.department}`, task.department)}${task.due_at ? ` · ${formatHotelDateTime(task.due_at)}` : ''}${task.assigned_to_name ? ` · ${task.assigned_to_name}` : ''}`}
                                </Typography>
                              </Box>
                            </Stack>
                            <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
                              <StatusChip
                                status={task.status}
                                label={tOr(`taskStatuses.${task.status}`, task.status)}
                                tone={TASK_STATUS_TONE[task.status] ?? 'neutral'}
                              />
                              {canUpdate && (
                                <>
                                  <Tooltip title={t('common:actions.edit')}>
                                    <IconButton
                                      size="small"
                                      aria-label={t('common:actions.edit')}
                                      onClick={() => {
                                        setEditingTask(task);
                                        setModalError(null);
                                        setTaskOpen(true);
                                      }}
                                    >
                                      <EditOutlinedIcon fontSize="small" />
                                    </IconButton>
                                  </Tooltip>
                                  <Tooltip title={t('common:actions.delete')}>
                                    <IconButton
                                      size="small"
                                      color="error"
                                      aria-label={t('common:actions.delete')}
                                      onClick={() => void handleDeleteTask(task)}
                                    >
                                      <DeleteOutlinedIcon fontSize="small" />
                                    </IconButton>
                                  </Tooltip>
                                </>
                              )}
                            </Stack>
                          </Stack>
                        </Paper>
                      );
                    })}
                  </Stack>
                )}
              </Stack>
            </TabPanel>

            <TabPanel value={DETAIL_TAB_VALUES.indexOf(tab)} index={3} idPrefix="event-detail">
              {beoQuery.isLoading ? (
                <LogoLoader variant="page" />
              ) : beoQuery.data ? (
                <Paper variant="outlined" sx={{ p: 2.5 }} data-testid="beo-preview-sheet">
                  <Stack direction="row" sx={{ justifyContent: 'space-between', alignItems: 'center', mb: 2 }}>
                    <Box>
                      <Typography variant="h6" sx={{ fontWeight: 800 }}>
                        {t('beo.title')}
                      </Typography>
                      <Typography variant="caption" color="text.secondary">
                        {`${beoQuery.data.event.event_code} · ${beoQuery.data.venue.name}`}
                      </Typography>
                    </Box>
                    <Button
                      variant="contained"
                      startIcon={<PrintOutlinedIcon />}
                      onClick={() => printBeoDocument(beoQuery.data)}
                    >
                      {t('events.printBeo')}
                    </Button>
                  </Stack>

                  <Divider sx={{ mb: 2 }} />

                  <Grid container spacing={2} sx={{ mb: 2 }}>
                    <Grid size={{ xs: 12, sm: 6 }}>
                      <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                        {t('beo.venueDetails')}
                      </Typography>
                      <Typography variant="body2">
                        {`${beoQuery.data.venue.name} (${beoQuery.data.venue.code})`}
                      </Typography>
                      <Typography variant="caption" color="text.secondary" sx={{ display: 'block' }}>
                        {t('beo.setupWindow', {
                          setup: beoQuery.data.event.setup_minutes,
                          teardown: beoQuery.data.event.teardown_minutes,
                        })}
                      </Typography>
                      <Typography variant="caption" color="text.secondary">
                        {t('beo.expectedCount', { count: beoQuery.data.event.expected_attendees })}
                      </Typography>
                    </Grid>
                    <Grid size={{ xs: 12, sm: 6 }}>
                      <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                        {t('beo.organizerDetails')}
                      </Typography>
                      <Typography variant="body2">
                        {beoQuery.data.organizer.name || '—'}
                      </Typography>
                      {beoQuery.data.company && (
                        <Typography variant="caption" color="text.secondary" sx={{ display: 'block' }}>
                          {beoQuery.data.company.company_name}
                        </Typography>
                      )}
                      {beoQuery.data.allotment && (
                        <Typography variant="caption" color="text.secondary">
                          {`${beoQuery.data.allotment.allotment_code} (${formatHotelDate(beoQuery.data.allotment.start_date)}–${formatHotelDate(beoQuery.data.allotment.end_date)})`}
                        </Typography>
                      )}
                    </Grid>
                  </Grid>

                  <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1 }}>
                    {t('beo.lineItemsSummary')}
                  </Typography>
                  {beoQuery.data.line_items_by_category.map((group) => (
                    <Box key={group.category} sx={{ mb: 1.5 }}>
                      <Typography variant="caption" sx={{ fontWeight: 700 }}>
                        {tOr(`lineItemCategories.${group.category}`, group.category)}
                      </Typography>
                      {group.items.map((item) => (
                        <Stack
                          key={item.id}
                          direction="row"
                          sx={{ py: 0.25, justifyContent: 'space-between' }}
                        >
                          <Typography variant="body2">
                            {`${item.description} × ${item.quantity}`}
                          </Typography>
                          <Typography variant="body2" sx={{ fontWeight: 600 }}>
                            {formatCurrency(toMoneyNumber(item.total_price))}
                          </Typography>
                        </Stack>
                      ))}
                    </Box>
                  ))}
                </Paper>
              ) : null}
            </TabPanel>
          </Box>

          <LineItemDialog
            open={lineItemOpen}
            item={editingLineItem}
            saving={saveLineItemMutation.isPending}
            error={modalError}
            onClose={() => setLineItemOpen(false)}
            onSubmit={(payload) => saveLineItemMutation.mutateAsync(payload).then(() => undefined, () => undefined)}
          />

          <TaskDialog
            open={taskOpen}
            task={editingTask}
            staff={staff}
            saving={saveTaskMutation.isPending}
            error={modalError}
            onClose={() => setTaskOpen(false)}
            onSubmit={(payload) => saveTaskMutation.mutateAsync(payload).then(() => undefined, () => undefined)}
          />

          <PostToLedgerDialog
            open={ledgerOpen}
            event={event}
            saving={postToLedgerMutation.isPending}
            error={modalError}
            onClose={() => setLedgerOpen(false)}
            onSubmit={(payload) => postToLedgerMutation.mutateAsync(payload).then(() => undefined, () => undefined)}
          />
        </Stack>
      )}
    </Drawer>
  );
};
