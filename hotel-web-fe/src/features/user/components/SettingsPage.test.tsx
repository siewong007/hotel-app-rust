import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { HotelSettings } from '../../../utils/hotelSettings';

const mocks = vi.hoisted(() => ({
  permissions: new Set<string>(),
  settingsData: null as HotelSettings | null,
  isPending: false,
  refetch: vi.fn(),
  saveSettings: vi.fn(),
  resetSettings: vi.fn(),
  confirm: vi.fn(),
  onThemeModeChange: vi.fn(),
  listBookingChannels: vi.fn(),
  getRetentionPreview: vi.fn(),
}));

vi.mock('../../admin/system/api', () => ({
  getRetentionPreview: (...args: unknown[]) => mocks.getRetentionPreview(...args),
}));

vi.mock('../../../auth/AuthContext', () => ({
  useAuth: () => ({ hasPermission: (p: string) => mocks.permissions.has(p), hasRole: () => false }),
}));

vi.mock('../../../router/ThemeModeContext', () => ({
  useThemeMode: () => ({
    themeMode: 'light',
    onThemeModeChange: mocks.onThemeModeChange,
  }),
}));

vi.mock('../../../router/GlassBlurContext', () => ({
  useGlassBlur: () => ({
    glassBlur: 10,
    onGlassBlurChange: vi.fn(),
  }),
}));

// Style-A mocking (HousekeepingPage precedent): replace the query hooks module
// and render bare — no providers needed.
vi.mock('../hooks/useSettingsQueries', () => ({
  useHotelSettingsQuery: () => ({
    data: mocks.settingsData,
    isPending: mocks.isPending,
    refetch: mocks.refetch,
  }),
  useSaveHotelSettingsMutation: () => ({
    mutateAsync: mocks.saveSettings,
    isPending: false,
  }),
  useResetSystemSettingsMutation: () => ({
    mutateAsync: mocks.resetSettings,
    isPending: false,
  }),
}));

// The page asks before resetting a section; tests auto-accept.
vi.mock('../../../components/common/ConfirmProvider', () => ({
  useConfirm: () => mocks.confirm,
}));

// The page loads booking channels on mount. Unmocked, that real request fails
// on its own schedule — after the test, sometimes after jsdom teardown, where
// its setState surfaced as an unhandled "window is not defined" in CI.
vi.mock('../../../api/reports.service', () => ({
  ReportsService: {
    listBookingChannels: (...args: unknown[]) => mocks.listBookingChannels(...args),
  },
}));

import SettingsPage from './SettingsPage';
import { expectNoAxeViolations } from '../../../test/axe';

const baseSettings = (): HotelSettings =>
  ({
    hotel_name: 'Grand Test Hotel',
    hotel_address: '1 Jalan Test',
    hotel_phone: '+603-0000',
    hotel_email: 'frontdesk@example.com',
    check_in_time: '15:00',
    check_out_time: '11:00',
    night_shift_time: '23:00',
    night_audit_auto_enabled: false,
    currency: 'MYR',
    timezone: 'Asia/Kuala_Lumpur',
    default_locale: 'ms',
    deposit_amount: 50,
    service_tax_rate: 8,
    tourism_tax_rate: 10,
    default_payment_terms_days: 30,
    unpaid_hold_release_hours: 24,
    report_font_size: 14,
    report_font_family: 'Arial, Helvetica, sans-serif',
    report_heading_font_size: 24,
    report_section_heading_font_size: 18,
    report_table_font_size: 14,
    report_caption_font_size: 13,
    report_chip_font_size: 12,
    max_login_attempts: 5,
    totp_issuer_name: '',
    passkey_relying_party_name: '',
    retention_ekyc_days: 0,
    retention_inactive_guest_days: 0,
    retention_audit_log_months: 0,
    support_enabled: true,
    guest_booking_cancellation_enabled: false,
    support_categories: ['booking', 'stay'],
    support_first_response_low_minutes: 240,
    support_first_response_normal_minutes: 60,
    support_first_response_high_minutes: 15,
    support_first_response_urgent_minutes: 5,
    support_resolution_low_minutes: 1440,
    support_resolution_normal_minutes: 480,
    support_resolution_high_minutes: 120,
    support_resolution_urgent_minutes: 30,
    support_reopen_window_days: 7,
    rate_codes: ['BAR'],
    market_codes: ['OTA'],
    booking_channels: [{ name: 'Booking.com', abbreviation: 'B.C' }],
    payment_methods: ['Cash'],
  }) as unknown as HotelSettings;

describe('SettingsPage', () => {
  beforeEach(() => {
    mocks.permissions = new Set(['settings:update']);
    mocks.settingsData = baseSettings();
    mocks.isPending = false;
    mocks.refetch.mockReset().mockImplementation(async () => ({ data: mocks.settingsData }));
    mocks.saveSettings
      .mockReset()
      .mockImplementation(async (settings: HotelSettings) => ({ settings }));
    mocks.onThemeModeChange.mockReset();
    mocks.resetSettings.mockReset().mockResolvedValue(undefined);
    mocks.confirm.mockReset().mockResolvedValue(true);
    // Default: the channels table is unreadable for this viewer, so the page
    // falls back to the legacy settings list.
    mocks.listBookingChannels.mockReset().mockRejectedValue(new Error('Forbidden'));
    mocks.getRetentionPreview.mockReset().mockResolvedValue({
      ekyc_retention_days: 0,
      inactive_guest_retention_days: 0,
      audit_log_retention_months: 0,
      ekyc_eligible_count: 2,
      inactive_guests_eligible_count: 5,
      audit_partitions_eligible_count: 1,
    });
    vi.spyOn(console, 'warn').mockImplementation(() => undefined);
  });

  afterEach(cleanup);

  it('renders a spinner while settings are still loading', async () => {
    mocks.isPending = true;

    render(<SettingsPage />);

    expect(screen.getByRole('status')).toBeTruthy();
    expect(screen.queryByText('Hotel Settings')).toBeNull();
    // The channel lookup starts on mount even while loading; let it settle
    // inside the test rather than after it.
    await waitFor(() => expect(mocks.listBookingChannels).toHaveBeenCalledTimes(1));
  });

  it('hydrates every card from the fetched settings for an admin', async () => {
    render(<SettingsPage />);

    expect(await screen.findByText('Hotel Settings')).toBeTruthy();
    expect((screen.getByLabelText('Hotel Name') as HTMLInputElement).value).toBe(
      'Grand Test Hotel',
    );
    expect((screen.getByLabelText('Hotel Name') as HTMLInputElement).disabled).toBe(false);
    expect(
      (screen.getByLabelText('Default Language') as HTMLSelectElement).value,
    ).toBe('ms');
    // Booking channels live behind the Code Lists tab.
    fireEvent.click(screen.getByRole('tab', { name: 'Code Lists' }));
    expect(await screen.findByText('Booking.com (B.C)')).toBeTruthy();
  });

  it('lists active booking_channels table rows over the legacy settings list', async () => {
    mocks.listBookingChannels.mockResolvedValue([
      { name: 'Agoda', abbreviation: 'AGD', is_active: true },
      { name: 'Retired OTA', abbreviation: 'RO', is_active: false },
    ]);

    render(<SettingsPage />);
    await screen.findByText('Hotel Settings');
    fireEvent.click(screen.getByRole('tab', { name: 'Code Lists' }));

    expect(await screen.findByText('Agoda (AGD)')).toBeTruthy();
    expect(screen.queryByText('Retired OTA (RO)')).toBeNull();
    expect(screen.queryByText('Booking.com (B.C)')).toBeNull();
  });

  it('saves an edited hotel name through the mutation payload', async () => {
    render(<SettingsPage />);
    await screen.findByText('Hotel Settings');

    fireEvent.change(screen.getByLabelText('Hotel Name'), {
      target: { value: 'Renamed Hotel' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Save Settings/ }));

    await waitFor(() => expect(mocks.saveSettings).toHaveBeenCalledTimes(1));
    const payload = mocks.saveSettings.mock.calls[0][0] as HotelSettings;
    expect(payload.hotel_name).toBe('Renamed Hotel');
    // Untouched fields round-trip unchanged.
    expect(payload.check_in_time).toBe('15:00');
    expect(payload.default_locale).toBe('ms');
    expect(payload.rate_codes).toEqual(['BAR']);
    expect(await screen.findByText('Settings saved successfully')).toBeTruthy();
  });

  it('surfaces a failed save as an error alert instead of the success banner', async () => {
    mocks.saveSettings.mockRejectedValueOnce(new Error('database unreachable'));

    render(<SettingsPage />);
    await screen.findByText('Hotel Settings');

    // An edit is required to arm the save bar — a clean form cannot be saved.
    fireEvent.change(screen.getByLabelText('Hotel Name'), {
      target: { value: 'Edited Name' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Save Settings/ }));

    expect(await screen.findByText('database unreachable')).toBeTruthy();
    expect(screen.queryByText('Settings saved successfully')).toBeNull();
  });

  it('disables editable fields and shows the read-only notice for non-admins', async () => {
    mocks.permissions = new Set();

    render(<SettingsPage />);
    await screen.findByText('Hotel Settings');

    expect((screen.getByLabelText('Hotel Name') as HTMLInputElement).disabled).toBe(true);
    expect(
      screen.getByText('Only administrators can modify hotel information'),
    ).toBeTruthy();
    // NOTE: the save bar is not admin-gated client-side (fields are disabled
    // instead); the button intentionally stays clickable and the server
    // enforces permissions.
    expect(screen.getByRole('button', { name: /Save Settings/ })).toBeTruthy();
  });

  it('switches the appearance mode through the theme context', async () => {
    render(<SettingsPage />);
    await screen.findByText('Hotel Settings');

    fireEvent.click(screen.getByRole('tab', { name: 'Appearance' }));
    // The toggle button exposes both an aria-label and visible text.
    fireEvent.click((await screen.findAllByRole('button', { name: 'Dark mode' }))[0]);

    expect(mocks.onThemeModeChange).toHaveBeenCalledWith('dark');
  });

  it('renders seasonal theme options in Appearance without marking the form dirty', async () => {
    render(<SettingsPage />);
    await screen.findByText('Hotel Settings');

    fireEvent.click(screen.getByRole('tab', { name: 'Appearance' }));
    expect(await screen.findByRole('group', { name: 'Seasonal Theme' })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Christmas/i })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Hari Raya Aidilfitri/i })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Chinese New Year/i })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Deepavali/i })).toBeTruthy();
    expect(screen.getByText('All changes saved')).toBeTruthy();
  });

  it('reloads settings from the server via Discard changes', async () => {
    render(<SettingsPage />);
    const hotelName = await screen.findByLabelText('Hotel Name');

    fireEvent.change(hotelName, {
      target: { value: 'Discarded Edit' },
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Discard changes' }));

    await waitFor(() => expect(mocks.refetch).toHaveBeenCalled());
    // The refetch response re-applies the stored name over the local edit.
    await waitFor(() =>
      expect((screen.getByLabelText('Hotel Name') as HTMLInputElement).value).toBe(
        'Grand Test Hotel',
      ),
    );
  }, 15_000);

  it('has no axe violations on the populated settings form', async () => {
    const { container } = render(<SettingsPage />);

    expect(await screen.findByText('Hotel Settings')).toBeTruthy();
    await expectNoAxeViolations(container);
  });

  it('shows the phone StickyActionBar only when a non-appearance tab has unsaved edits', async () => {
    const origMatchMedia = window.matchMedia;
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      value: vi.fn().mockImplementation((query: string) => ({
        matches: query.includes('max-width'),
        media: query,
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        addListener: vi.fn(),
        removeListener: vi.fn(),
        dispatchEvent: vi.fn(),
      })),
    });

    try {
      render(<SettingsPage />);
      const hotelName = await screen.findByLabelText('Hotel Name');
      expect(screen.queryByRole('button', { name: 'Save Settings' })).toBeNull();

      fireEvent.change(hotelName, { target: { value: 'Phone Dirty Hotel' } });
      expect(await screen.findByRole('button', { name: 'Save Settings' })).toBeTruthy();

      fireEvent.mouseDown(screen.getAllByRole('combobox')[0]);
      fireEvent.click(screen.getByRole('option', { name: 'Appearance' }));
      await waitFor(() => expect(screen.queryByRole('button', { name: 'Save Settings' })).toBeNull());
    } finally {
      Object.defineProperty(window, 'matchMedia', { writable: true, value: origMatchMedia });
    }
  });

  it('edits PDPA retention settings and triggers dry-run preview on the Security tab', async () => {
    render(<SettingsPage />);
    await screen.findByText('Hotel Settings');

    fireEvent.click(screen.getByRole('tab', { name: 'Security' }));
    fireEvent.change(await screen.findByLabelText('eKYC Retention (Days)'), {
      target: { value: '365' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Preview eligible records/i }));

    await waitFor(() => expect(mocks.getRetentionPreview).toHaveBeenCalledTimes(1));
    expect(await screen.findByText(/2 eKYC.*5 inactive guest.*1 audit partition/i)).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /Save Settings/ }));
    await waitFor(() => expect(mocks.saveSettings).toHaveBeenCalledTimes(1));
    const payload = mocks.saveSettings.mock.calls[0][0] as HotelSettings;
    expect(payload.retention_ekyc_days).toBe(365);
  });
});
