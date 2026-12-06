import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { AdminService, type SystemSetting } from '../../../api/admin.service';
import { queryKeys } from '../../../api/queryKeys';
import { applyDefaultLocale } from '../../../i18n';
import {
  getHotelSettings,
  saveHotelSettings,
  type HotelSettings,
} from '../../../utils/hotelSettings';
import {
  applyPublicHotelSettings,
  mergeSystemSettings,
  parseNonNegativeNumberSetting,
} from '../../../utils/publicHotelSettings';

export { applyPublicHotelSettings, parseNonNegativeNumberSetting };

const DB_SETTING_KEYS = [
  'hotel_name',
  'hotel_address',
  'hotel_phone',
  'hotel_email',
  'hotel_business_number',
  'check_in_time',
  'new_reservation_visible_time',
  'check_out_time',
  'night_shift_time',
  'night_audit_auto_enabled',
  'currency',
  'timezone',
  'default_locale',
  'seasonal_theme',
  'seasonal_theme_surfaces',
  'seasonal_effects_intensity',
  'seasonal_promo_banner',
  'deposit_amount',
  'service_tax_rate',
  'tourism_tax_rate',
  'default_payment_terms_days',
  'unpaid_hold_release_hours',
  'report_font_size',
  'report_font_family',
  'report_heading_font_size',
  'report_section_heading_font_size',
  'report_table_font_size',
  'report_caption_font_size',
  'report_chip_font_size',
  'max_login_attempts',
  'totp_issuer_name',
  'passkey_relying_party_name',
  'retention_ekyc_days',
  'retention_inactive_guest_days',
  'retention_audit_log_months',
  'support_enabled',
  'guest_booking_cancellation_enabled',
  'support_categories',
  'support_first_response_low_minutes',
  'support_first_response_normal_minutes',
  'support_first_response_high_minutes',
  'support_first_response_urgent_minutes',
  'support_resolution_low_minutes',
  'support_resolution_normal_minutes',
  'support_resolution_high_minutes',
  'support_resolution_urgent_minutes',
  'support_reopen_window_days',
  'rate_codes',
  'market_codes',
  'payment_methods',
] as const;

type DbSettingKey = typeof DB_SETTING_KEYS[number];

const DB_SETTING_KEY_SET = new Set<string>(DB_SETTING_KEYS);

const serializeDbSetting = (key: DbSettingKey, settings: HotelSettings) => {
  const value = settings[key];
  if (typeof value === 'object' && value !== null) {
    return JSON.stringify(value);
  }
  return String(value);
};

const loadSystemSettings = async () => {
  const rows = await AdminService.getSystemSettings();
  const settings = mergeSystemSettings(getHotelSettings(), rows);
  saveHotelSettings(settings);
  applyDefaultLocale(settings.default_locale);
  window.dispatchEvent(new CustomEvent('hotelSettingsChange', { detail: settings }));
  return { rows, settings };
};

export function useHotelSettingsQuery() {
  return useQuery({
    queryKey: queryKeys.settings.hotel(),
    queryFn: async () => {
      const { rows, settings } = await loadSystemSettings();
      return { rows, settings };
    },
    select: data => data.settings,
    staleTime: 60_000,
  });
}

/**
 * Restore a group of settings to their seeded defaults via the backend reset
 * endpoint, which audits each key as `settings_reset`. Keys without a recorded
 * default (or on a database installed before `default_value` existed) reject
 * with a 400 the caller surfaces.
 */
export function useResetSystemSettingsMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (keys: string[]) => {
      await Promise.all(keys.map(key => AdminService.resetSystemSetting(key)));
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: queryKeys.settings.all });
    },
  });
}

export function useSaveHotelSettingsMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (settings: HotelSettings) => {
      const cached = queryClient.getQueryData<{ rows: SystemSetting[]; settings: HotelSettings }>(
        queryKeys.settings.hotel()
      );
      const rows = cached?.rows ?? (await AdminService.getSystemSettings());
      const existingKeys = new Set(rows.map(row => row.key));

      const updatedRows = await Promise.all(
        DB_SETTING_KEYS.filter(key => existingKeys.has(key)).map(key =>
          AdminService.updateSystemSetting(key, serializeDbSetting(key, settings))
        )
      );

      const unchangedRows = rows.filter(row => !DB_SETTING_KEY_SET.has(row.key));
      const mergedRows = [...unchangedRows, ...updatedRows];
      const mergedSettings = mergeSystemSettings(settings, mergedRows);
      saveHotelSettings(mergedSettings);
      return { rows: mergedRows, settings: mergedSettings };
    },
    onSuccess: ({ rows, settings }) => {
      saveHotelSettings(settings);
      window.dispatchEvent(new CustomEvent('hotelSettingsChange', { detail: settings }));
      queryClient.setQueryData(queryKeys.settings.hotel(), { rows, settings });
      queryClient.invalidateQueries({ queryKey: queryKeys.settings.all });
    },
  });
}
