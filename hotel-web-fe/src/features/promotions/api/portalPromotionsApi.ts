import { api } from '../../../api/client';
import { SKIP_API_NOTIFICATION_HEADER } from '../../../utils/apiNotifications';
import { storage } from '../../../utils/storage';
import { getValidPortalToken } from '../../guest-portal/api/portalTokenStore';
import { t } from '../../../i18n';
import type {
  ClaimPromotionInput,
  GuestPromotionListResponse,
  PromotionListParams,
  Voucher,
  VoucherListParams,
  VoucherListResponse,
} from '../types';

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

function toSearchParams(
  values?: PromotionListParams | VoucherListParams
): URLSearchParams | undefined {
  if (!values) return undefined;
  const searchParams = new URLSearchParams();
  Object.entries(values).forEach(([key, value]) => {
    if (value !== undefined && value !== null && value !== '') {
      searchParams.set(key, String(value));
    }
  });
  return searchParams;
}

export const PortalPromotionsApi = {
  listPromotions(
    params?: PromotionListParams,
    token?: string
  ): Promise<GuestPromotionListResponse> {
    return api
      .get('guest-portal/me/promotions', {
        headers: authHeaders(token),
        searchParams: toSearchParams(params),
      })
      .json<GuestPromotionListResponse>();
  },

  claim(
    promotionId: number,
    input: ClaimPromotionInput,
    token?: string
  ): Promise<Voucher> {
    return api
      .post(`guest-portal/me/promotions/${promotionId}/claim`, {
        headers: authHeaders(token),
        json: input,
      })
      .json<Voucher>();
  },

  listVouchers(
    params?: VoucherListParams,
    token?: string
  ): Promise<VoucherListResponse> {
    return api
      .get('guest-portal/me/vouchers', {
        headers: authHeaders(token),
        searchParams: toSearchParams(params),
      })
      .json<VoucherListResponse>();
  },
};
