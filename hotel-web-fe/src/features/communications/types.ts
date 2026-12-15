export type CampaignStatus =
  | 'draft'
  | 'scheduled'
  | 'running'
  | 'completed'
  | 'cancelled'
  | 'failed';

export type CampaignType = 'announcement' | 'promotion';

export type NotificationTopic = 'announcement' | 'promotion' | 'birthday_voucher';

export interface EmailCampaign {
  id: number;
  name: string;
  campaign_type: CampaignType;
  topic: NotificationTopic;
  status: CampaignStatus;
  subject: string;
  body_html: string;
  body_text: string | null;
  template_id: number | null;
  promotion_id: number | null;
  segment_id: number | null;
  scheduled_at: string | null;
  started_at: string | null;
  completed_at: string | null;
  cancelled_at: string | null;
  total_recipients: number;
  sent_count: number;
  failed_count: number;
  error: string | null;
  created_by: number | null;
  cancelled_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface CampaignListResponse {
  items: EmailCampaign[];
  total: number;
  page: number;
  page_size: number;
}

export interface CampaignInput {
  name: string;
  campaign_type: CampaignType;
  subject: string;
  body_html: string;
  body_text?: string | null;
  template_id?: number | null;
  promotion_id?: number | null;
  segment_id?: number | null;
}

export interface CampaignListParams {
  status?: string;
  campaign_type?: string;
  page?: number;
  page_size?: number;
}

export interface AudienceCount {
  eligible: number;
  excluded_no_email: number;
  excluded_inactive: number;
  excluded_unsubscribed: number;
  excluded_suppressed: number;
  excluded_segment: number;
}

export interface PreviewResponse {
  subject: string;
  body_html: string;
  audience: AudienceCount;
}

export interface DeliverySummary {
  id: number;
  campaign_id: number | null;
  kind: string;
  guest_id: number;
  topic: NotificationTopic;
  recipient_masked: string;
  status: string;
  attempts: number;
  last_error: string | null;
  sent_at: string | null;
  created_at: string;
}

export interface DeliveryListResponse {
  items: DeliverySummary[];
  total: number;
  page: number;
  page_size: number;
}

export type TemplateCategory = 'campaign' | 'transactional';
export type TemplateLocale = 'en' | 'ms' | 'zh' | 'zh-TW';

export interface EmailTemplate {
  id: number;
  code: string;
  name: string;
  subject: string;
  body_html: string;
  body_text: string | null;
  variables: string[];
  locale: TemplateLocale | string;
  category: TemplateCategory | string;
  is_active: boolean;
  created_at: string;
  updated_at: string;
}

export interface TemplateInput {
  code: string;
  name: string;
  subject: string;
  body_html: string;
  body_text?: string | null;
  variables?: string[];
  locale?: TemplateLocale | string;
  category?: TemplateCategory;
  is_active?: boolean;
}

export interface TransactionalTemplateCatalogEntry {
  code: string;
  name: string;
  description: string;
  locale: TemplateLocale | string;
  allowed_variables: string[];
  default_subject: string;
  default_body_html: string;
  default_body_text: string;
}

export interface TemplatePreviewInput {
  code: string;
  locale?: TemplateLocale | string;
  category?: TemplateCategory;
  subject: string;
  body_html: string;
  body_text?: string | null;
  variables?: string[];
}

export interface TemplatePreviewResponse {
  subject: string;
  body_html: string;
  body_text: string | null;
}

export interface EmailSuppression {
  id: number;
  email: string;
  reason: string;
  source: string | null;
  notes: string | null;
  created_at: string;
}

export interface SuppressionListResponse {
  items: EmailSuppression[];
  total: number;
  page: number;
  page_size: number;
}

export interface SuppressionInput {
  email: string;
  reason: 'unsubscribe' | 'bounce' | 'complaint' | 'manual';
  notes?: string | null;
}

export interface TopicPreference {
  topic: NotificationTopic;
  subscribed: boolean;
}

export interface PreferencesResponse {
  subscriptions: TopicPreference[];
}

export interface ConsentEvent {
  id: number;
  guest_id: number;
  channel: string;
  topic: string;
  action: 'opt_in' | 'opt_out';
  source: string;
  policy_version: string | null;
  actor_type: 'guest' | 'staff' | 'system';
  actor_user_id: number | null;
  created_at: string;
}

export interface ConsentStatusResponse {
  subscriptions: TopicPreference[];
  events: ConsentEvent[];
}

export interface PreferenceUpdateInput {
  subscriptions: { topic: NotificationTopic; subscribed: boolean }[];
  policy_version?: string;
}

/** Mirrors `modules/communications/sms.rs`. */
export type SmsProviderType = 'disabled' | 'webhook' | 'twilio';

export interface SmsConfigResponse {
  provider: SmsProviderType | string;
  webhook_url: string;
  twilio_account_sid: string | null;
  twilio_from_number: string | null;
  twilio_auth_token_configured: boolean;
}

export interface UpdateSmsConfigRequest {
  provider: SmsProviderType;
  webhook_url?: string | null;
  twilio_account_sid?: string | null;
  twilio_auth_token?: string | null;
  twilio_from_number?: string | null;
}

export interface SendSmsRequest {
  recipient_phone: string;
  message_body: string;
  template_code?: string | null;
  guest_id?: number | null;
  booking_id?: number | null;
}

export interface TestSmsRequest {
  recipient_phone: string;
  message_body?: string | null;
}

export interface SmsDeliveryListParams {
  status?: string;
  provider?: string;
  page?: number;
  page_size?: number;
}

export interface SmsDeliverySummary {
  id: number;
  guest_id: number | null;
  booking_id: number | null;
  recipient_masked: string;
  template_code: string | null;
  provider: string;
  provider_message_id: string | null;
  status: string;
  error_message: string | null;
  attempts: number;
  sent_at: string | null;
  created_at: string;
}

export interface SmsDeliveryListResponse {
  items: SmsDeliverySummary[];
  total: number;
  page: number;
  page_size: number;
}

