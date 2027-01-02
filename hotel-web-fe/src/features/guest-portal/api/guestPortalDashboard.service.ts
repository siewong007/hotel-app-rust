import type { GroupPaymentActionResponse } from '../booking/types';
/**
 * Guest portal dashboard API calls (login + `/me/*`).
 *
 * These sit beside `src/api/guestPortal.service.ts` (the pre-check-in verify
 * flow) rather than inside it, because every call here needs the guest's own
 * bearer token attached explicitly — never the staff access token that
 * `src/api/client.ts`'s `beforeRequest` hook injects by default.
 *
 * RISK (documented per spec instead of restructuring client.ts): the shared
 * `api` instance's `afterResponse` hook treats any 401 on a non-`/auth/*` path
 * as a staff-session expiry and fires `auth:unauthorized` (see
 * `src/api/client.ts` lines ~161-183). A 401 from a guest-portal call (e.g. an
 * expired guest token) will also fire that event today. In practice this is
 * harmless for a guest with no staff session (the staff `AuthContext` listener
 * just clears already-empty staff state), but if a staff member is browsing
 * the portal in the same tab as an active staff session, an expired guest
 * token could spuriously log the staff user out. Not fixed here; flagged as a
 * known risk.
 */
import { api } from '../../../api/client';
import type { ConsentAcceptance } from '../../legal/useConsent';
import { SKIP_API_NOTIFICATION_HEADER } from '../../../utils/apiNotifications';
import { getPortalToken } from './portalTokenStore';
import { t } from '../../../i18n';
import type {
  GuestPortalBenefitsResponse,
  GuestPortalBookingSummary,
  GuestPortalCreditsResponse,
  GuestPortalEkycStatus,
  GuestPortalEkycSubmission,
  GuestPortalEkycUploadResult,
  GuestPortalLoginResponse,
  GuestPortalMeResponse,
  GuestPortalMembershipResponse,
  GuestPortalProfileUpdate,
  GuestPortalPagedResponse,
  GuestPortalTransaction,
  GuestPaymentConfig,
  PaymentActionResponse,
  PaypalCreateOrderResponse,
} from '../../../types';
import type {
  GuestBookingRequestsResponse,
  GuestCreateServiceRequestInput,
  GuestCreateWakeupCallInput,
  GuestPortalReviewResponse,
  GuestServiceRequest,
  GuestWakeupCall,
  SubmitGuestReviewRequest,
  UpdateGuestBookingRequestsInput,
} from '../../../types/guestPortal.types';
export type {
  GuestBookingRequestsResponse,
  GuestConciergePriority,
  GuestConciergeRequestType,
  GuestCreateServiceRequestInput,
  GuestCreateWakeupCallInput,
  GuestPortalReviewResponse,
  GuestServiceRequest,
  GuestWakeupCall,
  SubmitGuestReviewRequest,
  UpdateGuestBookingRequestsInput,
} from '../../../types/guestPortal.types';

export interface PortalPageParams {
  page?: number;
  per_page?: number;
  /** Free-text filter. Server-side, because the pages are server-side. */
  search?: string;
}

function authHeaders(token?: string): Record<string, string> {
  const guestToken = token ?? getPortalToken();
  if (!guestToken) {
    throw new Error(t('api.unauthorized', undefined, 'errors'));
  }
  // Guest surfaces render every failure inline — the shared client's
  // global toast would repeat the same message.
  return {
    Authorization: `Bearer ${guestToken}`,
    [SKIP_API_NOTIFICATION_HEADER]: 'true',
  };
}

function withPageParams(params?: PortalPageParams): URLSearchParams | undefined {
  if (!params) return undefined;
  const search = new URLSearchParams();
  if (params.page !== undefined) search.set('page', String(params.page));
  if (params.per_page !== undefined) search.set('per_page', String(params.per_page));
  if (params.search) search.set('search', params.search);
  return search;
}

export class GuestPortalDashboardService {
  static async createSession(): Promise<GuestPortalLoginResponse> {
    // A portal session is needed before any guest page can render. Fail quickly
    // enough to offer recovery controls instead of leaving the experience on an
    // indefinite loading screen when the local backend is unavailable.
    return await api
      .post('guest-portal/session', {
        timeout: 10_000,
        headers: { [SKIP_API_NOTIFICATION_HEADER]: 'true' },
      })
      .json();
  }

  static async logout(token?: string): Promise<void> {
    // `keepalive`: sign-out leaves the page right after, and Safari cancels a
    // page's in-flight requests once a navigation starts.
    await api.post('guest-portal/logout', { headers: authHeaders(token), keepalive: true });
  }

  static async me(token?: string): Promise<GuestPortalMeResponse> {
    return await api
      .get('guest-portal/me', { headers: authHeaders(token) })
      .json();
  }

  /**
   * Saves the guest's own contact details and returns the refreshed `/me`
   * payload, so the caller updates `profile_complete` from the server's verdict
   * rather than guessing it from the fields it just sent.
   */
  static async updateProfile(
    input: GuestPortalProfileUpdate,
    token?: string
  ): Promise<GuestPortalMeResponse> {
    return await api
      .patch('guest-portal/me/profile', { headers: authHeaders(token), json: input })
      .json();
  }

  static async paymentConfig(token?: string): Promise<GuestPaymentConfig> {
    return await api
      .get('guest-portal/payment-config', { headers: authHeaders(token) })
      .json();
  }

  static async bookings(
    params?: PortalPageParams,
    token?: string
  ): Promise<GuestPortalPagedResponse<GuestPortalBookingSummary>> {
    return await api
      .get('guest-portal/me/bookings', {
        headers: authHeaders(token),
        searchParams: withPageParams(params),
      })
      .json();
  }

  static async transactions(
    params?: PortalPageParams,
    token?: string
  ): Promise<GuestPortalPagedResponse<GuestPortalTransaction>> {
    return await api
      .get('guest-portal/me/transactions', {
        headers: authHeaders(token),
        searchParams: withPageParams(params),
      })
      .json();
  }

  /**
   * Cancels an unpaid booking immediately, or files a staff-review request on
   * a paid one. `cancellation_requested` in the response distinguishes the
   * two — a paid booking is never voided by this call.
   */
  static async cancelBooking(
    bookingId: number,
    reason: string,
    token?: string
  ): Promise<{ cancellation_requested?: boolean; message?: string }> {
    return await api
      .post(`guest-portal/me/bookings/${bookingId}/cancel`, {
        headers: authHeaders(token),
        json: { reason: reason.trim() || null },
      })
      .json();
  }

  /**
   * Cancel every room of a multi-room booking at once. Unpaid groups are
   * cancelled; a group with a paid room is filed for staff review per room
   * (`cancellation_requested`).
   */
  static async cancelBookingGroup(
    groupId: number,
    reason: string,
    token?: string
  ): Promise<{
    message?: string;
    booking_ids?: number[];
    cancellation_requested?: boolean;
    conversation_numbers?: string[];
  }> {
    return await api
      .post(`guest-portal/me/booking-groups/${groupId}/cancel`, {
        headers: authHeaders(token),
        json: { reason: reason.trim() || null },
      })
      .json();
  }

  static async membership(token?: string): Promise<GuestPortalMembershipResponse> {
    return await api
      .get('guest-portal/me/membership', { headers: authHeaders(token) })
      .json();
  }

  static async benefits(token?: string): Promise<GuestPortalBenefitsResponse> {
    return await api
      .get('guest-portal/me/benefits', { headers: authHeaders(token) })
      .json();
  }

  static async credits(token?: string): Promise<GuestPortalCreditsResponse> {
    return await api
      .get('guest-portal/me/credits', { headers: authHeaders(token) })
      .json();
  }

  static async submitBankTransfer(
    bookingId: number,
    consents: ConsentAcceptance[],
    token?: string
  ): Promise<PaymentActionResponse> {
    return await api
      .post('guest-portal/me/payments/bank-transfer', {
        headers: authHeaders(token),
        json: { booking_id: bookingId, consents },
      })
      .json();
  }

  /** One bank-transfer claim covering every unpaid room of a booking group. */
  static async submitGroupBankTransfer(
    groupId: number,
    consents: ConsentAcceptance[],
    token?: string
  ): Promise<GroupPaymentActionResponse> {
    return await api
      .post(`guest-portal/me/booking-groups/${groupId}/payments/bank-transfer`, {
        headers: authHeaders(token),
        json: { consents },
      })
      .json();
  }

  /** One PayPal order for every unpaid room of a booking group. */
  static async createGroupPaypalOrder(
    groupId: number,
    consents: ConsentAcceptance[],
    token?: string
  ): Promise<PaypalCreateOrderResponse> {
    return await api
      .post(`guest-portal/me/booking-groups/${groupId}/payments/paypal/create-order`, {
        headers: authHeaders(token),
        json: { consents },
      })
      .json();
  }

  static async captureGroupPaypalOrder(
    groupId: number,
    orderId: string,
    paymentId: number,
    token?: string
  ): Promise<PaymentActionResponse> {
    return await api
      .post(`guest-portal/me/booking-groups/${groupId}/payments/paypal/capture`, {
        headers: authHeaders(token),
        json: { order_id: orderId, payment_id: paymentId },
      })
      .json();
  }

  static async uploadPaymentReceipt(
    paymentId: number,
    file: File,
    token?: string,
  ): Promise<void> {
    const form = new FormData();
    form.append('file', file);
    await api.post(`guest-portal/me/payments/${paymentId}/receipt`, {
      headers: authHeaders(token),
      body: form,
    });
  }

  static async createPaypalOrder(
    bookingId: number,
    consents: ConsentAcceptance[],
    token?: string
  ): Promise<PaypalCreateOrderResponse> {
    return await api
      .post('guest-portal/me/payments/paypal/create-order', {
        headers: authHeaders(token),
        json: { booking_id: bookingId, consents },
      })
      .json();
  }

  static async capturePaypalOrder(
    bookingId: number,
    orderId: string,
    paymentId: number,
    token?: string
  ): Promise<PaymentActionResponse> {
    return await api
      .post('guest-portal/me/payments/paypal/capture', {
        headers: authHeaders(token),
        json: { booking_id: bookingId, order_id: orderId, payment_id: paymentId },
      })
      .json();
  }

  /** The signed-in guest's own eKYC verification status, or `null` if they
   *  have never submitted. */
  static async getEkycStatus(token?: string): Promise<GuestPortalEkycStatus | null> {
    return await api
      .get('guest-portal/me/ekyc', { headers: authHeaders(token) })
      .json();
  }

  static async uploadEkycDocument(
    file: File,
    documentType: string,
    token?: string
  ): Promise<GuestPortalEkycUploadResult> {
    const form = new FormData();
    form.append('file', file);
    form.append('documentType', documentType);
    return await api
      .post('guest-portal/me/ekyc/documents', {
        headers: authHeaders(token),
        body: form,
      })
      .json();
  }

  static async submitEkycVerification(
    payload: GuestPortalEkycSubmission,
    token?: string
  ): Promise<GuestPortalEkycStatus> {
    return await api
      .post('guest-portal/me/ekyc/submit', {
        headers: authHeaders(token),
        json: payload,
      })
      .json();
  }

  static async downloadBookingInvoicePdf(
    bookingId: number,
    token?: string,
  ): Promise<Blob> {
    return await api
      .get(`guest-portal/me/bookings/${bookingId}/invoice.pdf`, {
        headers: authHeaders(token),
      })
      .blob();
  }

  static async updateBookingRequests(
    bookingId: number,
    input: UpdateGuestBookingRequestsInput,
    token?: string,
  ): Promise<GuestBookingRequestsResponse> {
    return await api
      .patch(`guest-portal/me/bookings/${bookingId}/requests`, {
        headers: authHeaders(token),
        json: input,
      })
      .json();
  }

  static async submitBookingReview(
    bookingId: number,
    input: SubmitGuestReviewRequest,
    token?: string,
  ): Promise<GuestPortalReviewResponse> {
    return await api
      .post(`guest-portal/me/bookings/${bookingId}/review`, {
        headers: authHeaders(token),
        json: input,
      })
      .json();
  }

  static async listServiceRequests(
    params?: { booking_id?: number; status?: string },
    token?: string,
  ): Promise<GuestServiceRequest[]> {
    const searchParams: Record<string, string | number> = {};
    if (params?.booking_id !== undefined) searchParams.booking_id = params.booking_id;
    if (params?.status) searchParams.status = params.status;
    return await api
      .get('guest-portal/me/service-requests', {
        headers: authHeaders(token),
        searchParams,
      })
      .json();
  }

  static async createServiceRequest(
    input: GuestCreateServiceRequestInput,
    token?: string,
  ): Promise<GuestServiceRequest> {
    return await api
      .post('guest-portal/me/service-requests', {
        headers: authHeaders(token),
        json: input,
      })
      .json();
  }

  static async listWakeupCalls(
    params?: { booking_id?: number; include_cancelled?: boolean },
    token?: string,
  ): Promise<GuestWakeupCall[]> {
    const searchParams: Record<string, string | number | boolean> = {};
    if (params?.booking_id !== undefined) searchParams.booking_id = params.booking_id;
    if (params?.include_cancelled !== undefined) searchParams.include_cancelled = params.include_cancelled;
    return await api
      .get('guest-portal/me/wakeup-calls', {
        headers: authHeaders(token),
        searchParams,
      })
      .json();
  }

  static async createWakeupCall(
    input: GuestCreateWakeupCallInput,
    token?: string,
  ): Promise<GuestWakeupCall> {
    return await api
      .post('guest-portal/me/wakeup-calls', {
        headers: authHeaders(token),
        json: input,
      })
      .json();
  }

  static async cancelWakeupCall(
    wakeupId: number,
    token?: string,
  ): Promise<{ success?: boolean }> {
    return await api
      .delete(`guest-portal/me/wakeup-calls/${wakeupId}`, {
        headers: authHeaders(token),
      })
      .json();
  }
}
