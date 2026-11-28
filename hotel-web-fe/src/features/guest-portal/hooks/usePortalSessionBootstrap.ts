import { useCallback, useEffect, useMemo, useState } from 'react';
import { useAuth } from '../../../auth/AuthContext';
import { LANDING_PAGE_PATH } from '../../../guest/guestDocumentPaths';
import { GuestPortalDashboardService } from '../api/guestPortalDashboard.service';
import { setPortalToken } from '../api/portalTokenStore';
import { usePortalSession } from '../api/usePortalSession';

const ACCOUNT_SESSION_WAIT_MS = 10_000;

export type PortalSessionBootstrapStatus =
  | 'checking-account'
  | 'opening-portal'
  | 'ready'
  | 'error';

export interface PortalSessionBootstrap {
  token: string | null;
  status: PortalSessionBootstrapStatus;
  error: string | null;
  canRetry: boolean;
  needsLogin: boolean;
  /** Signed in, but with a staff account — the guest portal is not theirs. */
  isStaffAccount: boolean;
  retry: () => void;
  restartSignIn: () => void;
  signOut: () => void;
}

/**
 * Bridges the regular account session to the guest portal's separate,
 * short-lived bearer token. Every portal entry page uses this hook so the
 * session exchange has one finite, recoverable state machine.
 */
export function usePortalSessionBootstrap(): PortalSessionBootstrap {
  const {
    user,
    isAuthenticated,
    isLoading,
    logout: logoutAccount,
  } = useAuth();
  const { token: storedToken, logout: logoutPortal } = usePortalSession(user?.id);
  const [bootstrapToken, setBootstrapToken] = useState<string | null>(null);
  const [bootstrapOwnerId, setBootstrapOwnerId] = useState<string | number | undefined>(user?.id);
  const [bootstrapError, setBootstrapError] = useState<string | null>(null);
  const [bootstrapAttempt, setBootstrapAttempt] = useState(0);
  const [didAccountCheckTimeOut, setDidAccountCheckTimeOut] = useState(false);
  const isGuestAccount = isAuthenticated && user?.user_type === 'guest';
  // A stored portal token must never grant access on its own after the normal
  // account session has ended or switched users.
  const activeBootstrapToken = bootstrapOwnerId === user?.id ? bootstrapToken : null;
  const token = isGuestAccount ? storedToken ?? activeBootstrapToken : null;
  const isStaffAccount = !isLoading && isAuthenticated && !isGuestAccount;
  const needsLogin = !token && !isLoading && !isAuthenticated;

  useEffect(() => {
    setBootstrapToken(null);
    setBootstrapOwnerId(user?.id);
  }, [user?.id]);

  useEffect(() => {
    if (token || !isLoading) {
      setDidAccountCheckTimeOut(false);
      return;
    }

    const timeout = window.setTimeout(() => {
      setDidAccountCheckTimeOut(true);
    }, ACCOUNT_SESSION_WAIT_MS);
    return () => window.clearTimeout(timeout);
  }, [isLoading, token]);

  useEffect(() => {
    if (token || isLoading || !isGuestAccount) {
      return;
    }

    let cancelled = false;
    setBootstrapError(null);
    void GuestPortalDashboardService.createSession()
      .then((session) => {
        if (cancelled) return;
        if (user?.id != null) {
          setPortalToken(session.token, session.expires_at, user.id);
        } else {
          setPortalToken(session.token, session.expires_at);
        }
        setBootstrapOwnerId(user?.id);
        setBootstrapToken(session.token);
      })
      .catch(() => {
        if (!cancelled) {
          setBootstrapError('We could not open your guest portal. Please try again.');
        }
      });

    return () => {
      cancelled = true;
    };
  }, [bootstrapAttempt, isGuestAccount, isLoading, token, user?.id]);

  const retry = useCallback(() => {
    setBootstrapError(null);
    setBootstrapAttempt((attempt) => attempt + 1);
  }, []);

  // The account sign-out owns the navigation: it keeps the signed-in state
  // until the server has revoked the session, so RootLayout cannot bounce an
  // unauthenticated user on /guest-portal to the login page first.
  const signOut = useCallback(() => {
    logoutPortal();
    void logoutAccount({ redirectTo: LANDING_PAGE_PATH });
  }, [logoutAccount, logoutPortal]);

  const restartSignIn = useCallback(() => {
    logoutPortal();
    void logoutAccount({ redirectTo: '/login' });
  }, [logoutAccount, logoutPortal]);

  return useMemo(() => {
    if (token) {
      return {
        token,
        status: 'ready',
        error: null,
        canRetry: false,
        needsLogin: false,
        isStaffAccount: false,
        retry,
        restartSignIn,
        signOut,
      };
    }

    if (didAccountCheckTimeOut) {
      return {
        token: null,
        status: 'error',
        error: 'We could not confirm your account session. Please sign in again.',
        canRetry: false,
        needsLogin: false,
        isStaffAccount,
        retry,
        restartSignIn,
        signOut,
      };
    }

    if (bootstrapError) {
      return {
        token: null,
        status: 'error',
        error: bootstrapError,
        canRetry: true,
        needsLogin: false,
        isStaffAccount,
        retry,
        restartSignIn,
        signOut,
      };
    }

    return {
      token: null,
      status: isLoading ? 'checking-account' : 'opening-portal',
      error: null,
      canRetry: false,
      needsLogin,
      isStaffAccount,
      retry,
      restartSignIn,
      signOut,
    };
  }, [
    bootstrapError,
    didAccountCheckTimeOut,
    isLoading,
    isStaffAccount,
    needsLogin,
    restartSignIn,
    retry,
    signOut,
    token,
  ]);
}
