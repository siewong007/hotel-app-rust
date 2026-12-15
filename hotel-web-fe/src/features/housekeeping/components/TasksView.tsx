import {
  Alert,
  Box,
  Button,
  Chip,

  FormControl,
  IconButton,
  InputAdornment,
  InputLabel,
  MenuItem,
  Select,
  Skeleton,
  Stack,
  TextField,
  Tooltip,
  Typography,
  useMediaQuery,
  useTheme,
} from '@mui/material';
import AssignmentIndIcon from '@mui/icons-material/AssignmentInd';
import CheckCircleIcon from '@mui/icons-material/CheckCircle';
import DeleteOutlineIcon from '@mui/icons-material/DeleteOutlined';
import EditIcon from '@mui/icons-material/Edit';
import EventBusyIcon from '@mui/icons-material/EventBusy';
import FactCheckIcon from '@mui/icons-material/FactCheck';
import InfoOutlinedIcon from '@mui/icons-material/InfoOutlined';
import PlayArrowIcon from '@mui/icons-material/PlayArrow';
import SearchIcon from '@mui/icons-material/Search';
import { useMemo, useState } from 'react';
import EmptyState from '../../../components/common/EmptyState';
import { SearchAndFilters } from '../../../components/common/SearchAndFilters';
import { COARSE_HIT_AREA_SX } from '../../../components/common/touchTarget';
import StatusChip from '../../../components/common/StatusChip';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { formatHotelDate, formatHotelDateTime, toHotelDateString } from '../../../utils/date';
import { statusLabel } from '../../../i18n/statusLabel';
import { useTranslation } from '../../../i18n/useTranslation';
import type {
  HousekeepingBoardRoom,
  HousekeepingPriority,
  HousekeepingTask,
  HousekeepingTaskType,
  ListHousekeepingTasksQuery,
} from '../../../types/housekeeping.types';
import {
  isOpenTask,
  isTaskOverdue,
  normalizeChecklist,
  PRIORITIES,
  PRIORITY_META,
  TASK_TYPES,
  taskTypeLabel,
} from '../housekeepingConfig';
import { useHousekeepingTasks } from '../hooks/useHousekeepingQueries';
import type { HousekeepingActionContext, HousekeepingActionHandlers } from './RoomTaskCard';

export type TaskQuickFilter = 'open' | 'mine' | 'unassigned' | 'today' | 'completed' | 'all';

const buildQuery = (quick: TaskQuickFilter, currentUserId?: number): ListHousekeepingTasksQuery => {
  const base: ListHousekeepingTasksQuery = { page_size: 200 };
  switch (quick) {
    case 'mine':
      return currentUserId ? { ...base, assigned_to: currentUserId } : base;
    case 'unassigned':
      return { ...base, unassigned: true };
    case 'today':
      return { ...base, scheduled_date: toHotelDateString(new Date()) };
    case 'completed':
      return { ...base, status: 'completed' };
    default:
      return base;
  }
};

interface TasksViewProps extends HousekeepingActionContext {
  /** Board rooms keyed by id, so a task row can open the room drawer. */
  roomById: Map<number, HousekeepingBoardRoom>;
  actions: HousekeepingActionHandlers;
  /** Controlled quick filter so page-level summaries can deep-link here. */
  quick: TaskQuickFilter;
  onQuickChange: (quick: TaskQuickFilter) => void;
}

function TaskActions({
  task,
  actions,
  ctx,
}: {
  task: HousekeepingTask;
  actions: HousekeepingActionHandlers;
  ctx: HousekeepingActionContext;
}) {
  const { t } = useTranslation('housekeeping');
  const busy = ctx.busyTaskId === task.id;
  if (!ctx.canUpdate && !ctx.canManage) return null;
  return (
    <Stack direction="row" spacing={0.5} useFlexGap sx={{ flexWrap: 'wrap', alignItems: 'center' }}>
      {ctx.canUpdate && task.status === 'pending' ? (
        <Button
          size="small"
          variant="contained"
          startIcon={<PlayArrowIcon />}
          disabled={busy}
          aria-label={t('card.startAria', { type: taskTypeLabel(t, task.task_type), room: task.room_number })}
          onClick={() => actions.onStartTask(task)}
        >
          {t('card.start')}
        </Button>
      ) : null}
      {ctx.canUpdate && task.status === 'in_progress' ? (
        <Button
          size="small"
          variant="contained"
          color="success"
          startIcon={<CheckCircleIcon />}
          disabled={busy}
          aria-label={t('card.completeAria', { type: taskTypeLabel(t, task.task_type), room: task.room_number })}
          onClick={() => actions.onCompleteTask(task)}
        >
          {t('card.complete')}
        </Button>
      ) : null}
      {ctx.canUpdate && !task.assigned_to && ctx.currentUserId ? (
        <Button
          size="small"
          variant="outlined"
          startIcon={<AssignmentIndIcon />}
          disabled={busy}
          aria-label={t('card.assignAria', { room: task.room_number })}
          onClick={() => actions.onAssignMe(task)}
        >
          {t('card.assignMe')}
        </Button>
      ) : null}
      {(ctx.canUpdate || ctx.canManage) && task.status !== 'void' && actions.onInspectTask ? (
        <Tooltip title={t('inspect.actionTooltip')}>
          <IconButton
            size="small"
            color="primary"
            aria-label={t('inspect.actionAria', { room: task.room_number })}
            disabled={busy}
            onClick={() => actions.onInspectTask?.(task)}
          >
            <FactCheckIcon fontSize="small" />
          </IconButton>
        </Tooltip>
      ) : null}
      {ctx.canUpdate && task.status !== 'completed' && task.status !== 'void' ? (
        <>
          <Tooltip title={t('tasks.editTask')}>
            <IconButton
              size="small"
              aria-label={t('tasks.editTaskAria', { room: task.room_number })}
              disabled={busy}
              onClick={() => actions.onEditTask(task)}
            >
              <EditIcon fontSize="small" />
            </IconButton>
          </Tooltip>
          <Tooltip title={t('tasks.voidTask')}>
            <IconButton
              size="small"
              aria-label={t('tasks.voidTaskAria', { room: task.room_number })}
              disabled={busy}
              onClick={() => actions.onVoidTask(task)}
            >
              <EventBusyIcon fontSize="small" />
            </IconButton>
          </Tooltip>
        </>
      ) : null}
      {ctx.canManage && actions.onDeleteTask ? (
        <Tooltip title={t('tasks.deleteTask')}>
          <IconButton
            size="small"
            color="error"
            aria-label={t('tasks.deleteTaskAria', { room: task.room_number })}
            disabled={busy}
            onClick={() => actions.onDeleteTask?.(task)}
          >
            <DeleteOutlineIcon fontSize="small" />
          </IconButton>
        </Tooltip>
      ) : null}
    </Stack>
  );
}

function TaskChips({ task }: { task: HousekeepingTask }) {
  const { t } = useTranslation('housekeeping');
  const overdue = isTaskOverdue(task);
  const checklist = normalizeChecklist(task.checklist_json);
  const doneCount = checklist.filter((item) => item.done).length;
  return (
    <Stack direction="row" spacing={0.75} useFlexGap sx={{ flexWrap: 'wrap' }}>
      <Chip size="small" variant="outlined" label={taskTypeLabel(t, task.task_type)} />
      <StatusChip
        status={task.priority}
        domain="priority"
        tone={PRIORITY_META[task.priority as HousekeepingPriority]?.tone ?? 'neutral'}
      />
      <StatusChip status={task.status} domain="housekeeping" />
      {checklist.length > 0 ? (
        <Chip
          size="small"
          variant="outlined"
          color={doneCount === checklist.length ? 'success' : 'default'}
          label={t('details.checklistProgress', { done: doneCount, total: checklist.length })}
        />
      ) : null}
      {task.inspection_passed != null ? (
        <StatusChip
          status={task.inspection_passed ? 'passed' : 'failed'}
          label={task.inspection_passed ? t('inspect.badgePassed') : t('inspect.badgeFailed')}
          tone={task.inspection_passed ? 'success' : 'error'}
        />
      ) : null}
      {overdue ? <Chip size="small" color="error" label={t('tasks.overdue')} /> : null}
    </Stack>
  );
}

export default function TasksView({ roomById, actions, quick, onQuickChange, ...ctx }: TasksViewProps) {
  const { t } = useTranslation('housekeeping');
  const theme = useTheme();
  const isMobile = useMediaQuery(theme.breakpoints.down('md'));
  const isPhone = useIsPhone();
  const [search, setSearch] = useState('');
  const [priority, setPriority] = useState('all');
  const [taskType, setTaskType] = useState('all');

  const QUICK_FILTERS: { key: TaskQuickFilter; label: string }[] = [
    { key: 'open', label: t('tasks.quickOpen') },
    { key: 'mine', label: t('tasks.quickMine') },
    { key: 'unassigned', label: t('tasks.quickUnassigned') },
    { key: 'today', label: t('tasks.quickToday') },
    { key: 'completed', label: t('tasks.quickCompleted') },
    { key: 'all', label: t('tasks.quickAll') },
  ];

  const queryParams = useMemo(() => buildQuery(quick, ctx.currentUserId), [quick, ctx.currentUserId]);
  const tasksQuery = useHousekeepingTasks(queryParams);

  const tasks = useMemo(() => {
    let items = tasksQuery.data?.items ?? [];
    if (quick === 'open') items = items.filter(isOpenTask);
    const needle = search.trim().toLowerCase();
    if (needle) {
      items = items.filter((task) =>
        `${task.room_number} ${task.room_type} ${task.assigned_to_name ?? ''} ${taskTypeLabel(t, task.task_type)}`
          .toLowerCase()
          .includes(needle),
      );
    }
    if (priority !== 'all') items = items.filter((task) => task.priority === priority);
    if (taskType !== 'all') items = items.filter((task) => task.task_type === taskType);
    return items;
  }, [tasksQuery.data, quick, search, priority, taskType, t]);

  const viewRoom = (task: HousekeepingTask) => {
    const room = roomById.get(task.room_id);
    if (room) actions.onViewRoom(room);
  };

  const extraFiltersActive = search.trim() !== '' || priority !== 'all' || taskType !== 'all';
  const sheetFilterCount = (priority !== 'all' ? 1 : 0) + (taskType !== 'all' ? 1 : 0);

  const searchInputNode = (
    <TextField
      size="small"
      fullWidth={isPhone}
      placeholder={t('tasks.searchPlaceholder')}
      value={search}
      onChange={(event) => setSearch(event.target.value)}
      slotProps={{
        htmlInput: { 'aria-label': t('tasks.searchAria') },
        input: {
          startAdornment: (
            <InputAdornment position="start">
              <SearchIcon fontSize="small" />
            </InputAdornment>
          ),
        },
      }}
      sx={{ minWidth: { xs: 0, sm: 200 } }}
    />
  );

  const filterControls = (
    <>
      <FormControl size="small" fullWidth={isPhone} sx={{ minWidth: { xs: 0, sm: 130 } }}>
        <InputLabel id="tasks-priority-filter">{t('board.priority')}</InputLabel>
        <Select
          labelId="tasks-priority-filter"
          label={t('board.priority')}
          value={priority}
          onChange={(event) => setPriority(event.target.value)}
        >
          <MenuItem value="all">{t('board.allPriorities')}</MenuItem>
          {PRIORITIES.map((p) => (
            <MenuItem key={p} value={p}>
              {statusLabel(t, 'priority', p)}
            </MenuItem>
          ))}
        </Select>
      </FormControl>
      <FormControl size="small" fullWidth={isPhone} sx={{ minWidth: { xs: 0, sm: 150 } }}>
        <InputLabel id="tasks-type-filter">{t('tasks.taskType')}</InputLabel>
        <Select
          labelId="tasks-type-filter"
          label={t('tasks.taskType')}
          value={taskType}
          onChange={(event) => setTaskType(event.target.value)}
        >
          <MenuItem value="all">{t('tasks.allTypes')}</MenuItem>
          {TASK_TYPES.map((type: HousekeepingTaskType) => (
            <MenuItem key={type} value={type}>
              {taskTypeLabel(t, type)}
            </MenuItem>
          ))}
        </Select>
      </FormControl>
    </>
  );

  return (
    <Stack spacing={2}>
      <Stack direction="row" spacing={1} useFlexGap sx={{ flexWrap: 'wrap', alignItems: 'center' }}>
        {QUICK_FILTERS.map((filter) => (
          <Chip
            key={filter.key}
            label={filter.label}
            color={quick === filter.key ? 'primary' : 'default'}
            variant={quick === filter.key ? 'filled' : 'outlined'}
            onClick={() => onQuickChange(filter.key)}
            aria-pressed={quick === filter.key}
            sx={{ fontWeight: 600 }}
          />
        ))}
      </Stack>

      {isPhone ? (
        <SearchAndFilters
          search={searchInputNode}
          activeFilterCount={sheetFilterCount}
          onReset={() => {
            setPriority('all');
            setTaskType('all');
          }}
        >
          {filterControls}
        </SearchAndFilters>
      ) : (
        <Stack direction="row" spacing={1.25} useFlexGap sx={{ flexWrap: 'wrap', alignItems: 'center' }}>
          {searchInputNode}
          {filterControls}
          <Typography variant="body2" sx={{ color: 'text.secondary', ml: 'auto' }}>
            {tasksQuery.data ? t('tasks.countSummary', { shown: tasks.length, total: tasksQuery.data.total }) : ''}
          </Typography>
        </Stack>
      )}

      {tasksQuery.error ? (
        <Alert severity="error" action={<Button onClick={() => tasksQuery.refetch()}>{t('common:state.retry')}</Button>}>
          {t('errors.loadTasks')}
        </Alert>
      ) : null}

      {tasksQuery.isLoading ? (
        <Stack spacing={1}>
          {[0, 1, 2, 3].map((row) => (
            <Skeleton key={row} variant="rounded" height={52} />
          ))}
        </Stack>
      ) : tasks.length === 0 ? (
        <EmptyState
          title={extraFiltersActive ? t('tasks.emptyFiltered') : t('tasks.emptyTitle')}
          description={
            quick === 'mine'
              ? t('tasks.emptyMine')
              : quick === 'unassigned'
                ? t('tasks.emptyUnassigned')
                : quick === 'today'
                  ? t('tasks.emptyToday')
                  : extraFiltersActive
                    ? t('board.emptyFilteredBody')
                    : t('tasks.emptyDefault')
          }
        />
      ) : (
        <DataTable
          data={tasks}
          getRowId={(task) => String(task.id)}
          isMobile={isMobile}
          mobileCardFlush
          tableProps={{ size: 'small', 'aria-label': t('tasks.tableAria') }}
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
              accessorKey: 'room_number',
              header: t('tasks.colRoom'),
              cell: ({ row }) => {
                const task = row.original;
                return (
                  <Button
                    size="small"
                    variant="text"
                    sx={{ p: 0, minWidth: 0, fontWeight: 700 }}
                    onClick={() => viewRoom(task)}
                    disabled={!roomById.has(task.room_id)}
                    aria-label={t('tasks.roomDetailsAria', { room: task.room_number })}
                  >
                    {task.room_number}
                  </Button>
                );
              },
            },
            {
              id: 'task_type',
              header: t('tasks.colTask'),
              accessorFn: (task) => taskTypeLabel(t, task.task_type),
            },
            {
              accessorKey: 'priority',
              header: t('tasks.colPriority'),
              cell: ({ row }) => (
                <StatusChip
                  status={row.original.priority}
                  domain="priority"
                  tone={PRIORITY_META[row.original.priority as HousekeepingPriority]?.tone ?? 'neutral'}
                />
              ),
            },
            {
              accessorKey: 'status',
              header: t('tasks.colStatus'),
              cell: ({ row }) => (
                <Stack direction="row" spacing={0.5} useFlexGap sx={{ flexWrap: 'wrap' }}>
                  <StatusChip status={row.original.status} domain="housekeeping" />
                  {row.original.inspection_passed != null ? (
                    <StatusChip
                      status={row.original.inspection_passed ? 'passed' : 'failed'}
                      label={
                        row.original.inspection_passed
                          ? t('inspect.badgePassed')
                          : t('inspect.badgeFailed')
                      }
                      tone={row.original.inspection_passed ? 'success' : 'error'}
                    />
                  ) : null}
                </Stack>
              ),
            },
            {
              id: 'assigned_to_name',
              header: t('tasks.colAssignedTo'),
              accessorFn: (task) => task.assigned_to_name ?? '—',
            },
            {
              accessorKey: 'scheduled_date',
              header: t('tasks.colScheduled'),
              cell: ({ row }) => {
                const task = row.original;
                const overdue = isTaskOverdue(task);
                return task.scheduled_date ? (
                  <Typography
                    variant="body2"
                    sx={{ color: overdue ? 'error.main' : 'text.primary', fontWeight: overdue ? 700 : 400 }}
                  >
                    {formatHotelDate(task.scheduled_date)}
                    {overdue ? t('tasks.overdueSuffix') : ''}
                  </Typography>
                ) : (
                  '—'
                );
              },
            },
            {
              accessorKey: 'updated_at',
              header: t('tasks.colUpdated'),
              cell: ({ row }) => formatHotelDateTime(row.original.updated_at),
            },
            ...(ctx.canUpdate || ctx.canManage
              ? [
                  {
                    id: 'actions',
                    header: t('tasks.colActions'),
                    enableSorting: false,
                    meta: { align: 'right', stopRowClick: true },
                    cell: ({ row }) => <TaskActions task={row.original} actions={actions} ctx={ctx} />,
                  } satisfies ColumnDef<HousekeepingTask>,
                ]
              : []),
          ] as ColumnDef<HousekeepingTask>[]}
          renderMobileCard={(task) => (
            <Box sx={{ p: 1.5 }}>
              <Stack spacing={1}>
                <Stack direction="row" sx={{ justifyContent: 'space-between', alignItems: 'center' }}>
                  <Typography variant="subtitle2">{t('card.roomN', { number: task.room_number })}</Typography>
                  <IconButton
                    size="small"
                    aria-label={t('tasks.roomDetailsAria', { room: task.room_number })}
                    onClick={() => viewRoom(task)}
                    disabled={!roomById.has(task.room_id)}
                    sx={COARSE_HIT_AREA_SX}
                  >
                    <InfoOutlinedIcon fontSize="small" />
                  </IconButton>
                </Stack>
                <TaskChips task={task} />
                <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                  {task.assigned_to_name ?? t('card.unassigned')}
                  {task.scheduled_date ? ` · ${t('card.due', { date: formatHotelDate(task.scheduled_date) })}` : ''}
                </Typography>
                <TaskActions task={task} actions={actions} ctx={ctx} />
              </Stack>
            </Box>
          )}
        />
      )}
    </Stack>
  );
}
