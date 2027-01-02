import { beforeEach, describe, expect, it, vi } from 'vitest';

const get = vi.fn();
const post = vi.fn();
const patch = vi.fn();
const del = vi.fn();

vi.mock('../../api/client', () => ({
  api: {
    get: (...args: unknown[]) => get(...args),
    post: (...args: unknown[]) => post(...args),
    patch: (...args: unknown[]) => patch(...args),
    delete: (...args: unknown[]) => del(...args),
  },
}));

import { IcalApi } from './api';

function jsonResponse<T>(value: T) {
  return { json: vi.fn().mockResolvedValue(value) };
}

describe('IcalApi', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  it('lists iCal feeds with optional query filters', async () => {
    get.mockReturnValue(jsonResponse([]));

    await IcalApi.listFeeds({ direction: 'import', room_id: 12, is_active: true });

    expect(get).toHaveBeenCalledWith('ical/feeds', { searchParams: expect.any(URLSearchParams) });
    const params = get.mock.calls[0][1].searchParams as URLSearchParams;
    expect(Object.fromEntries(params)).toEqual({
      direction: 'import',
      room_id: '12',
      is_active: 'true',
    });
  });

  it('creates, updates, syncs, lists events, lists conflicts, and deletes feeds', async () => {
    post.mockReturnValue(jsonResponse({ id: 1, export_url: '/api/ical/export/tok' }));
    patch.mockReturnValue(jsonResponse({ id: 1, is_active: false }));
    get.mockReturnValue(jsonResponse([]));
    del.mockReturnValue(jsonResponse({ deleted: true }));

    await IcalApi.createFeed({ name: 'Airbnb Export', direction: 'export', room_id: 4 });
    expect(post).toHaveBeenNthCalledWith(1, 'ical/feeds', {
      json: { name: 'Airbnb Export', direction: 'export', room_id: 4 },
    });

    await IcalApi.updateFeed(1, { is_active: false });
    expect(patch).toHaveBeenCalledWith('ical/feeds/1', { json: { is_active: false } });

    await IcalApi.syncFeed(1);
    expect(post).toHaveBeenNthCalledWith(2, 'ical/feeds/1/sync');

    await IcalApi.listFeedEvents(1);
    expect(get).toHaveBeenNthCalledWith(1, 'ical/feeds/1/events');

    await IcalApi.listConflicts();
    expect(get).toHaveBeenNthCalledWith(2, 'ical/conflicts');

    await IcalApi.deleteFeed(1);
    expect(del).toHaveBeenCalledWith('ical/feeds/1');
  });
});
