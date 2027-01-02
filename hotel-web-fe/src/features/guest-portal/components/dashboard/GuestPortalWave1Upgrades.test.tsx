import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  bookings: vi.fn(),
  cancelBooking: vi.fn(),
  cancelBookingGroup: vi.fn(),
  downloadBookingInvoicePdf: vi.fn(),
  updateBookingRequests: vi.fn(),
  submitBookingReview: vi.fn(),
  listServiceRequests: vi.fn(),
  createServiceRequest: vi.fn(),
  listWakeupCalls: vi.fn(),
  createWakeupCall: vi.fn(),
  cancelWakeupCall: vi.fn(),
}));

vi.mock('../../api/guestPortalDashboard.service', () => ({
  GuestPortalDashboardService: {
    bookings: (...args: unknown[]) => mocks.bookings(...args),
    cancelBooking: (...args: unknown[]) => mocks.cancelBooking(...args),
    cancelBookingGroup: (...args: unknown[]) => mocks.cancelBookingGroup(...args),
    downloadBookingInvoicePdf: (...args: unknown[]) => mocks.downloadBookingInvoicePdf(...args),
    updateBookingRequests: (...args: unknown[]) => mocks.updateBookingRequests(...args),
    submitBookingReview: (...args: unknown[]) => mocks.submitBookingReview(...args),
    listServiceRequests: (...args: unknown[]) => mocks.listServiceRequests(...args),
    createServiceRequest: (...args: unknown[]) => mocks.createServiceRequest(...args),
    listWakeupCalls: (...args: unknown[]) => mocks.listWakeupCalls(...args),
    createWakeupCall: (...args: unknown[]) => mocks.createWakeupCall(...args),
    cancelWakeupCall: (...args: unknown[]) => mocks.cancelWakeupCall(...args),
  },
}));

vi.mock('../GuestPaymentPanel', () => ({
  GuestPaymentPanel: () => null,
}));

import { BookingsSection } from './PortalDashboardSections';

const checkedInBooking = {
  id: 21,
  booking_number: 'SI-2021',
  check_in_date: '2026-12-14',
  check_out_date: '2026-12-17',
  status: 'checked_in',
  total_amount: '540.00',
  completed_payment_id: 99,
  can_cancel: false,
};

describe('Guest Portal Wave 1 Upgrades', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((fn) => fn.mockReset());
    mocks.bookings.mockResolvedValue({ items: [checkedInBooking], total: 1 });
    mocks.listServiceRequests.mockResolvedValue([]);
    mocks.listWakeupCalls.mockResolvedValue([]);
  });

  afterEach(cleanup);

  it('supports stay requests editor and invoice PDF download inside BookingDetailsDialog', async () => {
    mocks.downloadBookingInvoicePdf.mockResolvedValue(new Blob(['%PDF-1.4'], { type: 'application/pdf' }));
    mocks.updateBookingRequests.mockResolvedValue({ booking_id: 21 });

    const originalCreateObjectURL = URL.createObjectURL;
    const originalRevokeObjectURL = URL.revokeObjectURL;
    const anchorClickSpy = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
    URL.createObjectURL = vi.fn(() => 'blob:mock-pdf');
    URL.revokeObjectURL = vi.fn();

    try {
      render(<BookingsSection token="guest-tok" />);

      fireEvent.click((await screen.findAllByRole('button', { name: 'View details' }))[0]);
      await screen.findByRole('dialog');

      fireEvent.click(screen.getByRole('button', { name: 'Download Invoice PDF' }));
      await waitFor(() => expect(mocks.downloadBookingInvoicePdf).toHaveBeenCalledWith(21, 'guest-tok'));

      fireEvent.change(screen.getByLabelText('Special Requests'), {
        target: { value: 'Extra feather pillows' },
      });
      fireEvent.click(screen.getByRole('button', { name: 'Save Requests' }));
      await waitFor(() =>
        expect(mocks.updateBookingRequests).toHaveBeenCalledWith(
          21,
          { special_requests: 'Extra feather pillows' },
          'guest-tok',
        ),
      );
    } finally {
      anchorClickSpy.mockRestore();
      URL.createObjectURL = originalCreateObjectURL;
      URL.revokeObjectURL = originalRevokeObjectURL;
    }
  }, 30000);

  it('submits a post-stay review inside BookingDetailsDialog', async () => {
    mocks.submitBookingReview.mockResolvedValue({ id: 1, booking_id: 21 });

    render(<BookingsSection token="guest-tok" />);

    fireEvent.click((await screen.findAllByRole('button', { name: 'View details' }))[0]);
    await screen.findByRole('dialog');

    fireEvent.change(screen.getByLabelText('Headline (optional)'), {
      target: { value: 'Great stay' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Submit Review' }));
    await waitFor(() =>
      expect(mocks.submitBookingReview).toHaveBeenCalledWith(
        21,
        expect.objectContaining({ overall_rating: 5, title: 'Great stay' }),
        'guest-tok',
      ),
    );
    await screen.findByText('Thank you! Your review has been submitted.');
  });

  it('renders Pre-Check-In deep link for pre-arrival stays and creates concierge + wake-up calls', async () => {
    mocks.bookings.mockResolvedValue({
      items: [{ ...checkedInBooking, id: 22, booking_number: 'SI-2022', status: 'confirmed' }],
      total: 1,
    });
    mocks.createServiceRequest.mockResolvedValue({ id: 101 });
    mocks.createWakeupCall.mockResolvedValue({ id: 201 });
    mocks.listWakeupCalls.mockResolvedValue([
      {
        id: 201,
        booking_id: 22,
        scheduled_for: '2026-12-16T07:00:00Z',
        status: 'scheduled',
        notes: 'Airport shuttle',
        created_at: '2026-12-15T00:00:00Z',
        updated_at: '2026-12-15T00:00:00Z',
      },
    ]);
    mocks.cancelWakeupCall.mockResolvedValue({ success: true });

    render(<BookingsSection token="guest-tok" />);

    await screen.findByText('In-Stay Concierge & Wake-Up Calls');
    fireEvent.change(screen.getByLabelText(/Subject/i), {
      target: { value: 'Need 2 extra towels' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send Request' }));
    await waitFor(() =>
      expect(mocks.createServiceRequest).toHaveBeenCalledWith(
        expect.objectContaining({
          booking_id: 22,
          subject: 'Need 2 extra towels',
        }),
        'guest-tok',
      ),
    );

    fireEvent.click(screen.getByRole('tab', { name: /Wake-Up Calls/i }));
    fireEvent.click(screen.getByRole('button', { name: 'Schedule Wake-Up Call' }));
    await waitFor(() => expect(mocks.createWakeupCall).toHaveBeenCalled());

    fireEvent.click(await screen.findByRole('button', { name: 'Cancel wake-up call' }));
    await waitFor(() => expect(mocks.cancelWakeupCall).toHaveBeenCalledWith(201, 'guest-tok'));

    fireEvent.click((await screen.findAllByRole('button', { name: 'View details' }))[0]);
    const preCheckInLink = await screen.findByRole('link', { name: 'Pre-Check-In' });
    expect(preCheckInLink.getAttribute('href')).toBe('/guest-checkin?booking=SI-2022');
  });
});
