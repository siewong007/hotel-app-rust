import { api } from '../../../api/client';
import { SKIP_API_NOTIFICATION_HEADER } from '../../../utils/apiNotifications';
import type {
  BulkExtendVouchersInput,
  BulkRevokeVouchersInput,
  BulkVoucherActionResponse,
  CampaignPerformance,
  ClonePromotionInput,
  CreateVoucherBatchInput,
  CreateVoucherBatchResponse,
  Promotion,
  PromotionInput,
  PromotionLifecycleAction,
  PromotionLifecycleInput,
  PromotionListParams,
  PromotionListResponse,
  PromotionSimulateInput,
  PromotionSimulateResponse,
  PromotionUpdateInput,
  PublicRoomTypeOption,
  RedeemBookingVoucherInput,
  RedeemBookingVoucherResponse,
  TargetingOptionsResponse,
  Voucher,
  VoucherBatchListParams,
  VoucherBatchListResponse,
  VoucherIssueInput,
  VoucherListParams,
  VoucherListResponse,
  VoucherRedemptionsResponse,
  VoucherRevealInput,
  VoucherRevokeInput,
  VoucherSummary,
  VoucherUpdateExpiryInput,
  VoucherValidateInput,
  VoucherValidateResponse,
} from '../types';

function toSearchParams(
  values?: PromotionListParams | VoucherListParams | VoucherBatchListParams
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

export const PromotionsApi = {
  listPublic(params?: PromotionListParams): Promise<PromotionListResponse> {
    return api
      .get('promotions', {
        // Sole caller is the guest-facing PromotionCatalog, which renders
        // load failures inline — suppress the duplicate global toast.
        headers: { [SKIP_API_NOTIFICATION_HEADER]: 'true' },
        searchParams: toSearchParams(params),
      })
      .json<PromotionListResponse>();
  },

  listPublicRoomTypes(): Promise<PublicRoomTypeOption[]> {
    return api
      .get('booking/room-types', {
        headers: { [SKIP_API_NOTIFICATION_HEADER]: 'true' },
      })
      .json<PublicRoomTypeOption[]>();
  },

  listAdmin(params?: PromotionListParams): Promise<PromotionListResponse> {
    return api
      .get('admin/promotions', { searchParams: toSearchParams(params) })
      .json<PromotionListResponse>();
  },

  create(input: PromotionInput): Promise<Promotion> {
    return api.post('admin/promotions', { json: input }).json<Promotion>();
  },

  update(promotionId: number, input: PromotionUpdateInput): Promise<Promotion> {
    return api
      .put(`admin/promotions/${promotionId}`, { json: input })
      .json<Promotion>();
  },

  clonePromotion(
    promotionId: number,
    input?: ClonePromotionInput
  ): Promise<Promotion> {
    return api
      .post(`admin/promotions/${promotionId}/clone`, input ? { json: input } : {})
      .json<Promotion>();
  },

  simulate(input: PromotionSimulateInput): Promise<PromotionSimulateResponse> {
    return api
      .post('admin/promotions/simulate', { json: input })
      .json<PromotionSimulateResponse>();
  },

  transition(
    promotionId: number,
    action: PromotionLifecycleAction,
    input: PromotionLifecycleInput = {}
  ): Promise<Promotion> {
    return api
      .post(`admin/promotions/${promotionId}/${action}`, { json: input })
      .json<Promotion>();
  },

  getAdminPromotion(promotionId: number): Promise<Promotion> {
    return api.get(`admin/promotions/${promotionId}`).json<Promotion>();
  },

  getTargetingOptions(): Promise<TargetingOptionsResponse> {
    return api.get('admin/promotions/targeting-options').json<TargetingOptionsResponse>();
  },

  getCampaignPerformance(promotionId: number): Promise<CampaignPerformance> {
    return api
      .get(`admin/promotions/${promotionId}/performance`)
      .json<CampaignPerformance>();
  },

  listVouchers(params?: VoucherListParams): Promise<VoucherListResponse> {
    return api
      .get('admin/vouchers', { searchParams: toSearchParams(params) })
      .json<VoucherListResponse>();
  },

  exportVouchersCsv(
    params?: Omit<VoucherListParams, 'page' | 'page_size'>
  ): Promise<string> {
    return api
      .get('admin/vouchers/export', { searchParams: toSearchParams(params) })
      .text();
  },

  getVoucher(voucherId: number): Promise<Voucher> {
    return api.get(`admin/vouchers/${voucherId}`).json<Voucher>();
  },

  getVoucherRedemptions(voucherId: number): Promise<VoucherRedemptionsResponse> {
    return api
      .get(`admin/vouchers/${voucherId}/redemptions`)
      .json<VoucherRedemptionsResponse>();
  },

  revealVoucher(
    voucherId: number,
    input?: VoucherRevealInput
  ): Promise<Voucher> {
    return api
      .post(`admin/vouchers/${voucherId}/reveal`, input ? { json: input } : {})
      .json<Voucher>();
  },

  updateVoucherExpiry(
    voucherId: number,
    input: VoucherUpdateExpiryInput
  ): Promise<Voucher> {
    return api
      .patch(`admin/vouchers/${voucherId}/expiry`, { json: input })
      .json<Voucher>();
  },

  getVoucherSummary(): Promise<VoucherSummary> {
    return api.get('admin/vouchers/summary').json<VoucherSummary>();
  },

  issueVoucher(input: VoucherIssueInput): Promise<Voucher> {
    return api.post('admin/vouchers', { json: input }).json<Voucher>();
  },

  revokeVoucher(voucherId: number, input: VoucherRevokeInput = {}): Promise<Voucher> {
    return api
      .post(`admin/vouchers/${voucherId}/revoke`, { json: input })
      .json<Voucher>();
  },

  bulkRevokeVouchers(
    input: BulkRevokeVouchersInput
  ): Promise<BulkVoucherActionResponse> {
    return api
      .post('admin/vouchers/bulk-revoke', { json: input })
      .json<BulkVoucherActionResponse>();
  },

  bulkExtendVouchers(
    input: BulkExtendVouchersInput
  ): Promise<BulkVoucherActionResponse> {
    return api
      .post('admin/vouchers/bulk-extend', { json: input })
      .json<BulkVoucherActionResponse>();
  },

  listVoucherBatches(
    params?: VoucherBatchListParams
  ): Promise<VoucherBatchListResponse> {
    return api
      .get('admin/vouchers/batches', { searchParams: toSearchParams(params) })
      .json<VoucherBatchListResponse>();
  },

  createVoucherBatch(
    input: CreateVoucherBatchInput
  ): Promise<CreateVoucherBatchResponse> {
    return api
      .post('admin/vouchers/batches', { json: input })
      .json<CreateVoucherBatchResponse>();
  },

  validateVoucher(
    input: VoucherValidateInput
  ): Promise<VoucherValidateResponse> {
    return api
      .post('admin/vouchers/validate', { json: input })
      .json<VoucherValidateResponse>();
  },

  redeemBookingVoucher(
    input: RedeemBookingVoucherInput
  ): Promise<RedeemBookingVoucherResponse> {
    return api
      .post('admin/vouchers/redeem-booking', { json: input })
      .json<RedeemBookingVoucherResponse>();
  },
};
