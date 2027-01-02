import { beforeEach, describe, expect, it, vi } from 'vitest';
import { buildKyHttpError } from './testSupport/httpError';

const get = vi.fn();
const post = vi.fn();
const patch = vi.fn();
const del = vi.fn();

vi.mock('./client', async () => {
  const actual = await vi.importActual<typeof import('./client')>('./client');
  return {
    ...actual,
    api: {
      get: (...args: unknown[]) => get(...args),
      post: (...args: unknown[]) => post(...args),
      patch: (...args: unknown[]) => patch(...args),
      delete: (...args: unknown[]) => del(...args),
    },
  };
});

import { WaitlistService } from './waitlist.service';

const jsonOf = (value: unknown) => ({ json: () => Promise.resolve(value) });

describe('WaitlistService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  it('calls list, matches, get, create, update, notify, convert, and delete', async () => {
    get.mockReturnValue(jsonOf([]));
    post.mockReturnValue(jsonOf({ id: 2, status: 'notified' }));
    patch.mockReturnValue(jsonOf({ id: 2, status: 'cancelled' }));
    del.mockReturnValue(jsonOf({ deleted: true }));

    await WaitlistService.listEntries({ status: 'waiting', room_type_id: 3 });
    expect(get).toHaveBeenCalledWith('waitlist', {
      searchParams: { status: 'waiting', room_type_id: '3' },
    });

    await WaitlistService.getMatches();
    expect(get).toHaveBeenCalledWith('waitlist/matches');

    await WaitlistService.getEntry(2);
    expect(get).toHaveBeenCalledWith('waitlist/2');

    await WaitlistService.createEntry({
      guest_name: 'Siti Nur',
      room_type_id: 3,
      check_in_date: '2026-12-20',
      check_out_date: '2026-12-22',
    });
    expect(post).toHaveBeenCalledWith('waitlist', {
      json: {
        guest_name: 'Siti Nur',
        room_type_id: 3,
        check_in_date: '2026-12-20',
        check_out_date: '2026-12-22',
      },
    });

    await WaitlistService.notifyEntry(2, { notes: 'Room 302 opened' });
    expect(post).toHaveBeenCalledWith('waitlist/2/notify', { json: { notes: 'Room 302 opened' } });

    await WaitlistService.convertEntry(2, { converted_booking_id: 101 });
    expect(post).toHaveBeenCalledWith('waitlist/2/convert', { json: { converted_booking_id: 101 } });

    await WaitlistService.updateEntry(2, { status: 'cancelled' });
    expect(patch).toHaveBeenCalledWith('waitlist/2', { json: { status: 'cancelled' } });

    await WaitlistService.deleteEntry(2);
    expect(del).toHaveBeenCalledWith('waitlist/2');
  });

  it('surfaces APIError when notify fails', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(buildKyHttpError(400, { error: 'Cannot notify waitlist entry in converted status' })),
    });
    await expect(WaitlistService.notifyEntry(2)).rejects.toMatchObject({
      statusCode: 400,
      message: 'Cannot notify waitlist entry in converted status',
    });
  });
});
