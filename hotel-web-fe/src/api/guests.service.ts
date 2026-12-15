import { HTTPError } from 'ky';
import { api, APIError, readErrorData, toApiError } from './client';
import { Guest, GuestCreateRequest, GuestListSegment, GuestProfile, GuestTourismConversionResponse, GuestType, LinkGuestInput, TourismType } from '../types';
import { withRetry } from '../utils/retry';
import { getPaginationState, toPaginationSearchParams } from '../utils/pagination';
import { grpcEnabled } from './grpc/flags';
import * as grpcGuests from './grpc/guests';
import { t } from '../i18n';

const notifyUnauthorized = () => {
  if (typeof window === 'undefined') return;
  window.dispatchEvent(new CustomEvent('auth:unauthorized'));
};

const toGuestApiError = async (error: unknown, fallback: string): Promise<APIError> => {
  // 401 gets a dedicated session-expired message + logout notification;
  // everything else (including already-wrapped APIErrors, which toApiError
  // passes through) uses the shared mapper.
  if (error instanceof HTTPError && error.response.status === 401) {
    notifyUnauthorized();
    return new APIError(t('errors.sessionExpired', undefined, 'auth'), error.response.status, readErrorData(error));
  }

  return toApiError(error, fallback);
};

// Matches the bookings service: two page fetches in flight against a
// five-connection backend pool.
const GUEST_PAGE_CONCURRENCY = 2;

export class GuestsService {
  static async getAllGuests(params?: { search?: string }): Promise<Guest[]> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.getAllGuests(params);
      }
      const pageSize = 500;
      const baseParams: Record<string, any> = toPaginationSearchParams({ page: 1, pageSize });
      if (params?.search) baseParams.search = params.search;

      const firstPage = await withRetry(
        () => api.get('guests', { searchParams: baseParams }).json<any>(),
        { maxAttempts: 3, initialDelay: 1000 }
      );
      const firstData: Guest[] = Array.isArray(firstPage) ? firstPage : (firstPage.data || []);
      const total = firstPage.total || firstData.length;

      if (total <= pageSize) return firstData;

      // Fetch remaining pages in parallel. Use allSettled (not Promise.all) so a
      // single failed page can't reject the whole call and leave the caller with
      // an empty list — a partial guest list is far less harmful than no list at
      // all, which silently funnels users into re-creating an existing guest and
      // hitting the backend's duplicate-name guard.
      const totalPages = getPaginationState({ page: 1, pageSize, totalItems: total }).totalPages;
      // Bounded concurrency, but still allSettled: the backend pool is five
      // connections and firing every page at once let one screen occupy it.
      // batchWithRetry is deliberately NOT used here — it wraps Promise.all, so
      // one failed page would reject the whole call and throw away the partial
      // list this function exists to preserve. Chunks run in order, and
      // allSettled preserves order within a chunk, so the index-based page
      // accounting below still lines up.
      const pageRequests = Array.from({ length: totalPages - 1 }, (_, i) =>
        () => withRetry(
          () => api.get('guests', { searchParams: { ...baseParams, page: i + 2 } }).json<any>(),
          { maxAttempts: 3, initialDelay: 1000 }
        )
      );
      const settledPages: PromiseSettledResult<any>[] = [];
      for (let offset = 0; offset < pageRequests.length; offset += GUEST_PAGE_CONCURRENCY) {
        const chunk = pageRequests.slice(offset, offset + GUEST_PAGE_CONCURRENCY);
        settledPages.push(...(await Promise.allSettled(chunk.map((run) => run()))));
      }

      const guests: Guest[] = [...firstData];
      let failedPages = 0;
      let authError: unknown = null;
      settledPages.forEach((result, i) => {
        if (result.status === 'fulfilled') {
          const res = result.value;
          const pageData: Guest[] = Array.isArray(res) ? res : (res.data || []);
          guests.push(...pageData);
        } else {
          failedPages++;
          if (result.reason instanceof HTTPError && result.reason.response.status === 401) {
            authError = result.reason;
          }
          console.warn(`getAllGuests: failed to load page ${i + 2} of ${totalPages}`, result.reason);
        }
      });

      if (authError) {
        throw await toGuestApiError(authError, t('generic', undefined, 'errors'));
      }

      if (failedPages > 0) {
        console.warn(
          `getAllGuests: returning ${guests.length} of ~${total} guests; ${failedPages} page(s) failed to load`
        );
      }

      return guests;
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getGuestsPage(params: {
    page?: number;
    page_size?: number;
    search?: string;
    guest_type?: GuestType;
    tourism_type?: TourismType;
    missing_tourism?: boolean;
    missing_info?: boolean;
    vip?: boolean;
    blacklisted?: boolean;
    has_open_support?: boolean;
    segment?: GuestListSegment;
  } = {}): Promise<{ data: Guest[]; total: number; page: number; page_size: number }> {
    if (grpcEnabled('guests')) {
      return await grpcGuests.getGuestsPage(params);
    }
    const searchParams: Record<string, any> = {
      ...toPaginationSearchParams({ page: params.page, pageSize: params.page_size }),
    };
    if (params.search) searchParams.search = params.search;
    if (params.guest_type) searchParams.guest_type = params.guest_type;
    if (params.tourism_type) searchParams.tourism_type = params.tourism_type;
    if (params.missing_tourism != null) searchParams.missing_tourism = String(params.missing_tourism);
    if (params.missing_info != null) searchParams.missing_info = String(params.missing_info);
    if (params.vip != null) searchParams.vip = String(params.vip);
    if (params.blacklisted != null) searchParams.blacklisted = String(params.blacklisted);
    if (params.has_open_support != null) searchParams.has_open_support = String(params.has_open_support);
    if (params.segment) searchParams.segment = params.segment;

    try {
      const resp = await withRetry(
        () => api.get('guests', { searchParams }).json<any>(),
        { maxAttempts: 3, initialDelay: 1000 }
      );
      const data: Guest[] = Array.isArray(resp) ? resp : (resp.data || []);
      return {
        data,
        total: resp.total ?? data.length,
        page: resp.page ?? 1,
        page_size: resp.page_size ?? 50,
      };
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getGuest(guestId: number | string): Promise<Guest> {
    if (grpcEnabled('guests')) {
      return await grpcGuests.getGuest(guestId);
    }
    return await withRetry(
      () => api.get(`guests/${guestId}`).json<Guest>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async getGuestProfile(guestId: number | string): Promise<GuestProfile> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.getGuestProfile(guestId);
      }
      return await withRetry(
        () => api.get(`guests/${guestId}/profile`).json<GuestProfile>(),
        { maxAttempts: 3, initialDelay: 1000 }
      );
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async createGuest(guestData: GuestCreateRequest): Promise<Guest> {
    try {
      const payload: GuestCreateRequest = {
        ...guestData,
        tourism_type: guestData.tourism_type || 'local',
      };

      if (grpcEnabled('guests')) {
        return await grpcGuests.createGuest(payload);
      }

      return await api.post('guests', { json: payload }).json<Guest>();
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async updateGuest(guestId: number, guestData: Partial<GuestCreateRequest>): Promise<Guest> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.updateGuest(guestId, guestData);
      }
      return await api.patch(`guests/${guestId}`, { json: guestData }).json<Guest>();
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async applyTourismTypeFromLastCheckIn(guestId: number): Promise<GuestTourismConversionResponse> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.applyTourismTypeFromLastCheckIn(guestId);
      }
      return await api.post(`guests/${guestId}/tourism-from-last-check-in`).json<GuestTourismConversionResponse>();
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async transferPortalAccount(guestId: number, username: string): Promise<void> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.transferPortalAccount(guestId, username);
      }
      await api.post(`guests/${guestId}/portal-account`, { json: { username } });
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async deleteGuest(guestId: number): Promise<{ success: boolean; message: string }> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.deleteGuest(guestId);
      }
      return await api.delete(`guests/${guestId}`).json<{ success: boolean; message: string }>();
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getGuestBookings(guestId: number): Promise<any[]> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.getGuestBookings(guestId);
      }
      return await api.get(`guests/${guestId}/bookings`).json<any[]>();
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getMyGuests(): Promise<Guest[]> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.getMyGuests();
      }
      return await withRetry(
        () => api.get('guests/my-guests').json<Guest[]>(),
        { maxAttempts: 3, initialDelay: 1000 }
      );
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async linkGuest(input: LinkGuestInput): Promise<{ message: string; guest_id: number }> {
    try {
      return await api
        .post('guests/link', { json: input })
        .json<{ message: string; guest_id: number }>();
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async unlinkGuest(guestId: number): Promise<{ message: string; guest_id: number }> {
    try {
      return await api
        .delete(`guests/unlink/${guestId}`)
        .json<{ message: string; guest_id: number }>();
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getMyGuestsWithCredits(): Promise<{
    id: number;
    nick_name: string;
    email: string;
    total_complimentary_credits: number;
    credits_by_room_type: {
      room_type_id: number;
      room_type_name: string;
      room_type_code: string;
      nights_available: number;
    }[];
  }[]> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.getMyGuestsWithCredits();
      }
      return await withRetry(
        () => api.get('guests/my-guests-with-credits').json(),
        { maxAttempts: 3, initialDelay: 1000 }
      );
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getGuestCredits(guestId: number): Promise<{
    guest_id: number;
    guest_name: string;
    total_nights: number;
    credits_by_room_type: {
      id: number;
      guest_id: number;
      room_type_id: number;
      room_type_name: string;
      room_type_code: string;
      nights_available: number;
      created_at: string;
      updated_at: string;
    }[];
  }> {
    try {
      if (grpcEnabled('guests')) {
        return await grpcGuests.getGuestCredits(guestId);
      }
      return await api.get(`guests/${guestId}/credits`).json();
    } catch (error) {
      throw await toGuestApiError(error, t('generic', undefined, 'errors'));
    }
  }
}
