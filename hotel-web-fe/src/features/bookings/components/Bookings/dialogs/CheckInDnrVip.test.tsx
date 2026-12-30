import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { APIError } from '../../../../../api/client';
import { AuthContext, type AuthContextType } from '../../../../../auth/AuthContext';
import type { BookingWithDetails } from '../../../../../types';

const mocks = vi.hoisted(() => ({
  getGuest: vi.fn(),
  getCheckInAdvisory: vi.fn(),
  checkInGuest: vi.fn(),
}));

vi.mock('../../../../../api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../../../api')>();
  return {
    ...actual,
    GuestsService: {
      getGuest: (...args: unknown[]) => mocks.getGuest(...args),
    },
    BookingsService: {
      ...actual.BookingsService,
      getCheckInAdvisory: (...args: unknown[]) => mocks.getCheckInAdvisory(...args),
      checkInGuest: (...args: unknown[]) => mocks.checkInGuest(...args),
    },
  };
});

vi.mock('../../../../hooks/useCurrency', () => ({
  useCurrency: () => ({ format: (n: number) => `RM${Number(n).toFixed(2)}`, symbol: 'RM', currency: 'MYR' }),
}));

import CheckInDialog from './CheckInDialog';

const booking: BookingWithDetails = {
  id: '77',
  booking_number: 'BK-77',
  guest_id: '15',
  guest_name: 'Alex Morgan',
  guest_email: 'alex@example.com',
  guest_phone: '+60123456789',
  room_id: '10',
  room_number: '105',
  room_type: 'Deluxe',
  check_in_date: '2026-12-15',
  check_out_date: '2026-12-17',
  total_amount: '300.00',
  price_per_night: '150.00',
  status: 'confirmed',
  payment_status: 'paid',
  total_paid: '300.00',
  balance_due: '0.00',
};

const makeAuth = (canOverride: boolean): AuthContextType => ({
  user: null,
  accessToken: null,
  isAuthenticated: true,
  isLoading: false,
  shouldPromptPasskey: false,
  permissions: canOverride ? ['bookings:manage'] : ['bookings:update'],
  roles: [],
  routePolicies: [],
  login: vi.fn(),
  loginWithGoogle: vi.fn(),
  applyProfileUpdate: vi.fn(),
  register: vi.fn(),
  logout: vi.fn(),
  hasPermission: (perm: string) => (canOverride ? perm === 'bookings:manage' : perm === 'bookings:update'),
  hasRole: () => false,
  getRoutePolicy: () => undefined,
  registerPasskey: vi.fn(),
  loginWithPasskey: vi.fn(),
  completeTwoFactorWithPasskey: vi.fn(),
  dismissPasskeyPrompt: vi.fn(),
  checkPasskeys: vi.fn(),
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('CheckInDialog DNR & VIP advisory', () => {
  it('shows VIP badge and DNR override reason field for manager and forwards dnr_override_reason', async () => {
    mocks.getGuest.mockResolvedValue({ id: 15, ic_number: 'A1234567', phone: '+60123456789' });
    mocks.getCheckInAdvisory.mockResolvedValue({
      needs_attention: true,
      reason: 'guest_blacklisted',
      message: 'Do Not Rent (DNR) alert',
      prior_total_bookings: 2,
      prior_company_bookings: 0,
      is_blacklisted: true,
      blacklist_reason: 'Unpaid damage bill',
      vip_status: 'Gold',
    });
    mocks.checkInGuest.mockResolvedValue({ id: '77', status: 'checked_in' });

    const onCompleted = vi.fn();
    render(
      <QueryClientProvider client={new QueryClient()}>
        <AuthContext.Provider value={makeAuth(true)}>
          <CheckInDialog
            open
            booking={booking}
            onClose={vi.fn()}
            onError={vi.fn()}
            onCompleted={onCompleted}
          />
        </AuthContext.Provider>
      </QueryClientProvider>,
    );

    await screen.findByText('VIP · Gold');
    expect(screen.getByText(/Unpaid damage bill/)).toBeTruthy();

    const submitBtn = screen.getByRole('button', { name: 'Check-In Now' }) as HTMLButtonElement;
    expect(submitBtn.disabled).toBe(true);

    fireEvent.change(screen.getByLabelText(/Manager Override Reason/i), {
      target: { value: 'Manager cleared balance at desk' },
    });
    expect(submitBtn.disabled).toBe(false);

    fireEvent.click(submitBtn);
    await waitFor(() =>
      expect(mocks.checkInGuest).toHaveBeenCalledWith(
        '77',
        expect.objectContaining({
          dnr_override_reason: 'Manager cleared balance at desk',
        }),
      ),
    );
  });

  it('handles guest_blacklisted API error gracefully when non-manager attempts check-in', async () => {
    mocks.getGuest.mockResolvedValue({ id: 15, ic_number: 'A1234567', phone: '+60123456789' });
    mocks.getCheckInAdvisory.mockResolvedValue({
      needs_attention: false,
      prior_total_bookings: 0,
      prior_company_bookings: 0,
      is_blacklisted: false,
    });
    mocks.checkInGuest.mockRejectedValue(
      new APIError('Guest is blacklisted (Security incident).', 403, {
        code: 'guest_blacklisted',
        error: 'Guest is blacklisted (Security incident).',
      }),
    );

    const onError = vi.fn();
    render(
      <QueryClientProvider client={new QueryClient()}>
        <AuthContext.Provider value={makeAuth(false)}>
          <CheckInDialog
            open
            booking={booking}
            onClose={vi.fn()}
            onError={onError}
            onCompleted={vi.fn()}
          />
        </AuthContext.Provider>
      </QueryClientProvider>,
    );

    await waitFor(() =>
      expect((screen.getByLabelText(/IC \/ Passport Number/i) as HTMLInputElement).value).toBe('A1234567'),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Check-In Now' }));

    await screen.findByText('Guest is blacklisted (Security incident).');
    expect(onError).toHaveBeenCalledWith('Guest is blacklisted (Security incident).');
  });

  it('defaults online tourist check-in payment to Cash for tourism tax instead of rolling it into the OTA tender', async () => {
    mocks.getGuest.mockResolvedValue({ id: 15, ic_number: 'P1234567', phone: '+60123456789' });
    mocks.getCheckInAdvisory.mockResolvedValue(null);
    mocks.checkInGuest.mockResolvedValue({ id: '77', status: 'checked_in' });

    const agodaTouristBooking: BookingWithDetails = {
      ...booking,
      source: 'online',
      payment_method: 'Agoda',
      total_amount: '104.17',
      tourism_tax_amount: '10.00',
      balance_due: '114.17',
      total_paid: '0.00',
      payment_status: 'unpaid',
    };

    render(
      <QueryClientProvider client={new QueryClient()}>
        <AuthContext.Provider value={makeAuth(false)}>
          <CheckInDialog
            open
            booking={agodaTouristBooking}
            onClose={vi.fn()}
            onError={vi.fn()}
            onCompleted={vi.fn()}
          />
        </AuthContext.Provider>
      </QueryClientProvider>,
    );

    const payNowBtn = await screen.findByRole('button', { name: /make payment now/i });
    fireEvent.click(payNowBtn);

    const amountInput = screen.getByLabelText(/amount paid/i) as HTMLInputElement;
    expect(Number(amountInput.value)).toBeCloseTo(10, 2);

    await waitFor(() => {
      const icInput = screen.getByLabelText(/ic|passport/i) as HTMLInputElement;
      expect(icInput.value).toBe('P1234567');
    });

    const waiveDepositBtn = screen.getByRole('button', { name: /waive deposit/i });
    fireEvent.click(waiveDepositBtn);

    const checkInBtn = screen.getByRole('button', { name: 'Check-In Now' });
    fireEvent.click(checkInBtn);

    await waitFor(() => {
      expect(mocks.checkInGuest).toHaveBeenCalledTimes(1);
    });
    const payload = mocks.checkInGuest.mock.calls[0][1];
    expect(payload.payment_record).toEqual(
      expect.objectContaining({
        amount: 10,
        payment_method: 'Cash',
        payment_type: 'booking',
      }),
    );
    expect(payload.booking_update?.payment_method).toBeUndefined();
  });
});
