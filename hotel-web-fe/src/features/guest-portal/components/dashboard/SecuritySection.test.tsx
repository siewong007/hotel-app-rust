import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { APIError } from '../../../../api/client';

const mocks = vi.hoisted(() => ({
  listPasskeys: vi.fn(),
  deletePasskey: vi.fn(),
  updatePasskey: vi.fn(),
  getTwoFactorStatus: vi.fn(),
  setupTwoFactor: vi.fn(),
  enableTwoFactor: vi.fn(),
  disableTwoFactor: vi.fn(),
  regenerateBackupCodes: vi.fn(),
  registerPasskey: vi.fn(),
  confirm: vi.fn(),
}));

// The section reaches the network only through AuthService; mocking it keeps
// the real query/mutation hooks (useTwoFactorQueries, useProfileQueries) in
// the test rather than stubbing the layer under test.
vi.mock('../../../../api/auth.service', () => ({
  AuthService: {
    listPasskeys: (...args: unknown[]) => mocks.listPasskeys(...args),
    deletePasskey: (...args: unknown[]) => mocks.deletePasskey(...args),
    updatePasskey: (...args: unknown[]) => mocks.updatePasskey(...args),
    getTwoFactorStatus: (...args: unknown[]) => mocks.getTwoFactorStatus(...args),
    setupTwoFactor: (...args: unknown[]) => mocks.setupTwoFactor(...args),
    enableTwoFactor: (...args: unknown[]) => mocks.enableTwoFactor(...args),
    disableTwoFactor: (...args: unknown[]) => mocks.disableTwoFactor(...args),
    regenerateBackupCodes: (...args: unknown[]) => mocks.regenerateBackupCodes(...args),
  },
}));

// AuthProvider would perform a session refresh on mount; the section only needs
// the WebAuthn ceremony and the signed-in username.
vi.mock('../../../../auth/AuthContext', () => ({
  useAuth: () => ({
    registerPasskey: (...args: unknown[]) => mocks.registerPasskey(...args),
    user: { username: 'ada.guest', user_type: 'guest' },
  }),
}));

vi.mock('../../../../components/common/ConfirmProvider', () => ({
  useConfirm: () => (...args: unknown[]) => mocks.confirm(...args),
}));

import { SecuritySection } from './SecuritySection';

function renderSection() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return render(<SecuritySection />, { wrapper });
}

const passkey = (id: string, deviceName: string) => ({
  id,
  credential_id: `cred-${id}`,
  device_name: deviceName,
  created_at: '2026-07-01',
  last_used_at: undefined,
});

describe('SecuritySection', () => {
  beforeEach(() => {
    Object.values(mocks).forEach((mock) => mock.mockReset());
    mocks.listPasskeys.mockResolvedValue([]);
    mocks.getTwoFactorStatus.mockResolvedValue({ enabled: false, backup_codes_remaining: 0 });
    mocks.confirm.mockResolvedValue(true);
    // jsdom has no WebAuthn; without this the section correctly reports the
    // browser as unsupported (asserted in its own test below).
    vi.stubGlobal('PublicKeyCredential', function PublicKeyCredentialStub() {});
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
  });

  // Both loads render their own ErrorState + retry, so each must opt out of
  // the client's global toast or one failure would notify twice.
  it('asks the service to skip the global toast for the loads it renders itself', async () => {
    renderSection();

    await waitFor(() => {
      expect(mocks.listPasskeys).toHaveBeenCalledWith({ suppressApiNotification: true });
      expect(mocks.getTwoFactorStatus).toHaveBeenCalledWith({ suppressApiNotification: true });
    });
  });

  it('shows all three credentials the guest can control', async () => {
    renderSection();

    // The two-factor cards render only once the status query settles; the
    // passkeys card is independent of it.
    expect(await screen.findByRole('region', { name: 'Passkeys' })).toBeTruthy();
    expect(await screen.findByRole('region', { name: 'Authenticator app' })).toBeTruthy();
    expect(screen.getByRole('region', { name: 'Backup codes' })).toBeTruthy();
  });

  // Recovery codes are minted by the 2FA enable call and reissued only against
  // a live TOTP code, so offering the button with 2FA off would be a dead end.
  it('does not offer to generate backup codes before the authenticator app is set up', async () => {
    renderSection();

    expect(await screen.findByText(/backup codes when you set up an authenticator app/i)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Generate new codes' })).toBeNull();
  });

  it('warns when the guest is running low on recovery codes', async () => {
    mocks.getTwoFactorStatus.mockResolvedValue({ enabled: true, backup_codes_remaining: 1 });

    renderSection();

    expect(await screen.findByText(/Only 1 backup code left/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Generate new codes' })).toBeTruthy();
  });

  // The count alone cannot tell a guest whether the codes they have saved are
  // the live set; the issue date can.
  it('says when the current set of recovery codes was issued', async () => {
    mocks.getTwoFactorStatus.mockResolvedValue({
      enabled: true,
      backup_codes_remaining: 8,
      backup_codes_generated_at: '2026-08-12T04:30:00Z',
    });

    renderSection();

    expect(await screen.findByText(/This set was issued on/)).toBeTruthy();
    expect(screen.getByText(/Aug 12, 2026/)).toBeTruthy();
  });

  // The issuing event ages out with the audit partitions. Saying so beats
  // showing nothing, and beats inventing a date.
  it('admits it when the issue date is no longer on record', async () => {
    mocks.getTwoFactorStatus.mockResolvedValue({
      enabled: true,
      backup_codes_remaining: 8,
      backup_codes_generated_at: null,
    });

    renderSection();

    expect(await screen.findByText(/no longer have a record of when this set was issued/)).toBeTruthy();
    expect(screen.queryByText(/This set was issued on/)).toBeNull();
  });

  it('tells the guest when every recovery code is spent', async () => {
    mocks.getTwoFactorStatus.mockResolvedValue({ enabled: true, backup_codes_remaining: 0 });

    renderSection();

    expect(await screen.findByText(/used every backup code/i)).toBeTruthy();
  });

  it('lists saved passkeys', async () => {
    mocks.listPasskeys.mockResolvedValue([passkey('1', 'Ada iPhone'), passkey('2', 'Work laptop')]);

    renderSection();

    expect(await screen.findByText('Ada iPhone')).toBeTruthy();
    expect(screen.getByText('Work laptop')).toBeTruthy();
    expect(screen.getByText('2 saved')).toBeTruthy();
  });

  // `ensure_step_up` refuses to mint a passkey from a bare session, so the
  // ceremony must not start until the guest has re-authenticated.
  it('asks the guest to confirm before starting the passkey ceremony', async () => {
    renderSection();

    fireEvent.click(await screen.findByRole('button', { name: 'Add a passkey' }));

    expect(await screen.findByText('Confirm it is you')).toBeTruthy();
    expect(mocks.registerPasskey).not.toHaveBeenCalled();
    expect(screen.getByRole('button', { name: 'Continue' }).hasAttribute('disabled')).toBe(true);
  });

  it('registers a passkey with the password the guest re-entered', async () => {
    mocks.registerPasskey.mockResolvedValue(undefined);

    renderSection();

    fireEvent.click(await screen.findByRole('button', { name: 'Add a passkey' }));
    fireEvent.change(await screen.findByLabelText('Your password'), {
      target: { value: 'correct horse battery staple' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));

    await waitFor(() =>
      expect(mocks.registerPasskey).toHaveBeenCalledWith('ada.guest', {
        password: 'correct horse battery staple',
        totpCode: undefined,
      }),
    );
  });

  // A wrong password is a retry, and the field to retry in is in the dialog —
  // so the failure belongs there, not in a toast behind a closed dialog.
  it('keeps the dialog open and shows why, when the confirmation is rejected', async () => {
    mocks.registerPasskey.mockRejectedValue(
      new APIError('Re-enter your password (or a two-factor code) to register a passkey.', 401),
    );

    renderSection();

    fireEvent.click(await screen.findByRole('button', { name: 'Add a passkey' }));
    fireEvent.change(await screen.findByLabelText('Your password'), {
      target: { value: 'wrong' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));

    expect(await screen.findByText(/Re-enter your password/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Continue' })).toBeTruthy();
  });

  // The API takes a TOTP code instead of the password, which matters for a
  // guest who signed in with Google and has no password to re-enter.
  it('offers the authenticator code as an alternative only when 2FA is on', async () => {
    renderSection();
    fireEvent.click(await screen.findByRole('button', { name: 'Add a passkey' }));
    await screen.findByLabelText('Your password');
    expect(screen.queryByLabelText('6-digit code')).toBeNull();

    cleanup();
    mocks.getTwoFactorStatus.mockResolvedValue({ enabled: true, backup_codes_remaining: 8 });
    mocks.registerPasskey.mockResolvedValue(undefined);
    renderSection();

    fireEvent.click(await screen.findByRole('button', { name: 'Add a passkey' }));
    fireEvent.change(await screen.findByLabelText('6-digit code'), { target: { value: '424242' } });
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));

    await waitFor(() =>
      expect(mocks.registerPasskey).toHaveBeenCalledWith('ada.guest', {
        password: undefined,
        totpCode: '424242',
      }),
    );
  });

  // The backend refuses an eleventh passkey, so the UI must not invite one.
  it('stops at the passkey limit the API enforces', async () => {
    mocks.listPasskeys.mockResolvedValue(
      Array.from({ length: 10 }, (_unused, index) => passkey(String(index), `Device ${index}`)),
    );

    renderSection();

    await screen.findByText('Device 0');
    expect(screen.getByRole('button', { name: 'Add a passkey' }).hasAttribute('disabled')).toBe(true);
    expect(screen.getByText(/maximum of 10 passkeys/i)).toBeTruthy();
  });

  it('explains itself instead of failing when the browser has no WebAuthn', async () => {
    vi.unstubAllGlobals();

    renderSection();

    expect(await screen.findByText(/does not support passkeys/i)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Add a passkey' }).hasAttribute('disabled')).toBe(true);
  });

  it('removes a passkey only after the guest confirms', async () => {
    mocks.listPasskeys.mockResolvedValue([passkey('1', 'Ada iPhone')]);
    mocks.confirm.mockResolvedValue(false);

    renderSection();

    fireEvent.click(await screen.findByRole('button', { name: 'Remove Ada iPhone' }));

    await waitFor(() => expect(mocks.confirm).toHaveBeenCalled());
    expect(mocks.deletePasskey).not.toHaveBeenCalled();
  });

  // The API returns the codes in plaintext exactly once, so this dialog is the
  // guest's only chance to save them.
  it('shows the recovery codes once, after the authenticator app is enabled', async () => {
    mocks.setupTwoFactor.mockResolvedValue({
      secret: 'JBSWY3DPEHPK3PXP',
      qr_code_url: 'otpauth://totp/Hotel:ada?secret=JBSWY3DPEHPK3PXP',
      challenge_code: 'challenge-1',
    });
    mocks.enableTwoFactor.mockResolvedValue({ message: 'ok', backup_codes: ['AAAA-1111', 'BBBB-2222'] });

    renderSection();

    const setupButton = await screen.findByRole('button', { name: 'Set up authenticator app' });
    expect(setupButton.hasAttribute('disabled')).toBe(true);
    fireEvent.click(setupButton);
    expect(mocks.setupTwoFactor).not.toHaveBeenCalled();
    fireEvent.change(screen.getByLabelText('Current Password'), { target: { value: ' existing password ' } });
    fireEvent.click(setupButton);

    const codeField = await screen.findByLabelText('6-digit code');
    fireEvent.change(codeField, { target: { value: '123456' } });
    fireEvent.click(screen.getByRole('button', { name: 'Turn on' }));

    expect(await screen.findByText('AAAA-1111')).toBeTruthy();
    expect(screen.getByText('BBBB-2222')).toBeTruthy();
    await waitFor(() =>
      expect(mocks.enableTwoFactor).toHaveBeenCalledWith('123456', 'challenge-1', ' existing password ', {
        suppressApiNotification: true,
      }),
    );
  });

  // The secret must never reach a third-party QR service: the code is drawn
  // in-page from the otpauth URI.
  it('draws the setup QR code locally rather than loading a remote image', async () => {
    mocks.setupTwoFactor.mockResolvedValue({
      secret: 'JBSWY3DPEHPK3PXP',
      qr_code_url: 'otpauth://totp/Hotel:ada?secret=JBSWY3DPEHPK3PXP',
      challenge_code: 'challenge-1',
    });

    const { container } = renderSection();

    const setupButton = await screen.findByRole('button', { name: 'Set up authenticator app' });
    expect(setupButton.hasAttribute('disabled')).toBe(true);
    fireEvent.click(setupButton);
    expect(mocks.setupTwoFactor).not.toHaveBeenCalled();
    fireEvent.change(screen.getByLabelText('Current Password'), { target: { value: ' existing password ' } });
    fireEvent.click(setupButton);

    await screen.findByText('JBSWY3DPEHPK3PXP');
    expect(container.ownerDocument.querySelector('svg[height="200"]')).toBeTruthy();
    expect(container.ownerDocument.querySelector('img[src*="chart.googleapis"]')).toBeNull();
  });

  it('requires current password and a fresh code before replacing the recovery codes', async () => {
    mocks.getTwoFactorStatus.mockResolvedValue({ enabled: true, backup_codes_remaining: 8 });
    mocks.regenerateBackupCodes.mockResolvedValue({ backup_codes: ['CCCC-3333'] });

    renderSection();

    fireEvent.click(await screen.findByRole('button', { name: 'Generate new codes' }));

    const generate = await screen.findByRole('button', { name: 'Generate' });
    expect(generate.hasAttribute('disabled')).toBe(true);

    fireEvent.change(screen.getByLabelText('6-digit code'), { target: { value: '654321' } });
    expect(generate.hasAttribute('disabled')).toBe(true);

    fireEvent.change(screen.getByLabelText('Current Password'), { target: { value: 'guest-secret' } });
    expect(generate.hasAttribute('disabled')).toBe(false);

    fireEvent.click(screen.getByRole('button', { name: 'Generate' }));

    await waitFor(() =>
      expect(mocks.regenerateBackupCodes).toHaveBeenCalledWith('654321', 'guest-secret', {
        suppressApiNotification: true,
      }),
    );
    expect(await screen.findByText('CCCC-3333')).toBeTruthy();
  });

  it('surfaces a failed load instead of showing an empty, working-looking panel', async () => {
    mocks.getTwoFactorStatus.mockRejectedValue(new Error('boom'));

    renderSection();

    expect(await screen.findByText('We could not load your two-factor settings.')).toBeTruthy();
  });

  it('requires step-up confirmation after the delete dialog to remove a passkey', async () => {
    mocks.listPasskeys.mockResolvedValue([passkey('1', 'Ada iPhone')]);
    mocks.confirm.mockResolvedValue(true);
    mocks.deletePasskey.mockResolvedValue(undefined);

    renderSection();

    fireEvent.click(await screen.findByRole('button', { name: 'Remove Ada iPhone' }));
    await waitFor(() => expect(mocks.confirm).toHaveBeenCalled());
    expect(mocks.deletePasskey).not.toHaveBeenCalled();

    fireEvent.change(await screen.findByLabelText('Your password'), {
      target: { value: 'guest-secret' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));

    await waitFor(() =>
      expect(mocks.deletePasskey).toHaveBeenCalledWith(
        '1',
        { password: 'guest-secret', totp_code: undefined },
        { suppressApiNotification: true },
      ),
    );
  });

  it('requires both current password and 2FA code to turn off the authenticator app', async () => {
    mocks.getTwoFactorStatus.mockResolvedValue({ enabled: true, backup_codes_remaining: 4 });
    mocks.disableTwoFactor.mockResolvedValue(undefined);

    renderSection();

    fireEvent.click(await screen.findByRole('button', { name: 'Turn off' }));
    const confirmOff = screen.getAllByRole('button', { name: 'Turn off' }).at(-1)!;
    expect(confirmOff.hasAttribute('disabled')).toBe(true);

    fireEvent.change(screen.getByLabelText('Current Password'), {
      target: { value: 'guest-secret' },
    });
    fireEvent.change(screen.getByLabelText('Code from your app, or a backup code'), {
      target: { value: '654321' },
    });
    expect(confirmOff.hasAttribute('disabled')).toBe(false);

    fireEvent.click(confirmOff);
    await waitFor(() =>
      expect(mocks.disableTwoFactor).toHaveBeenCalledWith('654321', 'guest-secret', {
        suppressApiNotification: true,
      }),
    );
  });
});
