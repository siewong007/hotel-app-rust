import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  refreshAccessToken: vi.fn(),
  getSessionHint: vi.fn(),
  apiPost: vi.fn(),
  getUserProfile: vi.fn(),
  getAccessSnapshot: vi.fn(),
  listPasskeys: vi.fn(),
  loginWithGoogle: vi.fn(),
  register: vi.fn(),
  disableGoogleAutoSelect: vi.fn(),
  trackPendingLogout: vi.fn(),
  replaceDocumentLocation: vi.fn(),
}));

// Google keeps an account association of its own, independent of our session.
vi.mock('../features/auth/components/GoogleSignInButton', () => ({
  disableGoogleAutoSelect: () => mocks.disableGoogleAutoSelect(),
}));

// jsdom's location.replace cannot be spied on; AuthContext leaves the page
// through this seam instead.
vi.mock('../utils/documentLocation', () => ({
  replaceDocumentLocation: (href: string) => mocks.replaceDocumentLocation(href),
}));

// AuthContext talks to the network only through these two modules — mock both
// wholesale so no real HTTP is ever attempted (per repo test convention).
// APIError is re-implemented here (not imported from the real module) so that
// `error instanceof APIError` inside AuthContext.tsx checks against the SAME
// class the test constructs instances of below.
vi.mock('../api/client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../api/client')>();
  class APIError extends Error {
    statusCode?: number;
    details?: unknown;
    constructor(message: string, statusCode?: number, details?: unknown) {
      super(message);
      this.name = 'APIError';
      this.statusCode = statusCode;
      this.details = details;
    }
  }
  return {
    api: { post: (...args: unknown[]) => mocks.apiPost(...args) },
    clearStoredAuth: actual.clearStoredAuth,
    refreshAccessToken: (...args: unknown[]) => mocks.refreshAccessToken(...args),
    trackPendingLogout: (...args: unknown[]) => mocks.trackPendingLogout(...args),
    APIError,
    // Faithful replica of the real helper — ky parks the parsed error body on
    // `error.data` after consuming the stream; non-object bodies normalize to
    // {}. The login/register catches below read it for the rethrown APIError's
    // `details`.
    readErrorData: (error: { data?: unknown }) => {
      const body: unknown = error.data;
      return typeof body === 'object' && body !== null && !Array.isArray(body) ? body : {};
    },
  };
});

vi.mock('../api/auth.service', () => ({
  AuthService: {
    getAccessSnapshot: (...args: unknown[]) => mocks.getAccessSnapshot(...args),
    getSessionHint: (...args: unknown[]) => mocks.getSessionHint(...args),
    listPasskeys: (...args: unknown[]) => mocks.listPasskeys(...args),
    loginWithGoogle: (...args: unknown[]) => mocks.loginWithGoogle(...args),
    register: (...args: unknown[]) => mocks.register(...args),
  },
}));

vi.mock('../api/users.service', () => ({
  UsersService: {
    getUserProfile: (...args: unknown[]) => mocks.getUserProfile(...args),
  },
}));

import { APIError } from '../api/client';
import { buildKyHttpError } from '../api/testSupport/httpError';
import { isTwoFactorEnrollmentRequired } from '../features/auth/twoFactorEnrollment';
import { getPortalToken, setPortalToken } from '../features/guest-portal/api/portalTokenStore';
import {
  getBookingAccessToken,
  setBookingAccessToken,
} from '../features/guest-portal/api/bookingAccessTokenStore';
import { storage } from '../utils/storage';
import { AuthProvider, useAuth } from './AuthContext';

function createLocalStorageStub() {
  const store = new Map<string, string>();
  return {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => {
      store.set(key, value);
    },
    removeItem: (key: string) => {
      store.delete(key);
    },
    clear: () => {
      store.clear();
    },
  };
}

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: { retry: false, refetchOnWindowFocus: false },
      mutations: { retry: false },
    },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>{children}</AuthProvider>
    </QueryClientProvider>
  );
  return { queryClient, wrapper };
}

const userProfile = {
  id: 42,
  username: 'jdoe',
  email: 'jdoe@example.com',
  email_configured: true,
  is_verified: true,
  user_type: 'staff' as const,
  full_name: 'Jane Doe',
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

const accessSnapshot = {
  roles: ['front_desk'],
  permissions: ['bookings:read', 'rooms:manage'],
  route_policies: [],
};

/** Drives the session-bootstrap effect to a fully authenticated result. */
async function renderAuthenticated() {
  mocks.refreshAccessToken.mockResolvedValue({ access_token: 'access-123' });
  mocks.getUserProfile.mockResolvedValue(userProfile);
  mocks.getAccessSnapshot.mockResolvedValue(accessSnapshot);

  const { wrapper, queryClient } = createWrapper();
  const { result } = renderHook(() => useAuth(), { wrapper });
  await waitFor(() => expect(result.current.isLoading).toBe(false));
  return { result, queryClient };
}

describe('AuthContext', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageStub());
    storage.clear();
    mocks.refreshAccessToken.mockReset();
    mocks.getSessionHint.mockReset();
    mocks.getSessionHint.mockResolvedValue({ signed_in: true });
    mocks.apiPost.mockReset();
    mocks.getUserProfile.mockReset();
    mocks.getAccessSnapshot.mockReset();
    mocks.listPasskeys.mockReset();
    mocks.listPasskeys.mockResolvedValue([]);
    mocks.loginWithGoogle.mockReset();
    mocks.register.mockReset();
    mocks.trackPendingLogout.mockReset();
    mocks.replaceDocumentLocation.mockReset();
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
  });

  describe('session bootstrap on mount', () => {
    it('authenticates with the returned user when the refresh cookie resolves', async () => {
      const { result } = await renderAuthenticated();

      expect(result.current.isAuthenticated).toBe(true);
      expect(result.current.user?.username).toBe('jdoe');
      expect(result.current.user?.user_type).toBe('admin'); // 'staff' normalizes to 'admin'
      expect(result.current.roles).toEqual(['front_desk']);
      expect(result.current.permissions).toEqual(['bookings:read', 'rooms:manage']);
      expect(result.current.accessToken).toBe('access-123');
    });

    it('caches the restored user/roles/permissions in storage', async () => {
      await renderAuthenticated();

      expect(JSON.parse(localStorage.getItem('roles') ?? 'null')).toEqual(['front_desk']);
      expect(JSON.parse(localStorage.getItem('permissions') ?? 'null')).toEqual([
        'bookings:read',
        'rooms:manage',
      ]);
    });

    it('remains unauthenticated without crashing when there is no valid refresh cookie', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);

      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });

      await waitFor(() => expect(result.current.isLoading).toBe(false));

      expect(result.current.isAuthenticated).toBe(false);
      expect(result.current.user).toBeNull();
      expect(mocks.getUserProfile).not.toHaveBeenCalled();
    });

    it('skips POST /auth/refresh when no cached user exists and session-hint reports signed_out', async () => {
      mocks.getSessionHint.mockResolvedValue({ signed_in: false });

      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });

      await waitFor(() => expect(result.current.isLoading).toBe(false));

      expect(result.current.isAuthenticated).toBe(false);
      expect(mocks.getSessionHint).toHaveBeenCalledTimes(1);
      expect(mocks.refreshAccessToken).not.toHaveBeenCalled();
    });

    it('remains unauthenticated without crashing when the post-refresh profile probe fails', async () => {
      mocks.refreshAccessToken.mockResolvedValue({ access_token: 'access-123' });
      mocks.getUserProfile.mockRejectedValue(new Error('401 Unauthorized'));
      mocks.getAccessSnapshot.mockResolvedValue(accessSnapshot);

      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });

      await waitFor(() => expect(result.current.isLoading).toBe(false));

      expect(result.current.isAuthenticated).toBe(false);
      expect(result.current.user).toBeNull();
    });
  });

  describe('permission helper semantics', () => {
    it('matches an exact <resource>:<action> permission', async () => {
      const { result } = await renderAuthenticated();
      expect(result.current.hasPermission('bookings:read')).toBe(true);
    });

    it('normalizes case and surrounding whitespace before matching', async () => {
      const { result } = await renderAuthenticated();
      expect(result.current.hasPermission(' Bookings:READ ')).toBe(true);
    });

    it('implies every action of a resource from "<resource>:manage"', async () => {
      const { result } = await renderAuthenticated();
      expect(result.current.hasPermission('rooms:delete')).toBe(true);
      expect(result.current.hasPermission('rooms:update')).toBe(true);
      expect(result.current.hasPermission('rooms:manage')).toBe(true);
    });

    it('denies by default when neither the exact permission nor "manage" is granted', async () => {
      const { result } = await renderAuthenticated();
      expect(result.current.hasPermission('ledger:read')).toBe(false);
      expect(result.current.hasPermission('bookings:delete')).toBe(false);
    });

    it('denies a permission string with no resource:action shape', async () => {
      const { result } = await renderAuthenticated();
      expect(result.current.hasPermission('rooms')).toBe(false);
    });

    it('matches roles case-insensitively and denies roles that were not granted', async () => {
      const { result } = await renderAuthenticated();
      expect(result.current.hasRole('front_desk')).toBe(true);
      expect(result.current.hasRole('FRONT_DESK')).toBe(true);
      expect(result.current.hasRole('admin')).toBe(false);
    });

    it('denies every permission and role before any session is established', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      expect(result.current.hasPermission('bookings:read')).toBe(false);
      expect(result.current.hasRole('front_desk')).toBe(false);
    });
  });

  describe('loginWithPasskey', () => {
    /** A minimal WebAuthn assertion of the shape navigator.credentials.get resolves. */
    function stubPasskeyAssertion() {
      const bytes = (n: number) => new Uint8Array([n, n + 1, n + 2]).buffer;
      vi.stubGlobal('navigator', {
        ...globalThis.navigator,
        credentials: {
          get: vi.fn().mockResolvedValue({
            id: 'credential-id',
            rawId: bytes(1),
            type: 'public-key',
            response: {
              clientDataJSON: bytes(4),
              authenticatorData: bytes(7),
              signature: bytes(10),
              userHandle: null,
            },
          }),
        },
      });
    }

    function passkeyResponses() {
      // start -> challenge, finish -> the same AuthResponse shape every door returns.
      mocks.apiPost.mockImplementation((path: string) => ({
        json: async () =>
          path === 'auth/passkey/login/start'
            ? { challenge: btoa('challenge'), allowCredentials: [{ id: 'Y3JlZA', type: 'public-key' }] }
            : {
                access_token: 'passkey-access-1',
                user: { id: '7', username: 'clerk', email: 'clerk@example.com', is_active: true },
                roles: ['front_desk'],
                permissions: ['bookings:read'],
                route_policies: [],
                is_first_login: false,
                profile_complete: true,
                missing_profile_fields: [],
              },
      }));
    }

    // Regression: this path used to hand-roll the session write-through and had
    // drifted from applyAuthSession, leaving the previous account's
    // command-palette history readable after a passkey sign-in on a shared
    // machine. Reverting loginWithPasskey to its own copy fails this assertion.
    it('clears the previous account command-palette history', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      stubPasskeyAssertion();
      passkeyResponses();

      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      localStorage.setItem('cmdRecents', JSON.stringify([{ label: 'Booking 4021' }]));

      await act(async () => {
        await result.current.loginWithPasskey('clerk');
      });

      expect(result.current.isAuthenticated).toBe(true);
      expect(localStorage.getItem('cmdRecents')).toBeNull();
    });

    it('clears previous portal, booking-access, and notification tokens when applying a new session', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      stubPasskeyAssertion();
      passkeyResponses();

      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      window.sessionStorage.clear();
      setPortalToken('stale-portal-token', '2999-01-01T00:00:00Z', '101');
      setBookingAccessToken('stale-booking-token');
      localStorage.setItem('notificationHistory', JSON.stringify({ guest: [{ id: 1 }] }));

      await act(async () => {
        await result.current.loginWithPasskey('clerk');
      });

      expect(getPortalToken()).toBeNull();
      expect(getBookingAccessToken()).toBeNull();
      expect(localStorage.getItem('notificationHistory')).toBeNull();
    });

    it('authenticates and reports whether this is a first login', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      stubPasskeyAssertion();
      passkeyResponses();

      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      let isFirstLogin: boolean | undefined;
      await act(async () => {
        isFirstLogin = await result.current.loginWithPasskey('clerk');
      });

      expect(isFirstLogin).toBe(false);
      expect(result.current.user?.username).toBe('clerk');
      expect(result.current.roles).toEqual(['front_desk']);
    });
  });

  describe('loginWithGoogle', () => {
    it('authenticates and populates the user with the profile completion status', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      mocks.loginWithGoogle.mockResolvedValue({
        access_token: 'google-access-1',
        user: { id: '99', username: 'guest@example.com', email: 'guest@example.com', is_active: true },
        roles: ['guest'],
        permissions: [],
        route_policies: [],
        is_first_login: true,
        profile_complete: false,
        missing_profile_fields: ['first_name', 'last_name', 'phone'],
      });

      await act(async () => {
        await result.current.loginWithGoogle('google-id-token');
      });

      expect(mocks.loginWithGoogle).toHaveBeenCalledWith('google-id-token');
      expect(result.current.isAuthenticated).toBe(true);
      expect(result.current.user?.username).toBe('guest@example.com');
      expect(result.current.user?.profile_complete).toBe(false);
      expect(result.current.user?.missing_profile_fields).toEqual([
        'first_name',
        'last_name',
        'phone',
      ]);
    });

    it('defaults profile_complete to true when the backend omits it', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      mocks.loginWithGoogle.mockResolvedValue({
        access_token: 'google-access-2',
        user: { id: '100', username: 'admin@example.com', email: 'admin@example.com', is_active: true },
        roles: ['front_desk'],
        permissions: [],
        route_policies: [],
        is_first_login: false,
      });

      await act(async () => {
        await result.current.loginWithGoogle('google-id-token-2');
      });

      expect(result.current.user?.profile_complete).toBe(true);
      expect(result.current.user?.missing_profile_fields).toEqual([]);
    });

    it('surfaces a 503 as a status the caller can check without reading the message text', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      // The backend words this however it likes (see
      // hotel-app-be/src/services/google_identity.rs) — the message text here
      // is deliberately generic to prove the caller never has to parse it.
      mocks.loginWithGoogle.mockRejectedValue(
        new APIError('Google sign-in is currently unavailable', 503)
      );

      let caught: any;
      await act(async () => {
        try {
          await result.current.loginWithGoogle('google-id-token-3');
        } catch (err) {
          caught = err;
        }
      });

      expect(caught).toBeInstanceOf(APIError);
      expect(caught.statusCode).toBe(503);
    });
  });

  describe('login error shape', () => {
    // Pins the contract the sign-in page relies on: HTTP failures arrive as
    // APIError so guestErrorMessage passes the server's own message through
    // (and enrolment refusals still match on the stable body code), while a
    // transport failure stays a plain Error that collapses to the friendly
    // fallback instead of leaking ky noise like "Failed to fetch".
    async function renderAndLogin(rejection: unknown) {
      mocks.refreshAccessToken.mockResolvedValue(null);
      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      // ky's ResponsePromise rejects when .json() is awaited, not at post().
      mocks.apiPost.mockReturnValue({ json: () => Promise.reject(rejection) });

      let caught: any;
      await act(async () => {
        try {
          await result.current.login('jdoe', 'hunter2!');
        } catch (err) {
          caught = err;
        }
      });
      return caught;
    }

    it('rethrows an HTTP rejection as APIError carrying status, message and body', async () => {
      const caught = await renderAndLogin(
        buildKyHttpError(401, { error: 'Invalid credentials. 4 attempts remaining' })
      );

      expect(caught).toBeInstanceOf(APIError);
      expect(caught.statusCode).toBe(401);
      expect(caught.message).toBe('Invalid credentials. 4 attempts remaining');
      expect(caught.details).toEqual({ error: 'Invalid credentials. 4 attempts remaining' });
      expect(isTwoFactorEnrollmentRequired(caught)).toBe(false);
    });

    it('keeps a non-HTTP rejection a plain Error', async () => {
      const caught = await renderAndLogin(new TypeError('Failed to fetch'));

      expect(caught).toBeInstanceOf(Error);
      expect(caught).not.toBeInstanceOf(APIError);
      expect(caught.message).toBe('Failed to fetch');
    });

    it('carries the two-factor enrolment code on details for the stable-code check', async () => {
      const caught = await renderAndLogin(
        buildKyHttpError(403, {
          code: 'two_factor_enrollment_required',
          error: 'Two-factor enrolment is overdue',
        })
      );

      expect(caught).toBeInstanceOf(APIError);
      expect(isTwoFactorEnrollmentRequired(caught)).toBe(true);
    });
  });

  describe('register error shape', () => {
    it('passes the service APIError through untouched', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      const serviceError = new APIError('Username or email already registered', 409, {
        error: 'Username or email already registered',
      });
      mocks.register.mockRejectedValue(serviceError);

      let caught: any;
      await act(async () => {
        try {
          await result.current.register({
            username: 'jdoe',
            password: 'hunter2!',
            first_name: 'Jane',
            last_name: 'Doe',
            phone: '0123456789',
            consents: [],
            marketing_opt_in: false,
          });
        } catch (err) {
          caught = err;
        }
      });

      // Same object, not a copy — the page needs the original statusCode/details.
      expect(caught).toBe(serviceError);
      expect(caught.statusCode).toBe(409);
      expect(caught.message).toBe('Username or email already registered');
    });
  });

  describe('applyProfileUpdate', () => {
    it('flips profile_complete on the context user and writes through to storage', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      mocks.loginWithGoogle.mockResolvedValue({
        access_token: 'google-access-4',
        user: { id: '101', username: 'guest2@example.com', email: 'guest2@example.com', is_active: true },
        roles: ['guest'],
        permissions: [],
        route_policies: [],
        is_first_login: true,
        profile_complete: false,
        missing_profile_fields: ['first_name', 'last_name', 'phone'],
      });

      await act(async () => {
        await result.current.loginWithGoogle('google-id-token-4');
      });

      expect(result.current.user?.profile_complete).toBe(false);

      act(() => {
        result.current.applyProfileUpdate({
          id: 101,
          username: 'guest2@example.com',
          email: 'guest2@example.com',
          email_configured: true,
          is_verified: true,
          full_name: 'Guest Two',
          created_at: '2026-01-01T00:00:00Z',
          updated_at: '2026-01-01T00:00:00Z',
          profile_complete: true,
          missing_profile_fields: [],
        });
      });

      expect(result.current.user?.profile_complete).toBe(true);
      expect(result.current.user?.missing_profile_fields).toEqual([]);
      expect(result.current.user?.full_name).toBe('Guest Two');
      expect(JSON.parse(localStorage.getItem('user') ?? 'null')?.profile_complete).toBe(true);
    });
  });

  describe('auth:unauthorized window event', () => {
    it('clears the session state, storage, and query cache when dispatched', async () => {
      const { result, queryClient } = await renderAuthenticated();
      expect(result.current.isAuthenticated).toBe(true);
      const clearQueries = vi.spyOn(queryClient, 'clear');

      act(() => {
        window.dispatchEvent(new Event('auth:unauthorized'));
      });

      expect(result.current.isAuthenticated).toBe(false);
      expect(result.current.user).toBeNull();
      expect(result.current.roles).toEqual([]);
      expect(result.current.permissions).toEqual([]);
      expect(result.current.isLoading).toBe(false);
      expect(localStorage.getItem('user')).toBeNull();
      expect(localStorage.getItem('roles')).toBeNull();
      expect(localStorage.getItem('permissions')).toBeNull();
      expect(clearQueries).toHaveBeenCalled();
    });

    it('does not affect a session that was never authenticated', async () => {
      mocks.refreshAccessToken.mockResolvedValue(null);
      const { wrapper } = createWrapper();
      const { result } = renderHook(() => useAuth(), { wrapper });
      await waitFor(() => expect(result.current.isLoading).toBe(false));

      act(() => {
        window.dispatchEvent(new Event('auth:unauthorized'));
      });

      expect(result.current.isAuthenticated).toBe(false);
      expect(result.current.user).toBeNull();
    });
  });

  describe('logout clears the Google account association', () => {
    it('tells Google to forget the bound account', async () => {
      // The bug this pins: signing out left Google's association intact, so the
      // sign-in AND registration pages greeted the next visitor with a
      // personalised "Sign in as <previous guest>" button -- leaking the last
      // person's name and email on a shared or public machine.
      const { result } = await renderAuthenticated();
      mocks.apiPost.mockResolvedValue(undefined);

      act(() => {
        result.current.logout();
      });

      await waitFor(() =>
        expect(mocks.disableGoogleAutoSelect).toHaveBeenCalledTimes(1)
      );
    });
  });

  describe('logout that leaves the page', () => {
    const LANDING = '/salim-inn/index.html';

    function deferred() {
      let resolve!: () => void;
      const promise = new Promise<void>(r => {
        resolve = r;
      });
      return { promise, resolve };
    }

    it('leaves for the landing page only after the server has ended the session', async () => {
      // Safari cancels a page's in-flight requests once a navigation starts.
      // Leaving before the revoke landed kept the refresh cookie valid, and the
      // next page's silent refresh signed the user straight back in.
      const { result } = await renderAuthenticated();
      const server = deferred();
      mocks.apiPost.mockReturnValue(server.promise);

      let signOut!: Promise<void>;
      act(() => {
        signOut = result.current.logout({ redirectTo: LANDING });
      });

      expect(mocks.apiPost).toHaveBeenCalledWith('auth/logout', { keepalive: true });
      expect(mocks.trackPendingLogout).toHaveBeenCalledTimes(1);
      await act(async () => {
        await Promise.resolve();
      });
      expect(mocks.replaceDocumentLocation).not.toHaveBeenCalled();
      // Still signed in while waiting, so no route guard redirects to /login.
      expect(result.current.isAuthenticated).toBe(true);

      await act(async () => {
        server.resolve();
        await signOut;
      });

      expect(mocks.replaceDocumentLocation).toHaveBeenCalledTimes(1);
      expect(mocks.replaceDocumentLocation).toHaveBeenCalledWith(LANDING);
      expect(localStorage.getItem('user')).toBeNull();
      expect(localStorage.getItem('permissions')).toBeNull();
    });

    it('ignores the 401 fallout of its own sign-out instead of bouncing to /login', async () => {
      const { result } = await renderAuthenticated();
      mocks.apiPost.mockReturnValue(deferred().promise);

      act(() => {
        void result.current.logout({ redirectTo: LANDING });
      });
      act(() => {
        window.dispatchEvent(new CustomEvent('auth:unauthorized'));
      });

      // The unauthorized handler resets the state before sending the page to
      // /login; skipping it leaves the session state untouched.
      expect(result.current.isAuthenticated).toBe(true);
    });

    it('does not send a second sign-out for a second tap', async () => {
      const { result } = await renderAuthenticated();
      mocks.apiPost.mockReturnValue(deferred().promise);

      let first!: Promise<void>;
      let second!: Promise<void>;
      act(() => {
        first = result.current.logout({ redirectTo: LANDING });
        second = result.current.logout({ redirectTo: LANDING });
      });

      expect(second).toBe(first);
      expect(mocks.apiPost).toHaveBeenCalledTimes(1);
    });

    it('still leaves when the server never answers', async () => {
      const { result } = await renderAuthenticated();
      mocks.apiPost.mockReturnValue(new Promise<void>(() => {}));
      vi.useFakeTimers();
      try {
        act(() => {
          void result.current.logout({ redirectTo: LANDING });
        });
        await act(async () => {
          await vi.advanceTimersByTimeAsync(2999);
        });
        expect(mocks.replaceDocumentLocation).not.toHaveBeenCalled();

        await act(async () => {
          await vi.advanceTimersByTimeAsync(1);
        });
        expect(mocks.replaceDocumentLocation).toHaveBeenCalledWith(LANDING);
      } finally {
        vi.useRealTimers();
      }
    });
  });
});
