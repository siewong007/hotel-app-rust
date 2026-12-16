import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Permission, User } from '../../../../../types';
import type { UserAccessBreakdown } from '../../../../../api/users.service';
import type { PageAccessRow } from './pageAccessModel';

const mocks = vi.hoisted(() => ({
  breakdown: undefined as UserAccessBreakdown | undefined,
}));

vi.mock('../hooks/useRBACQueries', () => ({
  useUserAccessBreakdown: (userId: string | null) => ({
    data: userId ? mocks.breakdown : undefined,
    isLoading: false,
    isError: false,
    error: null,
  }),
}));

import { RouteAccessSimulator } from './RouteAccessSimulator';

const USERS: User[] = [
  { id: '10', username: 'alice', full_name: 'Alice Tan', email: 'alice@hotel.test', is_active: true, created_at: 'x', updated_at: 'x' },
];

const PERMS: Permission[] = [
  { id: 1, name: 'bookings:read', resource: 'bookings', action: 'read', created_at: 'x' },
  { id: 2, name: 'bookings:void', resource: 'bookings', action: 'void', created_at: 'x' },
];

const ROWS: PageAccessRow[] = [
  {
    policy: {
      route_id: 'bookings',
      path: '/bookings',
      nav_label: 'Bookings',
      nav_group: 'operations',
      required_permissions: ['bookings:read'],
      required_roles: [],
      excluded_roles: [],
      nav_permissions: ['bookings:read'],
      nav_roles: [],
      nav_excluded_roles: [],
      is_navigation: true,
    },
    menuRoutes: [],
    group: 'other',
  },
  {
    policy: {
      route_id: 'night_audit',
      path: '/night-audit',
      nav_label: 'Night Audit',
      nav_group: 'finance',
      required_permissions: ['night_audit:read'],
      required_roles: [],
      excluded_roles: [],
      nav_permissions: ['night_audit:read'],
      nav_roles: [],
      nav_excluded_roles: [],
      is_navigation: true,
    },
    menuRoutes: [],
    group: 'finance',
  },
];

describe('RouteAccessSimulator', () => {
  beforeEach(() => {
    mocks.breakdown = {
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
          assigned_at: 'x',
          assigned_by: 1,
          expires_at: null,
          is_expired: false,
        },
      ],
      teams: [],
      user_permissions: [],
      effective_permissions: [
        { permission_id: 1, name: 'bookings:read', resource: 'bookings', action: 'read', description: null, sources: [] },
      ],
      denied_permissions: [
        {
          permission_id: 2,
          name: 'bookings:void',
          resource: 'bookings',
          action: 'void',
          description: null,
          expires_at: null,
          assigned_at: 'x',
          assigned_by: 1,
        },
      ],
      security_posture: {
        is_locked: false,
        locked_until: null,
        failed_login_attempts: 0,
        two_factor_enabled: false,
        passkey_count: 0,
        password_changed_at: null,
        must_change_password: false,
        password_reset_required_at: null,
        last_login_at: null,
        active_session_count: 0,
      },
    };
  });

  afterEach(cleanup);

  it('simulates allowed and denied routes plus specific permission checks', async () => {
    render(
      <RouteAccessSimulator
        users={USERS}
        rows={ROWS}
        permissions={PERMS}
        getPageLabel={(r) => r.policy.nav_label || r.policy.route_id}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Can open' }));
    const comboboxes = await screen.findAllByRole('combobox');
    fireEvent.mouseDown(comboboxes[0]);
    fireEvent.click(await screen.findByRole('option', { name: /alice/ }));

    expect(await screen.findByText(/1 effective permissions · 1 denied/)).toBeTruthy();
    expect(screen.getByText('Bookings')).toBeTruthy();
    expect(screen.getByText('Night Audit')).toBeTruthy();

    fireEvent.mouseDown(comboboxes[1]);
    fireEvent.click(await screen.findByRole('option', { name: 'bookings:void' }));
    expect(await screen.findByText(/alice is EXPLICITLY DENIED "bookings:void"/)).toBeTruthy();
  });
});
