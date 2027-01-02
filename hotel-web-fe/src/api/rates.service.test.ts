import { describe, it, expect, vi, beforeEach } from 'vitest';
import { buildKyHttpError } from './testSupport/httpError';

// Mock the configured ky instance so no real HTTP happens.
const get = vi.fn();
const put = vi.fn();
const del = vi.fn();
vi.mock('./client', async () => {
  const actual = await vi.importActual<typeof import('./client')>('./client');
  return {
    ...actual,
    api: {
      get: (...args: any[]) => get(...args),
      put: (...args: any[]) => put(...args),
      delete: (...args: any[]) => del(...args),
    },
  };
});

import { RatesService } from './rates.service';
import { APIError } from './client';

function mockJsonResponse(payload: unknown) {
  return { json: () => Promise.resolve(payload) };
}

/** A ky HTTPError as a real failed request throws it: body parsed onto
 *  `data`, response stream already consumed. See testSupport/httpError.ts. */
function httpErrorWith(status: number, body: unknown) {
  return buildKyHttpError(status, body);
}

describe('RatesService.getRateCodes', () => {
  beforeEach(() => {
    get.mockReset();
  });

  it('GETs rate-codes and returns the unwrapped response', async () => {
    const payload = { rate_codes: [{ id: 1, code: 'RACK' }] };
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RatesService.getRateCodes();

    expect(get).toHaveBeenCalledWith('rate-codes');
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    get.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(500, { error: 'DB down' })),
    });

    await expect(RatesService.getRateCodes()).rejects.toMatchObject({
      message: 'DB down',
      statusCode: 500,
    });
    await expect(RatesService.getRateCodes()).rejects.toBeInstanceOf(APIError);
  });

  it('falls back to a generic message when the error body has none', async () => {
    get.mockReturnValue({ json: () => Promise.reject(httpErrorWith(500, {})) });

    await expect(RatesService.getRateCodes()).rejects.toMatchObject({
      message: 'Something went wrong. Please try again.',
    });
  });

  it('throws a generic APIError on non-HTTP failures', async () => {
    get.mockReturnValue({ json: () => Promise.reject(new Error('network down')) });

    await expect(RatesService.getRateCodes()).rejects.toMatchObject({
      message: 'Something went wrong. Please try again.',
    });
  });
});

describe('RatesService.getMarketCodes', () => {
  beforeEach(() => {
    get.mockReset();
  });

  it('GETs market-codes and returns the unwrapped response', async () => {
    const payload = { market_codes: [{ id: 1, code: 'CORP' }] };
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RatesService.getMarketCodes();

    expect(get).toHaveBeenCalledWith('market-codes');
    expect(result).toEqual(payload);
  });

  it('surfaces backend error messages as an APIError', async () => {
    get.mockReturnValue({
      json: () => Promise.reject(httpErrorWith(400, { error: 'Bad request' })),
    });

    await expect(RatesService.getMarketCodes()).rejects.toMatchObject({
      message: 'Bad request',
      statusCode: 400,
    });
  });

  it('falls back to a generic message when the error body has none', async () => {
    get.mockReturnValue({ json: () => Promise.reject(httpErrorWith(500, {})) });

    await expect(RatesService.getMarketCodes()).rejects.toMatchObject({
      message: 'Something went wrong. Please try again.',
    });
  });

  it('throws a generic APIError on non-HTTP failures', async () => {
    get.mockReturnValue({ json: () => Promise.reject(new Error('network down')) });

    await expect(RatesService.getMarketCodes()).rejects.toMatchObject({
      message: 'Something went wrong. Please try again.',
    });
  });
});

describe('RatesService restrictions', () => {
  beforeEach(() => {
    get.mockReset();
    put.mockReset();
    del.mockReset();
  });

  it('GETs rates/plans/<id>/restrictions with optional date filters', async () => {
    const payload = [{ id: 1, rate_plan_id: 5, restriction_date: '2026-12-25', stop_sell: true }];
    get.mockReturnValue(mockJsonResponse(payload));

    const result = await RatesService.getPlanRestrictions(5, {
      from_date: '2026-12-01',
      to_date: '2026-12-31',
    });

    expect(get).toHaveBeenCalledWith('rates/plans/5/restrictions', expect.anything());
    const searchParams: URLSearchParams = get.mock.calls[0][1].searchParams;
    expect(searchParams.get('from_date')).toBe('2026-12-01');
    expect(searchParams.get('to_date')).toBe('2026-12-31');
    expect(result).toEqual(payload);
  });

  it('PUTs restrictions payload to rates/plans/<id>/restrictions', async () => {
    const restrictions = [{ restriction_date: '2026-12-25', stop_sell: true, min_stay_override: 2 }];
    const saved = [{ id: 1, rate_plan_id: 5, ...restrictions[0] }];
    put.mockReturnValue(mockJsonResponse({ message: 'updated', restrictions: saved }));

    const result = await RatesService.upsertPlanRestrictions(5, restrictions);

    expect(put).toHaveBeenCalledWith('rates/plans/5/restrictions', {
      json: { restrictions },
    });
    expect(result).toEqual(saved);
  });

  it('DELETEs rates/plans/<id>/restrictions/<date>', async () => {
    del.mockResolvedValue(undefined);

    await RatesService.deletePlanRestriction(5, '2026-12-25');

    expect(del).toHaveBeenCalledWith('rates/plans/5/restrictions/2026-12-25');
  });
});
