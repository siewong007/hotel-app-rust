import React, { useEffect, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogContentText,
  DialogTitle,
  LinearProgress,
  Stack,
  Typography,
} from '@mui/material';
import { useTheme } from '@mui/material/styles';
import FolderOpenIcon from '@mui/icons-material/FolderOpen';
import RefreshIcon from '@mui/icons-material/Refresh';
import BrandMark from '../components/common/BrandMark';
import { getAccessToken } from '../auth/tokenStore';
import { useTranslation, intlTag } from '../i18n';
import {
  DesktopAppStatus,
  getDesktopStatus,
  getTauriCoreApi,
  getTauriEventApi,
  openDataFolder,
  openLogsFolder,
  setDesktopWindowTheme,
  setRuntimeApiBaseUrl,
  shouldUseDesktopRuntime,
  upgradeDatabaseFromBackup,
} from './runtimeApi';

function formatLocalDateTime(rfc3339: string): string {
  const parsed = new Date(rfc3339);
  if (Number.isNaN(parsed.getTime())) {
    return rfc3339;
  }
  return new Intl.DateTimeFormat(intlTag(), { dateStyle: 'medium', timeStyle: 'short' }).format(parsed);
}

interface DesktopServiceGateProps {
  children: React.ReactNode;
}

export function DesktopServiceGate({ children }: DesktopServiceGateProps) {
  const { t, tOr } = useTranslation('common');
  const theme = useTheme();
  const themeMode = theme.palette.mode;
  const [isDesktop] = useState(() => shouldUseDesktopRuntime());
  const [status, setStatus] = useState<DesktopAppStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isRestarting, setIsRestarting] = useState(false);
  const [isUpgrading, setIsUpgrading] = useState(false);
  const [upgradeError, setUpgradeError] = useState<string | null>(null);

  useEffect(() => {
    if (!isDesktop) {
      return;
    }

    const syncWindowTheme = () => {
      const season =
        typeof document !== 'undefined'
          ? document.documentElement.dataset.season || 'normal'
          : 'normal';
      void setDesktopWindowTheme(themeMode, season).catch(() => {});
    };

    syncWindowTheme();

    if (typeof document === 'undefined' || typeof MutationObserver === 'undefined') {
      return;
    }

    const observer = new MutationObserver(() => {
      syncWindowTheme();
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-season'],
    });

    return () => {
      observer.disconnect();
    };
  }, [isDesktop, themeMode]);

  useEffect(() => {
    if (!isDesktop) {
      return;
    }

    let cancelled = false;
    let pollHandle: number | undefined;
    let unlistenReady: (() => void) | undefined;
    let unlistenTerminated: (() => void) | undefined;
    let unlistenServicesError: (() => void) | undefined;

    const refreshStatus = async () => {
      try {
        const nextStatus = await getDesktopStatus();
        if (cancelled) {
          return;
        }

        setStatus(nextStatus);
        setError(null);

        if (nextStatus.backend_running) {
          window.clearInterval(pollHandle);
        }
      } catch (statusError) {
        if (!cancelled) {
          setError(statusError instanceof Error ? statusError.message : t('desktop.errors.statusRead'));
        }
      }
    };

    const setupEvents = async () => {
      const { listen } = await getTauriEventApi();

      unlistenReady = await listen<string>('backend-ready', (event) => {
        setRuntimeApiBaseUrl(event.payload);
        refreshStatus();
      });

      unlistenTerminated = await listen<number | null>('backend-terminated', (event) => {
        setStatus((previousStatus) => previousStatus ? { ...previousStatus, backend_running: false, backend_starting: false } : previousStatus);
        setError(event.payload === null
          ? t('desktop.errors.backendStopped')
          : t('desktop.errors.backendStoppedCode', { code: event.payload }));
        pollHandle = window.setInterval(refreshStatus, 1500);
      });

      unlistenServicesError = await listen<string>('desktop-services-error', (event) => {
        setError(event.payload);
        setStatus((previousStatus) => previousStatus ? { ...previousStatus, backend_running: false, backend_starting: false } : previousStatus);
      });
    };

    refreshStatus();
    pollHandle = window.setInterval(refreshStatus, 1500);
    setupEvents().catch((eventError) => {
      setError(eventError instanceof Error ? eventError.message : t('desktop.errors.subscribeFailed'));
    });

    return () => {
      cancelled = true;
      window.clearInterval(pollHandle);
      unlistenReady?.();
      unlistenTerminated?.();
      unlistenServicesError?.();
    };
  }, [isDesktop, t]);

  const restartBackend = async () => {
    setIsRestarting(true);
    setError(null);

    try {
      const { invoke } = await getTauriCoreApi();
      await invoke('restart_backend', { accessToken: getAccessToken() });
      const nextStatus = await getDesktopStatus();
      setStatus(nextStatus);
    } catch (restartError) {
      setError(restartError instanceof Error ? restartError.message : t('desktop.errors.restartFailed'));
    } finally {
      setIsRestarting(false);
    }
  };

  const runUpgrade = async () => {
    setIsUpgrading(true);
    setUpgradeError(null);

    try {
      await upgradeDatabaseFromBackup();
      // Resume normal boot: refresh status; the backend is started by the command.
      const nextStatus = await getDesktopStatus();
      setStatus(nextStatus);
      setError(null);
    } catch (err) {
      setUpgradeError(err instanceof Error ? err.message : t('desktop.errors.upgradeFailed'));
    } finally {
      setIsUpgrading(false);
    }
  };

  const reportFolderError = (folderError: unknown, fallbackMessage: string) => {
    const message = folderError instanceof Error ? folderError.message : fallbackMessage;
    if (status?.postgres?.needs_upgrade) {
      setUpgradeError(message);
    } else {
      setError(message);
    }
  };

  const handleOpenDataFolder = async () => {
    try {
      await openDataFolder();
    } catch (folderError) {
      reportFolderError(folderError, t('desktop.errors.openFolderFailed'));
    }
  };

  const handleOpenLogsFolder = async () => {
    try {
      await openLogsFolder();
    } catch (folderError) {
      reportFolderError(
        folderError,
        tOr('desktop.errors.openLogsFolderFailed', 'Unable to open logs folder'),
      );
    }
  };

  if (!isDesktop || status?.backend_running) {
    return <>{children}</>;
  }

  const pg = status?.postgres;
  const needsUpgrade = Boolean(pg?.needs_upgrade);
  const latestBackup = pg?.latest_backup ?? null;

  if (needsUpgrade) {
    const fromVersion = pg?.data_dir_major ?? t('desktop.versionOlder');
    const toVersion = pg?.bundled_major ?? t('desktop.versionCurrent');

    return (
      <Box sx={{ minHeight: '100vh', bgcolor: 'background.default', display: 'flex', alignItems: 'center', justifyContent: 'center', px: 3 }}>
        <Dialog open maxWidth="sm" fullWidth>
          <DialogTitle>{t('desktop.upgradeTitle')}</DialogTitle>
          <DialogContent>
            <DialogContentText component="div">
              <Typography variant="body2" gutterBottom>
                {t('desktop.upgradeBody', { fromVersion, toVersion })}
              </Typography>

              {latestBackup ? (
                <Typography variant="body2" sx={{ mt: 2 }}>
                  {t('desktop.restorePrompt', { date: formatLocalDateTime(latestBackup.timestamp) })}
                </Typography>
              ) : (
                <Typography variant="body2" sx={{ mt: 2 }}>
                  {t('desktop.noBackup', { fromVersion })}
                </Typography>
              )}

              {isUpgrading && (
                <Box sx={{ mt: 2 }}>
                  <LinearProgress />
                  <Typography
                    variant="body2"
                    sx={{
                      color: "text.secondary",
                      mt: 1
                    }}>
                    {t('desktop.upgrading')}
                  </Typography>
                </Box>
              )}

              {upgradeError && (
                <Alert severity="error" sx={{ mt: 2 }}>
                  {upgradeError}
                </Alert>
              )}
            </DialogContentText>
          </DialogContent>
          {/* Three actions when a backup exists; wrap so longer ms labels
              cannot overflow a narrow window. */}
          <DialogActions sx={{ flexWrap: 'wrap', rowGap: 1 }}>
            <Button startIcon={<FolderOpenIcon />} onClick={handleOpenDataFolder} disabled={isUpgrading}>
              {t('desktop.openDataFolder')}
            </Button>
            <Button startIcon={<FolderOpenIcon />} onClick={handleOpenLogsFolder} disabled={isUpgrading}>
              {tOr('desktop.openLogsFolder', 'Open logs folder')}
            </Button>
            {latestBackup && (
              <>
                <Button onClick={restartBackend} disabled={isUpgrading}>
                  {t('desktop.retryNoUpgrade')}
                </Button>
                <Button variant="contained" onClick={runUpgrade} disabled={isUpgrading}>
                  {t('desktop.restoreBackup')}
                </Button>
              </>
            )}
          </DialogActions>
        </Dialog>
      </Box>
    );
  }

  const serviceLabel = status?.backend_starting || isRestarting ? t('desktop.starting') : t('desktop.unavailable');

  return (
    <Box sx={{ minHeight: '100vh', bgcolor: 'background.default', display: 'flex', alignItems: 'center', justifyContent: 'center', px: 3 }}>
      <Box sx={{ width: '100%', maxWidth: 560, bgcolor: 'background.paper', borderRadius: 2, boxShadow: 3, p: { xs: 3, sm: 4 } }}>
        <Stack spacing={3}>
          <Stack direction="row" spacing={2} sx={{
            alignItems: "center"
          }}>
            <BrandMark size={48} decorative />
            <Box>
              <Typography variant="h6">{serviceLabel}</Typography>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {status?.backend_url || t('desktop.waitingAddress')}
              </Typography>
            </Box>
          </Stack>

          {(status?.backend_starting || isRestarting) && <LinearProgress />}

          {error && <Alert severity="warning">{error}</Alert>}

          {status?.data_directory && (
            <Typography
              variant="body2"
              sx={{
                color: "text.secondary",
                wordBreak: 'break-all'
              }}>
              {t('desktop.dataFolder', { path: status.data_directory })}
            </Typography>
          )}

          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5} sx={{ flexWrap: 'wrap' }}>
            <Button startIcon={<RefreshIcon />} variant="contained" onClick={restartBackend} disabled={isRestarting}>
              {t('desktop.restartServices')}
            </Button>
            <Button startIcon={<FolderOpenIcon />} variant="outlined" onClick={handleOpenDataFolder}>
              {t('desktop.openDataFolder')}
            </Button>
            <Button startIcon={<FolderOpenIcon />} variant="outlined" onClick={handleOpenLogsFolder}>
              {tOr('desktop.openLogsFolder', 'Open logs folder')}
            </Button>
          </Stack>
        </Stack>
      </Box>
    </Box>
  );
}
