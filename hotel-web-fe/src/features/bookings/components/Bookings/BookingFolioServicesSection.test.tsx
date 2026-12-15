import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  getBookingServices: vi.fn(),
  getServiceCatalog: vi.fn(),
  addBookingService: vi.fn(),
  voidBookingService: vi.fn(),
}));

vi.mock('../../../../api', () => ({
  BookingsService: {
    getBookingServices: (...args: unknown[]) => mocks.getBookingServices(...args),
    getServiceCatalog: (...args: unknown[]) => mocks.getServiceCatalog(...args),
    addBookingService: (...args: unknown[]) => mocks.addBookingService(...args),
    voidBookingService: (...args: unknown[]) => mocks.voidBookingService(...args),
  },
}));

vi.mock('../../../../hooks/useCurrency', () => ({
  useCurrency: () => ({ format: (n: number) => `RM${Number(n).toFixed(2)}`, symbol: 'RM', currency: 'MYR' }),
}));

import BookingFolioServicesSection from './BookingFolioServicesSection';

const renderSection = () =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <BookingFolioServicesSection bookingId={42} defaultWindow="guest" canEdit />
    </QueryClientProvider>,
  );

describe('BookingFolioServicesSection', () => {
  beforeEach(() => {
    mocks.getBookingServices.mockReset();
    mocks.getServiceCatalog.mockReset();
    mocks.addBookingService.mockReset();
    mocks.voidBookingService.mockReset();
  });

  afterEach(cleanup);

  it('renders booking services with guest vs company folio totals and voids an item', async () => {
    mocks.getBookingServices.mockResolvedValue({
      booking_id: 42,
      items: [
        {
          id: 'svc-item-1',
          booking_id: 42,
          service_id: 3,
          service_name: 'Airport Transfer',
          service_category: 'transport',
          department_code: 'concierge',
          quantity: 1,
          unit_price: '80.00',
          tax_amount: '8.00',
          total_price: '88.00',
          folio_window: 'company',
          service_date: '2026-12-15T10:00:00Z',
          status: 'pending',
          notes: 'Flight MH123',
          created_at: '2026-12-15T10:00:00Z',
        },
      ],
      totals: {
        guest_subtotal: '0.00',
        guest_tax: '0.00',
        company_subtotal: '80.00',
        company_tax: '8.00',
        grand_total: '88.00',
      },
    });
    mocks.voidBookingService.mockResolvedValue({ id: 'svc-item-1', status: 'void' });

    renderSection();

    await screen.findByText(/Airport Transfer/);
    expect(screen.getByText('Company Folio')).toBeTruthy();
    expect(screen.getByText('RM0.00')).toBeTruthy();
    expect(screen.getAllByText('RM88.00').length).toBeGreaterThanOrEqual(2);

    fireEvent.click(screen.getByRole('button', { name: 'Void service charge' }));
    fireEvent.change(screen.getByLabelText(/Void Reason/i), {
      target: { value: 'Duplicate entry' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Void Charge' }));

    await waitFor(() =>
      expect(mocks.voidBookingService).toHaveBeenCalledWith('42', 'svc-item-1', 'Duplicate entry'),
    );
  });

  it('loads active service catalog and posts a new folio charge', async () => {
    mocks.getBookingServices.mockResolvedValue({
      booking_id: 42,
      items: [],
      totals: {
        guest_subtotal: '0.00',
        guest_tax: '0.00',
        company_subtotal: '0.00',
        company_tax: '0.00',
        grand_total: '0.00',
      },
    });
    mocks.getServiceCatalog.mockResolvedValue([
      {
        id: 9,
        name: 'Late Checkout Fee',
        category: 'front_desk',
        department_code: 'rooms',
        unit_price: '50.00',
        tax_rate: '8.00',
        is_taxable: true,
        is_active: true,
        is_guest_selectable: false,
        sort_order: 1,
        created_at: '2026-12-01T00:00:00Z',
        updated_at: '2026-12-01T00:00:00Z',
      },
    ]);
    mocks.addBookingService.mockResolvedValue({ id: 'svc-item-2' });

    renderSection();
    await screen.findByText('No extra services posted to this folio.');

    fireEvent.click(screen.getByRole('button', { name: 'Add Extra' }));
    await waitFor(() => expect(mocks.getServiceCatalog).toHaveBeenCalledWith({ active_only: true }));

    fireEvent.mouseDown(await screen.findByLabelText('Service'));
    fireEvent.click(await screen.findByRole('option', { name: /Late Checkout Fee/ }));
    fireEvent.change(screen.getByLabelText('Qty'), { target: { value: '2' } });
    fireEvent.click(screen.getByRole('button', { name: 'Post Charge' }));

    await waitFor(() =>
      expect(mocks.addBookingService).toHaveBeenCalledWith('42', {
        service_id: 9,
        quantity: 2,
        folio_window: 'guest',
        notes: undefined,
      }),
    );
  });
});
