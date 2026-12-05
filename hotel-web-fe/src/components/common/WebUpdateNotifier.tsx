import { useEffect, useRef, useState } from 'react';
import { Alert, Button, Snackbar, Stack, Typography } from '@mui/material';

import { shouldUseDesktopRuntime } from '../../desktop/runtimeApi';
import { useTranslation } from '../../i18n';
import {
  CURRENT_APP_VERSION,
  fetchRemoteVersionManifest,
  isNewerBuild,
  WEB_VERSION_CHECK_EVENT,
  type AppVersionManifest,
} from '../../utils/appVersion';
import { reloadDocument } from '../../utils/documentLocation';
import { WHILE_MOBILE_ACTION_BAR } from './mobileActionBar';

/** Let initial auth, data, and route chunks settle before checking `/version.json`. */
export const WEB_UPDATE_CHECK_INITIAL_DELAY_MS = 15_000;
/** Re-check cadence for long-lived staff or guest browser tabs. */
export const WEB_UPDATE_CHECK_INTERVAL_MS = 5 * 60 * 1000;
/** Minimum gap between visibility/online-triggered checks so tab switching stays cheap. */
export const WEB_UPDATE_MIN_CHECK_GAP_MS = 30_000;
/** Short settle delay after WebSocket reconnect so frontend rollout finishes alongside backend. */
export const WEB_UPDATE_RECONNECT_DELAY_MS = 2_000;

interface WebUpdateNotifierProps {
  initialDelayMs?: number;
  intervalMs?: number;
  minCheckGapMs?: number;
  reconnectDelayMs?: number;
  currentVersion?: AppVersionManifest;
}

/**
 * Background release detector for browser sessions. Periodically fetches the
 * uncached `/version.json` manifest (as well as on tab focus, reconnect, or
 * Vite chunk preload error) and opens a non-intrusive popup prompting the user
 * to reload when a newer website release is live. Disabled in the desktop
 * Tauri shell, which uses `UpdateNotifier` instead.
 */
export function WebUpdateNotifier({
  initialDelayMs = WEB_UPDATE_CHECK_INITIAL_DELAY_MS,
  intervalMs = WEB_UPDATE_CHECK_INTERVAL_MS,
  minCheckGapMs = WEB_UPDATE_MIN_CHECK_GAP_MS,
  reconnectDelayMs = WEB_UPDATE_RECONNECT_DELAY_MS,
  currentVersion = CURRENT_APP_VERSION,
}: WebUpdateNotifierProps) {
  const { t } = useTranslation('common');
  const [isDesktop] = useState(() => shouldUseDesktopRuntime());
  const [available, setAvailable] = useState<AppVersionManifest | null>(null);
  const [dismissedBuildId, setDismissedBuildId] = useState<string | null>(null);
  const inFlightRef = useRef(false);
  const lastCheckedAtRef = useRef(0);

  useEffect(() => {
    if (isDesktop || !currentVersion.buildId) {
      return;
    }

    let disposed = false;
    let intervalId: ReturnType<typeof setInterval> | undefined;
    let reconnectTimerId: ReturnType<typeof setTimeout> | undefined;

    const runCheck = (force: boolean) => {
      if (disposed || inFlightRef.current) {
        return;
      }
      if (typeof navigator !== 'undefined' && navigator.onLine === false) {
        return;
      }
      if (!force && typeof document !== 'undefined' && document.visibilityState === 'hidden') {
        return;
      }
      const now = Date.now();
      if (!force && now - lastCheckedAtRef.current < minCheckGapMs) {
        return;
      }

      inFlightRef.current = true;
      lastCheckedAtRef.current = now;
      fetchRemoteVersionManifest()
        .then((remote) => {
          if (disposed) return;
          if (isNewerBuild(currentVersion, remote)) {
            setAvailable(remote);
          }
        })
        .catch(() => undefined)
        .finally(() => {
          inFlightRef.current = false;
        });
    };

    const initialTimerId = setTimeout(() => {
      runCheck(true);
      intervalId = setInterval(() => runCheck(false), intervalMs);
    }, initialDelayMs);

    const handleVisibilityChange = () => {
      if (document.visibilityState === 'visible') {
        runCheck(false);
      }
    };

    const handleOnline = () => {
      runCheck(false);
    };

    const handlePreloadError = () => {
      runCheck(true);
    };

    const handleCheckEvent = () => {
      if (reconnectTimerId !== undefined) {
        clearTimeout(reconnectTimerId);
      }
      reconnectTimerId = setTimeout(() => {
        reconnectTimerId = undefined;
        runCheck(true);
      }, reconnectDelayMs);
    };

    document.addEventListener('visibilitychange', handleVisibilityChange);
    window.addEventListener('online', handleOnline);
    window.addEventListener('vite:preloadError', handlePreloadError);
    window.addEventListener(WEB_VERSION_CHECK_EVENT, handleCheckEvent);

    return () => {
      disposed = true;
      clearTimeout(initialTimerId);
      if (intervalId !== undefined) {
        clearInterval(intervalId);
      }
      if (reconnectTimerId !== undefined) {
        clearTimeout(reconnectTimerId);
      }
      document.removeEventListener('visibilitychange', handleVisibilityChange);
      window.removeEventListener('online', handleOnline);
      window.removeEventListener('vite:preloadError', handlePreloadError);
      window.removeEventListener(WEB_VERSION_CHECK_EVENT, handleCheckEvent);
    };
  }, [isDesktop, currentVersion, initialDelayMs, intervalMs, minCheckGapMs, reconnectDelayMs]);

  if (isDesktop) {
    return null;
  }

  const open = available !== null && available.buildId !== dismissedBuildId;
  if (!open || !available) {
    return null;
  }

  const versionChanged = available.version !== currentVersion.version;
  const headline = versionChanged
    ? t('webUpdates.versionAvailable', { version: available.version })
    : t('webUpdates.updateAvailable');

  return (
    <Snackbar
      open
      anchorOrigin={{ vertical: 'bottom', horizontal: 'right' }}
      sx={{
        bottom: { xs: 'calc(72px + var(--sab))', sm: 24 },
        [WHILE_MOBILE_ACTION_BAR]: { bottom: { xs: 'calc(144px + var(--sab))', sm: 24 } },
      }}
    >
      <Alert
        severity="info"
        variant="outlined"
        sx={{ bgcolor: 'background.paper', width: { xs: '100%', sm: 380 }, boxShadow: 6 }}
      >
        <Typography variant="body2" sx={{ fontWeight: 700 }}>
          {headline}
        </Typography>
        <Typography variant="body2" color="text.secondary" sx={{ mt: 0.5 }}>
          {t('webUpdates.reloadHint')}
        </Typography>
        <Stack direction="row" spacing={1} sx={{ mt: 1.5 }}>
          <Button size="small" variant="contained" onClick={reloadDocument}>
            {t('webUpdates.updateNow')}
          </Button>
          <Button
            size="small"
            variant="text"
            onClick={() => setDismissedBuildId(available.buildId)}
          >
            {t('webUpdates.later')}
          </Button>
        </Stack>
      </Alert>
    </Snackbar>
  );
}
