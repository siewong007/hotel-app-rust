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

import { AllotmentsService } from './allotments.service';

const jsonOf = (value: unknown) => ({ json: () => Promise.resolve(value) });

describe('AllotmentsService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  it('calls list, summary, get, create, update, pickup, release, and delete', async () => {
    get.mockReturnValue(jsonOf([]));
    post.mockReturnValue(jsonOf({ id: 5, allotment_code: 'CORP-2026', status: 'active' }));
    patch.mockReturnValue(jsonOf({ id: 5, rooms_blocked: 12 }));
    del.mockReturnValue(jsonOf({ deleted: true }));

    await AllotmentsService.listAllotments({ status: 'active', search: 'Petronas' });
    expect(get).toHaveBeenCalledWith('allotments', {
      searchParams: { status: 'active', search: 'Petronas' },
    });

    await AllotmentsService.getSummary();
    expect(get).toHaveBeenCalledWith('allotments/summary');

    await AllotmentsService.getAllotment(5);
    expect(get).toHaveBeenCalledWith('allotments/5');

    await AllotmentsService.createAllotment({
      name: 'Petronas Summit',
      room_type_id: 2,
      start_date: '2026-12-20',
      end_date: '2026-12-23',
      rooms_blocked: 10,
    });
    expect(post).toHaveBeenCalledWith('allotments', {
      json: {
        name: 'Petronas Summit',
        room_type_id: 2,
        start_date: '2026-12-20',
        end_date: '2026-12-23',
        rooms_blocked: 10,
      },
    });

    await AllotmentsService.updateAllotment(5, { rooms_blocked: 12 });
    expect(patch).toHaveBeenCalledWith('allotments/5', { json: { rooms_blocked: 12 } });

    await AllotmentsService.pickupAllotment(5, { delta: 2 });
    expect(post).toHaveBeenCalledWith('allotments/5/pickup', { json: { delta: 2 } });

    await AllotmentsService.releaseAllotment(5);
    expect(post).toHaveBeenCalledWith('allotments/5/release');

    await AllotmentsService.deleteAllotment(5);
    expect(del).toHaveBeenCalledWith('allotments/5');
  });

  it('surfaces backend error on invalid pickup', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(buildKyHttpError(400, { error: 'Pickup exceeds blocked rooms' })),
    });
    await expect(AllotmentsService.pickupAllotment(5, { delta: 99 })).rejects.toMatchObject({
      statusCode: 400,
      message: 'Pickup exceeds blocked rooms',
    });
  });
});
