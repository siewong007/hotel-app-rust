import { beforeEach, describe, expect, it, vi } from 'vitest';
import { buildKyHttpError } from './testSupport/httpError';

const get = vi.fn();
const post = vi.fn();
const patch = vi.fn();

vi.mock('./client', async () => {
  const actual = await vi.importActual<typeof import('./client')>('./client');
  return {
    ...actual,
    api: {
      get: (...args: unknown[]) => get(...args),
      post: (...args: unknown[]) => post(...args),
      patch: (...args: unknown[]) => patch(...args),
    },
  };
});

import { ConciergeService } from './concierge.service';

const jsonOf = (value: unknown) => ({ json: () => Promise.resolve(value) });

describe('ConciergeService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
  });

  it('handles service requests and summary endpoints', async () => {
    get.mockReturnValue(jsonOf({ items: [], total: 0, page: 1, page_size: 20 }));
    post.mockReturnValue(jsonOf({ id: 1, status: 'pending' }));
    patch.mockReturnValue(jsonOf({ id: 1, status: 'completed' }));

    await ConciergeService.getSummary();
    expect(get).toHaveBeenCalledWith('concierge/summary');

    await ConciergeService.listRequests({ priority: 'urgent', overdue_only: true });
    expect(get).toHaveBeenCalledWith('concierge/requests', {
      searchParams: { priority: 'urgent', overdue_only: 'true' },
    });

    await ConciergeService.createRequest({
      booking_id: 42,
      request_type: 'extra_towels',
      priority: 'high',
      subject: 'Need 2 bath towels',
    });
    expect(post).toHaveBeenCalledWith('concierge/requests', {
      json: {
        booking_id: 42,
        request_type: 'extra_towels',
        priority: 'high',
        subject: 'Need 2 bath towels',
      },
    });

    await ConciergeService.updateRequest(1, { status: 'completed', staff_notes: 'Delivered' });
    expect(patch).toHaveBeenCalledWith('concierge/requests/1', {
      json: { status: 'completed', staff_notes: 'Delivered' },
    });
  });

  it('handles wake-up calls list, create, and update', async () => {
    get.mockReturnValue(jsonOf({ items: [], total: 0, page: 1, page_size: 20 }));
    post.mockReturnValue(jsonOf({ id: 5, status: 'scheduled' }));
    patch.mockReturnValue(jsonOf({ id: 5, status: 'answered' }));

    await ConciergeService.listWakeupCalls({ status: 'scheduled', date: '2026-12-16' });
    expect(get).toHaveBeenCalledWith('concierge/wakeup-calls', {
      searchParams: { status: 'scheduled', date: '2026-12-16' },
    });

    await ConciergeService.createWakeupCall({ booking_id: 42, scheduled_for: '2026-12-17T06:30:00Z' });
    expect(post).toHaveBeenCalledWith('concierge/wakeup-calls', {
      json: { booking_id: 42, scheduled_for: '2026-12-17T06:30:00Z' },
    });

    await ConciergeService.updateWakeupCall(5, { status: 'answered' });
    expect(patch).toHaveBeenCalledWith('concierge/wakeup-calls/5', { json: { status: 'answered' } });
  });

  it('bubbles backend errors cleanly', async () => {
    patch.mockReturnValue({
      json: () => Promise.reject(buildKyHttpError(404, { error: 'Service request not found' })),
    });
    await expect(ConciergeService.updateRequest(999, { status: 'completed' })).rejects.toMatchObject({
      statusCode: 404,
      message: 'Service request not found',
    });
  });
});
