import { api } from '../../../api/client';
import type {
  AudienceCount,
  CampaignInput,
  CampaignListParams,
  CampaignListResponse,
  ConsentStatusResponse,
  DeliveryListResponse,
  EmailCampaign,
  EmailTemplate,
  PreferenceUpdateInput,
  PreviewResponse,
  SendSmsRequest,
  SmsConfigResponse,
  SmsDeliveryListParams,
  SmsDeliveryListResponse,
  SmsDeliverySummary,
  SuppressionInput,
  SuppressionListResponse,
  TemplateCategory,
  TemplateInput,
  TemplateLocale,
  TemplatePreviewInput,
  TemplatePreviewResponse,
  TestSmsRequest,
  TransactionalTemplateCatalogEntry,
  UpdateSmsConfigRequest,
} from '../types';

function toSearchParams(values?: Record<string, unknown>): URLSearchParams | undefined {
  if (!values) return undefined;
  const searchParams = new URLSearchParams();
  Object.entries(values).forEach(([key, value]) => {
    if (value !== undefined && value !== null && value !== '') {
      searchParams.set(key, String(value));
    }
  });
  return searchParams;
}

export const CommunicationsApi = {
  listCampaigns(params?: CampaignListParams): Promise<CampaignListResponse> {
    return api
      .get('admin/communications/campaigns', { searchParams: toSearchParams({ ...params }) })
      .json<CampaignListResponse>();
  },

  getCampaign(id: number): Promise<EmailCampaign> {
    return api.get(`admin/communications/campaigns/${id}`).json<EmailCampaign>();
  },

  createCampaign(input: CampaignInput): Promise<EmailCampaign> {
    return api.post('admin/communications/campaigns', { json: input }).json<EmailCampaign>();
  },

  updateCampaign(id: number, input: CampaignInput): Promise<EmailCampaign> {
    return api.put(`admin/communications/campaigns/${id}`, { json: input }).json<EmailCampaign>();
  },

  previewCampaign(id: number): Promise<PreviewResponse> {
    return api.post(`admin/communications/campaigns/${id}/preview`).json<PreviewResponse>();
  },

  testSendCampaign(id: number, recipientEmail: string): Promise<{ status: string }> {
    return api
      .post(`admin/communications/campaigns/${id}/test-send`, {
        json: { recipient_email: recipientEmail },
      })
      .json<{ status: string }>();
  },

  scheduleCampaign(id: number, scheduledAt?: string): Promise<EmailCampaign> {
    return api
      .post(`admin/communications/campaigns/${id}/schedule`, {
        json: { scheduled_at: scheduledAt ?? null },
      })
      .json<EmailCampaign>();
  },

  cancelCampaign(id: number): Promise<EmailCampaign> {
    return api.post(`admin/communications/campaigns/${id}/cancel`).json<EmailCampaign>();
  },

  listDeliveries(id: number, page = 1, pageSize = 25): Promise<DeliveryListResponse> {
    return api
      .get(`admin/communications/campaigns/${id}/deliveries`, {
        searchParams: toSearchParams({ page, page_size: pageSize }),
      })
      .json<DeliveryListResponse>();
  },

  audienceCount(topic: string, segmentId?: number | null): Promise<AudienceCount> {
    return api
      .get('admin/communications/audience', {
        searchParams: toSearchParams({ topic, segment_id: segmentId }),
      })
      .json<AudienceCount>();
  },

  listTemplates(params?: {
    category?: TemplateCategory;
    locale?: TemplateLocale | string;
  }): Promise<EmailTemplate[]> {
    return api
      .get('admin/communications/templates', { searchParams: toSearchParams(params) })
      .json<EmailTemplate[]>();
  },

  listTemplateCatalog(locale?: TemplateLocale | string): Promise<TransactionalTemplateCatalogEntry[]> {
    return api
      .get('admin/communications/templates/catalog', {
        searchParams: toSearchParams(locale ? { locale } : undefined),
      })
      .json<TransactionalTemplateCatalogEntry[]>();
  },

  previewTemplate(input: TemplatePreviewInput): Promise<TemplatePreviewResponse> {
    return api
      .post('admin/communications/templates/preview', { json: input })
      .json<TemplatePreviewResponse>();
  },

  testSendTemplate(
    code: string,
    locale: TemplateLocale | string,
    recipientEmail: string,
  ): Promise<{ status: string }> {
    return api
      .post(
        `admin/communications/templates/${encodeURIComponent(code)}/${encodeURIComponent(locale)}/test-send`,
        { json: { recipient_email: recipientEmail } },
      )
      .json<{ status: string }>();
  },

  resetTemplateOverride(
    code: string,
    locale: TemplateLocale | string,
  ): Promise<{ status: string }> {
    return api
      .delete(
        `admin/communications/templates/${encodeURIComponent(code)}/${encodeURIComponent(locale)}/override`,
      )
      .json<{ status: string }>();
  },

  createTemplate(input: TemplateInput): Promise<EmailTemplate> {
    return api.post('admin/communications/templates', { json: input }).json<EmailTemplate>();
  },

  updateTemplate(id: number, input: TemplateInput): Promise<EmailTemplate> {
    return api.put(`admin/communications/templates/${id}`, { json: input }).json<EmailTemplate>();
  },

  deactivateTemplate(id: number): Promise<{ status: string }> {
    return api
      .post(`admin/communications/templates/${id}/deactivate`)
      .json<{ status: string }>();
  },

  listSuppressions(page = 1, pageSize = 25): Promise<SuppressionListResponse> {
    return api
      .get('admin/communications/suppressions', {
        searchParams: toSearchParams({ page, page_size: pageSize }),
      })
      .json<SuppressionListResponse>();
  },

  addSuppression(input: SuppressionInput): Promise<{ status: string }> {
    return api
      .post('admin/communications/suppressions', { json: input })
      .json<{ status: string }>();
  },

  removeSuppression(email: string): Promise<{ status: string }> {
    return api
      .delete(`admin/communications/suppressions/${encodeURIComponent(email)}`)
      .json<{ status: string }>();
  },

  guestConsentStatus(guestId: number): Promise<ConsentStatusResponse> {
    return api
      .get(`admin/communications/guests/${guestId}/consent`)
      .json<ConsentStatusResponse>();
  },

  recordStaffConsent(
    guestId: number,
    input: PreferenceUpdateInput
  ): Promise<ConsentStatusResponse> {
    return api
      .post(`admin/communications/guests/${guestId}/consent`, { json: input })
      .json<ConsentStatusResponse>();
  },

  getSmsConfig(): Promise<SmsConfigResponse> {
    return api.get('communications/sms/config').json<SmsConfigResponse>();
  },

  updateSmsConfig(input: UpdateSmsConfigRequest): Promise<SmsConfigResponse> {
    return api.put('communications/sms/config', { json: input }).json<SmsConfigResponse>();
  },

  listSmsDeliveries(params?: SmsDeliveryListParams): Promise<SmsDeliveryListResponse> {
    return api
      .get('communications/sms/deliveries', { searchParams: toSearchParams({ ...params }) })
      .json<SmsDeliveryListResponse>();
  },

  sendSms(input: SendSmsRequest): Promise<SmsDeliverySummary> {
    return api.post('communications/sms/send', { json: input }).json<SmsDeliverySummary>();
  },

  testSms(input: TestSmsRequest): Promise<SmsDeliverySummary> {
    return api.post('communications/sms/test', { json: input }).json<SmsDeliverySummary>();
  },
};
