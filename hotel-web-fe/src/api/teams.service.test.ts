import { beforeEach, describe, expect, it, vi } from 'vitest';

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
      get: (...args: unknown[]) => get(...args),
      post: (...args: unknown[]) => post(...args),
      put: (...args: unknown[]) => put(...args),
      patch: (...args: unknown[]) => patch(...args),
      delete: (...args: unknown[]) => del(...args),
    },
  };
});

import { TeamsService } from './teams.service';

function mockJsonResponse(payload: unknown) {
  return { json: () => Promise.resolve(payload) };
}

describe('TeamsService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    put.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  it('lists active teams by default via GET teams', async () => {
    const teams = [{ id: 1, code: 'front_desk', name: 'Front Desk', is_active: true, member_count: 3, role_count: 2 }];
    get.mockReturnValue(mockJsonResponse(teams));

    const result = await TeamsService.listTeams();

    expect(get).toHaveBeenCalledWith('teams', undefined);
    expect(result).toEqual(teams);
  });

  it('passes include_inactive=true when requested', async () => {
    get.mockReturnValue(mockJsonResponse([]));

    await TeamsService.listTeams(true);

    expect(get).toHaveBeenCalledWith('teams', { searchParams: { include_inactive: 'true' } });
  });

  it('fetches team detail via GET teams/<id>', async () => {
    const detail = {
      team: { id: 1, code: 'front_desk', name: 'Front Desk', is_active: true, created_at: 'x', updated_at: 'x' },
      members: [],
      roles: [],
    };
    get.mockReturnValue(mockJsonResponse(detail));

    const result = await TeamsService.getTeam(1);

    expect(get).toHaveBeenCalledWith('teams/1');
    expect(result).toEqual(detail);
  });

  it('creates a team via POST teams', async () => {
    const input = { code: 'hk', name: 'Housekeeping', description: 'Room care' };
    const created = { id: 2, ...input, is_active: true, created_at: 'x', updated_at: 'x' };
    post.mockReturnValue(mockJsonResponse(created));

    const result = await TeamsService.createTeam(input);

    expect(post).toHaveBeenCalledWith('teams', { json: input });
    expect(result).toEqual(created);
  });

  it('updates a team via PATCH teams/<id>', async () => {
    const input = { name: 'Front Office', is_active: false };
    const updated = { id: 1, code: 'front_desk', name: 'Front Office', is_active: false, created_at: 'x', updated_at: 'x' };
    patch.mockReturnValue(mockJsonResponse(updated));

    const result = await TeamsService.updateTeam(1, input);

    expect(patch).toHaveBeenCalledWith('teams/1', { json: input });
    expect(result).toEqual(updated);
  });

  it('deletes a team via DELETE teams/<id>', async () => {
    del.mockReturnValue(mockJsonResponse({ success: true }));

    const result = await TeamsService.deleteTeam(1);

    expect(del).toHaveBeenCalledWith('teams/1');
    expect(result).toEqual({ success: true });
  });

  it('adds a team member via POST teams/<id>/members', async () => {
    const memberInput = { user_id: 7, is_lead: true };
    post.mockReturnValue(mockJsonResponse({ success: true }));

    const result = await TeamsService.addMember(1, memberInput);

    expect(post).toHaveBeenCalledWith('teams/1/members', { json: memberInput });
    expect(result).toEqual({ success: true });
  });

  it('removes a team member via DELETE teams/<id>/members/<userId>', async () => {
    del.mockReturnValue(mockJsonResponse({ success: true }));

    const result = await TeamsService.removeMember(1, 7);

    expect(del).toHaveBeenCalledWith('teams/1/members/7');
    expect(result).toEqual({ success: true });
  });

  it('replaces team roles via PUT teams/<id>/roles', async () => {
    put.mockReturnValue(mockJsonResponse({ success: true, role_count: 1 }));

    const result = await TeamsService.replaceTeamRoles(1, { role_ids: [3] });

    expect(put).toHaveBeenCalledWith('teams/1/roles', { json: { role_ids: [3] } });
    expect(result).toEqual({ success: true, role_count: 1 });
  });

  it('performs bulk member add/remove via POST teams/<id>/members/bulk', async () => {
    const bulkResult = { action: 'add', succeeded: [7, 8], failed: [] };
    post.mockReturnValue(mockJsonResponse(bulkResult));

    const result = await TeamsService.bulkMembers(1, {
      action: 'add',
      user_ids: [7, 8],
      is_lead: false,
    });

    expect(post).toHaveBeenCalledWith('teams/1/members/bulk', {
      json: { action: 'add', user_ids: [7, 8], is_lead: false },
    });
    expect(result).toEqual(bulkResult);
  });
});
