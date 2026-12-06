import { LogoLoader } from '../../../components';
import { errorMessage } from '../../../utils/errorMessage';
import React, { useState, useEffect, useRef, useCallback } from "react";
import {
  Box,
  Typography,
  Button,
  Alert,
  CircularProgress,
  Paper,
} from "@mui/material";
import { Save as SaveIcon } from "@mui/icons-material";
import ReportSettingsCard from "./settings/ReportSettingsCard";
import SystemConfigurationCard from "./settings/SystemConfigurationCard";
import HotelInfoCard from "./settings/HotelInfoCard";
import ChargesCard from "./settings/ChargesCard";
import SupportWorkflowCard, {
  type SupportPriority,
} from "./settings/SupportWorkflowCard";
import SecurityCard from "./settings/SecurityCard";
import DataRetentionCard from "./settings/DataRetentionCard";
import AppearanceCard from "./settings/AppearanceCard";
import CodeSetupCard from "./settings/CodeSetupCard";
import NumberSequencesCard from "./settings/NumberSequencesCard";
import TaxSchedulesCard from "./settings/TaxSchedulesCard";
import { useAuth } from "../../../auth/AuthContext";
import { useThemeMode } from "../../../router/ThemeModeContext";
import { useOptionalSeasonalTheme } from "../../../router/SeasonalThemeContext";
import { useGlassBlur } from "../../../router/GlassBlurContext";
import { setCurrentCurrency } from "../../../utils/currency";
import { useCurrency } from "../../../hooks/useCurrency";
import { AdminService } from "../../../api/admin.service";
import {
  HotelSettings,
  BookingChannel,
  getHotelSettings,
  saveHotelSettings,
  REPORT_DISPLAY_FONT_SIZE_MAX,
  REPORT_DISPLAY_FONT_SIZE_MIN,
  REPORT_FONT_FAMILY_OPTIONS,
  REPORT_FONT_SIZE_MAX,
  REPORT_FONT_SIZE_MIN,
  normalizeReportFontFamily,
  normalizeReportFontSize,
} from "../../../utils/hotelSettings";
import {
  useHotelSettingsQuery,
  useResetSystemSettingsMutation,
  useSaveHotelSettingsMutation,
} from "../hooks/useSettingsQueries";
import { ReportsService } from "../../../api/reports.service";
import { useConfirm } from "../../../components/common/ConfirmProvider";
import { ResponsiveTabs } from "../../../components/common/ResponsiveTabs";
import { StickyActionBar } from "../../../components/common/StickyActionBar";
import { useIsPhone } from "../../../hooks/useIsPhone";
import { DEFAULT_LOCALE, useTranslation, type LocaleCode } from "../../../i18n";
import { mobileActionBarProps } from "../../../components/common/mobileActionBar";

// Bottom-nav height — same value as MOBILE_NAV_HEIGHT in
// components/layout/MobileNavBar.tsx (not imported: that module drags the
// router in; StickyActionBar hardcodes it for the same reason).
const MOBILE_NAV_HEIGHT_PX = 60;

/** Settings keys owned by each workspace tab, for "Reset to defaults". */
const SECTION_KEYS = {
  hotel: [
    "hotel_name",
    "hotel_address",
    "hotel_phone",
    "hotel_email",
    "hotel_business_number",
    "check_in_time",
    "new_reservation_visible_time",
    "check_out_time",
    "night_shift_time",
    "night_audit_auto_enabled",
    "currency",
    "timezone",
    "default_locale",
  ],
  finance: [
    "deposit_amount",
    "service_tax_rate",
    "tourism_tax_rate",
    "default_payment_terms_days",
    "unpaid_hold_release_hours",
  ],
  reports: [
    "report_font_size",
    "report_font_family",
    "report_heading_font_size",
    "report_section_heading_font_size",
    "report_table_font_size",
    "report_caption_font_size",
    "report_chip_font_size",
  ],
  guest: [
    "guest_booking_cancellation_enabled",
    "support_enabled",
    "support_categories",
    "support_first_response_low_minutes",
    "support_first_response_normal_minutes",
    "support_first_response_high_minutes",
    "support_first_response_urgent_minutes",
    "support_resolution_low_minutes",
    "support_resolution_normal_minutes",
    "support_resolution_high_minutes",
    "support_resolution_urgent_minutes",
    "support_reopen_window_days",
  ],
  security: [
    "max_login_attempts",
    "totp_issuer_name",
    "passkey_relying_party_name",
    "retention_ekyc_days",
    "retention_inactive_guest_days",
    "retention_audit_log_months",
  ],
  system: ["rate_codes", "market_codes", "payment_methods"],
} as const;

// booking_channels is excluded from the dirty-check JSON: it is
// table-managed, not a saved setting, and arrives via a separate query that
// would dirty the form spuriously. seasonal_theme is hot-swapped live via its
// own selector so changing season never triggers a false unsaved-changes bar.
const comparableSettings = (settings: HotelSettings) =>
  JSON.stringify({
    ...settings,
    booking_channels: [],
    seasonal_theme: undefined,
    seasonal_theme_surfaces: undefined,
    seasonal_effects_intensity: undefined,
    seasonal_promo_banner: undefined,
  });

const SettingsPage: React.FC = () => {
  const { t } = useTranslation('admin');
  const isPhone = useIsPhone();
  const { hasPermission, hasRole } = useAuth();
  const { themeMode, onThemeModeChange } = useThemeMode();
  const {
    seasonalTheme,
    liveSeasonalTheme,
    previewSeason,
    startPreview,
    onSeasonalThemeChange,
    isUpdatingSeason,
    effectsEnabled,
    onEffectsEnabledChange,
    effectsIntensity,
    hotelIntensity,
    onEffectsIntensityChange,
    onHotelIntensityChange,
    surfaces,
    onSurfacesChange,
    promoBanner,
    onPromoBannerChange,
  } = useOptionalSeasonalTheme();
  const { glassBlur, onGlassBlurChange } = useGlassBlur();
  const isAdmin =
    hasPermission("settings:update") || hasPermission("settings:manage");
  const isManager = hasRole("manager");
  const canEditNewReservationTime = isAdmin || isManager;
  const { symbol: currencySymbol } = useCurrency();
  const settingsQuery = useHotelSettingsQuery();
  const saveSettingsMutation = useSaveHotelSettingsMutation();
  const loading = settingsQuery.isPending;
  const saving = saveSettingsMutation.isPending;
  const [error, setError] = useState("");
  const [success, setSuccess] = useState("");
  const [activeTab, setActiveTab] = useState<
    keyof typeof SECTION_KEYS | "appearance" | "codes" | "sequences" | "taxes"
  >("hotel");
  const confirm = useConfirm();
  const resetSettingsMutation = useResetSystemSettingsMutation();

  // Hotel Information
  const [hotelName, setHotelName] = useState("");
  const [hotelAddress, setHotelAddress] = useState("");
  const [hotelPhone, setHotelPhone] = useState("");
  const [hotelEmail, setHotelEmail] = useState("");
  const [hotelBusinessNumber, setHotelBusinessNumber] = useState("");

  // Operational Settings
  const [checkInTime, setCheckInTime] = useState("15:00");
  const [newReservationVisibleTime, setNewReservationVisibleTime] = useState("07:00");
  const [checkOutTime, setCheckOutTime] = useState("11:00");
  const [nightShiftTime, setNightShiftTime] = useState("23:00");
  const [nightAuditAutoEnabled, setNightAuditAutoEnabled] = useState(false);
  const [currency, setCurrency] = useState("MYR");
  const [timezone, setTimezone] = useState("Asia/Kuala_Lumpur");
  const [defaultLocale, setDefaultLocale] = useState<LocaleCode>(DEFAULT_LOCALE);

  // Charges Settings
  const [depositAmount, setDepositAmount] = useState(50);
  const [serviceTaxRate, setServiceTaxRate] = useState(8);
  const [tourismTaxRate, setTourismTaxRate] = useState(10);
  const [defaultPaymentTermsDays, setDefaultPaymentTermsDays] = useState(30);
  const [unpaidHoldReleaseHours, setUnpaidHoldReleaseHours] = useState(24);

  // Report Settings
  const [reportFontSize, setReportFontSize] = useState(14);
  const [reportFontFamily, setReportFontFamily] = useState<string>(
    REPORT_FONT_FAMILY_OPTIONS[0].value,
  );
  const [reportHeadingFontSize, setReportHeadingFontSize] = useState(24);
  const [reportSectionHeadingFontSize, setReportSectionHeadingFontSize] =
    useState(18);
  const [reportTableFontSize, setReportTableFontSize] = useState(14);
  const [reportCaptionFontSize, setReportCaptionFontSize] = useState(13);
  const [reportChipFontSize, setReportChipFontSize] = useState(12);

  // Security Settings
  const [maxLoginAttempts, setMaxLoginAttempts] = useState(5);
  // Both default to empty, which the backend reads as "use the hotel name".
  const [totpIssuerName, setTotpIssuerName] = useState("");
  const [passkeyRelyingPartyName, setPasskeyRelyingPartyName] = useState("");
  const [retentionEkycDays, setRetentionEkycDays] = useState(0);
  const [retentionInactiveGuestDays, setRetentionInactiveGuestDays] = useState(0);
  const [retentionAuditLogMonths, setRetentionAuditLogMonths] = useState(0);

  // Guest support workflow settings
  const [supportEnabled, setSupportEnabled] = useState(true);
  const [guestBookingCancellationEnabled, setGuestBookingCancellationEnabled] =
    useState(false);
  const [supportCategories, setSupportCategories] = useState<string[]>([
    "booking",
    "stay",
    "billing",
    "loyalty",
    "technical",
    "other",
  ]);
  const [supportFirstResponseMinutes, setSupportFirstResponseMinutes] =
    useState<Record<SupportPriority, number>>({
      low: 240,
      normal: 60,
      high: 15,
      urgent: 5,
    });
  const [supportResolutionMinutes, setSupportResolutionMinutes] = useState<
    Record<SupportPriority, number>
  >({
    low: 1440,
    normal: 480,
    high: 120,
    urgent: 30,
  });
  const [supportReopenWindowDays, setSupportReopenWindowDays] = useState(7);

  // System Configuration
  const [rateCodes, setRateCodes] = useState<string[]>([]);
  const [marketCodes, setMarketCodes] = useState<string[]>([]);
  const [legacyBookingChannels, setLegacyBookingChannels] = useState<BookingChannel[]>([]);
  const [paymentMethods, setPaymentMethods] = useState<string[]>([]);
  const [tableBookingChannels, setTableBookingChannels] = useState<BookingChannel[] | null>(null);

  // The booking_channels table is the source of truth; the legacy JSON list
  // only fills in when the viewer lacks channel permissions.
  useEffect(() => {
    // The request can outlive the page — and in tests, the jsdom environment,
    // where a late setState throws "window is not defined".
    let cancelled = false;
    ReportsService.listBookingChannels()
      .then((channels) => {
        if (cancelled) return;
        setTableBookingChannels(
          channels
            .filter((channel) => channel.is_active)
            .map((channel) => ({
              name: channel.name,
              abbreviation: channel.abbreviation ?? "",
            })),
        );
      })
      .catch(() => {
        if (!cancelled) setTableBookingChannels(null);
      });
    return () => {
      cancelled = true;
    };
  }, []);
  const bookingChannels: BookingChannel[] = tableBookingChannels ?? legacyBookingChannels;

  const applySettingsToForm = (settings: HotelSettings) => {
    setHotelName(settings.hotel_name);
    setHotelAddress(settings.hotel_address);
    setHotelPhone(settings.hotel_phone);
    setHotelEmail(settings.hotel_email);
    setHotelBusinessNumber(settings.hotel_business_number);
    setCheckInTime(settings.check_in_time);
    setNewReservationVisibleTime(settings.new_reservation_visible_time || "07:00");
    setCheckOutTime(settings.check_out_time);
    setNightShiftTime(settings.night_shift_time || "23:00");
    setNightAuditAutoEnabled(Boolean(settings.night_audit_auto_enabled));
    setCurrency(settings.currency);
    setTimezone(settings.timezone);
    setDefaultLocale(settings.default_locale);
    setDepositAmount(settings.deposit_amount);
    setServiceTaxRate(settings.service_tax_rate);
    setTourismTaxRate(settings.tourism_tax_rate);
    setDefaultPaymentTermsDays(settings.default_payment_terms_days);
    setUnpaidHoldReleaseHours(settings.unpaid_hold_release_hours);
    setReportFontSize(settings.report_font_size);
    setReportFontFamily(settings.report_font_family);
    setReportHeadingFontSize(settings.report_heading_font_size);
    setReportSectionHeadingFontSize(settings.report_section_heading_font_size);
    setReportTableFontSize(settings.report_table_font_size);
    setReportCaptionFontSize(settings.report_caption_font_size);
    setReportChipFontSize(settings.report_chip_font_size);
    setMaxLoginAttempts(settings.max_login_attempts);
    setTotpIssuerName(settings.totp_issuer_name);
    setPasskeyRelyingPartyName(settings.passkey_relying_party_name);
    setRetentionEkycDays(settings.retention_ekyc_days);
    setRetentionInactiveGuestDays(settings.retention_inactive_guest_days);
    setRetentionAuditLogMonths(settings.retention_audit_log_months);
    setSupportEnabled(settings.support_enabled);
    setGuestBookingCancellationEnabled(
      settings.guest_booking_cancellation_enabled,
    );
    setSupportCategories(settings.support_categories);
    setSupportFirstResponseMinutes({
      low: settings.support_first_response_low_minutes,
      normal: settings.support_first_response_normal_minutes,
      high: settings.support_first_response_high_minutes,
      urgent: settings.support_first_response_urgent_minutes,
    });
    setSupportResolutionMinutes({
      low: settings.support_resolution_low_minutes,
      normal: settings.support_resolution_normal_minutes,
      high: settings.support_resolution_high_minutes,
      urgent: settings.support_resolution_urgent_minutes,
    });
    setSupportReopenWindowDays(settings.support_reopen_window_days);
    setRateCodes(settings.rate_codes);
    setMarketCodes(settings.market_codes);
    setLegacyBookingChannels(settings.booking_channels);
    setPaymentMethods(settings.payment_methods);
  };

  // Baseline capture flags (see the baseline comment further down).
  const pendingBaseline = useRef(false);
  const baselineArmed = useRef(false);

  useEffect(() => {
    if (settingsQuery.data) {
      pendingBaseline.current = true;
      baselineArmed.current = false;
      applySettingsToForm(settingsQuery.data);
    }
  }, [settingsQuery.data]);

  const loadSettings = async () => {
    setError("");
    const result = await settingsQuery.refetch();
    if (result.data) {
      // Arm baseline recapture here too — refetch may return a structurally
      // identical object, in which case the data effect above never re-runs.
      pendingBaseline.current = true;
      baselineArmed.current = false;
      applySettingsToForm(result.data);
    }
  };

  // The settings object the form currently describes — one source used by
  // both the save payload and the unsaved-changes comparison.
  const buildSettings = useCallback((): HotelSettings => {
    const normalizedReportBodyFontSize =
      normalizeReportFontSize(reportFontSize);

    return {
        hotel_name: hotelName,
        hotel_address: hotelAddress,
        hotel_phone: hotelPhone,
        hotel_email: hotelEmail,
        hotel_business_number: hotelBusinessNumber,
        check_in_time: checkInTime,
        new_reservation_visible_time: newReservationVisibleTime,
        check_out_time: checkOutTime,
        night_shift_time: nightShiftTime,
        night_audit_auto_enabled: nightAuditAutoEnabled,
        currency,
        timezone,
        default_locale: defaultLocale,
        seasonal_theme: liveSeasonalTheme ?? seasonalTheme,
        seasonal_theme_surfaces: surfaces ?? getHotelSettings().seasonal_theme_surfaces,
        seasonal_effects_intensity:
          hotelIntensity ?? getHotelSettings().seasonal_effects_intensity,
        seasonal_promo_banner: promoBanner ?? getHotelSettings().seasonal_promo_banner,
        deposit_amount: depositAmount,
        service_tax_rate: serviceTaxRate,
        tourism_tax_rate: tourismTaxRate,
        default_payment_terms_days: defaultPaymentTermsDays,
        unpaid_hold_release_hours: unpaidHoldReleaseHours,
        report_font_size: normalizedReportBodyFontSize,
        report_font_family: normalizeReportFontFamily(reportFontFamily),
        report_heading_font_size: normalizeReportFontSize(
          reportHeadingFontSize,
          Math.max(normalizedReportBodyFontSize + 10, 20),
          {
            min: REPORT_DISPLAY_FONT_SIZE_MIN,
            max: REPORT_DISPLAY_FONT_SIZE_MAX,
          },
        ),
        report_section_heading_font_size: normalizeReportFontSize(
          reportSectionHeadingFontSize,
          Math.max(normalizedReportBodyFontSize + 4, 14),
          { min: REPORT_FONT_SIZE_MIN, max: REPORT_DISPLAY_FONT_SIZE_MAX },
        ),
        report_table_font_size: normalizeReportFontSize(
          reportTableFontSize,
          normalizedReportBodyFontSize,
        ),
        report_caption_font_size: normalizeReportFontSize(
          reportCaptionFontSize,
          Math.max(normalizedReportBodyFontSize - 1, REPORT_FONT_SIZE_MIN),
        ),
        report_chip_font_size: normalizeReportFontSize(
          reportChipFontSize,
          Math.max(normalizedReportBodyFontSize - 2, REPORT_FONT_SIZE_MIN),
        ),
        max_login_attempts: maxLoginAttempts,
        totp_issuer_name: totpIssuerName,
        passkey_relying_party_name: passkeyRelyingPartyName,
        retention_ekyc_days: retentionEkycDays,
        retention_inactive_guest_days: retentionInactiveGuestDays,
        retention_audit_log_months: retentionAuditLogMonths,
        support_enabled: supportEnabled,
        guest_booking_cancellation_enabled: guestBookingCancellationEnabled,
        support_categories: supportCategories,
        support_first_response_low_minutes: supportFirstResponseMinutes.low,
        support_first_response_normal_minutes:
          supportFirstResponseMinutes.normal,
        support_first_response_high_minutes: supportFirstResponseMinutes.high,
        support_first_response_urgent_minutes:
          supportFirstResponseMinutes.urgent,
        support_resolution_low_minutes: supportResolutionMinutes.low,
        support_resolution_normal_minutes: supportResolutionMinutes.normal,
        support_resolution_high_minutes: supportResolutionMinutes.high,
        support_resolution_urgent_minutes: supportResolutionMinutes.urgent,
        support_reopen_window_days: supportReopenWindowDays,
        rate_codes: rateCodes,
        market_codes: marketCodes,
        booking_channels: bookingChannels,
        payment_methods: paymentMethods,
    };
  }, [
    hotelName, hotelAddress, hotelPhone, hotelEmail, hotelBusinessNumber,
    checkInTime, newReservationVisibleTime, checkOutTime, nightShiftTime, nightAuditAutoEnabled,
    currency, timezone, defaultLocale, seasonalTheme, depositAmount, serviceTaxRate, tourismTaxRate,
    defaultPaymentTermsDays, unpaidHoldReleaseHours, reportFontSize,
    reportFontFamily, reportHeadingFontSize, reportSectionHeadingFontSize,
    reportTableFontSize, reportCaptionFontSize, reportChipFontSize,
    maxLoginAttempts, totpIssuerName, passkeyRelyingPartyName,
    retentionEkycDays, retentionInactiveGuestDays, retentionAuditLogMonths,
    supportEnabled, guestBookingCancellationEnabled, supportCategories,
    supportFirstResponseMinutes, supportResolutionMinutes,
    supportReopenWindowDays, rateCodes, marketCodes,
    bookingChannels, paymentMethods, liveSeasonalTheme, surfaces, hotelIntensity, promoBanner,
  ]);

  // Baseline of the last loaded/saved form — the dirty check compares the
  // form's JSON against this. Capturing must wait one commit past the apply
  // effect so the setters have flushed into state, hence the arm flag.
  // booking_channels is excluded: it is table-managed, not a saved setting,
  // and arrives via a separate query that would dirty the form spuriously.
  const [baselineJson, setBaselineJson] = useState<string | null>(null);
  useEffect(() => {
    if (pendingBaseline.current && baselineArmed.current) {
      pendingBaseline.current = false;
      baselineArmed.current = false;
      setBaselineJson(comparableSettings(buildSettings()));
    } else if (pendingBaseline.current) {
      baselineArmed.current = true;
    }
  }, [buildSettings]);
  const isDirty =
    baselineJson !== null &&
    comparableSettings(buildSettings()) !== baselineJson;

  const saveSettings = async () => {
    setError("");
    setSuccess("");

    try {
      if (!isAdmin && isManager) {
        await AdminService.updateSystemSetting(
          "new_reservation_visible_time",
          newReservationVisibleTime,
        );
        const next = {
          ...getHotelSettings(),
          new_reservation_visible_time: newReservationVisibleTime,
        };
        saveHotelSettings(next);
        window.dispatchEvent(new CustomEvent("hotelSettingsChange", { detail: next }));
        await loadSettings();
        setSuccess(t("settings.saved"));
        setTimeout(() => setSuccess(""), 3000);
        return;
      }
      const settings = buildSettings();
      const result = await saveSettingsMutation.mutateAsync(settings);
      const savedSettings = result.settings;
      setBaselineJson(comparableSettings(settings));

      // Save currency to localStorage and trigger update
      setCurrentCurrency(savedSettings.currency);
      window.dispatchEvent(
        new CustomEvent("currencyChange", { detail: savedSettings.currency }),
      );

      // Trigger hotel settings update event
      window.dispatchEvent(
        new CustomEvent("hotelSettingsChange", { detail: savedSettings }),
      );

      setSuccess(t('settings.saved'));

      // Clear success message after 3 seconds
      setTimeout(() => setSuccess(""), 3000);
    } catch (err) {
      setError(errorMessage(err, t('settings.saveFailed')));
    }
  };

  /** Restore one tab's settings to their seeded defaults, then re-apply. */
  const resetSection = async (keys: readonly string[]) => {
    setError("");
    setSuccess("");
    const accepted = await confirm({
      message: t('settings.resetConfirm'),
      severity: "warning",
    });
    if (!accepted) return;
    try {
      await resetSettingsMutation.mutateAsync([...keys]);
      const result = await settingsQuery.refetch();
      if (result.data) {
        pendingBaseline.current = true;
        baselineArmed.current = false;
        applySettingsToForm(result.data);
      }
      setSuccess(t('settings.resetDone'));
      setTimeout(() => setSuccess(""), 3000);
    } catch (err) {
      setError(errorMessage(err, t('settings.resetFailed')));
    }
  };

  /** Right-aligned per-tab reset button; only admins can change settings. */
  const sectionResetButton = (keys: readonly string[]) =>
    isAdmin ? (
      <Box sx={{ display: "flex", justifyContent: "flex-end", mb: 2 }}>
        <Button
          size="small"
          variant="text"
          onClick={() => resetSection(keys)}
          disabled={resetSettingsMutation.isPending || saving}
        >
          {t('settings.resetToDefaults')}
        </Button>
      </Box>
    ) : null;

  if (loading) {
    return (
      <LogoLoader variant="page" minHeight={400} />
    );
  }

  return (
    <Box>
      <Typography variant="h4" component="h1" gutterBottom>
        {t('settings.title')}
      </Typography>
      <Typography
        variant="body2"
        sx={{
          color: "text.secondary",
          mb: 3
        }}>
        {t('settings.subtitle')}
      </Typography>
      {error && (
        <Alert severity="error" sx={{ mb: 3 }} onClose={() => setError("")}>
          {error}
        </Alert>
      )}
      {success && (
        <Alert severity="success" sx={{ mb: 3 }} onClose={() => setSuccess("")}>
          {success}
        </Alert>
      )}
      <Box sx={{ mb: 3 }}>
        <ResponsiveTabs
          value={activeTab}
          onChange={(value) =>
            setActiveTab(
              value as keyof typeof SECTION_KEYS | "appearance" | "codes" | "sequences" | "taxes",
            )
          }
          tabs={[
            { value: 'hotel', label: t('settings.tabs.hotel') },
            { value: 'finance', label: t('settings.tabs.finance') },
            { value: 'taxes', label: t('settings.tabs.taxes') },
            { value: 'sequences', label: t('settings.tabs.sequences') },
            { value: 'reports', label: t('settings.tabs.reports') },
            { value: 'guest', label: t('settings.tabs.guest') },
            { value: 'security', label: t('settings.tabs.security') },
            { value: 'appearance', label: t('settings.tabs.appearance') },
            { value: 'system', label: t('settings.tabs.system') },
            { value: 'codes', label: t('settings.tabs.codes') },
          ]}
        />
      </Box>
      {activeTab === "hotel" && (
        <>
          {sectionResetButton(SECTION_KEYS.hotel)}
          <HotelInfoCard
            isAdmin={isAdmin}
            hotelName={hotelName}
            onHotelNameChange={setHotelName}
            hotelAddress={hotelAddress}
            onHotelAddressChange={setHotelAddress}
            hotelPhone={hotelPhone}
            onHotelPhoneChange={setHotelPhone}
            hotelEmail={hotelEmail}
            onHotelEmailChange={setHotelEmail}
            hotelBusinessNumber={hotelBusinessNumber}
            onHotelBusinessNumberChange={setHotelBusinessNumber}
            checkInTime={checkInTime}
            onCheckInTimeChange={setCheckInTime}
            newReservationVisibleTime={newReservationVisibleTime}
            onNewReservationVisibleTimeChange={setNewReservationVisibleTime}
            canEditNewReservationTime={canEditNewReservationTime}
            checkOutTime={checkOutTime}
            onCheckOutTimeChange={setCheckOutTime}
            nightShiftTime={nightShiftTime}
            onNightShiftTimeChange={setNightShiftTime}
            nightAuditAutoEnabled={nightAuditAutoEnabled}
            onNightAuditAutoEnabledChange={setNightAuditAutoEnabled}
            currency={currency}
            onCurrencyChange={setCurrency}
            timezone={timezone}
            onTimezoneChange={setTimezone}
            defaultLocale={defaultLocale}
            onDefaultLocaleChange={setDefaultLocale}
          />
        </>
      )}
      {activeTab === "finance" && (
        <>
          {sectionResetButton(SECTION_KEYS.finance)}
          {/* Charges & Deposits */}
          <ChargesCard
            currencySymbol={currencySymbol}
            serviceTaxRate={serviceTaxRate}
            onServiceTaxRateChange={setServiceTaxRate}
            tourismTaxRate={tourismTaxRate}
            onTourismTaxRateChange={setTourismTaxRate}
            depositAmount={depositAmount}
            onDepositAmountChange={setDepositAmount}
            unpaidHoldReleaseHours={unpaidHoldReleaseHours}
            onUnpaidHoldReleaseHoursChange={setUnpaidHoldReleaseHours}
            defaultPaymentTermsDays={defaultPaymentTermsDays}
            onDefaultPaymentTermsDaysChange={setDefaultPaymentTermsDays}
            onManageTaxSchedules={() => setActiveTab('taxes')}
          />
        </>
      )}
      {activeTab === "taxes" && (
        <TaxSchedulesCard
          canManage={hasPermission("settings:manage")}
          currencySymbol={currencySymbol}
        />
      )}
      {activeTab === "sequences" && (
        <NumberSequencesCard canManage={hasPermission("settings:manage")} />
      )}
      {activeTab === "reports" && (
        <>
          {sectionResetButton(SECTION_KEYS.reports)}
          {/* Report Settings */}
      <ReportSettingsCard
        isAdmin={isAdmin}
        reportFontSize={reportFontSize}
        onReportFontSizeChange={setReportFontSize}
        reportFontFamily={reportFontFamily}
        onReportFontFamilyChange={setReportFontFamily}
        reportHeadingFontSize={reportHeadingFontSize}
        onReportHeadingFontSizeChange={setReportHeadingFontSize}
        reportSectionHeadingFontSize={reportSectionHeadingFontSize}
        onReportSectionHeadingFontSizeChange={setReportSectionHeadingFontSize}
        reportTableFontSize={reportTableFontSize}
        onReportTableFontSizeChange={setReportTableFontSize}
        reportCaptionFontSize={reportCaptionFontSize}
        onReportCaptionFontSizeChange={setReportCaptionFontSize}
        reportChipFontSize={reportChipFontSize}
        onReportChipFontSizeChange={setReportChipFontSize}
      />
        </>
      )}
      {activeTab === "guest" && (
        <>
          {sectionResetButton(SECTION_KEYS.guest)}
          <SupportWorkflowCard
            isAdmin={isAdmin}
            guestBookingCancellationEnabled={guestBookingCancellationEnabled}
            onGuestBookingCancellationEnabledChange={
              setGuestBookingCancellationEnabled
            }
            supportEnabled={supportEnabled}
            onSupportEnabledChange={setSupportEnabled}
            supportCategories={supportCategories}
            onSupportCategoriesChange={setSupportCategories}
            supportFirstResponseMinutes={supportFirstResponseMinutes}
            onSupportFirstResponseMinutesChange={setSupportFirstResponseMinutes}
            supportResolutionMinutes={supportResolutionMinutes}
            onSupportResolutionMinutesChange={setSupportResolutionMinutes}
            supportReopenWindowDays={supportReopenWindowDays}
            onSupportReopenWindowDaysChange={setSupportReopenWindowDays}
          />
        </>
      )}
      {activeTab === "security" && (
        <>
          {sectionResetButton(SECTION_KEYS.security)}
          {/* Security & Identity */}
          <SecurityCard
            isAdmin={isAdmin}
            maxLoginAttempts={maxLoginAttempts}
            onMaxLoginAttemptsChange={setMaxLoginAttempts}
            totpIssuerName={totpIssuerName}
            onTotpIssuerNameChange={setTotpIssuerName}
            passkeyRelyingPartyName={passkeyRelyingPartyName}
            onPasskeyRelyingPartyNameChange={setPasskeyRelyingPartyName}
            hotelName={hotelName}
          />
          <DataRetentionCard
            isAdmin={isAdmin}
            ekycRetentionDays={retentionEkycDays}
            onEkycRetentionDaysChange={setRetentionEkycDays}
            inactiveGuestRetentionDays={retentionInactiveGuestDays}
            onInactiveGuestRetentionDaysChange={setRetentionInactiveGuestDays}
            auditLogRetentionMonths={retentionAuditLogMonths}
            onAuditLogRetentionMonthsChange={setRetentionAuditLogMonths}
          />
        </>
      )}
      {activeTab === "appearance" && (
        <>
          {/* Appearance — a local device preference, not a system setting, so
              there is nothing here for "reset to defaults" to restore. */}
          <AppearanceCard
            themeMode={themeMode}
            onThemeModeChange={onThemeModeChange}
            glassBlur={glassBlur}
            onGlassBlurChange={onGlassBlurChange}
            seasonalTheme={liveSeasonalTheme ?? seasonalTheme}
            previewSeason={previewSeason}
            onSeasonalThemeChange={onSeasonalThemeChange}
            onPreviewSeason={startPreview}
            isUpdatingSeason={isUpdatingSeason}
            canManageSeason={isAdmin || isManager}
            effectsEnabled={effectsEnabled}
            onEffectsEnabledChange={onEffectsEnabledChange}
            effectsIntensity={effectsIntensity}
            onEffectsIntensityChange={onEffectsIntensityChange}
            onHotelIntensityChange={onHotelIntensityChange}
            surfaces={surfaces}
            onSurfacesChange={onSurfacesChange}
            promoBanner={promoBanner}
            onPromoBannerChange={onPromoBannerChange}
            showSchedules={isAdmin || isManager}
          />
        </>
      )}
      {activeTab === "system" && (
        <>
          {sectionResetButton(SECTION_KEYS.system)}
          {/* System Configuration */}
      <SystemConfigurationCard
        isAdmin={isAdmin}
        rateCodes={rateCodes}
        onRateCodesChange={setRateCodes}
        marketCodes={marketCodes}
        onMarketCodesChange={setMarketCodes}
        bookingChannels={bookingChannels}
        paymentMethods={paymentMethods}
        onPaymentMethodsChange={setPaymentMethods}
      />
        </>
      )}
      {activeTab === "codes" && (
        <CodeSetupCard canEdit={isAdmin} canManage={hasPermission("settings:manage")} />
      )}
      {/* Sticky save bar — the dirty state was previously invisible anywhere
          but this bottom row, which a long form scrolls far away from. */}
      {/* Sticky save bar — on phone, show only when there are dirty changes
          to save outside the instant-apply Appearance and Master Codes tabs. */}
      {isPhone ? (
        isDirty && activeTab !== 'appearance' && activeTab !== 'codes' && activeTab !== 'sequences' && activeTab !== 'taxes' ? (
          <StickyActionBar
            summary={t('settings.unsaved')}
            secondary={
              <Button variant="outlined" onClick={loadSettings} disabled={saving || (isAdmin && !isDirty)}>
                {t('common:actions.discardChanges')}
              </Button>
            }
            primary={
              <Button
                variant="contained"
                onClick={saveSettings}
                disabled={saving || (isAdmin && !isDirty)}
                startIcon={saving ? <CircularProgress size={20} /> : <SaveIcon />}
              >
                {saving ? t('common:state.saving') : t('settings.saveSettings')}
              </Button>
            }
          />
        ) : null
      ) : activeTab !== 'codes' && activeTab !== 'sequences' && activeTab !== 'taxes' ? (
      <Paper
        {...mobileActionBarProps}
        elevation={8}
        role="status"
        aria-live="polite"
        sx={{
          position: 'sticky',
          // Phones: stick above the fixed bottom nav — at `bottom: 0` the nav
          // covered the Discard/Save row until the very end of the form.
          bottom: { xs: `calc(${MOBILE_NAV_HEIGHT_PX}px + var(--sab))`, sm: 0 },
          zIndex: 10,
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          gap: 2,
          flexWrap: 'wrap',
          mt: 3,
          px: 2.5,
          py: 1.5,
          borderTop: '1px solid',
          borderColor: 'divider',
          bgcolor: 'background.paper',
        }}
      >
        <Typography
          variant="body2"
          sx={{
            fontWeight: isDirty ? 700 : 500,
            color: isDirty ? 'warning.main' : 'text.secondary',
          }}
        >
          {isDirty ? t('settings.unsaved') : t('settings.allSaved')}
        </Typography>
        <Box sx={{ display: "flex", justifyContent: "flex-end", gap: 2 }}>
          <Button variant="outlined" onClick={loadSettings} disabled={saving || (isAdmin && !isDirty)}>
            {t('common:actions.discardChanges')}
          </Button>
          <Button
            variant="contained"
            onClick={saveSettings}
            disabled={saving || (isAdmin && !isDirty)}
            startIcon={saving ? <CircularProgress size={20} /> : <SaveIcon />}
          >
            {saving ? t('common:state.saving') : t('settings.saveSettings')}
          </Button>
        </Box>
      </Paper>
      ) : null}
    </Box>
  );
};

export default SettingsPage;
