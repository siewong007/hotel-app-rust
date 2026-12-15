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

import { ServicesService } from './services.service';
import { APIError } from './client';

const jsonOf = (value: unknown) => ({ json: () => Promise.resolve(value) });

describe('ServicesService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
    del.mockReset();
  });

  it('forwards defined filter params and omits empty ones on listServices', async () => {
    get.mockReturnValue(jsonOf([]));
    await ServicesService.listServices({
      active_only: true,
      category: 'dining',
      search: '  breakfast ',
      department_code: '',
    });
    expect(get).toHaveBeenCalledWith('services', {
      searchParams: { active_only: 'true', category: 'dining', search: 'breakfast' },
    });
  });

  it('calls create, update, get, and delete endpoints accurately', async () => {
    const sample = { id: 4, name: 'Airport Transfer', category: 'transport', unit_price: '80.00' };
    get.mockReturnValue(jsonOf(sample));
    post.mockReturnValue(jsonOf(sample));
    patch.mockReturnValue(jsonOf(sample));
    del.mockReturnValue(jsonOf({ id: 4, deleted: false, deactivated: true, service: sample }));

    expect(await ServicesService.getService(4)).toEqual(sample);
    expect(get).toHaveBeenCalledWith('services/4');

    await ServicesService.createService({
      name: 'Airport Transfer',
      category: 'transport',
      unit_price: 80,
      is_taxable: true,
      is_guest_selectable: true,
    });
    expect(post).toHaveBeenCalledWith('services', {
      json: {
        name: 'Airport Transfer',
        category: 'transport',
        unit_price: 80,
        is_taxable: true,
        is_guest_selectable: true,
      },
    });

    await ServicesService.updateService(4, { is_active: false });
    expect(patch).toHaveBeenCalledWith('services/4', { json: { is_active: false } });

    const delRes = await ServicesService.deleteService(4);
    expect(del).toHaveBeenCalledWith('services/4');
    expect(delRes.deactivated).toBe(true);
  });

  it('surfaces backend error message via APIError', async () => {
    post.mockReturnValue({
      json: () => Promise.reject(buildKyHttpError(400, { error: 'Service code already exists' })),
    });
    await expect(
      ServicesService.createService({ name: 'Spa', category: 'spa', unit_price: 100 }),
    ).rejects.toMatchObject({
      name: APIError.name,
      statusCode: 400,
      message: 'Service code already exists',
    });
  });
});
