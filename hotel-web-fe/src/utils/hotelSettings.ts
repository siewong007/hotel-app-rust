// Hotel settings utility functions

import { DEFAULT_LOCALE, matchLocale, type LocaleCode } from '../i18n/locales';
import {
  DEFAULT_SEASONAL_INTENSITY,
  DEFAULT_SEASONAL_PROMO_BANNER,
  DEFAULT_SEASONAL_SURFACES,
  DEFAULT_SEASONAL_THEME,
  normalizeSeasonalIntensity,
  normalizeSeasonalPromoBanner,
  normalizeSeasonalSurfaces,
  normalizeSeasonalTheme,
  type SeasonalIntensity,
  type SeasonalPromoBannerConfig,
  type SeasonalSurfaceConfig,
  type SeasonalTheme,
} from '../theme/seasons';
import { toMoneyNumber } from './money';

export interface BookingChannel {
  name: string;
  abbreviation: string;
}

export const REPORT_FONT_SIZE_MIN = 10;
export const REPORT_FONT_SIZE_MAX = 24;
export const REPORT_DISPLAY_FONT_SIZE_MIN = 12;
export const REPORT_DISPLAY_FONT_SIZE_MAX = 40;

export const REPORT_FONT_FAMILY_OPTIONS = [
  { label: 'Arial', value: 'Arial, Helvetica, sans-serif' },
  { label: 'Helvetica', value: 'Helvetica, Arial, sans-serif' },
  { label: 'Georgia', value: 'Georgia, "Times New Roman", serif' },
  { label: 'Times New Roman', value: '"Times New Roman", Times, serif' },
  { label: 'Tahoma', value: 'Tahoma, Geneva, sans-serif' },
  { label: 'Courier New', value: '"Courier New", Courier, monospace' },
] as const;

export const DEFAULT_REPORT_FONT_FAMILY = REPORT_FONT_FAMILY_OPTIONS[0].value;

export interface HotelSettings {
  hotel_name: string;
  hotel_address: string;
  hotel_phone: string;
  hotel_email: string;
  hotel_business_number: string; // Registered business (SSM) number shown in the booking terms
  check_in_time: string;
  /** Hotel-local HH:MM when today's new reservations appear on the strip. */
  new_reservation_visible_time: string;
  check_out_time: string;
  night_shift_time: string; // Time when night audit runs and data gets posted for reporting
  night_audit_auto_enabled: boolean; // When true, backend auto-runs the night audit at night_shift_time
  currency: string;
  timezone: string;
  default_locale: LocaleCode; // Fallback language for guests without a language preference
  seasonal_theme: SeasonalTheme; // Hotel-wide seasonal theme across web interfaces
  seasonal_theme_surfaces: SeasonalSurfaceConfig;
  seasonal_effects_intensity: SeasonalIntensity;
  seasonal_promo_banner: SeasonalPromoBannerConfig;
  deposit_amount: number; // Default deposit amount for check-in
  service_tax_rate: number; // Percentage (e.g., 8 for 8%)
  tourism_tax_rate: number; // Per night tourism tax
  default_payment_terms_days: number; // Default ledger due-date offset
  unpaid_hold_release_hours: number; // Hours an unpaid booking holds its room; 0 disables auto-release
  report_font_size: number; // Base report preview/print font size in pixels
  report_font_family: string; // Font family for generated report previews and print output
  report_heading_font_size: number; // Large report headings and KPI values in pixels
  report_section_heading_font_size: number; // Section heading size in pixels
  report_table_font_size: number; // Report table text size in pixels
  report_caption_font_size: number; // Report captions and secondary labels in pixels
  report_chip_font_size: number; // Report status chip text size in pixels
  max_login_attempts: number; // Failed login attempts before lockout
  totp_issuer_name: string; // Issuer shown in authenticator apps; empty falls back to hotel_name
  passkey_relying_party_name: string; // Display name shown by passkey authenticators; empty falls back to hotel_name
  retention_ekyc_days: number; // PDPA auto-erasure window in days (0 = disabled, min 30)
  retention_inactive_guest_days: number; // PDPA inactive guest anonymization in days (0 = disabled, min 90)
  retention_audit_log_months: number; // Audit log partition retention in months (0 = disabled, min 12)
  support_enabled: boolean; // Whether guests can start support conversations in the portal
  guest_booking_cancellation_enabled: boolean;
  support_categories: string[]; // Guest-selectable support intake categories
  support_first_response_low_minutes: number;
  support_first_response_normal_minutes: number;
  support_first_response_high_minutes: number;
  support_first_response_urgent_minutes: number;
  support_resolution_low_minutes: number;
  support_resolution_normal_minutes: number;
  support_resolution_high_minutes: number;
  support_resolution_urgent_minutes: number;
  support_reopen_window_days: number;
  rate_codes: string[]; // Available booking rate codes
  market_codes: string[]; // Available market segment codes
  booking_channels: BookingChannel[]; // Configurable online booking channels (name + abbreviation)
  payment_methods: string[]; // Configurable payment methods for walk-in
}

const DEFAULT_SETTINGS: HotelSettings = {
  hotel_name: 'Grand Hotel',
  hotel_address: '123 Main Street, City',
  hotel_phone: '+60-3-1234-5678',
  hotel_email: 'info@grandhotel.com',
  hotel_business_number: 'SA2012724',
  check_in_time: '15:00',
  new_reservation_visible_time: '07:00',
  check_out_time: '11:00',
  night_shift_time: '23:00', // Default night audit time at 11 PM
  night_audit_auto_enabled: false, // Opt-in; manual night audit by default
  currency: 'MYR',
  timezone: 'Asia/Kuala_Lumpur',
  default_locale: DEFAULT_LOCALE,
  seasonal_theme: DEFAULT_SEASONAL_THEME,
  seasonal_theme_surfaces: { ...DEFAULT_SEASONAL_SURFACES },
  seasonal_effects_intensity: DEFAULT_SEASONAL_INTENSITY,
  seasonal_promo_banner: { ...DEFAULT_SEASONAL_PROMO_BANNER },
  deposit_amount: 50,
  service_tax_rate: 8, // 8% service tax
  tourism_tax_rate: 10, // RM 10 per night for tourists (Malaysia standard)
  default_payment_terms_days: 30,
  unpaid_hold_release_hours: 24, // Online holds expire after a day; 0 is off
  report_font_size: 14,
  report_font_family: DEFAULT_REPORT_FONT_FAMILY,
  report_heading_font_size: 24,
  report_section_heading_font_size: 18,
  report_table_font_size: 14,
  report_caption_font_size: 13,
  report_chip_font_size: 12,
  max_login_attempts: 5,
  totp_issuer_name: '', // Empty means the backend uses hotel_name
  passkey_relying_party_name: '', // Empty means the backend uses hotel_name
  retention_ekyc_days: 0,
  retention_inactive_guest_days: 0,
  retention_audit_log_months: 0,
  support_enabled: true,
  guest_booking_cancellation_enabled: false,
  support_categories: ['booking', 'stay', 'billing', 'loyalty', 'technical', 'other'],
  support_first_response_low_minutes: 240,
  support_first_response_normal_minutes: 60,
  support_first_response_high_minutes: 15,
  support_first_response_urgent_minutes: 5,
  support_resolution_low_minutes: 1440,
  support_resolution_normal_minutes: 480,
  support_resolution_high_minutes: 120,
  support_resolution_urgent_minutes: 30,
  support_reopen_window_days: 7,
  rate_codes: ['RACK', 'OVR', 'CORP', 'GOVT', 'WKII', 'PKG', 'GRP', 'AAA', 'PROMO'],
  market_codes: ['WKII', 'CORP', 'GOVT', 'OTA', 'DIRECT', 'GROUP', 'EVENTS', 'LEISURE'],
  booking_channels: [
    { name: 'Booking.com', abbreviation: 'B.C' },
    { name: 'Agoda', abbreviation: 'A.C' },
    { name: 'Traveloka', abbreviation: 'T.C' },
    { name: 'Expedia', abbreviation: 'E.C' },
    { name: 'Hotels.com', abbreviation: 'H.C' },
    { name: 'Airbnb', abbreviation: 'AB' },
    { name: 'Trip.com', abbreviation: 'TR' },
    { name: 'Direct Website', abbreviation: 'DW' },
    { name: 'Other OTA', abbreviation: 'OT' },
  ],
  payment_methods: [
    'Cash',
    'Visa Card',
    'Master Card',
    'Debit Card',
    'Sarawak Pay',
    'American Express',
    'Bank Transfer',
    'E-Wallet',
    'Other',
  ],
};

const STORAGE_KEY = 'hotelSettings';

let cachedRaw: string | null | undefined = undefined;
let cachedNormalized: HotelSettings | null = null;

const cloneHotelSettings = (settings: HotelSettings): HotelSettings => ({
  ...settings,
  seasonal_theme_surfaces: { ...settings.seasonal_theme_surfaces },
  seasonal_promo_banner: { ...settings.seasonal_promo_banner },
  support_categories: [...settings.support_categories],
  rate_codes: [...settings.rate_codes],
  market_codes: [...settings.market_codes],
  booking_channels: settings.booking_channels.map((channel) => ({ ...channel })),
  payment_methods: [...settings.payment_methods],
});

export const normalizeStringList = (raw: unknown, fallback: string[]): string[] => {
  if (!Array.isArray(raw)) return fallback;
  const values = raw
    .filter((item): item is string => typeof item === 'string')
    .map(item => item.trim())
    .filter(Boolean);
  return values.length > 0 ? Array.from(new Set(values)) : fallback;
};

// Migrate legacy string[] booking_channels (or anything malformed) to {name, abbreviation}[].
export const normalizeBookingChannels = (raw: unknown): BookingChannel[] => {
  if (!Array.isArray(raw)) return DEFAULT_SETTINGS.booking_channels;
  const lookup = new Map(DEFAULT_SETTINGS.booking_channels.map(c => [c.name.toLowerCase(), c.abbreviation]));
  const result: BookingChannel[] = [];
  for (const item of raw) {
    if (typeof item === 'string') {
      const name = item.trim();
      if (!name) continue;
      result.push({ name, abbreviation: lookup.get(name.toLowerCase()) ?? '' });
    } else if (item && typeof item === 'object') {
      const record = item as Record<string, unknown>;
      const name = typeof record.name === 'string' ? record.name.trim() : '';
      if (!name) continue;
      const abbreviation = typeof record.abbreviation === 'string' ? record.abbreviation.trim() : '';
      result.push({ name, abbreviation });
    }
  }
  return result.length > 0 ? result : DEFAULT_SETTINGS.booking_channels;
};

export const normalizeReportFontSize = (
  raw: unknown,
  fallback = DEFAULT_SETTINGS.report_font_size,
  options: { min?: number; max?: number } = {}
): number => {
  const parsed = Number(raw);
  const base = Number.isFinite(parsed) ? parsed : fallback;
  const min = options.min ?? REPORT_FONT_SIZE_MIN;
  const max = options.max ?? REPORT_FONT_SIZE_MAX;
  return Math.min(max, Math.max(min, Math.round(base)));
};

export const normalizeReportFontFamily = (raw: unknown): string => {
  if (typeof raw !== 'string') return DEFAULT_REPORT_FONT_FAMILY;
  const trimmed = raw.trim();
  return REPORT_FONT_FAMILY_OPTIONS.some(option => option.value === trimmed)
    ? trimmed
    : DEFAULT_REPORT_FONT_FAMILY;
};

const normalizePositiveInteger = (raw: unknown, fallback: number): number => {
  const parsed = Number(raw);
  return Number.isFinite(parsed) && parsed > 0 ? Math.round(parsed) : fallback;
};

const normalizeNonNegativeInteger = (raw: unknown, fallback: number): number => {
  const parsed = Number(raw);
  return Number.isFinite(parsed) && parsed >= 0 ? Math.round(parsed) : fallback;
};

const normalizeBoolean = (raw: unknown, fallback: boolean): boolean => {
  if (typeof raw === 'boolean') return raw;
  if (typeof raw !== 'string') return fallback;
  return ['true', '1', 'yes', 'on'].includes(raw.trim().toLowerCase());
};


/** HH:MM, 00:00-23:59. Anything else falls back to 07:00. */
export const DEFAULT_NEW_RESERVATION_VISIBLE_TIME = '07:00';

export const normalizeClockTime = (raw: unknown): string => {
  if (typeof raw !== 'string') return DEFAULT_NEW_RESERVATION_VISIBLE_TIME;
  const match = /^(\d{2}):(\d{2})$/.exec(raw.trim());
  if (!match) return DEFAULT_NEW_RESERVATION_VISIBLE_TIME;
  const hour = Number(match[1]);
  const minute = Number(match[2]);
  if (hour > 23 || minute > 59) return DEFAULT_NEW_RESERVATION_VISIBLE_TIME;
  return `${match[1]}:${match[2]}`;
};

const normalizeStoredHotelSettings = (parsed: Record<string, unknown>): HotelSettings => {
  // Merge with defaults to ensure all fields exist
  const merged = { ...DEFAULT_SETTINGS, ...parsed };
  const reportBaseFontSize = normalizeReportFontSize(merged.report_font_size);
  // Ensure numeric fields are properly typed (localStorage may store them as strings)
  return {
    ...merged,
    deposit_amount: toMoneyNumber(merged.deposit_amount) || DEFAULT_SETTINGS.deposit_amount,
    service_tax_rate: Number(merged.service_tax_rate) || DEFAULT_SETTINGS.service_tax_rate,
    tourism_tax_rate: toMoneyNumber(merged.tourism_tax_rate) || DEFAULT_SETTINGS.tourism_tax_rate,
    default_payment_terms_days: Number(merged.default_payment_terms_days) || DEFAULT_SETTINGS.default_payment_terms_days,
    // `|| DEFAULT` cannot be used here: 0 is the meaningful "disabled"
    // value, and it is falsy, so it would be replaced by the default.
    unpaid_hold_release_hours: Number.isFinite(Number(merged.unpaid_hold_release_hours))
      ? Math.max(0, Math.trunc(Number(merged.unpaid_hold_release_hours)))
      : DEFAULT_SETTINGS.unpaid_hold_release_hours,
    report_font_size: reportBaseFontSize,
    report_font_family: normalizeReportFontFamily(merged.report_font_family),
    report_heading_font_size: normalizeReportFontSize(
      merged.report_heading_font_size,
      Math.max(reportBaseFontSize + 10, 20),
      { min: REPORT_DISPLAY_FONT_SIZE_MIN, max: REPORT_DISPLAY_FONT_SIZE_MAX }
    ),
    report_section_heading_font_size: normalizeReportFontSize(
      merged.report_section_heading_font_size,
      Math.max(reportBaseFontSize + 4, 14),
      { min: REPORT_FONT_SIZE_MIN, max: REPORT_DISPLAY_FONT_SIZE_MAX }
    ),
    report_table_font_size: normalizeReportFontSize(
      merged.report_table_font_size,
      reportBaseFontSize
    ),
    report_caption_font_size: normalizeReportFontSize(
      merged.report_caption_font_size,
      Math.max(reportBaseFontSize - 1, REPORT_FONT_SIZE_MIN)
    ),
    report_chip_font_size: normalizeReportFontSize(
      merged.report_chip_font_size,
      Math.max(reportBaseFontSize - 2, REPORT_FONT_SIZE_MIN)
    ),
    max_login_attempts: Number(merged.max_login_attempts) || DEFAULT_SETTINGS.max_login_attempts,
    retention_ekyc_days: normalizeNonNegativeInteger(
      merged.retention_ekyc_days,
      DEFAULT_SETTINGS.retention_ekyc_days
    ),
    retention_inactive_guest_days: normalizeNonNegativeInteger(
      merged.retention_inactive_guest_days,
      DEFAULT_SETTINGS.retention_inactive_guest_days
    ),
    retention_audit_log_months: normalizeNonNegativeInteger(
      merged.retention_audit_log_months,
      DEFAULT_SETTINGS.retention_audit_log_months
    ),
    new_reservation_visible_time: normalizeClockTime(merged.new_reservation_visible_time),
    default_locale: matchLocale(merged.default_locale) ?? DEFAULT_SETTINGS.default_locale,
    seasonal_theme: normalizeSeasonalTheme(merged.seasonal_theme),
    seasonal_theme_surfaces: normalizeSeasonalSurfaces(merged.seasonal_theme_surfaces),
    seasonal_effects_intensity: normalizeSeasonalIntensity(merged.seasonal_effects_intensity),
    seasonal_promo_banner: normalizeSeasonalPromoBanner(merged.seasonal_promo_banner),
    support_enabled: normalizeBoolean(merged.support_enabled, DEFAULT_SETTINGS.support_enabled),
    support_categories: normalizeStringList(
      merged.support_categories,
      DEFAULT_SETTINGS.support_categories
    ),
    support_first_response_low_minutes: normalizePositiveInteger(
      merged.support_first_response_low_minutes,
      DEFAULT_SETTINGS.support_first_response_low_minutes
    ),
    support_first_response_normal_minutes: normalizePositiveInteger(
      merged.support_first_response_normal_minutes,
      DEFAULT_SETTINGS.support_first_response_normal_minutes
    ),
    support_first_response_high_minutes: normalizePositiveInteger(
      merged.support_first_response_high_minutes,
      DEFAULT_SETTINGS.support_first_response_high_minutes
    ),
    support_first_response_urgent_minutes: normalizePositiveInteger(
      merged.support_first_response_urgent_minutes,
      DEFAULT_SETTINGS.support_first_response_urgent_minutes
    ),
    support_resolution_low_minutes: normalizePositiveInteger(
      merged.support_resolution_low_minutes,
      DEFAULT_SETTINGS.support_resolution_low_minutes
    ),
    support_resolution_normal_minutes: normalizePositiveInteger(
      merged.support_resolution_normal_minutes,
      DEFAULT_SETTINGS.support_resolution_normal_minutes
    ),
    support_resolution_high_minutes: normalizePositiveInteger(
      merged.support_resolution_high_minutes,
      DEFAULT_SETTINGS.support_resolution_high_minutes
    ),
    support_resolution_urgent_minutes: normalizePositiveInteger(
      merged.support_resolution_urgent_minutes,
      DEFAULT_SETTINGS.support_resolution_urgent_minutes
    ),
    support_reopen_window_days: normalizePositiveInteger(
      merged.support_reopen_window_days,
      DEFAULT_SETTINGS.support_reopen_window_days
    ),
    rate_codes: normalizeStringList(merged.rate_codes, DEFAULT_SETTINGS.rate_codes),
    market_codes: normalizeStringList(merged.market_codes, DEFAULT_SETTINGS.market_codes),
    booking_channels: normalizeBookingChannels(merged.booking_channels),
    payment_methods: normalizeStringList(merged.payment_methods, DEFAULT_SETTINGS.payment_methods),
  };
};

const getNormalizedHotelSettings = (): HotelSettings => {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored === cachedRaw && cachedNormalized !== null) {
      return cachedNormalized;
    }
    if (stored) {
      const normalized = normalizeStoredHotelSettings(JSON.parse(stored));
      cachedRaw = stored;
      cachedNormalized = normalized;
      return normalized;
    }
    cachedRaw = null;
    cachedNormalized = DEFAULT_SETTINGS;
    return DEFAULT_SETTINGS;
  } catch (error) {
    cachedRaw = undefined;
    cachedNormalized = null;
    console.error('Failed to load hotel settings:', error);
    return cloneHotelSettings(DEFAULT_SETTINGS);
  }
};

// Get hotel settings from localStorage or return defaults
export const getHotelSettings = (): HotelSettings => cloneHotelSettings(getNormalizedHotelSettings());

// Save hotel settings to localStorage
export const saveHotelSettings = (settings: HotelSettings): void => {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
    cachedRaw = undefined;
    cachedNormalized = null;
  } catch (error) {
    console.error('Failed to save hotel settings:', error);
  }
};

// Get specific setting value
export const getHotelSetting = <K extends keyof HotelSettings>(
  key: K
): HotelSettings[K] => {
  const value = getNormalizedHotelSettings()[key];
  if (typeof value !== 'object' || value === null) {
    return value;
  }
  if (Array.isArray(value)) {
    if (key === 'booking_channels') {
      return (value as BookingChannel[]).map((channel) => ({ ...channel })) as HotelSettings[K];
    }
    return [...value] as HotelSettings[K];
  }
  return { ...value } as HotelSettings[K];
};

// Update specific setting
export const updateHotelSetting = <K extends keyof HotelSettings>(
  key: K,
  value: HotelSettings[K]
): void => {
  saveHotelSettings({
    ...getHotelSettings(),
    [key]: value,
  });
};

/**
 * Mirror the `booking_channels` table into the cached settings list. The table
 * is the source of truth — the `system_settings` JSON row is deprecated and
 * only survives as a display fallback for channel name/abbreviation chips
 * (see `features/bookings/utils/bookingChannel.ts`). Any screen that lists
 * channels calls this so the chips reflect table-managed channels.
 */
export const syncBookingChannelsSetting = (
  channels: ReadonlyArray<{ name: string; abbreviation?: string | null }>,
): void => {
  saveHotelSettings({
    ...getHotelSettings(),
    booking_channels: channels
      .map((channel) => ({
        name: channel.name,
        abbreviation: channel.abbreviation ?? '',
      }))
      .filter((channel) => channel.name.trim().length > 0),
  });
};
