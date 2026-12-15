// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { expectNoAxeViolations } from '../../../test/axe';
import { renderPage } from '../../../test/renderPage';

const mocks = vi.hoisted(() => ({
  listServices: vi.fn(),
  createService: vi.fn(),
  updateService: vi.fn(),
  deleteService: vi.fn(),
}));

vi.mock('../../../api/services.service', () => ({
  ServicesService: {
    listServices: mocks.listServices,
    createService: mocks.createService,
    updateService: mocks.updateService,
    deleteService: mocks.deleteService,
  },
}));

import ServicesPage from './ServicesPage';

const SAMPLE = [
  {
    id: 1,
    code: 'BFAST',
    name: 'Buffet Breakfast',
    category: 'dining',
    department_code: 'fb',
    description: 'Daily morning buffet',
    unit_price: '45.00',
    unit_type: 'person',
    tax_rate: '6.00',
    is_taxable: true,
    is_active: true,
    is_guest_selectable: true,
    sort_order: 10,
    image_url: null,
    created_at: '2026-12-01T00:00:00Z',
    updated_at: '2026-12-01T00:00:00Z',
  },
];

describe('ServicesPage', () => {
  beforeEach(() => {
    mocks.listServices.mockResolvedValue(SAMPLE);
    mocks.createService.mockResolvedValue({ ...SAMPLE[0], id: 2, name: 'Late Checkout' });
    mocks.updateService.mockResolvedValue({ ...SAMPLE[0], is_active: false });
    mocks.deleteService.mockResolvedValue({ id: 1, deleted: false, deactivated: true, service: SAMPLE[0] });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders services catalog and passes axe scan', async () => {
    const { container } = renderPage(<ServicesPage />);
    expect(await screen.findByText('Buffet Breakfast')).toBeTruthy();
    expect(screen.getByText('BFAST')).toBeTruthy();
    await expectNoAxeViolations(container);
  });

  it('creates a new service through the modal', async () => {
    renderPage(<ServicesPage />);
    await screen.findByText('Buffet Breakfast');

    fireEvent.click(screen.getByRole('button', { name: 'Add service' }));
    fireEvent.change(screen.getByLabelText(/Service name/i), { target: { value: 'Late Checkout' } });
    fireEvent.change(screen.getByLabelText(/Unit price/i), { target: { value: '80' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(mocks.createService).toHaveBeenCalledWith(
        expect.objectContaining({ name: 'Late Checkout', unit_price: '80.00' }),
      );
    });
  });

  it('hides management actions for read-only staff', async () => {
    renderPage(<ServicesPage />, { auth: { permissions: ['bookings:read'] } });
    await screen.findByText('Buffet Breakfast');
    expect(screen.queryByRole('button', { name: 'Add service' })).toBeNull();
  });
});
