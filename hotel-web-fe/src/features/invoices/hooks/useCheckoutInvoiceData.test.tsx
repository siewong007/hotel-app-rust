import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { BookingWithDetails } from '../../../types';

const mocks = vi.hoisted(() => ({
  getBookingPayments: vi.fn(),
  getAllRooms: vi.fn(),
  getGuest: vi.fn(),
}));

vi.mock('../../../api', () => ({
  GuestsService: { getGuest: (...args: unknown[]) => mocks.getGuest(...args) },
  RoomsService: { getAllRooms: (...args: unknown[]) => mocks.getAllRooms(...args) },
}));

vi.mock('../../../api/invoices.service', () => ({
  InvoicesService: { getBookingPayments: (...args: unknown[]) => mocks.getBookingPayments(...args) },
}));

vi.mock('../../../api/ledger.service', () => ({
  LedgerService: { getLedgerPayments: vi.fn() },
}));

import { useCheckoutInvoiceData } from './useCheckoutInvoiceData';

function makeBooking(id: string): BookingWithDetails {
  return {
    id,
    booking_number: `BK-${id}`,
    folio_number: `F-${id}`,
    guest_id: '7',
    guest_name: 'Guest',
    room_id: '101',
    room_number: '107',
    room_type: 'Deluxe',
    check_in_date: '2026-08-01T00:00:00.000Z',
    check_out_date: '2026-08-02T00:00:00.000Z',
    total_amount: 105,
    price_per_night: 105,
    status: 'checked_in',
    payment_status: 'unpaid',
    balance_due: 105,
    payment_method: 'Master-Card',
    deposit_paid: false,
    deposit_amount: 0,
  } as BookingWithDetails;
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { wrapper, queryClient };
}

afterEach(() => {
  vi.clearAllMocks();
});

describe('useCheckoutInvoiceData race safety', () => {
  it('ignores a delayed payment response after switching to another booking', async () => {
    const first = deferred<Array<Record<string, unknown>>>();
    const second = deferred<Array<Record<string, unknown>>>();
    mocks.getAllRooms.mockResolvedValue([]);
    mocks.getGuest.mockResolvedValue(null);
    mocks.getBookingPayments.mockImplementation((bookingId: string) => (
      bookingId === '42' ? first.promise : second.promise
    ));

    const { wrapper } = createWrapper();
    const bookingA = makeBooking('42');
    const bookingB = makeBooking('43');
    const { result, rerender } = renderHook(
      ({ targetBooking }: { targetBooking: BookingWithDetails }) =>
        useCheckoutInvoiceData(targetBooking, true, null),
      { initialProps: { targetBooking: bookingA }, wrapper },
    );

    await waitFor(() => expect(mocks.getBookingPayments).toHaveBeenCalledWith('42'));

    rerender({ targetBooking: bookingB });
    await waitFor(() => expect(mocks.getBookingPayments).toHaveBeenCalledWith('43'));
    expect(result.current.paymentsLoaded).toBe(false);
    expect(result.current.payments).toEqual([]);

    await act(async () => {
      first.resolve([{ id: 501, payment_status: 'completed', total_amount: 210, payment_method: 'Master-Card', payment_type: 'booking' }]);
      await Promise.resolve();
    });

    expect(result.current.payments).toEqual([]);
    expect(result.current.paymentsLoaded).toBe(false);

    await act(async () => {
      second.resolve([{ id: 601, payment_status: 'completed', total_amount: 105, payment_method: 'Cash', payment_type: 'booking' }]);
      await Promise.resolve();
    });

    await waitFor(() => expect(result.current.paymentsLoaded).toBe(true));
    expect(result.current.payments).toHaveLength(1);
    expect(result.current.payments[0]?.id).toBe(601);
  });

  it('cancels a slow initial fetch so reloadPayments after repayment fetches fresh payments', async () => {
    const slowInitial = deferred<Array<Record<string, unknown>>>();
    const freshAfterPay = deferred<Array<Record<string, unknown>>>();
    let callCount = 0;
    mocks.getAllRooms.mockResolvedValue([]);
    mocks.getGuest.mockResolvedValue(null);
    mocks.getBookingPayments.mockImplementation(() => {
      callCount += 1;
      return callCount === 1 ? slowInitial.promise : freshAfterPay.promise;
    });

    const { wrapper } = createWrapper();
    const booking = makeBooking('42');
    const { result } = renderHook(
      () => useCheckoutInvoiceData(booking, true, null),
      { wrapper },
    );

    await waitFor(() => expect(mocks.getBookingPayments).toHaveBeenCalledTimes(1));

    let reloadPromise!: Promise<void>;
    await act(async () => {
      reloadPromise = result.current.reloadPayments();
      await Promise.resolve();
    });

    await waitFor(() => expect(mocks.getBookingPayments).toHaveBeenCalledTimes(2));

    await act(async () => {
      freshAfterPay.resolve([
        { id: 502, payment_status: 'completed', total_amount: 105, payment_method: 'Master-Card', payment_type: 'booking' },
      ]);
      slowInitial.resolve([]);
      await reloadPromise;
    });

    await waitFor(() => expect(result.current.paymentsLoaded).toBe(true));
    expect(result.current.payments).toHaveLength(1);
    expect(result.current.payments[0]?.id).toBe(502);
  });

  it('sets paymentsLoadError and keeps paymentsLoaded false when fetching payment history fails', async () => {
    mocks.getAllRooms.mockResolvedValue([]);
    mocks.getGuest.mockResolvedValue(null);
    mocks.getBookingPayments.mockRejectedValue(new Error('Network error'));

    const { wrapper } = createWrapper();
    const booking = makeBooking('42');
    const { result } = renderHook(
      () => useCheckoutInvoiceData(booking, true, null),
      { wrapper },
    );

    await waitFor(() => expect(result.current.paymentsLoadError).toBe(true));
    expect(result.current.paymentsLoaded).toBe(false);
    expect(result.current.payments).toEqual([]);
  });

  it('ignores a stale reloadPayments callback captured before switching bookings', async () => {
    const first = deferred<Array<Record<string, unknown>>>();
    const second = deferred<Array<Record<string, unknown>>>();
    mocks.getAllRooms.mockResolvedValue([]);
    mocks.getGuest.mockResolvedValue(null);
    mocks.getBookingPayments.mockImplementation((bookingId: string) => (
      bookingId === '42' ? first.promise : second.promise
    ));

    const { wrapper } = createWrapper();
    const bookingA = makeBooking('42');
    const bookingB = makeBooking('43');
    const { result, rerender } = renderHook(
      ({ targetBooking }: { targetBooking: BookingWithDetails }) =>
        useCheckoutInvoiceData(targetBooking, true, null),
      { initialProps: { targetBooking: bookingA }, wrapper },
    );

    await waitFor(() => expect(mocks.getBookingPayments).toHaveBeenCalledWith('42'));
    const staleReloadA = result.current.reloadPayments;

    rerender({ targetBooking: bookingB });
    await waitFor(() => expect(mocks.getBookingPayments).toHaveBeenCalledWith('43'));

    await act(async () => {
      await staleReloadA();
    });

    await act(async () => {
      second.resolve([{ id: 602, payment_status: 'completed', total_amount: 105, payment_method: 'Cash', payment_type: 'booking' }]);
      await Promise.resolve();
    });

    await waitFor(() => expect(result.current.paymentsLoaded).toBe(true));
    expect(result.current.payments).toHaveLength(1);
    expect(result.current.payments[0]?.id).toBe(602);
  });
});
