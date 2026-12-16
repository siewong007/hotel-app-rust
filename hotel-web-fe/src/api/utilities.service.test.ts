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

import { UtilitiesService } from './utilities.service';

const jsonOf = (value: unknown) => ({ json: () => Promise.resolve(value) });

describe('UtilitiesService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  it('calls analytics, tariffs, meters, readings with idempotency key, acknowledge, and bills', async () => {
    get.mockReturnValue(jsonOf([]));
    post.mockReturnValue(jsonOf({ id: 10 }));
    patch.mockReturnValue(jsonOf({ id: 10 }));
    del.mockReturnValue(jsonOf({ deleted: true }));

    await UtilitiesService.getAnalytics(6);
    expect(get).toHaveBeenCalledWith('utilities/analytics', { searchParams: { months: '6' } });

    await UtilitiesService.listTariffs({ utility_type: 'electricity', is_active: true });
    expect(get).toHaveBeenCalledWith('utilities/tariffs', {
      searchParams: { utility_type: 'electricity', is_active: 'true' },
    });

    await UtilitiesService.createTariff({
      code: 'TNB-C1',
      name: 'Commercial Peak',
      utility_type: 'electricity',
      unit: 'kWh',
      rate_per_unit: '0.50',
      effective_from: '2026-01-01',
    });
    expect(post).toHaveBeenCalledWith('utilities/tariffs', {
      json: expect.objectContaining({ code: 'TNB-C1', utility_type: 'electricity' }),
    });

    await UtilitiesService.listMeters({ scope: 'room', room_id: 101 });
    expect(get).toHaveBeenCalledWith('utilities/meters', {
      searchParams: { scope: 'room', room_id: '101' },
    });

    await UtilitiesService.recordReading(3, {
      reading_value: '1420.5',
      idempotency_key: 'reading-key-1',
    });
    expect(post).toHaveBeenCalledWith('utilities/meters/3/readings', {
      json: { reading_value: '1420.5', idempotency_key: 'reading-key-1' },
      headers: { 'Idempotency-Key': 'reading-key-1' },
    });

    await UtilitiesService.recordReading(3, { reading_value: '1430.0' });
    const autoCall = post.mock.calls.find((c) => c[0] === 'utilities/meters/3/readings' && c[1].json.reading_value === '1430.0');
    expect(autoCall?.[1].json.idempotency_key).toBeTruthy();
    expect(autoCall?.[1].headers['Idempotency-Key']).toBe(autoCall?.[1].json.idempotency_key);

    await UtilitiesService.acknowledgeReading(9, { notes: 'Verified meter' });
    expect(post).toHaveBeenCalledWith('utilities/readings/9/acknowledge', {
      json: { notes: 'Verified meter' },
    });

    await UtilitiesService.approveBill(14);
    expect(post).toHaveBeenCalledWith('utilities/bills/14/approve');

    await UtilitiesService.payBill(14, { payment_reference: 'TRX-998' });
    expect(post).toHaveBeenCalledWith('utilities/bills/14/pay', {
      json: { payment_reference: 'TRX-998' },
    });

    await UtilitiesService.deleteBill(14);
    expect(del).toHaveBeenCalledWith('utilities/bills/14');
  });

  it('surfaces backend error message on reading failure', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(buildKyHttpError(400, { error: 'reading_value must be non-negative' })),
    });
    await expect(
      UtilitiesService.recordReading(3, { reading_value: '-5', idempotency_key: 'k1' }),
    ).rejects.toMatchObject({
      statusCode: 400,
      message: 'reading_value must be non-negative',
    });
  });
});
