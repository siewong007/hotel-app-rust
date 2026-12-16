import { describe, it, expect, vi, beforeEach } from 'vitest';

// Mock the configured ky instance so no real HTTP happens.
const get = vi.fn();
const post = vi.fn();
const put = vi.fn();
const patch = vi.fn();
const del = vi.fn();
vi.mock('./client', async () => {
  const actual = await vi.importActual<typeof import('./client')>('./client');
  return {
    ...actual,
    api: {
      get: (...args: any[]) => get(...args),
      post: (...args: any[]) => post(...args),
      put: (...args: any[]) => put(...args),
      patch: (...args: any[]) => patch(...args),
      delete: (...args: any[]) => del(...args),
    },
  };
});

import { SKIP_API_NOTIFICATION_HEADER } from '../utils/apiNotifications';
import { UsersService } from './users.service';

function mockJsonResponse(payload: unknown) {
  return { json: () => Promise.resolve(payload) };
}

describe('UsersService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    put.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  describe('getUserProfile', () => {
    it('calls GET profile', async () => {
      const profile = { id: 1, username: 'admin', email: 'a@b.com', email_configured: true, is_verified: true, created_at: 'x', updated_at: 'x' };
      get.mockReturnValue(mockJsonResponse(profile));

      const result = await UsersService.getUserProfile();

      expect(get).toHaveBeenCalledWith('profile');
      expect(result).toEqual(profile);
    });
  });

  describe('updateUserProfile', () => {
    it('patches profile with the input as json', async () => {
      const input = { full_name: 'New Name' };
      const updated = { id: 1, username: 'admin', email: 'a@b.com', email_configured: true, is_verified: true, full_name: 'New Name', created_at: 'x', updated_at: 'x' };
      patch.mockReturnValue(mockJsonResponse(updated));

      const result = await UsersService.updateUserProfile(input);

      expect(patch).toHaveBeenCalledWith('profile', { json: input });
      expect(result).toEqual(updated);
    });
  });

  describe('updatePassword', () => {
    it('posts the password payload as json to profile/password', async () => {
      const input = { current_password: 'old', new_password: 'newpass1', totp_code: '123456' };
      post.mockReturnValue(Promise.resolve(undefined));

      await UsersService.updatePassword(input);

      expect(post).toHaveBeenCalledWith('profile/password', {
        json: input,
        headers: { [SKIP_API_NOTIFICATION_HEADER]: 'true' },
      });
    });
  });

  describe('assignRoleToUser', () => {
    it('posts the assignment as json to users/roles', async () => {
      post.mockReturnValue(Promise.resolve(undefined));

      await UsersService.assignRoleToUser({ user_id: '1', role_id: 2 });

      expect(post).toHaveBeenCalledWith('users/roles', { json: { user_id: '1', role_id: 2 } });
    });
  });

  describe('removeRoleFromUser', () => {
    it('calls DELETE users/<userId>/roles/<roleId>', async () => {
      del.mockReturnValue(Promise.resolve(undefined));

      await UsersService.removeRoleFromUser('1', '2');

      expect(del).toHaveBeenCalledWith('users/1/roles/2');
    });
  });

  describe('replaceUserRoles', () => {
    it('puts the role id list as json to users/<userId>/roles', async () => {
      put.mockReturnValue(Promise.resolve(undefined));

      await UsersService.replaceUserRoles('1', { role_ids: [2, 3] });

      expect(put).toHaveBeenCalledWith('users/1/roles', { json: { role_ids: [2, 3] } });
    });
  });

  describe('getAllUsers', () => {
    it('calls GET users', async () => {
      const users = [{ id: '1', username: 'admin', email: 'a@b.com', is_active: true, created_at: 'x', updated_at: 'x' }];
      get.mockReturnValue(mockJsonResponse(users));

      const result = await UsersService.getAllUsers();

      expect(get).toHaveBeenCalledWith('users');
      expect(result).toEqual(users);
    });
  });

  describe('createUser', () => {
    it('posts the user input as json to users', async () => {
      const input = { username: 'newstaff', email: 'staff@example.com', password: 'hunter22' };
      const created = { id: '2', username: 'newstaff', email: 'staff@example.com', is_active: true, created_at: 'x', updated_at: 'x' };
      post.mockReturnValue(mockJsonResponse(created));

      const result = await UsersService.createUser(input);

      expect(post).toHaveBeenCalledWith('users', { json: input });
      expect(result).toEqual(created);
    });
  });

  describe('getUserRolesAndPermissions', () => {
    it('calls GET users/<userId>', async () => {
      const response = { user: { id: '2', username: 'newstaff', email: 'x', is_active: true, created_at: 'x', updated_at: 'x' }, roles: [], permissions: [] };
      get.mockReturnValue(mockJsonResponse(response));

      const result = await UsersService.getUserRolesAndPermissions('2');

      expect(get).toHaveBeenCalledWith('users/2');
      expect(result).toEqual(response);
    });
  });

  describe('updateUser', () => {
    it('patches users/<userId> with the input as json', async () => {
      const input = { full_name: 'Updated Name' };
      const updated = { id: '2', username: 'newstaff', email: 'x', full_name: 'Updated Name', is_active: true, created_at: 'x', updated_at: 'x' };
      patch.mockReturnValue(mockJsonResponse(updated));

      const result = await UsersService.updateUser('2', input);

      expect(patch).toHaveBeenCalledWith('users/2', { json: input });
      expect(result).toEqual(updated);
    });
  });

  describe('deleteUser', () => {
    it('calls DELETE users/<userId>', async () => {
      del.mockReturnValue(Promise.resolve(undefined));

      await UsersService.deleteUser('2');

      expect(del).toHaveBeenCalledWith('users/2');
    });
  });

  describe('staff lifecycle & sessions', () => {
    it('fetches directory via GET users/directory', async () => {
      const resp = { data: [], total: 0, page: 1, page_size: 20, total_pages: 0 };
      get.mockReturnValue(mockJsonResponse(resp));

      const result = await UsersService.getDirectory({ search: 'alice', status: 'active', page: 2 });

      expect(get).toHaveBeenCalledWith('users/directory', {
        searchParams: { search: 'alice', status: 'active', page: 2 },
      });
      expect(result).toEqual(resp);
    });

    it('invites a user via POST users/invite', async () => {
      const inviteResp = {
        user: { id: '9', username: 'alice', email: 'alice@hotel.test', is_active: true, created_at: 'x', updated_at: 'x' },
        invite_url: 'https://app.test/accept-invite?token=abc',
        expires_at: '2026-12-20T00:00:00Z',
        email_queued: true,
      };
      post.mockReturnValue(mockJsonResponse(inviteResp));

      const result = await UsersService.inviteUser({ username: 'alice', email: 'alice@hotel.test', role_ids: [2] });

      expect(post).toHaveBeenCalledWith('users/invite', {
        json: { username: 'alice', email: 'alice@hotel.test', role_ids: [2] },
      });
      expect(result).toEqual(inviteResp);
    });

    it('resends invite via POST users/<id>/resend-invite', async () => {
      const inviteResp = {
        user: { id: '9', username: 'alice', email: 'alice@hotel.test', is_active: true, created_at: 'x', updated_at: 'x' },
        invite_url: 'https://app.test/accept-invite?token=xyz',
        expires_at: '2026-12-20T00:00:00Z',
        email_queued: true,
      };
      post.mockReturnValue(mockJsonResponse(inviteResp));

      await UsersService.resendInvite('9');

      expect(post).toHaveBeenCalledWith('users/9/resend-invite');
    });

    it('suspends, reactivates, and unlocks a user', async () => {
      const user = { id: '9', username: 'alice', email: 'alice@hotel.test', is_active: false, created_at: 'x', updated_at: 'x' };
      post.mockReturnValue(mockJsonResponse(user));

      await UsersService.suspendUser('9');
      expect(post).toHaveBeenCalledWith('users/9/suspend');

      await UsersService.reactivateUser('9');
      expect(post).toHaveBeenCalledWith('users/9/reactivate');

      await UsersService.unlockUser('9');
      expect(post).toHaveBeenCalledWith('users/9/unlock');
    });

    it('lists and revokes user sessions', async () => {
      const sessions = [{ id: 's1', created_at: 'x', last_active_at: 'x', expires_at: 'y', is_current: false }];
      get.mockReturnValue(mockJsonResponse(sessions));
      del.mockReturnValue(Promise.resolve(undefined));

      const result = await UsersService.getUserSessions('9');
      expect(get).toHaveBeenCalledWith('users/9/sessions');
      expect(result).toEqual(sessions);

      await UsersService.revokeUserSession('9', 's1');
      expect(del).toHaveBeenCalledWith('users/9/sessions/s1');

      await UsersService.revokeAllUserSessions('9');
      expect(del).toHaveBeenCalledWith('users/9/sessions');
    });
  });

  describe('Wave B user permissions, access breakdown & bulk ops', () => {
    it('gets and replaces user direct permissions', async () => {
      const perms = [
        {
          id: 1,
          permission_id: 5,
          name: 'bookings:void',
          resource: 'bookings',
          action: 'void',
          description: null,
          effect: 'deny',
          expires_at: null,
          granted_at: 'x',
        },
      ];
      get.mockReturnValue(mockJsonResponse(perms));
      put.mockReturnValue(mockJsonResponse(perms));

      const fetched = await UsersService.getUserPermissions('9');
      expect(get).toHaveBeenCalledWith('users/9/permissions');
      expect(fetched).toEqual(perms);

      const replaced = await UsersService.replaceUserPermissions('9', [
        { permission_id: 5, effect: 'deny', expires_at: null },
      ]);
      expect(put).toHaveBeenCalledWith('users/9/permissions', {
        json: { permissions: [{ permission_id: 5, effect: 'deny', expires_at: null }] },
      });
      expect(replaced).toEqual(perms);
    });

    it('fetches user access breakdown', async () => {
      const breakdown = {
        user_id: 9,
        username: 'alice',
        is_super_admin: false,
        direct_roles: [],
        teams: [],
        user_permissions: [],
        effective_permissions: [],
        denied_permissions: [],
        security_posture: {
          is_active: true,
          is_locked: false,
          locked_until: null,
          failed_login_attempts: 0,
          two_factor_enabled: true,
          passkey_count: 1,
          must_change_password: false,
          last_login_at: null,
          active_session_count: 2,
        },
      };
      get.mockReturnValue(mockJsonResponse(breakdown));

      const result = await UsersService.getUserAccessBreakdown('9');

      expect(get).toHaveBeenCalledWith('users/9/access-breakdown');
      expect(result).toEqual(breakdown);
    });

    it('resets MFA, forces password reset, and runs bulk role/status ops', async () => {
      post.mockReturnValue(mockJsonResponse({ success: true, message: 'ok' }));

      await UsersService.resetMfa('9');
      expect(post).toHaveBeenCalledWith('users/9/reset-mfa');

      await UsersService.forcePasswordReset('9');
      expect(post).toHaveBeenCalledWith('users/9/force-password-reset');

      const bulkResp = { succeeded: [9], failed: [] };
      post.mockReturnValue(mockJsonResponse(bulkResp));

      const rolesRes = await UsersService.bulkRoles({
        user_ids: [9],
        role_ids: [2],
        mode: 'add',
      });
      expect(post).toHaveBeenCalledWith('users/bulk-roles', {
        json: { user_ids: [9], role_ids: [2], mode: 'add' },
      });
      expect(rolesRes).toEqual(bulkResp);

      const statusRes = await UsersService.bulkStatus({
        user_ids: [9],
        action: 'suspend',
      });
      expect(post).toHaveBeenCalledWith('users/bulk-status', {
        json: { user_ids: [9], action: 'suspend' },
      });
      expect(statusRes).toEqual(bulkResp);
    });
  });
});
