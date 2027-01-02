import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Permission, Role } from '../../../../../types';
import type { UserAccessBreakdown, UserExtended } from '../../../../../api/users.service';

const mocks = vi.hoisted(() => ({
  breakdown: undefined as UserAccessBreakdown | undefined,
  assignRole: vi.fn(),
  removeRole: vi.fn(),
  replaceRoles: vi.fn(),
  replacePermissions: vi.fn(),
  resetMfa: vi.fn(),
  forcePasswordReset: vi.fn(),
  refetch: vi.fn(),
}));

vi.mock('../../../../../hooks/useIsPhone', () => ({
  useIsPhone: () => false,
}));

vi.mock('../hooks/useRBACQueries', () => ({
  useUserAccessBreakdown: () => ({
    data: mocks.breakdown,
    isLoading: false,
    isError: false,
    error: null,
    refetch: mocks.refetch,
  }),
  useAssignRoleToUser: () => ({ mutateAsync: mocks.assignRole, isPending: false }),
  useRemoveRoleFromUser: () => ({ mutateAsync: mocks.removeRole, isPending: false }),
  useReplaceUserRoles: () => ({ mutateAsync: mocks.replaceRoles, isPending: false }),
  useReplaceUserPermissions: () => ({ mutateAsync: mocks.replacePermissions, isPending: false }),
  useResetUserMfa: () => ({ mutateAsync: mocks.resetMfa, isPending: false }),
  useForcePasswordReset: () => ({ mutateAsync: mocks.forcePasswordReset, isPending: false }),
}));

import { UserDetailDrawer } from './UserDetailDrawer';

const ROLES: Role[] = [
  { id: 1, name: 'admin', created_at: '2026-01-01T00:00:00Z' },
  { id: 2, name: 'receptionist', created_at: '2026-01-01T00:00:00Z' },
];

const PERMS: Permission[] = [
  { id: 10, name: 'bookings:read', resource: 'bookings', action: 'read', created_at: '2026-01-01T00:00:00Z' },
  { id: 11, name: 'bookings:void', resource: 'bookings', action: 'void', created_at: '2026-01-01T00:00:00Z' },
  { id: 12, name: 'rooms:update', resource: 'rooms', action: 'update', created_at: '2026-01-01T00:00:00Z' },
];

const USER: UserExtended = {
  id: '10',
  username: 'alice',
  email: 'alice@hotel.test',
  full_name: 'Alice Tan',
  phone: '+60123456789',
  is_active: true,
  two_factor_enabled: true,
  passkey_count: 1,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

const BREAKDOWN: UserAccessBreakdown = {
  user_id: 10,
  username: 'alice',
  is_super_admin: false,
  is_active: true,
  direct_roles: [
    {
      role_id: 2,
      name: 'receptionist',
      display_name: 'Receptionist',
      description: null,
      is_system_role: false,
      priority: 10,
      assigned_at: '2026-01-01T00:00:00Z',
      assigned_by: 1,
      expires_at: null,
      is_expired: false,
    },
  ],
  teams: [
    {
      team_id: 5,
      code: 'fd',
      name: 'Front Desk',
      is_lead: true,
      joined_at: '2026-01-01T00:00:00Z',
      expires_at: null,
      roles: [
        { role_id: 3, name: 'cashier', display_name: 'Cashier', is_system_role: false, priority: 5 },
      ],
    },
  ],
  user_permissions: [
    {
      user_id: 10,
      permission_id: 12,
      permission_name: 'rooms:update',
      resource: 'rooms',
      action: 'update',
      description: null,
      effect: 'allow',
      expires_at: null,
      assigned_at: '2026-01-01T00:00:00Z',
      assigned_by: 1,
      is_expired: false,
    },
  ],
  effective_permissions: [
    {
      permission_id: 10,
      name: 'bookings:read',
      resource: 'bookings',
      action: 'read',
      description: 'Read bookings',
      sources: [
        { source_type: 'role', source_id: 2, source_name: 'receptionist', role_name: null, expires_at: null },
        { source_type: 'team', source_id: 5, source_name: 'Front Desk', role_name: 'cashier', expires_at: null },
      ],
    },
    {
      permission_id: 12,
      name: 'rooms:update',
      resource: 'rooms',
      action: 'update',
      description: null,
      sources: [
        { source_type: 'direct_allow', source_id: 10, source_name: null, role_name: null, expires_at: null },
      ],
    },
  ],
  denied_permissions: [
    {
      permission_id: 11,
      name: 'bookings:void',
      resource: 'bookings',
      action: 'void',
      description: null,
      expires_at: null,
      assigned_at: '2026-01-01T00:00:00Z',
      assigned_by: 1,
    },
  ],
  security_posture: {
    is_locked: false,
    locked_until: null,
    failed_login_attempts: 0,
    two_factor_enabled: true,
    passkey_count: 1,
    password_changed_at: '2026-01-01T00:00:00Z',
    must_change_password: false,
    password_reset_required_at: null,
    last_login_at: '2026-10-10T08:00:00Z',
    active_session_count: 2,
  },
};

describe('UserDetailDrawer', () => {
  beforeEach(() => {
    mocks.breakdown = BREAKDOWN;
    mocks.assignRole.mockReset().mockResolvedValue(undefined);
    mocks.removeRole.mockReset().mockResolvedValue(undefined);
    mocks.replaceRoles.mockReset().mockResolvedValue(undefined);
    mocks.replacePermissions.mockReset().mockResolvedValue([]);
    mocks.resetMfa.mockReset().mockResolvedValue({ success: true, message: 'ok' });
    mocks.forcePasswordReset.mockReset().mockResolvedValue({ success: true, message: 'ok' });
    mocks.refetch.mockReset().mockResolvedValue(undefined);
  });

  afterEach(cleanup);

  it('triggers Reset MFA and Force Password Reset from Overview & Security tab', async () => {
    const onRolesChanged = vi.fn();
    render(
      <UserDetailDrawer
        user={USER}
        roles={ROLES}
        permissions={PERMS}
        onClose={vi.fn()}
        onUserUpdated={vi.fn()}
        onRolesChanged={onRolesChanged}
      />,
    );

    expect(screen.getByText('Access & Security: alice')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Reset MFA' }));
    fireEvent.click(
      await screen.findByRole('button', { name: /Reset MFA for this user/i }),
    );
    await waitFor(() => expect(mocks.resetMfa).toHaveBeenCalledWith('10'));

    fireEvent.click(screen.getByRole('button', { name: 'Force Password Reset' }));
    fireEvent.click(
      await screen.findByRole('button', { name: /Force password reset and revoke active sessions/i }),
    );
    await waitFor(() => expect(mocks.forcePasswordReset).toHaveBeenCalledWith('10'));
  });

  it('inspects effective permissions provenance and saves direct permission overrides', async () => {
    const onRolesChanged = vi.fn();
    render(
      <UserDetailDrawer
        user={USER}
        roles={ROLES}
        permissions={PERMS}
        onClose={vi.fn()}
        onUserUpdated={vi.fn()}
        onRolesChanged={onRolesChanged}
      />,
    );

    // Effective Permissions tab
    fireEvent.click(screen.getByRole('tab', { name: /Effective \(2\)/ }));
    expect(screen.getByText('bookings:read')).toBeTruthy();
    expect(screen.getByText('Role: receptionist')).toBeTruthy();
    expect(screen.getByText('Team: Front Desk (cashier)')).toBeTruthy();
    expect(screen.getByText('Direct allow')).toBeTruthy();
    expect(screen.getByText('Explicitly Denied (1)')).toBeTruthy();
    expect(screen.getByText('bookings:void')).toBeTruthy();

    // Direct Perms tab — switch existing override from allow to deny and save
    fireEvent.click(screen.getByRole('tab', { name: /Direct Perms \(1\)/ }));
    const effectSelect = screen.getByRole('combobox', { name: 'Effect for rooms:update' });
    fireEvent.mouseDown(effectSelect);
    fireEvent.click(await screen.findByRole('option', { name: 'Deny' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save Direct Permissions' }));
    await waitFor(() =>
      expect(mocks.replacePermissions).toHaveBeenCalledWith({
        userId: '10',
        permissions: [{ permission_id: 12, effect: 'deny', expires_at: null }],
      }),
    );
  });

  it('assigns a role with optional expiry in Roles & Teams tab', async () => {
    render(
      <UserDetailDrawer
        user={USER}
        roles={ROLES}
        permissions={PERMS}
        onClose={vi.fn()}
        onUserUpdated={vi.fn()}
        onRolesChanged={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole('tab', { name: 'Roles & Teams' }));
    expect(screen.getByText('Front Desk')).toBeTruthy();

    fireEvent.mouseDown(screen.getAllByRole('combobox')[0]);
    fireEvent.click(await screen.findByRole('option', { name: 'admin' }));
    fireEvent.click(screen.getByRole('button', { name: 'Assign Role' }));

    await waitFor(() =>
      expect(mocks.assignRole).toHaveBeenCalledWith({
        user_id: '10',
        role_id: 1,
        expires_at: null,
      }),
    );
  });
});
