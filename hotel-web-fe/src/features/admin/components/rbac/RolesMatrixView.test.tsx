import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Permission } from '../../../../types';
import type { RoleExtended } from '../../../../api/admin.service';
import type { RolePermissionMap } from './types';
import { RolesMatrixView } from './RolesMatrixView';

const ROLES: RoleExtended[] = [
  { id: 1, name: 'admin', display_name: 'Administrator', priority: 100, is_system_role: true, created_at: 'x' },
  { id: 2, name: 'receptionist', display_name: 'Front Desk', priority: 50, created_at: 'x' },
];

const PERMS: Permission[] = [
  { id: 10, name: 'bookings:read', resource: 'bookings', action: 'read', created_at: 'x' },
  { id: 11, name: 'bookings:void', resource: 'bookings', action: 'void', created_at: 'x' },
];

describe('RolesMatrixView', () => {
  afterEach(cleanup);

  it('renders comparison matrix and filters differences-only rows', () => {
    const rolePermissionMap: RolePermissionMap = {
      1: new Set([10, 11]),
      2: new Set([10]),
    };
    const onSelectRole = vi.fn();

    render(
      <RolesMatrixView
        roles={ROLES}
        permissions={PERMS}
        rolePermissionMap={rolePermissionMap}
        onSelectRole={onSelectRole}
      />,
    );

    expect(screen.getByText('bookings:read')).toBeTruthy();
    expect(screen.getByText('bookings:void')).toBeTruthy();

    fireEvent.click(screen.getByRole('switch', { name: 'Differences only' }));
    expect(screen.queryByText('bookings:read')).toBeNull();
    expect(screen.getByText('bookings:void')).toBeTruthy();

    fireEvent.click(screen.getByText('Administrator'));
    expect(onSelectRole).toHaveBeenCalledWith(1);
  });
});
