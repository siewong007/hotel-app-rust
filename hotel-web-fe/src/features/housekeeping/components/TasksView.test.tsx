import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { HousekeepingBoardRoom, HousekeepingTask } from '../../../types/housekeeping.types';
import { expectNoCriticalAxeViolations } from '../../../test/axe';

const mocks = vi.hoisted(() => ({
  tasks: {
    data: undefined as { items: HousekeepingTask[]; total: number } | undefined,
    isLoading: false,
    error: null as unknown,
    refetch: vi.fn(),
  },
}));

vi.mock('../hooks/useHousekeepingQueries', () => ({
  useHousekeepingTasks: () => mocks.tasks,
}));

import TasksView from './TasksView';

const sampleRoom: HousekeepingBoardRoom = {
  id: 10,
  room_number: '204',
  room_type: 'DLX',
  floor: 2,
  status: 'dirty',
  open_tasks_count: 1,
  open_maintenance_count: 0,
} as HousekeepingBoardRoom;

const sampleTask = (overrides: Partial<HousekeepingTask> = {}): HousekeepingTask =>
  ({
    id: 55,
    room_id: 10,
    room_number: '204',
    room_type: 'DLX',
    task_type: 'cleaning',
    priority: 'high',
    status: 'pending',
    assigned_to: null,
    assigned_to_name: null,
    scheduled_date: '2026-12-05',
    created_at: '2026-12-05T02:00:00Z',
    updated_at: '2026-12-05T03:00:00Z',
    ...overrides,
  }) as HousekeepingTask;

const makeHandlers = () => ({
  onViewRoom: vi.fn(),
  onNewTask: vi.fn(),
  onStartTask: vi.fn(),
  onCompleteTask: vi.fn(),
  onAssignMe: vi.fn(),
  onEditTask: vi.fn(),
  onVoidTask: vi.fn(),
  onInspectTask: vi.fn(),
  onDeleteTask: vi.fn(),
  onUpdateRoomStatus: vi.fn(),
  onReportMaintenance: vi.fn(),
});

describe('TasksView', () => {
  beforeEach(() => {
    mocks.tasks = {
      data: { items: [sampleTask()], total: 1 },
      isLoading: false,
      error: null,
      refetch: vi.fn(),
    };
  });

  afterEach(cleanup);

  it('renders housekeeping tasks in DataTable and invokes task and room actions', async () => {
    const actions = makeHandlers();
    const { container } = render(
      <TasksView
        roomById={new Map([[10, sampleRoom]])}
        actions={actions}
        quick="open"
        onQuickChange={vi.fn()}
        canCreate
        canUpdate
        canUpdateRoomStatus
        canWriteMaintenance
        currentUserId={7}
        busyTaskId={undefined}
      />,
    );

    expect(screen.getByRole('table', { name: /housekeeping tasks/i })).toBeTruthy();
    expect(screen.getByText('204')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /Start .* 204/i }));
    expect(actions.onStartTask).toHaveBeenCalledWith(expect.objectContaining({ id: 55 }));

    fireEvent.click(screen.getByRole('button', { name: 'Room 204 details' }));
    expect(actions.onViewRoom).toHaveBeenCalledWith(sampleRoom);

    await expectNoCriticalAxeViolations(container);
  });

  it('renders empty state when no tasks match', () => {
    mocks.tasks.data = { items: [], total: 0 };
    render(
      <TasksView
        roomById={new Map()}
        actions={makeHandlers()}
        quick="open"
        onQuickChange={vi.fn()}
        canCreate
        canUpdate
        canUpdateRoomStatus
        canWriteMaintenance
        currentUserId={7}
        busyTaskId={undefined}
      />,
    );

    expect(screen.getByText('No tasks here')).toBeTruthy();
  });

  it('supports deep_clean type, inspect action, and manage-gated delete action', () => {
    mocks.tasks.data = {
      items: [sampleTask({ id: 77, task_type: 'deep_clean', status: 'in_progress' })],
      total: 1,
    };
    const actions = makeHandlers();
    render(
      <TasksView
        roomById={new Map([[10, sampleRoom]])}
        actions={actions}
        quick="open"
        onQuickChange={vi.fn()}
        canCreate
        canUpdate
        canManage
        canUpdateRoomStatus
        canWriteMaintenance
        currentUserId={7}
        busyTaskId={undefined}
      />,
    );

    expect(screen.getByText('Deep clean')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Inspect task for room 204' }));
    expect(actions.onInspectTask).toHaveBeenCalledWith(expect.objectContaining({ id: 77 }));

    fireEvent.click(screen.getByRole('button', { name: 'Delete task for room 204' }));
    expect(actions.onDeleteTask).toHaveBeenCalledWith(expect.objectContaining({ id: 77 }));
  });
});
