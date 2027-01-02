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

import { EventsService } from './events.service';

const jsonOf = (value: unknown) => ({ json: () => Promise.resolve(value) });

describe('EventsService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  it('calls venues, summary, events, line-items, tasks, beo, and post-to-ledger endpoints', async () => {
    get.mockReturnValue(jsonOf([]));
    post.mockReturnValue(jsonOf({ id: 12 }));
    patch.mockReturnValue(jsonOf({ id: 12 }));
    del.mockReturnValue(jsonOf({ deleted: true }));

    await EventsService.listVenues({ status: 'active' });
    expect(get).toHaveBeenCalledWith('events/venues', { searchParams: { status: 'active' } });

    await EventsService.createVenue({
      code: 'GRAND-BALL',
      name: 'Grand Ballroom',
      venue_type: 'ballroom',
    });
    expect(post).toHaveBeenCalledWith('events/venues', {
      json: { code: 'GRAND-BALL', name: 'Grand Ballroom', venue_type: 'ballroom' },
    });

    await EventsService.getSummary();
    expect(get).toHaveBeenCalledWith('events/summary');

    await EventsService.listEvents({ venue_id: 2, status: 'confirmed' });
    expect(get).toHaveBeenCalledWith('events', {
      searchParams: { venue_id: '2', status: 'confirmed' },
    });

    await EventsService.createEvent({
      title: 'Annual Gala',
      event_type: 'banquet',
      venue_id: 2,
      start_at: '2026-12-20T18:00:00Z',
      end_at: '2026-12-20T22:00:00Z',
    });
    expect(post).toHaveBeenCalledWith('events', {
      json: expect.objectContaining({ title: 'Annual Gala', venue_id: 2 }),
    });

    await EventsService.createLineItem(12, {
      category: 'catering',
      description: 'Buffet Dinner',
      quantity: 50,
      unit_price: '120.00',
    });
    expect(post).toHaveBeenCalledWith('events/12/line-items', {
      json: expect.objectContaining({ category: 'catering', description: 'Buffet Dinner' }),
    });

    await EventsService.updateTask(12, 4, { status: 'completed' });
    expect(patch).toHaveBeenCalledWith('events/12/tasks/4', {
      json: { status: 'completed' },
    });

    await EventsService.getBeo(12);
    expect(get).toHaveBeenCalledWith('events/12/beo');

    await EventsService.postToLedger(12, { folio_type: 'city_ledger' });
    expect(post).toHaveBeenCalledWith('events/12/post-to-ledger', {
      json: { folio_type: 'city_ledger' },
    });

    await EventsService.deleteEvent(12);
    expect(del).toHaveBeenCalledWith('events/12');
  });

  it('preserves 409 conflict message on overlapping event', async () => {
    post.mockReturnValue({
      json: () =>
        Promise.reject(
          buildKyHttpError(409, {
            error: "Venue time slot overlaps with event 'EVT-1' (Board Meeting)",
          }),
        ),
    });
    await expect(
      EventsService.createEvent({
        title: 'Overlap Test',
        event_type: 'meeting',
        venue_id: 1,
        start_at: '2026-12-20T10:00:00Z',
        end_at: '2026-12-20T12:00:00Z',
      }),
    ).rejects.toMatchObject({
      statusCode: 409,
      message: "Venue time slot overlaps with event 'EVT-1' (Board Meeting)",
    });
  });
});
