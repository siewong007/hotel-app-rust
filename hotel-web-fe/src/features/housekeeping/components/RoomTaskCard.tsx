import {
  Box,
  Button,
  Chip,
  IconButton,
  Stack,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import AssignmentIndIcon from '@mui/icons-material/AssignmentInd';
import BuildIcon from '@mui/icons-material/Build';
import CheckCircleIcon from '@mui/icons-material/CheckCircle';
import EditIcon from '@mui/icons-material/Edit';
import EventBusyIcon from '@mui/icons-material/EventBusy';
import InfoOutlinedIcon from '@mui/icons-material/InfoOutlined';
import MoreVertIcon from '@mui/icons-material/MoreVert';
import PersonOffIcon from '@mui/icons-material/PersonOff';
import PlayArrowIcon from '@mui/icons-material/PlayArrow';
import SwapHorizIcon from '@mui/icons-material/SwapHoriz';
import ActionsMenu, { type ActionMenuItem } from '../../../components/common/ActionsMenu';
import { COARSE_HIT_AREA_SX } from '../../../components/common/touchTarget';
import StatusChip from '../../../components/common/StatusChip';
import { statusLabel } from '../../../i18n/statusLabel';
import { useTranslation } from '../../../i18n/useTranslation';
import type {
  HousekeepingBoardRoom,
  HousekeepingTask,
} from '../../../types/housekeeping.types';
import {
  canCreateTaskForStatus,
  isTaskOverdue,
  PRIORITY_META,
  roomStatusMeta,
  TASK_TYPE_META,
} from '../housekeepingConfig';
import type { HousekeepingPriority } from '../../../types/housekeeping.types';

/** Callbacks every housekeeping surface (board card, task row, drawer) needs.
 * The page owns the mutations and hands one object down. */
export interface HousekeepingActionHandlers {
  onStartTask: (task: HousekeepingTask) => void;
  onCompleteTask: (task: HousekeepingTask) => void;
  onAssignMe: (task: HousekeepingTask) => void;
  onEditTask: (task: HousekeepingTask) => void;
  onVoidTask: (task: HousekeepingTask) => void;
  onNewTask: (room: HousekeepingBoardRoom) => void;
  onViewRoom: (room: HousekeepingBoardRoom) => void;
  onUpdateRoomStatus: (room: HousekeepingBoardRoom) => void;
  onReportMaintenance: (room: HousekeepingBoardRoom) => void;
}

export interface HousekeepingActionContext {
  canCreate: boolean;
  canUpdate: boolean;
  canUpdateRoomStatus: boolean;
  canWriteMaintenance: boolean;
  currentUserId?: number;
  /** Task id currently being mutated, so only that row's actions disable. */
  busyTaskId?: number;
}

interface RoomTaskCardProps extends HousekeepingActionContext {
  room: HousekeepingBoardRoom;
  actions: HousekeepingActionHandlers;
}

function RoomTaskCard({ room, actions, ...ctx }: RoomTaskCardProps) {
  const { t } = useTranslation('housekeeping');
  const task = room.open_task;
  const meta = roomStatusMeta(room.status);
  const busy = ctx.busyTaskId === task?.id;
  const overdue = task ? isTaskOverdue(task) : false;
  const showAddTask = !task && canCreateTaskForStatus(room.status) && ctx.canCreate;
  const typeTone = task ? TASK_TYPE_META[task.task_type]?.tone : undefined;

  const menuActions: ActionMenuItem[] = [
    {
      id: 'room-details',
      label: t('card.menuRoomDetails'),
      icon: <InfoOutlinedIcon fontSize="small" />,
      onClick: () => actions.onViewRoom(room),
    },
    {
      id: 'edit-task',
      label: t('card.menuEditTask'),
      icon: <EditIcon fontSize="small" />,
      onClick: () => task && actions.onEditTask(task),
      hidden: !(task && ctx.canUpdate),
    },
    {
      id: 'reassign-task',
      label: t('card.menuReassign'),
      icon: <PersonOffIcon fontSize="small" />,
      onClick: () => task && actions.onEditTask(task),
      hidden: !(task?.assigned_to && ctx.canUpdate),
    },
    {
      id: 'void-task',
      label: t('card.menuVoidTask'),
      icon: <EventBusyIcon fontSize="small" />,
      onClick: () => task && actions.onVoidTask(task),
      destructive: true,
      hidden: !(task && task.status !== 'completed' && task.status !== 'void' && ctx.canUpdate),
    },
    {
      id: 'update-status',
      label: t('card.menuUpdateStatus'),
      icon: <SwapHorizIcon fontSize="small" />,
      onClick: () => actions.onUpdateRoomStatus(room),
      hidden: !ctx.canUpdateRoomStatus,
    },
    {
      id: 'report-maintenance',
      label: t('card.menuReportMaintenance'),
      icon: <BuildIcon fontSize="small" />,
      onClick: () => actions.onReportMaintenance(room),
      hidden: !ctx.canWriteMaintenance,
    },
  ];

  const menuTrigger = (
    <ActionsMenu
      actions={menuActions}
      title={t('card.moreActionsRoom', { room: room.room_number })}
      trigger={
        <IconButton
          size="small"
          aria-label={t('card.moreActionsRoom', { room: room.room_number })}
          sx={COARSE_HIT_AREA_SX}
        >
          <MoreVertIcon fontSize="small" />
        </IconButton>
      }
    />
  );

  return (
    <Box
      sx={{
        border: '1px solid',
        borderColor: overdue ? 'error.light' : 'divider',
        borderRadius: 1,
        p: 1.25,
        bgcolor: 'background.paper',
      }}
    >
      <Stack spacing={1}>
        <Box
          component="button"
          type="button"
          onClick={() => actions.onViewRoom(room)}
          sx={{
            width: '100%',
            display: 'flex',
            justifyContent: 'space-between',
            gap: 1,
            alignItems: 'center',
            p: 0,
            m: 0,
            border: 0,
            bgcolor: 'transparent',
            color: 'inherit',
            textAlign: 'left',
            font: 'inherit',
            cursor: 'pointer',
            borderRadius: 0.75,
            '&:hover': { bgcolor: 'action.hover' },
          }}
        >
          <Box sx={{ minWidth: 0 }}>
            <Typography variant="subtitle2" noWrap>
              {t('card.roomN', { number: room.room_number })}
            </Typography>
            <Typography variant="caption" noWrap component="div" sx={{ color: 'text.secondary' }}>
              {room.room_type}
              {room.floor != null ? ` · ${t('rooms:header.floorN', { floor: room.floor })}` : ''}
            </Typography>
          </Box>
          <StatusChip status={room.status} domain="room" tone={meta.tone} />
        </Box>

        {task ? (
          <>
            <Stack direction="row" spacing={0.75} useFlexGap sx={{ flexWrap: 'wrap' }}>
              <Chip
                size="small"
                variant="outlined"
                color={typeTone === 'neutral' || !typeTone ? 'default' : typeTone}
                label={statusLabel(t, 'task_type', task.task_type)}
              />
              <StatusChip
                status={task.priority}
                label={t('card.priorityPrefix', { name: statusLabel(t, 'priority', task.priority) })}
                tone={PRIORITY_META[task.priority as HousekeepingPriority]?.tone ?? 'neutral'}
              />
              <StatusChip status={task.status} domain="housekeeping" />
              {task.assigned_to_name ? (
                <Chip size="small" icon={<AssignmentIndIcon />} label={task.assigned_to_name} />
              ) : (
                <Chip size="small" variant="outlined" label={t('card.unassigned')} />
              )}
              {task.scheduled_date ? (
                <Chip
                  size="small"
                  color={overdue ? 'error' : 'default'}
                  variant={overdue ? 'filled' : 'outlined'}
                  icon={overdue ? <EventBusyIcon /> : undefined}
                  label={overdue ? t('card.overdue', { date: task.scheduled_date }) : t('card.due', { date: task.scheduled_date })}
                />
              ) : null}
            </Stack>
            {task.notes ? (
              <Typography
                variant="body2"
                sx={{
                  color: 'text.secondary',
                  display: '-webkit-box',
                  WebkitLineClamp: 2,
                  WebkitBoxOrient: 'vertical',
                  overflow: 'hidden',
                }}
              >
                {task.notes}
              </Typography>
            ) : null}
            <Stack direction="row" spacing={0.75} useFlexGap sx={{ flexWrap: 'wrap', alignItems: 'center' }}>
              {ctx.canUpdate && task.status === 'pending' ? (
                <Button
                  size="small"
                  variant="contained"
                  startIcon={<PlayArrowIcon />}
                  disabled={busy}
                  aria-label={t('card.startAria', { type: statusLabel(t, 'task_type', task.task_type), room: room.room_number })}
                  onClick={() => actions.onStartTask(task)}
                  sx={COARSE_HIT_AREA_SX}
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
                  aria-label={t('card.completeAria', { type: statusLabel(t, 'task_type', task.task_type), room: room.room_number })}
                  onClick={() => actions.onCompleteTask(task)}
                  sx={COARSE_HIT_AREA_SX}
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
                  aria-label={t('card.assignAria', { room: room.room_number })}
                  onClick={() => actions.onAssignMe(task)}
                  sx={COARSE_HIT_AREA_SX}
                >
                  {t('card.assignMe')}
                </Button>
              ) : null}
              {menuTrigger}
            </Stack>
          </>
        ) : (
          <Stack direction="row" spacing={0.75} sx={{ alignItems: 'center' }}>
            {showAddTask ? (
              <Button
                size="small"
                variant="outlined"
                startIcon={<AddIcon />}
                aria-label={t('card.addTaskAria', { room: room.room_number })}
                onClick={() => actions.onNewTask(room)}
                sx={COARSE_HIT_AREA_SX}
              >
                {t('card.addTask')}
              </Button>
            ) : (
              <Typography variant="body2" sx={{ color: 'text.secondary', flexGrow: 1 }}>
                {t('card.noOpenTask')}
              </Typography>
            )}
            {menuTrigger}
          </Stack>
        )}
      </Stack>
    </Box>
  );
}

export default RoomTaskCard;
