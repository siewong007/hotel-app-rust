import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RouteAccessPolicy } from '../../../types';

const auth = vi.hoisted(() => ({
  isAuthenticated: true,
  isLoading: false,
  permissions: [] as string[],
  roles: [] as string[],
  routePolicies: new Map<string, RouteAccessPolicy>(),
}));

vi.mock('../../../auth/AuthContext', () => ({
  useAuth: () => ({
    isAuthenticated: auth.isAuthenticated,
    isLoading: auth.isLoading,
    hasPermission: (perm: string) => auth.permissions.includes(perm),
    hasRole: (role: string) => auth.roles.includes(role),
    getRoutePolicy: (id: string) => auth.routePolicies.get(id),
  }),
}));

vi.mock('../../../router', () => ({
  Navigate: ({ to }: { to: string }) => <div>navigate:{to}</div>,
  useLocation: () => ({ pathname: '/bookings/123', search: '' }),
}));

import { ProtectedRoute } from './ProtectedRoute';

afterEach(() => {
  cleanup();
  auth.isAuthenticated = true;
  auth.isLoading = false;
  auth.permissions = [];
  auth.roles = [];
  auth.routePolicies.clear();
});

describe('ProtectedRoute requiresPolicy fail-closed & follow-ups fallback', () => {
  beforeEach(() => {
    auth.isAuthenticated = true;
    auth.isLoading = false;
  });

  it('redirects to /403 when requiresPolicy is set and policy is absent', () => {
    render(
      <ProtectedRoute routeId="bookings" requiresPolicy>
        <div>booking detail</div>
      </ProtectedRoute>,
    );

    expect(screen.queryByText('booking detail')).toBeNull();
    expect(screen.getByText('navigate:/403')).toBeTruthy();
  });

  it('falls back to guest-relations policy or guests:read for guest-relations-follow-ups', () => {
    auth.permissions = ['guests:read'];
    render(
      <ProtectedRoute routeId="guest-relations-follow-ups" requiresPolicy>
        <div>follow ups queue</div>
      </ProtectedRoute>,
    );
    expect(screen.getByText('follow ups queue')).toBeTruthy();

    cleanup();
    auth.permissions = [];
    render(
      <ProtectedRoute routeId="guest-relations-follow-ups" requiresPolicy>
        <div>follow ups queue</div>
      </ProtectedRoute>,
    );
    expect(screen.getByText('navigate:/403')).toBeTruthy();
  });
});
