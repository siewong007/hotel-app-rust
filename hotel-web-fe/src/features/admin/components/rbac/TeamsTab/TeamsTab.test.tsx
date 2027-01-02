import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Role, TeamDetail, TeamSummary, User } from '../../../../../types';

const mocks = vi.hoisted(() => ({
  isPhone: false,
  teams: [] as TeamSummary[],
  teamDetail: null as TeamDetail | null,
  createTeam: vi.fn(),
  updateTeam: vi.fn(),
  deleteTeam: vi.fn(),
  addMember: vi.fn(),
  removeMember: vi.fn(),
  replaceRoles: vi.fn(),
  bulkMembers: vi.fn(),
}));

vi.mock('../../../../../hooks/useIsPhone', () => ({
  useIsPhone: () => mocks.isPhone,
}));

vi.mock('../hooks/useRBACQueries', () => ({
  useTeams: () => ({ data: mocks.teams, isLoading: false, isError: false, error: null }),
  useTeamDetail: (id: number | null) => ({
    data: id != null ? mocks.teamDetail : undefined,
    isLoading: false,
    isError: false,
    error: null,
  }),
  useCreateTeam: () => ({ mutateAsync: mocks.createTeam, isPending: false }),
  useUpdateTeam: () => ({ mutateAsync: mocks.updateTeam, isPending: false }),
  useDeleteTeam: () => ({ mutateAsync: mocks.deleteTeam, isPending: false }),
  useAddTeamMember: () => ({ mutateAsync: mocks.addMember, isPending: false }),
  useRemoveTeamMember: () => ({ mutateAsync: mocks.removeMember, isPending: false }),
  useReplaceTeamRoles: () => ({ mutateAsync: mocks.replaceRoles, isPending: false }),
  useBulkTeamMembers: () => ({ mutateAsync: mocks.bulkMembers, isPending: false }),
}));

import { TeamsTab } from './TeamsTab';
import { expectNoCriticalAxeViolations } from '../../../../../test/axe';

const ROLES: Role[] = [
  { id: 1, name: 'admin', description: 'Admin access', created_at: '2026-01-01T00:00:00Z' },
  { id: 2, name: 'receptionist', description: 'Desk access', created_at: '2026-01-01T00:00:00Z' },
];

const USERS: User[] = [
  {
    id: '10',
    username: 'alice',
    email: 'alice@hotel.test',
    full_name: 'Alice Tan',
    is_active: true,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
  },
  {
    id: '11',
    username: 'bob',
    email: 'bob@hotel.test',
    full_name: 'Bob Lim',
    is_active: true,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
  },
];

describe('TeamsTab', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.isPhone = false;
    mocks.teams = [
      {
        id: 1,
        code: 'front_desk',
        name: 'Front Desk',
        description: 'Arrival and guest check-in',
        is_active: true,
        member_count: 1,
        role_count: 1,
        created_at: '2026-01-01T00:00:00Z',
        updated_at: '2026-02-01T00:00:00Z',
      },
    ];
    mocks.teamDetail = {
      team: {
        id: 1,
        code: 'front_desk',
        name: 'Front Desk',
        description: 'Arrival and guest check-in',
        is_active: true,
        created_at: '2026-01-01T00:00:00Z',
        updated_at: '2026-02-01T00:00:00Z',
      },
      members: [
        {
          user_id: 10,
          username: 'alice',
          email: 'alice@hotel.test',
          full_name: 'Alice Tan',
          is_lead: true,
          joined_at: '2026-01-01T00:00:00Z',
          expires_at: null,
          added_by: null,
        },
      ],
      roles: [
        {
          role_id: 2,
          name: 'receptionist',
          display_name: 'Receptionist',
          priority: 1,
          granted_at: '2026-01-01T00:00:00Z',
          granted_by: null,
        },
      ],
    };
    mocks.createTeam.mockResolvedValue({
      id: 2,
      code: 'hk',
      name: 'Housekeeping',
      is_active: true,
      created_at: '2026-02-01T00:00:00Z',
      updated_at: '2026-02-01T00:00:00Z',
    });
    mocks.updateTeam.mockResolvedValue({
      id: 1,
      code: 'front_desk',
      name: 'Front Office',
      is_active: true,
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-02-02T00:00:00Z',
    });
    mocks.deleteTeam.mockResolvedValue({ success: true });
    mocks.addMember.mockResolvedValue({ success: true });
    mocks.removeMember.mockResolvedValue({ success: true });
    mocks.replaceRoles.mockResolvedValue({ success: true, role_count: 1 });
  });

  afterEach(cleanup);

  it('lists teams and creates a new team via dialog', async () => {
    render(<TeamsTab users={USERS} roles={ROLES} />);
    expect(screen.getByText('Front Desk')).toBeTruthy();
    expect(screen.getByText('front_desk')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /new team/i }));
    const dialog = await screen.findByRole('dialog');
    fireEvent.change(within(dialog).getByLabelText(/team code/i), { target: { value: 'hk' } });
    fireEvent.change(within(dialog).getByLabelText(/team name/i), { target: { value: 'Housekeeping' } });
    fireEvent.click(within(dialog).getByRole('button', { name: /^create$/i }));

    await waitFor(() =>
      expect(mocks.createTeam).toHaveBeenCalledWith({
        code: 'hk',
        name: 'Housekeeping',
        description: null,
      }),
    );
  });

  it('opens the management drawer to assign roles and add/remove members', async () => {
    render(<TeamsTab users={USERS} roles={ROLES} />);

    fireEvent.click(screen.getByText('Front Desk'));
    expect(await screen.findByText('Alice Tan')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /save roles/i }));
    await waitFor(() =>
      expect(mocks.replaceRoles).toHaveBeenCalledWith({
        teamId: 1,
        input: { role_ids: [2] },
      }),
    );

    fireEvent.click(screen.getByRole('button', { name: 'Remove alice' }));
    await waitFor(() =>
      expect(mocks.removeMember).toHaveBeenCalledWith({ teamId: 1, memberUserId: 10 }),
    );

    // Select Bob Lim in the staff dropdown and add member
    fireEvent.mouseDown(screen.getByLabelText(/staff user/i));
    const listbox = await screen.findByRole('listbox');
    fireEvent.click(within(listbox).getByText(/Bob Lim/));
    fireEvent.click(screen.getByRole('button', { name: /add member/i }));

    await waitFor(() =>
      expect(mocks.addMember).toHaveBeenCalledWith({
        teamId: 1,
        input: { user_id: 11, is_lead: false, expires_at: null },
      }),
    );
  });

  it('edits and deletes a team', async () => {
    render(<TeamsTab users={USERS} roles={ROLES} />);

    fireEvent.click(screen.getByRole('button', { name: 'Edit Front Desk' }));
    const editDialog = await screen.findByRole('dialog');
    fireEvent.change(within(editDialog).getByLabelText(/team name/i), {
      target: { value: 'Front Office' },
    });
    fireEvent.click(within(editDialog).getByRole('button', { name: /^save$/i }));
    await waitFor(() =>
      expect(mocks.updateTeam).toHaveBeenCalledWith({
        teamId: 1,
        input: expect.objectContaining({ name: 'Front Office', is_active: true }),
      }),
    );

    const deleteButton = await screen.findByRole('button', { name: 'Delete Front Desk' });
    fireEvent.click(deleteButton);
    const deleteDialog = await screen.findByRole('dialog');
    fireEvent.click(within(deleteDialog).getByRole('button', { name: /^delete$/i }));
    await waitFor(() => expect(mocks.deleteTeam).toHaveBeenCalledWith(1));
  });

  it('reports no critical axe violations', async () => {
    const { container } = render(<TeamsTab users={USERS} roles={ROLES} />);
    await expectNoCriticalAxeViolations(container);
  });

  it('supports bulk member remove via useBulkTeamMembers', async () => {
    mocks.bulkMembers.mockResolvedValue({ action: 'remove', succeeded: [10], failed: [] });
    render(<TeamsTab users={USERS} roles={ROLES} />);

    fireEvent.click(screen.getByText('Front Desk'));
    const checkbox = await screen.findByRole('checkbox', { name: 'Select alice' });
    fireEvent.click(checkbox);

    fireEvent.click(screen.getByRole('button', { name: 'Remove 1 selected' }));
    await waitFor(() =>
      expect(mocks.bulkMembers).toHaveBeenCalledWith({
        teamId: 1,
        input: { action: 'remove', user_ids: [10] },
      }),
    );
  });
});
