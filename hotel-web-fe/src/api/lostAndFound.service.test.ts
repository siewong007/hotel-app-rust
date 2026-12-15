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

import { LostAndFoundService } from './lostAndFound.service';

const jsonOf = (value: unknown) => ({ json: () => Promise.resolve(value) });

describe('LostAndFoundService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  it('calls list, summary, get, create, update, claim, ship, dispose, delete', async () => {
    get.mockReturnValue(jsonOf({ items: [], total: 0, page: 1, page_size: 20 }));
    post.mockReturnValue(jsonOf({ id: 9, item_code: 'LF-009', status: 'stored' }));
    patch.mockReturnValue(jsonOf({ id: 9, status: 'matched' }));
    del.mockReturnValue(jsonOf({ success: true }));

    await LostAndFoundService.listItems({ status: 'stored', search: 'passport' });
    expect(get).toHaveBeenCalledWith('lost-and-found', {
      searchParams: { status: 'stored', search: 'passport' },
    });

    await LostAndFoundService.getSummary();
    expect(get).toHaveBeenCalledWith('lost-and-found/summary');

    await LostAndFoundService.getItem(9);
    expect(get).toHaveBeenCalledWith('lost-and-found/9');

    await LostAndFoundService.createItem({ title: 'Passport', category: 'documents', found_location: 'Room 201' });
    expect(post).toHaveBeenCalledWith('lost-and-found', {
      json: { title: 'Passport', category: 'documents', found_location: 'Room 201' },
    });

    await LostAndFoundService.updateItem(9, { status: 'matched' });
    expect(patch).toHaveBeenCalledWith('lost-and-found/9', { json: { status: 'matched' } });

    await LostAndFoundService.claimItem(9, { claimed_by_name: 'Ali', claimed_id_number: '900101-10-1234' });
    expect(post).toHaveBeenCalledWith('lost-and-found/9/claim', {
      json: { claimed_by_name: 'Ali', claimed_id_number: '900101-10-1234' },
    });

    await LostAndFoundService.shipItem(9, { shipping_tracking: 'POS12345' });
    expect(post).toHaveBeenCalledWith('lost-and-found/9/ship', { json: { shipping_tracking: 'POS12345' } });

    await LostAndFoundService.disposeItem(9, { disposal_notes: 'Unclaimed >90d' });
    expect(post).toHaveBeenCalledWith('lost-and-found/9/dispose', { json: { disposal_notes: 'Unclaimed >90d' } });

    await LostAndFoundService.deleteItem(9);
    expect(del).toHaveBeenCalledWith('lost-and-found/9');
  });

  it('propagates APIError on failed claim', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(buildKyHttpError(400, { error: 'claimed_by_name is required' })),
    });
    await expect(
      LostAndFoundService.claimItem(9, { claimed_by_name: '' }),
    ).rejects.toMatchObject({
      statusCode: 400,
      message: 'claimed_by_name is required',
    });
  });
});
