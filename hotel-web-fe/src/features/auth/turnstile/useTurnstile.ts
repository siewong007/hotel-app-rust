import { useCallback, useEffect, useRef, useState } from 'react';
import { shouldUseDesktopRuntime } from '../../../desktop/runtimeApi';

/**
 * Cloudflare Turnstile, guarding public forms (sign-in, registration, and
 * anonymous booking).
 *
 * The widget renders **inline**, in the form, below the submit button: guests
 * get the familiar "Verify you are human" box rather than something that takes
 * over the screen. It solves on mount, so by the time a visitor has finished
 * typing there is normally already a token waiting and submitting costs them
 * nothing extra.
 *
 * Two details carry the design:
 *
 * * **The container is a callback ref, not a stable node.** `LoginPage` returns
 *   early for its 2FA step and its first-login prompt, so the form holding the
 *   widget is unmounted whenever the flow changes step. A widget rendered into
 *   a node React has since discarded is dead — Cloudflare still holds an id
 *   pointing at detached DOM, and no token ever arrives. Re-rendering whenever
 *   the node changes is what makes the 2FA leg work.
 * * **Tokens are single-use.** `reset()` must be called after every submit that
 *   actually reached the network, or the next attempt replays a spent token and
 *   Cloudflare rejects it as `timeout-or-duplicate`. Wrong password, the 2FA
 *   leg, and a resubmit after a server error all depend on this.
 *
 * A blocked or stalled script used to leave `error` unset forever, so callers
 * that wait on `enabled && !token && !error` spun with no message. Load
 * failure, a render that never calls back, and Cloudflare's own timeout all
 * land on `error` so the form can explain itself and `reset()` can try again.
 */

interface TurnstileRenderOptions {
  sitekey: string;
  action?: string;
  callback?: (token: string) => void;
  'error-callback'?: (code?: string) => void;
  'expired-callback'?: () => void;
  'timeout-callback'?: () => void;
  /** Re-solve automatically when a token expires while the form sits open. */
  'refresh-expired'?: 'auto' | 'manual' | 'never';
  theme?: 'auto' | 'light' | 'dark';
  size?: 'normal' | 'flexible' | 'compact';
}

interface TurnstileApi {
  render: (element: HTMLElement, options: TurnstileRenderOptions) => string | undefined;
  reset: (widgetId: string) => void;
  remove: (widgetId: string) => void;
}

declare global {
  interface Window {
    turnstile?: TurnstileApi;
  }
}

const TURNSTILE_SCRIPT_SRC =
  'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit';
const TURNSTILE_SCRIPT_ID = 'cloudflare-turnstile-script';

/** Script tag that never loads (blocked, offline, or hung). */
export const TURNSTILE_SCRIPT_LOAD_TIMEOUT_MS = 12_000;

/**
 * Rendered widget that never returns a token or an error. Long enough to
 * finish the checkbox; short enough that a hung challenge cannot sit forever.
 */
export const TURNSTILE_CHALLENGE_TIMEOUT_MS = 45_000;

/** Stable codes rather than English, so the caller translates them. */
export type TurnstileFailure =
  | 'turnstile-error'
  | 'turnstile-expired'
  | 'turnstile-timeout'
  | 'turnstile-unavailable';

/**
 * Whether this build challenges at all.
 *
 * Mirrors `isGoogleSignInAvailable`: desktop builds never challenge (the app
 * runs on the hotel's own machine against a local sidecar, and the packaged CSP
 * does not allow Cloudflare), and a build with no site key treats the feature
 * as absent rather than broken.
 */
export const isTurnstileEnabled = (): boolean =>
  !shouldUseDesktopRuntime() && Boolean(import.meta.env.VITE_TURNSTILE_SITE_KEY);

export interface UseTurnstileResult {
  /** False when this build does not challenge; callers should skip the box. */
  enabled: boolean;
  /** Attach to the element the inline widget should occupy. */
  setContainer: (node: HTMLDivElement | null) => void;
  /** The current unspent token, once the visitor has been verified. */
  token: string | undefined;
  /** Set when the widget could not verify; translate via `turnstileErrorMessage`. */
  error: TurnstileFailure | undefined;
  /** Discard the spent token and re-run. Call after every submit that hit the network. */
  reset: () => void;
}

export const useTurnstile = (action?: string): UseTurnstileResult => {
  const widgetIdRef = useRef<string | null>(null);
  const nodeRef = useRef<HTMLDivElement | null>(null);
  const tokenRef = useRef<string | undefined>(undefined);
  const challengeTimerRef = useRef<number | null>(null);
  const [token, setToken] = useState<string | undefined>(undefined);
  const [error, setError] = useState<TurnstileFailure | undefined>(undefined);
  const [scriptReady, setScriptReady] = useState<boolean>(
    typeof window !== 'undefined' && Boolean(window.turnstile),
  );
  const [loadAttempt, setLoadAttempt] = useState(0);

  const siteKey = import.meta.env.VITE_TURNSTILE_SITE_KEY as string | undefined;
  const enabled = isTurnstileEnabled();

  const clearChallengeTimer = useCallback(() => {
    if (challengeTimerRef.current !== null) {
      window.clearTimeout(challengeTimerRef.current);
      challengeTimerRef.current = null;
    }
  }, []);

  const armChallengeTimer = useCallback(() => {
    clearChallengeTimer();
    challengeTimerRef.current = window.setTimeout(() => {
      challengeTimerRef.current = null;
      if (tokenRef.current) return;
      setToken(undefined);
      setError('turnstile-timeout');
    }, TURNSTILE_CHALLENGE_TIMEOUT_MS);
  }, [clearChallengeTimer]);

  const rememberToken = useCallback((value: string | undefined) => {
    tokenRef.current = value;
    setToken(value);
  }, []);

  /** Puts a widget into `node`, replacing any previous one. */
  const renderInto = useCallback(
    (node: HTMLDivElement) => {
      if (!window.turnstile || !siteKey || widgetIdRef.current !== null) {
        return;
      }
      const id = window.turnstile.render(node, {
        sitekey: siteKey,
        ...(action ? { action } : {}),
        'refresh-expired': 'auto',
        callback: (value: string) => {
          rememberToken(value);
          setError(undefined);
          clearChallengeTimer();
        },
        'error-callback': () => {
          rememberToken(undefined);
          setError('turnstile-error');
          clearChallengeTimer();
        },
        'expired-callback': () => {
          // Not an error the guest needs to see: refresh-expired re-solves.
          rememberToken(undefined);
          armChallengeTimer();
        },
        'timeout-callback': () => {
          rememberToken(undefined);
          setError('turnstile-timeout');
          clearChallengeTimer();
        },
      });
      if (id !== undefined && id !== null) {
        widgetIdRef.current = id;
        armChallengeTimer();
      } else {
        setError('turnstile-error');
      }
    },
    [action, armChallengeTimer, clearChallengeTimer, rememberToken, siteKey],
  );

  const teardown = useCallback(() => {
    const id = widgetIdRef.current;
    widgetIdRef.current = null;
    clearChallengeTimer();
    rememberToken(undefined);
    if (id !== null && window.turnstile) {
      window.turnstile.remove(id);
    }
  }, [clearChallengeTimer, rememberToken]);

  /**
   * Callback ref. React hands us `null` for the outgoing node and then the new
   * one, so a step change tears the old widget down and builds a fresh one —
   * which also mints the fresh token that leg needs.
   */
  const setContainer = useCallback(
    (node: HTMLDivElement | null) => {
      if (node === nodeRef.current) {
        return;
      }
      teardown();
      nodeRef.current = node;
      if (node && scriptReady) {
        renderInto(node);
      }
    },
    [renderInto, teardown, scriptReady],
  );

  // Load Cloudflare's script once per document. A blocked or hung fetch has to
  // surface as an error: otherwise every caller waiting on a token spins.
  useEffect(() => {
    if (!enabled || !siteKey || scriptReady) {
      return;
    }
    if (window.turnstile) {
      setScriptReady(true);
      return;
    }
    let cancelled = false;
    const onLoad = () => {
      if (!cancelled) {
        setScriptReady(true);
        setError(undefined);
      }
    };
    const onError = () => {
      if (!cancelled) setError('turnstile-unavailable');
    };
    const timer = window.setTimeout(() => {
      if (!cancelled && !window.turnstile) setError('turnstile-unavailable');
    }, TURNSTILE_SCRIPT_LOAD_TIMEOUT_MS);
    let script = document.getElementById(TURNSTILE_SCRIPT_ID) as HTMLScriptElement | null;
    if (!script) {
      script = document.createElement('script');
      script.id = TURNSTILE_SCRIPT_ID;
      script.src = TURNSTILE_SCRIPT_SRC;
      script.async = true;
      script.defer = true;
      document.head.appendChild(script);
    }
    script.addEventListener('load', onLoad);
    script.addEventListener('error', onError);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      script?.removeEventListener('load', onLoad);
      script?.removeEventListener('error', onError);
    };
  }, [enabled, siteKey, scriptReady, loadAttempt]);

  // The node can be attached before the script finishes loading; render then.
  useEffect(() => {
    if (scriptReady && nodeRef.current && widgetIdRef.current === null) {
      renderInto(nodeRef.current);
    }
  }, [scriptReady, renderInto]);

  // Remove the widget when the owning component goes away.
  useEffect(() => () => teardown(), [teardown]);

  const reset = useCallback(() => {
    rememberToken(undefined);
    setError(undefined);
    clearChallengeTimer();
    const id = widgetIdRef.current;
    if (id !== null && window.turnstile) {
      window.turnstile.reset(id);
      armChallengeTimer();
      return;
    }
    // The script never arrived, so there is no widget to reset. Drop the dead
    // tag and ask the load effect to fetch it again.
    if (!window.turnstile) {
      document.getElementById(TURNSTILE_SCRIPT_ID)?.remove();
      setScriptReady(false);
      setLoadAttempt((attempt) => attempt + 1);
    }
  }, [armChallengeTimer, clearChallengeTimer, rememberToken]);

  return { enabled, setContainer, token, error, reset };
};
