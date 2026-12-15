import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { SmsConfigResponse, SmsDeliveryListResponse } from '../types';
import { expectNoCriticalAxeViolations } from '../../../test/axe';

const mocks = vi.hoisted(() => ({
  config: {
    data: undefined as SmsConfigResponse | undefined,
    isLoading: false,
    isError: false,
  },
  deliveries: {
    data: undefined as SmsDeliveryListResponse | undefined,
    isLoading: false,
    isError: false,
    isFetching: false,
    refetch: vi.fn(),
  },
  updateConfig: vi.fn(),
  sendSms: vi.fn(),
  testSms: vi.fn(),
}));

vi.mock('../../../hooks/useIsPhone', () => ({
  useIsPhone: () => false,
}));

vi.mock('../hooks/useSmsChannel', () => ({
  useSmsConfig: () => mocks.config,
  useSmsDeliveries: () => mocks.deliveries,
  useSmsMutations: () => ({
    updateConfig: { mutateAsync: mocks.updateConfig, isPending: false },
    sendSms: { mutateAsync: mocks.sendSms, isPending: false },
    testSms: { mutateAsync: mocks.testSms, isPending: false },
  }),
}));

import { SmsTab } from './SmsTab';

describe('SmsTab', () => {
  beforeEach(() => {
    mocks.config.data = {
      provider: 'webhook',
      webhook_url: 'https://hooks.example.com/sms',
      twilio_account_sid: null,
      twilio_from_number: null,
      twilio_auth_token_configured: false,
    };
    mocks.deliveries.data = {
      items: [
        {
          id: 11,
          guest_id: null,
          booking_id: null,
          recipient_masked: '+60••••6789',
          template_code: 'sms_test',
          provider: 'webhook',
          provider_message_id: 'msg-1',
          status: 'sent',
          error_message: null,
          attempts: 1,
          sent_at: '2026-12-15T01:00:00Z',
          created_at: '2026-12-15T01:00:00Z',
        },
      ],
      total: 1,
      page: 1,
      page_size: 20,
    };
    mocks.updateConfig.mockReset();
    mocks.sendSms.mockReset();
    mocks.testSms.mockReset();
  });

  afterEach(cleanup);

  it('renders SMS config, delivery log, and submits test and send SMS actions', async () => {
    mocks.updateConfig.mockResolvedValue({
      ...mocks.config.data,
      webhook_url: 'https://hooks.example.com/v2',
    });
    mocks.testSms.mockResolvedValue({
      id: 12,
      guest_id: null,
      booking_id: null,
      recipient_masked: '+60••••9999',
      template_code: 'sms_test',
      provider: 'webhook',
      provider_message_id: 'msg-2',
      status: 'sent',
      error_message: null,
      attempts: 1,
      sent_at: '2026-12-15T02:00:00Z',
      created_at: '2026-12-15T02:00:00Z',
    });

    const { container } = render(<SmsTab />);

    expect(screen.getByText('SMS Provider Configuration')).toBeTruthy();
    expect(screen.getByText('+60••••6789')).toBeTruthy();

    fireEvent.change(screen.getByLabelText(/Webhook URL/i), {
      target: { value: 'https://hooks.example.com/v2' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save configuration' }));

    await waitFor(() =>
      expect(mocks.updateConfig).toHaveBeenCalledWith({
        provider: 'webhook',
        webhook_url: 'https://hooks.example.com/v2',
        twilio_account_sid: null,
        twilio_from_number: null,
      }),
    );

    fireEvent.change(screen.getByLabelText(/Recipient phone/i), {
      target: { value: '+60123459999' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send test SMS' }));

    await waitFor(() =>
      expect(mocks.testSms).toHaveBeenCalledWith({
        recipient_phone: '+60123459999',
        message_body: null,
      }),
    );
    expect(screen.getByText('SMS sent to +60••••9999.')).toBeTruthy();

    await expectNoCriticalAxeViolations(container);
  });

  it('sends an SMS with custom body and template code', async () => {
    mocks.sendSms.mockResolvedValue({
      id: 13,
      guest_id: null,
      booking_id: null,
      recipient_masked: '+60••••1111',
      template_code: 'checkin_ready',
      provider: 'webhook',
      provider_message_id: 'msg-3',
      status: 'sent',
      error_message: null,
      attempts: 1,
      sent_at: '2026-12-15T03:00:00Z',
      created_at: '2026-12-15T03:00:00Z',
    });

    render(<SmsTab />);

    fireEvent.change(screen.getByLabelText(/Recipient phone/i), {
      target: { value: '+60123451111' },
    });
    fireEvent.change(screen.getByLabelText(/Template code/i), {
      target: { value: 'checkin_ready' },
    });
    fireEvent.change(screen.getByLabelText(/Message body/i), {
      target: { value: 'Your room is ready.' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send SMS' }));

    await waitFor(() =>
      expect(mocks.sendSms).toHaveBeenCalledWith({
        recipient_phone: '+60123451111',
        message_body: 'Your room is ready.',
        template_code: 'checkin_ready',
      }),
    );
  });
});
