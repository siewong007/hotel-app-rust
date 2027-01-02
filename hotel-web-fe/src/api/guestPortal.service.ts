import type { GroupPaymentActionResponse } from '../features/guest-portal/booking/types';
import { api } from './client';
import type { ConsentAcceptance } from '../features/legal/useConsent';
import { SKIP_API_NOTIFICATION_HEADER } from '../utils/apiNotifications';
import {
  Booking,
  Guest,
  GuestEkycStatusSummary,
  GuestPaymentConfig,
  GuestPortalAutoCheckinResponse,
  GuestPortalClaimAccountRequest,
  GuestPortalClaimAccountResponse,
  PaymentActionResponse,
  PaypalCreateOrderResponse,
  PreCheckInUpdateRequest,
} from '../types';

export interface PublicGuestEvent {
  event_code: string;
  title: string;
  event_type: string;
  venue_name: string;
  venue_location?: string | null;
  start_at: string;
  end_at: string;
  dress_code?: string | null;
  public_description?: string | null;
}

/** Booking-scoped access token. Sent as a header so it never appears in the
 *  request URL (access logs, browser history, Referer). Distinct from the
 *  guest-portal session `Authorization` bearer. */
export const BOOKING_ACCESS_TOKEN_HEADER = 'X-Booking-Access-Token';

function bookingTokenHeaders(token: string): Record<string, string> {
  // Guest surfaces render every failure inline — the shared client's
  // global toast would repeat the same message.
  return {
    [BOOKING_ACCESS_TOKEN_HEADER]: token,
    [SKIP_API_NOTIFICATION_HEADER]: 'true',
  };
}

export class GuestPortalService {
  static async verify(
    request: {
      booking_number: string;
      name: string;
      email?: string;
    },
    turnstileToken?: string | null,
  ): Promise<{ token: string; expires_at: string; booking_id: string }> {
    const trimmedEmail = request.email?.trim();
    const json = {
      booking_number: request.booking_number,
      name: request.name,
      ...(trimmedEmail ? { email: trimmedEmail } : {}),
    };
    const headers: Record<string, string> = {
      [SKIP_API_NOTIFICATION_HEADER]: 'true',
      ...(turnstileToken ? { 'cf-turnstile-response': turnstileToken } : {}),
    };
    return await api
      .post('guest-portal/verify', {
        json,
        headers,
      })
      .json();
  }

  static async getBooking(token: string): Promise<{
    booking: Booking;
    guest: Guest;
    ekyc_summary?: GuestEkycStatusSummary | null;
    receipt_request_payment_id?: number | null;
    receipt_request_message?: string | null;
    receipt_uploaded?: boolean;
    /** The booking's guest already has a portal login (password or Google). */
    has_account?: boolean;
  }> {
    return await api.get('guest-portal/booking', { headers: bookingTokenHeaders(token) }).json();
  }

  static async submitPreCheckin(
    token: string,
    request: PreCheckInUpdateRequest
  ): Promise<{ booking: Booking; guest: Guest }> {
    return await api
      .post('guest-portal/pre-checkin', { json: request, headers: bookingTokenHeaders(token) })
      .json();
  }

  /**
   * Create a portal login for the guest this booking token authenticates.
   *
   * Not `/auth/register`: that always inserts a new guest profile and rejects
   * a name that already exists, which is every guest who has booked. The
   * account this mints is bound to the booking's own guest, which is what
   * makes identity verification (and later, self check-in) reachable.
   */
  static async claimAccount(
    token: string,
    request: GuestPortalClaimAccountRequest,
    turnstileToken?: string
  ): Promise<GuestPortalClaimAccountResponse> {
    return await api
      .post('guest-portal/claim-account', {
        json: request,
        headers: {
          ...bookingTokenHeaders(token),
          ...(turnstileToken ? { 'cf-turnstile-response': turnstileToken } : {}),
        },
      })
      .json();
  }

  /**
   * Check the guest in without the front desk.
   *
   * The backend re-checks every gate itself (approved eKYC with self check-in
   * enabled, a confirmed booking, the arrival date reached, a room that is
   * ready), so a stale `can_auto_checkin` on the client cannot check anyone in
   * — a refusal comes back as a 400 naming the reason.
   */
  static async autoCheckin(token: string): Promise<GuestPortalAutoCheckinResponse> {
    return await api
      .post('guest-portal/auto-checkin', { headers: bookingTokenHeaders(token) })
      .json();
  }

  /**
   * Payment configuration (bank details + PayPal client id, when enabled).
   * Requires the booking-scoped access token — bank account numbers are not
   * a public scrape target.
   */
  static async paymentConfig(token: string): Promise<GuestPaymentConfig> {
    return await api
      .get('guest-portal/payment-config', { headers: bookingTokenHeaders(token) })
      .json();
  }

  /**
   * Unauthenticated pre-arrival token flow: the booking token travels in
   * `X-Booking-Access-Token`, never in the URL. `consents` carries the
   * payment-terms agreement the panel collected — the API refuses the call
   * without it.
   */
  static async submitBankTransfer(
    token: string,
    consents: ConsentAcceptance[]
  ): Promise<PaymentActionResponse> {
    return await api
      .post('guest-portal/booking/payments/bank-transfer', {
        headers: bookingTokenHeaders(token),
        json: { consents },
      })
      .json();
  }

  /** Any room's booking token pays for its whole group in one claim. */
  static async submitGroupBankTransfer(
    token: string,
    consents: ConsentAcceptance[]
  ): Promise<GroupPaymentActionResponse> {
    return await api
      .post('guest-portal/booking/group-payments/bank-transfer', {
        headers: bookingTokenHeaders(token),
        json: { consents },
      })
      .json();
  }

  /** One PayPal order for every unpaid room of the token booking's group. */
  static async createGroupPaypalOrder(
    token: string,
    consents: ConsentAcceptance[]
  ): Promise<PaypalCreateOrderResponse> {
    return await api
      .post('guest-portal/booking/group-payments/paypal/create-order', {
        headers: bookingTokenHeaders(token),
        json: { consents },
      })
      .json();
  }

  static async captureGroupPaypalOrder(
    token: string,
    orderId: string,
    paymentId: number
  ): Promise<PaymentActionResponse> {
    return await api
      .post('guest-portal/booking/group-payments/paypal/capture', {
        json: { order_id: orderId, payment_id: paymentId },
        headers: bookingTokenHeaders(token),
      })
      .json();
  }

  static async uploadPaymentReceipt(token: string, paymentId: number, file: File): Promise<void> {
    const form = new FormData();
    form.append('file', file);
    await api.post(`guest-portal/booking/payments/${paymentId}/receipt`, {
      body: form,
      headers: bookingTokenHeaders(token),
    });
  }

  static async createPaypalOrder(
    token: string,
    consents: ConsentAcceptance[]
  ): Promise<PaypalCreateOrderResponse> {
    return await api
      .post('guest-portal/booking/payments/paypal/create-order', {
        headers: bookingTokenHeaders(token),
        json: { consents },
      })
      .json();
  }

  static async capturePaypalOrder(
    token: string,
    orderId: string,
    paymentId: number
  ): Promise<PaymentActionResponse> {
    return await api
      .post('guest-portal/booking/payments/paypal/capture', {
        json: { order_id: orderId, payment_id: paymentId },
        headers: bookingTokenHeaders(token),
      })
      .json();
  }

  static async getPublicEvents(): Promise<PublicGuestEvent[]> {
    return await api
      .get('guest-portal/events', {
        headers: { [SKIP_API_NOTIFICATION_HEADER]: 'true' },
      })
      .json<PublicGuestEvent[]>();
  }
}
