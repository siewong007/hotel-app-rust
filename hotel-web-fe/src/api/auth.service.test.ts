import { describe, it, expect, vi, beforeEach } from 'vitest';
import { buildKyHttpError } from './testSupport/httpError';

// Mock the configured ky instance so no real HTTP happens.
const get = vi.fn();
const post = vi.fn();
const patch = vi.fn();
const del = vi.fn();
vi.mock('./client', async () => {
  const actual = await vi.importActual<typeof import('./client')>('./client');
  return {
    ...actual,
    api: {
      get: (...args: any[]) => get(...args),
      post: (...args: any[]) => post(...args),
      patch: (...args: any[]) => patch(...args),
      delete: (...args: any[]) => del(...args),
    },
  };
});

import { AuthService } from './auth.service';
import { APIError } from './client';
import { SKIP_API_NOTIFICATION_HEADER } from '../utils/apiNotifications';

/** The auth pages own their failure feedback (inline alerts / their own
 *  toasts), so every request below must carry the header that opts out of the
 *  client's global toast — otherwise one failure shows twice. */
const SKIP_NOTIFICATION_HEADERS = { [SKIP_API_NOTIFICATION_HEADER]: 'true' };

/** The two consents the API requires on every registration. */
const REQUIRED_CONSENTS = [
  { document: 'terms_of_service' as const, version: '2026-11-18', granted: true, locale: 'en' as const },
  { document: 'privacy_notice' as const, version: '2026-11-18', granted: true, locale: 'en' as const },
];

function mockJsonResponse(payload: unknown) {
  return { json: () => Promise.resolve(payload) };
}

/**
 * Unlike register/verifyEmail (which just `await api.post(...)` with no
 * `.json()` chain), loginWithGoogle/completeGuestProfile chain `.json<T>()`
 * onto the post() call. A bare `Promise.reject(...)` has no `.json` method,
 * so simulating an HTTPError on those methods needs the rejection to come
 * from the chained `.json()` call instead.
 */
function mockJsonRejection(error: unknown) {
  return { json: () => Promise.reject(error) };
}

/** A ky HTTPError as a real failed request throws it: body parsed onto
 *  `data`, response stream already consumed. See testSupport/httpError.ts. */
function buildHttpError(status: number, body: unknown, url = 'http://localhost/api/auth/register') {
  return buildKyHttpError(status, body, url);
}

describe('AuthService', () => {
  beforeEach(() => {
    get.mockReset();
    post.mockReset();
    patch.mockReset();
    del.mockReset();
  });


  describe('lookupLoginIdentifier', () => {
    it('posts username to auth/login/lookup and returns exists', async () => {
      post.mockReturnValue(mockJsonResponse({ exists: true }));

      const result = await AuthService.lookupLoginIdentifier('admin');

      expect(post).toHaveBeenCalledWith('auth/login/lookup', {
        json: { username: 'admin' },
        headers: SKIP_NOTIFICATION_HEADERS,
      });
      expect(result).toEqual({ exists: true });
    });

    it('wraps an HTTPError into an APIError', async () => {
      post.mockReturnValue(
        mockJsonRejection(
          buildHttpError(429, { error: 'Too many login attempts' }, 'http://localhost/api/auth/login/lookup')
        )
      );

      try {
        await AuthService.lookupLoginIdentifier('admin');
        throw new Error('expected lookup to fail');
      } catch (error) {
        expect(error).toBeInstanceOf(APIError);
        expect((error as APIError).message).toBe('Too many login attempts');
      }
    });
  });

  describe('register', () => {
    it('posts the registration payload as json to auth/register', async () => {
      const data = {
        username: 'newuser',
        password: 'hunter22',
        first_name: 'New',
        last_name: 'User',
        phone: '0123456789',
        consents: REQUIRED_CONSENTS,
        marketing_opt_in: false,
      };
      post.mockReturnValue(Promise.resolve(undefined));

      await AuthService.register(data);

      expect(post).toHaveBeenCalledWith('auth/register', {
        json: data,
        headers: SKIP_NOTIFICATION_HEADERS,
      });
    });

    it('merges the Turnstile token and the skip-notification header when challenged', async () => {
      const data = {
        username: 'newuser',
        password: 'hunter22',
        first_name: 'New',
        last_name: 'User',
        phone: '0123456789',
        consents: REQUIRED_CONSENTS,
        marketing_opt_in: false,
      };
      post.mockReturnValue(Promise.resolve(undefined));

      await AuthService.register(data, 'turnstile-token-123');

      expect(post).toHaveBeenCalledWith('auth/register', {
        json: data,
        headers: {
          'cf-turnstile-response': 'turnstile-token-123',
          [SKIP_API_NOTIFICATION_HEADER]: 'true',
        },
      });
    });

    it('wraps an HTTPError response into an APIError with the server message', async () => {
      post.mockReturnValue(Promise.reject(buildHttpError(409, { error: 'Username already taken' })));

      await expect(
        AuthService.register({
          username: 'dupe',
          password: 'hunter22',
          first_name: 'New',
          last_name: 'User',
          phone: '0123456789',
          consents: REQUIRED_CONSENTS,
          marketing_opt_in: false,
        }),
      ).rejects.toMatchObject({
        name: 'APIError',
        message: 'Username already taken',
        statusCode: 409,
      });
    });

    it('falls back to a generic message when the error is not an HTTPError', async () => {
      post.mockReturnValue(Promise.reject(new Error('network down')));

      await expect(
        AuthService.register({
          username: 'x',
          password: 'hunter22',
          first_name: 'X',
          last_name: 'Y',
          phone: '0123456789',
          consents: REQUIRED_CONSENTS,
          marketing_opt_in: false,
        }),
      ).rejects.toMatchObject({ name: 'APIError', message: 'Registration failed' });
    });
  });

  describe('loginWithGoogle', () => {
    it('posts the credential as json to auth/google', async () => {
      const authResponse = {
        access_token: 'tok_abc',
        user: { id: '1', username: 'guest@example.com', email: 'guest@example.com', is_active: true, created_at: 'x', updated_at: 'x' },
        roles: ['guest'],
        permissions: [],
        route_policies: [],
        is_first_login: true,
        profile_complete: false,
        missing_profile_fields: ['first_name', 'last_name', 'phone'],
      };
      post.mockReturnValue(mockJsonResponse(authResponse));

      const result = await AuthService.loginWithGoogle('google-id-token');

      expect(post).toHaveBeenCalledWith('auth/google', {
        json: { credential: 'google-id-token' },
        headers: SKIP_NOTIFICATION_HEADERS,
      });
      expect(result).toEqual(authResponse);
    });

    it('sends the registration consents with a first-time Google sign-in', async () => {
      const authResponse = {
        access_token: 'tok_abc',
        user: { id: '1', username: 'guest@example.com', email: 'guest@example.com', is_active: true, created_at: 'x', updated_at: 'x' },
        roles: ['guest'],
        permissions: [],
        route_policies: [],
        is_first_login: true,
        profile_complete: false,
        missing_profile_fields: ['first_name'],
      };
      post.mockReturnValue(mockJsonResponse(authResponse));

      await AuthService.loginWithGoogle('google-id-token', {
        consents: REQUIRED_CONSENTS,
        marketing_opt_in: false,
      });

      expect(post).toHaveBeenCalledWith('auth/google', {
        json: {
          credential: 'google-id-token',
          consents: REQUIRED_CONSENTS,
          marketing_opt_in: false,
        },
        headers: SKIP_NOTIFICATION_HEADERS,
      });
    });

    it('wraps an HTTPError into an APIError with the server message (e.g. 503 when unconfigured)', async () => {
      post.mockReturnValue(mockJsonRejection(buildHttpError(503, { error: 'Google sign-in is not configured' })));

      let caught: unknown;
      try {
        await AuthService.loginWithGoogle('google-id-token');
      } catch (error) {
        caught = error;
      }

      expect(caught).toBeInstanceOf(APIError);
      expect(caught).toMatchObject({ message: 'Google sign-in is not configured', statusCode: 503 });
    });
  });

  describe('completeGuestProfile', () => {
    it('posts the profile fields as json to profile/complete', async () => {
      const input = { first_name: 'New', last_name: 'Guest', phone: '0123456789' };
      const profile = {
        id: 1,
        username: 'guest@example.com',
        email: 'guest@example.com',
        email_configured: true,
        is_verified: true,
        created_at: 'x',
        updated_at: 'x',
        profile_complete: true,
        missing_profile_fields: [],
      };
      post.mockReturnValue(mockJsonResponse(profile));

      const result = await AuthService.completeGuestProfile(input);

      expect(post).toHaveBeenCalledWith('profile/complete', {
        json: input,
        headers: SKIP_NOTIFICATION_HEADERS,
      });
      expect(result).toEqual(profile);
    });

    it('wraps an HTTPError into an APIError with the server message', async () => {
      post.mockReturnValue(mockJsonRejection(buildHttpError(400, { error: 'Invalid phone number' })));

      await expect(
        AuthService.completeGuestProfile({ first_name: 'A', last_name: 'B', phone: 'bad' }),
      ).rejects.toMatchObject({ name: 'APIError', message: 'Invalid phone number', statusCode: 400 });
    });
  });

  describe('verifyEmail', () => {
    it('posts the token as json to auth/verify-email', async () => {
      post.mockReturnValue(Promise.resolve(undefined));

      await AuthService.verifyEmail('tok_123');

      expect(post).toHaveBeenCalledWith('auth/verify-email', {
        json: { token: 'tok_123' },
        headers: SKIP_NOTIFICATION_HEADERS,
      });
    });

    it('wraps an HTTPError into an APIError', async () => {
      post.mockReturnValue(Promise.reject(buildHttpError(400, { error: 'Invalid or expired token' })));

      let caught: unknown;
      try {
        await AuthService.verifyEmail('bad-token');
      } catch (error) {
        caught = error;
      }

      expect(caught).toBeInstanceOf(APIError);
      expect(caught).toMatchObject({ message: 'Invalid or expired token', statusCode: 400 });
    });
  });

  describe('getHealth', () => {
    it('calls GET health', async () => {
      get.mockReturnValue(mockJsonResponse({ status: 'ok' }));

      const result = await AuthService.getHealth();

      expect(get).toHaveBeenCalledWith('health');
      expect(result).toEqual({ status: 'ok' });
    });
  });

  describe('getWebSocketStatus', () => {
    it('calls GET ws/status', async () => {
      const status = { status: 'ok', protocol: 'wss', endpoint: '/ws', message: 'ready' };
      get.mockReturnValue(mockJsonResponse(status));

      const result = await AuthService.getWebSocketStatus();

      expect(get).toHaveBeenCalledWith('ws/status');
      expect(result).toEqual(status);
    });
  });

  describe('getAccessSnapshot', () => {
    it('calls GET auth/access', async () => {
      const snapshot = { roles: ['admin'], permissions: ['bookings:manage'], route_policies: [] };
      get.mockReturnValue(mockJsonResponse(snapshot));

      const result = await AuthService.getAccessSnapshot();

      expect(get).toHaveBeenCalledWith('auth/access');
      expect(result).toEqual(snapshot);
    });
  });

  describe('listPasskeys', () => {
    it('calls GET profile/passkeys', async () => {
      const passkeys = [{ id: '1', credential_id: 'cred', created_at: 'x' }];
      get.mockReturnValue(mockJsonResponse(passkeys));

      const result = await AuthService.listPasskeys();

      expect(get).toHaveBeenCalledWith('profile/passkeys', undefined);
      expect(result).toEqual(passkeys);
    });

    // Callers that render the failure inline (guest SecuritySection) opt out
    // of the client's global toast; staff callers keep it.
    it('opts out of the global error toast only when the caller asks for it', async () => {
      get.mockReturnValue(mockJsonResponse([]));

      await AuthService.listPasskeys({ suppressApiNotification: true });

      expect(get).toHaveBeenCalledWith('profile/passkeys', {
        headers: SKIP_NOTIFICATION_HEADERS,
      });
    });
  });

  describe('updatePasskey', () => {
    it('patches profile/passkeys/<id> with the input as json', async () => {
      patch.mockReturnValue(Promise.resolve(undefined));

      await AuthService.updatePasskey('pk1', { device_name: 'iPhone' });

      expect(patch).toHaveBeenCalledWith('profile/passkeys/pk1', { json: { device_name: 'iPhone' } });
    });
  });

  describe('deletePasskey', () => {
    it('calls DELETE profile/passkeys/<id>', async () => {
      del.mockReturnValue(Promise.resolve(undefined));

      await AuthService.deletePasskey('pk1');

      expect(del).toHaveBeenCalledWith('profile/passkeys/pk1', undefined);
    });

    it('sends step-up credentials when provided', async () => {
      del.mockReturnValue(Promise.resolve(undefined));

      await AuthService.deletePasskey('pk1', { password: 'secret', totp_code: '123456' });

      expect(del).toHaveBeenCalledWith('profile/passkeys/pk1', {
        json: { password: 'secret', totp_code: '123456' },
      });
    });

    it('sends the skip-notification header only when asked', async () => {
      del.mockReturnValue(Promise.resolve(undefined));

      await AuthService.deletePasskey('pk1', undefined, { suppressApiNotification: true });
      expect(del).toHaveBeenCalledWith('profile/passkeys/pk1', {
        headers: SKIP_NOTIFICATION_HEADERS,
      });
    });
  });

  describe('listSessions', () => {
    it('calls GET profile/sessions', async () => {
      const sessions = [{ id: 's1', created_at: 'x', expires_at: 'y', is_current: true }];
      get.mockReturnValue(mockJsonResponse(sessions));

      const result = await AuthService.listSessions();

      expect(get).toHaveBeenCalledWith('profile/sessions', undefined);
      expect(result).toEqual(sessions);
    });

    // The suppression is opt-in per call: staff UserProfilePage calls with no
    // options and must keep the global toast.
    it('sends the skip-notification header only when asked', async () => {
      get.mockReturnValue(mockJsonResponse([]));

      await AuthService.listSessions({ suppressApiNotification: true });
      expect(get).toHaveBeenCalledWith('profile/sessions', {
        headers: SKIP_NOTIFICATION_HEADERS,
      });

      get.mockClear();
      await AuthService.listSessions();
      expect(get).toHaveBeenCalledWith('profile/sessions', undefined);
    });
  });

  describe('revokeSession', () => {
    it('calls DELETE profile/sessions/<id>', async () => {
      del.mockReturnValue(Promise.resolve(undefined));

      await AuthService.revokeSession('s1');

      expect(del).toHaveBeenCalledWith('profile/sessions/s1', undefined);
    });

    it('sends the skip-notification header only when asked', async () => {
      del.mockReturnValue(Promise.resolve(undefined));

      await AuthService.revokeSession('s1', { suppressApiNotification: true });
      expect(del).toHaveBeenCalledWith('profile/sessions/s1', {
        headers: SKIP_NOTIFICATION_HEADERS,
      });
    });
  });

  describe('setupTwoFactor', () => {
    it('posts the existing account password to profile/2fa/setup', async () => {
      const setup = {
        secret: 'abc',
        qr_code_url: 'data:...',
        challenge_code: 'c'.repeat(64),
      };
      post.mockReturnValue(mockJsonResponse(setup));

      const result = await AuthService.setupTwoFactor(' existing password ');

      expect(post).toHaveBeenCalledWith('profile/2fa/setup', { json: { password: ' existing password ' } });
      expect(result).toEqual(setup);
    });
  });

  describe('enableTwoFactor', () => {
    it('posts the code and setup challenge, returning the minted backup codes', async () => {
      const enable = { message: '2FA enabled successfully', backup_codes: ['a-b', 'c-d'] };
      post.mockReturnValue(mockJsonResponse(enable));

      const challenge = 'c'.repeat(64);
      const result = await AuthService.enableTwoFactor('123456', challenge, ' existing password ');

      expect(post).toHaveBeenCalledWith('profile/2fa/enable', {
        json: { code: '123456', challenge_code: challenge, password: ' existing password ' },
      });
      expect(result).toEqual(enable);
    });
  });

  describe('disableTwoFactor', () => {
    it('posts the code and password as json to profile/2fa/disable', async () => {
      post.mockReturnValue(Promise.resolve(undefined));

      await AuthService.disableTwoFactor('123456', 'secret-pass');

      expect(post).toHaveBeenCalledWith('profile/2fa/disable', {
        json: { code: '123456', password: 'secret-pass' },
      });
    });

    it('omits password when absent', async () => {
      post.mockReturnValue(Promise.resolve(undefined));

      await AuthService.disableTwoFactor('123456');

      expect(post).toHaveBeenCalledWith('profile/2fa/disable', { json: { code: '123456' } });
    });
  });

  describe('getTwoFactorStatus', () => {
    it('calls GET auth/2fa/status', async () => {
      const status = { enabled: true, backup_codes_remaining: 5 };
      get.mockReturnValue(mockJsonResponse(status));

      const result = await AuthService.getTwoFactorStatus();

      expect(get).toHaveBeenCalledWith('auth/2fa/status', undefined);
      expect(result).toEqual(status);
    });

    it('opts out of the global error toast only when the caller asks for it', async () => {
      get.mockReturnValue(mockJsonResponse({ enabled: false, backup_codes_remaining: 0 }));

      await AuthService.getTwoFactorStatus({ suppressApiNotification: true });

      expect(get).toHaveBeenCalledWith('auth/2fa/status', {
        headers: SKIP_NOTIFICATION_HEADERS,
      });
    });
  });

  describe('regenerateBackupCodes', () => {
    it('posts the code as json to auth/2fa/regenerate-backup-codes', async () => {
      const codes = { backup_codes: ['a', 'b'] };
      post.mockReturnValue(mockJsonResponse(codes));

      const result = await AuthService.regenerateBackupCodes('123456', 'secret-pass');

      expect(post).toHaveBeenCalledWith('auth/2fa/regenerate-backup-codes', {
        json: { code: '123456', password: 'secret-pass' },
      });
      expect(result).toEqual(codes);
    });
  });

  describe('resendVerification & acceptInvite', () => {
    it('posts email to auth/resend-verification with skip-notification header', async () => {
      post.mockReturnValue(Promise.resolve(undefined));

      await AuthService.resendVerification('guest@example.com', 'ts_token');

      expect(post).toHaveBeenCalledWith('auth/resend-verification', {
        json: { email: 'guest@example.com' },
        headers: {
          'cf-turnstile-response': 'ts_token',
          ...SKIP_NOTIFICATION_HEADERS,
        },
      });
    });

    it('posts token and password to auth/accept-invite with skip-notification header', async () => {
      post.mockReturnValue(Promise.resolve(undefined));

      await AuthService.acceptInvite('inv_abc', 'NewPass123!');

      expect(post).toHaveBeenCalledWith('auth/accept-invite', {
        json: { token: 'inv_abc', password: 'NewPass123!' },
        headers: SKIP_NOTIFICATION_HEADERS,
      });
    });
  });
});
