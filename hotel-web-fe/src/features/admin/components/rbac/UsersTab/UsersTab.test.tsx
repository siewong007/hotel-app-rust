import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Role, User, UserSessionInfo } from '../../../../../types';

const mocks = vi.hoisted(() => ({
  isPhone: false,
  createUser: vi.fn(),
  updateUser: vi.fn(),
  deleteUser: vi.fn(),
  replaceUserRoles: vi.fn(),
  inviteUser: vi.fn(),
  resendInvite: vi.fn(),
  suspendUser: vi.fn(),
  reactivateUser: vi.fn(),
  unlockUser: vi.fn(),
  revokeSession: vi.fn(),
  revokeAllSessions: vi.fn(),
  sessions: [] as UserSessionInfo[],
  bulkRoles: vi.fn(),
  bulkStatus: vi.fn(),
}));

vi.mock('../../../../../hooks/useIsPhone', () => ({
  useIsPhone: () => mocks.isPhone,
}));

vi.mock('../../../../../router', () => ({
  useSearchParams: () => [new URLSearchParams(), vi.fn()],
}));

vi.mock('../hooks/useRBACQueries', () => ({
  useCreateUser: () => ({ mutateAsync: mocks.createUser, isPending: false }),
  useUpdateUser: () => ({ mutateAsync: mocks.updateUser, isPending: false }),
  useDeleteUser: () => ({ mutateAsync: mocks.deleteUser, isPending: false }),
  useReplaceUserRoles: () => ({ mutateAsync: mocks.replaceUserRoles, isPending: false }),
  useInviteUser: () => ({ mutateAsync: mocks.inviteUser, isPending: false }),
  useResendInvite: () => ({ mutateAsync: mocks.resendInvite, isPending: false }),
  useSuspendUser: () => ({ mutateAsync: mocks.suspendUser, isPending: false }),
  useReactivateUser: () => ({ mutateAsync: mocks.reactivateUser, isPending: false }),
  useUnlockUser: () => ({ mutateAsync: mocks.unlockUser, isPending: false }),
  useUserSessions: () => ({ data: mocks.sessions, isLoading: false, isError: false }),
  useRevokeUserSession: () => ({ mutateAsync: mocks.revokeSession, isPending: false }),
  useRevokeAllUserSessions: () => ({ mutateAsync: mocks.revokeAllSessions, isPending: false }),
  useBulkUserRoles: () => ({ mutateAsync: mocks.bulkRoles ?? vi.fn(), isPending: false }),
  useBulkUserStatus: () => ({ mutateAsync: mocks.bulkStatus ?? vi.fn(), isPending: false }),
  useTeams: () => ({ data: [], isLoading: false }),
  useTeamDetailsMap: () => ({ teamDetailsById: new Map(), isLoading: false }),
  useUserAccessBreakdown: () => ({ data: undefined, isLoading: false, isError: false, error: null, refetch: vi.fn() }),
  useUserPermissions: () => ({ data: [], isLoading: false }),
  useReplaceUserPermissions: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useAssignRoleToUser: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useRemoveRoleFromUser: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useResetUserMfa: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useForcePasswordReset: () => ({ mutateAsync: vi.fn(), isPending: false }),
}));

import { UsersTab } from './UsersTab';
import { expectNoCriticalAxeViolations } from '../../../../../test/axe';

const ROLES: Role[] = [
  { id: 1, name: 'admin', created_at: '2026-01-01T00:00:00Z' },
  { id: 2, name: 'receptionist', created_at: '2026-01-01T00:00:00Z' },
];

const USERS: Array<User & { roles?: Role[] }> = [
  {
    id: '10',
    username: 'alice',
    email: 'alice@hotel.test',
    full_name: 'Alice Tan',
    is_active: true,
    is_locked: true,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    roles: [ROLES[1]],
  },
  {
    id: '11',
    username: 'bob',
    email: 'bob@hotel.test',
    full_name: 'Bob Lim',
    is_active: false,
    is_locked: false,
    created_at: '2026-01-02T00:00:00Z',
    updated_at: '2026-01-02T00:00:00Z',
    roles: [],
  },
];

describe('UsersTab', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.isPhone = false;
    mocks.sessions = [
      {
        id: 'sess-1',
        user_agent: 'Chrome on macOS',
        ip_address: '10.0.0.5',
        created_at: '2026-12-01T00:00:00Z',
        last_used_at: '2026-12-10T00:00:00Z',
        expires_at: '2026-12-20T00:00:00Z',
        is_current: false,
      },
    ];
    mocks.inviteUser.mockResolvedValue({
      user: { ...USERS[0], id: '12', username: 'carol', email: 'carol@hotel.test', is_locked: false },
      invite_url: 'https://hotel.test/accept-invite?token=tok_carol',
      expires_at: '2026-12-20T00:00:00Z',
      email_queued: true,
    });
    mocks.resendInvite.mockResolvedValue({
      user: USERS[0],
      invite_url: 'https://hotel.test/accept-invite?token=tok_alice',
      expires_at: '2026-12-20T00:00:00Z',
      email_queued: true,
    });
    mocks.suspendUser.mockResolvedValue({ ...USERS[0], is_active: false });
    mocks.reactivateUser.mockResolvedValue({ ...USERS[1], is_active: true });
    mocks.unlockUser.mockResolvedValue({ ...USERS[0], is_locked: false });
    mocks.revokeSession.mockResolvedValue(undefined);
    mocks.revokeAllSessions.mockResolvedValue(undefined);
  });

  afterEach(cleanup);

  it('invites a staff member and displays the copyable invite link', async () => {
    const onUserCreated = vi.fn();
    render(
      <UsersTab
        users={USERS}
        roles={ROLES}
        loading={false}
        onUserCreated={onUserCreated}
        onUserUpdated={vi.fn()}
        onUserDeleted={vi.fn()}
        onRolesAssigned={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: /invite staff/i }));
    const dialog = await screen.findByRole('dialog');
    fireEvent.change(within(dialog).getByLabelText(/username/i), { target: { value: 'carol' } });
    fireEvent.change(within(dialog).getByLabelText(/email/i), { target: { value: 'carol@hotel.test' } });
    fireEvent.click(within(dialog).getByRole('button', { name: /send invite/i }));

    await waitFor(() =>
      expect(mocks.inviteUser).toHaveBeenCalledWith(
        expect.objectContaining({ username: 'carol', email: 'carol@hotel.test' }),
      ),
    );
    expect(onUserCreated).toHaveBeenCalled();
    expect(await screen.findByDisplayValue('https://hotel.test/accept-invite?token=tok_carol')).toBeTruthy();
  });

  it('triggers unlock, suspend, reactivate, and resend-invite actions', async () => {
    const onUserUpdated = vi.fn();
    render(
      <UsersTab
        users={USERS}
        roles={ROLES}
        loading={false}
        onUserCreated={vi.fn()}
        onUserUpdated={onUserUpdated}
        onUserDeleted={vi.fn()}
        onRolesAssigned={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Unlock alice' }));
    await waitFor(() => expect(mocks.unlockUser).toHaveBeenCalledWith('10'));

    fireEvent.click(screen.getByRole('button', { name: 'Suspend alice' }));
    await waitFor(() => expect(mocks.suspendUser).toHaveBeenCalledWith('10'));

    fireEvent.click(screen.getByRole('button', { name: 'Reactivate bob' }));
    await waitFor(() => expect(mocks.reactivateUser).toHaveBeenCalledWith('11'));

    fireEvent.click(screen.getByRole('button', { name: 'Resend invite to alice' }));
    await waitFor(() => expect(mocks.resendInvite).toHaveBeenCalledWith('10'));
    expect(await screen.findByDisplayValue('https://hotel.test/accept-invite?token=tok_alice')).toBeTruthy();
  });

  it('opens the sessions drawer and revokes single or all sessions', async () => {
    render(
      <UsersTab
        users={USERS}
        roles={ROLES}
        loading={false}
        onUserCreated={vi.fn()}
        onUserUpdated={vi.fn()}
        onUserDeleted={vi.fn()}
        onRolesAssigned={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'View sessions for alice' }));
    expect(await screen.findByText('Chrome on macOS')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /^Revoke$/ }));
    await waitFor(() => expect(mocks.revokeSession).toHaveBeenCalledWith({ userId: '10', sessionId: 'sess-1' }));

    fireEvent.click(screen.getByRole('button', { name: /revoke all sessions/i }));
    await waitFor(() => expect(mocks.revokeAllSessions).toHaveBeenCalledWith('10'));
  });

  it('reports no critical axe violations', async () => {
    const { container } = render(
      <UsersTab
        users={USERS}
        roles={ROLES}
        loading={false}
        onUserCreated={vi.fn()}
        onUserUpdated={vi.fn()}
        onUserDeleted={vi.fn()}
        onRolesAssigned={vi.fn()}
      />,
    );
    await expectNoCriticalAxeViolations(container);
  });

  it('preserves user.phone on edit and runs bulk suspend on selected users', async () => {
    const usersWithPhone = [
      { ...USERS[0], phone: '+60198887777', two_factor_enabled: true, passkey_count: 2 },
      USERS[1],
    ];
    mocks.updateUser.mockResolvedValue({ ...usersWithPhone[0], full_name: 'Alice Edited' });
    mocks.bulkStatus.mockResolvedValue({ succeeded: [10], failed: [] });

    render(
      <UsersTab
        users={usersWithPhone}
        roles={ROLES}
        loading={false}
        onUserCreated={vi.fn()}
        onUserUpdated={vi.fn()}
        onUserDeleted={vi.fn()}
        onRolesAssigned={vi.fn()}
        onRefresh={vi.fn()}
      />,
    );

    // Security posture chips are visible
    expect(screen.getByText('MFA On')).toBeTruthy();
    expect(screen.getByText('2 passkeys')).toBeTruthy();

    // Edit preserves existing phone
    fireEvent.click(screen.getByText('alice'));
    const dialog = await screen.findByRole('dialog');
    const phoneInput = within(dialog).getByDisplayValue('+60198887777');
    expect(phoneInput).toBeTruthy();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Update' }));
    await waitFor(() =>
      expect(mocks.updateUser).toHaveBeenCalledWith({
        userId: '10',
        input: expect.objectContaining({ phone: '+60198887777' }),
      }),
    );

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

    // Row selection + Bulk Suspend
    fireEvent.click(await screen.findByRole('checkbox', { name: 'Select alice' }));
    fireEvent.click(screen.getByRole('button', { name: 'Suspend' }));
    await waitFor(() =>
      expect(mocks.bulkStatus).toHaveBeenCalledWith({ user_ids: [10], action: 'suspend' }),
    );
  });
});
