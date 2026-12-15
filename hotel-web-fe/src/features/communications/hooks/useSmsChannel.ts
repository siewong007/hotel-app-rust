import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { CommunicationsApi } from '../api';
import type {
  SendSmsRequest,
  SmsDeliveryListParams,
  TestSmsRequest,
  UpdateSmsConfigRequest,
} from '../types';

export function useSmsConfig() {
  return useQuery({
    queryKey: ['communications', 'sms', 'config'],
    queryFn: () => CommunicationsApi.getSmsConfig(),
  });
}

export function useSmsDeliveries(params: SmsDeliveryListParams = {}) {
  return useQuery({
    queryKey: ['communications', 'sms', 'deliveries', params],
    queryFn: () => CommunicationsApi.listSmsDeliveries(params),
  });
}

export function useSmsMutations() {
  const queryClient = useQueryClient();
  const invalidate = () =>
    queryClient.invalidateQueries({ queryKey: ['communications', 'sms'] });

  const updateConfig = useMutation({
    mutationFn: (input: UpdateSmsConfigRequest) => CommunicationsApi.updateSmsConfig(input),
    onSuccess: invalidate,
  });

  const sendSms = useMutation({
    mutationFn: (input: SendSmsRequest) => CommunicationsApi.sendSms(input),
    onSuccess: invalidate,
  });

  const testSms = useMutation({
    mutationFn: (input: TestSmsRequest) => CommunicationsApi.testSms(input),
    onSuccess: invalidate,
  });

  return { updateConfig, sendSms, testSms };
}
