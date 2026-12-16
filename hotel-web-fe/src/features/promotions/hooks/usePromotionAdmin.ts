import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { queryStaleTime } from '../../../api/queryConfig';
import { queryKeys } from '../../../api/queryKeys';
import { PromotionsApi } from '../api/promotionsApi';
import type {
  BulkExtendVouchersInput,
  BulkRevokeVouchersInput,
  ClonePromotionInput,
  CreateVoucherBatchInput,
  Promotion,
  PromotionInput,
  PromotionLifecycleAction,
  PromotionListResponse,
  PromotionListParams,
  PromotionSimulateInput,
  PromotionUpdateInput,
  RedeemBookingVoucherInput,
  VoucherBatchListParams,
  VoucherIssueInput,
  VoucherListParams,
  VoucherRevealInput,
  VoucherRevokeInput,
  VoucherUpdateExpiryInput,
  VoucherValidateInput,
} from '../types';

const PROMOTION_ADMIN_EXTRA_KEYS = {
  voucherBatches: (params?: VoucherBatchListParams) =>
    [...queryKeys.promotions.all, 'admin', 'batches', params ?? {}] as const,
  voucherRedemptions: (voucherId: number) =>
    [...queryKeys.promotions.all, 'admin', 'voucherRedemptions', voucherId] as const,
};

function replacePromotionInAdminLists(
  current: PromotionListResponse | undefined,
  updated: Promotion
): PromotionListResponse | undefined {
  if (!current?.items.some((promotion) => promotion.id === updated.id)) {
    return current;
  }
  return {
    ...current,
    items: current.items.map((promotion) =>
      promotion.id === updated.id ? updated : promotion
    ),
  };
}

export function useAdminPromotions(params: PromotionListParams, enabled = true) {
  return useQuery({
    queryKey: queryKeys.promotions.adminList(params),
    queryFn: () => PromotionsApi.listAdmin(params),
    enabled,
    staleTime: queryStaleTime.short,
  });
}

export function useCreatePromotion() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: PromotionInput) => PromotionsApi.create(input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function useUpdatePromotion() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({
      promotionId,
      input,
    }: {
      promotionId: number;
      input: PromotionUpdateInput;
    }) => PromotionsApi.update(promotionId, input),
    onSuccess: async (updatedPromotion) => {
      queryClient.setQueriesData<PromotionListResponse>(
        { queryKey: queryKeys.promotions.adminLists() },
        (current) => replacePromotionInAdminLists(current, updatedPromotion)
      );
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function usePromotionTransition() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({
      promotionId,
      action,
      expectedVersion,
      reason,
    }: {
      promotionId: number;
      action: PromotionLifecycleAction;
      expectedVersion?: number;
      reason?: string;
    }) =>
      PromotionsApi.transition(promotionId, action, {
        expected_version: expectedVersion,
        reason,
      }),
    onSuccess: async (updatedPromotion) => {
      queryClient.setQueriesData<PromotionListResponse>(
        { queryKey: queryKeys.promotions.adminLists() },
        (current) => replacePromotionInAdminLists(current, updatedPromotion)
      );
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function useAdminVouchers(params: VoucherListParams, enabled = true) {
  return useQuery({
    queryKey: queryKeys.promotions.adminVouchers(params),
    queryFn: () => PromotionsApi.listVouchers(params),
    enabled,
    staleTime: queryStaleTime.short,
  });
}

export function useAdminVoucher(voucherId: number | null, enabled = true) {
  return useQuery({
    queryKey: queryKeys.promotions.adminVoucher(voucherId ?? 0),
    queryFn: () => PromotionsApi.getVoucher(voucherId as number),
    enabled: enabled && voucherId != null,
    staleTime: queryStaleTime.short,
  });
}

export function useVoucherSummary(enabled = true) {
  return useQuery({
    queryKey: queryKeys.promotions.voucherSummary(),
    queryFn: () => PromotionsApi.getVoucherSummary(),
    enabled,
    staleTime: queryStaleTime.short,
  });
}

export function useAdminPromotion(promotionId: number | null, enabled = true) {
  return useQuery({
    queryKey: queryKeys.promotions.adminPromotionDetail(promotionId ?? 0),
    queryFn: () => PromotionsApi.getAdminPromotion(promotionId as number),
    enabled: enabled && promotionId != null,
    staleTime: queryStaleTime.short,
  });
}

export function useTargetingOptions(enabled = true) {
  return useQuery({
    queryKey: queryKeys.promotions.targetingOptions(),
    queryFn: () => PromotionsApi.getTargetingOptions(),
    enabled,
    staleTime: queryStaleTime.long,
  });
}

export function useCampaignPerformance(
  promotionId: number | null,
  enabled = true
) {
  return useQuery({
    queryKey: queryKeys.promotions.campaignPerformance(promotionId ?? 0),
    queryFn: () => PromotionsApi.getCampaignPerformance(promotionId as number),
    enabled: enabled && promotionId != null,
    staleTime: queryStaleTime.short,
  });
}

export function useIssueVoucher() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: VoucherIssueInput) => PromotionsApi.issueVoucher(input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function useRevokeVoucher() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({
      voucherId,
      input,
    }: {
      voucherId: number;
      input?: VoucherRevokeInput;
    }) => PromotionsApi.revokeVoucher(voucherId, input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function useClonePromotion() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({
      promotionId,
      input,
    }: {
      promotionId: number;
      input?: ClonePromotionInput;
    }) => PromotionsApi.clonePromotion(promotionId, input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function useSimulatePromotions() {
  return useMutation({
    mutationFn: (input: PromotionSimulateInput) => PromotionsApi.simulate(input),
  });
}

export function useVoucherRedemptions(voucherId: number | null, enabled = true) {
  return useQuery({
    queryKey: PROMOTION_ADMIN_EXTRA_KEYS.voucherRedemptions(voucherId ?? 0),
    queryFn: () => PromotionsApi.getVoucherRedemptions(voucherId as number),
    enabled: enabled && voucherId != null,
    staleTime: queryStaleTime.short,
  });
}

export function useRevealVoucher() {
  return useMutation({
    mutationFn: ({
      voucherId,
      input,
    }: {
      voucherId: number;
      input?: VoucherRevealInput;
    }) => PromotionsApi.revealVoucher(voucherId, input),
  });
}

export function useUpdateVoucherExpiry() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({
      voucherId,
      input,
    }: {
      voucherId: number;
      input: VoucherUpdateExpiryInput;
    }) => PromotionsApi.updateVoucherExpiry(voucherId, input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function useBulkRevokeVouchers() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: BulkRevokeVouchersInput) =>
      PromotionsApi.bulkRevokeVouchers(input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function useBulkExtendVouchers() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: BulkExtendVouchersInput) =>
      PromotionsApi.bulkExtendVouchers(input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function useVoucherBatches(params: VoucherBatchListParams, enabled = true) {
  return useQuery({
    queryKey: PROMOTION_ADMIN_EXTRA_KEYS.voucherBatches(params),
    queryFn: () => PromotionsApi.listVoucherBatches(params),
    enabled,
    staleTime: queryStaleTime.short,
  });
}

export function useCreateVoucherBatch() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: CreateVoucherBatchInput) =>
      PromotionsApi.createVoucherBatch(input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}

export function useValidateVoucher() {
  return useMutation({
    mutationFn: (input: VoucherValidateInput) =>
      PromotionsApi.validateVoucher(input),
  });
}

export function useRedeemBookingVoucher() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: RedeemBookingVoucherInput) =>
      PromotionsApi.redeemBookingVoucher(input),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: queryKeys.promotions.all });
    },
  });
}
