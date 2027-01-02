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

import { ShiftsService } from './shifts.service';

const jsonOf = (value: unknown) => ({ json: () => Promise.resolve(value) });

describe('ShiftsService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  it('lists and mutates shift handovers cleanly', async () => {
    get.mockReturnValue(jsonOf({ items: [], total: 0, page: 1, page_size: 20 }));
    post.mockReturnValue(jsonOf({ id: 7, title: 'VIP arrival', status: 'open' }));
    patch.mockReturnValue(jsonOf({ id: 7, is_pinned: true }));
    del.mockReturnValue(jsonOf({ success: true }));

    await ShiftsService.listHandovers({ shift_name: 'morning', pinned_only: true });
    expect(get).toHaveBeenCalledWith('shifts/handovers', {
      searchParams: { shift_name: 'morning', pinned_only: 'true' },
    });

    await ShiftsService.createHandover({ shift_name: 'morning', title: 'VIP arrival', body: 'Prepare fruit basket' });
    expect(post).toHaveBeenCalledWith('shifts/handovers', {
      json: { shift_name: 'morning', title: 'VIP arrival', body: 'Prepare fruit basket' },
    });

    await ShiftsService.updateHandover(7, { is_pinned: true });
    expect(patch).toHaveBeenCalledWith('shifts/handovers/7', { json: { is_pinned: true } });

    await ShiftsService.acknowledgeHandover(7);
    expect(post).toHaveBeenCalledWith('shifts/handovers/7/acknowledge');

    await ShiftsService.resolveHandover(7);
    expect(post).toHaveBeenCalledWith('shifts/handovers/7/resolve');

    await ShiftsService.deleteHandover(7);
    expect(del).toHaveBeenCalledWith('shifts/handovers/7');
  });

  it('manages cashier drawer shifts lifecycle', async () => {
    get.mockReturnValue(jsonOf({ shift: null, open_shifts: [] }));
    post.mockReturnValue(jsonOf({ id: 3, status: 'open', drawer_code: 'FRONT_DESK_1' }));

    await ShiftsService.getCurrentCashierShift('FRONT_DESK_1');
    expect(get).toHaveBeenCalledWith('shifts/cashier/current', {
      searchParams: { drawer_code: 'FRONT_DESK_1' },
    });

    await ShiftsService.openCashierShift({ shift_name: 'morning', drawer_code: 'FRONT_DESK_1', opening_float: 200 });
    expect(post).toHaveBeenCalledWith('shifts/cashier/open', {
      json: { shift_name: 'morning', drawer_code: 'FRONT_DESK_1', opening_float: 200 },
    });

    await ShiftsService.closeCashierShift(3, { counted_cash: 450, closing_notes: 'Balanced' });
    expect(post).toHaveBeenCalledWith('shifts/cashier/3/close', {
      json: { counted_cash: 450, closing_notes: 'Balanced' },
    });

    await ShiftsService.verifyCashierShift(3);
    expect(post).toHaveBeenCalledWith('shifts/cashier/3/verify');
  });

  it('maps HTTP errors to APIError', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(buildKyHttpError(409, { error: 'Drawer already has an open shift' })),
    });
    await expect(
      ShiftsService.openCashierShift({ shift_name: 'morning', opening_float: 100 }),
    ).rejects.toMatchObject({
      statusCode: 409,
      message: 'Drawer already has an open shift',
    });
  });
});
