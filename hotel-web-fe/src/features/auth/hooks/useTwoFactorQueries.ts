import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { queryStaleTime } from '../../../api/queryConfig';
import { queryKeys } from '../../../api/queryKeys';
import { AuthService } from '../../../api';
import type { ApiRequestOptions } from '../../../api/auth.service';

export function useTwoFactorStatus(options?: ApiRequestOptions) {
  return useQuery({
    queryKey: queryKeys.twoFactor.status(),
    queryFn: () => AuthService.getTwoFactorStatus(options),
    staleTime: queryStaleTime.standard,
  });
}

export function useSetupTwoFactor(options?: ApiRequestOptions) {
  return useMutation({
    gcTime: 0,
    mutationFn: (password: string) => AuthService.setupTwoFactor(password, options),
  });
}

export function useEnableTwoFactor(options?: ApiRequestOptions) {
  const qc = useQueryClient();
  return useMutation({
    gcTime: 0,
    mutationFn: ({ code, challengeCode, password }: { code: string; challengeCode: string; password: string }) =>
      AuthService.enableTwoFactor(code, challengeCode, password, options),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: queryKeys.twoFactor.all });
    },
  });
}

export function useDisableTwoFactor(options?: ApiRequestOptions) {
  const qc = useQueryClient();
  return useMutation({
    gcTime: 0,
    mutationFn: ({ code, password }: { code: string; password?: string }) =>
      AuthService.disableTwoFactor(code, password, options),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: queryKeys.twoFactor.all });
    },
  });
}

export function useRegenerateBackupCodes(options?: ApiRequestOptions) {
  const qc = useQueryClient();
  return useMutation({
    gcTime: 0,
    mutationFn: ({ code, password }: { code: string; password?: string }) =>
      AuthService.regenerateBackupCodes(code, password, options),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: queryKeys.twoFactor.all });
    },
  });
}
