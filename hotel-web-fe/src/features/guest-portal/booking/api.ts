import { api } from '../../../api/client';
import { apiUrl } from '../../../desktop/runtimeApi';
import { SKIP_API_NOTIFICATION_HEADER } from '../../../utils/apiNotifications';
import { storage } from '../../../utils/storage';
import { getValidPortalToken } from '../api/portalTokenStore';
import { t } from '../../../i18n';
import type {
  CreateAnonymousBookingRequest,
  CreateGuestBookingRequest,
  GuestBookingConfirmation,
  GuestBookingOffer,
  GuestBookingQuote,
  GuestBookingQuoteRequest,
  GuestBookingSearch,
  GuestBookingVoucherOptions,
  CreateAnonymousGroupBookingRequest,
  CreateGuestGroupBookingRequest,
  GroupBookingConfirmation,
  GroupQuote,
  GroupQuoteRequest,
} from './types';

function authHeaders(token?: string): Record<string, string> {
  const ownerId = storage.getItem<{ id?: string | number }>('user')?.id ?? null;
  const portalToken = token ?? getValidPortalToken(ownerId);
  if (!portalToken) {
    throw new Error(t('api.unauthorized', undefined, 'errors'));
  }
  // Guest surfaces render every failure inline — the shared client's
  // global toast would repeat the same message.
  return {
    Authorization: `Bearer ${portalToken}`,
    [SKIP_API_NOTIFICATION_HEADER]: 'true',
  };
}

export const GuestBookingApi = {
  search(input: GuestBookingSearch, token?: string): Promise<GuestBookingOffer[]> {
    return api
      .get('guest-portal/me/booking-options', {
        headers: authHeaders(token),
        searchParams: Object.fromEntries(
          Object.entries(input).map(([key, value]) => [key, String(value)]),
        ),
      })
      .json<GuestBookingOffer[]>();
  },

  quote(input: GuestBookingQuoteRequest, token?: string): Promise<GuestBookingQuote> {
    return api
      .post('guest-portal/me/booking-quote', {
        headers: authHeaders(token),
        json: input,
      })
      .json<GuestBookingQuote>();
  },

  voucherOptions(
    input: GuestBookingQuoteRequest,
    token?: string,
  ): Promise<GuestBookingVoucherOptions> {
    return api
      .post('guest-portal/me/booking-voucher-options', {
        headers: authHeaders(token),
        json: input,
      })
      .json<GuestBookingVoucherOptions>();
  },

  create(
    input: CreateGuestBookingRequest,
    token?: string,
  ): Promise<GuestBookingConfirmation> {
    return api
      .post('guest-portal/me/bookings', {
        headers: authHeaders(token),
        json: input,
      })
      .json<GuestBookingConfirmation>();
  },
};

/**
 * Booking without an account.
 *
 * These endpoints take no `Authorization` header at all, which is deliberate:
 * the backend's session middleware rejects a bearer token it cannot verify, so
 * sending a stale portal token here would fail the request rather than fall
 * back to anonymous. They are also quoted at list price — vouchers, free-night
 * credits and loyalty need an account, and the request types cannot express
 * them.
 */
export const PublicBookingApi = {
  search(input: GuestBookingSearch): Promise<GuestBookingOffer[]> {
    return api
      .get('booking/offers', {
        // Anonymous booking failures render inline on PortalBookingPage —
        // suppress the shared client's duplicate global toast.
        headers: { [SKIP_API_NOTIFICATION_HEADER]: 'true' },
        searchParams: Object.fromEntries(
          Object.entries(input).map(([key, value]) => [key, String(value)]),
        ),
      })
      .json<GuestBookingOffer[]>();
  },

  quote(input: GuestBookingQuoteRequest): Promise<GuestBookingQuote> {
    return api
      .post('booking/quote', {
        headers: { [SKIP_API_NOTIFICATION_HEADER]: 'true' },
        json: input,
      })
      .json<GuestBookingQuote>();
  },

  create(
    input: CreateAnonymousBookingRequest,
    turnstileToken?: string,
  ): Promise<GuestBookingConfirmation> {
    return api
      .post('booking/reservations', {
        headers: {
          [SKIP_API_NOTIFICATION_HEADER]: 'true',
          ...(turnstileToken ? { 'cf-turnstile-response': turnstileToken } : {}),
        },
        json: input,
      })
      .json<GuestBookingConfirmation>();
  },
};

/** Multi-room carts for a signed-in guest (vouchers and credits allowed). */
export const GroupBookingApi = {
  quote(input: GroupQuoteRequest, token?: string): Promise<GroupQuote> {
    return api
      .post('guest-portal/me/booking-group-quote', { headers: authHeaders(token), json: input })
      .json<GroupQuote>();
  },

  create(input: CreateGuestGroupBookingRequest, token?: string): Promise<GroupBookingConfirmation> {
    return api
      .post('guest-portal/me/booking-groups', { headers: authHeaders(token), json: input })
      .json<GroupBookingConfirmation>();
  },
};

/** Multi-room carts without an account: list prices, no vouchers or credits. */
export const PublicGroupBookingApi = {
  quote(input: GroupQuoteRequest): Promise<GroupQuote> {
    return api
      .post('booking/group-quote', {
        headers: { [SKIP_API_NOTIFICATION_HEADER]: 'true' },
        json: input,
      })
      .json<GroupQuote>();
  },

  create(
    input: CreateAnonymousGroupBookingRequest,
    turnstileToken?: string,
  ): Promise<GroupBookingConfirmation> {
    return api
      .post('booking/group-reservations', {
        headers: {
          [SKIP_API_NOTIFICATION_HEADER]: 'true',
          ...(turnstileToken ? { 'cf-turnstile-response': turnstileToken } : {}),
        },
        json: input,
      })
      .json<GroupBookingConfirmation>();
  },
};

export function guestAvailabilityWebSocketUrl(): string {
  const httpUrl = new URL(apiUrl('guest-portal/me/availability'), window.location.origin);
  httpUrl.protocol = httpUrl.protocol === 'https:' ? 'wss:' : 'ws:';
  return httpUrl.toString();
}
