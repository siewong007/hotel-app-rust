import { useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  Grid,
  Stack,
  Typography,
} from '@mui/material';

import { shouldUseDesktopRuntime } from '../../../desktop/runtimeApi';
import { useTranslation } from '../../../i18n';
import {
  CURRENT_APP_VERSION,
  fetchRemoteVersionManifest,
  formatVersionBadge,
  isNewerBuild,
  type AppVersionManifest,
} from '../../../utils/appVersion';
import { reloadDocument } from '../../../utils/documentLocation';

type CheckPhase = 'idle' | 'checking' | 'upToDate' | 'available';

interface WebUpdateCardProps {
  backendVersion?: string;
  backendCommit?: string | null;
  currentVersion?: AppVersionManifest;
}

/**
 * Web counterpart to `UpdateChecker` on the System Health page. Displays the
 * running web and backend release versions and lets an operator check
 * `/version.json` on demand. Returns null inside the desktop Tauri shell.
 */
export function WebUpdateCard({
  backendVersion,
  backendCommit,
  currentVersion = CURRENT_APP_VERSION,
}: WebUpdateCardProps) {
  const { t } = useTranslation('admin');
  const [isDesktop] = useState(() => shouldUseDesktopRuntime());
  const [phase, setPhase] = useState<CheckPhase>('idle');
  const [remote, setRemote] = useState<AppVersionManifest | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (isDesktop) {
    return null;
  }

  const handleCheck = async () => {
    setPhase('checking');
    setError(null);
    try {
      const next = await fetchRemoteVersionManifest();
      setRemote(next);
      setPhase(isNewerBuild(currentVersion, next) ? 'available' : 'upToDate');
    } catch {
      setError(t('common:webUpdates.checkFailed'));
      setPhase(remote && isNewerBuild(currentVersion, remote) ? 'available' : 'idle');
    }
  };

  const webLabel = formatVersionBadge(currentVersion.version, currentVersion.commit);
  const backendLabel = backendVersion
    ? formatVersionBadge(backendVersion, backendCommit)
    : '—';

  return (
    <Grid size={{ xs: 12 }}>
      <Card variant="outlined">
        <CardContent>
          <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 1 }}>
            {t('common:webUpdates.title')}
          </Typography>

          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={{ xs: 0.5, sm: 3 }} sx={{ mb: 2 }}>
            <Box>
              <Typography variant="caption" color="text.secondary" sx={{ display: 'block' }}>
                {t('systemHealth.webVersion')}
              </Typography>
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {webLabel}
              </Typography>
            </Box>
            <Box>
              <Typography variant="caption" color="text.secondary" sx={{ display: 'block' }}>
                {t('systemHealth.backendVersion')}
              </Typography>
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {backendLabel}
              </Typography>
            </Box>
          </Stack>

          {phase === 'upToDate' && (
            <Alert severity="success" sx={{ mb: 2 }}>
              {t('common:webUpdates.upToDate', { version: currentVersion.version })}
            </Alert>
          )}

          {phase === 'available' && remote && (
            <Alert severity="info" sx={{ mb: 2 }}>
              {remote.version !== currentVersion.version
                ? t('common:webUpdates.versionAvailable', { version: remote.version })
                : t('common:webUpdates.updateAvailable')}
            </Alert>
          )}

          {error && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {error}
            </Alert>
          )}

          <Stack direction="row" spacing={1.5}>
            {phase === 'available' ? (
              <>
                <Button variant="contained" onClick={reloadDocument}>
                  {t('common:webUpdates.updateNow')}
                </Button>
                <Button variant="text" onClick={handleCheck}>
                  {t('common:webUpdates.check')}
                </Button>
              </>
            ) : (
              <Button
                variant="contained"
                onClick={handleCheck}
                disabled={phase === 'checking'}
              >
                {phase === 'checking'
                  ? t('common:webUpdates.checking')
                  : t('common:webUpdates.check')}
              </Button>
            )}
          </Stack>
        </CardContent>
      </Card>
    </Grid>
  );
}
