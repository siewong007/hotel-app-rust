import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { AdminService, type PublicSetting, type SystemSetting } from '../../../api/admin.service';
import { queryKeys } from '../../../api/queryKeys';
import { applyDefaultLocale, matchLocale } from '../../../i18n';
import {
  normalizeSeasonalIntensity,
  normalizeSeasonalPromoBanner,
  normalizeSeasonalSurfaces,
  normalizeSeasonalTheme,
} from '../../../theme/seasons';
import {
  REPORT_DISPLAY_FONT_SIZE_MAX,
  REPORT_DISPLAY_FONT_SIZE_MIN,
  REPORT_FONT_SIZE_MIN,
  getHotelSettings,
  normalizeReportFontFamily,
  normalizeReportFontSize,
  normalizeClockTime,
  normalizeStringList,
  saveHotelSettings,
  type HotelSettings,
} from '../../../utils/hotelSettings';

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

const parseNumberSetting = (value: string | undefined, fallback: number) => {
  const parsed = Number(value);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
};

/**
 * Like `parseNumberSetting`, but 0 is a real value rather than a miss.
 *
 * `parseNumberSetting` treats anything <= 0 as absent, which is right for a
 * font size or an SLA but wrong for a setting where 0 means "off" — saving 0
 * there would read back as the fallback and silently re-enable the feature.
 */
export const parseNonNegativeNumberSetting = (value: string | undefined, fallback: number) => {
  const parsed = Number(value);
  return Number.isFinite(parsed) && parsed >= 0 ? Math.trunc(parsed) : fallback;
};

const parseBooleanSetting = (value: string | undefined, fallback: boolean) => {
  if (value === undefined) return fallback;
  return ['true', '1', 'yes', 'on'].includes(value.trim().toLowerCase());
};

const parseStringListSetting = (value: string | undefined, fallback: string[]) => {
  if (!value) return fallback;
  try {
    const parsed = JSON.parse(value);
    return normalizeStringList(parsed, fallback);
  } catch {
    const values = value
      .split(',')
      .map(item => item.trim())
      .filter(Boolean);
    return values.length > 0 ? Array.from(new Set(values)) : fallback;
  }
  return fallback;
};

const settingsRowsToMap = (rows: PublicSetting[]) =>
  new Map(rows.map(row => [row.key, row.value]));

// Accepts the public key/value rows as well as the full authenticated rows —
// only `key` and `value` are ever read.
const mergeSystemSettings = (
  localSettings: HotelSettings,
  rows: PublicSetting[]
): HotelSettings => {
  const values = settingsRowsToMap(rows);

  return {
    ...localSettings,
    hotel_name: values.get('hotel_name') ?? localSettings.hotel_name,
    hotel_address: values.get('hotel_address') ?? localSettings.hotel_address,
    hotel_phone: values.get('hotel_phone') ?? localSettings.hotel_phone,
    hotel_email: values.get('hotel_email') ?? localSettings.hotel_email,
    // A blank row must not erase the number the booking terms print, so an
    // empty value falls through to the compiled-in default the same way a
    // missing row does.
    hotel_business_number:
      values.get('hotel_business_number')?.trim() || localSettings.hotel_business_number,
    check_in_time: values.get('check_in_time') ?? localSettings.check_in_time,
    new_reservation_visible_time: normalizeClockTime(
      values.get('new_reservation_visible_time') ?? localSettings.new_reservation_visible_time
    ),
    check_out_time: values.get('check_out_time') ?? localSettings.check_out_time,
    night_shift_time: values.get('night_shift_time') ?? localSettings.night_shift_time,
    night_audit_auto_enabled: parseBooleanSetting(
      values.get('night_audit_auto_enabled'),
      localSettings.night_audit_auto_enabled
    ),
    currency: values.get('currency') ?? localSettings.currency,
    timezone: values.get('timezone') ?? localSettings.timezone,
    // A stored value that is not a supported locale must not reach the
    // interface — fall back to whatever the local settings already hold.
    default_locale:
      matchLocale(values.get('default_locale')) ?? localSettings.default_locale,
    seasonal_theme: normalizeSeasonalTheme(
      values.get('seasonal_theme') ?? localSettings.seasonal_theme
    ),
    seasonal_theme_surfaces: normalizeSeasonalSurfaces(
      values.get('seasonal_theme_surfaces') ?? localSettings.seasonal_theme_surfaces
    ),
    seasonal_effects_intensity: normalizeSeasonalIntensity(
      values.get('seasonal_effects_intensity') ?? localSettings.seasonal_effects_intensity
    ),
    seasonal_promo_banner: normalizeSeasonalPromoBanner(
      values.get('seasonal_promo_banner') ?? localSettings.seasonal_promo_banner
    ),
    deposit_amount: parseNumberSetting(values.get('deposit_amount'), localSettings.deposit_amount),
    service_tax_rate: parseNumberSetting(values.get('service_tax_rate'), localSettings.service_tax_rate),
    tourism_tax_rate: parseNumberSetting(values.get('tourism_tax_rate'), localSettings.tourism_tax_rate),
    default_payment_terms_days: parseNumberSetting(
      values.get('default_payment_terms_days'),
      localSettings.default_payment_terms_days
    ),
    unpaid_hold_release_hours: parseNonNegativeNumberSetting(
      values.get('unpaid_hold_release_hours'),
      localSettings.unpaid_hold_release_hours
    ),
    report_font_size: normalizeReportFontSize(
      values.get('report_font_size') ?? localSettings.report_font_size,
      localSettings.report_font_size
    ),
    report_font_family: normalizeReportFontFamily(
      values.get('report_font_family') ?? localSettings.report_font_family
    ),
    report_heading_font_size: normalizeReportFontSize(
      values.get('report_heading_font_size') ?? localSettings.report_heading_font_size,
      localSettings.report_heading_font_size,
      { min: REPORT_DISPLAY_FONT_SIZE_MIN, max: REPORT_DISPLAY_FONT_SIZE_MAX }
    ),
    report_section_heading_font_size: normalizeReportFontSize(
      values.get('report_section_heading_font_size') ?? localSettings.report_section_heading_font_size,
      localSettings.report_section_heading_font_size,
      { min: REPORT_FONT_SIZE_MIN, max: REPORT_DISPLAY_FONT_SIZE_MAX }
    ),
    report_table_font_size: normalizeReportFontSize(
      values.get('report_table_font_size') ?? localSettings.report_table_font_size,
      localSettings.report_table_font_size
    ),
    report_caption_font_size: normalizeReportFontSize(
      values.get('report_caption_font_size') ?? localSettings.report_caption_font_size,
      localSettings.report_caption_font_size
    ),
    report_chip_font_size: normalizeReportFontSize(
      values.get('report_chip_font_size') ?? localSettings.report_chip_font_size,
      localSettings.report_chip_font_size
    ),
    max_login_attempts: parseNumberSetting(values.get('max_login_attempts'), localSettings.max_login_attempts),
    totp_issuer_name: values.get('totp_issuer_name') ?? localSettings.totp_issuer_name,
    passkey_relying_party_name:
      values.get('passkey_relying_party_name') ?? localSettings.passkey_relying_party_name,
    retention_ekyc_days: parseNonNegativeNumberSetting(
      values.get('retention_ekyc_days'),
      localSettings.retention_ekyc_days
    ),
    retention_inactive_guest_days: parseNonNegativeNumberSetting(
      values.get('retention_inactive_guest_days'),
      localSettings.retention_inactive_guest_days
    ),
    retention_audit_log_months: parseNonNegativeNumberSetting(
      values.get('retention_audit_log_months'),
      localSettings.retention_audit_log_months
    ),
    support_enabled: parseBooleanSetting(values.get('support_enabled'), localSettings.support_enabled),
    guest_booking_cancellation_enabled: parseBooleanSetting(
      values.get('guest_booking_cancellation_enabled'), localSettings.guest_booking_cancellation_enabled
    ),
    support_categories: parseStringListSetting(
      values.get('support_categories'),
      localSettings.support_categories
    ),
    support_first_response_low_minutes: parseNumberSetting(
      values.get('support_first_response_low_minutes'),
      localSettings.support_first_response_low_minutes
    ),
    support_first_response_normal_minutes: parseNumberSetting(
      values.get('support_first_response_normal_minutes'),
      localSettings.support_first_response_normal_minutes
    ),
    support_first_response_high_minutes: parseNumberSetting(
      values.get('support_first_response_high_minutes'),
      localSettings.support_first_response_high_minutes
    ),
    support_first_response_urgent_minutes: parseNumberSetting(
      values.get('support_first_response_urgent_minutes'),
      localSettings.support_first_response_urgent_minutes
    ),
    support_resolution_low_minutes: parseNumberSetting(
      values.get('support_resolution_low_minutes'),
      localSettings.support_resolution_low_minutes
    ),
    support_resolution_normal_minutes: parseNumberSetting(
      values.get('support_resolution_normal_minutes'),
      localSettings.support_resolution_normal_minutes
    ),
    support_resolution_high_minutes: parseNumberSetting(
      values.get('support_resolution_high_minutes'),
      localSettings.support_resolution_high_minutes
    ),
    support_resolution_urgent_minutes: parseNumberSetting(
      values.get('support_resolution_urgent_minutes'),
      localSettings.support_resolution_urgent_minutes
    ),
    support_reopen_window_days: parseNumberSetting(
      values.get('support_reopen_window_days'),
      localSettings.support_reopen_window_days
    ),
    rate_codes: parseStringListSetting(values.get('rate_codes'), localSettings.rate_codes),
    market_codes: parseStringListSetting(values.get('market_codes'), localSettings.market_codes),
    // booking_channels is deliberately NOT merged: the booking_channels table
    // is the source of truth, and the cached list is mirrored from it via
    // `syncBookingChannelsSetting`. The seeded JSON row stays server-side but
    // is deprecated and must not overwrite the mirror.
    payment_methods: parseStringListSetting(values.get('payment_methods'), localSettings.payment_methods),
  };
};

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

/**
 * Refreshes the locally cached hotel settings from the unauthenticated
 * `settings/public` endpoint. Called once during boot, before the app renders.
 *
 * Without this, `getHotelSettings()` only ever sees what the Settings page
 * wrote to localStorage — so the login screen, and every browser or device that
 * has never opened Settings, would display the built-in defaults ("Grand
 * Hotel") instead of the configured hotel. Failure is non-fatal: the cached or
 * default settings stay in place.
 */
export async function applyPublicHotelSettings(): Promise<HotelSettings | null> {
  try {
    const rows = await AdminService.getPublicSettings();
    const settings = mergeSystemSettings(getHotelSettings(), rows);
    saveHotelSettings(settings);
    // The hotel's configured language is a default, not a choice — a guest who
    // picked a language in the switcher keeps it (applyDefaultLocale no-ops).
    applyDefaultLocale(settings.default_locale);
    window.dispatchEvent(new CustomEvent('hotelSettingsChange', { detail: settings }));
    return settings;
  } catch (error) {
    console.warn('Unable to load public hotel settings:', error);
    return null;
  }
}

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
